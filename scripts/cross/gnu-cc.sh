#!/usr/bin/env bash
# cc and linker for the Linux desktop programs: zig cc for QCONVOY_LINUX_ARCH
# (x86_64 or aarch64) against glibc 2.35, so the programs run on any glibc
# from 2.35. The GTK libraries in the link come from QCONVOY_CROSS/gtk, whose
# own dependencies are not in it, so their undefined symbols are allowed.
# Drops the --target the cc crate passes, a triple zig does not parse;
# -Wl,-O1, which zig's lld rejects as deprecated; and the aarch64
# -Wl,--fix-cortex-a53-843419 rustc passes, which zig cc rejects and has no
# way to forward, so the aarch64 desktop programs link without that erratum fix.
set -euo pipefail
cross=${QCONVOY_CROSS:?set QCONVOY_CROSS to the scripts/install-cross.sh directory}
arch=${QCONVOY_LINUX_ARCH:?set QCONVOY_LINUX_ARCH to x86_64 or aarch64}
args=()
for arg in "$@"; do
    case "$arg" in
    --target=* | -Wl,-O1 | -Wl,--fix-cortex-a53-843419) ;;
    *) args+=("$arg") ;;
    esac
done
exec "$cross/zig/zig" cc -target "$arch-linux-gnu.2.35" -Wl,--allow-shlib-undefined \
    ${args[@]+"${args[@]}"}
