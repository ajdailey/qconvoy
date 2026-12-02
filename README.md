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
command-line program, `qconvoy`, and two desktop programs, `qconvoy-send` and
`qconvoy-receive`. The sender gives each file a message id that survives a
reconnect, and the receiver lands each id exactly once. The receiver
acknowledges a file only after it is durably landed. Both ends prove to each
other that they hold the same pre-shared key, and nothing on the wire can be
replayed. Multi-gigabyte files stream in integrity-checked chunks, and an
interrupted transfer resumes from the last confirmed chunk. It needs no account
and has no telemetry; it connects only to the peer the operator configures,
plus an update check that is off by default.

QConvoy is written in Rust. The desktop programs are native GTK 4, Win32 and
AppKit programs ([Targets](#targets)). QConvoy is a file mover, not a
pipeline: the receiver writes files into a directory and does not validate,
inspect or execute their content. The desktop programs check for updates on
Help > Check for Updates, and at each start once "Check for updates at startup"
is turned on. A check is one HTTPS GET of the GitHub releases API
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
| Send program | A file table filled by Add Files, Add Folder or a drop; table order is send order, changed by row drag or the Move commands; a Text tab queued as one file; 1 to 4 parallel sessions; Test Connection, Cancel, row states and a Details panel; Export CLI Configuration | [Send](crates/qconvoy-app/README.md#send) |
| Receive program | Receive and Stop, Receive at Startup, a Received log of the newest 10,000 landings with Show in Folder and Copy Path, Generate Key and Export Key | [Receive](crates/qconvoy-app/README.md#receive) |
| Profiles | Named connections in both programs: a switcher, Save As, Rename, Delete, Manage Profiles, Export and Import of one profile; a profile stores the key file path, never the key | [Profiles](crates/qconvoy-app/README.md#settings-and-profiles) |
| Both programs | Light, Dark and System themes switched at run time, zoom, command palette, Keyboard Shortcuts, Show Log and Debug Log File, Check for Updates, Report an Issue, About; every control reachable by keyboard | [qconvoy-gtk](crates/qconvoy-gtk/README.md) |
| Portable settings | Settings beside the binary when `portable.txt` or `qconvoy.toml` is there, or in `--settings <dir>` | [Settings directory](#settings-directory) |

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
([Archives](docs/building.md#archives)), on Linux a static musl binary. The
desktop programs run on Linux with GTK 4 (`crates/qconvoy-gtk`), on Windows
with Win32 (`crates/qconvoy-win`) and on macOS with AppKit
(`crates/qconvoy-mac`). No archive holds a desktop program.

### GTK 4 floor

The Linux desktop programs need GTK 4.12 or later and exit 1 below it; a host
with an older GTK runs the `qconvoy` command line only. Oldest supported
release of each distribution whose packaged GTK 4 meets the floor, read from
its package index on 2026-11-29:

| Distribution | Oldest release with GTK 4.12 or later | Supported releases below it (command line only) |
|---|---|---|
| Debian | 13 trixie (4.18.6) | 12 bookworm (4.8.3) |
| Ubuntu LTS | 24.04 (4.14.5) | 22.04 (4.6.9) |
| Fedora | 43 (4.20.4), every supported release | none |
| RHEL, Rocky Linux, AlmaLinux | 9 (4.12.3, read from Rocky and Alma) | 8 (no GTK 4 package) |
| openSUSE Leap | 16.0 (4.18.6) | none |
| Linux Mint | 22 (4.14.5), LMDE 7 (4.18.6) | 21.x (4.6.9) |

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
and exits 0. After a Windows console close, logoff or shutdown the exit
status is 0 or 0xC000013A, the status Windows sets when it ends the process.
`qconvoy --help` lists every option.

The default port is 7655, for `--peer` and `--listen` alike. It is unassigned
in the IANA service name and port number registry (range 7649-7662, registry
updated 2026-11-24), and below the default ephemeral ranges of Linux (32768
and up) and Windows (49152 and up), from which outgoing connections take their
source ports.

The first `receive` on a Windows host with a `--listen` address other than
loopback raises the Windows Defender Firewall prompt; a receiver on
`127.0.0.1` raises none (measured on Windows 11). Allowing it adds inbound allow rules for `qconvoy.exe`, observed on
Windows 11 as broad TCP and UDP rules. QConvoy uses TCP only: in Windows
Defender Firewall with Advanced Security, under Inbound Rules, limit the TCP
rules to the `--listen` port and the senders' addresses and delete the UDP
rules, or delete every `qconvoy.exe` rule to block the receiver.

On macOS, `qconvoy` and the desktop programs started from a terminal app
reach other hosts on the local network only while that app has Local Network
permission (System Settings > Privacy & Security > Local Network); without
it a connection to a LAN address fails with "No route to host".

The key is read from `--key-file` or the configuration file, then from the
`QCONVOY_KEY` environment variable, then from a prompt with echo off. It is
never read from the command line. A key file other users can read is warned
about. Logs show the key's fingerprint, never the key.

By default only warnings and errors are logged, to stderr. `--log <file>`
adds a file at INFO, and `--debug` logs at DEBUG to
`<settings>/logs/qconvoy-<pid>.log` unless `--log` is given.

`packaging/systemd/qconvoy-receive.service` runs the receiver as a system
service with `--settings /etc/qconvoy`.

| Exit code | Meaning |
|---|---|
| 0 | every file landed, or the receiver stopped cleanly |
| 1 | a file was refused or ran out of retry time, or the command failed |
| 2 | the command line or the configuration is not usable |
| 3 | no usable key |
| 4 | stopped before every file had an outcome, or an outcome is unknown; the next `send` with the same outbox resolves it |
| 5 | the shutdown did not finish within 10 s, or a second stop request arrived |

## Settings directory

The settings directory holds `qconvoy.toml`, `logs/` and the sender's
`outbox/`:

| Chosen when | Directory |
|---|---|
| `--settings <dir>` is given | that directory, a relative one against the working directory |
| the binary's directory holds `portable.txt` or `qconvoy.toml` | the binary's directory (portable mode) |
| otherwise | Linux `$XDG_CONFIG_HOME/qconvoy`, or `~/.config/qconvoy` when that is unset or relative; macOS `~/Library/Application Support/QConvoy`; Windows `%APPDATA%\QConvoy` |

`--config <file>` names another configuration file. Its `[send]`, `[receive]`
and `[log]` keys match the long options; a relative path in it resolves
against the settings directory with `--settings` and against the binary's
directory otherwise. Command-line options win over the file. `--save` writes
the options given into the file, creating it; nothing else writes it. Paths
under the settings directory (with `--settings`) or the binary's directory
(portable mode) are saved relative, so a moved folder keeps working.

```toml
[receive]
address = "0.0.0.0:7655"
landing_dir = "/srv/in"
key_file = "receive.key"
```

In portable and `--settings` mode the desktop programs also keep the graphics
shader cache there (`cache/`); otherwise Mesa writes it under `~/.cache`
(measured). [qconvoy-gtk](crates/qconvoy-gtk/README.md#portable-mode) lists
what GTK still writes outside.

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
| `docs/` | `building.md`, `ci.md` |
| `docker/`, `compose.yaml` | The build image and its mounts and caches |

## Documents

| Document | Covers |
|---|---|
| `PROTOCOL.md` | The wire protocol, normative |
| `crates/<crate>/README.md` | The crate's design, contracts and tests |
| `docs/building.md` | Build commands, GUI tests, coverage, archives, container build |
| `docs/ci.md` | CI jobs, signing, releases, code scanning, dependency checks |
| `scripts/gui-check/README.md` | The GTK input harness |
| `LICENSE` | The Apache License 2.0 |
| `NOTICE`, `THIRD-PARTY.txt` | Licenses of shipped components |
