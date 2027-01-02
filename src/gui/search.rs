//! Searching the messages of a channel, a server or a conversation: a panel
//! under the channel's header. Discord does the search, asked only with
//! Enter or a click on a filter, never while typing. A click on a result
//! goes to the message.

use std::collections::HashMap;

use chrono::NaiveDate;
use iced::widget::column;

use super::found::{ListEnd, Row};
use super::*;
use crate::discord::models::{MessageUpdate, SearchPage};
use crate::discord::rest::{Has, SearchQuery, MAX_SEARCH_CHARS};
use crate::store::Store;

/// Most results kept: further back a narrower search is better.
const MAX_ROWS: usize = 250;

fn input_id() -> iced::widget::Id {
    iced::widget::Id::new("search")
}

/// A filter that wants something written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Filter {
    From,
    Mentions,
    Since,
    Until,
}

#[derive(Debug, Clone)]
pub enum FilterMsg {
    /// Opens the choice, or takes the filter away.
    Toggle(Filter),
    Input(String),
    Person(String, String),
    Day,
}

/// A day as it is written: 31/12/2026 or 2026-12-31.
fn day(s: &str) -> Option<NaiveDate> {
    let s = s.trim();
    ["%d/%m/%Y", "%Y-%m-%d"]
        .iter()
        .find_map(|f| NaiveDate::parse_from_str(s, f).ok())
        .filter(|d| (2015..3000).contains(&chrono::Datelike::year(d)))
}

fn filter_id() -> iced::widget::Id {
    iced::widget::Id::new("search-filter")
}

#[derive(Debug, Default)]
pub struct Search {
    /// The server searched, or the conversation (direct messages).
    guild_id: Option<String>,
    channel_id: String,
    input: String,
    only_channel: bool,
    has: Option<Has>,
    from: Option<(String, String)>,
    mentions: Option<(String, String)>,
    since: Option<NaiveDate>,
    until: Option<NaiveDate>,
    /// The filter being chosen, what is written for it, and the people it
    /// can be.
    choosing: Option<Filter>,
    written: String,
    people: Vec<(String, String)>,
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

    pub fn edited(&mut self, u: &MessageUpdate, store: &Store) {
        if let Some(r) = self.rows.iter_mut().find(|r| r.message_id == u.id) {
            r.edited(u, store);
        }
    }

    /// Permissions changed: no results of channels we can no longer read.
    pub fn check_permissions(&mut self, store: &Store) {
        self.rows.retain(|r| store.can_read_history(&r.channel_id));
    }

    /// The results are of the place `channel_id` is in.
    fn fits(&self, store: &Store, channel_id: &str) -> bool {
        let guild = store.channel_guild.get(channel_id);
        guild == self.guild_id.as_ref()
            && (self.channel_id == channel_id
                || (guild.is_some() && self.asked.as_ref().is_none_or(|q| !q.only_channel)))
    }
}

impl Gui {
    pub(super) fn handle_search(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::ToggleSearch => {
                let Some(c) = self.toggle_panel(Panel::Search) else {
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
                return Task::batch([
                    iced::widget::operation::focus(input_id()),
                    self.request_small_images(),
                ]);
            }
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
            Message::SearchFilter(m) => return self.search_filter(m),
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
                if !self.store.can_read_history(&channel_id) {
                    return Task::none();
                }
                self.panel = None;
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

    fn search_filter(&mut self, m: FilterMsg) -> Task<Message> {
        let s = &mut self.search;
        match m {
            FilterMsg::Toggle(f) => {
                s.written.clear();
                let on = match f {
                    Filter::From => s.from.take().is_some(),
                    Filter::Mentions => s.mentions.take().is_some(),
                    Filter::Since => s.since.take().is_some(),
                    Filter::Until => s.until.take().is_some(),
                };
                let open = s.choosing == Some(f);
                s.choosing = (!on && !open).then_some(f);
                if on {
                    return self.start_search();
                }
                self.find_people();
                return iced::widget::operation::focus(filter_id());
            }
            FilterMsg::Input(t) => {
                s.written = t.chars().filter(|c| !c.is_control()).take(64).collect();
                self.find_people();
                return Task::none();
            }
            FilterMsg::Person(id, name) => match s.choosing {
                Some(Filter::From) => s.from = Some((id, name)),
                Some(Filter::Mentions) => s.mentions = Some((id, name)),
                _ => return Task::none(),
            },
            FilterMsg::Day => {
                let day = day(&s.written);
                match s.choosing {
                    Some(Filter::Since) if day.is_some() => s.since = day,
                    Some(Filter::Until) if day.is_some() => s.until = day,
                    _ => return Task::none(),
                }
            }
        }
        self.search.choosing = None;
        self.start_search()
    }

    fn find_people(&mut self) {
        let s = &mut self.search;
        s.people = if matches!(s.choosing, Some(Filter::From | Filter::Mentions)) {
            self.store.choices_for(&s.channel_id, 5, &[], &s.written)
        } else {
            Vec::new()
        };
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
        let filtered = s.has.is_some()
            || s.from.is_some()
            || s.mentions.is_some()
            || s.since.is_some()
            || s.until.is_some();
        s.asked = (!content.is_empty() || filtered).then(|| SearchQuery {
            guild_id: s.guild_id.clone(),
            channel_id: s.channel_id.clone(),
            only_channel: s.only_channel || s.guild_id.is_none(),
            content,
            has: s.has,
            from: s.from.as_ref().map(|(id, _)| id.clone()),
            mentions: s.mentions.as_ref().map(|(id, _)| id.clone()),
            since: s.since,
            until: s.until,
        });
        self.fetch_results()
    }

    fn fetch_results(&mut self) -> Task<Message> {
        let Some(query) = self.search.asked.clone() else {
            return Task::none();
        };
        if !self.store.can_read_history(&query.channel_id) {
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
            if !here
                || known
                || self.search.rows.len() >= MAX_ROWS
                || !self.store.can_read_history(&m.channel_id)
            {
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

/// What the filter being chosen wants: a day, or someone.
fn filter_choice(s: &Search, f: Filter) -> Element<'_, Message> {
    let msg = Message::SearchFilter;
    let days = matches!(f, Filter::Since | Filter::Until);
    let hint = if days {
        t("Day/month/year, then Enter", "Giorno/mese/anno, poi Invio")
    } else {
        t("Who?", "Chi?")
    };
    let field = text_input(hint, &s.written)
        .id(filter_id())
        .on_input(move |s| msg(FilterMsg::Input(s)))
        .on_submit_maybe(days.then(|| msg(FilterMsg::Day)))
        .size(13)
        .padding(8)
        .style(input);
    let wrong = (days && s.written.trim().len() >= 10 && day(&s.written).is_none()).then(|| {
        text(t("This is not a day.", "Questo non è un giorno."))
            .size(12)
            .color(pal::red())
    });
    let people = s.people.iter().take(8).map(|(id, name)| {
        button(text(name).size(13).shaping(Shaping::Advanced))
            .width(Length::Fill)
            .padding([5, 8])
            .style(list_item(false))
            .on_press(msg(FilterMsg::Person(id.clone(), name.clone())))
            .into()
    });
    column![field, wrong, Column::with_children(people)]
        .spacing(4)
        .into()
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
    let filter = |f, label: &'static str, chosen: Option<String>| {
        let on = chosen.is_some() || s.choosing == Some(f);
        let label = chosen.map_or_else(|| format!("{label}…"), |c| format!("{label} {c} ×"));
        forum::chip(label, on, Message::SearchFilter(FilterMsg::Toggle(f)))
    };
    let person = |p: &Option<(String, String)>| p.as_ref().map(|(_, name)| name.clone());
    let date = |d: Option<NaiveDate>| d.map(|d| d.format("%d/%m/%Y").to_string());
    for c in [
        filter(Filter::From, t("From", "Da"), person(&s.from)),
        filter(Filter::Mentions, t("Mentions", "Menziona"), person(&s.mentions)),
        filter(Filter::Since, t("Since", "Dal"), date(s.since)),
        filter(Filter::Until, t("Before", "Prima del"), date(s.until)),
    ] {
        chips = chips.push(c);
    }
    let choice = s.choosing.map(|f| filter_choice(s, f));
    let fixed = column![field, chips.wrap().vertical_spacing(6), choice].spacing(8);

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
    let end = ListEnd {
        loading: s.loading.then(|| t("Searching…", "Ricerca…")),
        error: s
            .error
            .as_ref()
            .map(|e| tf!("Search failed: {e}", "Ricerca non riuscita: {e}")),
        empty: (s.asked.is_some() && s.rows.is_empty()).then(|| t("Nothing found.", "Nessun risultato.")),
        more: s
            .next
            .is_some()
            .then(|| t("Show older results", "Mostra risultati più vecchi")),
        on_more: Message::MoreResults,
    };
    let title = t("Search messages", "Cerca nei messaggi");
    found::panel(title, Some(fixed.into()), end.add_to(list))
}
