#!/bin/sh
# The commit a crate's published version was packaged from: the `git.sha1`
# cargo writes into the package's `.cargo_vcs_info.json` (review S2).
# publish.yml's verify-crate compares it with the release tag's commit, and
# the human checks it before a release (CONTRIBUTING.md, "Releasing"), so the
# crates.io version and the GitHub release of a version are one commit.
#
#   sh scripts/crate-commit.sh <name> <version> [<download-base>]
#
# <download-base> defaults to https://static.crates.io. Prints the commit and
# exits 0; exits 1 when the package has no commit (no .cargo_vcs_info.json,
# or packaged from a modified checkout), and 2 when it can't be downloaded,
# with the error on stderr.

set -u

usage() {
    echo "usage: sh $0 <name> <version> [<download-base>]" >&2
    exit 2
}

[ $# -ge 2 ] && [ $# -le 3 ] || usage
name=$1
version=$2
base=${3:-https://static.crates.io}
[ -n "$name" ] && [ -n "$version" ] || usage

scratch=$(mktemp -d) || exit 2
trap 'rm -rf "$scratch"' EXIT
trap 'exit 2' HUP INT TERM

url="$base/crates/$name/$name-$version.crate"
status=$(curl --proto '=https,http' -sS -o "$scratch/crate" -w '%{http_code}' "$url") || exit 2
if [ "$status" != 200 ]; then
    echo "crate-commit: $url: HTTP $status" >&2
    exit 2
fi
tar -xzf "$scratch/crate" -C "$scratch" || exit 2

info="$scratch/$name-$version/.cargo_vcs_info.json"
if [ ! -f "$info" ]; then
    echo "crate-commit: $name $version has no .cargo_vcs_info.json" >&2
    exit 1
fi
python3 -I - "$info" "$name $version" <<'EOF'
import json, sys
git = json.load(open(sys.argv[1], encoding="utf-8"))["git"]
if git.get("dirty"):
    sys.exit("crate-commit: %s was packaged from a modified checkout of %s" % (sys.argv[2], git["sha1"]))
print(git["sha1"])
EOF
