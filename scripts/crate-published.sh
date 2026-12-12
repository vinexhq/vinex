#!/bin/sh
# Whether a crate's version is on crates.io, read from its sparse index
# (plans/m4-installable-alpha.md §3.2, case 23). publish.yml's publish-crates
# skips a version already published.
#
#   sh scripts/crate-published.sh <name> <version> [<index-base>]
#
# <index-base> defaults to https://index.crates.io. Exits 0 when the version
# is published (yanked or not: a version is never published twice), 1 when
# it isn't (or the crate doesn't exist: the index answers 404), and 2 on any
# other failure, with the error on stderr. An error never means "not
# published".

set -u

usage() {
    echo "usage: sh $0 <name> <version> [<index-base>]" >&2
    exit 2
}

[ $# -ge 2 ] && [ $# -le 3 ] || usage
name=$1
version=$2
base=${3:-https://index.crates.io}
[ -n "$name" ] && [ -n "$version" ] || usage

scratch=$(mktemp -d) || exit 2
trap 'rm -rf "$scratch"' EXIT
trap 'exit 2' HUP INT TERM

# The crate's entry in the sparse index: one JSON line per version.
lower=$(printf '%s' "$name" | tr '[:upper:]' '[:lower:]')
case ${#lower} in
1) path="1/$lower" ;;
2) path="2/$lower" ;;
3) path="3/$(printf '%s' "$lower" | cut -c 1)/$lower" ;;
*) path="$(printf '%s' "$lower" | cut -c 1-2)/$(printf '%s' "$lower" | cut -c 3-4)/$lower" ;;
esac
url="$base/$path"

# curl's own failures (no connection, TLS) exit 2; so does any HTTP status
# but 200 and 404.
status=$(curl --proto '=https,http' -sS -o "$scratch/entry" -w '%{http_code}' "$url") || exit 2
case "$status" in
200) ;;
404) exit 1 ;;
*)
    echo "crate-published: $url: HTTP $status" >&2
    exit 2
    ;;
esac
if grep -F -q -e "\"vers\":\"$version\"" "$scratch/entry"; then
    exit 0
fi
exit 1
