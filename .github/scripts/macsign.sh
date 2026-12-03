#!/usr/bin/env bash
# Developer ID signing and notarization of the macOS files, in the package job
# with the signing environment.
#
#   macsign.sh setup   Writes the certificate, its password and the notary API
#                      key into $MACSIGN_DIR, from MACOS_SIGNING_P12 (base64),
#                      MACOS_SIGNING_P12_PASSWORD, MACOS_NOTARY_KEY,
#                      MACOS_NOTARY_KEY_ID and MACOS_NOTARY_ISSUER_ID.
#   macsign.sh <path>  Signs a .app (every Mach-O file in it, the qconvoy CLI
#                      included) or a .dmg in place with the hardened runtime
#                      and an Apple timestamp, submits it to Apple's notary
#                      service and staples the ticket. Needs MACSIGN_DIR and
#                      RCODESIGN; scripts/package.sh calls this form and sets
#                      RCODESIGN.
set -euo pipefail

dir="${MACSIGN_DIR:?}"

if [ "${1:-}" = setup ]; then
    mkdir -p "$dir"
    chmod 700 "$dir"
    umask 077
    printf '%s' "$MACOS_SIGNING_P12" | base64 -d >"$dir/developer-id.p12"
    printf '%s' "$MACOS_SIGNING_P12_PASSWORD" >"$dir/p12-password"
    # rcodesign's key file holds the PKCS#8 key as bare base64, no PEM lines.
    der="$(printf '%s\n' "$MACOS_NOTARY_KEY" | sed '/^-----/d' | tr -d ' \r\n')"
    jq -n --arg issuer "$MACOS_NOTARY_ISSUER_ID" --arg key "$MACOS_NOTARY_KEY_ID" \
        --arg der "$der" \
        '{issuer_id: $issuer, key_id: $key, private_key: $der}' >"$dir/notary-key.json"
    exit 0
fi

rcodesign="${RCODESIGN:?}"
# Each path is signed, then all are submitted at once: Apple can take over
# half an hour per submission, so waiting on them in turn outlasts the job.
for path in "$@"; do
    # rcodesign names the certificate subject on each file; the log keeps only
    # the team ID.
    "$rcodesign" sign --for-notarization --p12-file "$dir/developer-id.p12" \
        --p12-password-file "$dir/p12-password" "$path" 2>&1 \
        | sed -E 's/with certificate .*\((66629G7K4U)\)$/with the Developer ID certificate of team \1/'
done
# Submits PATH, waits up to an hour and staples the ticket. A failed poll
# (Apple's API dropped requests mid-wait on 2026-12-03) leaves the submission
# running at Apple, so the wait resumes on its ID, three times at most.
notarize() {
    local path=$1 log id attempt
    log=$(mktemp)
    if "$rcodesign" notary-submit --api-key-file "$dir/notary-key.json" \
        --max-wait-seconds 3600 --staple "$path" 2>&1 | tee "$log"; then
        rm -f "$log"
        return 0
    fi
    id=$(sed -n 's/^created submission ID: //p' "$log" | tail -n 1)
    rm -f "$log"
    [[ -n "$id" ]] || return 1
    for attempt in 1 2 3; do
        sleep 30
        echo "Waiting again on submission $id for $path (attempt $attempt)"
        if "$rcodesign" notary-wait --api-key-file "$dir/notary-key.json" \
            --max-wait-seconds 3600 "$id"; then
            "$rcodesign" staple "$path"
            return
        fi
    done
    return 1
}
pids=()
for path in "$@"; do
    notarize "$path" &
    pids+=("$!")
done
failed=0
for i in "${!pids[@]}"; do
    if wait "${pids[$i]}"; then
        echo "Signed, notarized and stapled ${*:$((i + 1)):1}"
    else
        echo "Notarizing ${*:$((i + 1)):1} failed" >&2
        failed=1
    fi
done
exit "$failed"
