# shellcheck shell=bash
# qconvoy-receive cases. They leave the receiver running on GC_PORT with
# the key GC_KEY, landing in GC_LANDING, for the send cases.

cr_rows() {
    gc_rows "Received files"
}

# During the key read Receive is disabled with the busy reason.
receive_busy_controls() {
    local d
    d=$(probe find --app "$GC_APP" --title "$GC_TITLE" --name Receive --role "push button" | cut -f3,4)
    if [[ $d == "Wait for the current operation, or press Cancel"* && $d != *sensitive* ]]; then
        gc_result "Receive shows the busy reason during a key read" PASS "" "$d"
    else
        gc_result "Receive shows the busy reason during a key read" FAIL "" "$d"
    fi
}

cr_generate_key() {
    GC_KEY=$W/keys/receiver.key
    inp key ctrl+g
    if gc_choose "Save Key File" "$GC_KEY" && gc_until 5 test -s "$GC_KEY"; then
        local mode fp
        mode=$(stat -c %a "$GC_KEY")
        fp=$(probe find --app "$GC_APP" --title "$GC_TITLE" --name "Key fingerprint" --role label --index 1 \
            | cut -f3)
        gc_result "accelerator ctrl+g writes a key file" PASS "" "mode $mode"
        [[ $mode == 600 ]] || gc_result "the key file is owner-only" FAIL "" "mode $mode"
    else
        gc_result "accelerator ctrl+g writes a key file" FAIL "$(gc_shot receive-genkey)"
    fi
    export GC_KEY
}

cr_landing() {
    GC_LANDING=$W/landing
    gc_click --title "$GC_TITLE" --name "Browse for landing folder" --role "push button"
    gc_choose "Choose Folder" "$GC_LANDING/"
    local t
    t=$(probe text --app "$GC_APP" --title "$GC_TITLE" --name "Landing folder" --role text)
    if [[ ${t%/} == "$GC_LANDING" ]]; then
        gc_result "landing Browse sets the landing folder" PASS
    else
        gc_result "landing Browse sets the landing folder" FAIL "$(gc_shot receive-landing)" "field: $t"
    fi
    export GC_LANDING
}

# The staging field: empty with the default as placeholder; Browse sets it;
# the clear icon and Backspace return it to the default.
cr_staging() {
    st() { probe text --app "$GC_APP" --title "$GC_TITLE" --name "Staging folder" --role text; }
    local x y w h shot
    shot=$(gc_shot receive-staging-placeholder)
    [[ -z $(st) ]] || gc_result "staging starts empty" FAIL "$shot" "field: $(st)"
    gc_click --title "$GC_TITLE" --name "Browse for staging folder" --role "push button"
    gc_choose "Choose Folder" "$W/staging/"
    if [[ $(st) == "$W/staging"* ]]; then
        gc_result "staging Browse sets the staging folder" PASS
    else
        gc_result "staging Browse sets the staging folder" FAIL "$(gc_shot receive-staging)" "field: $(st)"
    fi
    # The clear icon sits at the field's right end.
    read -r x y w h < <(probe rect --app "$GC_APP" --title "$GC_TITLE" --name "Staging folder" --role text)
    inp click $((x + w - 26)) $((y + h / 2))
    sleep 0.5
    if [[ -z $(st) ]]; then
        gc_result "the staging clear icon returns to the default" PASS "$(gc_shot receive-staging-cleared)"
    else
        gc_result "the staging clear icon returns to the default" FAIL "$(gc_shot receive-staging-cleared)" \
            "field: $(st)"
    fi
    gc_click --title "$GC_TITLE" --name "Browse for staging folder" --role "push button"
    gc_choose "Choose Folder" "$W/staging/"
    gc_click --title "$GC_TITLE" --name "Staging folder" --role text
    inp key End
    inp key BackSpace
    sleep 0.5
    if [[ -z $(st) ]]; then
        gc_result "Backspace in staging returns to the default" PASS
    else
        gc_result "Backspace in staging returns to the default" FAIL "" "field: $(st)"
    fi
}

cr_start() {
    GC_PORT=$(gc_free_port)
    gc_set_field "Listen address" 127.0.0.1
    gc_set_field Port "$GC_PORT"
    gc_park
    inp key ctrl+r
    if gc_until 8 gc_status_has "127.0.0.1:$GC_PORT"; then
        gc_result "accelerator ctrl+r starts the receiver" PASS "" "$(gc_status)"
    else
        gc_result "accelerator ctrl+r starts the receiver" FAIL "$(gc_shot receive-start)" "status: $(gc_status)"
    fi
    export GC_PORT
}

# qconvoy send from the CLI; prints its exit code.
cr_cli_send() {
    local code=0
    "$GC_BIN/qconvoy" send --settings "$GC_TMP/cli" --key-file "$GC_KEY" \
        --peer "127.0.0.1:$GC_PORT" "$@" >>"$GC_OUT/$GC_SERVER/cli-send.log" 2>&1 || code=$?
    echo "$code"
}

cr_received() {
    local code now row ev
    code=$(cr_cli_send "$W/files/a.txt")
    if gc_until 8 cr_rows_has a.txt; then
        row=$(cr_rows | grep -F a.txt | head -1)
        now=$(date +%H:%M)
        if [[ $row == *"$now"* && $row == *127.0.0.1* ]]; then
            gc_result "a CLI send lands as a row with local time and sender" PASS "" "$row (CLI exit $code)"
        else
            gc_result "a CLI send lands as a row with local time and sender" FAIL "" \
                "row: $row; local time $now (CLI exit $code)"
        fi
    else
        gc_result "a CLI send lands as a row with local time and sender" FAIL "$(gc_shot receive-row)" \
            "no row (CLI exit $code)"
    fi
    sleep 1
    ev=$(grep -c '"name": "Received a.txt"' "$GC_OUT/$GC_SERVER/events.jsonl")
    if ((ev == 1)); then
        gc_result "a new Received row is announced once" PASS "$GC_OUT/$GC_SERVER/events.jsonl" \
            "1 accessible-name event \"Received a.txt\""
    else
        gc_result "a new Received row is announced once" FAIL "$GC_OUT/$GC_SERVER/events.jsonl" \
            "$ev accessible-name events \"Received a.txt\""
    fi
}

cr_rows_has() {
    cr_rows | grep -qF "$1"
}

# Selects Received row $1 (1-based) by a click.
cr_select() {
    local x y w h
    read -r x y w h < <(probe rows --app "$GC_APP" --title "$GC_TITLE" --name "Received files" \
        | sed -n "$(($1 + 1))p" | cut -f4)
    inp click $((x + 40)) $((y + h / 2))
    gc_park
    sleep 0.3
}

cr_show_copy() {
    cr_select 1
    local before
    before=$(wc -l <"$GC_LAUNCHED")
    inp key ctrl+shift+f
    if gc_until 5 test "$(wc -l <"$GC_LAUNCHED")" -gt "$before" \
        && tail -1 "$GC_LAUNCHED" | grep -qF "$GC_LANDING"; then
        gc_result "accelerator ctrl+shift+f shows the landed file's folder" PASS "$GC_LAUNCHED" \
            "launched $(tail -1 "$GC_LAUNCHED")"
    else
        gc_result "accelerator ctrl+shift+f shows the landed file's folder" FAIL "$GC_LAUNCHED" \
            "launched: $(tail -1 "$GC_LAUNCHED")"
    fi
    inp clip-set none
    inp key ctrl+shift+c
    sleep 0.5
    if [[ $(inp clip-get) == "$GC_LANDING/a.txt" ]]; then
        gc_result "accelerator ctrl+shift+c copies the landed path" PASS
    else
        gc_result "accelerator ctrl+shift+c copies the landed path" FAIL "" "clipboard: $(inp clip-get)"
    fi
}

# Remove from Log by the Delete key, the button and the row menu.
cr_remove() {
    cr_cli_send "$W/files/b.txt" "$W/files/c.txt" >/dev/null
    gc_until 8 cr_rows_has c.txt
    local n how
    for how in key button menu; do
        n=$(cr_rows | wc -l)
        cr_select 1
        case $how in
        key) inp key Delete ;;
        button) gc_click --title "$GC_TITLE" --name "Remove from log" --role "push button" ;;
        menu)
            local x y w h
            read -r x y w h < <(probe rows --app "$GC_APP" --title "$GC_TITLE" --name "Received files" \
                | sed -n 2p | cut -f4)
            # Menu items carry no AT-SPI name, so the item is chosen by its
            # mnemonic.
            inp click $((x + 40)) $((y + h / 2)) 3
            sleep 0.8
            gc_shot receive-remove-menu >/dev/null
            inp key r
            ;;
        esac
        sleep 0.6
        if (($(cr_rows | wc -l) == n - 1)); then
            gc_result "Remove from Log by the $how" PASS "" "$n -> $((n - 1)) rows"
        else
            gc_result "Remove from Log by the $how" FAIL "$(gc_shot "receive-remove-$how")" \
                "$n -> $(cr_rows | wc -l) rows"
        fi
    done
}

# Switching profile while a transfer runs asks first.
cr_switch_asks() {
    inp key ctrl+shift+s
    gc_wait_top "Save Profile As" 4 && {
        inp type "receive-one"
        inp key Return
    }
    sleep 0.5
    inp key ctrl+shift+s
    gc_wait_top "Save Profile As" 4 && {
        inp type "receive-two"
        inp key Return
    }
    sleep 0.5
    "$GC_BIN/qconvoy" send --settings "$GC_TMP/cli" --key-file "$GC_KEY" --peer "127.0.0.1:$GC_PORT" \
        "$W/files/big.bin" >>"$GC_OUT/$GC_SERVER/cli-send.log" 2>&1 &
    local cli=$!
    gc_until 10 gc_status_has "- 1 receiving"
    local status
    status=$(gc_status)
    gc_click --title "$GC_TITLE" --name Profile --role "toggle button"
    sleep 0.6
    inp key Up
    inp key Return
    if gc_wait_top "Switch Profile" 4; then
        gc_result "switching profile mid-transfer asks" PASS "$(gc_shot receive-switch-asks)" "status was: $status"
        inp key Escape
        gc_wait_top_gone "Switch Profile" 3
    else
        gc_result "switching profile mid-transfer asks" FAIL "$(gc_shot receive-switch-asks)" "status was: $status"
    fi
    kill -INT "$cli" 2>/dev/null
    wait "$cli"
}

cr_stop_start() {
    inp key ctrl+period
    if gc_until 8 gc_status_has Stopped; then
        gc_result "accelerator ctrl+period stops the receiver" PASS
    else
        gc_result "accelerator ctrl+period stops the receiver" FAIL "$(gc_shot receive-stop)" "status: $(gc_status)"
    fi
    inp key ctrl+r
    gc_until 8 gc_status_has "127.0.0.1:$GC_PORT"
}

cr_names() {
    local fp hits
    hits=$(GC_SCAN=$(cut -d: -f2 "$GC_KEY") probe scan --app "$GC_APP")
    if [[ -z $hits ]]; then
        gc_result "no accessible name, description or text holds the key" PASS
    else
        gc_result "no accessible name, description or text holds the key" FAIL "" "$hits"
    fi
}

receive_cases() {
    gc_start receive || {
        gc_result start FAIL "" "no window"
        return
    }
    common_cases
    gc_case clipboard "cc_clipboard_receive"
    gc_case field-menu "cc_field_menu_receive"
    # The flow needs each step before it.
    cr_generate_key
    cr_landing
    gc_case staging cr_staging
    cr_start
    cr_received
    gc_case table-menu "cc_table_menu_receive"
    gc_case show-copy cr_show_copy
    gc_case remove cr_remove
    gc_case switch-profile cr_switch_asks
    gc_case stop cr_stop_start
    gc_case key-secrecy cr_names
}

cc_clipboard_receive() { cc_clipboard "Listen address"; }
cc_field_menu_receive() { cc_field_menu "Listen address"; }
cc_table_menu_receive() {
    cr_cli_send "$W/files/b.txt" >/dev/null
    gc_until 8 cr_rows_has b.txt
    cc_table_menu "Received files" 2
}
