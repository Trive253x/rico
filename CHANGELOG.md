# Changelog

The version changes once per release cycle (see AGENTS.md, rule 7): the
first pull request after a release bumps it, a new feature the minor number
(0.2.0 → 0.3.0), a fix or improvement the patch number (0.2.0 → 0.2.1). The
next pull requests add their entries to the same "unreleased" section, which
gets its date from the first pull request of the following cycle. Numbers in
brackets are pull requests.

## 0.24.0 — unreleased

- **Calls between people**, one to one and in groups: the phone at the top of
  a conversation calls, and whoever is rung shows as "Ringing…" until they
  answer. Voice, webcams, streams and end-to-end encryption are those of the
  voice channels. Rico first asks Discord whether it lets you ring them; it
  never calls nor answers by itself, and you come in with the microphone off.
- **Being called**: a card comes down from the top of the window, whatever is
  open, with Decline and Answer, and a short ringtone made by Rico plays
  (Settings › Notifications turns it off; silent with Do not disturb). With
  Rico in the background there is a Windows notification too.
- A call that is on shows in the list of the conversations and, in the chat,
  as a bar with Join. The history says how long a call lasted, or that you
  missed it, instead of "(system message)".
- **Formatting of messages** and of bots' cards, as on Discord: bold, italic,
  underline, strikethrough, headings, lists, quotes, small text, code in the
  line and in blocks, with a button that copies them. Notifications, replies
  and the terminal show the text without the marks.
- **Links in the text can be clicked**: Rico shows the site and asks before
  opening the browser, as for the previews. A link with a name shows its
  address under the mouse; one whose name passes for another site's address
  is left written in full.
- **Polls**: the answers, voting and taking the vote back, the results with
  how many voted each, how long is left and who won.
- **Voice messages** play in Rico, with their waveform; they are downloaded
  only when you press play, from Discord.
- **Forwarded messages** show what was forwarded, from where and when, and
  **stickers** their picture. All of these were "(empty message)".
- **Blocking and ignoring** people from their right-click menu: their
  messages are hidden behind a line with Show, and make no notification nor
  unread mark.
- **Nickname** for a friend and a **note** about anyone, in their profile:
  only you see them.
- **Private groups**: making one with your friends, adding and removing
  people, its name, leaving it; who is in it shows on the right.
- **Joining a server** with an invite: the "+" in the server column, or Look
  under an invite in the chat. Rico shows which server it is before joining.
- **Bots**: the buttons and menus under their messages work, `/` in the
  message box lists their commands and helps to fill them in, and their forms
  open in Rico, with a reminder that they come from a bot. A bot's messages
  say APP beside its name and which command they answer; those only you see
  can be hidden.
- **Forums**: their posts, with tags, search and order; reading one,
  answering, writing a new one.
- **Threads**: starting one (from a message or not, private too), and from
  the right-click menu changing its name, archiving, closing and deleting it,
  and what it notifies; the archived private ones too.
- **Pinning** a message, after a question, and taking the pin away.
- **Search** by who wrote, who is mentioned and by day.
- **Mute** a channel, a category, a group or a conversation, for a while or
  until you turn it back on, and choose what a channel notifies: right-click
  on it.
- What Discord writes in a channel (someone joined, pinned a message,
  boosted the server, left the group…) is said on one line instead of
  "(system message)".
- The up arrow in an empty message box edits your last message.
- Files up to 20 MB per message, Discord's limit since August 2026 (it was
  10 MB).
- **The screen stays on while you watch a stream** (Windows): nobody touches
  mouse and keyboard then, and Windows turned it off or went to sleep.
- **New icon**: a penguin with a bandana and a stick of dynamite.

## 0.23.0 — 2026-12-29

- **Short animations** (150 ms): the panels under the header (search,
  threads, pins) come down from it, the background of buttons, channels and
  messages fades under the mouse, the switches of the settings slide, and
  the highlight of a message you went to fades out instead of vanishing.
  Closing stays immediate. Rico draws only while something moves, at most
  about 60 times a second; at rest nothing changes.
- **A picture opens from its place in the chat**: it grows from the thumbnail
  to the full-screen view, and goes back there when the view closes. If the
  chat has moved meanwhile, or Esc is pressed twice, it closes at once.
- More animations: the emoji and GIF window, the suggestions of `@`, the
  right-click menus and the cards of people and roles come from a little
  above or below; the marker of a server gets longer under the mouse and when
  the server is chosen; the number of mentions jumps when it grows, and a
  reaction when you add it.
- A watched stream shrinks to the mini player and grows back from it, keeping
  its proportions.
- The download of an update has a bar, which moves on smoothly.
- **More things move**: a new message rises from below and moves the others up
  (only at the end of the chat), pictures fade in when they arrive, folders
  open and close by growing, and so does the member list, pushing the chat.
  In a call whoever comes in grows in their place, whoever leaves fades away,
  and the others go to their new place.
- The green dot next to who is speaking in the channel list is gone: the name
  in green stays.
- **Reduce animations** (Settings › Accessibility) turns them all off. Until
  you choose, Rico follows Windows (Accessibility › Visual effects ›
  Animation effects), also when it changes.
- Fixed: on Windows, during a long call with the screen shared, the
  microphone or the speakers could stop opening ("Cannot change thread mode
  after it is set") until Rico was restarted.
- Fixed: Rico could leave and join a call or a stream again by itself when
  Windows' network queue was full for a moment ("os error 10055"). Now it
  skips that packet and goes on.
- **Fewer stutters in the streams and webcams you watch**: a lost packet is
  asked again at once and waited for according to the ping. Before, with a
  ping over about 50 ms it often came too late, and one lost packet cost about
  a second of video. The connection also has room for larger bursts.
- The log says how many lost packets came back, and what became of the
  frames of your own stream.
- Sign-in with the QR code: `rsa` 0.10, which closes a timing weakness of the
  old version (RUSTSEC-2023-0071; it was not exploitable in Rico).
- Dependencies updated, the part of Dependabot's pull request #143 that
  needs no change to the code: `tract-onnx` 0.23.11 → 0.23.12 (DPDFNet, with
  memory safety fixes for damaged models), `tokio` 1.54 → 1.55, `rand`,
  `socket2` and `unicode-width`. What waits, and why, is in docs/todo.md
  (4.5).
- Threads, search and pinned messages (0.22.0) tried on Discord by the
  owner: they work (README).
- Updates: a new everyday signing key, in place of the one lost with the old
  development PC. This release is signed with the spare key, which Rico
  already knows, so it installs like any other update.

## 0.22.0 — 2026-12-25

- **Threads**: the threads you joined are under their channel in the list,
  in the terminal interface too, with unread marks and mentions; they open
  and work like a channel. The new button in the header of a channel lists
  its active threads and, on request, the archived public ones; a message
  that started a thread has a button that opens it. In a thread the header
  goes back to its channel and lets you join or leave. Muting and
  notifications are the channel's; a thread you did not join is never marked
  unread, and only a mention of your name counts there. Search results in
  threads are now shown. Not yet: creating, renaming or closing a thread,
  archived private ones, a thread's own notification settings, forums.
- **Search in messages**: the magnifier in the header of a channel or a
  conversation (or Ctrl+F) opens the search, in the whole server or only in
  the channel, also only among messages with images, files or links. The
  newest results come first and a click goes to the message, in its
  channel. Discord does the search and is asked only with Enter or a click
  on a filter, never while typing. Not yet: filters by person or date,
  and the search in the terminal interface.
- **Pinned messages**: the pin button in the header of a channel or a
  conversation opens the list of its pinned messages (author, date, text,
  files), the latest pinned first; a click goes to the message. The list is
  asked to Discord only when it is opened, and again after a minute. Only to
  read: pinning and unpinning are not there yet, nor the panel in the
  terminal interface.
- **Going to a message however old it is**: from a pin or from the line of a
  reply. Before, a message more than 500 back was not reached; now Rico loads
  the ones around it. While looking at old messages a bar says so, with a
  button back to the latest; writing a message goes back by itself, and
  nothing is marked as read in the meantime.
- A long channel or thread name fades out before the buttons of the header,
  which always stay in their place (a long thread name used to push the
  pins and members buttons out of sight); under the mouse it shows whole.
- **Member list of big servers**: going from a channel to another and back
  could leave "No members to show". A late change to the list of the channel
  left wiped the new one, and Discord does not send again a list it is still
  updating: now Rico keeps them, and shows the open channel's.
- Names whose role has a colour too close to the background (black on a dark
  theme, white or yellow on a light one) are corrected just enough to be
  read, in the member list, the role card and the list of the tags.
- With the search, the threads or the pins open, the button of another one
  opens it with one click, not two.
- **Messages deleted all at once** (by a moderator or a bot) now go away from
  the chat, the pins and the search results: Rico only knew the event of a
  single deletion.
- A search result whose message is edited keeps the line of its files, and
  the text of its card.
- A thread or channel deleted while its messages load no longer leaves
  anything behind.
- Webcams tried on Discord by the owner: they work (README).
- Dependencies updated, the part of Dependabot's pull request #124 that
  needs no change to the code (all 27 updates together do not build):
  `base64` 0.22 → 0.23, `qrcode` 0.14 → 0.15 (QR login), `rfd` 0.15 → 0.16
  (the attach button's file dialog), `davey` 0.2.0 → 0.2.1 (DAVE),
  `tract-onnx` 0.23.10 → 0.23.11 (DPDFNet: same result and speed with the
  real model), and the fixes of `anyhow`, `bytes`, `chrono`, `serde`, `tokio` and `tracing`.
  Nothing changes in use. What waits, and why, is in docs/todo.md (4.5).
- **Encryption keys of calls cleaned up better**: the new `davey` wipes
  DAVE's keys from memory when they are replaced or the call ends, and
  encrypts whole the H.264 slices it cannot read fully.

## 0.21.0 — 2026-12-21

- **Rico installs in its own folder**: `%LOCALAPPDATA%\Programs\Rico`
  instead of the `…\Programs\ferrocord` left from the old name. Updating an
  old installation moves it there: the old folder loses only Rico's program
  files (and goes if then empty; anything else in it keeps it), the
  desktop and taskbar shortcuts are pointed at the new folder, and the
  settings and data (`%APPDATA%\rico`, `%LOCALAPPDATA%\rico`) are untouched.
  `scripts/test-installer.ps1` checks the move on Windows with test names,
  without touching the installed Rico.
- **Messages on several lines** (#107, reported by laurantoce): in the
  message field Enter sends and Shift+Enter starts a new line, as on
  Discord. Long text wraps instead of running off to the right, and the
  field grows with it up to about ten lines, then scrolls. With the `@` list
  open, Enter and Tab still choose and the arrows move in the list; Esc no
  longer takes the cursor out of the field.
- **Several streams at once**: up to 4 streams can be watched together,
  live and side by side in the call view, each with its own sound on/off,
  volume and ×; a click puts one in focus (big, the others live in a
  corner), the grid button goes back to side by side. Watching another
  stream no longer stops the one you were watching. The mini player shows
  one of them, and its × stops them all (they all keep playing, their sound
  included). Each stream is its own connection and decoder (hence the
  limit of 4).
- **A stream that ends closes by itself**, as in Discord: its picture
  stays for 5 seconds with why it ended ("The stream has ended.", "The
  stream is full…"), then it goes away (window, mini player or tile) and
  the status bar says it. Before, it stayed frozen until closed by hand.
- **Webcams and a call view like Discord's.** Joining a voice channel opens
  its call over the chat: the people as tiles with their webcam (or their
  picture), the streams in the middle; a click on a stream watches it in
  the middle, with the people kept on the left. The **webcam button** sends
  your own webcam (Windows: the default camera through
  `Windows.Media.Capture`, shared with other programs, 720p at 30 fps,
  H.264, end-to-end encrypted with DAVE like the voice). The camera opens
  only on that click and is released when turned off, when leaving the
  channel or closing Rico. The others' webcams are decoded only while the
  call view is on screen: in the chat they cost no CPU; at most 8 video
  sources per connection, one decoder thread each. They are still received
  out of sight: asking the server to stop them (op 15 `any: 0`) silences the
  voice too, which made 0.21.0-rc.1 go quiet after Esc, "Back to chat" or
  even on joining before the call view opened.
  The call connection now announces video and H.264 to the voice server,
  as Discord's clients do. Demo: people with a webcam show a moving test
  picture, yours is the test picture too.

## 0.20.2 — 2026-12-08

- **Watching streams works again**: Discord started sending stream servers
  as `weu.discord.media:443` followed by more text, and Rico refused them
  with "invalid voice server address". Spaces around the address are now
  ignored, a plain path after the host is kept and a query is dropped; the
  host is still checked as before (only `*.discord.media`, encrypted). The
  log notes the shape of what follows the host (lengths only).

## 0.20.1 — 2026-12-07

- **Security fix: `serde_json` 1.0.157** (from 1.0.154). It fixes
  RUSTSEC-2026-0650, where parsing a crafted JSON document could exhaust the
  stack and close Rico, and RUSTSEC-2026-0649 (a `RawValue` read from a map
  skipped validation). Rico parses everything Discord sends with it.
- `deny.toml`: the NCSA licence is allowed (`libfuzzer-sys`, through iced →
  image → rav1e; newer cargo-deny versions reject it otherwise), with the
  owner's approval.

## 0.20.0 — 2026-12-01

- **Fix: attachments that are not shown as a picture can be opened** (PDFs,
  archives, videos, and images when "Show images" is off or the preview
  failed). Their name was plain text with nothing to click; now it opens the
  viewer with the Download button. Nothing is run or opened automatically,
  and with "Show images" off the viewer downloads nothing until Download.
- **Selectable message text**: drag over a message to select part of it, a
  double click selects a word and a triple click the line; Ctrl+C (Cmd+C)
  copies it, a click elsewhere clears it, and the cursor is the text
  I-beam, as on Discord. Mentions, links and spoilers still respond to a
  click. Not yet in messages with server emojis in the text (they are laid
  out word by word).
- **Security advisory RUSTSEC-2026-0620** (`curve25519-dalek` 4.1.3, AVX-512
  backend): Rico is not affected, being built with stable Rust; explained in
  the README and ignored in `.cargo/audit.toml` with the owner's approval,
  until openmls allows the fixed 5.1.0.
- **Linux packages**: `scripts/package-linux.sh` builds Rico for Linux
  (x86_64) and makes a `.deb` (Debian, Ubuntu…) and an `.rpm` (Fedora,
  openSUSE…), with both programs, a menu entry and the icon. On Linux the
  window now carries the application ID `rico`, so the desktop shows Rico's
  icon for it. Releases carry the packages (`scripts/release-linux.sh`
  builds and attaches them; after a release from the PC,
  `scripts/package-linux.sh --upload <tag>` on Linux, or build in a cloud
  session and upload from the PC). The `.deb`'s file name has no `~`, which
  GitHub turns into `.` (in 0.20.0-rc.6 the file is `rico_0.20.0.rc.6_amd64.deb`
  while `SHA256SUMS-linux.txt` says `rico_0.20.0~rc.6_amd64.deb`: same
  checksum).
- **Voice on Linux (not tested)**: microphone and speakers through ALSA
  (cpal), which on most desktops reaches PipeWire or PulseAudio; it builds,
  but no call has been tried on Linux yet. Building needs the ALSA headers.
- **Tagging with `@`**: typing `@` and the start of a name in the message
  field opens a list of people and roles above it, as on Discord (people
  first, then the roles you may tag, then `@everyone` and `@here` if you
  may use them; at most 10 rows). The arrows move in it, Enter or Tab (or
  a click) choose, Esc closes it. The field shows `@name` and the message
  is sent with Discord's tag (`<@id>`, `<@&id>`). In a server the people
  come from those Rico already knows and, after a short pause in the
  typing, from a search on Discord's gateway (op 8, the same the official
  client makes; at most once per name typed). "Mention" in the right-click
  menu now writes `@name` too.
- **Link previews and bots' cards**: a link's page (site, title, text, a
  small picture; videos with a large one) and bots' "card" messages
  (coloured bar, author, title, text with mentions, fields three to a row,
  picture, footer and time) are shown under the message. Their pictures
  come only from Discord's proxy, never from the linked site. Texts are cut
  to Discord's limits and a malformed card loses only what is wrong.
- **Previews open in the browser**: a click on a preview's title (or on a
  page preview's link) asks "Open this link in your browser?", showing the
  site in large and the whole address, then opens it in the default
  browser. Its pictures open in Rico's full-screen view instead (see
  below). Only `http`/`https` web addresses: never local or private ones
  (`localhost`, `192.168.…`, `.local`…), nor ones with a user name or
  password; international names are shown as `xn--`. The address is
  handed to the system as one argument (`rundll32 url.dll`, `open`,
  `xdg-open`), never through a shell. Nothing is opened in the demo.
- **Pictures from links open and save like attachments**: a click on a
  card's picture or thumbnail, or on a link's image or GIF, opens it full
  screen (zoom, "Download"), like an attached image. It is downloaded from
  Discord's proxy, never from the linked site; a GIF from Tenor or Giphy is
  shown animated and saved as its clip (`.mp4`).
- **Spoilers**: `||text||` is a block of colour until clicked (also inside
  cards), pictures marked as spoilers are a "SPOILER" box, and the preview
  of a link written in a spoiler stays hidden with it. Hidden pictures are
  not downloaded until shown. In one-line previews, notifications and the
  terminal interface spoilers are `▒▒▒`.
- **DPDFNet steps aside when the computer cannot keep up**: if cleaning the
  microphone takes more than 12 ms per 20 ms of voice for 6 seconds (a busy
  computer: others would hear gaps), RNNoise takes over for the rest of the
  call and a notice says so, with "Always keep DPDFNet" and "Use RNNoise from
  now on". The new switch "Always use the chosen model" (Settings › Voice &
  video) keeps DPDFNet anyway; off by default.
- **Only DPDFNet's 16 kHz model is left**: the 48 kHz one (more than twice
  the CPU, the one that slowed down under load) was removed; the choice is
  now just "DPDFNet". Who had chosen it gets the 16 kHz model if already
  downloaded, otherwise RNNoise (told once); the old model's file (10.5 MB)
  is deleted from Rico's data folder.
- **The voice leaves on time on Windows**: during a call Rico asks Windows
  for a 1 ms system timer (as Discord and browsers do) and gives it back
  when the call ends. Without it the 20 ms voice timer often fired late
  when no other program had asked for it, and the voice left in small
  bursts, heard as lag (on consoles above all). Rico's first `unsafe` code
  (two calls into `winmm.dll` through `windows-sys`), approved by the owner.
- `docs/todo.md`: the goals for 1.0 (signed installer, stable voice,
  embeds and spoilers, threads, pins and search), proposed for the owner.
- **Someone's volume from their right-click menu**: the menu of a person
  (anywhere: channel list, members, chat, friends, the stream window) starts
  with their volume for you, 0–200% (as Discord's "User volume"); saved when
  the slider is let go. Not for yourself.
- **People next to a stream**: a right click opens their menu, with their
  volume (profile, message, mute for you, moderation as allowed…).
- **Esc with a menu or a small window open over the stream** (a person's
  menu, a profile, a role, a stream preview, a picture) closes only that (it
  also sent the stream to the mini player).
- Diagnostics: while watching a stream, once a minute the log says how its
  video went (packets, pauses over 500 ms and the longest, seconds without
  packets, seconds with packets but no new picture, pictures, losses,
  keyframe requests), numbers only, to tell a freeze caused by the person
  streaming or the network from one caused by Rico.
- **No moment without noise suppression when DPDFNet starts**: while its
  model loads (a fraction of a second) Standard cleans the microphone.
- **Who had chosen DeepFilterNet** (removed in 0.19.0) is told once that
  RNNoise is used now, and the new choice is saved.
- **Stream window, "theatre" style**: the video fills the window; over it,
  who is streaming (top left), the channel's people and how the stream is
  going (top right), and the controls floating at the bottom (microphone,
  sound, stream volume, people, mini player, full screen, stop watching,
  leave). Cards and controls go away 2.5 s after the mouse stops and come
  back when it moves (a timer only while they show). The people of the
  channel are a column on request (hidden at first).
- **Mini player**: Esc (out of full screen) or its button makes the stream a
  small window in the bottom-right corner over the rest of Rico, so you can
  chat and change channel while watching; a click on it makes it big again,
  × stops watching. The arrow keys stay with the rest of Rico meanwhile.
  Before, Esc stopped watching.
- **Several streams in a channel**: over the video, "Other streams in the
  channel" with each one's preview (Discord's still picture, asked only
  while the window shows them and at most once a minute), LIVE and name; a
  click watches that one instead (up to 4 shown, then "+N"). The mini
  player shows "+N live" and opens the big view. Watching several at once
  is not done: each would be its own connection and video decoder.
- The demo has a second stream (Marco) in Lounge.
- **Lighter stream window** (measured in the demo with software rendering,
  theatre view: about 105% → 88% of a core with the mouse still, 104% →
  93% with it moving):
  - the chat under the stream window is neither drawn nor given events
    while covered (its scroll position stays; its animations pause);
  - after about a second without a new picture (a still screen share, a
    paused stream) the video is looked at 10 times a second instead of 30,
    back to 30 as soon as a picture comes;
  - the mouse's moves over the video are listened to only when they change
    something (controls hidden, or once a second while they show), instead
    of rebuilding the window at every move.
- README: the known problems updated with the measures of 23 November 2026
  (voice timer with DPDFNet in a real call; DPDFNet when the computer is busy:
  dropped frames and microphone buffer overruns).

## 0.19.0 — 2026-11-23

- **Push-to-talk** (Settings › Voice & video › Input mode): the microphone
  sends only while the chosen key is held, also with Rico in the
  background, and for 200 ms after it is let go. The key is chosen by
  pressing it (modifiers allowed; Escape cancels) and is kept by position
  on the keyboard. On Windows it is registered system-wide (`RegisterHotKey`,
  through the `global-hotkey` crate) only while you are in a call with
  push-to-talk on, then released: while registered Windows gives that key to
  Rico only. If another program holds it, it works in Rico's window and a
  message says so.
- **Noise suppression**, **echo cancellation** and **automatic gain
  control** of the microphone (Settings › Voice & video › Voice processing),
  with `sonora`, a pure-Rust port of WebRTC's audio processing. Noise
  suppression and echo cancellation are on by default, automatic gain off.
  They run only while the microphone is on, on the voice connection's task,
  10 ms at a time; the echo canceller hears what the speakers are about to
  play.
- **Verification code per person**: in a call with end-to-end encryption,
  right click on someone in the same voice channel › **Verify end-to-end
  encryption** shows the 45-digit code of your pair (DAVE's pairwise
  fingerprint, as Discord's "Verify"); the same code on their side means
  nobody is in between. Worked out only on that click.
- Minimum Rust version 1.91 (needed by `sonora`).
- **Windows notifications** for direct messages and messages that mention
  you (by name, one of your roles, `@everyone`/`@here`), following the account's
  notification settings: muted servers and channels stay quiet, "all
  messages" servers notify every message. Not for the channel you are
  looking at, not with Do not disturb, at most 5 every 10 s. A click opens
  the channel. Settings › Notifications: on/off and whether the message text
  is shown.
- **Mention badges**: red numbers on servers, folders, channels and the
  direct messages button, and in the window title. Unread marks and
  mentions now come from the account (`read_state` in READY), so they are
  there at start, and follow what you read on other devices
  (`MESSAGE_ACK`).
- **Noise suppression to choose** (Settings › Voice & video › Voice
  processing): Off, **Standard** (WebRTC's, the default), **RNNoise**
  (`nnnoiseless`: also keyboard and sudden noise, light) and **DPDFNet**
  (below). Changes apply during a call. If the chosen one cannot start, Standard runs and a message says
  so. The old on/off setting is read as Standard/Off.
- **The microphone clean-up runs on a thread of its own** (echo
  cancellation, the noise suppressors, gain), no longer on the voice
  connection's timer. With a heavy noise suppressor and a Go Live stream at
  once, people (on consoles above all) heard the voice robotic and lagging:
  the processing shared the connection's time with the stream. Frames
  wait at most 12 ms for it, a thread that falls more than 200 ms behind
  drops frames instead of piling delay, and once a minute the log says how
  long the clean-up takes and how many timer ticks came late.
- README: a "Known problem" section on the voice timer on Windows (late
  ticks when no program raises the system timer resolution; not fixed yet).
- **DPDFNet**, the strongest noise suppression (experimental): DeepFilterNet2
  with dual-path blocks, trained not to cut into the voice (Ceva,
  Apache-2.0). Its model (10.5 MB) is not in the installer: choosing it
  downloads it once from Hugging Face (a fixed revision, checked against a
  fixed SHA-256 before saving and at every load; only `huggingface.co` and
  its CDN). It runs with `tract` on the clean-up thread, with the model's
  own settings (as upstream), about 20% of a core; its frames go out one
  timer tick later instead of being waited for (about 30 ms more delay in
  all).
- **DPDFNet 16 kHz**, a lighter choice (experimental): DPDFNet's `baseline`
  model (8.7 MB, downloaded and checked the same way). Rico filters the
  microphone down to 16 kHz for it and back up after, so the cleaned voice
  keeps nothing above 8 kHz. About 9% of a core on the owner's PC (the full
  one about 22%), about 12 ms more delay.
- **DeepFilterNet removed** (it was in the release candidates): with it
  people on consoles heard holes in words ("casa" as "c-asa"), because it
  writes exact zeros where it hears no voice. DPDFNet takes its place; a
  saved DeepFilterNet choice becomes RNNoise. The installer is smaller
  (its model was built in).
- **Our voice no longer arrives "lagging" after a pause** (heard on
  consoles above all, more often with a strong noise suppressor, which
  leaves more pauses): the RTP timestamp did not move on during silence, so each new
  sentence looked late to the listeners' jitter buffers, which stretched it
  to catch up. Now each sentence starts on the clock (time passed in
  silence, never backwards), and the 5 silence frames at the end of a
  sentence go one per 20 ms instead of all at once.
- Diagnostics: the first 30 pauses in the audio received in a call are
  written to the log as numbers only (pause length, how far the sender's
  RTP sequence and timestamp moved), to see how the official clients number
  their audio after a pause.
- **No more clipping after noise suppression**: peaks above 80% are
  rounded off (soft limiter) instead of cut flat, for every suppressor.
- **The log has a limit**: 20 MB per run, and one bigger than 5 MB at start
  becomes `rico.old.log` (above 80 MB it is deleted instead). An error
  repeated by the graphics library on every frame had made it 1.35 GB.
- **Check now** in Settings › About: looks for an update at once, without
  waiting for the daily check (only when updates are on; not in the demo).
- **Right click on a server icon**: **Mark as read** (its channels, here
  and on your other devices), **Mute server** / **Unmute server** (the
  account's setting: no notifications, no unread marks), **Server
  folders…**, **Copy server ID** and **Leave server** (with a confirmation;
  not offered to the owner). Before, a right click opened the folder editor.
- Opening a channel, or a message arriving in it while you look at it,
  tells Discord how far you read (as the official client), at most once
  every 3 s per channel.
- Security: `url` 2.5.9 (from 2.5.8) for RUSTSEC-2026-0592, a stack
  overflow in `Url::origin()` on nested `blob:` URLs. Rico does not call it
  directly (it may be reached through `reqwest`), so the risk was low; the
  local CI's security check now passes again.
- **Alone in a voice channel** the panel no longer stays on "Setting up
  end-to-end encryption…" as if stuck: it says "Voice connected · only you
  here" and that end-to-end encryption starts when someone joins. By the
  DAVE protocol a sole member has no group key (only a pending group of
  one), so nothing is sent until then, as before. Streaming with nobody
  watching says the same. The re-initialization transition (`transition_id`
  0, e.g. after the others leave) is executed at once without answering
  "ready", as the protocol says.

## 0.18.0 — 2026-11-19

- **Friends**, at the top of the direct messages, like on Discord: tabs
  **Online** and **All** (avatar with the status, custom status or game,
  **Message** and **Remove** with a confirmation), **Pending** (requests
  received with **Accept** and **Decline**, sent ones with **Cancel
  request**), **Blocked** (**Unblock**) and **Add friend** (by username).
  The red number on "Friends" and on "Pending" counts the requests waiting
  for you. Everything follows Discord live (`RELATIONSHIP_ADD`, `_UPDATE`,
  `_REMOVE`, friends' `PRESENCE_UPDATE`).
- Friend actions are sent only on a click, one at a time per person; the
  usernames are checked before sending; Discord's refusals are explained
  (unknown username, requests turned off, already friends) and a captcha
  request is reported, never solved or retried.
- Without conversations yet, the direct messages open on Friends.
- The "Friends" entry has a drawn icon (two people): the 👥 emoji first
  used is missing from the interface font and showed as a small rectangle.
- The demo has friends, a request received and one sent, and a blocked
  person.
- **Voice indicators** next to the people in voice channels, in the stream
  window and in the member list: microphone off and sound off, in grey when
  they did it themselves, in red on a red background when a moderator did
  it in the server (so they differ also without colours), and "muted for
  you" when you muted them only for yourself. The mouse over an icon says
  what it means. Before, only a red microphone was shown, for both.

- **In-app updates (Windows).** Once a day Rico
  asks GitHub for the newest release's manifest, accepts it only if it is
  signed with the author's Ed25519 key, downloads the installer in the
  background (bar at the top: "Downloading Rico X… 42%", then "Rico X is
  ready" with **Restart now**), checks it again, starts it in silent mode
  (Inno Setup's small progress window) and Rico opens again by itself
  showing "Rico updated to X". Switch in Settings › About, on by default
  (GitHub sees the IP address once a day).
- Against downgrades: only a signed version strictly newer than the running
  one, never below the highest version already seen, the installer bound to
  the signed size and SHA-256, a manifest older than 90 days (or older than
  the last one seen) refused, and the installer itself refusing to go back
  in update mode. A signed list can mark versions with a known flaw: Rico
  then shows a red bar asking to update.
- Downloads only from `github.com` and GitHub's file hosts, every redirect
  checked, at most the signed size (never more than 64 MB), into Rico's own
  data folder; the installer is held open without write sharing between
  the last check and its start.
- The signing keys exist (everyday and offline spare) and their public
  keys are in the program, so updates are active from this version; the
  first in-app update is from 0.18.0-rc.1 to the next signed release.
- `rico-sign`: the tool that makes the keys (everyday one in the system
  keychain, spare one in a file to keep offline), the manifest and its
  signature, on the author's PC only.
- The installer: in update mode it opens Rico again at the end and refuses
  to install a version that is not newer than the installed one, candidates
  included (`0.18.0-rc.1` < `rc.2` < `0.18.0`).
- Rico removes the installers of updates already applied from its `updates`
  folder (about 13 MB each), a few seconds after the start (right after an
  update the installer is still running, so its file is in use); an update
  downloaded but not installed yet stays.
- Settings saved with a UTF-8 byte order mark (Notepad, PowerShell 5) are
  read instead of being replaced by the defaults.
- When both the stable and the candidate check fail, the log names both
  errors (before, a failing candidate check was hidden behind the stable
  one).
- **What's new** button on the "ready" and "updated" bars: opens the
  release notes on GitHub (only Rico's release pages).
- **Release candidates** as an option (Settings › About, off by default):
  the newest candidate is offered when it is newer than the newest stable
  release; the highest version seen is kept per channel, so turning the
  option off never blocks the next stable release.
- Release scripts: candidates are built as `<version>-rc.N` (the program and
  the installer know it), and once the signing key exists each release also
  gets the signed `rico-update.json` and `.sig` (`rico-sign status` tells
  whether the build has keys).

## 0.17.0 — 2026-11-18

- **Right click on a person** — their name or avatar in the messages, the
  member list (every style) and the voice channels — opens their menu at the
  cursor, like on Discord: Profile, Mention (where you can write), Message
  (opens your direct messages with them, or starts them), Mute or Unmute
  only for you, then the moderation your permissions and roles allow: server
  mute / unmute, deafen / undeafen and disconnect while they are in a voice
  channel of that server (done at once), Timeout, Kick and Ban: these open a
  small window where the menu was, with the question and Confirm / Cancel
  (for Timeout first the length), not the whole user card. The outcome goes
  to the status bar ("Marco: kicked from the server."). The permissions and
  the role hierarchy are checked again before anything is sent. Last, Copy
  username and Copy user ID. A click elsewhere, a second right click or Esc
  closes the menu or the small window; only one is open at a time.
- Timeout lengths read "1 day" and "1 week" instead of "1 days" and
  "1 weeks".
- "Message" asks Discord for the conversation only when there is none yet
  (`POST /users/@me/channels`); nothing is sent in the demo.
- Watching a stream: the colours and the coloured edges are now as in the
  official client. The decoder library converted pictures with the colours
  of standard-definition video (BT.601) and repeated each colour sample over
  2×2 pixels; Rico now converts them itself, with BT.709 for HD streams (720
  lines and more) and the colour smoothed between pixels.
- Watching a stream: the video no longer goes black for a moment from time
  to time. Since iced 0.14 a new image is uploaded to the graphics card in
  the background and nothing is drawn until it is ready; with a new picture
  every frame, now and then the frame was empty. Each picture is now
  uploaded before it is shown (about a millisecond) and the previous one
  stays on screen until then. The video also no longer starts black when
  that part of the window is rebuilt.
- QR login: when Discord asks for a captcha, the message now says what
  works: Discord is limiting the QR login for that account, so use the Email
  tab, try again in a few hours, or the token. (A page to solve the captcha
  in the browser was tried in 0.17.0-rc.1 and removed: Discord refuses an
  answer not given on discord.com.)

## 0.16.0 — not released on its own (shipped in 0.17.0)

- **Right click on a message** opens its menu where the cursor is: add
  reaction, reply, edit (yours), copy text, copy message link, copy message
  ID and delete (yours, or with the permission to manage messages; asks for
  confirmation as from the bar). Only what the permissions allow is offered
  and checked again when chosen. A click elsewhere or Esc closes it.
- Member list, "by activity" style: the "Offline — N" row no longer wraps on
  two lines in a narrow column (the faces are cut instead).

## 0.15.0 — 2026-11-17

- **Your status**: a click on your name at the bottom left opens a menu to
  be online, idle, do not disturb or invisible, and to set a custom status
  (up to 128 characters) that can go away by itself after 30 minutes, 1
  hour, 4 hours or at midnight. They are saved in the account settings, as
  the official client does, so every device shows them; this session also
  sends them to Discord at once (gateway op 3), after connecting and when
  they change on another device. The dot on your avatar shows the status,
  the line under your name the custom status. "View profile" is in the same
  menu.
- Until now Rico connected as "online" whatever status the account had:
  it now follows the saved one.
- **Attach button** (paperclip) left of the message field: opens the
  system's file dialog; the chosen files go through the same checks as
  dropped ones (permissions, at most 10 files and 10 MB). New dependency:
  `rfd` (Windows' own dialog; on Linux the XDG portal, without GTK).

## 0.14.0 — 2026-11-17

- **Four styles for the member list**, chosen in Settings › Appearance ›
  Member list (saved):
  - **Classic**: as before, groups by role.
  - **Compact**: short rows with small avatars, so about twice as many
    people fit; a search field over the loaded members, the member and
    online counts, a coloured dot for each role group, and "LIVE", "in
    voice", "idle" or "do not disturb" on the right.
  - **Rich**: a bigger row per person with a ring in the status colour and
    a line on what they are doing: streaming or in voice (with the channel),
    typing here, their custom status or game, otherwise idle / do not
    disturb.
  - **By activity**: who is in a voice channel of the server first (LIVE
    badge, muted microphone), then who is typing or wrote in the open
    channel in the last 15 minutes, then online, and offline folded in one
    row with their faces (a click unfolds them).
- Everything shown comes from data Rico already receives (member list,
  voice states, typing, loaded messages): no new requests to Discord.
  Custom statuses and games are read from the member list when Discord
  includes them (control characters removed, at most 128 characters); Rico
  still subscribes with activities off, so they may not appear for
  everyone.
- An unknown member list style in `settings.json` (from a newer version)
  falls back to Classic instead of resetting all the settings.
- Development: `scripts/ci-linux.sh` also runs clippy on the Windows code
  cross-compiled with MinGW, and `scripts/release-linux.sh` builds the
  Windows installer on Linux (MinGW, Inno Setup under Wine) and can publish
  releases with the same rules as `ci-local.ps1 -Publish`. Either local CI
  is now enough before a merge (AGENTS.md, rules 9 and 10).
- **New role card** (a click on `@role`): the role's colour, the faces of
  its first six members (and how many more), how many of them are online
  now and how many Rico has loaded, the online ones as chips to open their
  profile, and "See all" for the whole list.

## 0.13.2 — 2026-11-17

- Mentions can be clicked: `@person` opens that person's profile (with the
  server part in a server), `@role` opens a card with the role's colour and
  the members with that role, sorted by name; a click on a name opens the
  profile. The card lists only the members Rico has loaded so far (member
  list, messages, voice channels) and says so: the server's whole member
  list is never downloaded for it. Esc or a click outside closes it.
- The demo's #general has a message mentioning two roles, to try it.
- Development: `scripts/ci-linux.sh` runs the local CI's quality and
  security checks on Linux (cloud sessions); `ci-local.ps1` on the Windows PC
  is still needed before merging. Fixed what it found: Windows-only screen
  capture code unused on Linux (clippy), a doc comment too long for newer
  clippy, and a screen capture test that failed now and then because it did
  not wait for the previews.

## 0.13.1 — 2026-11-17

- Role mentions (`<@&id>`) show the role's name, as in Discord (`@Moderators`),
  instead of a fixed `@role`: the text was made readable without the
  server's roles. A role that is not in the channel's server (deleted, or of
  another server) shows as `@unknown-role`. Same in the window and in the
  terminal.
- A mention of one of your roles is highlighted like a mention of you, and
  the message gets the mention background, as in Discord.

## 0.13.0 — 2026-11-15

- **ferrocord is now Rico.** The programs are `rico` and `rico-tui`, the
  window and the help say Rico, the installer is `rico-setup-<version>.exe`
  and the repository is `Trive253x/rico`.
- Nothing is lost moving from ferrocord: at the first start the settings,
  language and log folders are moved to the new ones (`…\rico\rico\…`),
  and the token saved in the `ferrocord` keychain entry is moved to the
  `rico` one (the old entry is deleted only once the new one is saved).
  Logging out deletes both entries.
- The installer keeps the same AppId, so it updates the ferrocord
  installation in place, and removes `ferrocord.exe`, `ferrocord-tui.exe`
  and the old Start menu and desktop shortcuts.
- The environment variables are now `RICO_TOKEN`, `RICO_LANG` and
  `RICO_LOG`; the `FERROCORD_…` ones still work.
- Discord sees the client as `rico` (user agent and gateway properties).
- **Seven new themes** in Settings › Appearance: five dark ones (Forest,
  Ocean, Sunset, Graphite, Rosé Pine) and two light ones (Solarized light,
  Mint). A test checks that every theme keeps text, secondary text and
  button labels readable (contrast of at least 4.5:1); the accent of the
  light theme is a touch darker to pass it.

## 0.12.0 — 2026-11-15

- **Window on iced 0.14** (from 0.13), the graphical library of the whole
  interface. The code follows its new API: spaces and rules, widget ids
  and operations (focus, scroll), the program builder, subscriptions (a
  small `keyed` helper keeps each connection running while its key stays
  the same, as before), the GIF and stream video widgets (`update` instead
  of `on_event`), the new style fields (button pixel snapping off, the
  middle-click scroll overlay in the app's colours). Nothing is meant to
  look or behave differently; to be checked by hand.
- With iced 0.14, `image` 0.24 → 0.25 (the same copy iced uses now) and
  `dark-light` 1.1 → 3 (iced no longer uses it, so ours is the only copy).
- ratatui 0.30 leaves control characters out of the terminal cells by
  itself; ferrocord's own filter stays, and has a test of its own.
- Rust 1.88 is now the minimum (iced 0.14, wgpu and image need it).
- README: a comparison with the official client measured on the owner's PC
  (memory, processes, disk, start), the icons of the message bar and the
  jump to the replied message.
- Terminal interface on the current libraries: `ratatui` 0.29 → 0.30 and
  `crossterm` 0.28 → 0.29, updated together (ratatui 0.30 uses crossterm
  0.29, so no second copy). No code change was needed; it is the base for
  bringing the terminal to the level of the window (docs/todo.md, 3.12).
- The crypto group of Dependabot's #39 (aes-gcm, chacha20poly1305, sha2,
  rand, openmls) waits: `davey`, the DAVE library, in its latest version
  (0.2.0) still uses openmls 0.8 and the current crypto crates, so
  updating ours would only add second copies.

## 0.11.1 — 2026-11-15

- Dependencies updated, in the first of the groups that replace Dependabot's
  pull request #39 (which with all 18 updates together did not build):
  `tokio-tungstenite` 0.24 → 0.30 (gateway, voice and QR connections),
  `directories` 5 → 6 (where settings and logs are kept: same folders as
  before), `emojis` 0.6 → 0.9 (emoji picker), and the compatible fixes of
  `flate2`, `openh264` and `unicode-width`. Nothing changes for the user.
- The button that stops your stream says "Stop" (in Italian too) and stays
  on one line in a narrow window: the name of what you stream is cut
  instead, where before the button was squeezed into a vertical column.
- `image`, `dark-light` and `base64` stay where they are: iced 0.13 and
  reqwest still use the current versions, and updating ours would only put
  two copies in the program. They will follow iced 0.14.

## 0.11.0 — 2026-11-14

- **Reply** to a message: "Reply" in the bar that appears over a message
  under the mouse. A line above the text field shows who you are replying to,
  with an `@ ON/OFF` switch to notify them or not (on by default, as in
  Discord; off when replying to yourself), × or Esc to cancel.
- **Reactions**: a click on a reaction adds yours or removes it; "React" opens
  the emoji picker, whose emoji (Unicode or of the channel's server) becomes a
  reaction instead of text. The count changes when Discord confirms it on the
  gateway, so nothing is counted twice.
- **Upload files**: drag files onto the window; they appear above the text
  field (× removes one) and go with the next message, only when you press
  Send. At most 10 files and 10 MB per message (Discord's limit without
  Nitro), checked before reading them; only the file name is sent, never the
  folder it was in. Nothing is uploaded in the demo.
- **Edit and delete your messages**: "Edit" puts the text in the field
  (Enter saves, Esc cancels and gives back what you were writing); "Delete"
  asks for a confirmation in the same bar. Emptying the text of an edit asks
  to delete the message, as in Discord.
- Every action is checked in the shared `Store` (`can_reply`, `can_react`,
  `can_attach`, `can_edit`, `can_delete`) before it is offered and again
  before the request: for example no new reactions without "Add Reactions",
  no files without "Attach Files", no edits where you can no longer write.
- Security fix: a channel ferrocord does not know (neither a server channel
  nor one of your direct messages) now gets no permission, instead of all of
  them as a direct message. It could not be opened from the interface, so
  nothing was reachable this way, but missing data must never allow anything.
- A reply, an edit or files waiting are dropped when you open another
  channel: they never end up somewhere else.
- The actions over a message are small line icons (react, reply, edit, red
  bin for delete) with their name in a tooltip, without borders; drawn for
  ferrocord like the call controls.
- **Go to the replied message**: a click on the line above a reply scrolls to
  the message it answers and highlights it for a moment; if it is not loaded
  yet, older pages are loaded first (at most 10, 500 messages).
- The GIF and emoji buttons next to the text field are line icons too.
- Names written with decorative Unicode characters (mathematical letters,
  small capitals and similar, as many servers use for categories and
  channels) are drawn with the system's fonts as fallback instead of empty
  boxes: category titles, the server name over the chat and the emoji picker.

## 0.10.0 — 2026-11-14

- **Stream your screen** (Go Live) in a server's voice channel: the screen
  button in the call panel opens the choice of a screen or a window, the
  quality (720p 30 fps, what Discord allows without Nitro; 720p 60, 1080p 30
  or 480p 30) and the sound. The sound is the streamed window's program, or
  for a whole screen every program except ferrocord, so the voices of the
  call never end up in the stream. Video is H.264 (OpenH264, the same library
  that decodes streams), end-to-end encrypted with DAVE like the voice;
  viewers' requests for keyframes and lost packets are answered.
- While you stream, "LIVE" with a small preview of what you send and the
  stop button stays in the call panel; Windows' yellow border around the
  captured item is turned off where Windows allows it (Windows 11). Leaving
  the call, closing the streamed window or Discord ending the stream stops
  it, and stopping releases the screen and the sound.
- Two new dependencies, Windows only, approved by the owner:
  `windows-capture` (screen and window capture) and `wasapi` (the sound of a
  program). Neither adds `unsafe` code to ferrocord.
- Demo: the test picture (with a tone) can be streamed to the local test
  server, where a fake viewer decrypts it.
- Cost of a stream of a 1920×1080 screen at 720p 30, measured in the demo:
  copy 1.5 ms, scaling 5.9 ms, encoding 7 ms per picture (scaling was
  10.1 ms in the candidates, see below). Pictures Windows delivers beyond the frame rate are dropped
  before being copied from the graphics card. The build now warns when NASM
  is missing: OpenH264 then has no assembly and encoding takes about 6 times
  longer. The log says the average times every 5 seconds while streaming.
- Tested on Discord: the official client shows the stream. Two fixes found
  there: H.264 goes out with payload type 101 (103 is H.265 for Discord)
  and the playout-delay element is written as Discord's clients do, without
  which the server dropped the video (error 2012 for viewers). While
  streaming, the debug log counts the viewers' reports (numbers only).
- **Login with email and password**, in the GUI and in the terminal, with
  the code of the authenticator app when the account has two-factor
  authentication. The password goes only to Discord and is never saved or
  written to the log: ferrocord keeps only the token, in the system's
  keychain as before. Accounts that confirm logins only by SMS or security
  key are told to use the QR code.
- **New login location**: when Discord wants the login from a new place
  authorized, it sends an email; ferrocord now says so and brings back the
  login form, to sign in again once the email has been approved. The QR
  login says the same instead of "use the token".
- When Discord asks for a captcha (which ferrocord cannot show), the
  message suggests signing in once on discord.com from the same network and
  trying again.
- **Faster screen streaming** than in the candidates: turning the captured
  screen into the picture sent is 42% faster for 720p from a 1080p screen (10.1 → 5.9 ms per
  picture) and almost 5 times faster at the screen's own size (1080p:
  22.7 → 4.8 ms), with exactly the same result (checked by a test against
  the old conversion). For a 1080p stream, conversion plus encoding (about
  18 ms) now fit in the 33 ms of a picture at 30 fps.
- Loading older messages compares them with the ones already shown through
  a set instead of a search per message.
- Code follows more of Rust's community conventions: 35 of clippy's
  pedantic lints are now enforced by `Cargo.toml` (`Self` in impls, let-else,
  `clone_from`, `write!` into strings, lazy defaults, small values passed by
  copy and others); nothing changes for the user.

## 0.9.2 — 2026-11-10

- The server column (servers and folders on the left) is built when servers
  or folders change, instead of at every redraw of the window.
- The log names the voice server's host when a call or stream connects, and
  the refused host when the address is not a `*.discord.media` server (only
  the host, never the token), so a failed connection can be understood.

## 0.9.1 — 2026-11-10

- GIFs of Tenor and Giphy links no longer contact Tenor (Google) and Giphy:
  ferrocord downloads the MP4 clip Discord's own proxy serves for them and
  decodes it on the PC (same decoder as stream video). The sites no longer
  see your IP address, the download is about four times smaller (73 KB
  instead of 292 KB on the measured GIF) and the GIF appears sooner; decoding
  costs about 60 ms of CPU per GIF, in the background. Tenor and Giphy are
  removed from the servers ferrocord may contact.
- GIF picker: its previews come from Klipy (Discord's GIF provider), which
  sees the IP address, so they are now **off until you turn them on** in
  Settings → Text & images. Off, the picker shows the titles (a click still
  sends the GIF) and a line that opens that setting.

## 0.9.0 — 2026-11-10

- Member list on the right of server channels, like Discord's: groups by
  hoisted role and online/offline with their count, avatars with the online
  status, names in their role's colour; "Show more" for the next pages (up
  to 500 rows). The people button in the channel header hides or shows it
  (saved).
- Per-person volume in calls (0–200%) and local mute, from the user card:
  only you hear the difference, it is kept for the next calls (by user ID in
  `settings.json`) and applies at once, also in the middle of a call.
- User card: Mention (writes `@name` in the message being written) and Copy
  ID; the card opens from the member list too, also with the right click.
- Moderation from the user card, only where your permissions and roles
  allow it: server mute and deafen, move to another voice channel,
  disconnect, timeout (1 minute to 1 week, or remove it), kick and ban. Kick,
  ban and timeout ask for a confirmation in the card first.

## 0.8.0 — 2026-11-10

- Stream window like Discord's: the people of the voice channel on the left,
  with who is speaking (green ring), who has the microphone or the sound
  off, and a LIVE badge on whoever else is streaming (a click switches to
  their stream). A button above the video hides or shows them.
- Mouse over someone streaming (in the voice channels or next to the
  stream): a small preview of their stream, like on Discord; a click on
  them watches it (joining the channel if needed), the right click opens
  their profile. The preview is asked only then, at most once a minute per
  stream.
- Full screen for streams: button in the controls, F11 or a double click on
  the video. In full screen only the video shows; the controls appear when
  the mouse goes to the bottom. Esc leaves full screen first, then stops
  watching; closing the stream in any way goes back to the window.

## 0.7.2 — 2026-11-09

Review of the code against the project rules (AGENTS.md):

- Permissions: a server channel whose permissions cannot be computed yet
  (roles or our identity not loaded) now grants nothing and is not listed,
  instead of allowing everything. Private conversations are unchanged.
- Gateway: the resume address Discord gives is used only if it is a
  `wss://…discord.gg` address (the token is sent there); otherwise the
  default one. Compressed gateway messages have a size limit (32 MB
  compressed, 128 MB decompressed) against decompression bombs.
- REST and QR login never follow redirects, and only over HTTPS.
- Voice and streams: the voice server address Discord gives is accepted
  only on `*.discord.media` (the voice token is sent there); before, any
  valid host name was.
- Log: a malformed gateway event is logged with the kind and position of the
  error only, no longer with serde's text, which could quote message text.
- Terminal: control characters (ESC, BEL…) in names, titles and the status
  bar are removed before drawing, not only in message bodies.
- Interface thread: saving the settings and the language, listing the audio
  devices and asking the system theme happen in the background. The "like
  the system" theme no longer checks every 5 seconds: it checks when the
  window gets the focus (no periodic wake-ups at rest).

## 0.7.1 — 2026-11-09

- Voice: other people no longer stutter. The speakers were filled 60 ms
  ahead, as much as the whole cushion of the jitter buffer: a packet even
  10–20 ms late found its turn gone, was replaced by concealment and then
  dropped (about one in eight in a real call). Now the speakers are kept
  40 ms ahead and the cushion is 100 ms: in the same call nothing is
  concealed or late.

## 0.7.0 — 2026-11-09

- Server folders, the same as on Discord: they come from the account
  settings and stay in sync when they change on another device. In the
  server column a closed folder shows its servers' icons on its colour, a
  click opens it.
- Folder editor (button under the servers, or right click on a server or a
  folder): move servers in and out of folders, new folders, name, colour,
  order, ungroup. "Save" sends the folders to the Discord account (only
  them); if they were changed meanwhile on another device nothing is
  overwritten and the editor shows them as they are now.

## 0.6.0 — 2026-11-09

- Settings window (gear next to your name, or Ctrl + ,), grouped like
  Discord's: my account, appearance, accessibility, voice and video, text and
  images, language, keyboard shortcuts, about. Saved in `settings.json`;
  nothing is sent to Discord (account settings will come later).
- Themes: dark, light, black (AMOLED), like the system (follows Windows, also
  when it changes), purple, light brown, blue, red.
- Appearance: interface zoom (80–150%), compact messages (one line, no
  avatars), 24-hour or 12-hour clock.
- GIFs and animated emojis can stay still and play only under the mouse.
- Images and GIFs in the chat can be turned off (nothing is downloaded), and
  so can reactions.
- Voice: choice of microphone and speakers, input and output volume (up to
  200%), automatic or manual microphone sensitivity; changes apply during a
  call too.

## 0.5.0 — 2026-11-09

- Stream view: a control bar under the video with microphone and sound
  buttons, the stream's volume (slider from 0 to 200%, ↑ ↓ keys, a click on
  the speaker mutes it), a clear "Stop watching (Esc)" button and one to
  leave the voice channel. The volume chosen is kept for the next stream;
  turning the sound off silences the stream too.
- Voice panel: round icon buttons for microphone, sound and leave, red when
  muted, with a tooltip that says the state and what a click does.

## 0.4.1 — 2026-11-08

- Voice: no more clicks and jumps when people talk. Received audio goes
  through a jitter buffer per speaker: packets are put back in order, a lost
  packet is rebuilt from the next one (Opus FEC) or concealed instead of
  leaving a hole, playback starts with a 60 ms cushion and a backlog is cut
  back. The speakers are fed when their queue runs low (the sound card's
  clock), no longer by a 20 ms timer that on Windows often fired late.

## 0.4.0 — 2026-11-08

- Watching Go Live streams: "Watch" in the preview card joins the voice
  channel (microphone off) and shows the stream full window, with its sound.
  H.264 video decoded with OpenH264 on its own thread; lost packets are asked
  again (NACK/RTX) and a new keyframe is asked when the picture breaks
  (PLI). Esc stops watching and keeps you in the channel.

## 0.3.0 — 2026-11-08

- Go Live streams: a red LIVE badge next to whoever is streaming in a voice
  channel; a click opens the stream preview (the still image Discord
  updates every few minutes), asked only when opened, with a refresh button.

## 0.2.0 — 2026-11-08

Everything implemented after 0.1.0:

- Images, animated GIFs, emoji and GIF pickers, server emojis (#7).
- Voice chat: Opus audio, microphone and speakers, DAVE end-to-end
  encryption (#9).
- Interface in English, with Italian as an option (#11).
- Profiles (account and server), avatars, server icons (#13).
- Token saved in the system keychain instead of a plain file; an old token
  file is moved and deleted (#14).
- Avatar in the profile card, users highlighted on hover, pictures in the
  direct messages list (#15).
- Per-channel permissions: hidden channels, read-only channels, voice
  channels that cannot be joined, microphone only where speaking is
  allowed (#16).
- Lighter GIFs: frames only while on screen, redraws on a common grid (#17).
- App icon: a little gardener watering a flower, also on the installer (#18).

## 0.1.0

- First version: graphical (iced) and terminal interfaces, login with a QR
  code or a token, gateway, messages, Windows installer, automatic security
  checks (#1).
