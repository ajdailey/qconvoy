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
usage: container.sh [--rebuild] [gate|slow|repeat|gui|fuzz|coverage|shots|build|shell|clean]

  gate        scripts/check.sh, as CI runs it
  slow        scripts/slow-tests.sh, as CI runs it
  repeat      scripts/repeat-test.sh with the caller's QCONVOY_REPEAT_* values
  gui         scripts/repeat-gui.sh with the caller's QCONVOY_GUI_* values
  fuzz        scripts/fuzz.sh, as CI runs it
  coverage    scripts/coverage.sh, lcov report to dist/lcov.info
  shots       scripts/screenshots.sh, images into docs/images
  build       unsigned packages and the SBOM into dist/ (the default)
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
    gate | slow | repeat | gui | fuzz | coverage | shots | build | shell | clean)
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
repeat) CMD=(bash scripts/repeat-test.sh) ;;
gui) CMD=(bash scripts/repeat-gui.sh) ;;
fuzz) CMD=(bash scripts/fuzz.sh) ;;
coverage) CMD=(bash scripts/coverage.sh dist/lcov.info) ;;
shots) CMD=(bash scripts/screenshots.sh) ;;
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

# In a linked worktree .git is a file naming a directory outside the mount:
# mount the repository's git directory read-only and point git at it.
if [[ -f .git ]]; then
    common=$(git rev-parse --path-format=absolute --git-common-dir) \
        || die "container.sh: git cannot read this worktree"
    gitdir=$(git rev-parse --absolute-git-dir)
    [[ "$gitdir" == "$common/worktrees/"* ]] \
        || die "container.sh: $gitdir is not a linked worktree of $common"
    run+=(-v "$common:/git:ro" -e "GIT_DIR=/git/worktrees/${gitdir##*/}" -e GIT_WORK_TREE=/work)
fi

# compose.yaml stamps the image with this label: the SHA-256 of docker/Dockerfile
# followed by each file its .dockerignore admits, in that file's order.
LABEL=io.github.ajdailey.qconvoy.dockerfile-sha256
mapfile -t admitted < <(sed -n 's/^!//p' docker/Dockerfile.dockerignore)
inputs=(docker/Dockerfile "${admitted[@]}")
for input in "${inputs[@]}"; do
    [[ -f "$input" && "$input" != *[][*?]* ]] \
        || die "container.sh: image input $input is not a file"
done
QCONVOY_DOCKERFILE_SHA256=$(cat "${inputs[@]}" | sha256sum | cut -d' ' -f1)
export QCONVOY_DOCKERFILE_SHA256

# A volume written by a root run, or first mounted from an image without its
# directory, keeps a root-owned 755 tree. The paths are compose.yaml's volumes.
open_caches=("$ENGINE" compose run --rm -T --no-deps --user 0:0 --entrypoint chmod "$SERVICE"
    -R a+rwX /opt/qconvoy/.cargo/registry /opt/qconvoy/.cargo/git /opt/qconvoy/target)

OUT_DIR=${QCONVOY_OUT:-dist}
if [[ "$DRYRUN" == 1 ]]; then
    printf 'QCONVOY_OUT=%s\n' "$(realpath -m "$OUT_DIR")"
    printf 'QCONVOY_DOCKERFILE_SHA256=%s\n' "$QCONVOY_DOCKERFILE_SHA256"
    if [[ "$(id -u)" != 0 ]]; then
        printf '%q ' "${open_caches[@]}"
        printf '\n'
    fi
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

if [[ "$REBUILD" -eq 1 ]] || ! "$ENGINE" image inspect "$IMAGE" >/dev/null 2>&1; then
    say "Building $IMAGE"
    "$ENGINE" compose build "$SERVICE"
else
    built=$("$ENGINE" image inspect -f "{{index .Config.Labels \"$LABEL\"}}" "$IMAGE") || built=
    if [[ "${built,,}" != "$QCONVOY_DOCKERFILE_SHA256" ]]; then
        say "Note: $IMAGE was not built from these image inputs; --rebuild refreshes it"
    fi
fi

[[ "$QCONVOY_UID" == 0 ]] || "${open_caches[@]}"

[[ "$SUB" != build ]] || say "Binaries: $QCONVOY_OUT"
exec "${run[@]}" "$SERVICE" ${CMD[@]+"${CMD[@]}"}
