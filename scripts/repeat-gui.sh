#!/usr/bin/env bash
# Runs the display tests (qconvoy-win --test gui on Windows, qconvoy-mac
# --test gui on macOS) QCONVOY_GUI_RUNS times (default 1, which runs nothing)
# and prints, per failing case, the runs it failed, and per UI task label the
# runs with a task past 100 ms, then each such task's parts. Every run goes
# on after a failure; the script fails when any run failed.
# QCONVOY_GUI_COVERAGE=1 builds with -C instrument-coverage, as the coverage
# job's build is. On Linux it runs nothing.
set -euo pipefail
cd "$(dirname "$0")/.."
umask 022

runs=${QCONVOY_GUI_RUNS:-1}
[[ "$runs" =~ ^[1-9][0-9]{0,3}$ ]] || {
    echo "repeat-gui: QCONVOY_GUI_RUNS must be a whole number from 1 to 9999" >&2
    exit 2
}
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
"${cmd[@]}" --no-run
out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT

failed=0
for ((i = 1; i <= runs; i++)); do
    if ! "${cmd[@]}" >"$out/$i.log" 2>&1; then
        failed=$((failed + 1))
        echo "repeat-gui: run $i failed:"
        grep -E '\.\.\. FAILED|panicked' "$out/$i.log" || true
    fi
done

echo "repeat-gui: $build build, $runs runs, $failed failed"
echo "Failed cases (case: runs):"
for ((i = 1; i <= runs; i++)); do
    sed -n "s/^test \([^ ]*\) \.\.\. FAILED.*/\1 $i/p" "$out/$i.log"
done | awk '{ r[$1] = r[$1] " " $2 } END { for (c in r) print "  " c ":" r[c]; if (!length(r)) print "  none" }'
echo "UI tasks past 100 ms (label: runs with one, tasks, longest ms):"
for ((i = 1; i <= runs; i++)); do
    sed -n 's/^stall: .*UI task \([^ ]*\) took \([0-9]*\) ms.*/\1 \2/p' "$out/$i.log" \
        | sed "s/^/$i /"
done | awk '
    { runs[$2 " " $1] = 1; tasks[$2]++; if ($3 > top[$2]) top[$2] = $3 }
    END {
        for (k in runs) { split(k, p, " "); n[p[1]]++ }
        for (l in tasks) printf "  %s: %d of '"$runs"', %d, %d\n", l, n[l], tasks[l], top[l]
        if (length(tasks) == 0) print "  none"
    }'
echo "Parts of each task past 100 ms (run: line):"
for ((i = 1; i <= runs; i++)); do
    sed -n "s/^\(parts of .*\)/$i: \1/p" "$out/$i.log"
done | awk '{ t = $NF == "ms" ? $(NF - 1) : 0; if (t + 0 > 100) print "  " $0 }'
echo "Totals (label: tasks, median ms, longest ms) and the longest task's parts:"
for label in about-case about ask close-window; do
    { grep -h "^parts of $label: " "$out"/*.log || true; } | awk '{ print $(NF - 1) "\t" $0 }' \
        | sort -n | awk -F '\t' -v l="$label" '
            { t[NR] = $1; line = $2 }
            END { if (NR) printf "  %s: %d, %s, %s\n    %s\n", l, NR, t[int((NR + 1) / 2)], t[NR], line }'
done
[[ "$failed" == 0 ]]
