#!/usr/bin/env bash
# Fails if a model or controller crate reaches a GUI toolkit crate.
set -euo pipefail
cd "$(dirname "$0")/.."

core_crates=(qconvoy-proto qconvoy-core qconvoy-app qconvoy-cli)
gui='^(gtk4|gdk4|glib|gio|windows|windows-sys|objc2|objc2-app-kit|objc2-foundation)$'

status=0
for crate in "${core_crates[@]}"; do
    if ! cargo metadata --format-version 1 --no-deps \
        | grep -q "\"name\":\"$crate\""; then
        continue
    fi
    hits=$(cargo tree -p "$crate" -e normal,build --prefix none --format '{p}' \
        --target all | awk '{print $1}' | grep -E "$gui" | sort -u || true)
    if [[ -n "$hits" ]]; then
        echo "check-mvc: $crate reaches GUI crates:" $hits >&2
        status=1
    fi
done
exit $status
