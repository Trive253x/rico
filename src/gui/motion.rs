//! Short animations of the interface: the colour under the mouse, the
//! highlight of a message, the panels under the header and the other windows,
//! the switches, the marker of the servers, the numbers that jump. The picture
//! that opens in full screen is in `flight.rs`.
//!
//! As for the GIFs (`anim.rs`) the widgets animate by themselves: they do not
//! rebuild the interface, and ask iced for the next frame only while they
//! move. Nothing runs before and after. [`set_reduced`] turns them all off:
//! everything goes to its place at once.

use std::hash::{Hash, Hasher};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use iced::advanced::layout::{self, Layout};
use iced::advanced::widget::{tree, Operation, Tree};
use iced::advanced::{overlay, renderer, Clipboard, Renderer as _, Shell, Widget};
use iced::widget::button as iced_button;
use iced::widget::toggler;
use iced::{
    mouse, touch, window, Background, Border, Color, Element, Event, Length, Padding, Rectangle, Renderer,
    Size, Theme, Transformation, Vector,
};

use super::style::pal;
use super::Message;

/// Next to the function of the same name, as in iced.
pub mod button {
    pub use iced::widget::button::{Status, Style};
}

/// How long an animation lasts.
const LENGTH: Duration = Duration::from_millis(150);
/// Between two frames: about 60 a second, however fast the screen is (each one
/// draws the whole window).
const FRAME: Duration = Duration::from_millis(16);
/// How long the highlight of a message takes to go away.
const HIGHLIGHT_LEAVES: Duration = Duration::from_millis(450);
/// How long a number or a reaction jumps.
const JUMP: Duration = Duration::from_millis(270);
/// How long the bar of a download takes to reach its new place.
const PROGRESS: Duration = Duration::from_millis(300);
/// How far a panel comes down, and a smaller window comes from.
const SLIDE: f32 = -22.0;
const NEAR: f32 = 10.0;
/// How far an incoming call comes from: above the window.
const ABOVE: f32 = 110.0;
/// The marker of a server under the mouse: size, at least.
const MARKER: (f32, f32) = (3.0, 14.0);

static REDUCED: AtomicBool = AtomicBool::new(false);

/// No animations: the setting, or the system's own.
pub fn set_reduced(on: bool) {
    REDUCED.store(on, Ordering::Relaxed);
}

pub fn reduced() -> bool {
    REDUCED.load(Ordering::Relaxed)
}

pub(super) fn length(wanted: Duration) -> Duration {
    if reduced() {
        Duration::ZERO
    } else {
        wanted
    }
}

pub(super) fn next_frame<M>(shell: &mut Shell<'_, M>, now: Instant) {
    shell.request_redraw_at(window::RedrawRequest::At(now + FRAME));
}

/// Fast at first, then slower, from 0 to 1.
fn eased(elapsed: Duration, length: Duration) -> f32 {
    if elapsed >= length {
        return 1.0;
    }
    1.0 - (1.0 - elapsed.as_secs_f32() / length.as_secs_f32()).powi(3)
}

/// Between two colours. The transparent one has no colour of its own.
fn mix(a: Color, b: Color, k: f32) -> Color {
    let alpha = a.a + (b.a - a.a) * k;
    if alpha <= 0.0 {
        return Color::TRANSPARENT;
    }
    let part = |x: f32, y: f32| (x * a.a * (1.0 - k) + y * b.a * k) / alpha;
    Color {
        r: part(a.r, b.r),
        g: part(a.g, b.g),
        b: part(a.b, b.b),
        a: alpha,
    }
}

/// A value on its way to another one.
#[derive(Debug, Clone, Copy)]
pub(super) struct Tween<T> {
    from: T,
    to: T,
    /// When it left, and how long it takes. `None` once arrived.
    moving: Option<(Instant, Duration)>,
}

impl<T: Copy + PartialEq> Tween<T> {
    pub(super) fn still(at: T) -> Self {
        Self {
            from: at,
            to: at,
            moving: None,
        }
    }

    /// Goes to `to` from where it is now.
    pub(super) fn aim(&mut self, to: T, now: Instant, length: Duration, mix: fn(T, T, f32) -> T) {
        if to != self.to {
            self.from = self.value(now, mix);
            self.to = to;
            self.moving = Some((now, length));
        }
        if self.moving.is_some_and(|(start, length)| now >= start + length) {
            *self = Self::still(self.to);
        }
    }

    pub(super) fn goes_to(&self, to: T) -> bool {
        self.to == to
    }

    pub(super) fn arrived_at(&self, to: T) -> bool {
        self.moving.is_none() && self.to == to
    }

    pub(super) fn value(&self, now: Instant, mix: fn(T, T, f32) -> T) -> T {
        self.moving.map_or(self.to, |(start, length)| {
            mix(
                self.from,
                self.to,
                eased(now.saturating_duration_since(start), length),
            )
        })
    }
}

/// What a [`Moving`] does to its content.
enum Effect {
    /// A background that fades from one colour to the other.
    Fade {
        rest: Color,
        /// Under the mouse.
        hovered: Color,
        radius: iced::border::Radius,
        snap: bool,
        /// How long it takes to go away.
        leaves: Duration,
        /// It starts this much above the content.
        above: f32,
    },
    /// Comes out of the background once `ready`.
    Appear { ready: bool },
    /// Comes to its place when it appears, from `from` above or below it.
    /// Not drawn above `top`.
    Slide { from: f32, top: f32 },
    /// A small bar on the left, longer under the mouse.
    Marker { rest: f32 },
    /// Jumps when the number grows.
    Jump { count: u32 },
    /// A bar full up to `part`, 0 to 1.
    Level { part: f32 },
}

/// A widget with a movement; its content is laid out as if it were not there.
struct Moving<'a> {
    content: Element<'a, Message>,
    effect: Effect,
    /// What it shows: when it changes there is nothing to animate from (the
    /// lists reuse the state of the row that was in the same place).
    key: u64,
}

struct State {
    key: u64,
    colour: Tween<Color>,
    /// How long the present colour takes to go away.
    leaves: Duration,
    /// How far it has come (0 to 1), or how long the bar is.
    place: Tween<f32>,
    count: u32,
    jumped: Option<Instant>,
    /// The time of the last frame.
    now: Option<Instant>,
}

impl Moving<'_> {
    fn initial(&self) -> State {
        let mut state = State {
            key: self.key,
            colour: Tween::still(Color::TRANSPARENT),
            leaves: Duration::ZERO,
            place: Tween::still(0.0),
            count: 0,
            jumped: None,
            now: None,
        };
        match self.effect {
            Effect::Fade { rest, leaves, .. } => {
                state.colour = Tween::still(rest);
                state.leaves = leaves;
            }
            Effect::Slide { .. } => {}
            Effect::Appear { ready } => state.place = Tween::still(position(ready)),
            Effect::Marker { rest: at } | Effect::Level { part: at } => state.place = Tween::still(at),
            Effect::Jump { count } => state.count = count,
        }
        state
    }
}

pub(super) fn number(a: f32, b: f32, k: f32) -> f32 {
    a + (b - a) * k
}

impl Widget<Message, Theme, Renderer> for Moving<'_> {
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
        self.content.as_widget().size()
    }

    fn size_hint(&self) -> Size<Length> {
        self.content.as_widget().size_hint()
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
        let moving = match self.effect {
            Effect::Fade {
                rest,
                hovered,
                leaves,
                ..
            } => {
                let over = cursor.is_over(layout.bounds());
                let to = if over { hovered } else { rest };
                // Off screen there is nothing to see.
                if layout.bounds().intersects(viewport) {
                    let wanted = if leaves > LENGTH {
                        // The highlight appears at once.
                        Duration::ZERO
                    } else {
                        LENGTH.max(state.leaves)
                    };
                    state.colour.aim(to, *now, length(wanted), mix);
                } else {
                    state.colour = Tween::still(to);
                }
                state.leaves = if state.colour.moving.is_some() {
                    state.leaves.max(leaves)
                } else {
                    leaves
                };
                state.colour.moving.is_some()
            }
            Effect::Slide { .. } => {
                state.place.aim(1.0, *now, length(LENGTH), number);
                state.place.moving.is_some()
            }
            Effect::Appear { ready } => {
                state
                    .place
                    .aim(position(ready), *now, length(super::flight::LENGTH), number);
                state.place.moving.is_some()
            }
            Effect::Marker { rest } => {
                let over = cursor.is_over(layout.bounds());
                let to = if over { rest.max(MARKER.1) } else { rest };
                state.place.aim(to, *now, length(LENGTH), number);
                state.place.moving.is_some()
            }
            Effect::Level { part } => {
                state.place.aim(part, *now, length(PROGRESS), number);
                state.place.moving.is_some()
            }
            Effect::Jump { count } => {
                if count > state.count && !reduced() {
                    state.jumped = Some(*now);
                }
                state.count = count;
                state.jumped = state.jumped.filter(|start| *now < *start + JUMP);
                state.jumped.is_some()
            }
        };
        if moving {
            next_frame(shell, *now);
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
        let content = |renderer: &mut Renderer| {
            self.content.as_widget().draw(
                &tree.children[0],
                renderer,
                theme,
                style,
                layout,
                cursor,
                viewport,
            );
        };
        match self.effect {
            Effect::Fade {
                radius, snap, above, ..
            } => {
                let mut bounds = layout.bounds();
                bounds.y -= above;
                bounds.height += above;
                let colour = state
                    .now
                    .map_or(state.colour.to, |now| state.colour.value(now, mix));
                if colour.a > 0.0 {
                    renderer.fill_quad(
                        renderer::Quad {
                            bounds,
                            border: Border {
                                radius,
                                ..Border::default()
                            },
                            snap,
                            ..renderer::Quad::default()
                        },
                        colour,
                    );
                }
                content(renderer);
            }
            Effect::Appear { ready } => {
                content(renderer);
                let come = state
                    .now
                    .map_or_else(|| position(ready), |now| state.place.value(now, number));
                if let (true, Some(seen)) = (ready, layout.bounds().intersection(viewport)) {
                    veil(renderer, seen, pal::bg(), 1.0 - come);
                }
            }
            Effect::Slide { from, top } => {
                let place = state.now.map_or(1.0, |now| state.place.value(now, number));
                if place >= 1.0 {
                    return content(renderer);
                }
                let mut below = layout.bounds();
                below.y += top;
                below.height = (below.height - top).max(0.0);
                renderer.with_layer(below, |renderer| {
                    renderer.with_translation(Vector::new(0.0, (1.0 - place) * from), content);
                });
            }
            Effect::Marker { rest } => {
                content(renderer);
                let height = state.now.map_or(rest, |now| state.place.value(now, number));
                let bounds = layout.bounds();
                if height > 0.0 {
                    renderer.fill_quad(
                        renderer::Quad {
                            bounds: Rectangle {
                                x: bounds.x,
                                y: bounds.center_y() - height / 2.0,
                                width: MARKER.0,
                                height,
                            },
                            border: iced::border::rounded(2.0),
                            ..renderer::Quad::default()
                        },
                        pal::text(),
                    );
                }
            }
            Effect::Level { part } => {
                content(renderer);
                let part = state.now.map_or(part, |now| state.place.value(now, number));
                let mut bounds = layout.bounds();
                let radius = bounds.height / 2.0;
                bounds.width *= part.clamp(0.0, 1.0);
                if bounds.width > 0.0 {
                    renderer.fill_quad(
                        renderer::Quad {
                            bounds,
                            border: iced::border::rounded(radius),
                            ..renderer::Quad::default()
                        },
                        pal::accent(),
                    );
                }
            }
            Effect::Jump { .. } => match (state.jumped, state.now) {
                (Some(start), Some(now)) => {
                    let scale = jump(now.saturating_duration_since(start), JUMP);
                    let c = layout.bounds().center();
                    let around = Transformation::translate(c.x, c.y)
                        * Transformation::scale(scale)
                        * Transformation::translate(-c.x, -c.y);
                    renderer.with_layer(*viewport, |renderer| {
                        renderer.with_transformation(around, content);
                    });
                }
                _ => content(renderer),
            },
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

/// The background of a message: `highlighted` appears at once and goes away
/// slowly.
pub fn background<'a>(
    content: impl Into<Element<'a, Message>>,
    colour: Option<Color>,
    highlighted: bool,
    key: u64,
) -> Element<'a, Message> {
    let colour = colour.unwrap_or(Color::TRANSPARENT);
    Element::new(Moving {
        content: content.into(),
        effect: Effect::Fade {
            rest: colour,
            hovered: colour,
            radius: 0.0.into(),
            snap: true,
            leaves: if highlighted { HIGHLIGHT_LEAVES } else { LENGTH },
            above: 0.0,
        },
        key,
    })
}

/// The band behind an open folder, which starts a little above its icon.
pub fn band<'a>(content: impl Into<Element<'a, Message>>, colour: Color, above: f32) -> Element<'a, Message> {
    let effect = Effect::Fade {
        rest: colour,
        hovered: colour,
        radius: 12.0.into(),
        snap: true,
        leaves: LENGTH,
        above,
    };
    moving(content, effect, 0)
}

/// A picture, which comes out of the background when it is `ready`: not if it
/// already was the first time it is shown.
pub fn appear<'a>(content: impl Into<Element<'a, Message>>, ready: bool, key: u64) -> Element<'a, Message> {
    moving(content, Effect::Appear { ready }, key)
}

/// Covers `bounds` with the colour behind it, `part` of the way: what is
/// drawn there comes out of the background as the veil goes. (In a layer:
/// the pictures of a layer are drawn over its colours.)
pub(super) fn veil(renderer: &mut Renderer, bounds: Rectangle, colour: Color, part: f32) {
    if part <= 0.0 {
        return;
    }
    renderer.with_layer(bounds, |renderer| {
        renderer.fill_quad(
            renderer::Quad {
                bounds,
                ..renderer::Quad::default()
            },
            colour.scale_alpha(part),
        );
    });
}

/// How big something that jumps is: larger, a little smaller, as before.
fn jump(elapsed: Duration, length: Duration) -> f32 {
    let t = elapsed.as_secs_f32() / length.as_secs_f32();
    1.0 + 0.5 * (-3.0 * t).exp() * (std::f32::consts::TAU * t.min(1.0)).sin()
}

/// To tell a thing from the others where the lists reuse the widgets.
pub fn key(of: impl Hash) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    of.hash(&mut h);
    h.finish()
}

fn moving<'a>(content: impl Into<Element<'a, Message>>, effect: Effect, key: u64) -> Element<'a, Message> {
    Element::new(Moving {
        content: content.into(),
        effect,
        key,
    })
}

/// A small window that rises a little when it appears.
pub fn rise<'a>(content: impl Into<Element<'a, Message>>, key: u64) -> Element<'a, Message> {
    let effect = Effect::Slide {
        from: NEAR,
        top: -NEAR,
    };
    moving(content, effect, key)
}

/// A small window that comes down a little when it appears.
pub fn drop_in<'a>(content: impl Into<Element<'a, Message>>, key: u64) -> Element<'a, Message> {
    let effect = Effect::Slide {
        from: -NEAR,
        top: -NEAR,
    };
    moving(content, effect, key)
}

/// A card at the top of the window, which comes down from outside of it.
pub fn descend<'a>(content: impl Into<Element<'a, Message>>, key: u64) -> Element<'a, Message> {
    let effect = Effect::Slide {
        from: -ABOVE,
        top: -ABOVE,
    };
    moving(content, effect, key)
}

/// A server or folder in its column, with the marker `rest` high on its left.
pub fn marked<'a>(content: impl Into<Element<'a, Message>>, rest: f32, key: u64) -> Element<'a, Message> {
    moving(content, Effect::Marker { rest }, key)
}

/// Jumps when `count` grows.
pub fn jumping<'a>(content: impl Into<Element<'a, Message>>, count: u32, key: u64) -> Element<'a, Message> {
    moving(content, Effect::Jump { count }, key)
}

/// The bar of a download, full up to `part` (0 to 1).
pub fn progress<'a>(part: f32) -> Element<'a, Message> {
    let track = iced::widget::container(iced::widget::Space::new().width(160).height(6))
        .style(super::style::rounded(pal::border(), 3.0));
    moving(track, Effect::Level { part }, 0)
}

/// A layer that comes down when it appears, from under the line at `top`.
pub fn slide<'a>(content: impl Into<Element<'a, Message>>, top: f32, key: u64) -> Element<'a, Message> {
    moving(content, Effect::Slide { from: SLIDE, top }, key)
}

/// iced's button, whose background fades when the mouse comes and goes.
pub struct Button<'a> {
    button: iced_button::Button<'a, Message>,
    enabled: bool,
    style: Option<iced_button::StyleFn<'a, Theme>>,
}

pub fn button<'a>(content: impl Into<Element<'a, Message>>) -> Button<'a> {
    Button {
        button: iced_button(content),
        enabled: false,
        style: None,
    }
}

impl<'a> Button<'a> {
    pub fn on_press(self, message: Message) -> Self {
        self.on_press_maybe(Some(message))
    }

    pub fn on_press_maybe(mut self, message: Option<Message>) -> Self {
        self.enabled = message.is_some();
        self.button = self.button.on_press_maybe(message);
        self
    }

    pub fn width(mut self, width: impl Into<Length>) -> Self {
        self.button = self.button.width(width);
        self
    }

    pub fn height(mut self, height: impl Into<Length>) -> Self {
        self.button = self.button.height(height);
        self
    }

    pub fn padding(mut self, padding: impl Into<Padding>) -> Self {
        self.button = self.button.padding(padding);
        self
    }

    pub fn style(mut self, style: impl Fn(&Theme, iced_button::Status) -> iced_button::Style + 'a) -> Self {
        self.style = Some(Box::new(style));
        self
    }
}

impl<'a> From<Button<'a>> for Element<'a, Message> {
    fn from(b: Button<'a>) -> Self {
        let Some(style) = b.style else {
            return b.button.into();
        };
        // Rico's styles take their colours from `pal`, not from the theme.
        let look = |status| style(&Theme::Dark, status);
        let colour = |s: iced_button::Style| match s.background {
            None => Some(Color::TRANSPARENT),
            Some(Background::Color(c)) => Some(c),
            Some(Background::Gradient(_)) => None,
        };
        let rest = look(if b.enabled {
            iced_button::Status::Active
        } else {
            iced_button::Status::Disabled
        });
        let hovered = if b.enabled {
            look(iced_button::Status::Hovered)
        } else {
            rest
        };
        let (Some(from), Some(to)) = (colour(rest), colour(hovered)) else {
            return b.button.style(style).into();
        };
        Element::new(Moving {
            effect: Effect::Fade {
                rest: from,
                hovered: to,
                radius: rest.border.radius,
                snap: rest.snap,
                leaves: LENGTH,
                above: 0.0,
            },
            key: 0,
            content: b
                .button
                .style(move |theme, status| iced_button::Style {
                    background: None,
                    ..style(theme, status)
                })
                .into(),
        })
    }
}

/// iced's switch (without a label), whose knob slides.
pub struct Switch<'a> {
    on: bool,
    change: Option<Box<dyn Fn(bool) -> Message + 'a>>,
}

const SWITCH: Size = Size::new(40.0, 20.0);

pub fn switch<'a>(on: bool, change: Option<impl Fn(bool) -> Message + 'a>) -> Switch<'a> {
    Switch {
        on,
        change: change.map(|f| Box::new(f) as Box<dyn Fn(bool) -> Message + 'a>),
    }
}

/// Where the knob is, 0 to 1, the time of the last frame and whether the
/// mouse was over it then.
struct Knob {
    at: Tween<f32>,
    now: Option<Instant>,
    over: bool,
}

fn position(on: bool) -> f32 {
    f32::from(u8::from(on))
}

impl Widget<Message, Theme, Renderer> for Switch<'_> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<Knob>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(Knob {
            at: Tween::still(position(self.on)),
            now: None,
            over: false,
        })
    }

    fn size(&self) -> Size<Length> {
        Size::new(SWITCH.width.into(), SWITCH.height.into())
    }

    fn layout(&mut self, _: &mut Tree, _: &Renderer, limits: &layout::Limits) -> layout::Node {
        layout::atomic(limits, SWITCH.width, SWITCH.height)
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _: &Renderer,
        _: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        _: &Rectangle,
    ) {
        let state = tree.state.downcast_mut::<Knob>();
        let over = cursor.is_over(layout.bounds());
        match event {
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left))
            | Event::Touch(touch::Event::FingerPressed { .. })
                if over =>
            {
                if let Some(change) = &self.change {
                    shell.publish(change(!self.on));
                    shell.capture_event();
                }
            }
            Event::Window(window::Event::RedrawRequested(now)) => {
                state.now = Some(*now);
                state.over = over;
                state.at.aim(position(self.on), *now, length(LENGTH), number);
                if state.at.moving.is_some() {
                    next_frame(shell, *now);
                }
            }
            _ if over != state.over => shell.request_redraw(),
            _ => {}
        }
    }

    fn mouse_interaction(
        &self,
        _: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _: &Rectangle,
        _: &Renderer,
    ) -> mouse::Interaction {
        match (cursor.is_over(layout.bounds()), self.change.is_some()) {
            (true, true) => mouse::Interaction::Pointer,
            (true, false) => mouse::Interaction::NotAllowed,
            (false, _) => mouse::Interaction::default(),
        }
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        theme: &Theme,
        _: &renderer::Style,
        layout: Layout<'_>,
        _: mouse::Cursor,
        _: &Rectangle,
    ) {
        let state = tree.state.downcast_ref::<Knob>();
        let at = state.now.map_or(state.at.to, |now| state.at.value(now, number));
        let look = |is_toggled| {
            let status = match (self.change.is_some(), state.over) {
                (false, _) => toggler::Status::Disabled { is_toggled },
                (true, true) => toggler::Status::Hovered { is_toggled },
                (true, false) => toggler::Status::Active { is_toggled },
            };
            toggler::default(theme, status)
        };
        let (off, on) = (look(false), look(true));
        let colour = |a: Background, b: Background| match (a, b) {
            (Background::Color(a), Background::Color(b)) => Background::Color(mix(a, b, at)),
            _ if at < 0.5 => a,
            _ => b,
        };
        let bounds = layout.bounds();
        let gap = (off.padding_ratio * bounds.height).round();
        let size = bounds.height - 2.0 * gap;
        let knob = Rectangle {
            x: bounds.x + gap + at * (bounds.width - bounds.height),
            y: bounds.y + gap,
            width: size,
            height: size,
        };
        for (bounds, background) in [
            (bounds, colour(off.background, on.background)),
            (knob, colour(off.foreground, on.foreground)),
        ] {
            renderer.fill_quad(
                renderer::Quad {
                    bounds,
                    border: iced::border::rounded(bounds.height / 2.0),
                    ..renderer::Quad::default()
                },
                background,
            );
        }
    }
}

impl<'a> From<Switch<'a>> for Element<'a, Message> {
    fn from(switch: Switch<'a>) -> Self {
        Element::new(switch)
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    const RED: Color = Color::from_rgb(1.0, 0.0, 0.0);

    #[test]
    fn colours_come_out_of_nothing_without_getting_dark() {
        let half = mix(Color::TRANSPARENT, RED, 0.5);
        assert_eq!((half.r, half.a), (1.0, 0.5));
        assert_eq!(
            mix(Color::TRANSPARENT, Color::TRANSPARENT, 0.5),
            Color::TRANSPARENT
        );
        assert_eq!(mix(RED, Color::WHITE, 1.0), Color::WHITE);
    }

    #[test]
    fn a_tween_arrives_and_stops() {
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let mut t = Tween::still(0.0);
        t.aim(1.0, start, LENGTH, number);
        assert_eq!(t.value(start, number), 0.0);
        let mid = t.value(at(75), number);
        assert!((0.5..1.0).contains(&mid), "{mid}");
        // Turned back half way: from where it is, not from the end.
        t.aim(0.0, at(75), LENGTH, number);
        assert_eq!(t.value(at(75), number), mid);
        t.aim(0.0, at(300), LENGTH, number);
        assert!(t.moving.is_none() && t.value(at(300), number) == 0.0);
        // Animations off: there at once.
        t.aim(1.0, at(400), Duration::ZERO, number);
        assert!(t.moving.is_none() && t.value(at(400), number) == 1.0);
    }

    /// A widget alone in a small window, driven frame by frame.
    pub struct Stage {
        renderer: Renderer,
        pub tree: Tree,
        start: Instant,
        /// How big the widget is after the last frame.
        pub size: Size,
    }

    impl Stage {
        pub fn new(first: &Element<'_, Message>) -> Self {
            Self {
                renderer: crate::gui::tests::software_renderer(),
                tree: Tree::new(first),
                start: Instant::now(),
                size: Size::ZERO,
            }
        }

        /// The frame `ms` after the start; whether another one is asked.
        pub fn frame(&mut self, mut view: Element<'_, Message>, ms: u64, over: bool) -> bool {
            let window = Rectangle::with_size(Size::new(200.0, 100.0));
            self.tree.diff(&view);
            let limits = layout::Limits::new(Size::ZERO, window.size());
            let cursor = if over {
                mouse::Cursor::Available(iced::Point::new(5.0, 5.0))
            } else {
                mouse::Cursor::Unavailable
            };
            let now = self.start + Duration::from_millis(ms);
            // As iced does: the same frame again if the layout has changed.
            loop {
                let node = view
                    .as_widget_mut()
                    .layout(&mut self.tree, &self.renderer, &limits);
                self.size = node.size();
                let mut messages = Vec::new();
                let mut shell = Shell::new(&mut messages);
                view.as_widget_mut().update(
                    &mut self.tree,
                    &Event::Window(window::Event::RedrawRequested(now)),
                    Layout::new(&node),
                    cursor,
                    &self.renderer,
                    &mut iced::advanced::clipboard::Null,
                    &mut shell,
                    &window,
                );
                if !shell.is_layout_invalid() {
                    return shell.redraw_request() != window::RedrawRequest::Wait;
                }
            }
        }

        fn colour(&self) -> Color {
            let state = self.tree.state.downcast_ref::<State>();
            state.colour.value(state.now.unwrap(), mix)
        }
    }

    #[test]
    fn a_button_fades_and_then_rests() {
        let view = || {
            button("x")
                .on_press(Message::ClosePanel)
                .style(super::super::ghost)
                .into()
        };
        let mut stage = Stage::new(&view());
        assert!(!stage.frame(view(), 0, false), "nothing at rest");
        assert!(stage.frame(view(), 10, true));
        assert!(stage.frame(view(), 80, true));
        assert!((0.5..1.0).contains(&stage.colour().a));
        assert!(!stage.frame(view(), 160, true), "arrived: no more frames");
        assert_eq!(stage.colour(), super::super::pal::selected());
        assert!(stage.frame(view(), 200, false));
        assert!(!stage.frame(view(), 350, false));
        assert_eq!(stage.colour().a, 0.0);
    }

    #[test]
    fn the_highlight_comes_at_once_and_goes_slowly() {
        let view = |on: bool, key| background("x", on.then_some(RED), on, key);
        let mut stage = Stage::new(&view(false, 1));
        assert!(!stage.frame(view(false, 1), 0, false));
        assert!(!stage.frame(view(true, 1), 10, false));
        assert_eq!(stage.colour(), RED);
        assert!(stage.frame(view(false, 1), 1000, false));
        assert!(stage.frame(view(false, 1), 1300, false), "slower than the rest");
        assert!(!stage.frame(view(false, 1), 1450, false));
        // Another message in its place in the list: nothing fades.
        stage.frame(view(true, 1), 2000, false);
        assert!(!stage.frame(view(false, 2), 2010, false));
        assert_eq!(stage.colour().a, 0.0);
    }

    #[test]
    fn a_panel_comes_down_once() {
        let view = |key| slide("x", 0.0, key);
        let mut stage = Stage::new(&view(0));
        assert!(stage.frame(view(0), 0, false));
        assert!(stage.frame(view(0), 100, false));
        assert!(!stage.frame(view(0), 150, false));
        assert!(!stage.frame(view(0), 5000, false));
        assert!(stage.frame(view(1), 5010, false), "another panel in its place");
    }

    #[test]
    fn a_switch_slides_when_it_changes() {
        let view = |on| switch(on, Some(|_| Message::ClosePanel)).into();
        let mut stage = Stage::new(&view(true));
        assert!(
            !stage.frame(view(true), 0, false),
            "opening the settings moves nothing"
        );
        assert!(stage.frame(view(false), 10, false));
        assert!(!stage.frame(view(false), 160, false));
    }

    #[test]
    fn the_marker_grows_under_the_mouse() {
        let view = |rest, key| marked("x", rest, key);
        let height = |stage: &Stage| {
            let state = stage.tree.state.downcast_ref::<State>();
            state.place.value(state.now.unwrap(), number)
        };
        let mut stage = Stage::new(&view(8.0, 1));
        assert!(!stage.frame(view(8.0, 1), 0, false));
        assert!(stage.frame(view(8.0, 1), 10, true));
        assert!(!stage.frame(view(8.0, 1), 160, true));
        assert_eq!(height(&stage), 14.0);
        // Chosen: as long as it goes, also under the mouse.
        assert!(stage.frame(view(22.0, 1), 170, true));
        assert!(!stage.frame(view(22.0, 1), 330, true));
        assert_eq!(height(&stage), 22.0);
        // Another server in its place, after a folder opens: no movement.
        assert!(!stage.frame(view(0.0, 2), 340, false));
        assert_eq!(height(&stage), 0.0);
    }

    #[test]
    fn a_number_jumps_only_when_it_grows() {
        let view = |count, key| jumping("x", count, key);
        let mut stage = Stage::new(&view(0, 1));
        assert!(!stage.frame(view(0, 1), 0, false));
        assert!(stage.frame(view(1, 1), 10, false), "the first one too");
        assert!(stage.frame(view(1, 1), 200, false));
        assert!(!stage.frame(view(1, 1), 300, false), "then it rests");
        assert!(!stage.frame(view(0, 1), 310, false), "read: no jump");
        assert!(!stage.frame(view(5, 2), 320, false), "another server");
        assert!(jump(Duration::from_millis(50), JUMP) > 1.2);
        assert!((jump(JUMP, JUMP) - 1.0).abs() < 0.001);
    }

    #[test]
    fn a_download_moves_on_smoothly() {
        let mut stage = Stage::new(&progress(0.1));
        assert!(!stage.frame(progress(0.1), 0, false));
        assert!(stage.frame(progress(0.5), 10, false));
        assert!(!stage.frame(progress(0.5), 320, false));
    }

    #[test]
    fn a_picture_appears_only_when_it_arrives() {
        let view = |ready, key| appear("x", ready, key);
        let mut stage = Stage::new(&view(true, 1));
        assert!(!stage.frame(view(true, 1), 0, false), "already there");
        assert!(!stage.frame(view(false, 2), 10, false));
        assert!(stage.frame(view(true, 2), 20, false));
        assert!(!stage.frame(view(true, 2), 240, false));
        assert!(
            !stage.frame(view(true, 3), 250, false),
            "another one in its place"
        );
    }
}
