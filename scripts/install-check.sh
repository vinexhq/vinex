#!/bin/sh
# The M4 end-to-end install check (plans/m4-installable-alpha.md §7): installs
# vinex with dist's sh installer from a local server, in scratch homes, and
# checks what it writes and prints. POSIX sh, no bashisms (it must run under
# busybox).
#
#   sh scripts/install-check.sh run     --dir <served-dir> --url <base-url> --target <triple> --version <v>
#                                       [--cases <n>,<n>…] [--shell sh|bash]
#   sh scripts/install-check.sh pending --dir <served-dir> --url <base-url> --target <triple>
#   sh scripts/install-check.sh release --tag <tag> --version <v> [--github-base <url>]
#   sh scripts/install-check.sh unknown-version --tag <tag> [--github-base <url>]
#   sh scripts/install-check.sh --self-test
#
# <served-dir> is the directory served at <base-url>: `vinex-installer.sh` and
# the archives. `run` adds `empty/` and `tampered/` to it while it runs.
# `--cases` runs the listed cases in that order (default: 1 to 9); `--shell`
# is the login shell of case 2 (default: bash). Each case prints `ok <n>` or
# `FAIL <n>: expected … / got …`; the script exits 1 if any case failed.
# `pending` asserts the installer has no download for this platform yet.
# `release` checks a published release (case 26): the README's one-liner for
# <tag>, run in a scratch HOME, installs a vinex that reports <version>.
# `--github-base` replaces https://github.com in the one-liner and is given
# to the installer as VINEX_INSTALLER_GITHUB_BASE_URL (a local test; an
# http:// base is fetched over http). `unknown-version` records what the
# README's pipe form does for a <tag> that doesn't exist (case 28): exit 0
# under sh, 22 under `set -o pipefail` (bash), curl's 404 on stderr, nothing
# installed.
# `--self-test` checks that the script reports both a pending target that
# installs and a target that fails to install.

set -u

usage() {
    echo "usage: sh $0 run --dir <served-dir> --url <base-url> --target <triple> --version <v>" >&2
    echo "                [--cases <n>,<n>...] [--shell sh|bash]" >&2
    echo "       sh $0 pending --dir <served-dir> --url <base-url> --target <triple>" >&2
    echo "       sh $0 release --tag <tag> --version <v> [--github-base <url>]" >&2
    echo "       sh $0 unknown-version --tag <tag> [--github-base <url>]" >&2
    echo "       sh $0 --self-test" >&2
    exit 2
}

failed=0
# This script's absolute path, to run it again from another directory.
# (CDPATH unset: with one exported, `cd` prints the directory it found.)
self="$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd)/$(basename -- "$0")"

ok() {
    echo "ok $1"
}

# fail <case> <expected> <got>
fail() {
    echo "FAIL $1: expected $2 / got $3"
    failed=1
}

scratch=""
# The directories `run` adds to <served-dir>, removed on exit. One variable
# each: a path may hold spaces or glob characters.
made_tampered=""
made_empty=""
# shellcheck disable=SC2329 # called by the EXIT trap
cleanup() {
    if [ -n "$scratch" ]; then rm -rf "$scratch"; fi
    if [ -n "$made_tampered" ]; then rm -rf "$made_tampered"; fi
    if [ -n "$made_empty" ]; then rm -rf "$made_empty"; fi
}
trap cleanup EXIT
trap 'exit 1' HUP INT TERM

# A fresh empty directory under the scratch directory.
fresh() {
    mktemp -d "$scratch/XXXXXX"
}

# install <home> [NAME=value…]: runs the installer in a clean environment
# (only HOME, PATH, SHELL and the given variables; so no GITHUB_PATH, no XDG_*
# and no TERM), from <home>. Sets $code; stdout and stderr go to $out and $err.
install() {
    home=$1
    shift
    (cd "$home" && env -i HOME="$home" PATH="$PATH" SHELL=/bin/bash \
        VINEX_DOWNLOAD_URL="$url" "$@" sh "$dir/vinex-installer.sh") >"$out" 2>"$err"
    code=$?
}

# The files (and symbolic links) under a directory, one relative path per
# line, sorted.
files() {
    (cd "$1" && find . \( -type f -o -type l \) | sed 's|^\./||' | LC_ALL=C sort)
}

# Everything under a directory, directories included.
entries() {
    (cd "$1" && find . -mindepth 1 | sed 's|^\./||' | LC_ALL=C sort)
}

# A list for a message: the lines joined by spaces, or (none).
list() {
    if [ -z "$1" ]; then echo "(none)"; else echo "$1" | tr '\n' ' ' | sed 's/ $//'; fi
}

# has <file> <line>: the file has this exact line.
has() {
    grep -F -x -q -e "$2" "$1"
}

# The installer printed that it didn't check the archive's checksum (it
# checks only with a sha256sum on PATH): a corrupted archive would install.
skipped_checksum() {
    grep -q 'skipping .*checksum verification' "$out" "$err"
}

# The output of a case, indented, for the log.
show() {
    sed "s/^/    $1| /" "$2"
}

case_1() {
    home=$(fresh)
    install "$home"
    installed=$home
    want=".config/fish/conf.d/vinex.env.fish
.config/vinex/env.fish
.config/vinex/env.sh
.config/vinex/vinex-receipt.json
.local/bin/vinex
.profile
.zshrc"
    got=$(files "$home")
    echo "# case 1 (exit $code):"
    show stdout "$out"
    show stderr "$err"
    if [ "$code" -ne 0 ]; then
        fail 1 "exit 0" "exit $code: $(cat "$err")"
    elif skipped_checksum; then
        fail 1 "the archive's checksum checked" "$(grep -h 'skipping' "$out" "$err")"
    elif ! has "$out" "installing to $home/.local/bin"; then
        fail 1 "stdout line 'installing to $home/.local/bin'" "$(cat "$out")"
    elif ! has "$out" "everything's installed!"; then
        fail 1 "stdout line \"everything's installed!\"" "$(cat "$out")"
    elif [ "$got" != "$want" ]; then
        fail 1 "files $(list "$want")" "$(list "$got")"
    else
        ok 1
    fi
}

# After case 1 (or 13): a login shell with no inherited PATH finds vinex
# through the line the installer added to .profile.
case_2() {
    got=$(env -i HOME="$installed" PATH=/usr/bin:/bin "$login_shell" -lc \
        'command -v vinex && vinex --version && vinex eval "1 + 1"' 2>&1)
    status=$?
    want="$installed/.local/bin/vinex
vinex $version
2"
    if [ "$status" -ne 0 ] || [ "$got" != "$want" ]; then
        fail 2 "$(list "$want"), exit 0" "$(list "$got"), exit $status"
    else
        ok 2
    fi
}

# Existing .bashrc and .zshenv, two installs: the PATH line once in each rc
# file, and no .zshrc.
case_3() {
    home=$(fresh)
    : >"$home/.bashrc"
    : >"$home/.zshenv"
    install "$home"
    first=$code
    install "$home"
    # shellcheck disable=SC2016 # the line holds a literal $HOME
    line='. "$HOME/.config/vinex/env.sh"'
    problem=""
    for f in .profile .bashrc .zshenv; do
        n=0
        [ -f "$home/$f" ] && n=$(grep -F -x -c -e "$line" "$home/$f")
        [ "$n" = 1 ] || problem="$problem $f has the line $n times;"
    done
    [ -e "$home/.zshrc" ] && problem="$problem .zshrc exists;"
    if [ "$first" -ne 0 ] || [ "$code" -ne 0 ]; then
        fail 3 "exit 0 twice" "exit $first, then $code: $(cat "$err")"
    elif [ -n "$problem" ]; then
        fail 3 "'$line' once in .profile, .bashrc, .zshenv; no .zshrc" "$problem"
    else
        ok 3
    fi
}

# GitHub Actions: the install directory is appended to GITHUB_PATH.
case_4() {
    home=$(fresh)
    github_path="$(fresh)/github_path"
    : >"$github_path"
    install "$home" GITHUB_PATH="$github_path"
    want="$home/.local/bin"
    got=$(cat "$github_path")
    lines=$(wc -l <"$github_path" | tr -d ' ')
    if [ "$code" -ne 0 ]; then
        fail 4 "exit 0" "exit $code: $(cat "$err")"
    elif [ "$lines" != 1 ] || [ "$got" != "$want" ]; then
        fail 4 "GITHUB_PATH holding the one line $want" "$lines line(s): $(list "$got")"
    else
        ok 4
    fi
}

# No PATH edits: only the binary and the receipt.
case_5() {
    home=$(fresh)
    install "$home" VINEX_NO_MODIFY_PATH=1
    want=".config/vinex/vinex-receipt.json
.local/bin/vinex"
    got=$(files "$home")
    if [ "$code" -ne 0 ]; then
        fail 5 "exit 0" "exit $code: $(cat "$err")"
    elif [ "$got" != "$want" ]; then
        fail 5 "files $(list "$want")" "$(list "$got")"
    else
        ok 5
    fi
}

# An unmanaged install: only the binary, in the given directory; HOME empty.
case_6() {
    home=$(fresh)
    bin_dir=$(fresh)
    install "$home" VINEX_UNMANAGED_INSTALL="$bin_dir"
    got=$(entries "$bin_dir")
    in_home=$(entries "$home")
    if [ "$code" -ne 0 ]; then
        fail 6 "exit 0" "exit $code: $(cat "$err")"
    elif [ "$got" != vinex ]; then
        fail 6 "only vinex in the install directory" "$(list "$got")"
    elif [ -n "$in_home" ]; then
        fail 6 "an empty HOME" "$(list "$in_home")"
    else
        ok 6
    fi
}

# refused <case> <home> <expected stderr line>: the install failed
# with that line on stderr and left HOME empty.
refused() {
    in_home=$(entries "$2")
    if [ "$code" -ne 1 ]; then
        fail "$1" "exit 1" "exit $code: $(cat "$err")"
    elif ! has "$err" "$3"; then
        fail "$1" "stderr line '$3'" "$(cat "$err")"
    elif [ -n "$in_home" ]; then
        fail "$1" "nothing installed" "$(list "$in_home")"
    else
        return 0
    fi
    return 1
}

# The archive altered by one appended byte: the embedded checksum refuses it.
case_7() {
    home=$(fresh)
    install "$home" VINEX_DOWNLOAD_URL="$url/tampered"
    if refused 7 "$home" "ERROR: checksum mismatch"; then
        if ! grep -q 'want: ' "$err" || ! grep -q 'got: ' "$err"; then
            fail 7 "stderr lines 'want:' and 'got:'" "$(cat "$err")"
        else
            ok 7
        fi
    fi
}

# No archive at the download URL.
case_8() {
    home=$(fresh)
    install "$home" VINEX_DOWNLOAD_URL="$url/empty"
    if refused 8 "$home" "failed to download $url/empty/$archive"; then
        ok 8
    fi
}

# An unsupported platform: a `uname` first on PATH reports FreeBSD on the
# target's CPU, in FreeBSD's own words (amd64, arm64).
case_9() {
    home=$(fresh)
    stub=$(fresh)
    real_uname=$(command -v uname)
    cpu=${target%%-*}
    case "$cpu" in
    x86_64) machine=amd64 ;;
    aarch64) machine=arm64 ;;
    *) machine=$cpu ;;
    esac
    cat >"$stub/uname" <<EOF
#!/bin/sh
case "\${1:-}" in
"" | -s) echo FreeBSD ;;
-m) echo $machine ;;
*) exec "$real_uname" "\$@" ;;
esac
EOF
    chmod +x "$stub/uname"
    # A prefix assignment to a function call may outlive it in POSIX sh.
    saved_path=$PATH
    PATH="$stub:$PATH"
    install "$home"
    PATH=$saved_path
    triple="$cpu-unknown-freebsd"
    if refused 9 "$home" "ERROR: there isn't a download for your platform $triple"; then
        ok 9
    fi
}

# A minimal system (Alpine, busybox only): the installer fetched with wget and
# run by sh installs the static musl archive.
case_13() {
    home=$(fresh)
    work=$(fresh)
    # shellcheck disable=SC2016 # $1 is expanded by the inner sh
    (cd "$work" && env -i HOME="$home" PATH="$PATH" SHELL=/bin/sh VINEX_DOWNLOAD_URL="$url" \
        sh -c 'wget -O vinex-installer.sh "$1/vinex-installer.sh" && sh vinex-installer.sh' \
        sh "$url") >"$out" 2>"$err"
    code=$?
    installed=$home
    echo "# case 13 (exit $code):"
    show stdout "$out"
    show stderr "$err"
    line="downloading vinex $version $target-static"
    if [ "$code" -ne 0 ]; then
        fail 13 "exit 0" "exit $code: $(cat "$err")"
    elif skipped_checksum; then
        fail 13 "the archive's checksum checked" "$(grep -h 'skipping' "$out" "$err")"
    elif ! has "$err" "$line"; then
        fail 13 "stderr line '$line'" "$(cat "$err")"
    elif [ ! -x "$home/.local/bin/vinex" ]; then
        fail 13 "$home/.local/bin/vinex" "$(list "$(files "$home")")"
    else
        ok 13
    fi
}

# After case 1 (or 13), on Linux: the installed binary is static.
case_14() {
    got=$(file "$installed/.local/bin/vinex" 2>&1)
    case "$got" in
    *"statically linked"* | *"static-pie linked"*) ok 14 ;;
    *) fail 14 "'statically linked' or 'static-pie linked'" "$got" ;;
    esac
}

# The README's curl command for $tag's installer, without its output part.
# With a local --github-base, the same command against that host.
fetch() {
    proto="'=https'"
    case "$github_base" in http://*) proto="'=http'" ;; esac
    echo "curl --proto $proto --tlsv1.2 -LsSf $github_base/vinexhq/vinex/releases/download/$tag/vinex-installer.sh"
}

# The README's install command: download the installer, then run it.
one_liner() {
    echo "$(fetch) -o vinex-installer.sh && sh vinex-installer.sh"
}

# released <home> <shell> <command>: runs <command> with `<shell> -c` in a
# clean environment (HOME, PATH, SHELL, and VINEX_INSTALLER_GITHUB_BASE_URL
# with a --github-base), from a fresh directory. Sets $code; output to $out,
# $err.
released() {
    work=$(fresh)
    (cd "$work" && env -i HOME="$1" PATH="$PATH" SHELL=/bin/bash \
        ${base_given:+"VINEX_INSTALLER_GITHUB_BASE_URL=$github_base"} "$2" -c "$3") >"$out" 2>"$err"
    code=$?
}

# Case 26: the one-liner installs, and the installed vinex reports the
# release's version and evaluates.
case_26() {
    home=$(fresh)
    command=$(one_liner)
    released "$home" sh "$command"
    echo "# case 26 (exit $code): $command"
    show stdout "$out"
    show stderr "$err"
    bin="$home/.local/bin/vinex"
    if [ "$code" -ne 0 ]; then
        fail 26 "exit 0" "exit $code: $(cat "$err")"
    elif [ ! -x "$bin" ]; then
        fail 26 "$bin" "$(list "$(files "$home")")"
    else
        got=$("$bin" --version 2>&1 && "$bin" eval "1 + 1" 2>&1)
        status=$?
        want="vinex $version
2"
        if [ "$status" -ne 0 ] || [ "$got" != "$want" ]; then
            fail 26 "$(list "$want"), exit 0" "$(list "$got"), exit $status"
        else
            ok 26
        fi
    fi
}

# Case 28: the pipe form for a tag that doesn't exist. Under sh, curl fails
# and sh runs an empty script: exit 0. Under `set -o pipefail`, curl's 22.
case_28() {
    command="$(fetch) | sh"
    problem=""
    for form in sh pipefail; do
        home=$(fresh)
        if [ "$form" = sh ]; then
            released "$home" sh "$command"
            want=0
        else
            released "$home" bash "set -o pipefail; $command"
            want=22
        fi
        echo "# case 28, $form (exit $code): $command"
        show stdout "$out"
        show stderr "$err"
        in_home=$(entries "$home")
        [ "$code" -eq "$want" ] || problem="$problem $form: exit $code, not $want;"
        grep -F -q 'curl: (22) The requested URL returned error: 404' "$err" ||
            problem="$problem $form: no curl 404 on stderr;"
        [ -z "$in_home" ] || problem="$problem $form: installed $(list "$in_home");"
    done
    if [ -n "$problem" ]; then
        fail 28 "exit 0 (sh) and 22 (pipefail), curl's 404, nothing installed" "$problem"
    else
        ok 28
    fi
}

# Creates <served-dir>/<name>, removed on exit.
served() {
    mkdir "$dir/$1" || {
        echo "cannot create $dir/$1 (left by an earlier run?)" >&2
        exit 2
    }
    case "$1" in
    tampered) made_tampered="$dir/$1" ;;
    empty) made_empty="$dir/$1" ;;
    esac
}

run() {
    out="$scratch/stdout"
    err="$scratch/stderr"
    archive="vinex-$target.tar.gz"
    [ -f "$dir/$archive" ] || {
        echo "no $archive in $dir" >&2
        exit 2
    }
    served tampered
    cp "$dir/$archive" "$dir/tampered/$archive"
    printf x >>"$dir/tampered/$archive"
    served empty
    for n in $(echo "$cases" | tr ',' ' '); do
        case "$n" in
        1) case_1 ;;
        2) case_2 ;;
        3) case_3 ;;
        4) case_4 ;;
        5) case_5 ;;
        6) case_6 ;;
        7) case_7 ;;
        8) case_8 ;;
        9) case_9 ;;
        13) case_13 ;;
        14) case_14 ;;
        esac
    done
}

# A target that has no download yet: the installer must refuse this platform
# and leave HOME empty.
pending() {
    out="$scratch/stdout"
    err="$scratch/stderr"
    home=$(fresh)
    install "$home"
    echo "# pending $target (exit $code):"
    show stdout "$out"
    show stderr "$err"
    if [ "$code" -eq 0 ]; then
        echo "FAIL pending $target: installed"
        failed=1
    elif ! grep -q "there isn't a download for your platform" "$err"; then
        fail "pending $target" "\"there isn't a download for your platform\"" "exit $code: $(cat "$err")"
    elif in_home=$(entries "$home") && [ -n "$in_home" ]; then
        fail "pending $target" "nothing installed" "$(list "$in_home")"
    else
        ok "pending $target"
    fi
}

# check_self <name> <want-exit> <want-line> <mode> <served-dir> <target>: runs
# this script on a stub installer and expects that exit status and output line.
check_self() {
    name=$1
    want_exit=$2
    want_line=$3
    shift 3
    sh "$self" "$1" --dir "$2" --url http://127.0.0.1:9 --target "$3" --version 0.0.0 \
        >"$out" 2>&1
    got_exit=$?
    if [ "$got_exit" -ne "$want_exit" ] || ! has "$out" "$want_line"; then
        fail "self-test $name" "exit $want_exit and the line '$want_line'" \
            "exit $got_exit: $(cat "$out")"
    else
        ok "self-test $name"
    fi
}

# Case 25: the script reports a pending target that installs, and a target
# that fails to install; and passes a pending target that is refused.
self_test() {
    out="$scratch/output"
    t=x86_64-unknown-linux-musl
    installs=$(fresh)
    cat >"$installs/vinex-installer.sh" <<'EOF'
mkdir -p "$HOME/.local/bin" && : >"$HOME/.local/bin/vinex" && echo "everything's installed!"
EOF
    broken=$(fresh)
    cat >"$broken/vinex-installer.sh" <<'EOF'
echo "ERROR: something went wrong" >&2
exit 1
EOF
    : >"$broken/vinex-$t.tar.gz"
    refuses=$(fresh)
    cat >"$refuses/vinex-installer.sh" <<'EOF'
echo "ERROR: there isn't a download for your platform x86_64-unknown-linux-musl" >&2
exit 1
EOF
    check_self "pending that installs" 1 "FAIL pending $t: installed" pending "$installs" "$t"
    check_self "run that fails" 1 "FAIL 1: expected exit 0 / got exit 1: ERROR: something went wrong" \
        run "$broken" "$t"
    check_self "pending that is refused" 0 "ok pending $t" pending "$refuses" "$t"
    # A case list that names no case, or an unknown one, is a usage error:
    # a run that checked nothing must not pass.
    for list in "," 10; do
        sh "$self" run --dir "$broken" --url http://127.0.0.1:9 --target "$t" \
            --version 0.0.0 --cases "$list" >"$out" 2>&1
        got_exit=$?
        if [ "$got_exit" -ne 2 ] || ! grep -q '^usage:' "$out"; then
            fail "self-test --cases $list" "exit 2 and the usage" "exit $got_exit: $(cat "$out")"
        else
            ok "self-test --cases $list"
        fi
    done
    writes=$(fresh)
    cat >"$writes/vinex-installer.sh" <<'EOF'
mkdir -p "$HOME/.config/vinex" && : >"$HOME/.config/vinex/env.sh"
echo "ERROR: there isn't a download for your platform x86_64-unknown-linux-musl" >&2
exit 1
EOF
    check_self "pending that writes to HOME" 1 \
        "FAIL pending $t: expected nothing installed / got .config .config/vinex .config/vinex/env.sh" \
        pending "$writes" "$t"

    # A served directory whose path has a space, run from a directory holding
    # `dir/tampered`: only <dir>/empty and <dir>/tampered are removed.
    parent=$(fresh)
    spaced="$parent/my dir"
    mkdir -p "$spaced" "$parent/my" "$parent/cwd/dir/tampered"
    cp "$broken/vinex-installer.sh" "$broken/vinex-$t.tar.gz" "$spaced/"
    : >"$parent/my/precious"
    : >"$parent/cwd/dir/tampered/precious"
    (cd "$parent/cwd" && sh "$self" run --dir "$spaced" --url http://127.0.0.1:9 \
        --target "$t" --version 0.0.0) >"$out" 2>&1
    inner=$?
    problem=""
    # The run reached the installer, so it had made both directories.
    want_line="FAIL 1: expected exit 0 / got exit 1: ERROR: something went wrong"
    if [ "$inner" -ne 1 ] || ! has "$out" "$want_line"; then
        problem=" the run (exit $inner) didn't print '$want_line': $(cat "$out");"
    fi
    for f in "$parent/my/precious" "$parent/cwd/dir/tampered/precious"; do
        [ -e "$f" ] || problem="$problem $f deleted;"
    done
    for d in "$spaced/empty" "$spaced/tampered"; do
        [ -e "$d" ] && problem="$problem $d left behind;"
    done
    if [ -n "$problem" ]; then
        fail "self-test cleanup" "the run to reach the installer, then only <dir>/empty and <dir>/tampered removed" "$problem"
    else
        ok "self-test cleanup"
    fi
}

mode=${1:-}
[ $# -gt 0 ] && shift
dir=""
url=""
target=""
version=""
# The HOME of the last install that case 2 and case 14 check.
installed=""
cases=1,2,3,4,5,6,7,8,9
login_shell=bash
tag=""
github_base=https://github.com
base_given=""
case "$mode" in
release | unknown-version)
    while [ $# -gt 0 ]; do
        [ $# -ge 2 ] || usage
        case "$1" in
        --tag) tag=$2 ;;
        --version) version=$2 ;;
        --github-base)
            github_base=$2
            base_given=1
            ;;
        *) usage ;;
        esac
        shift 2
    done
    [ "$mode" = unknown-version ] || [ -n "$version" ] || usage
    [ -n "$tag" ] && [ -n "$github_base" ] || usage
    scratch=$(mktemp -d) || exit 2
    out="$scratch/stdout"
    err="$scratch/stderr"
    if [ "$mode" = release ]; then case_26; else case_28; fi
    ;;
run | pending)
    while [ $# -gt 0 ]; do
        [ $# -ge 2 ] || usage
        case "$1" in
        --dir) dir=$2 ;;
        --url) url=$2 ;;
        --target) target=$2 ;;
        --version) version=$2 ;;
        --cases) cases=$2 ;;
        --shell)
            case "$2" in
            sh | bash) login_shell=$2 ;;
            *) usage ;;
            esac
            ;;
        *) usage ;;
        esac
        shift 2
    done
    [ -n "$dir" ] && [ -n "$url" ] && [ -n "$target" ] || usage
    [ "$mode" = pending ] || [ -n "$version" ] || usage
    case "$cases" in
    "" | *[!0-9,]*) usage ;;
    esac
    count=0
    for n in $(echo "$cases" | tr ',' ' '); do
        case "$n" in
        [1-9] | 13 | 14) count=$((count + 1)) ;;
        *) usage ;;
        esac
    done
    [ "$count" -gt 0 ] || usage
    [ -f "$dir/vinex-installer.sh" ] || {
        echo "no vinex-installer.sh in $dir" >&2
        exit 2
    }
    scratch=$(mktemp -d) || exit 2
    if [ "$mode" = run ]; then run; else pending; fi
    ;;
--self-test)
    [ $# -eq 0 ] || usage
    scratch=$(mktemp -d) || exit 2
    self_test
    ;;
*) usage ;;
esac

exit "$failed"
