//! Calls between people, without a server: calling, being called, answering.
//!
//! The voice is the same as in a server's channel (`calls.rs`), with the
//! conversation in place of the channel. Calling someone: Discord says if we
//! may ring them, we go in (this starts the call), and once the call is on
//! they ring. Nothing here happens without a click, and a ring is never sent
//! again by itself.

use super::*;
use crate::discord::models::CallUpdate;

#[derive(Debug, Clone)]
pub enum CallMsg {
    /// Call the people of a conversation (or go into the call that is on).
    Start(String),
    /// Whether Discord lets us ring them.
    Allowed {
        channel_id: String,
        result: Result<bool, String>,
    },
    Answer(String),
    Decline(String),
    /// Ringing or declining did not go through.
    Failed(String),
}

/// A call we are starting.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Calling {
    /// Waiting to know if we may ring them.
    Asking(String),
    /// We went in: they ring as soon as Discord says that the call is on.
    Ringing(String),
}

impl Gui {
    pub(super) fn private_call(&mut self, msg: CallMsg) -> Task<Message> {
        match msg {
            CallMsg::Start(id) => return self.start_call(id),
            CallMsg::Allowed { channel_id, result } => {
                // Another choice was made meanwhile.
                if self.calling != Some(Calling::Asking(channel_id.clone())) {
                    return Task::none();
                }
                self.calling = None;
                match result {
                    Ok(true) => {
                        let task = self.enter_call(&channel_id);
                        if self.voice.as_ref().is_some_and(|v| v.channel_id == channel_id) {
                            self.calling = Some(Calling::Ringing(channel_id));
                        }
                        return task;
                    }
                    Ok(false) => {
                        self.status = Some((
                            t(
                                "Discord does not let you call here: usually you must be friends first.",
                                "Discord non ti permette di chiamare qui: di solito bisogna prima essere amici.",
                            )
                            .into(),
                            true,
                        ));
                    }
                    Err(e) => self.status = Some((tf!("Call: {e}", "Chiamata: {e}"), true)),
                }
            }
            CallMsg::Answer(id) => {
                self.store.stop_ringing_us(&id);
                return self.enter_call(&id);
            }
            CallMsg::Decline(id) => {
                if !self.store.rings_us(&id) {
                    return Task::none();
                }
                self.store.stop_ringing_us(&id);
                let Some(rest) = self.rest.clone() else {
                    return Task::none();
                };
                return Task::perform(async move { rest.stop_ringing(&id).await }, call_result);
            }
            CallMsg::Failed(e) => self.status = Some((tf!("Call: {e}", "Chiamata: {e}"), true)),
        }
        Task::none()
    }

    fn start_call(&mut self, id: String) -> Task<Message> {
        if !self.store.is_dm(&id) || self.calling.is_some() {
            return Task::none();
        }
        // Already on: go in, nobody rings again.
        if self.demo || self.store.has_call(&id) {
            return self.private_call(CallMsg::Answer(id));
        }
        let Some(rest) = self.rest.clone() else {
            return Task::none();
        };
        self.calling = Some(Calling::Asking(id.clone()));
        Task::perform(
            async move {
                let result = rest.can_ring(&id).await.map_err(|e| format!("{e:#}"));
                (id, result)
            },
            |(channel_id, result)| Message::Call(CallMsg::Allowed { channel_id, result }),
        )
    }

    /// Into the call of a conversation, with the microphone off as always.
    fn enter_call(&mut self, id: &str) -> Task<Message> {
        self.calling = None;
        self.handle_calls(Message::JoinVoice(id.to_string()))
    }

    /// `CALL_CREATE` and `CALL_UPDATE`.
    pub(super) fn on_call(&mut self, c: &CallUpdate) -> Task<Message> {
        self.store.apply_call(c);
        let id = &c.channel_id;
        if self.calling == Some(Calling::Ringing(id.clone())) {
            self.calling = None;
            let me = self.store.me_id();
            // Someone was in it already: they were calling us, no need to ring.
            let alone = self
                .store
                .voice_members(id)
                .iter()
                .all(|(u, _)| Some(u.as_str()) == me);
            if let Some(rest) = self.rest.clone().filter(|_| alone && c.ringing.is_empty()) {
                tracing::info!("call: ringing");
                let id = id.clone();
                return Task::batch([
                    Task::perform(async move { rest.ring(&id).await }, call_result),
                    self.request_small_images(),
                ]);
            }
        }
        self.request_small_images()
    }

    /// Asks once per session for the call of a conversation being opened:
    /// Discord does not say by itself which ones were on before we connected.
    pub(super) fn ask_about_call(&mut self, id: &str) {
        if let Some(link) = self.gateway_link.as_ref().filter(|_| self.store.is_dm(id)) {
            if self.calls_asked.insert(id.to_string()) {
                link.call_connect(id.to_string());
            }
        }
    }
}

fn call_result(result: anyhow::Result<()>) -> Message {
    match result {
        Ok(()) => Message::Noop,
        Err(e) => Message::Call(CallMsg::Failed(format!("{e:#}"))),
    }
}
