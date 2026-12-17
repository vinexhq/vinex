#!/usr/bin/env node
// The `vinex` command of the npm package @vinexhq/vinex (plans/m5-agents-mcp.md
// §1.5): runs the binary of this platform's package, @vinexhq/vinex-<os>-<cpu>,
// with this process's own stdin, stdout and stderr, and passes its exit code
// through.
// It writes nothing to stdout: stdout is vinex's, and for `vinex mcp` the MCP
// protocol's. scripts/npm-packages.sh replaces the version below.
"use strict";

const { spawnSync } = require("child_process");
const os = require("os");
const path = require("path");

const VERSION = "__VINEX_VERSION__";
const KEYS = ["darwin-arm64", "darwin-x64", "linux-x64", "linux-arm64", "win32-x64", "win32-arm64"];

function fail(message, hint) {
  process.stderr.write(`error[path]: ${message}\n  hint: ${hint}\n`);
  process.exit(2);
}

const key = `${process.platform}-${process.arch}`;
if (!KEYS.includes(key)) {
  fail(
    `vinex has no build for ${key}`,
    "the builds are darwin-arm64, darwin-x64, linux-x64, linux-arm64, win32-x64 and win32-arm64; or build it from source: cargo install vinex",
  );
}

const pkg = `@vinexhq/vinex-${key}`;

// npm installs @vinexhq/vinex even when an optional dependency is missing
// (omitted by configuration, or not yet on a mirror), and npx caches that
// install.
function missing() {
  fail(
    `the package ${pkg}@${VERSION} is missing; vinex needs it to run on this platform`,
    `npm install @vinexhq/vinex@${VERSION} --include=optional; with npx, delete the _npx directory in npm's cache (the directory \`npm config get cache\` prints), then run the npx command again`,
  );
}

let manifest;
let version;
try {
  manifest = require.resolve(`${pkg}/package.json`);
  version = require(manifest).version;
} catch (e) {
  missing();
}
if (version !== VERSION) {
  missing();
}

const binary = path.join(path.dirname(manifest), "bin", process.platform === "win32" ? "vinex.exe" : "vinex");
const result = spawnSync(binary, process.argv.slice(2), { stdio: "inherit", windowsHide: true });
if (result.error) {
  if (result.error.code === "ENOENT") {
    missing();
  }
  fail(`cannot run ${binary}: ${result.error.message}`, `npm install @vinexhq/vinex@${VERSION} --include=optional`);
}
// Signals whose default action in Node ends the process. Not SIGUSR1, which
// opens Node's inspector, nor SIGPIPE, which Node ignores.
const ENDING = ["SIGHUP", "SIGINT", "SIGQUIT", "SIGILL", "SIGTRAP", "SIGABRT", "SIGBUS", "SIGFPE",
  "SIGKILL", "SIGSEGV", "SIGTERM", "SIGALRM", "SIGUSR2", "SIGXCPU", "SIGXFSZ", "SIGVTALRM",
  "SIGPROF", "SIGSYS"];
if (result.signal) {
  const code = 128 + (os.constants.signals[result.signal] || 0);
  if (ENDING.includes(result.signal)) {
    // The child was killed by a signal: so is the launcher, as a shell shows it.
    process.kill(process.pid, result.signal);
    // Should the signal be caught or ignored, the shell's convention.
    setTimeout(() => process.exit(code), 1000);
  } else {
    process.exit(code);
  }
} else {
  process.exit(result.status);
}
