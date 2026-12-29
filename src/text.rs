//! Message text: Discord tags (`<@id>`, `<#id>`, `<:emoji:id>`, `<t:ts>`)
//! become readable text, split into segments to colour.
//! Used by both the GUI and the terminal.

use std::collections::HashMap;
use std::fmt::Write as _;

use chrono::{DateTime, Datelike, Local, NaiveDate};

use crate::discord::models::{kind, GuildEmoji, Role, User};
use crate::i18n::t;

pub struct Ctx<'a> {
    pub users: &'a HashMap<String, User>,
    pub channels: &'a HashMap<String, String>,
    pub me: Option<&'a str>,
    /// Roles of the channel's server (empty in direct messages), for
    /// `<@&id>` mentions.
    pub roles: &'a [Role],
    /// Our roles in that server: a mention of one of them concerns us.
    pub my_roles: &'a [String],
    /// The channel's server (`None` in direct messages).
    pub guild_id: Option<&'a str>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SegmentKind {
    Plain,
    /// Mention of a user or a role; `true` if it concerns the client's user.
    Mention(bool),
    Channel,
    Emoji,
    Time,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Segment {
    pub text: String,
    pub kind: SegmentKind,
    /// For custom emojis: which image to show instead of the text.
    pub emoji: Option<CustomEmoji>,
    /// For mentions: who or what is mentioned (a click shows it).
    pub target: Option<Target>,
    /// Inside the message's `n`-th spoiler (`||…||`, from 0): hidden until
    /// clicked.
    pub spoiler: Option<usize>,
}

/// What a mention points to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    User(String),
    Role(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CustomEmoji {
    pub id: String,
    pub name: String,
    pub animated: bool,
}

impl Ctx<'_> {
    /// The message mentions us: by name, with @everyone/@here, or one of our
    /// roles.
    pub fn mentions_me(&self, m: &crate::discord::models::Message) -> bool {
        self.me.is_some_and(|me| {
            m.mention_everyone
                || m.mentions.iter().any(|u| u.id == me)
                || m.mention_roles.iter().any(|r| self.my_roles.contains(r))
        })
    }
}

/// Text with the tags replaced and spoilers hidden (`▒` for each
/// character): for one-line previews, notifications and the terminal.
pub fn render_content(s: &str, ctx: &Ctx) -> String {
    segments(s, ctx)
        .into_iter()
        .map(|seg| match seg.spoiler {
            Some(_) => seg
                .text
                .chars()
                .map(|c| if c == '\n' { c } else { '▒' })
                .collect(),
            None => seg.text,
        })
        .collect()
}

/// What a message about a call says, and whether we missed it.
pub fn call_note(m: &crate::discord::models::Message, me: Option<&str>) -> (String, bool) {
    let name = m.author.display_name();
    let call = m.call.as_ref();
    let ended = call.and_then(|c| c.ended_timestamp.as_deref()).and_then(parse_ts);
    let Some(ended) = ended else {
        return (
            tf!("{name} started a call.", "{name} ha avviato una chiamata."),
            false,
        );
    };
    let was_there = me == Some(m.author.id.as_str())
        || call.is_some_and(|c| c.participants.iter().any(|p| Some(p.as_str()) == me));
    if !was_there {
        return (tf!("Missed call from {name}", "Chiamata persa da {name}"), true);
    }
    let minutes = parse_ts(&m.timestamp).map_or(0, |start| (ended - start).num_minutes().max(0));
    let length = match (minutes / 60, minutes % 60) {
        (0, 0) => crate::i18n::t("less than a minute", "meno di un minuto").to_string(),
        (0, m) => format!("{m} min"),
        (h, m) => format!("{h} h {m} min"),
    };
    (
        tf!(
            "{name} started a call: {length}.",
            "{name} ha avviato una chiamata: {length}."
        ),
        false,
    )
}

/// Most spoilers counted in a message: beyond them `||` stays as text.
pub const MAX_SPOILERS: usize = 200;

/// The text in parts, each in a spoiler (its number) or not. As Discord: a
/// `||` with no closing one stays as text, and `||||` is not a spoiler.
pub fn spoiler_parts(s: &str) -> Vec<(&str, Option<usize>)> {
    let mut parts = Vec::new();
    let mut rest = s;
    let mut n = 0;
    while n < MAX_SPOILERS {
        let Some(open) = rest.find("||") else { break };
        let inner = &rest[open + 2..];
        let Some(close) = inner.find("||") else { break };
        if close == 0 {
            // `||||`: kept as text.
            parts.push((&rest[..open + 4], None));
            rest = &inner[2..];
            continue;
        }
        if open > 0 {
            parts.push((&rest[..open], None));
        }
        parts.push((&inner[..close], Some(n)));
        n += 1;
        rest = &inner[close + 2..];
    }
    if !rest.is_empty() {
        parts.push((rest, None));
    }
    parts
}

/// The spoiler a link is written in, if any: its preview is hidden too.
pub fn link_spoiler(content: &str, link: &str) -> Option<usize> {
    if link.is_empty() {
        return None;
    }
    spoiler_parts(content)
        .into_iter()
        .find_map(|(part, n)| n.filter(|_| part.contains(link)))
}

/// Splits the text into segments: plain text and tags made readable, each
/// marked with the spoiler it is in.
pub fn segments(s: &str, ctx: &Ctx) -> Vec<Segment> {
    let mut out = Vec::new();
    for (part, spoiler) in spoiler_parts(s) {
        let start = out.len();
        out.extend(tag_segments(part, ctx));
        for seg in &mut out[start..] {
            seg.spoiler = spoiler;
        }
    }
    out
}

/// Plain text and tags made readable (no spoilers).
fn tag_segments(s: &str, ctx: &Ctx) -> Vec<Segment> {
    let mut out: Vec<Segment> = Vec::new();
    let mut plain = String::new();
    let mut rest = s;
    while let Some(start) = rest.find('<') {
        plain.push_str(&rest[..start]);
        let tail = &rest[start..];
        match tail.find('>') {
            Some(end) if end <= 80 => {
                match replace_tag(&tail[1..end], ctx) {
                    Some(seg) => {
                        if !plain.is_empty() {
                            out.push(Segment {
                                text: std::mem::take(&mut plain),
                                kind: SegmentKind::Plain,
                                emoji: None,
                                target: None,
                                spoiler: None,
                            });
                        }
                        out.push(seg);
                    }
                    None => plain.push_str(&tail[..=end]),
                }
                rest = &tail[end + 1..];
            }
            _ => {
                plain.push('<');
                rest = &tail[1..];
            }
        }
    }
    plain.push_str(rest);
    if !plain.is_empty() {
        out.push(Segment {
            text: plain,
            kind: SegmentKind::Plain,
            emoji: None,
            target: None,
            spoiler: None,
        });
    }
    out
}

fn all_digits(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())
}

fn replace_tag(inner: &str, ctx: &Ctx) -> Option<Segment> {
    let seg = |text: String, kind| {
        Some(Segment {
            text,
            kind,
            emoji: None,
            target: None,
            spoiler: None,
        })
    };
    if let Some(id) = inner.strip_prefix("@&") {
        if !all_digits(id) {
            return None;
        }
        // As Discord: a role that is not (or no longer) in the server.
        let name = ctx
            .roles
            .iter()
            .find(|r| r.id == id)
            .map_or_else(|| t("unknown-role", "ruolo-sconosciuto"), |r| r.name.as_str());
        let mine = ctx.my_roles.iter().any(|r| r == id);
        return Some(Segment {
            text: format!("@{name}"),
            kind: SegmentKind::Mention(mine),
            emoji: None,
            target: Some(Target::Role(id.to_string())),
            spoiler: None,
        });
    }
    if let Some(id) = inner.strip_prefix('@') {
        let id = id.strip_prefix('!').unwrap_or(id);
        if !all_digits(id) {
            return None;
        }
        let name = ctx
            .users
            .get(id)
            .map_or_else(|| t("user", "utente"), User::display_name);
        return Some(Segment {
            text: format!("@{name}"),
            kind: SegmentKind::Mention(ctx.me == Some(id)),
            emoji: None,
            target: Some(Target::User(id.to_string())),
            spoiler: None,
        });
    }
    if let Some(id) = inner.strip_prefix('#') {
        if !all_digits(id) {
            return None;
        }
        let name = ctx
            .channels
            .get(id)
            .map_or_else(|| t("channel", "canale"), String::as_str);
        return seg(format!("#{name}"), SegmentKind::Channel);
    }
    if let Some(rest) = inner.strip_prefix("t:") {
        let secs: i64 = rest.split(':').next()?.parse().ok()?;
        let dt = DateTime::from_timestamp(secs, 0)?.with_timezone(&Local);
        let format = t("%Y-%m-%d %H:%M", "%d/%m/%Y %H:%M");
        return seg(dt.format(format).to_string(), SegmentKind::Time);
    }
    // Custom emojis: <:name:id> or <a:name:id> (animated)
    let animated = inner.starts_with("a:");
    let emoji = inner.strip_prefix("a:").or_else(|| inner.strip_prefix(':'))?;
    let (name, id) = emoji.rsplit_once(':')?;
    if all_digits(id) && !name.is_empty() {
        Some(Segment {
            text: format!(":{name}:"),
            kind: SegmentKind::Emoji,
            emoji: Some(CustomEmoji {
                id: id.to_string(),
                name: name.to_string(),
                animated,
            }),
            target: None,
            spoiler: None,
        })
    } else {
        None
    }
}

/// Custom emojis in a text (to download their images).
pub fn custom_emojis(s: &str) -> Vec<CustomEmoji> {
    if !s.contains('<') {
        return Vec::new();
    }
    let (users, channels) = (HashMap::new(), HashMap::new());
    let ctx = Ctx {
        users: &users,
        channels: &channels,
        me: None,
        roles: &[],
        my_roles: &[],
        guild_id: None,
    };
    segments(s, &ctx)
        .into_iter()
        .filter_map(|seg| seg.emoji)
        .collect()
}

/// Expands server emojis before sending, as Discord does.
///
/// `:name:` becomes `<:name:id>` if `name` is one of the given emojis (those of the channel's server). Code between
/// backticks and tags that are already complete stay as they were.
pub fn expand_custom_emojis(content: &str, emojis: &[GuildEmoji]) -> String {
    if emojis.is_empty() || !content.contains(':') {
        return content.to_string();
    }
    let find = |name: &str| {
        emojis
            .iter()
            .find(|e| e.name == name)
            .or_else(|| emojis.iter().find(|e| e.name.eq_ignore_ascii_case(name)))
    };
    let mut out = String::with_capacity(content.len());
    for (i, part) in content.split('`').enumerate() {
        if i > 0 {
            out.push('`');
        }
        // Odd parts are inside backticks: code, left alone.
        if i % 2 == 1 {
            out.push_str(part);
            continue;
        }
        let mut rest = part;
        while let Some(start) = rest.find(':') {
            let (before, tail) = rest.split_at(start);
            out.push_str(before);
            let name_len = tail[1..]
                .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == '~'))
                .unwrap_or(tail.len() - 1);
            let closed = tail[1 + name_len..].starts_with(':');
            let inside_tag = out.ends_with('<') || out.ends_with("<a");
            match find(&tail[1..=name_len]) {
                Some(e) if closed && name_len >= 2 && !inside_tag => {
                    let a = if e.animated { "a" } else { "" };
                    let _ = write!(out, "<{a}:{}:{}>", e.name, e.id);
                    rest = &tail[name_len + 2..];
                }
                _ => {
                    out.push(':');
                    rest = &tail[1..];
                }
            }
        }
        out.push_str(rest);
    }
    out
}

/// Initials for avatars: "Marco" → "M", "Rust Italia" → "RI".
pub fn initials(name: &str) -> String {
    let words: Vec<&str> = name
        .split_whitespace()
        .filter(|w| w.chars().any(char::is_alphanumeric))
        .collect();
    let pick = |w: &str| {
        w.chars()
            .find(|c| c.is_alphanumeric())
            .map(|c| c.to_uppercase().collect::<String>())
    };
    match words.as_slice() {
        [] => "?".into(),
        [one] => pick(one).unwrap_or_else(|| "?".into()),
        [first, second, ..] => format!(
            "{}{}",
            pick(first).unwrap_or_default(),
            pick(second).unwrap_or_default()
        ),
    }
}

/// A message timestamp (RFC 3339) in local time; `None` if malformed.
pub fn parse_ts(ts: &str) -> Option<DateTime<Local>> {
    DateTime::parse_from_rfc3339(ts)
        .ok()
        .map(|d| d.with_timezone(&Local))
}

/// The day between messages of different days: "23 November 2026".
pub fn day_label(day: NaiveDate) -> String {
    format!(
        "{} {} {}",
        day.day(),
        crate::i18n::month(crate::i18n::lang(), day.month()),
        day.year()
    )
}

/// The symbol before a channel name.
pub fn channel_symbol(k: u8) -> &'static str {
    match k {
        kind::GUILD_VOICE | kind::STAGE => "♪",
        kind::ANNOUNCEMENT => "»",
        kind::DM | kind::GROUP_DM => "@",
        kind::ANNOUNCEMENT_THREAD | kind::PUBLIC_THREAD | kind::PRIVATE_THREAD => "↳",
        _ => "#",
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn shared_time_and_channel_helpers() {
        assert!(parse_ts("2026-11-23T10:00:00+00:00").is_some());
        assert!(parse_ts("not a time").is_none());
        let day = NaiveDate::from_ymd_opt(2026, 11, 23).unwrap();
        assert!(day_label(day).starts_with("23 ") && day_label(day).ends_with(" 2026"));
        assert_eq!(channel_symbol(kind::GUILD_VOICE), "♪");
        assert_eq!(channel_symbol(kind::DM), "@");
        assert_eq!(channel_symbol(0), "#");
    }

    use super::*;

    #[test]
    fn spoilers_are_found_like_discord() {
        let parts = |s| spoiler_parts(s);
        assert_eq!(
            parts("a ||b|| c"),
            vec![("a ", None), ("b", Some(0)), (" c", None)]
        );
        assert_eq!(
            parts("||x|| and ||y||"),
            vec![("x", Some(0)), (" and ", None), ("y", Some(1))]
        );
        // Unclosed, empty, and nothing.
        assert_eq!(parts("a ||b"), vec![("a ||b", None)]);
        assert_eq!(parts("a |||| b"), vec![("a ||||", None), (" b", None)]);
        assert_eq!(parts(""), vec![]);
        // Bounded: a message full of pairs stops counting.
        let many = "||x||".repeat(MAX_SPOILERS + 10);
        let found = parts(&many).iter().filter(|(_, n)| n.is_some()).count();
        assert_eq!(found, MAX_SPOILERS);
        assert_eq!(
            parts(&many).iter().map(|(t, _)| t.len()).sum::<usize>(),
            MAX_SPOILERS + 10 * 5
        );
    }

    #[test]
    fn spoilers_are_hidden_in_plain_text() {
        let (users, channels) = (HashMap::new(), HashMap::new());
        let c = Ctx {
            users: &users,
            channels: &channels,
            me: None,
            roles: &[],
            my_roles: &[],
            guild_id: None,
        };
        assert_eq!(render_content("the end: ||he dies||!", &c), "the end: ▒▒▒▒▒▒▒!");
        assert_eq!(link_spoiler("a ||https://x.y/1|| b", "https://x.y/1"), Some(0));
        assert_eq!(link_spoiler("https://x.y/1 ||z||", "https://x.y/1"), None);
        assert_eq!(link_spoiler("||z||", ""), None);
        // Tags inside a spoiler belong to it.
        let segs = segments("||<#5> x|| y", &c);
        assert_eq!(segs.iter().filter(|s| s.spoiler == Some(0)).count(), 2);
        assert_eq!(
            segs.last().map(|s| (s.text.as_str(), s.spoiler)),
            Some((" y", None))
        );
    }

    #[test]
    fn tags_replaced() {
        let mut users = HashMap::new();
        users.insert(
            "1".to_string(),
            serde_json::from_str::<User>(r#"{"id":"1","username":"giulia","global_name":"Giulia"}"#).unwrap(),
        );
        let mut channels = HashMap::new();
        channels.insert("2".to_string(), "generale".to_string());
        let roles: Vec<Role> = serde_json::from_value(serde_json::json!([
            {"id": "9", "name": "moderatori"},
            {"id": "10", "name": "staff"}
        ]))
        .unwrap();
        let my_roles = vec!["10".to_string()];
        let c = Ctx {
            users: &users,
            channels: &channels,
            me: Some("1"),
            roles: &roles,
            my_roles: &my_roles,
            guild_id: Some("100"),
        };

        assert_eq!(render_content("ciao <@1> e <@!1>", &c), "ciao @Giulia e @Giulia");
        assert_eq!(render_content("vai in <#2>", &c), "vai in #generale");
        assert_eq!(
            render_content("bravo <:ferris:123> <a:party:456>", &c),
            "bravo :ferris: :party:"
        );
        assert_eq!(render_content("<@&9> attenzione", &c), "@moderatori attenzione");
        // A role not in the server (deleted, or another server's).
        assert_eq!(render_content("<@&11>", &c), "@unknown-role");
        // Highlighted only if it is one of our roles.
        assert_eq!(segments("<@&9>", &c)[0].kind, SegmentKind::Mention(false));
        assert_eq!(segments("<@&10>", &c)[0].kind, SegmentKind::Mention(true));
        assert_eq!(render_content("a < b e c > d <html>", &c), "a < b e c > d <html>");
        assert_eq!(render_content("<@99>", &c), "@user");

        let segs = segments("ciao <@1>!", &c);
        assert_eq!(segs.len(), 3);
        assert_eq!(segs[1].kind, SegmentKind::Mention(true));
        assert_eq!(segs[2].text, "!");
        assert_eq!(segs[1].target, Some(Target::User("1".into())));
        assert_eq!(segments("<@&9>", &c)[0].target, Some(Target::Role("9".into())));
        assert_eq!(segments("<#2>", &c)[0].target, None);
    }

    #[test]
    fn custom_emojis() {
        let users = HashMap::new();
        let channels = HashMap::new();
        let c = Ctx {
            users: &users,
            channels: &channels,
            me: None,
            roles: &[],
            my_roles: &[],
            guild_id: None,
        };
        let segs = segments("ok <a:party:456>", &c);
        assert_eq!(
            segs[1].emoji,
            Some(CustomEmoji {
                id: "456".into(),
                name: "party".into(),
                animated: true
            })
        );

        let emoji = |id: &str, name: &str, animated| GuildEmoji {
            id: id.into(),
            name: name.into(),
            animated,
            available: true,
            roles: vec![],
        };
        let server = [emoji("1", "ferris", false), emoji("2", "party_parrot", true)];
        assert_eq!(
            expand_custom_emojis("ciao :ferris: e :party_parrot:!", &server),
            "ciao <:ferris:1> e <a:party_parrot:2>!"
        );
        // Already complete, unknown, inside code or in times: unchanged.
        for same in ["<:ferris:1>", ":gatto:", "`:ferris:`", "ore 10:30:00", "a: b :"] {
            assert_eq!(expand_custom_emojis(same, &server), same);
        }
        assert_eq!(expand_custom_emojis("::ferris::", &server), ":<:ferris:1>:");
        assert_eq!(expand_custom_emojis(":ferris:", &[]), ":ferris:");
    }

    #[test]
    fn initials_of_names() {
        assert_eq!(initials("Marco"), "M");
        assert_eq!(initials("Rust Italia"), "RI");
        assert_eq!(initials("Homelab & Networking"), "HN");
        assert_eq!(initials("  "), "?");
    }

    #[test]
    fn calls_in_the_history() {
        let call = |author: &str, people: &[&str], end: Option<&str>| {
            let m: crate::discord::models::Message = serde_json::from_value(serde_json::json!({
                "id": "1", "channel_id": "2", "type": 3, "timestamp": "2026-12-29T10:00:00+00:00",
                "author": {"id": author, "username": "ada"},
                "call": {"participants": people, "ended_timestamp": end}
            }))
            .unwrap();
            call_note(&m, Some("900"))
        };
        let end = Some("2026-12-29T11:05:30+00:00");
        assert_eq!(call("1", &["1"], end), ("Missed call from ada".into(), true));
        assert_eq!(call("1", &["1", "900"], end).0, "ada started a call: 1 h 5 min.");
        // Ours, that nobody answered, is not a missed one; nor one still on.
        assert!(!call("900", &["900"], Some("2026-12-29T10:00:20+00:00")).1);
        assert_eq!(call("1", &["1"], None), ("ada started a call.".into(), false));
        // An end before the start, or unreadable.
        assert!(call("900", &[], Some("2020-01-01T00:00:00+00:00"))
            .0
            .contains("less than a minute"));
        assert_eq!(call("1", &[], Some("soon")).0, "ada started a call.");
    }
}
