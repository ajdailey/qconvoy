#!/usr/bin/env bash
# The gate CI runs: format, lints, dependency policy, toolkit-free core, tests.
set -euo pipefail
cd "$(dirname "$0")/.."
umask 022

cargo fmt --all --check
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo deny check
scripts/check-mvc.sh
cargo test --workspace
