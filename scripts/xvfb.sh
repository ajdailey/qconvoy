#!/usr/bin/env bash
# Runs its arguments under `xvfb-run` on a 1280x1024x24 screen with
# WAYLAND_DISPLAY unset, so the GTK display tests run on their own X server
# and open no window on the desktop. A missing xvfb-run fails rather than
# skipping them.
set -euo pipefail
command -v xvfb-run >/dev/null || {
    echo "xvfb: xvfb-run not found; run scripts/install-gtk-deps.sh" >&2
    exit 1
}
exec env -u WAYLAND_DISPLAY xvfb-run -a -s "-screen 0 1280x1024x24" "$@"
