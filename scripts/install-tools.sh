#!/usr/bin/env bash
# Installs taplo, shfmt, yamlfmt, cargo-deny, cargo-about, cargo-fuzz,
# cargo-cyclonedx and cargo-llvm-cov for Linux x86_64 into DIR, at the
# versions in scripts/tools.env, each checked against its SHA-256, and Semgrep
# into a virtual environment at DIR/../lib/qconvoy-semgrep with DIR/semgrep
# linked to it.
set -euo pipefail
[[ $# -eq 1 ]] || {
    echo "usage: install-tools.sh DIR" >&2
    exit 2
}
scripts=$(cd "$(dirname "$0")" && pwd)
# shellcheck source=tools.env
. "$scripts/tools.env"
mkdir -p "$1"
dir=$(cd "$1" && pwd)
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
cd "$tmp"

fetch() {
    curl -sSfL --retry 5 --retry-all-errors --retry-delay 10 -o "$1" "$2"
}

deny="cargo-deny-${CARGO_DENY_VERSION}-x86_64-unknown-linux-musl"
about="cargo-about-${CARGO_ABOUT_VERSION}-x86_64-unknown-linux-musl"
cdx=cargo-cyclonedx-x86_64-unknown-linux-musl
fetch taplo.gz "https://github.com/tamasfe/taplo/releases/download/${TAPLO_VERSION}/taplo-linux-x86_64.gz"
fetch shfmt "https://github.com/mvdan/sh/releases/download/v${SHFMT_VERSION}/shfmt_v${SHFMT_VERSION}_linux_amd64"
fetch yamlfmt.tar.gz "https://github.com/google/yamlfmt/releases/download/v${YAMLFMT_VERSION}/yamlfmt_${YAMLFMT_VERSION}_Linux_x86_64.tar.gz"
fetch deny.tar.gz "https://github.com/EmbarkStudios/cargo-deny/releases/download/${CARGO_DENY_VERSION}/${deny}.tar.gz"
fetch about.tar.gz "https://github.com/EmbarkStudios/cargo-about/releases/download/${CARGO_ABOUT_VERSION}/${about}.tar.gz"
fetch fuzz.tar.gz "https://github.com/rust-fuzz/cargo-fuzz/releases/download/${CARGO_FUZZ_VERSION}/cargo-fuzz-${CARGO_FUZZ_VERSION}-x86_64-unknown-linux-musl.tar.gz"
fetch cdx.tar.xz "https://github.com/CycloneDX/cyclonedx-rust-cargo/releases/download/cargo-cyclonedx-${CARGO_CYCLONEDX_VERSION}/${cdx}.tar.xz"
sha256sum -c - <<SUMS
${TAPLO_SHA256}  taplo.gz
${SHFMT_SHA256}  shfmt
${YAMLFMT_SHA256}  yamlfmt.tar.gz
${CARGO_DENY_SHA256}  deny.tar.gz
${CARGO_ABOUT_SHA256}  about.tar.gz
${CARGO_FUZZ_SHA256}  fuzz.tar.gz
${CARGO_CYCLONEDX_SHA256}  cdx.tar.xz
SUMS

gunzip -c taplo.gz >taplo
tar -xzf yamlfmt.tar.gz yamlfmt
tar -xzf deny.tar.gz --strip-components=1 "${deny}/cargo-deny"
tar -xzf about.tar.gz --strip-components=1 "${about}/cargo-about"
tar -xzf fuzz.tar.gz cargo-fuzz
tar -xJf cdx.tar.xz --strip-components=1 "${cdx}/cargo-cyclonedx"
install -m 755 taplo shfmt yamlfmt cargo-deny cargo-about cargo-fuzz cargo-cyclonedx "$dir"
"$scripts/install-llvm-cov.sh" "$dir"

grep -qx "semgrep==${SEMGREP_VERSION} \\\\" "$scripts/semgrep-requirements.txt" || {
    echo "install-tools: semgrep-requirements.txt does not pin semgrep ${SEMGREP_VERSION}" >&2
    exit 1
}
venv="$dir/../lib/qconvoy-semgrep"
rm -rf "$venv"
python3 -m venv "$venv"
"$venv/bin/pip" install --quiet --disable-pip-version-check --no-cache-dir \
    --retries 5 --require-hashes --no-deps --only-binary=:all: \
    -r "$scripts/semgrep-requirements.txt"
ln -sf "$(cd "$venv" && pwd)/bin/semgrep" "$dir/semgrep"
