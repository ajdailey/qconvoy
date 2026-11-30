#!/usr/bin/env bash
# Drives the built qconvoy-send and qconvoy-receive through real key and
# pointer input on a private X server (Xvfb) and a private headless sway,
# reads them through AT-SPI and screenshots, and writes a report.
#   scripts/gui-check/run.sh [x11|wayland|all] [OUT_DIR]
# GC_CASES=REGEX runs only the cases whose name matches; GC_GROUPS lists the
# case groups (default "receive send lifecycle long"; "layout" takes the
# layout screenshots). QCONVOY_BIN names the directory holding the binaries
# (default target/debug).
set -uo pipefail
umask 022
cd "$(dirname "$0")"
# shellcheck source=lib.sh
. ./lib.sh
# shellcheck source=cases-common.sh
. ./cases-common.sh
# shellcheck source=cases-send.sh
. ./cases-send.sh
# shellcheck source=cases-receive.sh
. ./cases-receive.sh
# shellcheck source=cases-long.sh
. ./cases-long.sh
# shellcheck source=cases-layout.sh
. ./cases-layout.sh

servers=${1:-all}
[[ $servers == all ]] && servers="x11 wayland"
GC_OUT=${2:-$GC_REPO/target/gui-check/$(date +%Y%m%d-%H%M%S)}
GC_CASES=${GC_CASES:-.}
GC_GROUPS=${GC_GROUPS:-receive send lifecycle long}

missing=0
need() {
    command -v "$1" >/dev/null 2>&1 || [[ -x $1 ]] || {
        echo "gui-check: $1 not found; install package $2" >&2
        missing=1
    }
}
need dbus-daemon dbus
need /usr/libexec/at-spi-bus-launcher at-spi2-core
need /usr/libexec/dconf-service dconf-service
need gsettings libglib2.0-bin
need python3 python3
for s in $servers; do
    case $s in
    x11)
        need Xvfb xvfb
        need xdotool xdotool
        [[ $GC_GROUPS == layout ]] || need xclip xclip
        need import imagemagick
        ;;
    wayland)
        need sway sway
        need swaymsg sway
        need grim grim
        need wl-copy wl-clipboard
        need wl-paste wl-clipboard
        ;;
    *)
        echo "usage: run.sh [x11|wayland|all] [OUT_DIR]" >&2
        exit 2
        ;;
    esac
done
python3 -c 'import gi; gi.require_version("Atspi", "2.0"); from gi.repository import Atspi' 2>/dev/null \
    || {
        echo "gui-check: Python AT-SPI not found; install package gir1.2-atspi-2.0" >&2
        missing=1
    }
python3 -c 'import PIL; import gi; gi.require_version("GdkPixbuf", "2.0")' 2>/dev/null || {
    echo "gui-check: Python imaging not found; install packages python3-pil gir1.2-gdkpixbuf-2.0" >&2
    missing=1
}
command -v nautilus >/dev/null || echo "gui-check: nautilus not found; drags from a file manager report N/A" >&2
for b in qconvoy qconvoy-send qconvoy-receive; do
    [[ -x $GC_BIN/$b ]] || {
        echo "gui-check: $GC_BIN/$b not found; run cargo build -p qconvoy-gui -p qconvoy-cli" >&2
        missing=1
    }
done
((missing)) && exit 1

mkdir -p "$GC_OUT"
: >"$GC_OUT/results.tsv"
start=$SECONDS

# One display server in a subshell, so its trap stops everything it started.
run_server() (
    GC_SERVER=$1
    mkdir -p "$GC_OUT/$GC_SERVER"
    trap gc_cleanup EXIT
    trap 'exit 130' INT TERM
    gc_session
    gc_display || {
        GC_PROG=- gc_result display FAIL "" "the display server did not start"
        exit 1
    }
    "$GC_DIR/probe.py" listen --out "$GC_OUT/$GC_SERVER/events.jsonl" &
    GC_PIDS+=($!)
    "$GC_DIR/probe.py" filemanager --out "$GC_LAUNCHED" &
    GC_PIDS+=($!)
    gc_fixtures
    local g
    for g in $GC_GROUPS; do
        "${g}_cases"
    done
)

for s in $servers; do
    t=$SECONDS
    run_server "$s"
    echo "$s $((SECONDS - t))" >>"$GC_OUT/timing.txt"
done
echo "total $((SECONDS - start))" >>"$GC_OUT/timing.txt"
gc_report
echo "gui-check: report in $GC_OUT/report.md"
! grep -q $'\tFAIL\t' "$GC_OUT/results.tsv"
