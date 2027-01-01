#!/usr/bin/env bash
# Installs the cross toolchain that scripts/package.sh uses for
# aarch64-unknown-linux-musl, x86_64-pc-windows-msvc and aarch64-pc-windows-msvc
# into DIR, at the versions in scripts/tools.env, each download checked against
# its SHA-256: zig in DIR/zig, the MSVC CRT and Windows SDK for x86_64 and
# aarch64 in DIR/xwin, and the GTK 4 link libraries for the Linux desktop
# programs in DIR/gtk/<arch> (scripts/gtk-sysroot.txt). Runs on Linux x86_64
# with dpkg-deb. Fetching the CRT and SDK accepts
# the Microsoft license at https://go.microsoft.com/fwlink/?LinkId=2086102.
set -euo pipefail
[[ $# -eq 1 ]] || {
    echo "usage: install-cross.sh DIR" >&2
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

xwin=xwin-${XWIN_VERSION}-x86_64-unknown-linux-musl
fetch zig.tar.xz "https://ziglang.org/download/${ZIG_VERSION}/zig-x86_64-linux-${ZIG_VERSION}.tar.xz"
fetch xwin.tar.gz "https://github.com/Jake-Shadle/xwin/releases/download/${XWIN_VERSION}/${xwin}.tar.gz"
fetch channel.json "$XWIN_CHANNEL_URL"
fetch vsman.json "$XWIN_VSMAN_URL"
sha256sum -c - <<SUMS
${ZIG_SHA256}  zig.tar.xz
${XWIN_SHA256}  xwin.tar.gz
${XWIN_CHANNEL_SHA256}  channel.json
${XWIN_VSMAN_SHA256}  vsman.json
SUMS

rm -rf "$dir/zig" "$dir/xwin"
mkdir "$dir/zig"
tar -xJf zig.tar.xz -C "$dir/zig" --strip-components=1
tar -xzf xwin.tar.gz --strip-components=1 "${xwin}/xwin"

# xwin reads the package manifest from its cache when it is there under the
# name pkg_manifest_<id>.vsman, <id> being the URL's hash segment, so the
# pinned copy is the one it reads. A second manifest afterwards means xwin
# fetched its own.
mkdir -p cache/dl
cp vsman.json "cache/dl/pkg_manifest_$(basename "$(dirname "$XWIN_VSMAN_URL")").vsman"
splat() {
    ./xwin --accept-license --log-level warn --http-retry 5 --cache-dir cache \
        --manifest channel.json --crt-version "$XWIN_CRT_VERSION" \
        --sdk-version "$XWIN_SDK_VERSION" --arch x86_64,aarch64 \
        splat --output "$dir/xwin"
}
# xwin sometimes ends with "File exists" while it links the SDK headers. splat
# moves files out of cache/unpack, so the second try unpacks the packages in
# cache/dl again; xwin checks each one's SHA-256.
splat || {
    echo "install-cross: xwin failed; unpacking the packages once more" >&2
    rm -rf "$dir/xwin" cache/unpack
    splat
}
manifests=(cache/dl/*.vsman)
[[ ${#manifests[@]} -eq 1 ]] || {
    echo "install-cross: xwin did not read the pinned package manifest" >&2
    exit 1
}

# Each library the GTK frontend's -sys crates name, linked through
# lib<name>.so as a -dev package would provide it.
rm -rf "$dir/gtk"
while read -r arch sum path; do
    [[ -n "$arch" && "$arch" != \#* ]] || continue
    deb=${path##*/}
    fetch "$deb" "$GTK_SNAPSHOT_URL/$path"
    echo "$sum  $deb" | sha256sum -c - >/dev/null
    dpkg-deb -x "$deb" "gtk-$arch"
done <"$scripts/gtk-sysroot.txt"
for arch in x86_64 aarch64; do
    mkdir -p "$dir/gtk/$arch"
    cp -P "gtk-$arch"/usr/lib/*-linux-gnu/lib*.so.* "$dir/gtk/$arch/"
    for lib in gtk-4 cairo cairo-gobject gdk_pixbuf-2.0 gio-2.0 glib-2.0 gobject-2.0 graphene-1.0 pango-1.0; do
        so=$(cd "$dir/gtk/$arch" && ls "lib$lib.so."[0-9]* | sort | head -n 1)
        ln -s "$so" "$dir/gtk/$arch/lib$lib.so"
    done
done
