//! The panels under the channel's header that list messages: pinned ones
//! (`pins.rs`) and search results (`search.rs`). Their rows and frame.

use std::collections::HashMap;

use iced::widget::column;

use super::*;
use crate::store::Store;

/// Text shown of each message.
const MAX_CHARS: usize = 400;
const MAX_LINES: usize = 8;
const WIDTH: f32 = 400.0;
/// Distance from the top of the window: under the channel's header.
const TOP: f32 = 88.0;

/// A message as the panels show it, prepared once when it arrives.
#[derive(Debug, Clone)]
pub struct Row {
    pub message_id: String,
    pub channel_id: String,
    pub author_id: String,
    author: String,
    when: String,
    text: String,
    /// The channel, where the panel shows messages of several.
    pub place: Option<String>,
}

impl Row {
    pub fn new(m: &DMessage, store: &Store, time: &str) -> Self {
        let channel_id = m.channel_id.as_str();
        let guild = store.channel_guild.get(channel_id).map(String::as_str);
        let ctx = store.text_ctx(Some(channel_id));
        // Rendered whole, then cut: a cut spoiler would no longer be hidden.
        let mut parts = vec![crate::text::render_content(&m.content, &ctx)];
        if m.content.trim().is_empty() {
            parts = m
                .embeds
                .iter()
                .filter_map(|e| e.title.as_deref().or(e.description.as_deref()))
                .take(1)
                .map(|s| crate::text::render_content(s, &ctx))
                .collect();
        }
        match m.attachments.as_slice() {
            [] => {}
            [one] => parts.push(tf!("File: {}", "File: {}", one.filename)),
            many => parts.push(tf!("{} files", "{} file", many.len())),
        }
        Self {
            message_id: m.id.clone(),
            channel_id: m.channel_id.clone(),
            place: None,
            author_id: m.author.id.clone(),
            author: store.name_in(guild, &m.author),
            when: crate::text::parse_ts(&m.timestamp)
                .map(|d| format!("{} {}", crate::text::day_label(d.date_naive()), d.format(time)))
                .unwrap_or_default(),
            text: shorten(&parts.join("\n")),
        }
    }
}

impl Row {
    /// The message was edited.
    pub fn edited(&mut self, content: &str, store: &Store) {
        let ctx = store.text_ctx(Some(&self.channel_id));
        self.text = shorten(&crate::text::render_content(content, &ctx));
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
    button(
        row![
            avatar_with(&r.author, &r.author_id, 28.0, image),
            column![
                head,
                text(&r.text)
                    .size(13)
                    .color(pal::text())
                    .shaping(Shaping::Advanced)
                    .wrapping(text::Wrapping::WordOrGlyph),
            ]
            .spacing(2)
            .width(Length::Fill),
        ]
        .spacing(10),
    )
    .on_press(on_press)
    .width(Length::Fill)
    .padding([8, 10])
    .style(ghost)
    .into()
}

/// The frame of the panel: title, close button, what stays at the top
/// (`fixed`) and the list. A click outside closes it.
pub fn panel<'a>(
    title: &'a str,
    close: Message,
    fixed: Option<Element<'a, Message>>,
    list: Column<'a, Message>,
) -> Element<'a, Message> {
    let mut body = column![row![
        text(title).size(15).font(BOLD),
        space::horizontal(),
        button(text(t("Close (Esc)", "Chiudi (Esc)")).size(12))
            .on_press(close.clone())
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
    opaque(
        mouse_area(
            container(opaque(panel))
                .width(Length::Fill)
                .height(Length::Fill)
                .align_x(Horizontal::Right)
                .padding(Padding {
                    top: TOP,
                    right: 16.0,
                    bottom: 16.0,
                    left: 16.0,
                }),
        )
        .on_press(close),
    )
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
