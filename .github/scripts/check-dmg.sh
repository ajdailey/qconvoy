#!/usr/bin/env bash
# Verifies the $TARGET disk image from dist/ (hdiutil verify), attaches it
# read-only, and checks the volume: named QConvoy, HFS+ that fsck_hfs passes,
# holding only QConvoy Send.app, QConvoy Receive.app, an Applications link to
# /Applications and .VolumeIcon.icns (Finder-invisible, with the root folder's
# custom-icon flag set). Checks each bundle's signature (ad-hoc or Developer
# ID) and Info.plist, runs both programs from the volume (run-programs.sh),
# then the qconvoy CLI in QConvoy Send.app directly and through a symlink, as
# the Homebrew casks link it. macOS only.
set -euo pipefail

fail() {
    echo "FAIL: $1" >&2
    exit 1
}
work="$PWD/dmg-run"
rm -rf "$work"
mkdir -p "$work/volume" "$work/bin"
dmg="$(ls dist/qconvoy-*-"$TARGET".dmg)"

hdiutil verify "$dmg"
hdiutil imageinfo "$dmg" | grep -E '^(Format|Format Description|Checksum Type):'
hdiutil attach -readonly -nobrowse -mountpoint "$work/volume" "$dmg"
trap 'hdiutil detach "$work/volume" || hdiutil detach -force "$work/volume"' EXIT
diskutil info "$work/volume" >"$work/info.txt"
device="$(sed -n 's/^ *Device Node: *//p' "$work/info.txt")"
name="$(sed -n 's/^ *Volume Name: *//p' "$work/info.txt")"
type="$(sed -n 's/^ *Type (Bundle): *//p' "$work/info.txt")"
echo "volume $name, type $type, device $device"
[ "$name" = QConvoy ] || fail "volume name is $name, expected QConvoy"
[ "$type" = hfs ] || fail "volume type is $type, expected hfs"
fsck_hfs -n -f "$device"

entries="$(ls -A "$work/volume" | LC_ALL=C sort | tr '\n' '|')"
expected=".VolumeIcon.icns|Applications|QConvoy Receive.app|QConvoy Send.app|"
[ "$entries" = "$expected" ] || fail "volume holds $entries, expected $expected"
link="$(readlink "$work/volume/Applications")"
[ "$link" = /Applications ] || fail "Applications links to $link, expected /Applications"

# Finder flags: bytes 8 and 9 of the 32-byte FinderInfo, as hex digits 17-20.
finder_flags() {
    xattr -px com.apple.FinderInfo "$1" | tr -d ' \n' | cut -c17-20
}
cmp "$work/volume/.VolumeIcon.icns" "$work/volume/QConvoy Send.app/Contents/Resources/qconvoy.icns" \
    || fail ".VolumeIcon.icns is not QConvoy Send.app's qconvoy.icns"
[ "$(finder_flags "$work/volume")" = 0400 ] || fail "the root folder lacks the custom-icon flag"
[ "$(finder_flags "$work/volume/.VolumeIcon.icns")" = 4000 ] || fail ".VolumeIcon.icns is not invisible"

for program in Send:send Receive:receive; do
    app="$work/volume/QConvoy ${program%:*}.app"
    plist="$app/Contents/Info.plist"
    [ "$(defaults read "$plist" CFBundleName)" = "QConvoy ${program%:*}" ] || fail "$plist CFBundleName"
    [ "$(defaults read "$plist" CFBundleIdentifier)" = "io.github.ajdailey.qconvoy.${program%:*}" ] \
        || fail "$plist CFBundleIdentifier"
    [ "$(defaults read "$plist" CFBundleExecutable)" = "qconvoy-${program#*:}" ] || fail "$plist CFBundleExecutable"
    defaults read "$plist" NSLocalNetworkUsageDescription >/dev/null || fail "$plist has no NSLocalNetworkUsageDescription"
    [ -f "$app/Contents/Resources/guide.html" ] || fail "$app holds no guide.html"
    codesign --verify --deep --strict --verbose=2 "$app"
done
echo "PASS: $dmg holds both bundles, Applications -> /Applications and the volume icon"
.github/scripts/run-programs.sh "$work/volume"

cli="$work/volume/QConvoy Send.app/Contents/MacOS/qconvoy"
ln -s "$cli" "$work/bin/qconvoy"
for run in "$cli" "$work/bin/qconvoy"; do
    out=$("$run" --version)
    [[ "$out" =~ ^qconvoy\ [0-9]+\.[0-9]+\.[0-9]+ ]] || fail "$run --version printed '$out'"
done
echo "PASS: the CLI in QConvoy Send.app prints $out, directly and through a symlink"
