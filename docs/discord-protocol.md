# Discord protocol: what Rico uses

Discord does not document the API for user accounts: this is what Rico
uses and how it was verified. Every data model has optional fields with
`#[serde(default)]`, because payloads change shape often.

## Main gateway

`wss://gateway.discord.gg/?v=10&encoding=json&compress=zlib-stream`
(`discord/gateway.rs`).

| Op | Direction | Use |
|---|---|---|
| 10 Hello | ← | heartbeat interval |
| 2 Identify | → | token, `capabilities: 0`, `properties` with `browser: "rico"` (we say who we are) |
| 6 Resume | → | resuming the session after a drop |
| 1 Heartbeat / 11 ACK | ↔ | connection alive; without an ACK it reconnects |
| 4 Voice State Update | → | joining or leaving a voice channel (`channel_id: null`); switching channel sends only the new one |
| 18, 19, 20, 22 Stream Create, Delete, Watch, Set Paused | → | 20 `{stream_key}` to watch a Go Live stream, 19 `{stream_key}` to stop watching or end ours, 18 `{type: "guild", guild_id, channel_id, preferred_region: null}` to start ours, 22 `{stream_key, paused: false}` once Discord created it |
| 3 Presence Update | → | our status for this session: `{"status": "online"/"idle"/"dnd"/"invisible", "since": 0, "activities": [custom status: {"name": "Custom Status", "type": 4, "state": text, "emoji": {"name"}}], "afk": false}`, sent after the account settings arrive (each new session), when the user changes it and when it changes on another device (not repeated if unchanged). Tried on Discord (2026-11-16): the member list shows the change at once. |
| 37 Guild Subscriptions (bulk) | → | member list of the open server channel: `{"subscriptions": {guild: {"typing": true, "activities": false, "threads": true, "channels": {channel: [[0, 99], …]}}}}`, sent when a server channel is opened (and for the next page, at most 5). For a thread, `channel` is its parent. `threads` asks the active threads of the server and their changes (from 0.22.0, tried on Discord by the owner (2026-12-28)); with the member list hidden it is sent anyway, with no `channels` |
| 8 Request Guild Members | → | the `@` list while writing: `{"guild_id": [guild], "query": start of the name, "limit": 10, "presences": false}`, as Discord's client asks; only after a 300 ms pause in the typing, when the members already known are fewer than 10, once per (server, query) in the session (at most 200 remembered). The answer is `GUILD_MEMBERS_CHUNK` (at most 100 members taken). |
| 7 Reconnect, 9 Invalid Session | ← | reconnection, possibly with a new session |
| 0 Dispatch | ← | events, see below |

Who is streaming (Go Live) comes from `self_stream` in the voice states.

Handled events: `READY`, `RESUMED`, `GUILD_CREATE`, `GUILD_DELETE`, `GUILD_EMOJIS_UPDATE`,
`CHANNEL_CREATE`/`UPDATE`/`DELETE`, `THREAD_CREATE`/`UPDATE`/`DELETE`,
`THREAD_LIST_SYNC`, `THREAD_MEMBER_UPDATE`, `THREAD_MEMBERS_UPDATE`,
`GUILD_ROLE_CREATE`/`UPDATE`/`DELETE`,
`GUILD_MEMBER_UPDATE`, `GUILD_MEMBERS_CHUNK`,
`MESSAGE_CREATE`/`UPDATE`/`DELETE`/`DELETE_BULK`, `TYPING_START`,
`MESSAGE_REACTION_ADD`/`REMOVE`, `VOICE_STATE_UPDATE`, `VOICE_SERVER_UPDATE`,
`STREAM_CREATE`, `STREAM_SERVER_UPDATE`, `STREAM_DELETE`,
`USER_SETTINGS_PROTO_UPDATE` (type 1 only: the server folders),
`GUILD_MEMBER_LIST_UPDATE` (see below), `RELATIONSHIP_ADD`/`UPDATE`/`REMOVE`,
`PRESENCE_UPDATE` without `guild_id` (friends, see below), `MESSAGE_ACK` and
`USER_GUILD_SETTINGS_UPDATE` (see below).

**Read states and notifications.** `READY.read_state` lists, per channel,
`{id, last_message_id, mention_count, read_state_type}` (type 0 channels;
other types are ignored); `READY.user_guild_settings` lists our
notification settings per server (`guild_id: null` for the DMs):
`{muted, mute_config: {end_time}, message_notifications (0 all, 1 mentions,
2 nothing, 3 the server's default), suppress_everyone, suppress_roles,
channel_overrides: [{channel_id, muted, mute_config,
message_notifications}]}`. Both come as a plain list with `capabilities: 0`
or as `{entries: [...]}` with versioned capabilities: Rico reads either, and
anything else as an empty list (at most 20 000 entries). A channel is unread
when its `last_message_id` is past the read state's (no read state: read);
muted channels and servers show no unread mark and no notification, but
their mentions are counted. `MESSAGE_ACK` `{channel_id, message_id,
mention_count}` says a channel was read (here or on another device).
`servers[].default_message_notifications` is the default when ours is 3
(missing: only mentions). Not yet tried on Discord.

**Threads.** Channels of type 10 (announcement), 11 (public) and 12
(private), with `parent_id`, `thread_metadata` (`archived`, `locked`,
`archive_timestamp`), `message_count` and, if we joined, `member`. They come
in `servers[].threads`, in the events above, in the search results and in
the `thread` of the message they started from (same ID). `THREAD_LIST_SYNC`
`{guild_id, channel_ids, threads, members}` has all the active threads of
those channels (without `channel_ids`, of the server): the ones not in it
are dropped. `THREAD_MEMBERS_UPDATE` `{id, added_members,
removed_member_ids}` is used only when it is about us. Message type 18 tells
in the channel that a thread was created (`message_reference.channel_id`),
21 is the first message of one started from another message. A thread is
taken only under a channel we know and never in place of one. At most 200
archived ones are kept per server. From Discord's documentation, tried on
Discord by the owner (2026-12-28).

**Friends.** `READY.relationships` is a list of `{id, type, user, nickname}`
(`id` is the person's; `type` 1 friend, 2 blocked, 3 request received,
4 request sent, 5 "implicit", not shown); with `capabilities: 0`
`READY.presences` has the friends' `{user: {id}, status, activities}`.
`RELATIONSHIP_ADD` carries `user`, `_UPDATE` and `_REMOVE` only `id` and
`type` (and `nickname`). A missing or unknown `type` never makes a friend;
at most 5000 relationships are kept (`store/friends.rs`). Not yet tried on
Discord.

**Member list.** `GUILD_MEMBER_LIST_UPDATE` carries `guild_id`, the list `id`
(channels with the same visibility share it), `member_count`,
`online_count`, `groups` and `ops`. The list is flat: rows are groups
(`{"group": {"id", "count"}}`, a hoisted role, `online` or `offline`) or
members (`{"member": {user, roles, nick, avatar, presence: {status}}}`).
Ops: `SYNC` (range + items), `INSERT`/`UPDATE` (index + item), `DELETE`
(index), `INVALIDATE` (range). Indexes are checked and the list is kept to
500 rows (`discord/member_list.rs`).
A list already asked goes on being updated while another channel of the
server is open, and is **not** sent again (no `SYNC`) on going back to it:
Rico keeps the lists of a server (at most 8 besides the one shown,
`store/member_lists.rs`). The one of the open channel is found by its `id`:
`everyone` if `@everyone` sees the channel and no overwrite denies
`VIEW_CHANNEL`, otherwise MurmurHash3 (32 bits, seed 0) of the sorted
`allow:<id>`/`deny:<id>` of the overwrites on `VIEW_CHANNEL`, joined by
commas. Tried on Discord (2026-12-24): `everyone` and three hashes matched.
With `capabilities: 0` the READY servers arrive complete (channels, emojis,
voice states).

Close codes: 4004 token rejected (new login), 4010–4014 final error,
4007/4009 session expired (new identify), the others reconnect with
exponential backoff.

## Permissions

Computed by `permissions.rs` from data already in the READY: the servers'
`roles` (with `permissions` as a decimal string), `owner_id` (or
`properties.owner_id`), each channel's `permission_overwrites` (`type` 0 =
role, 1 = member; also `"role"`/`"member"`), our member in
`merged_members` (roles, `communication_disabled_until`). Order as on
Discord: owner or `ADMINISTRATOR` → everything; otherwise `@everyone` (the
role with the server's ID) plus our roles, then the overwrites of
`@everyone`, of our roles (all denies, then all allows) and of our member;
while timed out only `VIEW_CHANNEL` and `READ_MESSAGE_HISTORY` remain.

What Rico does with them:

| Permission | Effect |
|---|---|
| `VIEW_CHANNEL` | channels without it are not listed; a category with no visible channels disappears |
| `READ_MESSAGE_HISTORY` | without it the history is not asked (only new messages are shown) |
| `SEND_MESSAGES` | without it the message field cannot be typed in, and GIF and emoji buttons are hidden |
| `SEND_MESSAGES_IN_THREADS` | the same in threads, where `SEND_MESSAGES` does not count |
| `MANAGE_THREADS` | without it private threads we are not in are hidden, and closed (locked) ones are read only |
| `CONNECT` | without it a voice channel shows a padlock and cannot be joined |
| `SPEAK` | without it the microphone cannot be turned on |

Threads have the permissions of their channel, with the two differences
above; in an archived one messages cannot be edited nor reactions changed,
and writing opens it again. A thread without `thread_metadata` is read only.

A server without roles in the payload is treated as "everything allowed"
(nothing to compute with). The channel, role, member and server events
above keep the data up to date: if the open channel becomes hidden, the
client moves to the first visible one. Discord checks everything again on
its side: this only avoids showing or trying what would be refused.

## REST

Base `https://discord.com/api/v10` (`discord/rest.rs`); on 429 it waits
`retry_after` and tries again.

| Endpoint | Use |
|---|---|
| `GET /users/@me` | checking a pasted token |
| `GET /channels/{id}/messages?limit=50[&before=]` | history |
| `GET /channels/{id}/messages?limit=50&around=` | going to a message far back (a pin, the message a reply answers), only on a click |
| `GET /channels/{id}/messages/pins?limit=50[&before=]` | pinned messages, only when the panel is opened: `{"items": [{"pinned_at", "message"}], "has_more"}`, the latest pinned first; `before` is the last `pinned_at`. From Discord's documentation, tried on Discord by the owner (2026-12-28) |
| `GET /guilds/{g}/messages/search?limit=25[&channel_id=&include_nsfw=true][&content=][&has=][&max_id=]` | search, only with Enter or a click on a filter: `{"total_results", "messages": [[message]]}`, the newest first; the next page is asked with `max_id`. `include_nsfw` only for the channel that is open. While Discord indexes the place it answers 202 with code 110000 and `retry_after`: asked again at most 4 times in all. From Discord's documentation, tried on Discord by the owner (2026-12-28) |
| `GET /channels/{id}/threads/archived/public?limit=25[&before=]` | archived public threads, only with a click: `{"threads", "members", "has_more"}`, the latest archived first; `before` is the last `archive_timestamp`; `members` are our memberships. From Discord's documentation, tried on Discord by the owner (2026-12-28) |
| `PUT`, `DELETE /channels/{id}/thread-members/@me` | joining and leaving a thread, only with a click; same source |
| `GET /channels/{id}/messages/search` | the same in direct messages; not in the documentation, tried on Discord by the owner (2026-12-28) |
| `GET /users/{id}/profile?with_mutual_guilds=false&with_mutual_friends=false[&guild_id=]` | profile card, only when it is opened; with `guild_id` it also has `guild_member` (nickname, server avatar and banner, roles, `joined_at`) and `guild_member_profile` (server bio, pronouns) |
| `GET /streams/guild:{guild}:{channel}:{user}/preview` | Go Live preview, only when the user opens it: `{"url"}` pointing to `cdn.discordapp.com/streams/…` (about 512×288), 404 while there is none |
| `POST /channels/{id}/messages` | sending (with a `nonce`) |
| `POST /users/@me/channels` | "Message" in a person's right-click menu, only when there is no conversation with them yet: `{"recipients": [id]}`, as the official client; Discord gives back the existing DM or makes it (to verify on Discord) |
| `POST /users/@me/relationships` | "Add friend": `{"username", "discriminator": null}`, only on a click, with the username checked first (2–32 of `a-z 0-9 _ .`); error codes 80004 (no such user), 80000 (requests turned off), 80003 (yourself), 80007 (already friends); a captcha request is reported to the user, never solved |
| `PUT /users/@me/relationships/{id}` | "Accept" on a request received: `{}` |
| `DELETE /users/@me/relationships/{id}` | "Remove" a friend (after the confirmation), "Decline", "Cancel request", "Unblock" |
| `GET /users/@me/settings-proto/1` | account settings after `READY`: the server folders |
| `PATCH /users/@me/settings-proto/1` | saving the folders, only from the editor's "Save", and the status, only when the user changes it (see below) |
| `PATCH /guilds/{g}/members/{u}` | moderation from the user card: `{"mute"}`, `{"deaf"}`, `{"channel_id"}` (move, `null` = disconnect), `{"communication_disabled_until"}` (timeout up to 28 days, `null` = remove) |
| `DELETE /guilds/{g}/members/{u}` | kick (after the confirmation in the card) |
| `PUT /guilds/{g}/bans/{u}` | ban with `{"delete_message_seconds": 0}` (after the confirmation) |
| `POST /channels/{c}/messages/{m}/ack` | the read position, `{"token": null}`, as the official client: when a channel is opened or a message arrives in it while the window has the focus, never twice for the same message and at most once every 3 s per channel |
| `PATCH /users/@me/guilds/{g}/settings` | "Mute server" / "Unmute server" in the server's right-click menu: `{"muted", "mute_config": null}`; the answer is the new settings |
| `DELETE /users/@me/guilds/{g}` | "Leave server", after the confirmation: `{"lurking": false}`; the server goes away with the gateway's `GUILD_DELETE` |
| `POST /read-states/ack-bulk` | "Mark as read" on a server: `{"read_states": [{channel_id, message_id, read_state_type: 0}]}`, at most 100 |
| `GET /gifs/trending-gifs`, `GET /gifs/search?q=` | GIF picker, with `media_format=tinygif&provider=tenor&locale=<interface language>` |

Since 2026 Discord's GIF search is provided by **Klipy**: results are
`klipy.com/gifs/…` links with files on `static.klipy.com`. The
`provider=tenor` parameter is still accepted. Sending a GIF means sending its
link as text, as the official client does.

## QR login

`wss://remote-auth-gateway.discord.gg/?v=2` (`discord/remote_auth.rs`): the
client generates an RSA-2048 key, the server sends a fingerprint to show as a
QR code, the phone app confirms, and the ticket encrypted with RSA-OAEP is
exchanged for the token on `POST /api/v9/users/@me/remote-auth/login`.
If that answer has no `encrypted_token` it is read like the email login's
(new location, captcha).

## Email and password login

`discord/password_login.rs`, as the web client:

1. `POST /api/v9/auth/login` `{login, password, undelete:false,
   login_source:null, gift_code_sku_id:null}`;
2. the answer is one of: `{token}`; `{mfa:true, ticket, totp, sms, …}` (the
   code of the authenticator app goes to `POST /api/v9/auth/mfa/totp`
   `{code, ticket}`, which answers `{token}`; SMS and security keys are not
   handled); `captcha_key`/`captcha_sitekey` (a captcha, not shown); error
   50035 with `ACCOUNT_LOGIN_VERIFICATION_EMAIL` in `errors.login._errors`
   (new login location: Discord emails a link to authorize it, then the
   login is done again); `INVALID_LOGIN` (wrong email or password); 60008
   (wrong code); 429 with `retry_after`.

## Media

| What | From where |
|---|---|
| Attachment previews | `media.discordapp.net` with `?width=&height=` |
| Link images (`image` embed) | Discord's proxy (`images-ext-1/2.discordapp.net`) |
| Tenor and Giphy GIFs | the MP4 clip from Discord's proxy (`video.proxy_url` of the `gifv` embed, on `images-ext-1.discordapp.net`), decoded on the PC; still picture (`thumbnail.proxy_url`) while it loads or if it fails. The proxy does not turn the clip into an animated image: `?format=webp` gives one frame, `?format=gif` is refused (415) |
| Klipy GIFs | animated WebP thumbnail from Discord's proxy, **with `animated=true`** (without it only the first frame comes back) |
| Server emojis | `cdn.discordapp.com/emojis/{id}.png?size=48` (`.gif` if animated) |
| Avatars | `cdn.discordapp.com/avatars/{user}/{hash}.png?size=64` (256 in the profile card); server profile: `guilds/{guild}/users/{user}/avatars/{hash}.png` |
| Server icons | `cdn.discordapp.com/icons/{guild}/{hash}.png?size=128` |
| Group conversation pictures | `cdn.discordapp.com/channel-icons/{channel}/{hash}.png?size=64` (one-to-one conversations show the other person's avatar) |
| Profile banners | `banners/{user}/{hash}.png?size=1024`; server profile: `guilds/{guild}/users/{user}/banners/{hash}.png` |

The CDN answers **HTTP 400** to a `size` that is not a power of two between
16 and 4096 (e.g. 168): `media::cdn_png` always rounds up to the next one and
the picture is scaled down after decoding.

`gifv` embeds often arrive after the message, with a `MESSAGE_UPDATE`. If the
message is only the link, the text is hidden (as on Discord).

Avatars, icons and banners are always asked as static PNGs (animated ones,
`a_…`, show their first frame) and only if the hash is valid (32 hex digits,
optional `a_`) and the IDs are numeric: anything else from the network never
ends up in an address. The picture is decoded with size limits and cut to a
circle (avatars) or a rounded square (server icons) before it reaches the
interface. Without an avatar the initials are shown.

Names and server avatars: the author of gateway messages comes with
`member` (nickname, server avatar, roles); our own member in each server is
in the READY's `merged_members`; the others are learned from opened profiles.
History downloaded over REST does not have `member`, so a nickname may show
up only after the first live message or after opening the profile.

## Server emojis

They are used only in the server they belong to, and only those Discord would
allow: `available`, without `roles`, and animated ones only with Nitro
(`premium_type > 0`). Before sending, `:name:` becomes `<:name:id>` (or
`<a:name:id>`), except in code between backticks.

## Voice

After op 4 on the main gateway, `VOICE_STATE_UPDATE` (with our `session_id`)
and `VOICE_SERVER_UPDATE` (`endpoint` and `token`; `endpoint` is `null` until
Discord has chosen the server) arrive. Discord does not send our state again
if we ask for the channel we are already in: the last `session_id` is reused.
A "left" state that arrives before Discord confirmed the current join belongs
to the previous channel and is ignored. Then (`discord/voice/mod.rs`):

**Voice gateway**, `wss://{endpoint}/?v=8`:

| Op | Direction | Use |
|---|---|---|
| 8 Hello | ← | heartbeat interval |
| 0 Identify | → | `server_id`, `user_id`, `session_id`, `token`, `max_dave_protocol_version: 1` |
| 2 Ready | ← | `ssrc`, `ip`, `port`, offered encryption modes |
| 1 Select Protocol | → | public address and port (from IP discovery), chosen mode |
| 4 Session Description | ← | `secret_key` (32 bytes), `dave_protocol_version` |
| 3 Heartbeat / 6 ACK | ↔ | `{t, seq_ack}`: v8 wants the last `seq` received; the ping comes from here |
| 5 Speaking | ↔ | SSRC → user map; when sending, the "speaking" indicator |
| 7 Resume / 9 Resumed | ↔ | resume with the same key and the same UDP socket |
| 11 Clients Connect | ← | users in the call (DAVE accepts only them in the MLS group) |
| 13 Client Disconnect | ← | a user left |
| 21–31 | ↔ | DAVE, see below |

Close codes: 4006 invalid session, 4014 disconnected from the channel, 4016
encryption not accepted, **4017 DAVE required**: final. 4015 (voice server
restarted) and network drops: new attempt, at most 3 in a row.

**UDP**:

- *IP discovery*: 74 byte request (type 1, length 70, SSRC), response
  (type 2) with the public address and port.
- *Audio*: RTP, 12 byte header (`0x80 0x78`, sequence, timestamp +960 per
  20 ms frame, SSRC). The sequence has no gaps across silence, but the
  timestamp does: at the start of each talkspurt it jumps to the time passed
  (in units of 960), as the official clients do; otherwise the receivers'
  jitter buffers take the pause for delay. The silence frames that close a
  talkspurt go one per 20 ms. Encryption `aead_aes256_gcm_rtpsize` (preferred) or
  `aead_xchacha20_poly1305_rtpsize`: header in clear as AAD, 4 byte big endian
  counter at the end of the packet, padded with zeros for the nonce. In
  received packets, if there is an RTP extension only its first 4 bytes are in
  clear; the extension data is encrypted before the audio. RTP padding (P bit)
  is inside the encrypted part too and is removed after decryption: the
  official mobile client uses it.
- *Keepalive*: 8 bytes every 5 seconds.
- Opus silence frames (`F8 FF FE`) do not count as speech and are not
  end-to-end encrypted; they still go to the jitter buffer, where they mark
  the end of a sentence (playback stops cleanly instead of concealing).
- Received audio is played by RTP sequence number, not arrival order: a
  missing packet is rebuilt from the FEC data of the next one, or concealed
  (Opus PLC) for up to 60 ms; late packets are dropped.

**DAVE** (`discord/voice/dave.rs`, on top of the `davey` library). Since
1 March 2026 Discord only accepts clients with DAVE end-to-end encryption in
calls: MLS (RFC 9420, ciphersuite 2, P-256) for the keys, encryption of every
Opus frame before transport. Specification: <https://daveprotocol.com>.

| Op | Format | Direction | Use |
|---|---|---|---|
| 21 Prepare Transition | JSON | ← | `transition_id`, `protocol_version`; answered with 23, except `transition_id` 0 (re-initialization: executed at once) |
| 22 Execute Transition | JSON | ← | switch to the new keys |
| 23 Ready for Transition | JSON | → | ready for the transition |
| 24 Prepare Epoch | JSON | ← | `epoch: 1` = new group: new key package |
| 25 External Sender | binary | ← | the server's MLS identity (signs the proposals) |
| 26 Key Package | binary | → | our MLS key package (single use) |
| 27 Proposals | binary | ← | add/remove proposals to sign with a commit |
| 28 Commit Welcome | binary | → | our commit, plus the welcome for whoever joins |
| 29 Announce Commit | binary | ← | `transition_id` + commit to apply |
| 30 Welcome | binary | ← | `transition_id` + welcome to join the group |
| 31 Invalid Commit Welcome | JSON | → | invalid commit/welcome: start again with a new key package |

Binary messages from the server are `[seq u16 BE][opcode][payload]`, those
from the client `[opcode][payload]`. Rico's rules:

- `dave_protocol_version: 0` in the Session Description, or a transition to
  version 0: the call is closed (no voice without end-to-end encryption);
- no passthrough: frames that do not decrypt with DAVE are dropped;
- our audio starts only when the group key is ready;
- alone in the call (no other user in op 11) there is no group key: per the
  protocol's "Initial Group Creation" and "Sole Member Reset", a sole member
  only has a pending local group of one (epoch 0), and the group is made
  when someone joins (their add proposal arrives, we commit). The interface
  says so (`Encryption::Alone`) instead of a setup in progress;
- welcome and commit are accepted only if every group member is among the
  users the server announced (op 11/13);
- the privacy code (30 digits) is shown in the voice panel; per-user
  verification codes (45 digits) are available but not shown yet.

Verified with Discord's servers on 2026-11-07 (owner's account, microphone
off): DAVE v1 accepted, group formed with the official mobile client, same
privacy code on both sides, audio received and played.

## Calls between people

`store/calls.rs`, `gui/private_calls.rs`; from the unofficial documentation
(docs.discord.food), **not yet tried on Discord**.

- The voice is that of a server's channel with the conversation in its place:
  op 4 with `guild_id: null` and the conversation as `channel_id`;
  `VOICE_SERVER_UPDATE` comes with `channel_id` and no `guild_id`; the voice
  Identify has the conversation's ID as `server_id`.
- Calling: `GET /channels/{id}/call` says if we may ring (`ringable`); op 4
  makes the call exist (`CALL_CREATE`); then `POST …/call/ring` with
  `{"recipients": null}` rings everyone. Never sent again by itself, nor if
  someone is already in. Declining: `POST …/call/stop-ringing`.
- `CALL_CREATE` and `CALL_UPDATE` carry `ringing` (user IDs), the first also
  `voice_states`; `CALL_DELETE` ends the call. Only for the conversations we
  have. Calls started before we connected are not sent: op 13 `{channel_id}`
  asks for one, once per session, when its conversation is opened.
- Streams: op 18 with `type: "call"` and `guild_id: null`; the key is
  `call:{channel}:{user}`.
- In the history a call is a message of type 3 with `call: {participants,
  ended_timestamp}`.

## Watching a stream (Go Live)

The stream key is `guild:{guild}:{channel}:{user}`. Discord lets you watch only
from inside the stream's voice channel, so Rico joins it first (op 4,
microphone off), then (`gui/watch.rs`):

1. op 20 `{stream_key}` on the main gateway;
2. `STREAM_CREATE` `{stream_key, rtc_server_id, …}` and
   `STREAM_SERVER_UPDATE` `{stream_key, endpoint, token}` (a new one restarts
   the connection); `STREAM_DELETE` `{stream_key, reason}` ends it
   (`stream_full`, `unauthorized`, or the stream stopped). Rico shows the
   reason over the last picture for 5 s, then closes that stream;
3. a **second voice connection**, the same protocol as voice above, with
   these differences:
   - Identify: `server_id` is the `rtc_server_id`, plus `video: true` and
     `streams: [{type: "video", rid: "100", quality: 100}]`;
   - DAVE: the group's channel ID is `rtc_server_id − 1` (the stream
     connection has its own MLS group, with the streamer);
   - Select Protocol: `codecs` with Opus (payload type 120) and H.264 (101,
     retransmissions on 102: Discord's table, where 103/104 are H.265),
     `decode: true`, `encode: false`;
   - after op 4 the client sends op 12 (Video: `audio_ssrc`, `video_ssrc: 0`,
     no streams of its own) and op 15 (Media Sink Wants `{"any": 100}`); the
     server's op 12 maps `user_id` to `audio_ssrc`, `video_ssrc` and
     `streams[].{ssrc, rtx_ssrc}`.
4. op 19 to stop watching closes only the second connection: you stay in the
   voice channel.

**Video over RTP** (`video/h264.rs`):

- H.264 per RFC 6184: single NAL units, STAP-A (type 24) and FU-A (type 28).
  Packets are put back in order by sequence number (64-bit, wraps handled);
  a frame ends at the marker bit or when the timestamp changes; padding-only
  packets are skipped.
- After transport decryption each frame (Annex B, 4-byte start codes) is
  decrypted with DAVE as `VIDEO` media.
- Lost packets: RTCP NACK (`0x81`, type 205, PID + BLP) at most 3 times per
  packet: as soon as the next packet shows the hole, then every ping + 40 ms;
  retransmissions come on the RTX SSRC (RFC 4588: the original sequence
  number, then the original payload). A frame still incomplete after the time
  of two requests (133 to 400 ms, by the video's clock) is given up.
- Broken picture: RTCP PLI (`0x81`, type 206) at most every 2 s, until a
  keyframe (IDR, NAL 5, with SPS/PPS 7/8) arrives.
- RTCP is encrypted like RTP in the rtpsize modes: the first 8 bytes in clear
  as AAD, the rest encrypted, 4-byte counter at the end.

## Webcams in a call

`discord/voice/video_in.rs`, `gui/call.rs`, `capture/camera.rs`:

- The call's own voice connection carries the webcams. Identify adds
  `video: true` and `streams: [{type: "video", rid: "100", quality: 100}]`;
  Select Protocol lists Opus and H.264 with `encode: true, decode: true`.
- After op 4 the client sends op 12 with `video_ssrc: 0` (no webcam) and op
  15 Media Sink Wants `{"any": 100}`, always. Never `{"any": 0}`: the
  server applies it to everything it forwards, the participants' voice
  included, not to video alone (0.21.0-rc.1 went silent that way when the
  call view closed). Video out of sight is received and dropped. The server's op
  12 maps each person to `video_ssrc` and `streams[].{ssrc, rtx_ssrc}`; an
  op 12 without SSRCs means their webcam stopped. Who has the webcam on also
  comes as `self_video` in voice states.
- Received video is handled as for streams (below): one decoder per source,
  started at its first frame and stopped when the view is hidden (the
  packets keep coming and are dropped before decoding).
- Our webcam: op 4 on the main gateway with `self_video: true`, then op 12
  with our `video_ssrc`/`rtx_ssrc` (from Ready's `streams`, else the two
  SSRCs after ours) and one stream `{type: "video", rid: "100", active:
  true, quality: 100, max_bitrate, max_framerate, max_resolution}`; frames
  are encrypted with DAVE as `VIDEO`/`H264` and sent as for Go Live.
  Turning it off: op 12 with `video_ssrc: 0`, then `self_video: false`.
- Verified against the test server (`voice/mock.rs`: our webcam's frames
  arrive end-to-end encrypted and stop when it is off) and on Discord by the
  owner (2026-12-23).

## Streaming our screen (Go Live)

`gui/golive.rs`, `capture/`, `video/encoder.rs`, `discord/voice/mod.rs`:

1. op 18 `{type: "guild", guild_id, channel_id, preferred_region: null}` (we
   must be in the voice channel); Discord answers with `STREAM_CREATE` for
   our key `guild:{guild}:{channel}:{us}`, then we send op 22
   `{stream_key, paused: false}`; `STREAM_SERVER_UPDATE` gives the server;
2. a stream connection like the one for watching, with these differences:
   - Identify: `video: true`, `streams: [{type: "screen", rid: "100",
     quality: 100}]`; Ready answers with `streams[].{ssrc, rtx_ssrc}` for our
     video (if missing, the SSRC after ours and the one after that);
   - Select Protocol: H.264 with `encode: true`;
   - after op 4: op 12 `{audio_ssrc, video_ssrc, rtx_ssrc, streams: [{type:
     "video", rid: "100", ssrc, rtx_ssrc, active: true, quality: 100,
     max_bitrate, max_framerate, max_resolution: {type: "fixed", width,
     height}}]}`, then op 5 `speaking: 2` (soundshare) on the audio SSRC;
3. each encoded frame (Annex B) is encrypted with DAVE as `VIDEO`/`H264`
   (NAL headers in clear, as the protocol wants), split into packets of at
   most 1100 bytes (single NAL units, FU-A for larger ones), payload type
   101, marker on the last packet, 90 kHz timestamp. Each packet has the
   RTP extension bit, the extension's profile and length (`BE DE 00 01`) in
   clear and one element encrypted with the payload: playout delay (id 5)
   set to zero, written as Discord's own streamers do, `51 00 00 00` (length
   field 1, two bytes of value, one padding byte). With the three-byte form
   (`52 …`) the server silently drops every packet and viewers get error
   2012. Payload types follow Discord's table: 101/102 are H.264 and its
   RTX, 103/104 are H.265;
4. viewers' RTCP (decrypted like RTP, compound packets): PLI (206/1) and FIR
   (206/4) ask the encoder for a keyframe; NACK (205/1) sends the lost
   packets again (the last 1024 are kept) on the RTX SSRC with payload type
   102 (original sequence number first, RFC 4588). A sender report (200)
   for the video and the sound goes out every second;
5. the sound (48 kHz stereo) is Opus, DAVE, then like the voice on the
   audio SSRC; silence sends only a few silence frames;
6. op 19 `{stream_key}` ends the stream; `STREAM_DELETE` for our key also
   ends it on our side.

The encoder is OpenH264, Baseline profile, screen-content mode, bit-rate
control (2.5 Mbit/s at 720p 30), a keyframe at least every 10 s; when the
screen does not change the last picture is encoded again once a second.

Verified with the demo's fake voice server (real DAVE participants decrypt
the video and the sound, ask for a keyframe; the frames decode) and on
Discord's servers (2026-11-14): the official client shows the stream, the
receiver reports follow our sequence numbers and keyframe requests arrive.

Discord's streams are H.264 High profile (100), I and P frames only. OpenH264
up to 2.6 loses picture buffers when it is flushed in single-thread mode
(cisco/openh264 PR #4037): with this profile decoding stops after a few
frames. Rico therefore never flushes the decoder while watching.

Verified with Discord's servers on 2026-11-08 (owner's account, microphone
off): 1280×720 stream from the official client, about 30 pictures per
second, about 1 in 160 frames lost.

## Server folders

The folders are in the account settings, a protobuf (`PreloadedUserSettings`)
carried as base64 in JSON (`discord/folders.rs`, a minimal decoder with
limits: at most 4 MB, 1000 folders, 1000 servers per folder, names cut to 64
characters):

- field 1 `versions` → 3 `data_version`;
- field 14 `guild_folders` → `GuildFolders { 1 repeated GuildFolder folders,
  2 repeated fixed64 guild_positions (deprecated) }`;
- `GuildFolder { 1 repeated fixed64 guild_ids, 2 Int64Value id,
  3 StringValue name, 4 UInt64Value color }`. An entry without `id` is a
  single server outside folders (it keeps the order).

Read with `GET /users/@me/settings-proto/1` (`{"settings": base64}`) after
`READY`; `USER_SETTINGS_PROTO_UPDATE` `{settings: {type, proto}, partial}`
keeps them in sync (with `partial` only the changed top-level fields are
there: the folders are replaced only if field 14 is present).

Saving: `PATCH /users/@me/settings-proto/1` with `{"settings": base64,
"required_data_version": n}`. The PATCH replaces each top-level field it
carries, so the body is a `PreloadedUserSettings` with field 14 only, whole
(fields of a folder Rico does not know are sent back as received). If
the settings changed meanwhile Discord answers `out_of_date: true` and keeps
its version: the editor reloads it. The answer's `settings` are the settings
after the change. The endpoint is rate limited: a save happens only on
"Save", never on each edit.

## Captcha

Some requests (seen on the QR login's ticket exchange) answer `400` with
`captcha_key`, `captcha_service` (`hcaptcha`), `captcha_sitekey`,
`captcha_session_id`, `captcha_rqdata` and `captcha_rqtoken` (hCaptcha
Enterprise). The answer would go in `X-Captcha-Key` (plus
`X-Captcha-Session-Id` and `X-Captcha-Rqtoken`). Tried on 2026-11-18 with a
local page showing the widget (0.17.0-rc.1): the user solved it, Discord
asked for a new captcha, i.e. refused the answer, most likely because it is
bound to discord.com. Making the page or Rico look like discord.com would
be getting around Discord's check, so Rico does not show captchas: it tells
the user to use the email login, wait, or the token. In the same case the
browser's QR login on discord.com also failed while email and password
worked: Discord limits the QR login of an account after several attempts.

## Status

Also in the account settings: field 11 `status` → `StatusSettings { 1
StringValue status ("online", "idle", "dnd", "invisible"), 2 CustomStatus
custom_status, 3 BoolValue show_current_game, 4 fixed64
status_expires_at_ms, 5 UInt64Value status_created_at_ms }`, `CustomStatus
{ 1 string text, 2 fixed64 emoji_id, 3 string emoji_name, 4 fixed64
expires_at_ms, 5 fixed64 created_at_ms, 6 StringValue label }` (field
numbers from the community's `discord-protos`). Rico saves it with a PATCH
holding field 11 only, whole: unknown fields are sent back as received,
except 4 and 5 (the timer of a timed status), dropped when the status
changes. No `required_data_version`, as the official client. The custom
text is one line, without control characters, at most 128 characters. The
same status is then sent on the gateway (op 3). Tried on Discord
(2026-11-16): status and custom status are saved (they come back after a
restart) and the member list shows the change at once.

Servers not yet in the settings (just joined) are shown on top, as Discord
does; ids of servers we are no longer in are kept (they may be only
unavailable) but not shown.

## Polls, forwarded and voice messages, stickers

From Discord's documentation, and for voting from the requests of its web
client described in public issues of client libraries; **not tried yet on
Discord** (2027-01-02), only in the demo.

- `poll` in a message: `question`, `answers` (`answer_id`, `poll_media`),
  `expiry`, `allow_multiselect`, `results.answer_counts` (`id`, `count`,
  `me_voted`; an answer without votes can be missing). Voting: `PUT
  /channels/{id}/polls/{message}/answers/@me` with `{"answer_ids": ["1"]}`;
  an empty list takes the vote away. `MESSAGE_POLL_VOTE_ADD` and `_REMOVE`
  carry one answer each. When it closes, a message of type 46 says who won
  in the fields of an embed.
- Forwarded: `message_snapshots[0].message`, without author nor id;
  `message_reference.channel_id` is where it comes from.
- Voice message: an attachment with `duration_secs` and `waveform` (base64,
  one byte a level, at most 256), an Ogg file with Opus.
- `sticker_items`: `format_type` 1 PNG, 2 animated PNG (Rico shows the first
  picture), 3 Lottie (no picture to download), 4 GIF.

## People, private groups, invites

Requests of the client as known from community documentation and libraries;
**not tried yet on Discord** (2027-01-02), only in the demo.

- `PUT /users/@me/relationships/{user}` with `{"type": 2}` blocks; `PATCH`
  with `{"nickname": "x"}` (or `null`) changes the nickname; `PUT` and
  `DELETE …/ignore` ignore someone or no longer (`user_ignored` in the
  relationship; the type stays, 0 if there is none).
- `GET` and `PUT /users/@me/notes/{user}`: `{"note": "…"}`, 404 if there is
  none.
- Groups: `POST /users/@me/channels` with two or more `recipients`; `PUT` and
  `DELETE /channels/{id}/recipients/{user}`; `PATCH /channels/{id}` with
  `name`; `DELETE /channels/{id}` leaves. `CHANNEL_RECIPIENT_ADD` and
  `_REMOVE` say who came and went.
- `GET /invites/{code}?with_counts=true`, then `POST /invites/{code}` joins;
  the server comes with `GUILD_CREATE`. `show_verification_form`: the rules
  are still to accept, which Rico does not do.

Rico asks where an invite leads only when one looks at it (the official
client asks for every invite on screen). Joining and making or changing a
group are sent once: no new try after a 429, unlike the other requests, and a
captcha is only reported.

## Threads, forums, pins, mute

As known from community documentation and libraries; **not tried yet on
Discord** (2027-01-02), only in the demo.

- `POST /channels/{id}/messages/{message}/threads` `{"name"}`, or
  `POST /channels/{id}/threads` `{"name", "type"}` (11 public, 12 private);
  in a forum `{"name", "applied_tags", "message": {"content"}}`.
  `PATCH /channels/{thread}` with `name`, `archived` or `locked`; `DELETE`.
- What a thread notifies: `PATCH …/thread-members/@me/settings` `{"flags"}`: 2
  everything, 4 mentions, 8 nothing (`THREAD_MEMBER_UPDATE` says it back).
- Posts: `GET /channels/{forum}/threads/search` with `sort_by`, `tag`,
  `name`, `offset`: `threads` and their `first_messages`. Flag 2 of a thread:
  kept at the top; flag 16 of a forum: a tag is required.
- Pins: `PUT` and `DELETE /channels/{id}/messages/pins/{message}`, with
  `PIN_MESSAGES`.
- `PATCH /users/@me/guilds/{id or @me}/settings` with `channel_overrides`, by
  channel: `muted` and `mute_config`, or `message_notifications`. A category
  mutes its channels.
- Search: `author_id`, `mentions`, `min_id` and `max_id` (a day as an ID).

## Bots: buttons, commands, forms

As known from community documentation and libraries; **not tried yet on
Discord** (2027-01-02), only in the demo.

- `POST /interactions`: `type` 2 a command, 3 a button or menu, 4 asking for
  suggestions, 5 a form; with `application_id`, `channel_id`, `guild_id`, the
  gateway's `session_id`, a `nonce` and `data`; for a button or menu also
  `message_id` and `message_flags`. Sent once, never tried again.
- Commands: `GET /guilds/{id}/application-command-index`, or
  `/channels/{id}/…` in a private conversation with a bot. Rico asks the first
  time `/` is written there. `default_member_permissions` says who sees one.
- The answer comes as a normal message (flag 64: only we see it, 128: the bot
  is still thinking), or with `INTERACTION_FAILURE`,
  `INTERACTION_MODAL_CREATE` (a form) and
  `APPLICATION_COMMAND_AUTOCOMPLETE_RESPONSE` (suggestions). Rico takes them
  only with the `nonce` of something it sent: a bot cannot open a form by
  itself.
- Nothing is sent without a click or Enter, except the suggestions of an
  option that has them, after a pause in the typing.
