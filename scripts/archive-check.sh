#!/bin/sh
# M4 case 18 (plans/m4-installable-alpha.md §1.3): a release archive holds
# exactly the expected files. POSIX sh.
#
#   sh scripts/archive-check.sh <archive> <target> <expected-file>...
#
# Lists a `.tar.gz` (`tar tzf`) or a `.zip` (`unzip -Z1`, or bsdtar where
# unzip is missing: Git Bash on the Windows runners has none, and lists with
# Windows' own `System32\tar.exe`), and compares its regular-file entries
# (directory entries are skipped) with the expected files. dist puts a
# `.tar.gz`'s files in `vinex-<target>/`, and a `.zip`'s at its root.
# Prints `missing <path>` or `unexpected <path>` for each difference and
# exits 1; exits 0 when the archive matches, 2 on a usage error or an
# unreadable archive.

set -eu

if [ "$#" -lt 3 ]; then
    echo "usage: sh $0 <archive> <target> <expected-file>..." >&2
    exit 2
fi
archive=$1
target=$2
shift 2

case $archive in
    *.tar.gz) prefix="vinex-$target/" ;;
    *.zip) prefix="" ;;
    *)
        echo "archive-check: $archive: not a .tar.gz or a .zip" >&2
        exit 2
        ;;
esac

# A zip's entries, one per line.
list_zip() {
    if command -v unzip > /dev/null 2>&1; then
        unzip -Z1 "$1"
    elif command -v bsdtar > /dev/null 2>&1; then
        bsdtar -tf "$1"
    elif [ -n "${SYSTEMROOT:-}" ] && command -v cygpath > /dev/null 2>&1; then
        "$(cygpath -u "$SYSTEMROOT")/System32/tar.exe" -tf "$1"
    else
        echo "archive-check: no unzip or bsdtar to list $1" >&2
        return 2
    fi
}

tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

# A listing that fails is an unreadable archive, not an empty one.
case $archive in
    *.tar.gz) tar tzf "$archive" > "$tmp/listing" || exit 2 ;;
    *) list_zip "$archive" > "$tmp/listing" || exit 2 ;;
esac

# grep exits 1 when every entry is a directory: not an error here.
grep -v '/$' "$tmp/listing" > "$tmp/files" || [ "$?" -eq 1 ] || exit 2
LC_ALL=C sort "$tmp/files" > "$tmp/actual"
for file in "$@"; do
    printf '%s%s\n' "$prefix" "$file"
done | LC_ALL=C sort > "$tmp/expected"

# No pipes from here: `set -e` sees only a pipeline's last command fail.
LC_ALL=C comm -23 "$tmp/expected" "$tmp/actual" > "$tmp/missing"
LC_ALL=C comm -13 "$tmp/expected" "$tmp/actual" > "$tmp/unexpected"
sed 's/^/missing /' "$tmp/missing" > "$tmp/report"
sed 's/^/unexpected /' "$tmp/unexpected" >> "$tmp/report"

if [ -s "$tmp/report" ]; then
    cat "$tmp/report"
    exit 1
fi
echo "archive-check: $archive holds the $# expected files"
