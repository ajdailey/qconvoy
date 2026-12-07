#!/usr/bin/env bash
# Fails if a model or controller crate reaches a GUI toolkit crate, or
# `windows-sys` with a user-interface or graphics feature. `windows-sys`
# without those features is the system-call layer that signal, socket and
# file-lock crates use, and is allowed. Fails too if the CLI reaches an HTTP
# or TLS client: only the GUI programs make the update check.
set -euo pipefail
cd "$(dirname "$0")/.."

core_crates=(qconvoy-proto qconvoy-core qconvoy-sys qconvoy-app qconvoy-cli)
gui='^(gtk4|gdk4|glib|gio|windows|objc2|objc2-[a-z-]+|block2|dispatch2) '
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
http='^(ureq|ureq-proto|rustls|ring|aws-lc-rs|aws-lc-sys|hyper|reqwest|native-tls|openssl|curl|attohttpc|minreq) '
hits=$(cargo tree -p qconvoy-cli -e normal,build --prefix none --target all \
    | grep -E "$http" | sort -u || true)
if [[ -n "$hits" ]]; then
    echo "check-mvc: qconvoy-cli reaches an HTTP or TLS client:" >&2
    echo "$hits" >&2
    status=1
fi
exit $status
