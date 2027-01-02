//! Private groups: who is in them, and what we can do there.

use super::Store;
use crate::discord::models::{kind, Channel, RelationKind, User};
use crate::store::FriendsTab;

/// Most people in a group besides us (Discord's limit is 10 in all).
pub const MAX_OTHERS: usize = 9;

/// The others in a private conversation.
pub fn people(c: &Channel) -> impl Iterator<Item = &str> {
    // READY can send only the IDs.
    let ids = c.recipient_ids.iter().filter(|_| c.recipients.is_empty());
    c.recipients.iter().map(|u| &u.id).chain(ids).map(String::as_str)
}

impl Store {
    /// A private group we are in.
    pub fn group(&self, channel_id: &str) -> Option<&Channel> {
        self.dms
            .iter()
            .find(|c| c.id == channel_id && c.kind == kind::GROUP_DM)
    }

    pub fn owns_group(&self, channel_id: &str) -> bool {
        self.group(channel_id)
            .is_some_and(|c| c.owner_id.is_some() && c.owner_id.as_deref() == self.me_id())
    }

    /// Someone came into a group or went out of it. Us: the group goes away
    /// with its own event.
    pub fn group_person(&mut self, channel_id: &str, user: User, add: bool) {
        let Some(c) = self
            .dms
            .iter_mut()
            .find(|c| c.id == channel_id && c.kind == kind::GROUP_DM)
        else {
            return;
        };
        c.recipients.retain(|u| u.id != user.id);
        c.recipient_ids.retain(|id| *id != user.id);
        if !add || c.recipients.len() + c.recipient_ids.len() >= MAX_OTHERS {
            return;
        }
        // Whichever of the two lists is in use.
        if c.recipients.is_empty() {
            c.recipient_ids.push(user.id.clone());
        } else {
            c.recipients.push(user.clone());
        }
        self.users.insert(user.id.clone(), user);
    }

    /// Friends who can be put in a group (`None`: a new one), by name.
    pub fn friends_to_add(&self, channel_id: Option<&str>) -> Vec<&str> {
        let inside: Vec<&str> = channel_id
            .and_then(|c| self.group(c))
            .map(|c| people(c).collect())
            .unwrap_or_default();
        let mut friends = self.friends_in(FriendsTab::All);
        friends.retain(|id| !inside.contains(id));
        friends
    }

    /// How many more people a group can take.
    pub fn group_room(&self, channel_id: Option<&str>) -> usize {
        let inside = channel_id
            .and_then(|c| self.group(c))
            .map_or(0, |c| people(c).count());
        MAX_OTHERS.saturating_sub(inside)
    }

    pub fn is_friend(&self, user_id: &str) -> bool {
        self.relation(user_id) == Some(RelationKind::Friend)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn user(id: &str) -> User {
        serde_json::from_value(serde_json::json!({"id": id, "username": format!("u{id}")})).unwrap()
    }

    #[test]
    fn people_of_a_group() {
        let mut s = Store::demo();
        let inside =
            |s: &Store| -> Vec<String> { people(s.group("5002").unwrap()).map(str::to_string).collect() };
        assert_eq!(inside(&s), ["901", "902"]);
        assert_eq!(s.friends_to_add(Some("5002")), ["903"]);
        assert_eq!(s.friends_to_add(None).len(), 3);
        s.group_person("5002", user("903"), true);
        s.group_person("5002", user("903"), true);
        assert_eq!(inside(&s), ["901", "902", "903"]);
        assert_eq!(s.group_room(Some("5002")), MAX_OTHERS - 3);
        s.group_person("5002", user("901"), false);
        assert_eq!(inside(&s), ["902", "903"]);
        // Bounded, and only for groups.
        for n in 0..50 {
            s.group_person("5002", user(&(2000 + n).to_string()), true);
        }
        assert_eq!(inside(&s).len(), MAX_OTHERS);
        s.group_person("5001", user("903"), true);
        assert!(s.group("5001").is_none() && !s.owns_group("5001"));
        assert!(s.owns_group("5002"));
    }

    #[test]
    fn nicknames_and_hidden_people() {
        let mut s = Store::demo();
        let rel = |json: serde_json::Value| serde_json::from_value(json).unwrap();
        let giulia = s.users["901"].clone();
        s.upsert_relationship(rel(
            serde_json::json!({"id": "901", "type": 1, "nickname": "Giu"}),
        ));
        assert_eq!(s.name_in(None, &giulia), "Giu");
        assert_eq!(s.channel_label("5001"), "@Giu");
        // In a server her name there.
        assert_eq!(s.name_in(Some("100"), &giulia), "Giulia");
        // Not said: kept. `null`: taken away.
        s.upsert_relationship(rel(serde_json::json!({"id": "901", "type": 1})));
        assert_eq!(s.nickname("901"), Some("Giu"));
        s.upsert_relationship(rel(serde_json::json!({"id": "901", "type": 1, "nickname": null})));
        assert_eq!(s.nickname("901"), None);

        // Blocked: no notification, no unread mark.
        assert!(s.is_hidden("906") && !s.is_hidden("901"));
        let from = |who: &str, id: &str| -> crate::discord::models::Message {
            serde_json::from_value(serde_json::json!({
                "id": id, "channel_id": "2001", "author": {"id": who, "username": "x"}, "mentions": [{"id": "900"}]
            }))
            .unwrap()
        };
        assert!(s.should_notify(&from("901", "99001")) && !s.should_notify(&from("906", "99002")));
        s.unread.remove("2001");
        s.insert_message(from("906", "99002"));
        assert!(!s.unread.contains("2001") && s.mentions("2001") == 0);
        // Ignored, friend or not, and then no longer.
        s.upsert_relationship(rel(
            serde_json::json!({"id": "777", "type": 0, "user_ignored": true}),
        ));
        s.upsert_relationship(rel(
            serde_json::json!({"id": "901", "type": 1, "user_ignored": true}),
        ));
        assert!(s.is_hidden("777") && s.is_hidden("901") && s.is_friend("901"));
        s.upsert_relationship(rel(
            serde_json::json!({"id": "901", "type": 1, "user_ignored": false}),
        ));
        s.remove_relationship("777");
        assert!(!s.is_hidden("777") && !s.is_hidden("901"));
    }
}
