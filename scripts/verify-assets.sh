#!/bin/sh
# M4 case 27 (plans/m4-installable-alpha.md §5.3): publish.yml's check of a
# published release's assets, downloaded to <dir>.
#
#   sh scripts/verify-assets.sh --dir <dir> --sha <commit> --repo <owner/name> --version <v>
#
# Checks the archives against sha256.sum, verifies each asset's attestation
# (made by release.yml, run on main, from <commit>, the tag's), and that
# dist-manifest.json names <v>. An attestation alone binds an asset to no
# name: an attested archive under another one's name passes it.
#
# Exits 1 when a check fails, 2 on a usage error. Needs gh (GH_TOKEN) and
# python3.

set -u
# No globbing: file names are data.
set -f

usage() {
    echo "usage: sh $0 --dir <dir> --sha <commit> --repo <owner/name> --version <v>" >&2
    exit 2
}

dir=""
sha=""
repo=""
version=""
while [ $# -gt 0 ]; do
    [ $# -ge 2 ] || usage
    case "$1" in
    --dir) dir=$2 ;;
    --sha) sha=$2 ;;
    --repo) repo=$2 ;;
    --version) version=$2 ;;
    *) usage ;;
    esac
    shift 2
done
[ -n "$dir" ] && [ -n "$sha" ] && [ -n "$repo" ] && [ -n "$version" ] || usage

# The 25 files of a release (design §1.3; the npm tarballs, M5 design §1.5).
files="dist-manifest.json
sha256.sum
source.tar.gz
source.tar.gz.sha256
vinex-installer.ps1
vinex-installer.sh
vinex-aarch64-apple-darwin.tar.gz
vinex-aarch64-apple-darwin.tar.gz.sha256
vinex-x86_64-apple-darwin.tar.gz
vinex-x86_64-apple-darwin.tar.gz.sha256
vinex-aarch64-unknown-linux-musl.tar.gz
vinex-aarch64-unknown-linux-musl.tar.gz.sha256
vinex-x86_64-unknown-linux-musl.tar.gz
vinex-x86_64-unknown-linux-musl.tar.gz.sha256
vinex-aarch64-pc-windows-msvc.zip
vinex-aarch64-pc-windows-msvc.zip.sha256
vinex-x86_64-pc-windows-msvc.zip
vinex-x86_64-pc-windows-msvc.zip.sha256
npm-vinex.tgz
npm-vinex-darwin-arm64.tgz
npm-vinex-darwin-x64.tgz
npm-vinex-linux-x64.tgz
npm-vinex-linux-arm64.tgz
npm-vinex-win32-x64.tgz
npm-vinex-win32-arm64.tgz"

# The release holds the 25 files, exactly: names on stderr each missing one
# and each the release run didn't make.
status=0
for f in $files; do
    if [ ! -f "$dir/$f" ]; then
        echo "missing asset $f" >&2
        status=1
    fi
done
for entry in $(cd "$dir" && find . -mindepth 1 -maxdepth 1 | sed 's|^\./||' | LC_ALL=C sort); do
    # One of the lines of $files, matched in the shell. No pipe into
    # `grep -q` (tests/scripts.rs), safe should this script ever use pipefail.
    case "
$files
" in
    *"
$entry
"*) ;;
    *)
        echo "unexpected asset $entry" >&2
        status=1
        ;;
    esac
done
[ "$status" -eq 0 ] || exit 1

# sums <file>: checks the digests <file> lists (`<digest> *<name>`, as dist
# writes them) against the files in <dir>; names on stderr each that
# differs, and fails if one does. macOS has shasum, not always sha256sum.
sums() {
    if command -v sha256sum >/dev/null 2>&1; then
        out=$(cd "$dir" && sha256sum -c "$1" 2>&1)
    else
        out=$(cd "$dir" && shasum -a 256 -c "$1" 2>&1)
    fi && return 0
    printf '%s\n' "$out"
    printf '%s\n' "$out" | sed -n 's/: FAILED.*$//p' | while IFS= read -r name; do
        echo "checksum failed $name" >&2
    done
    return 1
}

# Each archive has the name its digest was recorded under: sha256.sum, itself
# attested, binds the names to the bytes.
sums sha256.sum || status=1

# Each <archive>.sha256, what a user checks a download with, is one line
# naming <archive>, whose digest it gives (dist ends the file with an empty
# line).
for f in $files; do
    case "$f" in
    *.sha256) ;;
    *) continue ;;
    esac
    archive=${f%.sha256}
    named=$(sed -n '1s/^[0-9a-f]\{64\} [ *]//p' "$dir/$f")
    if [ "$named" != "$archive" ] || [ "$(grep -c . "$dir/$f")" -ne 1 ]; then
        echo "$f does not name $archive" >&2
        status=1
    else
        sums "$f" || status=1
    fi
done

# Each asset was made by release.yml, run on main, from <commit>.
for f in $files; do
    if gh attestation verify "$dir/$f" --repo "$repo" \
        --signer-workflow "$repo/.github/workflows/release.yml" --source-ref refs/heads/main \
        --source-digest "$sha"; then
        echo "verified: $f"
    else
        echo "attestation failed $f" >&2
        status=1
    fi
done

# The manifest names the version.
got=$(python3 -I -c 'import json, sys; print(json.load(open(sys.argv[1], encoding="utf-8"))["releases"][0]["app_version"])' "$dir/dist-manifest.json") || exit 1
echo "dist-manifest.json: app_version $got"
if [ "$got" != "$version" ]; then
    echo "dist-manifest.json: app_version $got, not $version" >&2
    status=1
fi

exit "$status"
