#!/usr/bin/env bash
# Builds the qconvoy CLI for TARGET in release mode and writes its portable
# archive to dist/: qconvoy-<version>-<os>-<arch>-portable.tar.gz for Linux,
# .zip for Windows and macOS, holding qconvoy/ with the binary, portable.txt,
# LICENSE, NOTICE and THIRD-PARTY.txt; <version> from scripts/version.sh.
# Linux x86_64 builds the Linux and Windows targets, aarch64 musl and Windows
# through the cross toolchain in QCONVOY_CROSS (scripts/install-cross.sh);
# macOS builds on macOS.
# A Windows target also builds the desktop programs into
# dist-preview/<os>-<arch>/, unsigned and outside every archive, for manual
# checks until packaging ships them.
set -euo pipefail
cd "$(dirname "$0")/.."
umask 022
[[ $# -eq 1 ]] || {
    echo "usage: package.sh TARGET" >&2
    exit 2
}
triple=$1
case "$triple" in
x86_64-unknown-linux-musl) name=linux-x86_64 ext=tar.gz ;;
aarch64-unknown-linux-musl) name=linux-aarch64 ext=tar.gz ;;
x86_64-pc-windows-msvc) name=windows-x86_64 ext=zip ;;
aarch64-pc-windows-msvc) name=windows-aarch64 ext=zip ;;
x86_64-apple-darwin) name=macos-x86_64 ext=zip ;;
aarch64-apple-darwin) name=macos-aarch64 ext=zip ;;
*)
    echo "package: unknown target $triple" >&2
    exit 2
    ;;
esac

version=$(scripts/version.sh)
# Entry times: the commit's, else archive.py's 1980-01-01.
if [[ -z "${SOURCE_DATE_EPOCH:-}" ]] && epoch=$(git log -1 --format=%ct 2>/dev/null); then
    export SOURCE_DATE_EPOCH=$epoch
fi

python=
for candidate in python3 python; do
    # Rejects the Windows Store alias, which runs nothing.
    if "$candidate" -c 'import zipfile' >/dev/null 2>&1; then
        python=$candidate
        break
    fi
done
[[ -n "$python" ]] || {
    echo "package: no python3 or python on PATH" >&2
    exit 1
}

env_triple=$(printf '%s' "$triple" | tr 'a-z-' 'A-Z_')
host=$(rustc -vV | sed -n 's/^host: //p')
cross() {
    [[ -n "${QCONVOY_CROSS:-}" && -x "$QCONVOY_CROSS/zig/zig" ]] || {
        echo "package: $triple needs the cross toolchain; run scripts/install-cross.sh DIR and set QCONVOY_CROSS=DIR" >&2
        exit 1
    }
    # The cc crate splits CC on spaces, and Cargo splits RUSTFLAGS.
    [[ "$QCONVOY_CROSS$PWD" != *' '* ]] || {
        echo "package: neither QCONVOY_CROSS nor the repository path may contain a space" >&2
        exit 1
    }
    export "CC_${triple//-/_}=$PWD/scripts/cross/$1" "AR_${triple//-/_}=$PWD/scripts/cross/$2"
    # rust-lld ships with the toolchain.
    export "CARGO_TARGET_${env_triple}_LINKER=rust-lld"
}
case "$triple" in
# blake3's C and assembly; static linking is the musl target's default.
x86_64-unknown-linux-musl) export "CC_${triple//-/_}=musl-gcc" ;;
aarch64-unknown-linux-musl)
    if [[ "$host" == aarch64-*-linux-* ]]; then
        export "CC_${triple//-/_}=musl-gcc"
    else
        cross musl-cc.sh musl-ar.sh
    fi
    ;;
*-windows-msvc)
    # The static C runtime: no Visual C++ Redistributable on the host.
    flags='-C target-feature=+crt-static'
    if [[ "$host" != *-windows-* ]]; then
        cross clang-cl.sh lib.sh
        # ring (desktop programs) runs `clang` by name for aarch64.
        export PATH="$PWD/scripts/cross/ring:$PATH"
        arch=${triple%%-*}
        x=$QCONVOY_CROSS/xwin
        # No PDB, whose GUID differs from build to build, and /Brepro: a
        # content hash in place of the link timestamp, so a rebuild is
        # byte-identical.
        flags+=" -C link-arg=/DEBUG:NONE -C link-arg=/Brepro -L native=$x/crt/lib/$arch"
        flags+=" -L native=$x/sdk/lib/um/$arch -L native=$x/sdk/lib/ucrt/$arch"
    fi
    export "CARGO_TARGET_${env_triple}_RUSTFLAGS=$flags"
    ;;
esac
# The image's toolchain is read-only and has its targets installed.
rustup target list --installed | grep -qx "$triple" || rustup target add "$triple"
cargo build --release --locked -p qconvoy-cli --target "$triple"
if [[ "$triple" == *-windows-* ]]; then
    cargo build --release --locked -p qconvoy-gui --target "$triple"
    mkdir -p "dist-preview/$name"
    for b in qconvoy-send qconvoy-receive; do
        install -m 755 "${CARGO_TARGET_DIR:-target}/$triple/release/$b.exe" "dist-preview/$name/"
    done
fi

target_dir=${CARGO_TARGET_DIR:-target}
bin=qconvoy
[[ "$triple" != *-windows-* ]] || bin=qconvoy.exe
stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT
mkdir "$stage/qconvoy"
install -m 755 "$target_dir/$triple/release/$bin" "$stage/qconvoy/$bin"
install -m 644 LICENSE NOTICE THIRD-PARTY.txt "$stage/qconvoy/"
text='While this file is here, QConvoy keeps its settings, logs and outbox in this folder.'
if [[ "$triple" == *-windows-* ]]; then
    printf '%s\r\n' "$text" >"$stage/qconvoy/portable.txt"
else
    printf '%s\n' "$text" >"$stage/qconvoy/portable.txt"
fi
chmod 644 "$stage/qconvoy/portable.txt"

mkdir -p dist
out="dist/qconvoy-${version}-${name}-portable.${ext}"
"$python" scripts/archive.py "$out" "$stage/qconvoy"
echo "$out"
