#!/usr/bin/env bash
# Installs the fuzz job's nightly toolchain, FUZZ_NIGHTLY in scripts/tools.env,
# through rustup once its channel manifest matches the pinned SHA-256. rustup
# checks every component against the hashes in that manifest.
set -euo pipefail
# shellcheck source=tools.env
. "$(dirname "$0")/tools.env"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
curl -sSfL --retry 5 --retry-all-errors --retry-delay 10 -o "$tmp/manifest.toml" \
    "https://static.rust-lang.org/dist/${FUZZ_NIGHTLY#nightly-}/channel-rust-nightly.toml"
echo "${FUZZ_NIGHTLY_MANIFEST_SHA256}  $tmp/manifest.toml" | sha256sum -c --quiet -
rustup toolchain install "$FUZZ_NIGHTLY" --profile minimal --no-self-update
