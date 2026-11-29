#!/usr/bin/env bash
# Writes the CycloneDX SBOM of the qconvoy CLI to
# dist/qconvoy-<version>-sbom.cdx.json with cargo-cyclonedx: the workspace
# crates and every normal dependency on any target, build dependencies left
# out. <version> from scripts/version.sh.
set -euo pipefail
cd "$(dirname "$0")/.."
umask 022

command -v cargo-cyclonedx >/dev/null || {
    echo "sbom: cargo-cyclonedx not found; run scripts/install-tools.sh DIR" >&2
    exit 1
}
version=$(scripts/version.sh)

# cargo-cyclonedx writes one file beside each workspace member's Cargo.toml.
name=qconvoy-sbom-tmp
trap 'rm -f crates/*/"$name.json"' EXIT
cargo cyclonedx --manifest-path crates/qconvoy-cli/Cargo.toml --format json \
    --spec-version 1.6 --target all --no-build-deps --override-filename "$name"
mkdir -p dist
mv "crates/qconvoy-cli/$name.json" "dist/qconvoy-${version}-sbom.cdx.json"
echo "dist/qconvoy-${version}-sbom.cdx.json"
