<picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/icons/app/qconvoy.svg">
  <img src="assets/icons/app/qconvoy-light.svg" alt="QConvoy logo" width="96" height="96">
</picture>

# QConvoy

QConvoy moves files between two hosts over an authenticated, encrypted TCP
link. It is one command-line binary, `qconvoy`, plus native desktop programs
for Windows (Win32), Linux (GTK 4) and macOS (AppKit).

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
and implemented in `qconvoy-proto`; the transport, the command line and the
desktop programs do not exist yet.

## Building

Install Rust through `rustup`; `rust-toolchain.toml` selects the toolchain.

```sh
cargo build --release
scripts/check.sh    # format, lints, dependency policy, tests
```

`scripts/check.sh` checks the formatting of Rust, TOML, shell scripts and workflow
YAML, and needs `cargo-deny` (`cargo install cargo-deny`), `taplo`, `shfmt` and
`yamlfmt` on `PATH`; a missing formatter fails the gate.

## Layout

| Path | Contents |
|---|---|
| `crates/qconvoy-proto` | Wire format and session state machine, no I/O |
| `crates/qconvoy-cli` | The `qconvoy` binary |
| `vectors/` | Golden vectors for `PROTOCOL.md`, byte-exact |
| `assets/icons/` | App icons (`app/`, dark and light) and 16 px UI icons (`ui/`), SVG sources |
| `scripts/` | The build gate |

## License

Apache License 2.0; see `LICENSE` and `NOTICE`.
