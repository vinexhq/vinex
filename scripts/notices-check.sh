#!/bin/sh
# M4 (review S1): THIRD-PARTY-NOTICES.txt names every crate a release binary
# contains, the Rust standard library's own crates included. POSIX sh.
#
#   sh scripts/notices-check.sh <binary> <notices>
#
# A crate leaves its source paths in the binary (panic locations:
# `…/hashbrown-0.17.1/src/raw.rs`, `…\serde_json-1.0.157\src\de.rs`); each
# such `<name>-<version>` must appear in the notices as a line
# `  - <name> <version>`, alone or followed by a space. Prints
# `not in the notices: <name> <version>` for each one missing and exits 1;
# exits 0 when none is, 2 on a usage error or an unreadable file.

set -eu

if [ "$#" -ne 2 ]; then
    echo "usage: sh $0 <binary> <notices>" >&2
    exit 2
fi
binary=$1
notices=$2
if [ ! -r "$binary" ] || [ ! -r "$notices" ]; then
    echo "notices-check: cannot read $binary or $notices" >&2
    exit 2
fi

tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

# grep exits 1 when it finds no path: not an error here, an empty list.
LC_ALL=C grep -aoE '[A-Za-z0-9_-]+-[0-9]+\.[0-9]+\.[0-9]+[/\\]src[/\\]' "$binary" > "$tmp/paths" ||
    [ "$?" -eq 1 ] || exit 2
sed -E 's#-([0-9]+\.[0-9]+\.[0-9]+)[/\\]src[/\\]$# \1#' "$tmp/paths" > "$tmp/names"
LC_ALL=C sort -u "$tmp/names" > "$tmp/crates"

: > "$tmp/report"
while IFS= read -r crate; do
    if ! grep -qE "^  - $(printf '%s' "$crate" | sed 's/\./\\./g')( |$)" "$notices"; then
        echo "not in the notices: $crate" >> "$tmp/report"
    fi
done < "$tmp/crates"

if [ -s "$tmp/report" ]; then
    cat "$tmp/report"
    exit 1
fi
echo "notices-check: $notices names the $(wc -l < "$tmp/crates" | tr -d ' ') crates in $binary"
