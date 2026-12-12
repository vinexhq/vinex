#!/bin/sh
# M4 case 21 (plans/m4-installable-alpha.md D9): the Developer Certificate of
# Origin. Every non-merge commit in <base>..<head> carries a Signed-off-by
# trailer equal to its author (CONTRIBUTING.md). POSIX sh.
#
#   sh scripts/dco-check.sh <base> <head>
#
# Merge commits are skipped. One of a commit's Signed-off-by trailers must be
# its author, `%an <%ae>`; the committer doesn't count, so a commit made in
# GitHub's web UI passes when its author signed it off. Names compare exactly
# after trimming and collapsing runs of blanks; emails compare without case.
# Prints one line per failing commit (`<sha> missing Signed-off-by`, `<sha>
# Signed-off-by does not match the author (<name> <email>)`, `<sha> author has
# no email`) and exits 1;
# prints `dco: <n> commit(s) signed off` and exits 0 when every commit passes;
# exits 2 on a usage error or a range git can't resolve.

set -eu

# `Name <email>` with the name trimmed and its runs of blanks collapsed to one
# space, and the email in lower case.
normalise() {
    collapsed=$(printf '%s\n' "$1" | sed 's/[[:space:]][[:space:]]*/ /g; s/^ //; s/ $//')
    name=${collapsed%%<*}
    name=${name% }
    email=$(printf '%s\n' "${collapsed#*<}" | tr '[:upper:]' '[:lower:]')
    printf '%s <%s\n' "$name" "$email"
}

# One field of a commit, with an explicit format and no signature check:
# `log.showSignature` would add the verification text to the output.
field() {
    git -c log.showSignature=false log -1 --no-show-signature --format="$1" "$2"
}

if [ "$#" -ne 2 ] || [ -z "$1" ] || [ -z "$2" ]; then
    echo "usage: dco-check.sh <base> <head>" >&2
    exit 2
fi
base=$1
head=$2
# git prints its own error for a range it can't resolve.
commits=$(git rev-list --no-merges --end-of-options "$base..$head") || exit 2
n=0
failed=0
for sha in $commits; do
    n=$((n + 1))
    short=$(field %h "$sha")
    signoffs=$(field '%(trailers:key=Signed-off-by,valueonly)' "$sha")
    author=$(field '%an <%ae>' "$sha")
    want=$(normalise "$author")
    # A sign-off names a reachable identity; `<>` names no one.
    if [ -z "$(field %ae "$sha")" ]; then
        echo "$short author has no email"
        failed=1
        continue
    fi
    if [ -z "$signoffs" ]; then
        echo "$short missing Signed-off-by"
        failed=1
        continue
    fi
    matched=0
    while IFS= read -r signoff; do
        if [ "$(normalise "$signoff")" = "$want" ]; then
            matched=1
        fi
    done <<SIGNOFFS
$signoffs
SIGNOFFS
    if [ "$matched" -eq 0 ]; then
        echo "$short Signed-off-by does not match the author ($author)"
        failed=1
    fi
done
if [ "$failed" -ne 0 ]; then
    exit 1
fi
echo "dco: $n commit(s) signed off"
