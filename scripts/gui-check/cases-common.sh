# shellcheck shell=bash
# Cases both programs share. Each records its own result lines and leaves
# the program at its main window. GC_PROG, GC_APP, GC_TITLE, GC_SETTINGS
# name the running program.

PX=$GC_DIR/pixels.py

# Mean luminance of the main window's status bar strip: under 0.3 dark.
cc_window_luma() {
    local shot x y w h
    shot=$(gc_shot "$1")
    read -r x y w h < <(probe rect --app "$GC_APP" --title "$GC_TITLE" "${GC_STATUS[@]}")
    "$PX" luma "$shot" "$x" "$y" "$((w / 2))" "$h"
}

cc_is_dark() {
    local l
    l=$(cc_window_luma "$1")
    awk -v l="$l" 'BEGIN { exit !(l < 0.3) }'
}

cc_menu_f10() {
    inp key F10
    if gc_until 3 test "$(gc_focus_role)" = "menu item"; then
        local name
        name=$(probe parent --app "$GC_APP" --role menu | cut -f2)
        gc_result "F10 opens the menu bar" PASS "$(gc_shot "$GC_PROG-f10")" "open: $name"
    else
        gc_result "F10 opens the menu bar" FAIL "$(gc_shot "$GC_PROG-f10")" \
            "focus: $(gc_focus | cut -f1,2)"
    fi
    inp key Escape
    sleep 0.3
    # Escape out of the menu leaves focus on the menu bar; a second one
    # returns it to the window.
    if [[ $(gc_focus_role) == "menu item" ]]; then
        inp key Escape
        sleep 0.3
    fi
    if [[ $(gc_focus_role) == "menu item" ]]; then
        gc_result "Escape leaves the menu bar" FAIL "" "focus stays on $(gc_focus | cut -f1,2)"
        inp key Tab
    fi
}

cc_mnemonics() {
    local pair key menu got bad=""
    for pair in alt+f:File alt+e:Edit alt+v:View alt+h:Help; do
        key=${pair%%:*}
        menu=${pair#*:}
        inp key "$key"
        sleep 0.6
        got=$(probe parent --app "$GC_APP" --role menu | cut -f2)
        [[ $got == "$menu" ]] || bad+=" $key->${got:-none}"
        inp key Escape
        inp key Escape
        sleep 0.3
    done
    if [[ -z $bad ]]; then
        gc_result "Alt mnemonics open File, Edit, View, Help" PASS
    else
        gc_result "Alt mnemonics open File, Edit, View, Help" FAIL "" "$bad"
    fi
    # An item's mnemonic inside an open menu.
    inp key alt+h
    sleep 0.5
    inp key k
    if gc_wait_top "Keyboard Shortcuts" 4; then
        gc_result "Alt+H then K opens Keyboard Shortcuts" PASS
    else
        gc_result "Alt+H then K opens Keyboard Shortcuts" FAIL "$(gc_shot "$GC_PROG-mnemonic-k")"
    fi
    gc_close_extra
    inp key alt+v
    sleep 0.5
    inp key t
    sleep 0.5
    inp key d
    sleep 1
    if cc_is_dark "$GC_PROG-mnemonic-dark"; then
        gc_result "Alt+V, T, D selects the Dark theme" PASS
    else
        gc_result "Alt+V, T, D selects the Dark theme" FAIL "$GC_OUT/$GC_SERVER/$GC_PROG-mnemonic-dark.png"
    fi
    inp key ctrl+shift+1
    sleep 0.8
}

# View > Reset Zoom run by Alt+V, R and by F10, Right, Right, R returns the
# focus to the field $1 focused before the menu bar took it.
cc_menu_focus() {
    local field=$1 path k got bad=""
    for path in "alt+v r" "F10 Right Right r"; do
        gc_field "$field"
        for k in $path; do
            inp key "$k"
            sleep 0.4
        done
        sleep 0.6
        got=$(gc_focus | cut -f1,2)
        [[ $(cut -f2 <<<"$got") == "$field" ]] || bad+=" ${path// /,} -> ${got//$'\t'/ }"
    done
    if [[ -z $bad ]]; then
        gc_result "a menu item run from the keyboard returns the focus" PASS
    else
        gc_result "a menu item run from the keyboard returns the focus" FAIL "$(gc_shot "$GC_PROG-menu-focus")" "$bad"
    fi
}

# One window-scope accelerator: key, then the effect it must have.
#   top TITLE      a window titled TITLE opens; Escape closes it
#   status TEXT    the status line holds TEXT
#   launched TEXT  the open recorder gets a URI holding TEXT
#   theme dark|light
#   zoom in|out|reset
#   check NAME     the check box NAME flips
#   logfile        the debug log file starts in the settings folder
cc_accel() {
    local key=$1 kind=$2 arg=${3:-} name="accelerator $1" ok=0 detail="" before after a b
    case $kind in
    top)
        inp key "$key"
        if gc_wait_top "$arg" 6; then
            ok=1
            sleep 0.3
            inp key Escape
            if ! gc_wait_top_gone "$arg" 2; then
                gc_result "Escape closes $arg" FAIL "$(gc_shot "$GC_PROG-escape-$key")" \
                    "focus: $(gc_focus | cut -f1,2)"
                gc_close_extra
            fi
        else
            detail="no window \"$arg\"; open: $(gc_tops | paste -sd,)"
        fi
        ;;
    status)
        inp key "$key"
        gc_until 4 gc_status_has "$arg" && ok=1 || detail="status: $(gc_status)"
        ;;
    launched)
        before=$(wc -l <"$GC_LAUNCHED")
        inp key "$key"
        if gc_until 5 test "$(wc -l <"$GC_LAUNCHED")" -gt "$before"; then
            after=$(tail -1 "$GC_LAUNCHED")
            [[ $after == *"$arg"* ]] && ok=1
            detail="launched $after"
        else
            detail="nothing launched"
        fi
        ;;
    theme)
        inp key "$key"
        sleep 1
        if [[ $arg == dark ]]; then
            cc_is_dark "$GC_PROG-accel-$arg" && ok=1
        else
            cc_is_dark "$GC_PROG-accel-$arg" || ok=1
        fi
        detail="luma $(cc_window_luma "$GC_PROG-accel-$arg")"
        ;;
    zoom)
        before=$(cc_label_width)
        inp key "$key"
        sleep 0.8
        after=$(cc_label_width)
        case $arg in
        in) ((after > before)) && ok=1 ;;
        out) ((after < before)) && ok=1 ;;
        reset) [[ $after == "$GC_ZOOM0" ]] && ok=1 ;;
        esac
        detail="label width $before -> $after"
        ;;
    check)
        before=$(probe find --app "$GC_APP" --title "$GC_TITLE" --name "$arg" --role "check box" | cut -f4)
        inp key "$key"
        sleep 0.6
        after=$(probe find --app "$GC_APP" --title "$GC_TITLE" --name "$arg" --role "check box" | cut -f4)
        [[ $before == *checked* ]] && b=1 || b=0
        [[ $after == *checked* ]] && a=1 || a=0
        ((a != b)) && ok=1
        detail="$before -> $after"
        inp key "$key"
        sleep 0.4
        ;;
    logfile)
        inp key "$key"
        sleep 1
        compgen -G "$GC_SETTINGS/logs/*" >/dev/null && ok=1
        detail="$(find "$GC_SETTINGS/logs" -type f 2>/dev/null | wc -l) file(s) in logs"
        inp key "$key"
        sleep 0.4
        ;;
    esac
    gc_park
    if ((ok)); then
        gc_result "$name" PASS "" "$kind ${arg:-} ${detail:-}"
    else
        gc_result "$name" FAIL "$(gc_shot "$GC_PROG-accel-$key")" "$kind ${arg:-}; $detail"
    fi
}

# Width of the Profile label, which follows the zoom.
cc_label_width() {
    probe rect --app "$GC_APP" --title "$GC_TITLE" --name Profile --role label | cut -d' ' -f3
}

cc_accelerators() {
    GC_ZOOM0=$(cc_label_width)
    local version
    version=$("$GC_BIN/qconvoy" --version | awk '{print $NF}')
    cc_accel ctrl+shift+m top "Manage Profiles"
    cc_accel ctrl+slash top "Keyboard Shortcuts"
    cc_accel ctrl+F1 top "Command-Line Options"
    cc_accel ctrl+l top "Log"
    cc_accel ctrl+shift+p top "Command Palette"
    cc_accel shift+F1 top "$GC_TITLE $version"
    cc_accel ctrl+i top "Import Profile"
    cc_accel ctrl+shift+s top "Save Profile As"
    cc_accel F1 status "The user guide is not installed"
    cc_accel ctrl+j launched "$GC_SETTINGS/logs"
    cc_accel ctrl+shift+j launched "$GC_SETTINGS"
    cc_accel ctrl+shift+b launched "https://"
    # Each theme key from the other state; System follows the private
    # dconf color scheme, which is light here.
    cc_theme_menu l
    cc_accel ctrl+shift+2 theme dark
    cc_accel ctrl+shift+1 theme light
    cc_accel ctrl+shift+2 theme dark
    cc_accel ctrl+shift+3 theme light
    cc_theme_menu l
    cc_accel ctrl+equal zoom in
    cc_accel ctrl+minus zoom out
    cc_accel ctrl+equal zoom in
    cc_accel ctrl+0 zoom reset
    cc_accel ctrl+shift+l logfile
    if [[ $GC_PROG == send ]]; then
        cc_accel ctrl+o top "Add Files"
        cc_accel ctrl+shift+o top "Add Folder"
        cc_accel ctrl+shift+k top "Enter Key"
    else
        cc_accel ctrl+g top "Save Key File"
        cc_accel ctrl+shift+r check "Receive at startup"
    fi
}

# Ctrl+C/X/V/A, Shift+Insert, Shift+Delete, Ctrl+Insert in a text field,
# checked against the system clipboard through xclip or wl-clipboard.
cc_clipboard() {
    local field=$1 bad="" t
    ft() { probe text --app "$GC_APP" --title "$GC_TITLE" --name "$field" --role text; }
    gc_field "$field"
    inp type "typed.example"
    inp key ctrl+a
    inp key ctrl+c
    sleep 0.3
    [[ $(inp clip-get) == typed.example ]] || bad+=" ctrl+c"
    inp clip-set "pasted-one.example"
    inp key ctrl+a
    inp key ctrl+v
    sleep 0.3
    [[ $(ft) == pasted-one.example ]] || bad+=" ctrl+v"
    inp key ctrl+a
    inp key ctrl+x
    sleep 0.3
    t=$(ft)
    [[ -z $t && $(inp clip-get) == pasted-one.example ]] || bad+=" ctrl+x"
    inp clip-set "pasted-two.example"
    inp key shift+Insert
    sleep 0.3
    [[ $(ft) == pasted-two.example ]] || bad+=" shift+Insert"
    inp clip-set "other"
    inp key ctrl+a
    inp key ctrl+Insert
    sleep 0.3
    [[ $(inp clip-get) == pasted-two.example ]] || bad+=" ctrl+Insert"
    inp key ctrl+a
    inp key shift+Delete
    sleep 0.3
    t=$(ft)
    [[ -z $t && $(inp clip-get) == pasted-two.example ]] || bad+=" shift+Delete"
    if [[ -z $bad ]]; then
        gc_result "clipboard keys in $field" PASS "" "Ctrl+C/X/V/A, Shift+Insert, Ctrl+Insert, Shift+Delete"
    else
        gc_result "clipboard keys in $field" FAIL "" "failed:$bad"
    fi
}

# The field's menu by right click (at the pointer), Shift+F10 and the Menu
# key (at the caret: the menu moves with it).
cc_field_menu() {
    local field=$1 fx fy fw fh a b k box x0 x1 px py
    read -r fx fy fw fh < <(probe rect --app "$GC_APP" --title "$GC_TITLE" --name "$field" --role text)
    gc_field "$field"
    inp type "caret.example.test"
    gc_park
    sleep 0.3
    a=$(gc_shot "$GC_PROG-fieldmenu-0")
    for k in shift+F10 Menu; do
        inp key Home
        sleep 0.2
        inp key "$k"
        sleep 0.8
        b=$(gc_shot "$GC_PROG-fieldmenu-$k-home")
        x0=$("$PX" diff "$a" "$b" "$((fx - 40))" "$((fy + fh + 2))" "$((fw + 80))" 300 | cut -d' ' -f1)
        inp key Escape
        sleep 0.3
        inp key End
        sleep 0.2
        inp key "$k"
        sleep 0.8
        b=$(gc_shot "$GC_PROG-fieldmenu-$k-end")
        box=$("$PX" diff "$a" "$b" "$((fx - 40))" "$((fy + fh + 2))" "$((fw + 80))" 300)
        x1=${box%% *}
        inp key Escape
        sleep 0.3
        if [[ -n $x0 && -n $x1 ]] && ((x1 > x0 + 40)); then
            gc_result "$k in $field opens the menu at the caret" PASS "$b" \
                "menu left edge $x0 at Home, $x1 at End"
        else
            gc_result "$k in $field opens the menu at the caret" FAIL "$b" \
                "menu left edge ${x0:-none} at Home, ${x1:-none} at End"
        fi
    done
    px=$((fx + fw * 3 / 4))
    py=$((fy + fh / 2))
    inp click "$px" "$py" 3
    sleep 0.8
    b=$(gc_shot "$GC_PROG-fieldmenu-right-click")
    box=$("$PX" diff "$a" "$b" "$((fx - 40))" "$((fy + fh + 2))" "$((fw + 80))" 300)
    inp key Escape
    gc_park
    read -r x0 _ k _ <<<"${box:-0 0 0 0}"
    if [[ -n $box ]] && ((x0 <= px + 2 && px <= x0 + k)); then
        gc_result "right click in $field opens the menu at the pointer" PASS "$b" "pointer x $px, menu $box"
    else
        gc_result "right click in $field opens the menu at the pointer" FAIL "$b" "pointer x $px, menu ${box:-none}"
    fi
}

# Shift+F10 and the Menu key on a table row open the row menu below the
# focused row at its text edge, with the pointer parked far away; a right
# click opens it at the pointer.
cc_table_menu() {
    local table=$1 row=${2:-2} rx ry rw rh a b k box x y w px
    read -r rx ry rw rh < <(probe rows --app "$GC_APP" --title "$GC_TITLE" --name "$table" \
        | sed -n "$((row + 1))p" | cut -f4)
    [[ -n ${rh:-} ]] || {
        gc_result "row menu keys in $table" FAIL "" "no row $row"
        return
    }
    inp click "$((rx + 40))" "$((ry + rh / 2))"
    gc_park
    sleep 0.4
    a=$(gc_shot "$GC_PROG-rowmenu-0")
    for k in shift+F10 Menu; do
        inp key "$k"
        sleep 0.8
        b=$(gc_shot "$GC_PROG-rowmenu-$k")
        box=$("$PX" diff "$a" "$b" "$rx" "$((ry + rh + 3))" "$rw" 400)
        inp key Escape
        sleep 0.4
        read -r x y w _ <<<"${box:-0 0 0 0}"
        if [[ -n $box ]] && ((y == ry + rh + 3 && x >= rx && x <= rx + 24)); then
            gc_result "$k opens the row menu below the focused row" PASS "$b" \
                "row $rx,$ry ${rw}x$rh; menu $box; pointer parked"
        else
            gc_result "$k opens the row menu below the focused row" FAIL "$b" \
                "row $rx,$ry ${rw}x$rh; menu ${box:-none}"
        fi
    done
    px=$((rx + rw / 3))
    inp click "$px" "$((ry + rh / 2))" 3
    sleep 0.8
    b=$(gc_shot "$GC_PROG-rowmenu-right-click")
    box=$("$PX" diff "$a" "$b" "$((px - 4))" "$((ry + rh + 3))" "$((rw - px + rx))" 400)
    inp key Escape
    gc_park
    read -r x y w _ <<<"${box:-0 0 0 0}"
    if [[ -n $box ]] && ((x <= px + 2)); then
        gc_result "right click opens the row menu at the pointer" PASS "$b" "pointer x $px; menu $box"
    else
        gc_result "right click opens the row menu at the pointer" FAIL "$b" "pointer x $px; menu ${box:-none}"
    fi
}

# Tab and Shift+Tab through the main window: every stop named, none
# disabled, in reading order (top to bottom, then left to right).
cc_tab_order() {
    local f=$GC_OUT/$GC_SERVER/$GC_PROG-tab.tsv first line i
    : >"$f"
    gc_park
    # The first stop after a Tab starts the cycle; the cycle ends where it
    # comes back.
    inp key Tab
    sleep 0.15
    line=$(gc_focus)
    first=$(cut -f1,2,5 <<<"$line")
    printf '%s\n' "$line" >>"$f"
    for i in $(seq 60); do
        inp key Tab
        sleep 0.15
        line=$(gc_focus)
        printf '%s\n' "$line" >>"$f"
        [[ $(cut -f1,2,5 <<<"$line") == "$first" ]] && break
    done
    : >"$f.back"
    for i in $(seq 60); do
        inp key shift+Tab
        sleep 0.15
        line=$(gc_focus)
        printf '%s\n' "$line" >>"$f.back"
        [[ $(cut -f1,2,5 <<<"$line") == "$first" ]] && break
    done
    local verdict
    verdict=$(
        python3 - "$f" "$f.back" <<'PY'
import sys

def load(p):
    out = []
    for line in open(p, encoding="utf-8"):
        f = line.rstrip("\n").split("\t")
        if len(f) < 5:
            out.append(("?", "", "", "", (0, 0, 0, 0), ""))
            continue
        x, y, w, h = (int(v) for v in f[4].split(","))
        out.append((f[0], f[1], f[2], f[3], (x, y, w, h), f[5] if len(f) > 5 else ""))
    return out

fwd, back = load(sys.argv[1]), load(sys.argv[2])
problems = []
for r, n, d, flags, rect, top in fwd:
    if "sensitive" not in flags.split(","):
        problems.append(f"disabled stop {r} {n!r}")
    if not n:
        problems.append(f"unnamed stop {r} at {rect}")
# Reading order: a stop more than half a row above the one before it starts
# a new pass only at the wrap to the top left control.
top_left = min((rect for *_, rect, _ in fwd), key=lambda q: (q[1], q[0]))
for (r0, n0, _, _, a, _), (r1, n1, _, _, b, _) in zip(fwd, fwd[1:-1]):
    if b == top_left:
        continue
    above = b[1] + b[3] / 2 < a[1] - 4
    same_row_left = abs(b[1] - a[1]) <= 4 and b[0] < a[0]
    if above or same_row_left:
        problems.append(f"{n0!r} -> {n1!r} goes back")
# Forward holds the cycle plus its first stop again; Shift+Tab from there
# visits the cycle backwards and ends on that stop.
keys = [(r, n, rect) for r, n, _, _, rect, _ in fwd]
bkeys = [(r, n, rect) for r, n, _, _, rect, _ in back]
if keys[:-1][::-1] != bkeys[: len(keys) - 1]:
    problems.append("Shift+Tab is not the reverse of Tab")
print(f"{len(fwd) - 1} stops; " + ("; ".join(dict.fromkeys(problems)) if problems else "ok"))
PY
    )
    if [[ $verdict == *"; ok" ]]; then
        gc_result "Tab and Shift+Tab order" PASS "$f" "$verdict"
    else
        gc_result "Tab and Shift+Tab order" FAIL "$f" "$verdict"
    fi
}

# Every focusable control of the main window has a name and a role that
# is not a bare container.
cc_names_roles() {
    local f=$GC_OUT/$GC_SERVER/$GC_PROG-controls.tsv bad
    probe controls --app "$GC_APP" --title "$GC_TITLE" >"$f"
    # GTK's drop-down holds a focusable unnamed box inside its named toggle
    # button; Tab does not stop on it.
    bad=$(awk -F'\t' '$2 == "" && $1 != "list" && $1 != "scroll pane" && $1 != "panel" { print $1 " at " $5 }' \
        "$f" | paste -sd';')
    if [[ -z $bad ]]; then
        gc_result "every control has an accessible name and role" PASS "$f" "$(wc -l <"$f") controls"
    else
        gc_result "every control has an accessible name and role" FAIL "$f" "unnamed: $bad"
    fi
}

# The palette lists entries for cfu; a disabled entry (Cancel or Stop
# while idle) carries its reason where a screen reader reads it.
cc_palette() {
    local f=$GC_OUT/$GC_SERVER/$GC_PROG-palette.txt word=cancel name=Cancel
    local reason="Nothing is running" row
    [[ $GC_PROG == receive ]] && word=stop name=Stop reason="The receiver is not running"
    inp key ctrl+shift+p
    gc_wait_top "Command Palette" 5 || {
        gc_result "palette filter cfu" FAIL "" "no palette"
        return
    }
    inp type cfu
    sleep 1
    probe tree --app "$GC_APP" --title "Command Palette" | grep -A4 "list item" >"$f"
    if grep -q "list item" "$f"; then
        gc_result "palette filter cfu lists entries" PASS "$(gc_shot "$GC_PROG-palette-cfu")" \
            "$(awk -F'\t' '$1 ~ /label/ && $2 != "" {print $2}' "$f" | paste -sd' ')"
    else
        gc_result "palette filter cfu lists entries" FAIL "$(gc_shot "$GC_PROG-palette-cfu")"
    fi
    inp key ctrl+a
    inp type "$word"
    sleep 1
    gc_shot "$GC_PROG-palette-disabled" >/dev/null
    # The entry's list item: its name, the reason as description, and no
    # sensitive state.
    row=$(probe find --app "$GC_APP" --title "Command Palette" --role "list item" --name "$name")
    if [[ $(cut -f3 <<<"$row") == "$reason" && $(cut -f4 <<<"$row") != *sensitive* ]]; then
        gc_result "a disabled palette entry exposes its reason" PASS "" "$(cut -f1-4 <<<"$row")"
    else
        gc_result "a disabled palette entry exposes its reason" FAIL \
            "$GC_OUT/$GC_SERVER/$GC_PROG-palette-disabled.png" "list item: ${row:-none}"
    fi
    inp key Escape
    if gc_wait_top_gone "Command Palette" 2; then
        gc_result "Escape in the palette filter closes the palette" PASS
    else
        gc_result "Escape in the palette filter closes the palette" FAIL "" "focus: $(gc_focus | cut -f1,2)"
    fi
}

cc_shortcuts() {
    inp key ctrl+slash
    gc_wait_top "Keyboard Shortcuts" 5 || return
    local all some
    all=$(probe rows --app "$GC_APP" --title "Keyboard Shortcuts" --role list | wc -l)
    inp type zoom
    sleep 0.8
    some=$(probe rows --app "$GC_APP" --title "Keyboard Shortcuts" --role list | wc -l)
    if ((some == 3 && all > some)); then
        gc_result "Keyboard Shortcuts lists and filters" PASS "" "$all rows shown, 3 for zoom"
    else
        gc_result "Keyboard Shortcuts lists and filters" FAIL "$(gc_shot "$GC_PROG-shortcuts")" \
            "$all rows shown, $some for zoom"
    fi
    inp key Escape
    if gc_wait_top_gone "Keyboard Shortcuts" 2; then
        gc_result "Escape in the Keyboard Shortcuts filter closes it" PASS
    else
        gc_result "Escape in the Keyboard Shortcuts filter closes it" FAIL "" "focus: $(gc_focus | cut -f1,2)"
    fi
}

cc_command_line() {
    inp key ctrl+F1
    gc_wait_top "Command-Line Options" 5 || return
    if GC_SCAN="--settings <dir>" probe scan --app "$GC_APP" | grep -q "^Command-Line Options"; then
        gc_result "Command-Line Options shows the options" PASS
    else
        gc_result "Command-Line Options shows the options" FAIL "$(gc_shot "$GC_PROG-cli-options")"
    fi
}

# A FIFO key file is refused at once as not a regular file; the warning
# the refusal logs shows the New warning marker. Show Log first clears any
# earlier marker. $1 holds the program busy and checks the busy cursor.
cc_busy_and_marker() {
    inp key ctrl+l
    gc_wait_top Log 4
    gc_close_extra
    if probe find --app "$GC_APP" --title "$GC_TITLE" --name "New warning" --role "push button" >/dev/null; then
        gc_result "Show Log clears the warning marker" FAIL "$(gc_shot "$GC_PROG-marker-cleared")"
    else
        gc_result "Show Log clears the warning marker" PASS
    fi
    gc_click --title "$GC_TITLE" --name "Browse for key file" --role "push button"
    gc_choose "Choose Key File" "$W/keys/fifo.key"
    if gc_until 2 gc_status_has "not a regular file"; then
        gc_result "a FIFO key file is refused at once" PASS "" "$(gc_status)"
    else
        gc_result "a FIFO key file is refused at once" FAIL "$(gc_shot "$GC_PROG-fifo")" "status: $(gc_status)"
    fi
    if gc_until 5 probe find --app "$GC_APP" --title "$GC_TITLE" --name "New warning" --role "push button"; then
        gc_result "a logged warning shows the marker" PASS "$(gc_shot "$GC_PROG-marker")"
        gc_click --title "$GC_TITLE" --name "New warning" --role "push button"
        if gc_wait_top Log 4 && GC_SCAN="not a regular file" probe scan --app "$GC_APP" | grep -q "^Log"; then
            gc_result "the marker opens the Log with the warning" PASS "$(gc_shot "$GC_PROG-log")"
        else
            gc_result "the marker opens the Log with the warning" FAIL "$(gc_shot "$GC_PROG-log")"
        fi
        gc_close_extra
    else
        gc_result "a logged warning shows the marker" FAIL "$(gc_shot "$GC_PROG-marker")"
    fi
    "$1"
}

# The About icon is the 48 px program icon in the theme's variant.
cc_about() {
    local variant=$1 version shot x y w h got icon=qconvoy
    [[ $GC_PROG == receive ]] && icon=qconvoy-receive
    version=$("$GC_BIN/qconvoy" --version | awk '{print $NF}')
    inp key shift+F1
    gc_wait_top "$GC_TITLE $version" 5 || {
        gc_result "About icon ($variant)" FAIL "" "no About"
        return
    }
    sleep 0.5
    shot=$(gc_shot "$GC_PROG-about-$variant")
    read -r x y w h < <(probe rect --app "$GC_APP" --title "$GC_TITLE $version" --role image)
    if [[ ${w:-0} != 48 || ${h:-0} != 48 ]]; then
        gc_result "About icon ($variant)" FAIL "$shot" "image ${w:-?}x${h:-?}"
        return
    fi
    got=$("$PX" icon "$shot" "$x" "$y" 48 48 "$GC_REPO/assets/icons/app/$icon-light.svg" \
        "$GC_REPO/assets/icons/app/$icon.svg")
    if [[ $got == "$variant "* ]]; then
        gc_result "About icon is 48 px in the $variant variant" PASS "$shot" "$got"
    else
        gc_result "About icon is 48 px in the $variant variant" FAIL "$shot" "$got"
    fi
}

# Contrast of every enabled label of the main window from the pixels.
cc_contrast() {
    local variant=$1 shot f
    f=$GC_OUT/$GC_SERVER/$GC_PROG-contrast-$variant.tsv
    shot=$(gc_shot "$GC_PROG-theme-$variant")
    python3 - "$GC_APP" "$GC_TITLE" >"$f.rects" <<'PY'
import sys
sys.path.insert(0, __import__("os").environ["GC_DIR"])
import probe

from gi.repository import Atspi

# The labels styled dim-label (catalog DROP_HINT, NO_OPEN_HINT and
# received_cap); AT-SPI does not expose a style class. Dim text keeps GTK's
# styling and is exempt, as is text of another weight (column headers).
DIM = ("Drop files and folders here", "Received files are not opened from here")

app, title = sys.argv[1], sys.argv[2]
ox, oy = probe.origin(title)
for a in probe.find_all(app, None, "label", title):
    r, n, _ = probe.info(a)
    if not n or not (probe.text_of(a) or "").strip() or not probe.has(a, probe.S.SENSITIVE):
        continue
    if n in DIM or n.endswith(" max"):
        continue
    if Atspi.Text.get_default_attributes(a).get("weight", "400") != "400":
        continue
    # Inside a disabled control, a label is inactive text, exempt from the
    # contrast minimum.
    p, inactive = a.get_parent(), False
    while p is not None and probe.info(p)[0] not in ("frame", "application"):
        inactive = inactive or not probe.has(p, probe.S.SENSITIVE)
        p = p.get_parent()
    if inactive:
        continue
    x, y, w, h = probe.extents(a)
    if w > 2 and h > 2:
        print(f"{n}\t{ox + x} {oy + y} {w} {h}")
PY
    if GC_DIR=$GC_DIR "$PX" contrast "$shot" <"$f.rects" >"$f"; then
        gc_result "label contrast at least 4.5:1 ($variant)" PASS "$f" "$(tail -1 "$f")"
    else
        gc_result "label contrast at least 4.5:1 ($variant)" FAIL "$f" \
            "$(awk -F'\t' '$2 < 4.5 && $1 != "minimum" {print $1 " " $2}' "$f" | paste -sd';')"
    fi
}

# View > Theme > $1 (l, d or s) by mnemonics.
cc_theme_menu() {
    inp key alt+v
    sleep 0.5
    inp key t
    sleep 0.5
    inp key "$1"
    sleep 1
}

# Light, Dark, System through the View menu, then the desktop color scheme
# flipped while System is on.
cc_theme() {
    cc_theme_menu l
    cc_contrast light
    cc_about light
    gc_close_extra
    cc_theme_menu d
    cc_contrast dark
    cc_about dark
    gc_close_extra
    cc_theme_menu s
    gsettings set org.gnome.desktop.interface color-scheme prefer-dark
    sleep 1.5
    local d l
    cc_is_dark "$GC_PROG-theme-system-dark" && d=1 || d=0
    gsettings set org.gnome.desktop.interface color-scheme default
    sleep 1.5
    cc_is_dark "$GC_PROG-theme-system-light" && l=1 || l=0
    if ((d == 1 && l == 0)); then
        gc_result "System follows a desktop color-scheme change while running" PASS \
            "$GC_OUT/$GC_SERVER/$GC_PROG-theme-system-dark.png"
    else
        gc_result "System follows a desktop color-scheme change while running" FAIL \
            "$GC_OUT/$GC_SERVER/$GC_PROG-theme-system-dark.png" "dark seen $d, light seen after $((1 - l))"
    fi
    cc_theme_menu l
    sleep 0.5
}

# Exit 0 when the cursor over the parked pointer differs from the idle
# cursor recorded at start.
cc_busy_cursor() {
    [[ $(gc_cursor busy) != "$GC_CURSOR0" ]]
}

# Cases every program runs, in order.
common_cases() {
    gc_case menu-f10 cc_menu_f10
    gc_case mnemonics cc_mnemonics
    gc_case menu-focus "cc_menu_focus_$GC_PROG"
    gc_case accelerators cc_accelerators
    gc_case shortcuts cc_shortcuts
    gc_case palette cc_palette
    gc_case command-line cc_command_line
    gc_case busy-marker "cc_busy_and_marker ${GC_PROG}_busy_controls"
    gc_case theme cc_theme
    gc_case names cc_names_roles
    gc_case tab-order cc_tab_order
}

# Waits up to 15 s for process $1 to exit; exit 0 when it is gone.
cc_gone() {
    local i
    for i in $(seq 75); do
        kill -0 "$1" 2>/dev/null || return 0
        sleep 0.2
    done
    return 1
}

# Ends the program GC_PID names by $1 (close, sigint, ctrl+q) and checks
# exit code 0 and no process left.
cc_end() {
    local how=$1 pid=$GC_PID code
    case $how in
    close) inp close "$GC_TITLE" ;;
    sigint) kill -INT "$pid" ;;
    ctrl+q) inp key ctrl+q ;;
    esac
    if cc_gone "$pid"; then
        wait "$pid"
        code=$?
        if ((code == 0)) && ! pgrep -f "$GC_SETTINGS" >/dev/null; then
            gc_result "$how exits 0 with no process left" PASS "" "exit $code"
        else
            gc_result "$how exits 0 with no process left" FAIL "" "exit $code; left: $(pgrep -f "$GC_SETTINGS" | paste -sd,)"
        fi
    else
        gc_result "$how exits 0 with no process left" FAIL "$(gc_shot "$GC_PROG-$how")" "still running after 15 s"
        kill -KILL "$pid" 2>/dev/null
    fi
}

lifecycle_cases() {
    [[ lifecycle =~ $GC_CASES ]] || return 0
    # The receiver is still running: SIGINT stops it mid-run.
    gc_use receive
    cc_end sigint
    gc_start receive && cc_end close
    gc_use send
    cc_end close
    gc_start send && cc_end sigint
    gc_start send && cc_end ctrl+q
}
