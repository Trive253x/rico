//! What a message can hold besides text and files: polls, voice messages,
//! stickers and a forwarded message.

use std::collections::{BTreeSet, HashMap};

use iced::widget::{column, progress_bar};

use super::*;
use crate::audio::clip::Clip;
use crate::discord::models::{Poll, PollMedia, Sticker};

/// Side of a sticker in the chat, as on Discord.
pub(super) const STICKER: f32 = 160.0;
const POLL_WIDTH: f32 = 420.0;
/// Bars of a voice message's waveform, and the height of the tallest.
const BARS: usize = 32;
const BAR_HEIGHT: f32 = 26.0;

#[derive(Debug, Clone)]
pub enum SpecialMsg {
    /// An answer was clicked, before voting.
    Pick {
        message_id: String,
        answer: u32,
    },
    /// Shows the results without voting, or goes back.
    Results(String, bool),
    /// Votes what was picked; `false` takes our vote away.
    Vote(String, bool),
    Voted(String, Result<(), String>),
    /// Plays a voice message, or pauses it and goes on.
    Play(Box<Attachment>),
    Downloaded {
        id: String,
        result: Result<Vec<u8>, String>,
    },
    /// The voice message goes on.
    Heard,
}

/// What we are doing with a poll.
#[derive(Debug, Default)]
pub(super) struct PollState {
    picked: BTreeSet<u32>,
    results: bool,
    /// The vote was sent: not twice.
    sending: bool,
}

/// The voice message being heard (one at a time).
struct Voice {
    attachment: String,
    /// `None` while it downloads.
    clip: Option<Clip>,
}

#[derive(Default)]
pub struct Specials {
    /// By message, only in the open channel.
    polls: HashMap<String, PollState>,
    voice: Option<Voice>,
}

impl Specials {
    /// Another channel was opened.
    pub(super) fn clear(&mut self) {
        *self = Self::default();
    }

    /// Something moves: the waveform of what is being heard.
    pub(super) fn playing(&self) -> bool {
        self.voice
            .as_ref()
            .and_then(|v| v.clip.as_ref())
            .is_some_and(|c| !c.paused())
    }
}

impl Gui {
    pub(super) fn handle_special(&mut self, message: SpecialMsg) -> Task<Message> {
        match message {
            SpecialMsg::Pick { message_id, answer } => {
                let several = self
                    .store
                    .open_poll(&message_id)
                    .is_some_and(|p| p.allow_multiselect);
                let picked = &mut self.specials.polls.entry(message_id).or_default().picked;
                if !picked.remove(&answer) {
                    if !several {
                        picked.clear();
                    }
                    picked.insert(answer);
                }
            }
            SpecialMsg::Results(id, shown) => {
                self.specials.polls.entry(id).or_default().results = shown;
            }
            SpecialMsg::Vote(id, add) => return self.vote(id, add),
            SpecialMsg::Voted(id, result) => {
                if let Some(state) = self.specials.polls.get_mut(&id) {
                    state.sending = false;
                    if result.is_ok() {
                        *state = PollState::default();
                    }
                }
                if let Err(e) = result {
                    self.status = Some((tf!("Vote not sent: {e}", "Voto non inviato: {e}"), true));
                }
            }
            SpecialMsg::Play(a) => return self.play_voice(*a),
            SpecialMsg::Downloaded { id, result } => {
                let audio = &self.settings.audio;
                let Some(voice) = self.specials.voice.as_mut().filter(|v| v.attachment == id) else {
                    return Task::none();
                };
                match result {
                    Ok(file) => {
                        voice.clip = Some(Clip::start(
                            file,
                            audio.output_device.clone(),
                            audio.output_volume,
                        ));
                    }
                    Err(e) => self.voice_failed(&e),
                }
            }
            SpecialMsg::Heard => {
                let clip = self.specials.voice.as_ref().and_then(|v| v.clip.as_ref());
                match clip.and_then(Clip::finished) {
                    Some(Ok(())) => self.specials.voice = None,
                    Some(Err(())) => {
                        self.voice_failed(t("the sound cannot be played", "l'audio non si può riprodurre"));
                    }
                    None => {}
                }
            }
        }
        Task::none()
    }

    fn voice_failed(&mut self, why: &str) {
        self.specials.voice = None;
        self.status = Some((tf!("Voice message: {why}", "Messaggio vocale: {why}"), true));
    }

    fn vote(&mut self, message_id: String, add: bool) -> Task<Message> {
        let Some(channel_id) = self.store.current.clone() else {
            return Task::none();
        };
        if !self.store.can_vote(&channel_id, &message_id) {
            return Task::none();
        }
        let state = self.specials.polls.entry(message_id.clone()).or_default();
        let answers: Vec<u32> = if add {
            state.picked.iter().copied().collect()
        } else {
            Vec::new()
        };
        if state.sending || (add && answers.is_empty()) {
            return Task::none();
        }
        if self.demo {
            self.specials.polls.remove(&message_id);
            self.store.local_vote(&channel_id, &message_id, &answers);
            return Task::none();
        }
        let Some(client) = self.rest.clone() else {
            return Task::none();
        };
        state.sending = true;
        let id = message_id.clone();
        // The counts change with the gateway's event, as for the reactions.
        Task::perform(
            async move {
                client
                    .vote(&channel_id, &message_id, &answers)
                    .await
                    .map_err(|e| format!("{e:#}"))
            },
            move |result| Message::Special(SpecialMsg::Voted(id, result)),
        )
    }

    fn play_voice(&mut self, a: Attachment) -> Task<Message> {
        if let Some(voice) = self.specials.voice.as_mut().filter(|v| v.attachment == a.id) {
            if let Some(clip) = &mut voice.clip {
                clip.toggle();
            }
            return Task::none();
        }
        self.specials.voice = Some(Voice {
            attachment: a.id.clone(),
            clip: None,
        });
        let (id, demo) = (a.id, self.demo);
        Task::perform(
            async move {
                if demo {
                    let made = tokio::task::spawn_blocking(|| crate::audio::clip::demo_file(6)).await;
                    return made.map_err(|e| e.to_string());
                }
                media::fetch_audio(&a.url, crate::audio::clip::MAX_BYTES)
                    .await
                    .map_err(|e| format!("{e:#}"))
            },
            move |result| Message::Special(SpecialMsg::Downloaded { id, result }),
        )
    }
}

/// An emoji or a text of a poll.
fn media_line<'a>(m: &PollMedia, images: &'a HashMap<String, Preview>, size: f32) -> Row<'a, Message> {
    let emoji: Option<Element<'a, Message>> = m.emoji.as_ref().map(|e| match &e.id {
        Some(id) => custom_emoji(images, id, e.name.as_deref().unwrap_or("emoji"), e.animated, 20.0),
        None => text(e.label()).size(size).shaping(Shaping::Advanced).into(),
    });
    row![emoji, text(m.text.clone()).size(size).shaping(Shaping::Advanced)]
        .spacing(8)
        .align_y(Vertical::Center)
}

/// A poll: its answers to choose from, or how many voted each.
pub(super) fn poll_view<'a>(
    message_id: &str,
    poll: &Poll,
    specials: &Specials,
    images: &'a HashMap<String, Preview>,
    can_vote: bool,
) -> Element<'a, Message> {
    let id = || message_id.to_string();
    let empty = PollState::default();
    let state = specials.polls.get(message_id).unwrap_or(&empty);
    let voted = poll.answers.iter().any(|a| poll.votes(a.answer_id).1);
    let over = poll.is_over(Local::now());
    let results = over || voted || state.results || !can_vote;
    let total: u32 = poll.answers.iter().map(|a| poll.votes(a.answer_id).0).sum();

    let mut col = Column::new().spacing(8);
    col = col.push(
        text(poll.question.text.clone())
            .size(15)
            .font(BOLD)
            .shaping(Shaping::Advanced),
    );
    col = col.push(
        text(if poll.allow_multiselect {
            t("One or more answers", "Una o più risposte")
        } else {
            t("One answer", "Una sola risposta")
        })
        .size(12)
        .color(pal::muted()),
    );
    for a in &poll.answers {
        let (count, mine) = poll.votes(a.answer_id);
        let line = media_line(&a.poll_media, images, 14.0).width(Length::Fill);
        col = col.push(if results {
            result_row(line, count, total, mine)
        } else {
            let on = state.picked.contains(&a.answer_id);
            button(row![line, mark(on, poll.allow_multiselect)].align_y(Vertical::Center))
                .padding([9, 12])
                .width(Length::Fill)
                .style(move |_, status| answer_style(on, status))
                .on_press(Message::Special(SpecialMsg::Pick {
                    message_id: id(),
                    answer: a.answer_id,
                }))
                .into()
        });
    }

    let votes = if total == 1 {
        t("1 vote", "1 voto").to_string()
    } else {
        tf!("{total} votes", "{total} voti")
    };
    let left = poll.time_left(Local::now()).filter(|_| !over);
    let note = format!(
        "{votes} · {}",
        left.unwrap_or_else(|| t("Closed", "Concluso").into())
    );
    let small = |label, m| {
        button(text(label).size(13))
            .padding([6, 12])
            .style(ghost)
            .on_press(Message::Special(m))
    };
    let mut foot = row![
        text(note).size(12).color(pal::muted()),
        Space::new().width(Length::Fill)
    ]
    .spacing(8)
    .align_y(Vertical::Center);
    if can_vote && !over {
        if voted {
            foot = foot.push(small(
                t("Remove vote", "Togli il voto"),
                SpecialMsg::Vote(id(), false),
            ));
        } else if state.results {
            foot = foot.push(small(
                t("Back to vote", "Torna al voto"),
                SpecialMsg::Results(id(), false),
            ));
        } else {
            let ready = !state.picked.is_empty() && !state.sending;
            foot = foot
                .push(small(
                    t("Show results", "Mostra risultati"),
                    SpecialMsg::Results(id(), true),
                ))
                .push(
                    button(text(t("Vote", "Vota")).size(13).font(SEMIBOLD))
                        .padding([6, 14])
                        .style(primary)
                        .on_press_maybe(ready.then(|| Message::Special(SpecialMsg::Vote(id(), true)))),
                );
        }
    }
    container(col.push(foot))
        .padding(14)
        .max_width(POLL_WIDTH)
        .style(|_| {
            container::Style::default()
                .background(pal::panel())
                .border(iced::border::rounded(8))
        })
        .into()
}

/// The circle (or square, with more answers) of an answer.
pub(super) fn mark<'a>(on: bool, several: bool) -> Element<'a, Message> {
    let (width, colour) = if on {
        (5.0, pal::accent())
    } else {
        (2.0, pal::muted())
    };
    let radius = if several { 4.0 } else { 8.0 };
    container(Space::new().width(16).height(16))
        .style(move |_| {
            container::Style::default().border(iced::border::rounded(radius).width(width).color(colour))
        })
        .into()
}

pub(super) fn answer_style(on: bool, status: iced::widget::button::Status) -> iced::widget::button::Style {
    let hovered = matches!(
        status,
        iced::widget::button::Status::Hovered | iced::widget::button::Status::Pressed
    );
    iced::widget::button::Style {
        background: Some(if hovered { pal::selected() } else { pal::soft() }.into()),
        text_color: pal::text(),
        border: iced::border::rounded(6)
            .width(1)
            .color(if on { pal::accent() } else { pal::border() }),
        ..Default::default()
    }
}

fn result_row(line: Row<'_, Message>, count: u32, total: u32, mine: bool) -> Element<'_, Message> {
    let share = count as f32 / total.max(1) as f32;
    let votes = tf!("{count} votes", "{count} voti");
    let fill = if mine {
        iced::Color {
            a: 0.35,
            ..pal::accent()
        }
    } else {
        pal::selected()
    };
    let content = container(
        row![
            line,
            text(votes).size(12).color(pal::muted()),
            text(format!("{:.0}%", share * 100.0)).size(12).font(BOLD),
        ]
        .spacing(8)
        .align_y(Vertical::Center),
    )
    .padding([9, 12]);
    let bar = progress_bar(0.0..=1.0, share)
        .length(Length::Fill)
        .girth(Length::Fill)
        .style(move |_| progress_bar::Style {
            background: pal::soft().into(),
            bar: fill.into(),
            border: iced::border::rounded(6),
        });
    let frame = container(Space::new().width(Length::Fill).height(Length::Fill)).style(move |_| {
        container::Style::default().border(iced::border::rounded(6).width(1).color(if mine {
            pal::accent()
        } else {
            pal::soft()
        }))
    });
    // As tall as the text: the bar is under it, the frame over it.
    stack![content].push_under(bar).push(frame).into()
}

/// A voice message: play or pause, its waveform, how long it is.
pub(super) fn voice_view<'a>(a: &Attachment, specials: &Specials) -> Element<'a, Message> {
    let length = a.duration_secs.max(0.0);
    let voice = specials.voice.as_ref().filter(|v| v.attachment == a.id);
    let clip = voice.and_then(|v| v.clip.as_ref());
    let heard = clip.map_or(0.0, |c| c.heard().as_secs_f32().min(length));
    let icon = if clip.is_some_and(|c| !c.paused()) {
        &icons::PAUSE
    } else {
        &icons::PLAY
    };
    let loading = voice.is_some() && clip.is_none();
    let play = button(container(icons::icon(icon, 16.0, pal::bg())).center(34))
        .padding(0)
        .style(|theme, status| {
            let mut s = primary(theme, status);
            s.border.radius = 17.0.into();
            s
        })
        .on_press_maybe((!loading).then(|| Message::Special(SpecialMsg::Play(Box::new(a.clone())))));
    let share = heard / length.max(0.1);
    let bars = a.bars(BARS).into_iter().enumerate().map(|(i, level)| {
        let colour = if voice.is_some() && (i as f32) < share * BARS as f32 {
            pal::accent()
        } else {
            pal::muted()
        };
        container(Space::new().width(3).height((BAR_HEIGHT * level).max(3.0)))
            .style(move |_| {
                container::Style::default()
                    .background(colour)
                    .border(iced::border::rounded(1.5))
            })
            .into()
    });
    let clock = |s: f32| format!("{}:{:02}", s as u32 / 60, s as u32 % 60);
    let time = match voice {
        Some(_) => format!("{} / {}", clock(heard), clock(length)),
        None => clock(length),
    };
    container(
        row![
            play,
            Row::with_children(bars)
                .spacing(2)
                .height(BAR_HEIGHT)
                .align_y(Vertical::Center),
            text(time).size(12).color(pal::muted()),
        ]
        .spacing(12)
        .align_y(Vertical::Center),
    )
    .padding(Padding::from([8, 16]).left(8))
    .style(|_| {
        container::Style::default()
            .background(pal::panel())
            .border(iced::border::rounded(25))
    })
    .into()
}

/// Where a sticker's picture is; `None` for the kind Rico cannot draw.
pub(super) fn sticker_source(s: &Sticker) -> Option<String> {
    if s.id == crate::demo::DEMO_STICKER {
        return Some(crate::demo::DEMO_GIF_URL.to_string());
    }
    media::sticker_url(s)
}

/// A sticker, or its name if it cannot be shown.
pub(super) fn sticker_view<'a>(
    s: &Sticker,
    previews: &'a HashMap<String, Preview>,
    show_images: bool,
) -> Element<'a, Message> {
    let state = sticker_source(s)
        .filter(|_| show_images)
        .map(|url| previews.get(&url));
    match state {
        Some(state) if !matches!(state, Some(Preview::Failed)) => media_box(state, STICKER, STICKER, None),
        _ => text(tf!("Sticker: {}", "Adesivo: {}", s.name))
            .size(13)
            .color(pal::muted())
            .shaping(Shaping::Advanced)
            .into(),
    }
}

/// A forwarded message: what it says, where it comes from and when.
pub(super) fn forwarded_view<'a>(
    m: &DMessage,
    from: Option<&str>,
    body: Element<'a, Message>,
) -> Element<'a, Message> {
    let italic = iced::Font {
        style: iced::font::Style::Italic,
        ..iced::Font::DEFAULT
    };
    let when = crate::text::parse_ts(&m.timestamp).map(|d| {
        format!(
            "{}, {}",
            crate::text::day_label(d.date_naive()),
            d.format("%H:%M")
        )
    });
    let origin: Vec<String> = from.map(|c| format!("#{c}")).into_iter().chain(when).collect();
    chat::quote_view(
        column![
            text(t("Forwarded message", "Messaggio inoltrato"))
                .size(12)
                .font(italic)
                .color(pal::muted()),
            body,
            text(origin.join(" · "))
                .size(12)
                .color(pal::muted())
                .shaping(Shaping::Advanced),
        ]
        .spacing(4),
    )
}
