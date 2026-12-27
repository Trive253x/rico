//! The messages of a channel: a new one rises from below and moves the
//! others up, if the list is at its end. The older ones loaded above, the
//! changed ones and another channel move nothing.

use iced::advanced::layout::{self, Layout};
use iced::advanced::widget::{tree, Operation, Tree};
use iced::advanced::{mouse, overlay, renderer, Clipboard, Renderer as _, Shell, Widget};
use iced::{window, Element, Event, Length, Rectangle, Renderer, Size, Theme, Vector};

use super::flight;
use super::motion::{self, Tween};
use super::style::pal;
use super::Message;

/// Which messages the list holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Shown {
    pub channel: u64,
    pub first: u64,
    pub last: u64,
}

struct Arrivals<'a> {
    content: Element<'a, Message>,
    shown: Shown,
}

struct State {
    shown: Shown,
    /// Of the whole list, as of the last layout.
    height: Option<f32>,
    /// How much the new messages take, and how far they have come (0 to 1).
    added: f32,
    place: Tween<f32>,
    /// The time of the last frame.
    now: Option<std::time::Instant>,
}

impl State {
    fn new(shown: Shown) -> Self {
        Self {
            shown,
            height: None,
            added: 0.0,
            place: Tween::still(1.0),
            now: None,
        }
    }

    /// 0 to 1.
    fn come(&self) -> f32 {
        self.now.map_or(1.0, |now| self.place.value(now, motion::number))
    }

    /// How far below its place the list is drawn.
    fn below(&self) -> f32 {
        self.added * (1.0 - self.come())
    }

    fn rest(&mut self) {
        self.added = 0.0;
        self.place = Tween::still(1.0);
    }

    /// The list is now `height` high, with these messages.
    fn laid_out(&mut self, shown: Shown, height: f32) {
        let grown = height - self.height.unwrap_or(height);
        let arrived = shown.last != self.shown.last && shown.first == self.shown.first;
        if arrived && grown > 0.0 {
            // From where the list is now, if it was still moving.
            self.added = self.below() + grown;
            self.place = Tween::still(0.0);
        }
        self.shown = shown;
        self.height = Some(height);
    }
}

pub fn arrivals<'a>(content: impl Into<Element<'a, Message>>, shown: Shown) -> Element<'a, Message> {
    Element::new(Arrivals {
        content: content.into(),
        shown,
    })
}

impl Widget<Message, Theme, Renderer> for Arrivals<'_> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State::new(self.shown))
    }

    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }

    fn diff(&self, tree: &mut Tree) {
        let state = tree.state.downcast_mut::<State>();
        if state.shown.channel != self.shown.channel {
            *state = State::new(self.shown);
        }
        tree.diff_children(std::slice::from_ref(&self.content));
    }

    fn size(&self) -> Size<Length> {
        self.content.as_widget().size()
    }

    fn size_hint(&self) -> Size<Length> {
        self.content.as_widget().size_hint()
    }

    fn layout(&mut self, tree: &mut Tree, renderer: &Renderer, limits: &layout::Limits) -> layout::Node {
        let node = self
            .content
            .as_widget_mut()
            .layout(&mut tree.children[0], renderer, limits);
        tree.state
            .downcast_mut::<State>()
            .laid_out(self.shown, node.size().height);
        node
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        self.content
            .as_widget_mut()
            .operate(&mut tree.children[0], layout, renderer, operation);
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
        self.content.as_widget_mut().update(
            &mut tree.children[0],
            event,
            layout,
            cursor,
            renderer,
            clipboard,
            shell,
            viewport,
        );
        let Event::Window(window::Event::RedrawRequested(now)) = event else {
            return;
        };
        let state = tree.state.downcast_mut::<State>();
        state.now = Some(*now);
        if state.added == 0.0 {
            return;
        }
        // Not where the new messages are, or too many at once.
        let bounds = layout.bounds();
        let at_the_end = viewport.y + viewport.height >= bounds.y + bounds.height - 1.0;
        if !at_the_end || state.added > viewport.height {
            state.rest();
            return;
        }
        state
            .place
            .aim(1.0, *now, motion::length(flight::LENGTH), motion::number);
        if state.place.arrived_at(1.0) {
            state.rest();
        } else {
            motion::next_frame(shell, *now);
        }
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        self.content
            .as_widget()
            .mouse_interaction(&tree.children[0], layout, cursor, viewport, renderer)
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
        let state = tree.state.downcast_ref::<State>();
        let below = Vector::new(0.0, state.below().round());
        let draw = |renderer: &mut Renderer, seen: &Rectangle| {
            self.content
                .as_widget()
                .draw(&tree.children[0], renderer, theme, style, layout, cursor, seen);
        };
        if state.added == 0.0 {
            return draw(renderer, viewport);
        }
        renderer.with_translation(below, |renderer| draw(renderer, &(*viewport - below)));
        // The new ones come out of the background.
        let bounds = layout.bounds();
        let new = Rectangle {
            y: bounds.y + bounds.height - state.added + below.y,
            height: state.added,
            ..bounds
        };
        if let Some(new) = new.intersection(viewport) {
            motion::veil(renderer, new, pal::bg(), 1.0 - state.come());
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
        self.content
            .as_widget_mut()
            .overlay(&mut tree.children[0], layout, renderer, viewport, translation)
    }
}

#[cfg(test)]
mod tests {
    use super::super::motion::tests::Stage;
    use super::*;
    use iced::widget::Space;

    fn view<'a>(channel: u64, first: u64, last: u64, height: f32) -> Element<'a, Message> {
        let shown = Shown { channel, first, last };
        arrivals(Space::new().width(10).height(height), shown)
    }

    fn below(stage: &Stage) -> f32 {
        stage.tree.state.downcast_ref::<State>().below()
    }

    #[test]
    fn only_a_new_message_moves_the_list() {
        let mut stage = Stage::new(&view(1, 1, 5, 50.0));
        assert!(
            !stage.frame(view(1, 1, 5, 50.0), 0, false),
            "a channel opens still"
        );
        assert!(stage.frame(view(1, 1, 6, 70.0), 10, false));
        assert_eq!(below(&stage), 20.0);
        assert!(stage.frame(view(1, 1, 6, 70.0), 100, false));
        let mid = below(&stage);
        assert!((0.1..10.0).contains(&mid), "{mid}");
        // Another one meanwhile: from where the list is.
        assert!(stage.frame(view(1, 1, 7, 80.0), 100, false));
        assert!((below(&stage) - mid - 10.0).abs() < 0.01);
        assert!(!stage.frame(view(1, 1, 7, 80.0), 320, false), "then it rests");
        assert_eq!(below(&stage), 0.0);
        // Older ones above, one edited, one deleted, one confirmed by Discord
        // (another ID, as high as before), another channel.
        assert!(!stage.frame(view(1, 0, 7, 90.0), 400, false));
        assert!(!stage.frame(view(1, 0, 7, 95.0), 410, false));
        assert!(!stage.frame(view(1, 0, 6, 85.0), 420, false));
        assert!(!stage.frame(view(1, 0, 8, 85.0), 430, false));
        assert!(!stage.frame(view(2, 0, 9, 99.0), 440, false));
    }
}
