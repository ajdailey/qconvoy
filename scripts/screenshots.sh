#!/usr/bin/env bash
# Writes docs/images/qconvoy-light.png and qconvoy-dark.png (QConvoy Send and
# QConvoy Receive side by side, part way through a run) and the user guide's
# docs/images/guide/*.png, through the GTK frontend under Xvfb (Linux). The
# test `shots` of qconvoy-gtk sends generated mock files with a fixed mock
# key to a receiver on 127.0.0.1 at the first free port from 49152. The
# files, the key and both programs' settings are in /tmp/qconvoy-demo, the
# path the images show, created owner-only (the run stops if it exists) and
# removed afterwards. XDG directories point into it, so no desktop setting,
# font configuration or cache of the caller's applies, and GTK draws with
# its cairo renderer. The next package build embeds the guide images.
#
# "screenshots.sh installer [<run-id>]" instead copies the Windows setup pages
# the guide shows from the installer-screenshots-windows-x86_64 artifact of CI
# run <run-id>, by default the latest successful CI run on main, into
# docs/images/guide/installer-{type,folder,finish,service}.png. Needs gh and
# network.
set -euo pipefail
cd "$(dirname "$0")/.."
umask 022

if [[ "${1:-}" == installer ]]; then
    run=${2:-$(gh run list --workflow ci.yml --branch main --status success \
        --limit 1 --json databaseId --jq '.[0].databaseId')}
    [[ -n "$run" ]] || {
        echo "screenshots: no successful CI run on main" >&2
        exit 1
    }
    pages=$(mktemp -d)
    trap 'rm -rf "$pages"' EXIT
    gh run download "$run" -n installer-screenshots-windows-x86_64 -D "$pages"
    # Setup walk pages: installation type, folder, the finish page with its
    # boxes ticked; the /SERVICE walk's service page.
    for pair in setup-3:type setup-4:folder setup-7-set:finish elevated-3:service; do
        shopt -s nullglob
        found=("$pages"/[0-9][0-9]-"${pair%%:*}".png)
        shopt -u nullglob
        [[ ${#found[@]} -eq 1 ]] || {
            echo "screenshots: run $run has no setup page ${pair%%:*}" >&2
            exit 1
        }
        cp "${found[0]}" "docs/images/guide/installer-${pair#*:}.png"
    done
    echo "copied from run $run"
    ls -l docs/images/guide/installer-*.png
    exit 0
fi
[[ "$(uname -s)" == Linux ]] || {
    echo "screenshots: runs on Linux" >&2
    exit 1
}
command -v xvfb-run >/dev/null || {
    echo "screenshots: xvfb-run not found; run scripts/install-gtk-deps.sh" >&2
    exit 1
}

demo=/tmp/qconvoy-demo
mkdir -m 700 "$demo"
trap 'rm -rf "$demo"' EXIT
mkdir -p docs/images/guide
cargo test -p qconvoy-gtk --test shots --no-run
env -u WAYLAND_DISPLAY -u GTK_THEME -u GDK_SCALE -u GDK_DPI_SCALE \
    LC_ALL=C.UTF-8 GSK_RENDERER=cairo \
    XDG_CONFIG_HOME="$demo/xdg/config" XDG_CACHE_HOME="$demo/xdg/cache" \
    XDG_DATA_HOME="$demo/xdg/data" XDG_STATE_HOME="$demo/xdg/state" \
    QCONVOY_SCREENSHOTS="$PWD/docs/images" QCONVOY_SCREENSHOTS_DEMO="$demo" \
    xvfb-run -a -s "-screen 0 1920x1080x24" cargo test -p qconvoy-gtk --test shots
ls -l docs/images docs/images/guide
