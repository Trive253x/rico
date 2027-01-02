//! Watching a Go Live stream.
//!
//! Discord only lets you watch a stream from inside its voice channel, so
//! "Watch" first joins it (microphone off), then:
//!
//! 1. op 20 on the gateway with the stream key;
//! 2. `STREAM_CREATE` (the stream's voice server ID) and
//!    `STREAM_SERVER_UPDATE` (endpoint and token);
//! 3. a second voice connection to that server with video
//!    ([`crate::discord::voice::run_with_video`]); the decoded pictures land
//!    in a [`FrameSlot`] that the [`VideoView`] widget draws.
//!
//! Stopping sends op 19 and closes the second connection; we stay in the
//! voice channel.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};

use iced::advanced::image as core_image;
use iced::advanced::layout::{self, Layout};
use iced::advanced::widget::{tree, Tree};
use iced::advanced::{renderer, Clipboard, Shell, Widget};
use iced::alignment::Vertical;
use iced::widget::image::{self as img, FilterMethod};
use iced::widget::svg;
use iced::widget::text::Shaping;
use iced::widget::{column, container, mouse_area, opaque, row, rule, slider, space, stack, text};
use iced::{border, mouse, window, Border, ContentFit, Element, Event, Length, Rectangle, Rotation, Size};

use super::flight;
use super::icons::{self, icon};
use super::motion::{self, button, Tween};
use super::stream::{self as stream_ui, StreamRef};
use super::style::*;
use super::voice::{self as voice_ui, control_button, VoiceUi};
use super::{avatar_with, Message, Preview};
use crate::discord::voice::{VoiceHandle, VoiceServer, VoiceStats, MAX_VOLUME};
use crate::i18n::t;
use crate::store::Store;
use crate::video::decoder::Sink;
use crate::video::Picture;

/// How often the video widget looks for a new picture (about 30 per second).
const POLL: Duration = Duration::from_millis(33);
/// Without a new picture for this many looks (about a second: a still
/// screen share, a paused stream) the widget looks less often, so the
/// window is not redrawn 30 times a second for nothing...
const IDLE_POLLS: u32 = 30;
/// ...but every this often, back to [`POLL`] as soon as a picture comes.
const SLOW_POLL: Duration = Duration::from_millis(100);
/// A view shown until this long ago has just been replaced by another one.
const JUST_NOW: Duration = Duration::from_millis(500);
/// While the controls show, the mouse is listened to again this long after
/// its last move (not at every move: each one rebuilds the window).
const MOVE_RESAMPLE: Duration = Duration::from_millis(1000);
/// Two clicks on the video closer than this: full screen.
pub const DOUBLE_CLICK: Duration = Duration::from_millis(400);
/// Without moving the mouse for this long, the controls and the cards over
/// the video go away (they come back with the mouse).
pub const OVERLAY_IDLE: Duration = Duration::from_millis(2500);

/// How long an ended stream stays on screen with why it ended, before it
/// closes by itself (as in Discord).
pub const ENDED_SHOWN: Duration = Duration::from_secs(5);
/// The mini player: the stream in a small window over the rest of Rico.
const MINI_WIDTH: f32 = 400.0;
const MINI_HEIGHT: f32 = 225.0;
/// The other streams of the channel shown over the video (the rest: "+N").
pub const MAX_OTHER_STREAMS: usize = 4;
/// Their small preview.
const OTHER_PREVIEW: (f32, f32) = (192.0, 108.0);

/// The other streams in the watched stream's voice channel, in the order of
/// its people.
pub fn other_streams(w: &WatchUi, store: &Store) -> Vec<StreamRef> {
    let s = &w.stream;
    super::call::channel_streams(store, s.guild_id.as_deref(), &s.channel_id)
        .into_iter()
        .filter(|o| o.user_id != s.user_id)
        .collect()
}

/// The latest decoded picture, shared between the decoder thread and the widget.
#[derive(Default)]
pub struct FrameSlot {
    picture: Mutex<Option<(img::Handle, u32, u32)>>,
    /// Changes at every new picture.
    seq: AtomicU64,
    /// Where it was last drawn in the window, and when: the next view of the
    /// same stream (the mini player, the big one) starts from there.
    shown: Mutex<Option<(Rectangle, Instant)>>,
}

impl FrameSlot {
    /// Where the decoder thread puts its pictures.
    pub fn sink(self: &Arc<Self>) -> Sink {
        let slot = Arc::downgrade(self);
        Box::new(move |p: Picture| {
            let Some(slot) = slot.upgrade() else { return };
            let handle = img::Handle::from_rgba(p.width, p.height, p.rgba);
            if let Ok(mut current) = slot.picture.lock() {
                *current = Some((handle, p.width, p.height));
            }
            slot.seq.fetch_add(1, Ordering::Release);
        })
    }

    fn latest(&self) -> Option<(img::Handle, u32, u32)> {
        self.picture.lock().ok().and_then(|p| p.clone())
    }

    /// Where a view that has just gone away was showing it.
    fn shown_until_now(&self, now: Instant) -> Option<Rectangle> {
        let (at, when) = (*self.shown.lock().ok()?)?;
        (now.saturating_duration_since(when) < JUST_NOW).then_some(at)
    }

    pub fn size(&self) -> Option<(u32, u32)> {
        self.latest().map(|(_, w, h)| (w, h))
    }

    pub fn has_picture(&self) -> bool {
        self.seq.load(Ordering::Acquire) > 0
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Status {
    /// Joining the voice channel first.
    JoiningVoice,
    /// Op 20 sent, waiting for Discord.
    Asking,
    Connecting,
    Watching,
    Ended(String),
}

pub struct WatchUi {
    pub stream: StreamRef,
    pub key: String,
    pub status: Status,
    /// Op 20 already sent.
    pub asked: bool,
    pub rtc_server_id: Option<String>,
    /// (endpoint, token) from `STREAM_SERVER_UPDATE`.
    pub server: Option<(String, String)>,
    /// Changes when a new server arrives: restarts the connection.
    pub attempt: u64,
    pub handle: Option<VoiceHandle>,
    pub stats: VoiceStats,
    pub frames: Arc<FrameSlot>,
    pub demo: bool,
    /// Volume of the stream's sound, 0.0 to [`MAX_VOLUME`].
    pub volume: f32,
    /// The stream's sound is muted (the volume is kept for when it comes back).
    pub muted: bool,
    /// The mouse is over the controls: they stay.
    pub controls_shown: bool,
    /// Last click on the video, to tell a double click.
    pub last_click: Option<Instant>,
    /// The cards and controls over the video are shown (the mouse moved
    /// lately).
    pub overlays: bool,
    /// When the mouse last moved over the video.
    pub last_move: Option<Instant>,
    /// Shown as the mini player, in a corner over the rest of Rico.
    pub minimized: bool,
    /// The mouse's moves over the video are listened to (see
    /// [`MOVE_RESAMPLE`]).
    pub track_moves: bool,
    /// When it ended (see [`ENDED_SHOWN`]).
    pub ended_at: Option<Instant>,
}

/// Most streams watched at once: each one is a connection and a decoder.
pub const MAX_WATCHED: usize = 4;

/// The streams being watched, side by side or one in focus (big, the
/// others small); each with its own connection, sound and volume.
#[derive(Default)]
pub struct Watching {
    list: Vec<WatchUi>,
    /// Who streams the one in focus; none: all side by side.
    focus: Option<String>,
}

impl Watching {
    pub fn is_empty(&self) -> bool {
        self.list.is_empty()
    }

    pub fn len(&self) -> usize {
        self.list.len()
    }

    pub fn iter(&self) -> impl Iterator<Item = &WatchUi> {
        self.list.iter()
    }

    pub fn iter_mut(&mut self) -> impl Iterator<Item = &mut WatchUi> {
        self.list.iter_mut()
    }

    /// Where whoever streams it is in the list.
    fn index_of(&self, user_id: &str) -> Option<usize> {
        self.list.iter().position(|w| w.stream.user_id == user_id)
    }

    /// The one in focus, if any.
    pub fn focused(&self) -> Option<&WatchUi> {
        self.of(self.focus.as_deref()?)
    }

    /// The one shown big: in focus, or the only one (two or more without
    /// a focus play side by side).
    pub fn big(&self) -> Option<&WatchUi> {
        self.focused()
            .or_else(|| self.list.first().filter(|_| self.list.len() == 1))
            .filter(|w| !w.minimized)
    }

    /// The one the controls act on: in focus, else the first.
    pub fn current(&self) -> Option<&WatchUi> {
        self.focused().or_else(|| self.list.first())
    }

    pub fn current_mut(&mut self) -> Option<&mut WatchUi> {
        let i = self.focus.as_deref().and_then(|u| self.index_of(u)).unwrap_or(0);
        self.list.get_mut(i)
    }

    /// Whoever streams it.
    pub fn of(&self, user_id: &str) -> Option<&WatchUi> {
        self.list.get(self.index_of(user_id)?)
    }

    pub fn of_mut(&mut self, user_id: &str) -> Option<&mut WatchUi> {
        let i = self.index_of(user_id)?;
        self.list.get_mut(i)
    }

    /// By Discord's stream key (gateway events).
    pub fn by_key_mut(&mut self, key: &str) -> Option<&mut WatchUi> {
        self.list.iter_mut().find(|w| w.key == key)
    }

    pub fn watches(&self, user_id: &str) -> bool {
        self.of(user_id).is_some()
    }

    /// Another stream, side by side with the others; `false` (not added)
    /// at [`MAX_WATCHED`].
    pub fn add(&mut self, w: WatchUi) -> bool {
        if self.list.len() >= MAX_WATCHED {
            return false;
        }
        // From the mini player: back big, with the new one.
        self.set_minimized(false);
        self.list.push(w);
        true
    }

    pub fn remove(&mut self, user_id: &str) -> Option<WatchUi> {
        let i = self.index_of(user_id)?;
        if self.focus.as_deref() == Some(user_id) {
            self.focus = None;
        }
        Some(self.list.remove(i))
    }

    /// Some stream has ended and waits to close by itself.
    pub fn any_ended(&self) -> bool {
        self.list.iter().any(|w| w.ended_at.is_some())
    }

    /// Some stream is being watched: not only ended ones.
    pub fn any_live(&self) -> bool {
        self.list.iter().any(|w| w.ended_at.is_none())
    }

    /// The streams that ended long enough ago, taken out.
    pub fn take_ended(&mut self, now: Instant) -> Vec<WatchUi> {
        let users: Vec<String> = self
            .list
            .iter()
            .filter(|w| w.ended_before(now))
            .map(|w| w.stream.user_id.clone())
            .collect();
        users.iter().filter_map(|u| self.remove(u)).collect()
    }

    pub fn take_all(&mut self) -> Vec<WatchUi> {
        self.focus = None;
        std::mem::take(&mut self.list)
    }

    /// One stream big (the others small), or `None`: all side by side.
    pub fn set_focus(&mut self, user_id: Option<&str>) {
        self.focus = user_id.filter(|u| self.watches(u)).map(str::to_string);
    }

    /// In the mini player (only the current one shows there).
    pub fn minimized(&self) -> bool {
        self.list.first().is_some_and(|w| w.minimized)
    }

    pub fn set_minimized(&mut self, on: bool) {
        for w in &mut self.list {
            w.minimized = on;
            if on {
                w.controls_shown = false;
            }
        }
    }
}

impl WatchUi {
    pub fn new(stream: StreamRef, key: String, demo: bool, volume: f32) -> Self {
        Self {
            stream,
            key,
            status: Status::JoiningVoice,
            asked: false,
            rtc_server_id: None,
            server: None,
            attempt: 0,
            handle: None,
            stats: VoiceStats::default(),
            frames: Arc::new(FrameSlot::default()),
            demo,
            volume: volume.clamp(0.0, MAX_VOLUME),
            muted: false,
            controls_shown: false,
            last_click: None,
            overlays: true,
            last_move: Some(Instant::now()),
            minimized: false,
            track_moves: false,
            ended_at: None,
        }
    }

    /// It ended, for `reason`: no more connection; shown with the reason
    /// for [`ENDED_SHOWN`], then closed.
    pub fn end(&mut self, reason: String, now: Instant) {
        self.status = Status::Ended(reason);
        self.server = None;
        self.handle = None;
        self.ended_at = Some(now);
    }

    /// Ended long enough ago to close by itself.
    pub fn ended_before(&self, now: Instant) -> bool {
        self.ended_at
            .is_some_and(|t| now.duration_since(t) >= ENDED_SHOWN)
    }

    /// The cards and controls over the video are on screen: while the mouse
    /// moves or is over the controls, and always until the picture comes.
    pub fn overlays_visible(&self) -> bool {
        self.overlays || self.controls_shown || self.status != Status::Watching || !self.frames.has_picture()
    }

    /// The mouse moved over the video: the controls come back.
    pub fn mouse_moved(&mut self, now: Instant) {
        self.overlays = true;
        self.last_move = Some(now);
        self.track_moves = false;
    }

    /// Checked by a timer while the controls are shown: they go away after
    /// [`OVERLAY_IDLE`] without moving the mouse (not while it is over them).
    pub fn hide_if_idle(&mut self, now: Instant) {
        let still = self.last_move.map_or(Duration::MAX, |t| now.duration_since(t));
        if still >= MOVE_RESAMPLE {
            self.track_moves = true;
        }
        if !self.controls_shown && still >= OVERLAY_IDLE {
            self.overlays = false;
            self.track_moves = true;
        }
    }

    /// The timer that hides the controls is needed: they are shown, the
    /// mouse is not over them, and the stream is not in the mini player.
    pub fn needs_idle_timer(&self) -> bool {
        !self.minimized && self.overlays && !self.controls_shown
    }

    /// The volume the stream connection plays at.
    pub fn effective_volume(&self) -> f32 {
        if self.muted {
            0.0
        } else {
            self.volume
        }
    }

    /// Its sound muted or back.
    pub fn toggle_muted(&mut self) {
        self.muted = !self.muted;
        self.apply_volume();
    }

    /// Sends the volume to the stream connection (if it is there yet).
    pub fn apply_volume(&self) {
        if let Some(h) = &self.handle {
            h.set_volume(self.effective_volume());
        }
    }

    /// Changes the volume by `steps` of 10%, unmuting.
    pub fn step_volume(&mut self, steps: i32) {
        self.set_volume(self.volume + steps as f32 * 0.1);
    }

    pub fn set_volume(&mut self, volume: f32) {
        self.volume = ((volume * 20.0).round() / 20.0).clamp(0.0, MAX_VOLUME);
        self.muted = false;
        self.apply_volume();
    }

    /// Everything needed for the stream connection, once it is all there.
    pub fn server_info(&self, user_id: &str, session_id: Option<&str>) -> Option<VoiceServer> {
        if matches!(self.status, Status::Ended(_)) || self.demo {
            return None;
        }
        let (endpoint, token) = self.server.clone()?;
        Some(VoiceServer {
            endpoint,
            token,
            guild_id: self.stream.guild_id.clone(),
            channel_id: self.stream.channel_id.clone(),
            session_id: session_id?.to_string(),
            user_id: user_id.to_string(),
            stream: Some(self.rtc_server_id.clone()?),
        })
    }
}

/// How the stream window is laid out.
#[derive(Debug, Clone, Copy)]
pub struct WindowLayout {
    /// The window is full screen (the same view, without the window frame).
    pub fullscreen: bool,
    /// The people of the channel on the left.
    pub members: bool,
    /// We may speak, and turn our webcam on, in the call.
    pub can_speak: bool,
    pub can_video: bool,
    /// How many streams we watch (two or more: "side by side" is offered).
    pub watched: usize,
}

/// The stream window, "theatre" style: the video fills the window; over it,
/// who is streaming (top left), the channel's people and how the stream is
/// going (top right) and the controls floating at the bottom (microphone,
/// sound, stream volume, people, mini player, full screen, stop watching,
/// leave the channel). The cards and controls go away when the mouse stays
/// still and come back when it moves. The people of the channel can also
/// be shown in a column on the left.
/// `voice`: our voice channel connection; `can_speak`: we may talk there.
pub fn stage<'a>(
    w: &'a WatchUi,
    watching: &'a Watching,
    store: &'a Store,
    voice: Option<&'a VoiceUi>,
    images: &'a HashMap<String, Preview>,
    hover: &'a HashMap<String, stream_ui::HoverPreview>,
    layout: WindowLayout,
) -> Element<'a, Message> {
    let video = mouse_area(
        container(VideoView::new(w.frames.clone()).travels())
            .width(Length::Fill)
            .height(Length::Fill)
            .style(fill(iced::Color::BLACK)),
    )
    .on_press(Message::VideoPressed);
    // Moves are listened to only when they change something (see
    // `track_moves`): otherwise each one would rebuild the window.
    let video = if w.track_moves {
        video.on_move(|_| Message::WatchMouseMoved)
    } else {
        video
    };

    let mut stage = stack![video];
    if let Some(notice) = ended_notice(w, 15) {
        stage = stage.push(notice);
    }
    if w.overlays_visible() {
        let controls = mouse_area(controls(w, voice, layout))
            .on_enter(Message::WatchControls(true))
            .on_exit(Message::WatchControls(false));
        let mut right = column![channel_card(w, store, images)]
            .spacing(10)
            .align_x(iced::alignment::Horizontal::Right);
        if let Some(others) = others_strip(w, watching, store, images, hover) {
            right = right.push(others);
        }
        stage = stage.push(
            column![
                row![who_card(w, store, images), space::horizontal(), right].align_y(Vertical::Top),
                space::vertical(),
                row![space::horizontal(), controls, space::horizontal()],
            ]
            .padding(20)
            .width(Length::Fill)
            .height(Length::Fill),
        );
    }

    container(stage).width(Length::Fill).height(Length::Fill).into()
}

/// Why the stream ended, over its last picture, until it closes by itself
/// (window, mini player and side-by-side tiles alike).
pub fn ended_notice<'a>(w: &WatchUi, size: u32) -> Option<Element<'a, Message>> {
    let Status::Ended(reason) = &w.status else {
        return None;
    };
    let notice = container(
        text(reason.clone())
            .size(size)
            .font(SEMIBOLD)
            .shaping(Shaping::Advanced),
    )
    .padding([8, 14])
    .style(rounded(overlay_bg(), 10.0));
    Some(container(notice).center(Length::Fill).into())
}

/// What the stream is doing, for the cards: the connection steps, then the
/// picture size and counts.
fn state_line(w: &WatchUi) -> String {
    match &w.status {
        Status::JoiningVoice => t("Joining the voice channel…", "Ingresso nel canale vocale…").to_string(),
        Status::Asking => t(
            "Asking Discord for the stream…",
            "Richiesta della diretta a Discord…",
        )
        .to_string(),
        Status::Connecting => t("Connecting to the stream…", "Connessione alla diretta…").to_string(),
        Status::Watching if !w.frames.has_picture() => t(
            "Waiting for the first picture…",
            "In attesa della prima immagine…",
        )
        .to_string(),
        Status::Watching => match w.frames.size() {
            Some((width, height)) => tf!(
                "{width}×{height} · {} pictures · {} dropped",
                "{width}×{height} · {} immagini · {} scartate",
                w.stats.video_frames,
                w.stats.video_dropped
            ),
            None => String::new(),
        },
        Status::Ended(reason) => reason.clone(),
    }
}

fn live_badge<'a>(w: &WatchUi, size: u32) -> Element<'a, Message> {
    container(text("LIVE").size(size).font(BOLD).color(pal::bg()))
        .padding([1, 5])
        .style(rounded(
            if w.status == Status::Watching {
                pal::red()
            } else {
                pal::muted()
            },
            4.0,
        ))
        .into()
}

/// Card over the video: who is streaming and where.
fn who_card<'a>(
    w: &'a WatchUi,
    store: &'a Store,
    images: &'a HashMap<String, Preview>,
) -> Element<'a, Message> {
    let s = &w.stream;
    let name = w.stream.streamer_name(store);
    let image = store
        .avatar_url(s.guild_id.as_deref(), &s.user_id, super::AVATAR_PX)
        .and_then(|a| images.get(&a));
    container(
        row![
            avatar_with(&name, &s.user_id, 34.0, image),
            column![
                row![
                    text(name.clone()).size(15).font(BOLD).shaping(Shaping::Advanced),
                    live_badge(w, 10)
                ]
                .spacing(8)
                .align_y(Vertical::Center),
                text(tf!(
                    "in 🔊 {}",
                    "in 🔊 {}",
                    store.voice_place(&w.stream.channel_id)
                ))
                .size(12)
                .color(pal::muted())
                .shaping(Shaping::Advanced),
            ]
            .spacing(2),
        ]
        .spacing(10)
        .align_y(Vertical::Center),
    )
    .padding([8, 14])
    .style(rounded(overlay_bg(), 10.0))
    .into()
}

/// Card over the video: the channel's people (small faces) and how the
/// stream is going.
fn channel_card<'a>(
    w: &'a WatchUi,
    store: &'a Store,
    images: &'a HashMap<String, Preview>,
) -> Element<'a, Message> {
    let s = &w.stream;
    let people = store.voice_members(&s.channel_id);
    let mut faces = row![].spacing(-6.0_f32);
    for (user_id, name) in people.iter().take(5) {
        let image = store
            .avatar_url(s.guild_id.as_deref(), user_id, super::AVATAR_PX)
            .and_then(|a| images.get(&a));
        faces = faces.push(avatar_with(name, user_id, 24.0, image));
    }
    container(
        row![
            faces,
            text(tf!("{} in the channel", "{} nel canale", people.len()))
                .size(12)
                .shaping(Shaping::Advanced),
            container(rule::vertical(1)).height(16),
            text(state_line(w))
                .size(12)
                .color(pal::muted())
                .shaping(Shaping::Advanced),
        ]
        .spacing(10)
        .align_y(Vertical::Center),
    )
    .padding([8, 12])
    .style(rounded(overlay_bg(), 10.0))
    .into()
}

/// The other streams of the channel, over the right of the video: their
/// preview (Discord's still picture, refreshed every minute), LIVE and
/// name; a click watches that one instead. `None` with no other stream.
fn others_strip<'a>(
    w: &'a WatchUi,
    watching: &'a Watching,
    store: &'a Store,
    images: &'a HashMap<String, Preview>,
    hover: &'a HashMap<String, stream_ui::HoverPreview>,
) -> Option<Element<'a, Message>> {
    let others = other_streams(w, store);
    if others.is_empty() {
        return None;
    }
    let mut col = column![text(tf!(
        "Other streams in the channel ({})",
        "Altre dirette nel canale ({})",
        others.len()
    ))
    .size(11)
    .font(BOLD)
    .color(pal::muted())]
    .spacing(8)
    .align_x(iced::alignment::Horizontal::Right);
    for other in others.iter().take(MAX_OTHER_STREAMS) {
        let name = other.streamer_name(store);
        // Also watched: live, and a click puts it in focus.
        let live = watching.of(&other.user_id);
        let picture: Element<'a, Message> = match live {
            Some(o) => container(VideoView::new(o.frames.clone()).cover())
                .width(OTHER_PREVIEW.0)
                .height(OTHER_PREVIEW.1)
                .clip(true)
                .into(),
            None => stream_ui::preview_picture(other, hover, images, OTHER_PREVIEW),
        };
        let press = match live {
            Some(o) => Message::FocusStream(Some(o.stream.user_id.clone())),
            None => Message::WatchStreamOf(other.clone()),
        };
        let card = column![
            picture,
            row![
                container(text("LIVE").size(9).font(BOLD).color(pal::bg()))
                    .padding([1, 5])
                    .style(rounded(pal::red(), 4.0)),
                text(name)
                    .size(12)
                    .font(SEMIBOLD)
                    .shaping(Shaping::Advanced)
                    .wrapping(text::Wrapping::None),
            ]
            .spacing(6)
            .align_y(Vertical::Center),
        ]
        .spacing(6);
        col = col.push(
            button(card)
                .padding(6)
                .on_press(press)
                .style(card_button(iced::Color::TRANSPARENT)),
        );
    }
    if others.len() > MAX_OTHER_STREAMS {
        col = col.push(
            text(tf!(
                "+{} more (people button)",
                "+{} altre (pulsante persone)",
                others.len() - MAX_OTHER_STREAMS
            ))
            .size(11)
            .color(pal::muted()),
        );
    }
    Some(
        container(col)
            .padding(8)
            .style(rounded(overlay_bg(), 10.0))
            .into(),
    )
}

/// The background of the cards over the video: the panel colour, a little
/// see-through.
fn overlay_bg() -> iced::Color {
    iced::Color {
        a: 0.9,
        ..pal::panel()
    }
}

/// The mini player: the stream in a small window in the bottom-right corner,
/// over the rest of Rico (chat, channels), so watching goes on while doing
/// something else. A click on the video makes it big again; × stops watching.
pub fn mini_view<'a>(
    w: &'a WatchUi,
    store: &'a Store,
    voice: Option<&'a VoiceUi>,
    can_speak: bool,
) -> Element<'a, Message> {
    const SMALL: f32 = 32.0;
    let corner = row![
        control_button(
            &icons::FULLSCREEN,
            Control::On,
            t("Make it big again", "Ingrandisci").into(),
            Some(Message::ExpandStream),
            SMALL,
        ),
        control_button(
            &icons::CLOSE,
            Control::On,
            t("Stop watching", "Smetti di guardare").into(),
            Some(Message::StopWatching),
            SMALL,
        ),
    ]
    .spacing(6);
    let video = stack![mouse_area(
        container(VideoView::new(w.frames.clone()).travels())
            .width(Length::Fill)
            .height(Length::Fill)
            .style(fill(iced::Color::BLACK)),
    )
    .on_press(Message::ExpandStream),];
    let video = match ended_notice(w, 13) {
        Some(notice) => video.push(notice),
        None => video,
    }
    .push(column![row![space::horizontal(), corner]].padding(8));
    let mut bar = row![
        live_badge(w, 9),
        text(w.stream.streamer_name(store))
            .size(13)
            .font(SEMIBOLD)
            .shaping(Shaping::Advanced)
            .wrapping(text::Wrapping::None),
        text(tf!("in {}", "in {}", store.voice_place(&w.stream.channel_id)))
            .size(12)
            .color(pal::muted())
            .shaping(Shaping::Advanced)
            .wrapping(text::Wrapping::None),
        space::horizontal(),
    ]
    .spacing(8)
    .align_y(Vertical::Center);
    // Other streams in the channel: a hint, a click opens the big view
    // where they are.
    let others = other_streams(w, store).len();
    if others > 0 {
        bar = bar.push(
            button(
                text(tf!("+{others} live", "+{others} live"))
                    .size(11)
                    .font(SEMIBOLD),
            )
            .padding([3, 8])
            .on_press(Message::ExpandStream)
            .style(ghost),
        );
    }
    bar = bar.push(stream_sound_button(w, voice, SMALL));
    if let Some(v) = voice {
        bar = bar.push(voice_ui::mic_button(v, can_speak, SMALL));
    }
    let player = column![
        container(video).width(MINI_WIDTH).height(MINI_HEIGHT),
        container(bar).padding([8, 10]).width(MINI_WIDTH),
    ];
    let framed = container(player)
        .width(MINI_WIDTH)
        .clip(true)
        .style(|_| container::Style {
            background: Some(pal::panel().into()),
            border: Border {
                color: pal::border(),
                width: 1.0,
                radius: border::radius(12.0),
            },
            ..Default::default()
        });
    // In the corner, above the message field and the status bar; the rest
    // of the window stays usable.
    column![space::vertical(), row![space::horizontal(), opaque(framed)]]
        .padding(iced::Padding {
            top: 0.0,
            right: 20.0,
            bottom: 100.0,
            left: 0.0,
        })
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
}

const CONTROL: f32 = 40.0;

/// A watched stream's sound: on or muted (off when the whole call's sound
/// is off). The same button in the window, the mini player and the
/// side-by-side tiles.
pub fn stream_sound_button<'a>(w: &WatchUi, voice: Option<&VoiceUi>, size: f32) -> Element<'a, Message> {
    let (image, kind, tip, press) = sound_control(w, voice);
    control_button(image, kind, tip.into(), press, size)
}

/// What [`stream_sound_button`] shows: icon, look, tip and its click (none
/// while deafened: the whole call's sound decides).
fn sound_control(
    w: &WatchUi,
    voice: Option<&VoiceUi>,
) -> (
    &'static LazyLock<svg::Handle>,
    Control,
    &'static str,
    Option<Message>,
) {
    let deafened = voice.is_some_and(|v| v.deafened);
    let press = (!deafened).then(|| Message::ToggleStreamSound(w.stream.user_id.clone()));
    if deafened {
        let tip = t(
            "Sound is off for the whole call",
            "L'audio è disattivato per tutta la chiamata",
        );
        return (&icons::VOLUME_OFF, Control::Off, tip, press);
    }
    if w.muted || w.volume == 0.0 {
        let tip = t(
            "Stream muted: click to hear it",
            "Diretta muta: clic per sentirla",
        );
        return (&icons::VOLUME_OFF, Control::Off, tip, press);
    }
    let image = if w.volume < 0.5 {
        &icons::VOLUME_LOW
    } else {
        &icons::VOLUME
    };
    let tip = t("Click to mute the stream", "Clic per silenziare la diretta");
    (image, Control::On, tip, press)
}

/// The controls floating over the bottom of the video.
fn controls<'a>(w: &'a WatchUi, voice: Option<&'a VoiceUi>, layout: WindowLayout) -> Element<'a, Message> {
    let WindowLayout {
        fullscreen,
        members: members_shown,
        can_speak,
        can_video,
        watched,
    } = layout;
    let separator = || container(rule::vertical(1)).height(28);
    let mut bar = row![].spacing(8).align_y(Vertical::Center);
    if let Some(v) = voice {
        bar = bar.push(voice_ui::mic_button(v, can_speak, CONTROL));
        bar = bar.push(voice_ui::sound_button(v, CONTROL));
        bar = bar.push(voice_ui::camera_button(v, can_video, CONTROL));
        bar = bar.push(separator());
    }

    // Stream volume: speaker (mute), slider, percentage.
    let percent = (w.volume * 100.0).round() as u32;
    let shown = if w.muted { 0.0 } else { w.volume * 100.0 };
    let volume_slider = slider(0.0..=MAX_VOLUME * 100.0, shown, Message::StreamVolume)
        .step(5.0_f32)
        .width(120);
    let level = text(if w.muted {
        t("muted", "muto").to_string()
    } else {
        format!("{percent}%")
    })
    .size(12)
    .width(40)
    .color(if percent > 100 && !w.muted {
        pal::yellow()
    } else {
        pal::muted()
    });
    bar = bar.push(stream_sound_button(w, voice, CONTROL));
    bar = bar.push(tooltip_hint(
        volume_slider.into(),
        t(
            "Stream volume (↑ ↓ to change it, up to 200%)",
            "Volume della diretta (↑ ↓ per cambiarlo, fino al 200%)",
        ),
    ));
    bar = bar.push(level);
    bar = bar.push(separator());

    bar = bar.push(control_button(
        &icons::PEOPLE,
        Control::On,
        if members_shown {
            t("Hide the people of the channel", "Nascondi le persone del canale")
        } else {
            t("Show the people of the channel", "Mostra le persone del canale")
        }
        .into(),
        Some(Message::ToggleWatchMembers),
        CONTROL,
    ));
    if watched > 1 {
        bar = bar.push(control_button(
            &icons::GRID,
            Control::On,
            t(
                "All the streams you watch side by side",
                "Tutte le dirette che guardi affiancate",
            )
            .into(),
            Some(Message::FocusStream(None)),
            CONTROL,
        ));
    }
    bar = bar.push(control_button(
        &icons::MINI_PLAYER,
        Control::On,
        t(
            "Mini player: keep watching in a corner (Esc)",
            "Mini player: continua a guardare in un angolo (Esc)",
        )
        .into(),
        Some(Message::MinimizeStream),
        CONTROL,
    ));
    bar = bar.push(control_button(
        if fullscreen {
            &icons::FULLSCREEN_EXIT
        } else {
            &icons::FULLSCREEN
        },
        Control::On,
        if fullscreen {
            t(
                "Leave full screen (F11 or Esc)",
                "Esci dallo schermo intero (F11 o Esc)",
            )
        } else {
            t(
                "Full screen (F11 or double click)",
                "Schermo intero (F11 o doppio clic)",
            )
        }
        .into(),
        Some(Message::ToggleFullscreen),
        CONTROL,
    ));
    // Stop watching: the main way out, with its words.
    let stop = button(
        row![
            icon(&icons::EXIT, 18.0, pal::bg()),
            text(t("Stop watching", "Smetti di guardare"))
                .size(13)
                .font(SEMIBOLD),
        ]
        .spacing(8)
        .align_y(Vertical::Center),
    )
    .padding([10, 16])
    .on_press(Message::StopWatching)
    .style(control(Control::Leave));
    bar = bar.push(stop);
    if voice.is_some() {
        bar = bar.push(voice_ui::hang_up_button(CONTROL));
    }

    container(bar)
        .padding([8, 10])
        .style(|_| container::Style {
            background: Some(overlay_bg().into()),
            border: Border {
                color: pal::border(),
                width: 1.0,
                radius: border::radius(28.0),
            },
            ..Default::default()
        })
        .into()
}

fn tooltip_hint<'a>(content: Element<'a, Message>, tip: &str) -> Element<'a, Message> {
    iced::widget::tooltip(
        content,
        container(text(tip.to_string()).size(11).shaping(Shaping::Advanced))
            .padding([4, 8])
            .style(super::style::tooltip),
        iced::widget::tooltip::Position::Top,
    )
    .gap(6)
    .into()
}

/// Draws the latest picture of a [`FrameSlot`], fitted to its space. While
/// on screen it looks for a new picture about 30 times a second (a redraw,
/// never a rebuild of the interface).
pub struct VideoView {
    frames: Arc<FrameSlot>,
    fit: ContentFit,
    travels: bool,
}

impl VideoView {
    pub fn new(frames: Arc<FrameSlot>) -> Self {
        Self {
            frames,
            fit: ContentFit::Contain,
            travels: false,
        }
    }

    /// Starts from where the previous view of the stream was, shrinking or
    /// growing to its place. Not inside a list that scrolls.
    pub fn travels(mut self) -> Self {
        self.travels = true;
        self
    }

    /// Fills its space, cutting the edges (a webcam in its tile).
    pub fn cover(mut self) -> Self {
        self.fit = ContentFit::Cover;
        self
    }
}

/// How many times the video's state was rebuilt while showing a stream.
static VIEW_RESETS: AtomicU64 = AtomicU64::new(0);

struct ViewState {
    seq: u64,
    /// Looks in a row without a new picture.
    idle_polls: u32,
    picture: Option<img::Handle>,
    /// Keeps the shown picture in the GPU memory: with it iced draws the
    /// picture in the next frame for sure.
    allocation: Option<core_image::Allocation>,
    /// Where the previous view was, and how far from there (0 to 1).
    from: Option<Rectangle>,
    out: Tween<f32>,
    /// The time of the first frame and of the last one.
    first: Option<Instant>,
    now: Option<Instant>,
}

impl ViewState {
    /// Where the picture is now, on its way to `place`; `None` once there.
    fn travelling(&self, place: Rectangle) -> Option<Rectangle> {
        let k = self.out.value(self.now?, motion::number);
        self.from
            .filter(|_| k < 1.0)
            .map(|from| flight::between(from, place, k))
    }
}

/// When to look for a picture again: often while pictures come, less
/// after about a second without one.
pub(super) fn next_poll(idle_polls: u32) -> Duration {
    if idle_polls >= IDLE_POLLS {
        SLOW_POLL
    } else {
        POLL
    }
}

impl<Message, Theme, Renderer> Widget<Message, Theme, Renderer> for VideoView
where
    Renderer: core_image::Renderer<Handle = img::Handle>,
{
    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Fill)
    }

    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<ViewState>()
    }

    fn state(&self) -> tree::State {
        // A new state while a stream is already showing means iced rebuilt
        // this part of the window: counted in the log (powers of two only).
        if self.frames.has_picture() {
            let n = VIEW_RESETS.fetch_add(1, Ordering::Relaxed) + 1;
            if n.is_power_of_two() {
                tracing::info!("stream video: view rebuilt {n} times");
            }
        }
        // Starts from the latest picture: never black while it waits for the next.
        let picture = self.frames.latest().map(|(h, _, _)| h);
        tree::State::new(ViewState {
            seq: self.frames.seq.load(Ordering::Acquire),
            idle_polls: 0,
            picture,
            allocation: None,
            from: None,
            out: Tween::still(0.0),
            first: None,
            now: None,
        })
    }

    fn layout(&mut self, _tree: &mut Tree, _renderer: &Renderer, limits: &layout::Limits) -> layout::Node {
        layout::Node::new(limits.max())
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        _cursor: mouse::Cursor,
        renderer: &Renderer,
        _clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        _viewport: &Rectangle,
    ) {
        let Event::Window(window::Event::RedrawRequested(now)) = event else {
            return;
        };
        let now = *now;
        let state = tree.state.downcast_mut::<ViewState>();
        let seq = self.frames.seq.load(Ordering::Acquire);
        if seq == state.seq {
            state.idle_polls = state.idle_polls.saturating_add(1);
        } else {
            state.seq = seq;
            state.idle_polls = 0;
            if let Some((handle, _, _)) = self.frames.latest() {
                // iced 0.14 uploads new images in the background and draws
                // nothing until they are ready: with a new picture every
                // frame the video went black now and then. The picture is
                // uploaded here (a few MB, about a millisecond) and kept; if
                // that fails the previous one stays on screen.
                let started = std::time::Instant::now();
                match renderer.load_image(&handle) {
                    Ok(allocation) => {
                        state.picture = Some(handle);
                        state.allocation = Some(allocation);
                    }
                    Err(e) => tracing::debug!("stream video: picture not uploaded: {e}"),
                }
                let took = started.elapsed();
                if took > Duration::from_millis(8) {
                    tracing::debug!("stream video: upload took {} ms", took.as_millis());
                }
            }
        }
        if let Some((w, h)) = self.frames.size().filter(|_| self.travels) {
            let first = *state.first.get_or_insert_with(|| {
                state.from = self.frames.shown_until_now(now);
                now
            });
            // From the second frame (iced can announce one twice): the first
            // one draws the rest of the window anew, and could take as long
            // as the whole movement.
            if now > first {
                let length = if state.from.is_some() {
                    motion::length(flight::LENGTH)
                } else {
                    Duration::ZERO
                };
                state.out.aim(1.0, now, length, motion::number);
            }
            state.now = Some(now);
            let place = flight::contained(Size::new(w as f32, h as f32), layout.bounds());
            let moving = state.travelling(place);
            if moving.is_some() {
                motion::next_frame(shell, now);
            }
            if let Ok(mut shown) = self.frames.shown.lock() {
                *shown = Some((moving.unwrap_or(place), now));
            }
        }
        shell.request_redraw_at(window::RedrawRequest::At(now + next_poll(state.idle_polls)));
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        _theme: &Theme,
        _style: &renderer::Style,
        layout: Layout<'_>,
        _cursor: mouse::Cursor,
        _viewport: &Rectangle,
    ) {
        let state = tree.state.downcast_ref::<ViewState>();
        // Without a picture of its own (just rebuilt), the latest one.
        let latest;
        let handle = match &state.picture {
            Some(h) => h,
            None => match self.frames.latest() {
                Some((h, _, _)) => {
                    latest = h;
                    &latest
                }
                None => return,
            },
        };
        let place = |(_, w, h)| flight::contained(Size::new(w as f32, h as f32), layout.bounds());
        if let Some(at) = self
            .frames
            .latest()
            .filter(|_| self.travels)
            .and_then(|p| state.travelling(place(p)))
        {
            // Over everything, also outside of this view.
            // Without a graphics card the edges are drawn one pixel further,
            // and that pixel stays there: cut away.
            let seen = at.shrink(1.0);
            renderer.with_layer(seen, |renderer| {
                renderer.draw_image(core_image::Image::new(handle.clone()), at, seen);
            });
            return;
        }
        img::draw(
            renderer,
            layout,
            handle,
            None,
            border::Radius::default(),
            self.fit,
            FilterMethod::Linear,
            Rotation::default(),
            1.0,
            1.0,
        );
    }
}

impl<'a, Message: 'a, Theme: 'a, Renderer> From<VideoView> for Element<'a, Message, Theme, Renderer>
where
    Renderer: core_image::Renderer<Handle = img::Handle> + 'a,
{
    fn from(widget: VideoView) -> Self {
        Element::new(widget)
    }
}

/// Moving test picture for the demo (no network, no decoder): a bar that
/// slides over a gradient, 30 times a second, while the slot is alive.
pub fn demo_feed(frames: &Arc<FrameSlot>) {
    let sink_slot = Arc::downgrade(frames);
    let _ = std::thread::Builder::new()
        .name("demo-video".into())
        .spawn(move || {
            let (w, h) = (640u32, 360u32);
            let mut n = 0u32;
            loop {
                let Some(slot) = sink_slot.upgrade() else { return };
                let mut sink = slot.sink();
                drop(slot);
                let x0 = (n * 8) % w;
                let mut rgba = Vec::with_capacity((w * h * 4) as usize);
                for y in 0..h {
                    for x in 0..w {
                        let bar = x >= x0 && x < x0 + 60;
                        let (r, g, b) = if bar {
                            (222, 165, 96)
                        } else {
                            ((x * 120 / w) as u8 + 30, (y * 90 / h) as u8 + 40, 110)
                        };
                        rgba.extend_from_slice(&[r, g, b, 255]);
                    }
                }
                sink(Picture {
                    width: w,
                    height: h,
                    rgba,
                });
                n = n.wrapping_add(1);
                std::thread::sleep(POLL);
            }
        });
}

#[cfg(test)]
mod watching_tests {
    use super::*;

    fn watch_of(user: &str) -> WatchUi {
        WatchUi::new(
            StreamRef {
                guild_id: Some("1".into()),
                channel_id: "2".into(),
                user_id: user.into(),
            },
            format!("guild:1:2:{user}"),
            true,
            1.0,
        )
    }

    #[test]
    fn the_mini_player_starts_from_the_big_view() {
        let slot = Arc::new(FrameSlot::default());
        slot.sink()(Picture {
            width: 160,
            height: 90,
            rgba: vec![0; 160 * 90 * 4],
        });
        let mut renderer = crate::gui::tests::software_renderer();
        let start = Instant::now();
        // A view of the stream `width` wide, drawn `ms` after the start.
        let mut frame = |tree: &mut Option<Tree>, width: f32, ms: u64| -> Rectangle {
            let mut view: Element<'_, Message> = VideoView::new(slot.clone()).travels().into();
            let tree = tree.get_or_insert_with(|| Tree::new(&view));
            let size = Size::new(width, width * 9.0 / 16.0);
            let node = view
                .as_widget_mut()
                .layout(tree, &renderer, &layout::Limits::new(Size::ZERO, size));
            view.as_widget_mut().update(
                tree,
                &Event::Window(window::Event::RedrawRequested(start + Duration::from_millis(ms))),
                Layout::new(&node),
                mouse::Cursor::Unavailable,
                &renderer,
                &mut iced::advanced::clipboard::Null,
                &mut Shell::new(&mut Vec::new()),
                &Rectangle::with_size(size),
            );
            view.as_widget().draw(
                tree,
                &mut renderer,
                &iced::Theme::Dark,
                &renderer::Style::default(),
                Layout::new(&node),
                mouse::Cursor::Unavailable,
                &Rectangle::with_size(size),
            );
            slot.shown.lock().unwrap().unwrap().0
        };
        // The first view: there at once.
        let mut big = None;
        assert_eq!(frame(&mut big, 1600.0, 0).width, 1600.0);
        // The mini player takes its place: from as big as that, to its own.
        let mut mini = None;
        assert_eq!(frame(&mut mini, 400.0, 30).width, 1600.0);
        assert_eq!(frame(&mut mini, 400.0, 30).width, 1600.0, "announced twice");
        assert_eq!(frame(&mut mini, 400.0, 400).width, 1600.0, "a slow first frame");
        let half = frame(&mut mini, 400.0, 470).width;
        assert!(400.0 < half && half < 1600.0, "{half}");
        assert_eq!(frame(&mut mini, 400.0, 620).width, 400.0);
        // Opened again much later: nothing to start from.
        assert_eq!(frame(&mut None, 1600.0, 5000).width, 1600.0);
    }

    #[test]
    fn a_stream_sound_button_follows_the_call_sound() {
        // The same button in the window, the mini player and the side-by-side
        // tiles: it acts on its own stream, and while the whole call's sound
        // is off it shows off and does nothing.
        let mut w = watch_of("a");
        let mut voice = VoiceUi::new(Some("1".into()), "2".into(), true, 0);
        let (_, kind, _, press) = sound_control(&w, Some(&voice));
        assert_eq!(kind, Control::On);
        assert!(matches!(press, Some(Message::ToggleStreamSound(u)) if u == "a"));
        w.toggle_muted();
        assert_eq!(sound_control(&w, Some(&voice)).1, Control::Off);
        w.toggle_muted();
        voice.deafened = true;
        let (_, kind, _, press) = sound_control(&w, Some(&voice));
        assert_eq!(kind, Control::Off);
        assert!(press.is_none());
    }

    #[test]
    fn several_streams_side_by_side_one_in_focus_and_a_limit() {
        let mut w = Watching::default();
        for user in ["a", "b", "c", "d"] {
            assert!(w.add(watch_of(user)));
        }
        // One more than the limit: refused (a connection and a decoder each).
        assert!(!w.add(watch_of("e")));
        assert_eq!(w.len(), MAX_WATCHED);
        // No focus: the controls act on the first.
        assert!(w.focused().is_none());
        assert_eq!(w.current().unwrap().stream.user_id, "a");
        w.set_focus(Some("c"));
        assert_eq!(w.current().unwrap().stream.user_id, "c");
        // Not watched: no focus.
        w.set_focus(Some("zzz"));
        assert!(w.focused().is_none());
        w.set_focus(Some("c"));
        // Stopping the one in focus: side by side again.
        assert!(w.remove("c").is_some());
        assert!(w.focused().is_none());
        assert!(w.by_key_mut("guild:1:2:d").is_some());
        // The mini player holds them all; a new one brings them back.
        w.set_minimized(true);
        assert!(w.minimized());
        assert!(w.add(watch_of("e")));
        assert!(!w.minimized());
        assert_eq!(w.take_all().len(), 4);
        assert!(w.is_empty());
    }
}
