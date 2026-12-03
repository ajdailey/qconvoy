#!/usr/bin/env bash
# Default command of the build container: the packages of the Linux and
# Windows targets (scripts/package.sh) and the SBOM into dist/, as CI's
# package job writes them unsigned. A macOS target is packaged too when
# bin/qconvoy-bin-<target> holds its binaries, as CI's build job uploads them.
# Runs inside the image, from the repository root.
set -euo pipefail
cd "$(dirname "$0")/.."
umask 022

for t in linux-x86_64 linux-aarch64 windows-x86_64 windows-aarch64; do
    scripts/package.sh "$t"
done
for t in macos-x86_64 macos-aarch64; do
    if [[ -d "bin/qconvoy-bin-$t" ]]; then
        scripts/package.sh "$t" "bin/qconvoy-bin-$t"
    fi
done
scripts/sbom.sh

echo ">>> Packages in dist/:"
ls -l dist/
