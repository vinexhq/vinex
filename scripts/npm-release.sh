#!/bin/sh
# Publishes a release's seven npm packages from its `.tgz` assets
# (plans/m5-agents-mcp.md §1.5): publish.yml's `publish-npm` downloads them
# into <dir>, then calls this.
#
#   sh scripts/npm-release.sh <dir> <version>
#
# 1. <dir> holds exactly the seven tarballs, npm-vinex.tgz and
#    npm-vinex-<key>.tgz for the six platform keys, and nothing else.
# 2. Each one's attestation verifies: release.yml made it, on main, in
#    vinexhq/vinex (`gh attestation verify`). One that doesn't stops the
#    release before npm is called.
# 3. The dist-tag comes from the version: `-alpha.N` is `alpha`, `-rc.N` is
#    `next`, no prerelease is `latest`; any other version is a usage error.
#    While @vinexhq/vinex has no stable version on npm (asked of the
#    registry just before step 5), a prerelease is `latest` instead: until
#    the first stable release, `npx -y @vinexhq/vinex` runs the newest
#    prerelease, and `alpha`/`next` stay where they are (one publish sets one
#    dist-tag, and trusted publishing can't run `npm dist-tag add`).
# 4. npm is 11.5.1 or later: trusted publishing (the OIDC token, no npm
#    token) needs it.
# 5. scripts/npm-publish.sh --owners-from @vinexhq/vinex-linux-x64 <dir>
#    <version> <dist-tag> publishes them: an existing @vinexhq/vinex must
#    share an owner with the platform packages, since trusted publishing has
#    no login for `npm whoami`.
#
# Exits 1 when a check fails, 2 on a usage error.

set -u
# No globbing: file names are data.
set -f

usage() {
    echo "usage: sh $0 <dir> <version>" >&2
    exit 2
}

fail() {
    echo "npm-release: $*" >&2
    exit 1
}

[ $# -eq 2 ] || usage
dir=$1
version=$2

# 3. The dist-tag, before anything else is asked.
number='[0-9][0-9]*'
release="$number\.$number\.$number"
if expr "x$version" : "x$release-alpha\.$number\$" >/dev/null; then
    tag=alpha
elif expr "x$version" : "x$release-rc\.$number\$" >/dev/null; then
    tag=next
elif expr "x$version" : "x$release\$" >/dev/null; then
    tag=latest
else
    echo "npm-release: $version is not x.y.z, x.y.z-alpha.N or x.y.z-rc.N" >&2
    usage
fi

[ -d "$dir" ] || fail "no directory $dir"

# 1. Exactly the seven tarballs.
expected="npm-vinex.tgz"
for key in darwin-arm64 darwin-x64 linux-x64 linux-arm64 win32-x64 win32-arm64; do
    expected="$expected npm-vinex-$key.tgz"
done
differ=0
for name in $expected; do
    if [ ! -f "$dir/$name" ]; then
        echo "npm-release: missing tarball $name in $dir" >&2
        differ=1
    fi
done
# Every entry, hidden ones included: globbing on for this loop only.
set +f
for path in "$dir"/* "$dir"/.[!.]* "$dir"/..?*; do
    [ -e "$path" ] || [ -L "$path" ] || continue
    name=${path##*/}
    case " $expected " in
    *" $name "*) ;;
    *)
        echo "npm-release: $name in $dir is not one of the seven tarballs" >&2
        differ=1
        ;;
    esac
done
set -f
[ "$differ" -eq 0 ] || exit 1

# 2. Every attestation, before anything is published.
for name in $expected; do
    gh attestation verify "$dir/$name" --repo vinexhq/vinex \
        --signer-workflow vinexhq/vinex/.github/workflows/release.yml \
        --source-ref refs/heads/main >&2 ||
        fail "the attestation of $name does not verify; nothing was published"
done

# 4. npm 11.5.1 or later.
npm_version=$(npm --version) || fail "cannot run npm --version"
if ! printf '%s\n' "$npm_version" | awk -F. '
    NR == 1 && NF >= 3 && $1 ~ /^[0-9]+$/ && $2 ~ /^[0-9]+$/ {
        patch = $3; sub(/[^0-9].*/, "", patch)
        ok = $1 > 11 || ($1 == 11 && ($2 > 5 || ($2 == 5 && patch + 0 >= 1)))
    }
    END { exit !ok }'; then
    fail "npm $npm_version is older than 11.5.1, which trusted publishing needs"
fi

# 3, continued. A prerelease is `latest` while no stable version is on npm.
if [ "$tag" != latest ]; then
    scratch=$(mktemp -d) || fail "cannot make a scratch directory"
    if npm view @vinexhq/vinex versions --json >"$scratch/versions" 2>"$scratch/versions.err"; then
        grep -Eq '"[0-9]+\.[0-9]+\.[0-9]+"' "$scratch/versions" || tag=latest
    elif grep -q E404 "$scratch/versions.err"; then
        tag=latest
    else
        cat "$scratch/versions.err" >&2
        rm -rf "$scratch"
        fail "cannot list @vinexhq/vinex's versions; nothing was published"
    fi
    rm -rf "$scratch"
fi

# 5. Publish.
exec sh "$(dirname -- "$0")/npm-publish.sh" --owners-from @vinexhq/vinex-linux-x64 \
    "$dir" "$version" "$tag"
