//! The calls going on in our private conversations: who is being rung.
//! Who is in them is with everyone else's voice, in [`Store::voice`].

use std::collections::{HashMap, HashSet};

use super::Store;
use crate::discord::models::CallUpdate;
use crate::i18n::t;

/// Conversation → who is being rung.
pub type Calls = HashMap<String, HashSet<String>>;

impl Store {
    /// A call started, or who is being rung in it changed. Only in the
    /// conversations we have. `true` if we just started being rung.
    pub fn apply_call(&mut self, c: &CallUpdate) -> bool {
        if !self.is_dm(&c.channel_id) {
            return false;
        }
        for v in &c.voice_states {
            // Their states carry the channel only sometimes.
            let mut v = v.clone();
            v.guild_id = None;
            v.channel_id = Some(c.channel_id.clone());
            self.apply_voice_state(&v, None);
        }
        let before = self.rings_us(&c.channel_id);
        self.calls
            .insert(c.channel_id.clone(), c.ringing.iter().cloned().collect());
        !before && self.rings_us(&c.channel_id)
    }

    /// The call is over: nobody is in it nor rung anymore.
    pub fn end_call(&mut self, channel_id: &str) {
        if self.calls.remove(channel_id).is_none() {
            return;
        }
        let gone: Vec<String> = self
            .voice
            .iter()
            .filter(|(_, (g, channel))| g.is_none() && channel == channel_id)
            .map(|(user, _)| user.clone())
            .collect();
        for user in gone {
            self.forget_voice(&user);
        }
    }

    /// We stop being rung (declined, or answered here): Discord confirms it
    /// with its own event.
    pub fn stop_ringing_us(&mut self, channel_id: &str) {
        if let (Some(me), Some(ringing)) = (self.me.as_ref(), self.calls.get_mut(channel_id)) {
            ringing.remove(&me.id);
        }
    }

    /// The others of a conversation: (id, name).
    pub fn dm_people(&self, channel_id: &str) -> Vec<(String, String)> {
        let Some(c) = self.dms.iter().find(|c| c.id == channel_id) else {
            return Vec::new();
        };
        let ids = c.recipients.iter().map(|u| &u.id).chain(&c.recipient_ids);
        ids.filter_map(|id| Some((id.clone(), self.users.get(id)?.display_name().to_string())))
            .collect()
    }

    /// A call is on in the conversation.
    pub fn has_call(&self, channel_id: &str) -> bool {
        self.calls.contains_key(channel_id)
    }

    /// Someone is calling us there.
    pub fn rings_us(&self, channel_id: &str) -> bool {
        self.me_id().is_some_and(|me| self.is_rung(channel_id, me))
    }

    /// They are being rung there.
    pub fn is_rung(&self, channel_id: &str, user_id: &str) -> bool {
        self.calls.get(channel_id).is_some_and(|r| r.contains(user_id))
    }

    /// The name of the place of a call: the voice channel, or the private
    /// conversation.
    pub fn voice_place(&self, channel_id: &str) -> String {
        if let Some(dm) = self.dms.iter().find(|c| c.id == channel_id) {
            return self.dm_name(dm);
        }
        self.channel_names
            .get(channel_id)
            .cloned()
            .unwrap_or_else(|| t("voice channel", "canale vocale").into())
    }

    /// Who is being rung and is not in the call yet, sorted by name:
    /// (id, name).
    pub fn rung_people(&self, channel_id: &str) -> Vec<(String, String)> {
        let Some(ringing) = self.calls.get(channel_id) else {
            return Vec::new();
        };
        let inside = |u: &str| self.voice.get(u).is_some_and(|(_, c)| c == channel_id);
        let mut people: Vec<(String, String)> = ringing
            .iter()
            .filter(|u| !inside(u))
            .map(|u| {
                let name = self.users.get(u).map_or_else(
                    || t("user", "utente").to_string(),
                    |user| user.display_name().to_string(),
                );
                (u.clone(), name)
            })
            .collect();
        people.sort_by_key(|(_, name)| name.to_lowercase());
        people
    }

    /// The conversations we are being called from, in a stable order.
    pub fn incoming_calls(&self) -> Vec<&str> {
        let mut calls: Vec<&str> = self
            .calls
            .keys()
            .map(String::as_str)
            .filter(|c| self.rings_us(c))
            .collect();
        calls.sort_unstable();
        calls
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn call(v: serde_json::Value) -> CallUpdate {
        serde_json::from_value(v).unwrap()
    }

    #[test]
    fn a_call_rings_is_answered_and_ends() {
        let mut s = Store::demo();
        let ringing = call(json!({"channel_id": "5001", "message_id": "1", "region": "milan",
            "ringing": ["900"], "voice_states": [{"user_id": "901", "channel_id": "5001"}]}));
        assert!(s.apply_call(&ringing));
        // Said once: the same event again does not ring from the start.
        assert!(!s.apply_call(&ringing));
        assert_eq!(s.incoming_calls(), ["5001"]);
        // Giulia was in a server's channel: now she is in the call.
        assert_eq!(s.voice["901"], (None, "5001".to_string()));
        assert_eq!(s.voice_members("5001").len(), 1);
        s.stop_ringing_us("5001");
        assert!(s.incoming_calls().is_empty() && s.has_call("5001"));
        s.end_call("5001");
        assert!(!s.has_call("5001") && s.voice_members("5001").is_empty());
    }

    #[test]
    fn calls_of_unknown_conversations_are_ignored() {
        let mut s = Store::demo();
        for channel in ["1021", "777"] {
            let c = call(json!({"channel_id": channel, "ringing": ["900"],
                "voice_states": [{"user_id": "903"}]}));
            assert!(!s.apply_call(&c) && !s.has_call(channel));
        }
        assert!(s.incoming_calls().is_empty());
        assert_eq!(s.voice["903"].1, "1023");
        // Not a call we knew: nobody is taken out of a server's channel.
        s.end_call("1021");
        assert_eq!(s.voice_members("1021").len(), 2);
    }

    #[test]
    fn a_late_goodbye_from_the_other_place_is_ignored() {
        let mut s = Store::demo();
        let state = |v| serde_json::from_value(v).unwrap();
        s.apply_voice_state(&state(json!({"user_id": "901", "channel_id": "5001"})), None);
        s.apply_voice_state(
            &state(json!({"user_id": "901", "guild_id": "100", "channel_id": null})),
            None,
        );
        assert_eq!(s.voice["901"].1, "5001");
        s.apply_voice_state(&state(json!({"user_id": "901", "channel_id": null})), None);
        assert!(!s.voice.contains_key("901"));
    }
}
