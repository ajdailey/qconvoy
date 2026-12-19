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

QConvoy moves files between two computers on Linux, Windows and macOS. It has
a command line, `qconvoy`, and two desktop programs, QConvoy Send
(`qconvoy-send`) and QConvoy Receive (`qconvoy-receive`).

- Each file is delivered once, also after a lost connection, under the
  conditions in [Delivery guarantees](docs/user-guide.md#delivery-guarantees).
- The receiver confirms a file only after it is saved to disk.
- Both sides prove that they hold the same key before anything is sent. The
  key proves that a computer holds it, not which computer it is
  ([Security model](#security-model)).
- Files of any size are sent in checked parts, and an interrupted transfer
  resumes from the last confirmed part.

QConvoy needs no account and has no telemetry. It connects only to the
receiver you configure, plus the desktop programs' update check: **Help >
Check for Updates...**, and a check at each start that is off by default. The
check reads the GitHub releases API and downloads nothing; the command line
makes no update check ([PRIVACY.md](PRIVACY.md)).

QConvoy is a file mover, not a pipeline: the receiver saves files into a
folder and does not validate, inspect or run their content.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/qconvoy-dark.png">
  <img src="docs/images/qconvoy-light.png" alt="QConvoy Send part way through a run, three files landed and two sending, beside QConvoy Receive receiving the two with the three landed files in its Received log" width="880">
</picture>

## Features

| Area | What it does | Details |
|---|---|---|
| Delivered once | Each file has an id that survives a reconnect; the receiver saves a repeated id once, and the sender checks that the saved file matches | [Delivery guarantees](docs/user-guide.md#delivery-guarantees), [Duplicate rule](PROTOCOL.md#duplicate-rule) |
| Confirmed after saving | The receiver confirms a file only after it is synced to disk under its final name | [Landing](PROTOCOL.md#landing-and-acknowledgement) |
| Resume | An interrupted transfer restarts from the last confirmed part | [Resume](PROTOCOL.md#resume) |
| Shared key | Both sides prove they hold the same key, and nothing sent can be replayed; operators compare keys by fingerprint. The two clocks must agree within 10 minutes | [Handshake](PROTOCOL.md#handshake), [Admission block](PROTOCOL.md#admission-block) |
| Large files | Files of any size are sent in authenticated parts without being held in memory | [Framing](PROTOCOL.md#framing) |
| Command line | `send` (files, folders, a watched folder), `receive`, `keygen`, `fingerprint`; a configuration file; `service install` runs the receiver as a systemd unit or a Windows service | [Command line](#command-line) |
| QConvoy Send | A file list filled by Add Files, Add Folder or a drop, sent in list order; a Text tab sent as one file; 1 to 4 files at once; Test Connection, Cancel, a status per file and a Details panel; Export CLI Configuration | [Send files](docs/user-guide.md#send-files) |
| QConvoy Receive | Receive and Stop, Receive at Startup, a Received log of the newest 10,000 files with Show in Folder and Copy Path, Generate Key and Export Key | [Receive files](docs/user-guide.md#receive-files) |
| Profiles | Named connections in both programs, with Manage Profiles, Export and Import; a profile stores the key file's path, never the key | [Save connections as profiles](docs/user-guide.md#save-connections-as-profiles) |
| Both programs | Light, Dark and System themes, zoom, Command Palette, Keyboard Shortcuts, Show Log and Debug Log File, Check for Updates, Report an Issue, About; every control reachable by keyboard | [User guide](docs/user-guide.md) |
| Portable copy | Settings beside the programs when `portable.txt` or `qconvoy.toml` is there, or in `--settings <dir>` | [Settings folder](docs/user-guide.md#settings-folder) |

## Installing

Each release on the [Releases](https://github.com/ajdailey/qconvoy/releases)
page offers a Windows setup and portable zip, Linux `.deb` and `.rpm`
packages and a portable tar.gz, and a macOS disk image. The steps for each
are in the user guide's [Install QConvoy](docs/user-guide.md#install-qconvoy);
silent setup and its exit statuses are in [docs/installing.md](docs/installing.md).

- Windows: run the setup and choose For all users, For me only or Portable.
- Debian and Ubuntu, or Fedora and RHEL: install from the signed package
  repository, amd64 or arm64, and the system's updates keep QConvoy current.
  apt must be version 2.0 or later (Debian 11, Ubuntu 20.04).
- macOS: install with Homebrew, or drag the apps from the disk image to
  Applications.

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

Each cask also puts `qconvoy` on the path. The two casks conflict; `brew
uninstall --zap --cask qconvoy` (or `qconvoy@beta`) removes QConvoy Send,
QConvoy Receive, the command and their settings.

### First launch

Releases, release candidates and the `continuous` build (every push to
`main`) are signed: the Windows programs and setups with Authenticode, the
macOS apps, disk images and `qconvoy` with Developer ID and notarized by
Apple, and the Linux packages through the signed package repository. A
downloaded copy can show one prompt at first launch:

| Platform | Prompt | Action |
|---|---|---|
| Windows | "Windows protected your PC" (SmartScreen) | Select More info, then Run anyway |
| macOS | Whether to open an app downloaded from the Internet | Select Open |

A local, container or probe-branch build signs no Windows file and only
ad-hoc signs the macOS files. On macOS, select Open Anyway in
System Settings > Privacy & Security, or run
`xattr -dr com.apple.quarantine "QConvoy Send.app"` before the first launch. Each release lists the SHA-256 of every
package file in `SHA256SUMS`; signing detail is in
[docs/ci.md](docs/ci.md#signing).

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
  [portable mode](#settings-folder); the setups, packages and disk images
  hold no marker.
- Releases, release candidates and `continuous` sign the Windows executables
  and setups with Authenticode and the macOS files with Developer ID; local
  and container builds sign no Windows file and only ad-hoc sign the macOS
  files. See [First launch](#first-launch).

### GTK 4 floor

The Linux desktop programs link glibc 2.35 and need GTK 4.12 or later; below
4.12 they exit with status 1, and the host runs the command line only. The
user guide's [Install on Linux from the package repository](docs/user-guide.md#install-on-linux-from-the-package-repository) lists the
distributions that have it.

## Command line

```sh
qconvoy keygen receive.key
qconvoy receive --landing /srv/in --key-file receive.key
qconvoy send --peer receiver.example.test --key-file send.key report.pdf photos/
qconvoy send --peer receiver.example.test --key-file send.key --watch outgoing/
qconvoy fingerprint --key-file send.key
```

- `keygen` writes a new key file readable by your account only; copy it to
  the sender, and compare the `fingerprint` output on both sides.
- `send` sends each file under its own name; folders are walked and symbolic
  links in them are skipped.
- `receive` saves a repeated name as `name (1).ext` and prints a line for
  each file. It runs until it is stopped (`Ctrl+C`, SIGTERM, SIGHUP or a
  console close), then finishes saving the file in progress and exits 0.
- `send --watch` sends each file that appears in the folder once it is
  unchanged for 2 seconds, and deletes it after it lands. Write each file
  elsewhere and rename it into the folder
  ([Send from a watched folder](docs/user-guide.md#send-from-a-watched-folder)).
- The default port is 7655, for `--peer` and `--listen` alike.

The key is read from `--key-file` or the configuration file, then from the
`QCONVOY_KEY` environment variable, then from a prompt with echo off. It is
never read from the command line. QConvoy warns about a key file other users
can read. Logs show the key's fingerprint, never the key.

To run the receiver as a system service from startup, run `sudo qconvoy
service install --generate-key --start` on Linux, or `qconvoy service
install --generate-key --start` from an administrator command prompt on
Windows ([Receive service](docs/command-line.md#receive-service)).

`qconvoy --help` prints every option and where the user guide is installed.
The options are in the user guide's [Options](docs/user-guide.md#options);
the exit statuses are in [docs/command-line.md](docs/command-line.md#exit-status).

## Settings folder

QConvoy keeps its configuration, profiles, outbox and logs in a settings
folder:

- per user: Windows `%APPDATA%\QConvoy`; Linux `$XDG_CONFIG_HOME/qconvoy`, by
  default `~/.config/qconvoy`; macOS `~/Library/Application Support/QConvoy`;
- beside the programs when `portable.txt` or `qconvoy.toml` is there;
- in `<dir>` with `--settings <dir>`.

**Help > Open Settings Folder** opens it. The rules and the files are in the
user guide's [Settings folder](docs/user-guide.md#settings-folder).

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
| `.github/` | The `ci`, `codeql`, `packages` and `sign-check` workflows, the scripts their steps run and the CodeQL configuration |
| `docs/user-guide.md`, `docs/images/guide/` | The user guide and its screenshots; the package build converts it to the `guide.html` Help > User Guide opens |
| `docs/command-line.md` | Usage lines and exit statuses |
| `scripts/screenshots.sh`, `docs/images/` | Writes the light and dark screenshots and the user guide's images under Xvfb from generated mock files (Linux) |
| `docs/installing.md`, `packaging/docs/windows-setup.md` | Downloads, Windows setup, silent setup |
| `docs/building.md`, `docs/ci.md`, `docs/distribution.md` | Building, CI, releases, package repository, Homebrew tap |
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
| [`docs/distribution.md`](docs/distribution.md) | Package repository, Homebrew tap |
| [`packaging/docs/windows-setup.md`](packaging/docs/windows-setup.md) | The NSIS setup and uninstaller |
| [`PROTOCOL.md`](PROTOCOL.md) | The wire protocol, normative |
| [`PRIVACY.md`](PRIVACY.md) | Privacy policy: network connections, stored data, retention |
| [`scripts/gui-check/README.md`](scripts/gui-check/README.md) | The GTK input harness |
| [`LICENSE`](LICENSE) | The Apache License 2.0 |
| [`NOTICE`](NOTICE), [`THIRD-PARTY.txt`](THIRD-PARTY.txt) | Licenses of shipped components |
