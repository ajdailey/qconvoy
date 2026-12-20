#!/usr/bin/env bash
# Writes the CycloneDX SBOM of every shipped program to
# dist/qconvoy-<version>-sbom.cdx.json, <version> from scripts/version.sh:
# cargo-cyclonedx's SBOMs of qconvoy-cli and qconvoy-gui, each crate with
# every normal dependency on any target, merged by scripts/sbom.py with the
# C runtimes, zig's runtime and NSIS, then checked for each program's stack.
# Adds the musl targets when missing, as build.sh does, to read the musl
# version.
set -euo pipefail
cd "$(dirname "$0")/.."
umask 022

fail() {
    echo "sbom: $1" >&2
    exit 1
}
command -v cargo-cyclonedx >/dev/null \
    || fail "cargo-cyclonedx not found; run scripts/install-tools.sh DIR"
# shellcheck source=tools.env
. scripts/tools.env
version=$(scripts/version.sh)
# cargo-cyclonedx's timestamp: the commit's, else 1980-01-01.
if [[ -z "${SOURCE_DATE_EPOCH:-}" ]]; then
    SOURCE_DATE_EPOCH=$(git log -1 --format=%ct 2>/dev/null) || SOURCE_DATE_EPOCH=315532800
fi
export SOURCE_DATE_EPOCH

# cargo-cyclonedx writes one file beside each crate's Cargo.toml.
name=qconvoy-sbom-tmp
work=$(mktemp -d)
trap 'rm -rf "$work"; rm -f crates/*/"$name.json"' EXIT
for crate in qconvoy-cli qconvoy-gui; do
    cargo cyclonedx --manifest-path "crates/$crate/Cargo.toml" --format json \
        --spec-version 1.6 --target all --no-build-deps --override-filename "$name"
    mv "crates/$crate/$name.json" "$work/$crate.json"
done

# The static musl in the Rust toolchain's self-contained libc.a.
musl=
for triple in x86_64-unknown-linux-musl aarch64-unknown-linux-musl; do
    rustup target list --installed | grep -qx "$triple" || rustup target add "$triple"
    lib=$(rustc --print sysroot)/lib/rustlib/$triple/lib/self-contained/libc.a
    ar p "$lib" version.lo >"$work/version.o"
    v=$(readelf -p .rodata.__libc_version "$work/version.o" | sed -n 's/^ *\[ *0\] *//p')
    [[ "$v" =~ ^[0-9]+(\.[0-9]+)+$ ]] || fail "no musl version in the $triple libc.a"
    [[ -z "$musl" || "$musl" == "$v" ]] || fail "musl $musl and $v in one toolchain"
    musl=$v
done
# The glibc version gnu-cc.sh targets.
glibc=$(sed -n 's/.*-linux-gnu\.\([0-9][0-9.]*[0-9]\)".*/\1/p' scripts/cross/gnu-cc.sh)
[[ -n "$glibc" ]] || fail "no glibc version in scripts/cross/gnu-cc.sh"
nsis=${NSIS_DEB#nsis_}
nsis=${nsis%%-*}

out=dist/qconvoy-${version}-sbom.cdx.json
mkdir -p dist
python3 -I scripts/sbom.py merge "$version" "$PWD" \
    "$work/qconvoy-cli.json" "$work/qconvoy-gui.json" \
    "$out" "musl=$musl" "glibc=$glibc" "msvc-crt=$XWIN_CRT_VERSION" \
    "ucrt=$XWIN_SDK_VERSION" "nsis=$nsis" "zig=$ZIG_VERSION"
python3 -I scripts/sbom.py check "$out"
echo "$out"
