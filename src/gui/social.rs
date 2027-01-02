//! Blocking and ignoring people, the nickname and the note we give them,
//! private groups, and joining a server with an invite.
//!
//! Every request here comes from a click. Joining servers and making groups
//! are what Discord watches most against spam: they are asked once and never
//! again by themselves, and a captcha is only reported.

use iced::widget::column;

use super::*;
use crate::discord::models::{Channel, Invite, Relationship};
use crate::links;
use crate::store::groups;

/// Longest note and nickname (Discord's limits), and name of a group.
const MAX_NOTE: usize = 256;
const MAX_NICKNAME: usize = 32;
const MAX_GROUP_NAME: usize = 100;
const WINDOW: f32 = 400.0;

/// Something to ask Discord.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Op {
    Block(String),
    Ignore(String, bool),
    Nickname(String, String),
    Note(String, String),
    Join(String),
    /// A new group with these friends.
    Create(Vec<String>),
    Add(String, Vec<String>),
    TakeOut(String, String),
    Rename(String, String),
    Leave(String),
}

/// What Discord answered, when it says something.
#[derive(Debug, Clone)]
pub enum Answer {
    Done,
    Group(Box<Channel>),
    Joined(Box<Invite>),
}

#[derive(Debug, Clone)]
pub enum SocialMsg {
    Close,
    Run(Op),
    Done(Op, Result<Answer, String>),
    /// The fields of a profile.
    NicknameInput(String),
    NoteInput(text_editor::Action),
    NoteLoaded(String, Result<String, String>),
    /// The list of friends for a new group, with one already chosen.
    NewGroup(Option<String>),
    AddTo(String),
    Filter(String),
    Choose(String),
    /// The menu of a group.
    Menu(String, iced::Point),
    AskRename(String),
    NameInput(String),
    AskLeave(String),
    /// Someone out of a group: (group, person).
    AskTakeOut(String, String),
    /// "Join a server", with the code of an invite or to be written.
    Join(Option<String>),
    InviteInput(String),
    LookUp,
    Found(String, Result<Box<Invite>, String>),
    GoTo(String),
}

pub enum Window {
    Block {
        user_id: String,
        name: String,
    },
    /// Friends to choose; `group`: who they are added to, or a new one.
    Friends {
        group: Option<String>,
        filter: String,
        chosen: Vec<String>,
    },
    Menu {
        group: String,
        at: iced::Point,
    },
    Rename {
        group: String,
        name: String,
    },
    Leave {
        group: String,
    },
    TakeOut {
        group: String,
        user_id: String,
    },
    Join {
        input: String,
        looking: bool,
        invite: Option<Box<Invite>>,
    },
}

/// What only we see of the person whose profile is open.
pub struct Personal {
    user_id: String,
    nickname: String,
    note: text_editor::Content,
    /// The note as Discord has it; `None` until it arrives.
    saved_note: Option<String>,
}

#[derive(Default)]
pub struct Social {
    pub(super) window: Option<Window>,
    /// A request is under way: nothing else is sent meanwhile.
    busy: bool,
    error: Option<String>,
    personal: Option<Personal>,
}

impl Social {
    /// The server of the invite being looked at, for its picture.
    pub(super) fn invite_icon(&self) -> Option<String> {
        let Some(Window::Join { invite: Some(i), .. }) = &self.window else {
            return None;
        };
        let g = i.guild.as_ref()?;
        media::guild_icon_url(&g.id, g.icon.as_deref(), ICON_PX)
    }
}

pub(super) fn nickname_id() -> iced::widget::Id {
    iced::widget::Id::new("profile-nickname")
}

pub(super) fn note_id() -> iced::widget::Id {
    iced::widget::Id::new("profile-note")
}

fn window_input() -> iced::widget::Id {
    iced::widget::Id::new("social-window")
}

fn msg(m: SocialMsg) -> Message {
    Message::Social(m)
}

/// At most `n` characters, without line breaks.
pub(super) fn one_line(s: &str, n: usize) -> String {
    s.chars().filter(|c| !c.is_control()).take(n).collect()
}

pub(super) fn only_in_discord() -> String {
    t("Nothing is sent in the demo.", "Nella demo non si invia nulla.").into()
}

impl Gui {
    pub(super) fn social_open(&mut self, window: Window) {
        self.social.error = None;
        self.social.window = Some(window);
    }

    /// The nickname and the note of the profile being opened.
    pub(super) fn load_personal(&mut self, user_id: &str) -> Task<Message> {
        if self.store.me_id() == Some(user_id) {
            self.social.personal = None;
            return Task::none();
        }
        self.social.personal = Some(Personal {
            user_id: user_id.to_string(),
            nickname: self.store.nickname(user_id).unwrap_or_default().to_string(),
            note: text_editor::Content::new(),
            saved_note: self.demo.then(String::new),
        });
        let Some(client) = self.rest.clone().filter(|_| !self.demo) else {
            return Task::none();
        };
        let id = user_id.to_string();
        Task::perform(
            async move {
                let note = client.note(&id).await.map_err(|e| format!("{e:#}"));
                (id, note)
            },
            |(id, note)| msg(SocialMsg::NoteLoaded(id, note)),
        )
    }

    pub(super) fn social_update(&mut self, m: SocialMsg) -> Task<Message> {
        match m {
            SocialMsg::Close => self.social.window = None,
            SocialMsg::Run(op) => return self.social_run(op),
            SocialMsg::Done(op, result) => return self.social_done(op, result),
            SocialMsg::NicknameInput(s) => {
                if let Some(p) = &mut self.social.personal {
                    p.nickname = one_line(&s, MAX_NICKNAME);
                }
            }
            SocialMsg::NoteInput(action) => {
                if let Some(p) = self.social.personal.as_mut().filter(|p| p.saved_note.is_some()) {
                    let before = p.note.text();
                    p.note.perform(action);
                    if p.note.text().trim_end().chars().count() > MAX_NOTE {
                        p.note = text_editor::Content::with_text(&before);
                    }
                }
            }
            SocialMsg::NoteLoaded(id, result) => {
                if let Some(p) = self.social.personal.as_mut().filter(|p| p.user_id == id) {
                    match result {
                        Ok(note) => {
                            p.note = text_editor::Content::with_text(&note);
                            p.saved_note = Some(note);
                        }
                        // It stays closed: writing would lose what is there.
                        Err(e) => tracing::warn!("note not read: {e}"),
                    }
                }
            }
            SocialMsg::NewGroup(first) => {
                let chosen = first.into_iter().filter(|id| self.store.is_friend(id)).collect();
                return self.choose_friends(None, chosen);
            }
            SocialMsg::AddTo(group) => return self.choose_friends(Some(group), Vec::new()),
            SocialMsg::Filter(s) => {
                if let Some(Window::Friends { filter, .. }) = &mut self.social.window {
                    *filter = one_line(&s, 64);
                }
            }
            SocialMsg::Choose(id) => {
                if let Some(Window::Friends { chosen, group, .. }) = &mut self.social.window {
                    if let Some(i) = chosen.iter().position(|c| *c == id) {
                        chosen.remove(i);
                    } else if chosen.len() < self.store.group_room(group.as_deref()) {
                        chosen.push(id);
                    }
                }
            }
            SocialMsg::Menu(group, at) => {
                if self.store.group(&group).is_some() {
                    self.social_open(Window::Menu { group, at });
                }
            }
            SocialMsg::AskRename(group) => {
                let name = self.store.group(&group).and_then(|c| c.name.clone());
                let name = name.unwrap_or_default();
                self.social_open(Window::Rename { group, name });
                return iced::widget::operation::focus(window_input());
            }
            SocialMsg::NameInput(s) => {
                if let Some(Window::Rename { name, .. }) = &mut self.social.window {
                    *name = one_line(&s, MAX_GROUP_NAME);
                }
            }
            SocialMsg::AskLeave(group) => self.social_open(Window::Leave { group }),
            SocialMsg::AskTakeOut(group, user_id) => self.social_open(Window::TakeOut { group, user_id }),
            SocialMsg::Join(code) => {
                let known = code.is_some();
                self.social_open(Window::Join {
                    input: code
                        .map(|c| format!("https://discord.gg/{c}"))
                        .unwrap_or_default(),
                    looking: false,
                    invite: None,
                });
                if known {
                    return self.look_up();
                }
                return iced::widget::operation::focus(window_input());
            }
            SocialMsg::InviteInput(s) => {
                if let Some(Window::Join {
                    input,
                    invite,
                    looking,
                }) = &mut self.social.window
                {
                    *input = one_line(&s, 200);
                    *invite = None;
                    *looking = false;
                    self.social.error = None;
                }
            }
            SocialMsg::LookUp => return self.look_up(),
            SocialMsg::Found(code, result) => {
                if let Some(Window::Join {
                    input,
                    invite,
                    looking,
                }) = &mut self.social.window
                {
                    // Another one may have been written meanwhile.
                    if *looking && links::written_invite(input).as_deref() == Some(code.as_str()) {
                        *looking = false;
                        match result {
                            Ok(i) if i.guild.is_some() => *invite = Some(i),
                            Ok(_) => {
                                self.social.error = Some(
                                    t(
                                        "This is not an invite to a server.",
                                        "Questo non è un invito a un server.",
                                    )
                                    .into(),
                                );
                            }
                            Err(e) => self.social.error = Some(e),
                        }
                        return self.request_small_images();
                    }
                }
            }
            SocialMsg::GoTo(guild_id) => {
                self.social.window = None;
                if let Some(i) = self.store.guilds.iter().position(|g| g.id == guild_id) {
                    return self.update(Message::SelectGuild(Some(i)));
                }
            }
        }
        Task::none()
    }

    fn choose_friends(&mut self, group: Option<String>, chosen: Vec<String>) -> Task<Message> {
        self.social_open(Window::Friends {
            group,
            filter: String::new(),
            chosen,
        });
        Task::batch([
            iced::widget::operation::focus(window_input()),
            self.request_small_images(),
        ])
    }

    fn look_up(&mut self) -> Task<Message> {
        let Some(Window::Join { input, looking, .. }) = &mut self.social.window else {
            return Task::none();
        };
        if *looking {
            return Task::none();
        }
        let Some(code) = links::written_invite(input) else {
            self.social.error = Some(
                t(
                    "Write an invite, such as https://discord.gg/abc123.",
                    "Scrivi un invito, per esempio https://discord.gg/abc123.",
                )
                .into(),
            );
            return Task::none();
        };
        self.social.error = None;
        *looking = true;
        if self.demo {
            let found = Ok(Box::new(crate::demo::invite(&code)));
            return self.social_update(SocialMsg::Found(code, found));
        }
        let Some(client) = self.rest.clone() else {
            *looking = false;
            return Task::none();
        };
        Task::perform(
            async move {
                let found = client.invite(&code).await;
                let found = found.map(Box::new).map_err(|e| rest::join_error(&e));
                (code, found)
            },
            |(code, found)| msg(SocialMsg::Found(code, found)),
        )
    }

    /// Only what makes sense now: a click can be late.
    fn allowed(&self, op: &Op) -> bool {
        let s = &self.store;
        let person = |id: &str| media::valid_id(id) && s.me_id() != Some(id);
        match op {
            Op::Block(id) | Op::Ignore(id, _) | Op::Note(id, _) => person(id),
            Op::Nickname(id, name) => s.is_friend(id) && s.nickname(id).unwrap_or_default() != name,
            Op::Join(code) => links::valid_invite(code),
            Op::Create(people) => {
                (2..=groups::MAX_OTHERS).contains(&people.len()) && people.iter().all(|p| s.is_friend(p))
            }
            Op::Add(group, people) => {
                s.group(group).is_some()
                    && !people.is_empty()
                    && people.len() <= s.group_room(Some(group))
                    && people.iter().all(|p| s.is_friend(p))
            }
            Op::TakeOut(group, id) => s.owns_group(group) && person(id),
            Op::Rename(group, _) | Op::Leave(group) => s.group(group).is_some(),
        }
    }

    pub(super) fn social_run(&mut self, op: Op) -> Task<Message> {
        if self.social.busy || !self.allowed(&op) {
            return Task::none();
        }
        self.social.error = None;
        if self.demo {
            // What is only ours changes; nobody is invited nor contacted.
            return match op {
                Op::Block(..) | Op::Ignore(..) | Op::Nickname(..) | Op::Note(..) => {
                    self.social_done(op, Ok(Answer::Done))
                }
                _ => {
                    self.social.window = None;
                    self.status = Some((only_in_discord(), false));
                    Task::none()
                }
            };
        }
        let Some(client) = self.rest.clone() else {
            return Task::none();
        };
        self.social.busy = true;
        Task::perform(
            async move {
                let answer = ask(&client, &op).await.map_err(|e| rest::join_error(&e));
                (op, answer)
            },
            |(op, answer)| msg(SocialMsg::Done(op, answer)),
        )
    }

    fn social_done(&mut self, op: Op, result: Result<Answer, String>) -> Task<Message> {
        self.social.busy = false;
        let answer = match result {
            Ok(a) => a,
            Err(e) => {
                // In the window that asked, or at the bottom.
                if self.social.window.is_some() {
                    self.social.error = Some(e);
                } else {
                    self.status = Some((e, true));
                }
                return Task::none();
            }
        };
        let relation = |id: &str, kind, nickname| Relationship {
            id: id.to_string(),
            kind,
            user: None,
            nickname,
            user_ignored: None,
        };
        // What Discord will also say with a gateway event: shown at once.
        match op {
            Op::Block(id) => self.store.upsert_relationship(relation(&id, 2, None)),
            Op::Ignore(id, on) => self.store.set_ignored(&id, on),
            Op::Nickname(id, name) => {
                let name = Some(name).filter(|n| !n.is_empty());
                self.store.upsert_relationship(relation(&id, 1, Some(name)));
                return Task::none();
            }
            Op::Note(id, note) => {
                if let Some(p) = self.social.personal.as_mut().filter(|p| p.user_id == id) {
                    p.saved_note = Some(note);
                }
                return Task::none();
            }
            Op::Leave(_) | Op::TakeOut(..) | Op::Add(..) | Op::Rename(..) => {}
            Op::Join(_) | Op::Create(_) => {}
        }
        self.social.window = None;
        match answer {
            Answer::Done => Task::none(),
            Answer::Group(c) => self.update(Message::DmOpened(Ok(c))),
            Answer::Joined(i) => {
                let name = i.guild.map(|g| g.name).unwrap_or_default();
                self.status = Some((
                    if i.show_verification_form {
                        tf!(
                            "You joined {name}: accept its rules in the official client to write there.",
                            "Sei in {name}: per scrivere accetta le regole dal client ufficiale."
                        )
                    } else {
                        tf!("You joined {name}.", "Sei entrato in {name}.")
                    },
                    false,
                ));
                Task::none()
            }
        }
    }
}

async fn ask(client: &Rest, op: &Op) -> anyhow::Result<Answer> {
    match op {
        Op::Block(id) => client.block(id).await?,
        Op::Ignore(id, on) => client.ignore(id, *on).await?,
        Op::Nickname(id, name) => client.set_nickname(id, name).await?,
        Op::Note(id, note) => client.set_note(id, note).await?,
        Op::Join(code) => return Ok(Answer::Joined(Box::new(client.join(code).await?))),
        Op::Create(people) => return Ok(Answer::Group(Box::new(client.new_group(people).await?))),
        Op::Add(group, people) => {
            for id in people {
                client.group_person(group, id, true).await?;
            }
        }
        Op::TakeOut(group, id) => client.group_person(group, id, false).await?,
        Op::Rename(group, name) => client.rename_group(group, name).await?,
        Op::Leave(group) => client.leave_group(group).await?,
    }
    Ok(Answer::Done)
}

pub(super) fn small(label: &str, on_press: Option<Message>) -> Element<'_, Message> {
    button(text(label).size(13))
        .padding([5, 14])
        .style(ghost)
        .on_press_maybe(on_press)
        .into()
}

pub(super) fn main_button(label: &str, on_press: Option<Message>) -> Element<'_, Message> {
    button(text(label).size(13).font(SEMIBOLD))
        .padding([5, 14])
        .style(primary)
        .on_press_maybe(on_press)
        .into()
}

/// The open window, if any, as a layer.
pub(super) fn view<'a>(
    social: &'a Social,
    store: &'a Store,
    images: &'a HashMap<String, Preview>,
) -> Option<Element<'a, Message>> {
    let window = social.window.as_ref()?;
    let run = |op| (!social.busy).then(|| msg(SocialMsg::Run(op)));
    let cancel = || small(t("Cancel", "Annulla"), Some(msg(SocialMsg::Close)));
    let danger = |label, op| -> Element<'a, Message> {
        button(text(label).size(13).font(SEMIBOLD))
            .padding([5, 14])
            .style(control(Control::Leave))
            .on_press_maybe(run(op))
            .into()
    };
    let group_name = |id: &str| store.group(id).map(|c| store.dm_name(c)).unwrap_or_default();
    let question = |s: String| text(s).size(13).shaping(Shaping::Advanced);
    let (title, body, actions): (String, Element<'a, Message>, _) = match window {
        Window::Menu { group, at } => return Some(menu(group, *at)),
        Window::Block { user_id, name } => (
            tf!("Block {name}?", "Bloccare {name}?"),
            question(
                t(
                    "They cannot write to you nor call you, and you are no longer friends. In servers their messages are hidden.",
                    "Non potrà scriverti né chiamarti e non sarete più amici. Nei server i suoi messaggi saranno nascosti.",
                )
                .into(),
            )
            .into(),
            row![cancel(), danger(t("Block", "Blocca"), Op::Block(user_id.clone()))],
        ),
        Window::Leave { group } => (
            tf!("Leave {}?", "Lasciare {}?", group_name(group)),
            question(
                t(
                    "You can come back only if someone in the group adds you.",
                    "Potrai rientrare solo se qualcuno del gruppo ti aggiunge.",
                )
                .into(),
            )
            .into(),
            row![cancel(), danger(t("Leave", "Lascia"), Op::Leave(group.clone()))],
        ),
        Window::TakeOut { group, user_id } => (
            tf!(
                "Remove {} from the group?",
                "Togliere {} dal gruppo?",
                store.friend_name(user_id)
            ),
            question(group_name(group)).into(),
            row![
                cancel(),
                danger(t("Remove", "Togli"), Op::TakeOut(group.clone(), user_id.clone()))
            ],
        ),
        Window::Rename { group, name } => {
            let done = run(Op::Rename(group.clone(), name.trim().to_string()));
            (
                t("Name of the group", "Nome del gruppo").into(),
                text_input(t("No name: who is in it", "Senza nome: chi ne fa parte"), name)
                    .id(window_input())
                    .on_input(|s| msg(SocialMsg::NameInput(s)))
                    .on_submit_maybe(done.clone())
                    .size(14)
                    .padding(9)
                    .style(input)
                    .into(),
                row![cancel(), main_button(t("Save", "Salva"), done)],
            )
        }
        Window::Friends {
            group,
            filter,
            chosen,
        } => friends_window(group.as_deref(), filter, chosen, store, images, &run),
        Window::Join {
            input: written,
            looking,
            invite,
        } => {
            let guild = invite.as_ref().and_then(|i| i.guild.as_ref());
            let inside = guild.filter(|g| store.guild(&g.id).is_some());
            let action = match (invite, inside) {
                (_, Some(g)) => main_button(
                    t("Go to the server", "Vai al server"),
                    Some(msg(SocialMsg::GoTo(g.id.clone()))),
                ),
                (Some(i), None) => main_button(t("Join", "Entra"), run(Op::Join(i.code.clone()))),
                (None, _) => main_button(
                    t("Look", "Controlla"),
                    (!looking && !written.trim().is_empty()).then(|| msg(SocialMsg::LookUp)),
                ),
            };
            let field = text_input("https://discord.gg/…", written)
                .id(window_input())
                .on_input(|s| msg(SocialMsg::InviteInput(s)))
                .on_submit(msg(SocialMsg::LookUp))
                .size(14)
                .padding(9)
                .style(input);
            (
                t("Join a server", "Entra in un server").into(),
                column![
                    text(t("Link or code of the invite", "Link o codice d'invito"))
                        .size(12)
                        .color(pal::muted()),
                    field,
                    looking.then(|| text(t("Looking…", "Controllo…")).size(12).color(pal::muted())),
                    invite.as_deref().map(|i| invite_card(i, social, images)),
                ]
                .spacing(10)
                .into(),
                row![cancel(), action],
            )
        }
    };
    Some(window_frame(
        title,
        body,
        social.error.as_deref(),
        actions,
        msg(SocialMsg::Close),
    ))
}

/// A small window over everything, which a click outside closes.
pub(super) fn window_frame<'a>(
    title: String,
    body: Element<'a, Message>,
    error: Option<&'a str>,
    actions: Row<'a, Message>,
    close: Message,
) -> Element<'a, Message> {
    let error = error.map(|e| text(e).size(12).color(pal::red()).shaping(Shaping::Advanced));
    let card = container(
        column![
            text(title).size(16).font(BOLD).shaping(Shaping::Advanced),
            body,
            error,
            row![Space::new().width(Length::Fill), actions.spacing(8)],
        ]
        .spacing(12),
    )
    .width(WINDOW)
    .padding(18)
    .style(card);
    stack![
        mouse_area(
            container(Space::new().width(Length::Fill).height(Length::Fill))
                .width(Length::Fill)
                .height(Length::Fill)
                .style(backdrop)
        )
        .on_press(close),
        container(motion::drop_in(opaque(card), 0)).center(Length::Fill),
    ]
    .into()
}

fn friends_window<'a>(
    group: Option<&str>,
    filter: &str,
    chosen: &[String],
    store: &'a Store,
    images: &'a HashMap<String, Preview>,
    run: &dyn Fn(Op) -> Option<Message>,
) -> (String, Element<'a, Message>, Row<'a, Message>) {
    let wanted = filter.trim().to_lowercase();
    let room = store.group_room(group);
    let mut list = Column::new().spacing(2);
    let mut empty = true;
    for id in store.friends_to_add(group) {
        let name = store.friend_name(id);
        if !name.to_lowercase().contains(&wanted) {
            continue;
        }
        empty = false;
        let on = chosen.iter().any(|c| c == id);
        let image = store.avatar_url(None, id, AVATAR_PX).and_then(|u| images.get(&u));
        let press = (on || chosen.len() < room).then(|| msg(SocialMsg::Choose(id.to_string())));
        list = list.push(
            button(
                row![
                    avatar_with(&name, id, 28.0, image),
                    text(name.clone())
                        .size(14)
                        .width(Length::Fill)
                        .shaping(Shaping::Advanced),
                    specials::mark(on, true),
                ]
                .spacing(10)
                .align_y(Vertical::Center),
            )
            .width(Length::Fill)
            .padding([5, 8])
            .style(list_item(on))
            .on_press_maybe(press),
        );
    }
    if empty {
        list = list.push(
            text(t("No friends to add.", "Nessun amico da aggiungere."))
                .size(13)
                .color(pal::muted()),
        );
    }
    let count = text(tf!(
        "{} chosen, {room} at most",
        "{} scelti, al massimo {room}",
        chosen.len()
    ))
    .size(12)
    .color(pal::muted());
    let body = column![
        text_input(t("Search your friends", "Cerca tra gli amici"), filter)
            .id(window_input())
            .on_input(|s| msg(SocialMsg::Filter(s)))
            .size(14)
            .padding(9)
            .style(input),
        container(scrollable(list).direction(thin()).style(thin_scrollbar)).max_height(260),
        count,
    ]
    .spacing(10);
    let people = chosen.to_vec();
    let (title, action) = match group {
        Some(g) => (
            t("Add people", "Aggiungi persone"),
            main_button(
                t("Add", "Aggiungi"),
                run(Op::Add(g.to_string(), people)).filter(|_| !chosen.is_empty()),
            ),
        ),
        None => (
            t("New group", "Nuovo gruppo"),
            main_button(
                t("Create", "Crea"),
                run(Op::Create(people)).filter(|_| chosen.len() >= 2),
            ),
        ),
    };
    let cancel = small(t("Cancel", "Annulla"), Some(msg(SocialMsg::Close)));
    (title.into(), body.into(), row![cancel, action])
}

/// The server an invite leads to.
fn invite_card<'a>(
    i: &Invite,
    social: &Social,
    images: &'a HashMap<String, Preview>,
) -> Element<'a, Message> {
    let name = i.guild.as_ref().map(|g| g.name.clone()).unwrap_or_default();
    let image = social.invite_icon().and_then(|u| images.get(&u));
    let icon: Element<'a, Message> = match image {
        Some(Preview::Ready(h)) => img::Image::new(h.clone()).width(48).height(48).into(),
        _ => container(text(initials(&name)).font(BOLD))
            .center(48)
            .style(|_| {
                container::Style::default()
                    .background(pal::selected())
                    .border(iced::border::rounded(14))
            })
            .into(),
    };
    let online = i.approximate_presence_count.unwrap_or(0);
    let members = i.approximate_member_count.unwrap_or(0);
    let place = i.channel.as_ref().and_then(|c| c.name.as_deref());
    container(
        row![
            icon,
            column![
                text(name).font(BOLD).shaping(Shaping::Advanced),
                text(tf!(
                    "{online} online · {members} members",
                    "{online} in linea · {members} membri"
                ))
                .size(12)
                .color(pal::muted()),
                place.map(|c| {
                    text(tf!("It leads to #{c}", "Ti porta in #{c}"))
                        .size(12)
                        .color(pal::muted())
                        .shaping(Shaping::Advanced)
                }),
            ]
            .spacing(2),
        ]
        .spacing(12)
        .align_y(Vertical::Center),
    )
    .padding(12)
    .width(Length::Fill)
    .style(|_| {
        container::Style::default()
            .background(pal::bg())
            .border(iced::border::rounded(8))
    })
    .into()
}

fn menu<'a>(group: &str, at: iced::Point) -> Element<'a, Message> {
    use context::Line;
    let item = |label, danger, m| Line::Item {
        label,
        danger,
        on_press: Box::new(msg(m)),
    };
    let id = || group.to_string();
    context::layer(
        at,
        vec![
            item(
                t("Change name…", "Cambia nome…"),
                false,
                SocialMsg::AskRename(id()),
            ),
            item(
                t("Add people…", "Aggiungi persone…"),
                false,
                SocialMsg::AddTo(id()),
            ),
            Line::Item {
                label: t("Mute…", "Silenzia…"),
                danger: false,
                on_press: Box::new(places::msg(places::PlaceMsg::AskMute(id(), at))),
            },
            Line::Split,
            item(
                t("Leave the group…", "Lascia il gruppo…"),
                true,
                SocialMsg::AskLeave(id()),
            ),
        ],
        msg(SocialMsg::Close),
    )
}

/// An invite in a message: who sent it is known, not where it leads, so
/// Discord is asked only when one looks.
pub(super) fn invite_line<'a>(code: &str) -> Element<'a, Message> {
    container(
        row![
            column![
                text(t("Invite to a server", "Invito a un server"))
                    .size(12)
                    .color(pal::muted()),
                text(format!("discord.gg/{code}")).size(14).font(SEMIBOLD),
            ]
            .spacing(2)
            .width(Length::Fill),
            main_button(
                t("Look", "Vedi"),
                Some(msg(SocialMsg::Join(Some(code.to_string()))))
            ),
        ]
        .spacing(12)
        .align_y(Vertical::Center),
    )
    .padding(12)
    .max_width(420)
    .style(|_| {
        container::Style::default()
            .background(pal::panel())
            .border(iced::border::rounded(8))
    })
    .into()
}

/// In place of messages of blocked or ignored people.
pub(super) fn hidden_line<'a>(count: usize, key: String) -> Element<'a, Message> {
    let note = if count == 1 {
        t(
            "1 message from someone you blocked or ignore",
            "1 messaggio di una persona bloccata o ignorata",
        )
        .to_string()
    } else {
        tf!(
            "{count} messages from people you blocked or ignore",
            "{count} messaggi di persone bloccate o ignorate"
        )
    };
    container(
        row![
            text(note).size(13).color(pal::muted()).width(Length::Fill),
            button(text(t("Show", "Mostra")).size(13))
                .padding(0)
                .style(name_link)
                .on_press(Message::RevealSpoiler(key)),
        ]
        .align_y(Vertical::Center),
    )
    .padding([8, 12])
    .width(Length::Fill)
    .style(|_| {
        container::Style::default()
            .background(pal::panel())
            .border(iced::border::rounded(6))
    })
    .into()
}

/// The nickname (friends) and the note in an open profile.
pub(super) fn personal_view<'a>(
    social: &'a Social,
    store: &Store,
    user_id: &str,
) -> Option<Element<'a, Message>> {
    let p = social.personal.as_ref().filter(|p| p.user_id == user_id)?;
    let save = |changed: bool, op: Op| {
        (changed && !social.busy).then(|| main_button(t("Save", "Salva"), Some(msg(SocialMsg::Run(op)))))
    };
    let heading = |label| text(label).size(11).font(BOLD).color(pal::muted());
    let mut col = Column::new().spacing(6);
    if store.is_friend(user_id) {
        let name = p.nickname.trim();
        let changed = name != store.nickname(user_id).unwrap_or_default();
        let op = Op::Nickname(user_id.to_string(), name.to_string());
        col = col
            .push(heading(t(
                "NICKNAME (ONLY YOU SEE IT)",
                "SOPRANNOME (LO VEDI SOLO TU)",
            )))
            .push(
                row![
                    text_input("", &p.nickname)
                        .id(nickname_id())
                        .on_input(|s| msg(SocialMsg::NicknameInput(s)))
                        .on_submit(msg(SocialMsg::Run(op.clone())))
                        .size(13)
                        .padding(8)
                        .style(input),
                    save(changed, op),
                ]
                .spacing(8)
                .align_y(Vertical::Center),
            );
    }
    let note = p.note.text();
    let changed = p
        .saved_note
        .as_ref()
        .is_some_and(|saved| saved.trim_end() != note.trim_end());
    let op = Op::Note(user_id.to_string(), note.trim_end().to_string());
    col = col
        .push(heading(t("NOTE (ONLY YOU SEE IT)", "NOTA (LA VEDI SOLO TU)")))
        .push(
            row![
                text_editor(&p.note)
                    .id(note_id())
                    .placeholder(if p.saved_note.is_some() {
                        t("Write a note", "Scrivi una nota")
                    } else {
                        "…"
                    })
                    .on_action(|a| msg(SocialMsg::NoteInput(a)))
                    .height(Length::Shrink)
                    .size(13)
                    .padding(8)
                    .style(editor),
                save(changed, op),
            ]
            .spacing(8)
            .align_y(Vertical::Center),
        );
    Some(col.into())
}

/// The people of a private group, on the right.
pub(super) fn group_people<'a>(
    group: &'a Channel,
    store: &'a Store,
    images: &'a HashMap<String, Preview>,
) -> Element<'a, Message> {
    let owner = group.owner_id.as_deref();
    let ours = store.owns_group(&group.id);
    let me = store.me_id();
    let ids: Vec<&str> = me.into_iter().chain(groups::people(group)).collect();
    let add = button(text(t("Add", "Aggiungi")).size(12))
        .padding([3, 10])
        .style(ghost)
        .on_press_maybe(
            (store.group_room(Some(&group.id)) > 0).then(|| msg(SocialMsg::AddTo(group.id.clone()))),
        );
    let title = text(tf!("PEOPLE — {}", "PERSONE — {}", ids.len()))
        .size(11)
        .font(BOLD)
        .color(pal::muted());
    let mut list = column![row![title, space::horizontal(), add].align_y(Vertical::Center)].spacing(6);
    for id in ids {
        let name = store.friend_name(id);
        let image = store.avatar_url(None, id, AVATAR_PX).and_then(|u| images.get(&u));
        let mut line = row![
            avatar_with(&name, id, 28.0, image),
            text(name.clone())
                .size(14)
                .width(Length::Fill)
                .wrapping(text::Wrapping::None)
                .shaping(Shaping::Advanced),
        ]
        .spacing(10)
        .align_y(Vertical::Center);
        if owner == Some(id) {
            line = line.push(text(t("Owner", "Proprietario")).size(11).color(pal::yellow()));
        } else if ours {
            line = line.push(
                button(text(t("Remove", "Togli")).size(12).color(pal::red()))
                    .padding([2, 6])
                    .style(ghost)
                    .on_press(msg(SocialMsg::AskTakeOut(group.id.clone(), id.to_string()))),
            );
        }
        let profile = Message::OpenProfile {
            user_id: id.to_string(),
            guild_id: None,
        };
        let line = button(line)
            .width(Length::Fill)
            .padding([4, 6])
            .style(list_item(false))
            .on_press(profile);
        list = list.push(chat::person_menu(line, id, None));
    }
    container(scrollable(list).direction(thin()).style(thin_scrollbar))
        .width(240)
        .height(Length::Fill)
        .padding(12)
        .style(fill(pal::panel()))
        .into()
}
