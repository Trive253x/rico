//! The call of the voice channel we are in, over the whole window like
//! Discord's: the people of the channel as tiles (their webcam, or their
//! picture) and the streams in the middle.
//!
//! - Watching a stream: the people in a column on the left (the people
//!   button hides it), the stream in the middle ([`super::watch::stage`]),
//!   the other streams over it.
//! - Not watching, someone streaming: the people on the left, the streams
//!   as tiles in the middle (their preview; a click watches one).
//! - Nobody streaming: the people as big tiles in the middle.
//!
//! The webcams arrive on the voice connection of the call and are decoded
//! only while this view is on screen ([`crate::discord::voice::VoiceHandle::show_video`]):
//! out of sight they cost nothing. Each person's latest picture is in a
//! [`FrameSlot`] of [`Cameras`].

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use iced::alignment::Vertical;
use iced::widget::text::Shaping;
use iced::widget::{column, container, opaque, row, scrollable, space, stack, text};
use iced::{border, Border, Element, Length};

use super::icons;
use super::motion::{self, button};
use super::stream::{self as stream_ui, HoverPreview, StreamRef};
use super::style::*;
use super::tiles;
use super::voice::{self as voice_ui, VoiceUi};
use super::watch::{FrameSlot, VideoView, WatchUi, Watching};
use super::{avatar_with, Message, Preview};
use crate::discord::voice::VideoSinks;
use crate::i18n::t;
use crate::store::Store;

/// Width of the people column.
pub const PEOPLE_WIDTH: f32 = 240.0;
/// A tile in the people column, and a big one (16:9 both).
const SIDE_TILE: (f32, f32) = (216.0, 121.5);
const BIG_TILE: (f32, f32) = (320.0, 180.0);
const BIG_GAP: f32 = 12.0;
/// A private call with up to this many people is in the middle of the window.
const CENTRED: usize = 3;
/// Most picture slots kept: more than the connection decodes at once.
const MAX_CAMERAS: usize = 16;
const CONTROL: f32 = 40.0;

/// The latest webcam picture of each person of the call.
#[derive(Clone, Default)]
pub struct Cameras(Arc<Mutex<HashMap<String, Arc<FrameSlot>>>>);

impl Cameras {
    /// For the voice connection: where each person's decoded pictures go.
    pub fn sinks(&self) -> VideoSinks {
        let cameras = self.clone();
        Arc::new(move |user: &str| cameras.sink_for(user))
    }

    /// Where one person's pictures go (our own webcam's too).
    pub fn sink_for(&self, user: &str) -> Option<crate::video::decoder::Sink> {
        let mut slots = self.0.lock().ok()?;
        if !slots.contains_key(user) && slots.len() >= MAX_CAMERAS {
            return None;
        }
        Some(slots.entry(user.to_string()).or_default().sink())
    }

    pub fn forget(&self, user: &str) {
        if let Ok(mut slots) = self.0.lock() {
            slots.remove(user);
        }
    }

    /// A person's webcam, once a picture arrived.
    pub fn picture_of(&self, user: &str) -> Option<Arc<FrameSlot>> {
        let slots = self.0.lock().ok()?;
        slots.get(user).filter(|s| s.has_picture()).cloned()
    }

    /// Forgets the pictures of whoever turned the webcam off or left.
    pub fn keep_only(&self, keep: impl Fn(&str) -> bool) {
        if let Ok(mut slots) = self.0.lock() {
            slots.retain(|user, _| keep(user));
        }
    }

    /// Who has a picture slot, sorted (tests).
    #[cfg(test)]
    pub fn users(&self) -> Vec<String> {
        let mut users: Vec<String> = self
            .0
            .lock()
            .map(|s| s.keys().cloned().collect())
            .unwrap_or_default();
        users.sort();
        users
    }

    /// Demo: a moving test picture for each of these people (no network).
    pub fn demo(&self, users: &[String]) {
        let Ok(mut slots) = self.0.lock() else { return };
        for user in users {
            if !slots.contains_key(user) && slots.len() < MAX_CAMERAS {
                let slot = Arc::new(FrameSlot::default());
                super::watch::demo_feed(&slot);
                slots.insert(user.clone(), slot);
            }
        }
    }
}

/// The streams of a voice channel, in the order of its people.
pub fn channel_streams(store: &Store, guild_id: Option<&str>, channel_id: &str) -> Vec<StreamRef> {
    streams_of(store, guild_id, channel_id, &store.voice_members(channel_id))
}

/// The streams among `people` (a channel's, from [`Store::voice_members`]).
fn streams_of(
    store: &Store,
    guild_id: Option<&str>,
    channel_id: &str,
    people: &[(String, String)],
) -> Vec<StreamRef> {
    people
        .iter()
        .filter(|(user, _)| store.streaming.contains(user))
        .map(|(user_id, _)| StreamRef {
            guild_id: guild_id.map(str::to_string),
            channel_id: channel_id.to_string(),
            user_id: user_id.clone(),
        })
        .collect()
}

/// What the call view needs from the rest of the window.
#[derive(Clone, Copy)]
pub struct Context<'a> {
    pub store: &'a Store,
    pub voice: &'a VoiceUi,
    pub images: &'a HashMap<String, Preview>,
    pub hover: &'a HashMap<String, HoverPreview>,
    pub audio: &'a crate::audio::AudioSettings,
    /// The streams we watch.
    pub watching: &'a Watching,
    pub me: Option<&'a str>,
    pub can_speak: bool,
    pub can_stream: bool,
    pub live: bool,
}

/// (id, name) of some people.
type People = Vec<(String, String)>;

/// The whole view: the people column (if `people` and there is something
/// in the middle) and `stage`; without a stage, the streams or the people
/// as tiles in the middle.
pub fn view<'a>(c: Context<'a>, stage: Option<Element<'a, Message>>, people: bool) -> Element<'a, Message> {
    let v = c.voice;
    // Built once per view: the people (sorted by name) and their streams.
    let members = c.store.voice_members(&v.channel_id);
    let streams = streams_of(c.store, v.guild_id.as_deref(), &v.channel_id, &members);
    let count = members.len();
    let rung = c.store.rung_people(&v.channel_id);
    // A stream on black; the tiles on the window's background.
    let background = if stage.is_some() {
        iced::Color::BLACK
    } else {
        pal::bg()
    };
    let (middle, side) = match stage {
        Some(stage) => (stage, people),
        // Two or more watched, none in focus: live, side by side.
        None if !c.watching.is_empty() => (watched_stage(c, count, &streams), people),
        None if streams.is_empty() => {
            let shown = count + rung.len();
            let grid = people_grid(c, members.clone(), rung.clone());
            let grid = if v.guild_id.is_none() && shown <= CENTRED {
                centred(grid, shown)
            } else {
                scrolled(grid)
            };
            (idle_stage(c, count, grid), false)
        }
        None => (idle_stage(c, count, scrolled(streams_grid(c, &streams))), people),
    };
    let mut page = row![].height(Length::Fill);
    if side {
        page = page.push(people_column(c, members, rung));
    }
    page = page.push(container(middle).width(Length::Fill).height(Length::Fill));
    opaque(
        container(page)
            .width(Length::Fill)
            .height(Length::Fill)
            .style(fill(background)),
    )
}

/// The people of the channel, one under the other.
fn people_column(c: Context<'_>, people: People, rung: People) -> Element<'_, Message> {
    let header = row![
        text(t("IN THE CHANNEL", "NEL CANALE"))
            .size(11)
            .font(BOLD)
            .color(pal::muted()),
        space::horizontal(),
        text(people.len().to_string()).size(11).color(pal::muted()),
    ];
    let list = tiles_of(c, people, rung, SIDE_TILE, 8.0, pal::panel());
    container(column![header, scrollable(list).height(Length::Fill)].spacing(10))
        .padding([14, 12])
        .width(PEOPLE_WIDTH)
        .height(Length::Fill)
        .style(fill(pal::panel()))
        .into()
}

/// Nobody streaming: the people as big tiles.
fn people_grid(c: Context<'_>, people: People, rung: People) -> Element<'_, Message> {
    tiles_of(c, people, rung, BIG_TILE, BIG_GAP, pal::bg())
}

/// A tile for each person, which moves when someone comes in or leaves.
fn tiles_of(
    c: Context<'_>,
    people: People,
    rung: People,
    size: (f32, f32),
    gap: f32,
    behind: iced::Color,
) -> Element<'_, Message> {
    let people = people
        .into_iter()
        .map(|p| (p, false))
        .chain(rung.into_iter().map(|p| (p, true)))
        .map(|((user_id, name), rung)| tiles::Tile {
            key: motion::key(&user_id),
            face: tiles::Face {
                image: match picture(c, &user_id) {
                    Some(Preview::Ready(handle)) => Some(handle.clone()),
                    _ => None,
                },
                colour: user_color(&user_id),
                size: face_size(size),
            },
            content: if rung {
                rung_tile(c, &user_id, name, size)
            } else {
                tile(c, user_id, name, size)
            },
        })
        .collect();
    tiles::tiles(people, motion::key(&c.voice.channel_id), gap, behind)
}

/// Someone who has not answered yet: their picture, half hidden.
fn rung_tile<'a>(c: Context<'a>, user_id: &str, name: String, size: (f32, f32)) -> Element<'a, Message> {
    let face = face_size(size);
    let veiled = stack![
        avatar_with(&name, user_id, face, picture(c, user_id)),
        container(space::horizontal())
            .width(face)
            .height(face)
            .style(rounded(
                iced::Color {
                    a: 0.45,
                    ..pal::soft()
                },
                face / 2.0
            )),
    ];
    let body = column![
        veiled,
        text(t("Ringing…", "Squilla…")).size(13).color(pal::yellow())
    ]
    .spacing(8)
    .align_x(iced::Alignment::Center);
    let label = container(name_text(name))
        .padding([3, 7])
        .style(rounded(overlay(), 4.0));
    let content = stack![
        container(body).center(Length::Fill).style(fill(pal::soft())),
        in_the_corner(label)
    ];
    card(content, size, pal::border(), 1.0)
}

/// The name on a tile.
fn name_text<'a>(name: String) -> iced::widget::Text<'a> {
    text(name)
        .size(12)
        .font(SEMIBOLD)
        .shaping(Shaping::Advanced)
        .wrapping(text::Wrapping::None)
}

/// At the bottom left of a tile.
fn in_the_corner<'a>(content: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    container(content)
        .width(Length::Fill)
        .height(Length::Fill)
        .padding(6)
        .align_y(Vertical::Bottom)
        .into()
}

/// The frame of a tile.
fn card<'a>(
    content: impl Into<Element<'a, Message>>,
    size: (f32, f32),
    ring: iced::Color,
    width: f32,
) -> Element<'a, Message> {
    container(content)
        .width(size.0)
        .height(size.1)
        .clip(true)
        .style(move |_| container::Style {
            border: Border {
                color: ring,
                width,
                radius: border::radius(tiles::RADIUS),
            },
            ..Default::default()
        })
        .into()
}

/// Someone's picture, and how big it is in their tile.
fn picture<'a>(c: Context<'a>, user_id: &str) -> Option<&'a Preview> {
    c.store
        .avatar_url(c.voice.guild_id.as_deref(), user_id, super::AVATAR_PX)
        .and_then(|a| c.images.get(&a))
}

fn face_size(tile: (f32, f32)) -> f32 {
    (tile.1 * 0.4).round()
}

/// One person: their webcam (or picture), name, muted marks, LIVE (a click
/// watches them), green border while speaking, their menu on a right click.
fn tile<'a>(c: Context<'a>, user_id: String, name: String, size: (f32, f32)) -> Element<'a, Message> {
    let v = c.voice;
    let flags = c.store.voice_status.get(&user_id).copied().unwrap_or_default();
    let speaking = v.speaking.contains(&user_id);
    // Our own webcam shows as soon as it is on (Discord confirms it later).
    let video_on = flags.video || (c.me == Some(user_id.as_str()) && v.camera.is_some());
    let camera = video_on.then(|| v.cameras.picture_of(&user_id)).flatten();
    let back: Element<'a, Message> = if let Some(slot) = camera {
        VideoView::new(slot).cover().into()
    } else {
        let image = picture(c, &user_id);
        container(avatar_with(&name, &user_id, face_size(size), image))
            .center(Length::Fill)
            .style(fill(pal::soft()))
            .into()
    };
    let mut label = row![name_text(name)].spacing(6).align_y(Vertical::Center);
    if let Some(m) = voice_ui::marks(flags, c.audio.muted_users.contains(&user_id), 13.0) {
        label = label.push(m);
    }
    let stream = (c.store.streaming.contains(&user_id) && !c.watching.watches(&user_id)).then(|| StreamRef {
        guild_id: v.guild_id.clone(),
        channel_id: v.channel_id.clone(),
        user_id: user_id.clone(),
    });
    if let Some(s) = stream {
        label = label.push(stream_ui::live_badge(Message::WatchStreamOf(s)));
    } else if c.watching.watches(&user_id) {
        label = label.push(badge(t("WATCHING", "IN VISIONE"), pal::accent()));
    }
    let name_chip = container(label).padding([3, 7]).style(rounded(overlay(), 4.0));
    let (ring, width) = if speaking {
        (pal::green(), 3.0)
    } else {
        (pal::border(), 1.0)
    };
    let card = card(stack![back, in_the_corner(name_chip)], size, ring, width);
    let guild = v.guild_id.clone();
    super::context::RightClick::new(card, move |at| Message::OpenUserMenu {
        user_id: user_id.clone(),
        guild_id: guild.clone(),
        at,
    })
    .into()
}

/// Someone streaming, not watched: the streams as tiles (their preview,
/// name, "Watch"); a click watches one.
fn streams_grid<'a>(c: Context<'a>, streams: &[StreamRef]) -> Element<'a, Message> {
    let mut grid = row![].spacing(16);
    for s in streams {
        let name = s.streamer_name(c.store);
        let picture = stream_ui::preview_picture(s, c.hover, c.images, BIG_TILE);
        let caption = row![
            badge("LIVE", pal::red()),
            text(name).size(13).font(SEMIBOLD).shaping(Shaping::Advanced),
            space::horizontal(),
            text(t("Watch", "Guarda")).size(12).color(pal::accent()),
        ]
        .spacing(8)
        .align_y(Vertical::Center)
        .width(BIG_TILE.0);
        grid = grid.push(
            button(column![picture, caption].spacing(8))
                .padding(8)
                .on_press(Message::WatchStreamOf(s.clone()))
                .style(card_button(pal::panel())),
        );
    }
    grid.wrap().vertical_spacing(16).into()
}

/// The streams we watch, live and side by side (two per row), and under
/// them the channel's other streams to add. A click on one puts it in
/// focus; each has its sound on or off and ×.
fn watched_stage<'a>(c: Context<'a>, count: usize, streams: &[StreamRef]) -> Element<'a, Message> {
    let others: Vec<StreamRef> = streams
        .iter()
        .filter(|s| !c.watching.watches(&s.user_id))
        .cloned()
        .collect();
    let has_others = !others.is_empty();
    // 16:9 tiles as big as the space allows: one per row for one stream,
    // two per row from two.
    let grid = iced::widget::responsive(move |size| {
        let live: Vec<&WatchUi> = c.watching.iter().collect();
        let per_row = live.len().clamp(1, 2);
        let rows = live.len().div_ceil(per_row).max(1);
        let gap = 10.0;
        let by_width = (size.width - gap * (per_row - 1) as f32) / per_row as f32;
        let by_height = (size.height - gap * (rows - 1) as f32) / rows as f32 * 16.0 / 9.0;
        let width = by_width.min(by_height).max(160.0);
        let tile = (width, width * 9.0 / 16.0);
        let mut grid = column![].spacing(gap);
        for line in live.chunks(per_row) {
            let mut r = row![].spacing(gap);
            for w in line {
                r = r.push(live_tile(c, w, tile));
            }
            grid = grid.push(r);
        }
        container(grid).center(Length::Fill).into()
    });
    let mut content = column![container(grid).width(Length::Fill).height(Length::Fill)].spacing(12);
    if has_others {
        content = content.push(streams_grid(c, &others));
    }
    idle_stage(
        c,
        count,
        container(content)
            .padding([8, 18])
            .width(Length::Fill)
            .height(Length::Fill)
            .into(),
    )
}

/// The buttons over a side-by-side tile (as the mini player's).
const TILE_BUTTON: f32 = 32.0;

/// One watched stream in the side-by-side view.
fn live_tile<'a>(c: Context<'a>, w: &'a WatchUi, size: (f32, f32)) -> Element<'a, Message> {
    let user = w.stream.user_id.clone();
    let name = w.stream.streamer_name(c.store);
    let video = stack![VideoView::new(w.frames.clone()).travels()];
    let video = match super::watch::ended_notice(w, 13) {
        Some(notice) => video.push(notice),
        None => video,
    };
    // The same buttons as the window's and the mini player's.
    let sound = super::watch::stream_sound_button(w, Some(c.voice), TILE_BUTTON);
    let close = voice_ui::control_button(
        &icons::CLOSE,
        Control::On,
        t("Stop watching", "Smetti di guardare").into(),
        Some(Message::StopWatchingOf(user.clone())),
        TILE_BUTTON,
    );
    let caption = container(
        row![
            badge("LIVE", pal::red()),
            text(name).size(13).font(SEMIBOLD).shaping(Shaping::Advanced),
        ]
        .spacing(6)
        .align_y(Vertical::Center),
    )
    .padding([4, 8])
    .style(rounded(overlay(), 4.0));
    let buttons = row![sound, close].spacing(6);
    let tile = stack![
        container(video)
            .width(Length::Fill)
            .height(Length::Fill)
            .style(fill(iced::Color::BLACK)),
        column![row![space::horizontal(), buttons], space::vertical(), caption,]
            .padding(8)
            .width(Length::Fill)
            .height(Length::Fill),
    ];
    iced::widget::mouse_area(
        container(tile)
            .width(size.0)
            .height(size.1)
            .clip(true)
            .style(rounded(iced::Color::BLACK, 8.0)),
    )
    .on_press(Message::FocusStream(Some(user)))
    .into()
}

/// The few people of a private call, in the middle.
fn centred(grid: Element<'_, Message>, people: usize) -> Element<'_, Message> {
    let people = people.max(1) as f32;
    container(container(grid).max_width(people * (BIG_TILE.0 + BIG_GAP) - BIG_GAP))
        .center(Length::Fill)
        .padding([8, 18])
        .into()
}

/// Tiles that may not fit: they scroll.
fn scrolled(content: Element<'_, Message>) -> Element<'_, Message> {
    scrollable(container(content).padding([8, 18]).width(Length::Fill))
        .height(Length::Fill)
        .into()
}

/// The middle without a stream in focus: the channel's name, `content`
/// and the call's controls.
fn idle_stage<'a>(c: Context<'a>, count: usize, content: Element<'a, Message>) -> Element<'a, Message> {
    let v = c.voice;
    let channel = c.store.voice_place(&v.channel_id);
    let (mark, name, people) = if v.guild_id.is_some() {
        (
            None,
            format!("🔊 {channel}"),
            tf!("· {} in the channel", "· {} nel canale", count),
        )
    } else {
        let phone = icons::icon(&icons::PHONE, 16.0, pal::green());
        let ringing = c.store.rung_people(&v.channel_id).len();
        let people = match (count, ringing) {
            (0 | 1, 1..) => t("· waiting for an answer", "· in attesa di risposta").to_string(),
            (_, 0) => tf!("· {} in the call", "· {} nella chiamata", count),
            _ => tf!(
                "· {} in the call, ringing: {}",
                "· {} nella chiamata, squillano: {}",
                count,
                ringing
            ),
        };
        (Some(phone), channel, people)
    };
    let header = row![
        mark,
        text(name).size(15).font(SEMIBOLD).shaping(Shaping::Advanced),
        text(people).size(13).color(pal::muted()),
        space::horizontal(),
        button(text(t("Back to the chat", "Torna alla chat")).size(13))
            .padding([7, 12])
            .on_press(Message::CloseCall)
            .style(ghost),
    ]
    .spacing(8)
    .align_y(Vertical::Center);
    let mut controls = row![].spacing(10).align_y(Vertical::Center);
    if matches!(v.status, voice_ui::Status::Connected(_)) {
        controls = controls
            .push(voice_ui::mic_button(v, c.can_speak, CONTROL))
            .push(voice_ui::sound_button(v, CONTROL))
            .push(voice_ui::camera_button(v, c.can_stream, CONTROL))
            .push(voice_ui::stream_button(c.live, c.can_stream, CONTROL));
    }
    controls = controls.push(voice_ui::hang_up_button(CONTROL));
    column![
        container(header).padding([12, 18]),
        container(content).width(Length::Fill).height(Length::Fill),
        container(controls).center_x(Length::Fill).padding(14),
    ]
    .width(Length::Fill)
    .height(Length::Fill)
    .into()
}

fn badge(label: &str, color: iced::Color) -> Element<'_, Message> {
    container(text(label).size(9).font(BOLD).color(pal::bg()))
        .padding([1, 5])
        .style(rounded(color, 4.0))
        .into()
}

/// The background of the names over the tiles: dark, a little see-through.
fn overlay() -> iced::Color {
    iced::Color::from_rgba(0.08, 0.09, 0.1, 0.75)
}

/// "Open the call" in the voice panel.
pub fn open_button<'a>(size: f32) -> Element<'a, Message> {
    voice_ui::control_button(
        &icons::GRID,
        Control::On,
        t(
            "Open the call (people, webcams, streams)",
            "Apri la chiamata (persone, webcam, dirette)",
        )
        .into(),
        Some(Message::OpenCall),
        size,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cameras_give_one_slot_per_person_up_to_a_limit() {
        let cams = Cameras::default();
        let sinks = cams.sinks();
        assert!(sinks("1").is_some());
        assert!(sinks("1").is_some());
        assert_eq!(cams.0.lock().unwrap().len(), 1);
        // No picture yet: nothing to draw.
        assert!(cams.picture_of("1").is_none());
        for i in 2..=MAX_CAMERAS {
            assert!(sinks(&i.to_string()).is_some());
        }
        assert!(sinks("over").is_none());
        cams.keep_only(|u| u == "1");
        assert_eq!(cams.0.lock().unwrap().len(), 1);
    }

    #[test]
    fn a_decoded_picture_shows() {
        let cams = Cameras::default();
        let mut sink = cams.sinks()("7").unwrap();
        sink(crate::video::Picture {
            width: 2,
            height: 2,
            rgba: vec![0; 16],
        });
        assert!(cams.picture_of("7").is_some());
    }
}
