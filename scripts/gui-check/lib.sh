# shellcheck shell=bash
# Shared by the gui-check drivers: the private session, the display servers,
# the programs under test, result lines. Sourced by run.sh, never run.

GC_DIR=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
export GC_DIR
export PYTHONDONTWRITEBYTECODE=1
GC_REPO=$(cd "$GC_DIR/../.." && pwd)
GC_BIN=${QCONVOY_BIN:-$GC_REPO/target/debug}
GC_PIDS=()
GC_W=${GC_W:-1280}
GC_H=${GC_H:-900}

gc_log() {
    printf '%s %s %s\n' "$(date +%T)" "${GC_SERVER:-}" "$*" >&2
}

probe() { timeout 60 "$GC_DIR/probe.py" "$@"; }
inp() { "$GC_DIR/input.sh" "$@"; }

# Waits up to $1 seconds for the command after it to succeed.
gc_until() {
    local end=$((SECONDS + $1))
    shift
    while ((SECONDS < end)); do
        "$@" >/dev/null 2>&1 && return 0
        sleep 0.2
    done
    "$@" >/dev/null 2>&1
}

# One result line: case, PASS, FAIL or N/A, evidence path, detail.
gc_result() {
    printf '%s\t%s\t%s\t%s\t%s\t%s\n' "$GC_SERVER" "$GC_PROG" "$1" "$2" "${3:-}" "${4:-}" \
        >>"$GC_OUT/results.tsv"
    gc_log "$GC_PROG $1: $2 ${4:-}"
}

# Kills every process this run started, then the run's temp tree.
gc_cleanup() {
    local pid
    for pid in "${GC_PIDS[@]+"${GC_PIDS[@]}"}"; do
        kill "$pid" 2>/dev/null
    done
    sleep 0.5
    for pid in "${GC_PIDS[@]+"${GC_PIDS[@]}"}"; do
        kill -9 "$pid" 2>/dev/null
    done
    GC_PIDS=()
    if [[ -n ${GC_DBUS_PID:-} ]]; then
        kill "$GC_DBUS_PID" 2>/dev/null
        GC_DBUS_PID=
    fi
    # Bus clients started by activation exit with the bus; wait for them so
    # the tree can go.
    sleep 1
    if [[ -n ${GC_TMP:-} && -d $GC_TMP ]]; then
        rm -rf "$GC_TMP"
        GC_TMP=
    fi
    return 0
}

# A private home, runtime directory and session bus under a fresh temp
# directory. The bus starts only the accessibility bus and dconf, so no
# portal, keyring or gvfs runs, and dconf writes land in the private home.
# Opening a folder or a URL runs a recorder in place of a file manager or a
# browser; run.sh adds a FileManager1 stand-in for Show in Folder.
gc_session() {
    GC_TMP=$(mktemp -d "${TMPDIR:-/tmp}/qconvoy-gui-check.XXXXXX")
    local home=$GC_TMP/home
    mkdir -p "$home/.config" "$home/.local/share/applications" "$home/.cache" \
        "$GC_TMP/run" "$GC_TMP/services" "$GC_TMP/work"
    chmod 700 "$GC_TMP/run"
    export HOME=$home XDG_RUNTIME_DIR=$GC_TMP/run XDG_CONFIG_HOME=$home/.config \
        XDG_DATA_HOME=$home/.local/share XDG_CACHE_HOME=$home/.cache GC_TMP
    export GTK_A11Y=atspi NO_AT_BRIDGE=0 GIO_USE_VFS=local GSETTINGS_BACKEND=dconf
    unset DISPLAY WAYLAND_DISPLAY SWAYSOCK DBUS_SESSION_BUS_ADDRESS
    printf '[D-BUS Service]\nName=org.a11y.Bus\nExec=/usr/libexec/at-spi-bus-launcher\n' \
        >"$GC_TMP/services/org.a11y.Bus.service"
    printf '[D-BUS Service]\nName=ca.desrt.dconf\nExec=/usr/libexec/dconf-service\n' \
        >"$GC_TMP/services/ca.desrt.dconf.service"
    cat >"$GC_TMP/bus.conf" <<CONF
<!DOCTYPE busconfig PUBLIC "-//freedesktop//DTD D-Bus Bus Configuration 1.0//EN"
 "http://www.freedesktop.org/standards/dbus/1.0/busconfig.dtd">
<busconfig>
  <type>session</type>
  <listen>unix:dir=$GC_TMP/run</listen>
  <servicedir>$GC_TMP/services</servicedir>
  <policy context="default">
    <allow send_destination="*" eavesdrop="true"/>
    <allow eavesdrop="true"/>
    <allow own="*"/>
  </policy>
</busconfig>
CONF
    local out
    out=$(dbus-daemon --config-file="$GC_TMP/bus.conf" --fork --print-address=1 --print-pid=1)
    DBUS_SESSION_BUS_ADDRESS=$(sed -n 1p <<<"$out")
    GC_DBUS_PID=$(sed -n 2p <<<"$out")
    export DBUS_SESSION_BUS_ADDRESS
    # No caret blink and no animation, so two screenshots differ only by
    # what the input changed.
    mkdir -p "$home/.config/gtk-4.0"
    printf '[Settings]\ngtk-cursor-blink=false\ngtk-enable-animations=false\n' \
        >"$home/.config/gtk-4.0/settings.ini"
    gsettings set org.gnome.desktop.interface cursor-blink false
    gsettings set org.gnome.desktop.interface enable-animations false
    GC_LAUNCHED=$GC_TMP/launched.log
    : >"$GC_LAUNCHED"
    printf '#!/bin/sh\nprintf "%%s\\n" "$*" >>%s\n' "$GC_LAUNCHED" >"$GC_TMP/recorder.sh"
    chmod 755 "$GC_TMP/recorder.sh"
    printf '[Desktop Entry]\nType=Application\nName=Recorder\nExec=%s %%U\n%s\n' \
        "$GC_TMP/recorder.sh" \
        "MimeType=inode/directory;x-scheme-handler/http;x-scheme-handler/https;text/html;text/plain;" \
        >"$home/.local/share/applications/gc-recorder.desktop"
    {
        echo "[Default Applications]"
        for m in inode/directory x-scheme-handler/http x-scheme-handler/https text/html text/plain; do
            echo "$m=gc-recorder.desktop"
        done
    } >"$home/.config/mimeapps.list"
}

# Starts the display server GC_SERVER names (x11 or wayland) and points the
# programs at it. Wayland input goes through vinput.py.
gc_display() {
    local i
    if [[ $GC_SERVER == x11 ]]; then
        exec 5>"$GC_TMP/displayfd"
        Xvfb -displayfd 5 -screen 0 "${GC_W}x${GC_H}x24" -nolisten tcp >"$GC_TMP/xvfb.log" 2>&1 &
        GC_PIDS+=($!)
        exec 5>&-
        for i in $(seq 50); do
            [[ -s $GC_TMP/displayfd ]] && break
            sleep 0.1
        done
        [[ -s $GC_TMP/displayfd ]] || return 1
        export DISPLAY=:$(tr -d '\n' <"$GC_TMP/displayfd") GDK_BACKEND=x11
        return 0
    fi
    cat >"$GC_TMP/sway.conf" <<CONF
output HEADLESS-1 resolution ${GC_W}x${GC_H} position 0 0
xwayland disable
default_border none
focus_follows_mouse no
seat seat0 hide_cursor 0
assign [app_id="io.github.ajdailey.qconvoy.Receive"] workspace 2
assign [app_id="io.github.ajdailey.qconvoy.Send"] workspace 1
for_window [app_id="org.gnome.Nautilus"] floating enable, resize set 520 360, move position 740 520
CONF
    env WLR_BACKENDS=headless WLR_RENDERER=pixman WLR_LIBINPUT_NO_DEVICES=1 \
        sway -c "$GC_TMP/sway.conf" >"$GC_TMP/sway.log" 2>&1 &
    GC_PIDS+=($!)
    for i in $(seq 100); do
        compgen -G "$XDG_RUNTIME_DIR/wayland-*.lock" >/dev/null \
            && compgen -G "$XDG_RUNTIME_DIR/sway-ipc.*.sock" >/dev/null && break
        sleep 0.1
    done
    local lock
    lock=$(compgen -G "$XDG_RUNTIME_DIR/wayland-*.lock" | head -1) || return 1
    WAYLAND_DISPLAY=$(basename "${lock%.lock}")
    SWAYSOCK=$(compgen -G "$XDG_RUNTIME_DIR/sway-ipc.*.sock" | head -1)
    export WAYLAND_DISPLAY SWAYSOCK GDK_BACKEND=wayland
    mkfifo "$GC_TMP/vin.cmd" "$GC_TMP/vin.ack"
    "$GC_DIR/vinput.py" "$GC_TMP/vin.cmd" "$GC_TMP/vin.ack" "$GC_W" "$GC_H" \
        >"$GC_TMP/vinput.log" 2>&1 &
    GC_PIDS+=($!)
    for i in $(seq 50); do
        grep -q ready "$GC_TMP/vinput.log" && return 0
        sleep 0.1
    done
    cat "$GC_TMP/vinput.log" >&2
    return 1
}

# Points GC_PROG, GC_APP, GC_TITLE, GC_SETTINGS at program $1 (send or
# receive) and GC_PID at its running process.
gc_names() {
    GC_PROG=$1
    GC_APP=qconvoy-$1
    if [[ $1 == send ]]; then GC_TITLE="QConvoy Send"; else GC_TITLE="QConvoy Receive"; fi
    GC_SETTINGS=$GC_TMP/settings-$1
    local v=GC_PID_$1
    GC_PID=${!v:-}
}

# Brings program $1's main window forward with the keyboard focus. On
# Wayland each program has its own sway workspace.
gc_use() {
    gc_names "$1"
    if [[ $GC_SERVER == x11 ]]; then
        xdotool search --sync --onlyvisible --name "^$GC_TITLE\$" windowraise windowfocus --sync \
            >/dev/null 2>&1
    else
        swaymsg -q "[title=\"^$GC_TITLE\$\"] focus"
    fi
    gc_park
    sleep 0.3
}

# Starts program $1 (send or receive) with settings in GC_TMP and waits for
# its window to hold the focus.
gc_start() {
    gc_names "$1"
    # The main window fills the screen on both servers, so tables show more
    # than four rows and coordinates match; sway tiles it to that size.
    mkdir -p "$GC_SETTINGS"
    [[ -f $GC_SETTINGS/$GC_APP.toml ]] \
        || printf '[window]\nwidth = %s\nheight = %s\n' "$GC_W" "$GC_H" >"$GC_SETTINGS/$GC_APP.toml"
    "$GC_BIN/$GC_APP" --settings "$GC_SETTINGS" >>"$GC_OUT/$GC_SERVER/$GC_APP.log" 2>&1 &
    GC_PID=$!
    GC_PIDS+=("$GC_PID")
    printf -v "GC_PID_$1" '%s' "$GC_PID"
    gc_until 20 probe wait --app "$GC_APP" --title "$GC_TITLE" --role frame --name "$GC_TITLE" \
        --timeout 1 || return 1
    if [[ $GC_SERVER == x11 ]]; then
        xdotool search --sync --onlyvisible --name "^$GC_TITLE\$" windowfocus --sync >/dev/null 2>&1
    else
        swaymsg -q "workspace $([[ $1 == send ]] && echo 1 || echo 2)"
    fi
    gc_park
    gc_until 10 probe focus --app "$GC_APP" || return 1
    GC_CURSOR0=$(gc_cursor idle)
}

# Identity of the cursor shape at the parked pointer; $1 names the
# screenshot on Wayland.
gc_cursor() {
    local x=$((GC_W - 140)) y=$((GC_H - 14))
    inp cursor "$GC_OUT/$GC_SERVER/$GC_PROG-cursor-$1.png" "$x" "$y"
}

# Rests the pointer on the main window's status bar, away from every
# control. Xvfb has no window manager, so X11 focus follows the pointer once
# a popup returns it.
gc_park() {
    inp move $((GC_W - 140)) $((GC_H - 14))
    if [[ $GC_SERVER == x11 ]]; then
        # With no other window open, give the main window the focus back:
        # without a window manager nothing does when a dialog closes.
        if [[ -n ${GC_TITLE:-} && $(gc_tops | wc -l) -le 1 ]]; then
            xdotool search --onlyvisible --name "^$GC_TITLE\$" windowfocus >/dev/null 2>&1
            sleep 0.1
        fi
    fi
}

# Ends program GC_PID with signal $1 and prints its exit code.
gc_stop() {
    local code=0
    kill "-${1:-TERM}" "$GC_PID" 2>/dev/null
    wait "$GC_PID" || code=$?
    echo "$code"
}

# Toplevel titles of the program, one per line.
gc_tops() {
    probe tops --app "$GC_APP" | cut -f2
}

gc_has_top() {
    gc_tops | grep -qxF "$1"
}

# Waits for the toplevel titled $1; fails after $2 seconds (default 5).
gc_wait_top() {
    gc_until "${2:-5}" gc_has_top "$1"
}

gc_wait_top_gone() {
    local end=$((SECONDS + ${2:-5}))
    while ((SECONDS < end)); do
        gc_has_top "$1" || return 0
        sleep 0.2
    done
    ! gc_has_top "$1"
}

# Closes every toplevel but the main window: Escape, then Tab and Escape
# for a window whose field keeps Escape.
gc_close_extra() {
    local t n
    for n in 1 2 3; do
        t=$(gc_tops | grep -vxF "$GC_TITLE" | tail -1) || true
        [[ -z $t ]] && return 0
        inp key Escape
        gc_wait_top_gone "$t" 2 && continue
        inp key Tab
        inp key Escape
        gc_wait_top_gone "$t" 2
    done
    [[ -z $(gc_tops | grep -vxF "$GC_TITLE") ]]
}

# The focused object, as probe.py prints it.
gc_focus() {
    probe focus --app "$GC_APP"
}

# The status line: the label described as the program's status.
GC_STATUS=(--role label --desc "What the program is doing")

# Text of the status line.
gc_status() {
    probe text --app "$GC_APP" --title "$GC_TITLE" "${GC_STATUS[@]}"
}

gc_status_has() {
    gc_status | grep -qF -- "$1"
}

# Clicks the object the probe arguments name, at its center.
gc_click() {
    local x y
    read -r x y < <(probe point --app "$GC_APP" "$@") || return 1
    inp click "$x" "$y"
    sleep 0.3
}

# Focuses the text field named $1 by a click and selects its text.
gc_field() {
    gc_click --title "$GC_TITLE" --name "$1" --role text || return 1
    inp key ctrl+a
}

# Sets the text field named $1 to $2 through the clipboard.
gc_set_field() {
    gc_field "$1" || return 1
    inp clip-set "$2"
    inp key ctrl+v
    sleep 0.3
}

# Picks path $2 in the file chooser titled $1: Ctrl+L, paste, Delete,
# Enter. Delete drops the location field's inline completion, which would
# otherwise extend a folder path to the common prefix of its entries; a
# folder chooser creates a folder of that name and returns it.
gc_choose() {
    gc_wait_top "$1" 8 || return 1
    sleep 0.5
    inp clip-set "$2"
    inp key ctrl+l
    sleep 0.3
    inp key ctrl+a
    inp key ctrl+v
    sleep 0.6
    inp key Delete
    inp key Return
    gc_wait_top_gone "$1" 5 || return 1
    gc_park
}

# Screenshot $1 under the server's evidence directory; prints its path.
gc_shot() {
    local f=$GC_OUT/$GC_SERVER/$1.png
    inp shot "$f" 2>/dev/null
    echo "$f"
}

# Rows of the table named $1, one name per line.
gc_rows() {
    probe rows --app "$GC_APP" --title "$GC_TITLE" --name "$1" | cut -f1 | sed 1d
}

# The free TCP port the kernel picks for a bind to port 0.
gc_free_port() {
    python3 -c 'import socket; s=socket.socket(); s.bind(("127.0.0.1",0)); print(s.getsockname()[1])'
}

# Runs case function $2 when its name $1 matches GC_CASES, then returns the
# program to its main window with the pointer parked.
gc_case() {
    [[ $1 =~ $GC_CASES ]] || return 0
    gc_log "case $1"
    $2
    gc_close_extra >/dev/null 2>&1
    gc_park
}

# Role of the focused object.
gc_focus_role() {
    gc_focus | cut -f1
}

# Files, folders and throwaway keys the cases use, under GC_TMP/work.
gc_fixtures() {
    W=$GC_TMP/work
    mkdir -p "$W/files" "$W/many" "$W/landing" "$W/staging" "$W/export" "$W/keys" "$W/drag"
    local i
    for i in a b c; do
        echo "fixture $i" >"$W/files/$i.txt"
    done
    for i in $(seq -w 1 30); do
        echo "row $i" >"$W/many/g$i.txt"
    done
    for i in 1 2; do
        echo "dragged $i" >"$W/drag/dropped-$i.txt"
    done
    # Long enough to stop mid-transfer: a debug build on loopback moves
    # about 6 MB/s (measured under Xvfb).
    truncate -s 128M "$W/files/big.bin"
    "$GC_BIN/qconvoy" keygen "$W/keys/drop.key" >/dev/null
    mkfifo "$W/keys/fifo.key"
    export W
}

# report.md from results.tsv and timing.txt.
gc_report() {
    local r=$GC_OUT/report.md
    {
        echo "# gui-check report"
        echo
        echo "Run $(date '+%Y-%m-%d %H:%M'), binaries $GC_BIN, $(git -C "$GC_REPO" rev-parse --short HEAD)."
        echo
        echo "| Server | Seconds |"
        echo "|---|---|"
        sed 's/ / | /; s/^/| /; s/$/ |/' "$GC_OUT/timing.txt"
        echo
        echo "| Server | Program | Case | Result | Evidence | Detail |"
        echo "|---|---|---|---|---|---|"
        sed "s#$GC_OUT/##g; s/|/\\\\|/g; s/\t/ | /g; s/^/| /; s/\$/ |/" "$GC_OUT/results.tsv"
        echo
        printf 'PASS %s, FAIL %s, N/A %s\n' \
            "$(grep -c $'\tPASS\t' "$GC_OUT/results.tsv")" \
            "$(grep -c $'\tFAIL\t' "$GC_OUT/results.tsv")" \
            "$(grep -c $'\tN/A\t' "$GC_OUT/results.tsv")"
    } >"$r"
}
