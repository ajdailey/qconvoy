# Building

QConvoy builds with the Rust toolchain that `rust-toolchain.toml` pins,
installed through `rustup`. `scripts/check.sh` is the gate CI runs: rustfmt,
TOML, shell and YAML formatting, Clippy with `-D warnings`, the Semgrep project
rules and their test cases, `cargo deny check`, the `THIRD-PARTY.txt` check,
the toolkit-free dependency check (`scripts/check-mvc.sh`) and the tests. Fix formatting with
`cargo fmt --all`, `taplo fmt`, `shfmt -w scripts` and
`yamlfmt .github/workflows compose.yaml`. CI jobs, signing and releases are in
[ci.md](ci.md).

## Build commands

```sh
cargo build --release
scripts/test.sh        # cargo test --workspace; on Linux under xvfb-run
scripts/check.sh       # the gate
scripts/slow-tests.sh  # release-mode multi-GB transfer, stress rounds and (Windows, macOS) the Send row cap
scripts/repeat-test.sh # one test QCONVOY_REPEAT_RUNS times (Repeating a test)
scripts/repeat-gui.sh  # (Windows, macOS) the display tests QCONVOY_GUI_RUNS times, with failure and stall rates
scripts/fuzz.sh [SECS] # each fuzz target for SECS seconds (default 60) on the pinned nightly
scripts/coverage.sh    # tests under cargo-llvm-cov; lcov report in target/coverage/lcov.info
scripts/package.sh x86_64-unknown-linux-musl  # the target's portable archive into dist/
```

`scripts/check.sh` needs `cargo-deny`, `cargo-about`, `taplo`, `shfmt`,
`yamlfmt`, `semgrep` and `python3` on `PATH` and fails when one is missing.
`scripts/tools.env` pins all but `python3`, and `cargo-fuzz`, the fuzz
nightly, `cargo-llvm-cov`, `cargo-cyclonedx` and the cross toolchain. On Linux
x86_64, `scripts/install-tools.sh DIR` installs the tools into `DIR`, and Semgrep into
a Python virtual environment in `DIR/../lib/qconvoy-semgrep`;
`scripts/install-nightly.sh` installs the nightly. Semgrep runs with metrics
and the version check off; traced under `strace`, its scan and test runs made
no network connection.

### Third-party licenses

`THIRD-PARTY.txt` lists each crate compiled into a shipped program, with its
license, its crates.io source and the programs and platforms it ships in,
then each distinct license text once; `about::licenses` embeds it under Help >
Licenses and `package.sh` puts it in every archive. `scripts/third-party.sh`
writes it from `Cargo.lock`: `cargo tree -e normal,no-proc-macro` per program
and target in `scripts/third-party-targets` lists the crates, which leaves out
dev, build and proc-macro dependencies, and `cargo-about`
(`scripts/about.toml`) reads the license texts from the crate sources with
`--frozen`, so no text depends on a repository fetch. `scripts/third-party.py`
formats the result and adds the Rust standard library and, for the Linux CLI,
the toolchain's musl libc.

A crate whose package carries no license file, as the objc2 crates, gets its
upstream text committed in `scripts/licenses/` and a `clarify` entry in
`about.toml` pointing at it; musl's `COPYRIGHT` is there too, and `SOURCES`
names each file's upstream URL and commit. The musl version is set in `third-party.py`; check it against
`musl-toolchain.sh` in rust-lang/rust when `rust-toolchain.toml` changes. The
Windows programs link the static C runtime under Microsoft's redistribution
terms and get no entry (assumed, not reviewed by counsel).

The gate runs `scripts/third-party.sh --check`. It fails with
`THIRD-PARTY.txt does not match Cargo.lock; run scripts/third-party.sh and
commit the result` when the output differs, as after a dependency or toolchain
change, and with `the MIT License text for <crates> holds the template
placeholder <year>; ...` when cargo-about falls back to an SPDX template, as
for a new crate packaged without its license file.

A fuzz input that crashed a target is kept in `fuzz/regressions/<target>/` and
replayed by `cargo test`.

On Windows and macOS, `scripts/slow-tests.sh` also runs the Win32 or AppKit
case `the_send_table_at_its_row_cap_keeps_the_task_bound` in a release build,
where it fails when any UI task at 100,000 rows takes 100 ms or more; on Linux
the script skips it.

### Repeating a test

`scripts/repeat-test.sh` runs one test `QCONVOY_REPEAT_RUNS` times and stops at
the first failure; the default 1 runs nothing. `QCONVOY_REPEAT_PACKAGE` names
the package, `QCONVOY_REPEAT_TARGET` the target (`--lib` or a `--test` name)
and `QCONVOY_REPEAT_TEST` the exact test name; an ignored test runs too. The
script builds in debug mode, as `scripts/test.sh` does, prints the output of
the failing run only, then the pass count. A count outside 1 to 9999, a
malformed name or a name that matches no test exits 2.

```sh
QCONVOY_REPEAT_RUNS=200 QCONVOY_REPEAT_PACKAGE=qconvoy-core QCONVOY_REPEAT_TARGET=refusals \
  QCONVOY_REPEAT_TEST=a_corrupt_resume_record_is_discarded_and_the_file_sent_from_the_start \
  scripts/repeat-test.sh
```

`scripts/repeat-gui.sh` runs the display tests `QCONVOY_GUI_RUNS` times
(default 1 runs nothing), the Win32 ones on Windows and the AppKit ones on
macOS, on through failures. It prints the runs each failing case failed in
(a run a signal ended counts as `killed-by-<signal>`, with its last lines and,
on macOS, its crash reports), per UI task label the runs with a task past
100 ms and each such task's parts (`qconvoy_app::parts`), the median
and longest About, Enter Key, close and theme icon task, and of each part of
the theme icon and Enter Key tasks, the median and longest of each move at
the 100,000-row cap with the longest's parts, then each run's first chunk of
the 100,000-row add (AppKit). It fails when any run failed. A failed
`scripts/test.sh` run on macOS prints the crash reports written during it
(`scripts/crash-reports.py`). `QCONVOY_GUI_COVERAGE=1` builds with
`-C instrument-coverage`, `QCONVOY_GUI_RELEASE=1` runs only the row-cap cases
in a release build, where their bound is asserted, and `QCONVOY_GUI_LOAD=N`
(default 0) keeps N busy loops running beside the tests, at most one less
than the CPU count: the 100 ms bound holds with a CPU to spare, and a fully
busy runner stalls `ShowWindow` and `SetFocus`. On Linux it runs nothing, so neither this host
nor the container runs it.

`QCONVOY_MULTI_GB_RUNS=N` makes `scripts/slow-tests.sh` run the multi-GB test
up to N times, with the same stop, pass count and range. `compose.yaml` passes
these variables from the caller's environment into the container, where
`scripts/container.sh repeat` runs `repeat-test.sh`.

A manual CI run (`workflow_dispatch`) takes `repeat_runs`, `multi_gb_runs` and
`gui_runs` (default 1 each), `gui_load` (default 0), and `repeat_package`,
`repeat_target` and `repeat_test`. The `Repeat test` and `Slow tests` steps
of `gate` and every `test` runner pass them to the scripts; `Repeat test` runs
before the test suite, and on the Windows and macOS `test` runners `gui_runs`
runs `repeat-gui.sh` in the test build, the coverage build, then the release
build, with `gui_load` busy loops. A manual run publishes nothing, and its
concurrency group is separate from the push runs on the same ref:

```sh
gh workflow run ci.yml -R ajdailey/qconvoy --ref main -f multi_gb_runs=20
gh workflow run ci.yml -R ajdailey/qconvoy --ref main -f gui_runs=20 -f gui_load=2
gh workflow run ci.yml -R ajdailey/qconvoy --ref main -f repeat_runs=200 \
  -f repeat_package=qconvoy-core -f repeat_target=refusals \
  -f repeat_test=a_corrupt_resume_record_is_discarded_and_the_file_sent_from_the_start
```

What the test logs is in
[crates/qconvoy-core/README.md](../crates/qconvoy-core/README.md#testing).

## GUI tests

`qconvoy-gui` builds `qconvoy-send` and `qconvoy-receive` over `qconvoy-gtk`
on Linux, `qconvoy-win` on Windows and `qconvoy-mac` on macOS. On Linux `qconvoy-gtk` needs the GTK 4
headers and `pkg-config` to build, and its display tests need `xvfb-run`;
`scripts/install-gtk-deps.sh` installs them on Debian or Ubuntu (`libgtk-4-dev
pkg-config xvfb xauth`). `qconvoy-win` needs nothing beyond the Rust
toolchain, and `qconvoy-mac` nothing beyond it and Xcode's command line
tools. Each frontend crate is empty on the other platforms.

The Win32 tests (`crates/qconvoy-win/tests/gui.rs`) build hidden windows on the
test's main thread and run on the Windows runners of the `test` and `coverage`
jobs; this Linux host cannot run them. Clippy for the Windows targets runs on
Linux with the cross toolchain's C compiler for `ring`:

```sh
x=$QCONVOY_CROSS/xwin
CARGO_FEATURE_PURE=1 CC_x86_64_pc_windows_msvc=$PWD/scripts/cross/clang-cl.sh \
  cargo clippy --target x86_64-pc-windows-msvc -p qconvoy-core -p qconvoy-win -p qconvoy-gui --all-targets
CARGO_FEATURE_PURE=1 AR_aarch64_pc_windows_msvc=$PWD/scripts/cross/lib.sh \
  CFLAGS_aarch64_pc_windows_msvc="-isystem $x/crt/include \
  -isystem $x/sdk/include/ucrt -isystem $x/sdk/include/um -isystem $x/sdk/include/shared" \
  cargo clippy --target aarch64-pc-windows-msvc -p qconvoy-core -p qconvoy-win -p qconvoy-gui --all-targets
```

The AppKit tests (`crates/qconvoy-mac/tests/gui.rs`) build windows in the
logged-in session of the macOS runners of the `test` and `coverage` jobs; no
container runs macOS, so they run only there and on a Mac.

`scripts/test.sh` runs `cargo test --workspace`, on Linux under `xvfb-run`
with `WAYLAND_DISPLAY` unset, so the display tests run on their own X server
and open no window on the desktop. `check.sh` runs the tests through it, and
`coverage.sh` and `repeat-test.sh` wrap their runs the same way; each fails
when `xvfb-run` is missing. CI runs them on a 1280x1024 screen (`xvfb-run -a
-s "-screen 0 1280x1024x24"`). A `cargo test` without a display skips each
display case and prints the reason.

`scripts/gui-check/run.sh [x11|wayland|all]` drives the built programs through
real key and pointer input on private X11 and Wayland servers. It is not part
of the gate or CI; its packages, cases and limits are in
[scripts/gui-check/README.md](../scripts/gui-check/README.md).

## Split gate

QConvoy has no split gate: `scripts/check.sh` runs every check and test in one
pass, with the display tests on a private `xvfb-run` server.

## Coverage

`scripts/coverage.sh [FILE]` runs `cargo test --workspace` under
cargo-llvm-cov and writes an lcov report (default
`target/coverage/lcov.info`). It leaves out test files and `tests/`
directories, the test-only modules (`testutil.rs`, `testdir.rs`, `testkit.rs`,
`fuzzing.rs`, `loopback.rs`) and the vector generator
(`qconvoy-proto/src/vectors/`); inline `#[cfg(test)]` modules stay in. The
`fuzz/` crate is outside the workspace and is not measured.

The badge is the line coverage of the shipped crates (`qconvoy-proto`,
`qconvoy-core`, `qconvoy-sys`, `qconvoy-app`, `qconvoy-cli`, `qconvoy-gui`, on
Linux `qconvoy-gtk` and on Windows `qconvoy-win`) merged over CI's Linux,
Windows and macOS reports, rounded down
to one decimal. `coverage-badge.py` counts a source line once when any report
instruments it, and as covered when any report ran it, so a platform module
counts on the host that compiles it. CI enforces no coverage floor.

The badge counts the lcov `DA` records. cargo-llvm-cov's own line summary
counts more lines per file, so for a single report it reads lower than the
badge.

## Archives

`scripts/package.sh <target>` builds `qconvoy` in release mode and writes one
archive to `dist/`:

| Target | Runner | Archive |
|---|---|---|
| `x86_64-unknown-linux-musl` | `ubuntu-24.04` | `qconvoy-<version>-linux-x86_64-portable.tar.gz` |
| `aarch64-unknown-linux-musl` | `ubuntu-24.04` | `qconvoy-<version>-linux-aarch64-portable.tar.gz` |
| `x86_64-pc-windows-msvc` | `ubuntu-24.04` | `qconvoy-<version>-windows-x86_64-portable.zip` |
| `aarch64-pc-windows-msvc` | `ubuntu-24.04` | `qconvoy-<version>-windows-aarch64-portable.zip` |
| `x86_64-apple-darwin` | `macos-15-intel` | `qconvoy-<version>-macos-x86_64-portable.zip` |
| `aarch64-apple-darwin` | `macos-15` | `qconvoy-<version>-macos-aarch64-portable.zip` |

Each holds `qconvoy/` with the CLI binary, `portable.txt` (CRLF on Windows),
`LICENSE`, `NOTICE` and `THIRD-PARTY.txt`; `portable.txt` puts the binary in
portable mode.

A Windows target also builds `qconvoy-send.exe` and `qconvoy-receive.exe` into
`dist-preview/windows-<arch>/`, which the `package` job uploads as the
artifact `gui-preview-windows-<arch>` (14 days). They are unsigned, in no
archive and in no release; they exist for manual checks until packaging ships
the desktop programs.

`<version>` comes from `scripts/version.sh`: `QCONVOY_VERSION`, which the
`package` job sets to the tag without its `v` on a `v*` tag, else the
workspace version plus `+<short commit>` (`0.1.0+efcb5f4`). `qconvoy
--version` prints the workspace version only.

| Target | C code (blake3) | Link |
|---|---|---|
| `x86_64-unknown-linux-musl` | `musl-gcc` from `musl-tools` | `cc` against the Rust toolchain's musl, static-pie |
| `aarch64-unknown-linux-musl` | `zig cc` with zig's musl headers | `rust-lld` against the Rust toolchain's musl, static, not PIE (the Rust target has no static-pie) |
| `*-pc-windows-msvc` | zig's clang as clang-cl, CRT and SDK headers from xwin | `rust-lld` against the CRT and SDK from xwin, `+crt-static` |

`+crt-static` links the C runtime into the Windows binaries, so they need no
Visual C++ Redistributable. The Windows link writes no PDB and passes
`/Brepro`, which puts a content hash in place of the PE timestamp.
`scripts/archive.py` writes entries in sorted order with the commit time, owner
0 and fixed modes. Two builds in the build container give byte-identical
archives.

### Cross toolchain

`ring`, which the desktop programs link, runs `clang` by name on
`aarch64-pc-windows-msvc` and ignores `CC`, so `package.sh` puts
`scripts/cross/ring/` first on `PATH`; its `clang` is zig's with the xwin
headers.

`package.sh` builds the aarch64 musl and Windows targets on Linux x86_64 with
the cross toolchain. `scripts/install-cross.sh DIR` installs zig in `DIR/zig`
and the MSVC CRT and Windows SDK for x86_64 and aarch64 in `DIR/xwin`, 1.5 GB
in all; `package.sh` reads it from `QCONVOY_CROSS=DIR` (`/opt/cross` in the
build image) through the wrappers in `scripts/cross/`. `scripts/tools.env` pins
zig, xwin, the Visual Studio channel manifest and the package manifest it names
by SHA-256, and xwin checks every CRT and SDK package against the SHA-256 in
that package manifest. Fetching the CRT and SDK accepts the Microsoft license
at <https://go.microsoft.com/fwlink/?LinkId=2086102> (`xwin --accept-license`).
`package.sh` on a Windows host uses the native MSVC tools, and on an aarch64
Linux host `musl-gcc`; neither needs the cross toolchain.

## Container build

A host with Docker as the only requirement builds in the image
`docker/Dockerfile` defines; `compose.yaml` holds its mounts and caches.

| Command | Runs |
|---|---|
| `scripts/container.sh gate` | `scripts/check.sh` |
| `scripts/container.sh slow` | `scripts/slow-tests.sh` |
| `scripts/container.sh repeat` | `scripts/repeat-test.sh` |
| `scripts/container.sh fuzz` | `scripts/fuzz.sh` |
| `scripts/container.sh coverage` | `scripts/coverage.sh`, report in `dist/lcov.info` |
| `scripts/container.sh build` | Release build into `dist/`: Linux x86_64, the static musl CLI, the portable archives for Linux and Windows on x86_64 and arm64, and the SBOM; the Windows desktop programs into `dist-preview/` |
| `scripts/container.sh shell` | A shell in the build image |
| `scripts/container.sh clean` | Empties `dist/` |

- On Windows with Docker Desktop, `scripts\container.bat` takes the same
  commands from cmd or PowerShell. A double-clicked `container.bat` waits for
  a key before its window closes; a run from cmd or PowerShell never waits.
- Both scripts stamp the image's `io.github.ajdailey.qconvoy.dockerfile-sha256`
  label, when they build it, with the SHA-256 of `docker/Dockerfile` followed
  by each file `docker/Dockerfile.dockerignore` admits, and print a note when
  the label differs or is missing, as on an image a plain `docker compose
  build` made. `--rebuild` refreshes the image; nothing rebuilds on its own.
- In a linked worktree (`git worktree add`), whose `.git` file names a
  directory outside the bind mount, both scripts mount the repository's git
  directory read-only at `/git` and set `GIT_DIR` and `GIT_WORK_TREE`, so
  `git ls-files` in `check.sh` reads the worktree.
- `QCONVOY_CONTAINER_DRYRUN=1` prints the output directory, that hash and the
  `docker compose` lines, and runs nothing.
- On Linux the container runs as the calling user, so files in `dist/` belong
  to that user. `container.sh` first runs `chmod -R a+rwX` as root on the
  three cache volumes, so a volume that a root run or an older image left
  root-owned stays writable. `container.bat` runs the container as root, which
  writes any volume, and Docker Desktop maps the ownership of files in the
  bind mounts.

## Screenshots

With `QCONVOY_SHOTS` naming a directory, the Win32 layout case writes a BMP of
every window and dialog there, and the AppKit screenshot case a PNG of each
window and dialog in Light and Dark to `$QCONVOY_SHOTS/macos`. The `test` job
sets it and uploads the images as `layout-shots-<os>`.
