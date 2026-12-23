# qconvoy-gui

`qconvoy-gui` builds the `qconvoy-send` and `qconvoy-receive` binaries and
selects the frontend once, by target:

| Target | `qconvoy-send` | `qconvoy-receive` |
|---|---|---|
| Linux | `qconvoy_gtk::send::run` | `qconvoy_gtk::receive::run` |
| Windows | `qconvoy_win::send::run` | `qconvoy_win::receive::run` |
| macOS | `qconvoy_mac::send::run` | `qconvoy_mac::receive::run` |

On another target a program prints `<program>: the desktop program is not
yet available on this platform` to stderr and exits 1. `lib.rs` picks one
module of `src/frontend/` with `cfg`, and `Cargo.toml` depends on that
target's frontend crate only. The frontend crates are libraries, so `target/`
holds one file per program name.

On Windows the binaries use the `windows` subsystem (no console window), and
`build.rs` embeds an application manifest that loads Common Controls 6, which
draws the controls with the system theme. It also embeds each program's icon,
`packaging/icons/qconvoy.ico` in `qconvoy-send.exe` and
`qconvoy-receive.ico` in `qconvoy-receive.exe`, and its version information
(company and product `QConvoy`, the description `QConvoy Send` or `QConvoy
Receive`, the crate version), as a `.res` that `crates/qconvoy-cli/win_res.rs`
writes; File Properties > Details shows the version information. `link.exe`
and `rust-lld` both write the manifest resource, so the Linux cross-build and
the Windows runners embed the same one.

On macOS `tests/launch.rs` starts each binary as a terminal does and
checks, through `lsappinfo`, that it becomes the frontmost application
within 30 s, startup included; the frontends' tests cover the rest of what
the binaries run.
