<picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/icons/app/qconvoy.svg">
  <img src="assets/icons/app/qconvoy-light.svg" alt="QConvoy logo" width="96" height="96">
</picture>

# QConvoy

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
not validate, inspect or execute their content. It has no telemetry and no
update check.

QConvoy is in early development. The protocol is specified in `PROTOCOL.md`
and implemented in `qconvoy-proto`; `qconvoy-core` runs it over TCP. The
command line and the desktop programs do not exist yet.

## Building

Install Rust through `rustup`; `rust-toolchain.toml` selects the toolchain.

```sh
cargo build --release
scripts/check.sh       # format, lints, dependency policy, tests
scripts/slow-tests.sh  # release-mode multi-GB transfer, as CI runs it
```

`scripts/check.sh` also checks the formatting of TOML, shell scripts and YAML.
It needs `cargo-deny`, `taplo`, `shfmt` and `yamlfmt` on `PATH` and fails when
one is missing. `scripts/tools.env` pins their versions; on Linux x86_64,
`scripts/install-tools.sh DIR` installs them into `DIR`.

To build in a container, with Docker as the only host requirement:

| Command | Runs |
|---|---|
| `scripts/container.sh gate` | `scripts/check.sh` |
| `scripts/container.sh slow` | `scripts/slow-tests.sh` |
| `scripts/container.sh build` | Release build into `dist/`: Linux x86_64 and the static musl CLI |
| `scripts/container.sh shell` | A shell in the build image |
| `scripts/container.sh clean` | Empties `dist/` |

On Windows with Docker Desktop, `scripts\container.bat` takes the same commands
from cmd or PowerShell.

## Layout

| Path | Contents |
|---|---|
| `crates/qconvoy-proto` | Wire format and session state machine, no I/O |
| `crates/qconvoy-core` | TCP transport: receiver, sender, staging, landing, records, configuration, key files |
| `crates/qconvoy-cli` | The `qconvoy` binary |
| `vectors/` | Golden vectors for `PROTOCOL.md`, byte-exact |
| `assets/icons/` | App icons (`app/`, dark and light) and 16 px UI icons (`ui/`), SVG sources |
| `scripts/` | The build gate, the pinned tool versions and the container build |
| `docker/`, `compose.yaml` | The build image and its mounts and caches |

## License

Apache License 2.0; see `LICENSE` and `NOTICE`.
