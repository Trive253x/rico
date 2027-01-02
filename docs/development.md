# Development

## Requirements

- stable Rust ≥ 1.91 ([rustup.rs](https://rustup.rs)), the minimum of `tract-onnx` 0.23;
- on Windows the Visual Studio Build Tools (C++), for the linker, with the
  CMake component to build libopus (if `cmake` is not on the PATH, the `CMAKE`
  variable must point to `cmake.exe`);
- NASM on the PATH (`scoop install nasm`): OpenH264 (stream video) is built
  with its SIMD assembly only if `nasm` is found, and silently without it
  otherwise. Without it encoding our stream takes about 6 times longer (46
  instead of 7 ms per 720p frame), decoding streams is slower too; the build
  prints a warning;
- for the installer: Inno Setup 6;
- for the local CI: `cargo-audit` and `cargo-deny`, optionally Gitleaks,
  Semgrep and the GitHub CLI (`gh`, needed to publish releases).

The reference development PC is Windows ("Portatile Casa"): that is where the
code is built and where the GUI and the demo are tried. Environments without
access to crates.io cannot build.

## Commands

```sh
cargo fmt                                    # formatting (rustfmt.toml: 110 character lines)
cargo clippy --all-targets -- -D warnings    # no warnings allowed (extra lints in Cargo.toml, [lints.clippy])
cargo test                                   # all tests
cargo test -- --include-ignored              # manual tests too (they skip if the input is missing)
cargo build --release                        # optimised binaries
cargo run --release -- --demo                # demo GUI
cargo run --release -- --demo --lang it      # demo GUI in Italian
```

The local CI uses `--locked`: after adding a dependency, `Cargo.lock` must
be committed.

On Windows, close Rico before `cargo build --release`: if the executable
is in use the build fails with "Access denied".

## Trying without an account

**Every test is done in demo mode** (`--demo`), not with a real Discord
account. The demo covers: channels and messages, sending, images and the
full-screen view, animated GIFs (links too), GIF and emoji picker, server
emojis, voice chat (local fake voice server: two real DAVE participants
talking in turn with a synthetic voice, end-to-end encrypted; the microphone
stays off until the microphone button is pressed) and both languages.

Tests with a real account are done only when the account owner explicitly
asks, and never sending messages without their permission.

## Tests

The tests always run in English (the default language): none of them changes
the global language, because tests run in parallel.

| Where | What they test |
|---|---|
| `discord/*` | payload parsing, zlib, token, queries |
| `discord/voice/*` | encryption (both modes, RTP extensions and padding, tampered packets), RTP, IP discovery; DAVE (version 0 refused, malformed messages); full call with the fake server and end-to-end encryption: privacy code, Opus audio in and out, microphone off = nothing sent, commit when others join after us, frames without DAVE dropped, call without DAVE refused, second encryption mode, 4017 final, reconnection; voice server addresses |
| `store/calls.rs`, `gui/tests.rs` | private calls: ringing, answering, declining, calls of unknown conversations, a late "left" from the other place, ringing only after Discord's yes. In the demo the message `/call` in a conversation makes them call you |
| `audio/*` | ringtone, Opus round trip, wrong input, bounded queues, resampling, channel conversion, mixer, voice activity detection |
| `media.rs` | allowed servers, GIF addresses, embeds, decoding of animated GIFs and WebPs, safe file names |
| `markdown.rs` | formatting, spoilers and links of a message, as Discord reads them; texts made to be slow or to break it |
| `text.rs` | Discord tags, custom emojis, `:name:` conversion when sending |
| `store.rs` | history, reactions, unread, voice states |
| `i18n.rs` | language codes and names, month names |
| `gui/*` | interface flows in the demo: navigation, sending, previews, large view, picker, server emojis, voice, channel switching |

Manual test on real files: `RICO_ANIM="a.gif;b.webp" cargo test --lib
animation_from_file -- --ignored --nocapture` decodes the given animations.

## Log

`RICO_LOG=warn,rico=debug` shows downloads, previews, connections
and voice. The file is in `%LOCALAPPDATA%\rico\rico\data\rico.log`
on Windows. Tokens, message text or sent links never go in the log.

## Branches and merging

- `main` is always stable: releases (`v<version>`) are published from it with
  the local CI (below).
- Each feature has its own branch (`feat/…`); it is merged into `main` with a
  pull request and a merge commit (`Merge: … (#n)`).
- No `push --force` or history rewriting on branches already published:
  mistakes are fixed with a new commit.
- Commit messages in English: a short title, then a list of what changes and
  why.

| Branch | State |
|---|---|
| `main` | GUI, images, GIFs, emojis, voice chat with DAVE (PRs #1, #7 and #9) |
| `feat/english-i18n` | everything in English, interface in English or Italian |

## CI (local)

Since 2026-11-08 the "CI" and "Installer Windows" GitHub Actions workflows
are disabled (owner's choice): their work runs on the Windows development PC.

```powershell
powershell -ExecutionPolicy Bypass -File scripts\ci-local.ps1                                # before merging into main
powershell -ExecutionPolicy Bypass -File scripts\test-installer.ps1                           # after changing installer\rico.iss (needs a release build)
powershell -ExecutionPolicy Bypass -File scripts\ci-local.ps1 -Publish                       # fix release (0.x.PATCH)
powershell -ExecutionPolicy Bypass -File scripts\ci-local.ps1 -Publish -Candidate -Confirmed # feature release candidate (v0.X.0-rc.N)
powershell -ExecutionPolicy Bypass -File scripts\ci-local.ps1 -Publish -Confirmed            # feature release (v0.X.0)
```

Feature releases (`0.X.0`, and every major from 1.0) go out as one
candidate first (`rc.1`), then the final release after a few days of use;
another candidate only for an important fix (voice, encryption, crashes).
Each candidate and the final release are published only after the owner
confirmed them (`-Confirmed`, see AGENTS.md rule 10).

The version goes up once per release cycle, in the first pull request after
a release (AGENTS.md rule 7). Publishing does not need the CHANGELOG dated
first: its section may still read "unreleased", the release notes carry the
publish date, and the next cycle's first pull request writes the date into
the CHANGELOG.

An urgent fix while `main` already holds the next, unreleased version goes
out from `release/<x.y>`, cut from the last `v<x.y.z>` tag: only the fix,
version `x.y.(z+1)`, its dated CHANGELOG section. The scripts publish fix
releases from that branch (no candidates) as long as no higher minor version
is out, since in-app updates follow GitHub's latest release. The same fix
goes into `main` through a pull request; the branch is deleted afterwards
(AGENTS.md rule 10).

| Step | What |
|---|---|
| Quality | `cargo fmt --check`, `clippy --all-targets --locked -D warnings`, `cargo test --locked`, release build |
| Security | the "Sicurezza" workflow's tools: `cargo audit`, `cargo deny` (bans, licenses, sources), Semgrep (`p/rust`, `p/secrets`, `p/github-actions`), Gitleaks (whole history); judged by `.github/scripts/security_report.py`, so the same findings fail locally and on GitHub. Report in `target\ci-local\security-report.md` |
| Installer | Inno Setup (`installer/rico.iss`) with the version from `Cargo.toml`: `installer\Output\rico-setup-<version>.exe` |
| Release (`-Publish`) | only from a clean `main` (or `release/<x.y>`, fixes only) equal to its origin branch: tag `v<version>` (or `v<version>-rc.N`, pre-release), GitHub release with the installer, its SHA-256 and the CHANGELOG section |

Logs of every step are in `target\ci-local\`; the summary says what passed,
what failed and what was not run (a step not run is not a step passed). Not
covered by it: builds and tests on Linux and macOS, demo screenshots.

### Signing releases (in-app updates)

`rico-sign` (in this repository) makes and uses the release signing key,
only on the owner's PC (see `docs/update-design.md`):

```
rico-sign keygen                 # everyday key, into the system keychain (never overwritten)
rico-sign keygen --spare FILE    # spare key, into FILE: keep it offline
rico-sign backup FILE            # copy of the everyday key, into FILE: keep it offline
rico-sign restore FILE           # the everyday key back into the keychain (new PC)
rico-sign public                 # the line for update::PUBLIC_KEYS
rico-sign manifest target\release\rico-setup-<v>.exe --version <v> --notes <release URL> --out rico-update.json
rico-sign sign rico-update.json  # writes rico-update.json.sig
rico-sign verify rico-update.json
```

The release scripts (`ci-local.ps1 -Publish`, `release-linux.sh --publish`)
do it by themselves: when `rico-sign status` says the build has public keys,
each release gets `rico-setup-<v>.exe`, `rico-update.json` and
`rico-update.json.sig` (channel `candidate` for candidates); a signing
failure stops the release. Without keys (exit 3) the release goes out
unsigned and the report says "manifest NOT RUN". Candidates are built with
`RICO_PRERELEASE=rc.N` and the installer gets the full version
(`rico-setup-0.18.0-rc.1.exe`), so a candidate knows it is older than its
final release.

The everyday key exists only in the keychain: after `keygen`, make a
`backup` on a USB stick. Without one it is lost with the PC, as happened on
2026-12-25. Then `keygen` makes a new one, its line goes in
`update::PUBLIC_KEYS`, and releases are signed with the spare key
(`ci-local.ps1 -Publish … -SpareKey FILE`), the only one the installed Ricos
know. The script refuses to publish without it until a final release has the
new key. A Rico older than that release never accepts the new key: keep
`-SpareKey` for the following releases too, as long as someone may still
have one.

### On Linux (cloud sessions, Linux PCs)

```
scripts/ci-linux.sh                    # checks, ends with "LOCAL CI (Linux): OK"
scripts/ci-linux.sh --skip-security    # quality only
scripts/release-linux.sh               # checks + Windows installer
scripts/release-linux.sh --publish     # release from main (same rules as -Publish)
scripts/release-linux.sh --publish --candidate --confirmed   # candidate v0.x.y-rc.N
scripts/release-linux.sh --publish --confirmed               # feature release v0.X.0
```

`ci-linux.sh` runs steps 1 and 2 of `ci-local.ps1` with the same commands and
the same report script, plus clippy of the Windows code (`cfg(windows)`:
audio, screen capture, keychain) cross-compiled for `x86_64-pc-windows-gnu`
with MinGW-w64. Either it or `ci-local.ps1` must pass before a merge
(AGENTS.md, rule 9).

`release-linux.sh` runs `ci-linux.sh`, builds `rico.exe` and `rico-tui.exe`
with MinGW (the C++ runtime linked statically, so no DLL has to ship), the
installer from `installer/rico.iss` unchanged with Inno Setup 6 under Wine
(installed on first use in `target/ci-local/wine`, from a download checked
against a pinned SHA-256), and with `--publish` the tag and the GitHub
release. Publishing needs the GitHub CLI signed in (`gh auth login`): cloud
sessions cannot publish, they stop with the installer ready in
`installer/Output/`.

Neither runs the tests on Windows, and the compiler is MinGW, not Visual
Studio: something that only shows on Windows (audio devices, screen capture,
streams) is found when the candidate is tried. Tools: Rust with the
`x86_64-pc-windows-gnu` target, MinGW-w64 with posix threads
(`g++-mingw-w64-x86-64`, `update-alternatives` to the `-posix` variant),
Wine with 32-bit support (`wine64`, `wine32:i386`), `xvfb-run` for the first
Inno Setup install, `cargo-audit`, `cargo-deny`, Python 3, Semgrep and
Gitleaks. A missing one is "NOT RUN" and the result is then FAILED. A full
run takes about 25 GB in `target/`.

#### Linux packages

```
scripts/package-linux.sh               # .deb and .rpm in target/packages, with SHA256SUMS-linux.txt
scripts/package-linux.sh --skip-build  # package target/release as it is
scripts/package-linux.sh --upload TAG  # build at TAG and attach to that release
```

`package-linux.sh` builds `rico` and `rico-tui` for Linux (x86_64) and makes
a `.deb` (Debian, Ubuntu, Mint…) with `cargo-deb` and an `.rpm` (Fedora,
openSUSE, RHEL…) with `cargo-generate-rpm`, both installed on first use at a
pinned version (build tools: nothing changes in the program's
dependencies). What goes in the packages is in `Cargo.toml`
(`[package.metadata.deb]`, `[package.metadata.generate-rpm]`): the two
programs in `/usr/bin`, the menu entry `packaging/linux/rico.desktop`, the
icon, README and licence. The linked libraries become dependencies by
themselves; those loaded at run time (xkbcommon, EGL, Wayland and X11; the
desktop portal as recommended) are listed by hand (by library name in the
`.rpm`, so one package fits Fedora and openSUSE). With `RICO_PRERELEASE=rc.N` the
package version is `0.x.y~rc.N` (deb) or `0.x.y-0.rc.N` (rpm), older than
the final release. The script checks what is inside and prints the glibc
the programs need: they run on the distribution they were built on and
newer ones, so packages for users are built on an old one (Ubuntu 22.04
or Debian 12).

Releases carry them: `scripts/release-linux.sh` builds them (step 4) and
attaches them with the installer. A release published from the PC with
`scripts\ci-local.ps1 -Publish` has no Linux packages yet (the PC has no
Linux): its table ends with a `linux NOT RUN` line, and on Linux, at the
tag's commit, `scripts/package-linux.sh --upload v0.x.y[-rc.N]` builds them
(with the candidate's suffix taken from the tag) and attaches them,
`.deb`, `.rpm` and `SHA256SUMS-linux.txt`, never replacing a file already
there. In a cloud session GitHub only takes JSON, so the upload fails: build
there (`RICO_PRERELEASE=rc.N scripts/package-linux.sh` at the tag's commit),
copy `target/packages` to the PC, check the SHA-256 and upload from it with
`gh release upload <tag> <files>` (how 0.20.0-rc.6 got them). The `.deb`'s
file name has no `~` (GitHub would turn it into `.`): `rico_0.20.0-rc.6_amd64.deb`,
version `0.20.0~rc.6` inside. Building on Linux needs the ALSA headers (`libasound2-dev` or
`alsa-lib-devel`) and `pkg-config` for the audio devices.

The workflow files stay in `.github/workflows/` and can be re-enabled from the
repository's Actions page. The "Sicurezza" workflow (weekly and on every
push) is still enabled on GitHub; Dependabot still proposes updates. The old
`nightly` release stopped at 0.1.0.33.

Tools on the PC: Rust, Visual Studio Build Tools with CMake, NASM, Inno Setup 6,
`cargo-audit`, `cargo-deny`, GitHub CLI and Gitleaks (winget), Python 3.12
with Semgrep (`pip install --user semgrep`). Publishing needs `gh auth login`
once.

## Code conventions

- Comments, test names, logs and documentation in English. Every text the
  user reads goes through `i18n::t` / `tf!` with both the English and the
  Italian version.
- Data models with `#[serde(default)]` on optional fields: a missing field
  must not make a whole event fail.
- The network code does not depend on the interface: events on a channel,
  commands through a handle.
- Every download goes through `media::fetch`, which allows only the servers on
  the list and limits the size.
- Widgets that appear and disappear sit in layers of the root `stack`, so
  that the others do not lose their state (see
  [architecture.md](architecture.md)).
