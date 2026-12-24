//! The pinned messages of the open channel: a panel under the channel's
//! header, asked to Discord only when it is opened. A click on a pin goes to
//! the message, however old it is.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use super::found::Row;
use super::*;
use crate::discord::models::{Pin, PinsPage};
use crate::store::Store;

/// Opened again within this time, the same channel's pins are not asked again.
const FRESH: Duration = Duration::from_secs(60);
/// Most pins kept (Discord allows 250 per channel).
const MAX_PINS: usize = 250;
#[derive(Debug, Default)]
pub struct Pins {
    pub open: bool,
    /// The channel `rows` are of.
    pub channel_id: String,
    pub rows: Vec<Row>,
    /// Where the next page starts, if there is one.
    next: Option<String>,
    loading: bool,
    error: Option<String>,
    loaded_at: Option<Instant>,
    /// Number of the last request: answers to older ones are ignored.
    request: u64,
}

impl Pins {
    #[cfg(test)]
    pub fn request(&self) -> u64 {
        self.request
    }

    fn fresh(&self, channel_id: &str) -> bool {
        self.channel_id == channel_id && self.loaded_at.is_some_and(|t| t.elapsed() < FRESH)
    }

    /// The message no longer exists: its text must not stay on screen.
    pub fn forget(&mut self, message_id: &str) {
        self.rows.retain(|r| r.message_id != message_id);
    }

    /// The message changed: asked again at the next opening.
    pub fn stale(&mut self, message_id: &str) {
        if self.rows.iter().any(|r| r.message_id == message_id) {
            self.loaded_at = None;
        }
    }
}

impl Gui {
    /// We can see the pins of the channel (as Discord: they are history).
    pub(super) fn can_see_pins(&self, channel_id: &str) -> bool {
        self.store.can(
            channel_id,
            permissions::VIEW_CHANNEL | permissions::READ_MESSAGE_HISTORY,
        )
    }

    /// The channel whose pins are on screen.
    pub(super) fn pins_shown(&self) -> Option<&str> {
        let c = self.store.current.as_deref()?;
        (self.pins.open && self.pins.channel_id == c && self.can_see_pins(c)).then_some(c)
    }

    pub(super) fn handle_pins(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::TogglePins => {
                if self.pins_shown().is_some() {
                    self.pins.open = false;
                    return Task::none();
                }
                let Some(c) = self.store.current.clone().filter(|c| self.can_see_pins(c)) else {
                    return Task::none();
                };
                self.search.open = false;
                self.threads.open = false;
                if !self.pins.fresh(&c) {
                    self.pins = Pins {
                        channel_id: c,
                        request: self.pins.request,
                        ..Default::default()
                    };
                    self.pins.open = true;
                    return self.fetch_pins();
                }
                self.pins.open = true;
            }
            Message::ClosePins => self.pins.open = false,
            Message::MorePins if !self.pins.loading => return self.fetch_pins(),
            Message::PinsLoaded { request, result } if request == self.pins.request => {
                self.pins.loading = false;
                match result {
                    Ok(page) => {
                        self.add_pins(&page);
                        return self.request_small_images();
                    }
                    Err(e) => self.pins.error = Some(e),
                }
            }
            Message::OpenPin(id) => {
                self.pins.open = false;
                return self.jump_to(id, 0);
            }
            _ => {}
        }
        Task::none()
    }

    fn add_pins(&mut self, page: &PinsPage) {
        let channel_id = self.pins.channel_id.clone();
        for p in &page.items {
            self.store.remember_author(&p.message);
        }
        let time = self.settings.time_format();
        for Pin { message, .. } in &page.items {
            let known = self.pins.rows.iter().any(|r| r.message_id == message.id);
            if message.channel_id == channel_id && !known && self.pins.rows.len() < MAX_PINS {
                self.pins.rows.push(Row::new(message, &self.store, time));
            }
        }
        // The same start again would load the same page for ever.
        let next = page.items.last().map(|p| p.pinned_at.clone());
        let more = page.has_more && self.pins.rows.len() < MAX_PINS && next != self.pins.next;
        self.pins.next = next.filter(|_| more);
        self.pins.loaded_at = Some(Instant::now());
    }

    fn fetch_pins(&mut self) -> Task<Message> {
        let channel_id = self.pins.channel_id.clone();
        if !self.can_see_pins(&channel_id) {
            return Task::none();
        }
        self.pins.request += 1;
        self.pins.error = None;
        let request = self.pins.request;
        if self.demo {
            self.add_pins(&crate::demo::pins(&channel_id));
            return self.request_small_images();
        }
        let Some(client) = self.rest.clone() else {
            return Task::none();
        };
        self.pins.loading = true;
        let before = self.pins.next.clone();
        Task::perform(
            async move {
                client
                    .pins(&channel_id, before.as_deref())
                    .await
                    .map(Box::new)
                    .map_err(|e| format!("{e:#}"))
            },
            move |result| Message::PinsLoaded { request, result },
        )
    }
}

pub fn view<'a>(
    pins: &'a Pins,
    store: &'a Store,
    images: &'a HashMap<String, Preview>,
) -> Element<'a, Message> {
    let mut list = Column::new().spacing(6);
    for r in &pins.rows {
        list = list.push(found::row_view(
            r,
            store,
            images,
            Message::OpenPin(r.message_id.clone()),
        ));
    }
    let note = if pins.loading {
        Some(t("Loading…", "Caricamento…").to_string())
    } else if let Some(e) = &pins.error {
        Some(tf!(
            "Pinned messages unavailable: {e}",
            "Messaggi fissati non disponibili: {e}"
        ))
    } else if pins.rows.is_empty() {
        Some(
            t(
                "No pinned messages in this channel.",
                "Nessun messaggio fissato in questo canale.",
            )
            .to_string(),
        )
    } else {
        None
    };
    if let Some(note) = note {
        list = list.push(
            container(text(note).size(13).color(pal::muted()).shaping(Shaping::Advanced)).padding([6, 10]),
        );
    }
    if !pins.loading && (pins.next.is_some() || pins.error.is_some()) {
        let label = if pins.error.is_some() {
            t("Try again", "Riprova")
        } else {
            t("Show older pins", "Mostra quelli più vecchi")
        };
        list = list.push(
            button(text(label).size(12))
                .on_press(Message::MorePins)
                .padding([6, 10])
                .style(ghost),
        );
    }

    let title = t("Pinned messages", "Messaggi fissati");
    found::panel(title, Message::ClosePins, None, list)
}
