//! Message text: Discord tags (`<@id>`, `<#id>`, `<:emoji:id>`, `<t:ts>`)
//! become readable text, split into segments to colour.
//! Used by both the GUI and the terminal.

use std::collections::HashMap;
use std::fmt::Write as _;

use chrono::{DateTime, Datelike, Local, NaiveDate};

use crate::discord::models::{kind, GuildEmoji, Role, User, PINNED};
use crate::i18n::t;
use crate::markdown::{blocks, BlockKind, Style, TextLink};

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
    pub style: Style,
    pub link: Option<TextLink>,
}

impl Segment {
    pub fn new(text: String, kind: SegmentKind) -> Self {
        Self {
            text,
            kind,
            emoji: None,
            target: None,
            spoiler: None,
            style: Style::default(),
            link: None,
        }
    }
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

/// The text without formatting marks, tags replaced and spoilers hidden (`▒`
/// for each character): for one-line previews, notifications and the
/// terminal, where a link's name is followed by its address.
pub fn render_content(s: &str, ctx: &Ctx) -> String {
    let mut out = String::new();
    for (i, block) in blocks(s, ctx).into_iter().enumerate() {
        if i > 0 {
            out.push('\n');
        }
        if block.quote {
            out.push_str("> ");
        }
        if let BlockKind::Item { level, sign } = &block.kind {
            let _ = write!(out, "{:1$}{sign} ", "", level * 2);
        }
        let mut segs = block.segments.into_iter().peekable();
        while let Some(seg) = segs.next() {
            if seg.spoiler.is_some() {
                out.extend(seg.text.chars().map(|c| if c == '\n' { c } else { '▒' }));
                continue;
            }
            out.push_str(&seg.text);
            let last = segs.peek().is_none_or(|next| next.link != seg.link);
            if let Some(link) = seg.link.filter(|l| l.named && last) {
                let _ = write!(out, " ({})", link.url);
            }
        }
    }
    out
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

/// What a message holds besides text and files, in words: for previews,
/// notifications and the terminal.
pub fn special_note(m: &crate::discord::models::Message, ctx: &Ctx) -> Option<String> {
    if let Some(f) = &m.forwarded {
        let text = special_note(f, ctx).unwrap_or_else(|| render_content(&f.content, ctx));
        return Some(tf!("Forwarded: {text}", "Inoltrato: {text}"));
    }
    if let Some(p) = &m.poll {
        return Some(tf!("Poll: {}", "Sondaggio: {}", p.question.text));
    }
    let pieces = crate::discord::components::texts(&m.components);
    if m.content.is_empty() && !pieces.is_empty() {
        return Some(render_content(&pieces.join("\n"), ctx));
    }
    if let Some(s) = m.sticker_items.first() {
        return Some(tf!("Sticker: {}", "Adesivo: {}", s.name));
    }
    m.attachments
        .iter()
        .any(crate::discord::models::Attachment::is_voice)
        .then(|| crate::i18n::t("Voice message", "Messaggio vocale").to_string())
}

/// What a message written by Discord says ("Ada joined the server."); `None`
/// for people's messages, calls and threads (shown in their own way), and
/// for the kinds Rico does not know.
pub fn system_note(m: &crate::discord::models::Message) -> Option<String> {
    let name = m.author.display_name();
    let other = || m.mentions.first().map_or("?", User::display_name);
    let content = m.content.trim();
    let level = |n: u8| {
        tf!(
            "{name} boosted the server, which reached level {n}!",
            "{name} ha potenziato il server, che ha raggiunto il livello {n}!"
        )
    };
    Some(match m.kind {
        1 => tf!(
            "{name} added {} to the group.",
            "{name} ha aggiunto {} al gruppo.",
            other()
        ),
        // Who leaves is removed by themselves.
        2 if m.mentions.first().is_none_or(|u| u.id == m.author.id) => {
            tf!("{name} left the group.", "{name} ha lasciato il gruppo.")
        }
        2 => tf!(
            "{name} removed {} from the group.",
            "{name} ha rimosso {} dal gruppo.",
            other()
        ),
        4 => tf!(
            "{name} changed the name to {content}.",
            "{name} ha cambiato il nome in {content}."
        ),
        5 => tf!(
            "{name} changed the picture of the group.",
            "{name} ha cambiato l'immagine del gruppo."
        ),
        PINNED => tf!("{name} pinned a message.", "{name} ha fissato un messaggio."),
        7 => tf!("{name} joined the server.", "Nuovo arrivo nel server: {name}."),
        8 => tf!("{name} boosted the server!", "{name} ha potenziato il server!"),
        n @ 9..=11 => level(n - 8),
        12 => tf!(
            "{name} follows {content} here: its announcements will show in this channel.",
            "{name} segue {content} da qui: i suoi annunci compariranno in questo canale."
        ),
        27 => tf!(
            "{name} started the stage: {content}",
            "{name} ha avviato lo stage: {content}"
        ),
        28 => tf!(
            "{name} ended the stage: {content}",
            "{name} ha chiuso lo stage: {content}"
        ),
        29 => tf!("{name} is now a speaker.", "{name} ora può parlare nello stage."),
        31 => tf!(
            "{name} changed the topic of the stage: {content}",
            "{name} ha cambiato l'argomento dello stage: {content}"
        ),
        46 => {
            let field = |name: &str| {
                let mut fields = m.embeds.iter().flat_map(|e| &e.fields);
                fields
                    .find(|f| f.name.as_deref() == Some(name))
                    .and_then(|f| f.value.clone())
            };
            let question = field("poll_question_text").unwrap_or_default();
            match field("victor_answer_text") {
                Some(winner) => tf!(
                    "The poll “{question}” is closed: {winner} won.",
                    "Il sondaggio “{question}” è concluso: ha vinto {winner}."
                ),
                None => tf!(
                    "The poll “{question}” is closed.",
                    "Il sondaggio “{question}” è concluso."
                ),
            }
        }
        _ => return None,
    })
}

fn all_digits(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())
}

/// What a tag (without `<` and `>`) becomes; `None` if it is not one.
pub(crate) fn replace_tag(inner: &str, ctx: &Ctx) -> Option<Segment> {
    let seg = |text: String, kind| Some(Segment::new(text, kind));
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
            target: Some(Target::Role(id.to_string())),
            ..Segment::new(format!("@{name}"), SegmentKind::Mention(mine))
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
            target: Some(Target::User(id.to_string())),
            ..Segment::new(format!("@{name}"), SegmentKind::Mention(ctx.me == Some(id)))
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
            emoji: Some(CustomEmoji {
                id: id.to_string(),
                name: name.to_string(),
                animated,
            }),
            ..Segment::new(format!(":{name}:"), SegmentKind::Emoji)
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
    blocks(s, &ctx)
        .into_iter()
        .flat_map(|b| b.segments)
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
        kind::FORUM | kind::MEDIA => "≡",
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

    /// The first block's segments.
    fn segments(s: &str, c: &Ctx) -> Vec<Segment> {
        blocks(s, c).remove(0).segments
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
        // No marks; a name does not hide where its link goes.
        assert_eq!(
            render_content(
                "# **a**\n> - `b`\n[c *d*](https://x.example/) ||[e](https://y.example/)||",
                &c
            ),
            "a\n> • b\nc d (https://x.example/) ▒"
        );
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
    fn what_a_message_holds_in_words() {
        use serde_json::json;

        let (users, channels) = (HashMap::new(), HashMap::new());
        let ctx = Ctx {
            users: &users,
            channels: &channels,
            me: None,
            roles: &[],
            my_roles: &[],
            guild_id: None,
        };
        let note = |more: serde_json::Value| {
            let mut m = serde_json::json!({"id": "1", "channel_id": "2", "author": {"id": "3"}});
            m.as_object_mut()
                .unwrap()
                .extend(more.as_object().unwrap().clone());
            let m = serde_json::from_value(m).unwrap();
            special_note(&m, &ctx).or_else(|| system_note(&m))
        };
        assert_eq!(
            note(json!({"poll": {"question": {"text": "When?"}}})).unwrap(),
            "Poll: When?"
        );
        assert_eq!(
            note(json!({"message_snapshots": [{"message": {"content": "**a** ||b||"}}]})).unwrap(),
            "Forwarded: a ▒"
        );
        let result = json!({"type": 46, "embeds": [{"type": "poll_result", "fields": [
            {"name": "poll_question_text", "value": "When?"}, {"name": "victor_answer_text", "value": "Friday"}
        ]}]});
        assert_eq!(note(result).unwrap(), "The poll “When?” is closed: Friday won.");
        assert_eq!(note(json!({"content": "x"})), None);
    }

    #[test]
    fn what_discord_writes() {
        let note = |kind: u8, content: &str, mentions: &[&str]| {
            let mentions: Vec<_> = mentions
                .iter()
                .map(|n| serde_json::json!({"id": n, "username": n}))
                .collect();
            system_note(
                &serde_json::from_value(serde_json::json!({
                    "id": "1", "channel_id": "2", "type": kind, "content": content,
                    "author": {"id": "ada", "username": "ada"}, "mentions": mentions
                }))
                .unwrap(),
            )
        };
        assert_eq!(note(1, "", &["bob"]).unwrap(), "ada added bob to the group.");
        assert_eq!(note(1, "", &[]).unwrap(), "ada added ? to the group.");
        assert_eq!(note(2, "", &["bob"]).unwrap(), "ada removed bob from the group.");
        assert_eq!(note(2, "", &["ada"]).unwrap(), "ada left the group.");
        assert_eq!(note(4, "ops", &[]).unwrap(), "ada changed the name to ops.");
        assert_eq!(note(7, "", &[]).unwrap(), "ada joined the server.");
        assert!(note(11, "", &[]).unwrap().ends_with("level 3!"));
        // People's messages, calls, threads, and kinds not known.
        for kind in [0, 3, 18, 19, 20, 21, 200] {
            assert_eq!(note(kind, "x", &[]), None);
        }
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
