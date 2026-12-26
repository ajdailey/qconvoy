#!/usr/bin/env bash
# Runs, in a release build, the display cases whose 100 ms bound is asserted
# only there: the row-cap cases on every platform, the zoom on Windows and
# macOS, the Received log on macOS and Linux, and the GTK palette and
# switcher and Licenses, on Linux under xvfb.sh. Any arguments go to cargo test before the case
# filter.
set -euo pipefail
cd "$(dirname "$0")/.."
case "$(uname -s)" in
MINGW* | MSYS* | CYGWIN*)
    exec cargo test --release --locked -p qconvoy-win --test gui "$@" -- \
        row_cap a_zoom_keeps_the_window_icons
    ;;
Darwin)
    exec cargo test --release --locked -p qconvoy-mac --test gui "$@" -- \
        row_cap a_zoom_keeps_the_task_bound the_received_log_keeps_its_cap
    ;;
*)
    exec scripts/xvfb.sh cargo test --release --locked -p qconvoy-gtk --test gui "$@" -- \
        row_cap lists_at_the_profile_cap licenses_open the_received_log_keeps_its_cap
    ;;
esac
