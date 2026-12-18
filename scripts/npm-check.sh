#!/bin/sh
# Checks vinex's npm packages as a user gets them (plans/m5-agents-mcp.md
# §1.5): published to a local Verdaccio, then run through npx, installed
# globally, and installed without the optional platform package.
#
#   sh scripts/npm-check.sh <step> <version> <dir>
#
# <dir> holds the seven tarballs (npm-vinex.tgz, npm-vinex-<key>.tgz). The
# steps share scratch state under $RUNNER_TEMP (or $TMPDIR, or /tmp); each
# uses its own fresh npm cache and a scratch user config, never ~/.npmrc.
#
#   start           installs the pinned Verdaccio (packaging/verdaccio, npm ci
#                   --ignore-scripts), starts it on 127.0.0.1:4873, creates its
#                   one user, and publishes the seven with npm-publish.sh
#   version         npx -y @vinexhq/vinex@<version> --version prints `vinex <version>`
#   eval            npx -y @vinexhq/vinex@<version> eval "1 + 1" prints exactly `2`
#   smoke           mcp-smoke.py passes through npx -y @vinexhq/vinex@<version> mcp
#   install-global  npm install -g --prefix <scratch>; its vinex --version
#   omit-optional   npm install --omit=optional, then npx vinex --version:
#                   exit 2 and exactly the launcher's two lines on stderr
#   npx-recovery    the launcher's hint, followed as written, on npm 10, 11
#                   (the runner's) and 12: npx caches an install without the
#                   platform package; deleting the _npx directory in the
#                   directory `npm config get cache` prints makes npx work
#   stop            stops Verdaccio and deletes its scratch state; exits 0
#
# Exits 1 when a check fails (a missing tool fails, never skips), 2 on a
# usage error. Needs node, npm, npx, curl and python3 (or python).

set -u
# No globbing: file names are data.
set -f

usage() {
    echo "usage: sh $0 start|version|eval|smoke|install-global|omit-optional|npx-recovery|stop <version> <dir>" >&2
    exit 2
}

fail() {
    echo "npm-check: $*" >&2
    exit 1
}

[ $# -eq 3 ] || usage
step=$1
version=$2
dir=$3
case "$step" in
start | version | eval | smoke | install-global | omit-optional | npx-recovery | stop) ;;
*) usage ;;
esac
case "$version" in
"" | *[!0-9A-Za-z.+-]*) usage ;;
esac

here=$(cd "$(dirname "$0")" && pwd) || exit 1
root=$(dirname "$here")
state="${RUNNER_TEMP:-${TMPDIR:-/tmp}}/vinex-npm-check"
registry=http://127.0.0.1:4873/

python=python3
if ! python3 -I -c 'import sys; sys.exit(sys.version_info < (3, 8))' >/dev/null 2>&1; then
    python=python
fi

windows=""
case "$(uname -s)" in
MINGW* | MSYS* | CYGWIN*) windows=1 ;;
esac

# Stops <pid> and its descendants (a `node` shim, as Volta's, runs the real
# node as its child), the descendants first.
stop_tree() {
    if command -v pgrep >/dev/null 2>&1; then
        for child in $(pgrep -P "$1"); do
            stop_tree "$child"
        done
    fi
    kill "$1" 2>/dev/null
}

if [ "$step" = stop ]; then
    if [ -f "$state/verdaccio.pid" ]; then
        pid=$(cat "$state/verdaccio.pid")
        if [ -n "$windows" ]; then
            winpid=$(cat "/proc/$pid/winpid" 2>/dev/null) && taskkill //F //T //PID "$winpid" >/dev/null 2>&1
        fi
        stop_tree "$pid"
        tries=0
        while curl -fsS -o /dev/null "${registry}-/ping" 2>/dev/null && [ "$tries" -lt 10 ]; do
            tries=$((tries + 1))
            sleep 1
        done
        if curl -fsS -o /dev/null "${registry}-/ping" 2>/dev/null; then
            echo "npm-check: Verdaccio (pid $pid) still answers on $registry" >&2
        else
            echo "stopped Verdaccio (pid $pid)"
        fi
    fi
    rm -rf "$state"
    exit 0
fi

for tool in node npm npx curl; do
    command -v "$tool" >/dev/null 2>&1 || fail "$tool is not on PATH"
done

# npm with the scratch configuration and a fresh cache for this step.
mkdir -p "$state" || exit 1
rm -rf "$state/cache-$step" "$state/work-$step"
mkdir -p "$state/cache-$step" "$state/work-$step" || exit 1
NPM_CONFIG_USERCONFIG="$state/npmrc"
npm_config_cache="$state/cache-$step"
npm_config_registry=$registry
npm_config_update_notifier=false
npm_config_fund=false
npm_config_audit=false
export NPM_CONFIG_USERCONFIG npm_config_cache npm_config_registry \
    npm_config_update_notifier npm_config_fund npm_config_audit
work="$state/work-$step"

# The output of a command run in <work>: stdout in $work/out, stderr in
# $work/err, the exit code in $code. Both are shown in the log.
run() {
    code=0
    (cd "$work" && "$@") >"$work/out" 2>"$work/err" || code=$?
    echo "\$ $* (exit $code)"
    echo "--- stdout"
    cat "$work/out"
    echo "--- stderr"
    cat "$work/err"
    echo "---"
}

# <file> holds exactly <text> (printf format, so `\n` is a newline).
exactly() {
    # shellcheck disable=SC2059 # the format is the expected text
    printf "$2" >"$work/want"
    cmp -s "$1" "$work/want"
}

case "$step" in
start)
    [ -f "$dir/npm-vinex.tgz" ] || fail "no npm-vinex.tgz in $dir"
    case "$version" in
    *-alpha.*) tag=alpha ;;
    *-rc.*) tag=next ;;
    *-*) fail "no dist-tag for the version $version" ;;
    *) tag=latest ;;
    esac
    mkdir -p "$state/verdaccio" || exit 1
    cp "$root/packaging/verdaccio/package.json" "$root/packaging/verdaccio/package-lock.json" \
        "$root/packaging/verdaccio/config.yaml" "$state/verdaccio/" || exit 1
    # The pinned Verdaccio comes from npmjs, the one step that does.
    (cd "$state/verdaccio" && npm ci --ignore-scripts --registry https://registry.npmjs.org/) ||
        fail "npm ci of the pinned Verdaccio failed"
    : >"$state/npmrc"
    # In this shell, not a subshell: $! is node's pid.
    nohup node "$state/verdaccio/node_modules/verdaccio/bin/verdaccio" \
        --config "$state/verdaccio/config.yaml" </dev/null >"$state/verdaccio.log" 2>&1 &
    echo $! >"$state/verdaccio.pid"
    tries=0
    until curl -fsS -o /dev/null "${registry}-/ping" 2>/dev/null; do
        tries=$((tries + 1))
        if [ "$tries" -ge 30 ]; then
            cat "$state/verdaccio.log" >&2
            fail "Verdaccio is not answering on $registry after 30 s"
        fi
        sleep 1
    done
    echo "Verdaccio is up on $registry (pid $(cat "$state/verdaccio.pid"))"
    # Its one user, created through the registry's API as npm adduser does;
    # the token goes into the scratch user config only.
    password=$("$python" -I -c 'import secrets; print(secrets.token_hex(16))') || exit 1
    curl -fsS -X PUT -H 'Content-Type: application/json' \
        --data "{\"name\":\"ci\",\"password\":\"$password\"}" \
        "${registry}-/user/org.couchdb.user:ci" >"$state/user.json" ||
        fail "cannot create the registry's user"
    token=$("$python" -I -c 'import json, sys; print(json.load(open(sys.argv[1]))["token"])' "$state/user.json") ||
        fail "no token in the registry's answer: $(cat "$state/user.json")"
    rm -f "$state/user.json"
    printf 'registry=%s\n//127.0.0.1:4873/:_authToken=%s\n' "$registry" "$token" >"$state/npmrc"
    NPM_PUBLISH_INTERVAL_S=1 sh "$here/npm-publish.sh" "$dir" "$version" "$tag" >"$work/out" ||
        { cat "$work/out"; fail "npm-publish.sh failed"; }
    cat "$work/out"
    [ "$(grep -c '^published ' "$work/out")" -eq 7 ] || fail "not all seven packages were published"
    ;;
version)
    run npx -y "@vinexhq/vinex@$version" --version
    { [ "$code" -eq 0 ] && exactly "$work/out" "vinex $version\n"; } ||
        fail "npx @vinexhq/vinex@$version --version: expected exactly \"vinex $version\", exit 0"
    ;;
eval)
    run npx -y "@vinexhq/vinex@$version" eval "1 + 1"
    { [ "$code" -eq 0 ] && exactly "$work/out" '2\n' && [ ! -s "$work/err" ]; } ||
        fail "npx @vinexhq/vinex@$version eval \"1 + 1\": expected exactly \"2\", an empty stderr, exit 0"
    ;;
smoke)
    mkdir -p "$work/root" || exit 1
    run "$python" -I "$here/mcp-smoke.py" npx -y "@vinexhq/vinex@$version" mcp --root "$work/root"
    { [ "$code" -eq 0 ] && grep -q '^mcp-smoke: ok' "$work/out"; } || fail "the MCP smoke check failed"
    ;;
install-global)
    run npm install -g --prefix "$work/global" --ignore-scripts "@vinexhq/vinex@$version"
    [ "$code" -eq 0 ] || fail "npm install -g @vinexhq/vinex@$version failed"
    if [ -n "$windows" ]; then bin="$work/global/vinex.cmd"; else bin="$work/global/bin/vinex"; fi
    run "$bin" --version
    { [ "$code" -eq 0 ] && exactly "$work/out" "vinex $version\n"; } ||
        fail "the installed vinex --version: expected exactly \"vinex $version\", exit 0"
    ;;
omit-optional)
    echo '{"private": true}' >"$work/package.json"
    run npm install --omit=optional --ignore-scripts "@vinexhq/vinex@$version"
    [ "$code" -eq 0 ] || fail "npm install --omit=optional @vinexhq/vinex@$version failed"
    key=$(node -p 'process.platform + "-" + process.arch') || exit 1
    run npx vinex --version
    # shellcheck disable=SC2016 # the backticks are the hint's own
    printf 'error[path]: the package @vinexhq/vinex-%s@%s is missing; vinex needs it to run on this platform\n  hint: npm install @vinexhq/vinex@%s --include=optional; with npx, delete the _npx directory in npm'\''s cache (the directory `npm config get cache` prints), then run the npx command again\n' \
        "$key" "$version" "$version" >"$work/want-err"
    { [ "$code" -eq 2 ] && [ ! -s "$work/out" ] && cmp -s "$work/err" "$work/want-err"; } ||
        fail "npx vinex --version without @vinexhq/vinex-$key: expected exit 2, an empty stdout and exactly the launcher's two lines on stderr"
    ;;
npx-recovery)
    # The npm versions besides the runner's, exact (npm bundles its own
    # dependencies), from npmjs.
    for npm_version in "" 10.9.11 12.2.3; do
        if [ -z "$npm_version" ]; then
            npm_bin=$(dirname "$(command -v npm)")
        else
            prefix="$work/npm-$npm_version"
            run npm install -g --prefix "$prefix" --ignore-scripts --registry https://registry.npmjs.org/ "npm@$npm_version"
            [ "$code" -eq 0 ] || fail "cannot install npm $npm_version"
            if [ -n "$windows" ]; then npm_bin=$prefix; else npm_bin=$prefix/bin; fi
        fi
        npm_config_cache="$work/cache-${npm_version:-runner}"
        rm -rf "$npm_config_cache"
        mkdir -p "$npm_config_cache" || exit 1
        run "$npm_bin/npm" --version
        echo "npm $(cat "$work/out")"
        # A broken install in npx's cache: optional dependencies omitted.
        npm_config_omit=optional
        export npm_config_omit
        run "$npm_bin/npx" -y "@vinexhq/vinex@$version" --version
        unset npm_config_omit
        { [ "$code" -eq 2 ] && grep -q 'is missing' "$work/err"; } ||
            fail "npx with omit=optional: expected the launcher's missing-package error"
        # npx keeps it: the case the hint is for.
        run "$npm_bin/npx" -y "@vinexhq/vinex@$version" --version
        { [ "$code" -eq 2 ] && grep -q 'is missing' "$work/err"; } ||
            fail "npx again: expected the cached broken install to fail as before"
        # The hint, as written.
        run "$npm_bin/npm" config get cache
        cache=$(tr -d '\r\n' <"$work/out")
        if command -v cygpath >/dev/null 2>&1; then cache=$(cygpath -u "$cache"); fi
        [ -d "$cache/_npx" ] || fail "no _npx directory in $cache, the directory npm config get cache prints"
        rm -rf "$cache/_npx"
        run "$npm_bin/npx" -y "@vinexhq/vinex@$version" --version
        { [ "$code" -eq 0 ] && exactly "$work/out" "vinex $version\n"; } ||
            fail "npx after deleting $cache/_npx: expected exactly \"vinex $version\", exit 0"
    done
    ;;
esac
echo "npm-check $step: ok"
