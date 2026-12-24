# Things to implement

The list of what Rico still lacks, compared with the official Discord
client and with the project rules (AGENTS.md). It is the reference for
suggesting the next changes: whoever works on the code (people or AI
assistants) proposes from here, in this order, and keeps it up to date.

How it is kept:

- the order is the order of work: security and rules first, then checks on
  real Discord, then features by how much they are felt in daily use;
- when a pull request completes an item, the item is removed here (it is
  described in CHANGELOG.md) and the README table is updated;
- new gaps found while working are added in the right section, with why
  they matter;
- the owner decides the order: an item moves only when asked.

Sizes are rough: **S** a few hours, **M** a day or two, **L** more.

## Goals for 1.0

Proposed on 2026-11-25; the owner decides when Rico is 1.0 (no date). 1.0
is published as any release, after the owner's confirmation, when all of
these hold:

- **Signed installer** (4.1), so Windows stops warning whoever installs it.
- **Stable voice**: at least one or two weeks of use with 0.20.0 or later
  with no reports of gaps or lag in the voice (DPDFNet, RTP timestamps, the
  1 ms timer).
- **Embeds and spoilers**: done in 0.20.0 (animated avatars, the rest of 3.4, can wait).
- **Threads, pinned messages and search**: done in 0.22.0 (forums, 3.8, can
  wait); to try on Discord, see section 2.

The rest (3.6, 3.9–3.12, 4.2, 4.4) can come in 1.x.

## 1. Rules and security

Nothing open at the moment.

## 2. Checks on real Discord

- **Voice timer on Windows**: fixed in 0.20.0 (1 ms system timer during
  calls); to check in real calls that the late ticks in the log go down.
- **DPDFNet when the computer is busy**: since 0.20.0 only the 16 kHz model,
  and RNNoise takes over when the clean-up stays too slow (with a notice);
  to check on the owner's PC under load that it switches, and that the
  voice has no gaps afterwards.

- **Threads** (0.22.0), tried only in the demo: that the joined ones appear
  under their channel after the start and the others in the panel once a
  channel of the server was opened (op 37 with `"threads": true`), joining,
  leaving, writing, the archived ones, unread marks and mentions.
- **Search** (0.22.0): in a server, in one channel and in direct messages
  (their address is not in Discord's documentation), tried only in the demo.
- **Pinned messages** (0.22.0): the list, and going to an old pin, tried
  only in the demo.

Otherwise nothing open: per-person volume, moderation, the stream
window, replies, reactions, files, editing and deleting, going to the
replied message and the email login were tried by the owner on Discord
(2026-11-15).

## 3. Features, compared with the official client

| # | What | Size |
|---|---|---|
| 3.4 | Animated avatars; links in the message text clickable like the previews' (opening in the browser after asking is done for previews in 0.20.0); bots' markdown in cards (`**bold**`, `[text](url)` are shown as written, like in messages); cards and spoilers in the terminal interface (spoilers are hidden there as `▒`, cards not shown). Link previews, bot cards and spoilers are done (0.20.0). | S–M |
| 3.6 | Joining a server with an invite; blocking people and nicknames for friends (the friends list and requests are done in 0.18.0). | S |
| 3.8 | Forums. Threads, what is missing: creating, renaming, archiving and closing one, the archived private ones, the notification settings of a single thread, the panel in the terminal interface. Search by person, mention and date. Pinning and unpinning a message (needs `PIN_MESSAGES`); scrolling down from an old message towards the newer ones (today: a button back to the latest). Threads, the list of pinned messages and the search are done (0.22.0). | L |
| 3.9 | Stickers and bot commands (`/command`). | M |
| 3.10 | The webcam on Linux (seeing the others' works everywhere; sending yours is done on Windows in 0.21.0). | M |
| 3.11 | Server management: roles, channels, invites, server settings (today only moderation of members). | L |
| 3.12 | Terminal interface (TUI) at the level of the GUI: member list, settings, folders, streams. | L |
| 3.13 | Files over Discord's 10 MB limit (today refused before sending, `rest::MAX_UPLOAD_BYTES`): upload them to a file-sharing service and send the link instead, only after the user confirms for that file (owner's idea, 2026-11-27). Candidates: MEGA (encrypted on the PC before upload, the key in the link's `#` part: the service cannot read the file), Google Drive (needs the user's Google account through OAuth, its token in the system keychain like Discord's), SwissTransfer (Swiss, up to 50 GB without an account, but no public API documented: to check before relying on it). To decide first: which service(s) (a new server contacted, said in the settings and in `docs/privacy-and-security.md`), whether files are encrypted before upload, how long links last, and a size and concurrency limit; uploads off the interface thread with progress and cancel, never retried by themselves in a way that could send the link twice. Downloads of such links by Rico are not part of it (they stay links opened in the browser). **Analysis: [large-files.md](large-files.md)** — first bring Rico's own limit (10 MiB per message) to Discord's current ones (20 MB per file without Nitro since August 2026, more with Nitro); then, if still wanted, Send (end-to-end encrypted, no account); SwissTransfer has no public API. | S, then M |

## 4. Releases and tools

| # | What | Who |
|---|---|---|
| 4.1 | Signed installer, so SmartScreen stops warning (options: Certum Open Source with a public repository, Certum OV, Azure Artifact Signing only for US/Canada). | owner's choice |
| 4.2 | Builds and tests for macOS; Linux packages (`.deb`, `.rpm`: `scripts/package-linux.sh`, from 0.20.0) built on an old distribution (glibc: today Ubuntu 24.04), and tried on a Linux desktop, voice included (ALSA through cpal from 0.20.0, not tested). | M |
| 4.3 | Delete the old `nightly` release and the old pre-releases on GitHub. | the owner (refused to the assistant) |
| 4.4 | Replace `chrono` (unmaintained, RUSTSEC-2026-0543; no known vulnerability) with `jiff` (or `time`, already in `Cargo.lock`): about 40 uses in 13 files (message times, profile dates, timeout and status expiry, `rico-sign`, update freshness). With tests on times before and after; when a vulnerability appears or at the next dependency round. The other unmaintained crates `cargo audit` reports (`zbus_names`, `zvariant`, `zvariant_derive`, `rustybuzz`, `ttf-parser`, `paste`, `instant`, `pin-utils`, `proc-macro-error2`, `libcrux-aesgcm`) and the unsound `lru` 0.16 come through iced 0.14 and OpenMLS 0.8 (davey): they go away with their updates. Checked 2026-11-23. | M |
| 4.5 | The updates left out of Dependabot's #124 (checked 2026-12-22). **Wait for davey**: `openmls` 0.9 and `openmls_basic_credential` 0.6 (davey 0.2.1 still uses openmls 0.8, and the demo's voice server must use the same); until then `curve25519-dalek` 4.1.3 and its exception stay. **Together, in a crypto pull request**: `sha2` 0.11 with `rsa` 0.10, `rand` 0.10, `aes-gcm` and `chacha20poly1305` 0.11 (code to adapt in the voice packets, the QR login and the update check). **To decide**: `rustls` after 0.23.47 deprecates the `ring` provider Rico uses. **To try on Windows**: `windows` 0.101 (a fix in the webcam), `windows-sys`, `windows-registry`, `wasapi`, `global-hotkey`. Not tried on their own: `ed25519-dalek` 3 (signature of the updates), `unicode-width`. | M |
