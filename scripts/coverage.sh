#!/usr/bin/env bash
# Runs `cargo test --workspace` under cargo-llvm-cov (on Linux inside
# xvfb-run), writes an lcov report to
# FILE (default target/coverage/lcov.info) and prints the line summary. The
# report covers the shipped crates' sources: test files and directories,
# test-only modules and the vector generator are left out; inline
# #[cfg(test)] modules stay in.
set -euo pipefail
cd "$(dirname "$0")/.."
umask 022
out=${1:-target/coverage/lcov.info}

command -v cargo-llvm-cov >/dev/null || {
    echo "coverage: cargo-llvm-cov not found; run scripts/install-tools.sh DIR" >&2
    exit 1
}
# Either path separator: the Windows job reports backslash paths.
ignore='[/\\]tests[/\\]|[/\\]tests\.rs$|_tests\.rs$|[/\\](testutil|testdir|testkit|fuzzing)\.rs$|qconvoy-proto[/\\]src[/\\](loopback\.rs$|vectors[/\\])'

# The GTK display tests need an X server: on Linux the run is under xvfb-run,
# on a 1280x1024x24 screen as scripts/test.sh.
run=()
if [[ "$(uname -s)" == Linux ]]; then
    command -v xvfb-run >/dev/null || {
        echo "coverage: xvfb-run not found; run scripts/install-gtk-deps.sh" >&2
        exit 1
    }
    run=(env -u WAYLAND_DISPLAY xvfb-run -a -s "-screen 0 1280x1024x24")
fi

mkdir -p "$(dirname "$out")"
${run[@]+"${run[@]}"} cargo llvm-cov --workspace --locked --lcov --output-path "$out" --ignore-filename-regex "$ignore"
cargo llvm-cov report --summary-only --ignore-filename-regex "$ignore"
