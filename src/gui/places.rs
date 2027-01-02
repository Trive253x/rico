//! What can be done with a channel, a thread or a conversation: its menu
//! (read, mute, notifications, and for threads name, archive, lock), and the
//! windows to start a thread, write a post, pin a message.
//!
//! Everything is sent only on a click, once, and after looking again at
//! whether it still can be done.

use iced::widget::column;

use super::social::{main_button, one_line, only_in_discord, small, window_frame};
use super::*;
use crate::discord::models::{
    Channel, ForumTag, GuildNotifySettings, MAX_POST_TAGS, TAG_REQUIRED, THREAD_ALL, THREAD_MENTIONS,
    THREAD_NOTHING,
};
use crate::discord::rest::{Notify, ThreadChange, MAX_MESSAGE_CHARS, MAX_THREAD_NAME};
use crate::store::Level;

#[derive(Debug, Clone)]
pub enum PlaceMsg {
    /// The menu of a channel, category, thread or conversation.
    Menu(String, iced::Point),
    /// Another page of the open menu.
    Page(Page),
    /// The choices to mute a conversation, from another menu.
    AskMute(String, iced::Point),
    Close,
    Read(String),
    CopyLink(String),
    CopyId(String),
    /// A new thread in a channel, from a message or not.
    AskThread(String, Option<String>),
    AskRename(String),
    AskDelete(String),
    /// A message of the open channel, pinned after a question.
    AskPin(String),
    AskPost(String),
    Name(String),
    Private,
    Body(text_editor::Action),
    Tag(String),
    /// The button of the open window.
    Confirm,
    Run(Op),
    Done(Op, Result<Answer, String>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Main,
    Mute,
    Level,
}

/// What is asked to Discord.
#[derive(Debug, Clone)]
pub enum Op {
    Notify(String, Notify),
    /// What a thread we are in notifies.
    ThreadFlags(String, u64),
    Change(String, ThreadChange),
    Delete(String),
    Start {
        channel_id: String,
        message_id: Option<String>,
        name: String,
        private: bool,
    },
    Post {
        forum: String,
        name: String,
        content: String,
        tags: Vec<String>,
    },
    Pin {
        channel_id: String,
        message_id: String,
        on: bool,
    },
}

#[derive(Debug, Clone)]
pub enum Answer {
    Done,
    Settings(Box<GuildNotifySettings>),
    Thread(Box<Channel>),
}

pub enum Window {
    Menu {
        id: String,
        at: iced::Point,
        page: Page,
    },
    Thread {
        channel_id: String,
        message_id: Option<String>,
        name: String,
        private: bool,
    },
    Rename {
        id: String,
        name: String,
    },
    Delete {
        id: String,
    },
    Pin {
        channel_id: String,
        message_id: String,
    },
    Post {
        forum: String,
        name: String,
        body: text_editor::Content,
        tags: Vec<String>,
    },
}

#[derive(Default)]
pub struct Places {
    pub(super) window: Option<Window>,
    /// A request is under way: nothing else is sent meanwhile.
    busy: bool,
    error: Option<String>,
}

pub(super) fn msg(m: PlaceMsg) -> Message {
    Message::Place(m)
}

fn name_id() -> iced::widget::Id {
    iced::widget::Id::new("place-name")
}

/// What the window asks for, once it is complete.
fn wanted(w: &Window, store: &Store) -> Option<Op> {
    let written = |name: &str| Some(name.trim().to_string()).filter(|n| !n.is_empty());
    Some(match w {
        Window::Menu { .. } => return None,
        Window::Thread {
            channel_id,
            message_id,
            name,
            private,
        } => Op::Start {
            channel_id: channel_id.clone(),
            message_id: message_id.clone(),
            name: written(name)?,
            private: *private,
        },
        Window::Rename { id, name } => Op::Change(id.clone(), ThreadChange::Name(written(name)?)),
        Window::Delete { id } => Op::Delete(id.clone()),
        Window::Pin {
            channel_id,
            message_id,
        } => Op::Pin {
            channel_id: channel_id.clone(),
            message_id: message_id.clone(),
            on: true,
        },
        Window::Post {
            forum,
            name,
            body,
            tags,
        } => {
            let needs_tag = store.forum(forum)?.flags & TAG_REQUIRED != 0;
            let content = written(&body.text())?;
            if content.chars().count() > MAX_MESSAGE_CHARS || (needs_tag && tags.is_empty()) {
                return None;
            }
            Op::Post {
                forum: forum.clone(),
                name: written(name)?,
                content,
                tags: tags.clone(),
            }
        }
    })
}

/// The tags we can give to a post.
fn tags_of<'a>(store: &'a Store, forum: &str) -> impl Iterator<Item = &'a ForumTag> {
    let all = store.manages_threads(forum);
    let tags = store.forum(forum).map(|c| c.available_tags.as_slice());
    tags.unwrap_or_default()
        .iter()
        .filter(move |t| all || !t.moderated)
}

async fn ask(client: &Rest, op: &Op, guild: Option<String>) -> anyhow::Result<Answer> {
    let thread = |c: Channel| Answer::Thread(Box::new(c));
    Ok(match op {
        Op::Notify(id, change) => {
            let settings = client.set_channel_notify(guild.as_deref(), id, *change).await?;
            Answer::Settings(Box::new(settings))
        }
        Op::ThreadFlags(id, flags) => client.set_thread_flags(id, *flags).await.map(|()| Answer::Done)?,
        Op::Change(id, change) => thread(client.change_thread(id, change).await?),
        Op::Delete(id) => client.delete_thread(id).await.map(|()| Answer::Done)?,
        Op::Start {
            channel_id,
            message_id,
            name,
            private,
        } => thread(
            client
                .new_thread(channel_id, message_id.as_deref(), name, *private)
                .await?,
        ),
        Op::Post {
            forum,
            name,
            content,
            tags,
        } => thread(client.new_post(forum, name, content, tags).await?),
        Op::Pin {
            channel_id,
            message_id,
            on,
        } => client
            .pin(channel_id, message_id, *on)
            .await
            .map(|()| Answer::Done)?,
    })
}

impl Gui {
    fn place_open(&mut self, w: Window) {
        self.places.error = None;
        self.places.window = Some(w);
    }

    pub(super) fn place_update(&mut self, m: PlaceMsg) -> Task<Message> {
        match m {
            PlaceMsg::Menu(id, at) => self.place_open(Window::Menu {
                id,
                at,
                page: Page::Main,
            }),
            PlaceMsg::AskMute(id, at) => {
                self.social.window = None;
                self.place_open(Window::Menu {
                    id,
                    at,
                    page: Page::Mute,
                });
            }
            PlaceMsg::Page(to) => {
                if let Some(Window::Menu { page, .. }) = &mut self.places.window {
                    *page = to;
                }
            }
            PlaceMsg::Close => self.places.window = None,
            PlaceMsg::Read(id) => {
                self.places.window = None;
                let latest = self.store.latest_message(&id);
                self.store.mark_read(&id, latest.as_deref());
                return self.ack(id);
            }
            PlaceMsg::CopyLink(id) => {
                self.places.window = None;
                let guild = self.store.channel_guild.get(&id).map_or("@me", String::as_str);
                return iced::clipboard::write(format!("https://discord.com/channels/{guild}/{id}"));
            }
            PlaceMsg::CopyId(id) => {
                self.places.window = None;
                return iced::clipboard::write(id);
            }
            PlaceMsg::AskThread(channel_id, message_id) => {
                if !self.store.can_start_thread(&channel_id, false) {
                    return Task::none();
                }
                self.panel = None;
                self.place_open(Window::Thread {
                    channel_id,
                    message_id,
                    name: String::new(),
                    private: false,
                });
                return iced::widget::operation::focus(name_id());
            }
            PlaceMsg::AskRename(id) => {
                let name = self.store.thread(&id).and_then(|t| t.name.clone());
                self.place_open(Window::Rename {
                    id,
                    name: name.unwrap_or_default(),
                });
                return iced::widget::operation::focus(name_id());
            }
            PlaceMsg::AskDelete(id) => self.place_open(Window::Delete { id }),
            PlaceMsg::AskPin(message_id) => {
                if let Some(channel_id) = self.store.current.clone() {
                    self.place_open(Window::Pin {
                        channel_id,
                        message_id,
                    });
                }
            }
            PlaceMsg::AskPost(forum) => {
                if self.store.can_post(&forum) {
                    self.place_open(Window::Post {
                        forum,
                        name: String::new(),
                        body: text_editor::Content::new(),
                        tags: Vec::new(),
                    });
                    return iced::widget::operation::focus(name_id());
                }
            }
            PlaceMsg::Name(s) => {
                if let Some(
                    Window::Thread { name, .. } | Window::Rename { name, .. } | Window::Post { name, .. },
                ) = &mut self.places.window
                {
                    *name = one_line(&s, MAX_THREAD_NAME);
                }
            }
            PlaceMsg::Private => {
                if let Some(Window::Thread { private, .. }) = &mut self.places.window {
                    *private = !*private;
                }
            }
            PlaceMsg::Body(action) => {
                if let Some(Window::Post { body, .. }) = &mut self.places.window {
                    body.perform(action);
                }
            }
            PlaceMsg::Tag(id) => {
                if let Some(Window::Post { tags, .. }) = &mut self.places.window {
                    if let Some(i) = tags.iter().position(|t| *t == id) {
                        tags.remove(i);
                    } else if tags.len() < MAX_POST_TAGS {
                        tags.push(id);
                    }
                }
            }
            PlaceMsg::Confirm => {
                let op = self.places.window.as_ref().and_then(|w| wanted(w, &self.store));
                if let Some(op) = op {
                    return self.place_run(op);
                }
            }
            PlaceMsg::Run(op) => return self.place_run(op),
            PlaceMsg::Done(op, result) => return self.place_done(op, result),
        }
        Task::none()
    }

    /// Only what makes sense now: a click can be late.
    fn place_allowed(&self, op: &Op) -> bool {
        let s = &self.store;
        match op {
            Op::Notify(id, _) => s.is_dm(id) || s.channel_guild.contains_key(id),
            Op::ThreadFlags(id, _) => s.thread(id).is_some_and(Channel::joined),
            Op::Change(id, ThreadChange::Locked(_)) | Op::Delete(id) => {
                s.thread(id).is_some() && s.manages_threads(id)
            }
            Op::Change(id, _) => s.can_change_thread(id),
            Op::Start {
                channel_id,
                message_id,
                private,
                ..
            } => {
                let found = |m: &String| s.find_message(channel_id, m).is_some();
                message_id.as_ref().is_none_or(found) && s.can_start_thread(channel_id, *private)
            }
            Op::Post { forum, tags, .. } => {
                s.can_post(forum) && tags.iter().all(|t| tags_of(s, forum).any(|x| x.id == *t))
            }
            Op::Pin { channel_id, .. } => s.can_pin(channel_id),
        }
    }

    fn place_run(&mut self, op: Op) -> Task<Message> {
        if self.places.busy || !self.place_allowed(&op) {
            return Task::none();
        }
        self.places.error = None;
        if self.demo {
            // What is only ours changes, and the threads; nothing is written
            // for the others.
            match &op {
                Op::Notify(id, change) => self.store.demo_notify(id, *change),
                Op::ThreadFlags(..) => return self.place_done(op, Ok(Answer::Done)),
                Op::Change(id, change) => {
                    if let Some(mut t) = self.store.thread(id).cloned() {
                        match change {
                            ThreadChange::Name(n) => t.name = Some(n.clone()),
                            ThreadChange::Archived(on) => {
                                t.thread_metadata.get_or_insert_default().archived = *on;
                            }
                            ThreadChange::Locked(on) => {
                                t.thread_metadata.get_or_insert_default().locked = *on;
                            }
                        }
                        return self.place_done(op, Ok(Answer::Thread(Box::new(t))));
                    }
                }
                _ => self.status = Some((only_in_discord(), false)),
            }
            self.places.window = None;
            return Task::none();
        }
        let Some(client) = self.rest.clone() else {
            return Task::none();
        };
        let guild = match &op {
            Op::Notify(id, _) => self.store.channel_guild.get(id).cloned(),
            _ => None,
        };
        self.places.busy = true;
        Task::perform(
            async move {
                let answer = ask(&client, &op, guild).await;
                (op, answer.map_err(|e| rest::join_error(&e)))
            },
            |(op, answer)| msg(PlaceMsg::Done(op, answer)),
        )
    }

    fn place_done(&mut self, op: Op, result: Result<Answer, String>) -> Task<Message> {
        self.places.busy = false;
        let answer = match result {
            Ok(a) => a,
            Err(e) => {
                // In the window that asked; a menu has no room for it.
                if matches!(self.places.window, None | Some(Window::Menu { .. })) {
                    self.places.window = None;
                    self.status = Some((e, true));
                } else {
                    self.places.error = Some(e);
                }
                return Task::none();
            }
        };
        self.places.window = None;
        // What the gateway will also say: shown at once.
        match (op, answer) {
            (_, Answer::Settings(s)) => self.store.set_notify_settings(*s),
            (Op::ThreadFlags(id, flags), _) => self.store.set_member(&id, Some(flags)),
            (Op::Pin { message_id, on, .. }, _) => {
                if on {
                    self.pins.outdated();
                } else {
                    self.pins.forget(&message_id);
                }
            }
            (Op::Delete(id), _) => {
                if let Some(t) = self.store.thread(&id).cloned() {
                    let parent = t.parent_id.clone();
                    let open = self.store.current.as_deref() == Some(id.as_str());
                    self.store.delete_channel(&t);
                    if let Some(parent) = parent.filter(|_| open) {
                        return self.open_channel(parent);
                    }
                }
            }
            (op, Answer::Thread(t)) => {
                let parent = t.parent_id.clone().unwrap_or_default();
                let Some(guild) = self.store.channel_guild.get(&parent).cloned() else {
                    return Task::none();
                };
                let id = t.id.clone();
                self.store.upsert_thread(*t, &guild);
                // One we have just started opens, and we are in it.
                if matches!(op, Op::Start { .. } | Op::Post { .. }) && self.store.thread(&id).is_some() {
                    self.store.set_joined(&id, true);
                    return self.update(Message::OpenThread(id));
                }
            }
            _ => {}
        }
        Task::none()
    }

    /// The menu of a channel, category, thread or conversation.
    fn place_menu(&self, id: &str, page: Page) -> Vec<context::Line> {
        use context::Line;
        let s = &self.store;
        let item = |label, m| Line::Item {
            label,
            danger: false,
            on_press: Box::new(msg(m)),
        };
        let run = |label, on, op| Line::Choice {
            label,
            on,
            on_press: Box::new(msg(PlaceMsg::Run(op))),
        };
        let own = || id.to_string();
        let back = || {
            [
                item(t("‹ Back", "‹ Indietro"), PlaceMsg::Page(Page::Main)),
                Line::Split,
            ]
        };
        let mut lines = Vec::new();
        match page {
            Page::Mute => {
                if !s.is_dm(id) {
                    lines.extend(back());
                }
                if s.muted_itself(id) {
                    lines.push(run(
                        t("Unmute", "Riattiva"),
                        false,
                        Op::Notify(own(), Notify::Unmute),
                    ));
                    lines.push(Line::Split);
                }
                for (label, minutes) in [
                    (t("Mute for 15 minutes", "Silenzia per 15 minuti"), Some(15)),
                    (t("Mute for 1 hour", "Silenzia per 1 ora"), Some(60)),
                    (t("Mute for 8 hours", "Silenzia per 8 ore"), Some(8 * 60)),
                    (t("Mute for 24 hours", "Silenzia per 24 ore"), Some(24 * 60)),
                    (t("Until I turn it back on", "Finché non lo riattivo"), None),
                ] {
                    lines.push(run(label, false, Op::Notify(own(), Notify::Mute(minutes))));
                }
            }
            Page::Level => {
                lines.extend(back());
                let chosen = s.own_level(id);
                let thread = s.thread(id).is_some();
                let level = |code: u8, flag| {
                    if thread {
                        Op::ThreadFlags(own(), flag)
                    } else {
                        Op::Notify(own(), Notify::Level(code))
                    }
                };
                // A thread without a choice follows its channel, and Discord
                // has no way back to that.
                if !thread {
                    let same = t("As the server", "Come il server");
                    lines.push(run(same, chosen.is_none(), level(3, 0)));
                }
                for (label, l, code, flag) in [
                    (t("All messages", "Tutti i messaggi"), Level::All, 0, THREAD_ALL),
                    (
                        t("Only mentions", "Solo menzioni"),
                        Level::Mentions,
                        1,
                        THREAD_MENTIONS,
                    ),
                    (t("Nothing", "Niente"), Level::Nothing, 2, THREAD_NOTHING),
                ] {
                    lines.push(run(label, chosen == Some(l), level(code, flag)));
                }
            }
            Page::Main => {
                if s.unread.contains(id) || s.mentions(id) > 0 {
                    lines.push(item(
                        t("Mark as read", "Segna come già letto"),
                        PlaceMsg::Read(own()),
                    ));
                }
                let thread = s.thread(id);
                if thread.is_none() {
                    lines.push(item(
                        if s.muted_itself(id) {
                            t("Muted ›", "Silenziato ›")
                        } else {
                            t("Mute ›", "Silenzia ›")
                        },
                        PlaceMsg::Page(Page::Mute),
                    ));
                }
                if thread.is_none_or(Channel::joined) {
                    lines.push(item(
                        t("Notifications ›", "Notifiche ›"),
                        PlaceMsg::Page(Page::Level),
                    ));
                }
                if let Some(c) = thread {
                    lines.extend(Self::thread_lines(s, c));
                }
                lines.push(Line::Split);
                // A category is not a place one can go to.
                let category = s.guild_of(id).is_some_and(|g| {
                    let mut all = g.channels.iter();
                    all.any(|c| c.id == id && c.kind == kind::CATEGORY)
                });
                if !category {
                    lines.push(item(t("Copy link", "Copia link"), PlaceMsg::CopyLink(own())));
                }
                lines.push(item(t("Copy ID", "Copia ID"), PlaceMsg::CopyId(own())));
                if thread.is_some() && s.manages_threads(id) {
                    lines.push(Line::Split);
                    lines.push(Line::Item {
                        label: t("Delete thread…", "Elimina il thread…"),
                        danger: true,
                        on_press: Box::new(msg(PlaceMsg::AskDelete(own()))),
                    });
                }
            }
        }
        lines
    }

    /// What only threads have in their menu.
    fn thread_lines(s: &Store, c: &Channel) -> Vec<context::Line> {
        use context::Line;
        let id = &c.id;
        let item = |label, m: Message| Line::Item {
            label,
            danger: false,
            on_press: Box::new(m),
        };
        let change = |label, c| item(label, msg(PlaceMsg::Run(Op::Change(id.clone(), c))));
        let mut lines = Vec::new();
        if !c.archived() {
            let label = if c.joined() {
                t("Leave the thread", "Esci dal thread")
            } else {
                t("Join the thread", "Entra nel thread")
            };
            lines.push(item(label, Message::SetThreadJoined(id.clone(), !c.joined())));
        }
        if s.can_change_thread(id) {
            lines.push(Line::Split);
            if !c.archived() {
                lines.push(item(
                    t("Rename…", "Rinomina…"),
                    msg(PlaceMsg::AskRename(id.clone())),
                ));
            }
            lines.push(if c.archived() {
                change(t("Open again", "Riapri"), ThreadChange::Archived(false))
            } else {
                change(t("Archive", "Archivia"), ThreadChange::Archived(true))
            });
            if s.manages_threads(id) && !c.archived() {
                let locked = c.thread_metadata.as_ref().is_some_and(|m| m.locked);
                lines.push(if locked {
                    change(
                        t("Allow replies", "Riapri alle risposte"),
                        ThreadChange::Locked(false),
                    )
                } else {
                    change(
                        t("Close to replies", "Chiudi alle risposte"),
                        ThreadChange::Locked(true),
                    )
                });
            }
        }
        lines
    }

    /// The open menu or window, if any, as a layer.
    pub(super) fn places_view(&self) -> Option<Element<'_, Message>> {
        let ui = &self.places;
        let w = ui.window.as_ref()?;
        let close = msg(PlaceMsg::Close);
        let ready = (!ui.busy && wanted(w, &self.store).is_some()).then(|| msg(PlaceMsg::Confirm));
        let label = |s: &'static str| text(s).size(12).color(pal::muted());
        let name_field = |hint: &'static str, name: &str| {
            text_input(hint, name)
                .id(name_id())
                .on_input(|s| msg(PlaceMsg::Name(s)))
                .on_submit_maybe(ready.clone().filter(|_| !matches!(w, Window::Post { .. })))
                .size(14)
                .padding(9)
                .style(input)
        };
        let said = |channel: &str, id: &str| {
            let m = self.store.find_message(channel, id)?;
            let row = found::Row::new(m, &self.store, self.settings.time_format());
            Some(row.quote())
        };
        let (title, body, action): (String, Element<'_, Message>, _) = match w {
            Window::Menu { id, at, page } => {
                return Some(context::layer(*at, self.place_menu(id, *page), close))
            }
            Window::Thread {
                channel_id,
                message_id,
                name,
                private,
            } => {
                let from = message_id.as_ref().and_then(|m| said(channel_id, m));
                // Private ones do not start from a message.
                let hide = message_id.is_none() && self.store.can_start_thread(channel_id, true);
                let hide = hide.then(|| {
                    button(
                        row![
                            specials::mark(*private, true),
                            text(t(
                                "Private: only who is added sees it",
                                "Privato: lo vede solo chi viene aggiunto"
                            ))
                            .size(13)
                        ]
                        .spacing(8)
                        .align_y(Vertical::Center),
                    )
                    .padding([4, 0])
                    .style(name_link)
                    .on_press(msg(PlaceMsg::Private))
                });
                (
                    t("New thread", "Nuovo thread").into(),
                    column![from, label(t("Name", "Nome")), name_field("", name), hide]
                        .spacing(8)
                        .into(),
                    main_button(t("Create", "Crea"), ready),
                )
            }
            Window::Rename { name, .. } => (
                t("Name of the thread", "Nome del thread").into(),
                name_field("", name).into(),
                main_button(t("Save", "Salva"), ready),
            ),
            Window::Delete { id } => (
                tf!("Delete {}?", "Eliminare {}?", self.store.channel_label(id)),
                text(t(
                    "All its messages are deleted for everyone. It cannot be undone.",
                    "Tutti i suoi messaggi vengono eliminati per tutti. Non si può annullare.",
                ))
                .size(13)
                .into(),
                button(text(t("Delete", "Elimina")).size(13).font(SEMIBOLD))
                    .padding([5, 14])
                    .style(control(Control::Leave))
                    .on_press_maybe(ready)
                    .into(),
            ),
            Window::Pin {
                channel_id,
                message_id,
            } => (
                t("Pin this message?", "Fissare questo messaggio?").into(),
                column![
                    said(channel_id, message_id),
                    label(t(
                        "Everyone in the channel will see that you pinned it.",
                        "Tutti nel canale vedranno che l'hai fissato.",
                    ))
                ]
                .spacing(8)
                .into(),
                main_button(t("Pin", "Fissa"), ready),
            ),
            Window::Post {
                forum,
                name,
                body,
                tags,
            } => {
                let mut choices: Vec<Element<'_, Message>> = Vec::new();
                for tag in tags_of(&self.store, forum) {
                    let on = tags.contains(&tag.id);
                    choices.push(forum::chip(tag.label(), on, msg(PlaceMsg::Tag(tag.id.clone()))));
                }
                let needed = self
                    .store
                    .forum(forum)
                    .is_some_and(|c| c.flags & TAG_REQUIRED != 0);
                let tags_label = (!choices.is_empty()).then(|| {
                    label(if needed {
                        t("Tags (at least one, up to 5)", "Etichette (almeno una, fino a 5)")
                    } else {
                        t("Tags (up to 5)", "Etichette (fino a 5)")
                    })
                });
                let editor = text_editor(body)
                    .on_action(|a| msg(PlaceMsg::Body(a)))
                    .min_height(90)
                    .max_height(200)
                    .size(14)
                    .padding(9)
                    .style(style::editor);
                let count = body.text().trim().chars().count();
                let long = (count > MAX_MESSAGE_CHARS).then(|| {
                    text(tf!(
                        "Too long: {count} characters, {MAX_MESSAGE_CHARS} at most.",
                        "Troppo lungo: {count} caratteri, al massimo {MAX_MESSAGE_CHARS}."
                    ))
                    .size(12)
                    .color(pal::red())
                });
                (
                    tf!(
                        "New post in {}",
                        "Nuovo post in {}",
                        self.store.channel_label(forum)
                    ),
                    column![
                        label(t("Title", "Titolo")),
                        name_field("", name),
                        label(t("Message", "Messaggio")),
                        editor,
                        long,
                        tags_label,
                        Row::with_children(choices).spacing(6).wrap().vertical_spacing(6),
                    ]
                    .spacing(8)
                    .into(),
                    main_button(t("Post", "Pubblica"), ready),
                )
            }
        };
        let cancel = small(t("Cancel", "Annulla"), Some(close.clone()));
        Some(window_frame(
            title,
            body,
            ui.error.as_deref(),
            row![cancel, action],
            close,
        ))
    }
}
