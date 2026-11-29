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

QConvoy moves files between two hosts over an authenticated, encrypted TCP
link. It ships a command-line binary, `qconvoy`, and two native desktop
programs, `qconvoy-send` and `qconvoy-receive`, for Windows (Win32), Linux
(GTK 4) and macOS (AppKit).

Each transfer has these properties:

- **Exactly once.** The sender assigns each file a message id that survives a
  reconnect; the receiver lands a repeated id once.
- **Durable acknowledgement.** The receiver acknowledges a file only after it
  is synced to disk under its final name.
- **Mutual authentication.** Both ends prove they hold the same pre-shared key
  through a Noise `XXpsk3` handshake; nothing on the wire can be replayed.
- **Streaming with per-chunk integrity.** Files of any size stream in
  authenticated chunks without being held in memory.

QConvoy is a file mover. The receiver writes files into a directory; it does
not validate, inspect or execute their content. It has no telemetry. The CLI
makes no update call and holds no HTTP client (`scripts/check-mvc.sh`). The
desktop programs connect for an update check only on Help > Check for Updates,
or at each start once "Check for updates at startup" (off by default) is
turned on: one HTTPS GET of
`https://api.github.com/repos/ajdailey/qconvoy/releases/latest` (Stable
channel) or `https://api.github.com/repos/ajdailey/qconvoy/releases?per_page=10`
(Testing). Nothing is downloaded.

QConvoy has no release yet; the protocol, command line and settings may
change before 0.1.0. The protocol is specified in `PROTOCOL.md`
and implemented in `qconvoy-proto`; `qconvoy-core` runs it over TCP and
`qconvoy` drives it from the command line. On Linux, `qconvoy-send` and
`qconvoy-receive` run on GTK 4.12 or later (`crates/qconvoy-gtk`); the Windows
and macOS programs do not exist yet, and no archive ships a desktop program.

## GTK 4 floor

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

The key is read from `--key-file` or the configuration file, then from the
`QCONVOY_KEY` environment variable, then from a prompt with echo off. It is
never read from the command line. A key file other users can read is warned
about. Logs show the key's fingerprint, never the key.

| Exit code | Meaning |
|---|---|
| 0 | every file landed, or the receiver stopped cleanly |
| 1 | a file was refused or ran out of retry time, or the command failed |
| 2 | the command line or the configuration is not usable |
| 3 | no usable key |
| 4 | stopped before every file had an outcome, or an outcome is unknown; the next `send` with the same outbox resolves it |
| 5 | the shutdown did not finish within 10 s, or a second stop request arrived |

### Settings directory

The settings directory holds `qconvoy.toml`, `logs/` and the sender's
`outbox/`:

| Chosen when | Directory |
|---|---|
| `--settings <dir>` is given | that directory |
| the binary's directory holds `portable.txt` or `qconvoy.toml` | the binary's directory (portable mode) |
| otherwise | Linux `~/.config/qconvoy`, macOS `~/Library/Application Support/QConvoy`, Windows `%APPDATA%\QConvoy` |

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
(measured). `crates/qconvoy-gtk/README.md` lists what GTK still writes outside.

By default only warnings and errors are logged, to stderr. `--log <file>`
adds a file at INFO, and `--debug` logs at DEBUG to
`<settings>/logs/qconvoy-<pid>.log` unless `--log` is given.

`packaging/systemd/qconvoy-receive.service` runs the receiver as a system
service with `--settings /etc/qconvoy`.

## Building

Install Rust through `rustup`; `rust-toolchain.toml` selects the toolchain. On
Linux the GTK crate needs the GTK 4 headers, `pkg-config`, and `xvfb-run` for
its display tests; `scripts/install-gtk-deps.sh` installs them on Debian or
Ubuntu (`libgtk-4-dev pkg-config xvfb xauth`).

```sh
cargo build --release
scripts/test.sh        # cargo test --workspace; on Linux under xvfb-run -a
scripts/check.sh       # format, lints, Semgrep rules, dependency policy, tests
scripts/slow-tests.sh  # release-mode multi-GB transfer and stress rounds, as CI runs it;
                       # QCONVOY_MULTI_GB_RUNS=N repeats the multi-GB test up to N times
scripts/fuzz.sh [SECS] # each fuzz target for SECS seconds (default 60) on the pinned nightly
scripts/coverage.sh    # tests under cargo-llvm-cov; lcov report in target/coverage/lcov.info
scripts/package.sh x86_64-unknown-linux-musl  # the target's portable archive into dist/
scripts/gui-check/run.sh [x11|wayland|all]     # drives the GTK programs by real input on
                       # private X11 and Wayland servers; not in the gate (scripts/gui-check/README.md)
```

`scripts/check.sh` runs the tests through `scripts/test.sh`, so on Linux the GTK
tests run on their own X server and a missing `xvfb-run` fails the gate. It
also checks the formatting of TOML, shell scripts and YAML,
and runs the Semgrep project rules in `.semgrep/` with their test cases. It
needs `cargo-deny`, `taplo`, `shfmt`, `yamlfmt` and `semgrep` on `PATH` and
fails when one is missing. `scripts/tools.env` pins their versions and those of
`cargo-fuzz`, the fuzz nightly, `cargo-llvm-cov`, `cargo-cyclonedx` and the
cross toolchain. On Linux x86_64, `scripts/install-tools.sh DIR` installs the
tools into `DIR`, and Semgrep into a Python virtual environment in
`DIR/../lib/qconvoy-semgrep`; `scripts/install-nightly.sh` installs the
nightly. `package.sh` builds the aarch64 musl and Windows targets with the
cross toolchain that `scripts/install-cross.sh DIR` installs, read from
`QCONVOY_CROSS=DIR` ([docs/ci.md](docs/ci.md#cross-toolchain)). Semgrep runs
with metrics and the version check off; traced under `strace`, its scan and test runs made no network connection. A
fuzz input that crashed a target is kept in `fuzz/regressions/<target>/` and
replayed by `cargo test`.

To build in a container, with Docker as the only host requirement:

| Command | Runs |
|---|---|
| `scripts/container.sh gate` | `scripts/check.sh` |
| `scripts/container.sh slow` | `scripts/slow-tests.sh` |
| `scripts/container.sh fuzz` | `scripts/fuzz.sh` |
| `scripts/container.sh coverage` | `scripts/coverage.sh`, report in `dist/lcov.info` |
| `scripts/container.sh build` | Release build into `dist/`: Linux x86_64, the static musl CLI, the portable archives for Linux and Windows on x86_64 and arm64, and the SBOM |
| `scripts/container.sh shell` | A shell in the build image |
| `scripts/container.sh clean` | Empties `dist/` |

On Windows with Docker Desktop, `scripts\container.bat` takes the same commands
from cmd or PowerShell. A double-clicked `container.bat` waits for a key before
its window closes; a run from cmd or PowerShell never waits.
`compose.yaml` passes `QCONVOY_MULTI_GB_RUNS` from the caller's environment
into the container.

Both scripts stamp the image's `io.github.ajdailey.qconvoy.dockerfile-sha256`
label, when they build it, with the SHA-256 of `docker/Dockerfile` followed by
each file `docker/Dockerfile.dockerignore` admits, and print a note when the
label differs or is missing, as on an image a plain `docker compose build`
made. `--rebuild` refreshes the image; nothing rebuilds on its own.
`QCONVOY_CONTAINER_DRYRUN=1` prints the output directory, that hash and the
`docker compose` lines, and runs nothing.

On Linux the container runs as the calling user, so files in `dist/` belong to
that user. `container.sh` first runs `chmod -R a+rwX` as root on the three
cache volumes, so a volume that a root run or an older image left root-owned
stays writable. `container.bat` runs the container as root, which writes any
volume, and Docker Desktop maps the ownership of files in the bind mounts.

### Continuous integration

CI runs the gate, the fuzz targets and the tests on every push, pull request
and `v*` tag, the tests natively on all six targets, and measures coverage on
Linux, Windows and macOS. It builds the six portable archives, the Linux and
Windows ones on Linux, and the SBOM, and runs each cross-built binary on its own
platform; a push to `main` replaces the `continuous` pre-release with them and updates the
coverage badge, and a `v*` tag drafts a GitHub Release. CodeQL scans the Rust
sources and the workflows on every push to `main`, every pull request and
weekly, once the repository is public; it runs only in CI. A manual run takes a
repeat count for the multi-GB test. Jobs, coverage
scope, archives, releases, code scanning and dependency checks are in
[docs/ci.md](docs/ci.md).

## Layout

| Path | Contents |
|---|---|
| `crates/qconvoy-proto` | Wire format and session state machine, no I/O |
| `crates/qconvoy-core` | TCP transport: receiver, sender, staging, landing, records, configuration, key files |
| `crates/qconvoy-sys` | Operating-system calls and every `unsafe` block outside the GUI crates |
| `crates/qconvoy-app` | Toolkit-free models, controllers and view traits of the two GUI programs |
| `crates/qconvoy-cli` | The `qconvoy` binary |
| `crates/qconvoy-gtk` | The GTK 4 desktop programs `qconvoy-send` and `qconvoy-receive`, Linux only |
| `vectors/` | Golden vectors for `PROTOCOL.md`, byte-exact |
| `fuzz/` | cargo-fuzz harnesses and kept crash inputs (`regressions/`) |
| `.semgrep/` | Semgrep project rules, each with its test cases |
| `assets/icons/` | App icons (`app/`, dark and light) and 16 px UI icons (`ui/`), SVG sources |
| `packaging/` | The systemd unit |
| `scripts/` | The build gate, the pinned tool versions, coverage, packaging, the container build and the GTK input harness (`gui-check/`) |
| `.github/` | The CI and CodeQL workflows, their scripts and the CodeQL configuration |
| `docs/` | `ci.md` |
| `docker/`, `compose.yaml` | The build image and its mounts and caches |

## Documents

| Document | Covers |
|---|---|
| `PROTOCOL.md` | The wire protocol, normative |
| `crates/<crate>/README.md` | The crate's design and contracts |
| `docs/ci.md` | CI jobs, coverage, archives, releases, dependency checks |

## License

Apache License 2.0; see `LICENSE` and `NOTICE`.
