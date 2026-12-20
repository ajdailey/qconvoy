#!/usr/bin/env bash
# Builds the release binaries of TARGET into OUT: qconvoy, qconvoy-send and
# qconvoy-receive (.exe on Windows). The CLI is static: musl on Linux,
# +crt-static on Windows. The Linux desktop programs link glibc 2.35 and GTK 4
# through scripts/cross/gnu-cc.sh. Linux and Windows targets build on Linux
# x86_64 with the cross toolchain in QCONVOY_CROSS (scripts/install-cross.sh);
# macOS targets build on macOS. The programs print the scripts/version.sh
# version, through QCONVOY_BUILD_VERSION.
set -euo pipefail
cd "$(dirname "$0")/.."
umask 022
[[ $# -eq 2 ]] || {
    echo "usage: build.sh TARGET OUT" >&2
    echo "TARGET: linux-x86_64, linux-aarch64, windows-x86_64, windows-aarch64, macos-x86_64, macos-aarch64" >&2
    exit 2
}
name=$1
out=$2
arch=${name#*-}
case "$name" in
linux-x86_64 | linux-aarch64) cli=$arch-unknown-linux-musl gui=$arch-unknown-linux-gnu ;;
windows-x86_64 | windows-aarch64) cli=$arch-pc-windows-msvc gui=$cli ;;
macos-x86_64 | macos-aarch64) cli=$arch-apple-darwin gui=$cli ;;
*)
    echo "build: unknown target $name" >&2
    exit 2
    ;;
esac
host=$(rustc -vV | sed -n 's/^host: //p')
# aws-lc-sys compiles AWS-LC from its own sources, never linking a host copy.
export AWS_LC_SYS_USE_SYSTEM=0

need_cross() {
    [[ -n "${QCONVOY_CROSS:-}" && -x "$QCONVOY_CROSS/zig/zig" ]] || {
        echo "build: $name needs the cross toolchain; run scripts/install-cross.sh DIR and set QCONVOY_CROSS=DIR" >&2
        exit 1
    }
    # The cc crate splits CC on spaces, and Cargo splits RUSTFLAGS.
    [[ "$QCONVOY_CROSS$PWD" != *' '* ]] || {
        echo "build: neither QCONVOY_CROSS nor the repository path may contain a space" >&2
        exit 1
    }
}
# Sets the C compiler and archiver of triple $1 to scripts/cross/$2 and $3.
cross_cc() {
    export "CC_${1//-/_}=$PWD/scripts/cross/$2" "AR_${1//-/_}=$PWD/scripts/cross/$3"
}
upper() { printf '%s' "$1" | tr 'a-z-' 'A-Z_'; }

case "$name" in
linux-*)
    [[ "$host" == x86_64-*-linux-* ]] || {
        echo "build: Linux targets build on Linux x86_64" >&2
        exit 1
    }
    need_cross
    # blake3's C and assembly through zig, linked by rust-lld, so the host's
    # C compiler and linker take no part; static linking is the musl target's
    # default.
    export QCONVOY_LINUX_ARCH=$arch
    cross_cc "$cli" musl-cc.sh musl-ar.sh
    export "CARGO_TARGET_$(upper "$cli")_LINKER=rust-lld"
    # The GTK frontend's -sys crates link the pinned libraries by name, with
    # no pkg-config: the build host's GTK takes no part.
    gtk=$QCONVOY_CROSS/gtk/$arch
    cross_cc "$gui" gnu-cc.sh musl-ar.sh
    # zig cc adds UBSan to C built at -O0 (aws-lc's jitterentropy) and links its runtime.
    export "CFLAGS_${gui//-/_}=-fno-sanitize=undefined"
    export "CARGO_TARGET_$(upper "$gui")_LINKER=$PWD/scripts/cross/gnu-cc.sh"
    for dep in gtk4:gtk-4 cairo:cairo cairo_gobject:cairo-gobject gdk_pixbuf_2_0:gdk_pixbuf-2.0 \
        gio_2_0:gio-2.0 glib_2_0:glib-2.0 gobject_2_0:gobject-2.0 \
        graphene_gobject_1_0:graphene-1.0 pango:pango-1.0; do
        key=$(upper "${dep%%:*}")
        export "SYSTEM_DEPS_${key}_NO_PKG_CONFIG=1" "SYSTEM_DEPS_${key}_LIB=${dep#*:}" \
            "SYSTEM_DEPS_${key}_SEARCH_NATIVE=$gtk"
    done
    ;;
windows-*)
    # The static C runtime: no Visual C++ Redistributable on the host.
    flags='-C target-feature=+crt-static'
    if [[ "$host" != *-windows-* ]]; then
        need_cross
        cross_cc "$cli" clang-cl.sh lib.sh
        export "CARGO_TARGET_$(upper "$cli")_LINKER=rust-lld"
        # aws-lc-sys's prebuilt NASM objects in place of a host nasm's, whose
        # output depends on its version and carries a timestamp.
        export PATH="$PWD/scripts/cross/aws-lc:$PATH"
        x=$QCONVOY_CROSS/xwin
        # No PDB, whose GUID differs from build to build, and /Brepro: a
        # content hash in place of the link timestamp, so a rebuild is
        # byte-identical.
        flags+=" -C link-arg=/DEBUG:NONE -C link-arg=/Brepro -L native=$x/crt/lib/$arch"
        flags+=" -L native=$x/sdk/lib/um/$arch -L native=$x/sdk/lib/ucrt/$arch"
    fi
    export "CARGO_TARGET_$(upper "$cli")_RUSTFLAGS=$flags"
    ;;
macos-*)
    [[ "$host" == *-apple-darwin ]] || {
        echo "build: macOS targets build on macOS; package.sh takes their binaries as BIN" >&2
        exit 1
    }
    ;;
esac

# Source paths in panic messages and debug sections name the Cargo home, the
# repository and the target directory; mapping them to fixed names makes the
# binaries the same on a runner, this host and the container. The last
# matching prefix wins, so the target directory comes after the repository.
target_dir=${CARGO_TARGET_DIR:-target}
mkdir -p "$target_dir"
target_dir=$(cd "$target_dir" && pwd)
cargo_home=${CARGO_HOME:-$HOME/.cargo}
remap="--remap-path-prefix=$cargo_home=/cargo --remap-path-prefix=$PWD=/qconvoy"
remap+=" --remap-path-prefix=$target_dir=/target"
for triple in $(printf '%s\n' "$cli" "$gui" | sort -u); do
    var=CARGO_TARGET_$(upper "$triple")_RUSTFLAGS
    export "$var=${!var:-} $remap"
done
# aws-lc-sys maps its source path for gcc and clang only, so under clang-cl
# its __FILE__ strings would name the Cargo home.
if [[ "$name" == windows-* && "$host" != *-windows-* ]]; then
    export "CFLAGS_${cli//-/_}=/clang:-ffile-prefix-map=$cargo_home=/cargo /clang:-ffile-prefix-map=$target_dir=/target"
fi

# The image's toolchain is read-only and has its targets installed.
for triple in "$cli" "$gui"; do
    rustup target list --installed | grep -qx "$triple" || rustup target add "$triple"
done
QCONVOY_BUILD_VERSION=$(scripts/version.sh)
export QCONVOY_BUILD_VERSION
cargo build --release --locked -p qconvoy-cli --target "$cli"
cargo build --release --locked -p qconvoy-gui --target "$gui"

exe=
[[ "$name" != windows-* ]] || exe=.exe
mkdir -p "$out"
install -m 755 "$target_dir/$cli/release/qconvoy$exe" "$out/"
for b in qconvoy-send qconvoy-receive; do
    install -m 755 "$target_dir/$gui/release/$b$exe" "$out/"
    # UBSan's message text means its runtime was linked (see CFLAGS above).
    if [[ "$name" == linux-* ]] && grep -qaF 'cannot be represented in type' "$out/$b"; then
        echo "build: $out/$b links the UBSan runtime" >&2
        exit 1
    fi
done
