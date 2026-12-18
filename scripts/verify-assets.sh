#!/bin/sh
# M4 case 27 (plans/m4-installable-alpha.md §5.3): publish.yml's check of a
# published release's assets, downloaded to <dir>.
#
#   sh scripts/verify-assets.sh --dir <dir> --sha <commit> --repo <owner/name> --version <v>
#   sh scripts/verify-assets.sh --list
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
    echo "       sh $0 --list" >&2
    exit 2
}

# The 26 files of a release (design §1.3; the npm tarballs, M5 design §1.5;
# the Homebrew formula, M5 design D10). release.yml's global job reads this
# list (--list).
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
npm-vinex-win32-arm64.tgz
vinex.rb"

if [ "$#" -eq 1 ] && [ "$1" = --list ]; then
    printf '%s\n' "$files"
    exit 0
fi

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

# The release holds the 26 files, exactly: names on stderr each missing one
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

# Each npm tarball holds its own package at this version (M5 phase 2 review
# N4): an attestation binds no name, and sha256.sum doesn't list them.
# npm-publish.sh checks the same before any npm call; checked here, a
# swapped tarball is refused before the npm environment's approval.
python3 -I - "$dir" "$version" <<'EOF' || status=1
import json, os, sys, tarfile
d, version = sys.argv[1:]
keys = ["darwin-arm64", "darwin-x64", "linux-x64", "linux-arm64", "win32-x64", "win32-arm64"]
problems = []
for asset, want in [("npm-vinex.tgz", "@vinexhq/vinex")] + [
        ("npm-vinex-%s.tgz" % k, "@vinexhq/vinex-%s" % k) for k in keys]:
    try:
        with tarfile.open(os.path.join(d, asset), "r:gz") as t:
            m = json.load(t.extractfile("package/package.json"))
        name, got = m["name"], m["version"]
    except Exception:
        problems.append("%s: cannot read package/package.json" % asset)
        continue
    if name != want:
        problems.append("%s is %s, not %s" % (asset, name, want))
    if got != version:
        problems.append("%s is version %s, not %s" % (asset, got, version))
for p in problems:
    print(p, file=sys.stderr)
sys.exit(1 if problems else 0)
EOF

# vinex.rb agrees with this release (M5 design D10): each of the four Unix
# archives has one `url`, in this release, and its `sha256` is sha256.sum's;
# the `version` is this one. An attestation binds bytes, not meaning: an
# attested vinex.rb from another run passes it.
python3 -I - "$dir/vinex.rb" "$dir/sha256.sum" "$repo" "$version" <<'EOF' || status=1
import re, sys
formula, sums, repo, version = sys.argv[1:]
base = "https://github.com/%s/releases/download/v%s/" % (repo, version)
archives = ["vinex-aarch64-apple-darwin.tar.gz", "vinex-x86_64-apple-darwin.tar.gz",
            "vinex-aarch64-unknown-linux-musl.tar.gz", "vinex-x86_64-unknown-linux-musl.tar.gz"]
recorded = {}
for line in open(sums, encoding="utf-8"):
    m = re.fullmatch(r"([0-9a-f]{64}) [ *](.+)\n?", line)
    if m:
        recorded.setdefault(m.group(2), []).append(m.group(1))
problems, versions, named = [], [], {}
url = None
for line in open(formula, encoding="utf-8"):
    m = re.fullmatch(r'\s*(url|sha256|version) "([^"]*)"\s*', line)
    if not m:
        continue
    key, value = m.groups()
    if key == "version":
        versions.append(value)
    elif key == "url":
        url = value
        name = url.rsplit("/", 1)[-1]
        if name not in archives:
            problems.append("vinex.rb: url %s names none of the four Unix archives" % url)
        elif url != base + name:
            problems.append("vinex.rb: url %s is not in release v%s" % (url, version))
        named.setdefault(name, [])
    elif url is not None:
        named[url.rsplit("/", 1)[-1]].append(value)
        url = None
for name in archives:
    digests = named.get(name)
    if digests is None:
        problems.append("vinex.rb: no url for %s" % name)
    elif len(digests) != 1 or recorded.get(name) != digests:
        problems.append("vinex.rb: sha256 for %s is not sha256.sum's" % name)
if versions != [version]:
    problems.append("vinex.rb: version %s, not %s" % (" ".join(versions) or "missing", version))
for p in problems:
    print(p, file=sys.stderr)
sys.exit(1 if problems else 0)
EOF

exit "$status"
