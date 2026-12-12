#!/bin/sh
# M4 case 18 (plans/m4-installable-alpha.md §1.3): a release archive holds
# exactly the expected files. POSIX sh.
#
#   sh scripts/archive-check.sh <archive> <target> <expected-file>...
#
# Lists and extracts a `.tar.gz` (`tar`) or a `.zip` (`unzip`, or bsdtar
# where unzip is missing: Git Bash on the Windows runners has none, and uses
# Windows' own `System32\tar.exe`). dist puts a `.tar.gz`'s files in
# `vinex-<target>/`, and a `.zip`'s at its root. The archive must hold the
# expected files, each a non-empty regular file, and no other entry: no other
# file, link or directory. Prints one line per problem (`missing <path>`,
# `unexpected <path>`, `not a regular file <path>`, `empty <path>`,
# `unexpected directory <path>/`) and exits 1; exits 0 when the archive
# matches, 2 on a usage error or an unreadable archive.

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

# `zip_tool list <zip>`: a zip's entries, one per line; `zip_tool extract
# <zip> <dir>`: its files, in <dir>.
zip_tool() {
    if command -v unzip > /dev/null 2>&1; then
        case $1 in
            list) unzip -Z1 "$2" ;;
            *) unzip -q "$2" -d "$3" ;;
        esac
    else
        if command -v bsdtar > /dev/null 2>&1; then
            bsdtar=bsdtar
        elif [ -n "${SYSTEMROOT:-}" ] && command -v cygpath > /dev/null 2>&1; then
            bsdtar="$(cygpath -u "$SYSTEMROOT")/System32/tar.exe"
        else
            echo "archive-check: no unzip or bsdtar to read $2" >&2
            return 2
        fi
        case $1 in
            list) "$bsdtar" -tf "$2" ;;
            *) "$bsdtar" -xf "$2" -C "$3" ;;
        esac
    fi
}

tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

# A listing that fails is an unreadable archive, not an empty one. The
# extracted tree shows what each entry is.
mkdir "$tmp/x"
case $archive in
    *.tar.gz)
        tar tzf "$archive" > "$tmp/listing" || exit 2
        tar xzf "$archive" -C "$tmp/x" || exit 2
        ;;
    *)
        zip_tool list "$archive" > "$tmp/listing" || exit 2
        zip_tool extract "$archive" "$tmp/x" || exit 2
        ;;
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

# `report_found <label> <find test>...`: each entry of the extracted tree
# that passes the test, as `<label> <path>`, sorted.
report_found() {
    label=$1
    shift
    (cd "$tmp/x" && find . -mindepth 1 "$@") > "$tmp/found"
    LC_ALL=C sort "$tmp/found" > "$tmp/found.sorted"
    sed "s#^\\./#$label #" "$tmp/found.sorted" >> "$tmp/report"
}
report_found "not a regular file" ! -type f ! -type d
report_found empty -type f -size 0
# The only directory is a .tar.gz's `vinex-<target>/`.
(cd "$tmp/x" && find . -mindepth 1 -type d) > "$tmp/dirs"
grep -vxF "./${prefix%/}" "$tmp/dirs" > "$tmp/dirs.extra" || [ "$?" -eq 1 ] || exit 2
LC_ALL=C sort "$tmp/dirs.extra" > "$tmp/dirs.sorted"
sed 's#^\./\(.*\)$#unexpected directory \1/#' "$tmp/dirs.sorted" >> "$tmp/report"

if [ -s "$tmp/report" ]; then
    cat "$tmp/report"
    exit 1
fi
echo "archive-check: $archive holds the $# expected files"
