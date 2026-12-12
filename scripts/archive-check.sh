#!/bin/sh
# M4 case 18 (plans/m4-installable-alpha.md §1.3): a release archive holds
# exactly the expected files. POSIX sh.
#
#   sh scripts/archive-check.sh <archive> <target> <expected-file>...
#
# Lists a `.tar.gz` (`tar tzf`) or a `.zip` (`unzip -Z1`) and compares its
# regular-file entries (directory entries are skipped) with the expected
# files. dist puts a `.tar.gz`'s files in `vinex-<target>/`, and a `.zip`'s at
# its root. Prints `missing <path>` or `unexpected <path>` for each
# difference and exits 1; exits 0 when the archive matches, 2 on a usage
# error or an unreadable archive.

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

tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

# A listing that fails is an unreadable archive, not an empty one.
case $archive in
    *.tar.gz) tar tzf "$archive" > "$tmp/listing" || exit 2 ;;
    *) unzip -Z1 "$archive" > "$tmp/listing" || exit 2 ;;
esac

# grep exits 1 when every entry is a directory: not an error here.
{ grep -v '/$' "$tmp/listing" || true; } | LC_ALL=C sort > "$tmp/actual"
for file in "$@"; do
    printf '%s%s\n' "$prefix" "$file"
done | LC_ALL=C sort > "$tmp/expected"

LC_ALL=C comm -23 "$tmp/expected" "$tmp/actual" | sed 's/^/missing /' > "$tmp/report"
LC_ALL=C comm -13 "$tmp/expected" "$tmp/actual" | sed 's/^/unexpected /' >> "$tmp/report"

if [ -s "$tmp/report" ]; then
    cat "$tmp/report"
    exit 1
fi
echo "archive-check: $archive holds the $# expected files"
