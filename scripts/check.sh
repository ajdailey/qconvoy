#!/usr/bin/env bash
# The gate CI runs: format, lints, Semgrep rules, dependency policy,
# THIRD-PARTY.txt against Cargo.lock, the setup file list, toolkit-free core,
# tests (the GTK display tests under Xvfb).
set -euo pipefail
cd "$(dirname "$0")/.."
umask 022

fail() {
    echo "check: $1" >&2
    exit 1
}

# A missing tool fails the gate rather than skipping its check.
for tool in taplo shfmt yamlfmt semgrep cargo-deny cargo-about python3; do
    command -v "$tool" >/dev/null \
        || fail "$tool not found; install the pinned tools with scripts/install-tools.sh DIR"
done
# shellcheck source=tools.env
. scripts/tools.env
# No metrics and no version check: the scan makes no network connection.
export SEMGREP_ENABLE_VERSION_CHECK=0 SEMGREP_SEND_METRICS=off
# pinned VERSION COMMAND...: fails unless COMMAND prints VERSION as a word, so
# a tool on PATH from another install cannot stand in for the pinned one.
pinned() {
    local want=$1 out
    shift
    out=$("$@" 2>&1) || fail "$1 failed: $out"
    [[ " ${out//[v()]/ } " == *" $want "* ]] \
        || fail "$1 is not ${want} ($out); run scripts/install-tools.sh DIR"
}
pinned "$TAPLO_VERSION" taplo --version
pinned "$SHFMT_VERSION" shfmt --version
pinned "$YAMLFMT_VERSION" yamlfmt --version
pinned "$CARGO_DENY_VERSION" cargo-deny --version
pinned "$CARGO_ABOUT_VERSION" cargo-about --version
pinned "$SEMGREP_VERSION" semgrep --version --metrics=off

cargo fmt --all --check
rustfmt --check --edition 2024 fuzz/fuzz_targets/*.rs
git ls-files -z '*.toml' | xargs -0 taplo fmt --check \
    || fail "TOML not formatted; run taplo fmt"
git ls-files -z '*.sh' | xargs -0 shfmt -d \
    || fail "shell scripts not formatted; run shfmt -w scripts"
git ls-files -z '.github/workflows/*.yml' compose.yaml | xargs -0 yamlfmt -lint \
    || fail "YAML not formatted; run yamlfmt .github/workflows compose.yaml"
cargo clippy --workspace --all-targets --all-features -- -D warnings
# From inside .semgrep/: a hidden directory given as the target is skipped,
# and the run then reports no tests and exits 0.
tested=$(cd .semgrep && semgrep --test --metrics=off --quiet . 2>&1) \
    || fail "a Semgrep rule fails its test cases in .semgrep/: $tested"
[[ "$tested" != *"No unit tests found"* ]] || fail "semgrep --test found no test cases"
semgrep scan --metrics=off --config .semgrep --error --quiet crates fuzz \
    || fail "Semgrep project rules found a violation"
cargo deny check
scripts/third-party.sh --check
python3 -I scripts/nsis-files-test.py 2>&1 || fail "the setup's uninstall list does not match its install list"
scripts/check-mvc.sh
scripts/test.sh
