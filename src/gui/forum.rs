//! A forum: a channel made of posts, each one a thread. Its posts are asked
//! when it is opened, searched or filtered, never while typing.

use std::collections::HashMap;

use iced::widget::column;

use super::found::ListEnd;
use super::places::PlaceMsg;
use super::*;
use crate::discord::models::{Channel, PostsPage, ThreadList, POST_PINNED};
use crate::discord::rest::{PostQuery, MAX_THREAD_NAME};

/// Most posts asked: further back a search is better.
const MAX_POSTS: usize = 200;

#[derive(Debug, Clone)]
pub enum ForumMsg {
    Input(String),
    Search,
    Tag(Option<String>),
    /// The newest first, or the latest active.
    ByCreation(bool),
    More,
    Loaded(u64, Result<Box<PostsPage>, String>),
}

#[derive(Default)]
pub struct Forum {
    query: PostQuery,
    input: String,
    /// What a search found: only these are shown.
    found: Option<Vec<String>>,
    /// Who wrote each post and how it starts.
    starts: HashMap<String, (String, String, String)>,
    more: bool,
    loading: bool,
    error: Option<String>,
    /// Number of the last request: answers to older ones are ignored.
    request: u64,
}

/// A choice in a row of them.
pub(super) fn chip<'a>(label: String, on: bool, on_press: Message) -> Element<'a, Message> {
    button(text(label).size(12).shaping(Shaping::Advanced))
        .padding([4, 10])
        .style(style::tab(on))
        .on_press(on_press)
        .into()
}

impl Gui {
    /// The open channel is a forum: its posts.
    pub(super) fn open_forum(&mut self, id: &str) -> Task<Message> {
        self.forum = Forum {
            query: PostQuery {
                forum: id.to_string(),
                ..Default::default()
            },
            request: self.forum.request,
            ..Default::default()
        };
        self.fetch_posts()
    }

    pub(super) fn forum_update(&mut self, m: ForumMsg) -> Task<Message> {
        let f = &mut self.forum;
        match m {
            ForumMsg::Input(s) => {
                f.input = s.chars().take(MAX_THREAD_NAME).collect();
                return Task::none();
            }
            ForumMsg::Loaded(request, result) => {
                if request == f.request {
                    f.loading = false;
                    match result {
                        Ok(page) => self.add_posts(*page),
                        Err(e) => f.error = Some(e),
                    }
                }
                return Task::none();
            }
            ForumMsg::More if f.loading => return Task::none(),
            ForumMsg::More => return self.fetch_posts(),
            ForumMsg::Search => f.query.name = f.input.trim().to_string(),
            ForumMsg::Tag(tag) => f.query.tag = tag,
            ForumMsg::ByCreation(on) => f.query.by_creation = on,
        }
        f.query.offset = 0;
        f.found = (!f.query.name.is_empty()).then(Vec::new);
        self.fetch_posts()
    }

    fn fetch_posts(&mut self) -> Task<Message> {
        if !self.store.can_read_history(&self.forum.query.forum) {
            return Task::none();
        }
        let f = &mut self.forum;
        f.request += 1;
        f.error = None;
        f.more = false;
        if self.demo {
            let page = crate::demo::posts(&f.query);
            self.add_posts(page);
            return Task::none();
        }
        let Some(client) = self.rest.clone() else {
            return Task::none();
        };
        f.loading = true;
        let (request, query) = (f.request, f.query.clone());
        Task::perform(
            async move {
                let page = client.posts(&query).await;
                page.map(Box::new).map_err(|e| format!("{e:#}"))
            },
            move |page| Message::Forum(ForumMsg::Loaded(request, page)),
        )
    }

    fn add_posts(&mut self, page: PostsPage) {
        let forum = self.forum.query.forum.clone();
        let Some(guild) = self.store.channel_guild.get(&forum).cloned() else {
            return;
        };
        let time = self.settings.time_format();
        let ours = |t: &Channel| t.parent_id.as_ref() == Some(&forum);
        let threads: Vec<Channel> = page.threads.into_iter().filter(ours).collect();
        let f = &mut self.forum;
        f.query.offset += threads.len();
        f.more = page.has_more && !threads.is_empty() && f.query.offset < MAX_POSTS;
        if let Some(found) = &mut f.found {
            found.extend(threads.iter().map(|t| t.id.clone()));
        }
        self.store.add_threads(
            &guild,
            ThreadList {
                threads,
                members: page.members,
                ..Default::default()
            },
        );
        for m in &page.first_messages {
            // Only of posts of this forum: the first message has their ID.
            if self.store.parent_channel(&m.channel_id) != forum {
                continue;
            }
            self.store.remember_author(m);
            let (author, said) = found::Row::new(m, &self.store, time).first_line();
            self.forum
                .starts
                .insert(m.channel_id.clone(), (m.author.id.clone(), author, said));
        }
    }

    pub(super) fn forum_view(&self, channel: &Channel) -> Element<'_, Message> {
        let f = &self.forum;
        let msg = Message::Forum;
        let field = text_input(
            t("Search the posts, then Enter", "Cerca nei post, poi Invio"),
            &f.input,
        )
        .on_input(move |s| msg(ForumMsg::Input(s)))
        .on_submit(msg(ForumMsg::Search))
        .size(14)
        .padding(9)
        .style(input);
        let new = self.store.can_post(&channel.id).then(|| {
            button(text(t("New post", "Nuovo post")).size(13).font(SEMIBOLD))
                .padding([9, 14])
                .style(primary)
                .on_press(Message::Place(PlaceMsg::AskPost(channel.id.clone())))
        });
        let tag = f.query.tag.as_deref();
        let mut tags = vec![chip(
            t("All", "Tutti").into(),
            tag.is_none(),
            msg(ForumMsg::Tag(None)),
        )];
        for x in &channel.available_tags {
            tags.push(chip(
                x.label(),
                tag == Some(x.id.as_str()),
                msg(ForumMsg::Tag(Some(x.id.clone()))),
            ));
        }
        let order = f.query.by_creation;
        let sort = row![
            chip(
                t("Latest active", "Ultima attività").into(),
                !order,
                msg(ForumMsg::ByCreation(false))
            ),
            chip(
                t("Newest", "Più nuovi").into(),
                order,
                msg(ForumMsg::ByCreation(true))
            ),
        ]
        .spacing(6);

        let mut list = Column::new().spacing(10);
        let mut shown = 0;
        for p in self.store.posts(&channel.id, tag, order) {
            if f.found.as_ref().is_some_and(|ids| !ids.contains(&p.id)) {
                continue;
            }
            list = list.push(self.post_card(channel, p));
            shown += 1;
        }
        let end = ListEnd {
            loading: f.loading.then(|| t("Loading…", "Caricamento…")),
            error: f
                .error
                .as_ref()
                .map(|e| tf!("Posts unavailable: {e}", "Post non disponibili: {e}")),
            empty: (shown == 0).then(|| t("No posts.", "Nessun post.")),
            more: f.more.then(|| t("Show more posts", "Mostra altri post")),
            on_more: msg(ForumMsg::More),
        };
        column![
            container(
                column![
                    row![field, new].spacing(8).align_y(Vertical::Center),
                    row![
                        container(Row::with_children(tags).spacing(6).wrap().vertical_spacing(6))
                            .width(Length::Fill),
                        sort
                    ]
                    .spacing(12),
                ]
                .spacing(10)
            )
            .padding(Padding {
                top: 12.0,
                right: 16.0,
                bottom: 8.0,
                left: 16.0
            }),
            scrollable(container(end.add_to(list)).padding([4, 16]))
                .direction(thin())
                .style(thin_scrollbar)
                .width(Length::Fill)
                .height(Length::Fill),
        ]
        .into()
    }

    fn post_card(&self, forum: &Channel, p: &Channel) -> Element<'_, Message> {
        let small = |s: String| text(s).size(12).color(pal::muted()).shaping(Shaping::Advanced);
        let pinned = (p.flags & POST_PINNED != 0)
            .then(|| text(t("Pinned", "In evidenza")).size(12).color(pal::yellow()));
        let tags = forum
            .available_tags
            .iter()
            .filter(|x| p.applied_tags.contains(&x.id));
        let tags: Vec<Element<'_, Message>> = tags.map(|x| small(x.label()).into()).collect();
        let head = (pinned.is_some() || !tags.is_empty())
            .then(|| row![pinned, Row::with_children(tags).spacing(8)].spacing(8));
        let start = self.forum.starts.get(&p.id).map(|(id, author, said)| {
            row![
                text(author.clone())
                    .size(13)
                    .font(SEMIBOLD)
                    .color(user_color(id))
                    .shaping(Shaping::Advanced),
                container(
                    text(said.clone())
                        .size(13)
                        .color(pal::muted())
                        .shaping(Shaping::Advanced)
                        .wrapping(text::Wrapping::None)
                )
                .clip(true)
                .width(Length::Fill),
            ]
            .spacing(6)
        });
        let last = p.last_message_id.as_ref().unwrap_or(&p.id);
        let when = crate::store::snowflake_ms(last)
            .and_then(|ms| i64::try_from(ms).ok())
            .and_then(chrono::DateTime::from_timestamp_millis)
            .map(|d| d.with_timezone(&chrono::Local))
            .map(|d| {
                let day = crate::text::day_label(d.date_naive());
                format!("{day} {}", d.format(self.settings.time_format()))
            });
        let mut details = threads::details(p);
        if let Some(w) = when {
            details = if details.is_empty() {
                w
            } else {
                format!("{details} · {w}")
            };
        }
        let card = button(
            column![
                head,
                text(p.name.clone().unwrap_or_default())
                    .size(15)
                    .font(BOLD)
                    .shaping(Shaping::Advanced),
                start,
                small(details),
            ]
            .spacing(4),
        )
        .width(Length::Fill)
        .padding([10, 14])
        .style(ghost)
        .on_press(Message::OpenThread(p.id.clone()));
        let id = p.id.clone();
        context::RightClick::new(card, move |at| Message::Place(PlaceMsg::Menu(id.clone(), at))).into()
    }
}
