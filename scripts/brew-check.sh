#!/bin/sh
# release.yml's brew-check (plans/m5-agents-mcp.md §9): the run's Homebrew
# formula, installed from a local server holding the run's archives, tested
# and audited, on macOS and Linux. Each subcommand is one step of the job,
# so each can fail on its own.
#
#   sh scripts/brew-check.sh equivalence --dist <dist> --version <v> --base <url>
#   sh scripts/brew-check.sh install --dist <dist> --version <v> --base <url>
#   sh scripts/brew-check.sh test
#   sh scripts/brew-check.sh audit --dist <dist>
#   sh scripts/brew-check.sh cleanup
#
# equivalence: the formula generated for <url> (homebrew-formula.sh), with
#   <url> replaced by the GitHub release's base, is <dist>/vinex.rb byte for
#   byte: the formula installed here and the one published differ only in
#   their archives' URL prefix (design S14). Otherwise the diff is printed.
# install: `brew tap-new --no-git vinexhq-check/tap`, the formula for <url>
#   as its Formula/vinex.rb, `brew install` from it; then the licences and
#   the notices must be in the prefix.
# test: `brew test` of the installed formula (its test block).
# audit: <dist>/vinex.rb, the formula that will be published (GitHub URLs),
#   replaces the tap's, and `brew audit --strict` checks it. Offline (no
#   --online): the GitHub URLs aren't fetched.
# cleanup: uninstalls vinex (if installed), removes the local tap (if
#   there) and the trust its install recorded; fails only when the tap or
#   the trust stays.
#
# Exits 1 when a check fails, 2 on a usage error.

set -u
# No globbing: file names are data.
set -f

usage() {
    echo "usage: sh $0 equivalence|install --dist <dist> --version <v> --base <url>" >&2
    echo "       sh $0 test|cleanup" >&2
    echo "       sh $0 audit --dist <dist>" >&2
    exit 2
}

[ $# -ge 1 ] || usage
command=$1
shift
dist=""
version=""
base=""
while [ $# -gt 0 ]; do
    [ $# -ge 2 ] || usage
    case "$1" in
    --dist) dist=$2 ;;
    --version) version=$2 ;;
    --base) base=$2 ;;
    *) usage ;;
    esac
    shift 2
done

here=$(dirname "$0")
# The local tap brew-check installs from (never vinexhq/tap, the real one).
tap=vinexhq-check/tap

scratch=$(mktemp -d) || exit 1
# shellcheck disable=SC2329 # called by the EXIT trap
cleanup_scratch() {
    rm -rf "$scratch"
}
trap cleanup_scratch EXIT
trap 'exit 1' HUP INT TERM

# local_formula: the formula for <base>, in $scratch/local.rb.
local_formula() {
    sh "$here/homebrew-formula.sh" "$version" "$dist/sha256.sum" "$base" >"$scratch/local.rb"
}

# replace <from> <to> <file>: <file> with each <from> replaced by <to>, on
# stdout (literally: URLs hold `.` and `/`).
replace() {
    awk -v from="$1" -v to="$2" '{
        out = ""
        while ((i = index($0, from)) > 0) {
            out = out substr($0, 1, i - 1) to
            $0 = substr($0, i + length(from))
        }
        print out $0
    }' "$3"
}

case "$command" in
equivalence)
    [ -n "$dist" ] && [ -n "$version" ] && [ -n "$base" ] || usage
    local_formula || exit 1
    replace "$base" "https://github.com/vinexhq/vinex/releases/download/v$version" \
        "$scratch/local.rb" >"$scratch/published.rb"
    if ! diff -u "$dist/vinex.rb" "$scratch/published.rb"; then
        echo "brew-check: the formula for $base differs from vinex.rb in more than its URL prefix" >&2
        exit 1
    fi
    echo "brew-check: the formula for $base is vinex.rb with its URL prefix replaced"
    ;;
install)
    [ -n "$dist" ] && [ -n "$version" ] && [ -n "$base" ] || usage
    local_formula || exit 1
    brew tap-new --no-git "$tap" || exit 1
    repository=$(brew --repository "$tap") || exit 1
    cp "$scratch/local.rb" "$repository/Formula/vinex.rb" || exit 1
    brew install --formula "$tap/vinex" || exit 1
    prefix=$(brew --prefix "$tap/vinex") || exit 1
    status=0
    for f in LICENSE-MIT LICENSE-APACHE THIRD-PARTY-NOTICES.txt; do
        if [ -f "$prefix/$f" ]; then
            echo "brew-check: $prefix/$f"
        else
            echo "brew-check: $prefix/$f is missing" >&2
            status=1
        fi
    done
    exit "$status"
    ;;
test)
    [ -z "$dist$version$base" ] || usage
    brew test "$tap/vinex" || exit 1
    ;;
audit)
    [ -n "$dist" ] && [ -z "$version$base" ] || usage
    repository=$(brew --repository "$tap") || exit 1
    cp "$dist/vinex.rb" "$repository/Formula/vinex.rb" || exit 1
    brew audit --strict --formula "$tap/vinex" || exit 1
    ;;
cleanup)
    [ -z "$dist$version$base" ] || usage
    # Not installed, when an earlier step failed: that is fine.
    brew uninstall --formula "$tap/vinex" || true
    repository=$(brew --repository "$tap") || exit 1
    if [ -d "$repository" ]; then
        brew untap "$tap" || exit 1
    fi
    # Homebrew 6+ keeps the trust the install recorded, tap or no tap: the
    # README's uninstall removes it the same way.
    brew untrust "$tap" || exit 1
    trusted=$(brew trust) || exit 1
    case "$trusted" in
    *"$tap"*)
        echo "brew-check: $tap/vinex is still trusted after brew untrust" >&2
        exit 1
        ;;
    esac
    ;;
*) usage ;;
esac
