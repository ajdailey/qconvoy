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

QConvoy is in early development: the protocol is being specified and no
transfer code exists yet.

## Building

Install Rust through `rustup`; `rust-toolchain.toml` selects the toolchain.

```sh
cargo build --release
scripts/check.sh    # format, lints, dependency policy, tests
```

`scripts/check.sh` needs `cargo-deny` (`cargo install cargo-deny`).

## Layout

| Path | Contents |
|---|---|
| `crates/qconvoy-proto` | Wire format and session state machine, no I/O |
| `crates/qconvoy-cli` | The `qconvoy` binary |
| `scripts/` | The build gate |

## License

Apache License 2.0; see `LICENSE` and `NOTICE`.
