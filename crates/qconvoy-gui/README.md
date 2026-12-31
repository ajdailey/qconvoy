# qconvoy-gui

`qconvoy-gui` builds the `qconvoy-send` and `qconvoy-receive` binaries and
selects the frontend once, by target:

| Target | `qconvoy-send` | `qconvoy-receive` |
|---|---|---|
| Linux | `qconvoy_gtk::send::run` | `qconvoy_gtk::receive::run` |
| Windows | `qconvoy_win::send::run` | `qconvoy_win::receive::run` |
| macOS | `qconvoy_mac::send::run` | `qconvoy_mac::receive::run` |

`lib.rs` picks one module of `src/frontend/` with `cfg`, and `Cargo.toml`
depends on that target's frontend crate only. On another target a program
prints that it is not available and exits 1.

On Windows the binaries use the `windows` subsystem (no console window).
`build.rs` embeds:

- an application manifest for Common Controls 6, without which the controls
  lose the system theme;
- each program's icon from `packaging/icons/`;
- its version information, through `crates/qconvoy-cli/win_res.rs`.

`tests/launch.rs` (macOS) checks that each binary started from a terminal
becomes the frontmost application. The frontends' tests cover the rest.
