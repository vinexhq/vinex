#!/bin/sh
# Checks a published vinex version from the npm registry, as a user gets it
# (plans/m5-agents-mcp.md §1.5): publish.yml's `verify-npm` runs it on each
# of the six install-check runners, which together cover all seven packages.
#
#   sh scripts/verify-npm.sh <version>
#
# 1. In a scratch npm cache, `npx -y @vinexhq/vinex@<version> --version` prints
#    exactly `vinex <version>`.
# 2. In a scratch project: `npm init -y`, `npm install --save-exact
#    @vinexhq/vinex@<version>`, then `npm audit signatures`, which must exit
#    0 and report every audited package (@vinexhq/vinex and this runner's
#    platform package: 2 or more) with a verified registry signature and a
#    verified attestation, and none missing or invalid.
#
# Exits 1 when a check fails, 2 on a usage error. Needs npm and npx.

set -u
set -f

usage() {
    echo "usage: sh $0 <version>" >&2
    exit 2
}

fail() {
    echo "verify-npm: $*" >&2
    exit 1
}

[ $# -eq 1 ] || usage
version=$1
number='[0-9][0-9]*'
release="$number\.$number\.$number"
expr "x$version" : "x$release\$" >/dev/null ||
    expr "x$version" : "x$release-alpha\.$number\$" >/dev/null ||
    expr "x$version" : "x$release-rc\.$number\$" >/dev/null ||
    usage

scratch=$(mktemp -d) || exit 1
# shellcheck disable=SC2329 # called by the EXIT trap
cleanup() {
    rm -rf "$scratch"
}
trap cleanup EXIT
trap 'exit 1' HUP INT TERM

# A cache nothing else has filled: the packages come from the registry.
npm_config_cache="$scratch/cache"
export npm_config_cache
mkdir "$scratch/cache" "$scratch/npx" "$scratch/project" || exit 1

# 1. npx runs the version asked for.
got=$(cd "$scratch/npx" && npx -y "@vinexhq/vinex@$version" --version) ||
    fail "npx -y @vinexhq/vinex@$version --version failed"
[ "$got" = "vinex $version" ] ||
    fail "npx -y @vinexhq/vinex@$version --version printed '$got', not 'vinex $version'"
echo "npx @vinexhq/vinex@$version: $got"

# 2. Every installed package's signature and attestation.
cd "$scratch/project" || exit 1
npm init -y >/dev/null || fail "npm init -y failed"
npm install --save-exact "@vinexhq/vinex@$version" >&2 || fail "npm install @vinexhq/vinex@$version failed"
status=0
npm audit signatures >"$scratch/audit" 2>&1 || status=$?
cat "$scratch/audit"
[ "$status" -eq 0 ] || fail "npm audit signatures exited $status"
# `audited <n> package(s)`, `<n> package(s) ha(s|ve) verified registry
# signature(s)`, `<n> … verified attestation(s)`: the first number of each.
count() {
    awk -v pattern="$1" '$0 ~ pattern { print $1; exit }' "$scratch/audit"
}
audited=$(awk '/^audited [0-9]+ packages? / { print $2; exit }' "$scratch/audit")
signed=$(count '^[0-9]+ packages? ha(s|ve) (a )?verified registry signatures?$')
attested=$(count '^[0-9]+ packages? ha(s|ve) (a )?verified attestations?$')
if grep -E -i -q 'missing|invalid' "$scratch/audit"; then
    fail "npm audit signatures reports a missing or invalid signature or attestation"
fi
[ -n "$audited" ] && [ "$audited" -ge 2 ] ||
    fail "npm audit signatures audited ${audited:-no} packages; @vinexhq/vinex and its platform package make 2"
[ "${signed:-0}" -eq "$audited" ] ||
    fail "${signed:-0} of $audited packages have a verified registry signature"
[ "${attested:-0}" -eq "$audited" ] ||
    fail "${attested:-0} of $audited packages have a verified attestation"
echo "@vinexhq/vinex@$version: $audited packages, each signed and attested"
