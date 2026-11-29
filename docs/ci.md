# Continuous integration

`.github/workflows/ci.yml` runs on every push to `main`, every pull request and
every pushed `v*` tag, with the toolchain `rust-toolchain.toml` pins. A newer
run of the same event on the same ref cancels the running one. Actions are pinned by commit SHA,
and every checkout sets `persist-credentials: false`. Every pinned tool is
downloaded with `curl --retry 5 --retry-all-errors --retry-delay 10` and
checked against a pinned SHA-256, from `scripts/tools.env` unless the workflow
pins it.

```text
gate --------------------------+
fuzz --------------------------+
test x5 -----------------------+------> release          v* tag
package x6 --> run-archive x3 -+------> continuous       push to main
coverage x3 --------------------------> coverage-badge   push to main
```

| Job | Runners | Does |
|---|---|---|
| `gate` | `ubuntu-latest` | Installs the pinned tools with `install-tools.sh` and the GTK 4 headers, `pkg-config` and Xvfb with `install-gtk-deps.sh`, runs `scripts/check.sh` and `scripts/slow-tests.sh`, then `check-container-args.ps1`: under `QCONVOY_CONTAINER_DRYRUN=1`, `container.sh` must print the expected image-input hash, cache `chmod` line and `docker compose run` line for each command |
| `fuzz` | `ubuntu-latest` | `scripts/fuzz.sh 60` on the pinned nightly; a crash uploads `fuzz/regressions` as `fuzz-regressions` |
| `test` | `windows-latest`, `windows-11-arm`, `macos-latest`, `macos-15-intel`, `ubuntu-24.04-arm` | Clippy, `scripts/test.sh` and `slow-tests.sh` natively; `ubuntu-24.04-arm` first runs `install-gtk-deps.sh`, and `test.sh` runs the tests under `xvfb-run` there; Windows runners also run `check-container-args.ps1`, where `container.bat` must print the same hash and run lines, and PowerShell and `cmd /c` runs must exit without pausing while a double-click run pauses |
| `coverage` | `ubuntu-24.04`, `windows-2025`, `macos-15` | `scripts/coverage.sh`: `cargo test --workspace` under cargo-llvm-cov, on Linux inside `xvfb-run` after `install-gtk-deps.sh`; uploads the lcov report as `coverage-linux-x86_64`, `coverage-windows-x86_64` and `coverage-macos-aarch64` |
| `coverage-badge` | `ubuntu-24.04` | Pushes to `main` only, after the three `coverage` jobs pass: `publish-badge.sh` runs `scripts/coverage-badge.py` over the three reports and commits `coverage.svg` as the only file on the `badges` branch, creating it as an orphan when missing; it skips a commit older than the one the branch measured unless it is the `main` head |
| `package` | `ubuntu-24.04`, `macos-15-intel`, `macos-15` | `scripts/package.sh <target>`, the Linux and Windows targets on `ubuntu-24.04` (`linux-aarch64` and both Windows targets after `scripts/install-cross.sh`), macOS on its own runner; `linux-x86_64` adds `scripts/sbom.sh`. Uploads `qconvoy-<os>-<arch>`, kept 90 days for a tag and 14 otherwise |
| `run-archive` | `ubuntu-24.04-arm`, `windows-2025`, `windows-11-arm` | After every `package` job passes: unpacks the `linux-aarch64`, `windows-x86_64` and `windows-aarch64` archives on their own platform and fails unless `qconvoy --version` prints a version |
| `release` | `ubuntu-24.04` | Pushed `v*` tags only, after `gate`, `fuzz` and every `test`, `package` and `run-archive` job pass: fails unless the tag is `v` plus the workspace version, optionally followed by `-rc<N>`, writes `SHA256SUMS` over the six archives, and creates a draft GitHub Release, marked pre-release when the tag has a suffix (`v0.1.0-rc1`) |
| `continuous` | `ubuntu-24.04` | Pushes to `main` only, after the same jobs pass: writes `SHA256SUMS` and runs `publish-continuous.sh`, which replaces the `continuous` pre-release with the archives, the SBOM and `SHA256SUMS` and moves the `continuous` tag to the commit |
| `analyze` (`codeql.yml`) | `ubuntu-24.04`, one job per language | CodeQL code scanning of `rust` and `actions`; skipped while the repository is private ([Code scanning](#code-scanning)) |

Only `coverage-badge`, `release` and `continuous` have `contents: write`, and
they run only on a push to `main` or a `v*` tag.

## Repeating the multi-GB test

A manual run (`workflow_dispatch`) takes `multi_gb_runs` (default 1), which
the `Slow tests` step of `gate` and every `test` runner passes to
`scripts/slow-tests.sh` as `QCONVOY_MULTI_GB_RUNS`. The script runs the
multi-GB test up to that many times, stops at the first failure and prints the
pass count; it rejects anything but a whole number from 1 to 9999. A manual
run publishes nothing, and its concurrency group is separate from the push
runs on the same ref:

```sh
gh workflow run ci.yml -R ajdailey/qconvoy --ref main -f multi_gb_runs=20
```

What the test logs is in
[crates/qconvoy-core/README.md](../crates/qconvoy-core/README.md#testing).

## Coverage

The badge is the line coverage of the shipped crates (`qconvoy-proto`,
`qconvoy-core`, `qconvoy-sys`, `qconvoy-app`, `qconvoy-cli`, and on Linux
`qconvoy-gtk`, whose display tests run under Xvfb) merged over the Linux,
Windows and macOS reports, rounded down to one decimal. `coverage-badge.py` counts a
source line once when any report instruments it, and as covered when any
report ran it, so a platform module counts on the host that compiles it.
`coverage.sh` leaves out test files and `tests/` directories, the test-only
modules (`testutil.rs`, `testdir.rs`, `testkit.rs`, `fuzzing.rs`,
`loopback.rs`) and the vector generator (`qconvoy-proto/src/vectors/`);
inline `#[cfg(test)]` modules stay in. The `fuzz/` crate is outside the
workspace and is not measured. CI enforces no coverage floor.

The badge counts the lcov `DA` records. cargo-llvm-cov's own line summary
counts more lines per file, so for a single report it reads lower than the
badge.

## Archives

`scripts/package.sh <target>` builds `qconvoy` in release mode and writes
one archive to `dist/`:

| Target | Runner | Archive |
|---|---|---|
| `x86_64-unknown-linux-musl` | `ubuntu-24.04` | `qconvoy-<version>-linux-x86_64-portable.tar.gz` |
| `aarch64-unknown-linux-musl` | `ubuntu-24.04` | `qconvoy-<version>-linux-aarch64-portable.tar.gz` |
| `x86_64-pc-windows-msvc` | `ubuntu-24.04` | `qconvoy-<version>-windows-x86_64-portable.zip` |
| `aarch64-pc-windows-msvc` | `ubuntu-24.04` | `qconvoy-<version>-windows-aarch64-portable.zip` |
| `x86_64-apple-darwin` | `macos-15-intel` | `qconvoy-<version>-macos-x86_64-portable.zip` |
| `aarch64-apple-darwin` | `macos-15` | `qconvoy-<version>-macos-aarch64-portable.zip` |

Each holds `qconvoy/` with the CLI binary, `portable.txt` (CRLF on Windows),
`LICENSE` and `NOTICE`; `portable.txt` puts the binary in portable mode.
`scripts/container.sh build` writes the four Linux and Windows archives. No
archive holds a desktop program yet.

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

`scripts/install-cross.sh DIR` installs zig in `DIR/zig` and the MSVC CRT and
Windows SDK for x86_64 and aarch64 in `DIR/xwin`, 1.5 GB in all;
`package.sh` reads it from `QCONVOY_CROSS=DIR` (`/opt/cross` in the build
image) through the wrappers in `scripts/cross/`. `scripts/tools.env` pins zig,
xwin, the Visual Studio channel manifest and the package manifest it names by
SHA-256, and xwin checks every CRT and SDK package against the SHA-256 in that
package manifest. Fetching the CRT and SDK accepts the Microsoft license at
<https://go.microsoft.com/fwlink/?LinkId=2086102> (`xwin --accept-license`).
`package.sh` on a Windows host uses the native MSVC tools, and on an aarch64
Linux host `musl-gcc`; neither needs the cross toolchain.

`<version>` comes from `scripts/version.sh`: `QCONVOY_VERSION`, which the
`package` job sets to the tag without its `v` on a `v*` tag, else the
workspace version plus `+<short commit>` (`0.1.0+efcb5f4`). `qconvoy
--version` prints the workspace version only.

## Signing

Every archive, the `continuous` pre-release and a tag's draft release carry
unsigned Windows binaries. Authenticode signing of the Windows binaries on
`main` and `v*` tags is wired before the first tag.
`.github/workflows/sign-check.yml`, run by hand, builds `qconvoy.exe`, signs it
through Azure Artifact Signing and checks the signature on a Windows runner; it
publishes nothing.

## Releases

The draft Release carries the six archives, `SHA256SUMS` and
`qconvoy-<version>-sbom.cdx.json`, with GitHub's generated release notes. A
tag with a suffix (`v0.1.0-rc1`) drafts a pre-release, which never becomes the
repository's latest release.

The [`continuous`](https://github.com/ajdailey/qconvoy/releases/tag/continuous)
pre-release holds the build of the newest `main` commit whose CI run passed,
never marked Latest; its body names the commit, the run and the date.
Publishes run one at a time, and `publish-continuous.sh` skips a commit older
than the one `continuous` holds unless it is the `main` head (a force push), so
a re-run of an older run never replaces a newer build.

To release:

1. Set `version` in the root `Cargo.toml` `[workspace.package]` and commit.
2. Push an annotated tag on that commit. A release candidate adds `-rc<N>`
   (`v0.1.0-rc1`).

   ```sh
   git tag -a v<version> -m "QConvoy <version>" && git push origin v<version>
   ```

3. Review the draft on the repository's Releases page, then publish it there
   or with `gh release edit v<version> --draft=false`.

To fix a bad draft, delete the draft and the tag
(`gh release delete v<version> --cleanup-tag`) and tag again.

## Code scanning

`.github/workflows/codeql.yml` runs GitHub CodeQL on every push to `main`,
every pull request to `main`, weekly and on manual dispatch. Job `analyze` runs
once per language with `build-mode: none`, which compiles nothing: `rust`
extracts every workspace crate from source, so a platform module is scanned
without a build for its OS, and `actions` checks the workflows. `.github/codeql/codeql-config.yml`, passed
to `init` as `config-file`, selects the `security-extended` query suite and
skips the test-only files `coverage.sh` leaves out (see [Coverage](#coverage))
and the `fuzz/` crate. Alerts appear on the repository's Security tab under
Code scanning, for the ref the run analyzed.

The job condition `github.event.repository.private == false` skips `analyze`
while the repository is private, since code scanning of a private repository
needs a GitHub Advanced Security license; it runs from the first event after
the repository goes public. CodeQL analysis runs on GitHub-hosted runners and
uploads to GitHub, so `scripts/check.sh` and the container build have no
counterpart.

## Dependencies

- Dependabot (`.github/dependabot.yml`) opens one grouped version-update pull
  request a week per ecosystem: the workspace crates, `libfuzzer-sys` in
  `fuzz/`, the workflow actions and the build image's digest (Debian trixie
  only). The `fuzz/` entry is limited to `libfuzzer-sys` because the fuzz
  crate's other dependencies resolve from the root manifest, and an update
  there would edit it without the root `Cargo.lock`.
  Dependabot security updates are off. Tools pinned in `scripts/tools.env` are
  updated by hand.
- `scripts/sbom.sh` writes the CycloneDX 1.6 SBOM with cargo-cyclonedx: the
  workspace crates and every normal dependency for any target
  (`--target all`), build dependencies left out. One SBOM covers the six
  archives, so it also lists the dependencies of targets QConvoy does not
  ship, such as `wasip2`.
- `cargo deny check`, run by the gate, enforces `deny.toml` over the targets
  it lists: advisories, yanked crates, the permissive license list, and no
  registry or git source other than crates.io.
- `Cargo.lock` is committed; `package`, `coverage` and the slow tests build
  with `--locked`.
