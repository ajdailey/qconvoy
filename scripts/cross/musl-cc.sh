#!/usr/bin/env bash
# cc for <QCONVOY_LINUX_ARCH>-unknown-linux-musl (x86_64 or aarch64): zig cc
# with its bundled musl headers, the same compiler on every build host.
# Drops the --target the cc crate passes, a triple zig does not parse.
set -euo pipefail
cross=${QCONVOY_CROSS:?set QCONVOY_CROSS to the scripts/install-cross.sh directory}
arch=${QCONVOY_LINUX_ARCH:?set QCONVOY_LINUX_ARCH to x86_64 or aarch64}
args=()
for arg in "$@"; do
    [[ "$arg" == --target=* ]] || args+=("$arg")
done
exec "$cross/zig/zig" cc -target "$arch-linux-musl" ${args[@]+"${args[@]}"}
