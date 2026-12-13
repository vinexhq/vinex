#!/bin/sh
# Builds vinex's seven npm packages from the six release archives
# (plans/m5-agents-mcp.md §1.5): `vinex`, a Node launcher, and
# @vinexhq/vinex-<os>-<cpu>, each holding its archive's binary byte for byte.
# No package has an install script.
#
#   sh scripts/npm-packages.sh <distrib> <version> <out>
#
# <distrib> holds the six archives (vinex-<target>.tar.gz or .zip). Each
# package is staged in <out>/staging/<key>/ (`vinex` for the launcher's) and
# packed by `npm pack`; the tarballs get their release asset names,
# npm-vinex.tgz and npm-vinex-<key>.tgz, in <out>, with <out>/integrities.txt:
# one `<asset> <integrity>` line each (npm's dist.integrity, sha512-<base64>),
# sorted by name.
#
# Exits 1 on a missing archive (naming it, before anything is staged) or a
# failed step; 2 on a usage error. Needs npm, tar, unzip and python3.

set -u
# No globbing: file names are data.
set -f

usage() {
    echo "usage: sh $0 <distrib> <version> <out>" >&2
    exit 2
}

fail() {
    echo "npm-packages: $*" >&2
    exit 1
}

[ $# -eq 3 ] || usage
distrib=$1
version=$2
out=$3
# The version goes into JSON and a JavaScript string as it is.
case "$version" in
"" | *[!0-9A-Za-z.+-]*) usage ;;
esac

root=$(CDPATH='' cd -- "$(dirname -- "$0")/.." && pwd) || exit 2

# <target> <archive kind> <npm key> <os> <cpu> <OS shown> <binary>
targets="aarch64-apple-darwin tar.gz darwin-arm64 darwin arm64 macOS vinex
x86_64-apple-darwin tar.gz darwin-x64 darwin x64 macOS vinex
x86_64-unknown-linux-musl tar.gz linux-x64 linux x64 Linux vinex
aarch64-unknown-linux-musl tar.gz linux-arm64 linux arm64 Linux vinex
x86_64-pc-windows-msvc zip win32-x64 win32 x64 Windows vinex.exe
aarch64-pc-windows-msvc zip win32-arm64 win32 arm64 Windows vinex.exe"

python=python3
if ! command -v python3 >/dev/null 2>&1; then python=python; fi

# Every archive first: nothing is staged when one is missing.
missing=0
while read -r target kind _; do
    if [ ! -f "$distrib/vinex-$target.$kind" ]; then
        echo "npm-packages: missing archive vinex-$target.$kind in $distrib" >&2
        missing=1
    fi
done <<EOF
$targets
EOF
[ "$missing" -eq 0 ] || exit 1

scratch=$(mktemp -d) || exit 1
# shellcheck disable=SC2329 # called by the EXIT trap
cleanup() {
    rm -rf "$scratch"
}
trap cleanup EXIT
trap 'exit 1' HUP INT TERM

mkdir -p "$out/staging" || exit 1

repository='"homepage": "https://github.com/vinexhq/vinex",
  "repository": {"type": "git", "url": "git+https://github.com/vinexhq/vinex.git"},'

# The platform packages.
while read -r target kind key os cpu shown exe; do
    extracted="$scratch/extract-$key"
    mkdir -p "$extracted" || exit 1
    if [ "$kind" = zip ]; then
        unzip -q "$distrib/vinex-$target.$kind" -d "$extracted" || fail "cannot extract vinex-$target.$kind"
        files=$extracted
    else
        tar -xzf "$distrib/vinex-$target.$kind" -C "$extracted" || fail "cannot extract vinex-$target.$kind"
        files="$extracted/vinex-$target"
    fi
    stage="$out/staging/$key"
    rm -rf "$stage"
    mkdir -p "$stage/bin" || exit 1
    for f in LICENSE-MIT LICENSE-APACHE THIRD-PARTY-NOTICES.txt "$exe"; do
        [ -f "$files/$f" ] || fail "vinex-$target.$kind has no $f"
    done
    cp "$files/LICENSE-MIT" "$files/LICENSE-APACHE" "$files/THIRD-PARTY-NOTICES.txt" "$stage/" || exit 1
    cp "$files/$exe" "$stage/bin/$exe" || exit 1
    chmod 755 "$stage/bin/$exe" || exit 1
    cat >"$stage/package.json" <<EOF
{
  "name": "@vinexhq/vinex-$key",
  "version": "$version",
  "description": "The vinex binary for $shown $cpu; installed by the vinex package",
  "license": "MIT OR Apache-2.0",
  $repository
  "os": ["$os"],
  "cpu": ["$cpu"],
  "preferUnplugged": true,
  "files": ["bin/$exe", "LICENSE-MIT", "LICENSE-APACHE", "THIRD-PARTY-NOTICES.txt", "README.md"]
}
EOF
    # shellcheck disable=SC2016 # the backticks are Markdown
    printf '# @vinexhq/vinex-%s\n\nThe vinex binary for %s %s. Install `vinex` instead: https://github.com/vinexhq/vinex\n' \
        "$key" "$shown" "$cpu" >"$stage/README.md"
done <<EOF
$targets
EOF

# The launcher's package.
stage="$out/staging/vinex"
rm -rf "$stage"
mkdir -p "$stage/bin" || exit 1
sed "s/__VINEX_VERSION__/$version/" "$root/packaging/npm/vinex.js" >"$stage/bin/vinex.js" || exit 1
chmod 755 "$stage/bin/vinex.js" || exit 1
cp "$root/LICENSE-MIT" "$root/LICENSE-APACHE" "$stage/" || exit 1
cat >"$stage/package.json" <<EOF
{
  "name": "vinex",
  "version": "$version",
  "description": "Plain-text, reactive calculations with exact arithmetic, units and currencies; a CLI and MCP server for agents",
  "license": "MIT OR Apache-2.0",
  $repository
  "bin": {"vinex": "bin/vinex.js"},
  "engines": {"node": ">=18"},
  "optionalDependencies": {
    "@vinexhq/vinex-darwin-arm64": "$version",
    "@vinexhq/vinex-darwin-x64": "$version",
    "@vinexhq/vinex-linux-x64": "$version",
    "@vinexhq/vinex-linux-arm64": "$version",
    "@vinexhq/vinex-win32-x64": "$version",
    "@vinexhq/vinex-win32-arm64": "$version"
  },
  "files": ["bin/vinex.js", "LICENSE-MIT", "LICENSE-APACHE", "README.md"]
}
EOF
cat >"$stage/README.md" <<EOF
# vinex

Plain-text, reactive calculations that humans and agents can both read, write and
trust: exact arithmetic, units and currencies, and an MCP server for agents.

    npx -y vinex@$version eval "1 + 1"
    npm install -g vinex@$version

https://github.com/vinexhq/vinex
EOF

# Pack each package into a directory of its own, and give the tarball its
# release asset name.
for key in darwin-arm64 darwin-x64 linux-x64 linux-arm64 win32-x64 win32-arm64 vinex; do
    packed="$scratch/pack-$key"
    mkdir -p "$packed" || exit 1
    (cd "$out/staging/$key" && npm pack --pack-destination "$packed") || fail "npm pack failed for $key"
    tarball=$(ls "$packed")
    [ "$(printf '%s\n' "$tarball" | wc -l)" -eq 1 ] && [ -n "$tarball" ] || fail "npm pack made no single tarball for $key"
    if [ "$key" = vinex ]; then asset=npm-vinex.tgz; else asset="npm-vinex-$key.tgz"; fi
    mv "$packed/$tarball" "$out/$asset" || exit 1
done

# npm's dist.integrity of each tarball.
(cd "$out" && "$python" -I -c '
import base64, hashlib, sys
for name in sorted(sys.argv[1:]):
    with open(name, "rb") as f:
        digest = hashlib.sha512(f.read()).digest()
    print(name, "sha512-" + base64.b64encode(digest).decode())
' npm-vinex.tgz npm-vinex-darwin-arm64.tgz npm-vinex-darwin-x64.tgz npm-vinex-linux-x64.tgz \
    npm-vinex-linux-arm64.tgz npm-vinex-win32-x64.tgz npm-vinex-win32-arm64.tgz >integrities.txt) ||
    fail "cannot compute the integrities"
cat "$out/integrities.txt"
