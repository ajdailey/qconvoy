# qconvoy-gui

`qconvoy-gui` builds the `qconvoy-send` and `qconvoy-receive` binaries and
selects the frontend once, by target:

| Target | `qconvoy-send` | `qconvoy-receive` |
|---|---|---|
| Linux | `qconvoy_gtk::send::run` | `qconvoy_gtk::receive::run` |
| Windows | `qconvoy_win::send::run` | `qconvoy_win::receive::run` |
| macOS | exits 1 | `qconvoy_mac::receive::run` |

A program without a frontend prints `<program>: the desktop program is not
yet available on this platform` to stderr. `cfg` appears only in `lib.rs`,
which picks one module of `src/frontend/`; the frontend crates are
libraries, so `target/` holds one file per program name.

On Windows the binaries use the `windows` subsystem (no console window), and
`build.rs` embeds an application manifest that loads Common Controls 6, which
draws the controls with the system theme. `link.exe` and `rust-lld` both write
the manifest resource, so the Linux cross-build and the Windows runners embed
the same one.

The crate has no tests of its own; the frontends' tests cover what the
binaries run.
