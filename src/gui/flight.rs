//! The picture that grows from its place in the chat to the full-screen
//! view, and goes back there when the view closes.
//!
//! Where the picture is in the window is known only to the widgets: [`find`]
//! asks them, through the scrolling lists. If it is not on screen (the chat
//! has moved, the message is gone) the view opens or closes at once.

use std::time::{Duration, Instant};

use iced::advanced::image::{Image, Renderer as _};
use iced::advanced::layout::{self, Layout};
use iced::advanced::widget::operation::{black_box, Operation, Outcome, Scrollable};
use iced::advanced::widget::{operate, tree, Id, Tree};
use iced::advanced::{overlay, renderer, Clipboard, Renderer as _, Shell, Widget};
use iced::widget::image::Handle;
use iced::{mouse, window, Color, Element, Event, Length, Rectangle, Renderer, Size, Task, Theme, Vector};

use super::motion::{self, Tween};
use super::style::pal;
use super::Message;
use crate::discord::models::Attachment;

/// It goes further than a panel: a bit longer.
pub(super) const LENGTH: Duration = Duration::from_millis(210);
/// Room around the full-screen view.
pub const MARGIN: f32 = 32.0;
/// The part of the view where the picture is.
pub const PICTURE: &str = "viewer-picture";

/// The name of the picture of `a` in the chat.
pub fn place(a: &Attachment) -> Id {
    Id::from(format!("picture:{}:{}", a.id, a.url))
}

/// Where the widget `id` is in the window; `None` if it cannot be seen.
pub fn find(id: Id) -> Task<Option<Rectangle>> {
    operate(Find::new(id))
}

struct Find {
    id: Id,
    /// What can be seen here, and how much the content is scrolled.
    here: (Rectangle, Vector),
    /// The same, for the children of the list just met.
    inside: Option<(Rectangle, Vector)>,
    found: Option<Rectangle>,
}

impl Find {
    fn new(id: Id) -> Self {
        Self {
            id,
            here: (Rectangle::with_size(Size::INFINITE), Vector::ZERO),
            inside: None,
            found: None,
        }
    }
}

impl Operation<Option<Rectangle>> for Find {
    fn traverse(&mut self, children: &mut dyn FnMut(&mut dyn Operation<Option<Rectangle>>)) {
        if self.found.is_some() {
            return;
        }
        let here = self.here;
        self.here = self.inside.take().unwrap_or(here);
        children(self);
        self.here = here;
    }

    fn container(&mut self, id: Option<&Id>, bounds: Rectangle) {
        let (seen, scrolled) = self.here;
        let bounds = bounds - scrolled;
        if self.found.is_none() && id == Some(&self.id) && seen.intersects(&bounds) {
            self.found = Some(bounds);
        }
    }

    fn scrollable(
        &mut self,
        _: Option<&Id>,
        bounds: Rectangle,
        _: Rectangle,
        translation: Vector,
        _: &mut dyn Scrollable,
    ) {
        let (seen, scrolled) = self.here;
        let seen = seen.intersection(&(bounds - scrolled)).unwrap_or_default();
        self.inside = Some((seen, scrolled + translation));
    }

    fn finish(&self) -> Outcome<Option<Rectangle>> {
        Outcome::Some(self.found)
    }
}

/// Where the view is on its way.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Step {
    /// Open, without any movement.
    Open,
    /// The chat was asked where the picture is: not drawn yet.
    Asking,
    /// From its place in the chat to the view.
    From(Rectangle),
    /// Back to its place in the chat.
    Back(Rectangle),
}

/// The full-screen view `content`, with the `picture` on its way.
pub fn flight<'a>(
    content: impl Into<Element<'a, Message>>,
    picture: Option<Handle>,
    size: Size,
    step: Step,
) -> Element<'a, Message> {
    Element::new(Flight {
        content: content.into(),
        picture,
        size,
        step,
    })
}

struct Flight<'a> {
    content: Element<'a, Message>,
    picture: Option<Handle>,
    size: Size,
    step: Step,
}

struct State {
    /// How far from the chat, 0 to 1.
    out: Tween<f32>,
    now: Option<Instant>,
    /// Where the picture is in the view.
    there: Option<Rectangle>,
}

impl Flight<'_> {
    /// The view can be used: nothing is moving.
    fn arrived(&self, state: &State) -> bool {
        match self.step {
            Step::Open => true,
            Step::Asking | Step::Back(_) => false,
            Step::From(_) => state.now.is_some() && state.out.arrived_at(1.0),
        }
    }
}

/// The largest rectangle with the proportions of `size` in the middle of `area`.
pub(super) fn contained(size: Size, area: Rectangle) -> Rectangle {
    let scale = (area.width / size.width.max(1.0)).min(area.height / size.height.max(1.0));
    let (width, height) = (size.width.max(1.0) * scale, size.height.max(1.0) * scale);
    Rectangle {
        x: area.center_x() - width / 2.0,
        y: area.center_y() - height / 2.0,
        width,
        height,
    }
}

/// On the way from `a` to `b`, in whole pixels: the renderer without a
/// graphics card would leave a trace of the edges behind.
pub(super) fn between(a: Rectangle, b: Rectangle, k: f32) -> Rectangle {
    let part = |a, b| motion::number(a, b, k).round();
    Rectangle {
        x: part(a.x, b.x),
        y: part(a.y, b.y),
        width: part(a.width, b.width),
        height: part(a.height, b.height),
    }
}

impl Widget<Message, Theme, Renderer> for Flight<'_> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State {
            out: Tween::still(0.0),
            now: None,
            there: None,
        })
    }

    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_ref(&self.content));
    }

    fn size(&self) -> Size<Length> {
        self.content.as_widget().size()
    }

    fn layout(&mut self, tree: &mut Tree, renderer: &Renderer, limits: &layout::Limits) -> layout::Node {
        self.content
            .as_widget_mut()
            .layout(&mut tree.children[0], renderer, limits)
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
        if let Event::Window(window::Event::RedrawRequested(now)) = event {
            let mut find = Find::new(Id::new(PICTURE));
            self.content.as_widget_mut().operate(
                &mut tree.children[0],
                layout,
                renderer,
                &mut black_box(&mut find),
            );
            let state = tree.state.downcast_mut::<State>();
            state.now = Some(*now);
            state.there = find.found;
            let to = match self.step {
                Step::Open | Step::From(_) => 1.0,
                Step::Asking | Step::Back(_) => 0.0,
            };
            let length = if self.step == Step::Open {
                Duration::ZERO
            } else {
                motion::length(LENGTH)
            };
            state.out.aim(to, *now, length, motion::number);
            if !state.out.arrived_at(to) {
                motion::next_frame(shell, *now);
            } else if matches!(self.step, Step::Back(_)) {
                shell.publish(Message::ViewerGone);
            }
        }
        if self.arrived(tree.state.downcast_ref()) {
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
        } else if matches!(event, Event::Mouse(_) | Event::Touch(_)) {
            // Not for the chat below, which is about to be covered.
            shell.capture_event();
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
        if !self.arrived(tree.state.downcast_ref()) {
            return mouse::Interaction::Idle;
        }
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
        if self.arrived(state) {
            return self.content.as_widget().draw(
                &tree.children[0],
                renderer,
                theme,
                style,
                layout,
                cursor,
                viewport,
            );
        }
        let (Step::From(chat) | Step::Back(chat)) = self.step else {
            return;
        };
        let (Some(now), Some(there), Some(picture)) = (state.now, state.there, &self.picture) else {
            return;
        };
        let k = state.out.value(now, motion::number);
        let window = layout.bounds();
        renderer.with_layer(window, |renderer| {
            // The background and the frame of the view appear on the way.
            for (bounds, colour, alpha) in [
                (window, Color::BLACK, 0.82),
                (window.shrink(MARGIN), pal::panel(), 1.0),
            ] {
                renderer.fill_quad(
                    renderer::Quad {
                        bounds,
                        ..renderer::Quad::default()
                    },
                    Color {
                        a: alpha * k,
                        ..colour
                    },
                );
            }
            let bounds = between(chat, contained(self.size, there), k);
            renderer.draw_image(Image::new(picture.clone()), bounds, window);
        });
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
    use super::*;
    use iced::widget::{column, container, scrollable, Space};

    fn whole(w: f32, h: f32) -> Rectangle {
        Rectangle::with_size(Size::new(w, h))
    }

    #[test]
    fn a_picture_keeps_its_proportions() {
        let r = contained(Size::new(200.0, 100.0), whole(400.0, 400.0));
        assert_eq!((r.x, r.y, r.width, r.height), (0.0, 100.0, 400.0, 200.0));
        assert!(contained(Size::ZERO, whole(10.0, 10.0)).width.is_finite());
    }

    /// Where `id` is found in a window of 200 × 100.
    fn found(mut view: Element<'_, Message>, id: &'static str) -> Option<Rectangle> {
        let renderer = crate::gui::tests::software_renderer();
        let mut tree = Tree::new(&view);
        let limits = layout::Limits::new(Size::ZERO, Size::new(200.0, 100.0));
        let node = view.as_widget_mut().layout(&mut tree, &renderer, &limits);
        let mut find = Find::new(Id::new(id));
        view.as_widget_mut().operate(
            &mut tree,
            Layout::new(&node),
            &renderer,
            &mut black_box(&mut find),
        );
        find.found
    }

    #[test]
    fn found_through_a_scrolled_list() {
        let list = || -> Element<'static, Message> {
            let item = |id| container(Space::new().width(50).height(80)).id(Id::new(id));
            column![
                Space::new().height(20),
                // Anchored to the end, like the chat: the last one is seen.
                scrollable(column![item("first"), item("second"), item("third")])
                    .anchor_bottom()
                    .height(80),
            ]
            .into()
        };
        assert_eq!(
            found(list(), "third").map(|r| (r.y, r.height)),
            Some((20.0, 80.0))
        );
        assert_eq!(found(list(), "first"), None, "scrolled away");
        assert_eq!(found(list(), "nobody"), None);
    }
}
