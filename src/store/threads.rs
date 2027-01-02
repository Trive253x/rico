//! Threads: discussions inside a text channel of a server. Each one is a
//! channel of its own for messages and read positions, but takes its
//! permissions, notifications and place in the list from its parent.

use super::{ChannelRow, Store};
use crate::discord::models::{
    cmp_snowflake, kind, Channel, Membership, ThreadList, ThreadMembersUpdate, POST_PINNED,
};
use crate::permissions::{self, Base};

/// Archived threads kept per server: the oldest go away first.
const MAX_ARCHIVED: usize = 200;

/// Our permissions in a thread, from those in its parent channel.
fn in_thread(parent: u64, t: &Channel) -> u64 {
    use permissions::{ADD_REACTIONS, MANAGE_THREADS, SEND_MESSAGES, SEND_MESSAGES_IN_THREADS, VIEW_CHANNEL};
    if parent & VIEW_CHANNEL == 0 {
        return 0;
    }
    let manager = parent & MANAGE_THREADS != 0;
    // Private: only who was added, and the moderators.
    if t.kind == kind::PRIVATE_THREAD && !t.joined() && !manager {
        return 0;
    }
    let mut bits = parent & !SEND_MESSAGES;
    if parent & SEND_MESSAGES_IN_THREADS != 0 {
        bits |= SEND_MESSAGES;
    }
    // Without its state we do not know if it is locked: only reading.
    let locked = t.thread_metadata.as_ref().is_none_or(|m| m.locked);
    if locked && !manager {
        bits &= !SEND_MESSAGES;
    }
    if !active(t) {
        bits &= !ADD_REACTIONS;
    }
    bits
}

/// Not archived, as far as we know: without its state, no.
fn active(t: &Channel) -> bool {
    t.thread_metadata.as_ref().is_some_and(|m| !m.archived)
}

impl Store {
    /// Messages can be changed and reactions added or removed: everywhere
    /// but in an archived thread.
    pub fn is_active(&self, channel_id: &str) -> bool {
        self.thread(channel_id).is_none_or(active)
    }

    pub fn thread(&self, id: &str) -> Option<&Channel> {
        self.guild_of(id)?.threads.iter().find(|t| t.id == id)
    }

    fn thread_mut(&mut self, id: &str) -> Option<&mut Channel> {
        let guild = self.channel_guild.get(id)?;
        let g = self.guilds.iter_mut().find(|g| &g.id == guild)?;
        g.threads.iter_mut().find(|t| t.id == id)
    }

    /// A forum: a channel with only posts (threads).
    pub fn forum(&self, id: &str) -> Option<&Channel> {
        self.guild_of(id)?
            .channels
            .iter()
            .find(|c| c.id == id && c.is_forum())
    }

    /// The posts we know of a forum that have `tag`, those kept at the top
    /// first, then the latest active or the newest.
    pub fn posts(&self, forum: &str, tag: Option<&str>, by_creation: bool) -> Vec<&Channel> {
        let Some(g) = self.guild_of(forum) else {
            return Vec::new();
        };
        let mut list: Vec<&Channel> = g
            .threads
            .iter()
            .filter(|t| t.parent_id.as_deref() == Some(forum))
            .filter(|t| tag.is_none_or(|tag| t.applied_tags.iter().any(|x| x == tag)))
            .filter(|t| self.can(&t.id, permissions::VIEW_CHANNEL))
            .collect();
        list.sort_by_cached_key(|t| {
            let last = t.last_message_id.as_ref().filter(|_| !by_creation);
            let last = last.unwrap_or(&t.id).clone();
            std::cmp::Reverse((t.flags & POST_PINNED != 0, last.len(), last))
        });
        list
    }

    /// We can start a thread in the channel, from a message or not.
    pub fn can_start_thread(&self, channel_id: &str, private: bool) -> bool {
        let channel = self
            .guild_of(channel_id)
            .and_then(|g| g.channels.iter().find(|c| c.id == channel_id));
        let create = if private {
            permissions::CREATE_PRIVATE_THREADS
        } else {
            permissions::CREATE_PUBLIC_THREADS
        };
        channel.is_some_and(|c| c.kind == kind::GUILD_TEXT || (c.kind == kind::ANNOUNCEMENT && !private))
            && self.can(channel_id, permissions::VIEW_CHANNEL | create)
    }

    /// We can write a new post in the forum.
    pub fn can_post(&self, forum: &str) -> bool {
        self.forum(forum).is_some() && self.can(forum, permissions::VIEW_CHANNEL | permissions::SEND_MESSAGES)
    }

    /// We moderate the threads of the channel `id` is or is in.
    pub fn manages_threads(&self, id: &str) -> bool {
        self.can(id, permissions::VIEW_CHANNEL | permissions::MANAGE_THREADS)
    }

    /// We can rename the thread and archive it: who started it, until it is
    /// locked, and the moderators.
    pub fn can_change_thread(&self, id: &str) -> bool {
        self.thread(id).is_some_and(|t| {
            let ours = t.owner_id.is_some() && t.owner_id.as_deref() == self.me_id();
            let open = t.thread_metadata.as_ref().is_some_and(|m| !m.locked);
            self.manages_threads(id) || (ours && open && self.can(id, permissions::VIEW_CHANNEL))
        })
    }

    /// The channel a thread is in; for any other channel, itself.
    pub fn parent_channel<'a>(&'a self, id: &'a str) -> &'a str {
        self.thread(id).and_then(|t| t.parent_id.as_deref()).unwrap_or(id)
    }

    /// New messages of the channel are for us: every channel, but only the
    /// threads we joined.
    pub(super) fn follows(&self, channel_id: &str) -> bool {
        self.thread(channel_id).is_none_or(Channel::joined)
    }

    /// Our permissions in a thread. Nothing if its parent is not known.
    pub(super) fn thread_permissions(&self, base: &Base, t: &Channel) -> u64 {
        let parent = self
            .guild_of(&t.id)
            .and_then(|g| g.channels.iter().find(|c| Some(&c.id) == t.parent_id.as_ref()));
        parent.map_or(0, |p| in_thread(base.in_channel(&p.permission_overwrites), t))
    }

    /// Threads of a channel that are not archived, the latest active first.
    pub fn active_threads(&self, parent: &str) -> Vec<&Channel> {
        let Some(g) = self.guild_of(parent) else {
            return Vec::new();
        };
        let mut list: Vec<&Channel> = g
            .threads
            .iter()
            .filter(|t| t.parent_id.as_deref() == Some(parent) && !t.archived())
            .filter(|t| self.can(&t.id, permissions::VIEW_CHANNEL))
            .collect();
        let last = |t: &Channel| t.last_message_id.clone().unwrap_or_else(|| t.id.clone());
        list.sort_by_cached_key(|t| {
            let l = last(t);
            std::cmp::Reverse((l.len(), l))
        });
        list
    }

    /// The threads of each channel under it in the list, as on Discord: the
    /// ones we joined, and the one that is open.
    pub(super) fn with_threads(&self, rows: Vec<ChannelRow>, threads: &[Channel]) -> Vec<ChannelRow> {
        let mut shown: Vec<&Channel> = threads
            .iter()
            .filter(|t| (t.joined() && !t.archived()) || self.current.as_ref() == Some(&t.id))
            .filter(|t| self.can(&t.id, permissions::VIEW_CHANNEL))
            .collect();
        if shown.is_empty() {
            return rows;
        }
        shown.sort_by(|a, b| cmp_snowflake(&a.id, &b.id));
        let mut out = Vec::with_capacity(rows.len() + shown.len());
        for row in rows {
            let parent = match &row {
                ChannelRow::Channel { id, .. } => Some(id.clone()),
                ChannelRow::Category(..) => None,
            };
            out.push(row);
            let here = shown.iter().filter(|t| parent.is_some() && t.parent_id == parent);
            out.extend(here.map(|t| ChannelRow::Channel {
                id: t.id.clone(),
                name: t.name.clone().unwrap_or_default(),
                kind: t.kind,
                selectable: true,
            }));
        }
        out
    }

    /// A thread was created or changed, or came with a message, a list or a
    /// search. `guild_id`: the server it was received for.
    pub fn upsert_thread(&mut self, mut t: Channel, guild_id: &str) {
        let Some(g) = self.guilds.iter_mut().find(|g| g.id == guild_id) else {
            return;
        };
        // Only a real thread of a channel of this server: it must not take
        // the place of a channel.
        if !t.is_thread()
            || !crate::media::valid_id(&t.id)
            || g.channels.iter().any(|c| c.id == t.id)
            || !g.channels.iter().any(|c| Some(&c.id) == t.parent_id.as_ref())
            || self.channel_guild.get(&t.id).is_some_and(|x| x != guild_id)
        {
            return;
        }
        t.guild_id = Some(guild_id.to_string());
        self.channel_guild.insert(t.id.clone(), guild_id.to_string());
        if let Some(n) = &t.name {
            self.channel_names.insert(t.id.clone(), n.clone());
        }
        match g.threads.iter_mut().find(|x| x.id == t.id) {
            Some(slot) => {
                // Updates do not say again that we are in it.
                t.member = t.member.or(slot.member);
                t.last_message_id = t.last_message_id.take().or_else(|| slot.last_message_id.take());
                t.thread_metadata = t.thread_metadata.take().or_else(|| slot.thread_metadata.take());
                *slot = t;
            }
            None => g.threads.push(t),
        }
        let archived = g.threads.iter().filter(|t| t.archived()).count();
        if archived > MAX_ARCHIVED {
            let current = self.current.as_deref();
            let oldest = g
                .threads
                .iter()
                .filter(|t| t.archived() && Some(t.id.as_str()) != current)
                .min_by(|a, b| cmp_snowflake(&a.id, &b.id))
                .map(|t| t.id.clone());
            if let Some(id) = oldest {
                self.forget_thread(&id);
            }
        }
    }

    pub(super) fn forget_thread(&mut self, id: &str) {
        // No mention left behind in the totals.
        self.mark_read(id, None);
        if let Some(g) = self.channel_guild.remove(id) {
            if let Some(g) = self.guilds.iter_mut().find(|x| x.id == g) {
                g.threads.retain(|t| t.id != id);
            }
        }
        self.channel_names.remove(id);
        self.drop_history(id);
    }

    /// Threads from a list or a search, with those we are in.
    pub fn add_threads(&mut self, guild_id: &str, list: ThreadList) {
        for mut t in list.threads {
            let ours = list
                .members
                .iter()
                .find(|m| m.id.as_deref() == Some(t.id.as_str()));
            t.member = t.member.or_else(|| {
                ours.map(|m| Membership {
                    flags: m.flags.unwrap_or_default(),
                })
            });
            self.upsert_thread(t, guild_id);
        }
    }

    /// `THREAD_LIST_SYNC`: all the active threads of some channels (or of the
    /// whole server). The ones we had there and are not in it are no longer
    /// active.
    pub fn sync_threads(&mut self, list: ThreadList) {
        let Some(guild_id) = list.guild_id.clone() else {
            return;
        };
        let gone: Vec<String> = self
            .guild(&guild_id)
            .map(|g| {
                g.threads
                    .iter()
                    .filter(|t| !t.archived() && self.current.as_ref() != Some(&t.id))
                    .filter(|t| {
                        list.channel_ids
                            .as_ref()
                            .is_none_or(|c| t.parent_id.as_ref().is_some_and(|p| c.contains(p)))
                    })
                    .filter(|t| !list.threads.iter().any(|x| x.id == t.id))
                    .map(|t| t.id.clone())
                    .collect()
            })
            .unwrap_or_default();
        for id in gone {
            self.forget_thread(&id);
        }
        self.add_threads(&guild_id, list);
    }

    /// We joined or left a thread.
    pub fn set_joined(&mut self, thread_id: &str, joined: bool) {
        let flags = self.thread(thread_id).and_then(|t| t.member).map(|m| m.flags);
        self.set_member(thread_id, joined.then(|| flags.unwrap_or_default()));
    }

    /// Our membership of a thread, with its flags.
    pub fn set_member(&mut self, thread_id: &str, flags: Option<u64>) {
        if let Some(t) = self.thread_mut(thread_id) {
            t.member = flags.map(|flags| Membership { flags });
        }
        if flags.is_none() {
            self.unread.remove(thread_id);
        }
    }

    /// `THREAD_MEMBERS_UPDATE`: only what concerns us (`true` if it did).
    pub fn thread_members(&mut self, u: &ThreadMembersUpdate) -> bool {
        let Some(me) = self.me_id() else { return false };
        let added = u.added_members.iter().any(|m| m.user_id.as_deref() == Some(me));
        let removed = u.removed_member_ids.iter().any(|m| m == me);
        if added || removed {
            self.set_joined(&u.id, added);
        }
        added || removed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::discord::models::Ready;
    use serde_json::json;

    fn thread(id: &str, kind: u8, parent: &str, more: &serde_json::Value) -> Channel {
        let mut v = json!({"id": id, "type": kind, "parent_id": parent, "name": format!("t{id}"),
            "thread_metadata": {"archived": false, "locked": false}});
        for (k, x) in more.as_object().unwrap() {
            v[k] = x.clone();
        }
        serde_json::from_value(v).unwrap()
    }

    /// Channel 100: we see it and write in its threads, not in it.
    /// Channel 101: hidden.
    fn store(role: u64) -> Store {
        let everyone = permissions::VIEW_CHANNEL | permissions::READ_MESSAGE_HISTORY | role;
        let ready: Ready = serde_json::from_value(json!({
            "user": {"id": "1", "username": "me"}, "session_id": "s",
            "guilds": [{"id": "10", "name": "S", "owner_id": "2",
                "roles": [{"id": "10", "permissions": everyone.to_string()}],
                "channels": [
                    {"id": "100", "type": 0, "name": "a"},
                    {"id": "101", "type": 0, "name": "b",
                     "permission_overwrites": [{"id": "10", "type": 0, "allow": "0", "deny": "1024"}]}],
                "threads": [
                    {"id": "500", "type": 11, "parent_id": "100", "name": "joined", "member": {"flags": 0},
                     "thread_metadata": {"archived": false, "locked": false}},
                    {"id": "501", "type": 11, "parent_id": "100", "name": "other",
                     "thread_metadata": {"archived": false, "locked": false}}]}],
            "merged_members": [[{"user": {"id": "1", "username": "me"}, "roles": []}]]
        }))
        .unwrap();
        let mut s = Store::default();
        s.apply_ready(ready);
        s
    }

    fn ids(rows: &[ChannelRow]) -> Vec<&str> {
        rows.iter()
            .filter_map(|r| match r {
                ChannelRow::Channel { id, .. } => Some(id.as_str()),
                ChannelRow::Category(..) => None,
            })
            .collect()
    }

    #[test]
    fn permissions_come_from_the_parent() {
        let mut s = store(permissions::SEND_MESSAGES_IN_THREADS);
        assert!(!s.can_send("100") && s.can_send("500"), "its own permission");
        assert!(!store(permissions::SEND_MESSAGES).can_send("500"));
        // Under a hidden channel, or one we do not know: nothing.
        s.upsert_thread(thread("510", 11, "101", &json!({"member": {}})), "10");
        s.upsert_thread(thread("511", 11, "999", &json!({})), "10");
        assert_eq!((s.permissions("510"), s.permissions("511")), (0, 0));
        // Private: only if we are in it.
        s.upsert_thread(thread("512", 12, "100", &json!({})), "10");
        assert_eq!(s.permissions("512"), 0);
        s.set_joined("512", true);
        assert!(s.can_send("512"));
        // Locked, or without its state: only reading.
        let locked = json!({"thread_metadata": {"archived": false, "locked": true}});
        s.upsert_thread(thread("513", 11, "100", &locked), "10");
        s.upsert_thread(thread("514", 11, "100", &json!({"thread_metadata": null})), "10");
        for id in ["513", "514"] {
            assert!(s.can(id, permissions::VIEW_CHANNEL) && !s.can_send(id), "{id}");
        }
        let moderator = permissions::SEND_MESSAGES_IN_THREADS | permissions::MANAGE_THREADS;
        let mut m = store(moderator);
        m.upsert_thread(thread("513", 11, "100", &locked), "10");
        m.upsert_thread(thread("512", 12, "100", &json!({})), "10");
        assert!(m.can_send("513") && m.can_send("512"));
    }

    #[test]
    fn archived_and_closed() {
        let state = |archived: bool, locked: bool| json!({"member": {}, "thread_metadata": {"archived": archived, "locked": locked}});
        let can = |s: &mut Store, archived: bool, locked: bool| {
            s.upsert_thread(thread("500", 11, "100", &state(archived, locked)), "10");
            (
                s.can_send("500"),
                s.can_edit("500", "900"),
                s.can_delete("500", "900"),
                s.can("500", permissions::ADD_REACTIONS),
                s.is_active("500"),
            )
        };
        let mut s = store(permissions::SEND_MESSAGES_IN_THREADS | permissions::ADD_REACTIONS);
        let ours = json!({"id": "900", "channel_id": "500", "content": "x",
            "author": {"id": "1", "username": "me"}});
        s.messages
            .insert("500".into(), vec![serde_json::from_value(ours).unwrap()]);
        assert_eq!(can(&mut s, false, false), (true, true, true, true, true));
        // Archived: writing opens it again, nothing can be changed.
        assert_eq!(can(&mut s, true, false), (true, false, true, false, false));
        assert_eq!(can(&mut s, false, true), (false, false, true, true, true));
        assert_eq!(can(&mut s, true, true), (false, false, false, false, false));
    }

    #[test]
    fn a_thread_never_takes_the_place_of_a_channel() {
        let mut s = store(0);
        s.upsert_thread(thread("101", 11, "100", &json!({})), "10");
        assert!(!s.can("101", permissions::VIEW_CHANNEL));
        s.upsert_thread(thread("520", 0, "100", &json!({})), "10");
        s.upsert_thread(thread("5/..", 11, "100", &json!({})), "10");
        s.upsert_thread(thread("521", 11, "100", &json!({})), "99");
        assert_eq!(s.guilds[0].threads.len(), 2);
    }

    #[test]
    fn a_thread_notifies_as_chosen() {
        use crate::discord::models::{THREAD_ALL, THREAD_NOTHING};
        use crate::store::Level;
        let mut s = store(0);
        assert_eq!(
            (s.notify_level("500"), s.own_level("500")),
            (Level::Mentions, None)
        );
        s.set_member("500", Some(THREAD_ALL));
        assert_eq!(s.notify_level("500"), Level::All);
        s.set_member("500", Some(THREAD_NOTHING | 1));
        assert_eq!(s.notify_level("500"), Level::Nothing);
        // Joining again elsewhere keeps what was chosen; leaving forgets it.
        s.set_joined("500", true);
        assert_eq!(s.notify_level("500"), Level::Nothing);
        s.set_joined("500", false);
        assert_eq!(s.own_level("500"), None);
    }

    #[test]
    fn listed_under_their_channel() {
        let mut s = store(0);
        assert_eq!(ids(&s.channel_rows(Some(0))), ["100", "500"]);
        // The open one too, until we leave it.
        s.open("501");
        assert_eq!(ids(&s.channel_rows(Some(0))), ["100", "500", "501"]);
        s.open("100");
        assert_eq!(ids(&s.channel_rows(Some(0))), ["100", "500"]);
        assert_eq!(s.active_threads("100").len(), 2);
        // Archived: out of the list. The update does not say we are in it.
        let archived = json!({"thread_metadata": {"archived": true, "locked": false}});
        s.upsert_thread(thread("500", 11, "100", &archived), "10");
        assert!(s.thread("500").unwrap().joined());
        assert_eq!(ids(&s.channel_rows(Some(0))), ["100"]);
        // Hidden with its parent, and gone when deleted.
        let c: Channel = serde_json::from_value(json!({"id": "501", "guild_id": "10", "type": 11})).unwrap();
        s.delete_channel(&c);
        assert!(s.thread("501").is_none() && !s.channel_guild.contains_key("501"));
        // With the channel go its threads, also the open one.
        s.open("500");
        let c: Channel = serde_json::from_value(json!({"id": "100", "guild_id": "10", "type": 0})).unwrap();
        s.delete_channel(&c);
        assert!(s.guilds[0].threads.is_empty() && s.current.is_none());
        assert!(!s.channel_guild.contains_key("500"));
    }

    #[test]
    fn deleted_while_its_messages_load() {
        let mut s = store(0);
        for (id, kind) in [("500", 11), ("100", 0)] {
            assert!(s.begin_loading(id));
            let asked = s.history_epoch(id);
            let c = json!({"id": id, "guild_id": "10", "type": kind});
            s.delete_channel(&serde_json::from_value(c).unwrap());
            assert!(!s.loading.contains(id), "{id}");
            assert_ne!(s.history_epoch(id), asked, "{id}: the answer is not wanted");
        }
    }

    #[test]
    fn sync_and_membership() {
        let mut s = store(0);
        let list: ThreadList = serde_json::from_value(json!({
            "guild_id": "10", "channel_ids": ["100"],
            "threads": [{"id": "501", "type": 11, "parent_id": "100", "thread_metadata": {}}, 7],
            "members": [{"id": "501", "user_id": "1"}]
        }))
        .unwrap();
        s.sync_threads(list);
        assert!(s.thread("500").is_none(), "no longer active");
        assert!(s.thread("501").unwrap().joined());
        let u = |v| serde_json::from_value::<ThreadMembersUpdate>(v).unwrap();
        s.thread_members(&u(json!({"id": "501", "removed_member_ids": ["7"]})));
        assert!(s.thread("501").unwrap().joined(), "someone else left");
        s.thread_members(&u(json!({"id": "501", "removed_member_ids": ["1"]})));
        assert!(!s.thread("501").unwrap().joined());
        s.thread_members(&u(json!({"id": "501", "added_members": [{"user_id": "1"}]})));
        assert!(s.thread("501").unwrap().joined());
    }

    #[test]
    fn unread_only_where_we_are() {
        let mut s = store(0);
        let m = |id: &str, channel: &str, mention: bool| {
            serde_json::from_value(json!({"id": id, "channel_id": channel, "content": "x",
                "author": {"id": "2", "username": "a"}, "mention_everyone": true,
                "mentions": if mention { json!([{"id": "1", "username": "me"}]) } else { json!([]) }}))
            .unwrap()
        };
        s.insert_message(m("900", "500", false));
        s.insert_message(m("901", "501", false));
        assert!(s.unread.contains("500") && !s.unread.contains("501"));
        // @everyone does not reach who is not in the thread, their name does.
        assert_eq!((s.mentions("500"), s.mentions("501")), (1, 0));
        s.insert_message(m("902", "501", true));
        assert_eq!(s.mentions("501"), 1);
        assert_eq!(s.latest_message("500").as_deref(), Some("900"));
    }

    #[test]
    fn archived_threads_are_limited() {
        let mut s = store(0);
        let archived = json!({"thread_metadata": {"archived": true}});
        for i in 0..MAX_ARCHIVED + 50 {
            s.upsert_thread(thread(&(1000 + i).to_string(), 11, "100", &archived), "10");
        }
        assert_eq!(s.guilds[0].threads.len(), MAX_ARCHIVED + 2);
        assert!(s.thread("1000").is_none() && s.thread("500").is_some());
    }
}
