#!/usr/bin/env bash
# Installs cargo-llvm-cov into DIR at the version in scripts/tools.env,
# checked against the SHA-256 for this host: Linux x86_64, Windows x86_64
# (Git Bash) or macOS aarch64.
set -euo pipefail
[[ $# -eq 1 ]] || {
    echo "usage: install-llvm-cov.sh DIR" >&2
    exit 2
}
scripts=$(cd "$(dirname "$0")" && pwd)
# shellcheck source=tools.env
. "$scripts/tools.env"
case "$(uname -s)-$(uname -m)" in
Linux-x86_64) triple=x86_64-unknown-linux-musl sum=$CARGO_LLVM_COV_SHA256_LINUX_X86_64 ;;
MINGW*-x86_64 | MSYS*-x86_64) triple=x86_64-pc-windows-msvc sum=$CARGO_LLVM_COV_SHA256_WINDOWS_X86_64 ;;
Darwin-arm64) triple=aarch64-apple-darwin sum=$CARGO_LLVM_COV_SHA256_MACOS_AARCH64 ;;
*)
    echo "install-llvm-cov: no pinned cargo-llvm-cov for $(uname -s) $(uname -m)" >&2
    exit 1
    ;;
esac
mkdir -p "$1"
dir=$(cd "$1" && pwd)
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
cd "$tmp"

curl -sSfL --retry 5 --retry-all-errors --retry-delay 10 -o llvm-cov.tar.gz \
    "https://github.com/taiki-e/cargo-llvm-cov/releases/download/v${CARGO_LLVM_COV_VERSION}/cargo-llvm-cov-${triple}.tar.gz"
# macOS has shasum but not sha256sum.
if command -v sha256sum >/dev/null; then
    echo "${sum}  llvm-cov.tar.gz" | sha256sum -c -
else
    echo "${sum}  llvm-cov.tar.gz" | shasum -a 256 -c -
fi
tar -xzf llvm-cov.tar.gz
for bin in cargo-llvm-cov cargo-llvm-cov.exe; do
    [[ ! -f "$bin" ]] || install -m 755 "$bin" "$dir"
done
