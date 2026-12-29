//! Calls between people, without a server: calling, being called, answering.
//!
//! The voice is the same as in a server's channel (`calls.rs`), with the
//! conversation in place of the channel. Calling someone: Discord says if we
//! may ring them, we go in (this starts the call), and once the call is on
//! they ring. Nothing here happens without a click, and a ring is never sent
//! again by itself.

use iced::widget::column;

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
    /// Only in the demo: whoever was rung answers.
    DemoAnswered(String),
}

/// A call we are starting.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Calling {
    /// Waiting to know if we may ring them.
    Asking(String),
    /// We went in: they ring as soon as Discord says that the call is on.
    Ringing(String),
}

/// In the demo: how long they take to answer.
const DEMO_ANSWERS_AFTER: std::time::Duration = std::time::Duration::from_secs(4);
/// The picture of whoever is calling, and the buttons to answer.
const FACE: f32 = 52.0;
const ANSWER: f32 = 44.0;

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
            CallMsg::DemoAnswered(id) => {
                let people = self.store.rung_people(&id);
                if self.demo && self.voice.as_ref().is_some_and(|v| v.channel_id == id) {
                    self.store.apply_call(&crate::demo::call(&id, &[], &people));
                }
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
        if self.store.has_call(&id) {
            return self.private_call(CallMsg::Answer(id));
        }
        if self.demo {
            let others = self.store.dm_people(&id);
            self.store.apply_call(&crate::demo::call(&id, &others, &[]));
            let enter = self.enter_call(&id);
            let answer = Task::perform(
                async { tokio::time::sleep(DEMO_ANSWERS_AFTER).await },
                move |()| Message::Call(CallMsg::DemoAnswered(id)),
            );
            return Task::batch([enter, answer]);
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
        let id = &c.channel_id;
        if self.store.apply_call(c) {
            self.notify_call(id);
        }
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

impl Gui {
    /// Our status is "Do not disturb".
    pub(super) fn do_not_disturb(&self) -> bool {
        self.store
            .my_status
            .as_ref()
            .is_some_and(|s| s.presence() == crate::discord::folders::Presence::DoNotDisturb)
    }

    /// The ringtone plays: someone is calling us, and we want to hear it.
    pub(super) fn rings(&self) -> bool {
        self.screen == Screen::Main
            && self.settings.call_ring
            && !self.do_not_disturb()
            && !self.store.incoming_calls().is_empty()
    }

    /// A Windows notification, when Rico is not in front: the window shows
    /// the call by itself.
    fn notify_call(&self, id: &str) {
        if !self.settings.notifications || self.demo || self.focused || self.do_not_disturb() {
            return;
        }
        notify::show(notify::Toast {
            channel_id: id.to_string(),
            title: self.store.voice_place(id),
            body: t("Incoming call", "Chiamata in arrivo").into(),
            silent: self.settings.call_ring,
        });
    }

    /// The demo: the people of a conversation call us.
    pub(super) fn demo_incoming(&mut self, id: &str) {
        let (Some(me), true) = (self.store.me.clone(), self.demo) else {
            return;
        };
        let others = self.store.dm_people(id);
        let us = [(me.id.clone(), me.display_name().to_string())];
        self.store.apply_call(&crate::demo::call(id, &us, &others));
    }

    // -------------------------------------------------------------- view

    /// Who is calling us, at the top of the window whatever is open: each
    /// card comes down from above.
    pub(super) fn incoming_calls(&self) -> Option<Element<'_, Message>> {
        let calls = self.store.incoming_calls();
        if calls.is_empty() {
            return None;
        }
        let cards = calls
            .into_iter()
            .filter_map(|id| Some((motion::key(id), self.incoming_card(id)?)));
        Some(
            container(iced::widget::keyed_column(cards).spacing(8))
                .width(Length::Fill)
                .align_x(Horizontal::Center)
                .padding(14)
                .into(),
        )
    }

    fn incoming_card(&self, id: &str) -> Option<Element<'_, Message>> {
        let dm = self.store.dms.iter().find(|c| c.id == id)?;
        let name = self.store.dm_name(dm);
        let (colour, url) = self.store.dm_picture(dm, AVATAR_PX);
        let image = url.and_then(|u| self.small_images.get(&u));
        let face = container(avatar_with(&name, &colour, FACE, image))
            .padding(4)
            .style(|_| container::Style {
                border: iced::Border {
                    color: pal::green(),
                    width: 2.0,
                    radius: iced::border::radius(FACE),
                },
                ..Default::default()
            });
        let what = if dm.kind == kind::GROUP_DM {
            t("Incoming group call…", "Chiamata di gruppo in arrivo…")
        } else {
            t("Incoming call…", "Chiamata in arrivo…")
        };
        let who = column![
            text(name)
                .size(16)
                .font(BOLD)
                .shaping(Shaping::Advanced)
                .wrapping(iced::widget::text::Wrapping::None),
            text(what).size(13).color(pal::muted()),
        ]
        .spacing(2);
        let decline = voice::control_button(
            &icons::HANG_UP,
            style::Control::Leave,
            t("Decline", "Rifiuta").into(),
            Some(Message::Call(CallMsg::Decline(id.to_string()))),
            ANSWER,
        );
        let answer = voice::control_button(
            &icons::PHONE,
            style::Control::Answer,
            t("Answer (microphone off)", "Rispondi (microfono spento)").into(),
            Some(Message::Call(CallMsg::Answer(id.to_string()))),
            ANSWER,
        );
        let card = container(
            row![
                face,
                container(who).width(Length::Fill).clip(true),
                decline,
                answer
            ]
            .spacing(14)
            .align_y(Vertical::Center),
        )
        .padding(14)
        .width(390)
        .style(style::card);
        Some(motion::descend(opaque(card), motion::key(id)))
    }

    /// "Call" at the top of a conversation; in its call, the way back to it.
    pub(super) fn call_button(&self, id: &str) -> Element<'_, Message> {
        let inside = self.in_call(id);
        let (tip, press) = if inside {
            (t("Open the call", "Apri la chiamata"), Some(Message::OpenCall))
        } else {
            let start = Message::Call(CallMsg::Start(id.to_string()));
            (
                if self.store.has_call(id) {
                    t("Join the call", "Entra nella chiamata")
                } else {
                    t("Call", "Chiama")
                },
                self.calling.is_none().then_some(start),
            )
        };
        voice::control_button(&icons::PHONE, style::Control::On, tip.into(), press, 30.0)
    }

    fn in_call(&self, id: &str) -> bool {
        self.voice
            .as_ref()
            .is_some_and(|v| v.channel_id == id && v.is_live())
    }

    /// Under the header, while a call we are not in is on (while it rings, the
    /// card at the top of the window has the buttons).
    pub(super) fn call_bar(&self, id: &str) -> Element<'_, Message> {
        if !self.store.has_call(id) || self.store.rings_us(id) || self.in_call(id) {
            return Space::new().height(0).into();
        }
        let people: Vec<String> = self
            .store
            .voice_members(id)
            .into_iter()
            .map(|(_, name)| name)
            .collect();
        let who = if people.is_empty() {
            String::new()
        } else {
            tf!("· in the call: {}", "· nella chiamata: {}", people.join(", "))
        };
        let line = row![
            icons::icon(&icons::PHONE, 16.0, pal::green()),
            text(t("Call in progress", "Chiamata in corso"))
                .size(13)
                .font(SEMIBOLD),
            container(
                text(who)
                    .size(13)
                    .color(pal::muted())
                    .shaping(Shaping::Advanced)
                    .wrapping(iced::widget::text::Wrapping::None)
            )
            .width(Length::Fill)
            .clip(true),
            button(text(t("Join", "Entra")).size(13).font(SEMIBOLD))
                .on_press(Message::Call(CallMsg::Answer(id.to_string())))
                .padding([6, 14])
                .style(|theme, status| iced::widget::button::Style {
                    background: Some(pal::green().into()),
                    ..primary(theme, status)
                }),
        ]
        .spacing(10)
        .align_y(Vertical::Center);
        column![
            container(line)
                .padding([7, 16])
                .width(Length::Fill)
                .style(fill(pal::panel())),
            hline(pal::soft())
        ]
        .into()
    }
}

/// A call in the history of a conversation: on one line, without a picture.
pub(super) fn message_line<'a>(
    m: &crate::discord::models::Message,
    me: Option<&str>,
    time: String,
) -> Element<'a, Message> {
    let (note, missed) = crate::text::call_note(m, me);
    let colour = if missed { pal::red() } else { pal::green() };
    let note = text(note).size(13).shaping(Shaping::Advanced);
    row![
        container(icons::icon(&icons::PHONE, 16.0, colour)).center_x(32),
        row![
            note.color(if missed { pal::red() } else { pal::muted() }),
            text(time).size(11).color(pal::muted()),
        ]
        .spacing(8)
        .align_y(Vertical::Center),
    ]
    .spacing(AUTHOR_GAP + NAME_PAD)
    .align_y(Vertical::Center)
    .into()
}

fn call_result(result: anyhow::Result<()>) -> Message {
    match result {
        Ok(()) => Message::Noop,
        Err(e) => Message::Call(CallMsg::Failed(format!("{e:#}"))),
    }
}
