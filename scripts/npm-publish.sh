#!/bin/sh
# Publishes vinex's seven npm packages in an order that can't break an
# install (plans/m5-agents-mcp.md §1.5): the six platform packages first,
# then, only once all six are fetchable with the expected integrity, the
# main package @vinexhq/vinex, which depends on them. npm installs it
# silently without a missing optional dependency, and npx caches that broken
# install: @vinexhq/vinex must never be visible before its platform packages
# are.
#
#   sh scripts/npm-publish.sh [--expect <integrities-file>] [--owners-from <pkg>] <dir> <version> <dist-tag>
#
# <dir> holds the seven tarballs (npm-vinex.tgz, npm-vinex-<key>.tgz). Each
# tarball's package.json must say <version>. The registry and credentials are
# npm's own configuration, never this script's.
#
# 0. With --expect, every tarball in <dir> is listed in the file with the
#    same integrity, and every listed one exists, or nothing is published
#    (no npm call at all).
#    Then @vinexhq/vinex must be free (E404) or list `npm whoami` among its
#    owners (`npm owner ls @vinexhq/vinex`), or nothing is published. With
#    --owners-from, @vinexhq/vinex must instead share an owner with <pkg>:
#    trusted publishing has no login for `npm whoami` (npm's OIDC token is
#    for publishing only), and the platform packages are ours.
# 1. Each platform package: `npm view <pkg>@<version> dist.integrity`. The
#    local tarball's integrity: skip (a re-run). Another one: fail, that
#    version is burnt and never overwritten. Not published (empty output, or
#    E404): `npm publish <tarball> --tag <dist-tag> --access public`. Any other
#    failure: fail; an error is never read as "not published".
# 2. Waits until the six are fetchable with their integrity:
#    NPM_PUBLISH_TRIES tries (default 60), NPM_PUBLISH_INTERVAL_S seconds apart
#    (default 10). Giving up fails, naming the packages still missing.
# 3. Then @vinexhq/vinex, the same way, and waits for it too.
#
# Prints one line per package (skip, published, or the failure). Exits 1 when
# a check fails, 2 on a usage error. A partial run leaves at most platform
# packages nothing points to; re-running finishes it. Needs npm and
# python3.

set -u
# No globbing: file names are data.
set -f

usage() {
    echo "usage: sh $0 [--expect <integrities-file>] [--owners-from <pkg>] <dir> <version> <dist-tag>" >&2
    exit 2
}

fail() {
    echo "npm-publish: $*" >&2
    exit 1
}

expect=""
if [ "${1:-}" = --expect ]; then
    [ $# -ge 2 ] || usage
    expect=$2
    shift 2
fi
owners_from=""
if [ "${1:-}" = --owners-from ]; then
    [ $# -ge 2 ] || usage
    owners_from=$2
    shift 2
    case "$owners_from" in
    "" | -* | *[!0-9A-Za-z@/._-]*) usage ;;
    esac
fi
[ $# -eq 3 ] || usage
dir=$1
version=$2
tag=$3
case "$version" in
"" | *[!0-9A-Za-z.+-]*) usage ;;
esac
case "$tag" in
"" | -* | *[!0-9A-Za-z.-]*) usage ;;
esac
tries=${NPM_PUBLISH_TRIES:-60}
interval=${NPM_PUBLISH_INTERVAL_S:-10}
case "$tries$interval" in
*[!0-9]*) usage ;;
esac

# An absolute directory: npm reads `out/npm-vinex.tgz` as the GitHub
# repository out/npm-vinex.tgz, not as a file (review S4).
dir=$(CDPATH='' cd -- "$dir" && pwd) || fail "no directory $1"

python=python3
if ! command -v python3 >/dev/null 2>&1; then python=python; fi

keys="darwin-arm64 darwin-x64 linux-x64 linux-arm64 win32-x64 win32-arm64"
# The main package, the launcher's; npm-vinex.tgz, key `vinex` below.
main=@vinexhq/vinex

asset() {
    if [ "$1" = vinex ]; then echo npm-vinex.tgz; else echo "npm-vinex-$1.tgz"; fi
}

scratch=$(mktemp -d) || exit 1
# shellcheck disable=SC2329 # called by the EXIT trap
cleanup() {
    rm -rf "$scratch"
}
trap cleanup EXIT
trap 'exit 1' HUP INT TERM

# Every npm-*.tgz in <dir>, read once: `<file> <integrity> <name> <version>`
# per line (npm's dist.integrity, and package/package.json's fields), or
# `<file> - - -` for a tarball whose package.json can't be read.
"$python" -I -c '
import base64, hashlib, json, os, sys, tarfile
d = sys.argv[1]
for n in sorted(os.listdir(d)):
    if not (n.startswith("npm-") and n.endswith(".tgz")):
        continue
    p = os.path.join(d, n)
    if not os.path.isfile(p):
        continue
    with open(p, "rb") as f:
        sri = "sha512-" + base64.b64encode(hashlib.sha512(f.read()).digest()).decode()
    try:
        with tarfile.open(p, "r:gz") as t:
            m = json.load(t.extractfile("package/package.json"))
        name, version = m["name"], m["version"]
        if not all(isinstance(v, str) and v and " " not in v for v in (name, version)):
            raise ValueError
    except Exception:
        name = version = "-"
    print(n, sri, name, version)
' "$dir" >"$scratch/tarballs" || fail "cannot read the tarballs in $dir"

# <file>'s column <n> (2: integrity, 3: name, 4: version).
info() {
    awk -v f="$1" -v c="$2" '$1 == f { print $c }' "$scratch/tarballs"
}

# Every tarball is there and is its package at this version, before
# anything else.
for key in $keys vinex; do
    file=$(asset "$key")
    if [ "$key" = vinex ]; then pkg=$main; else pkg="@vinexhq/vinex-$key"; fi
    [ -n "$(info "$file" 2)" ] || fail "missing tarball $file in $dir"
    got=$(info "$file" 4)
    [ "$got" != - ] || fail "cannot read $file's package.json"
    [ "$(info "$file" 3)" = "$pkg" ] || fail "$file is not $pkg"
    [ "$got" = "$version" ] || fail "$file is version $got, not $version"
done

# 0. The tarballs are the ones the file lists.
if [ -n "$expect" ]; then
    [ -f "$expect" ] || fail "no file $expect"
    differ=0
    # shellcheck disable=SC2013 # one name per line, never a space in it
    for name in $(awk '{ print $1 }' "$scratch/tarballs"); do
        want=$(awk -v n="$name" '$1 == n { print $2 }' "$expect")
        if [ -z "$want" ]; then
            echo "npm-publish: $name is not in $expect" >&2
            differ=1
        elif [ "$want" != "$(info "$name" 2)" ]; then
            echo "npm-publish: $name is not the tarball $expect lists (integrity $want)" >&2
            differ=1
        fi
    done
    # shellcheck disable=SC2013 # a name with a space is in no directory
    for name in $(awk '{ print $1 }' "$expect"); do
        if [ ! -f "$dir/$name" ]; then
            echo "npm-publish: $name, listed in $expect, is not in $dir" >&2
            differ=1
        fi
    done
    [ "$differ" -eq 0 ] || exit 1
fi

# What the registry holds of <pkg>@<version>: `same`, `other <integrity>`,
# `none`, or `error <message>`.
registry() {
    status=0
    npm view "$1@$version" dist.integrity >"$scratch/view.out" 2>"$scratch/view.err" || status=$?
    got=$(tr -d '\r\n' <"$scratch/view.out")
    if [ "$status" -eq 0 ]; then
        if [ -z "$got" ]; then
            echo none
        elif [ "$got" = "$2" ]; then
            echo same
        else
            echo "other $got"
        fi
    elif grep -q E404 "$scratch/view.err"; then
        echo none
    else
        echo "error $(tr '\n' ' ' <"$scratch/view.err")"
    fi
}

# Publishes <pkg> from <dir>/<file> unless the registry has it already.
publish() {
    pkg=$1
    file=$2
    state=$(registry "$pkg" "$(info "$file" 2)")
    case "$state" in
    same) echo "skip $pkg@$version" ;;
    none)
        npm publish "$dir/$file" --tag "$tag" --access public >&2 || fail "npm publish of $pkg@$version failed"
        echo "published $pkg@$version"
        ;;
    other*) fail "$pkg@$version is published with another tarball (${state#other }); a version is never overwritten" ;;
    *) fail "cannot ask the registry about $pkg@$version: ${state#error }" ;;
    esac
}

# Waits until each <pkg>=<file> is fetchable with its integrity.
wait_for() {
    pending="$*"
    try=1
    while :; do
        still=""
        for pair in $pending; do
            pkg=${pair%%=*}
            state=$(registry "$pkg" "$(info "${pair#*=}" 2)")
            case "$state" in
            same) ;;
            other*) fail "$pkg@$version is published with another tarball (${state#other })" ;;
            *) still="$still $pair" ;;
            esac
        done
        [ -n "$still" ] || return 0
        if [ "$try" -ge "$tries" ]; then
            names=""
            for pair in $still; do names="$names ${pair%%=*}"; done
            fail "not fetchable after $tries tries:$names; $main was not published"
        fi
        pending=$still
        try=$((try + 1))
        sleep "$interval"
    done
}

# The main package @vinexhq/vinex is free, or its owners include whoever
# is logged in: otherwise it couldn't follow its platform packages, whose
# versions would be burnt for nothing (review S5). Asked before anything is
# published.
status=0
npm view "$main" name >"$scratch/name.out" 2>"$scratch/name.err" || status=$?
if [ "$status" -eq 0 ] && [ "$(tr -d '\r\n' <"$scratch/name.out")" = "$main" ]; then
    npm owner ls "$main" >"$scratch/owners" 2>"$scratch/owners.err" ||
        fail "cannot list the owners of $main: $(tr '\n' ' ' <"$scratch/owners.err")"
    owners=$(awk 'NF { printf "%s%s", sep, $1; sep = ", " }' "$scratch/owners")
    if [ -n "$owners_from" ]; then
        npm owner ls "$owners_from" >"$scratch/ours" 2>"$scratch/ours.err" ||
            fail "cannot list the owners of $owners_from: $(tr '\n' ' ' <"$scratch/ours.err")"
        ours=$(awk 'NF { printf "%s%s", sep, $1; sep = ", " }' "$scratch/ours")
        me=$(awk 'NR == FNR { if (NF) owns[$1] = 1; next } NF && ($1 in owns) { print $1; exit }' \
            "$scratch/ours" "$scratch/owners")
        [ -n "$me" ] ||
            fail "the package $main exists and none of its owners ($owners) owns $owners_from ($ours); nothing was published"
    else
        me=$(npm whoami 2>"$scratch/whoami.err") || fail "cannot tell who is logged in to npm: $(tr '\n' ' ' <"$scratch/whoami.err")"
        # One of the owners' names, matched in awk: no pipe into `grep -q`
        # (tests/scripts.rs), safe should this script ever use pipefail.
        if ! ME=$me awk '($1 "") == ENVIRON["ME"] { found = 1 } END { exit !found }' "$scratch/owners"; then
            fail "the package $main exists and $me is not one of its owners ($owners); nothing was published"
        fi
    fi
    echo "$main exists; $me is one of its owners"
elif [ "$status" -ne 0 ] && grep -q E404 "$scratch/name.err"; then
    echo "$main is not on the registry yet"
else
    fail "cannot ask the registry about $main: $(tr '\n' ' ' <"$scratch/name.err")"
fi

platforms=""
for key in $keys; do
    pkg="@vinexhq/vinex-$key"
    file=$(asset "$key")
    publish "$pkg" "$file"
    platforms="$platforms $pkg=$file"
done
# shellcheck disable=SC2086 # one word per package
wait_for $platforms
publish "$main" npm-vinex.tgz
wait_for "$main=npm-vinex.tgz"
