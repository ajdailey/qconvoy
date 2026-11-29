#!/usr/bin/env bash
# lib.exe for the *-pc-windows-msvc targets: zig's llvm-lib.
set -euo pipefail
cross=${QCONVOY_CROSS:?set QCONVOY_CROSS to the scripts/install-cross.sh directory}
exec "$cross/zig/zig" lib "$@"
