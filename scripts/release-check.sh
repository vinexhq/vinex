#!/bin/sh
# Before a release run drafts a release (plans/m4-installable-alpha.md §3.2,
# case 22): the run is on main, CHANGELOG.md has the version's section, and
# the tag v<version> doesn't exist on the remote yet.
#
#   sh scripts/release-check.sh --ref <git-ref> --version <v> --changelog <file> --remote <git-url>
#
# Prints `release-check: ok v<version>` and exits 0, or names each failed
# check on stderr and exits 1. A usage error, or a remote it can't read,
# exits 2.

set -u

usage() {
    echo "usage: sh $0 --ref <git-ref> --version <v> --changelog <file> --remote <git-url>" >&2
    exit 2
}

git_ref=""
version=""
changelog=""
remote=""
while [ $# -gt 0 ]; do
    [ $# -ge 2 ] || usage
    case "$1" in
    --ref) git_ref=$2 ;;
    --version) version=$2 ;;
    --changelog) changelog=$2 ;;
    --remote) remote=$2 ;;
    *) usage ;;
    esac
    shift 2
done
[ -n "$git_ref" ] && [ -n "$version" ] && [ -n "$changelog" ] && [ -n "$remote" ] || usage

failed=0

# fail <message>
fail() {
    echo "release-check: $1" >&2
    failed=1
}

# A release is drafted from main's head only (design D3).
[ "$git_ref" = refs/heads/main ] || fail "releases run on main only"

# The version's section, as dist reads it for the release's title and notes:
# a line starting `## [<version>] - ` (Keep a Changelog, with its date).
heading="## [$version] - "
if ! awk -v h="$heading" 'index($0, h) == 1 { found = 1 } END { exit !found }' "$changelog"; then
    fail "no CHANGELOG section for $version"
fi

# The tag, read from the remote (a release's tag is created when the human
# publishes its draft). A remote that can't be read is an error, never "no
# tag".
tag="refs/tags/v$version"
refs=$(git ls-remote --refs --tags -- "$remote" "$tag") || {
    echo "release-check: cannot read the tags of $remote" >&2
    exit 2
}
if printf '%s\n' "$refs" | awk -v t="$tag" '$2 == t { found = 1 } END { exit !found }'; then
    fail "tag v$version already exists"
fi

[ "$failed" -eq 0 ] || exit 1
echo "release-check: ok v$version"
