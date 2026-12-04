#!/usr/bin/env bash
# Writes the packages of TARGET to dist/, named qconvoy-<version>-<target>
# with <version> from scripts/version.sh:
#   linux    -portable.tar.gz, .deb, .rpm
#   windows  -portable.zip, -setup.exe
#   macos    .dmg (QConvoy Send.app with the CLI, QConvoy Receive.app)
# BIN holds the target's qconvoy, qconvoy-send and qconvoy-receive; without it
# scripts/build.sh builds them, so a macOS target on Linux needs BIN (CI's
# macOS build jobs upload it). Needs the tools of scripts/install-package-tools.sh
# in QCONVOY_PKGTOOLS. Signs nothing unless QCONVOY_SIGN (Windows files) or
# QCONVOY_MACSIGN (macOS bundles and disk image) names a command
# that signs its arguments in place; macOS files are otherwise ad-hoc signed.
set -euo pipefail
cd "$(dirname "$0")/.."
umask 022
[[ $# -eq 1 || $# -eq 2 ]] || {
    echo "usage: package.sh TARGET [BIN]" >&2
    exit 2
}
[[ "$(uname -s)" == Linux ]] || {
    echo "package: runs on Linux" >&2
    exit 1
}
name=$1
os=${name%%-*}
arch=${name#*-}
case "$name" in
linux-x86_64 | linux-aarch64 | windows-x86_64 | windows-aarch64 | macos-x86_64 | macos-aarch64) ;;
*)
    echo "package: unknown target $name" >&2
    exit 2
    ;;
esac
tools=${QCONVOY_PKGTOOLS:-}
[[ -n "$tools" && -x "$tools/nfpm" && -x "$tools/jdk/bin/java" ]] || {
    echo "package: run scripts/install-package-tools.sh DIR and set QCONVOY_PKGTOOLS=DIR" >&2
    exit 1
}
java=$tools/jdk/bin/java
version=$(scripts/version.sh)
# Every stored time: the commit's, else 1980-01-01.
if [[ -z "${SOURCE_DATE_EPOCH:-}" ]]; then
    SOURCE_DATE_EPOCH=$(git log -1 --format=%ct 2>/dev/null) || SOURCE_DATE_EPOCH=315532800
fi
export SOURCE_DATE_EPOCH

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
if [[ $# -eq 2 ]]; then
    bin=$2
else
    bin=$work/bin
    scripts/build.sh "$name" "$bin"
fi
exe=
[[ "$os" != windows ]] || exe=.exe
for b in qconvoy qconvoy-send qconvoy-receive; do
    [[ -f "$bin/$b$exe" ]] || {
        echo "package: $bin/$b$exe is missing" >&2
        exit 1
    }
done

# Dates every file, directory and link under $1 at SOURCE_DATE_EPOCH: nfpm,
# makensis and the disk image store file times.
date_tree() {
    find "$1" -exec touch -h --date="@$SOURCE_DATE_EPOCH" {} +
}
# Writes the portable archive of the tree $1, adding portable.txt with line
# ending $2.
portable() {
    local text='While this file is here, QConvoy keeps its settings, logs and outbox in this folder.'
    printf "%s$2" "$text" >"$1/portable.txt"
    chmod 644 "$1/portable.txt"
    local ext=zip
    [[ "$os" != linux ]] || ext=tar.gz
    python3 scripts/archive.py "dist/qconvoy-$version-$name-portable.$ext" "$1"
    rm "$1/portable.txt"
}

"$java" -cp "$tools/jars/commonmark.jar:$tools/jars/commonmark-tables.jar" \
    packaging/build/GuideRenderer.java docs/user-guide.md "$work/guide.html"
notices=(LICENSE NOTICE THIRD-PARTY.txt "$work/guide.html")
mkdir -p dist
stage=$work/stage/qconvoy
mkdir -p "$stage"

case "$os" in
linux)
    "$java" -Djava.awt.headless=true -cp "$tools/jars/jsvg.jar" \
        packaging/build/InstallerArt.java assets/icons/app "$work/art"
    install -m 755 "$bin/qconvoy" "$bin/qconvoy-send" "$bin/qconvoy-receive" "$stage/"
    install -m 644 "${notices[@]}" "$stage/"
    portable "$stage" '\n'
    printf 'apt\n' >"$work/package-apt.txt"
    printf 'yum\n' >"$work/package-yum.txt"
    chmod 644 "$work"/package-*.txt
    pkg_version=${version//-/\~}
    deb_arch=amd64
    [[ "$arch" == x86_64 ]] || deb_arch=arm64
    sed -e "s|@ARCH@|$deb_arch|" -e "s|@VERSION@|$pkg_version|" \
        -e "s|@MTIME@|$(date -u -d "@$SOURCE_DATE_EPOCH" +%Y-%m-%dT%H:%M:%SZ)|" \
        -e "s|@STAGE@|$stage|" -e "s|@WORK@|$work|" -e "s|@ART@|$work/art|" \
        -e "s|@SRC@|$PWD/packaging/linux|" -e "s|@SYSTEMD@|$PWD/packaging/systemd|" \
        -e "s|@ICONS@|$PWD/assets/icons/app|" \
        packaging/linux/nfpm.yaml >"$work/nfpm.yaml"
    date_tree "$work"
    for format in deb rpm; do
        "$tools/nfpm" package --config "$work/nfpm.yaml" --packager "$format" \
            --target "dist/qconvoy-$version-$name.$format"
    done
    ;;
windows)
    install -m 755 "$bin/qconvoy.exe" "$bin/qconvoy-send.exe" "$bin/qconvoy-receive.exe" "$stage/"
    if [[ -n "${QCONVOY_SIGN:-}" ]]; then
        "$QCONVOY_SIGN" "$stage/qconvoy.exe" "$stage/qconvoy-send.exe" "$stage/qconvoy-receive.exe"
    fi
    install -m 644 "${notices[@]}" "$stage/"
    portable "$stage" '\r\n'
    "$java" -Djava.awt.headless=true -cp "$tools/jars/jsvg.jar" \
        packaging/build/InstallerArt.java assets/icons/app "$work/art"
    QCONVOY_VERSION_FULL=$version QCONVOY_ART=$work/art \
        scripts/windows-setup.sh "$stage" "dist/qconvoy-$version-$name-setup.exe"
    ;;
macos)
    rcodesign=$tools/rcodesign
    # The two bundles: Info.plist from packaging/macos with the release
    # number, the binary, the icon and the guide as a sealed resource. QConvoy
    # Send.app also carries the qconvoy CLI in Contents/MacOS, signed and
    # notarized with the bundle; the Homebrew casks link it onto the PATH.
    plain=${version%%[-+]*}
    apps=$work/apps
    for program in send receive; do
        case "$program" in
        send) display="QConvoy Send" icon=qconvoy ;;
        receive) display="QConvoy Receive" icon=qconvoy-receive ;;
        esac
        contents="$apps/$display.app/Contents"
        mkdir -p "$contents/MacOS" "$contents/Resources"
        sed "s|@VERSION@|$plain|" "packaging/macos/qconvoy-$program.plist" >"$contents/Info.plist"
        install -m 755 "$bin/qconvoy-$program" "$contents/MacOS/"
        [[ "$program" != send ]] || install -m 755 "$bin/qconvoy" "$contents/MacOS/"
        install -m 644 "packaging/icons/$icon.icns" "$contents/Resources/"
        install -m 644 "${notices[@]}" "$contents/Resources/"
        chmod 644 "$contents/Info.plist"
        "$rcodesign" sign "$apps/$display.app" >/dev/null
    done
    [[ -z "${QCONVOY_MACSIGN:-}" ]] \
        || RCODESIGN=$rcodesign "$QCONVOY_MACSIGN" "$apps/QConvoy Send.app" "$apps/QConvoy Receive.app"
    find "$apps" -type d -exec chmod 755 {} +
    date_tree "$apps"
    classes=$work/dmg-classes
    "$tools/jdk/bin/javac" -d "$classes" -sourcepath packaging/build/java \
        packaging/build/java/io/github/ajdailey/qlogg/dist/dmg/DmgImage.java
    dmg=dist/qconvoy-$version-$name.dmg
    "$java" -cp "$classes" io.github.ajdailey.qlogg.dist.dmg.DmgImage \
        --link Applications=/Applications --volume-icon packaging/icons/qconvoy.icns \
        QConvoy "$(date -u -d "@$SOURCE_DATE_EPOCH" +%Y-%m-%dT%H:%M:%SZ)" "$apps" "$dmg"
    [[ -z "${QCONVOY_MACSIGN:-}" ]] || RCODESIGN=$rcodesign "$QCONVOY_MACSIGN" "$dmg"
    ;;
esac
ls -l dist/qconvoy-"$version"-"$name"[.-]*
