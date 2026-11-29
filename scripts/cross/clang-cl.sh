#!/usr/bin/env bash
# clang-cl for the *-pc-windows-msvc targets: zig's clang in cl mode with zig's
# compiler headers and the CRT and SDK headers that scripts/install-cross.sh
# installs in QCONVOY_CROSS. /Brepro leaves the timestamp out of each object.
set -euo pipefail
cross=${QCONVOY_CROSS:?set QCONVOY_CROSS to the scripts/install-cross.sh directory}
x=$cross/xwin
exec "$cross/zig/zig" clang --driver-mode=cl -resource-dir "$cross/zig/lib" /Brepro \
    -imsvc "$x/crt/include" -imsvc "$x/sdk/include/ucrt" \
    -imsvc "$x/sdk/include/um" -imsvc "$x/sdk/include/shared" "$@"
