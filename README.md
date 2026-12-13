<picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/icons/app/qconvoy.svg">
  <img src="assets/icons/app/qconvoy-light.svg" alt="QConvoy logo" width="96" height="96">
</picture>

# QConvoy

[![CI](https://github.com/ajdailey/qconvoy/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/ajdailey/qconvoy/actions/workflows/ci.yml)
[![Coverage](https://raw.githubusercontent.com/ajdailey/qconvoy/badges/coverage.svg)](https://github.com/ajdailey/qconvoy/actions/workflows/ci.yml?query=branch%3Amain)
[![CodeQL](https://github.com/ajdailey/qconvoy/actions/workflows/codeql.yml/badge.svg?branch=main)](https://github.com/ajdailey/qconvoy/security/code-scanning)
[![Release](https://img.shields.io/github/v/release/ajdailey/qconvoy)](https://github.com/ajdailey/qconvoy/releases/latest)
[![License](https://img.shields.io/github/license/ajdailey/qconvoy)](LICENSE)
[![Continuous build](https://img.shields.io/github/release-date-pre/ajdailey/qconvoy?label=continuous)](https://github.com/ajdailey/qconvoy/releases/tag/continuous)

QConvoy moves files between two hosts on Linux, Windows and macOS, through a
command-line program, `qconvoy`, and two desktop programs, QConvoy Send
(`qconvoy-send`) and QConvoy Receive (`qconvoy-receive`). The sender gives
each file a message id that survives a reconnect, and the receiver lands each
id exactly once, under the conditions in
[Delivery guarantees](docs/user-guide.md#delivery-guarantees). The receiver
acknowledges a file only after it is durably landed. Both ends prove to each
other that they hold the same pre-shared key, and nothing on the wire can be
replayed; the key proves membership, not which host a peer is
([Security model](#security-model)). Multi-gigabyte files stream in
integrity-checked chunks, and an interrupted transfer resumes from the last
confirmed chunk. It needs no account and has no telemetry.

QConvoy is written in Rust; QConvoy Send and QConvoy Receive are native GTK 4,
Win32 and AppKit programs ([Targets](#targets)). The only network connections
are the transfer connection the operator configures and the desktop programs'
update check, on Help > Check for Updates and at each start once "Check for
updates at startup" is turned on. A check is one HTTPS GET of the GitHub
releases API ([endpoints](crates/qconvoy-app/README.md#update-check)) and
downloads nothing. The CLI makes no update call and holds no HTTP client
(`scripts/check-mvc.sh`).

QConvoy is a file mover, not a pipeline: the receiver writes files into a
directory and does not validate, inspect or execute their content.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/qconvoy-dark.png">
  <img src="docs/images/qconvoy-light.png" alt="QConvoy Send part way through a run, three files landed and two sending, beside QConvoy Receive receiving the two with the three landed files in its Received log" width="880">
</picture>

## Features

| Area | Summary | Details |
|---|---|---|
| Exactly once | The sender assigns each file a message id that survives a reconnect; the receiver lands a repeated id once, and the sender checks the receiver's hash of a landed file against its own | [Delivery guarantees](docs/user-guide.md#delivery-guarantees), [Duplicate rule](PROTOCOL.md#duplicate-rule) |
| Durable acknowledgement | The receiver acknowledges a file only after it is synced to disk under its final name | [Landing](PROTOCOL.md#landing-and-acknowledgement) |
| Resume | An interrupted transfer restarts from the last confirmed chunk | [Resume](PROTOCOL.md#resume) |
| Mutual authentication | Both ends prove they hold the same pre-shared key through a Noise `XXpsk3` handshake; nothing on the wire can be replayed; operators compare keys by fingerprint | [Handshake](PROTOCOL.md#handshake) |
| Admission | A connection proves the key in its first 40 bytes before the receiver gives it a handshake slot or a thread, so connections without the key do not hold senders out; the two clocks must agree within 10 minutes | [Admission block](PROTOCOL.md#admission-block) |
| Streaming | Files of any size stream in authenticated chunks without being held in memory | [Framing](PROTOCOL.md#framing) |
| Command line | `send` (files, walked folders, a watched directory), `receive`, `keygen`, `fingerprint`; a TOML configuration file under the command-line options; `service install` runs the receiver as a systemd unit or a Windows service | [Command line](#command-line) |
| QConvoy Send | A file table filled by Add Files, Add Folder or a drop; table order is send order, changed by row drag or the Move commands; a Text tab queued as one file; 1 to 4 parallel sessions; Test Connection, Cancel, row states and a Details panel; Export CLI Configuration | [Sending files](docs/user-guide.md#sending-files) |
| QConvoy Receive | Receive and Stop, Receive at Startup, a Received log of the newest 10,000 landings with Show in Folder and Copy Path, Generate Key and Export Key | [Receiving files](docs/user-guide.md#receiving-files) |
| Profiles | Named connections in both programs: a switcher, Save As, Rename, Delete, Manage Profiles, Export and Import of one profile; a profile stores the key file path, never the key | [Profiles](docs/user-guide.md#profiles) |
| Both programs | Light, Dark and System themes switched at run time, zoom, command palette, Keyboard Shortcuts, Show Log and Debug Log File, Check for Updates, Report an Issue, About; every control reachable by keyboard | [User guide](docs/user-guide.md) |
| Portable settings | Settings beside the binary when `portable.txt` or `qconvoy.toml` is there, or in `--settings <dir>` | [Settings directory](docs/user-guide.md#settings-directory) |

## Installing

The setups and Linux packages hold the same programs as the target's portable
archive; on macOS the disk image holds QConvoy Send and QConvoy Receive and the
portable zip the command line ([Targets](#targets)).

Each release offers a Windows setup, portable zip and tar.gz archives, `.deb`
and `.rpm` packages and a macOS disk image. Each download, the Windows setup
choices, silent setup and its exit codes, Homebrew trust and switching package
repositories are in [docs/installing.md](docs/installing.md).

On Debian and Ubuntu, or Fedora and RHEL, install from the signed package
repository, amd64 or arm64, and upgrade with the system's updates. apt needs
version 2.0 or later (Ubuntu 20.04, Debian 11).

Releases, Debian and Ubuntu:

```sh
sudo mkdir -p /etc/apt/keyrings
sudo curl -fsSLo /etc/apt/keyrings/ajdailey-packages.asc https://ajdailey.github.io/packages/ajdailey-packages.asc
sudo curl -fsSLo /etc/apt/sources.list.d/ajdailey.sources https://ajdailey.github.io/packages/ajdailey.sources
sudo apt update && sudo apt install qconvoy
```

Releases, Fedora and RHEL:

```sh
sudo curl -fsSLo /etc/yum.repos.d/ajdailey.repo https://ajdailey.github.io/packages/ajdailey.repo && sudo dnf install qconvoy
```

Release candidates and releases, Debian and Ubuntu:

```sh
sudo mkdir -p /etc/apt/keyrings
sudo curl -fsSLo /etc/apt/keyrings/ajdailey-packages.asc https://ajdailey.github.io/packages/ajdailey-packages.asc
sudo curl -fsSLo /etc/apt/sources.list.d/ajdailey.sources https://ajdailey.github.io/packages/ajdailey-testing.sources
sudo apt update && sudo apt install qconvoy
```

Release candidates and releases, Fedora and RHEL:

```sh
sudo curl -fsSLo /etc/yum.repos.d/ajdailey.repo https://ajdailey.github.io/packages/ajdailey-testing.repo && sudo dnf install qconvoy
```

Releases, macOS:

```sh
brew tap ajdailey/tap && brew trust ajdailey/tap
brew install --cask ajdailey/tap/qconvoy
```

Release candidates and releases, macOS:

```sh
brew tap ajdailey/tap && brew trust ajdailey/tap
brew install --cask ajdailey/tap/qconvoy@beta
```

Each cask also puts the `qconvoy` command line on the path. The two casks
conflict; `brew uninstall --zap --cask qconvoy` (or `qconvoy@beta`) removes
QConvoy Send, QConvoy Receive, the command and their settings. On
Windows, install with the setup from the
[Releases](https://github.com/ajdailey/qconvoy/releases) page.

### First launch

Releases, release candidates and the `continuous` build (every push to
`main`) are signed: the Windows executables and setups with Authenticode, the
macOS apps, disk images and `qconvoy` with Developer ID and notarized by
Apple, and the Linux packages through the signed package repository. A
downloaded copy can show these prompts at first launch:

| Platform | First launch |
|---|---|
| Windows | A new release can show SmartScreen's "Windows protected your PC"; choose More info, then Run anyway. |
| macOS | macOS asks once whether to open an app downloaded from the Internet; choose Open. |

A local, container or probe-branch build signs no Windows file and only
ad-hoc signs the macOS files. On Windows, choose More info, then Run anyway at
SmartScreen; on macOS, choose Open Anyway in System Settings > Privacy &
Security, or run `xattr -dr com.apple.quarantine "QConvoy Send.app"` before
the first launch. Signing detail is in [docs/ci.md](docs/ci.md#signing); each
release lists the SHA-256 of every package file in `SHA256SUMS`.

## Building

Install Rust through `rustup`; `rust-toolchain.toml` selects the toolchain. On
Linux the GTK crate needs the GTK 4 headers and `pkg-config`
(`scripts/install-gtk-deps.sh` installs them on Debian or Ubuntu). Build
everything for the host with:

```sh
cargo build --release
```

[docs/building.md](docs/building.md) covers the gate, the GUI tests,
coverage, the soak and throughput scripts, the release builds and packages of every target and the container
build; [docs/ci.md](docs/ci.md) covers CI, signing, releases and dependency
checks.

## Targets

| Target | Rust targets (CLI, desktop programs) | Portable archive | Installer, package or disk image |
|---|---|---|---|
| linux-x86_64 | `x86_64-unknown-linux-musl`, `x86_64-unknown-linux-gnu` | `qconvoy-<version>-linux-x86_64-portable.tar.gz` | `qconvoy-<version>-linux-x86_64.deb`, `.rpm` |
| linux-aarch64 | `aarch64-unknown-linux-musl`, `aarch64-unknown-linux-gnu` | `qconvoy-<version>-linux-aarch64-portable.tar.gz` | `qconvoy-<version>-linux-aarch64.deb`, `.rpm` |
| windows-x86_64 | `x86_64-pc-windows-msvc` | `qconvoy-<version>-windows-x86_64-portable.zip` | `qconvoy-<version>-windows-x86_64-setup.exe` |
| windows-aarch64 | `aarch64-pc-windows-msvc` | `qconvoy-<version>-windows-aarch64-portable.zip` | `qconvoy-<version>-windows-aarch64-setup.exe` |
| macos-x86_64 | `x86_64-apple-darwin` | none | `qconvoy-<version>-macos-x86_64.dmg` (the CLI inside QConvoy Send.app) |
| macos-aarch64 | `aarch64-apple-darwin` | none | `qconvoy-<version>-macos-aarch64.dmg` (the CLI inside QConvoy Send.app) |

- QConvoy Send and QConvoy Receive run on Linux with GTK 4
  (`crates/qconvoy-gtk`), on Windows with Win32 (`crates/qconvoy-win`),
  Windows 10 version 1709 or later, and on macOS with AppKit
  (`crates/qconvoy-mac`), macOS 11 or later. `qconvoy.exe` runs on Windows 10
  or later. The disk image holds `QConvoy Send.app` and `QConvoy Receive.app`.
- The Linux CLI is a static musl binary, and the Windows programs link the C
  runtime statically.
- The portable archives hold `portable.txt` and run in
  [portable mode](#settings-directory); the setups, packages and disk images
  hold no marker.
- Releases, release candidates and `continuous` sign the Windows executables
  and setups with Authenticode and the macOS files with Developer ID; local
  and container builds sign no Windows file and only ad-hoc sign the macOS
  files. See [First launch](#first-launch).

### GTK 4 floor

The Linux desktop programs link glibc 2.35 and need GTK 4.12 or later; below
4.12 they exit with status 1, and the host runs the command line only. The
user guide's [Installing](docs/user-guide.md#installing) lists the
distributions that have it.

## Command line

```sh
qconvoy keygen receive.key                 # new key file, owner-only; copy it to the sender
qconvoy receive --landing /srv/in --key-file receive.key
qconvoy send --peer host.example --key-file send.key report.pdf photos/
qconvoy send --peer host.example --key-file send.key --watch outgoing/
qconvoy fingerprint --key-file send.key    # compare with the receiver's
```

- `send` walks folders without following symbolic links and offers each file
  under its own name.
- `receive` lands a repeated name as `name (1).ext` and prints `received
  <name> (<size> bytes) from <address>:<port>` for each file; a landing
  finished at start, after a crash, has no `from`. It runs until SIGINT,
  SIGTERM, SIGHUP or a console close, then finishes the landing in progress
  and exits 0.
- `send --watch` sends each file that appears in the directory once it is
  unchanged for 2 s, and removes it after it lands; a producer writes each
  file elsewhere and renames it in
  ([Watched folder](docs/user-guide.md#watched-folder)).
- The default port is 7655, for `--peer` and `--listen` alike; it is
  unassigned in the IANA registry and below the default ephemeral ranges of
  Linux and Windows.

The key is read from `--key-file` or the configuration file, then from the
`QCONVOY_KEY` environment variable, then from a prompt with echo off. It is
never read from the command line. A key file other users can read is warned
about. Logs show the key's fingerprint, never the key.

`sudo qconvoy service install --generate-key --start`, or `qconvoy service
install` from an administrator prompt on Windows, runs the receiver as a
system service from startup
([Receive service](docs/command-line.md#receive-service)).

`qconvoy --help` prints every option and where the user guide is installed.
The user guide's [Command line](docs/user-guide.md#command-line) has the full
table; [Command line](docs/command-line.md) has the exit statuses.

## Settings directory

QConvoy keeps its configuration, profiles, outbox and logs per user (Linux
`$XDG_CONFIG_HOME/qconvoy`, by default `~/.config/qconvoy`; Windows
`%APPDATA%\QConvoy`; macOS `~/Library/Application Support/QConvoy`), beside
the binary when `portable.txt` or `qconvoy.toml` is there, or in
`--settings <dir>`. The user guide's
[Settings directory](docs/user-guide.md#settings-directory) has the rules and
the files.

## Security model

The pre-shared key proves that a peer holds the key, not which host it is.
Every holder can send to and receive from every other holder, so give each
receiver and its senders their own key ([Protection](PROTOCOL.md#protection)).
An on-path observer can replay a sender's first 40 bytes to another receiver
with the same key within 10 minutes; each replay holds one handshake slot there
for 10 s and authenticates nothing.

QConvoy trusts the local accounts that can write its directories:

| Directory | A local user who can write it can |
|---|---|
| Staging folder (`<landing>.staging`) and its `records/` | change staged data before it lands, or forge records so an id is answered "landed earlier" or never lands. Created owner-only (0700) on Unix; on Windows it takes the parent's ACL |
| Landing folder | add files that look received, or take landed files |
| Watched folder (`send --watch`) | have any file sent, and have it removed after it lands |
| Settings directory: key file, `qconvoy.toml`, `outbox/` | read the key (a key file others can read is warned about), point a send elsewhere, or make the sender skip or resend files |

## Layout

| Path | Contents |
|---|---|
| `crates/qconvoy-proto` | Wire format and session state machine, no I/O |
| `crates/qconvoy-core` | TCP transport: receiver, sender, staging, landing, records, configuration, key files |
| `crates/qconvoy-sys` | Operating-system calls and every `unsafe` block outside the GUI crates |
| `crates/qconvoy-app` | Toolkit-free models, controllers and view traits of the two GUI programs |
| `crates/qconvoy-cli` | The `qconvoy` binary |
| `crates/qconvoy-gui` | The `qconvoy-send` and `qconvoy-receive` binaries, which start the platform's frontend |
| `crates/qconvoy-gtk` | The GTK 4 frontend, Linux only |
| `crates/qconvoy-win` | The Win32 frontend, Windows only |
| `crates/qconvoy-mac` | The AppKit frontend, macOS only |
| `vectors/` | Golden vectors for `PROTOCOL.md`, byte-exact |
| `fuzz/` | cargo-fuzz harnesses and kept crash inputs (`regressions/`) |
| `.semgrep/` | Semgrep project rules, each with its test cases |
| `assets/icons/` | App icons (`app/`, dark and light) and 16 px UI icons (`ui/`), SVG sources |
| `packaging/` | Inputs of the setup, packages and disk images, the rendered `.ico` and `.icns` icons, the systemd unit and its account and state files ([packaging](packaging/README.md)) |
| `scripts/` | The build gate, the pinned tool versions, `THIRD-PARTY.txt` generation, coverage, release builds, packaging and icon rendering, the container build and the GTK input harness (`gui-check/`) |
| `.github/` | The `ci`, `codeql`, `packages`, `sign-check` and `winget` workflows, the scripts their steps run and the CodeQL configuration |
| `docs/user-guide.md`, `docs/images/guide/` | The user guide and its screenshots; the package build converts it to the `guide.html` Help > User Guide opens |
| `docs/command-line.md` | Usage lines and exit statuses |
| `scripts/screenshots.sh`, `docs/images/` | Writes the light and dark screenshots and the user guide's images under Xvfb from generated mock files (Linux) |
| `docs/installing.md`, `packaging/docs/windows-setup.md` | Downloads, Windows setup, silent setup |
| `docs/building.md`, `docs/ci.md`, `docs/distribution.md` | Building, CI, releases, package repository, Homebrew tap, WinGet |
| `docker/`, `compose.yaml` | The build image and its mounts and caches |

## Documents

| Document | Covers |
|---|---|
| `crates/<crate>/README.md`, `TESTING.md` | The crate's design, contracts and tests, with links to its topic documents under `crates/<crate>/docs/`; the GTK, Win32 and AppKit frontends keep their tests in `TESTING.md` |
| [`packaging/README.md`](packaging/README.md) | Portable archives, setup, packages, disk images, reproducible output, signing hooks, icons |
| [`packaging/TESTING.md`](packaging/TESTING.md) | The setup file list test and the CI bundle check |
| [`docs/user-guide.md`](docs/user-guide.md) | The user guide |
| [`docs/command-line.md`](docs/command-line.md) | Usage lines, exit statuses |
| [`docs/installing.md`](docs/installing.md) | Each download, Windows setup choices, silent setup and exit codes, Homebrew trust, switching package repositories |
| [`docs/building.md`](docs/building.md) | Build commands, third-party licenses, GUI tests, split gate, coverage, archives, container build, screenshots |
| [`docs/ci.md`](docs/ci.md) | CI jobs, signing and its setup, releases, code scanning, dependency checks |
| [`docs/distribution.md`](docs/distribution.md) | Package repository, Homebrew tap, WinGet |
| [`packaging/docs/windows-setup.md`](packaging/docs/windows-setup.md) | The NSIS setup and uninstaller |
| [`PROTOCOL.md`](PROTOCOL.md) | The wire protocol, normative |
| [`PRIVACY.md`](PRIVACY.md) | Privacy policy: network connections, stored data, retention |
| [`scripts/gui-check/README.md`](scripts/gui-check/README.md) | The GTK input harness |
| [`LICENSE`](LICENSE) | The Apache License 2.0 |
| [`NOTICE`](NOTICE), [`THIRD-PARTY.txt`](THIRD-PARTY.txt) | Licenses of shipped components |
