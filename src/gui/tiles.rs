//! The people of a call, one tile each: whoever comes in grows in their
//! place, whoever leaves fades away, and the others go to their new place.
//!
//! The tiles go one after the other and wrap, like iced's wrapping `row`,
//! but each keeps its own state (its webcam's picture) when the others move.

use std::collections::HashMap;
use std::time::Instant;

use iced::advanced::image::{Image, Renderer as _};
use iced::advanced::layout::{self, Layout};
use iced::advanced::widget::{tree, Operation, Tree};
use iced::advanced::{mouse, overlay, renderer, Clipboard, Renderer as _, Shell, Widget};
use iced::widget::image::Handle;
use iced::{
    border, window, Color, Element, Event, Length, Point, Rectangle, Renderer, Size, Theme, Transformation,
    Vector,
};

use super::flight;
use super::motion::{self, Tween};
use super::style::pal;
use super::Message;

/// How small a tile is when it comes in and when it goes.
const SMALL: f32 = 0.8;
pub const RADIUS: f32 = 8.0;

pub struct Tile<'a> {
    /// Who it is.
    pub key: u64,
    pub content: Element<'a, Message>,
    pub face: Face,
}

/// What is left to show of someone who has just left.
#[derive(Clone)]
pub struct Face {
    pub image: Option<Handle>,
    pub colour: Color,
    pub size: f32,
}

pub struct Tiles<'a> {
    tiles: Vec<Tile<'a>>,
    /// Which call: another one moves nothing.
    call: u64,
    gap: f32,
    /// The colour behind the tiles.
    behind: Color,
}

pub fn tiles(tiles: Vec<Tile<'_>>, call: u64, gap: f32, behind: Color) -> Element<'_, Message> {
    Element::new(Tiles {
        tiles,
        call,
        gap,
        behind,
    })
}

/// Where a tile is, and how much of it (0 to 1).
struct Slot {
    at: Tween<Point>,
    shown: Tween<f32>,
    face: Face,
    size: Size,
}

struct Leaving {
    from: Rectangle,
    face: Face,
    shown: Tween<f32>,
}

struct State {
    call: u64,
    /// In the order of `tree.children`.
    order: Vec<u64>,
    slots: HashMap<u64, Slot>,
    leaving: Vec<Leaving>,
    /// The time of the last frame.
    now: Option<Instant>,
}

fn point(a: Point, b: Point, k: f32) -> Point {
    Point::new(motion::number(a.x, b.x, k), motion::number(a.y, b.y, k))
}

impl Tiles<'_> {
    fn initial(&self) -> State {
        State {
            call: self.call,
            order: self.tiles.iter().map(|t| t.key).collect(),
            slots: HashMap::new(),
            leaving: Vec::new(),
            now: None,
        }
    }
}

impl State {
    /// A frame, with the tiles laid out in `places`; `true` if something moves.
    fn frame(&mut self, tiles: &[Tile<'_>], places: &[Rectangle], now: Instant) -> bool {
        let length = motion::length(flight::LENGTH);
        let first = self.now.replace(now).is_none();
        let changed = !first
            && (self.slots.len() != tiles.len() || tiles.iter().any(|t| !self.slots.contains_key(&t.key)));
        if changed {
            let gone: Vec<u64> = self
                .slots
                .keys()
                .filter(|k| tiles.iter().all(|t| t.key != **k))
                .copied()
                .collect();
            for key in gone {
                if let Some(slot) = self.slots.remove(&key) {
                    let mut shown = slot.shown;
                    shown.aim(0.0, now, length, motion::number);
                    self.leaving.push(Leaving {
                        from: Rectangle::new(slot.at.value(now, point), slot.size),
                        face: slot.face,
                        shown,
                    });
                }
            }
        }
        let mut moving = false;
        for (tile, place) in tiles.iter().zip(places) {
            let to = place.position();
            let slot = self.slots.entry(tile.key).or_insert_with(|| Slot {
                at: Tween::still(to),
                shown: Tween::still(if changed { 0.0 } else { 1.0 }),
                face: tile.face.clone(),
                size: place.size(),
            });
            slot.face.clone_from(&tile.face);
            slot.size = place.size();
            if changed {
                slot.at.aim(to, now, length, point);
            } else if !slot.at.goes_to(to) {
                // The window was resized: they follow it.
                slot.at = Tween::still(to);
            } else {
                slot.at.aim(to, now, length, point);
            }
            slot.shown.aim(1.0, now, length, motion::number);
            moving |= !slot.at.arrived_at(to) || !slot.shown.arrived_at(1.0);
        }
        for l in &mut self.leaving {
            l.shown.aim(0.0, now, length, motion::number);
        }
        self.leaving.retain(|l| !l.shown.arrived_at(0.0));
        moving || !self.leaving.is_empty()
    }
}

impl Widget<Message, Theme, Renderer> for Tiles<'_> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(self.initial())
    }

    fn children(&self) -> Vec<Tree> {
        self.tiles.iter().map(|t| Tree::new(&t.content)).collect()
    }

    fn diff(&self, tree: &mut Tree) {
        let state = tree.state.downcast_mut::<State>();
        if state.call != self.call {
            let order = std::mem::take(&mut state.order);
            *state = self.initial();
            state.order = order;
        }
        let mut old: HashMap<u64, Tree> = state
            .order
            .drain(..)
            .zip(std::mem::take(&mut tree.children))
            .collect();
        state.order = self.tiles.iter().map(|t| t.key).collect();
        tree.children = self
            .tiles
            .iter()
            .map(|t| match old.remove(&t.key) {
                Some(mut child) => {
                    child.diff(&t.content);
                    child
                }
                None => Tree::new(&t.content),
            })
            .collect();
    }

    fn size(&self) -> Size<Length> {
        Size::new(Length::Shrink, Length::Shrink)
    }

    fn layout(&mut self, tree: &mut Tree, renderer: &Renderer, limits: &layout::Limits) -> layout::Node {
        let most = limits.max().width;
        let (mut x, mut y, mut line) = (0.0, 0.0, 0.0);
        let mut whole = Size::ZERO;
        let nodes = self
            .tiles
            .iter_mut()
            .zip(&mut tree.children)
            .map(|(tile, child)| {
                let node = tile
                    .content
                    .as_widget_mut()
                    .layout(child, renderer, &limits.loose());
                let size = node.size();
                if x > 0.0 && x + size.width > most {
                    x = 0.0;
                    y += line + self.gap;
                    line = 0.0;
                }
                let node = node.move_to(Point::new(x, y));
                line = f32::max(line, size.height);
                whole = whole.max(Size::new(x + size.width, y + line));
                x += size.width + self.gap;
                node
            })
            .collect();
        layout::Node::with_children(whole, nodes)
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        for ((tile, child), layout) in self
            .tiles
            .iter_mut()
            .zip(&mut tree.children)
            .zip(layout.children())
        {
            tile.content
                .as_widget_mut()
                .operate(child, layout, renderer, operation);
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
        for ((tile, child), layout) in self
            .tiles
            .iter_mut()
            .zip(&mut tree.children)
            .zip(layout.children())
        {
            tile.content
                .as_widget_mut()
                .update(child, event, layout, cursor, renderer, clipboard, shell, viewport);
        }
        if let Event::Window(window::Event::RedrawRequested(now)) = event {
            let places: Vec<Rectangle> = layout.children().map(|l| l.bounds()).collect();
            let state = tree.state.downcast_mut::<State>();
            if state.frame(&self.tiles, &places, *now) {
                motion::next_frame(shell, *now);
            }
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
        self.tiles
            .iter()
            .zip(&tree.children)
            .zip(layout.children())
            .map(|((tile, child), layout)| {
                tile.content
                    .as_widget()
                    .mouse_interaction(child, layout, cursor, viewport, renderer)
            })
            .max()
            .unwrap_or_default()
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
        if let Some(now) = state.now {
            for l in &state.leaving {
                let shown = l.shown.value(now, motion::number);
                renderer.with_layer(*viewport, |renderer| l.face.draw(renderer, l.from, shown));
            }
        }
        for ((tile, child), layout) in self.tiles.iter().zip(&tree.children).zip(layout.children()) {
            let bounds = layout.bounds();
            let draw = |renderer: &mut Renderer, seen: &Rectangle| {
                tile.content
                    .as_widget()
                    .draw(child, renderer, theme, style, layout, cursor, seen);
            };
            let slot = state.now.and_then(|now| {
                let slot = state.slots.get(&tile.key)?;
                let away = slot.at.value(now, point) - bounds.position();
                Some((away, slot.shown.value(now, motion::number)))
            });
            match slot {
                Some((away, shown)) if away != Vector::ZERO || shown < 1.0 => {
                    let c = bounds.center();
                    let place = Transformation::translate(c.x + away.x, c.y + away.y)
                        * Transformation::scale(motion::number(SMALL, 1.0, shown))
                        * Transformation::translate(-c.x, -c.y);
                    renderer.with_layer(*viewport, |renderer| {
                        renderer.with_transformation(place, |renderer| {
                            draw(renderer, &(*viewport - away));
                            if shown < 1.0 {
                                motion::veil(renderer, bounds, self.behind, 1.0 - shown);
                            }
                        });
                    });
                }
                _ => draw(renderer, viewport),
            }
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
        let children = self
            .tiles
            .iter_mut()
            .zip(&mut tree.children)
            .zip(layout.children())
            .filter_map(|((tile, child), layout)| {
                tile.content
                    .as_widget_mut()
                    .overlay(child, layout, renderer, viewport, translation)
            })
            .collect::<Vec<_>>();
        (!children.is_empty()).then(|| overlay::Group::with_children(children).overlay())
    }
}

impl Face {
    /// The tile that goes away: its card and the picture in the middle.
    fn draw(&self, renderer: &mut Renderer, from: Rectangle, shown: f32) {
        let scale = motion::number(SMALL, 1.0, shown);
        let centred = |size: Size| {
            let c = from.center();
            Rectangle::new(Point::new(c.x - size.width / 2.0, c.y - size.height / 2.0), size)
        };
        let quad = |bounds, radius| renderer::Quad {
            bounds,
            border: border::rounded(radius),
            ..renderer::Quad::default()
        };
        renderer.fill_quad(
            quad(centred(from.size() * scale), RADIUS),
            pal::soft().scale_alpha(shown),
        );
        let face = centred(Size::new(self.size, self.size) * scale);
        match &self.image {
            Some(handle) => renderer.draw_image(Image::new(handle.clone()).opacity(shown), face, face),
            None => renderer.fill_quad(quad(face, face.width / 2.0), self.colour.scale_alpha(shown)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::motion::tests::Stage;
    use super::*;
    use iced::widget::Space;

    fn view<'a>(people: &[u64], call: u64) -> Element<'a, Message> {
        let people = people
            .iter()
            .map(|&key| Tile {
                key,
                content: Space::new().width(90).height(20).into(),
                face: Face {
                    image: None,
                    colour: Color::WHITE,
                    size: 8.0,
                },
            })
            .collect();
        // The stage is 200 wide: two a row.
        tiles(people, call, 10.0, Color::BLACK)
    }

    fn state(stage: &Stage) -> &State {
        stage.tree.state.downcast_ref::<State>()
    }

    fn at(stage: &Stage, who: u64) -> Point {
        let s = state(stage);
        s.slots[&who].at.value(s.now.unwrap(), point)
    }

    #[test]
    fn the_others_go_to_their_new_place() {
        let mut stage = Stage::new(&view(&[1, 3], 0));
        assert!(!stage.frame(view(&[1, 3], 0), 0, false), "the call opens still");
        assert_eq!((stage.size.width, stage.size.height), (190.0, 20.0));
        // Someone comes in between them.
        assert!(stage.frame(view(&[1, 2, 3], 0), 10, false));
        assert_eq!(stage.size.height, 50.0);
        assert_eq!(at(&stage, 3), Point::new(100.0, 0.0), "from where it was");
        let s = state(&stage);
        assert_eq!(s.slots[&2].shown.value(s.now.unwrap(), motion::number), 0.0);
        assert!(stage.frame(view(&[1, 2, 3], 0), 100, false));
        assert!((1.0..99.0).contains(&at(&stage, 3).x));
        assert!(!stage.frame(view(&[1, 2, 3], 0), 230, false), "then they rest");
        assert_eq!(at(&stage, 3), Point::new(0.0, 30.0));
        // The first one leaves: it fades where it was.
        assert!(stage.frame(view(&[2, 3], 0), 300, false));
        assert_eq!(state(&stage).leaving.len(), 1);
        assert_eq!(state(&stage).leaving[0].from.position(), Point::ORIGIN);
        assert!(!stage.frame(view(&[2, 3], 0), 520, false));
        assert!(state(&stage).leaving.is_empty());
        // Another call in its place: nothing moves.
        assert!(!stage.frame(view(&[7, 8, 9], 1), 530, false));
    }

    #[test]
    fn each_one_keeps_its_own_state() {
        let mut stage = Stage::new(&view(&[1, 2], 0));
        stage.frame(view(&[1, 2], 0), 0, false);
        stage.tree.children[1].state = tree::State::Some(Box::new(42u8));
        stage.tree.diff(view(&[2, 5], 0));
        assert_eq!(state(&stage).order, [2, 5]);
        assert_eq!(stage.tree.children.len(), 2);
        assert_eq!(*stage.tree.children[0].state.downcast_ref::<u8>(), 42);
    }
}
