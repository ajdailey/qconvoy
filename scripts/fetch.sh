# Sourced by the install scripts, docker/Dockerfile and .github/scripts.
# fetch FILE URL [URL...] downloads the first URL that answers to FILE. On a
# transient error or HTTP 429, curl retries each URL up to 8 times, waiting as
# Retry-After says or else 1 s doubling to 128 s, and starts no retry after
# 10 minutes. A failure names every URL tried.
fetch() {
    local file=$1 url
    shift
    for url in "$@"; do
        curl -sSfL --retry 8 --retry-all-errors --retry-max-time 600 -o "$file" "$url" && return 0
        echo "fetch: $url failed" >&2
    done
    return 1
}
