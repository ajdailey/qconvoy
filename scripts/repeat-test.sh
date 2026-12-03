#!/usr/bin/env bash
# Runs one test QCONVOY_REPEAT_RUNS times (default 1, which runs nothing),
# stopping at the first failure: QCONVOY_REPEAT_TEST names the test exactly,
# QCONVOY_REPEAT_PACKAGE its package and QCONVOY_REPEAT_TARGET its target
# (--lib, or the name a --test takes). An ignored test runs too. Each run's
# output is kept and printed only when it fails. On Linux the loop runs under
# xvfb-run with WAYLAND_DISPLAY unset, as scripts/test.sh does.
set -euo pipefail
cd "$(dirname "$0")/.."
umask 022

die() {
    echo "repeat-test: $1" >&2
    exit 2
}

runs=${QCONVOY_REPEAT_RUNS:-1}
package=${QCONVOY_REPEAT_PACKAGE:-}
target=${QCONVOY_REPEAT_TARGET:-}
name=${QCONVOY_REPEAT_TEST:-}

[[ "$runs" =~ ^[1-9][0-9]{0,3}$ ]] \
    || die "QCONVOY_REPEAT_RUNS must be a whole number from 1 to 9999"
if [[ "$runs" == 1 ]]; then
    echo "repeat-test: off (QCONVOY_REPEAT_RUNS is 1)"
    exit 0
fi
[[ "$package" =~ ^[A-Za-z0-9_-]+$ ]] || die "QCONVOY_REPEAT_PACKAGE must be a package name"
if [[ "$target" == --lib ]]; then
    target_args=(--lib)
elif [[ "$target" =~ ^[A-Za-z0-9_-]+$ ]]; then
    target_args=(--test "$target")
else
    die "QCONVOY_REPEAT_TARGET must be --lib or a test target name"
fi
[[ "$name" =~ ^[A-Za-z0-9_]+(::[A-Za-z0-9_]+)*$ ]] \
    || die "QCONVOY_REPEAT_TEST must be a test path such as module::name"

if [[ "$(uname -s)" == Linux && -z "${QCONVOY_REPEAT_UNDER_XVFB:-}" ]]; then
    command -v xvfb-run >/dev/null || {
        echo "repeat-test: xvfb-run not found; run scripts/install-gtk-deps.sh" >&2
        exit 1
    }
    exec env -u WAYLAND_DISPLAY QCONVOY_REPEAT_UNDER_XVFB=1 xvfb-run -a -s "-screen 0 1280x1024x24" bash scripts/repeat-test.sh
fi

cmd=(cargo test --locked -p "$package" "${target_args[@]}")
"${cmd[@]}" --no-run
log=$(mktemp)
trap 'rm -f "$log"' EXIT

for ((i = 1; i <= runs; i++)); do
    if ! "${cmd[@]}" -- --exact --include-ignored "$name" >"$log" 2>&1; then
        cat "$log"
        echo "repeat-test: $name failed on run $i of $runs; $((i - 1)) passed" >&2
        exit 1
    fi
    # --exact matches one test or none, and a filter that matches none passes.
    grep -q '^test result: ok\. 1 passed;' "$log" || {
        cat "$log"
        die "no test in $package ${target_args[*]} is named $name"
    }
done
echo "repeat-test: $name passed $runs of $runs"
