#!/usr/bin/env bash
# Installs taplo, shfmt, yamlfmt and cargo-deny for Linux x86_64 into DIR, at the
# versions in scripts/tools.env, each checked against its SHA-256.
set -euo pipefail
[[ $# -eq 1 ]] || {
    echo "usage: install-tools.sh DIR" >&2
    exit 2
}
# shellcheck source=tools.env
. "$(dirname "$0")/tools.env"
mkdir -p "$1"
dir=$(cd "$1" && pwd)
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
cd "$tmp"

deny="cargo-deny-${CARGO_DENY_VERSION}-x86_64-unknown-linux-musl"
curl -sSfLo taplo.gz "https://github.com/tamasfe/taplo/releases/download/${TAPLO_VERSION}/taplo-linux-x86_64.gz"
curl -sSfLo shfmt "https://github.com/mvdan/sh/releases/download/v${SHFMT_VERSION}/shfmt_v${SHFMT_VERSION}_linux_amd64"
curl -sSfLo yamlfmt.tar.gz "https://github.com/google/yamlfmt/releases/download/v${YAMLFMT_VERSION}/yamlfmt_${YAMLFMT_VERSION}_Linux_x86_64.tar.gz"
curl -sSfLo deny.tar.gz "https://github.com/EmbarkStudios/cargo-deny/releases/download/${CARGO_DENY_VERSION}/${deny}.tar.gz"
sha256sum -c - <<SUMS
${TAPLO_SHA256}  taplo.gz
${SHFMT_SHA256}  shfmt
${YAMLFMT_SHA256}  yamlfmt.tar.gz
${CARGO_DENY_SHA256}  deny.tar.gz
SUMS

gunzip -c taplo.gz >taplo
tar -xzf yamlfmt.tar.gz yamlfmt
tar -xzf deny.tar.gz --strip-components=1 "${deny}/cargo-deny"
install -m 755 taplo shfmt yamlfmt cargo-deny "$dir"
