//! Text with spans (mentions, links, spoilers) whose letters can be
//! selected with the mouse and copied, as on Discord: drag to select, a
//! double click selects a word and a triple click the line, Ctrl+C (Cmd+C
//! on macOS) copies. Clicking elsewhere clears the selection.
//!
//! It is iced's `rich_text` (`iced_widget` 0.14, `text/rich.rs`, MIT) with the
//! selection added. The selection needs the text layout (cosmic-text's
//! buffer), which only the concrete renderer exposes: so the widget is for
//! `iced::Renderer` and the default theme, the ones Rico uses.

use iced::advanced::graphics::text::cosmic_text;
use iced::advanced::layout::{self, Layout};
use iced::advanced::mouse::click::{self, Click};
use iced::advanced::renderer::{self, Renderer as _};
use iced::advanced::text::{Paragraph as _, Span};
use iced::advanced::widget::text::{self as core_text, LineHeight, Shaping, Wrapping};
use iced::advanced::widget::tree::{self, Tree};
use iced::advanced::{clipboard, mouse, Clipboard, Shell, Widget};
use iced::keyboard;
use iced::{
    alignment, Color, Element, Event, Font, Length, Pixels, Point, Rectangle, Renderer, Size, Theme, Vector,
};

use super::style::pal;

type Paragraph = <Renderer as iced::advanced::text::Renderer>::Paragraph;
type Cursor = cosmic_text::Cursor;

const HINT_SIZE: Pixels = Pixels(12.0);

/// Selectable text made of spans; a span's link is the message it sends
/// when clicked.
pub struct Selectable<'a, Message: Clone + 'static> {
    spans: Vec<Span<'a, Message, Font>>,
    size: Option<Pixels>,
    line_height: LineHeight,
    hovered_link: Option<usize>,
    /// Shown under the mouse on the span with the same position.
    hints: Vec<Option<String>>,
}

pub fn selectable<Message: Clone + 'static>(spans: Vec<Span<'_, Message, Font>>) -> Selectable<'_, Message> {
    Selectable {
        spans,
        size: None,
        line_height: LineHeight::default(),
        hovered_link: None,
        hints: Vec::new(),
    }
}

impl<Message: Clone + 'static> Selectable<'_, Message> {
    pub fn size(mut self, size: impl Into<Pixels>) -> Self {
        self.size = Some(size.into());
        self
    }

    /// What to show under the mouse on each span (where a link goes).
    pub fn hints(mut self, hints: Vec<Option<String>>) -> Self {
        self.hints = hints;
        self
    }

    /// The hint of the span under the mouse, in a box below it, over
    /// whatever follows.
    fn draw_hint(
        &self,
        state: &State<Message>,
        renderer: &mut Renderer,
        layout: Layout<'_>,
        viewport: &Rectangle,
    ) {
        let Some(index) = self.hovered_link else { return };
        let Some(hint) = self.hints.get(index).and_then(Option::as_deref) else {
            return;
        };
        let Some(link) = state.paragraph.span_bounds(index).last().copied() else {
            return;
        };
        let pad = Vector::new(8.0, 4.0);
        let room = Size::new((viewport.width - 4.0 * pad.x).clamp(40.0, 480.0), f32::INFINITY);
        let font = iced::advanced::text::Renderer::default_font(renderer);
        let shown = Paragraph::with_text(text(hint, room, HINT_SIZE, LineHeight::default(), font));
        let size = shown.min_bounds() + Size::new(2.0 * pad.x, 2.0 * pad.y);
        let at = layout.position() + Vector::new(link.x, link.y + link.height + 4.0);
        // Within what is visible: above the link if there is no room below.
        let x = at.x.min(viewport.x + viewport.width - size.width).max(viewport.x);
        let y = if at.y + size.height > viewport.y + viewport.height {
            at.y - link.height - size.height - 8.0
        } else {
            at.y
        };
        let bounds = Rectangle::new(Point::new(x, y), size);
        renderer.with_layer(*viewport, |renderer| {
            renderer.fill_quad(
                renderer::Quad {
                    bounds,
                    border: iced::border::rounded(6).width(1).color(pal::border()),
                    ..Default::default()
                },
                pal::title(),
            );
            // Drawn later than here: it must own its text.
            iced::advanced::text::Renderer::fill_text(
                renderer,
                text(
                    hint.to_string(),
                    shown.min_bounds() + Size::new(1.0, 1.0),
                    HINT_SIZE,
                    LineHeight::default(),
                    font,
                ),
                bounds.position() + pad,
                pal::text(),
                *viewport,
            );
        });
    }
}

#[derive(Default)]
struct State<Message> {
    spans: Vec<Span<'static, Message, Font>>,
    span_pressed: Option<usize>,
    paragraph: Paragraph,
    /// Where the selection started and where it ends now (cosmic-text
    /// positions: line, byte in the line).
    anchor: Option<Cursor>,
    focus: Option<Cursor>,
    dragging: bool,
    last_click: Option<Click>,
}

impl<Message> State<Message> {
    /// The selection, start first; `None` if empty.
    fn range(&self) -> Option<(Cursor, Cursor)> {
        let (a, b) = (self.anchor?, self.focus?);
        let (a, b) = if (a.line, a.index) <= (b.line, b.index) {
            (a, b)
        } else {
            (b, a)
        };
        ((a.line, a.index) != (b.line, b.index)).then_some((a, b))
    }

    fn clear(&mut self) -> bool {
        let had = self.range().is_some();
        self.anchor = None;
        self.focus = None;
        self.dragging = false;
        had
    }

    fn buffer(&self) -> &cosmic_text::Buffer {
        self.paragraph.buffer()
    }

    /// The text position under `point` (relative to the widget), the
    /// nearest one if it is outside the text.
    fn hit(&self, point: Point, bounds: Size) -> Cursor {
        let buffer = self.buffer();
        let last = buffer.lines.len().saturating_sub(1);
        if point.y < 0.0 {
            return Cursor::new(0, 0);
        }
        if point.y >= bounds.height {
            let end = buffer.lines.get(last).map_or(0, |l| l.text().len());
            return Cursor::new(last, end);
        }
        let x = point.x.clamp(0.0, bounds.width);
        buffer.hit(x, point.y).unwrap_or(Cursor::new(0, 0))
    }

    /// The text between two positions, lines joined with '\n'.
    fn text(&self, start: Cursor, end: Cursor) -> String {
        let lines = &self.buffer().lines;
        let mut out = String::new();
        for (i, line) in lines.iter().enumerate().take(end.line + 1).skip(start.line) {
            let t = line.text();
            let from = if i == start.line { floor(t, start.index) } else { 0 };
            let to = if i == end.line {
                floor(t, end.index)
            } else {
                t.len()
            };
            if i > start.line {
                out.push('\n');
            }
            out.push_str(t.get(from..to.max(from)).unwrap_or_default());
        }
        out
    }

    /// The word around a position (letters, digits and `_`), or the single
    /// character there.
    fn word(&self, at: Cursor) -> (Cursor, Cursor) {
        let Some(line) = self.buffer().lines.get(at.line) else {
            return (at, at);
        };
        let t = line.text();
        let i = floor(t, at.index);
        let is_word = |c: char| c.is_alphanumeric() || c == '_';
        let start = t[..i]
            .char_indices()
            .rev()
            .take_while(|(_, c)| is_word(*c))
            .last()
            .map_or(i, |(j, _)| j);
        let mut end = i + t[i..]
            .chars()
            .take_while(|c| is_word(*c))
            .map(char::len_utf8)
            .sum::<usize>();
        if start == end {
            end = i + t[i..].chars().next().map_or(0, char::len_utf8);
        }
        (Cursor::new(at.line, start), Cursor::new(at.line, end))
    }
}

impl<Message: Clone + 'static> Widget<Message, Theme, Renderer> for Selectable<'_, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State<Message>>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State::<Message> {
            spans: Vec::new(),
            span_pressed: None,
            paragraph: Paragraph::default(),
            anchor: None,
            focus: None,
            dragging: false,
            last_click: None,
        })
    }

    fn size(&self) -> Size<Length> {
        Size::new(Length::Shrink, Length::Shrink)
    }

    fn layout(&mut self, tree: &mut Tree, renderer: &Renderer, limits: &layout::Limits) -> layout::Node {
        let state = tree.state.downcast_mut::<State<Message>>();
        let spans = &self.spans;
        let (size, line_height) = (self.size, self.line_height);
        layout::sized(limits, Length::Shrink, Length::Shrink, |limits| {
            let bounds = limits.max();
            let size = size.unwrap_or_else(|| iced::advanced::text::Renderer::default_size(renderer));
            let font = iced::advanced::text::Renderer::default_font(renderer);
            let text_spans = || text(spans.as_slice(), bounds, size, line_height, font);
            if state.spans == *spans {
                match state.paragraph.compare(text((), bounds, size, line_height, font)) {
                    iced::advanced::text::Difference::None => {}
                    iced::advanced::text::Difference::Bounds => state.paragraph.resize(bounds),
                    iced::advanced::text::Difference::Shape => {
                        state.paragraph = Paragraph::with_spans(text_spans());
                    }
                }
            } else {
                state.paragraph = Paragraph::with_spans(text_spans());
                state.spans = spans.iter().cloned().map(Span::to_static).collect();
                // The text changed (edited message, revealed spoiler).
                state.clear();
            }
            state.paragraph.min_bounds()
        })
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        _theme: &Theme,
        defaults: &renderer::Style,
        layout: Layout<'_>,
        _cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        if !layout.bounds().intersects(viewport) {
            return;
        }
        let state = tree.state.downcast_ref::<State<Message>>();
        let translation = layout.position() - Point::ORIGIN;

        // The selection, under the text.
        if let Some((start, end)) = state.range() {
            for run in state.buffer().layout_runs() {
                if let Some((x, w)) = run.highlight(start, end) {
                    renderer.fill_quad(
                        renderer::Quad {
                            bounds: Rectangle::new(
                                Point::new(x, run.line_top) + translation,
                                Size::new(w.max(1.0), run.line_height),
                            ),
                            ..Default::default()
                        },
                        selection_color(),
                    );
                }
            }
        }

        // Spans' backgrounds and underlines, as in iced's rich text.
        let size = self
            .size
            .unwrap_or_else(|| iced::advanced::text::Renderer::default_size(renderer));
        for (index, span) in self.spans.iter().enumerate() {
            let hovered = Some(index) == self.hovered_link;
            if span.highlight.is_none() && !span.underline && !span.strikethrough && !hovered {
                continue;
            }
            let regions = state.paragraph.span_bounds(index);
            if let Some(highlight) = span.highlight {
                for bounds in &regions {
                    let bounds = Rectangle::new(
                        bounds.position() - Vector::new(span.padding.left, span.padding.top),
                        bounds.size() + Size::new(span.padding.x(), span.padding.y()),
                    );
                    renderer.fill_quad(
                        renderer::Quad {
                            bounds: bounds + translation,
                            border: highlight.border,
                            ..Default::default()
                        },
                        highlight.background,
                    );
                }
            }
            if span.underline || span.strikethrough || hovered {
                let size = span.size.unwrap_or(size);
                let line_height = span.line_height.unwrap_or(self.line_height).to_absolute(size);
                let color = span.color.unwrap_or(defaults.text_color);
                let baseline = translation + Vector::new(0.0, size.0 + (line_height.0 - size.0) / 2.0);
                for bounds in &regions {
                    let mut line = |dy: f32| {
                        renderer.fill_quad(
                            renderer::Quad {
                                bounds: Rectangle::new(
                                    bounds.position() + baseline - Vector::new(0.0, dy),
                                    Size::new(bounds.width, 1.0),
                                ),
                                ..Default::default()
                            },
                            color,
                        );
                    };
                    if span.underline || hovered {
                        line(size.0 * 0.08);
                    }
                    if span.strikethrough {
                        line(size.0 / 2.0);
                    }
                }
            }
        }

        core_text::draw(
            renderer,
            defaults,
            layout.bounds(),
            &state.paragraph,
            core_text::Style::default(),
            viewport,
        );
        self.draw_hint(state, renderer, layout, viewport);
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _renderer: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        _viewport: &Rectangle,
    ) {
        let bounds = layout.bounds();
        let state = tree.state.downcast_mut::<State<Message>>();

        let was_hovered = self.hovered_link;
        self.hovered_link = cursor.position_in(bounds).and_then(|p| {
            let span = state.paragraph.hit_span(p)?;
            self.spans.get(span)?.link.is_some().then_some(span)
        });
        if was_hovered != self.hovered_link {
            shell.request_redraw();
        }

        match event {
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                let Some(p) = cursor.position_in(bounds) else {
                    // A click elsewhere clears the selection.
                    if state.clear() {
                        shell.request_redraw();
                    }
                    return;
                };
                if self.hovered_link.is_some() {
                    state.span_pressed = self.hovered_link;
                    state.clear();
                    shell.capture_event();
                    return;
                }
                let at = state.hit(p, bounds.size());
                let click = Click::new(p, mouse::Button::Left, state.last_click);
                match click.kind() {
                    click::Kind::Single => {
                        state.anchor = Some(at);
                        state.focus = Some(at);
                        state.dragging = true;
                    }
                    click::Kind::Double => {
                        let (a, b) = state.word(at);
                        state.anchor = Some(a);
                        state.focus = Some(b);
                    }
                    click::Kind::Triple => {
                        let len = state.buffer().lines.get(at.line).map_or(0, |l| l.text().len());
                        state.anchor = Some(Cursor::new(at.line, 0));
                        state.focus = Some(Cursor::new(at.line, len));
                    }
                }
                state.last_click = Some(click);
                shell.request_redraw();
                shell.capture_event();
            }
            Event::Mouse(mouse::Event::CursorMoved { .. }) if state.dragging => {
                if let Some(p) = cursor.position() {
                    let at = state.hit(p - (bounds.position() - Point::ORIGIN), bounds.size());
                    if state.focus.map(|f| (f.line, f.index)) != Some((at.line, at.index)) {
                        state.focus = Some(at);
                        shell.request_redraw();
                    }
                }
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
                state.dragging = false;
                if let Some(span) = state.span_pressed.take() {
                    if Some(span) == self.hovered_link {
                        if let Some(link) = self.spans.get(span).and_then(|s| s.link.clone()) {
                            shell.publish(link);
                        }
                    }
                }
            }
            Event::Keyboard(keyboard::Event::KeyPressed { key, modifiers, .. })
                if modifiers.command() && matches!(key.as_ref(), keyboard::Key::Character("c")) =>
            {
                if let Some((start, end)) = state.range() {
                    clipboard.write(clipboard::Kind::Standard, state.text(start, end));
                    shell.capture_event();
                }
            }
            _ => {}
        }
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _viewport: &Rectangle,
        _renderer: &Renderer,
    ) -> mouse::Interaction {
        let state = tree.state.downcast_ref::<State<Message>>();
        if self.hovered_link.is_some() {
            mouse::Interaction::Pointer
        } else if state.dragging || cursor.is_over(layout.bounds()) {
            mouse::Interaction::Text
        } else {
            mouse::Interaction::None
        }
    }
}

/// The text to lay out, with Rico's settings.
fn text<C>(
    content: C,
    bounds: Size,
    size: Pixels,
    line_height: LineHeight,
    font: Font,
) -> iced::advanced::Text<C> {
    iced::advanced::Text {
        content,
        bounds,
        size,
        line_height,
        font,
        align_x: core_text::Alignment::Default,
        align_y: alignment::Vertical::Top,
        shaping: Shaping::Advanced,
        wrapping: Wrapping::WordOrGlyph,
    }
}

/// The nearest character boundary at or before `i` in `t`.
fn floor(t: &str, i: usize) -> usize {
    let mut i = i.min(t.len());
    while !t.is_char_boundary(i) {
        i -= 1;
    }
    i
}

/// The accent colour, see-through, as selected text on Discord.
fn selection_color() -> Color {
    Color {
        a: 0.35,
        ..pal::accent()
    }
}

impl<'a, Message: Clone + 'static> From<Selectable<'a, Message>> for Element<'a, Message> {
    fn from(s: Selectable<'a, Message>) -> Self {
        Element::new(s)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state(text: &str) -> State<()> {
        let paragraph = Paragraph::with_text(iced::advanced::Text {
            content: text,
            bounds: Size::new(400.0, f32::INFINITY),
            size: Pixels(14.0),
            line_height: LineHeight::default(),
            font: Font::default(),
            align_x: core_text::Alignment::Default,
            align_y: alignment::Vertical::Top,
            shaping: Shaping::Advanced,
            wrapping: Wrapping::WordOrGlyph,
        });
        State {
            spans: Vec::new(),
            span_pressed: None,
            paragraph,
            anchor: None,
            focus: None,
            dragging: false,
            last_click: None,
        }
    }

    #[test]
    fn selected_text_spans_lines() {
        let s = state("hello world\nsecond line\nthird");
        assert_eq!(s.text(Cursor::new(0, 6), Cursor::new(0, 11)), "world");
        assert_eq!(s.text(Cursor::new(0, 6), Cursor::new(1, 6)), "world\nsecond");
        assert_eq!(
            s.text(Cursor::new(1, 0), Cursor::new(2, 99)),
            "second line\nthird"
        );
        // Out of range or inside a letter: never a panic.
        assert_eq!(s.text(Cursor::new(5, 0), Cursor::new(9, 0)), "");
        let s = state("città è");
        assert_eq!(s.text(Cursor::new(0, 0), Cursor::new(0, 5)), "citt");
    }

    #[test]
    fn words_and_ranges() {
        let mut s = state("hi @Marco_ops, ok");
        let (a, b) = s.word(Cursor::new(0, 6));
        assert_eq!(s.text(a, b), "Marco_ops");
        let (a, b) = s.word(Cursor::new(0, 3));
        assert_eq!(s.text(a, b), "@");
        // A selection backwards is the same; an empty one is none.
        s.anchor = Some(Cursor::new(0, 9));
        s.focus = Some(Cursor::new(0, 4));
        let (a, b) = s.range().unwrap();
        assert_eq!(s.text(a, b), "Marco");
        s.focus = s.anchor;
        assert!(s.range().is_none());
        assert!(!s.clear());
    }
}
