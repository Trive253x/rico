//! Threads of the open channel: the panel that lists them, joining and
//! leaving, and the small button under a message a thread started from.

use super::*;
use crate::discord::models::{Channel, ThreadList};
use iced::widget::column;

/// Most archived threads listed.
const MAX_LISTED: usize = 150;

#[derive(Debug, Default)]
pub struct Threads {
    pub open: bool,
    /// The channel whose threads are listed (never a thread).
    channel_id: String,
    /// Archived ones asked so far, the latest archived first.
    archived: Vec<String>,
    asked: bool,
    next: Option<String>,
    loading: bool,
    error: Option<String>,
    /// Number of the last request: answers to older ones are ignored.
    request: u64,
}

impl Gui {
    pub(super) fn threads_shown(&self) -> bool {
        let Some(c) = self.store.current.as_deref() else {
            return false;
        };
        self.threads.open && self.threads.channel_id == self.store.parent_channel(c) && self.can_see_pins(c)
    }

    pub(super) fn handle_threads(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::ToggleThreads => {
                if self.threads_shown() {
                    self.threads.open = false;
                    return Task::none();
                }
                let Some(c) = self.store.current.clone().filter(|c| self.can_see_pins(c)) else {
                    return Task::none();
                };
                self.threads = Threads {
                    open: true,
                    channel_id: self.store.parent_channel(&c).to_string(),
                    request: self.threads.request + 1,
                    ..Default::default()
                };
                self.pins.open = false;
                self.search.open = false;
            }
            Message::CloseThreads => self.threads.open = false,
            Message::MoreThreads if !self.threads.loading => return self.fetch_archived(),
            Message::ThreadsLoaded { request, result } if request == self.threads.request => {
                self.threads.loading = false;
                match result {
                    Ok(list) => self.add_archived(*list),
                    Err(e) => self.threads.error = Some(e),
                }
            }
            Message::OpenThread(id) if self.store.can(&id, permissions::VIEW_CHANNEL) => {
                self.threads.open = false;
                return self.open_channel(id);
            }
            Message::SetThreadJoined(id, join) => return self.set_thread_joined(id, join),
            Message::ThreadJoined { id, join, result } => match result {
                Ok(()) => {
                    self.store.set_joined(&id, join);
                    // Out of a private thread: we can no longer see it.
                    return self.after_permission_change();
                }
                Err(e) => {
                    self.status = Some((
                        if join {
                            tf!("Thread not joined: {e}", "Non sei entrato nel thread: {e}")
                        } else {
                            tf!("Thread not left: {e}", "Non sei uscito dal thread: {e}")
                        },
                        true,
                    ));
                }
            },
            _ => {}
        }
        Task::none()
    }

    fn add_archived(&mut self, list: ThreadList) {
        let Some(guild) = self.store.channel_guild.get(&self.threads.channel_id).cloned() else {
            return;
        };
        let next = list
            .threads
            .last()
            .and_then(|t| t.thread_metadata.as_ref())
            .and_then(|m| m.archive_timestamp.clone());
        for t in &list.threads {
            if !self.threads.archived.contains(&t.id) && self.threads.archived.len() < MAX_LISTED {
                self.threads.archived.push(t.id.clone());
            }
        }
        let more = list.has_more && self.threads.archived.len() < MAX_LISTED && next != self.threads.next;
        self.threads.next = next.filter(|_| more);
        self.threads.asked = true;
        self.store.add_threads(&guild, list);
    }

    fn fetch_archived(&mut self) -> Task<Message> {
        let channel_id = self.threads.channel_id.clone();
        if !self.can_see_pins(&channel_id) {
            return Task::none();
        }
        self.threads.request += 1;
        self.threads.error = None;
        if self.demo {
            self.add_archived(crate::demo::archived_threads(&channel_id));
            return Task::none();
        }
        let Some(client) = self.rest.clone() else {
            return Task::none();
        };
        self.threads.loading = true;
        let request = self.threads.request;
        let before = self.threads.next.clone();
        Task::perform(
            async move {
                client
                    .archived_threads(&channel_id, before.as_deref())
                    .await
                    .map(Box::new)
                    .map_err(|e| format!("{e:#}"))
            },
            move |result| Message::ThreadsLoaded { request, result },
        )
    }

    fn set_thread_joined(&mut self, id: String, join: bool) -> Task<Message> {
        let active = self.store.thread(&id).is_some_and(|t| !t.archived());
        if !active || !self.store.can(&id, permissions::VIEW_CHANNEL) {
            return Task::none();
        }
        if self.demo {
            self.store.set_joined(&id, join);
            return Task::none();
        }
        let Some(client) = self.rest.clone() else {
            return Task::none();
        };
        let thread = id.clone();
        Task::perform(
            async move {
                client
                    .join_thread(&thread, join)
                    .await
                    .map_err(|e| format!("{e:#}"))
            },
            move |result| Message::ThreadJoined {
                id: id.clone(),
                join,
                result,
            },
        )
    }

    /// In a thread: its parent channel (a click goes there), its state, and
    /// the button to join or leave.
    pub(super) fn thread_header<'a>(&self, t: &Channel) -> Element<'a, Message> {
        let parent = t.parent_id.clone().unwrap_or_default();
        let label = tf!("in {}", "in {}", self.store.channel_label(&parent));
        let mut line = row![container(
            button(
                text(label)
                    .size(13)
                    .shaping(Shaping::Advanced)
                    .wrapping(text::Wrapping::None),
            )
            .padding([2, 4])
            .style(name_link)
            .on_press(Message::OpenThread(parent))
        )
        .max_width(240)
        .clip(true)]
        .spacing(8)
        .align_y(Vertical::Center);
        if let Some(s) = state(t) {
            line = line.push(text(s).size(12).color(pal::muted()));
        }
        if !t.archived() {
            let label = if t.joined {
                t_("Leave", "Esci")
            } else {
                t_("Join", "Entra")
            };
            line = line.push(
                button(text(label).size(12).wrapping(text::Wrapping::None))
                    .padding([3, 9])
                    .style(ghost)
                    .on_press(Message::SetThreadJoined(t.id.clone(), !t.joined)),
            );
        }
        line.into()
    }

    pub(super) fn threads_view(&self) -> Element<'_, Message> {
        let ui = &self.threads;
        let title =
            |s: &'static str| container(text(s).size(11).font(BOLD).color(pal::muted())).padding([4, 10]);
        let note = |s: String| {
            container(text(s).size(13).color(pal::muted()).shaping(Shaping::Advanced)).padding([6, 10])
        };
        let mut list = Column::new().spacing(6);
        let active = self.store.active_threads(&ui.channel_id);
        if active.is_empty() {
            list = list.push(note(
                t_("No active threads.", "Nessun thread attivo.").to_string(),
            ));
        }
        for t in active {
            list = list.push(thread_button(t));
        }
        if ui.asked || ui.loading || ui.error.is_some() {
            list = list.push(title(t_("ARCHIVED", "ARCHIVIATI")));
        }
        let mut shown = 0;
        for t in ui.archived.iter().filter_map(|id| self.store.thread(id)) {
            // One opened again meanwhile is among the active ones.
            if t.archived() && self.store.can(&t.id, permissions::VIEW_CHANNEL) {
                list = list.push(thread_button(t));
                shown += 1;
            }
        }
        if ui.loading {
            list = list.push(note(t_("Loading…", "Caricamento…").to_string()));
        } else if let Some(e) = &ui.error {
            list = list.push(note(tf!(
                "Threads unavailable: {e}",
                "Thread non disponibili: {e}"
            )));
        } else if ui.asked && shown == 0 {
            list = list.push(note(
                t_("No archived threads.", "Nessun thread archiviato.").to_string(),
            ));
        }
        if !ui.loading && (!ui.asked || ui.next.is_some() || ui.error.is_some()) {
            let label = if ui.error.is_some() {
                t_("Try again", "Riprova")
            } else if ui.asked {
                t_("Show older threads", "Mostra thread più vecchi")
            } else {
                t_("Show archived threads", "Mostra i thread archiviati")
            };
            list = list.push(
                button(text(label).size(12))
                    .on_press(Message::MoreThreads)
                    .padding([6, 10])
                    .style(ghost),
            );
        }
        found::panel(t_("Threads", "Thread"), Message::CloseThreads, None, list)
    }
}

/// `t` is a thread in this file: the texts go through this one.
fn t_(en: &'static str, it: &'static str) -> &'static str {
    crate::i18n::t(en, it)
}

fn state(t: &Channel) -> Option<&'static str> {
    let locked = t.thread_metadata.as_ref().is_some_and(|m| m.locked);
    match (locked, t.archived()) {
        (true, _) => Some(t_("closed", "chiuso")),
        (_, true) => Some(t_("archived", "archiviato")),
        _ => None,
    }
}

fn details(t: &Channel) -> String {
    let mut parts = Vec::new();
    if let Some(n) = t.message_count {
        parts.push(match n {
            1 => t_("1 message", "1 messaggio").to_string(),
            n => tf!("{n} messages", "{n} messaggi"),
        });
    }
    if t.joined {
        parts.push(t_("joined", "ci sei").to_string());
    }
    parts.extend(state(t).map(str::to_string));
    parts.join(" · ")
}

fn thread_button<'a>(t: &Channel) -> Element<'a, Message> {
    button(
        column![
            text(t.name.clone().unwrap_or_default())
                .size(13)
                .font(SEMIBOLD)
                .color(pal::text())
                .shaping(Shaping::Advanced),
            text(details(t)).size(11).color(pal::muted()),
        ]
        .spacing(2),
    )
    .on_press(Message::OpenThread(t.id.clone()))
    .width(Length::Fill)
    .padding([8, 10])
    .style(ghost)
    .into()
}

/// Under the message a thread started from.
pub fn chip<'a>(t: &Channel) -> Element<'a, Message> {
    button(
        row![
            icons::icon(&icons::THREADS, 14.0, pal::muted()),
            text(t.name.clone().unwrap_or_default())
                .size(12)
                .font(SEMIBOLD)
                .shaping(Shaping::Advanced),
            text(details(t)).size(11).color(pal::muted()),
        ]
        .spacing(6)
        .align_y(Vertical::Center),
    )
    .on_press(Message::OpenThread(t.id.clone()))
    .padding([4, 9])
    .style(ghost)
    .into()
}
