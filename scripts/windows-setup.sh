#!/usr/bin/env bash
# Builds the NSIS setup OUT from the Windows stage STAGE (the files the setup
# installs) with packaging/windows/qconvoy.nsi, after the uninstall.exe it
# installs with packaging/windows/uninstall.nsi and uninstall-worker.exe with
# a first qconvoy.nsi build. Reads:
#   QCONVOY_VERSION_FULL  the version text (0.1.0-rc1)
#   QCONVOY_PKGTOOLS      holds nsis/, makensis 3.09 (scripts/install-package-tools.sh)
#   QCONVOY_ART           holds nsis/, the welcome and header bitmaps and art.nsh
#   SOURCE_DATE_EPOCH     the time of every stored file
#   QCONVOY_SIGN          optional: a command that signs its file argument in
#                         place, run on uninstall.exe, uninstall-worker.exe
#                         and then the setup
# The inputs are copied and dated, so the same inputs give the same bytes.
set -euo pipefail
cd "$(dirname "$0")/.."
umask 022
[[ $# -eq 2 ]] || {
    echo "usage: windows-setup.sh STAGE OUT.exe" >&2
    exit 2
}
fail() {
    echo "windows-setup: $1" >&2
    exit 1
}
stage=$1
out=$(realpath -m "$2")
version=${QCONVOY_VERSION_FULL:-}
nsis=${QCONVOY_PKGTOOLS:-}/nsis
art=${QCONVOY_ART:-}/nsis
[[ -d "$stage" ]] || fail "$stage is not a directory"
[[ "$version" =~ ^([0-9]+)\.([0-9]+)\.([0-9]+) ]] || fail "QCONVOY_VERSION_FULL '$version' is not a version"
vi_version="${BASH_REMATCH[1]}.${BASH_REMATCH[2]}.${BASH_REMATCH[3]}.0"
[[ -x "$nsis/usr/bin/makensis" ]] || fail "no makensis in QCONVOY_PKGTOOLS; run scripts/install-package-tools.sh DIR"
[[ -f "$art/art.nsh" ]] || fail "no nsis/art.nsh in QCONVOY_ART"
[[ "${SOURCE_DATE_EPOCH:-}" =~ ^[0-9]+$ ]] || fail "SOURCE_DATE_EPOCH is not set"
sign_installer=()
sign_uninstaller=()
if [[ -n "${QCONVOY_SIGN:-}" ]]; then
    # makensis runs the command through the shell, quoted as one word.
    [[ "$QCONVOY_SIGN" != *[\"\$\`\\]* ]] || fail "QCONVOY_SIGN holds a quote, \$, \` or \\"
    sign_installer=("-DSIGN_INSTALLER=\"$QCONVOY_SIGN\"")
    sign_uninstaller=("-DSIGN_UNINSTALLER=\"$QCONVOY_SIGN\"")
fi

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
cp -R "$stage" "$work/stage"
cp -R "$art" "$work/art"
sed 's/\r*$/\r/' LICENSE >"$work/LICENSE.txt"
cp packaging/windows/path.ps1 "$work/path.ps1"
python3 -I scripts/nsis-files.py "$work/stage" "$work/files.nsh"
makensis() {
    NSISDIR=$nsis/usr/share/nsis LC_ALL=C.UTF-8 "$nsis/usr/bin/makensis" \
        -NOCONFIG -V2 -INPUTCHARSET UTF8 \
        "-DVERSION=$version" "-DVI_VERSION=$vi_version" \
        "-DICON=$PWD/packaging/icons/qconvoy.ico" "$@"
}
setup() {
    makensis \
        "-DFILES=$work/files.nsh" "-DART=$work/art" "-DLICENSE=$work/LICENSE.txt" \
        "-DPATH_SCRIPT=$work/path.ps1" "-DLAUNCHER=$work/uninstall.exe" \
        "$@" packaging/windows/qconvoy.nsi
}
# makensis stores each file's time.
date_work() {
    find "$work" -exec touch -h --date="@$SOURCE_DATE_EPOCH" {} +
}
makensis "-DOUTFILE=$work/uninstall.exe" "${sign_installer[@]}" packaging/windows/uninstall.nsi
date_work
# The uninstaller gets its own version information only from a build of its own.
setup "-DWORKER_OUT=$work/uninstall-worker.exe" "-DOUTFILE=$work/discard.exe" "${sign_uninstaller[@]}"
rm "$work/discard.exe"
date_work

mkdir -p "$(dirname "$out")"
setup "-DWORKER_FILE=$work/uninstall-worker.exe" "-DOUTFILE=$out" "${sign_installer[@]}"
