//! A part of the window that opens and closes by growing: the servers of a
//! folder (in height) and the member list (in width, pushing the chat).
//!
//! The content is always laid out at its full size and cut: only the room it
//! takes changes, so what is around it is laid out again at each step, and
//! only while it moves. Closed, it is not drawn and gets no events.

use iced::advanced::layout::{self, Layout};
use iced::advanced::widget::{tree, Operation, Tree};
use iced::advanced::{mouse, overlay, renderer, Clipboard, Renderer as _, Shell, Widget};
use iced::{window, Element, Event, Length, Rectangle, Renderer, Size, Theme, Vector};

use super::flight;
use super::motion::{self, Tween};
use super::Message;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Grows {
    /// Down: a folder.
    Down,
    /// To the left, on the right of the chat.
    Sideways,
}

struct Reveal<'a> {
    content: Element<'a, Message>,
    open: bool,
    grows: Grows,
    /// What it shows: another one opens or closes at once.
    key: u64,
}

struct State {
    key: u64,
    part: Tween<f32>,
    /// How much of it is there (0 to 1), as of the last frame.
    shown: f32,
}

/// `content`, all of it when `open` and none when not.
pub fn reveal<'a>(
    content: impl Into<Element<'a, Message>>,
    open: bool,
    grows: Grows,
    key: u64,
) -> Element<'a, Message> {
    Element::new(Reveal {
        content: content.into(),
        open,
        grows,
        key,
    })
}

impl Reveal<'_> {
    fn initial(&self) -> State {
        let shown = f32::from(u8::from(self.open));
        State {
            key: self.key,
            part: Tween::still(shown),
            shown,
        }
    }
}

/// The mouse, if it is over the part that shows.
fn inside(cursor: mouse::Cursor, bounds: Rectangle) -> mouse::Cursor {
    if cursor.is_over(bounds) {
        cursor
    } else {
        mouse::Cursor::Unavailable
    }
}

impl Widget<Message, Theme, Renderer> for Reveal<'_> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(self.initial())
    }

    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }

    fn diff(&self, tree: &mut Tree) {
        let state = tree.state.downcast_mut::<State>();
        if state.key != self.key {
            *state = self.initial();
        }
        tree.diff_children(std::slice::from_ref(&self.content));
    }

    fn size(&self) -> Size<Length> {
        let size = self.content.as_widget().size();
        match self.grows {
            Grows::Down => Size::new(size.width, Length::Shrink),
            Grows::Sideways => Size::new(Length::Shrink, size.height),
        }
    }

    fn layout(&mut self, tree: &mut Tree, renderer: &Renderer, limits: &layout::Limits) -> layout::Node {
        let shown = tree.state.downcast_ref::<State>().shown;
        let content = self
            .content
            .as_widget_mut()
            .layout(&mut tree.children[0], renderer, limits);
        let mut size = content.size();
        // Whole pixels: the chat beside it stays sharp.
        match self.grows {
            Grows::Down => size.height = (size.height * shown).round(),
            Grows::Sideways => size.width = (size.width * shown).round(),
        }
        layout::Node::with_children(size, vec![content])
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        if tree.state.downcast_ref::<State>().shown > 0.0 {
            if let Some(content) = layout.children().next() {
                self.content
                    .as_widget_mut()
                    .operate(&mut tree.children[0], content, renderer, operation);
            }
        }
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        let state = tree.state.downcast_mut::<State>();
        if let Event::Window(window::Event::RedrawRequested(now)) = event {
            let to = f32::from(u8::from(self.open));
            state
                .part
                .aim(to, *now, motion::length(flight::LENGTH), motion::number);
            let shown = state.part.value(*now, motion::number);
            if shown != state.shown {
                state.shown = shown;
                shell.invalidate_layout();
            }
            if !state.part.arrived_at(to) {
                motion::next_frame(shell, *now);
            }
        }
        let bounds = layout.bounds();
        let (true, Some(content), Some(seen)) = (
            state.shown > 0.0,
            layout.children().next(),
            bounds.intersection(viewport),
        ) else {
            return;
        };
        self.content.as_widget_mut().update(
            &mut tree.children[0],
            event,
            content,
            inside(cursor, bounds),
            renderer,
            clipboard,
            shell,
            &seen,
        );
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        let over = inside(cursor, layout.bounds());
        match (over, layout.children().next()) {
            (mouse::Cursor::Unavailable, _) | (_, None) => mouse::Interaction::default(),
            (_, Some(content)) => self.content.as_widget().mouse_interaction(
                &tree.children[0],
                content,
                over,
                viewport,
                renderer,
            ),
        }
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let shown = tree.state.downcast_ref::<State>().shown;
        let bounds = layout.bounds();
        let (true, Some(content), Some(seen)) = (
            shown > 0.0,
            layout.children().next(),
            bounds.intersection(viewport),
        ) else {
            return;
        };
        let draw = |renderer: &mut Renderer| {
            self.content.as_widget().draw(
                &tree.children[0],
                renderer,
                theme,
                style,
                content,
                inside(cursor, bounds),
                &seen,
            );
        };
        if shown >= 1.0 {
            draw(renderer);
        } else {
            renderer.with_layer(seen, draw);
        }
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, Theme, Renderer>> {
        // The names of the servers and the like, once it is still.
        if tree.state.downcast_ref::<State>().shown < 1.0 {
            return None;
        }
        self.content.as_widget_mut().overlay(
            &mut tree.children[0],
            layout.children().next()?,
            renderer,
            viewport,
            translation,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::super::motion::tests::Stage;
    use super::*;
    use iced::widget::Space;

    #[test]
    fn it_grows_shrinks_and_then_rests() {
        for (grows, full) in [(Grows::Down, 40.0), (Grows::Sideways, 30.0)] {
            let view = |open, key| reveal(Space::new().width(30).height(40), open, grows, key);
            let room = |stage: &Stage| match grows {
                Grows::Down => stage.size.height,
                Grows::Sideways => stage.size.width,
            };
            let mut stage = Stage::new(&view(false, 1));
            assert!(!stage.frame(view(false, 1), 0, false));
            assert_eq!(room(&stage), 0.0);
            assert!(stage.frame(view(true, 1), 10, false));
            assert!(stage.frame(view(true, 1), 80, false));
            assert!((1.0..full).contains(&room(&stage)), "{}", room(&stage));
            assert!(!stage.frame(view(true, 1), 230, false), "open: no more frames");
            assert_eq!(room(&stage), full);
            assert!(stage.frame(view(false, 1), 300, false));
            assert!(!stage.frame(view(false, 1), 520, false));
            assert_eq!(room(&stage), 0.0);
            // Another one in its place (from a server to a conversation).
            assert!(!stage.frame(view(true, 2), 530, false));
            assert_eq!(room(&stage), full);
        }
    }
}
