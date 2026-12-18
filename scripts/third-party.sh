#!/usr/bin/env bash
# Writes THIRD-PARTY.txt: each crate linked into a shipped program, the
# programs and platforms it ships in, and each distinct license text once.
# cargo tree -e normal,no-proc-macro lists the crates per program and target
# (scripts/third-party-targets), which leaves out dev, build and proc-macro
# dependencies; cargo-about (scripts/about.toml) reads the license texts from
# the crate sources and scripts/licenses.
# --check compares with the committed file instead of writing it.
set -euo pipefail
cd "$(dirname "$0")/.."
umask 022

fail() {
    echo "third-party: $1" >&2
    exit 1
}

check=0
case "${1:-}" in
"") ;;
--check) check=1 ;;
*)
    echo "usage: third-party.sh [--check]" >&2
    exit 2
    ;;
esac
# shellcheck source=tools.env
. scripts/tools.env
command -v cargo-about >/dev/null \
    || fail "cargo-about not found; install the pinned tools with scripts/install-tools.sh DIR"
[[ "$(cargo-about --version)" == "cargo-about $CARGO_ABOUT_VERSION" ]] \
    || fail "cargo-about is not ${CARGO_ABOUT_VERSION}; run scripts/install-tools.sh DIR"

tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
# Every target's crate sources, so that cargo-about runs offline: a license
# text then never depends on a repository fetch.
cargo fetch --locked --quiet
licenses="$PWD/scripts/licenses"
# about.toml quotes the path in a TOML literal string.
[[ "$licenses" != *"'"* && "$licenses" != *$'\n'* ]] \
    || fail "the repository path holds a quote or a newline: $licenses"
config=$(<scripts/about.toml)
printf '%s\n' "${config//@LICENSES@/"$licenses"}" >"$tmp/about.toml"
targets=()
while read -r package target; do
    [[ -z "$package" || "$package" == \#* ]] && continue
    cargo tree --frozen -e normal,no-proc-macro --target "$target" -p "$package" \
        --prefix none -f '{p}' >"$tmp/$package.$target"
    [[ " ${targets[*]} " == *" --target $target "* ]] || targets+=(--target "$target")
done <scripts/third-party-targets
if ! cargo about generate --frozen --workspace --fail --format json "${targets[@]}" \
    -c "$tmp/about.toml" -o "$tmp/about.json" 2>"$tmp/about.log"; then
    cat "$tmp/about.log" >&2
    fail "cargo about generate failed"
fi
rust=$(sed -n 's/^channel = "\(.*\)"/\1/p' rust-toolchain.toml)
python3 scripts/third-party.py "$tmp" "$rust" scripts/third-party-targets scripts/licenses >"$tmp/THIRD-PARTY.txt"

if [[ $check -eq 1 ]]; then
    cmp -s "$tmp/THIRD-PARTY.txt" THIRD-PARTY.txt \
        || fail "THIRD-PARTY.txt does not match Cargo.lock; run scripts/third-party.sh and commit the result"
else
    cp "$tmp/THIRD-PARTY.txt" THIRD-PARTY.txt
fi
