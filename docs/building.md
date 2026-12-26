# Building

QConvoy builds with the Rust toolchain that `rust-toolchain.toml` pins,
installed through `rustup`. CI jobs, signing and releases are in
[ci.md](ci.md).

`scripts/check.sh` is the gate CI runs:

- rustfmt over the workspace and the fuzz targets, and TOML, shell and YAML
  formatting;
- Clippy with `-D warnings`;
- the Semgrep project rules and their test cases;
- `cargo deny check`;
- the `THIRD-PARTY.txt` check and the setup file list test
  (`scripts/nsis-files-test.py`);
- the toolkit-free dependency check (`scripts/check-mvc.sh`);
- the tests, through `scripts/test.sh`.

Fix formatting with `cargo fmt --all`, `taplo fmt`, `shfmt -w scripts` and
`yamlfmt .github/workflows compose.yaml`.

## Build commands

```sh
cargo build --release
scripts/test.sh        # cargo test --workspace; on Linux under xvfb-run
scripts/check.sh       # the gate
scripts/slow-tests.sh  # release-mode multi-GB transfer, stress rounds and the release-only display bounds
scripts/repeat-test.sh # one test QCONVOY_REPEAT_RUNS times (Repeating a test)
scripts/repeat-gui.sh  # the display tests QCONVOY_GUI_RUNS times, with failure and stall rates
scripts/fuzz.sh [SECS] # each fuzz target for SECS seconds (default 60) on the pinned nightly
scripts/coverage.sh    # tests under cargo-llvm-cov; lcov report in target/coverage/lcov.info
scripts/package.sh linux-x86_64  # the target's packages into dist/ (Archives)
scripts/screenshots.sh # README and user guide images into docs/images (Screenshots)
scripts/soak.sh        # (Linux) unattended release-build run with restarts and cuts, checked for exactly-once (Soak)
scripts/bench.sh       # throughput of one large file and many small ones (Throughput)
scripts/package-upgrade.sh [TAG]  # .deb and .rpm receive service upgrade from release TAG (packaging/TESTING.md)
```

- `scripts/check.sh` fails when `cargo-deny`, `cargo-about`, `taplo`,
  `shfmt`, `yamlfmt`, `semgrep` or `python3` is missing from `PATH`, or when
  one of them other than `python3` prints a version other than the one
  `scripts/tools.env` pins.
- `scripts/tools.env` also pins `cargo-fuzz`, the fuzz nightly,
  `cargo-llvm-cov`, `cargo-cyclonedx`, the cross toolchain and the packaging
  tools.
- On Linux x86_64, `scripts/install-tools.sh DIR` installs the tools into
  `DIR`, and Semgrep into a Python virtual environment in
  `DIR/../lib/qconvoy-semgrep`; `scripts/install-nightly.sh` installs the
  nightly.
- Semgrep runs with metrics and the version check off; traced under
  `strace`, its scan and test runs made no network connection.
- `scripts/fuzz.sh` keeps a fuzz input that crashed a target in
  `fuzz/regressions/<target>/`, and `cargo test` replays it.
- `scripts/slow-tests.sh` ends with `scripts/gui-release.sh`, which runs in
  a release build the display cases whose 100 ms bound is asserted only
  there: the row-cap cases (on Windows also Add Folder of 100,000 files) and
  Licenses on every platform, a zoom on Windows and macOS, Received log
  Select All on macOS and Linux, and on Linux the GTK palette and switcher,
  under `xvfb-run`.

### Third-party licenses

`THIRD-PARTY.txt` lists each crate compiled into a shipped program, with its
license, its crates.io source and the programs and platforms it ships in, then
each distinct license text once. `about::licenses` embeds it under About >
Licenses, and `package.sh` puts it in every package.

`scripts/third-party.sh` writes it from `Cargo.lock`:

- `cargo tree -e normal,no-proc-macro`, per program and target in
  `scripts/third-party-targets`, lists the crates; dev, build and proc-macro
  dependencies are left out.
- `cargo-about` (`scripts/about.toml`) reads the license texts from the crate
  sources with `--frozen`, so no text depends on a repository fetch.
- `scripts/third-party.py` formats the result and adds the Rust standard
  library and, for the Linux CLI, the toolchain's musl libc. The musl version
  is set there; check it against `musl-toolchain.sh` in rust-lang/rust when
  `rust-toolchain.toml` changes.

`scripts/licenses/` holds texts the crate packages lack, each with a
`clarify` entry in `about.toml`, and `SOURCES` names each file's upstream URL
and commit:

- the objc2 crates' upstream license, which their packages do not carry;
- musl's `COPYRIGHT`;
- the aws-lc-rs and aws-lc-sys `LICENSE` files, split into one text per
  license, since cargo-about would repeat the combined file once per license.
  `third-party.py` fails with `the LICENSE of <crate> ... is not the one split
  in scripts/licenses` when a new version's `LICENSE` differs.

The Windows programs link the static C runtime under Microsoft's
redistribution terms and get no entry (assumed, not reviewed by counsel).

The gate runs `scripts/third-party.sh --check`, which fails with:

- `THIRD-PARTY.txt does not match Cargo.lock; run scripts/third-party.sh and
  commit the result` after a dependency or toolchain change;
- `the MIT License text for <crates> holds the template placeholder <year>;
  ...` when cargo-about falls back to an SPDX template, as for a new crate
  packaged without its license file.

### Repeating a test

`scripts/repeat-test.sh` runs one test `QCONVOY_REPEAT_RUNS` times and stops
at the first failure; the default 1 runs nothing. `QCONVOY_REPEAT_PACKAGE`
names the package, `QCONVOY_REPEAT_TARGET` the target (`--lib` or a `--test`
name) and `QCONVOY_REPEAT_TEST` the exact test name; an ignored test runs too.
It builds in debug mode, prints the output of the failing run only, then the
pass count. A count outside 1 to 9999, a malformed name or a name that matches
no test exits 2.

```sh
QCONVOY_REPEAT_RUNS=200 QCONVOY_REPEAT_PACKAGE=qconvoy-core QCONVOY_REPEAT_TARGET=refusals \
  QCONVOY_REPEAT_TEST=a_corrupt_resume_record_is_discarded_and_the_file_sent_from_the_start \
  scripts/repeat-test.sh
```

`scripts/repeat-gui.sh` runs the Win32 display tests on Windows, the AppKit
ones on macOS and the GTK ones on Linux under `xvfb-run`
`QCONVOY_GUI_RUNS` times (default 1 runs nothing), on through failures, and
fails when any run failed. It prints the runs each case failed in and the UI
tasks past 100 ms with their parts (`qconvoy_app::parts`); the script's header
lists the rest of its report.

| Variable | Effect |
|---|---|
| `QCONVOY_GUI_COVERAGE=1` | Builds with `-C instrument-coverage` |
| `QCONVOY_GUI_RELEASE=1` | Runs only the cases `scripts/gui-release.sh` runs, in a release build, where their bound is asserted |
| `QCONVOY_GUI_LOAD=N` | Keeps N busy loops (default 0, at most one less than the CPU count) beside the tests; the 100 ms bound holds with a CPU to spare, and a fully busy runner stalls `ShowWindow` and `SetFocus` |

A failed `scripts/test.sh` run on macOS prints the crash reports written
during it (`scripts/crash-reports.py`).

`QCONVOY_MULTI_GB_RUNS=N` makes `scripts/slow-tests.sh` run the multi-GB test
up to N times, with the same stop, pass count and range. `compose.yaml` passes
these variables into the container, where `scripts/container.sh repeat` runs
`repeat-test.sh` and `scripts/container.sh gui` runs `repeat-gui.sh`.

A manual CI run (`workflow_dispatch`) takes these inputs and publishes
nothing; its concurrency group is separate from the push runs on the same ref.

| Input | Default | Effect |
|---|---|---|
| `repeat_runs`, `repeat_package`, `repeat_target`, `repeat_test` | 1, empty | `Repeat test` step of `gate` and every `test` runner, before the test suite |
| `multi_gb_runs` | 1 | `Slow tests` step of `gate` and every `test` runner |
| `gui_runs`, `gui_load` | 1, 0 | `repeat-gui.sh` on `gate` and every `test` runner, in the test, coverage and release builds |

```sh
gh workflow run ci.yml -R ajdailey/qconvoy --ref main -f multi_gb_runs=20
gh workflow run ci.yml -R ajdailey/qconvoy --ref main -f gui_runs=20 -f gui_load=2
gh workflow run ci.yml -R ajdailey/qconvoy --ref main -f repeat_runs=200 \
  -f repeat_package=qconvoy-core -f repeat_target=refusals \
  -f repeat_test=a_corrupt_resume_record_is_discarded_and_the_file_sent_from_the_start
```

What the test logs is in
[crates/qconvoy-core/README.md](../crates/qconvoy-core/README.md#testing).

### Soak

`scripts/soak.sh` runs a release-built `qconvoy` on one Linux host for
`QCONVOY_SOAK_MINUTES` (default 1440). A producer writes random files under a
dot name and renames them into a `send --watch` folder; the sender reaches the
receiver through a loopback proxy; a consumer hashes and removes each landed
file. `QCONVOY_SOAK_BIN` names a binary instead of building one, and `TMPDIR`
picks the disk the folders are on.

| Variable | Default | Effect |
|---|---|---|
| `QCONVOY_SOAK_SMALL_PER_MIN` | 60 | Small files a minute |
| `QCONVOY_SOAK_SMALL_MAX_BYTES` | 65536 | Small file size, random from 0 |
| `QCONVOY_SOAK_LARGE_MIB`, `QCONVOY_SOAK_LARGE_EVERY_MIN` | 256, 10 | One large file of that size at that interval |
| `QCONVOY_SOAK_CUT_EVERY_MIN` | 7 | Restarts the proxy, cutting every connection |
| `QCONVOY_SOAK_RECEIVER_RESTART_MIN`, `QCONVOY_SOAK_SENDER_RESTART_MIN` | 60, 45 | Restarts the process, alternately by SIGTERM and SIGKILL |
| `QCONVOY_SOAK_SAMPLE_MIN` | 5 | Sample interval |
| `QCONVOY_SOAK_DRAIN_MIN` | 30 | Longest wait at the end for the folders to empty |
| `QCONVOY_SOAK_OUT` | `target/soak/<UTC time>` | Output folder, which must be empty |

An interval of 0 turns its event off, except `QCONVOY_SOAK_SAMPLE_MIN`, which
must be over 0. The output folder holds:

- `samples.csv`: per process RSS, threads, descriptor table size, open
  descriptors and TCP sockets; the staging, records, outbox and log folder
  sizes; files waiting and landed. The open descriptor count needs root:
  `qconvoy` clears its dumpable flag, so another user cannot read
  `/proc/<pid>/fd`.
- `events.log`, both logs, and the `produced.txt` and `landed.txt` manifests
  (SHA-256 and name).
- `report.txt`, comparing the mean of each column over the first and the last
  hour (half the run when shorter).

The script exits 0 only when every produced file landed once with its hash, no
source or staging file is left, and no process exited unasked or with an
unexpected status.

```sh
QCONVOY_SOAK_MINUTES=10 QCONVOY_SOAK_CUT_EVERY_MIN=1 QCONVOY_SOAK_RECEIVER_RESTART_MIN=2 \
  QCONVOY_SOAK_SENDER_RESTART_MIN=3 QCONVOY_SOAK_LARGE_EVERY_MIN=2 QCONVOY_SOAK_SAMPLE_MIN=1 \
  scripts/soak.sh
```

### Throughput

`scripts/bench.sh` sends one large file, then a set of small files as one
folder, each `QCONVOY_BENCH_RUNS` times (default 3), with fresh settings for
every send. It also runs under Git Bash on Windows.

| Variable | Default | Effect |
|---|---|---|
| `QCONVOY_BENCH_PEER` | none | `<host[:port]>` of a receiver already running with the key file `QCONVOY_BENCH_KEY`; without it, a receiver on loopback with a generated key |
| `QCONVOY_BENCH_LARGE_MIB` | 1024 | Large file size |
| `QCONVOY_BENCH_SMALL_COUNT`, `QCONVOY_BENCH_SMALL_KIB` | 1000, 4 | Small file count and size |
| `QCONVOY_BENCH_SESSIONS` | 2 | `--sessions` |
| `QCONVOY_BENCH_DIR` | `target/bench` | Random inputs, removed at exit |
| `QCONVOY_BENCH_BIN` | none | A `qconvoy` binary to run; without it, a release build of `qconvoy-cli` |

Each run lands under names of its own, so a remote landing folder keeps every
run's files. The header gives the version, `uname -srm`, the peer and the
source folder with its file system type. A run is the wall time from starting
`qconvoy send` to its exit, connection and handshake included; MiB is 2^20
bytes. Another timer, such as PowerShell's `Measure-Command`, compares only
when it times the same span:

```text
run large 1 1 files 1024.0 MiB 2.155 s 475.2 MiB/s 0.5 files/s
run small 1 1000 files 3.9 MiB 359.494 s 0.0 MiB/s 2.8 files/s
result large 1024 MiB median 486.1 MiB/s
result small 1000 x 4 KiB median 2.8 files/s
```

## GUI tests

`qconvoy-gui` builds `qconvoy-send` and `qconvoy-receive` over the platform's
frontend crate, which is empty on the other platforms.

| Host | Frontend | Needs | Display tests |
|---|---|---|---|
| Linux | `qconvoy-gtk` | GTK 4 headers, `pkg-config`, `xvfb-run`; `scripts/install-gtk-deps.sh` installs them on Debian or Ubuntu (`libgtk-4-dev librsvg2-common pkg-config xvfb xauth`) | Under `xvfb-run` on a private X server |
| Windows | `qconvoy-win` | The Rust toolchain only | `crates/qconvoy-win/tests/gui.rs`: hidden windows on the test's main thread; CI's Windows `test` and `coverage` runners |
| macOS | `qconvoy-mac` | The Rust toolchain and Xcode's command line tools | `crates/qconvoy-mac/tests/gui.rs`: windows in the logged-in session; CI's macOS `test` and `coverage` runners or a Mac, never a container |

`scripts/test.sh` runs `cargo test --workspace`, on Linux through
`scripts/xvfb.sh`: under `xvfb-run` on a 1280x1024x24 screen with
`WAYLAND_DISPLAY` unset, so the display tests open no window on the desktop.
`check.sh` runs the tests through it, and `coverage.sh`, `repeat-test.sh`,
`repeat-gui.sh` and `gui-release.sh` wrap their runs in `xvfb.sh` too; each
fails when `xvfb-run` is missing. A `cargo test` without a display skips each
display case and prints the reason.

Clippy for the Windows targets runs on Linux with the cross toolchain's C
compiler and archiver for `aws-lc-sys`:

```sh
for t in x86_64 aarch64; do
  env CARGO_FEATURE_PURE=1 CC_${t}_pc_windows_msvc=$PWD/scripts/cross/clang-cl.sh \
    AR_${t}_pc_windows_msvc=$PWD/scripts/cross/lib.sh \
    cargo clippy --target $t-pc-windows-msvc -p qconvoy-core -p qconvoy-win -p qconvoy-gui --all-targets
done
```

`scripts/gui-check/run.sh [x11|wayland|all]` drives the built programs through
real key and pointer input on private X11 and Wayland servers. It is not part
of the gate or CI; see [scripts/gui-check/README.md](../scripts/gui-check/README.md).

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

The badge is the line coverage of the workspace crates merged over CI's
Linux, Windows and macOS reports, each frontend crate measured on its own
platform, rounded down to one decimal. `coverage-badge.py` counts the lcov
`DA` records: a line once when any report instruments it, and as covered when
any report ran it. cargo-llvm-cov's own line summary counts more lines per
file, so for a single report it reads lower than the badge. CI enforces no
coverage floor.

## Archives

The portable archives, setups, Linux packages and disk images of every target
are written to `dist/`, which no build step deletes. Packaging runs on Linux
x86_64 with the tools `scripts/install-package-tools.sh DIR` installs, named
by `QCONVOY_PKGTOOLS=DIR` (`/opt/pkgtools` in the build image): nfpm,
makensis 3.09 unpacked from Ubuntu's `nsis` packages with `dpkg-deb`,
rcodesign, a Temurin JDK, jsvg and commonmark-java, each pinned by version and
SHA-256 in `scripts/tools.env`.

```sh
scripts/install-cross.sh ~/qconvoy-cross             # zig, MSVC CRT and SDK, GTK 4 link libraries
scripts/install-package-tools.sh ~/qconvoy-pkgtools
export QCONVOY_CROSS=~/qconvoy-cross QCONVOY_PKGTOOLS=~/qconvoy-pkgtools
scripts/build.sh linux-x86_64 out/linux-x86_64     # the three release programs of one target
scripts/package.sh linux-x86_64                    # builds, then writes the target's packages
scripts/package.sh macos-aarch64 bin/qconvoy-bin-macos-aarch64
scripts/sbom.sh
```

| Target | Built on | Writes |
|---|---|---|
| `linux-x86_64`, `linux-aarch64` | Linux x86_64 | `qconvoy-<version>-linux-<arch>-portable.tar.gz`, `.deb`, `.rpm` |
| `windows-x86_64`, `windows-aarch64` | Linux x86_64 (or Windows) | `qconvoy-<version>-windows-<arch>-portable.zip`, `-setup.exe` |
| `macos-x86_64`, `macos-aarch64` | macOS (`build.sh`), then Linux (`package.sh`) | `qconvoy-<version>-macos-<arch>.dmg`, the CLI in `QConvoy Send.app/Contents/MacOS` |

- `scripts/build.sh TARGET OUT` builds `qconvoy`, `qconvoy-send` and
  `qconvoy-receive` in release mode into `OUT`.
- `scripts/package.sh TARGET [BIN]` packages the programs in `BIN`, or
  without it runs `build.sh` first. A macOS target builds only on macOS and
  packages only on Linux, so it takes `BIN`: the folder a macOS `build.sh`
  wrote, or the `qconvoy-bin-<target>` artifact of a CI `build` job.
- `scripts/sbom.sh` writes `dist/qconvoy-<version>-sbom.cdx.json`
  ([packaging](../packaging/README.md#release-artifacts)) with
  cargo-cyclonedx from `scripts/install-tools.sh`, Python 3, and `ar` and
  `readelf` from binutils.
- `<version>` comes from `scripts/version.sh`: `QCONVOY_VERSION`, which CI's
  `build`, `package` and `release` jobs set to the tag without its `v` on a
  `v*` tag, else the workspace version plus `+<short commit>`
  (`0.1.1-dev+efcb5f4`). `build.sh` builds it into the programs, which print
  it in `qconvoy --version` and About; a plain `cargo build` prints the
  workspace version.
- `scripts/icons.sh` renders the committed `.ico` and `.icns` files in
  `packaging/icons/` from the SVGs in `assets/icons/app/` with ImageMagick 6
  (`convert`) and Python 3 with Pillow; the build reads the committed files.

What each package holds is in [packaging](../packaging/README.md).

| Program | C code | Link |
|---|---|---|
| Linux CLI | `zig cc` with zig's musl headers (blake3) | `rust-lld` against the Rust toolchain's musl, static |
| Linux desktop programs | `zig cc` for glibc 2.35 | zig against glibc 2.35 and the GTK 4 libraries of `scripts/gtk-sysroot.txt`, no `pkg-config` |
| Windows programs | zig's clang as clang-cl, CRT and SDK headers from xwin | `rust-lld` against the CRT and SDK from xwin, `+crt-static` |

`+crt-static` links the C runtime into the Windows programs, so they need no
Visual C++ Redistributable. The Linux desktop programs run on glibc 2.35 or
later with the host's GTK 4; the build host's GTK takes no part. How each
format is made reproducible is in
[packaging](../packaging/README.md#reproducible-output); checking a build
against a CI run's hashes is in [ci.md](ci.md#rebuild-and-compare).

### Cross toolchain

`build.sh` builds the Linux and Windows targets on Linux x86_64 with the cross
toolchain that `scripts/install-cross.sh DIR` installs, read from
`QCONVOY_CROSS=DIR` (`/opt/cross` in the build image) through the wrappers in
`scripts/cross/`. Neither `QCONVOY_CROSS` nor the repository path may hold a
space. On a Windows host `build.sh` uses the native MSVC tools instead.

| Part | Folder | Source and check |
|---|---|---|
| zig | `DIR/zig` | Pinned by SHA-256 in `scripts/tools.env` |
| MSVC CRT and Windows SDK, x86_64 and aarch64 | `DIR/xwin` | xwin, pinned with the Visual Studio channel manifest and the package manifest it names; xwin checks each package against that manifest's SHA-256 |
| GTK 4 link libraries, x86_64 and aarch64 | `DIR/gtk/<arch>` | The Debian trixie packages `scripts/gtk-sysroot.txt` lists, each SHA-256 checked, from `snapshot.debian.org` at the date `GTK_SNAPSHOT_URL` names |

Fetching the CRT and SDK accepts the Microsoft license at
<https://go.microsoft.com/fwlink/?LinkId=2086102> (`xwin --accept-license`).

`aws-lc-sys`, the update check's TLS crypto in the desktop programs, compiles
AWS-LC with the `cc` crate through these compilers and takes its pregenerated
bindings for all six targets, so it needs no CMake, bindgen or libclang.
`build.sh` keeps its output reproducible and self-contained:

- On `x86_64-pc-windows-msvc` aws-lc-sys assembles with a host `nasm` when
  one runs, whose objects depend on its version and carry a timestamp.
  `build.sh` puts `scripts/cross/aws-lc/` first on `PATH`, whose `nasm`
  fails, so the prebuilt NASM objects aws-lc-sys ships are linked.
- aws-lc-sys maps its source path out of `__FILE__` for gcc and clang but not
  clang-cl, so for the Windows targets `build.sh` passes `-ffile-prefix-map`
  for the Cargo home and target directory through `CFLAGS_<triple>`.
- aws-lc-sys compiles jitterentropy at `-O0`, where `zig cc` adds UBSan
  checks and links zig's UBSan runtime. For the Linux desktop programs
  `build.sh` passes `-fno-sanitize=undefined` through `CFLAGS_<triple>`, and
  fails if either binary still contains UBSan's message text.
- `AWS_LC_SYS_USE_SYSTEM=0`: an AWS-LC that `OPENSSL_DIR` or `pkg-config`
  names is never linked.

## Container build

A host with Docker as the only requirement builds in the image
`docker/Dockerfile` defines; `compose.yaml` holds its mounts and caches.
`container.sh` also runs under Podman with compose support:
`QCONVOY_CONTAINER_ENGINE` names `docker` or `podman`, by default whichever is
on `PATH`.

| Command | Runs |
|---|---|
| `scripts/container.sh gate` | `scripts/check.sh` |
| `scripts/container.sh slow` | `scripts/slow-tests.sh` |
| `scripts/container.sh repeat` | `scripts/repeat-test.sh` |
| `scripts/container.sh gui` | `scripts/repeat-gui.sh` |
| `scripts/container.sh fuzz` | `scripts/fuzz.sh` |
| `scripts/container.sh coverage` | `scripts/coverage.sh`, report in `dist/lcov.info` |
| `scripts/container.sh shots` | `scripts/screenshots.sh`, images in `docs/images` |
| `scripts/container.sh build` | `scripts/build-in-container.sh`: the unsigned Linux and Windows packages and the SBOM into `dist/`, as CI's `package` job writes them; a macOS target too when `bin/qconvoy-bin-<target>` holds its binaries |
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
- In a linked worktree, whose `.git` file names a directory outside the bind
  mount, both scripts mount the repository's git directory read-only at
  `/git` and set `GIT_DIR` and `GIT_WORK_TREE`, so `git ls-files` in
  `check.sh` reads the worktree.
- `QCONVOY_CONTAINER_DRYRUN=1` prints the output directory, that hash and the
  `docker compose` lines, and runs nothing.
- On Linux the container runs as the calling user, so files in `dist/` belong
  to that user. `container.sh` first runs `chmod -R a+rwX` as root on the
  three cache volumes, so a volume that a root run or an older image left
  root-owned stays writable. `container.bat` runs the container as root, and
  Docker Desktop maps the ownership of files in the bind mounts.

## Screenshots

`scripts/screenshots.sh` writes the README's light and dark screenshots and
the user guide's images under Xvfb from generated mock files (Linux);
`scripts/container.sh shots` runs it in the build image, which wrote the
committed images.

- The `shots` test of `qconvoy-gtk` draws them, and does nothing without
  `QCONVOY_SCREENSHOTS`. QConvoy Send sends the mock files with a fixed mock
  key to QConvoy Receive on `127.0.0.1`: three land, and two hold their
  sessions open at a fixed byte count.
- Landing times, the sender's port and the caret are fixed and the XDG
  directories point into the run's temp directory, so repeated runs on one
  host write identical files (verified, three runs). The host's GTK, fonts and
  SVG loader decide the pixels; without the loader (`librsvg2-common`) the
  buttons draw no icons.
- `scripts/screenshots.sh installer [<run-id>]` runs separately: it needs `gh`
  and network, and copies the user guide's Windows setup pages from the
  `installer-screenshots-windows-x86_64` artifact of a CI run, by default the
  latest successful one on `main`.
- With `QCONVOY_SHOTS` naming a directory, the Win32 and AppKit display tests
  write images of both programs' windows and dialogs there. The Windows and
  macOS `test` jobs set it and upload the images as `layout-shots-<runner>`.

| Frontend | Case | Writes |
|---|---|---|
| Win32 | `shot_cases.rs`, the layout case | A BMP of each window and dialog, in Light and Dark at 100% and 150% zoom, to `$QCONVOY_SHOTS` |
| AppKit | `shot_cases.rs` | A PNG of each window and dialog, in Light and Dark, to `$QCONVOY_SHOTS/macos` |
