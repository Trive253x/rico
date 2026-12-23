//! Searching the messages of a channel, a server or a conversation: a panel
//! under the channel's header. Discord does the search, asked only with
//! Enter or a click on a filter, never while typing. A click on a result
//! goes to the message.

use std::collections::HashMap;

use iced::widget::column;

use super::found::Row;
use super::*;
use crate::discord::models::SearchPage;
use crate::discord::rest::{Has, SearchQuery, MAX_SEARCH_CHARS};
use crate::store::Store;

/// Most results kept: further back a narrower search is better.
const MAX_ROWS: usize = 250;

fn input_id() -> iced::widget::Id {
    iced::widget::Id::new("search")
}

#[derive(Debug, Default)]
pub struct Search {
    pub open: bool,
    /// The server searched, or the conversation (direct messages).
    guild_id: Option<String>,
    channel_id: String,
    input: String,
    only_channel: bool,
    has: Option<Has>,
    /// What the results answer.
    asked: Option<SearchQuery>,
    pub rows: Vec<Row>,
    total: u64,
    /// Results older than this one are the next page.
    next: Option<String>,
    loading: bool,
    error: Option<String>,
    /// Number of the last request: answers to older ones are ignored.
    request: u64,
}

impl Search {
    #[cfg(test)]
    pub fn request(&self) -> u64 {
        self.request
    }

    /// The message no longer exists: its text must not stay on screen.
    pub fn forget(&mut self, message_id: &str) {
        self.rows.retain(|r| r.message_id != message_id);
    }

    pub fn edited(&mut self, message_id: &str, content: &str, store: &Store) {
        if let Some(r) = self.rows.iter_mut().find(|r| r.message_id == message_id) {
            r.edited(content, store);
        }
    }

    /// Permissions changed: no results of channels we can no longer read.
    pub fn check_permissions(&mut self, store: &Store) {
        self.rows.retain(|r| can_read(store, &r.channel_id));
    }

    /// The results are of the place `channel_id` is in.
    fn fits(&self, store: &Store, channel_id: &str) -> bool {
        let guild = store.channel_guild.get(channel_id);
        guild == self.guild_id.as_ref()
            && (self.channel_id == channel_id
                || (guild.is_some() && self.asked.as_ref().is_none_or(|q| !q.only_channel)))
    }
}

fn can_read(store: &Store, channel_id: &str) -> bool {
    store.can(
        channel_id,
        permissions::VIEW_CHANNEL | permissions::READ_MESSAGE_HISTORY,
    )
}

impl Gui {
    pub(super) fn search_shown(&self) -> bool {
        self.search.open
            && self
                .store
                .current
                .as_deref()
                .is_some_and(|c| can_read(&self.store, c))
    }

    pub(super) fn handle_search(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::ToggleSearch => {
                if self.search_shown() {
                    self.search.open = false;
                    return Task::none();
                }
                let Some(c) = self.store.current.clone().filter(|c| can_read(&self.store, c)) else {
                    return Task::none();
                };
                if !self.search.fits(&self.store, &c) {
                    self.search = Search {
                        guild_id: self.store.channel_guild.get(&c).cloned(),
                        request: self.search.request,
                        ..Default::default()
                    };
                }
                self.search.channel_id = c;
                self.search.open = true;
                self.pins.open = false;
                self.threads.open = false;
                return Task::batch([
                    iced::widget::operation::focus(input_id()),
                    self.request_small_images(),
                ]);
            }
            Message::CloseSearch => self.search.open = false,
            Message::SearchInput(s) => self.search.input = s.chars().take(MAX_SEARCH_CHARS).collect(),
            Message::SearchSubmit => return self.start_search(),
            Message::SearchOnlyChannel(only) if only != self.search.only_channel => {
                self.search.only_channel = only;
                return self.start_search();
            }
            Message::SearchHas(has) => {
                self.search.has = if self.search.has == Some(has) {
                    None
                } else {
                    Some(has)
                };
                return self.start_search();
            }
            Message::MoreResults if !self.search.loading => return self.fetch_results(),
            Message::SearchLoaded { request, result } if request == self.search.request => {
                self.search.loading = false;
                match result {
                    Ok(page) => {
                        self.add_results(&page);
                        return self.request_small_images();
                    }
                    Err(e) => self.search.error = Some(e),
                }
            }
            Message::OpenResult {
                channel_id,
                message_id,
            } => {
                if !can_read(&self.store, &channel_id) {
                    return Task::none();
                }
                self.search.open = false;
                let open = if self.store.current.as_deref() == Some(channel_id.as_str()) {
                    Task::none()
                } else {
                    self.open_channel(channel_id)
                };
                return Task::batch([open, self.jump_to(message_id, 0)]);
            }
            _ => {}
        }
        Task::none()
    }

    /// A new search with what is written and chosen. With nothing to look
    /// for the results go away and nothing is asked.
    fn start_search(&mut self) -> Task<Message> {
        let s = &mut self.search;
        s.rows.clear();
        s.total = 0;
        s.next = None;
        s.error = None;
        s.loading = false;
        // An answer still on its way is no longer wanted.
        s.request += 1;
        let content = s.input.trim().to_string();
        s.asked = (!content.is_empty() || s.has.is_some()).then(|| SearchQuery {
            guild_id: s.guild_id.clone(),
            channel_id: s.channel_id.clone(),
            only_channel: s.only_channel || s.guild_id.is_none(),
            content,
            has: s.has,
        });
        self.fetch_results()
    }

    fn fetch_results(&mut self) -> Task<Message> {
        let Some(query) = self.search.asked.clone() else {
            return Task::none();
        };
        if !can_read(&self.store, &query.channel_id) {
            return Task::none();
        }
        self.search.request += 1;
        self.search.error = None;
        let request = self.search.request;
        if self.demo {
            self.add_results(&crate::demo::search(&query, &self.store.channel_guild));
            return self.request_small_images();
        }
        let Some(client) = self.rest.clone() else {
            return Task::none();
        };
        self.search.loading = true;
        let before = self.search.next.clone();
        Task::perform(
            async move {
                client
                    .search(&query, before.as_deref())
                    .await
                    .map(Box::new)
                    .map_err(|e| format!("{e:#}"))
            },
            move |result| Message::SearchLoaded { request, result },
        )
    }

    fn add_results(&mut self, page: &SearchPage) {
        let Some(asked) = self.search.asked.clone() else {
            return;
        };
        if self.search.next.is_none() {
            self.search.total = page.total_results;
        }
        // The threads of some results may not be known yet.
        if let Some(g) = &asked.guild_id {
            self.store.add_threads(
                g,
                crate::discord::models::ThreadList {
                    threads: page.threads.clone(),
                    members: page.members.clone(),
                    ..Default::default()
                },
            );
        }
        let time = self.settings.time_format();
        for m in &page.messages {
            // Only channels of the place searched that we can read.
            let here = if asked.only_channel {
                m.channel_id == asked.channel_id
            } else {
                self.store.channel_guild.get(&m.channel_id) == asked.guild_id.as_ref()
            };
            let known = self.search.rows.iter().any(|r| r.message_id == m.id);
            if !here || known || self.search.rows.len() >= MAX_ROWS || !can_read(&self.store, &m.channel_id) {
                continue;
            }
            self.store.remember_author(m);
            let mut row = Row::new(m, &self.store, time);
            if !asked.only_channel {
                row.place = Some(self.store.channel_label(&m.channel_id));
            }
            self.search.rows.push(row);
        }
        // Discord counts the results from the page's start: more are left if
        // they are not all here. The same start again would never end.
        let oldest = page
            .messages
            .iter()
            .map(|m| &m.id)
            .min_by(|a, b| crate::discord::models::cmp_snowflake(a, b))
            .cloned();
        let more = page.total_results > page.messages.len() as u64
            && self.search.rows.len() < MAX_ROWS
            && oldest != self.search.next;
        self.search.next = oldest.filter(|_| more);
    }
}

pub fn view<'a>(
    s: &'a Search,
    store: &'a Store,
    images: &'a HashMap<String, Preview>,
) -> Element<'a, Message> {
    let field = text_input(t("Search, then Enter", "Cerca, poi Invio"), &s.input)
        .id(input_id())
        .on_input(Message::SearchInput)
        .on_submit(Message::SearchSubmit)
        .padding(9)
        .style(input);
    let chip = |label: &'a str, active: bool, on_press: Message| {
        button(text(label).size(12))
            .on_press(on_press)
            .padding([4, 9])
            .style(style::tab(active))
    };
    let mut chips = row![].spacing(6);
    if s.guild_id.is_some() {
        chips = chips
            .push(chip(
                t("Whole server", "Tutto il server"),
                !s.only_channel,
                Message::SearchOnlyChannel(false),
            ))
            .push(chip(
                t("This channel", "Questo canale"),
                s.only_channel,
                Message::SearchOnlyChannel(true),
            ));
    }
    for (label, has) in [
        (t("Images", "Immagini"), Has::Image),
        (t("Files", "File"), Has::File),
        (t("Links", "Link"), Has::Link),
    ] {
        chips = chips.push(chip(label, s.has == Some(has), Message::SearchHas(has)));
    }
    let fixed = column![field, chips.wrap().vertical_spacing(6)].spacing(8);

    let mut list = Column::new().spacing(6);
    if s.total > 0 {
        let label = if s.total == 1 {
            t("1 result", "1 risultato").to_string()
        } else {
            tf!("{} results", "{} risultati", s.total)
        };
        list = list.push(container(text(label).size(12).color(pal::muted())).padding([0, 10]));
    }
    for r in &s.rows {
        let open = Message::OpenResult {
            channel_id: r.channel_id.clone(),
            message_id: r.message_id.clone(),
        };
        list = list.push(found::row_view(r, store, images, open));
    }
    let note = if s.loading {
        Some(t("Searching…", "Ricerca…").to_string())
    } else if let Some(e) = &s.error {
        Some(tf!("Search failed: {e}", "Ricerca non riuscita: {e}"))
    } else if s.asked.is_some() && s.rows.is_empty() {
        Some(t("Nothing found.", "Nessun risultato.").to_string())
    } else {
        None
    };
    if let Some(note) = note {
        list = list.push(
            container(text(note).size(13).color(pal::muted()).shaping(Shaping::Advanced)).padding([6, 10]),
        );
    }
    if !s.loading && (s.next.is_some() || s.error.is_some()) {
        let label = if s.error.is_some() {
            t("Try again", "Riprova")
        } else {
            t("Show older results", "Mostra risultati più vecchi")
        };
        list = list.push(
            button(text(label).size(12))
                .on_press(Message::MoreResults)
                .padding([6, 10])
                .style(ghost),
        );
    }
    let title = t("Search messages", "Cerca nei messaggi");
    found::panel(title, Message::CloseSearch, Some(fixed.into()), list)
}
