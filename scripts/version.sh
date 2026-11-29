#!/usr/bin/env bash
# Prints the version that archive and SBOM names carry: $QCONVOY_VERSION when
# set, else the workspace version plus +<short commit>. Fails on a value that
# is not a plain version, since it names files.
set -euo pipefail
cd "$(dirname "$0")/.."
version=${QCONVOY_VERSION:-}
if [[ -z "$version" ]]; then
    # A tree git cannot read gives +unknown.
    commit=$(git rev-parse --short=7 HEAD 2>/dev/null) || commit=unknown
    version="$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml)+$commit"
fi
[[ "$version" =~ ^[0-9][0-9A-Za-z.+-]*$ ]] || {
    echo "version: '$version' is not a version" >&2
    exit 2
}
printf '%s\n' "$version"
