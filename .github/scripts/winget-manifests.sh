#!/usr/bin/env bash
# Writes the WinGet manifests of the two Windows setups in <setup dir> to <out dir>, the
# winget-pkgs layout of one version: <id>.yaml, <id>.installer.yaml and <id>.locale.en-US.yaml.
# Each installer URL is the <tag> release asset of $GITHUB_REPOSITORY (default ajdailey/qconvoy);
# the version is the one the setup file names. Prints the version.
set -euo pipefail

if [ $# -ne 3 ]; then
    echo "usage: $0 <setup dir> <tag> <out dir>" >&2
    exit 2
fi
setups="$1"
tag="$2"
out="$3"
repo="${GITHUB_REPOSITORY:-ajdailey/qconvoy}"

id=AdamDailey.QConvoy
app=qconvoy
name=QConvoy
user_name="QConvoy (current user)"
schema=1.28.0

x64=$(ls "$setups"/$app-*-windows-x86_64-setup.exe)
arm64=$(ls "$setups"/$app-*-windows-aarch64-setup.exe)
version=$(basename "$x64")
version="${version#"$app-"}"
version="${version%-windows-x86_64-setup.exe}"
if [ "$(basename "$arm64")" != "$app-$version-windows-aarch64-setup.exe" ]; then
    echo "::error::$arm64 is not version $version" >&2
    exit 1
fi
base="https://github.com/$repo/releases/download/$tag"

sha() {
    sha256sum "$1" | cut -d' ' -f1 | tr a-f A-F
}

# One installer entry: architecture, scope, setup file, scope switch, uninstall key, display name.
installer() {
    cat <<EOF
- Architecture: $1
  Scope: $2
  InstallerUrl: $base/$(basename "$3")
  InstallerSha256: $(sha "$3")
  InstallerSwitches:
    Silent: /S $4
    SilentWithProgress: /S $4
  ProductCode: $5
  AppsAndFeaturesEntries:
  - DisplayName: $6
    Publisher: $name
    DisplayVersion: $version
    ProductCode: $5
  ExpectedReturnCodes:
  - InstallerReturnCode: 2
    ReturnResponse: invalidParameter
  - InstallerReturnCode: 7
    ReturnResponse: packageInUse
  - InstallerReturnCode: 8
    ReturnResponse: fileInUse
EOF
    if [ "$2" = machine ]; then
        echo "  ElevationRequirement: elevationRequired"
    fi
}

mkdir -p "$out"
cat >"$out/$id.yaml" <<EOF
# yaml-language-server: \$schema=https://aka.ms/winget-manifest.version.$schema.schema.json

PackageIdentifier: $id
PackageVersion: $version
DefaultLocale: en-US
ManifestType: version
ManifestVersion: $schema
EOF

{
    cat <<EOF
# yaml-language-server: \$schema=https://aka.ms/winget-manifest.installer.$schema.schema.json

PackageIdentifier: $id
PackageVersion: $version
InstallerType: nullsoft
UpgradeBehavior: install
MinimumOSVersion: 10.0.16299.0
Commands:
- $app
Installers:
EOF
    installer x64 user "$x64" "/USER /WINGET" "$name.User" "$user_name"
    installer x64 machine "$x64" "/MACHINE /WINGET" "$name" "$name"
    installer arm64 user "$arm64" "/USER /WINGET" "$name.User" "$user_name"
    installer arm64 machine "$arm64" "/MACHINE /WINGET" "$name" "$name"
    cat <<EOF
ManifestType: installer
ManifestVersion: $schema
EOF
} >"$out/$id.installer.yaml"

cat >"$out/$id.locale.en-US.yaml" <<EOF
# yaml-language-server: \$schema=https://aka.ms/winget-manifest.defaultLocale.$schema.schema.json

PackageIdentifier: $id
PackageVersion: $version
PackageLocale: en-US
Publisher: Adam Dailey
PublisherUrl: https://github.com/ajdailey
PublisherSupportUrl: https://github.com/$repo/issues
PrivacyUrl: https://github.com/$repo/blob/main/PRIVACY.md
Author: Adam Dailey
PackageName: $name
PackageUrl: https://github.com/$repo
License: Apache-2.0
LicenseUrl: https://github.com/$repo/blob/main/LICENSE
Copyright: Copyright 2026 Adam Dailey
ShortDescription: Cross-platform file mover for exactly-once, authenticated host-to-host transfers
Description: QConvoy is a free, open-source file mover between two hosts on Windows, macOS and Linux, with a command-line program, qconvoy, and two desktop programs, QConvoy Send and QConvoy Receive. It delivers each file exactly once through a message id that survives a reconnect, acknowledges a file only after it is durably landed, has both ends prove that they hold the same pre-shared key with nothing replayable on the wire, and streams multi-gigabyte files in integrity-checked chunks that resume after an interruption. It needs no account and has no telemetry; it connects only to the peer the operator configures, plus an update check that is off by default.
Moniker: $app
Tags:
- file-transfer
- file-mover
- pre-shared-key
- resume
ReleaseNotesUrl: https://github.com/$repo/releases/tag/$tag
ManifestType: defaultLocale
ManifestVersion: $schema
EOF

echo "$version"
