# shellcheck shell=bash
# The command palette of each program over the profile cap, 256 profiles,
# in a restart of the program over its own settings.

# Writes 256 profiles named "long 000" to "long 255" over program GC_PROG's
# profile file.
cl_seed() {
    local i
    {
        echo "version = 1"
        for i in $(seq 0 255); do
            printf '[[profile]]\nid = "%016x"\nname = "long %03d"\n' $((i + 1)) "$i"
        done
    } >"$GC_SETTINGS/$GC_APP-profiles.toml"
}

# Opens the palette at 256 profiles: the last profile is found by typing,
# hovering a disabled entry shows its reason, and the program logs no stall.
cc_palette_long() {
    local word=cancel name=Cancel prefix=Connect log lines x y
    [[ $GC_PROG == receive ]] && word=stop name=Stop prefix=Receive
    log=$GC_OUT/$GC_SERVER/$GC_APP.log
    if kill -0 "$GC_PID" 2>/dev/null; then
        gc_stop TERM >/dev/null
    fi
    cl_seed
    lines=$(wc -l <"$log")
    gc_start "$GC_PROG" || {
        gc_result "palette at 256 profiles" FAIL "" "no window"
        return
    }
    inp key ctrl+shift+p
    gc_wait_top "Command Palette" 5 || {
        gc_result "palette at 256 profiles" FAIL "" "no palette"
        return
    }
    inp type cfu
    sleep 0.5
    inp key ctrl+a
    inp type "long 255"
    if gc_until 3 probe find --app "$GC_APP" --title "Command Palette" --role "list item" \
        --name "$prefix: long 255"; then
        gc_result "palette at 256 profiles finds the last profile by typing" PASS \
            "$(gc_shot "$GC_PROG-palette-long")"
    else
        gc_result "palette at 256 profiles finds the last profile by typing" FAIL \
            "$(gc_shot "$GC_PROG-palette-long")"
    fi
    inp key ctrl+a
    inp type "$word"
    sleep 0.5
    gc_shot "$GC_PROG-palette-long-before" >/dev/null
    read -r x y < <(probe point --app "$GC_APP" --title "Command Palette" --role "list item" \
        --name "$name") || x=0 y=0
    inp move "$x" "$y"
    sleep 1.5
    # The tooltip shows below the row, which the hover highlights itself.
    if "$GC_DIR/pixels.py" diff "$GC_OUT/$GC_SERVER/$GC_PROG-palette-long-before.png" \
        "$(gc_shot "$GC_PROG-palette-long-tooltip")" "$((x - 50))" "$((y + 18))" 400 60 >/dev/null; then
        gc_result "hovering a disabled palette entry shows a tooltip" PASS \
            "$GC_OUT/$GC_SERVER/$GC_PROG-palette-long-tooltip.png"
    else
        gc_result "hovering a disabled palette entry shows a tooltip" FAIL \
            "$GC_OUT/$GC_SERVER/$GC_PROG-palette-long-tooltip.png" "no change at the pointer"
    fi
    inp key Escape
    gc_wait_top_gone "Command Palette" 2
    gc_park
    if tail -n "+$((lines + 1))" "$log" | grep -E "UI (loop has not run a probe|task .* took)" \
        >"$GC_OUT/$GC_SERVER/$GC_PROG-palette-long-stalls.txt"; then
        gc_result "palette at 256 profiles logs no stall" FAIL \
            "$GC_OUT/$GC_SERVER/$GC_PROG-palette-long-stalls.txt"
    else
        gc_result "palette at 256 profiles logs no stall" PASS
    fi
    gc_stop TERM >/dev/null
}

long_cases() {
    local p
    for p in receive send; do
        gc_names "$p"
        gc_case palette-long cc_palette_long
    done
}
