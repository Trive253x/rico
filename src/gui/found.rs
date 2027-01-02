//! The panels under the channel's header: pinned messages (`pins.rs`),
//! search (`search.rs`) and threads (`threads.rs`). Which one is open, their
//! frame, the end of their lists and the rows of the messages.

use std::collections::HashMap;

use iced::widget::column;

use super::*;
use crate::discord::models::{Embed, MessageUpdate};
use crate::store::Store;

/// Text shown of each message.
const MAX_CHARS: usize = 400;
const MAX_LINES: usize = 8;
const WIDTH: f32 = 400.0;
/// Where the channel's header ends, from the top of the window.
pub const UNDER_HEADER: f32 = 80.0;

/// One at a time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Panel {
    Pins,
    Search,
    Threads,
}

impl Gui {
    /// The panel on screen: the open one, if it is of the open channel and
    /// we can read there.
    pub(super) fn panel_shown(&self) -> Option<Panel> {
        let c = self.store.current.as_deref()?;
        self.panel.filter(|p| {
            self.store.can_read_history(c)
                && match p {
                    Panel::Pins => self.pins.channel_id == c,
                    Panel::Search => true,
                    Panel::Threads => self.threads.channel_id == self.store.parent_channel(c),
                }
        })
    }

    /// The panel's button: closes it, or opens it in place of the others.
    /// The channel it is opened for.
    pub(super) fn toggle_panel(&mut self, panel: Panel) -> Option<String> {
        if self.panel_shown() == Some(panel) {
            self.panel = None;
            return None;
        }
        let c = self.store.current.clone()?;
        if !self.store.can_read_history(&c) {
            return None;
        }
        self.panel = Some(panel);
        Some(c)
    }
}

/// What the end of a panel's list says.
pub struct ListEnd {
    /// While the answer is on its way.
    pub loading: Option<&'static str>,
    pub error: Option<String>,
    /// The list is empty.
    pub empty: Option<&'static str>,
    /// The button that asks the rest, if there is any.
    pub more: Option<&'static str>,
    /// Sent by that button, also to try again after an error.
    pub on_more: Message,
}

impl ListEnd {
    pub fn add_to(self, mut list: Column<'_, Message>) -> Column<'_, Message> {
        let button_label = match (&self.loading, &self.error) {
            (Some(_), _) => None,
            (None, Some(_)) => Some(t("Try again", "Riprova")),
            (None, None) => self.more,
        };
        let text_only = |s: &str| Some(s.to_string());
        if let Some(s) = self
            .loading
            .and_then(text_only)
            .or(self.error)
            .or_else(|| self.empty.and_then(text_only))
        {
            list = list.push(note(s));
        }
        if let Some(label) = button_label {
            list = list.push(
                button(text(label).size(12))
                    .on_press(self.on_more)
                    .padding([6, 10])
                    .style(ghost),
            );
        }
        list
    }
}

pub fn note<'a>(s: String) -> Element<'a, Message> {
    container(text(s).size(13).color(pal::muted()).shaping(Shaping::Advanced))
        .padding([6, 10])
        .into()
}

/// A message as the panels show it, prepared once when it arrives.
#[derive(Debug, Clone)]
pub struct Row {
    pub message_id: String,
    pub channel_id: String,
    pub author_id: String,
    author: String,
    when: String,
    text: String,
    /// The files attached, in words.
    files: Option<String>,
    /// The channel, where the panel shows messages of several.
    pub place: Option<String>,
}

impl Row {
    pub fn new(m: &DMessage, store: &Store, time: &str) -> Self {
        let channel_id = m.channel_id.as_str();
        let guild = store.channel_guild.get(channel_id).map(String::as_str);
        Self {
            message_id: m.id.clone(),
            channel_id: m.channel_id.clone(),
            place: None,
            author_id: m.author.id.clone(),
            author: store.name_in(guild, &m.author),
            when: crate::text::parse_ts(&m.timestamp)
                .map(|d| format!("{} {}", crate::text::day_label(d.date_naive()), d.format(time)))
                .unwrap_or_default(),
            text: body(&m.content, &m.embeds, store, channel_id)
                .or_else(|| {
                    let ctx = store.text_ctx(Some(channel_id));
                    crate::text::special_note(m, &ctx).map(|note| shorten(&note))
                })
                .unwrap_or_default(),
            files: files(&m.attachments),
        }
    }

    /// Its author, and the start of what it says on one line.
    pub fn first_line(self) -> (String, String) {
        let said = self.text.lines().find(|l| !l.trim().is_empty());
        let said = said.map(str::to_string).or(self.files);
        (self.author, said.unwrap_or_default())
    }

    /// As it is quoted in the windows that ask something about it.
    pub fn quote<'a>(self) -> Element<'a, Message> {
        let colour = user_color(&self.author_id);
        let (author, said) = self.first_line();
        container(
            column![
                text(author)
                    .size(13)
                    .font(SEMIBOLD)
                    .color(colour)
                    .shaping(Shaping::Advanced),
                text(said).size(13).shaping(Shaping::Advanced),
            ]
            .spacing(2),
        )
        .width(Length::Fill)
        .padding([8, 12])
        .style(outlined)
        .into()
    }

    /// The message was edited: only what the update carries changes.
    pub fn edited(&mut self, u: &MessageUpdate, store: &Store) {
        let content = u.content.as_deref().unwrap_or_default();
        let embeds = u.embeds.as_deref().unwrap_or_default();
        if let Some(text) = body(content, embeds, store, &self.channel_id) {
            self.text = text;
        } else if u.content.is_some() && u.embeds.is_some() {
            self.text.clear();
        }
        if let Some(a) = &u.attachments {
            self.files = files(a);
        }
    }
}

/// The text of a message, or without it the first card's title or
/// description. `None` if there is neither.
fn body(content: &str, embeds: &[Embed], store: &Store, channel_id: &str) -> Option<String> {
    let card = || {
        embeds
            .iter()
            .find_map(|e| e.title.as_deref().or(e.description.as_deref()))
    };
    let text = Some(content).filter(|c| !c.trim().is_empty()).or_else(card)?;
    // Rendered whole, then cut: a cut spoiler would no longer be hidden.
    let ctx = store.text_ctx(Some(channel_id));
    Some(shorten(&crate::text::render_content(text, &ctx)))
}

fn files(attachments: &[Attachment]) -> Option<String> {
    match attachments {
        [] => None,
        [one] => Some(shorten(&tf!("File: {}", "File: {}", one.filename))),
        many => Some(tf!("{} files", "{} file", many.len())),
    }
}

fn shorten(s: &str) -> String {
    let s = s.trim();
    let lines: Vec<&str> = s.lines().take(MAX_LINES).collect();
    let mut out: String = lines.join("\n").chars().take(MAX_CHARS).collect();
    if out.len() < s.len() {
        out.push('…');
    }
    out
}

/// A message of the list; a click goes to it.
pub fn row_view<'a>(
    r: &'a Row,
    store: &'a Store,
    images: &'a HashMap<String, Preview>,
    on_press: Message,
) -> Element<'a, Message> {
    let guild = store.channel_guild.get(&r.channel_id).map(String::as_str);
    let image = store
        .avatar_url(guild, &r.author_id, AVATAR_PX)
        .and_then(|u| images.get(&u));
    let mut head = row![
        text(&r.author)
            .size(13)
            .font(SEMIBOLD)
            .color(user_color(&r.author_id))
            .shaping(Shaping::Advanced),
        text(&r.when).size(11).color(pal::muted()),
    ]
    .spacing(8)
    .align_y(Vertical::Center);
    if let Some(p) = &r.place {
        head = head.push(text(p).size(11).color(pal::muted()).shaping(Shaping::Advanced));
    }
    let mut said = column![head].spacing(2).width(Length::Fill);
    for line in [Some(&r.text).filter(|t| !t.is_empty()), r.files.as_ref()]
        .into_iter()
        .flatten()
    {
        said = said.push(
            text(line)
                .size(13)
                .color(pal::text())
                .shaping(Shaping::Advanced)
                .wrapping(text::Wrapping::WordOrGlyph),
        );
    }
    button(row![avatar_with(&r.author, &r.author_id, 28.0, image), said,].spacing(10))
        .on_press(on_press)
        .width(Length::Fill)
        .padding([8, 10])
        .style(ghost)
        .into()
}

/// The frame of the panel: title, close button, what stays at the top
/// (`fixed`) and the list. A click below the header, outside of it, closes it.
pub fn panel<'a>(
    title: &'a str,
    fixed: Option<Element<'a, Message>>,
    list: Column<'a, Message>,
) -> Element<'a, Message> {
    let mut body = column![row![
        text(title).size(15).font(BOLD),
        space::horizontal(),
        button(text(t("Close (Esc)", "Chiudi (Esc)")).size(12))
            .on_press(Message::ClosePanel)
            .padding([4, 10])
            .style(ghost),
    ]
    .align_y(Vertical::Center)]
    .spacing(10)
    .width(WIDTH);
    if let Some(e) = fixed {
        body = body.push(e);
    }
    body = body.push(scrollable(list).direction(thin()).style(thin_scrollbar));
    let panel = container(body)
        .padding([12, 12])
        .max_height(520.0)
        .style(outlined);
    // Not over the header: with a panel open, the button of another one opens
    // that one with a single click.
    column![
        space::vertical().height(UNDER_HEADER),
        opaque(
            mouse_area(
                container(opaque(panel))
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .align_x(Horizontal::Right)
                    .padding(Padding {
                        top: 8.0,
                        right: 16.0,
                        bottom: 16.0,
                        left: 16.0,
                    }),
            )
            .on_press(Message::ClosePanel),
        )
    ]
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_texts_are_shortened() {
        assert_eq!(shorten("  hi\n"), "hi");
        assert_eq!(shorten(&"x".repeat(1000)).chars().count(), MAX_CHARS + 1);
        assert_eq!(shorten(&"a\n".repeat(30)).lines().count(), MAX_LINES);
    }

    #[test]
    fn an_edit_changes_only_what_it_carries() {
        let store = Store::demo();
        let mut m = crate::demo::local_message("1001", None, "before", None);
        m.attachments = serde_json::from_value(serde_json::json!([
            {"id": "1", "filename": "a.txt", "url": "https://cdn.discordapp.com/a.txt", "size": 1}
        ]))
        .unwrap();
        let mut row = Row::new(&m, &store, "%H:%M");
        let mut edit = |more: serde_json::Value| {
            let mut v = serde_json::json!({"id": m.id, "channel_id": "1001"});
            v.as_object_mut()
                .unwrap()
                .extend(more.as_object().unwrap().clone());
            row.edited(&serde_json::from_value(v).unwrap(), &store);
            (
                row.text.clone(),
                row.files.as_deref().is_some_and(|f| f.contains("a.txt")),
            )
        };
        assert_eq!(
            edit(serde_json::json!({"content": "after"})),
            ("after".into(), true)
        );
        assert_eq!(edit(serde_json::json!({"embeds": []})), ("after".into(), true));
        assert_eq!(
            edit(serde_json::json!({"content": "", "embeds": [{"title": "Card"}]})),
            ("Card".into(), true)
        );
        assert_eq!(
            edit(serde_json::json!({"content": "", "embeds": [], "attachments": []})),
            (String::new(), false)
        );
    }

    #[test]
    fn a_cut_spoiler_stays_hidden() {
        let store = Store::demo();
        let secret = format!("||{}||", "secret ".repeat(100));
        let m = crate::demo::local_message("1001", None, &secret, None);
        let row = Row::new(&m, &store, "%H:%M");
        assert!(
            row.text.ends_with('…') && !row.text.contains("secret"),
            "{}",
            row.text
        );
    }
}
