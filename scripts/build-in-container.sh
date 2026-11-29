#!/usr/bin/env bash
# Default command of the build container: release binaries into dist/, Linux
# x86_64 (glibc) for the workspace and the static musl CLI, plus the CLI's
# portable archives for Linux and Windows on x86_64 and aarch64 and the SBOM,
# as CI's package job writes them. Runs inside the image, from the repository
# root.
set -euo pipefail
cd "$(dirname "$0")/.."
umask 022

target=${CARGO_TARGET_DIR:-target}
musl=x86_64-unknown-linux-musl

cargo build --release --locked --workspace
cargo build --release --locked -p qconvoy-cli --target "$musl"

mkdir -p dist/x86_64-unknown-linux-gnu "dist/$musl"
find "$target/release" -maxdepth 1 -type f -executable \
    -exec install -m 755 -t dist/x86_64-unknown-linux-gnu {} +
install -m 755 -t "dist/$musl" "$target/$musl/release/qconvoy"

for triple in "$musl" aarch64-unknown-linux-musl x86_64-pc-windows-msvc aarch64-pc-windows-msvc; do
    scripts/package.sh "$triple"
done
scripts/sbom.sh

echo ">>> Binaries in dist/:"
ls -l dist/*
