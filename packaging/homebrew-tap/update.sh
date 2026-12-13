#!/bin/sh
# Publishes a vinex release's formula in this tap. update.yml runs it, from
# the tap's root, one subcommand per job:
#
#   sh update.sh fetch  <version> <out-dir>
#   sh update.sh test   <formula>
#   sh update.sh commit <formula> <version>
#
# fetch: refuses a version older than the tap's Formula/vinex.rb, then
#   downloads the release's vinex.rb and sha256.sum into <out-dir> (both
#   must exist), verifies both were made by vinex's release.yml on main
#   (their attestations), then checks vinex.rb agrees with the release.
# test: puts <formula> in a local tap (vinexhq-update/tap, never this one),
#   installs it (from the release's URLs), runs its test block and
#   `brew audit --strict`; stops at the first failure. Then uninstalls it
#   and removes the local tap, whatever happened.
# commit: refuses a checkout other than the tap's main, and a version
#   older than the tap's formula (again: the tap may have changed since
#   fetch); copies <formula> to Formula/vinex.rb, commits it as
#   github-actions[bot] ("vinex <version>") and pushes to main; an
#   unchanged formula (a re-run) is left as it is.
#
# Exits 1 when a step fails, 2 on a usage error. Needs gh (GH_TOKEN) for
# fetch, brew for test, git (with push access) for commit.
# The tap's files are written in vinex's repository (packaging/homebrew-tap/),
# where tests/scripts.rs runs this script against stubs.

set -u
# No globbing: file names are data.
set -f

usage() {
    echo "usage: sh $0 fetch <version> <out-dir>" >&2
    echo "       sh $0 test <formula>" >&2
    echo "       sh $0 commit <formula> <version>" >&2
    exit 2
}

fail() {
    echo "update: $*" >&2
    exit 1
}

repo=vinexhq/vinex

# valid_version <v>: X.Y.Z or X.Y.Z-<pre>, as vinex's release tags are
# (without the v).
valid_version() {
    case "$1" in
    "" | *[!0-9A-Za-z.-]*) return 1 ;;
    esac
    # Matched in awk, without a pipe into `grep -q`. The version is ARGV[1],
    # read in BEGIN: no file is opened.
    awk 'BEGIN { exit !(ARGV[1] ~ /^[0-9]+\.[0-9]+\.[0-9]+(-[0-9A-Za-z.]+)?$/) }' "$1"
}

# check_version <v>: a typed version that isn't valid is a usage error.
check_version() {
    valid_version "$1" || usage
}

# older <a> <b>: exits 0 when version <a> comes before <b>, in SemVer's
# order: X, Y and Z as numbers; a prerelease before its release; then the
# prerelease's dot-separated identifiers in turn, numbers as numbers and
# before words, words in ASCII order, and a list before a longer one it
# begins (alpha < alpha.1 < alpha.2 < alpha.10 < beta < rc.1 < release).
older() {
    LC_ALL=C awk -v a="$1" -v b="$2" '
    # Strings, compared as strings (never as numbers, which lose digits).
    function str(x, y) {
        return (x "") < (y "") ? -1 : ((x "") > (y "") ? 1 : 0)
    }
    # Digit strings, compared as numbers of any length.
    function num(x, y) {
        sub(/^0+/, "", x)
        sub(/^0+/, "", y)
        if (length(x) != length(y)) return length(x) < length(y) ? -1 : 1
        return str(x, y)
    }
    function ident(x, y, nx, ny) {
        nx = x ~ /^[0-9]+$/
        ny = y ~ /^[0-9]+$/
        if (nx && ny) return num(x, y)
        if (nx != ny) return nx ? -1 : 1
        return str(x, y)
    }
    function compare(a, b, i, j, pa, pb, ca, cb, n, m, c, k) {
        i = index(a, "-")
        j = index(b, "-")
        pa = i ? substr(a, i + 1) : ""
        pb = j ? substr(b, j + 1) : ""
        split(i ? substr(a, 1, i - 1) : a, ca, ".")
        split(j ? substr(b, 1, j - 1) : b, cb, ".")
        for (k = 1; k <= 3; k++)
            if ((c = num(ca[k], cb[k])) != 0) return c
        if (pa == "" || pb == "") return pa == pb ? 0 : (pa == "" ? 1 : -1)
        n = split(pa, ca, ".")
        m = split(pb, cb, ".")
        for (k = 1; k <= n && k <= m; k++)
            if ((c = ident(ca[k], cb[k])) != 0) return c
        return n == m ? 0 : (n < m ? -1 : 1)
    }
    BEGIN { exit compare(a, b) < 0 ? 0 : 1 }'
}

# not_older <version>: refuses <version> when the tap's Formula/vinex.rb
# (in the current directory) is a newer vinex. The same version passes (a
# re-run). A deliberate rollback is made by hand, by reverting the tap's
# commit (vinex's CONTRIBUTING.md, Recovery).
not_older() {
    [ -e Formula/vinex.rb ] || return 0
    current=$(sed -n 's/^  version "\([^"]*\)" *$/\1/p' Formula/vinex.rb) ||
        fail "cannot read Formula/vinex.rb"
    valid_version "$current" || fail "cannot read the version of Formula/vinex.rb"
    if older "$1" "$current"; then
        fail "the tap has vinex $current, newer than $1: dispatch the version just released"
    fi
}

# agrees <sha256.sum> <vinex.rb> <version>: vinex.rb is release <version>'s
# formula: each of the four Unix archives has one `url`, in that release,
# and its `sha256` is sha256.sum's; its `version` is <version>. Names each
# fault.
agrees() {
    awk -v version="$3" -v base="https://github.com/$repo/releases/download/v$3/" '
    BEGIN {
        n = split("vinex-aarch64-apple-darwin.tar.gz vinex-x86_64-apple-darwin.tar.gz " \
            "vinex-aarch64-unknown-linux-musl.tar.gz vinex-x86_64-unknown-linux-musl.tar.gz", want, " ")
    }
    # The value of a `key "value"` line.
    function value(s) {
        sub(/^ *[a-z0-9]+ "/, "", s)
        sub(/" *$/, "", s)
        return s
    }
    # sha256.sum: `<64 lowercase hex digits> *<name>` lines.
    FNR == NR {
        digest = substr($0, 1, 64)
        if (length($0) > 66 && substr($0, 65, 1) == " " && substr($0, 66, 1) ~ /[ *]/ &&
            digest !~ /[^0123456789abcdef]/) {
            name = substr($0, 67)
            sums[name] = (name in sums) ? "repeated" : digest
        }
        next
    }
    /^ *url "[^"]*" *$/ {
        url = value($0)
        current = url
        sub(/.*\//, "", current)
        urls[current]++
        if (url != base current) {
            print "update: vinex.rb: url " url " is not in release v" version > "/dev/stderr"
            status = 1
        }
        next
    }
    /^ *version "[^"]*" *$/ {
        versions = versions (versions == "" ? "" : " ") value($0)
        next
    }
    /^ *sha256 "[^"]*" *$/ {
        if (current != "") {
            got[current] = (current in got) ? "repeated" : value($0)
            current = ""
        }
        next
    }
    END {
        for (i = 1; i <= n; i++) {
            name = want[i]
            if (urls[name] != 1 || got[name] == "" || got[name] != sums[name] || sums[name] == "repeated") {
                print "update: vinex.rb: sha256 for " name " is not sha256.sum'"'"'s" > "/dev/stderr"
                status = 1
            }
        }
        if (versions != version) {
            print "update: vinex.rb: version " (versions == "" ? "missing" : versions) ", not " version > "/dev/stderr"
            status = 1
        }
        exit status
    }' "$1" "$2"
}

[ $# -ge 1 ] || usage
command=$1
shift

case "$command" in
fetch)
    [ $# -eq 2 ] && [ -n "$2" ] || usage
    version=$1
    out=$2
    check_version "$version"
    not_older "$version"
    gh release download "v$version" --repo "$repo" --pattern vinex.rb --pattern sha256.sum \
        --dir "$out" || fail "cannot download vinex.rb and sha256.sum of release v$version"
    # gh downloads what matches: a release made before vinex.rb existed
    # gives sha256.sum alone.
    for f in vinex.rb sha256.sum; do
        [ -f "$out/$f" ] || fail "release v$version has no $f"
    done
    for f in vinex.rb sha256.sum; do
        gh attestation verify "$out/$f" --repo "$repo" \
            --signer-workflow "$repo/.github/workflows/release.yml" --source-ref refs/heads/main ||
            fail "the attestation of $f does not verify"
    done
    agrees "$out/sha256.sum" "$out/vinex.rb" "$version" || exit 1
    echo "update: vinex.rb agrees with release v$version's sha256.sum"
    ;;
test)
    [ $# -eq 1 ] && [ -n "$1" ] || usage
    formula=$1
    tap=vinexhq-update/tap
    status=0
    brew tap-new --no-git "$tap" || fail "brew tap-new $tap failed"
    if repository=$(brew --repository "$tap") &&
        cp "$formula" "$repository/Formula/vinex.rb" &&
        brew install --formula "$tap/vinex" &&
        brew test "$tap/vinex" &&
        brew audit --strict --formula "$tap/vinex"; then
        echo "update: $formula installs, passes its test and its audit"
    else
        echo "update: $formula failed (above)" >&2
        status=1
    fi
    brew uninstall --formula "$tap/vinex" || true
    brew untap "$tap" || status=1
    exit "$status"
    ;;
commit)
    [ $# -eq 2 ] && [ -n "$1" ] || usage
    formula=$1
    version=$2
    check_version "$version"
    # Dispatched from another branch, the checkout is that branch: pushing
    # it would put its commits on main with the formula.
    head=$(git rev-parse --verify -q HEAD) &&
        main=$(git rev-parse --verify -q refs/remotes/origin/main) &&
        [ "$head" = "$main" ] ||
        fail "HEAD is not the tap's main: dispatch update.yml from main"
    not_older "$version"
    if ! mkdir -p Formula || ! cp "$formula" Formula/vinex.rb; then
        fail "cannot copy $formula to Formula/vinex.rb"
    fi
    git add Formula/vinex.rb || fail "git add failed"
    # Staged, so a formula the tap doesn't have yet counts as a change.
    if git diff --cached --quiet -- Formula/vinex.rb; then
        echo "update: Formula/vinex.rb is already vinex $version"
        exit 0
    fi
    git -c user.name='github-actions[bot]' \
        -c user.email='41898282+github-actions[bot]@users.noreply.github.com' \
        commit -q -m "vinex $version" || fail "git commit failed"
    git push origin HEAD:main || fail "git push failed"
    echo "update: Formula/vinex.rb is vinex $version"
    ;;
*) usage ;;
esac
