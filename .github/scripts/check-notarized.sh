#!/usr/bin/env bash
# Checks the Developer ID signatures and notarization of the $TARGET macOS
# files from dist/: both bundles and the disk image (codesign, Gatekeeper and
# the stapled ticket) and the qconvoy CLI in QConvoy Send.app. Runs only
# where EXPECT_SIGNED is true (main and v*); other runs carry the ad-hoc
# signatures that check-dmg.sh verifies. The log prints no certificate
# subject: codesign as TeamIdentifier, Timestamp and CodeDirectory only, spctl
# without its origin line. macOS only.
set -euo pipefail

if [ "${EXPECT_SIGNED:-}" != true ]; then
    echo "SKIP: $GITHUB_REF is not main or a v* tag, so the macOS files are ad-hoc signed and not notarized"
    exit 0
fi
fail() {
    echo "FAIL: $1" >&2
    exit 1
}
work="$PWD/notarized-run"
rm -rf "$work"
mkdir -p "$work/volume"
dmg="$(ls dist/qconvoy-*-"$TARGET".dmg)"

# spctl prints its verdict on stderr; the source must be Notarized Developer ID.
assess() {
    local status=0
    spctl -a -vv "$@" >"$work/spctl.txt" 2>&1 || status=$?
    grep -v '^origin=' "$work/spctl.txt" || true
    [ "$status" -eq 0 ] && grep -q '^source=Notarized Developer ID$' "$work/spctl.txt" \
        || fail "spctl $* did not accept a notarized Developer ID signature"
}
# codesign -dvv names the signer on its Authority lines; only the team ID is
# matched and printed.
identity() {
    codesign -dvv "$1" >"$work/codesign.txt" 2>&1
    grep -E '^(TeamIdentifier|Timestamp|CodeDirectory)' "$work/codesign.txt"
    grep -Eq '^Authority=Developer ID Application: .* \(66629G7K4U\)$' "$work/codesign.txt" \
        || fail "$1 is not signed by the Developer ID certificate (team 66629G7K4U)"
    grep -q 'flags=.*runtime' "$work/codesign.txt" || fail "$1 lacks the hardened runtime"
}

codesign --verify --strict --verbose=2 "$dmg"
assess -t open --context context:primary-signature "$dmg"
xcrun stapler validate "$dmg"
hdiutil attach -readonly -nobrowse -mountpoint "$work/volume" "$dmg"
trap 'hdiutil detach "$work/volume" || hdiutil detach -force "$work/volume"' EXIT
for app in "$work/volume/QConvoy Send.app" "$work/volume/QConvoy Receive.app"; do
    codesign --verify --deep --strict --verbose=2 "$app"
    identity "$app"
    assess -t exec "$app"
    xcrun stapler validate "$app"
done
cli="$work/volume/QConvoy Send.app/Contents/MacOS/qconvoy"
codesign --verify --strict --verbose=2 "$cli"
identity "$cli"
echo "PASS: both bundles, the CLI in QConvoy Send.app and $dmg are Developer ID signed with the hardened runtime, notarized and stapled"
