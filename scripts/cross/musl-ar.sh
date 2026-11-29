#!/usr/bin/env bash
# ar for aarch64-unknown-linux-musl: zig's llvm-ar.
set -euo pipefail
cross=${QCONVOY_CROSS:?set QCONVOY_CROSS to the scripts/install-cross.sh directory}
exec "$cross/zig/zig" ar "$@"
