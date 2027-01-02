//! What bots show to click or fill in: buttons and menus under their
//! messages, commands written with `/`, and forms.
//!
//! A bot is asked something only by a click or Enter of the user (or, while
//! an option it suggests for is being written, after a pause in the typing,
//! as the official client does). What is clicked is looked for again in the
//! message when it is sent, and a form opens only as the answer to something
//! of ours.

use iced::widget::column;
use serde_json::{json, Value};

use super::*;
use crate::discord::components::{
    self, ButtonPiece, Command, CommandIndex, CommandOption, Component, Form, Menu,
};

/// Rows of the list of commands.
const MAX_ROWS: usize = 8;
/// Servers whose commands are remembered.
const MAX_PLACES: usize = 50;
/// Things sent to bots whose answer is still waited for.
const MAX_WAITING: usize = 20;
/// Width of menus and groups, as the cards.
const WIDTH: f32 = 432.0;

#[derive(Debug, Clone)]
pub enum BotMsg {
    Press {
        message_id: String,
        custom_id: String,
    },
    /// Opens or closes a menu.
    Menu {
        message_id: String,
        custom_id: String,
    },
    MenuFilter(String),
    MenuChoose(String),
    MenuDone,
    Sent(String, Result<(), String>),
    Commands(String, Result<Box<CommandIndex>, String>),
    /// In the list of commands.
    Move(i32),
    Pick(Option<usize>),
    CloseList,
    /// In the command being written.
    Write(String),
    Give(Value, String),
    Option(usize),
    Cancel,
    Submit,
    /// A pause in the typing: the bot is asked for suggestions.
    Suggest(String),
    /// In a form, by position.
    FormText(usize, String),
    FormEdit(usize, text_editor::Action),
    FormChoose(usize, String),
    FormSend,
    FormClose,
    /// Takes away a message only we see.
    Dismiss(String),
}

/// The list open above the message box.
struct List {
    rows: Vec<Command>,
    selected: usize,
}

/// What was given to an option.
#[derive(Default, Clone)]
struct Given {
    written: String,
    /// A choice: what is sent and what is shown.
    chosen: Option<(Value, String)>,
}

/// A command being written.
struct Draft {
    channel_id: String,
    command: Command,
    given: Vec<Given>,
    focus: usize,
    /// What the bot suggested, and the question it answers.
    suggested: Vec<(String, Value)>,
    asking: Option<String>,
    error: Option<String>,
}

/// A menu open under a message.
struct OpenMenu {
    message_id: String,
    menu: Menu,
    filter: String,
    /// Value, name and detail.
    rows: Vec<(String, String, String)>,
    chosen: Vec<String>,
}

enum Entry {
    Short(String),
    Long(text_editor::Content),
    Chosen(Vec<String>),
    /// Only text to read.
    Nothing,
}

struct OpenForm {
    form: Form,
    channel_id: String,
    /// One for each piece.
    entries: Vec<Entry>,
}

#[derive(Default)]
pub struct Bots {
    /// By server, or by private conversation. An error is not remembered.
    indexes: HashMap<String, CommandIndex>,
    loading: Option<String>,
    list: Option<List>,
    draft: Option<Draft>,
    menu: Option<OpenMenu>,
    form: Option<OpenForm>,
    /// Nonce and channel of what we sent.
    waiting: Vec<(String, String)>,
    /// What is being sent, by its nonce: one thing at a time.
    busy: Option<String>,
}

fn msg(m: BotMsg) -> Message {
    Message::Bot(m)
}

fn option_id() -> iced::widget::Id {
    iced::widget::Id::new("command-option")
}

fn form_field_id() -> iced::widget::Id {
    iced::widget::Id::new("form-field")
}

/// What follows `/`, if the text is the start of a command.
fn query(text: &str) -> Option<&str> {
    text.strip_prefix('/')
        .filter(|q| q.chars().count() <= 64 && !q.contains('\n') && !q.starts_with([' ', '/']))
}

impl Given {
    /// What is sent, if it is right for the option.
    fn value(&self, o: &CommandOption) -> Option<Value> {
        if let Some((v, _)) = &self.chosen {
            return Some(v.clone());
        }
        let s = self.written.trim();
        if s.is_empty() || !o.choices.is_empty() {
            return None;
        }
        match o.kind {
            3 => Some(s.into()),
            4 => s.parse::<i64>().ok().map(Into::into),
            10 => s
                .replace(',', ".")
                .parse::<f64>()
                .ok()
                .filter(|n| n.is_finite())
                .map(Into::into),
            _ => None,
        }
    }

    fn is_empty(&self) -> bool {
        self.chosen.is_none() && self.written.trim().is_empty()
    }

    fn shown(&self) -> &str {
        self.chosen.as_ref().map_or(&self.written, |(_, label)| label)
    }
}

impl Draft {
    fn new(channel_id: String, command: Command) -> Self {
        let first = command.options.iter().position(|o| o.required).unwrap_or(0);
        Self {
            channel_id,
            given: vec![Given::default(); command.options.len()],
            command,
            focus: first,
            suggested: Vec::new(),
            asking: None,
            error: None,
        }
    }

    fn option(&self) -> Option<(&CommandOption, &Given)> {
        self.command
            .options
            .get(self.focus)
            .zip(self.given.get(self.focus))
    }

    /// The first option that stops the command: required and not given, or
    /// written in a way it cannot take.
    fn missing(&self) -> Option<usize> {
        self.command
            .options
            .iter()
            .zip(&self.given)
            .position(|(o, g)| g.value(o).is_none() && (o.required || !g.is_empty()))
    }

    fn data(&self) -> Value {
        let given: Vec<_> = self
            .command
            .options
            .iter()
            .zip(&self.given)
            .filter_map(|(o, g)| Some((o, g.value(o)?, false)))
            .collect();
        self.command.data(&given)
    }
}

impl Entry {
    fn of(piece: &Component) -> Self {
        match piece {
            Component::Field(f) if f.long => Self::Long(text_editor::Content::with_text(&f.value)),
            Component::Field(f) => Self::Short(f.value.clone()),
            Component::Menu(m) => Self::Chosen(
                m.options
                    .iter()
                    .filter(|o| o.chosen)
                    .map(|o| o.value.clone())
                    .collect(),
            ),
            _ => Self::Nothing,
        }
    }

    fn text(&self) -> String {
        match self {
            Self::Short(s) => s.clone(),
            Self::Long(c) => c.text().trim_end_matches('\n').to_string(),
            _ => String::new(),
        }
    }
}

/// The piece to fill in, in the row or under the label it comes in.
fn inner(c: &Component) -> &Component {
    match c {
        Component::Row(parts) => parts.first().unwrap_or(c),
        Component::Label { piece, .. } => piece,
        _ => c,
    }
}

impl OpenForm {
    /// Nothing in the form that Rico cannot fill in.
    fn known(&self) -> bool {
        self.form.components.iter().all(|c| match inner(c) {
            Component::Field(_) | Component::Text(_) => true,
            Component::Menu(m) => m.kind == 3,
            _ => false,
        })
    }

    fn ready(&self) -> bool {
        self.known()
            && self
                .form
                .components
                .iter()
                .zip(&self.entries)
                .all(|(c, e)| match (inner(c), e) {
                    (Component::Field(f), e) => {
                        let n = e.text().chars().count();
                        let empty = e.text().trim().is_empty();
                        n <= f.max && if empty { !f.required } else { n >= f.min }
                    }
                    (Component::Menu(m), Entry::Chosen(c)) => (m.min..=m.max).contains(&c.len()),
                    _ => true,
                })
    }

    fn data(&self) -> Value {
        let parts: Vec<Value> = self
            .form
            .components
            .iter()
            .zip(&self.entries)
            .filter_map(|(c, e)| {
                let piece = match (inner(c), e) {
                    (Component::Field(f), e) => {
                        json!({"type": 4, "custom_id": f.custom_id, "value": e.text()})
                    }
                    (Component::Menu(m), Entry::Chosen(values)) => {
                        json!({"type": m.kind, "custom_id": m.custom_id, "values": values})
                    }
                    _ => return None,
                };
                Some(match c {
                    Component::Label { id, .. } => json!({"type": 18, "id": id, "component": piece}),
                    _ => json!({"type": 1, "components": [piece]}),
                })
            })
            .collect();
        json!({"id": self.form.id, "custom_id": self.form.custom_id, "components": parts})
    }
}

impl Bots {
    /// Another channel was opened. The commands known stay.
    pub(super) fn clear(&mut self) {
        self.list = None;
        self.draft = None;
        self.menu = None;
    }

    pub(super) fn listing(&self) -> bool {
        self.list.is_some()
    }

    pub(super) fn writing(&self) -> bool {
        self.draft.is_some()
    }

    /// A command with nothing to write: no field takes Enter.
    pub(super) fn bare(&self) -> bool {
        self.draft.as_ref().is_some_and(|d| d.command.options.is_empty())
    }

    pub(super) fn filling(&self) -> bool {
        self.form.is_some()
    }

    /// The bot's suggestions, if they answer the last question.
    pub(super) fn suggested(&mut self, nonce: &str, choices: Vec<(String, Value)>) {
        if let Some(d) = self.draft.as_mut().filter(|d| d.asking.as_deref() == Some(nonce)) {
            d.suggested = choices;
            d.asking = None;
        }
    }
}

impl Gui {
    pub(super) fn bot_failed(&mut self, nonce: &str) {
        let before = self.bots.waiting.len();
        self.bots.waiting.retain(|(n, _)| n != nonce);
        if self.bots.waiting.len() < before {
            self.status = Some((
                t("The bot did not answer.", "Il bot non ha risposto.").into(),
                true,
            ));
        }
    }

    /// A form opens only if it answers something we sent. The keyboard leaves
    /// the message box, or what is written would end up in the chat.
    pub(super) fn bot_form(&mut self, form: Form) -> Task<Message> {
        let nonce = form.nonce.as_deref();
        let Some(i) = self
            .bots
            .waiting
            .iter()
            .position(|(n, _)| Some(n.as_str()) == nonce)
        else {
            return Task::none();
        };
        let (_, channel_id) = self.bots.waiting.remove(i);
        let entries = form.components.iter().map(|c| Entry::of(inner(c))).collect();
        self.bots.form = Some(OpenForm {
            form,
            channel_id,
            entries,
        });
        iced::widget::operation::focus(form_field_id())
    }

    /// Opens, updates or closes the list of commands after the text changed.
    pub(super) fn refresh_commands(&mut self) -> Task<Message> {
        self.bots.list = None;
        let Some(channel_id) = self.store.current.clone() else {
            return Task::none();
        };
        let Some(q) = query(&self.composer).filter(|_| self.editing.is_none()) else {
            return Task::none();
        };
        if !self.store.can_use_commands(&channel_id) {
            return Task::none();
        }
        let guild = self.store.channel_guild.get(&channel_id).cloned();
        let place = guild.clone().unwrap_or_else(|| channel_id.clone());
        let Some(index) = self.bots.indexes.get(&place) else {
            // In private conversations, only with a bot.
            let with_bot = self.store.dms.iter().any(|c| {
                c.id == channel_id
                    && crate::store::groups::people(c)
                        .any(|id| self.store.users.get(id).is_some_and(|u| u.bot))
            });
            return if guild.is_some() || with_bot {
                self.load_commands(place, guild, channel_id)
            } else {
                Task::none()
            };
        };
        // As the bot asks; who manages the server can have changed it, and
        // Discord has the last word.
        let allowed = |c: &Command| {
            c.needs.is_none_or(|needs| {
                // None at all: only administrators.
                let bits = if needs == 0 {
                    crate::permissions::ADMINISTRATOR
                } else {
                    needs
                };
                self.store.can(&channel_id, bits)
            })
        };
        let rows: Vec<Command> = index
            .matching(q, MAX_ROWS, &allowed)
            .into_iter()
            .cloned()
            .collect();
        if !rows.is_empty() {
            self.bots.list = Some(List { rows, selected: 0 });
        }
        Task::none()
    }

    fn load_commands(&mut self, place: String, guild: Option<String>, channel_id: String) -> Task<Message> {
        if self.bots.loading.is_some() {
            return Task::none();
        }
        if self.demo {
            let index = Ok(Box::new(crate::demo::commands()));
            return self.bot_update(BotMsg::Commands(place, index));
        }
        let Some(client) = self.rest.clone() else {
            return Task::none();
        };
        self.bots.loading = Some(place.clone());
        Task::perform(
            async move {
                let index = client.commands(guild.as_deref(), &channel_id).await;
                (place, index.map(Box::new).map_err(|e| format!("{e:#}")))
            },
            |(place, index)| msg(BotMsg::Commands(place, index)),
        )
    }

    /// Sends a bot something; the answer comes with the gateway.
    fn interact(
        &mut self,
        kind: u8,
        app: &str,
        channel_id: &str,
        data: Value,
        message: Option<(&str, u64)>,
    ) -> Task<Message> {
        if self.demo {
            if kind == COMMAND && data["name"] == "propose" {
                self.bots.waiting.push(("demo".into(), channel_id.into()));
                return self.bot_form(crate::demo::form("demo"));
            }
            self.status = Some((
                t("Nothing is sent in the demo.", "Nella demo non si invia nulla.").into(),
                false,
            ));
            return Task::none();
        }
        let (Some(client), Some(session)) = (self.rest.clone(), self.store.session_id.clone()) else {
            return Task::none();
        };
        let nonce = rand::random::<u64>().to_string();
        let mut body = json!({
            "type": kind, "application_id": app, "channel_id": channel_id, "session_id": session,
            "data": data, "nonce": nonce,
        });
        if let Some(g) = self.store.channel_guild.get(channel_id) {
            body["guild_id"] = json!(g);
        }
        if let Some((id, flags)) = message {
            body["message_id"] = json!(id);
            body["message_flags"] = json!(flags);
        }
        if kind == SUGGEST {
            if let Some(d) = &mut self.bots.draft {
                d.asking = Some(nonce.clone());
            }
        } else {
            self.bots.busy = Some(nonce.clone());
            if self.bots.waiting.len() >= MAX_WAITING {
                self.bots.waiting.remove(0);
            }
            self.bots.waiting.push((nonce.clone(), channel_id.to_string()));
        }
        Task::perform(
            async move {
                let sent = client.interact(&body).await;
                (nonce, sent.map_err(|e| rest::friend_error(&e)))
            },
            |(nonce, sent)| msg(BotMsg::Sent(nonce, sent)),
        )
    }

    /// A button or a menu of a message of the open channel, if it is still
    /// there.
    fn press(&mut self, message_id: &str, data: impl Fn(&[Component]) -> Option<Value>) -> Task<Message> {
        let Some(channel_id) = self.store.current.clone() else {
            return Task::none();
        };
        if self.bots.busy.is_some() || !self.store.is_active(&channel_id) {
            return Task::none();
        }
        let Some(m) = self.store.find_message(&channel_id, message_id) else {
            return Task::none();
        };
        let app = m.application_id.as_ref().unwrap_or(&m.author.id).clone();
        let flags = m.flags;
        let Some(data) = data(&m.components).filter(|_| media::valid_id(&app)) else {
            return Task::none();
        };
        self.interact(PRESS, &app, &channel_id, data, Some((message_id, flags)))
    }

    pub(super) fn bot_update(&mut self, m: BotMsg) -> Task<Message> {
        match m {
            BotMsg::Press {
                message_id,
                custom_id,
            } => {
                return self.press(&message_id, |all| {
                    components::button(all, &custom_id)?;
                    Some(json!({"component_type": 2, "custom_id": custom_id}))
                });
            }
            BotMsg::Menu {
                message_id,
                custom_id,
            } => {
                let same = |o: &OpenMenu| o.message_id == message_id && o.menu.custom_id == custom_id;
                if self.bots.menu.take().is_some_and(|o| same(&o)) {
                    return Task::none();
                }
                let menu = self
                    .store
                    .current
                    .as_deref()
                    .and_then(|c| self.store.find_message(c, &message_id))
                    .and_then(|m| components::menu(&m.components, &custom_id));
                if let Some(menu) = menu.cloned() {
                    let chosen = menu.options.iter().filter(|o| o.chosen && menu.max > 1);
                    self.bots.menu = Some(OpenMenu {
                        message_id,
                        chosen: chosen.map(|o| o.value.clone()).collect(),
                        menu,
                        filter: String::new(),
                        rows: Vec::new(),
                    });
                    self.fill_menu();
                }
            }
            BotMsg::MenuFilter(s) => {
                if let Some(o) = &mut self.bots.menu {
                    o.filter = s.chars().take(64).collect();
                }
                self.fill_menu();
            }
            BotMsg::MenuChoose(value) => {
                let Some(o) = &mut self.bots.menu else {
                    return Task::none();
                };
                if o.menu.max > 1 {
                    toggle(&mut o.chosen, value, o.menu.max);
                } else {
                    o.chosen = vec![value];
                    return self.bot_update(BotMsg::MenuDone);
                }
            }
            BotMsg::MenuDone => {
                let Some(o) = self.bots.menu.take() else {
                    return Task::none();
                };
                if !(o.menu.min..=o.menu.max).contains(&o.chosen.len()) {
                    self.bots.menu = Some(o);
                    return Task::none();
                }
                return self.press(&o.message_id, |all| {
                    let menu = components::menu(all, &o.menu.custom_id)?;
                    Some(json!({
                        "component_type": menu.kind, "type": menu.kind,
                        "custom_id": menu.custom_id, "values": o.chosen
                    }))
                });
            }
            BotMsg::Sent(nonce, result) => {
                // The bot's answer can come before this.
                let ours = self.bots.busy.as_ref() == Some(&nonce);
                if ours {
                    self.bots.busy = None;
                }
                if let Err(e) = result {
                    self.bots.waiting.retain(|(n, _)| *n != nonce);
                    // A suggestion that did not come is not worth a message.
                    if ours {
                        self.status =
                            Some((tf!("Not sent to the bot: {e}", "Non inviato al bot: {e}"), true));
                    }
                }
            }
            BotMsg::Commands(place, result) => {
                self.bots.loading = None;
                match result {
                    Ok(index) => {
                        if self.bots.indexes.len() >= MAX_PLACES {
                            self.bots.indexes.clear();
                        }
                        self.bots.indexes.insert(place, *index);
                        return self.refresh_commands();
                    }
                    Err(e) => {
                        self.status = Some((tf!("Bots' commands: {e}", "Comandi dei bot: {e}"), true));
                    }
                }
            }
            BotMsg::Move(step) => {
                if let Some(l) = &mut self.bots.list {
                    l.selected = (l.selected as i32 + step).rem_euclid(l.rows.len().max(1) as i32) as usize;
                }
            }
            BotMsg::CloseList => self.bots.list = None,
            BotMsg::Pick(row) => {
                let (Some(mut l), Some(channel_id)) = (self.bots.list.take(), self.store.current.clone())
                else {
                    return Task::none();
                };
                let row = row.unwrap_or(l.selected);
                if row < l.rows.len() {
                    self.composer.clear();
                    self.bots.draft = Some(Draft::new(channel_id, l.rows.swap_remove(row)));
                    return iced::widget::operation::focus(option_id());
                }
            }
            BotMsg::Cancel => {
                self.bots.draft = None;
                return iced::widget::operation::focus(composer_id());
            }
            BotMsg::Option(i) => {
                if let Some(d) = self.bots.draft.as_mut().filter(|d| i < d.given.len()) {
                    d.focus = i;
                    d.suggested.clear();
                    d.asking = None;
                    return iced::widget::operation::focus(option_id());
                }
            }
            BotMsg::Write(s) => {
                let Some(d) = &mut self.bots.draft else {
                    return Task::none();
                };
                let asks = d.command.options.get(d.focus).is_some_and(|o| o.autocomplete);
                if let Some(g) = d.given.get_mut(d.focus) {
                    g.written = s.chars().filter(|c| !c.is_control()).take(2000).collect();
                    g.chosen = None;
                    d.error = None;
                    if asks {
                        d.asking = None;
                        let written = g.written.clone();
                        return Task::future(async move {
                            tokio::time::sleep(mention::SEARCH_PAUSE).await;
                            msg(BotMsg::Suggest(written))
                        });
                    }
                }
            }
            BotMsg::Suggest(written) => {
                let Some(d) = self.bots.draft.as_ref() else {
                    return Task::none();
                };
                let Some((o, g)) = d.option() else {
                    return Task::none();
                };
                if !o.autocomplete || g.written != written || g.chosen.is_some() || self.demo {
                    return Task::none();
                }
                let given = d.command.options.iter().zip(&d.given).enumerate();
                let given: Vec<_> = given
                    .filter_map(|(i, (o, g))| {
                        let here = i == d.focus;
                        let value = if here { Some(json!(written)) } else { g.value(o) };
                        Some((o, value?, here))
                    })
                    .collect();
                let data = d.command.data(&given);
                let (app, channel) = (d.command.application_id.clone(), d.channel_id.clone());
                return self.interact(SUGGEST, &app, &channel, data, None);
            }
            BotMsg::Give(value, label) => {
                if let Some(d) = &mut self.bots.draft {
                    if let Some(g) = d.given.get_mut(d.focus) {
                        g.chosen = Some((value, label));
                        g.written.clear();
                    }
                    d.error = None;
                    if let Some(next) = d.missing() {
                        return self.bot_update(BotMsg::Option(next));
                    }
                }
                return iced::widget::operation::focus(option_id());
            }
            BotMsg::Submit => {
                let Some(d) = &mut self.bots.draft else {
                    return Task::none();
                };
                if let Some(i) = d.missing() {
                    let o = &d.command.options[i];
                    // Going on to the next one is not a mistake.
                    let here = i == d.focus;
                    d.error = here.then(|| {
                        if o.kind == 11 {
                            t(
                                "This command wants a file: use the official client.",
                                "Questo comando vuole un file: usa il client ufficiale.",
                            )
                            .into()
                        } else if d.given[i].is_empty() {
                            tf!("{} is missing.", "Manca {}.", o.label)
                        } else {
                            tf!("{} is not right.", "{} non va bene.", o.label)
                        }
                    });
                    return self.bot_update(BotMsg::Option(i));
                }
                if self.bots.busy.is_some() || !self.store.can_use_commands(&d.channel_id) {
                    return Task::none();
                }
                let (app, channel) = (d.command.application_id.clone(), d.channel_id.clone());
                let data = d.data();
                self.bots.draft = None;
                // Before: a form that opens takes the keyboard.
                return iced::widget::operation::focus(composer_id())
                    .chain(self.interact(COMMAND, &app, &channel, data, None));
            }
            BotMsg::FormText(i, s) => {
                if let Some(f) = &mut self.bots.form {
                    if let (Some(Component::Field(def)), Some(Entry::Short(text))) =
                        (f.form.components.get(i).map(inner), f.entries.get_mut(i))
                    {
                        *text = s.chars().filter(|c| !c.is_control()).take(def.max).collect();
                    }
                }
            }
            BotMsg::FormEdit(i, action) => {
                if let Some(Entry::Long(c)) = self.bots.form.as_mut().and_then(|f| f.entries.get_mut(i)) {
                    c.perform(action);
                }
            }
            BotMsg::FormChoose(i, value) => {
                if let Some(f) = &mut self.bots.form {
                    if let (Some(Component::Menu(m)), Some(Entry::Chosen(chosen))) =
                        (f.form.components.get(i).map(inner), f.entries.get_mut(i))
                    {
                        if m.max == 1 {
                            chosen.clear();
                        }
                        toggle(chosen, value, m.max);
                    }
                }
            }
            BotMsg::FormSend => {
                if self.bots.busy.is_some() || !self.bots.form.as_ref().is_some_and(OpenForm::ready) {
                    return Task::none();
                }
                if let Some(f) = self.bots.form.take() {
                    return self.interact(FORM, &f.form.application.id, &f.channel_id, f.data(), None);
                }
            }
            BotMsg::FormClose => self.bots.form = None,
            BotMsg::Dismiss(id) => {
                if let Some(channel_id) = self.store.current.clone() {
                    let ours = self
                        .store
                        .find_message(&channel_id, &id)
                        .is_some_and(DMessage::is_ephemeral);
                    if ours {
                        self.store.delete_message(&MessageDelete { id, channel_id });
                    }
                }
            }
        }
        Task::none()
    }

    /// The rows of the open menu: the bot's own, or the place's people,
    /// roles or channels.
    fn fill_menu(&mut self) {
        let (Some(o), Some(channel)) = (&mut self.bots.menu, self.store.current.as_deref()) else {
            return;
        };
        o.rows = if o.menu.kind == 3 {
            let own = o.menu.options.iter();
            own.map(|c| (c.value.clone(), c.label.clone(), c.detail.clone()))
                .collect()
        } else {
            self.store
                .choices_for(channel, o.menu.kind, &o.menu.channel_types, &o.filter)
                .into_iter()
                .map(|(id, name)| (id, name, String::new()))
                .collect()
        };
    }
}

/// The kinds of what is sent to a bot.
const COMMAND: u8 = 2;
const PRESS: u8 = 3;
const SUGGEST: u8 = 4;
const FORM: u8 = 5;

fn toggle(chosen: &mut Vec<String>, value: String, max: usize) {
    if let Some(i) = chosen.iter().position(|c| *c == value) {
        chosen.remove(i);
    } else if chosen.len() < max {
        chosen.push(value);
    }
}

/// The colour of a button, as on Discord.
fn button_style(
    style: u8,
) -> impl Fn(&iced::Theme, iced::widget::button::Status) -> iced::widget::button::Style {
    move |theme, status| {
        use iced::widget::button::Status;
        let mut s = primary(theme, status);
        let colour = match style {
            1 => return s,
            3 => pal::green(),
            4 => pal::red(),
            _ => pal::soft(),
        };
        if !matches!(status, Status::Disabled) {
            let a = if matches!(status, Status::Hovered | Status::Pressed) {
                0.85
            } else {
                1.0
            };
            s.background = Some(iced::Color { a, ..colour }.into());
            if !matches!(style, 3 | 4) {
                s.text_color = pal::text();
            }
        }
        s
    }
}

/// What is needed to draw the pieces of a message.
pub(super) struct Drawn<'a, 'b> {
    pub message: &'b DMessage,
    pub bots: &'a Bots,
    pub images: &'a HashMap<String, Preview>,
    /// Draws a text with its formatting, numbered for the spoilers.
    pub text: &'b dyn Fn(&str, usize) -> Element<'a, Message>,
    /// Off where the message is only shown (a forwarded one).
    pub active: bool,
}

/// The pieces of a bot's message.
pub(super) fn pieces<'a>(d: &Drawn<'a, '_>) -> Option<Element<'a, Message>> {
    let mut texts = 0;
    (!d.message.components.is_empty()).then(|| column_of(&d.message.components, d, &mut texts))
}

fn column_of<'a>(all: &[Component], d: &Drawn<'a, '_>, texts: &mut usize) -> Element<'a, Message> {
    let parts = all.iter().map(|c| piece(c, d, texts));
    Column::with_children(parts).spacing(8).into()
}

fn piece<'a>(c: &Component, d: &Drawn<'a, '_>, texts: &mut usize) -> Element<'a, Message> {
    match c {
        Component::Row(parts) => {
            let parts = parts.iter().map(|p| piece(p, d, texts));
            Row::with_children(parts).spacing(8).wrap().into()
        }
        Component::Button(b) => button_view(b, d),
        Component::Menu(m) => menu_view(m, d),
        Component::Text(s) => {
            *texts += 1;
            (d.text)(s, *texts)
        }
        Component::Section(parts, side) => {
            let body = column_of(parts, d, texts);
            let side = side.as_ref().map(|s| piece(s, d, texts));
            row![container(body).width(Length::Fill), side]
                .spacing(12)
                .width(WIDTH)
                .into()
        }
        Component::Pictures(list) => {
            // Downloaded only when opened.
            let links = list.iter().enumerate().filter_map(|(i, p)| {
                let url = p.proxy_url.as_ref().unwrap_or(&p.url);
                crate::links::checked(url)?;
                let image = media::link_image(url, p.width.unwrap_or(1), p.height.unwrap_or(1));
                Some(
                    button(text(tf!("Picture {}", "Immagine {}", i + 1)).size(13))
                        .padding([6, 12])
                        .style(ghost)
                        .on_press(Message::OpenViewer(Box::new(image)))
                        .into(),
                )
            });
            Row::with_children(links.collect::<Vec<_>>())
                .spacing(8)
                .wrap()
                .into()
        }
        Component::Line => container(hline(pal::border())).width(WIDTH).into(),
        Component::Group(colour, parts) => {
            let bar = colour.map_or_else(pal::border, |c| {
                iced::Color::from_rgb8((c >> 16) as u8, (c >> 8) as u8, c as u8)
            });
            let body = container(column_of(parts, d, texts))
                .padding(12)
                .width(Length::Fill)
                .style(fill(pal::panel()));
            container(body)
                .padding(Padding::ZERO.left(4))
                .width(WIDTH)
                .style(move |_| {
                    container::Style::default()
                        .background(bar)
                        .border(iced::border::rounded(4))
                })
                .into()
        }
        Component::Field(_) | Component::Label { .. } | Component::Unknown => text(t(
            "(something only the official client shows)",
            "(qualcosa che mostra solo il client ufficiale)",
        ))
        .size(12)
        .color(pal::muted())
        .into(),
    }
}

fn button_view<'a>(b: &ButtonPiece, d: &Drawn<'a, '_>) -> Element<'a, Message> {
    let emoji = b.emoji.as_ref().map(|(id, name, animated)| match id {
        Some(id) => custom_emoji(d.images, id, name, *animated, 18.0),
        None => text(name.clone()).size(14).shaping(Shaping::Advanced).into(),
    });
    let arrow = b
        .url
        .as_ref()
        .map(|_| text("↗").size(13).shaping(Shaping::Advanced));
    let label = (!b.label.is_empty()).then(|| {
        text(b.label.clone())
            .size(13)
            .font(SEMIBOLD)
            .shaping(Shaping::Advanced)
    });
    let press = match &b.url {
        // Asks before opening, as every link.
        Some(url) => Some(Message::OpenLink(url.clone())),
        None => (d.active && d.bots.busy.is_none() && !b.custom_id.is_empty()).then(|| {
            msg(BotMsg::Press {
                message_id: d.message.id.clone(),
                custom_id: b.custom_id.clone(),
            })
        }),
    };
    button(row![emoji, label, arrow].spacing(6).align_y(Vertical::Center))
        .padding([7, 14])
        .style(button_style(b.style))
        .on_press_maybe(press.filter(|_| !b.disabled))
        .into()
}

fn menu_row<'a>(
    name: String,
    detail: String,
    on: bool,
    several: bool,
    press: Message,
) -> Element<'a, Message> {
    let detail = (!detail.is_empty()).then(|| {
        text(detail)
            .size(12)
            .color(pal::muted())
            .shaping(Shaping::Advanced)
    });
    button(
        row![
            column![text(name).size(14).shaping(Shaping::Advanced), detail].width(Length::Fill),
            (on || several).then(|| specials::mark(on, several)),
        ]
        .align_y(Vertical::Center),
    )
    .width(Length::Fill)
    .padding([6, 10])
    .style(list_item(on))
    .on_press(press)
    .into()
}

fn menu_view<'a>(m: &Menu, d: &Drawn<'a, '_>) -> Element<'a, Message> {
    let id = &d.message.id;
    let open = d
        .bots
        .menu
        .as_ref()
        .filter(|o| o.message_id == *id && o.menu.custom_id == m.custom_id);
    let chosen: Vec<&str> = m
        .options
        .iter()
        .filter(|o| o.chosen)
        .map(|o| o.label.as_str())
        .collect();
    let label = if !chosen.is_empty() {
        chosen.join(", ")
    } else if m.placeholder.is_empty() {
        t("Choose", "Scegli").to_string()
    } else {
        m.placeholder.clone()
    };
    let press = (d.active && !m.disabled && d.bots.busy.is_none() && !m.custom_id.is_empty()).then(|| {
        msg(BotMsg::Menu {
            message_id: id.clone(),
            custom_id: m.custom_id.clone(),
        })
    });
    let on = open.is_some();
    let head = button(
        row![
            text(label)
                .size(14)
                .width(Length::Fill)
                .shaping(Shaping::Advanced),
            text(if on { "▴" } else { "▾" })
                .size(13)
                .shaping(Shaping::Advanced),
        ]
        .align_y(Vertical::Center),
    )
    .width(Length::Fill)
    .padding([8, 12])
    .style(move |_, status| specials::answer_style(on, status))
    .on_press_maybe(press);
    let list = open.map(|o| {
        let several = o.menu.max > 1;
        let search = (o.menu.kind != 3).then(|| {
            text_input(t("Search", "Cerca"), &o.filter)
                .on_input(|s| msg(BotMsg::MenuFilter(s)))
                .size(13)
                .padding(7)
                .style(input)
        });
        let rows = o.rows.iter().map(|(value, name, detail)| {
            let on = o.chosen.contains(value);
            let press = msg(BotMsg::MenuChoose(value.clone()));
            menu_row(name.clone(), detail.clone(), on, several, press)
        });
        let done = several.then(|| {
            let ok = (o.menu.min..=o.menu.max).contains(&o.chosen.len());
            button(text(t("Confirm", "Conferma")).size(13).font(SEMIBOLD))
                .padding([5, 14])
                .style(primary)
                .on_press_maybe(ok.then(|| msg(BotMsg::MenuDone)))
        });
        let rows = Column::with_children(rows).spacing(2);
        container(
            column![
                search,
                container(scrollable(rows).direction(thin()).style(thin_scrollbar)).max_height(240),
                done
            ]
            .spacing(6),
        )
        .padding(5)
        .style(outlined)
    });
    column![head, list].spacing(4).width(WIDTH).into()
}

/// "↳ Ada used /join", above a bot's answer.
pub(super) fn used_line<'a>(name: String, command: &str) -> Element<'a, Message> {
    row![
        text("↳").size(12).color(pal::muted()).shaping(Shaping::Advanced),
        text(tf!("{name} used", "{name} ha usato"))
            .size(12)
            .color(pal::muted())
            .shaping(Shaping::Advanced),
        text(format!("/{command}"))
            .size(12)
            .color(pal::accent())
            .shaping(Shaping::Advanced),
    ]
    .spacing(4)
    .into()
}

/// After a bot's name.
pub(super) fn badge<'a>() -> Element<'a, Message> {
    container(text("APP").size(9).font(BOLD).color(pal::bg()))
        .padding([1, 4])
        .style(|_| {
            container::Style::default()
                .background(pal::accent())
                .border(iced::border::rounded(4))
        })
        .into()
}

/// Under a message only we see.
pub(super) fn only_you<'a>(message_id: &str) -> Element<'a, Message> {
    row![
        text(t(
            "Only you see this message ·",
            "Solo tu vedi questo messaggio ·"
        ))
        .size(12)
        .color(pal::muted()),
        button(text(t("Dismiss", "Nascondi")).size(12).color(pal::accent()))
            .padding(0)
            .style(name_link)
            .on_press(msg(BotMsg::Dismiss(message_id.to_string()))),
    ]
    .spacing(4)
    .into()
}

/// The commands that match, above the message box.
pub(super) fn list_view<'a>(bots: &'a Bots, place: &str) -> Option<Element<'a, Message>> {
    let list = bots.list.as_ref()?;
    let apps = bots.indexes.get(place).map(|i| &i.apps);
    let rows = list.rows.iter().enumerate().map(|(i, c)| {
        let app = apps
            .and_then(|a| a.get(&c.application_id))
            .map_or("", String::as_str);
        button(
            row![
                avatar_with(app, &c.application_id, 26.0, None),
                column![
                    text(format!("/{}", c.label))
                        .size(14)
                        .font(SEMIBOLD)
                        .shaping(Shaping::Advanced),
                    text(c.detail.as_str())
                        .size(12)
                        .color(pal::muted())
                        .shaping(Shaping::Advanced),
                ]
                .width(Length::Fill),
                text(app).size(12).color(pal::muted()).shaping(Shaping::Advanced),
            ]
            .spacing(10)
            .align_y(Vertical::Center),
        )
        .width(Length::Fill)
        .padding([5, 8])
        .style(list_item(i == list.selected))
        .on_press(msg(BotMsg::Pick(Some(i))))
        .into()
    });
    Some(
        container(Column::with_children(rows).spacing(1))
            .padding(5)
            .style(outlined)
            .into(),
    )
}

/// The command being written, in place of the message box: what its option
/// wants, then the options one after the other.
pub(super) fn draft_view<'a>(bots: &'a Bots, store: &Store) -> Option<Element<'a, Message>> {
    let d = bots.draft.as_ref()?;
    let help = d.option().map(|(o, g)| help_view(d, o, g, store));
    let mut line = Row::new().spacing(8).align_y(Vertical::Center).push(
        text(format!("/{}", d.command.label))
            .font(BOLD)
            .shaping(Shaping::Advanced),
    );
    for (i, (o, g)) in d.command.options.iter().zip(&d.given).enumerate() {
        let focused = i == d.focus;
        if focused {
            let hint = if g.chosen.is_some() { g.shown() } else { "" };
            let field = text_input(hint, &g.written)
                .id(option_id())
                .on_input(|s| msg(BotMsg::Write(s)))
                .on_submit(msg(BotMsg::Submit))
                .size(14)
                .padding([4, 8])
                .width(180)
                .style(input);
            line = line.push(
                row![
                    text(o.label.as_str())
                        .size(13)
                        .color(pal::muted())
                        .shaping(Shaping::Advanced),
                    field
                ]
                .spacing(6)
                .align_y(Vertical::Center),
            );
        } else {
            let (label, colour) = if g.is_empty() {
                let sign = if o.required { "" } else { "+ " };
                (format!("{sign}{}", o.label), pal::muted())
            } else {
                (format!("{}: {}", o.label, g.shown()), pal::text())
            };
            line = line.push(
                button(text(label).size(13).color(colour).shaping(Shaping::Advanced))
                    .padding([4, 8])
                    .style(ghost)
                    .on_press(msg(BotMsg::Option(i))),
            );
        }
    }
    let send = button(text(t("Send", "Invia")).font(SEMIBOLD))
        .padding([8, 16])
        .style(primary)
        .on_press_maybe((bots.busy.is_none()).then(|| msg(BotMsg::Submit)));
    let close = button(text("×").size(16))
        .padding([4, 10])
        .style(ghost)
        .on_press(msg(BotMsg::Cancel));
    let error = d
        .error
        .as_deref()
        .map(|e| text(e).size(12).color(pal::red()).shaping(Shaping::Advanced));
    Some(
        column![
            help,
            error,
            row![
                container(line.wrap())
                    .width(Length::Fill)
                    .padding(7)
                    .style(outlined),
                close,
                send
            ]
            .spacing(8)
            .align_y(Vertical::Center),
        ]
        .spacing(6)
        .into(),
    )
}

/// What an option wants, and what it can be given.
fn help_view<'a>(d: &Draft, o: &CommandOption, g: &Given, store: &Store) -> Element<'a, Message> {
    let need = if o.required {
        t("required", "obbligatorio")
    } else {
        t("optional", "facoltativo")
    };
    let head = row![
        text(o.label.clone())
            .size(13)
            .font(BOLD)
            .shaping(Shaping::Advanced),
        text(format!("{} · {need}", o.detail))
            .size(12)
            .color(pal::muted())
            .shaping(Shaping::Advanced),
    ]
    .spacing(8)
    .align_y(Vertical::Center);
    let q = g.written.to_lowercase();
    let choices: Vec<(String, Value)> = match o.kind {
        5 => vec![
            (t("Yes", "Sì").into(), json!(true)),
            (t("No", "No").into(), json!(false)),
        ],
        6..=9 => {
            // The kinds of the menus, for the same things.
            let kind = match o.kind {
                6 => 5,
                7 => 8,
                8 => 6,
                _ => 7,
            };
            store
                .choices_for(&d.channel_id, kind, &o.channel_types, &g.written)
                .into_iter()
                .map(|(id, name)| (name, json!(id)))
                .collect()
        }
        _ if o.autocomplete => d.suggested.clone(),
        _ => {
            let matching = o.choices.iter().filter(|(n, _)| n.to_lowercase().contains(&q));
            matching.cloned().collect()
        }
    };
    let chosen = g.chosen.as_ref().map(|(v, _)| v.clone());
    let buttons = choices.into_iter().map(|(name, value)| {
        let on = chosen.as_ref() == Some(&value);
        button(text(name.clone()).size(13).shaping(Shaping::Advanced))
            .padding([5, 12])
            .style(move |_, status| specials::answer_style(on, status))
            .on_press(msg(BotMsg::Give(value, name)))
            .into()
    });
    container(column![head, Row::with_children(buttons).spacing(6).wrap()].spacing(8))
        .padding([8, 12])
        .width(Length::Fill)
        .style(outlined)
        .into()
}

/// The form a bot opened.
pub(super) fn form_view(bots: &Bots) -> Option<Element<'_, Message>> {
    let f = bots.form.as_ref()?;
    let app = &f.form.application;
    let small = |s: &str| {
        text(s.to_string())
            .size(12)
            .color(pal::muted())
            .shaping(Shaping::Advanced)
    };
    let first = f
        .entries
        .iter()
        .position(|e| matches!(e, Entry::Short(_) | Entry::Long(_)));
    let first = first.unwrap_or(usize::MAX);
    let mut col = Column::new().spacing(10);
    for (i, (c, e)) in f.form.components.iter().zip(&f.entries).enumerate() {
        let part = inner(c);
        let (title, detail, required) = match (c, part) {
            (Component::Label { title, detail, .. }, Component::Field(x)) => {
                (title.as_str(), detail.as_str(), x.required)
            }
            (Component::Label { title, detail, .. }, _) => (title.as_str(), detail.as_str(), false),
            (_, Component::Field(x)) => (x.label.as_str(), "", x.required),
            _ => ("", "", false),
        };
        let star = if required { " *" } else { "" };
        let title = (!title.is_empty()).then(|| small(&format!("{title}{star}")));
        let detail = (!detail.is_empty()).then(|| small(detail));
        let field: Element<'_, Message> = match (part, e) {
            (Component::Field(x), Entry::Short(s)) => text_input(&x.placeholder, s)
                .id(if i == first {
                    form_field_id()
                } else {
                    iced::widget::Id::unique()
                })
                .on_input(move |s| msg(BotMsg::FormText(i, s)))
                .size(14)
                .padding(9)
                .style(input)
                .into(),
            (Component::Field(x), Entry::Long(content)) => text_editor(content)
                .placeholder(x.placeholder.as_str())
                .id(if i == first {
                    form_field_id()
                } else {
                    iced::widget::Id::unique()
                })
                .on_action(move |a| msg(BotMsg::FormEdit(i, a)))
                .min_height(70)
                .max_height(160)
                .size(14)
                .padding(9)
                .style(editor)
                .into(),
            (Component::Menu(m), Entry::Chosen(chosen)) if m.kind == 3 => {
                let rows = m.options.iter().map(|o| {
                    let on = chosen.contains(&o.value);
                    let press = msg(BotMsg::FormChoose(i, o.value.clone()));
                    menu_row(o.label.clone(), o.detail.clone(), on, m.max > 1, press)
                });
                container(Column::with_children(rows).spacing(2))
                    .padding(4)
                    .style(outlined)
                    .into()
            }
            (Component::Text(s), _) => small(s).into(),
            _ => small(t(
                "This part can only be filled in with the official client.",
                "Questa parte si compila solo con il client ufficiale.",
            ))
            .into(),
        };
        col = col.push(column![title, detail, field].spacing(4));
    }
    let warning = text(tf!(
        "This form comes from the bot {}, not from Discord: never write passwords here.",
        "Questo modulo arriva dal bot {}, non da Discord: non scrivere password.",
        app.name
    ))
    .size(12)
    .color(pal::yellow())
    .shaping(Shaping::Advanced);
    let actions = row![
        Space::new().width(Length::Fill),
        button(text(t("Cancel", "Annulla")).size(13))
            .padding([5, 14])
            .style(ghost)
            .on_press(msg(BotMsg::FormClose)),
        button(text(t("Send", "Invia")).size(13).font(SEMIBOLD))
            .padding([5, 14])
            .style(primary)
            .on_press_maybe((f.ready() && bots.busy.is_none()).then(|| msg(BotMsg::FormSend))),
    ]
    .spacing(8);
    let card = container(
        column![
            row![
                avatar_with(&app.name, &app.id, 28.0, None),
                text(f.form.title.as_str())
                    .size(16)
                    .font(BOLD)
                    .shaping(Shaping::Advanced),
            ]
            .spacing(10)
            .align_y(Vertical::Center),
            container(
                scrollable(container(col).padding(Padding::ZERO.right(10)))
                    .direction(thin())
                    .style(thin_scrollbar)
            )
            .max_height(420),
            warning,
            actions,
        ]
        .spacing(12),
    )
    .width(440)
    .padding(18)
    .style(card);
    Some(
        container(motion::drop_in(opaque(card), 0))
            .center(Length::Fill)
            .style(backdrop)
            .into(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn draft(name: &str) -> Draft {
        let index = crate::demo::commands();
        let c = index.commands.iter().find(|c| c.label == name).unwrap();
        Draft::new("1".into(), c.clone())
    }

    #[test]
    fn a_command_is_sent_only_when_complete() {
        let mut d = draft("join");
        assert_eq!(d.missing(), Some(0));
        d.given[0].written = " friday ".into();
        // One of the choices, not any text.
        d.given[1].written = "anything".into();
        assert_eq!(d.missing(), Some(1));
        d.given[1].chosen = Some((json!("Attack"), "Attack".into()));
        assert_eq!(d.missing(), None);
        // A person written by hand and not chosen stops it, even if optional.
        d.given[2].written = "mar".into();
        assert_eq!(d.missing(), Some(2));
        d.given[2].written.clear();
        assert_eq!(
            d.data()["options"],
            json!([{"type": 3, "name": "event", "value": "friday"}, {"type": 3, "name": "role", "value": "Attack"}])
        );
        assert_eq!(draft("calendar").missing(), None);
    }

    #[test]
    fn numbers_are_numbers() {
        let mut o = draft("join").command.options[0].clone();
        let value = |o: &CommandOption, s: &str| {
            Given {
                written: s.into(),
                chosen: None,
            }
            .value(o)
        };
        o.kind = 4;
        assert_eq!(
            (value(&o, "12"), value(&o, "1.5"), value(&o, "x")),
            (Some(json!(12)), None, None)
        );
        o.kind = 10;
        assert_eq!((value(&o, "1,5"), value(&o, "inf")), (Some(json!(1.5)), None));
        o.kind = 11;
        assert_eq!(value(&o, "file.png"), None);
    }

    #[test]
    fn what_starts_a_command() {
        assert_eq!(query("/"), Some(""));
        assert_eq!(query("/event list"), Some("event list"));
        for no in ["", "a /b", "// comment", "/ x", "/a\nb"] {
            assert_eq!(query(no), None, "{no}");
        }
    }

    #[test]
    fn forms_are_filled_and_sent_as_they_came() {
        let form = crate::demo::form("1");
        let entries = form.components.iter().map(|c| Entry::of(inner(c))).collect();
        let mut f = OpenForm {
            form,
            channel_id: "1".into(),
            entries,
        };
        assert!(f.known() && !f.ready(), "the game is required");
        f.entries[0] = Entry::Short("PoE".into());
        f.entries[1] = Entry::Long(text_editor::Content::with_text("two\nlines"));
        assert!(f.ready());
        assert_eq!(
            f.data()["components"],
            json!([
                {"type": 1, "components": [{"type": 4, "custom_id": "game", "value": "PoE"}]},
                {"type": 18, "id": 2, "component": {"type": 4, "custom_id": "notes", "value": "two\nlines"}}
            ])
        );
        // Something Rico does not know: it is not sent half done.
        f.form.components.push(Component::Unknown);
        f.entries.push(Entry::Nothing);
        assert!(!f.ready());
    }
}
