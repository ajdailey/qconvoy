# shellcheck shell=bash
# qconvoy-send cases. The transfer cases send to the receiver the receive
# cases left running (GC_PORT, GC_KEY, GC_LANDING).

cs_rows() {
    gc_rows "Files to send"
}

# Screen rectangle of visible Send row $1 (1-based).
cs_row_rect() {
    probe rows --app "$GC_APP" --title "$GC_TITLE" --name "Files to send" | sed -n "$(($1 + 1))p" | cut -f4
}

cs_fingerprint() {
    probe text --app "$GC_APP" --title "$GC_TITLE" --name "Key fingerprint" --role label --index 1
}

# Test Connection to a listener that accepts and never answers holds the
# program busy: the busy cursor shows, Cancel is enabled and Ctrl+. ends it.
send_busy_controls() {
    local port shot
    coproc GC_SILENT { exec python3 -c '
import socket, sys
s = socket.socket()
s.bind(("127.0.0.1", 0))
s.listen()
print(s.getsockname()[1], flush=True)
sys.stdin.read()
'; }
    GC_PIDS+=("$GC_SILENT_PID")
    read -r port <&"${GC_SILENT[0]}"
    gc_set_field "Receiver host" 127.0.0.1
    gc_set_field Port "$port"
    gc_click --title "$GC_TITLE" --name "Browse for key file" --role "push button"
    gc_choose "Choose Key File" "$GC_KEY"
    gc_until 5 test -n "$(cs_fingerprint)"
    gc_park
    inp key ctrl+shift+t
    sleep 0.8
    shot=$(gc_shot "$GC_PROG-busy")
    if cc_busy_cursor "$shot"; then
        gc_result "busy cursor during Test Connection" PASS "$shot"
    else
        gc_result "busy cursor during Test Connection" FAIL "$shot" "status: $(gc_status)"
    fi
    if probe find --app "$GC_APP" --title "$GC_TITLE" --name Cancel --role "push button" \
        | cut -f4 | grep -q sensitive; then
        gc_result "Cancel is enabled while busy" PASS
    else
        gc_result "Cancel is enabled while busy" FAIL
    fi
    inp key ctrl+period
    sleep 0.8
    if cc_busy_cursor; then
        gc_result "accelerator ctrl+period cancels Test Connection" FAIL "$(gc_shot send-busy-after-cancel)" "status: $(gc_status)"
    else
        gc_result "accelerator ctrl+period cancels Test Connection" PASS "" "$(gc_status)"
    fi
    exec {GC_SILENT[1]}>&-
    wait "$GC_SILENT_PID"
}

cs_add() {
    inp key ctrl+o
    gc_choose "Add Files" "$W/files/a.txt"
    if gc_until 5 cs_rows_has a.txt; then
        gc_result "Add Files through the chooser by keyboard" PASS "" "$(gc_status)"
    else
        gc_result "Add Files through the chooser by keyboard" FAIL "$(gc_shot send-add-files)" "$(gc_status)"
    fi
    inp key ctrl+shift+o
    gc_choose "Add Folder" "$W/many/"
    if gc_until 5 gc_status_has "Added 30"; then
        gc_result "Add Folder through the chooser by keyboard" PASS "" "$(gc_status)"
    else
        gc_result "Add Folder through the chooser by keyboard" FAIL "$(gc_shot send-add-folder)" "$(gc_status)"
    fi
}

cs_rows_has() {
    cs_rows | grep -qF "$1"
}

# Selects visible row $1 by a click.
cs_select() {
    local x y w h
    read -r x y w h < <(cs_row_rect "$1")
    inp click $((x + 40)) $((y + h / 2))
    gc_park
    sleep 0.3
}

# Scrolls the table to its top: a click on a middle visible row, then
# Home. The first visible rows of a scrolled table can sit under the column
# header, where a click does not reach the table.
cs_top() {
    local x y w h n
    n=$(cs_rows | wc -l)
    ((n > 0)) || return 0
    read -r x y w h < <(cs_row_rect $(((n + 1) / 2))) || return 0
    inp click $((x + 40)) $((y + h / 2))
    inp key Home
    gc_park
    sleep 0.4
}

# Removes every row: Select All in the table, then Delete.
cs_clear() {
    cs_top
    cs_select 1
    inp key ctrl+a
    inp key Delete
    sleep 0.8
}

# Adds the files $@ through the chooser, one at a time.
cs_add_files() {
    local f
    for f in "$@"; do
        inp key ctrl+o
        gc_choose "Add Files" "$f"
    done
    sleep 0.5
}

cs_first() {
    cs_rows | head -1 | cut -d' ' -f1
}

# Alt+Down, Alt+End, Alt+Home, Alt+Up on the selected row; each move's
# position is announced once on the status line.
cs_moves() {
    local total name pair key want ev
    total=$(($(cs_rows_count)))
    cs_select 1
    name=$(cs_first)
    for pair in "alt+Down:2" "alt+End:$total" "alt+Home:1" "alt+Down:2" "alt+Up:1"; do
        key=${pair%%:*}
        want="Moved to ${pair#*:} of $total"
        inp key "$key"
        if gc_until 3 gc_status_has "$want"; then
            gc_result "accelerator $key moves the row" PASS "" "$want"
        else
            gc_result "accelerator $key moves the row" FAIL "$(gc_shot "send-move-$key")" "status: $(gc_status)"
        fi
    done
    [[ $(cs_first) == "$name" ]] || gc_result "the moved row is back on top" FAIL "" "first: $(cs_first)"
    sleep 0.5
    ev=$(grep -c "\"name\": \"Moved to $total of $total\"" "$GC_OUT/$GC_SERVER/events.jsonl")
    if ((ev == 1)); then
        gc_result "a move is announced once through AT-SPI" PASS "$GC_OUT/$GC_SERVER/events.jsonl" \
            "1 accessible-name event \"Moved to $total of $total\""
    else
        gc_result "a move is announced once through AT-SPI" FAIL "$GC_OUT/$GC_SERVER/events.jsonl" \
            "$ev accessible-name events \"Moved to $total of $total\""
    fi
}

# Row count from the status of Select All, read before the table changes.
cs_rows_count() {
    find "$W/many" -type f | wc -l | awk '{ print $1 + 1 }'
}

# Presses on (x, y), moves in steps to (tx, ty), holds, screenshots as $5,
# releases.
cs_drag_to() {
    local x=$1 y=$2 tx=$3 ty=$4 i
    inp move "$x" "$y"
    sleep 0.2
    inp down 1
    sleep 0.2
    for i in 4 8 12 16 24; do
        inp move "$x" $((y + (ty > y ? i : -i)))
        sleep 0.05
    done
    for i in 1 2 3 4 5 6; do
        inp move $((x + (tx - x) * i / 6)) $((y + (ty - y) * i / 6))
        sleep 0.08
    done
    inp move "$tx" "$ty"
    sleep 0.6
    inp move $((tx + 2)) $((ty + 1))
    sleep 0.6
    [[ -n ${5:-} ]] && gc_shot "$5" >/dev/null
    inp up 1
    sleep 0.8
    gc_park
}

cs_drag() {
    local ax ay aw ah cx cy cw ch a b band before after
    cs_top
    read -r ax ay aw ah < <(cs_row_rect 1)
    read -r cx cy cw ch < <(cs_row_rect 3)
    before=$(cs_rows | head -4 | cut -d' ' -f1 | paste -sd,)
    a=$(gc_shot send-drag-before)
    cs_drag_to $((cx + 60)) $((cy + ch / 2)) $((ax + 60)) $((ay + 5)) send-drag-one-mid
    b=$GC_OUT/$GC_SERVER/send-drag-one-mid.png
    after=$(cs_rows | head -4 | cut -d' ' -f1 | paste -sd,)
    band=$("$PX" diff "$a" "$b" "$ax" $((ay - 3)) "$aw" 6)
    if [[ -n $band ]] && (($(cut -d' ' -f3 <<<"$band") * 10 >= aw * 8)); then
        gc_result "row drag shows the drop line" PASS "$b" "line box $band"
    else
        gc_result "row drag shows the drop line" FAIL "$b" "line box ${band:-none}, row width $aw"
    fi
    IFS=, read -r r1 r2 r3 _ <<<"$before"
    if [[ $after == "$r3,$r1,$r2,"* ]]; then
        gc_result "row drag moves one row" PASS "" "$before -> $after; $(gc_status)"
    else
        gc_result "row drag moves one row" FAIL "$(gc_shot send-drag-one)" "$before -> $after"
    fi
    # Rows 1 and 2 as a selection, dropped 5 px under the top of row 4:
    # the padding above the row's text.
    cs_top
    before=$(cs_rows | head -5 | cut -d' ' -f1 | paste -sd,)
    cs_select 1
    read -r ax ay aw ah < <(cs_row_rect 2)
    inp hold shift
    inp click $((ax + 40)) $((ay + ah / 2))
    inp release
    gc_park
    sleep 0.3
    read -r ax ay aw ah < <(cs_row_rect 1)
    read -r cx cy cw ch < <(cs_row_rect 4)
    cs_drag_to $((ax + 60)) $((ay + ah / 2)) $((cx + 60)) $((cy + 5)) send-drag-selection-mid
    cs_top
    after=$(cs_rows | head -5 | cut -d' ' -f1 | paste -sd,)
    IFS=, read -r r1 r2 r3 r4 _ <<<"$before"
    if [[ $after == "$r3,$r1,$r2,$r4"* ]]; then
        gc_result "row drag moves a selection" PASS "$GC_OUT/$GC_SERVER/send-drag-selection-mid.png" \
            "$before -> $after"
    else
        gc_result "row drag moves a selection" FAIL "$GC_OUT/$GC_SERVER/send-drag-selection-mid.png" \
            "$before -> $after"
    fi
}

# A drag held within 24 px of the table's bottom edge scrolls the table.
cs_edge_scroll() {
    local tx ty tw th ax ay aw ah before during
    read -r tx ty tw th < <(probe rect --app "$GC_APP" --title "$GC_TITLE" --name "Files to send" --role "tree table")
    read -r ax ay aw ah < <(cs_row_rect 1)
    before=$(cs_rows | head -1 | cut -d' ' -f1)
    inp move $((ax + 60)) $((ay + ah / 2))
    sleep 0.2
    inp down 1
    local i
    for i in 6 12 20 40 80; do
        inp move $((ax + 60)) $((ay + ah / 2 + i))
        sleep 0.05
    done
    inp move $((ax + 60)) $((ty + th - 8))
    for i in $(seq 10); do
        sleep 0.2
        inp move $((ax + 60 + i % 2)) $((ty + th - 8))
    done
    gc_shot send-edge-scroll >/dev/null
    during=$(cs_rows | head -1 | cut -d' ' -f1)
    inp key Escape
    inp up 1
    sleep 0.5
    gc_park
    if [[ $during != "$before" ]]; then
        gc_result "row drag near the bottom edge scrolls the table" PASS \
            "$GC_OUT/$GC_SERVER/send-edge-scroll.png" "first visible row $before -> $during"
    else
        gc_result "row drag near the bottom edge scrolls the table" FAIL \
            "$GC_OUT/$GC_SERVER/send-edge-scroll.png" "first visible row stays $before"
    fi
}

# Nautilus on W/drag, placed so the Send window's table stays visible.
cs_nautilus() {
    command -v nautilus >/dev/null || return 1
    nautilus --new-window "$W/drag" >>"$GC_OUT/$GC_SERVER/nautilus.log" 2>&1 &
    GC_NAUTILUS=$!
    GC_PIDS+=("$GC_NAUTILUS")
    gc_until 15 probe find --app org.gnome.Nautilus --name dropped-1.txt || return 1
    if [[ $GC_SERVER == x11 ]]; then
        local id
        id=$(xdotool search --onlyvisible --name '^drag$' | tail -1)
        xdotool windowsize "$id" 520 360 windowmove "$id" 740 520
        sleep 1
    fi
    return 0
}

cs_nautilus_stop() {
    [[ -n ${GC_NAUTILUS:-} ]] && kill "$GC_NAUTILUS" 2>/dev/null
    GC_NAUTILUS=
    sleep 1
}

# Drags the Nautilus item $1 to (x, y).
cs_drag_from_nautilus() {
    local nx ny
    read -r nx ny < <(probe point --app org.gnome.Nautilus --name "$1") || return 1
    cs_drag_to "$nx" "$ny" "$2" "$3" "$4"
}

cs_drag_in() {
    cp "$GC_KEY" "$W/drag/peer.key"
    if ! cs_nautilus; then
        gc_result "drag from Nautilus queues at the drop position" N/A "" "Nautilus did not start"
        gc_result "a key file dropped on the key field reads it" N/A "" "Nautilus did not start"
        return
    fi
    local x y w h after fp want
    cs_clear
    cs_add_files "$W/files/a.txt" "$W/files/b.txt"
    read -r x y w h < <(cs_row_rect 2)
    cs_drag_from_nautilus dropped-1.txt $((x + 60)) $((y + 4)) send-drag-in-mid
    sleep 1
    after=$(cs_rows | head -3 | cut -d' ' -f1 | paste -sd,)
    if [[ $(cut -d, -f2 <<<"$after") == dropped-1.txt ]]; then
        gc_result "drag from Nautilus queues at the drop position" PASS \
            "$GC_OUT/$GC_SERVER/send-drag-in-mid.png" "rows $after"
    else
        gc_result "drag from Nautilus queues at the drop position" FAIL \
            "$GC_OUT/$GC_SERVER/send-drag-in-mid.png" "rows $after; $(gc_status)"
    fi
    read -r x y w h < <(probe rect --app "$GC_APP" --title "$GC_TITLE" --name "Key file" --role text)
    cs_drag_from_nautilus peer.key $((x + 40)) $((y + h / 2)) send-key-drop-mid
    want=$("$GC_BIN/qconvoy" fingerprint --key-file "$GC_KEY")
    gc_until 5 test "$(cs_fingerprint)" = "$want"
    fp=$(cs_fingerprint)
    if [[ $fp == "$want" ]]; then
        gc_result "a key file dropped on the key field reads it" PASS "" "fingerprint $fp"
    else
        gc_result "a key file dropped on the key field reads it" FAIL "$(gc_shot send-key-drop)" \
            "fingerprint ${fp:-none}, want $want"
    fi
    cs_nautilus_stop
}

# Enter Key takes pasted key text; Show Key shows it. A second key, so the
# fingerprint visibly changes; the receiver's key goes back afterwards.
cs_enter_key() {
    local want fp
    want=$("$GC_BIN/qconvoy" fingerprint --key-file "$W/keys/drop.key")
    inp key ctrl+shift+k
    if gc_wait_top "Enter Key" 4; then
        inp clip-set "$(cat "$W/keys/drop.key")"
        inp key ctrl+v
        inp key Return
        # A send profile keeps its key in a file: the entered key is saved.
        gc_choose "Save Key File" "$W/keys/entered.key"
        gc_until 5 test "$(cs_fingerprint)" = "$want"
        fp=$(cs_fingerprint)
        if [[ $fp == "$want" ]]; then
            gc_result "Enter Key takes pasted key text" PASS "" "fingerprint $fp"
        else
            gc_result "Enter Key takes pasted key text" FAIL "$(gc_shot send-enter-key)" "fingerprint ${fp:-none}"
        fi
    else
        gc_result "Enter Key takes pasted key text" FAIL "" "no Enter Key dialog"
    fi
    inp clip-set none
    inp key ctrl+k
    if gc_wait_top "Key Text" 4; then
        gc_result "accelerator ctrl+k shows the key" PASS
    else
        gc_result "accelerator ctrl+k shows the key" FAIL "$(gc_shot send-show-key)" "open: $(gc_tops | paste -sd,)"
    fi
    gc_close_extra
    local hits
    hits=$(GC_SCAN=$(cut -d: -f2 "$W/keys/drop.key") probe scan --app "$GC_APP")
    if [[ -z $hits ]]; then
        gc_result "the key field never exposes key text" PASS
    else
        gc_result "the key field never exposes key text" FAIL "" "$hits"
    fi
}

# Sends a.txt to the receiver, then cancels big.bin mid-transfer.
cs_transfer() {
    gc_set_field "Receiver host" 127.0.0.1
    gc_set_field Port "$GC_PORT"
    gc_park
    # The receiver's key, for the case the drag-in did not set it.
    if [[ $(cs_fingerprint) != "$("$GC_BIN/qconvoy" fingerprint --key-file "$GC_KEY")" ]]; then
        gc_click --title "$GC_TITLE" --name "Browse for key file" --role "push button"
        gc_choose "Choose Key File" "$GC_KEY"
        sleep 1
    fi
    cs_clear
    cs_add_files "$W/files/c.txt"
    gc_until 5 cs_rows_has c.txt
    inp key ctrl+Return
    if gc_until 20 cs_row_state c.txt Landed && [[ -f $GC_LANDING/c.txt ]]; then
        gc_result "accelerator ctrl+Return sends; the row lands" PASS "" "$(cs_rows | grep c.txt)"
    else
        gc_result "accelerator ctrl+Return sends; the row lands" FAIL "$(gc_shot send-land)" \
            "$(cs_rows | grep c.txt); $(gc_status)"
    fi
    sleep 1
    local ev
    ev=$(grep -c '"name": "c.txt: Landed"' "$GC_OUT/$GC_SERVER/events.jsonl")
    if ((ev == 1)); then
        gc_result "a landed row is announced once" PASS "$GC_OUT/$GC_SERVER/events.jsonl"
    else
        gc_result "a landed row is announced once" FAIL "$GC_OUT/$GC_SERVER/events.jsonl" \
            "$ev accessible-name events \"c.txt: Landed\""
    fi
    inp key ctrl+o
    gc_choose "Add Files" "$W/files/big.bin"
    gc_until 5 cs_rows_has big.bin
    inp key ctrl+Return
    if gc_until 20 cs_row_state big.bin Sending; then
        inp key ctrl+period
        if gc_until 15 cs_row_state big.bin Canceled; then
            gc_result "accelerator ctrl+period cancels mid-transfer" PASS "$(gc_shot send-canceled)" \
                "$(cs_rows | grep big.bin)"
        else
            gc_result "accelerator ctrl+period cancels mid-transfer" FAIL "$(gc_shot send-canceled)" \
                "$(cs_rows | grep big.bin)"
        fi
    else
        gc_result "accelerator ctrl+period cancels mid-transfer" FAIL "$(gc_shot send-big)" \
            "never Sending: $(cs_rows | grep big.bin)"
    fi
}

cs_row_state() {
    cs_rows | grep -F "$1" | grep -qF "$2"
}

# The table's own keys: Delete removes a queued row, Shift+Delete deletes
# one.
cs_table_keys() {
    local key
    for key in Delete shift+Delete; do
        cs_clear
        cs_add_files "$W/files/a.txt" "$W/files/b.txt"
        cs_select 2
        inp key "$key"
        sleep 0.6
        if [[ $(cs_rows | cut -d' ' -f1 | paste -sd,) == a.txt ]]; then
            gc_result "$key on a row removes it" PASS
        else
            gc_result "$key on a row removes it" FAIL "$(gc_shot "send-$key")" \
                "rows: $(cs_rows | cut -d' ' -f1 | paste -sd,)"
        fi
    done
}

cs_host() {
    probe text --app "$GC_APP" --title "$GC_TITLE" --name "Receiver host" --role text
}

# Save Profile As, switch, Export CLI Configuration, Manage Profiles.
cs_profiles() {
    gc_set_field "Receiver host" alpha.example
    inp key ctrl+shift+s
    gc_wait_top "Save Profile As" 4 && inp type send-alpha && inp key Return
    sleep 0.6
    gc_set_field "Receiver host" beta.example
    inp key ctrl+shift+s
    gc_wait_top "Save Profile As" 4 && inp type send-beta && inp key Return
    sleep 0.6
    gc_click --title "$GC_TITLE" --name Profile --role "toggle button"
    sleep 0.6
    inp key Up
    inp key Return
    sleep 1
    gc_close_extra
    if [[ $(cs_host) == alpha.example ]]; then
        gc_result "Save Profile As, then switching profile restores its fields" PASS "" \
            "profile $(probe find --app "$GC_APP" --title "$GC_TITLE" --name Profile --role "combo box" | cut -f1-2)"
    else
        gc_result "Save Profile As, then switching profile restores its fields" FAIL \
            "$(gc_shot send-profile-switch)" "host: $(cs_host)"
    fi
    inp key ctrl+e
    if gc_choose "Export CLI Configuration" "$W/export/qconvoy.toml" \
        && gc_until 5 grep -q alpha.example "$W/export/qconvoy.toml"; then
        gc_result "accelerator ctrl+e exports the CLI configuration" PASS "$W/export/qconvoy.toml"
    else
        gc_result "accelerator ctrl+e exports the CLI configuration" FAIL "$(gc_shot send-export-cli)"
    fi
    cs_manage
}

# Profile names in Manage Profiles: the rows carry no name, their labels do.
cs_manage_rows() {
    probe tree --app "$GC_APP" --title "Manage Profiles" | awk -F'\t' '$1 ~ /^ *label$/ { print $2 }' \
        | grep '^send-'
}

cs_manage_button() {
    gc_click --title "Manage Profiles" --name "$1" --role "push button" --contains
}

cs_manage() {
    inp key ctrl+shift+m
    gc_wait_top "Manage Profiles" 4 || {
        gc_result "Manage Profiles" FAIL "" "no window"
        return
    }
    gc_click --title "Manage Profiles" --name send-beta --role label
    cs_manage_button Rename
    if gc_wait_top "Rename Profile" 4; then
        inp key ctrl+a
        inp type send-gamma
        inp key Return
        gc_wait_top_gone "Rename Profile" 3
    fi
    sleep 0.5
    if cs_manage_rows | grep -qx send-gamma; then
        gc_result "Manage Profiles renames" PASS
    else
        gc_result "Manage Profiles renames" FAIL "$(gc_shot send-manage-rename)" "$(cs_manage_rows | paste -sd,)"
    fi
    cs_manage_button Export
    if gc_choose "Export Profile" "$W/export/profile.toml" && gc_until 5 test -s "$W/export/profile.toml"; then
        gc_result "Manage Profiles exports" PASS
    else
        gc_result "Manage Profiles exports" FAIL "$(gc_shot send-manage-export)"
    fi
    cs_manage_button Delete
    if gc_wait_top "Delete Profile" 4; then
        inp key Return
        gc_wait_top_gone "Delete Profile" 3
    fi
    sleep 0.5
    if ! cs_manage_rows | grep -qx send-gamma; then
        gc_result "Manage Profiles deletes after asking" PASS
    else
        gc_result "Manage Profiles deletes after asking" FAIL "$(gc_shot send-manage-delete)"
    fi
    cs_manage_button Import
    if gc_choose "Import Profile" "$W/export/profile.toml" && gc_until 5 cs_manage_has send-gamma; then
        gc_result "Manage Profiles imports" PASS
    else
        gc_result "Manage Profiles imports" FAIL "$(gc_shot send-manage-import)" "$(cs_manage_rows | paste -sd,)"
    fi
}

cs_manage_has() {
    cs_manage_rows | grep -qx "$1"
}

send_cases() {
    gc_start send || {
        gc_result start FAIL "" "no window"
        return
    }
    common_cases
    gc_case clipboard "cc_clipboard_send"
    gc_case field-menu "cc_field_menu_send"
    cs_add
    gc_case table-menu "cc_table_menu_send"
    gc_case moves cs_moves
    gc_case row-drag cs_drag
    gc_case edge-scroll cs_edge_scroll
    gc_case enter-key cs_enter_key
    gc_case drag-in cs_drag_in
    gc_case transfer cs_transfer
    gc_case table-keys cs_table_keys
    gc_case profiles cs_profiles
}

cc_menu_focus_send() { cc_menu_focus "Receiver host"; }
cc_clipboard_send() { cc_clipboard "Receiver host"; }
cc_field_menu_send() { cc_field_menu "Receiver host"; }
cc_table_menu_send() { cc_table_menu "Files to send" 2; }
