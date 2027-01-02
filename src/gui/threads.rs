//! Threads of the open channel: the panel that lists them, joining and
//! leaving, and the small button under a message a thread started from.

use super::found::ListEnd;
use super::*;
use crate::discord::models::{Channel, ThreadList};
use iced::widget::column;

/// Most archived threads listed.
const MAX_LISTED: usize = 150;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Active,
    Archived,
    /// Archived too: all of them for the moderators, else ours.
    Private,
}

#[derive(Debug, Default)]
pub struct Threads {
    /// The channel whose threads are listed (never a thread).
    pub channel_id: String,
    tab: Tab,
    /// Archived ones asked so far, the latest archived first.
    archived: Vec<String>,
    next: Option<String>,
    loading: bool,
    error: Option<String>,
    /// Number of the last request: answers to older ones are ignored.
    request: u64,
}

impl Gui {
    pub(super) fn handle_threads(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::ToggleThreads => {
                let Some(c) = self.toggle_panel(Panel::Threads) else {
                    return Task::none();
                };
                self.threads = Threads {
                    channel_id: self.store.parent_channel(&c).to_string(),
                    request: self.threads.request + 1,
                    ..Default::default()
                };
            }
            Message::ThreadsTab(tab) if tab != self.threads.tab => {
                self.threads = Threads {
                    channel_id: std::mem::take(&mut self.threads.channel_id),
                    tab,
                    request: self.threads.request + 1,
                    ..Default::default()
                };
                if tab != Tab::Active {
                    return self.fetch_archived();
                }
            }
            Message::MoreThreads if !self.threads.loading => return self.fetch_archived(),
            Message::ThreadsLoaded { request, result } if request == self.threads.request => {
                self.threads.loading = false;
                match result {
                    Ok(list) => self.add_archived(*list),
                    Err(e) => self.threads.error = Some(e),
                }
            }
            Message::OpenThread(id) if self.store.can(&id, permissions::VIEW_CHANNEL) => {
                self.panel = None;
                return self.open_channel(id);
            }
            Message::SetThreadJoined(id, join) => {
                self.places.window = None;
                return self.set_thread_joined(id, join);
            }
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
        self.store.add_threads(&guild, list);
    }

    fn fetch_archived(&mut self) -> Task<Message> {
        let channel_id = self.threads.channel_id.clone();
        if !self.store.can_read_history(&channel_id) {
            return Task::none();
        }
        self.threads.request += 1;
        self.threads.error = None;
        if self.demo {
            if self.threads.tab == Tab::Private {
                return Task::none();
            }
            self.add_archived(crate::demo::archived_threads(&channel_id));
            return Task::none();
        }
        let Some(client) = self.rest.clone() else {
            return Task::none();
        };
        self.threads.loading = true;
        let request = self.threads.request;
        let before = self.threads.next.clone();
        let private = self.threads.tab == Tab::Private;
        let all = self.store.manages_threads(&channel_id);
        Task::perform(
            async move {
                let list = if private {
                    client.archived_private(&channel_id, all, before.as_deref()).await
                } else {
                    client.archived_threads(&channel_id, before.as_deref()).await
                };
                list.map(Box::new).map_err(|e| format!("{e:#}"))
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
            let label = if t.joined() {
                t_("Leave", "Esci")
            } else {
                t_("Join", "Entra")
            };
            line = line.push(
                button(text(label).size(12).wrapping(text::Wrapping::None))
                    .padding([3, 9])
                    .style(ghost)
                    .on_press(Message::SetThreadJoined(t.id.clone(), !t.joined())),
            );
        }
        line.into()
    }

    pub(super) fn threads_view(&self) -> Element<'_, Message> {
        let ui = &self.threads;
        let tab = |label: &str, tab| forum::chip(label.to_string(), ui.tab == tab, Message::ThreadsTab(tab));
        let new = self.store.can_start_thread(&ui.channel_id, false).then(|| {
            let ask = places::PlaceMsg::AskThread(ui.channel_id.clone(), None);
            button(text(t_("+ New", "+ Nuovo")).size(12).font(SEMIBOLD))
                .padding([4, 10])
                .style(primary)
                .on_press(places::msg(ask))
        });
        let fixed = row![
            tab(t_("Active", "Attivi"), Tab::Active),
            tab(t_("Archived", "Archiviati"), Tab::Archived),
            tab(t_("Private archived", "Privati archiviati"), Tab::Private),
            iced::widget::space::horizontal(),
            new
        ]
        .spacing(6)
        .align_y(Vertical::Center);
        let mut list = Column::new().spacing(6);
        let mut shown = 0;
        let threads: Vec<&Channel> = if ui.tab == Tab::Active {
            self.store.active_threads(&ui.channel_id)
        } else {
            // One opened again meanwhile is among the active ones.
            let listed = ui.archived.iter().filter_map(|id| self.store.thread(id));
            listed
                .filter(|t| t.archived() && self.store.can(&t.id, permissions::VIEW_CHANNEL))
                .collect()
        };
        for t in threads {
            list = list.push(thread_button(t));
            shown += 1;
        }
        let end = ListEnd {
            loading: ui.loading.then(|| t_("Loading…", "Caricamento…")),
            error: ui
                .error
                .as_ref()
                .map(|e| tf!("Threads unavailable: {e}", "Thread non disponibili: {e}")),
            empty: (shown == 0).then(|| match ui.tab {
                Tab::Active => t_("No active threads.", "Nessun thread attivo."),
                _ => t_("No archived threads.", "Nessun thread archiviato."),
            }),
            more: ui
                .next
                .is_some()
                .then(|| t_("Show older threads", "Mostra thread più vecchi")),
            on_more: Message::MoreThreads,
        };
        found::panel(t_("Threads", "Thread"), Some(fixed.into()), end.add_to(list))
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

pub(super) fn details(t: &Channel) -> String {
    let mut parts = Vec::new();
    if let Some(n) = t.message_count {
        parts.push(match n {
            1 => t_("1 message", "1 messaggio").to_string(),
            n => tf!("{n} messages", "{n} messaggi"),
        });
    }
    if t.joined() {
        parts.push(t_("joined", "ci sei").to_string());
    }
    parts.extend(state(t).map(str::to_string));
    parts.join(" · ")
}

fn thread_button<'a>(t: &Channel) -> Element<'a, Message> {
    let id = t.id.clone();
    let row = button(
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
    .style(ghost);
    context::RightClick::new(row, move |at| places::msg(places::PlaceMsg::Menu(id.clone(), at))).into()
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
