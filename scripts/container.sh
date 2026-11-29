#!/usr/bin/env bash
# Runs the containerized build on Linux and WSL, with Docker Engine or Docker
# Desktop; Windows uses container.bat. compose.yaml holds mounts, caches and
# environment; this script maps subcommands, creates the output directory and
# runs as the caller.
set -euo pipefail
cd "$(dirname "$0")/.."

SERVICE=build
IMAGE=qconvoy-build:local

say() { printf '==> %s\n' "$1"; }
die() {
    printf '%s\n' "$1" >&2
    exit 1
}

usage() {
    cat <<'USAGE'
usage: container.sh [--rebuild] [gate|slow|fuzz|coverage|build|shell|clean]

  gate        scripts/check.sh, as CI runs it
  slow        scripts/slow-tests.sh, as CI runs it
  fuzz        scripts/fuzz.sh, as CI runs it
  coverage    scripts/coverage.sh, lcov report to dist/lcov.info
  build       release binaries into dist/ (the default)
  shell       an interactive shell in the build image
  clean       empty dist/

  --rebuild   rebuild the build image first

environment:
  QCONVOY_OUT              output directory (default dist)
  QCONVOY_CONTAINER_ENGINE docker or podman (default: whichever is on PATH)
  QCONVOY_CONTAINER_DRYRUN 1: print the output directory and the compose run
                           line, and run nothing
USAGE
}

# Under MSYS a mount source must be a Windows path; container.bat handles that.
case "$(uname -s)" in
MINGW* | MSYS* | CYGWIN*)
    die "run scripts/container.bat on Windows; this script is for Linux and WSL"
    ;;
esac

REBUILD=0
SUB=
while [[ $# -gt 0 ]]; do
    case "$1" in
    --rebuild) REBUILD=1 ;;
    -h | --help)
        usage
        exit 0
        ;;
    gate | slow | fuzz | coverage | build | shell | clean)
        [[ -z "$SUB" ]] || die "one command only; see --help"
        SUB=$1
        ;;
    *) die "unknown argument: $1; see --help" ;;
    esac
    shift
done
SUB=${SUB:-build}

INTERACTIVE=0
CMD=()
case "$SUB" in
# Empty: compose.yaml's command runs.
build) ;;
gate) CMD=(bash scripts/check.sh) ;;
slow) CMD=(bash scripts/slow-tests.sh) ;;
fuzz) CMD=(bash scripts/fuzz.sh) ;;
coverage) CMD=(bash scripts/coverage.sh dist/lcov.info) ;;
# dist/ is a mount source: empty it, never remove it.
clean) CMD=(find dist -mindepth 1 -delete) ;;
shell)
    CMD=(bash)
    INTERACTIVE=1
    ;;
esac

DRYRUN=${QCONVOY_CONTAINER_DRYRUN:-}
ENGINE=${QCONVOY_CONTAINER_ENGINE:-}
if [[ -z "$ENGINE" ]]; then
    for candidate in docker podman; do
        if command -v "$candidate" >/dev/null 2>&1; then
            ENGINE=$candidate
            break
        fi
    done
fi
if [[ "$DRYRUN" == 1 ]]; then
    ENGINE=${ENGINE:-docker}
else
    [[ -n "$ENGINE" ]] || die "no docker or podman on PATH"
    "$ENGINE" compose version >/dev/null 2>&1 \
        || die "$ENGINE has no compose support; install the compose plugin"
fi

run=("$ENGINE" compose run --rm)
# compose refuses a TTY when either end is not a terminal.
if [[ "$INTERACTIVE" -eq 0 ]] && { [[ ! -t 0 ]] || [[ ! -t 1 ]]; }; then
    run+=(-T)
fi

OUT_DIR=${QCONVOY_OUT:-dist}
if [[ "$DRYRUN" == 1 ]]; then
    printf 'QCONVOY_OUT=%s\n' "$(realpath -m "$OUT_DIR")"
    printf '%q ' "${run[@]}" "$SERVICE" ${CMD[@]+"${CMD[@]}"}
    printf '\n'
    exit 0
fi

# A mount source must exist; one the engine creates belongs to root.
mkdir -p dist "$OUT_DIR"
QCONVOY_OUT=$(cd "$OUT_DIR" && pwd)
QCONVOY_UID=$(id -u)
QCONVOY_GID=$(id -g)
export QCONVOY_OUT QCONVOY_UID QCONVOY_GID

inputs=(docker/Dockerfile rust-toolchain.toml scripts/tools.env scripts/install-tools.sh
    scripts/install-llvm-cov.sh scripts/install-nightly.sh scripts/install-cross.sh
    scripts/semgrep-requirements.txt)
if [[ "$REBUILD" -eq 1 ]] || ! "$ENGINE" image inspect "$IMAGE" >/dev/null 2>&1; then
    say "Building $IMAGE"
    "$ENGINE" compose build "$SERVICE"
else
    created=$(date -d "$("$ENGINE" image inspect -f '{{.Created}}' "$IMAGE")" +%s)
    for input in "${inputs[@]}"; do
        if [[ "$(stat -c %Y "$input")" -gt "$created" ]]; then
            say "Note: $IMAGE is older than $input; --rebuild refreshes it"
        fi
    done
fi

[[ "$SUB" != build ]] || say "Binaries: $QCONVOY_OUT"
exec "${run[@]}" "$SERVICE" ${CMD[@]+"${CMD[@]}"}
