#!/usr/bin/env bash
# Builds the qconvoy CLI for TARGET in release mode and writes its portable
# archive to dist/: qconvoy-<version>-<os>-<arch>-portable.tar.gz for Linux,
# .zip for Windows and macOS, holding qconvoy/ with the binary, portable.txt,
# LICENSE and NOTICE; <version> from scripts/version.sh. Run on the target's
# own OS.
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
case "$triple" in
# blake3's C and assembly; static linking is the musl target's default.
*-linux-musl) export "CC_${triple//-/_}=musl-gcc" ;;
# The static C runtime: no Visual C++ Redistributable on the host.
*-windows-msvc) export "CARGO_TARGET_${env_triple}_RUSTFLAGS=-C target-feature=+crt-static" ;;
esac
# The image's toolchain is read-only and has its targets installed.
rustup target list --installed | grep -qx "$triple" || rustup target add "$triple"
cargo build --release --locked -p qconvoy-cli --target "$triple"

target_dir=${CARGO_TARGET_DIR:-target}
bin=qconvoy
[[ "$triple" != *-windows-* ]] || bin=qconvoy.exe
stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT
mkdir "$stage/qconvoy"
install -m 755 "$target_dir/$triple/release/$bin" "$stage/qconvoy/$bin"
install -m 644 LICENSE NOTICE "$stage/qconvoy/"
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
