//! Tagging with `@` while writing, as on Discord: typing `@` and the start
//! of a name opens a list of people and roles above the message box; the
//! arrows move in it, Enter or Tab (or a click) choose, Esc closes it.
//!
//! The box shows `@name`; when sending, every name chosen from the list is
//! turned into Discord's tag (`<@id>`, `<@&id>`). A name typed by hand
//! stays plain text, as on Discord.

use iced::alignment::Vertical;
use iced::widget::text::Shaping;
use iced::widget::{column, container, row, text, Column};
use iced::{Color, Element, Length};

use super::motion::button;
use super::style::{self, pal, SEMIBOLD};
use super::Message;
use crate::i18n::t;
use crate::store::{Candidate, Tagged};

/// The longest `@query` the list follows (Discord names are at most 32).
const MAX_QUERY_CHARS: usize = 32;
/// How many names chosen in one draft are remembered.
const MAX_CHOSEN: usize = 50;
/// Pause in the typing before asking Discord for members.
pub const SEARCH_PAUSE: std::time::Duration = std::time::Duration::from_millis(300);
/// Searches remembered (not asked again) before starting over.
pub const MAX_SEARCHES: usize = 200;

/// The list open above the message box.
#[derive(Debug, Clone, Default)]
pub struct Picker {
    /// What follows the `@`.
    pub query: String,
    pub items: Vec<Candidate>,
    pub selected: usize,
}

/// Names chosen from the list in the current draft: `@name` → tag.
#[derive(Debug, Clone, Default)]
pub struct Chosen(Vec<(String, String)>);

impl Chosen {
    pub fn add(&mut self, c: &Candidate) {
        let written = c.written();
        self.0.retain(|(w, _)| *w != written);
        if self.0.len() >= MAX_CHOSEN {
            self.0.remove(0);
        }
        self.0.push((written, c.token()));
    }

    pub fn clear(&mut self) {
        self.0.clear();
    }

    /// The text to send: each chosen `@name` (not inside a word: no letter,
    /// digit or `_` right before or after it) becomes its tag. Longer names first, so `@Marco (ops)`
    /// wins over `@Marco`.
    pub fn apply(&self, text: &str) -> String {
        let mut names: Vec<&(String, String)> = self.0.iter().collect();
        names.sort_by_key(|(w, _)| std::cmp::Reverse(w.len()));
        let mut out = String::with_capacity(text.len());
        let mut rest = text;
        let mut prev: Option<char> = None;
        'outer: while !rest.is_empty() {
            let word_before = prev.is_some_and(|c| c.is_alphanumeric() || c == '_');
            if rest.starts_with('@') && !word_before {
                for (written, token) in &names {
                    if let Some(after) = rest.strip_prefix(written.as_str()) {
                        let ends = after
                            .chars()
                            .next()
                            .is_none_or(|c| !(c.is_alphanumeric() || c == '_'));
                        if ends {
                            out.push_str(token);
                            prev = written.chars().next_back();
                            rest = after;
                            continue 'outer;
                        }
                    }
                }
            }
            let mut chars = rest.chars();
            if let Some(c) = chars.next() {
                out.push(c);
                prev = Some(c);
            }
            rest = chars.as_str();
        }
        out
    }
}

/// The `@query` being typed at the end of the text: where the `@` is
/// (byte index) and what follows it. The `@` must start the text or follow
/// a space; the query has no spaces.
pub fn query(text: &str) -> Option<(usize, &str)> {
    let at = text.rfind('@')?;
    let q = &text[at + 1..];
    let before_ok = text[..at].chars().next_back().is_none_or(char::is_whitespace);
    let q_ok = !q.chars().any(char::is_whitespace) && q.chars().count() <= MAX_QUERY_CHARS;
    (before_ok && q_ok).then_some((at, q))
}

/// The text with the `@query` at `at` replaced by the chosen name and a space.
pub fn insert(text: &str, at: usize, c: &Candidate) -> String {
    let start = text.get(..at).unwrap_or(text);
    format!("{start}{} ", c.written())
}

fn role_color(color: u32) -> Color {
    if color == 0 {
        pal::text()
    } else {
        Color::from_rgb8((color >> 16) as u8, (color >> 8) as u8, color as u8)
    }
}

/// The list, above the message box.
pub fn view(p: &Picker) -> Element<'_, Message> {
    let header = text(t("Members and roles", "Membri e ruoli"))
        .size(11)
        .color(pal::muted());
    let rows = p
        .items
        .iter()
        .enumerate()
        .fold(Column::new().spacing(1), |col, (i, c)| {
            let (name_color, detail) = match &c.tagged {
                Tagged::User(_) => (pal::text(), c.detail.clone()),
                Tagged::Role(_, color) => (role_color(*color), t("Role", "Ruolo").to_string()),
                Tagged::Everyone("here") => (
                    pal::text(),
                    t("Notify everyone online here", "Avvisa chi è online qui").to_string(),
                ),
                Tagged::Everyone(_) => (
                    pal::text(),
                    t(
                        "Notify everyone who can see this channel",
                        "Avvisa tutti in questo canale",
                    )
                    .to_string(),
                ),
            };
            let line = row![
                text(c.written())
                    .font(SEMIBOLD)
                    .size(14)
                    .color(name_color)
                    .shaping(Shaping::Advanced),
                text(detail)
                    .size(12)
                    .color(pal::muted())
                    .shaping(Shaping::Advanced),
            ]
            .spacing(8)
            .align_y(Vertical::Center);
            col.push(
                button(line)
                    .width(Length::Fill)
                    .padding([5, 8])
                    .on_press(Message::MentionChoose(i))
                    .style(style::list_item(i == p.selected)),
            )
        });
    container(column![header, rows].spacing(4))
        .padding(6)
        .width(Length::Fill)
        .style(style::card)
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn user(id: &str, name: &str) -> Candidate {
        Candidate {
            tagged: Tagged::User(id.into()),
            name: name.into(),
            detail: String::new(),
        }
    }

    #[test]
    fn finds_the_query_being_typed() {
        assert_eq!(query("@"), Some((0, "")));
        assert_eq!(query("hi @ma"), Some((3, "ma")));
        assert_eq!(query("mail@example"), None);
        assert_eq!(query("hi @marco and"), None);
        assert_eq!(query("no tag"), None);
        assert_eq!(query(&format!("@{}", "x".repeat(40))), None);
    }

    #[test]
    fn chosen_names_become_tags() {
        let mut chosen = Chosen::default();
        chosen.add(&user("1", "Marco"));
        chosen.add(&user("2", "Marco (ops)"));
        chosen.add(&Candidate {
            tagged: Tagged::Role("9".into(), 0),
            name: "Mods".into(),
            detail: String::new(),
        });
        assert_eq!(
            chosen.apply("@Marco (ops) and @Marco, ask @Mods! @Marcos @nobody"),
            "<@2> and <@1>, ask <@&9>! @Marcos @nobody"
        );
        assert_eq!(chosen.apply("email@Marco"), "email@Marco");
        chosen.clear();
        assert_eq!(chosen.apply("@Marco"), "@Marco");
    }

    #[test]
    fn inserting_replaces_the_query() {
        assert_eq!(insert("hi @ma", 3, &user("1", "Marco")), "hi @Marco ");
        assert_eq!(insert("@", 0, &user("1", "A B")), "@A B ");
    }

    #[test]
    fn bounded() {
        let mut chosen = Chosen::default();
        for i in 0..MAX_CHOSEN + 10 {
            chosen.add(&user(&i.to_string(), &format!("n{i}")));
        }
        assert_eq!(chosen.0.len(), MAX_CHOSEN);
    }
}
