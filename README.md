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
id exactly once. The receiver acknowledges a file only after it is durably landed. Both ends prove to each
other that they hold the same pre-shared key, and nothing on the wire can be
replayed. Multi-gigabyte files stream in integrity-checked chunks, and an
interrupted transfer resumes from the last confirmed chunk. It needs no account
and has no telemetry; it connects only to the peer the operator configures,
plus an update check that is off by default.

QConvoy is written in Rust. QConvoy Send and QConvoy Receive are native GTK
4, Win32 and AppKit programs ([Targets](#targets)). QConvoy is a file mover,
not a pipeline: the receiver writes files into a directory and does not
validate, inspect or execute their content. QConvoy Send and QConvoy Receive
check for updates on Help > Check for Updates, and at each start once "Check
for updates at startup" is turned on. A check is one HTTPS GET of the GitHub releases API
([endpoints](crates/qconvoy-app/README.md#update-check)), and nothing is
downloaded. The CLI makes no update call and holds no HTTP client
(`scripts/check-mvc.sh`). The only network connections are the transfer
connection the operator configures and that update request. QConvoy has no
release yet; the protocol, command line and settings may change before 0.1.0.

## Features

| Area | Summary | Details |
|---|---|---|
| Exactly once | The sender assigns each file a message id that survives a reconnect; the receiver lands a repeated id once | [Duplicate rule](PROTOCOL.md#duplicate-rule) |
| Durable acknowledgement | The receiver acknowledges a file only after it is synced to disk under its final name | [Landing](PROTOCOL.md#landing-and-acknowledgement) |
| Resume | An interrupted transfer restarts from the last confirmed chunk | [Resume](PROTOCOL.md#resume) |
| Mutual authentication | Both ends prove they hold the same pre-shared key through a Noise `XXpsk3` handshake; nothing on the wire can be replayed; operators compare keys by fingerprint | [Handshake](PROTOCOL.md#handshake) |
| Streaming | Files of any size stream in authenticated chunks without being held in memory | [Framing](PROTOCOL.md#framing) |
| Command line | `send` (files, walked folders, a watched directory), `receive`, `keygen`, `fingerprint`; a TOML configuration file under the command-line options; a systemd unit for the receiver | [Command line](#command-line) |
| QConvoy Send | A file table filled by Add Files, Add Folder or a drop; table order is send order, changed by row drag or the Move commands; a Text tab queued as one file; 1 to 4 parallel sessions; Test Connection, Cancel, row states and a Details panel; Export CLI Configuration | [Sending files](docs/user-guide.md#sending-files) |
| QConvoy Receive | Receive and Stop, Receive at Startup, a Received log of the newest 10,000 landings with Show in Folder and Copy Path, Generate Key and Export Key | [Receiving files](docs/user-guide.md#receiving-files) |
| Profiles | Named connections in both programs: a switcher, Save As, Rename, Delete, Manage Profiles, Export and Import of one profile; a profile stores the key file path, never the key | [Profiles](docs/user-guide.md#profiles) |
| Both programs | Light, Dark and System themes switched at run time, zoom, command palette, Keyboard Shortcuts, Show Log and Debug Log File, Check for Updates, Report an Issue, About; every control reachable by keyboard | [User guide](docs/user-guide.md) |
| Portable settings | Settings beside the binary when `portable.txt` or `qconvoy.toml` is there, or in `--settings <dir>` | [Settings directory](docs/user-guide.md#settings-directory) |

## Building

Install Rust through `rustup`; `rust-toolchain.toml` selects the toolchain. On
Linux the GTK crate needs the GTK 4 headers and `pkg-config`
(`scripts/install-gtk-deps.sh` installs them on Debian or Ubuntu). Build
everything with:

```sh
cargo build --release
```

[docs/building.md](docs/building.md) covers the gate, the GUI tests, coverage,
archives and the container build; [docs/ci.md](docs/ci.md) covers CI, signing,
releases and dependency checks.

## Targets

QConvoy targets Linux, Windows and macOS, each on x86_64 and aarch64. Each
target's portable archive holds the `qconvoy` CLI
([Archives](docs/building.md#archives)), on Linux a static musl binary.
QConvoy Send and QConvoy Receive run on Linux with GTK 4
(`crates/qconvoy-gtk`), on Windows with Win32 (`crates/qconvoy-win`) and on
macOS with AppKit (`crates/qconvoy-mac`). No archive holds a desktop program.
On Linux they need GTK 4.12 or later; the user guide's
[Installing](docs/user-guide.md#installing) lists the distributions that have
it.

## Command line

```sh
qconvoy keygen receive.key                 # new key file, owner-only; copy it to the sender
qconvoy receive --landing /srv/in --key-file receive.key
qconvoy send --peer host.example --key-file send.key report.pdf photos/
qconvoy send --peer host.example --key-file send.key --watch outgoing/
qconvoy fingerprint --key-file send.key    # compare with the receiver's
```

`send` walks folders without following symbolic links and offers each file
under its own name; the receiver lands a repeated name as `name (1).ext` and
prints `received <name> (<size> bytes) from <address>:<port>` for each file;
a landing finished at start, after a crash, has no `from`.
`send --watch` sends each file that appears in the directory once it is
unchanged for 2 s, and removes it after it lands. `receive` runs until SIGINT,
SIGTERM, SIGHUP or a console close, then finishes the landing in progress
and exits 0. The default port is 7655, for `--peer` and `--listen` alike;
it is unassigned in the IANA service name and port number registry and below
the default ephemeral ranges of Linux and Windows.

The key is read from `--key-file` or the configuration file, then from the
`QCONVOY_KEY` environment variable, then from a prompt with echo off. It is
never read from the command line. A key file other users can read is warned
about. Logs show the key's fingerprint, never the key.

`packaging/systemd/qconvoy-receive.service` runs the receiver as a system
service with `--settings /etc/qconvoy`.

`qconvoy --help` prints every option. The user guide's
[Command line](docs/user-guide.md#command-line) has the full table;
[Command line](docs/command-line.md) has the exit statuses.

## Settings directory

QConvoy keeps its configuration, profiles, outbox and logs per user (Linux
`$XDG_CONFIG_HOME/qconvoy`, by default `~/.config/qconvoy`; Windows
`%APPDATA%\QConvoy`; macOS `~/Library/Application Support/QConvoy`), beside
the binary when `portable.txt` or `qconvoy.toml` is there, or in
`--settings <dir>`. The user guide's
[Settings directory](docs/user-guide.md#settings-directory) has the rules and
the files.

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
| `packaging/` | The systemd unit |
| `scripts/` | The build gate, the pinned tool versions, `THIRD-PARTY.txt` generation, coverage, packaging, the container build and the GTK input harness (`gui-check/`) |
| `.github/` | The CI and CodeQL workflows, their scripts and the CodeQL configuration |
| `docs/user-guide.md` | The user guide |
| `docs/command-line.md` | Usage lines and exit statuses |
| `docs/building.md`, `docs/ci.md` | Building, CI, releases |
| `docker/`, `compose.yaml` | The build image and its mounts and caches |

## Documents

| Document | Covers |
|---|---|
| `crates/<crate>/README.md` | The crate's design, contracts and tests, and links to its topic documents under `crates/<crate>/docs/` |
| [`docs/user-guide.md`](docs/user-guide.md) | The user guide |
| [`docs/command-line.md`](docs/command-line.md) | Usage lines, exit statuses |
| [`docs/building.md`](docs/building.md) | Build commands, third-party licenses, GUI tests, split gate, coverage, archives, container build, screenshots |
| [`docs/ci.md`](docs/ci.md) | CI jobs, signing, releases, code scanning, dependency checks |
| [`PROTOCOL.md`](PROTOCOL.md) | The wire protocol, normative |
| [`scripts/gui-check/README.md`](scripts/gui-check/README.md) | The GTK input harness |
| [`LICENSE`](LICENSE) | The Apache License 2.0 |
| [`NOTICE`](NOTICE), [`THIRD-PARTY.txt`](THIRD-PARTY.txt) | Licenses of shipped components |
