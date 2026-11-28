#!/usr/bin/env bash
# Fails if a model or controller crate reaches a GUI toolkit crate, or
# `windows-sys` with a user-interface or graphics feature. `windows-sys`
# without those features is the system-call layer that signal, socket and
# file-lock crates use, and is allowed.
set -euo pipefail
cd "$(dirname "$0")/.."

core_crates=(qconvoy-proto qconvoy-core qconvoy-sys qconvoy-app qconvoy-cli)
gui='^(gtk4|gdk4|glib|gio|windows|objc2|objc2-app-kit|objc2-foundation) '
gui_feature='^windows-sys feature "(Win32_UI|Win32_Graphics)'

status=0
for crate in "${core_crates[@]}"; do
    if ! cargo metadata --format-version 1 --no-deps \
        | grep -q "\"name\":\"$crate\""; then
        continue
    fi
    hits=$(cargo tree -p "$crate" -e normal,build,features --prefix none \
        --target all | grep -E "$gui|$gui_feature" | sort -u || true)
    if [[ -n "$hits" ]]; then
        echo "check-mvc: $crate reaches GUI crates or features:" >&2
        echo "$hits" >&2
        status=1
    fi
done
exit $status
