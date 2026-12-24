//! The member lists on the right, one per server on screen and the others
//! Discord keeps up to date.
//!
//! Channels with the same visibility share a list. Once we have asked one,
//! Discord goes on sending its changes even while another channel of the
//! server is open, and does not send it whole again when we go back to it:
//! so it is kept here.

use super::Store;
use crate::discord::member_list::{list_id, ListOp, MemberList, MemberListUpdate};
use crate::permissions::{Base, VIEW_CHANNEL};

/// Lists kept per server besides the one on screen.
const MAX_KEPT: usize = 8;

impl Store {
    /// The channel whose members are wanted is this one (not a thread): its
    /// list is shown at once if we have it, otherwise when it arrives.
    pub fn want_member_list(&mut self, guild_id: &str, channel_id: &str) {
        let Some(id) = self.member_list_id(guild_id, channel_id) else {
            return;
        };
        if let Some(kept) = self.kept_lists.get_mut(guild_id) {
            if let Some(i) = kept.iter().position(|l| l.id == id) {
                let list = kept.swap_remove(i);
                self.show_list(list);
            }
        }
        self.wanted_list = Some((guild_id.to_string(), id));
    }

    /// The ID Discord gives to a channel's list.
    fn member_list_id(&self, guild_id: &str, channel_id: &str) -> Option<String> {
        let g = self.guild(guild_id)?;
        let c = g.channels.iter().find(|c| c.id == channel_id)?;
        let roles: Vec<(&str, u64)> = g.roles.iter().map(|r| (r.id.as_str(), r.permissions)).collect();
        let everyone = Base::new(guild_id, "", false, &roles, &[], false);
        let open = everyone.in_channel(&c.permission_overwrites) & VIEW_CHANNEL != 0;
        Some(list_id(open, &c.permission_overwrites))
    }

    /// Puts a list on screen; the one that was there is kept, if it still
    /// has rows (Discord empties those it no longer updates).
    fn show_list(&mut self, list: MemberList) {
        let guild_id = list.guild_id.clone();
        if let Some(old) = self.member_lists.insert(guild_id.clone(), list) {
            self.keep_list(&guild_id, old);
        }
    }

    fn keep_list(&mut self, guild_id: &str, list: MemberList) {
        let kept = self.kept_lists.entry(guild_id.to_string()).or_default();
        kept.retain(|l| l.id != list.id && !l.rows.is_empty());
        if !list.rows.is_empty() && kept.len() < MAX_KEPT {
            kept.push(list);
        }
    }

    /// Rows of a member list from the gateway: only for a server we know.
    pub fn apply_member_list(&mut self, u: MemberListUpdate) {
        let guild_id = u.guild_id.clone();
        if self.guild(&guild_id).is_none() {
            return;
        }
        let wanted = self
            .wanted_list
            .as_ref()
            .filter(|(g, _)| *g == guild_id)
            .map(|(_, id)| id.clone());
        // Kinds of change only, never who is in the list.
        let kinds: Vec<_> = u.ops.iter().map(ListOp::kind).collect();
        let id = u.id.clone();
        let mut seen = Vec::new();
        let remember = |user, member| seen.push((user, member));

        let kept = self
            .kept_lists
            .get_mut(&guild_id)
            .and_then(|k| k.iter_mut().find(|l| l.id == id));
        let shown = self.member_lists.get_mut(&guild_id).filter(|l| l.id == id);
        if let Some(list) = shown.or(kept) {
            list.apply(u, remember);
        } else if u.ops.iter().any(|op| matches!(op, ListOp::Sync { .. })) {
            // A list always starts with a sync: anything else is about one
            // we do not have.
            let mut list = MemberList::new(&guild_id, &id);
            list.apply(u, remember);
            // It may be of a channel already left: then the right one stays.
            let right_one = |l: &MemberList| wanted.as_deref() == Some(l.id.as_str());
            if self.member_lists.get(&guild_id).is_some_and(right_one) {
                self.keep_list(&guild_id, list);
            } else {
                self.show_list(list);
            }
        }
        for (user, member) in seen {
            self.users.insert(user.id.clone(), user);
            self.remember_member(&guild_id, member);
        }
        tracing::debug!(
            "member list {id:?} {kinds:?}: wanted {wanted:?}, shown {:?} with {} rows",
            self.member_lists.get(&guild_id).map(|l| l.id.as_str()),
            self.member_lists.get(&guild_id).map_or(0, |l| l.known().count()),
        );
    }

    pub(super) fn forget_member_lists(&mut self, guild_id: &str) {
        self.member_lists.remove(guild_id);
        self.kept_lists.remove(guild_id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn update(id: &str, op: &serde_json::Value) -> MemberListUpdate {
        serde_json::from_value(json!({"guild_id": "100", "id": id, "ops": [op]})).unwrap()
    }

    fn member(user: &str) -> serde_json::Value {
        json!({"member": {"user": {"id": user, "username": user}, "roles": [], "presence": {"status": "online"}}})
    }

    fn sync(id: &str, user: &str) -> MemberListUpdate {
        update(
            id,
            &json!({"op": "SYNC", "range": [0, 0], "items": [member(user)]}),
        )
    }

    fn shown(s: &Store) -> (String, usize) {
        let l = &s.member_lists["100"];
        (l.id.clone(), l.known().count())
    }

    /// `1001` is open to everyone, `1003` only to a role.
    fn store() -> (Store, String) {
        let mut s = Store::demo();
        s.forget_member_lists("100");
        let g = s.guilds.iter_mut().find(|g| g.id == "100").unwrap();
        for c in &mut g.channels {
            c.permission_overwrites = match c.id.as_str() {
                "1003" => serde_json::from_value(json!([
                    {"id": "100", "type": 0, "allow": "0", "deny": "1024"},
                    {"id": "7", "type": 0, "allow": "1024", "deny": "0"}
                ]))
                .unwrap(),
                _ => Vec::new(),
            };
        }
        let private = s.member_list_id("100", "1003").unwrap();
        assert_eq!(s.member_list_id("100", "1001").as_deref(), Some("everyone"));
        assert_ne!(private, "everyone");
        (s, private)
    }

    #[test]
    fn going_back_to_a_channel_shows_its_list_without_a_new_sync() {
        // As seen on Discord in a big server (2026-12-24).
        let (mut s, private) = store();
        s.want_member_list("100", "1001");
        s.apply_member_list(sync("everyone", "901"));
        assert_eq!(shown(&s), ("everyone".into(), 1));
        s.want_member_list("100", "1003");
        s.apply_member_list(sync(&private, "902"));
        assert_eq!(shown(&s), (private.clone(), 1));
        // Changes to the first list go on arriving: they touch only it.
        s.apply_member_list(update(
            "everyone",
            &json!({"op": "INSERT", "index": 1, "item": member("903")}),
        ));
        assert_eq!(shown(&s), (private.clone(), 1), "the list on screen changed");
        // Back: no sync comes, only the end of the list left.
        s.want_member_list("100", "1001");
        s.apply_member_list(update(&private, &json!({"op": "INVALIDATE", "range": [0, 99]})));
        assert_eq!(shown(&s), ("everyone".into(), 2), "no members to show");
    }

    #[test]
    fn late_lists_never_take_the_place_of_the_right_one() {
        let (mut s, private) = store();
        s.want_member_list("100", "1001");
        // Something about a list we do not have, before ours.
        s.apply_member_list(update(&private, &json!({"op": "DELETE", "index": 0})));
        assert!(!s.member_lists.contains_key("100"));
        s.apply_member_list(sync("everyone", "901"));
        // The one of a channel opened and left at once arrives now.
        s.apply_member_list(sync(&private, "902"));
        assert_eq!(shown(&s), ("everyone".into(), 1));
        // It is there when we go to that channel, with no wait.
        s.want_member_list("100", "1003");
        assert_eq!(shown(&s), (private, 1));
        // However many lists arrive, few are kept.
        for i in 0..50 {
            s.apply_member_list(sync(&i.to_string(), "901"));
        }
        assert!(s.kept_lists["100"].len() <= MAX_KEPT);
        s.forget_member_lists("100");
        assert!(!s.member_lists.contains_key("100") && !s.kept_lists.contains_key("100"));
    }
}
