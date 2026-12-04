#!/usr/bin/env bash
# Installs the packaging tools scripts/package.sh uses into DIR, at the
# versions in scripts/tools.env, each download checked against its SHA-256:
# DIR/nfpm, DIR/nsis (makensis, with NSISDIR DIR/nsis/usr/share/nsis),
# DIR/rcodesign, DIR/jdk and DIR/jars (jsvg, commonmark-java). Runs on Linux
# x86_64 with dpkg-deb.
set -euo pipefail
[[ $# -eq 1 ]] || {
    echo "usage: install-package-tools.sh DIR" >&2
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

# shellcheck source=fetch.sh
. "$scripts/fetch.sh"

central=https://repo1.maven.org/maven2
# Second source for the jars when Central answers HTTP 429.
mirror=https://maven-central.storage-download.googleapis.com/maven2
rcodesign=apple-codesign-${RCODESIGN_VERSION}-x86_64-unknown-linux-musl
fetch nfpm.tar.gz "https://github.com/goreleaser/nfpm/releases/download/v${NFPM_VERSION}/nfpm_${NFPM_VERSION}_Linux_x86_64.tar.gz"
fetch nsis.deb "$NSIS_URL/$NSIS_DEB" "$NSIS_MIRROR/$NSIS_DEB"
fetch nsis-common.deb "$NSIS_URL/$NSIS_COMMON_DEB" "$NSIS_MIRROR/$NSIS_COMMON_DEB"
fetch rcodesign.tar.gz "https://github.com/indygreg/apple-platform-rs/releases/download/apple-codesign%2F${RCODESIGN_VERSION}/${rcodesign}.tar.gz"
fetch jdk.tar.gz "$JDK_URL"
fetch jsvg.jar "$central/com/github/weisj/jsvg/${JSVG_VERSION}/jsvg-${JSVG_VERSION}.jar" "$mirror/com/github/weisj/jsvg/${JSVG_VERSION}/jsvg-${JSVG_VERSION}.jar"
fetch commonmark.jar "$central/org/commonmark/commonmark/${COMMONMARK_VERSION}/commonmark-${COMMONMARK_VERSION}.jar" "$mirror/org/commonmark/commonmark/${COMMONMARK_VERSION}/commonmark-${COMMONMARK_VERSION}.jar"
fetch commonmark-tables.jar "$central/org/commonmark/commonmark-ext-gfm-tables/${COMMONMARK_VERSION}/commonmark-ext-gfm-tables-${COMMONMARK_VERSION}.jar" "$mirror/org/commonmark/commonmark-ext-gfm-tables/${COMMONMARK_VERSION}/commonmark-ext-gfm-tables-${COMMONMARK_VERSION}.jar"
sha256sum -c - <<SUMS
${NFPM_SHA256}  nfpm.tar.gz
${NSIS_DEB_SHA256}  nsis.deb
${NSIS_COMMON_DEB_SHA256}  nsis-common.deb
${RCODESIGN_SHA256}  rcodesign.tar.gz
${JDK_SHA256}  jdk.tar.gz
${JSVG_SHA256}  jsvg.jar
${COMMONMARK_SHA256}  commonmark.jar
${COMMONMARK_TABLES_SHA256}  commonmark-tables.jar
SUMS

rm -rf "$dir/nfpm" "$dir/nsis" "$dir/rcodesign" "$dir/jdk" "$dir/jars"
tar -xzf nfpm.tar.gz nfpm
install -m 755 nfpm "$dir/nfpm"
mkdir "$dir/nsis"
dpkg-deb -x nsis.deb "$dir/nsis"
dpkg-deb -x nsis-common.deb "$dir/nsis"
tar -xzf rcodesign.tar.gz "$rcodesign/rcodesign"
install -m 755 "$rcodesign/rcodesign" "$dir/rcodesign"
mkdir "$dir/jdk"
tar -xzf jdk.tar.gz -C "$dir/jdk" --strip-components=1
mkdir "$dir/jars"
install -m 644 jsvg.jar commonmark.jar commonmark-tables.jar "$dir/jars/"
