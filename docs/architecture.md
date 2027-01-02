# Architecture

Rico is a single library (`src/lib.rs`) with two programs on top: the GUI
(`src/main.rs`) and the terminal (`src/bin/rico-tui.rs`). The network
code and the data do not know which interface is using them.

## Modules

```
src/
├── main.rs                 `rico` program (GUI)
├── bin/rico-tui.rs         `rico-tui` program (terminal)
├── bin/rico-sign.rs        release signing tool (owner's PC only)
├── lib.rs                  command line options, startup, logging
├── i18n.rs                 interface language (English, Italian): t(), tf!
├── config.rs               paths, saved token, language and settings, log file
├── session.rs              login steps shared by GUI and TUI: pasted token,
│                           email form, Discord's answers, session client
├── settings.rs             client settings (theme, zoom, layout, images, audio)
├── store.rs                session data, shared by the two interfaces
├── store/friends.rs        friends, friend requests, blocked people, friends' status
├── store/mentions.rs       who and which roles the `@` list offers in a channel
├── store/reads.rs          read positions, mentions, notification settings
├── store/groups.rs         private groups: who is in them, what we can do
├── store/threads.rs        threads: permissions from the channel, membership
├── text.rs                 Discord tags (<@id>, <#id>, <:emoji:id>, <t:…>)
│                           made readable; `:name:` → server emoji when sending
│                           times, day labels, channel symbols
├── permissions.rs          Discord permissions: what we can see and do in each
│                           channel (roles, overwrites, owner, timeout)
├── markdown.rs             a message's formatting: blocks (headings, lists,
│                           quotes, code) made of styled segments, named links,
│                           spoilers (`||…||`) found and numbered
├── links.rs                links opened in the browser: public http(s) only,
│                           checked, one argument, no shell
├── media.rs                downloads of images, GIFs and emojis: allowed
│                           servers, limits, animation decoding, saving files
├── update.rs               in-app updates: signed manifest, downgrade checks,
│                           installer download and check (docs/update-design.md)
├── demo.rs                 fake data for --demo
├── discord/
│   ├── gateway.rs          main WebSocket: identify/resume, heartbeat,
│   │                       events, commands (op 4 for voice)
│   ├── zlib.rs             zlib-stream decompression for the gateway
│   ├── rest.rs             REST API: profile, history, sending (replies,
│   │                       files), edits, deletions, reactions, GIF search
│   ├── folders.rs          server folders in the account settings (protobuf)
│   ├── member_list.rs      the member list of a server channel (op 37 ranges)
│   ├── remote_auth.rs      QR login (RSA-OAEP + ticket)
│   ├── password_login.rs   email and password login, two-factor code
│   ├── components.rs       what bots send to click or fill in: buttons, menus,
│   │                       forms, commands; limited in size when read
│   ├── models.rs           data models, tolerant of missing fields
│   └── voice/
│       ├── mod.rs          connection to the voice server (voice gateway v8,
│       │                   UDP, ping, who is speaking, reconnection, audio)
│       ├── dave.rs         DAVE end-to-end encryption (opcodes 21–31)
│       ├── crypto.rs       encryption of audio packets (AES-GCM, XChaCha20)
│       ├── rtp.rs          RTP headers, IP discovery, RTCP NACK/PLI, RTX
│       ├── congestion.rs   the system's network queue full: packets skipped
│       ├── video_in.rs     received video: one decoder per source, only while shown
│       └── mock.rs         local fake voice server (demo and tests)
├── gui/
│   ├── mod.rs              GUI state, messages, update (routing to the
│   │                       areas' handlers) and the general events
│   ├── layout.rs           the main window: top bar, server column,
│   │                       channel panel, member column, status bar
│   ├── chat.rs             the open conversation: message list and bodies,
│   │                       link previews and bots' cards, spoilers
│   ├── subscriptions.rs    gateway, QR, voice, streams, Go Live, timers
│   ├── covered.rs          a part of the window not drawn while covered
│   ├── preferences.rs      settings window, folders, theme, language
│   ├── login.rs            signing in (QR, token, email) and the session
│   ├── messages.rs         the open channel: history, sending, replies,
│   │                       edits, reactions, files, read marks, jumps
│   ├── calls.rs            voice calls, watching streams, our Go Live
│   ├── private_calls.rs    calls between people: calling, answering, the card
│   │                       of an incoming call, the bar in the chat
│   ├── images.rs           previews, avatars and icons, the GIF and emoji
│   │                       picker, the full-screen viewer
│   ├── people.rs           profiles, right-click menus, moderation, status
│   ├── context.rs          right-click menus: message, person, server icon
│   ├── jump.rs             going to a message of the open channel (replies)
│   ├── pins.rs             the panel with the channel's pinned messages
│   ├── search.rs           the panel to search the messages
│   ├── threads.rs          the panel with the channel's threads, joining and
│   │                       leaving, the button under a message
│   ├── found.rs            rows and frame shared by those panels
│   ├── members.rs          the member column, in four styles
│   ├── presence.rs         our status and custom status menu
│   ├── updates.rs          in-app updates: state, top bar, Settings › About
│   ├── tests.rs            GUI tests in the demo
│   ├── style.rs            themes (colour palettes) and widget styles
│   ├── settings.rs         the settings window
│   ├── folders.rs          server folders: column and editor
│   ├── friends.rs          the Friends view: tabs, requests, add by username
│   ├── anim.rs             widget for animated GIFs
│   ├── flight.rs           the picture that moves from the chat to the
│   │                       full-screen view and back
│   ├── motion.rs           short animations: buttons, panels, switches,
│   │                       highlight
│   ├── arrivals.rs         the messages: a new one rises from below
│   ├── reveal.rs           what opens by growing: folders, member list
│   ├── tiles.rs            the people of a call, who move to their places
│   ├── picker.rs           GIF and emoji picker
│   ├── compose.rs          reply, edit and delete bars, files to upload,
│   │                       actions over the message under the mouse
│   ├── mention.rs          the `@` list over the message field, tags on sending
│   ├── bots.rs             buttons and menus of bots, `/` commands, forms
│   ├── forum.rs            the posts of a forum
│   ├── places.rs           menu of a channel, thread or conversation (mute,
│   │                       notifications, archive…); new thread, post, pin
│   ├── social.rs           blocking, nicknames, notes, private groups, invites
│   ├── specials.rs         polls, voice messages, stickers, forwarded messages
│   ├── selectable.rs       message text that can be selected and copied
│   ├── profile.rs          user profile card (account and server profile)
│   ├── role.rs             role card from a role mention: its members
│   ├── stream.rs           Go Live: LIVE badge, preview card, Watch button
│   ├── call.rs             the call over the chat: people as tiles with their
│   │                       webcam, streams in the middle, webcam picture slots
│   ├── watch.rs            watching a stream: theatre view, overlays that hide,
│   │                       mini player, other streams, video widget
│   ├── golive.rs           our own stream: source picker, state, LIVE panel
│   ├── icons.rs            line icons for the voice and stream controls (SVG)
│   ├── ptt.rs              push-to-talk: keys in the window, system-wide hotkey
│   ├── awake.rs            Windows keeps the screen on while a stream is watched
│   ├── notify.rs           Windows notifications for new messages, their clicks
│   └── voice.rs            voice state, panel with microphone and privacy code,
│                           verification code card
├── capture/
│   ├── mod.rs              what we stream: sources, test picture, Running
│   ├── camera.rs           our webcam on Windows (Windows.Media.Capture)
│   └── windows.rs          screen/window capture (windows-capture), program sound (wasapi)
├── video/
│   ├── mp4.rs              minimal MP4 reader for Discord's GIF clips
│   ├── yuv.rs              decoded pictures (I420) → RGBA
│   ├── h264.rs             H.264 ↔ RTP: reordering, FU-A/STAP-A, losses; packetizer
│   ├── decoder.rs          OpenH264 decoder thread
│   ├── encoder.rs          OpenH264 encoder thread for our stream (Quality, Outbox)
│   └── convert.rs          captured BGRA → scaled I420, preview
├── audio/
│   ├── mod.rs              audio format (Opus 48 kHz), conversion to devices
│   ├── codec.rs            Opus encoder and decoder (the only file using libopus)
│   ├── device.rs           microphone and speakers (cpal, Windows only)
│   ├── clip.rs             plays a voice message (Opus in Ogg)
│   ├── ring.rs             the ringtone of an incoming call, made in code
│   ├── jitter.rs           jitter buffer per speaker and mixer (received voice)
│   ├── process.rs          microphone clean-up on its own thread: echo
│   │                       cancellation, noise suppression choice, gain
│   ├── dpdfnet.rs          DPDFNet's 16 kHz model: check, STFT, filters (tract)
│   ├── hotkey.rs           the push-to-talk key (parse, save, show)
│   ├── timer.rs            1 ms system timer during calls (Windows), so the
│   │                       20 ms voice timer is not late
│   └── dsp.rs              queues, resampling, voice activity detection
└── tui/                    terminal interface (ratatui)
    ├── app.rs              state and every event (keyboard, network)
    ├── input.rs            single-line text field (Unicode-aware)
    └── ui/
        ├── mod.rs          drawing: state → widgets, no network
        ├── format.rs       messages → lines: grouping, days, mentions, wrapping
        └── login.rs        login screen: QR, email and password, token
```

## Data flow

```
             events                        iced messages
Discord ──► gateway.rs ──► mpsc channel ──► Gui::update ──► Store ──► view
   ▲                                          │
   └──────── rest.rs / gateway commands ◄─────┘  (async Tasks)
```

- **Gateway, QR login and voice** run as tokio tasks and send their events on
  a channel (`UnboundedSender<E>` with `E: From<Event>`). Each interface
  converts them into its own messages.
- In the **GUI** these tasks are iced *subscriptions*
  (`Subscription::run_with_id`): iced starts and stops them by itself when the
  state changes. The subscription ID contains what must restart it (e.g. the
  session number after a new login, the attempt to join a voice channel).
- **Commands** to the gateway (today only op 4 for voice) go through a
  `GatewayHandle`, which the subscription sends to the GUI as soon as it
  starts. Commands are sent only after READY.
- **REST** calls and downloads are iced `Task::perform`s: the result comes
  back as a message (`History`, `Sent`, `PreviewLoaded`, …).
- **`Store`** holds servers, channels, users, messages of the opened channels,
  unread, who is typing and who is in voice channels. It is the same for the
  GUI and the terminal.
- **Permissions** are computed in the `Store` too (`permissions(channel)`,
  `can_send`, `can_connect`), so both interfaces hide the same channels and
  block the same actions. Without the data to compute them (roles or our
  identity not loaded yet) a server channel gets no permission and is not
  listed: missing data never opens anything. `channel_rows` computes our base permissions once
  per server and applies each channel's overwrites, so the list costs little
  even on big servers.

## Interface language

`i18n.rs` keeps the current language in a process-wide atomic (English by
default). Every text the user reads goes through `t("English", "Italiano")`
or `tf!("{n} English", "{n} Italiano", …)`, so both versions sit next to each
other in the code. The language is chosen at startup (`--lang`, then
`RICO_LANG`, then the saved `language` file) and the GUI can switch it
at runtime (the next redraw is in the new language). Logs, internal errors
and comments are English only.

## GUI

iced 0.14 Elm architecture: `Message` (events), `update` (changes the state
and returns a `Task`), `view` (builds the widgets from the state),
`subscription`.

Choices that matter:

- **The root is always a `stack`** (chat, then possibly the picker, the
  image viewer, the stream window or the mini player above). If the
  structure changed when a layer appears, iced would recreate the message
  list and the scroll position would go back to the bottom.
- **A covered chat costs nothing** (`gui/covered.rs`): under the stream
  window the base is wrapped in `Covered`, which still lays it out and keeps
  its widget tree (the scroll is kept) but neither draws it nor passes it
  events. Scroll and focus operations still reach it.
- **The message list is anchored at the bottom** (`anchor_bottom`, set
  *after* `direction`): new messages and old ones loaded while scrolling do not
  make the position jump.
- **Previews** in an in-memory cache (`previews`, at most 400) with a limit on
  concurrent downloads; boxes always have their final size, so the chat does
  not move when an image arrives.
- **Animated GIFs** (`gui/anim.rs`): when downloaded only the first frame is
  decoded; the original file is kept. All frames (scaled down to the display
  size) are decoded on a separate thread when the GIF appears on screen, and
  dropped 15 s after it left the screen, so memory follows what is visible,
  not what was loaded. The widget asks iced for a redraw at the time of the
  next frame, only while visible, rounded up to a common 33 ms grid: several
  GIFs share the same redraws (at most ~30 a second for the whole window) and
  late frames are skipped so the speed stays right.
- **Short animations** (`gui/motion.rs`): the background of the buttons and
  of the messages, the panels under the header, the switches. The widgets
  animate by themselves, without rebuilding the interface, and ask for the
  next frame (16 ms later, as each one draws the whole window) only while
  they move. "Reduce animations", or Windows' own setting, makes them arrive
  at once.
  A picture that opens in full screen (`gui/flight.rs`) asks the
  chat's widgets where it is. The video of a stream remembers where it was
  last drawn, so its next view (mini player, big one) starts from there.
  Folders and the member list (`gui/reveal.rs`) change the room they take:
  their content keeps its full size and is cut, and the window is laid out
  again at each step. The tiles of a call (`gui/tiles.rs`) keep each person's
  widget state by user ID; of who has left only the picture is still drawn.
- **Small images** (server emojis, avatars, server icons, profile banners):
  separate cache (`small_images`, at most 800) with its own download limit;
  avatars and icons are decoded and cut to shape off the interface thread, so
  iced gets ready pixels. Priority: server icons, the open profile, our
  avatar, who is in voice, the authors of the open channel, then emojis.
- **Updates** (`update.rs`, `gui/updates.rs`): a signed manifest from the
  latest GitHub release; the installer is downloaded only from GitHub's
  hosts, checked against the signed size and SHA-256, and started only
  after the user asks. Details in [update-design.md](update-design.md).
- **Voice**: `gui::voice::VoiceUi` holds the state (waiting for the server,
  connecting, connected, error), who is speaking, the statistics, the
  end-to-end encryption state (`Encryption::Alone` when we are the only one
  in the channel: there is no one to agree keys with, so the panel does not
  wait for them), microphone and sound. The connection is a
  subscription that starts when `session_id`, endpoint and token are all there
  (in the demo right away, towards the fake server). Switching channel sends
  only the new channel to Discord: a "leave" first would arrive late and close
  the new connection.

## Voice

The voice connection has three layers, all in `discord/voice`:

1. **Voice gateway** (WebSocket, v8): identify, heartbeat with `seq_ack` (the
   ping comes from here), choice of encryption, secret key, SSRC → user map,
   resume after a drop.
2. **UDP transport**: IP discovery, RTP packets with encrypted audio ("rtpsize"
   modes: header in clear as AAD, 4 byte counter at the end), RTP padding and
   extensions removed after decryption, keepalive.
3. **DAVE** (`voice/dave.rs`): MLS group and per-sender keys, through the
   `davey` library; every Opus frame is end-to-end encrypted before transport.

Audio path:

- incoming: UDP → transport decryption → DAVE → jitter buffer (one per SSRC,
  `audio/jitter.rs`: order by RTP sequence, 100 ms cushion, FEC or
  concealment for lost packets, backlog cut) → Opus decoder → mixer →
  speakers. The mixer is pulled when the speakers' queue drops under 40 ms
  (less than the cushion, or late packets would find their turn gone),
  so the sound card's clock sets the pace; a timer only checks every 10 ms;
- outgoing, only with the microphone on: microphone → clean-up thread
  (`audio/process.rs`: echo cancellation → noise suppression → gain →
  limiter, bounded 200 ms queue; RNNoise takes over if DPDFNet stays too
  slow) → voice activity detection → Opus encoder
  → DAVE → transport → UDP. The noise suppressors (Standard, RNNoise,
  DPDFNet) are described in [noise-suppression.md](noise-suppression.md).

`src/audio/` is separate from the network: `codec.rs` is the only file that
uses libopus (moving to a Rust codec such as `opus-rs` later only means
changing that file), `device.rs` opens microphone and speakers with cpal
(Windows only, one thread per device, released when the value is dropped),
`dsp.rs` contains bounded queues, resampling, voice activity detection
and the demo's synthetic voice. Protocol details in
[discord-protocol.md](discord-protocol.md).

### Streams

Watching a Go Live stream opens a second voice connection (`run_with_video`)
next to the one of the voice channel. Video path: UDP → transport decryption
→ `video::h264::Depacketizer` (one per SSRC; RTX packets are turned back into
the original ones) → DAVE (`VIDEO`) → `video::decoder` thread (OpenH264 →
RGBA) → `gui::watch::FrameSlot` → `VideoView` widget, which looks for a new
picture every 33 ms and only redraws (the interface is not rebuilt); after
about a second without a new picture it looks only every 100 ms, and goes
back to 33 ms at the next one. The network side asks again for lost packets (NACK) and for a
keyframe (PLI) when the decoder needs one. In the demo a moving test picture
is drawn instead (no network, no decoder).

The stream window (`gui/watch.rs`):

- **Theatre view**: the picture with the streamer, the channel and the
  controls in overlays that hide after 2.5 s without mouse moves. The idle
  timer (500 ms) runs only while they are shown, and mouse moves are
  handled about once a second while they are, so a still or moving mouse
  costs almost nothing.
- **Other streams in the channel**: a strip of up to 4 previews (the same
  previews as the hover card); a click switches stream. Only one stream is
  watched at a time.
- **Mini player**: Esc (when not in full screen) or the button shrinks the
  stream to a 400×225 player at the bottom right, over the chat, which can
  be used normally; the chat under the full window is `Covered`.
- Measured in the demo with software rendering: theatre view 105 % → 88 % of
  a core with the mouse still, 104 % → 93 % with it moving.

Our own stream goes the other way: `capture` (screen or window on the
capture thread, scaled and converted by `video::convert`) → one-place slot →
`video::encoder` thread (OpenH264) → `Outbox` (at most 6 frames) → the
stream connection (`VoiceOptions::golive`): DAVE → `video::h264::packetize`
→ transport → UDP. The program's sound goes into a bounded queue read every
20 ms like a microphone. Dropping `capture::Running` stops everything.

## Demo mode

`--demo` fills the `Store` with fake data (`demo.rs`) and opens no connection
to Discord. The demo's images, GIFs and emojis are generated locally
(`demo://…` addresses), the GIF picker returns fake results, and voice
connects to `discord::voice::mock`, a local voice server speaking the same
protocol as Discord, whose participants are real DAVE members. So the
interface and voice can be tried without an account and without the network.

## Performance

- `compress=zlib-stream` on the gateway: the READY of a user account weighs
  several MB uncompressed.
- The gateway payload is read only once: `op`/`t` right away, `d` stays raw
  (`RawValue`) and is deserialized directly into the final type.
- Messages are in memory only for the opened channels.
- At rest (no animation and no text cursor on screen) the GUI does not
  redraw: CPU close to zero.
- Heavy decoding (GIFs) off the interface thread; limits on frames (300),
  memory (64 MB per GIF) and download sizes.
