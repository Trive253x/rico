//! Who and what can be tagged with `@` in a channel: the list shown while
//! typing a tag, as on Discord (people, then roles, then `@everyone` and
//! `@here`).

use super::Store;
use crate::permissions;

/// At most this many rows in the list, as on Discord.
pub const MAX_CANDIDATES: usize = 10;

/// What a row of the list tags.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Tagged {
    User(String),
    /// A role, with its colour (0 = none).
    Role(String, u32),
    /// `everyone` or `here`.
    Everyone(&'static str),
}

/// A row of the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Candidate {
    pub tagged: Tagged,
    /// Shown in bold and written in the message as `@name`.
    pub name: String,
    /// Shown after it, smaller: the account name of a person.
    pub detail: String,
}

impl Candidate {
    /// What the message box shows: `@name`.
    pub fn written(&self) -> String {
        format!("@{}", self.name)
    }

    /// What is sent to Discord in its place.
    pub fn token(&self) -> String {
        match &self.tagged {
            Tagged::User(id) => format!("<@{id}>"),
            Tagged::Role(id, _) => format!("<@&{id}>"),
            Tagged::Everyone(w) => format!("@{w}"),
        }
    }
}

/// How well `query` (lowercase) matches the names: 0 = start of a name,
/// 1 = inside one, `None` = not at all. An empty query matches everything.
fn rank(query: &str, names: &[&str]) -> Option<u8> {
    let names = names.iter().filter(|n| !n.is_empty()).map(|n| n.to_lowercase());
    let mut best = None;
    for n in names {
        if n.starts_with(query) {
            return Some(0);
        }
        if n.contains(query) {
            best = Some(1);
        }
    }
    best
}

impl Store {
    /// Rows for `@query` in a channel. People are those the client knows in
    /// the server (members seen in messages, in the member list or found by
    /// a search), or the recipients of a DM.
    pub fn mention_candidates(&self, channel_id: &str, query: &str) -> Vec<Candidate> {
        let q = query.to_lowercase();
        let guild = self.channel_guild.get(channel_id).cloned();
        let mut people: Vec<(u8, String, Candidate)> = Vec::new();
        let mut push = |id: &str, name: String, detail: String, names: &[&str]| {
            if let Some(r) = rank(&q, names) {
                people.push((
                    r,
                    name.to_lowercase(),
                    Candidate {
                        tagged: Tagged::User(id.to_string()),
                        name,
                        detail,
                    },
                ));
            }
        };
        if let Some(g) = &guild {
            for ((mg, uid), m) in &self.members {
                if mg != g {
                    continue;
                }
                let Some(user) = self.users.get(uid) else { continue };
                let nick = m.nick.as_deref().unwrap_or_default();
                let name = self.name_in(Some(g), user);
                let names = [
                    nick,
                    user.global_name.as_deref().unwrap_or_default(),
                    &user.username,
                ];
                push(uid, name, user.username.clone(), &names);
            }
        } else {
            let dm = self.dms.iter().find(|c| c.id == channel_id);
            let mut users: Vec<_> = dm.map(|c| c.recipients.iter().collect()).unwrap_or_default();
            if let Some(me) = &self.me {
                users.push(me);
            }
            for user in users {
                let names = [user.global_name.as_deref().unwrap_or_default(), &user.username];
                push(
                    &user.id,
                    user.display_name().to_string(),
                    user.username.clone(),
                    &names,
                );
            }
        }
        people.sort_by(|a, b| (a.0, &a.1).cmp(&(b.0, &b.1)));
        let mut out: Vec<Candidate> = people.into_iter().map(|p| p.2).collect();

        if let Some(g) = guild.as_deref().and_then(|g| self.guild(g)) {
            let everyone = self.can(channel_id, permissions::MENTION_EVERYONE);
            let mut roles: Vec<_> = g
                .roles
                .iter()
                .filter(|r| r.id != g.id && (r.mentionable || everyone))
                .filter_map(|r| Some((rank(&q, &[&r.name])?, r)))
                .collect();
            roles.sort_by_key(|(rank, r)| (*rank, std::cmp::Reverse(r.position)));
            out.extend(roles.into_iter().map(|(_, r)| Candidate {
                tagged: Tagged::Role(r.id.clone(), r.color),
                name: r.name.clone(),
                detail: String::new(),
            }));
            if everyone {
                for w in ["everyone", "here"] {
                    if rank(&q, &[w]).is_some() {
                        out.push(Candidate {
                            tagged: Tagged::Everyone(w),
                            name: w.to_string(),
                            detail: String::new(),
                        });
                    }
                }
            }
        }
        out.truncate(MAX_CANDIDATES);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn people_then_roles_then_everyone() {
        let store = Store::demo();
        let all = store.mention_candidates("1001", "");
        assert!(!all.is_empty() && all.len() <= MAX_CANDIDATES);
        let first_role = all.iter().position(|c| matches!(c.tagged, Tagged::Role(..)));
        let last_user = all.iter().rposition(|c| matches!(c.tagged, Tagged::User(_)));
        if let (Some(r), Some(u)) = (first_role, last_user) {
            assert!(u < r);
        }
        // The nickname is found and written; the account name comes after it.
        let marco = store.mention_candidates("1001", "marco");
        let c = marco.first().unwrap();
        assert_eq!(c.name, "Marco (ops)");
        assert_eq!(c.written(), "@Marco (ops)");
        assert_eq!(c.token(), "<@902>");
        // Roles: the server's @everyone role is never in the list.
        let roles = store.mention_candidates("1001", "contrib");
        assert!(roles.iter().any(|c| c.token() == "<@&6>"));
        assert!(!store
            .mention_candidates("1001", "every")
            .iter()
            .any(|c| c.tagged == Tagged::Role("100".into(), 0)));
        assert!(store.mention_candidates("1001", "zzzz-nobody").is_empty());
    }

    #[test]
    fn ranks() {
        assert_eq!(rank("ma", &["Marco"]), Some(0)); // names in any case
        assert_eq!(rank("ma", &["marco"]), Some(0));
        assert_eq!(rank("rc", &["", "marco"]), Some(1));
        assert_eq!(rank("", &["x"]), Some(0));
        assert_eq!(rank("x", &[""]), None);
    }
}
