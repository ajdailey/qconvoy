#!/usr/bin/env bash
# Runs the display tests (qconvoy-win --test gui on Windows, qconvoy-mac
# --test gui on macOS) QCONVOY_GUI_RUNS times (default 1, which runs nothing)
# and prints, per failing case, the runs it failed, and per UI task label the
# runs with a task past 100 ms, then each such task's parts, the median and
# longest of a few tasks, of each part of theme-icons and ask, and of each
# change at the 100,000-row cap, and the first chunk of the 100,000-row add.
# Every run goes on after a failure; a failed macOS run prints its crash
# reports and, after a signal, its last Objective-C exception, and the
# script fails when any run failed. QCONVOY_GUI_COVERAGE=1 builds with
# -C instrument-coverage, as the coverage job's build is.
# QCONVOY_GUI_RELEASE=1 runs only the row-cap cases, and on macOS the zoom
# bound case, in a release build, where their bound is asserted.
# QCONVOY_GUI_LOAD=N (default 0) keeps N busy loops running beside the
# tests. On Linux it runs nothing.
set -euo pipefail
cd "$(dirname "$0")/.."
umask 022

runs=${QCONVOY_GUI_RUNS:-1}
[[ "$runs" =~ ^[1-9][0-9]{0,3}$ ]] || {
    echo "repeat-gui: QCONVOY_GUI_RUNS must be a whole number from 1 to 9999" >&2
    exit 2
}
load=${QCONVOY_GUI_LOAD:-0}
[[ "$load" =~ ^[0-9]{1,2}$ ]] || {
    echo "repeat-gui: QCONVOY_GUI_LOAD must be a whole number from 0 to 99" >&2
    exit 2
}
# The 100 ms bound holds with a CPU to spare; a fully busy runner stalls
# ShowWindow and SetFocus outside QConvoy's control.
cpus=${NUMBER_OF_PROCESSORS:-$(getconf _NPROCESSORS_ONLN 2>/dev/null || echo 1)}
if ((load > cpus - 1)); then
    load=$((cpus - 1))
    echo "repeat-gui: QCONVOY_GUI_LOAD capped at $load ($cpus CPUs)"
fi
if [[ "$runs" == 1 ]]; then
    echo "repeat-gui: off (QCONVOY_GUI_RUNS is 1)"
    exit 0
fi
case "$(uname -s)" in
MINGW* | MSYS* | CYGWIN*) crate=qconvoy-win ;;
Darwin) crate=qconvoy-mac ;;
*)
    echo "repeat-gui: the display tests need Windows or macOS; skipped"
    exit 0
    ;;
esac

build=test
if [[ "${QCONVOY_GUI_COVERAGE:-}" == 1 ]]; then
    build=coverage
    export RUSTFLAGS="-C instrument-coverage"
    export CARGO_TARGET_DIR=target/gui-coverage
    export LLVM_PROFILE_FILE="$PWD/target/gui-coverage/profraw/%p-%m.profraw"
fi
cmd=(cargo test --locked -p "$crate" --test gui)
filter=()
if [[ "${QCONVOY_GUI_RELEASE:-}" == 1 ]]; then
    build=release
    cmd+=(--release)
    filter=(-- row_cap)
    if [[ "$crate" == qconvoy-mac ]]; then
        filter+=(a_zoom_keeps_the_task_bound)
    fi
fi
"${cmd[@]}" --no-run
out=$(mktemp -d)
busy=()
stop() {
    for p in ${busy[@]+"${busy[@]}"}; do kill "$p" 2>/dev/null || true; done
    rm -rf "$out"
}
trap stop EXIT
for ((i = 0; i < load; i++)); do
    while :; do :; done &
    busy+=("$!")
done

failed=0
for ((i = 1; i <= runs; i++)); do
    since=$(date +%s)
    if ! "${cmd[@]}" ${filter[@]+"${filter[@]}"} >"$out/$i.log" 2>&1; then
        failed=$((failed + 1))
        echo "repeat-gui: run $i failed:"
        grep -E '\.\.\. FAILED|panicked|signal:' "$out/$i.log" || true
        if grep -q 'signal:' "$out/$i.log"; then
            echo "repeat-gui: run $i ended on a signal; its last lines:"
            tail -n 20 "$out/$i.log"
            if grep -q '^gui: objc exception' "$out/$i.log"; then
                echo "repeat-gui: run $i's last Objective-C exception:"
                awk '/^gui: objc exception/ { n = NR } { l[NR] = $0 }
                    END { for (j = n; j <= NR && j < n + 45; j++) print l[j] }' "$out/$i.log"
            fi
        fi
        if [[ "$crate" == qconvoy-mac ]]; then
            python3 scripts/crash-reports.py "$since" gui-
        fi
    fi
done

echo "repeat-gui: $build build, $runs runs, $load busy loops, $failed failed"
echo "Failed cases (case: runs):"
for ((i = 1; i <= runs; i++)); do
    sed -n "s/^test \([^ ]*\) \.\.\. FAILED.*/\1 $i/p" "$out/$i.log"
    # A process killed by a signal reports no case.
    sed -n "s/.*(signal: [0-9]*, \(SIG[A-Z]*\).*/killed-by-\1 $i/p" "$out/$i.log"
done | awk '{ r[$1] = r[$1] " " $2 } END { for (c in r) print "  " c ":" r[c]; if (!length(r)) print "  none" }'
echo "UI tasks past 100 ms (label: runs with one, tasks, longest ms):"
for ((i = 1; i <= runs; i++)); do
    # A label can hold spaces (Zoom &In), so the fields are |-separated.
    sed -n 's/^stall: UI task \(.*\) took \([0-9]*\) ms; .*/\1|\2/p' "$out/$i.log" \
        | sed "s/^/$i|/"
done | awk -F '|' '
    { runs[$2 "|" $1] = 1; tasks[$2]++; if ($3 > top[$2]) top[$2] = $3 }
    END {
        for (k in runs) { split(k, p, "|"); n[p[1]]++ }
        for (l in tasks) printf "  %s: %d of '"$runs"', %d, %d\n", l, n[l], tasks[l], top[l]
        if (length(tasks) == 0) print "  none"
    }'
echo "Parts of each task past 100 ms (run: line):"
for ((i = 1; i <= runs; i++)); do
    sed -n "s/^\(parts of .*\)/$i: \1/p" "$out/$i.log"
done | awk '{ t = $NF == "ms" ? $(NF - 1) : 0; if (t + 0 > 100) print "  " $0 }'
echo "Totals (label: tasks, median ms, longest ms) and the longest task's parts:"
for label in about-case about ask close-window theme-icons; do
    { grep -h "^parts of $label: " "$out"/*.log || true; } | awk '{ print $(NF - 1) "\t" $0 }' \
        | sort -n | awk -F '\t' -v l="$label" '
            { t[NR] = $1; line = $2 }
            END { if (NR) printf "  %s: %d, %s, %s\n    %s\n", l, NR, t[int((NR + 1) / 2)], t[NR], line }'
done
for label in theme-icons ask; do
    echo "Each part of the $label task (part: tasks, median ms, longest ms):"
    { grep -h "^parts of $label: " "$out"/*.log || true; } \
        | sed "s/^parts of $label: //; s/; total \([0-9.]*\) ms\$/, total \1/" | tr ',' '\n' \
        | awk 'NF == 2 { print $1, $2 }' | sort -k1,1 -k2,2n | awk '
            $1 != p { if (n) printf "  %s: %d, %s, %s\n", p, n, v[int((n + 1) / 2)], v[n]; p = $1; n = 0 }
            { v[++n] = $2 }
            END { if (n) printf "  %s: %d, %s, %s\n", p, n, v[int((n + 1) / 2)], v[n] }'
done
echo "Each change at the row cap (change: tasks, shortest, median, longest ms) and the longest's parts:"
for change in "move to bottom" "move to top" "move down" "drag to the end" "theme dark" \
    "theme light" "remove" "remove all"; do
    { grep -h "^\(gui: \|  \)$change: parts of " "$out"/*.log || true; } \
        | awk '{ print $(NF - 1) "\t" $0 }' | sort -n | awk -F '\t' -v c="$change" '
            { t[NR] = $1; line = $2 }
            END { if (NR) printf "  %s: %d, %s, %s, %s\n    %s\n", c, NR, t[1], t[int((NR + 1) / 2)], t[NR], line }'
done
echo "The first chunk of the 100,000-row add (run: line):"
for ((i = 1; i <= runs; i++)); do
    sed -n "s/^gui: \(add, first chunk: .*\)/  $i: \1/p" "$out/$i.log"
done
[[ "$failed" == 0 ]]
