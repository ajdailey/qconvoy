#!/usr/bin/env bash
# cc for aarch64-unknown-linux-musl: zig cc with its bundled musl headers.
# Drops the --target the cc crate passes, a triple zig does not parse.
set -euo pipefail
cross=${QCONVOY_CROSS:?set QCONVOY_CROSS to the scripts/install-cross.sh directory}
args=()
for arg in "$@"; do
    [[ "$arg" == --target=* ]] || args+=("$arg")
done
exec "$cross/zig/zig" cc -target aarch64-linux-musl ${args[@]+"${args[@]}"}
