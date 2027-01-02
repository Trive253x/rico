//! REST API client (history, sending messages, profile).

use crate::discord::components::CommandIndex;
use crate::discord::models::Invite;
use std::fmt::{self, Write as _};
use std::{sync::Arc, time::Duration};

use anyhow::{bail, Context, Result};
use reqwest::{
    header::{HeaderValue, AUTHORIZATION, CONTENT_TYPE},
    Method, StatusCode,
};
use serde::{de::DeserializeOwned, Deserialize};
use serde_json::{json, Value};

use super::models::{
    Channel, Emoji, GifResult, GuildNotifySettings, Message, PinsPage, PostsPage, SearchPage, ThreadList,
    User, UserProfile, MAX_PINS_PAGE, MAX_SEARCH_PAGE, SEARCH_NOT_READY,
};
use super::USER_AGENT;

const API: &str = "https://discord.com/api/v10";
/// Longest timeout Discord allows (28 days).
pub const MAX_TIMEOUT_SECS: u64 = 28 * 24 * 3600;

/// What a moderator can do to a member (see [`Rest::moderate`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ModAction {
    /// Server mute (`true`) or unmute in voice.
    Mute(bool),
    /// Server deafen or undeafen in voice.
    Deafen(bool),
    /// Move to another voice channel.
    Move(String),
    /// Out of the voice channel.
    Disconnect,
    /// Timeout for this many seconds, or `None` to remove it.
    Timeout(Option<u64>),
    Kick,
    Ban,
}
pub const HISTORY_PAGE: usize = 50;

/// Most files in one message (Discord's limit).
pub const MAX_UPLOAD_FILES: usize = 10;
/// Most bytes of all the files of one message: Discord's limit without Nitro
/// (20 MB a file since August 2026, here for the whole message). Bigger uploads
/// are refused here, before reading them.
pub const MAX_UPLOAD_BYTES: u64 = 20 * 1024 * 1024;
/// Longest message text Discord accepts without Nitro.
pub const MAX_MESSAGE_CHARS: usize = 2000;

/// Body of a request.
enum Body<'a> {
    Json(&'a Value),
    Multipart(Multipart),
}

/// A `multipart/form-data` body, ready to send.
struct Multipart {
    content_type: String,
    bytes: bytes::Bytes,
}

/// A file to upload: the name Discord shows (no path) and its bytes.
#[derive(Clone)]
pub struct Upload {
    pub filename: String,
    pub bytes: bytes::Bytes,
}

impl fmt::Debug for Upload {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // Never the content: only the name and the size.
        write!(f, "Upload({:?}, {} bytes)", self.filename, self.bytes.len())
    }
}

/// What to send in a channel.
#[derive(Debug, Clone, Default)]
pub struct Outgoing {
    pub content: String,
    /// Message being replied to.
    pub reply_to: Option<String>,
    /// The author of the message being replied to gets a notification.
    pub ping_reply: bool,
    pub files: Vec<Upload>,
}

/// Cleans up a pasted token (spaces, quotes) and rejects unusable ones.
pub fn clean_token(raw: &str) -> std::result::Result<String, String> {
    let token = raw.trim().trim_matches('"').trim().to_string();
    if token.is_empty() {
        return Err(crate::i18n::t("Paste the token first.", "Incolla prima il token.").into());
    }
    if token.starts_with("Bot ") {
        return Err(crate::i18n::t(
            "Bot tokens are not supported: a user account token is needed.",
            "I token dei bot non sono supportati: serve il token di un account utente.",
        )
        .into());
    }
    if token.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(crate::i18n::t(
            "The token contains spaces or invalid characters.",
            "Il token contiene spazi o caratteri non validi.",
        )
        .into());
    }
    Ok(token)
}

/// Error for an invalid token, recognisable with `err.is::<Unauthorized>()`.
#[derive(Debug)]
pub struct Unauthorized;

impl fmt::Display for Unauthorized {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(crate::i18n::t(
            "invalid or expired token",
            "token non valido o scaduto",
        ))
    }
}

impl std::error::Error for Unauthorized {}

/// HTTP 404: the resource does not exist (or not yet, as a stream preview).
#[derive(Debug)]
pub struct NotFound;

impl fmt::Display for NotFound {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(crate::i18n::t("not found", "non trovato"))
    }
}

impl std::error::Error for NotFound {}

/// Any other refusal of the API: the status, Discord's error code and
/// whether it asks for a captcha, recognisable with `err.downcast_ref`.
#[derive(Debug)]
pub struct ApiError {
    pub status: u16,
    /// Discord's JSON error code (`code`), if any.
    pub code: Option<u64>,
    /// Discord wants a captcha solved (Rico never solves one).
    pub captcha: bool,
    /// The start of the answer, for the log and the status bar.
    text: String,
}

impl ApiError {
    fn new(status: u16, body: &str) -> Self {
        let json: Option<Value> = serde_json::from_str(body).ok();
        Self {
            status,
            code: json.as_ref().and_then(|v| v["code"].as_u64()),
            captcha: json
                .as_ref()
                .is_some_and(|v| v.get("captcha_key").is_some() || v.get("captcha_sitekey").is_some()),
            text: body.chars().take(200).collect(),
        }
    }
}

impl fmt::Display for ApiError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "HTTP {}: {}", self.status, self.text)
    }
}

impl std::error::Error for ApiError {}

/// Longest Discord username.
const MAX_USERNAME: usize = 32;

/// The username to send a friend request to, as Discord writes it (lower
/// case): 2–32 letters, digits, `_` and `.`. Display names are not
/// usernames: the error says so.
pub fn friend_username(raw: &str) -> std::result::Result<String, String> {
    use crate::i18n::t;
    let name = raw.trim().trim_start_matches('@').to_lowercase();
    if name.is_empty() {
        return Err(t("Write a username first.", "Scrivi prima un nome utente.").into());
    }
    if name.contains('#') {
        return Err(t(
            "Old names with # are no longer used: write the username.",
            "I vecchi nomi con # non si usano più: scrivi il nome utente.",
        )
        .into());
    }
    let ok = (2..=MAX_USERNAME).contains(&name.chars().count())
        && name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '.');
    if !ok {
        return Err(t(
            "Not a username: 2 to 32 letters, digits, _ or . (the display name does not work).",
            "Non è un nome utente: da 2 a 32 lettere, cifre, _ o . (il nome visualizzato non va bene).",
        )
        .into());
    }
    Ok(name)
}

/// What to tell the user when a friend action fails.
pub fn friend_error(e: &anyhow::Error) -> String {
    use crate::i18n::t;
    let Some(api) = e.downcast_ref::<ApiError>() else {
        return format!("{e:#}");
    };
    if api.captcha {
        return t(
            "Discord asks for a captcha for this: do it once from the official client.",
            "Discord chiede un captcha per questa azione: falla una volta dal client ufficiale.",
        )
        .into();
    }
    match api.code {
        Some(80004) => t(
            "No one has this username: check it (it is not the display name).",
            "Nessuno ha questo nome utente: controllalo (non è il nome visualizzato).",
        )
        .into(),
        Some(80000) => t(
            "This person does not accept friend requests.",
            "Questa persona non accetta richieste di amicizia.",
        )
        .into(),
        Some(80003) => t(
            "You cannot add yourself as a friend.",
            "Non puoi aggiungere te stesso agli amici.",
        )
        .into(),
        Some(80007) => t("You are already friends.", "Siete già amici.").into(),
        _ => format!("{e:#}"),
    }
}

/// Cheap to clone: the HTTP client shares the connection pool.
#[derive(Clone)]
pub struct Rest {
    http: reqwest::Client,
    auth: Arc<HeaderValue>,
}

impl Rest {
    pub fn new(token: &str) -> Result<Self> {
        let http = reqwest::Client::builder()
            .user_agent(USER_AGENT)
            .timeout(Duration::from_secs(20))
            // The token goes only to the API: a redirect is an error, never
            // followed (wherever it points).
            .redirect(reqwest::redirect::Policy::none())
            .https_only(true)
            .build()?;
        let mut auth = HeaderValue::from_str(token)?;
        // Keeps the token out of any reqwest debug log.
        auth.set_sensitive(true);
        Ok(Self {
            http,
            auth: Arc::new(auth),
        })
    }

    async fn call<T: DeserializeOwned>(&self, method: Method, path: &str, body: Option<&Value>) -> Result<T> {
        self.request(method, path, body.map(Body::Json)).await
    }

    /// As [`call`](Self::call), but never again by itself: for what Discord
    /// watches most against spam (joining servers, making groups).
    async fn call_once<T: DeserializeOwned>(
        &self,
        method: Method,
        path: &str,
        body: Option<&Value>,
    ) -> Result<T> {
        self.request_up_to(1, method, path, body.map(Body::Json)).await
    }

    async fn request<T: DeserializeOwned>(
        &self,
        method: Method,
        path: &str,
        body: Option<Body<'_>>,
    ) -> Result<T> {
        self.request_up_to(3, method, path, body).await
    }

    async fn request_up_to<T: DeserializeOwned>(
        &self,
        times: u32,
        method: Method,
        path: &str,
        body: Option<Body<'_>>,
    ) -> Result<T> {
        // Rate limit: on 429 wait `retry_after` and try again (at most
        // `times`). A 429 means Discord did not carry out the request, so
        // trying again cannot duplicate a message.
        for time in 1..=times {
            let mut req = self
                .http
                .request(method.clone(), format!("{API}{path}"))
                .header(AUTHORIZATION, (*self.auth).clone());
            match &body {
                Some(Body::Json(v)) => req = req.json(v),
                Some(Body::Multipart(m)) => {
                    req = req
                        .header(CONTENT_TYPE, m.content_type.as_str())
                        // `Bytes`: each attempt shares the same buffer, no copy.
                        .body(m.bytes.clone());
                }
                None => {}
            }
            // Errors without the address: it can hold the words searched.
            let resp = req.send().await.map_err(reqwest::Error::without_url)?;
            let status = resp.status();

            if status == StatusCode::TOO_MANY_REQUESTS {
                if time == times {
                    break;
                }
                let retry = resp
                    .json::<Value>()
                    .await
                    .ok()
                    .and_then(|v| v["retry_after"].as_f64())
                    .unwrap_or(1.0);
                tokio::time::sleep(Duration::from_secs_f64(retry.clamp(0.1, 30.0))).await;
                continue;
            }
            if status == StatusCode::UNAUTHORIZED {
                return Err(Unauthorized.into());
            }
            if status == StatusCode::NOT_FOUND {
                return Err(NotFound.into());
            }
            if status == StatusCode::FORBIDDEN {
                bail!(crate::i18n::t(
                    "Discord refused: you don't have the permission",
                    "Discord ha rifiutato: non hai il permesso"
                ));
            }
            if !status.is_success() {
                let text = resp.text().await.unwrap_or_default();
                return Err(ApiError::new(status.as_u16(), &text).into());
            }
            // 204 No Content (kick, ban…): an empty body reads as `null`.
            let body = resp.bytes().await.map_err(reqwest::Error::without_url)?;
            let body: &[u8] = if body.is_empty() { b"null" } else { &body };
            return Ok(serde_json::from_slice::<T>(body)?);
        }
        bail!(crate::i18n::t(
            "too many requests: try again shortly",
            "troppe richieste: riprova tra poco"
        ))
    }

    pub async fn me(&self) -> Result<User> {
        self.call(Method::GET, "/users/@me", None).await
    }

    /// Profile of a user, with the server part if `guild_id` is given. Asked
    /// only when the user opens a profile.
    pub async fn profile(&self, user_id: &str, guild_id: Option<&str>) -> Result<UserProfile> {
        if !crate::media::valid_id(user_id) || guild_id.is_some_and(|g| !crate::media::valid_id(g)) {
            anyhow::bail!("invalid id");
        }
        let mut path = format!("/users/{user_id}/profile?with_mutual_guilds=false&with_mutual_friends=false");
        if let Some(g) = guild_id {
            path.push_str("&guild_id=");
            path.push_str(g);
        }
        self.call(Method::GET, &path, None).await
    }

    /// Address of the preview image of a Go Live stream, updated by Discord
    /// every few minutes. `None` while there is no preview yet. Asked only
    /// when the user opens it.
    pub async fn stream_preview(
        &self,
        guild_id: Option<&str>,
        channel_id: &str,
        user_id: &str,
    ) -> Result<Option<String>> {
        #[derive(Deserialize)]
        struct Preview {
            url: String,
        }
        let key = crate::media::stream_key(guild_id, channel_id, user_id).context("invalid id")?;
        match self
            .call::<Preview>(Method::GET, &format!("/streams/{key}/preview"), None)
            .await
        {
            Ok(p) if crate::media::is_stream_preview_url(&p.url) => Ok(Some(p.url)),
            Ok(_) => anyhow::bail!("unexpected preview address"),
            Err(e) if e.is::<NotFound>() => Ok(None),
            Err(e) => Err(e),
        }
    }

    /// Latest messages of the channel (newest first), or the ones before `before`.
    pub async fn messages(&self, channel_id: &str, before: Option<&str>) -> Result<Vec<Message>> {
        let mut path = format!("/channels/{channel_id}/messages?limit={HISTORY_PAGE}");
        if let Some(before) = before {
            path.push_str("&before=");
            path.push_str(before);
        }
        self.call(Method::GET, &path, None).await
    }

    /// The messages around `message_id`, that one included if it still
    /// exists (newest first).
    pub async fn messages_around(&self, channel_id: &str, message_id: &str) -> Result<Vec<Message>> {
        if !crate::media::valid_id(channel_id) || !crate::media::valid_id(message_id) {
            bail!("invalid id");
        }
        let path = format!("/channels/{channel_id}/messages?limit={HISTORY_PAGE}&around={message_id}");
        self.call(Method::GET, &path, None).await
    }

    /// Pinned messages of a channel, the latest pinned first, or the ones
    /// pinned before `before` (the `pinned_at` of the last one received).
    /// Asked only when the user opens the panel.
    pub async fn pins(&self, channel_id: &str, before: Option<&str>) -> Result<PinsPage> {
        self.call(Method::GET, &pins_path(channel_id, before)?, None)
            .await
    }

    /// Archived public threads of a channel, the latest archived first, or
    /// those archived before `before`. Asked only with a click.
    pub async fn archived_threads(&self, channel_id: &str, before: Option<&str>) -> Result<ThreadList> {
        self.call(Method::GET, &archived_path(channel_id, before)?, None)
            .await
    }

    /// The same for private threads: all of them for the moderators, else
    /// the ones we are in (only the first page, its next starts otherwise).
    pub async fn archived_private(
        &self,
        channel_id: &str,
        all: bool,
        before: Option<&str>,
    ) -> Result<ThreadList> {
        let what = if all {
            "threads/archived/private"
        } else {
            "users/@me/threads/archived/private"
        };
        let path = dated_path(channel_id, what, ARCHIVED_PAGE, before.filter(|_| all))?;
        let mut list: ThreadList = self.call(Method::GET, &path, None).await?;
        list.has_more &= all;
        Ok(list)
    }

    /// Starts a thread, from a message or not. This and the next ones only
    /// on a click of the user, and sent once.
    pub async fn new_thread(
        &self,
        channel_id: &str,
        message_id: Option<&str>,
        name: &str,
        private: bool,
    ) -> Result<Channel> {
        let (path, body) = match message_id {
            Some(m) => (
                channel_path(channel_id, &format!("/messages/{}/threads", valid(m)?))?,
                json!({ "name": name }),
            ),
            None => (
                channel_path(channel_id, "/threads")?,
                json!({ "name": name, "type": if private { 12 } else { 11 } }),
            ),
        };
        self.call_once(Method::POST, &path, Some(&body)).await
    }

    /// Writes a post in a forum.
    pub async fn new_post(&self, forum: &str, name: &str, content: &str, tags: &[String]) -> Result<Channel> {
        let body = json!({ "name": name, "applied_tags": tags, "message": { "content": content } });
        self.call_once(Method::POST, &channel_path(forum, "/threads")?, Some(&body))
            .await
    }

    pub async fn change_thread(&self, thread_id: &str, change: &ThreadChange) -> Result<Channel> {
        let body = match change {
            ThreadChange::Name(n) => json!({ "name": n }),
            ThreadChange::Archived(on) => json!({ "archived": on }),
            ThreadChange::Locked(on) => json!({ "locked": on }),
        };
        self.call_once(Method::PATCH, &channel_path(thread_id, "")?, Some(&body))
            .await
    }

    pub async fn delete_thread(&self, thread_id: &str) -> Result<()> {
        self.call_once::<Value>(Method::DELETE, &channel_path(thread_id, "")?, None)
            .await
            .map(drop)
    }

    /// What a thread we are in notifies (`THREAD_ALL` and the others).
    pub async fn set_thread_flags(&self, thread_id: &str, flags: u64) -> Result<()> {
        let path = channel_path(thread_id, "/thread-members/@me/settings")?;
        self.call::<Value>(Method::PATCH, &path, Some(&json!({ "flags": flags })))
            .await
            .map(drop)
    }

    /// Pins a message for everyone in the channel, or takes the pin away.
    pub async fn pin(&self, channel_id: &str, message_id: &str, on: bool) -> Result<()> {
        let path = channel_path(channel_id, &format!("/messages/pins/{}", valid(message_id)?))?;
        let method = if on { Method::PUT } else { Method::DELETE };
        self.call_once::<Value>(method, &path, None).await.map(drop)
    }

    /// Our notifications of a channel, a category or a conversation (no
    /// server). Discord answers with the settings of the whole place.
    pub async fn set_channel_notify(
        &self,
        guild_id: Option<&str>,
        channel_id: &str,
        change: Notify,
    ) -> Result<GuildNotifySettings> {
        let place = guild_id.map_or(Ok("@me"), valid)?;
        let mut all = serde_json::Map::new();
        all.insert(valid(channel_id)?.to_string(), change.body());
        self.call(
            Method::PATCH,
            &format!("/users/@me/guilds/{place}/settings"),
            Some(&json!({ "channel_overrides": all })),
        )
        .await
    }

    /// Joins or leaves a thread, only with a click.
    pub async fn join_thread(&self, thread_id: &str, join: bool) -> Result<()> {
        if !crate::media::valid_id(thread_id) {
            bail!("invalid id");
        }
        let method = if join { Method::PUT } else { Method::DELETE };
        let path = format!("/channels/{thread_id}/thread-members/@me");
        self.call::<Value>(method, &path, None).await.map(|_| ())
    }

    /// Searches the messages of a server, a channel or a conversation, the
    /// newest first, or the results older than `before`. Asked only when the
    /// user searches. A place Discord is still indexing is asked again a few
    /// times, after the wait it says.
    pub async fn search(&self, query: &SearchQuery, before: Option<&str>) -> Result<SearchPage> {
        self.indexed(&query.path(before)?).await
    }

    /// The posts of a forum, asked when it is opened or searched.
    pub async fn posts(&self, query: &PostQuery) -> Result<PostsPage> {
        self.indexed(&query.path()?).await
    }

    async fn indexed<T: DeserializeOwned>(&self, path: &str) -> Result<T> {
        for _ in 0..SEARCH_TRIES {
            let page: Value = self.call(Method::GET, path, None).await?;
            if page["code"] != SEARCH_NOT_READY {
                return serde_json::from_value(page).map_err(|_| anyhow::anyhow!("unreadable answer"));
            }
            let wait = page["retry_after"].as_f64().unwrap_or(2.0).clamp(1.0, 10.0);
            tokio::time::sleep(Duration::from_secs_f64(wait)).await;
        }
        bail!(crate::i18n::t(
            "Discord is still preparing the search here: try again shortly",
            "Discord sta ancora preparando la ricerca qui: riprova tra poco"
        ))
    }

    /// Trending GIFs (empty `query`) or search results, in the small format
    /// that fits the picker grid.
    pub async fn gifs(&self, query: &str) -> Result<Vec<GifResult>> {
        let query = query.trim();
        let path = if query.is_empty() {
            format!(
                "/gifs/trending-gifs?media_format=tinygif&provider=tenor&locale={}",
                crate::i18n::lang().code()
            )
        } else {
            format!(
                "/gifs/search?q={}&media_format=tinygif&provider=tenor&locale={}",
                encode_query(query),
                crate::i18n::lang().code()
            )
        };
        self.call(Method::GET, &path, None).await
    }

    /// Our account settings (type 1, with the server folders), base64 protobuf.
    pub async fn settings_proto(&self) -> Result<String> {
        let v: Value = self
            .call(Method::GET, "/users/@me/settings-proto/1", None)
            .await?;
        match v["settings"].as_str() {
            Some(s) => Ok(s.to_string()),
            None => bail!("settings missing from the answer"),
        }
    }

    /// Changes account settings: `settings` holds only the top-level fields
    /// to replace. With `required_data_version` Discord refuses the change if
    /// the settings changed meanwhile (`out_of_date`). Returns the settings
    /// after the change (or the current ones) and whether it was refused.
    pub async fn update_settings_proto(
        &self,
        settings: &str,
        required_data_version: Option<u32>,
    ) -> Result<(String, bool)> {
        let mut body = json!({ "settings": settings });
        if let Some(v) = required_data_version {
            body["required_data_version"] = json!(v);
        }
        let v: Value = self
            .call(Method::PATCH, "/users/@me/settings-proto/1", Some(&body))
            .await?;
        let out_of_date = v["out_of_date"].as_bool().unwrap_or(false);
        match v["settings"].as_str() {
            Some(s) => Ok((s.to_string(), out_of_date)),
            None => bail!("settings missing from the answer"),
        }
    }

    /// A moderation action on a member of a server, asked by the user from
    /// the user card (after a confirmation for the ones that remove someone).
    pub async fn moderate(&self, guild_id: &str, user_id: &str, action: &ModAction) -> Result<()> {
        if !crate::media::valid_id(guild_id) || !crate::media::valid_id(user_id) {
            bail!("invalid id");
        }
        let member = format!("/guilds/{guild_id}/members/{user_id}");
        let (method, path, body) = match action {
            ModAction::Mute(on) => (Method::PATCH, member, Some(json!({ "mute": on }))),
            ModAction::Deafen(on) => (Method::PATCH, member, Some(json!({ "deaf": on }))),
            ModAction::Move(channel_id) => {
                if !crate::media::valid_id(channel_id) {
                    bail!("invalid id");
                }
                (Method::PATCH, member, Some(json!({ "channel_id": channel_id })))
            }
            ModAction::Disconnect => (Method::PATCH, member, Some(json!({ "channel_id": null }))),
            ModAction::Timeout(seconds) => {
                let until = seconds.map(|s| {
                    let s = s.clamp(1, MAX_TIMEOUT_SECS);
                    (chrono::Utc::now() + chrono::Duration::seconds(s as i64)).to_rfc3339()
                });
                (
                    Method::PATCH,
                    member,
                    Some(json!({ "communication_disabled_until": until })),
                )
            }
            ModAction::Kick => (Method::DELETE, member, None),
            ModAction::Ban => (
                Method::PUT,
                format!("/guilds/{guild_id}/bans/{user_id}"),
                Some(json!({ "delete_message_seconds": 0 })),
            ),
        };
        self.call::<serde::de::IgnoredAny>(method, &path, body.as_ref())
            .await
            .map(|_| ())
    }

    /// Sends a message, with an optional reply and files. Never tried again
    /// after an uncertain outcome (timeout, connection lost): it could arrive
    /// twice.
    pub async fn send_message(&self, channel_id: &str, out: &Outgoing) -> Result<Message> {
        if !crate::media::valid_id(channel_id) {
            bail!("invalid id");
        }
        let payload = message_payload(channel_id, out)?;
        let path = format!("/channels/{channel_id}/messages");
        if out.files.is_empty() {
            self.call(Method::POST, &path, Some(&payload)).await
        } else {
            let body = multipart(&payload, &out.files)?;
            self.request(Method::POST, &path, Some(Body::Multipart(body)))
                .await
        }
    }

    /// The direct messages with someone: Discord gives back the existing
    /// conversation, or makes it. Only on a click of the user.
    pub async fn open_dm(&self, user_id: &str) -> Result<Channel> {
        if !crate::media::valid_id(user_id) {
            bail!("invalid id");
        }
        let body = json!({ "recipients": [user_id] });
        self.call(Method::POST, "/users/@me/channels", Some(&body)).await
    }

    /// We can make the phones of a private conversation ring (Discord may not
    /// allow it, e.g. with someone who is not a friend).
    pub async fn can_ring(&self, channel_id: &str) -> Result<bool> {
        #[derive(Deserialize)]
        struct Eligibility {
            #[serde(default)]
            ringable: bool,
        }
        let path = call_path(channel_id, "")?;
        let e: Eligibility = self.call(Method::GET, &path, None).await?;
        Ok(e.ringable)
    }

    /// Rings the others of a private conversation: the call must be on
    /// already. Only for a call the user started with a click.
    pub async fn ring(&self, channel_id: &str) -> Result<()> {
        let body = json!({ "recipients": null });
        self.call::<Value>(Method::POST, &call_path(channel_id, "/ring")?, Some(&body))
            .await
            .map(drop)
    }

    /// Stops our own ringing: the call is declined.
    pub async fn stop_ringing(&self, channel_id: &str) -> Result<()> {
        let body = json!({});
        self.call::<Value>(
            Method::POST,
            &call_path(channel_id, "/stop-ringing")?,
            Some(&body),
        )
        .await
        .map(drop)
    }

    /// Sends a friend request by username (only on a click of the user).
    pub async fn send_friend_request(&self, username: &str) -> Result<()> {
        let username = friend_username(username).map_err(anyhow::Error::msg)?;
        let body = json!({ "username": username, "discriminator": null });
        self.call::<Value>(Method::POST, "/users/@me/relationships", Some(&body))
            .await
            .map(drop)
    }

    /// Accepts a friend request (or asks the person to be friends).
    pub async fn accept_friend(&self, user_id: &str) -> Result<()> {
        if !crate::media::valid_id(user_id) {
            bail!("invalid id");
        }
        let body = json!({});
        self.call::<Value>(
            Method::PUT,
            &format!("/users/@me/relationships/{user_id}"),
            Some(&body),
        )
        .await
        .map(drop)
    }

    /// Ends a relationship: removes a friend, declines or cancels a request,
    /// unblocks.
    pub async fn remove_relationship(&self, user_id: &str) -> Result<()> {
        if !crate::media::valid_id(user_id) {
            bail!("invalid id");
        }
        self.call::<Value>(
            Method::DELETE,
            &format!("/users/@me/relationships/{user_id}"),
            None,
        )
        .await
        .map(drop)
    }

    /// The commands of the bots of a server, or of a private conversation
    /// with a bot. Asked when one first writes `/` there.
    pub async fn commands(&self, guild_id: Option<&str>, channel_id: &str) -> Result<CommandIndex> {
        let (place, id) = guild_id.map_or(("channels", channel_id), |g| ("guilds", g));
        if !crate::media::valid_id(id) {
            bail!("invalid id");
        }
        let path = format!("/{place}/{id}/application-command-index");
        let index: Value = self.call(Method::GET, &path, None).await?;
        CommandIndex::read(&index).ok_or_else(|| {
            anyhow::anyhow!(crate::i18n::t(
                "Discord is preparing the list: try again shortly",
                "Discord sta preparando l'elenco: riprova tra poco"
            ))
        })
    }

    /// Sends a bot what we clicked, wrote or filled in (only on an action of
    /// the user). Sent once: twice could do the same thing twice.
    pub async fn interact(&self, body: &Value) -> Result<()> {
        self.call_once::<Value>(Method::POST, "/interactions", Some(body))
            .await
            .map(drop)
    }

    /// Blocks someone; a friend is no longer one.
    pub async fn block(&self, user_id: &str) -> Result<()> {
        let body = json!({ "type": 2 });
        self.call::<Value>(Method::PUT, &relationship_path(user_id)?, Some(&body))
            .await
            .map(drop)
    }

    /// Ignores someone, or no longer.
    pub async fn ignore(&self, user_id: &str, ignored: bool) -> Result<()> {
        let method = if ignored { Method::PUT } else { Method::DELETE };
        let path = format!("{}/ignore", relationship_path(user_id)?);
        self.call::<Value>(method, &path, None).await.map(drop)
    }

    /// The nickname we give a friend; empty takes it away.
    pub async fn set_nickname(&self, user_id: &str, nickname: &str) -> Result<()> {
        let body = json!({ "nickname": Some(nickname).filter(|n| !n.is_empty()) });
        self.call::<Value>(Method::PATCH, &relationship_path(user_id)?, Some(&body))
            .await
            .map(drop)
    }

    /// Our note about someone, empty if there is none.
    pub async fn note(&self, user_id: &str) -> Result<String> {
        #[derive(Default, Deserialize)]
        struct Note {
            #[serde(default)]
            note: Option<String>,
        }
        match self.call::<Note>(Method::GET, &note_path(user_id)?, None).await {
            Ok(n) => Ok(n.note.unwrap_or_default()),
            Err(e) if e.is::<NotFound>() => Ok(String::new()),
            Err(e) => Err(e),
        }
    }

    pub async fn set_note(&self, user_id: &str, note: &str) -> Result<()> {
        let body = json!({ "note": note });
        self.call::<Value>(Method::PUT, &note_path(user_id)?, Some(&body))
            .await
            .map(drop)
    }

    /// What an invite leads to. Asked only when the user looks at it.
    pub async fn invite(&self, code: &str) -> Result<Invite> {
        let path = format!("{}?with_counts=true", invite_path(code)?);
        self.call_once(Method::GET, &path, None).await
    }

    /// Joins the server of an invite (only on a click of the user).
    pub async fn join(&self, code: &str) -> Result<Invite> {
        self.call_once(Method::POST, &invite_path(code)?, Some(&json!({})))
            .await
    }

    /// Makes a private group with these friends (only on a click of the user).
    pub async fn new_group(&self, people: &[String]) -> Result<Channel> {
        if people.len() < 2 || !people.iter().all(|p| crate::media::valid_id(p)) {
            bail!("invalid id");
        }
        let body = json!({ "recipients": people });
        self.call_once(Method::POST, "/users/@me/channels", Some(&body))
            .await
    }

    /// Puts someone in a group, or takes them out.
    pub async fn group_person(&self, channel_id: &str, user_id: &str, add: bool) -> Result<()> {
        if !crate::media::valid_id(channel_id) || !crate::media::valid_id(user_id) {
            bail!("invalid id");
        }
        let method = if add { Method::PUT } else { Method::DELETE };
        let path = format!("/channels/{channel_id}/recipients/{user_id}");
        self.call_once::<Value>(method, &path, None).await.map(drop)
    }

    pub async fn rename_group(&self, channel_id: &str, name: &str) -> Result<()> {
        if !crate::media::valid_id(channel_id) {
            bail!("invalid id");
        }
        let body = json!({ "name": name });
        self.call::<Value>(Method::PATCH, &format!("/channels/{channel_id}"), Some(&body))
            .await
            .map(drop)
    }

    /// Leaves a private group.
    pub async fn leave_group(&self, channel_id: &str) -> Result<()> {
        if !crate::media::valid_id(channel_id) {
            bail!("invalid id");
        }
        self.call::<Value>(
            Method::DELETE,
            &format!("/channels/{channel_id}?silent=false"),
            None,
        )
        .await
        .map(drop)
    }

    /// Marks a channel read up to `message_id`, as the official client does
    /// when a channel is looked at, so the other devices agree.
    pub async fn ack(&self, channel_id: &str, message_id: &str) -> Result<()> {
        if !crate::media::valid_id(channel_id) || !crate::media::valid_id(message_id) {
            bail!("invalid id");
        }
        let body = json!({ "token": null });
        self.call::<Value>(
            Method::POST,
            &format!("/channels/{channel_id}/messages/{message_id}/ack"),
            Some(&body),
        )
        .await
        .map(drop)
    }

    /// Marks several channels read at once ("Mark as read" on a server):
    /// (channel, newest message), at most [`MAX_BULK_ACKS`].
    pub async fn ack_bulk(&self, channels: &[(String, String)]) -> Result<()> {
        let states: Vec<Value> = channels
            .iter()
            .filter(|(c, m)| crate::media::valid_id(c) && crate::media::valid_id(m))
            .take(MAX_BULK_ACKS)
            .map(|(c, m)| json!({ "channel_id": c, "message_id": m, "read_state_type": 0 }))
            .collect();
        if states.is_empty() {
            return Ok(());
        }
        let body = json!({ "read_states": states });
        self.call::<Value>(Method::POST, "/read-states/ack-bulk", Some(&body))
            .await
            .map(drop)
    }

    /// Mutes or unmutes a server for us (no notifications, no unread marks),
    /// until turned off. Discord answers with the new settings.
    pub async fn set_guild_muted(&self, guild_id: &str, muted: bool) -> Result<GuildNotifySettings> {
        if !crate::media::valid_id(guild_id) {
            bail!("invalid id");
        }
        let body = json!({ "muted": muted, "mute_config": null });
        self.call(
            Method::PATCH,
            &format!("/users/@me/guilds/{guild_id}/settings"),
            Some(&body),
        )
        .await
    }

    /// Leaves a server (only after the user confirmed it).
    pub async fn leave_guild(&self, guild_id: &str) -> Result<()> {
        if !crate::media::valid_id(guild_id) {
            bail!("invalid id");
        }
        let body = json!({ "lurking": false });
        self.call::<Value>(
            Method::DELETE,
            &format!("/users/@me/guilds/{guild_id}"),
            Some(&body),
        )
        .await
        .map(drop)
    }

    /// Changes the text of one of our messages.
    pub async fn edit_message(&self, channel_id: &str, message_id: &str, content: &str) -> Result<Message> {
        if !crate::media::valid_id(channel_id) || !crate::media::valid_id(message_id) {
            bail!("invalid id");
        }
        check_length(content)?;
        let body = json!({ "content": content });
        self.call(
            Method::PATCH,
            &format!("/channels/{channel_id}/messages/{message_id}"),
            Some(&body),
        )
        .await
    }

    /// Deletes one of our messages.
    pub async fn delete_message(&self, channel_id: &str, message_id: &str) -> Result<()> {
        if !crate::media::valid_id(channel_id) || !crate::media::valid_id(message_id) {
            bail!("invalid id");
        }
        self.call::<serde::de::IgnoredAny>(
            Method::DELETE,
            &format!("/channels/{channel_id}/messages/{message_id}"),
            None,
        )
        .await
        .map(|_| ())
    }

    /// Adds (`add`) or removes our reaction to a message.
    pub async fn react(&self, channel_id: &str, message_id: &str, emoji: &Emoji, add: bool) -> Result<()> {
        if !crate::media::valid_id(channel_id) || !crate::media::valid_id(message_id) {
            bail!("invalid id");
        }
        let emoji = reaction_path(emoji).context("invalid emoji")?;
        let method = if add { Method::PUT } else { Method::DELETE };
        self.call::<serde::de::IgnoredAny>(
            method,
            &format!("/channels/{channel_id}/messages/{message_id}/reactions/{emoji}/@me"),
            None,
        )
        .await
        .map(|_| ())
    }

    /// Votes in a poll; no answers take our vote away.
    pub async fn vote(&self, channel_id: &str, message_id: &str, answers: &[u32]) -> Result<()> {
        if !crate::media::valid_id(channel_id) || !crate::media::valid_id(message_id) {
            bail!("invalid id");
        }
        let answers: Vec<String> = answers.iter().map(u32::to_string).collect();
        self.call::<serde::de::IgnoredAny>(
            Method::PUT,
            &format!("/channels/{channel_id}/polls/{message_id}/answers/@me"),
            Some(&json!({ "answer_ids": answers })),
        )
        .await
        .map(|_| ())
    }
}

fn relationship_path(user_id: &str) -> Result<String> {
    if !crate::media::valid_id(user_id) {
        bail!("invalid id");
    }
    Ok(format!("/users/@me/relationships/{user_id}"))
}

fn note_path(user_id: &str) -> Result<String> {
    if !crate::media::valid_id(user_id) {
        bail!("invalid id");
    }
    Ok(format!("/users/@me/notes/{user_id}"))
}

fn invite_path(code: &str) -> Result<String> {
    if !crate::links::valid_invite(code) {
        bail!("invalid invite");
    }
    Ok(format!("/invites/{code}"))
}

/// What to tell the user when joining a server or a change to a group fails.
pub fn join_error(e: &anyhow::Error) -> String {
    use crate::i18n::t;
    let code = e.downcast_ref::<ApiError>().and_then(|a| a.code);
    if e.is::<NotFound>() || code == Some(10006) {
        return t(
            "This invite does not exist or has expired.",
            "Questo invito non esiste o è scaduto.",
        )
        .into();
    }
    match code {
        Some(30001) => t(
            "You are in too many servers to join another.",
            "Sei già nel numero massimo di server.",
        )
        .into(),
        Some(40007) => t(
            "You are banned from this server.",
            "Sei bannato da questo server.",
        )
        .into(),
        _ => friend_error(e),
    }
}

fn check_length(content: &str) -> Result<()> {
    if content.chars().count() > MAX_MESSAGE_CHARS {
        bail!(crate::i18n::t(
            "The message is longer than 2000 characters.",
            "Il messaggio supera i 2000 caratteri."
        ));
    }
    Ok(())
}

/// The JSON of a new message. Mentions work as in Discord's client;
/// `replied_user` decides whether the author of the replied message is
/// notified.
fn message_payload(channel_id: &str, out: &Outgoing) -> Result<Value> {
    check_length(&out.content)?;
    if out.content.trim().is_empty() && out.files.is_empty() {
        bail!("empty message");
    }
    if out.files.len() > MAX_UPLOAD_FILES {
        bail!(crate::i18n::t(
            "At most 10 files per message.",
            "Al massimo 10 file per messaggio."
        ));
    }
    let total: u64 = out.files.iter().map(|f| f.bytes.len() as u64).sum();
    if total > MAX_UPLOAD_BYTES {
        bail!(crate::i18n::t(
            "The files are bigger than 20 MB.",
            "I file superano i 20 MB."
        ));
    }
    let mut body = json!({
        "content": out.content,
        "nonce": rand::random::<u64>().to_string(),
        "tts": false,
    });
    if let Some(reply) = &out.reply_to {
        if !crate::media::valid_id(reply) {
            bail!("invalid id");
        }
        body["message_reference"] = json!({
            "message_id": reply,
            "channel_id": channel_id,
            // If the message was deleted meanwhile, sent as a normal message.
            "fail_if_not_exists": false,
        });
        body["allowed_mentions"] = json!({
            "parse": ["users", "roles", "everyone"],
            "replied_user": out.ping_reply,
        });
    }
    if !out.files.is_empty() {
        body["attachments"] = Value::Array(
            out.files
                .iter()
                .enumerate()
                .map(|(i, f)| json!({ "id": i, "filename": f.filename }))
                .collect(),
        );
    }
    Ok(body)
}

/// Builds a `multipart/form-data` body: `payload_json`, then `files[n]`.
/// File names are cleaned (no paths, quotes or control characters), so they
/// cannot break the part headers.
fn multipart(payload: &Value, files: &[Upload]) -> Result<Multipart> {
    let boundary = format!("rico-{:032x}", rand::random::<u128>());
    let total: usize = files.iter().map(|f| f.bytes.len()).sum();
    let mut out = Vec::with_capacity(total + 512 + files.len() * 256);
    let json = serde_json::to_vec(payload)?;
    out.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
    out.extend_from_slice(b"Content-Disposition: form-data; name=\"payload_json\"\r\n");
    out.extend_from_slice(b"Content-Type: application/json\r\n\r\n");
    out.extend_from_slice(&json);
    out.extend_from_slice(b"\r\n");
    for (i, f) in files.iter().enumerate() {
        let name = upload_name(&f.filename);
        out.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
        out.extend_from_slice(
            format!("Content-Disposition: form-data; name=\"files[{i}]\"; filename=\"{name}\"\r\n")
                .as_bytes(),
        );
        out.extend_from_slice(b"Content-Type: application/octet-stream\r\n\r\n");
        out.extend_from_slice(&f.bytes);
        out.extend_from_slice(b"\r\n");
    }
    out.extend_from_slice(format!("--{boundary}--\r\n").as_bytes());
    Ok(Multipart {
        content_type: format!("multipart/form-data; boundary={boundary}"),
        bytes: out.into(),
    })
}

/// Channels marked read in one "Mark as read" (Discord's limit).
pub const MAX_BULK_ACKS: usize = 100;

/// The name of an uploaded file as Discord will show it: the file name only
/// (never the folders it was in), without characters that could break the
/// request.
pub fn upload_name(name: &str) -> String {
    let safe = crate::media::safe_filename(name);
    let clean: String = safe
        .chars()
        .map(|c| {
            if c == '"' || c == '\\' || c.is_control() {
                '_'
            } else {
                c
            }
        })
        .collect();
    if clean.is_empty() {
        "file".to_string()
    } else {
        clean
    }
}

/// The emoji in the reactions path: the character (percent-encoded) for
/// Unicode emojis, `name:id` for custom ones.
fn reaction_path(e: &Emoji) -> Option<String> {
    match (&e.id, &e.name) {
        (Some(id), name) => {
            if !crate::media::valid_id(id) {
                return None;
            }
            let name = name.as_deref().unwrap_or("_");
            if name.is_empty()
                || name.len() > 64
                || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
            {
                return None;
            }
            Some(format!("{name}:{id}"))
        }
        // Unicode emojis always have characters outside ASCII: a name like
        // `..` would change the path once the URL is normalised.
        (None, Some(name)) if name.len() <= 64 && !name.is_ascii() => Some(encode_query(name)),
        _ => None,
    }
}

/// Encodes text for a query string (RFC 3986: only unreserved characters stay as they are).
/// Longest text to search for (Discord's own limit).
pub const MAX_SEARCH_CHARS: usize = 1024;
/// Archived threads asked at a time.
const ARCHIVED_PAGE: usize = 25;
const SEARCH_TRIES: usize = 4;

/// What a message must have.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Has {
    Image,
    File,
    Link,
}

/// What to change in a thread.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ThreadChange {
    Name(String),
    Archived(bool),
    Locked(bool),
}

/// Our notifications of a channel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Notify {
    /// For some minutes, or until turned off.
    Mute(Option<u32>),
    Unmute,
    /// 0 every message, 1 only mentions, 2 nothing, 3 as the server.
    Level(u8),
}

impl Notify {
    /// When the mute ends.
    pub fn ends(self) -> Option<String> {
        match self {
            Self::Mute(Some(minutes)) => {
                let end = chrono::Utc::now() + chrono::Duration::minutes(minutes.into());
                Some(end.to_rfc3339_opts(chrono::SecondsFormat::Millis, true))
            }
            _ => None,
        }
    }

    fn body(self) -> Value {
        match self {
            Self::Mute(minutes) => json!({ "muted": true, "mute_config": {
                "selected_time_window": minutes.map_or(-1, |m| i64::from(m) * 60),
                "end_time": self.ends(),
            }}),
            Self::Unmute => json!({ "muted": false, "mute_config": null }),
            Self::Level(n) => json!({ "message_notifications": n }),
        }
    }
}

/// Which posts of a forum, 25 at a time.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PostQuery {
    pub forum: String,
    /// Words of the title.
    pub name: String,
    pub tag: Option<String>,
    /// The newest first, instead of the latest active.
    pub by_creation: bool,
    pub offset: usize,
}

impl PostQuery {
    fn path(&self) -> Result<String> {
        let sort = match (self.name.is_empty(), self.by_creation) {
            (false, _) => "relevance",
            (_, true) => "creation_time",
            _ => "last_message_time",
        };
        let what = format!(
            "/threads/search?sort_by={sort}&sort_order=desc&limit={MAX_SEARCH_PAGE}&offset={}",
            self.offset
        );
        let mut path = channel_path(&self.forum, &what)?;
        if let Some(tag) = &self.tag {
            let _ = write!(path, "&tag={}&tag_setting=match_some", valid(tag)?);
        }
        if !self.name.is_empty() {
            let name: String = self.name.chars().take(MAX_THREAD_NAME).collect();
            let _ = write!(path, "&name={}", encode_query(&name));
        }
        Ok(path)
    }
}

/// Longest name of a thread.
pub const MAX_THREAD_NAME: usize = 100;

/// An ID that can go in an address.
fn valid(id: &str) -> Result<&str> {
    if !crate::media::valid_id(id) {
        bail!("invalid id");
    }
    Ok(id)
}

fn channel_path(channel_id: &str, what: &str) -> Result<String> {
    Ok(format!("/channels/{}{what}", valid(channel_id)?))
}

/// A search in the messages.
#[derive(Clone)]
pub struct SearchQuery {
    /// `None` in direct messages.
    pub guild_id: Option<String>,
    pub channel_id: String,
    /// Only `channel_id`, not the whole server.
    pub only_channel: bool,
    pub content: String,
    pub has: Option<Has>,
    /// Who wrote it, and who it mentions.
    pub from: Option<String>,
    pub mentions: Option<String>,
    /// From this day on, and until the day before this one (here).
    pub since: Option<chrono::NaiveDate>,
    pub until: Option<chrono::NaiveDate>,
}

/// Without the words searched: they are not for the log.
impl std::fmt::Debug for SearchQuery {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SearchQuery")
            .field("only_channel", &self.only_channel)
            .field("has", &self.has)
            .finish_non_exhaustive()
    }
}

impl SearchQuery {
    fn path(&self, before: Option<&str>) -> Result<String> {
        let ids = [self.guild_id.as_deref(), Some(self.channel_id.as_str()), before];
        if !ids.into_iter().flatten().all(crate::media::valid_id) {
            bail!("invalid id");
        }
        let mut path = match &self.guild_id {
            Some(g) => format!("/guilds/{g}/messages/search?limit={MAX_SEARCH_PAGE}"),
            None => format!(
                "/channels/{}/messages/search?limit={MAX_SEARCH_PAGE}",
                self.channel_id
            ),
        };
        if self.guild_id.is_some() && self.only_channel {
            // The channel is open in front of the user: its results are
            // wanted also if it is age-restricted (left out by default).
            let _ = write!(path, "&channel_id={}&include_nsfw=true", self.channel_id);
        }
        let content: String = self.content.chars().take(MAX_SEARCH_CHARS).collect();
        if !content.is_empty() {
            path.push_str("&content=");
            path.push_str(&encode_query(&content));
        }
        match self.has {
            Some(Has::Image) => path.push_str("&has=image"),
            Some(Has::File) => path.push_str("&has=file"),
            Some(Has::Link) => path.push_str("&has=link"),
            None => {}
        }
        for (what, id) in [("author_id", &self.from), ("mentions", &self.mentions)] {
            if let Some(id) = id {
                let _ = write!(path, "&{what}={}", valid(id)?);
            }
        }
        if let Some(id) = self.since.and_then(day_id) {
            let _ = write!(path, "&min_id={id}");
        }
        // The page's own start is always the older one.
        if let Some(before) = before
            .map(str::to_string)
            .or_else(|| self.until.and_then(day_id).map(|id| id.to_string()))
        {
            path.push_str("&max_id=");
            path.push_str(&before);
        }
        Ok(path)
    }
}

/// Address of the call of a private conversation.
fn call_path(channel_id: &str, what: &str) -> Result<String> {
    if !crate::media::valid_id(channel_id) {
        bail!("invalid id");
    }
    Ok(format!("/channels/{channel_id}/call{what}"))
}

fn pins_path(channel_id: &str, before: Option<&str>) -> Result<String> {
    dated_path(channel_id, "messages/pins", MAX_PINS_PAGE, before)
}

fn archived_path(channel_id: &str, before: Option<&str>) -> Result<String> {
    dated_path(channel_id, "threads/archived/public", ARCHIVED_PAGE, before)
}

/// A list of a channel in pages, each starting before a date.
fn dated_path(channel_id: &str, what: &str, limit: usize, before: Option<&str>) -> Result<String> {
    if !crate::media::valid_id(channel_id) {
        bail!("invalid id");
    }
    let mut path = format!("/channels/{channel_id}/{what}?limit={limit}");
    if let Some(before) = before {
        chrono::DateTime::parse_from_rfc3339(before).context("invalid date")?;
        path.push_str("&before=");
        path.push_str(&encode_query(before));
    }
    Ok(path)
}

/// The first ID of a day, as it starts here.
pub fn day_id(day: chrono::NaiveDate) -> Option<u64> {
    use chrono::TimeZone;
    let start = chrono::Local
        .from_local_datetime(&day.and_hms_opt(0, 0, 0)?)
        .earliest()?;
    crate::store::ms_snowflake(start.timestamp_millis())
}

fn encode_query(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            _ => {
                let _ = write!(out, "%{b:02X}");
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn search_requests_and_answers() {
        let mut q = SearchQuery {
            guild_id: Some("7".into()),
            channel_id: "12".into(),
            only_channel: false,
            content: "caffè & x=1".into(),
            has: Some(Has::Link),
            from: None,
            mentions: None,
            since: None,
            until: None,
        };
        assert_eq!(
            q.path(None).unwrap(),
            "/guilds/7/messages/search?limit=25&content=caff%C3%A8%20%26%20x%3D1&has=link"
        );
        q.only_channel = true;
        q.has = None;
        q.content = "a".into();
        assert_eq!(
            q.path(Some("99")).unwrap(),
            "/guilds/7/messages/search?limit=25&channel_id=12&include_nsfw=true&content=a&max_id=99"
        );
        q.guild_id = None;
        assert_eq!(
            q.path(None).unwrap(),
            "/channels/12/messages/search?limit=25&content=a"
        );
        q.content = "x".repeat(5000);
        assert!(q.path(None).unwrap().len() < MAX_SEARCH_CHARS + 100);
        // Values from outside never change the address.
        assert!(q.path(Some("1&limit=9")).is_err());
        q.channel_id = "../1".into();
        assert!(q.path(None).is_err());
        // The words searched do not end up in the log.
        q.content = "secret".into();
        assert!(!format!("{q:?}").contains("secret"));

        // Unreadable results are skipped, the others stay.
        let page: SearchPage = serde_json::from_str(
            r#"{"total_results": 9, "messages": [[], 3, [{"id": 1}],
                [{"id": "1", "channel_id": "12", "author": {"id": "2", "username": "a"}}]]}"#,
        )
        .unwrap();
        assert_eq!((page.messages.len(), page.total_results), (1, 9));
        let wait: Value = serde_json::from_str(
            r#"{"message": "Index not yet available", "code": 110000, "documents_indexed": 0, "retry_after": 2}"#,
        )
        .unwrap();
        assert!(wait["code"] == SEARCH_NOT_READY && wait["retry_after"] == 2);
    }

    #[test]
    fn forum_and_notification_requests() {
        let mut q = PostQuery {
            forum: "12".into(),
            tag: Some("7".into()),
            offset: 25,
            ..Default::default()
        };
        assert_eq!(
            q.path().unwrap(),
            "/channels/12/threads/search?sort_by=last_message_time&sort_order=desc&limit=25&offset=25\
             &tag=7&tag_setting=match_some"
        );
        q.name = "a&b".into();
        assert!(q.path().unwrap().ends_with("&name=a%26b") && q.path().unwrap().contains("=relevance&"));
        q.tag = Some("7&x".into());
        assert!(q.path().is_err());
        assert!(channel_path("1/../2", "").is_err());

        let body = Notify::Mute(Some(15)).body();
        assert_eq!(body["mute_config"]["selected_time_window"], 900);
        let end = body["mute_config"]["end_time"].as_str().unwrap();
        assert!(chrono::DateTime::parse_from_rfc3339(end).unwrap() > chrono::Utc::now());
        let body = Notify::Mute(None).body();
        assert!(
            body["mute_config"]["selected_time_window"] == -1 && body["mute_config"]["end_time"].is_null()
        );
        assert_eq!(Notify::Level(1).body(), json!({"message_notifications": 1}));
    }

    #[test]
    fn a_day_is_an_id() {
        let day = chrono::NaiveDate::from_ymd_opt(2026, 12, 31).unwrap();
        let id = day_id(day).unwrap().to_string();
        let ms = i64::try_from(crate::store::snowflake_ms(&id).unwrap()).unwrap();
        let back = chrono::DateTime::from_timestamp_millis(ms).unwrap();
        assert_eq!(back.with_timezone(&chrono::Local).date_naive(), day);
        assert_eq!(day_id(chrono::NaiveDate::from_ymd_opt(2000, 1, 1).unwrap()), None);
    }

    #[test]
    fn pins_requests_and_answers() {
        assert_eq!(
            pins_path("12", None).unwrap(),
            "/channels/12/messages/pins?limit=50"
        );
        assert_eq!(
            pins_path("12", Some("2026-12-01T10:00:00.5+00:00")).unwrap(),
            "/channels/12/messages/pins?limit=50&before=2026-12-01T10%3A00%3A00.5%2B00%3A00"
        );
        assert_eq!(
            archived_path("12", None).unwrap(),
            "/channels/12/threads/archived/public?limit=25"
        );
        assert!(archived_path("12", Some("now")).is_err());
        // Values from outside never change the address.
        assert!(pins_path("12/../3", None).is_err());
        assert!(pins_path("12", Some("x&limit=1")).is_err());

        // A pin that cannot be read is skipped, the others stay.
        let page: PinsPage = serde_json::from_str(
            r#"{"items": [{"pinned_at": "x"}, 3, {"pinned_at": "2026-12-01T10:00:00+00:00",
                "message": {"id": "1", "channel_id": "12", "author": {"id": "2", "username": "a"}}}],
                "has_more": true}"#,
        )
        .unwrap();
        assert_eq!((page.items.len(), page.has_more), (1, true));
        let empty: PinsPage = serde_json::from_str(r#"{"items": null}"#).unwrap();
        assert!(empty.items.is_empty() && !empty.has_more);
    }

    #[test]
    fn friend_usernames() {
        assert_eq!(
            friend_username("  @Ada.Lovelace_1 ").as_deref(),
            Ok("ada.lovelace_1")
        );
        for bad in [
            "",
            "a",
            "ada#1234",
            "Ada Lovelace",
            "ädä",
            &"x".repeat(33),
            "ada/../x",
        ] {
            assert!(friend_username(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn api_errors() {
        let e = ApiError::new(
            400,
            r#"{"code": 80004, "message": "No users with DiscordTag exist"}"#,
        );
        assert_eq!((e.status, e.code, e.captcha), (400, Some(80004), false));
        let e: anyhow::Error = e.into();
        assert!(friend_error(&e).contains("username") || friend_error(&e).contains("nome utente"));
        let c = ApiError::new(
            400,
            r#"{"captcha_key": ["captcha-required"], "captcha_sitekey": "x"}"#,
        );
        assert!(c.captcha);
        let raw = ApiError::new(500, "not json");
        assert_eq!(raw.code, None);
        assert_eq!(raw.to_string(), "HTTP 500: not json");
        assert_eq!(ApiError::new(500, &"y".repeat(500)).text.len(), 200);
    }

    use super::*;

    fn upload(name: &str, bytes: &[u8]) -> Upload {
        Upload {
            filename: name.into(),
            bytes: bytes::Bytes::copy_from_slice(bytes),
        }
    }

    #[test]
    fn reply_payload() {
        let out = Outgoing {
            content: "hi".into(),
            reply_to: Some("123".into()),
            ping_reply: false,
            files: vec![],
        };
        let v = message_payload("456", &out).unwrap();
        assert_eq!(v["message_reference"]["message_id"], "123");
        assert_eq!(v["message_reference"]["channel_id"], "456");
        assert_eq!(v["allowed_mentions"]["replied_user"], false);
        // Without a reply, no reference and Discord's usual mentions.
        let plain = message_payload(
            "456",
            &Outgoing {
                content: "hi".into(),
                ..Default::default()
            },
        )
        .unwrap();
        assert!(plain.get("message_reference").is_none());
        assert!(plain.get("allowed_mentions").is_none());
        // A made-up id is refused before any request.
        let bad = Outgoing {
            content: "hi".into(),
            reply_to: Some("../x".into()),
            ..Default::default()
        };
        assert!(message_payload("456", &bad).is_err());
    }

    #[test]
    fn payload_limits() {
        let empty = Outgoing::default();
        assert!(message_payload("1", &empty).is_err());
        let long = Outgoing {
            content: "a".repeat(MAX_MESSAGE_CHARS + 1),
            ..Default::default()
        };
        assert!(message_payload("1", &long).is_err());
        let many = Outgoing {
            files: (0..=MAX_UPLOAD_FILES)
                .map(|i| upload(&format!("{i}.txt"), b"x"))
                .collect(),
            ..Default::default()
        };
        assert!(message_payload("1", &many).is_err());
        let big = Outgoing {
            files: vec![upload("big.bin", &vec![0u8; MAX_UPLOAD_BYTES as usize + 1])],
            ..Default::default()
        };
        assert!(message_payload("1", &big).is_err());
        // Only files, no text: fine.
        let files = Outgoing {
            files: vec![upload("a.txt", b"x")],
            ..Default::default()
        };
        assert_eq!(
            message_payload("1", &files).unwrap()["attachments"][0]["filename"],
            "a.txt"
        );
    }

    #[test]
    fn multipart_body() {
        let payload = json!({"content": "x"});
        let m = multipart(&payload, &[upload("../../secret/\"a\"\r\nX: y.txt", b"DATA")]).unwrap();
        let boundary = m
            .content_type
            .strip_prefix("multipart/form-data; boundary=")
            .unwrap();
        let body = String::from_utf8(m.bytes.to_vec()).unwrap();
        assert!(body.starts_with(&format!("--{boundary}\r\n")));
        assert!(body.ends_with(&format!("--{boundary}--\r\n")));
        assert!(body.contains("name=\"payload_json\""));
        assert!(body.contains("{\"content\":\"x\"}"));
        assert!(body.contains("\r\n\r\nDATA\r\n"));
        // The file name cannot add headers, quotes or folders.
        let disposition = body.lines().find(|l| l.contains("name=\"files[0]\"")).unwrap();
        assert!(!disposition.contains("secret"));
        assert_eq!(disposition.matches('"').count(), 4, "{disposition}");
        assert!(!body.contains("\r\nX: y"));
    }

    #[test]
    fn upload_names() {
        assert_eq!(upload_name("C:\\Users\\me\\photo.png"), "photo.png");
        assert_eq!(upload_name("/home/me/doc.pdf"), "doc.pdf");
        assert_eq!(upload_name("a\"b.txt"), "a_b.txt");
    }

    #[test]
    fn reaction_paths() {
        let unicode = Emoji {
            id: None,
            name: Some("🦀".into()),
            animated: false,
        };
        assert_eq!(reaction_path(&unicode).as_deref(), Some("%F0%9F%A6%80"));
        let custom = Emoji {
            id: Some("123456789".into()),
            name: Some("ferris".into()),
            animated: false,
        };
        assert_eq!(reaction_path(&custom).as_deref(), Some("ferris:123456789"));
        // Nothing that could change the path.
        let bad_name = Emoji {
            id: Some("123".into()),
            name: Some("../x".into()),
            animated: false,
        };
        assert!(reaction_path(&bad_name).is_none());
        let bad_id = Emoji {
            id: Some("12/3".into()),
            name: Some("x".into()),
            animated: false,
        };
        assert!(reaction_path(&bad_id).is_none());
        assert!(reaction_path(&Emoji::default()).is_none());
        let slash = Emoji {
            id: None,
            name: Some("/../".into()),
            animated: false,
        };
        assert!(reaction_path(&slash).is_none());
        let dots = Emoji {
            id: None,
            name: Some("..".into()),
            animated: false,
        };
        assert!(reaction_path(&dots).is_none());
    }

    #[test]
    fn query_encoding() {
        assert_eq!(encode_query("gatto nero"), "gatto%20nero");
        assert_eq!(encode_query("a&b=c/è"), "a%26b%3Dc%2F%C3%A8");
    }

    #[test]
    fn token_cleanup() {
        assert_eq!(clean_token("  \"abc.def\" ").unwrap(), "abc.def");
        assert!(clean_token("").is_err());
        assert!(clean_token("Bot abc").is_err());
        assert!(clean_token("ab c").is_err());
    }

    /// A made-up token must be recognised as `Unauthorized`.
    /// `cargo test -- --ignored`
    #[tokio::test]
    #[ignore = "needs the network"]
    async fn fake_token_rejected() {
        let _ = rustls::crypto::ring::default_provider().install_default();
        let err = Rest::new("test-token").unwrap().me().await.unwrap_err();
        assert!(err.is::<Unauthorized>(), "{err:#}");
    }
}
