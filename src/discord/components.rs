//! What bots put in messages to click or fill in (buttons, menus, forms) and
//! their commands.
//!
//! All of it is written by others: how deep and how many pieces are bounded,
//! and a piece that is not known becomes [`Component::Unknown`].

use serde::{Deserialize, Deserializer};
use serde_json::{json, Value};

use super::models::{EmbedMedia, Emoji};

/// Most pieces read of a message or a form (Discord allows 40).
const MAX_PIECES: usize = 100;
/// Deepest nesting (group, section, piece).
const MAX_DEPTH: usize = 5;
/// Most options of a menu, or choices of a command's option.
pub const MAX_OPTIONS: usize = 25;
/// Most commands kept for a server, and options of each.
const MAX_COMMANDS: usize = 5000;
const MAX_COMMAND_OPTIONS: usize = 25;
const MAX_TEXT: usize = 4000;

/// A message only its reader sees, and a bot still preparing its answer.
pub const EPHEMERAL: u64 = 1 << 6;
pub const LOADING: u64 = 1 << 7;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ButtonPiece {
    /// 1 main, 2 plain, 3 green, 4 red, 5 link.
    pub style: u8,
    pub label: String,
    pub emoji: Option<(Option<String>, String, bool)>,
    pub custom_id: String,
    /// Only in links.
    pub url: Option<String>,
    pub disabled: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Choice {
    pub label: String,
    pub value: String,
    pub detail: String,
    /// Chosen from the start.
    pub chosen: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Menu {
    /// 3 the bot's options, 5 people, 6 roles, 7 both, 8 channels.
    pub kind: u8,
    pub custom_id: String,
    pub placeholder: String,
    /// Only with `kind` 3.
    pub options: Vec<Choice>,
    /// Channel types accepted, all if empty.
    pub channel_types: Vec<u8>,
    pub min: usize,
    pub max: usize,
    pub disabled: bool,
}

/// A text field of a form.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Field {
    pub custom_id: String,
    pub label: String,
    pub long: bool,
    pub required: bool,
    pub min: usize,
    pub max: usize,
    pub value: String,
    pub placeholder: String,
}

#[derive(Debug, Clone)]
pub enum Component {
    Row(Vec<Self>),
    Button(ButtonPiece),
    Menu(Menu),
    Field(Field),
    Text(String),
    /// Text with something on its side.
    Section(Vec<Self>, Option<Box<Self>>),
    Pictures(Vec<EmbedMedia>),
    Line,
    Group(Option<u32>, Vec<Self>),
    /// In forms: a name and a description over a piece. `id` goes back in
    /// the answer.
    Label {
        id: Option<u64>,
        title: String,
        detail: String,
        piece: Box<Self>,
    },
    Unknown,
}

fn string(v: &Value, key: &str) -> String {
    let s = v[key].as_str().unwrap_or_default();
    s.chars().take(MAX_TEXT).collect()
}

fn number(v: &Value, key: &str) -> Option<usize> {
    v[key].as_u64().and_then(|n| usize::try_from(n).ok())
}

fn list(v: &Value, depth: usize, left: &mut usize) -> Vec<Component> {
    let items = v.as_array().map(Vec::as_slice).unwrap_or_default();
    let mut out = Vec::new();
    for item in items {
        if depth >= MAX_DEPTH || *left == 0 {
            break;
        }
        *left -= 1;
        out.push(piece(item, depth, left));
    }
    out
}

fn one(v: &Value, depth: usize, left: &mut usize) -> Option<Box<Component>> {
    let list = list(&json!([v]), depth, left);
    list.into_iter().next().filter(|_| v.is_object()).map(Box::new)
}

fn piece(v: &Value, depth: usize, left: &mut usize) -> Component {
    let inside = |key: &str, left: &mut usize| list(&v[key], depth + 1, left);
    let media = |v: &Value| serde_json::from_value::<EmbedMedia>(v.clone()).ok();
    match v["type"].as_u64().unwrap_or(0) {
        1 => Component::Row(inside("components", left)),
        2 => Component::Button(ButtonPiece {
            style: v["style"].as_u64().and_then(|s| s.try_into().ok()).unwrap_or(2),
            label: string(v, "label"),
            emoji: serde_json::from_value::<Emoji>(v["emoji"].clone())
                .ok()
                .map(|e| (e.id.clone(), e.label(), e.animated)),
            custom_id: string(v, "custom_id"),
            url: v["url"].as_str().map(str::to_string),
            disabled: v["disabled"].as_bool().unwrap_or(false),
        }),
        kind @ (3 | 5..=8) => {
            let options = v["options"].as_array().map(Vec::as_slice).unwrap_or_default();
            let options: Vec<Choice> = options
                .iter()
                .take(MAX_OPTIONS)
                .map(|o| Choice {
                    label: string(o, "label"),
                    value: string(o, "value"),
                    detail: string(o, "description"),
                    chosen: o["default"].as_bool().unwrap_or(false),
                })
                .collect();
            let types = v["channel_types"]
                .as_array()
                .map(Vec::as_slice)
                .unwrap_or_default();
            let max = number(v, "max_values").unwrap_or(1).clamp(1, MAX_OPTIONS);
            Component::Menu(Menu {
                kind: kind as u8,
                custom_id: string(v, "custom_id"),
                placeholder: string(v, "placeholder"),
                options,
                channel_types: types.iter().filter_map(|t| t.as_u64()?.try_into().ok()).collect(),
                min: number(v, "min_values").unwrap_or(1).min(max),
                max,
                disabled: v["disabled"].as_bool().unwrap_or(false),
            })
        }
        4 => Component::Field(Field {
            custom_id: string(v, "custom_id"),
            label: string(v, "label"),
            long: v["style"].as_u64() == Some(2),
            required: v["required"].as_bool().unwrap_or(true),
            min: number(v, "min_length").unwrap_or(0).min(MAX_TEXT),
            max: number(v, "max_length").unwrap_or(MAX_TEXT).clamp(1, MAX_TEXT),
            value: string(v, "value"),
            placeholder: string(v, "placeholder"),
        }),
        9 => {
            let parts = inside("components", left);
            Component::Section(parts, one(&v["accessory"], depth + 1, left))
        }
        10 => Component::Text(string(v, "content")),
        11 => Component::Pictures(media(&v["media"]).into_iter().collect()),
        12 => {
            let items = v["items"].as_array().map(Vec::as_slice).unwrap_or_default();
            let items = items.iter().take(10).filter_map(|i| media(&i["media"]));
            Component::Pictures(items.collect())
        }
        14 => Component::Line,
        17 => {
            let colour = v["accent_color"].as_u64().filter(|c| *c <= 0xFF_FF_FF);
            Component::Group(colour.map(|c| c as u32), inside("components", left))
        }
        18 => match one(&v["component"], depth + 1, left) {
            Some(piece) => Component::Label {
                id: v["id"].as_u64(),
                title: string(v, "label"),
                detail: string(v, "description"),
                piece,
            },
            None => Component::Unknown,
        },
        _ => Component::Unknown,
    }
}

pub fn read(v: &Value) -> Vec<Component> {
    list(v, 0, &mut MAX_PIECES.clone())
}

pub fn de<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<Component>, D::Error> {
    Ok(read(&Value::deserialize(d)?))
}

/// As [`de`], for updates: `None` is a field that is not there.
pub fn de_some<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Vec<Component>>, D::Error> {
    de(d).map(Some)
}

impl Component {
    /// This piece and those inside it.
    pub fn walk<'a>(&'a self, visit: &mut dyn FnMut(&'a Self)) {
        visit(self);
        match self {
            Self::Row(parts) | Self::Group(_, parts) => parts.iter().for_each(|p| p.walk(visit)),
            Self::Section(parts, side) => {
                parts.iter().for_each(|p| p.walk(visit));
                if let Some(s) = side {
                    s.walk(visit);
                }
            }
            Self::Label { piece, .. } => piece.walk(visit),
            _ => {}
        }
    }
}

/// The button that sends `custom_id`, if it can be pressed.
pub fn button<'a>(all: &'a [Component], custom_id: &str) -> Option<&'a ButtonPiece> {
    let mut found = None;
    for c in all {
        c.walk(&mut |c| match c {
            Component::Button(b) if b.custom_id == custom_id && !b.disabled && b.url.is_none() => {
                found = Some(b);
            }
            _ => {}
        });
    }
    found.filter(|b| !b.custom_id.is_empty())
}

pub fn menu<'a>(all: &'a [Component], custom_id: &str) -> Option<&'a Menu> {
    let mut found = None;
    for c in all {
        c.walk(&mut |c| match c {
            Component::Menu(m) if m.custom_id == custom_id && !m.disabled => found = Some(m),
            _ => {}
        });
    }
    found.filter(|m| !m.custom_id.is_empty())
}

/// The texts, one after the other (messages made only of pieces).
pub fn texts(all: &[Component]) -> Vec<&str> {
    let mut out = Vec::new();
    for c in all {
        c.walk(&mut |c| {
            if let Component::Text(t) = c {
                out.push(t.as_str());
            }
        });
    }
    out
}

/// The command a bot's message answers to.
#[derive(Debug, Clone, Deserialize)]
pub struct Used {
    #[serde(default)]
    pub name: String,
    pub user: super::models::User,
}

/// What can be given to a command.
#[derive(Debug, Clone)]
pub struct CommandOption {
    /// 3 text, 4 whole number, 5 yes or no, 6 person, 7 channel, 8 role,
    /// 9 person or role, 10 number, 11 file.
    pub kind: u8,
    /// As Discord wants it, and as it is shown.
    pub name: String,
    pub label: String,
    pub detail: String,
    pub required: bool,
    /// Shown name and value (text or number).
    pub choices: Vec<(String, Value)>,
    /// The bot suggests the values while one writes.
    pub autocomplete: bool,
    pub channel_types: Vec<u8>,
}

/// A command, with its subcommand if it has them (`/role add`).
#[derive(Debug, Clone)]
pub struct Command {
    pub id: String,
    pub application_id: String,
    version: String,
    /// The name alone, and those of the group and the subcommand, with
    /// their type.
    root: String,
    path: Vec<(u8, String)>,
    /// What one writes, without `/`.
    pub label: String,
    pub detail: String,
    pub options: Vec<CommandOption>,
    /// Permissions needed unless the server says otherwise.
    pub needs: Option<u64>,
}

/// The commands that can be used in a place.
#[derive(Debug, Clone, Default)]
pub struct CommandIndex {
    pub commands: Vec<Command>,
    /// Name of each application, by id.
    pub apps: std::collections::HashMap<String, String>,
}

/// The name in the user's language, or the plain one.
fn shown(v: &Value, key: &str) -> String {
    let local = string(v, &format!("{key}_localized"));
    if local.is_empty() {
        string(v, key)
    } else {
        local
    }
}

fn option(v: &Value) -> CommandOption {
    let choices = v["choices"].as_array().map(Vec::as_slice).unwrap_or_default();
    let types = v["channel_types"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default();
    CommandOption {
        kind: v["type"].as_u64().and_then(|t| t.try_into().ok()).unwrap_or(0),
        name: string(v, "name"),
        label: shown(v, "name"),
        detail: shown(v, "description"),
        required: v["required"].as_bool().unwrap_or(false),
        choices: read_choices(choices),
        autocomplete: v["autocomplete"].as_bool().unwrap_or(false),
        channel_types: types.iter().filter_map(|t| t.as_u64()?.try_into().ok()).collect(),
    }
}

/// Choices of an option, or suggested by a bot.
pub fn read_choices(items: &[Value]) -> Vec<(String, Value)> {
    items
        .iter()
        .take(MAX_OPTIONS)
        .filter(|c| c["value"].is_string() || c["value"].is_number())
        .map(|c| (shown(c, "name"), c["value"].clone()))
        .collect()
}

impl CommandIndex {
    /// `None` if Discord has not prepared the list yet.
    pub fn read(v: &Value) -> Option<Self> {
        let mut out = Self::default();
        for a in v["applications"].as_array()?.iter().take(MAX_COMMANDS) {
            out.apps.insert(string(a, "id"), string(a, "name"));
        }
        for c in v["application_commands"].as_array()? {
            // Only those written with `/`.
            if c["type"].as_u64().unwrap_or(1) != 1 {
                continue;
            }
            let options = c["options"].as_array().map(Vec::as_slice).unwrap_or_default();
            out.add(c, &[], options);
        }
        out.commands.sort_by(|a, b| a.label.cmp(&b.label));
        Some(out)
    }

    fn add(&mut self, c: &Value, path: &[&Value], options: &[Value]) {
        let options = &options[..options.len().min(MAX_COMMAND_OPTIONS)];
        let is_sub = |o: &&Value| matches!(o["type"].as_u64(), Some(1 | 2));
        if path.len() < 2 && options.iter().any(|o| is_sub(&o)) {
            for sub in options.iter().filter(is_sub) {
                let inner = sub["options"].as_array().map(Vec::as_slice).unwrap_or_default();
                let path: Vec<&Value> = path.iter().copied().chain([sub]).collect();
                self.add(c, &path, inner);
            }
            return;
        }
        if self.commands.len() >= MAX_COMMANDS {
            return;
        }
        let names = std::iter::once(c).chain(path.iter().copied());
        self.commands.push(Command {
            id: string(c, "id"),
            application_id: string(c, "application_id"),
            version: string(c, "version"),
            root: string(c, "name"),
            path: path
                .iter()
                .map(|p| (p["type"].as_u64().unwrap_or(1) as u8, string(p, "name")))
                .collect(),
            label: names.map(|n| shown(n, "name")).collect::<Vec<_>>().join(" "),
            detail: shown(path.last().copied().unwrap_or(c), "description"),
            options: options.iter().map(option).collect(),
            needs: c["default_member_permissions"]
                .as_str()
                .and_then(|p| p.parse().ok()),
        });
    }

    /// The commands that match what is written after `/`: first those that
    /// start with it.
    pub fn matching(&self, query: &str, max: usize, allowed: &dyn Fn(&Command) -> bool) -> Vec<&Command> {
        let q = query.to_lowercase();
        let starts = |c: &&Command| c.label.to_lowercase().starts_with(&q);
        let first = self.commands.iter().filter(starts);
        let then = self
            .commands
            .iter()
            .filter(|c| !starts(c) && c.label.to_lowercase().contains(&q));
        first.chain(then).filter(|c| allowed(c)).take(max).collect()
    }
}

impl Command {
    /// What Discord wants to run it: `given` are the options by name, and
    /// whether each is the one being written (only to ask for suggestions).
    pub fn data(&self, given: &[(&CommandOption, Value, bool)]) -> Value {
        let mut options: Vec<Value> = given
            .iter()
            .map(|(o, value, focused)| {
                let mut v = json!({"type": o.kind, "name": o.name, "value": value});
                if *focused {
                    v["focused"] = json!(true);
                }
                v
            })
            .collect();
        for (kind, name) in self.path.iter().rev() {
            options = vec![json!({"type": kind, "name": name, "options": options})];
        }
        json!({
            "version": self.version, "id": self.id, "name": self.root, "type": 1,
            "options": options, "attachments": []
        })
    }
}

/// A form a bot opens after something of ours.
#[derive(Debug, Clone, Deserialize)]
pub struct Form {
    pub id: String,
    #[serde(default)]
    pub nonce: Option<String>,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub custom_id: String,
    pub application: FormApp,
    #[serde(default, deserialize_with = "de")]
    pub components: Vec<Component>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct FormApp {
    pub id: String,
    #[serde(default)]
    pub name: String,
}

/// What Discord says of something we sent to a bot, known by its `nonce`.
#[derive(Debug, Clone, Deserialize)]
pub struct BotAnswer {
    pub nonce: String,
    #[serde(default)]
    pub choices: Vec<Value>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn buttons_and_menus() {
        let all = read(&json!([
            {"type": 1, "components": [
                {"type": 2, "style": 3, "label": "Join", "custom_id": "join", "emoji": {"name": "🦀"}},
                {"type": 2, "style": 5, "label": "Site", "url": "https://a.example"},
                {"type": 2, "style": 1, "label": "Off", "custom_id": "off", "disabled": true}
            ]},
            {"type": 1, "components": [
                {"type": 3, "custom_id": "role", "max_values": 2, "min_values": 9,
                 "options": [{"label": "A", "value": "a", "default": true}, {"label": "B", "value": "b"}]}
            ]},
            {"type": 17, "accent_color": 255, "components": [
                {"type": 9, "components": [{"type": 10, "content": "hi"}],
                 "accessory": {"type": 2, "style": 2, "label": "In", "custom_id": "in"}}
            ]},
            {"type": 99}, 5, null
        ]));
        assert_eq!(button(&all, "join").unwrap().label, "Join");
        assert_eq!(button(&all, "in").unwrap().label, "In");
        // Not pressed: disabled, a link, not there.
        assert!(button(&all, "off").is_none() && button(&all, "").is_none() && button(&all, "x").is_none());
        let m = menu(&all, "role").unwrap();
        assert_eq!((m.min, m.max, m.options.len()), (2, 2, 2));
        assert_eq!(texts(&all), ["hi"]);
        assert!(matches!(all.last(), Some(Component::Unknown)));
    }

    #[test]
    fn hostile_pieces_are_bounded() {
        let mut deep = json!({"type": 1, "components": []});
        for _ in 0..60 {
            deep = json!({"type": 1, "components": [deep]});
        }
        let many = json!(vec![json!({"type": 10, "content": "x".repeat(9000)}); 3000]);
        let mut count = 0;
        for c in read(&many).iter().chain(&read(&json!([deep]))) {
            c.walk(&mut |c| {
                count += 1;
                if let Component::Text(t) = c {
                    assert_eq!(t.len(), MAX_TEXT);
                }
            });
        }
        assert!(count <= 2 * MAX_PIECES);
        assert!(read(&json!("text")).is_empty());
    }

    fn index() -> CommandIndex {
        CommandIndex::read(&json!({
            "applications": [{"id": "10", "name": "Events"}],
            "application_commands": [
                {"id": "1", "application_id": "10", "version": "3", "name": "join", "name_localized": "iscriviti",
                 "description": "Join", "type": 1, "default_member_permissions": "8", "options": [
                    {"type": 3, "name": "role", "required": true,
                     "choices": [{"name": "Attack", "value": "a"}, {"name": "bad", "value": {}}]}]},
                {"id": "2", "application_id": "10", "version": "1", "name": "event", "description": "", "options": [
                    {"type": 1, "name": "list", "description": "All"},
                    {"type": 2, "name": "day", "options": [
                        {"type": 1, "name": "set", "options": [{"type": 4, "name": "n"}]}]}]},
                {"id": "3", "application_id": "10", "version": "1", "name": "Report", "type": 3}
            ]
        }))
        .unwrap()
    }

    #[test]
    fn commands_and_subcommands() {
        let i = index();
        let labels: Vec<_> = i.commands.iter().map(|c| c.label.as_str()).collect();
        assert_eq!(labels, ["event day set", "event list", "iscriviti"]);
        let found = |q: &str| -> Vec<String> {
            let all = i.matching(q, 2, &|_| true);
            all.iter().map(|c| c.label.clone()).collect()
        };
        assert_eq!(found("LIST"), ["event list"]);
        assert_eq!(found("i"), ["iscriviti", "event list"]);
        assert!(i.matching("isc", 9, &|c| c.needs.is_none()).is_empty());
        assert_eq!(i.commands[2].options[0].choices.len(), 1);

        let c = &i.commands[0];
        let data = c.data(&[(&c.options[0], json!(5), false)]);
        assert_eq!(data["name"], "event");
        assert_eq!(
            data["options"],
            json!([{"type": 2, "name": "day", "options": [
                {"type": 1, "name": "set", "options": [{"type": 4, "name": "n", "value": 5}]}]}])
        );
        // The name sent is never the translated one.
        let c = &i.commands[2];
        let data = c.data(&[(&c.options[0], json!("a"), true)]);
        assert_eq!(
            (&data["name"], &data["options"][0]["focused"]),
            (&json!("join"), &json!(true))
        );
        // Not prepared yet, or broken.
        assert!(CommandIndex::read(&json!({"code": 110000, "retry_after": 2})).is_none());
        assert!(CommandIndex::read(&json!(null)).is_none());
    }

    #[test]
    fn forms() {
        let f: Form = serde_json::from_value(json!({
            "id": "1", "nonce": "2", "title": "T", "custom_id": "form", "application": {"id": "10", "name": "Events"},
            "components": [
                {"type": 1, "components": [{"type": 4, "custom_id": "a", "label": "A", "style": 2, "max_length": 9_999_999}]},
                {"type": 18, "id": 7, "label": "B", "component": {"type": 4, "custom_id": "b", "required": false}},
                {"type": 18, "label": "broken"}
            ]
        }))
        .unwrap();
        assert_eq!(f.components.len(), 3);
        assert!(matches!(&f.components[0], Component::Row(r)
            if matches!(&r[0], Component::Field(f) if f.long && f.required && f.max == MAX_TEXT)));
        assert!(matches!(&f.components[1], Component::Label { id: Some(7), .. }));
        assert!(matches!(f.components[2], Component::Unknown));
    }
}
