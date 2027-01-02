//! Minimal data models. Every optional field has `#[serde(default)]`:
//! Discord payloads for user accounts change shape often and a missing
//! field must not make deserialization fail.

use std::cmp::Ordering;

use super::components::{self, Component, Used};
use serde::Deserialize;

use crate::permissions::Overwrite;

/// Channel types (`type` field).
pub mod kind {
    pub const GUILD_TEXT: u8 = 0;
    pub const DM: u8 = 1;
    pub const GUILD_VOICE: u8 = 2;
    pub const GROUP_DM: u8 = 3;
    pub const CATEGORY: u8 = 4;
    pub const ANNOUNCEMENT: u8 = 5;
    pub const ANNOUNCEMENT_THREAD: u8 = 10;
    pub const PUBLIC_THREAD: u8 = 11;
    pub const PRIVATE_THREAD: u8 = 12;
    pub const STAGE: u8 = 13;
    /// Only threads (the posts), no messages of its own.
    pub const FORUM: u8 = 15;
    /// A forum of pictures.
    pub const MEDIA: u8 = 16;

    pub fn is_thread(kind: u8) -> bool {
        matches!(kind, ANNOUNCEMENT_THREAD | PUBLIC_THREAD | PRIVATE_THREAD)
    }
}

/// Compares two snowflakes (numeric IDs as strings) without converting them.
pub fn cmp_snowflake(a: &str, b: &str) -> Ordering {
    a.len().cmp(&b.len()).then_with(|| a.cmp(b))
}

#[derive(Debug, Clone, Deserialize)]
pub struct User {
    pub id: String,
    #[serde(default)]
    pub username: String,
    #[serde(default)]
    pub global_name: Option<String>,
    /// Nitro subscription (0 or missing = none). Without Nitro the animated
    /// server emojis cannot be used.
    #[serde(default)]
    pub premium_type: Option<u8>,
    /// Avatar hash (`a_…` if animated); `None` = Discord's default avatar.
    #[serde(default)]
    pub avatar: Option<String>,
    /// Banner hash, only in profiles.
    #[serde(default)]
    pub banner: Option<String>,
    #[serde(default)]
    pub accent_color: Option<u32>,
    /// A bot (`null` or missing = a person).
    #[serde(default, deserialize_with = "lenient_bool")]
    pub bot: bool,
}

impl User {
    pub fn display_name(&self) -> &str {
        self.global_name
            .as_deref()
            .filter(|n| !n.is_empty())
            .unwrap_or(&self.username)
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct Channel {
    pub id: String,
    #[serde(rename = "type", default)]
    pub kind: u8,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub position: Option<i64>,
    #[serde(default)]
    pub parent_id: Option<String>,
    #[serde(default)]
    pub guild_id: Option<String>,
    #[serde(default)]
    pub last_message_id: Option<String>,
    #[serde(default)]
    pub recipients: Vec<User>,
    /// Some READY versions only send the recipients' IDs.
    #[serde(default)]
    pub recipient_ids: Vec<String>,
    /// Group conversation picture (image hash).
    #[serde(default)]
    pub icon: Option<String>,
    /// Who manages a group conversation.
    #[serde(default)]
    pub owner_id: Option<String>,
    /// Permission overwrites (server channels). An unreadable item is
    /// skipped, it does not throw away the channel.
    #[serde(default, deserialize_with = "de_overwrites")]
    pub permission_overwrites: Vec<Overwrite>,
    /// Only threads: archived, locked.
    #[serde(default)]
    pub thread_metadata: Option<ThreadMetadata>,
    /// Only threads: there if we are in it.
    #[serde(default)]
    pub member: Option<Membership>,
    #[serde(default)]
    pub message_count: Option<u32>,
    #[serde(default)]
    pub flags: u64,
    /// Only forums: the tags a post can have.
    #[serde(default, deserialize_with = "lenient")]
    pub available_tags: Vec<ForumTag>,
    /// Only posts: their tags.
    #[serde(default, deserialize_with = "lenient")]
    pub applied_tags: Vec<String>,
}

/// Our membership of a thread.
#[derive(Debug, Clone, Copy, Default, Deserialize)]
pub struct Membership {
    /// What it notifies, if we chose: see [`THREAD_ALL`].
    #[serde(default)]
    pub flags: u64,
}

/// What a thread notifies us, in the flags of our membership.
pub const THREAD_ALL: u64 = 1 << 1;
pub const THREAD_MENTIONS: u64 = 1 << 2;
pub const THREAD_NOTHING: u64 = 1 << 3;

/// A post kept at the top of its forum (`Channel::flags`).
pub const POST_PINNED: u64 = 1 << 1;
/// Posts of this forum need a tag (`Channel::flags`).
pub const TAG_REQUIRED: u64 = 1 << 4;
/// Most tags a post can have.
pub const MAX_POST_TAGS: usize = 5;

#[derive(Debug, Clone, Deserialize)]
pub struct ForumTag {
    pub id: String,
    pub name: String,
    /// Only who manages the threads can give it.
    #[serde(default)]
    pub moderated: bool,
    /// An emoji of Unicode.
    #[serde(default)]
    pub emoji_name: Option<String>,
    #[serde(default)]
    pub emoji_id: Option<String>,
}

impl ForumTag {
    /// With its emoji, if it is text.
    pub fn label(&self) -> String {
        match (&self.emoji_name, &self.emoji_id) {
            (Some(e), None) if !e.is_empty() => format!("{e} {}", self.name),
            _ => self.name.clone(),
        }
    }
}

/// Posts of a forum, each with the message it starts with.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct PostsPage {
    #[serde(default, deserialize_with = "lenient")]
    pub threads: Vec<Channel>,
    #[serde(default, deserialize_with = "lenient")]
    pub members: Vec<ThreadMember>,
    #[serde(default, deserialize_with = "lenient")]
    pub first_messages: Vec<Message>,
    #[serde(default)]
    pub has_more: bool,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct ThreadMetadata {
    #[serde(default)]
    pub archived: bool,
    /// Only moderators can write. Not said: taken as locked.
    #[serde(default = "yes")]
    pub locked: bool,
    #[serde(default)]
    pub archive_timestamp: Option<String>,
}

/// Someone in a thread: `id` is the thread's.
#[derive(Debug, Clone, Deserialize)]
pub struct ThreadMember {
    #[serde(default)]
    pub id: Option<String>,
    #[serde(default)]
    pub user_id: Option<String>,
    #[serde(default)]
    pub flags: Option<u64>,
}

/// Threads with our memberships: `THREAD_LIST_SYNC`, a list of archived
/// ones, or those of the search results.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct ThreadList {
    #[serde(default)]
    pub guild_id: Option<String>,
    /// The channels a sync is about (`None`: the whole server).
    #[serde(default)]
    pub channel_ids: Option<Vec<String>>,
    #[serde(default, deserialize_with = "lenient")]
    pub threads: Vec<Channel>,
    #[serde(default, deserialize_with = "lenient")]
    pub members: Vec<ThreadMember>,
    #[serde(default)]
    pub has_more: bool,
}

/// `THREAD_MEMBERS_UPDATE`.
#[derive(Debug, Clone, Deserialize)]
pub struct ThreadMembersUpdate {
    pub id: String,
    #[serde(default, deserialize_with = "lenient")]
    pub added_members: Vec<ThreadMember>,
    #[serde(default, deserialize_with = "lenient")]
    pub removed_member_ids: Vec<String>,
}

/// Most items read from a list (Discord allows 1000 active threads in a
/// server, and deletes at most 100 messages at a time).
const MAX_LENIENT: usize = 1000;

/// A list where an unreadable item is skipped.
fn lenient<'de, D: serde::Deserializer<'de>, T: serde::de::DeserializeOwned>(
    d: D,
) -> Result<Vec<T>, D::Error> {
    let raw: Option<Vec<serde_json::Value>> = Option::deserialize(d)?;
    Ok(raw
        .unwrap_or_default()
        .into_iter()
        .take(MAX_LENIENT)
        .filter_map(|v| serde_json::from_value(v).ok())
        .collect())
}

/// A thread, or nothing if it cannot be read (the message stays).
fn thread_or_none<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<Box<Channel>>, D::Error> {
    let raw: Option<serde_json::Value> = Option::deserialize(d)?;
    Ok(raw.and_then(|v| serde_json::from_value(v).ok()))
}

fn de_overwrites<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<Overwrite>, D::Error> {
    let raw: Option<Vec<serde_json::Value>> = Option::deserialize(d)?;
    Ok(raw
        .unwrap_or_default()
        .into_iter()
        .filter_map(|v| serde_json::from_value(v).ok())
        .collect())
}

impl Channel {
    pub fn is_text(&self) -> bool {
        matches!(
            self.kind,
            kind::GUILD_TEXT | kind::DM | kind::GROUP_DM | kind::ANNOUNCEMENT
        )
    }

    pub fn is_thread(&self) -> bool {
        kind::is_thread(self.kind)
    }

    pub fn is_forum(&self) -> bool {
        matches!(self.kind, kind::FORUM | kind::MEDIA)
    }

    /// A thread we are in.
    pub fn joined(&self) -> bool {
        self.member.is_some()
    }

    pub fn archived(&self) -> bool {
        self.thread_metadata.as_ref().is_some_and(|m| m.archived)
    }

    pub fn is_voice(&self) -> bool {
        matches!(self.kind, kind::GUILD_VOICE | kind::STAGE)
    }
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct GuildProperties {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub icon: Option<String>,
    #[serde(default)]
    pub owner_id: Option<String>,
}

/// Server role: name and colour shown in profiles, permissions.
#[derive(Debug, Clone, Deserialize)]
pub struct Role {
    pub id: String,
    #[serde(default)]
    pub name: String,
    /// RGB colour, 0 = none.
    #[serde(default)]
    pub color: u32,
    #[serde(default)]
    pub position: i64,
    #[serde(default, deserialize_with = "crate::permissions::de_bits")]
    pub permissions: u64,
    /// Anyone can tag it (`@role`); otherwise only who may tag everyone.
    #[serde(default)]
    pub mentionable: bool,
}

/// Member of a server: nickname, server avatar and roles. In messages it
/// comes without `user` (the author is the message's).
#[derive(Debug, Clone, Default, Deserialize)]
pub struct GuildMember {
    #[serde(default)]
    pub user: Option<User>,
    /// Some READY versions only send the ID.
    #[serde(default)]
    pub user_id: Option<String>,
    #[serde(default)]
    pub nick: Option<String>,
    /// Server profile avatar hash.
    #[serde(default)]
    pub avatar: Option<String>,
    /// Server profile banner hash.
    #[serde(default)]
    pub banner: Option<String>,
    #[serde(default)]
    pub roles: Vec<String>,
    #[serde(default)]
    pub joined_at: Option<String>,
    /// Timed out until this moment.
    #[serde(default)]
    pub communication_disabled_until: Option<String>,
}

impl GuildMember {
    pub fn id(&self) -> Option<&str> {
        self.user
            .as_ref()
            .map(|u| u.id.as_str())
            .or(self.user_id.as_deref())
    }
}

/// Answer of `GET /users/{id}/profile`.
#[derive(Debug, Clone, Deserialize)]
pub struct UserProfile {
    pub user: User,
    #[serde(default)]
    pub user_profile: Option<ProfileDetails>,
    /// Present when asked with `guild_id` and the user is in that server.
    #[serde(default)]
    pub guild_member: Option<GuildMember>,
    #[serde(default)]
    pub guild_member_profile: Option<ProfileDetails>,
}

/// Text parts of a profile (account or server).
#[derive(Debug, Clone, Default, Deserialize)]
pub struct ProfileDetails {
    #[serde(default)]
    pub bio: Option<String>,
    #[serde(default)]
    pub pronouns: Option<String>,
    #[serde(default)]
    pub accent_color: Option<u32>,
    #[serde(default)]
    pub banner: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Guild {
    pub id: String,
    #[serde(default)]
    pub name: Option<String>,
    /// With some "capabilities" the name is here instead of in `name`.
    #[serde(default)]
    pub properties: Option<GuildProperties>,
    #[serde(default)]
    pub channels: Vec<Channel>,
    /// The active ones (from the READY, those we joined) and the archived
    /// ones seen. Changed only through `store/threads.rs`.
    #[serde(default, deserialize_with = "lenient")]
    pub threads: Vec<Channel>,
    #[serde(default)]
    pub emojis: Vec<GuildEmoji>,
    /// Who is in the voice channels right now.
    #[serde(default)]
    pub voice_states: Vec<VoiceState>,
    #[serde(default)]
    pub icon: Option<String>,
    #[serde(default)]
    pub roles: Vec<Role>,
    /// In the READY only a few members (usually just us).
    #[serde(default)]
    pub members: Vec<GuildMember>,
    #[serde(default)]
    pub owner_id: Option<String>,
    /// What the server notifies by default: 0 every message, 1 only
    /// mentions (`None`: not sent, taken as only mentions).
    #[serde(default)]
    pub default_message_notifications: Option<u8>,
}

/// Voice state of a user (`VOICE_STATE_UPDATE`, or in the READY guilds).
#[derive(Debug, Clone, Deserialize)]
pub struct VoiceState {
    #[serde(default)]
    pub guild_id: Option<String>,
    /// `None`: the user left voice.
    #[serde(default)]
    pub channel_id: Option<String>,
    pub user_id: String,
    #[serde(default)]
    pub session_id: String,
    #[serde(default)]
    pub self_mute: bool,
    #[serde(default)]
    pub self_deaf: bool,
    /// Muted or deafened by a moderator of the server.
    #[serde(default)]
    pub mute: bool,
    #[serde(default)]
    pub deaf: bool,
    /// Sharing the screen or a game (Go Live).
    #[serde(default)]
    pub self_stream: bool,
    /// Webcam on.
    #[serde(default)]
    pub self_video: bool,
    #[serde(default)]
    pub member: Option<VoiceMember>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct VoiceMember {
    #[serde(default)]
    pub user: Option<User>,
}

/// The call a message of type [`CALL`] is about.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct MessageCall {
    #[serde(default)]
    pub participants: Vec<String>,
    /// `None` while it is on.
    #[serde(default)]
    pub ended_timestamp: Option<String>,
}

/// `CALL_CREATE` and `CALL_UPDATE`: a call in a private conversation.
#[derive(Debug, Clone, Deserialize)]
pub struct CallUpdate {
    pub channel_id: String,
    /// Who is being rung.
    #[serde(default)]
    pub ringing: Vec<String>,
    /// Who is in it already (only in `CALL_CREATE`).
    #[serde(default)]
    pub voice_states: Vec<VoiceState>,
}

/// `CALL_DELETE`: the call is over (or its server is down).
#[derive(Debug, Clone, Deserialize)]
pub struct CallDelete {
    pub channel_id: String,
}

/// Assigned voice server (`VOICE_SERVER_UPDATE`). `endpoint` is `None`
/// while Discord is still choosing the server.
#[derive(Debug, Clone, Deserialize)]
pub struct VoiceServerUpdate {
    pub token: String,
    #[serde(default)]
    pub guild_id: Option<String>,
    /// The private conversation, for its call (no server then).
    #[serde(default)]
    pub channel_id: Option<String>,
    #[serde(default)]
    pub endpoint: Option<String>,
}

/// Custom emoji of a server.
#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
pub struct GuildEmoji {
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub animated: bool,
    /// `false` if the server lost the boosts that made it available.
    #[serde(default = "yes")]
    pub available: bool,
    /// If not empty, only members with one of these roles can use it.
    #[serde(default)]
    pub roles: Vec<String>,
}

fn yes() -> bool {
    true
}

/// `GUILD_EMOJIS_UPDATE` event: the full, updated list.
#[derive(Debug, Clone, Deserialize)]
pub struct GuildEmojisUpdate {
    pub guild_id: String,
    #[serde(default)]
    pub emojis: Vec<GuildEmoji>,
}

impl Guild {
    pub fn name(&self) -> &str {
        self.name
            .as_deref()
            .or_else(|| self.properties.as_ref().and_then(|p| p.name.as_deref()))
            .unwrap_or("…")
    }

    /// Server icon hash, wherever this version of the payload put it.
    pub fn icon(&self) -> Option<&str> {
        self.icon
            .as_deref()
            .or_else(|| self.properties.as_ref().and_then(|p| p.icon.as_deref()))
    }

    pub fn owner_id(&self) -> Option<&str> {
        self.owner_id
            .as_deref()
            .or_else(|| self.properties.as_ref().and_then(|p| p.owner_id.as_deref()))
    }
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct Attachment {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub filename: String,
    #[serde(default)]
    pub size: u64,
    #[serde(default)]
    pub url: String,
    /// Copy on Discord's media proxy: accepts `width`/`height` for thumbnails.
    #[serde(default)]
    pub proxy_url: String,
    #[serde(default)]
    pub content_type: Option<String>,
    #[serde(default)]
    pub width: Option<u32>,
    #[serde(default)]
    pub height: Option<u32>,
    /// Bit 3 (`IS_SPOILER`): shown only after a click.
    #[serde(default, deserialize_with = "lenient_u64")]
    pub flags: u64,
    /// Only in voice messages: how long they are and, in base64, how loud.
    #[serde(default, deserialize_with = "lenient_f32")]
    pub duration_secs: f32,
    #[serde(default)]
    pub waveform: Option<String>,
}

impl Attachment {
    /// The sound of a voice message.
    pub fn is_voice(&self) -> bool {
        self.waveform.is_some() && self.duration_secs > 0.0
    }

    /// How loud a voice message is from start to end, in `n` levels from 0
    /// to 1.
    pub fn bars(&self, n: usize) -> Vec<f32> {
        use base64::Engine;
        // Discord sends at most 256 levels.
        let levels = self
            .waveform
            .as_deref()
            .filter(|w| w.len() <= 1024)
            .and_then(|w| base64::engine::general_purpose::STANDARD.decode(w).ok())
            .unwrap_or_default();
        (0..n)
            .map(|i| {
                let from = i * levels.len() / n;
                let to = ((i + 1) * levels.len() / n)
                    .clamp(from, levels.len())
                    .max(from + 1);
                let loudest = levels.get(from..to).and_then(|l| l.iter().max());
                f32::from(loudest.copied().unwrap_or(0)) / 255.0
            })
            .collect()
    }

    /// Marked as a spoiler (Discord: the flag, or a name starting with
    /// `SPOILER_`).
    pub fn is_spoiler(&self) -> bool {
        self.flags & (1 << 3) != 0 || self.filename.starts_with("SPOILER_")
    }

    /// Static or animated image that can be previewed.
    pub fn is_image(&self) -> bool {
        let by_type = self
            .content_type
            .as_deref()
            .is_some_and(|t| t.starts_with("image/") && t != "image/svg+xml");
        let lower = self.filename.to_ascii_lowercase();
        let by_name = [".png", ".jpg", ".jpeg", ".gif", ".webp", ".bmp"]
            .iter()
            .any(|ext| lower.ends_with(ext));
        // Without dimensions Discord did not recognise it as an image.
        (by_type || by_name) && self.width.unwrap_or(0) > 0 && self.height.unwrap_or(0) > 0
    }
}

/// Reaction emoji: Unicode (`name` is the character) or custom (`id` present).
#[derive(Debug, Clone, Default, Deserialize, PartialEq, Eq)]
pub struct Emoji {
    #[serde(default)]
    pub id: Option<String>,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub animated: bool,
}

impl Emoji {
    /// Text to show: the Unicode character, or `:name:` for custom emojis.
    pub fn label(&self) -> String {
        match (&self.id, &self.name) {
            (Some(_), Some(name)) => format!(":{name}:"),
            (None, Some(name)) => name.clone(),
            _ => "?".to_string(),
        }
    }

    pub fn same(&self, other: &Self) -> bool {
        match (&self.id, &other.id) {
            (Some(a), Some(b)) => a == b,
            (None, None) => self.name == other.name,
            _ => false,
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct Reaction {
    #[serde(default)]
    pub count: u32,
    #[serde(default)]
    pub me: bool,
    #[serde(default)]
    pub emoji: Emoji,
}

/// The message being replied to: only its author and text are needed.
#[derive(Debug, Clone, Deserialize)]
pub struct MessagePreview {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub author: Option<User>,
    #[serde(default)]
    pub content: String,
}

/// Most answers of a poll kept (Discord allows 10).
const MAX_ANSWERS: usize = 20;
/// Most stickers of a message kept (Discord allows 3).
const MAX_STICKERS: usize = 5;

#[derive(Debug, Clone, Default, Deserialize)]
pub struct PollMedia {
    #[serde(default, deserialize_with = "null_default")]
    pub text: String,
    #[serde(default)]
    pub emoji: Option<Emoji>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct PollAnswer {
    pub answer_id: u32,
    #[serde(default)]
    pub poll_media: PollMedia,
}

#[derive(Debug, Clone, Deserialize)]
pub struct PollCount {
    pub id: u32,
    #[serde(default)]
    pub count: u32,
    #[serde(default)]
    pub me_voted: bool,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct PollResults {
    #[serde(default)]
    pub is_finalized: bool,
    /// Answers nobody voted may be missing.
    #[serde(default, deserialize_with = "de_counts")]
    pub answer_counts: Vec<PollCount>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Poll {
    #[serde(default)]
    pub question: PollMedia,
    /// At most [`MAX_ANSWERS`].
    #[serde(default, deserialize_with = "de_answers")]
    pub answers: Vec<PollAnswer>,
    #[serde(default)]
    pub expiry: Option<String>,
    #[serde(default)]
    pub allow_multiselect: bool,
    /// Missing when Discord does not say: no votes known.
    #[serde(default)]
    pub results: Option<PollResults>,
}

fn null_default<'de, D: serde::Deserializer<'de>, T: Default + Deserialize<'de>>(
    d: D,
) -> Result<T, D::Error> {
    Ok(Option::deserialize(d)?.unwrap_or_default())
}

fn de_answers<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<PollAnswer>, D::Error> {
    Ok(bounded_list(serde_json::Value::deserialize(d)?, MAX_ANSWERS))
}

fn de_counts<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<PollCount>, D::Error> {
    Ok(bounded_list(serde_json::Value::deserialize(d)?, MAX_ANSWERS))
}

fn de_stickers<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<Sticker>, D::Error> {
    Ok(bounded_list(serde_json::Value::deserialize(d)?, MAX_STICKERS))
}

/// A poll that cannot be read does not lose the message.
fn poll_or_none<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<Box<Poll>>, D::Error> {
    let raw = serde_json::Value::deserialize(d)?;
    Ok(serde_json::from_value(raw).ok())
}

impl Poll {
    /// How many voted an answer, and whether we did.
    pub fn votes(&self, answer: u32) -> (u32, bool) {
        self.results
            .iter()
            .flat_map(|r| &r.answer_counts)
            .find(|c| c.id == answer)
            .map_or((0, false), |c| (c.count, c.me_voted))
    }

    fn ends(&self) -> Option<chrono::DateTime<chrono::Local>> {
        self.expiry.as_deref().and_then(crate::text::parse_ts)
    }

    pub fn is_over(&self, now: chrono::DateTime<chrono::Local>) -> bool {
        self.results.as_ref().is_some_and(|r| r.is_finalized) || self.ends().is_some_and(|end| end <= now)
    }

    /// "5 hours left"; `None` if it never ends.
    pub fn time_left(&self, now: chrono::DateTime<chrono::Local>) -> Option<String> {
        let minutes = (self.ends()? - now).num_minutes().max(0);
        Some(match (minutes / 1440, minutes / 60) {
            (0, 0) => tf!("{minutes} min left", "{minutes} min rimasti"),
            (0, h) => tf!("{h} h left", "{h} h rimaste"),
            (d, _) => tf!("{d} d left", "{d} gg rimasti"),
        })
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct Sticker {
    pub id: String,
    #[serde(default)]
    pub name: String,
    /// 1 PNG, 2 animated PNG, 3 Lottie (vectors, not drawn), 4 GIF.
    #[serde(default)]
    pub format_type: u8,
}

/// A forwarded message as it was: Discord leaves out who wrote it and its
/// id, so it gets one of its own here. Only one is sent for now.
fn de_forwarded<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<Box<Message>>, D::Error> {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let mut raw = serde_json::Value::deserialize(d)?;
    let Some(message) = raw.pointer_mut("/0/message").and_then(|m| m.as_object_mut()) else {
        return Ok(None);
    };
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    message.insert("id".into(), format!("forwarded-{n}").into());
    message.insert("channel_id".into(), "".into());
    message.insert("author".into(), serde_json::json!({"id": ""}));
    // One inside the other is not a thing.
    message.remove("message_snapshots");
    Ok(serde_json::from_value(message.clone().into()).ok())
}

#[derive(Debug, Clone, Deserialize)]
pub struct MessageReference {
    #[serde(default)]
    pub channel_id: Option<String>,
}

/// Messages were pinned in the channel.
pub const PINNED: u8 = 6;
/// A call was started in a private conversation.
pub const CALL: u8 = 3;
/// A thread was created: its name, in the parent channel.
pub const THREAD_CREATED: u8 = 18;
/// First message of a thread started from another message.
pub const THREAD_STARTER: u8 = 21;

#[derive(Debug, Clone, Deserialize)]
pub struct Message {
    pub id: String,
    pub channel_id: String,
    pub author: User,
    #[serde(default)]
    pub content: String,
    #[serde(default)]
    pub timestamp: String,
    #[serde(default)]
    pub edited_timestamp: Option<String>,
    #[serde(default)]
    pub pinned: bool,
    #[serde(default)]
    pub attachments: Vec<Attachment>,
    #[serde(default)]
    pub mentions: Vec<User>,
    #[serde(default)]
    pub mention_everyone: bool,
    /// Roles mentioned with `<@&id>`.
    #[serde(default)]
    pub mention_roles: Vec<String>,
    #[serde(rename = "type", default)]
    pub kind: u8,
    #[serde(default)]
    pub reactions: Vec<Reaction>,
    #[serde(default)]
    pub referenced_message: Option<Box<MessagePreview>>,
    /// The thread started from this message. The store takes note of it.
    #[serde(default, deserialize_with = "thread_or_none")]
    pub thread: Option<Box<Channel>>,
    /// Where a system message points (type 18: the new thread).
    #[serde(default)]
    pub message_reference: Option<MessageReference>,
    /// Link previews generated by Discord (Tenor/Giphy GIFs, images…) and
    /// bots' cards. At most [`MAX_EMBEDS`].
    #[serde(default, deserialize_with = "bounded_embeds")]
    pub embeds: Vec<Embed>,
    /// Only in messages of type [`CALL`].
    #[serde(default)]
    pub call: Option<MessageCall>,
    #[serde(default, deserialize_with = "poll_or_none")]
    pub poll: Option<Box<Poll>>,
    /// At most [`MAX_STICKERS`].
    #[serde(default, deserialize_with = "de_stickers")]
    pub sticker_items: Vec<Sticker>,
    #[serde(rename = "message_snapshots", default, deserialize_with = "de_forwarded")]
    pub forwarded: Option<Box<Self>>,
    /// See [`components::EPHEMERAL`] and [`components::LOADING`].
    #[serde(default, deserialize_with = "lenient_u64")]
    pub flags: u64,
    /// Buttons and menus of a bot.
    #[serde(default, deserialize_with = "components::de")]
    pub components: Vec<Component>,
    #[serde(default)]
    pub application_id: Option<String>,
    /// The command this message answers to.
    #[serde(default, deserialize_with = "used_or_none")]
    pub interaction: Option<Box<Used>>,
    /// Only from the gateway, in servers: the author as a member.
    #[serde(default)]
    pub member: Option<GuildMember>,
    #[serde(default)]
    pub guild_id: Option<String>,
}

impl Message {
    /// Only we see it, and Discord forgets it.
    pub fn is_ephemeral(&self) -> bool {
        self.flags & components::EPHEMERAL != 0
    }

    /// A bot is still preparing it.
    pub fn is_loading(&self) -> bool {
        self.flags & components::LOADING != 0
    }

    /// The message and the one it forwards, if any: both can hold pictures.
    pub fn with_forwarded(&self) -> impl Iterator<Item = &Self> {
        std::iter::once(self).chain(self.forwarded.as_deref())
    }
}

/// A page of the pinned messages of a channel, the latest pinned first.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct PinsPage {
    /// An unreadable pin is skipped. At most [`MAX_PINS_PAGE`].
    #[serde(default, deserialize_with = "de_pins")]
    pub items: Vec<Pin>,
    #[serde(default)]
    pub has_more: bool,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Pin {
    /// When it was pinned: where the next page starts.
    #[serde(default)]
    pub pinned_at: String,
    pub message: Message,
}

/// Most pins in a page (Discord's own limit).
pub const MAX_PINS_PAGE: usize = 50;

fn de_pins<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<Pin>, D::Error> {
    let raw: Option<Vec<serde_json::Value>> = Option::deserialize(d)?;
    Ok(raw
        .unwrap_or_default()
        .into_iter()
        .take(MAX_PINS_PAGE)
        .filter_map(|v| serde_json::from_value(v).ok())
        .collect())
}

/// Results of a search in the messages, the newest first.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct SearchPage {
    /// Discord nests each message in a list of its own. An unreadable one
    /// is skipped. At most [`MAX_SEARCH_PAGE`].
    #[serde(default, deserialize_with = "de_results")]
    pub messages: Vec<Message>,
    #[serde(default)]
    pub total_results: u64,
    /// The threads some results are in, and those we joined.
    #[serde(default, deserialize_with = "lenient")]
    pub threads: Vec<Channel>,
    #[serde(default, deserialize_with = "lenient")]
    pub members: Vec<ThreadMember>,
}

/// Most results in a page (Discord's own limit).
pub const MAX_SEARCH_PAGE: usize = 25;
/// "Index not yet available. Try again later": the code instead of results.
pub const SEARCH_NOT_READY: u64 = 110_000;

fn de_results<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<Message>, D::Error> {
    let raw: Option<Vec<serde_json::Value>> = Option::deserialize(d)?;
    Ok(raw
        .unwrap_or_default()
        .into_iter()
        .take(MAX_SEARCH_PAGE)
        .filter_map(|v| match v {
            serde_json::Value::Array(l) => l.into_iter().next(),
            _ => None,
        })
        .filter_map(|v| serde_json::from_value(v).ok())
        .collect())
}

/// Most embeds kept per message (Discord's own limit).
pub const MAX_EMBEDS: usize = 10;
/// Most fields kept per embed (Discord's own limit).
pub const MAX_EMBED_FIELDS: usize = 25;

/// Link preview created by Discord, or a bot's card.
///
/// For GIF links the type is `gifv` (with an MP4 `video` and a static `thumbnail`), for image links
/// `image`; pages are `article` or `link`, videos `video`, bots' cards
/// `rich`. Texts are cut to Discord's limits: the data comes from others.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct Embed {
    #[serde(rename = "type", default, deserialize_with = "short::<_, 32>")]
    pub kind: Option<String>,
    #[serde(default, deserialize_with = "short::<_, 2048>")]
    pub url: Option<String>,
    #[serde(default, deserialize_with = "short::<_, 256>")]
    pub title: Option<String>,
    #[serde(default, deserialize_with = "short::<_, 4096>")]
    pub description: Option<String>,
    /// The colour of the bar on the left (`0xRRGGBB`).
    #[serde(default, deserialize_with = "colour")]
    pub color: Option<u32>,
    #[serde(default, deserialize_with = "short::<_, 64>")]
    pub timestamp: Option<String>,
    #[serde(default)]
    pub provider: Option<EmbedProvider>,
    #[serde(default)]
    pub author: Option<EmbedAuthor>,
    #[serde(default)]
    pub footer: Option<EmbedFooter>,
    #[serde(default, deserialize_with = "bounded_fields")]
    pub fields: Vec<EmbedField>,
    #[serde(default)]
    pub thumbnail: Option<EmbedMedia>,
    #[serde(default)]
    pub image: Option<EmbedMedia>,
    #[serde(default)]
    pub video: Option<EmbedMedia>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct EmbedProvider {
    #[serde(default, deserialize_with = "short::<_, 256>")]
    pub name: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct EmbedAuthor {
    #[serde(default, deserialize_with = "short::<_, 256>")]
    pub name: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct EmbedFooter {
    #[serde(default, deserialize_with = "short::<_, 2048>")]
    pub text: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct EmbedField {
    #[serde(default, deserialize_with = "short::<_, 256>")]
    pub name: Option<String>,
    #[serde(default, deserialize_with = "short::<_, 1024>")]
    pub value: Option<String>,
    #[serde(default, deserialize_with = "lenient_bool")]
    pub inline: bool,
}

/// A text, cut to `N` characters; anything but a string is no text (a
/// wrong type does not lose the whole message).
fn short<'de, D: serde::Deserializer<'de>, const N: usize>(d: D) -> Result<Option<String>, D::Error> {
    Ok(match serde_json::Value::deserialize(d)? {
        serde_json::Value::String(s) if s.chars().count() > N => Some(s.chars().take(N).collect()),
        serde_json::Value::String(s) => Some(s),
        _ => None,
    })
}

/// A colour `0xRRGGBB`; anything else is none.
fn colour<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<u32>, D::Error> {
    Ok(serde_json::Value::deserialize(d)?
        .as_u64()
        .filter(|c| *c <= 0xFF_FF_FF)
        .and_then(|c| u32::try_from(c).ok()))
}

fn lenient_bool<'de, D: serde::Deserializer<'de>>(d: D) -> Result<bool, D::Error> {
    Ok(serde_json::Value::deserialize(d)?.as_bool().unwrap_or(false))
}

fn lenient_f32<'de, D: serde::Deserializer<'de>>(d: D) -> Result<f32, D::Error> {
    Ok(serde_json::Value::deserialize(d)?.as_f64().unwrap_or(0.0) as f32)
}

fn lenient_u64<'de, D: serde::Deserializer<'de>>(d: D) -> Result<u64, D::Error> {
    Ok(serde_json::Value::deserialize(d)?.as_u64().unwrap_or(0))
}

/// The first [`MAX_EMBED_FIELDS`] fields; one that cannot be read is
/// skipped.
fn bounded_fields<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<EmbedField>, D::Error> {
    Ok(bounded_list(serde_json::Value::deserialize(d)?, MAX_EMBED_FIELDS))
}

/// As [`bounded_embeds`], for an update (missing: unchanged).
fn some_bounded_embeds<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<Vec<Embed>>, D::Error> {
    Ok(match serde_json::Value::deserialize(d)? {
        serde_json::Value::Null => None,
        v => Some(bounded_list(v, MAX_EMBEDS)),
    })
}

/// The first [`MAX_EMBEDS`] embeds; one that cannot be read is skipped.
fn bounded_embeds<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<Embed>, D::Error> {
    Ok(bounded_list(serde_json::Value::deserialize(d)?, MAX_EMBEDS))
}

fn bounded_list<T: serde::de::DeserializeOwned>(v: serde_json::Value, max: usize) -> Vec<T> {
    match v {
        serde_json::Value::Array(items) => items
            .into_iter()
            .take(max)
            .filter_map(|i| serde_json::from_value(i).ok())
            .collect(),
        _ => Vec::new(),
    }
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct EmbedMedia {
    #[serde(default)]
    pub url: String,
    /// Copy on Discord's proxy (images-ext-*.discordapp.net).
    #[serde(default)]
    pub proxy_url: Option<String>,
    #[serde(default)]
    pub width: Option<u32>,
    #[serde(default)]
    pub height: Option<u32>,
}

fn used_or_none<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<Box<Used>>, D::Error> {
    Ok(serde_json::from_value(serde_json::Value::deserialize(d)?).ok())
}

/// `MESSAGE_UPDATE` may contain only the fields that changed.
#[derive(Debug, Clone, Deserialize)]
pub struct MessageUpdate {
    pub id: String,
    pub channel_id: String,
    #[serde(default)]
    pub content: Option<String>,
    #[serde(default)]
    pub edited_timestamp: Option<String>,
    #[serde(default)]
    pub pinned: Option<bool>,
    #[serde(default)]
    pub attachments: Option<Vec<Attachment>>,
    /// Discord adds link previews with a later `MESSAGE_UPDATE`.
    #[serde(default, deserialize_with = "some_bounded_embeds")]
    pub embeds: Option<Vec<Embed>>,
    /// The call ended, or someone else came in.
    #[serde(default)]
    pub call: Option<MessageCall>,
    /// The poll closed.
    #[serde(default, deserialize_with = "poll_or_none")]
    pub poll: Option<Box<Poll>>,
    #[serde(default)]
    pub flags: Option<u64>,
    #[serde(default, deserialize_with = "components::de_some")]
    pub components: Option<Vec<Component>>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Member {
    #[serde(default)]
    pub user: Option<User>,
    #[serde(default)]
    pub nick: Option<String>,
}

/// `TYPING_START`: someone is typing in a channel.
#[derive(Debug, Clone, Deserialize)]
pub struct TypingStart {
    pub channel_id: String,
    pub user_id: String,
    #[serde(default)]
    pub member: Option<Member>,
}

/// `MESSAGE_REACTION_ADD` / `MESSAGE_REACTION_REMOVE`.
#[derive(Debug, Clone, Deserialize)]
pub struct ReactionEvent {
    pub user_id: String,
    pub channel_id: String,
    pub message_id: String,
    #[serde(default)]
    pub emoji: Emoji,
}

/// A vote in a poll, given or taken away.
#[derive(Debug, Clone, Deserialize)]
pub struct VoteEvent {
    pub user_id: String,
    pub channel_id: String,
    pub message_id: String,
    pub answer_id: u32,
}

#[derive(Debug, Clone, Deserialize)]
pub struct MessageDelete {
    pub id: String,
    pub channel_id: String,
}

/// `MESSAGE_DELETE_BULK`: many messages deleted at once (a moderator, a bot).
#[derive(Debug, Clone, Deserialize)]
pub struct MessageDeleteBulk {
    #[serde(default, deserialize_with = "lenient")]
    pub ids: Vec<String>,
    pub channel_id: String,
}

/// `STREAM_CREATE`: the stream we asked to watch and its voice server.
#[derive(Debug, Clone, Deserialize)]
pub struct StreamCreate {
    pub stream_key: String,
    pub rtc_server_id: String,
    #[serde(default)]
    pub paused: bool,
}

/// `STREAM_SERVER_UPDATE`: where to connect for a stream. `endpoint` is
/// `null` while Discord is still choosing the server.
#[derive(Clone, Deserialize)]
pub struct StreamServerUpdate {
    pub stream_key: String,
    #[serde(default)]
    pub endpoint: Option<String>,
    pub token: String,
}

impl std::fmt::Debug for StreamServerUpdate {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // The token is a credential: never printed.
        f.debug_struct("StreamServerUpdate")
            .field("stream_key", &self.stream_key)
            .field("endpoint", &self.endpoint)
            .finish_non_exhaustive()
    }
}

/// `STREAM_DELETE`: the stream ended, or we cannot watch it (`reason`, e.g.
/// `stream_full`, `unauthorized`).
#[derive(Debug, Clone, Deserialize)]
pub struct StreamDelete {
    pub stream_key: String,
    #[serde(default)]
    pub reason: Option<String>,
    #[serde(default)]
    pub unavailable: bool,
}

/// `GUILD_ROLE_CREATE` and `GUILD_ROLE_UPDATE`.
#[derive(Debug, Clone, Deserialize)]
pub struct GuildRoleUpdate {
    pub guild_id: String,
    pub role: Role,
}

/// `GUILD_ROLE_DELETE`.
#[derive(Debug, Clone, Deserialize)]
pub struct GuildRoleDelete {
    pub guild_id: String,
    pub role_id: String,
}

/// `GUILD_MEMBER_UPDATE`: the member (roles, nickname, timeout) with its server.
#[derive(Debug, Clone, Deserialize)]
pub struct GuildMemberUpdate {
    pub guild_id: String,
    #[serde(flatten)]
    pub member: GuildMember,
}

/// `GUILD_MEMBERS_CHUNK`: members found by a search (op 8).
#[derive(Debug, Clone, Deserialize)]
pub struct GuildMembersChunk {
    pub guild_id: String,
    #[serde(default)]
    pub members: Vec<GuildMember>,
}

/// `GUILD_DELETE`: we left the server (or it is temporarily unavailable).
#[derive(Debug, Clone, Deserialize)]
pub struct GuildDelete {
    pub id: String,
    #[serde(default)]
    pub unavailable: bool,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Ready {
    pub user: User,
    pub session_id: String,
    #[serde(default)]
    pub resume_gateway_url: Option<String>,
    #[serde(default)]
    pub guilds: Vec<Guild>,
    #[serde(default)]
    pub private_channels: Vec<Channel>,
    #[serde(default)]
    pub users: Vec<User>,
    /// Our member in each server, in the order of `guilds`.
    #[serde(default)]
    pub merged_members: Vec<Vec<GuildMember>>,
    /// Friends, friend requests and blocked people.
    #[serde(default)]
    pub relationships: Vec<Relationship>,
    /// The status of our friends (with `capabilities: 0`).
    #[serde(default)]
    pub presences: Vec<PresenceUpdate>,
    /// Where we stopped reading, per channel, and how many mentions wait.
    #[serde(default, deserialize_with = "entries")]
    pub read_state: Vec<ReadState>,
    /// Our notification and mute settings per server (and for DMs).
    #[serde(default, deserialize_with = "entries")]
    pub user_guild_settings: Vec<GuildNotifySettings>,
}

/// A list Discord sends either as it is or as `{"entries": [...]}`
/// (versioned read states and settings); anything else is an empty list.
fn entries<'de, D, T>(d: D) -> Result<Vec<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: serde::de::DeserializeOwned,
{
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Shape<T> {
        List(Vec<T>),
        Wrapped { entries: Vec<T> },
        Other(serde::de::IgnoredAny),
    }
    Ok(match Shape::<T>::deserialize(d)? {
        Shape::List(v) | Shape::Wrapped { entries: v } => v,
        Shape::Other(_) => Vec::new(),
    })
}

/// A Discord ID sent as a string or a number (`0`: none).
fn lenient_id<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    Ok(match serde_json::Value::deserialize(d)? {
        serde_json::Value::String(s)
            if !s.is_empty() && s.len() <= 20 && s.bytes().all(|b| b.is_ascii_digit()) =>
        {
            Some(s)
        }
        serde_json::Value::Number(n) => n.as_u64().filter(|n| *n > 0).map(|n| n.to_string()),
        _ => None,
    })
}

/// Where we stopped reading a channel (`read_state` in READY).
#[derive(Debug, Clone, Deserialize)]
pub struct ReadState {
    /// The channel (for type 0).
    pub id: String,
    #[serde(default, deserialize_with = "lenient_id")]
    pub last_message_id: Option<String>,
    #[serde(default)]
    pub mention_count: u32,
    /// 0: a channel; other types (server events, notification centre)
    /// are ignored.
    #[serde(default)]
    pub read_state_type: u8,
}

/// When a mute ends (`None`: until turned off).
#[derive(Debug, Clone, Default, Deserialize)]
pub struct MuteConfig {
    #[serde(default)]
    pub end_time: Option<String>,
}

/// Our notification settings for a channel inside a server.
#[derive(Debug, Clone, Deserialize)]
pub struct ChannelNotifySettings {
    pub channel_id: String,
    #[serde(default)]
    pub muted: bool,
    #[serde(default)]
    pub mute_config: Option<MuteConfig>,
    /// 0 every message, 1 only mentions, 2 nothing, 3 as the server.
    #[serde(default = "inherit")]
    pub message_notifications: u8,
}

fn inherit() -> u8 {
    3
}

/// Our notification settings for a server (`guild_id: None`: the direct
/// messages). From READY and `USER_GUILD_SETTINGS_UPDATE`.
#[derive(Debug, Clone, Deserialize)]
pub struct GuildNotifySettings {
    #[serde(default)]
    pub guild_id: Option<String>,
    #[serde(default)]
    pub muted: bool,
    #[serde(default)]
    pub mute_config: Option<MuteConfig>,
    /// 0 every message, 1 only mentions, 2 nothing, 3 the server's default.
    #[serde(default = "inherit")]
    pub message_notifications: u8,
    #[serde(default)]
    pub suppress_everyone: bool,
    #[serde(default)]
    pub suppress_roles: bool,
    #[serde(default)]
    pub channel_overrides: Vec<ChannelNotifySettings>,
}

/// `MESSAGE_ACK`: a channel was read (on this or another device).
#[derive(Debug, Clone, Deserialize)]
pub struct MessageAck {
    pub channel_id: String,
    #[serde(default, deserialize_with = "lenient_id")]
    pub message_id: Option<String>,
    #[serde(default)]
    pub mention_count: u32,
}

/// What a person is to us (`type` of a relationship).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RelationKind {
    Friend,
    Blocked,
    /// They sent us a friend request.
    Incoming,
    /// We sent them a friend request.
    Outgoing,
}

impl RelationKind {
    /// `None` for kinds Rico does not show (5 "implicit" and anything new).
    pub fn from_code(code: u8) -> Option<Self> {
        match code {
            1 => Some(Self::Friend),
            2 => Some(Self::Blocked),
            3 => Some(Self::Incoming),
            4 => Some(Self::Outgoing),
            _ => None,
        }
    }
}

/// A relationship, in READY and in `RELATIONSHIP_ADD`, `_UPDATE` and
/// `_REMOVE` (the last two without `user`). Its `id` is the person's.
#[derive(Debug, Clone, Deserialize)]
pub struct Relationship {
    pub id: String,
    /// See [`RelationKind::from_code`]; missing = unknown, never a friend.
    #[serde(rename = "type", default)]
    pub kind: u8,
    #[serde(default)]
    pub user: Option<User>,
    /// The nickname we gave them (only we see it). Missing: not said;
    /// `null`: none.
    #[serde(default, deserialize_with = "said")]
    pub nickname: Option<Option<String>>,
    /// We ignore them: their messages are hidden, without them knowing.
    #[serde(default)]
    pub user_ignored: Option<bool>,
}

/// Tells a `null` (`Some(None)`) from a missing field.
fn said<'de, D: serde::Deserializer<'de>, T: Deserialize<'de>>(d: D) -> Result<Option<T>, D::Error> {
    T::deserialize(d).map(Some)
}

/// An invite to a server, as Discord describes it before one joins.
#[derive(Debug, Clone, Deserialize)]
pub struct Invite {
    pub code: String,
    /// Missing in the invites to a group or from a friend.
    #[serde(default)]
    pub guild: Option<InviteGuild>,
    #[serde(default)]
    pub channel: Option<InviteChannel>,
    #[serde(default)]
    pub approximate_member_count: Option<u64>,
    #[serde(default)]
    pub approximate_presence_count: Option<u64>,
    /// In the answer to joining: the server's rules are still to accept.
    #[serde(default)]
    pub show_verification_form: bool,
}

#[derive(Debug, Clone, Deserialize)]
pub struct InviteGuild {
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub icon: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct InviteChannel {
    #[serde(default)]
    pub name: Option<String>,
}

/// Someone came into a private group, or went out of it.
#[derive(Debug, Clone, Deserialize)]
pub struct RecipientEvent {
    pub channel_id: String,
    pub user: User,
}

/// Only the ID of a user (presences carry a partial user).
#[derive(Debug, Clone, Deserialize)]
pub struct UserId {
    pub id: String,
}

/// `PRESENCE_UPDATE`, and the presences in READY.
#[derive(Debug, Clone, Deserialize)]
pub struct PresenceUpdate {
    pub user: UserId,
    /// Present for presences inside a server: Rico uses only the others
    /// (friends).
    #[serde(default)]
    pub guild_id: Option<String>,
    #[serde(default)]
    pub status: String,
    #[serde(default)]
    pub activities: Vec<super::member_list::Activity>,
}

/// Discord GIF search result (`/gifs/search`, `/gifs/trending-gifs`).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct GifResult {
    /// GIF page: the link that is sent in the message.
    pub url: String,
    /// File in the requested format (`tinygif`: small GIF for the grid).
    pub src: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub width: u32,
    #[serde(default)]
    pub height: u32,
}

#[cfg(test)]
mod special_tests {
    use super::*;
    use serde_json::json;

    fn message(more: serde_json::Value) -> Message {
        let mut m = json!({"id": "1", "channel_id": "2", "author": {"id": "3"}});
        m.as_object_mut()
            .unwrap()
            .extend(more.as_object().unwrap().clone());
        serde_json::from_value(m).unwrap()
    }

    #[test]
    fn polls() {
        let m = message(json!({"poll": {
            "question": {"text": "When?"},
            "answers": [
                {"answer_id": 1, "poll_media": {"text": null, "emoji": {"name": "🦀"}}},
                {"answer_id": 2, "poll_media": {"text": "b"}},
                {"broken": true}
            ],
            "expiry": "2027-01-02T12:00:00+00:00", "allow_multiselect": true, "layout_type": 1,
            "results": {"is_finalized": false, "answer_counts": [{"id": 2, "count": 3, "me_voted": true}]}
        }}));
        let p = m.poll.unwrap();
        assert_eq!(p.answers.len(), 2);
        assert_eq!((p.votes(1), p.votes(2)), ((0, false), (3, true)));
        let at = |s| crate::text::parse_ts(s).unwrap();
        assert!(!p.is_over(at("2027-01-02T11:59:00+00:00")));
        assert!(p.is_over(at("2027-01-02T12:00:00+00:00")));
        assert_eq!(p.time_left(at("2027-01-02T06:30:00+00:00")).unwrap(), "5 h left");
        assert_eq!(p.time_left(at("2026-12-30T06:30:00+00:00")).unwrap(), "3 d left");
        // Not readable: the message stays.
        assert!(message(json!({"poll": 5, "content": "x"})).poll.is_none());
        let many: Vec<_> = (0..500).map(|i| json!({"answer_id": i})).collect();
        let m = message(json!({"poll": {"answers": many}}));
        assert_eq!(m.poll.unwrap().answers.len(), MAX_ANSWERS);
    }

    #[test]
    fn forwarded_messages() {
        let m = message(json!({
            "message_reference": {"type": 1, "channel_id": "9"},
            "message_snapshots": [{"message": {
                "content": "hello", "timestamp": "2027-01-01T10:00:00+00:00",
                "message_snapshots": [{"message": {"content": "inside"}}],
                "attachments": [{"filename": "a.png"}]
            }}]
        }));
        let f = m.forwarded.as_ref().unwrap();
        assert_eq!((f.content.as_str(), f.attachments.len()), ("hello", 1));
        assert!(f.forwarded.is_none());
        assert_eq!(m.with_forwarded().count(), 2);
        // Two forwarded messages never share the spoilers revealed.
        let other = message(json!({"message_snapshots": [{"message": {}}]}));
        assert_ne!(other.forwarded.unwrap().id, f.id);
        for odd in [json!([]), json!(null), json!([5]), json!([{"message": null}])] {
            assert!(message(json!({"message_snapshots": odd})).forwarded.is_none());
        }
    }

    #[test]
    fn voice_messages_and_stickers() {
        let m = message(json!({
            "attachments": [{"duration_secs": 2.5, "waveform": "AP+A"}, {"waveform": "!!", "duration_secs": "x"}],
            "sticker_items": [{"id": "5", "name": "Wave", "format_type": 1}, {"name": "no id"}]
        }));
        assert!(m.attachments[0].is_voice() && !m.attachments[1].is_voice());
        assert_eq!(m.attachments[0].bars(3), [0.0, 1.0, 128.0 / 255.0]);
        // More bars than levels, or levels that cannot be read.
        assert_eq!(m.attachments[0].bars(6).len(), 6);
        assert_eq!(m.attachments[1].bars(4), [0.0; 4]);
        assert_eq!(m.sticker_items.len(), 1);
        let url = |kind: u8, id: &str| {
            crate::media::sticker_url(&Sticker {
                id: id.into(),
                name: String::new(),
                format_type: kind,
            })
        };
        assert!(url(1, "5").unwrap().contains("/5.png"));
        assert!(url(4, "5").unwrap().ends_with("/5.gif"));
        assert!(url(3, "5").is_none() && url(1, "../x").is_none());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn relationships_and_presences_in_ready() {
        let r: Ready = serde_json::from_str(
            r#"{"user": {"id": "1", "username": "me"}, "session_id": "s",
                "relationships": [
                    {"id": "2", "type": 1, "user": {"id": "2", "username": "ada"}, "nickname": null},
                    {"id": "3", "type": 3, "user": {"id": "3", "username": "bob"}},
                    {"id": "4", "type": 5},
                    {"id": "5"}
                ],
                "presences": [{"user": {"id": "2"}, "status": "idle",
                    "activities": [{"type": 4, "name": "Custom Status", "state": "away"}]}]}"#,
        )
        .unwrap();
        let kinds: Vec<_> = r
            .relationships
            .iter()
            .map(|x| RelationKind::from_code(x.kind))
            .collect();
        assert_eq!(
            kinds,
            [
                Some(RelationKind::Friend),
                Some(RelationKind::Incoming),
                None,
                None
            ]
        );
        assert_eq!(r.presences[0].user.id, "2");
        assert_eq!(r.presences[0].status, "idle");
        assert!(r.presences[0].guild_id.is_none());
    }

    #[test]
    fn permissions_in_the_payloads() {
        let g: Guild = serde_json::from_str(
            r#"{"id": "100", "owner_id": "1",
                "roles": [{"id": "100", "name": "@everyone", "permissions": "1024"}],
                "channels": [{"id": "5", "type": 0, "permission_overwrites": [
                    {"id": "100", "type": 0, "allow": "0", "deny": "1024"},
                    {"id": "x", "type": "something new", "allow": "0", "deny": "0"}
                ]}]}"#,
        )
        .unwrap();
        assert_eq!(g.owner_id(), Some("1"));
        assert_eq!(g.roles[0].permissions, crate::permissions::VIEW_CHANNEL);
        // The unknown overwrite is skipped, the channel is kept.
        assert_eq!(g.channels[0].permission_overwrites.len(), 1);
        let u: GuildMemberUpdate = serde_json::from_str(
            r#"{"guild_id": "100", "user": {"id": "1", "username": "me"}, "roles": ["7"],
                "communication_disabled_until": null}"#,
        )
        .unwrap();
        assert_eq!(u.member.id(), Some("1"));
        assert_eq!(u.member.roles, vec!["7"]);
    }

    #[test]
    fn message_with_reply_and_reactions() {
        let json = r#"{
            "id": "5", "channel_id": "1", "content": "ok",
            "author": {"id": "2", "username": "giulia"},
            "referenced_message": {"id": "4", "content": "domanda?", "author": {"id": "3", "username": "marco"}},
            "reactions": [
                {"count": 2, "me": true, "emoji": {"id": null, "name": "👍"}},
                {"count": 1, "me": false, "emoji": {"id": "99", "name": "ferris"}}
            ]
        }"#;
        let m: Message = serde_json::from_str(json).unwrap();
        assert_eq!(m.referenced_message.as_ref().unwrap().content, "domanda?");
        assert_eq!(m.reactions[0].emoji.label(), "👍");
        assert_eq!(m.reactions[1].emoji.label(), ":ferris:");
        // A reply to a deleted message has `referenced_message: null`.
        let m: Message = serde_json::from_str(
            r#"{"id":"6","channel_id":"1","author":{"id":"2"},"referenced_message":null}"#,
        )
        .unwrap();
        assert!(m.referenced_message.is_none());
    }

    #[test]
    fn bot_cards_are_read_tolerantly_and_bounded() {
        let long = "x".repeat(5000);
        let fields: Vec<_> = (0..40)
            .map(|i| json!({"name": format!("f{i}"), "value": "v", "inline": true}))
            .collect();
        let embeds: Vec<_> = (0..15)
            .map(|_| {
                json!({
                    "type": "rich", "title": long, "description": long, "color": 5814783,
                    "author": {"name": "Bot"}, "footer": {"text": "foot"}, "fields": fields,
                    "timestamp": "2026-11-26T10:00:00+00:00"
                })
            })
            .collect();
        let m: Message = serde_json::from_value(json!({
            "id": "5", "channel_id": "1", "content": "",
            "author": {"id": "2", "username": "bot"},
            "timestamp": "2026-11-26T10:00:00+00:00",
            "embeds": embeds,
            "attachments": [{"id": "9", "filename": "a.png", "flags": 8}]
        }))
        .unwrap();
        assert_eq!(m.embeds.len(), MAX_EMBEDS);
        let e = &m.embeds[0];
        assert_eq!(e.title.as_ref().map(|t| t.chars().count()), Some(256));
        assert_eq!(e.description.as_ref().map(|t| t.chars().count()), Some(4096));
        assert_eq!(e.fields.len(), MAX_EMBED_FIELDS);
        assert_eq!(e.color, Some(0x58_B9_FF));
        assert!(m.attachments[0].is_spoiler());

        // Wrong types lose only what is wrong, never the message.
        let m: Message = serde_json::from_value(json!({
            "id": "6", "channel_id": "1", "content": "",
            "author": {"id": "2", "username": "bot"},
            "timestamp": "2026-11-26T10:00:00+00:00",
            "embeds": [
                {"type": "rich", "title": 5, "color": -1, "fields": [{"name": null, "value": {}}, 3]},
                "not an embed",
                {"type": "rich", "color": 99999999999u64}
            ],
            "attachments": [{"id": "9", "filename": "SPOILER_a.png", "flags": "x"}]
        }))
        .unwrap();
        assert_eq!(m.embeds.len(), 2);
        assert_eq!(m.embeds[0].title, None);
        assert_eq!(m.embeds[0].color, None);
        assert_eq!(m.embeds[0].fields.len(), 1);
        assert_eq!(m.embeds[1].color, None);
        assert!(m.attachments[0].is_spoiler());
        // An update without embeds, or with `null`, leaves them as they are.
        let u: MessageUpdate =
            serde_json::from_value(json!({"id": "6", "channel_id": "1", "embeds": null})).unwrap();
        assert!(u.embeds.is_none());
    }

    #[test]
    fn tenor_gif_embed() {
        let json = r#"{
            "id": "7", "channel_id": "1", "content": "https://tenor.com/view/gatto-12345",
            "author": {"id": "2", "username": "giulia"},
            "embeds": [{
                "type": "gifv", "url": "https://tenor.com/view/gatto-12345",
                "provider": {"name": "Tenor", "url": "https://tenor.co"},
                "thumbnail": {"url": "https://media.tenor.com/abcAAAAe/gatto.png",
                    "proxy_url": "https://images-ext-1.discordapp.net/external/x/https/media.tenor.com/abcAAAAe/gatto.png",
                    "width": 498, "height": 280, "placeholder": "x", "flags": 0},
                "video": {"url": "https://media.tenor.com/abcAAAPo/gatto.mp4", "width": 498, "height": 280}
            }]
        }"#;
        let m: Message = serde_json::from_str(json).unwrap();
        let e = &m.embeds[0];
        assert_eq!(e.kind.as_deref(), Some("gifv"));
        assert_eq!(
            e.video.as_ref().unwrap().url,
            "https://media.tenor.com/abcAAAPo/gatto.mp4"
        );
        assert_eq!(e.provider.as_ref().unwrap().name.as_deref(), Some("Tenor"));
    }

    #[test]
    fn image_attachments() {
        let img: Attachment = serde_json::from_str(
            r#"{"id":"1","filename":"Foto.JPG","size":10,"url":"https://cdn.discordapp.com/a","proxy_url":"https://media.discordapp.net/a","width":800,"height":600}"#,
        )
        .unwrap();
        assert!(img.is_image());
        let svg: Attachment = serde_json::from_str(
            r#"{"filename":"x.svg","content_type":"image/svg+xml","width":10,"height":10}"#,
        )
        .unwrap();
        assert!(!svg.is_image());
        let zip: Attachment = serde_json::from_str(r#"{"filename":"log.zip","size":5}"#).unwrap();
        assert!(!zip.is_image());
    }

    #[test]
    fn snowflakes_sorted_as_numbers() {
        assert_eq!(cmp_snowflake("99", "100"), Ordering::Less);
        assert_eq!(cmp_snowflake("200", "100"), Ordering::Greater);
    }

    #[test]
    fn ready_in_both_formats() {
        let json = r#"{
            "user": {"id": "1", "username": "tommaso", "global_name": null},
            "session_id": "abc",
            "resume_gateway_url": "wss://gateway-us-east1-b.discord.gg",
            "guilds": [
                {"id": "10", "name": "Classico", "channels": [{"id": "11", "type": 0, "name": "general"}]},
                {"id": "20", "properties": {"name": "Con capabilities"}, "channels": []},
                {"id": "30", "unavailable": true}
            ],
            "private_channels": [
                {"id": "40", "type": 1, "recipient_ids": ["2"], "last_message_id": "500"}
            ],
            "users": [{"id": "2", "username": "giulia", "global_name": "Giulia"}],
            "campo_nuovo_sconosciuto": {"x": 1}
        }"#;
        let r: Ready = serde_json::from_str(json).unwrap();
        assert_eq!(r.guilds[0].name(), "Classico");
        assert_eq!(r.guilds[1].name(), "Con capabilities");
        assert_eq!(r.guilds[2].name(), "…");
        assert_eq!(r.private_channels[0].recipient_ids, vec!["2"]);
        assert_eq!(r.users[0].display_name(), "Giulia");
        assert_eq!(r.user.display_name(), "tommaso");
    }
}
