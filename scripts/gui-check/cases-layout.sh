# shellcheck shell=bash
# Layout screenshots: every window and dialog of each program at GDK_SCALE
# 1 and 2, at the minimum window size and at the screen size, in Light and
# Dark, the main window also zoomed in and out. Each program runs in its own
# settings directory with a profile named at the profile name cap.
# Screenshots land in layout/ as PROGRAM-WINDOW-THEME-sSCALE-SIZE.png.

LY_LONG="Layout check profile with a long name to fill the switcher field to its end"

# Starts program $1 at scale $2 with window size $3 (min or max).
ly_start() {
    local dir=$GC_TMP/layout-$1-$2-$3 w=1 h=1
    gc_names "$1"
    if [[ $3 == max ]]; then
        w=$((GC_W / $2))
        h=$((GC_H / $2))
    fi
    rm -rf "$dir"
    mkdir -p "$dir"
    printf '[window]\nwidth = %s\nheight = %s\n' "$w" "$h" >"$dir/$GC_APP.toml"
    printf 'version = 1\n[[profile]]\nid = "%016x"\nname = "%s"\n' 1 "$LY_LONG" \
        >"$dir/$GC_APP-profiles.toml"
    GDK_SCALE=$2 "$GC_BIN/$GC_APP" --settings "$dir" >>"$GC_OUT/$GC_SERVER/$GC_APP-layout.log" 2>&1 &
    GC_PID=$!
    GC_PIDS+=("$GC_PID")
    gc_until 20 probe wait --app "$GC_APP" --title "$GC_TITLE" --role frame --name "$GC_TITLE" \
        --timeout 1 || return 1
    xdotool search --sync --onlyvisible --name "^$GC_TITLE\$" windowfocus --sync >/dev/null 2>&1
    gc_park
    sleep 1
}

# Screenshot named $1 under layout/.
ly_shot() {
    mkdir -p "$GC_OUT/$GC_SERVER/layout"
    inp shot "$GC_OUT/$GC_SERVER/layout/$1.png" 2>/dev/null
}

# Opens a window by key $2, waits for toplevel $3, takes shot $1, closes it.
ly_dialog() {
    inp key "$2"
    if gc_wait_top "$3" 5; then
        sleep 0.7
        ly_shot "$1"
        gc_close_extra >/dev/null 2>&1
    else
        gc_result "layout: $1 opens" FAIL "" "no window titled $3"
    fi
    gc_park
}

# Every shot of program $1 at scale $2 and size $3.
ly_program() {
    local prog=$1 s=$2 size=$3 theme key tag version
    ly_start "$prog" "$s" "$size" || {
        gc_result "layout: $prog at scale $s ($size)" FAIL "" "no window"
        return
    }
    version=$("$GC_BIN/qconvoy" --version | awk '{print $NF}')
    if probe find --app "$GC_APP" --title "$GC_TITLE" --name "Key fingerprint" --role text >/dev/null; then
        gc_result "layout: the fingerprint is a text field named Key fingerprint" PASS
    else
        gc_result "layout: the fingerprint is a text field named Key fingerprint" FAIL
    fi
    if probe find --app "$GC_APP" --title "$GC_TITLE" --name Port --role text >/dev/null; then
        gc_result "layout: the port field is named Port" PASS
    else
        gc_result "layout: the port field is named Port" FAIL
    fi
    for theme in light dark; do
        key=ctrl+shift+1
        [[ $theme == dark ]] && key=ctrl+shift+2
        inp key "$key"
        sleep 1
        tag=$theme-s$s-$size
        ly_shot "$prog-main-$tag"
        inp key ctrl+equal
        inp key ctrl+equal
        sleep 1
        ly_shot "$prog-main-zoomin-$tag"
        inp key ctrl+0
        inp key ctrl+minus
        inp key ctrl+minus
        sleep 1
        ly_shot "$prog-main-zoomout-$tag"
        inp key ctrl+0
        sleep 0.5
        [[ $size == max ]] || continue
        ly_dialog "$prog-shortcuts-$tag" ctrl+slash "Keyboard Shortcuts"
        ly_dialog "$prog-palette-$tag" ctrl+shift+p "Command Palette"
        ly_dialog "$prog-about-$tag" shift+F1 "$GC_TITLE $version"
        ly_dialog "$prog-manage-$tag" ctrl+shift+m "Manage Profiles"
        ly_dialog "$prog-saveas-$tag" ctrl+shift+s "Save Profile As"
        ly_dialog "$prog-log-$tag" ctrl+l "Log"
        ly_dialog "$prog-cli-$tag" ctrl+F1 "Command-Line Options"
        [[ $prog == send ]] && ly_dialog "$prog-enterkey-$tag" ctrl+shift+k "Enter Key"
    done
    gc_result "layout: $prog at scale $s ($size)" PASS "$GC_OUT/$GC_SERVER/layout"
    gc_stop TERM >/dev/null
}

# The layout group runs on X11 only: GDK_SCALE sets the scale there without
# a compositor.
layout_cases() {
    [[ $GC_SERVER == x11 ]] || return 0
    local prog s size
    for prog in receive send; do
        for s in 1 2; do
            for size in min max; do
                ly_program "$prog" "$s" "$size"
            done
        done
    done
}
