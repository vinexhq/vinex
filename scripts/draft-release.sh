#!/bin/sh
# The release run's last step (plans/m4-installable-alpha.md §3.2, D3): makes
# a **draft** release of the run's 26 files, then checks the draft. The human
# publishes the draft; this script never publishes, and never deletes.
#
#   sh scripts/draft-release.sh --dir <dist-dir> --sha <commit> --repo <owner/name> --summary <file>
#
# 1. Reads the tag, title, prerelease flag and notes from
#    <dist-dir>/dist-manifest.json.
# 2. Creates the draft, targeting <commit>, with the 26 files.
# 3. Downloads the draft's assets and compares each digest with the run's.
# 4. Verifies each asset's attestation (made by release.yml on main, from
#    <commit>).
# 5. Appends the draft's URL and the 26 digests to <summary>.
#
# Exits 1 when a check fails; 2 on a usage error, or when GitHub can't say
# whether the release exists (never read as "it doesn't"). A failure after
# step 2 leaves the draft for the human to delete. Needs gh (GH_TOKEN) and
# python3.

set -u
# No globbing: file names are data.
set -f

usage() {
    echo "usage: sh $0 --dir <dist-dir> --sha <commit> --repo <owner/name> --summary <file>" >&2
    exit 2
}

dir=""
sha=""
repo=""
summary=""
while [ $# -gt 0 ]; do
    [ $# -ge 2 ] || usage
    case "$1" in
    --dir) dir=$2 ;;
    --sha) sha=$2 ;;
    --repo) repo=$2 ;;
    --summary) summary=$2 ;;
    *) usage ;;
    esac
    shift 2
done
[ -n "$dir" ] && [ -n "$sha" ] && [ -n "$repo" ] && [ -n "$summary" ] || usage

# The 26 files of a release (design §1.3; the npm tarballs, M5 design §1.5;
# the Homebrew formula, M5 design D10).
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

scratch=$(mktemp -d) || exit 2
# shellcheck disable=SC2329 # called by the EXIT trap
cleanup() {
    rm -rf "$scratch"
}
trap cleanup EXIT
trap 'exit 1' HUP INT TERM

# The SHA-256 of a file (macOS has shasum, not always sha256sum).
sha256() {
    if command -v sha256sum >/dev/null 2>&1; then
        sha256sum "$1" | cut -d ' ' -f 1
    else
        shasum -a 256 "$1" | cut -d ' ' -f 1
    fi
}

# missing <dir>: names on stderr each of the 26 files <dir> lacks; fails if
# there is one.
missing() {
    status=0
    for f in $files; do
        if [ ! -f "$1/$f" ]; then
            echo "missing asset $f" >&2
            status=1
        fi
    done
    return "$status"
}

# unexpected <dir>: names on stderr each entry of <dir> that isn't one of the
# 26 files; fails if there is one.
unexpected() {
    status=0
    for entry in $(cd "$1" && find . -mindepth 1 -maxdepth 1 | sed 's|^\./||' | LC_ALL=C sort); do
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
    return "$status"
}

# Before anything reaches GitHub: the run's files, exactly.
missing "$dir"
found=$?
unexpected "$dir" && [ "$found" -eq 0 ] || exit 1

# 1. The manifest: the tag, the title and the prerelease flag, one per line;
# the notes in a file. The tag must be v<app_version>, in the release tag
# form, before it is passed to gh.
python3 -I - "$dir/dist-manifest.json" "$scratch/notes.md" >"$scratch/release" <<'EOF' || exit 1
import json, re, sys
m = json.load(open(sys.argv[1], encoding="utf-8"))
tag, version = m["announcement_tag"], m["releases"][0]["app_version"]
if tag != "v" + version or not re.fullmatch(r"v[0-9]+\.[0-9]+\.[0-9]+(-[0-9A-Za-z.]+)?", tag):
    sys.exit("dist-manifest.json: announcement_tag %s is not v<app_version> (%s)"
             % (json.dumps(tag), json.dumps(version)))
open(sys.argv[2], "w", encoding="utf-8").write(m["announcement_github_body"])
print(m["announcement_tag"])
print(m["announcement_title"])
print("true" if m["announcement_is_prerelease"] is True else "false")
EOF
tag=$(sed -n 1p "$scratch/release")
title=$(sed -n 2p "$scratch/release")
prerelease=$(sed -n 3p "$scratch/release")

# A release, or a draft, with this tag already: never a second one. Only
# gh's "release not found" means there is none; any other failure to ask
# stops here.
if gh release view "$tag" --repo "$repo" >/dev/null 2>"$scratch/view.err"; then
    echo "release $tag already exists" >&2
    exit 1
elif ! grep -F -x -q 'release not found' "$scratch/view.err"; then
    cat "$scratch/view.err" >&2
    echo "cannot tell whether release $tag exists" >&2
    exit 2
fi

# 2. The draft. A draft creates no tag: the human's publish does.
set -- release create "$tag" --repo "$repo" --draft
[ "$prerelease" = true ] && set -- "$@" --prerelease
set -- "$@" --target "$sha" --title "$title" --notes-file "$scratch/notes.md"
for f in $files; do
    set -- "$@" "$dir/$f"
done
gh "$@" || exit 1

# 3. The draft's assets, as GitHub serves them.
gh release download "$tag" --repo "$repo" --dir "$scratch/download" || exit 1
mismatch=0
for f in $files; do
    if [ ! -f "$scratch/download/$f" ] ||
        [ "$(sha256 "$scratch/download/$f")" != "$(sha256 "$dir/$f")" ]; then
        echo "digest mismatch $f" >&2
        mismatch=1
    fi
done
unexpected "$scratch/download" || mismatch=1
[ "$mismatch" -eq 0 ] || exit 1

# 4. Each asset was made by release.yml, run on main, from <commit>: not
# by another run, on another commit, of the same version.
unverified=0
for f in $files; do
    if ! gh attestation verify "$scratch/download/$f" --repo "$repo" \
        --signer-workflow "$repo/.github/workflows/release.yml" --source-ref refs/heads/main \
        --source-digest "$sha"; then
        echo "attestation failed $f" >&2
        unverified=1
    fi
done
[ "$unverified" -eq 0 ] || exit 1

# 5. The draft's URL and the digests, for the human who publishes it.
url=$(gh release view "$tag" --repo "$repo" --json url --jq .url) || exit 1
{
    echo "## Draft release $tag"
    echo
    echo "$url"
    echo
    echo '```'
    for f in $files; do
        echo "$(sha256 "$dir/$f")  $f"
    done
    echo '```'
} >>"$summary"
