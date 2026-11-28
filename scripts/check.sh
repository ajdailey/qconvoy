#!/usr/bin/env bash
# The gate CI runs: format, lints, dependency policy, toolkit-free core, tests.
set -euo pipefail
cd "$(dirname "$0")/.."
umask 022

fail() {
    echo "check: $1" >&2
    exit 1
}

# A missing formatter fails the gate rather than skipping its check.
for tool in taplo:tamasfe/taplo shfmt:mvdan/sh yamlfmt:google/yamlfmt; do
    command -v "${tool%%:*}" >/dev/null \
        || fail "${tool%%:*} not found; install it from https://github.com/${tool#*:}/releases"
done

cargo fmt --all --check
git ls-files -z '*.toml' | xargs -0 taplo fmt --check \
    || fail "TOML not formatted; run taplo fmt"
git ls-files -z '*.sh' | xargs -0 shfmt -d \
    || fail "shell scripts not formatted; run shfmt -w scripts"
git ls-files -z '.github/workflows/*.yml' compose.yaml | xargs -0 yamlfmt -lint \
    || fail "YAML not formatted; run yamlfmt .github/workflows compose.yaml"
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo deny check
scripts/check-mvc.sh
cargo test --workspace
