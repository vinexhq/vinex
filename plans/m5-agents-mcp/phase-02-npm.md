# Phase 2: npm — seven packages, a launcher, a publish order that can't break installs

## Context

Milestone M5, "Agents (MCP)" (roadmap `plans/roadmap-0.1.md`), gives agents vinex as
six MCP tools behind `vinex mcp --root <dir>`, installable where agent users already are:
`npx -y vinex@<version> mcp --root …` and `brew install vinexhq/tap/vinex`. The
signed-off design is `plans/m5-agents-mcp.md` (signed off 2026-12-12, draft 3, every
recommendation taken). This file holds everything phase 2 needs; you don't need the
design or the other phase files.

**What phase 1 delivered (you build on it):** `vinex mcp --root <dir>` serves MCP over
stdio (one JSON message per line), answers `initialize` (revisions `2025-11-25` and
`2025-06-18`), `tools/list` (it lists `vinex_eval`) and `tools/call` of `vinex_eval`,
and exits 0 when stdin closes after answering the calls it received. The crate version
is still **`0.1.0-alpha.1`** (phase 5 bumps it to `0.1.0-alpha.2`).

**What phase 2 delivers:** vinex on npm's shape, tested end to end against a local
registry, never the real one:

- seven packages: `vinex` (a small Node launcher) and `@vinexhq/vinex-<os>-<cpu>` for
  the six targets, each holding that target's binary from the release archive, byte for
  byte; no install script;
- `scripts/npm-packages.sh` builds them, `scripts/npm-publish.sh` publishes them in an
  order that can never leave `vinex` pointing at missing packages;
- the seven tarballs become **release assets**, attested with the other files;
- a CI job `npm-check` (×6 runners) installs them from a local Verdaccio and runs five
  checks, `scripts/mcp-smoke.py` among them;
- two jobs that prepare the **first real npm publish** (alpha.1, by the human at H2):
  `npm-pack-alpha1` builds alpha.1's tarballs once from its published, attested
  archives, and `npm-check-alpha1` checks those very files;
- the branch goes to GitHub as a **draft pull request**.

**Depends on:** phase 1 (done, reviewed). **Base:** the tip of `feat/mcp-server` after
phase 1. **Human gate after this phase:** H2 (below). Phase 3 does not wait for it.

## Rules

- `CLAUDE.md` and `.claude/rules/` apply. Strict TDD, one test at a time, for the Rust
  tests in `tests/scripts.rs` and for each script case: each is seen failing before it
  passes.
- **Every commit is signed off:** `git commit -s`. Message `<type>(<scope>):
  <description>`, the configured identity (Vinicius Dacal), the body ending with
  `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>` (the sign-off goes after it).
  Never bare `git stash`.
- **Gate before every commit** that touches anything outside `plans/`, `reviews/`,
  `.claude/` and `CLAUDE.md`. Save it as a script outside the repository and see it exit
  non-zero once with a step made to fail before relying on it:

  ```bash
  #!/usr/bin/env bash
  set -euo pipefail
  log=/private/tmp/m5-gate.log
  cargo nextest run >"$log" 2>&1 \
    && cargo clippy --all-targets -- -D warnings >>"$log" 2>&1 \
    && cargo fmt --all -- --check >>"$log" 2>&1 \
    && cargo run -q -- calc --check SPEC.md >>"$log" 2>&1 \
    && cargo clippy --all-targets --target x86_64-pc-windows-msvc -- -D warnings >>"$log" 2>&1
  ```

  Commit with `<gate> && git commit -s …`. Before review, check every commit of the phase
  with `git rebase --exec '<gate>' <phase base>`.
- **Tests never touch the developer's machine.** No test runs the real `npm`, `npx` or
  `gh`: they run stubs written into a scratch directory, first on `PATH`, with a scratch
  `HOME`. Scripts are POSIX `sh` (as `scripts/*.sh` are), run as CI runs them.
- **Never publish anything real, never log in to npm, never touch `~/.npmrc`.** Local
  runs of the workflow steps use a Verdaccio on 127.0.0.1 with a scratch npm config and
  cache; stop it and delete its storage afterwards. Such a local run is bounded (it is
  what CI runs, on one host) and never runs alongside a build.
- Workflow files can't be tested locally. Each push is followed by reading the run
  (`gh run view <id> --log-failed`), and the result goes in the Handover.
- **Agents never** dispatch a workflow, approve an environment, push a tag, publish to
  any registry, create accounts or tokens, or configure trusted publishing.
- No new crate dependency. Node, npm and Verdaccio are CI tools, pinned.
- Actions are pinned by full commit SHA with the tag in a comment, as in
  `.github/workflows/release.yml` (`actions/checkout@3d3c42e5… # v7.0.1`). For
  `actions/setup-node`, look the SHA up (`gh api repos/actions/setup-node/git/ref/tags/<tag>`)
  and record it in the Handover.
- List user-visible deviations from this plan at the end of the phase.

## Reference material (inline)

### Why this layout (the design's POC, against Verdaccio 7.2.0 with the real alpha.1 archives)

- npm **silently installs `vinex` when its optional dependencies are missing**; the
  launcher then fails at run time. Worse, **npx caches that broken install**, which keeps
  failing even after the platform packages appear. So `vinex` is never published before
  all six platform packages are verified fetchable.
- A version that doesn't exist at all fails cleanly (`ETARGET … No matching version`,
  exit 1, nothing on stdout).
- Through npx: stdout of `eval "1 + 1"` is exactly `2\n`, stderr empty, cold; npm's
  notices never touched stdout; stdin and exit codes pass through; the binary keeps mode
  755. Cold 0.96 s, warm 305 ms (npm's resolution, not the launcher).
- No install script, so `--ignore-scripts` changes nothing. A postinstall-download
  variant leaves no binary under `--ignore-scripts` and fetches from GitHub at install
  time (corporate mirrors don't proxy that): rejected.
- npm refuses a prerelease without a dist-tag: "You must specify a tag using --tag when
  publishing a prerelease version". Republishing a version: `E409 … already present`.
- `npm pack` gave the same integrity as the registry's copy of that same tarball
  (`sha512-1Zpy…ilmBg==` for `linux-x64`). **Two packs on different machines were never
  compared**: so alpha.1's tarballs are built once and their files carried to the
  publish, never rebuilt (below).
- Killing `npx` leaves `vinex` running until its stdin closes; the server's end-of-input
  rule (phase 1) handles it.

### The seven packages

Targets, archives and npm keys:

| Rust target | Release archive | npm package | `os` | `cpu` | Binary in the package |
|---|---|---|---|---|---|
| `aarch64-apple-darwin` | `vinex-aarch64-apple-darwin.tar.gz` | `@vinexhq/vinex-darwin-arm64` | `darwin` | `arm64` | `bin/vinex` |
| `x86_64-apple-darwin` | `vinex-x86_64-apple-darwin.tar.gz` | `@vinexhq/vinex-darwin-x64` | `darwin` | `x64` | `bin/vinex` |
| `x86_64-unknown-linux-musl` | `vinex-x86_64-unknown-linux-musl.tar.gz` | `@vinexhq/vinex-linux-x64` | `linux` | `x64` | `bin/vinex` |
| `aarch64-unknown-linux-musl` | `vinex-aarch64-unknown-linux-musl.tar.gz` | `@vinexhq/vinex-linux-arm64` | `linux` | `arm64` | `bin/vinex` |
| `x86_64-pc-windows-msvc` | `vinex-x86_64-pc-windows-msvc.zip` | `@vinexhq/vinex-win32-x64` | `win32` | `x64` | `bin/vinex.exe` |
| `aarch64-pc-windows-msvc` | `vinex-aarch64-pc-windows-msvc.zip` | `@vinexhq/vinex-win32-arm64` | `win32` | `arm64` | `bin/vinex.exe` |

A `.tar.gz` holds its files in `vinex-<target>/`, a `.zip` at its root; each holds
`CHANGELOG.md`, `LICENSE-APACHE`, `LICENSE-MIT`, `README.md`, `THIRD-PARTY-NOTICES.txt`
and `vinex` (`vinex.exe`). The Linux binaries are static musl builds and run on glibc and
musl hosts, so no `libc` field.

**`vinex`'s `package.json`** (`<v>` is the version, the same in all seven):

```json
{
  "name": "vinex",
  "version": "<v>",
  "description": "Plain-text, reactive calculations with exact arithmetic, units and currencies; a CLI and MCP server for agents",
  "license": "MIT OR Apache-2.0",
  "homepage": "https://github.com/vinexhq/vinex",
  "repository": {"type": "git", "url": "git+https://github.com/vinexhq/vinex.git"},
  "bin": {"vinex": "bin/vinex.js"},
  "engines": {"node": ">=18"},
  "optionalDependencies": {
    "@vinexhq/vinex-darwin-arm64": "<v>",
    "@vinexhq/vinex-darwin-x64": "<v>",
    "@vinexhq/vinex-linux-x64": "<v>",
    "@vinexhq/vinex-linux-arm64": "<v>",
    "@vinexhq/vinex-win32-x64": "<v>",
    "@vinexhq/vinex-win32-arm64": "<v>"
  },
  "files": ["bin/vinex.js", "LICENSE-MIT", "LICENSE-APACHE", "README.md"]
}
```

The `optionalDependencies` versions are **exact** (no `^`, no `~`). No `scripts` field.

**A platform package's `package.json`** (`linux-x64` shown):

```json
{
  "name": "@vinexhq/vinex-linux-x64",
  "version": "<v>",
  "description": "The vinex binary for Linux x64; installed by the vinex package",
  "license": "MIT OR Apache-2.0",
  "homepage": "https://github.com/vinexhq/vinex",
  "repository": {"type": "git", "url": "git+https://github.com/vinexhq/vinex.git"},
  "os": ["linux"],
  "cpu": ["x64"],
  "preferUnplugged": true,
  "files": ["bin/vinex", "LICENSE-MIT", "LICENSE-APACHE", "THIRD-PARTY-NOTICES.txt", "README.md"]
}
```

No `bin` field (only `vinex` installs a command); `bin/vinex` has mode 755
(`bin/vinex.exe` on Windows packages); the binary and the three licence/notice files are
the archive's, byte for byte; `README.md` is two lines: `# @vinexhq/vinex-<key>` and
`The vinex binary for <OS> <cpu>. Install \`vinex\` instead: https://github.com/vinexhq/vinex`.

**Why `repository` matters:** npm's provenance check (trusted publishing, from alpha.2)
compares `repository.url` with the publishing repository and refuses a publish without it
(`E422 … "repository.url" is ""`). Missing, it would first fail at the release gate,
after GitHub and crates.io already have the version.

### The launcher, `packaging/npm/vinex.js` → `bin/vinex.js`

Starts with `#!/usr/bin/env node`; CommonJS; no dependencies. It:

1. maps `process.platform` + `-` + `process.arch` to a key (`darwin-arm64`, `darwin-x64`,
   `linux-x64`, `linux-arm64`, `win32-x64`, `win32-arm64`);
2. finds the platform package with `require.resolve("@vinexhq/vinex-<key>/package.json")`
   and reads its `version`; the binary is `bin/vinex` (`bin/vinex.exe` on `win32`) beside
   that `package.json`;
3. runs it with `child_process.spawnSync(binary, process.argv.slice(2), {stdio:
   "inherit", windowsHide: true})`: stdin, stdout and stderr are the launcher's own, so
   nothing is buffered or added;
4. passes the exit code through (`process.exit(result.status)`), and when the child was
   killed by a signal re-raises it on itself (`process.kill(process.pid,
   result.signal)`).

It writes **nothing to stdout, ever** (stdout carries the MCP protocol). Failures go to
stderr, exit 2:

- the platform package can't be resolved, or its version isn't the launcher's own
  (`<v>` is baked into the launcher by `npm-packages.sh`), or `spawnSync` fails with
  `ENOENT` — exactly these two lines (the design's §1.5, pinned by `npm-check`):

  ```
  error[path]: the package @vinexhq/vinex-<key>@<v> is missing; vinex needs it to run on this platform
    hint: npm install vinex@<v> --include=optional; with npx, delete the _npx directory in npm's cache (the directory `npm config get cache` prints), then run the npx command again
  ```

  For example on Apple silicon with `0.1.0-alpha.2`:
  `error[path]: the package @vinexhq/vinex-darwin-arm64@0.1.0-alpha.2 is missing; vinex needs it to run on this platform`.
  The hint names both ways out because a user can get a broken install without vinex's
  publish order being wrong: `omit=optional` in a user or corporate `.npmrc`, a registry
  mirror that synced `vinex` before its platform package, or a CDN that cached a 404;
  and npx keeps the broken install in its cache.
- a platform/arch pair not in the table:

  ```
  error[path]: vinex has no build for <platform>-<arch>
    hint: the builds are darwin-arm64, darwin-x64, linux-x64, linux-arm64, win32-x64 and win32-arm64; or build it from source: cargo install vinex
  ```

  (The design doesn't word this case; this wording is the plan's, an internal choice.)

### `scripts/npm-packages.sh`

```
sh scripts/npm-packages.sh <distrib> <version> <out>
sh scripts/npm-packages.sh --release <tag> <out>
```

- First form: `<distrib>` holds the six release archives (`target/distrib/` in
  `release.yml`'s `global` job). For each target it extracts the archive into a scratch
  directory, stages the package in `<out>/staging/<key>/` (the files above), then stages
  `<out>/staging/vinex/` (the launcher with `<v>` substituted, `package.json`, the two
  licences from the repository root, a README: `# vinex`, one sentence, the install
  lines `npx -y vinex@<v> eval "1 + 1"` and `npm install -g vinex@<v>`, a line on the
  MCP server, and a link to the repository; for `0.1.0-alpha.1`, which has no `mcp`
  command, the description and that line say the server arrives in `0.1.0-alpha.2`
  (review S2, D9)). Then `npm pack --pack-destination <out>` in each staging directory, and
  renames each tarball to its **release asset name**: `npm-vinex.tgz` and
  `npm-vinex-<key>.tgz` (versionless, so release-asset lists stay fixed). Finally writes
  `<out>/integrities.txt`: one line per tarball, `<asset name> <integrity>`, where
  integrity is `sha512-` + base64 of the tarball's SHA-512 (npm's `dist.integrity`;
  computed with `python3 -I`), sorted by name.
- `--release <tag>` form: `gh release download <tag> --repo vinexhq/vinex` of the six
  archives and `sha256.sum` into a scratch directory; checks the archives against
  `sha256.sum`; `gh attestation verify <archive> --repo vinexhq/vinex --signer-workflow
  vinexhq/vinex/.github/workflows/release.yml --source-ref refs/heads/main` for each;
  then the first form with `<version>` = `<tag>` without its `v`. Any failed check exits
  1 before anything is staged.
- Exits 1 on a missing archive (naming it), a failed check or a failed `npm pack`; 2 on
  a usage error. `set -u`, `set -f` (file names are data), as the other scripts.
- `npm pack`'s tarball holds the staged files under `package/`; nothing else (check the
  `files` lists keep stray files out).

### `scripts/npm-publish.sh`

```
sh scripts/npm-publish.sh [--expect <integrities-file>] <dir> <version> <dist-tag>
```

`<dir>` holds the seven `npm-*.tgz`. The registry and credentials come from npm's own
configuration (environment or user config), never from the script. Each tarball's
package name is read from its `package/package.json` (`tar -xzOf … package/package.json`),
and its version must equal `<version>` (else exit 1).

0. With `--expect`: every tarball in `<dir>` must be listed in the file with the same
   integrity, and every listed name must exist; otherwise exit 1 naming each difference,
   **before any `npm` call**.
1. For each platform package: `npm view <pkg>@<version> dist.integrity`.
   - Prints the local tarball's integrity → **skip** (a re-run).
   - Prints another integrity → **fail**, exit 1: the version is burnt; never overwrite.
   - **Not published:** exit 0 with empty output (the package exists, that version
     doesn't), or a non-zero exit whose stderr contains `E404` (the package doesn't
     exist) → `npm publish <tarball> --tag <dist-tag> --access public`.
   - Any other failure → exit 1. Never read an error as "not published".
2. **Wait** until all six platform packages are fetchable with the expected integrity:
   `npm view` each, up to `NPM_PUBLISH_TRIES` tries (default 60) `NPM_PUBLISH_INTERVAL_S`
   seconds apart (default 10). Giving up exits 1, naming the packages still missing,
   **before step 3**.
3. Only then `vinex`, the same way (view, skip/fail/publish), then wait for it too.

Prints one line per package: `skip`, `published` or the failure. A partial run leaves at
most orphan platform packages, which nothing points to; re-running finishes it.

**Dist-tags** (the caller passes them): `alpha` for `0.1.0-alpha.N`, `next` for
`0.1.0-rc.N`, `latest` from `0.1.0`. Configurations always pin a version, so nothing
depends on `latest`.

### `scripts/mcp-smoke.py`

```
python3 -I scripts/mcp-smoke.py <command> [<arg>…]
```

Standard library only. Resolves `<command>` with `shutil.which` (so `npx` finds
`npx.cmd` on Windows), starts it with pipes, and:

1. sends `{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"mcp-smoke","version":"1"}}}`
   and **waits** (≤ 30 s: the first `npx` downloads) for the response with `id` 1;
   `result.protocolVersion` must be `2025-11-25`;
2. sends `{"jsonrpc":"2.0","method":"notifications/initialized"}`;
3. sends `{"jsonrpc":"2.0","id":2,"method":"tools/list"}` and waits (≤ 10 s); one of
   `result.tools[].name` must be `vinex_eval` (not a count: phase 2 has one tool, phase 4
   six);
4. sends `{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"vinex_eval","arguments":{"expr":"1 + 1"}}}`
   and waits (≤ 10 s); `result.isError` must be `false` and
   `result.structuredContent.value.display` `"2"`;
5. only then closes stdin, and the process must exit 0 within 5 s.

Every stdout line must parse as JSON with `"jsonrpc": "2.0"`; a line that doesn't, or a
response that never comes, fails. Waiting for each response before the next step (and
before closing stdin) means the check never races the server's end of input. Prints
`mcp-smoke: ok (<n> tools)` and exits 0; otherwise prints what failed and the server's
stderr, exits 1.

### Verdaccio, pinned whole

`packaging/verdaccio/package.json` (`"private": true`, one dependency `"verdaccio":
"<exact version>"`; the POC used 7.2.0, take the latest 7.x and record it) and its
**committed** `package-lock.json`, installed in CI with `npm ci --ignore-scripts` — not
`npx -y verdaccio@<v>`, whose transitive dependencies would float on every run.
`packaging/verdaccio/config.yaml`:

```yaml
storage: ./storage            # relative to the config; CI copies the config into $RUNNER_TEMP
auth:
  htpasswd:
    file: ./htpasswd
    max_users: 1
uplinks: {}                   # no proxy to npmjs: nothing is fetched from the internet
packages:
  "**":
    access: $all
    publish: $authenticated
listen: 127.0.0.1:4873
log: {type: stdout, format: pretty, level: warn}
```

The single user is created through the registry's own API, as `npm adduser` does
(`PUT /-/user/org.couchdb.user:ci` with `{"name":"ci","password":"<random>"}`), and the
returned token goes into a **scratch** user config (`NPM_CONFIG_USERCONFIG`) as
`//127.0.0.1:4873/:_authToken=<token>`, with `registry=http://127.0.0.1:4873/`. If
Verdaccio's API differs from this, record what worked in the Handover.

### `scripts/npm-check.sh`

So that each CI step is one command and the same steps run on the author's machine:

```
sh scripts/npm-check.sh <step> <version> <dir>
```

`<dir>` holds the seven `npm-*.tgz`; `RUNNER_TEMP` (or `TMPDIR`) holds the scratch
state. Each step uses its **own fresh npm cache** (`npm_config_cache`) and the scratch
user config, so one step's cached install can't affect the next.

| Step | Does | Passes when |
|---|---|---|
| `start` | `npm ci --ignore-scripts` in `packaging/verdaccio` (fails if `npm` is missing: a missing tool fails, never skips), starts Verdaccio in the background with a copy of the config in scratch, waits ≤ 30 s for `127.0.0.1:4873`, creates the user, then `NPM_PUBLISH_INTERVAL_S=1 sh scripts/npm-publish.sh <dir> <version> <dist-tag>` | all seven `published` |
| `version` | `npx -y vinex@<version> --version` | stdout exactly `vinex <version>\n`, exit 0 |
| `eval` | `npx -y vinex@<version> eval "1 + 1"` | stdout exactly `2\n`, stderr empty, exit 0 |
| `smoke` | `python3 -I scripts/mcp-smoke.py npx -y vinex@<version> mcp --root <scratch dir>` | `mcp-smoke: ok`, exit 0 |
| `install-global` | `npm install -g --prefix <scratch> --ignore-scripts vinex@<version>`, then `<scratch>/bin/vinex --version` (Windows: `<scratch>/vinex.cmd`) | `vinex <version>` |
| `omit-optional` | in a scratch project, `npm install --omit=optional vinex@<version>`, then `npx vinex --version` there | exit 2; stdout empty; stderr exactly the launcher's two lines with this host's key and `<version>` |
| `stop` | stops Verdaccio, deletes its storage | always 0 |

The dist-tag for `start` is computed from the version as above (`alpha` for
`0.1.0-alpha.N`). Windows runners run it under Git Bash (`shell: bash`), and use
`python` where `python3` is missing, as `install-check.yml` does.

### Release assets after this phase: 25

M4's release has **18** files (listed in `scripts/draft-release.sh`,
`scripts/verify-assets.sh`, `tests/scripts.rs`'s `RELEASE_FILES` and
`release.yml`'s `draft-release` attestation list). This phase adds seven:

```
npm-vinex.tgz
npm-vinex-darwin-arm64.tgz
npm-vinex-darwin-x64.tgz
npm-vinex-linux-x64.tgz
npm-vinex-linux-arm64.tgz
npm-vinex-win32-x64.tgz
npm-vinex-win32-arm64.tgz
```

They are built in `global` (with the installers), uploaded in the same `dist` artifact,
attested by `draft-release` with the other files, and checked by `verify-assets.sh`
(publish.yml's `verify-attestations`) like any asset. `integrities.txt` is **not** a
release asset (it is derived from the tarballs). The bytes `npm-check` runs are the bytes
a release publishes (design D10).

### The version in this phase

The crate is `0.1.0-alpha.1` until phase 5, so the branch's own tarballs are versioned
`0.1.0-alpha.1` too, though their binaries are the branch's (with `mcp`). They are only
ever published to a run's private Verdaccio. The real alpha.1 tarballs come only from
`npm-pack-alpha1`'s artifact, built from the **published** alpha.1 archives. `--expect`
(H2) is what keeps the two apart.

## Acceptance test (phase 2 part)

Phase 2 adds no case to `tests/mcp.rs`. Its acceptance is the offline script tests below
and these CI checks, each on the draft pull request:

| Job | Runners | Checks |
|---|---|---|
| `npm-check` (in `release.yml`, `needs: global`) | `ubuntu-22.04`, `ubuntu-22.04-arm`, `macos-15`, `macos-15-intel`, `windows-2022`, `windows-11-arm` | `start`, then the five steps `version`, `eval`, `smoke`, `install-global`, `omit-optional`, each its own workflow step, on the run's own seven tarballs at `CARGO_PKG_VERSION` |
| `npm-pack-alpha1` (in `.github/workflows/npm-alpha1.yml`, pull requests only) | `ubuntu-22.04` | `npm-packages.sh --release v0.1.0-alpha.1 out/`; uploads artifact **`npm-v0.1.0-alpha.1`** (the seven `.tgz` and `integrities.txt`, `retention-days: 90`); prints `integrities.txt` in the log and the run summary |
| `npm-check-alpha1` (same workflow, `needs: npm-pack-alpha1`) | the same six | downloads that artifact; `start`, then **four** steps: `version`, `eval`, `install-global`, `omit-optional` at `0.1.0-alpha.1`. **No `smoke`**: alpha.1 has no `mcp` command; the branch's tarballs run it in `npm-check` |

## Tasks

### Task 1: The launcher and `npm-packages.sh` (first form)

**Files:**
- `packaging/npm/vinex.js` (new)
- `scripts/npm-packages.sh` (new)
- `tests/scripts.rs` (modified)
- `CLAUDE.md` (modified: layout row)

**What to implement:** the launcher and the first form of `npm-packages.sh` as specified
above. Tests run `npm-packages.sh` with a **stub `npm`** first on `PATH` whose `pack`
records its call and its working directory, and makes `<dest>/<name>-<version>.tgz` with
`tar czf` of the staging directory under `package/` (so the script's rename and
integrity steps run on real gzip files). Fixture archives: six small `.tar.gz`/`.zip`
files made in the test (`tar`, `zip`; `COPYFILE_DISABLE=1` on macOS as `tar_fixture`
does), each `vinex` file holding its target's name.

`CLAUDE.md`'s layout table gains:
`| packaging/ | npm launcher (packaging/npm/) and the pinned Verdaccio for npm-check (packaging/verdaccio/); the Homebrew tap's files arrive in M5 phase 6 |`.

**Acceptance criteria:**
- [x] `npm_packages_builds_seven_packages`: on the fixture, exit 0; `<out>` holds exactly
      the seven `npm-*.tgz` and `integrities.txt`; each staged platform package holds
      exactly `package.json`, `README.md`, `LICENSE-MIT`, `LICENSE-APACHE`,
      `THIRD-PARTY-NOTICES.txt` and `bin/vinex` (`bin/vinex.exe` for `win32-*`) whose
      bytes equal the fixture archive's binary; `bin/vinex` has mode 755.
- [x] `npm_packages_writes_the_package_fields`: every `package.json` parses; `vinex`'s
      `bin` is `{"vinex":"bin/vinex.js"}`, `engines.node` `>=18`, `optionalDependencies`
      exactly the six names at exactly `<version>`; each platform package has the `os`
      and `cpu` of the table, `preferUnplugged: true` and no `bin`; **all seven** have
      `license` `MIT OR Apache-2.0`, `homepage` `https://github.com/vinexhq/vinex` and
      `repository` `{"type":"git","url":"git+https://github.com/vinexhq/vinex.git"}`; none
      has `scripts`.
- [x] `npm_packages_bakes_the_version_into_the_launcher`: the staged `bin/vinex.js`
      contains `<version>` and no placeholder.
- [x] `npm_packages_lists_integrities`: `integrities.txt` has seven lines, sorted, each
      `<asset> sha512-<base64>` equal to the tarball's SHA-512 (the test computes it
      itself).
- [x] `npm_packages_names_a_missing_archive`: with `vinex-aarch64-pc-windows-msvc.zip`
      removed, exit 1, stderr names it, `<out>` has no tarball.
- [x] `npm_packages_exits_2_on_a_usage_error`: no arguments → exit 2 with the usage
      line.
- [x] The launcher, run with `node` against a staged layout on the author's machine
      (not a test: Node isn't a development requirement): `node bin/vinex.js --version`
      prints `vinex <v>`; with the platform package's directory renamed, the exact two
      lines on stderr, exit 2, stdout empty. Recorded in the Handover with the command.
- [x] Timing: the whole `npm_packages_*` group runs in under 5 s (seven packages, six
      archives: no walk grows with input).

### Task 2: `npm-publish.sh`, tested against a stub registry

**Files:**
- `scripts/npm-publish.sh` (new)
- `tests/scripts.rs` (modified)

**What to implement:** the script as specified. The tests' **stub `npm`** keeps a store
directory (`NPM_STUB_STORE`): `npm view <pkg>@<v> dist.integrity` prints the stored
integrity, or behaves per mode (`NPM_STUB_VIEW=e404|empty|error`, default: E404 when the
package was never stored, empty when another version was); `npm publish <tgz> --tag <t>
--access public` stores the tarball's integrity under its package and version (read from
the tarball) and logs the call (`NPM_STUB_LOG`); `NPM_STUB_WITHHOLD=<pkg>` makes that
package's publish succeed but never become visible to `view`; `NPM_STUB_LAG=<n>` hides a
published package from the next `n` views. Fixture tarballs come from Task 1's
`npm-packages.sh` with its stub, or are made directly with `tar`.

**Acceptance criteria:**
- [x] `npm_publish_publishes_platforms_then_vinex`: empty store → seven `npm publish`
      calls, the six platform packages first and `vinex` last, each with `--tag alpha
      --access public`; exit 0.
- [x] `npm_publish_skips_an_equal_integrity`: the store already holds `linux-x64` with
      the same integrity → it is not republished, the line says `skip`; the others
      publish; exit 0. A second run publishes nothing.
- [x] `npm_publish_fails_on_another_integrity`: the store holds `linux-x64@<v>` with a
      different integrity → exit 1 naming it; `vinex` is **never** published.
- [x] `npm_publish_treats_an_empty_view_as_not_published` (`NPM_STUB_VIEW=empty`) and
      `…_an_e404_as_not_published` (`e404`) → publishes.
- [x] `npm_publish_fails_on_any_other_error` (`NPM_STUB_VIEW=error`: exit 1, stderr
      `ETIMEDOUT`) → exit 1, no `npm publish` call at all.
- [x] `npm_publish_waits_for_a_lagging_package`: `NPM_STUB_LAG=2`,
      `NPM_PUBLISH_TRIES=5`, `NPM_PUBLISH_INTERVAL_S=0` → exit 0, `vinex` published
      after the platforms are visible.
- [x] `npm_publish_gives_up_without_publishing_vinex`: `NPM_STUB_WITHHOLD=@vinexhq/vinex-win32-arm64`,
      `NPM_PUBLISH_TRIES=3`, `NPM_PUBLISH_INTERVAL_S=0` → exit 1 naming
      `@vinexhq/vinex-win32-arm64`; the log has no `publish` of `vinex`; **the test
      finishes in under 1 s** (asserted with `Instant`).
- [x] `npm_publish_expect_refuses_another_tarball`: `--expect` with one integrity
      altered → exit 1 naming that tarball; the stub log is **empty** (no `npm` call).
      Same for a tarball missing from the file and a listed name missing from the
      directory.
- [x] `npm_publish_refuses_a_version_mismatch`: a tarball whose `package.json` version
      isn't `<version>` → exit 1 before any publish.
- [x] `npm_publish_exits_2_on_a_usage_error`.

### Task 3: `scripts/mcp-smoke.py`

**Files:**
- `scripts/mcp-smoke.py` (new)
- `tests/scripts.rs` (modified)

**What to implement:** the script as specified. Tests run it with `python3 -I` (or
`python`, as `scripts/oracle.py`'s tests find it). The binary under test is named with
`common::binary()` (add `mod common;`); the script, not the test, runs it. If
`tests/contract.rs`'s rule about where the binary is run objects, add a helper to
`tests/common/mod.rs` instead and say so in the Handover. Fake servers for the negative
cases are small Python files written into the test's scratch directory.

**Acceptance criteria:**
- [x] `mcp_smoke_passes_against_the_binary`: `mcp-smoke.py <binary> mcp --root
      <scratch>` → exit 0, stdout `mcp-smoke: ok (1 tools)` (phase 4 makes it 6; the test
      checks the `ok` prefix only).
- [x] `mcp_smoke_fails_without_vinex_eval`: a fake server whose `tools/list` returns
      `[]` → exit 1, stdout names `vinex_eval`.
- [x] `mcp_smoke_fails_on_a_non_json_line`: a fake that prints `hello` first → exit 1.
- [x] `mcp_smoke_fails_when_the_server_does_not_exit`: a fake that ignores end of input
      → exit 1 after 5 s, and the fake is killed (no process left).
- [x] `mcp_smoke_waits_before_closing`: a fake that answers `tools/call` only after
      500 ms and exits at once on end of input → exit 0 (the script waited).
- [x] Timing: the passing case completes in under 3 s in a debug build.

### Task 4: The tarballs as release assets (18 → 25)

**Files:**
- `.github/workflows/release.yml` (modified: `global`, `draft-release`)
- `scripts/draft-release.sh` (modified)
- `scripts/verify-assets.sh` (modified)
- `tests/scripts.rs` (modified)

**What to implement:** in `global`, after "Build the installers": `actions/setup-node`
(pinned SHA, Node 24) and a step `sh scripts/npm-packages.sh target/distrib "$version"
"$RUNNER_TEMP/npm"`, then move the seven `npm-*.tgz` into `target/distrib/` (they ride
in the `dist` artifact; `integrities.txt` is printed to the log, not kept). The version
comes from `cargo metadata` as `release-check` gets it. `draft-release`'s
`attest-build-provenance` `subject-path` list gains the seven. The fixed file lists in
`draft-release.sh` and `verify-assets.sh` gain the seven (comments: "The 25 files of a
release"); `RELEASE_FILES` becomes `[&str; 25]`, and every assertion counting 18 (e.g.
`fixture.calls().len()`) counts 25. `install-check.yml` serves the `dist` artifact; the
extra files must not disturb it (check its listing logic and say so in the Handover).

**Acceptance criteria:**
- [x] `draft_release_*` and `verify_assets_*` tests pass with the 25 files.
- [x] `verify_assets_names_a_missing_npm_tarball` (new): the fixture without
      `npm-vinex-win32-arm64.tgz` → exit 1, stderr `missing asset
      npm-vinex-win32-arm64.tgz`. Seen failing first (before the list gained it, the
      script reports `unexpected asset` for the others instead).
- [x] `draft_release_refuses_a_missing_npm_tarball` (new): likewise, before calling
      GitHub (the stub log is empty).
- [x] On the pushed run (Task 6): `global` is green, its log shows seven `npm pack`
      outputs and `integrities.txt`; the `dist` artifact lists the seven tarballs;
      `install-check` stays green on every row.

### Task 5: `npm-check` with a pinned Verdaccio

**Files:**
- `packaging/verdaccio/package.json` (new)
- `packaging/verdaccio/package-lock.json` (new, generated by `npm install
  --package-lock-only --ignore-scripts` in that directory, in a scratch npm cache)
- `packaging/verdaccio/config.yaml` (new)
- `scripts/npm-check.sh` (new)
- `.github/workflows/release.yml` (modified: the `npm-check` job)

**What to implement:** the files above as specified, and the job:

```yaml
  npm-check:
    name: npm-check (${{ matrix.runner }})
    needs: global
    runs-on: ${{ matrix.runner }}
    timeout-minutes: 20
    permissions:
      contents: read
    strategy:
      fail-fast: false
      matrix:
        runner: [ubuntu-22.04, ubuntu-22.04-arm, macos-15, macos-15-intel, windows-2022, windows-11-arm]
    defaults:
      run:
        shell: bash
    steps:
      - checkout (pinned, persist-credentials: false)
      - setup-node (pinned SHA, node-version 24)
      - download-artifact `dist` into $RUNNER_TEMP/dist
      - name: Start the registry and publish the run's packages
        run: sh scripts/npm-check.sh start "$VERSION" "$RUNNER_TEMP/dist"
      - name: npx --version
        run: sh scripts/npm-check.sh version "$VERSION" "$RUNNER_TEMP/dist"
      - name: npx eval
        run: sh scripts/npm-check.sh eval "$VERSION" "$RUNNER_TEMP/dist"
      - name: MCP smoke through npx
        run: sh scripts/npm-check.sh smoke "$VERSION" "$RUNNER_TEMP/dist"
      - name: npm install -g
        run: sh scripts/npm-check.sh install-global "$VERSION" "$RUNNER_TEMP/dist"
      - name: npm install --omit=optional
        run: sh scripts/npm-check.sh omit-optional "$VERSION" "$RUNNER_TEMP/dist"
      - name: Stop the registry
        if: always()
        run: sh scripts/npm-check.sh stop "$VERSION" "$RUNNER_TEMP/dist"
```

`VERSION` is the crate's version (`cargo metadata`, or read from the downloaded
`dist-manifest.json`'s `releases[0].app_version`; no Rust toolchain needed for the
latter). A later step fails on its own; the earlier ones' results stay visible.

Before pushing, run the steps once on the author's host: build the seven tarballs with
`npm-packages.sh` from a `target/distrib/` holding the host's archive from `dist build
--artifacts=local` plus the five other archives downloaded from the alpha.1 release
(only the host's package is installed, so the others' age doesn't matter), run `start`
to `omit-optional` against them, then `stop`. Record the commands and results; if the
local run is skipped, say so.

**Acceptance criteria:**
- [x] `npm-check` green on the six runners on the draft pull request's run (Task 6);
      the Handover links the run.
- [x] The `omit-optional` step's log shows the exact two launcher lines, with the
      runner's key (`linux-x64`, `linux-arm64`, `darwin-arm64`, `darwin-x64`,
      `win32-x64`, `win32-arm64`).
- [x] The `eval` step's check is byte-exact (`2\n`, nothing else on stdout).
- [x] Timing: each `npm-check` job finishes in under 10 min; the `smoke` step's server
      exits within 5 s of stdin closing. Record the six job durations.
- [x] Nothing listens on 127.0.0.1:4873 after the local run; its scratch storage is
      deleted.

### Task 6: alpha.1's tarballs, built once (`npm-packages.sh --release`, `npm-alpha1.yml`)

**Files:**
- `scripts/npm-packages.sh` (modified: `--release`)
- `tests/scripts.rs` (modified)
- `.github/workflows/npm-alpha1.yml` (new)

**What to implement:** the `--release <tag>` form, tested with a stub `gh` (as
`DraftFixture`'s `GH_STUB`: `gh release download` copies fixture archives and a
`sha256.sum` from a store, `gh attestation verify` exits per a per-file setting and logs
its flags) and the stub `npm` of Task 1. Then the workflow:

- `on: pull_request` only; `permissions: {}` at the top; `concurrency` per pull request,
  cancelling older runs;
- `npm-pack-alpha1` (`ubuntu-22.04`, `permissions: contents: read`, `GH_TOKEN:
  ${{ github.token }}` for `gh`): setup-node, `sh scripts/npm-packages.sh --release
  v0.1.0-alpha.1 "$RUNNER_TEMP/out"`, `cat integrities.txt` into the log and
  `$GITHUB_STEP_SUMMARY`, upload `$RUNNER_TEMP/out/npm-*.tgz` and `integrities.txt` as
  artifact `npm-v0.1.0-alpha.1`, `retention-days: 90`, `if-no-files-found: error`;
- `npm-check-alpha1` (`needs: npm-pack-alpha1`, the six runners): download that
  artifact; `start`, `version`, `eval`, `install-global`, `omit-optional`, `stop` with
  version `0.1.0-alpha.1`. A comment says why `smoke` is absent.

The workflow exists until H2 is done. Phase 6's last commit deletes it if H2 has
happened; otherwise it stays, and the PR description says so.

**Acceptance criteria:**
- [x] `npm_packages_release_verifies_before_staging`: the stub's calls are `gh release
      download v0.1.0-alpha.1 --repo vinexhq/vinex …` then one `gh attestation verify
      <archive> --repo vinexhq/vinex --signer-workflow
      vinexhq/vinex/.github/workflows/release.yml --source-ref refs/heads/main` per
      archive (six), then six `npm pack`; packages are versioned `0.1.0-alpha.1`.
- [x] `npm_packages_release_stops_on_a_failed_attestation`: one archive's verification
      fails → exit 1 naming it, no `npm pack` call.
- [x] `npm_packages_release_stops_on_a_checksum_mismatch`: an archive altered after
      `sha256.sum` → exit 1, no `npm pack`.
- [x] On the pushed run: `npm-pack-alpha1` green, artifact `npm-v0.1.0-alpha.1` present
      with eight files; `npm-check-alpha1` green on the six runners. The Handover records
      **the run's URL and ID** and **`integrities.txt` verbatim**.

### Task 7: The draft pull request and each new check seen red once

**Files:** none committed (temporary commits are pushed, then dropped); the Handover.

**What to implement:**

1. `git fetch origin main && git rebase origin/main`, the gate over the whole branch
   (`git rebase --exec '<gate>' origin/main`), push `feat/mcp-server`, and open the
   **draft** pull request: `gh pr create --draft --base main --head feat/mcp-server
   --title "feat: M5 — agents (MCP)"`, body: the M5 goal in three lines, "Phases 1–2 of
   6 done; draft until phase 6", and a link to the design file; the body ends with
   `🤖 Generated with [Claude Code](https://claude.com/claude-code)`. From now on every
   phase pushes when its review is resolved and records its CI run.
2. Wait for the run to finish green (`gh pr checks <n> --watch`).
3. For each row below, **one at a time**: commit the plant on top (`git commit -s -m
   "test(ci): plant — <row>, to be dropped"`), push, wait for the run, confirm the
   intended check is red **for its own reason** (read the step's log: the failure names
   the plant), then `git reset --hard HEAD~1` and `git push --force-with-lease`. Wait for
   each run before the next push (pull-request runs cancel older ones). A failing step
   ends its job, so plants are never combined.

| New check | Made red by (pushed, then dropped) |
|---|---|
| `npm-check` `--version` step | the launcher printing a wrong version (it prints `vinex 0.0.0` before running the binary on `--version`) |
| `npm-check` `eval` step | the launcher writing a byte to stdout before the binary runs |
| `npm-check` smoke step | `mcp-smoke.py` expecting a tool named `vinex_nosuch` |
| `npm-check` `install -g` step | the `bin` field removed from `vinex`'s `package.json` |
| `npm-check` `--omit=optional` step | the expected hint text changed by a word |
| Verdaccio missing | `npm ci` of `packaging/verdaccio` skipped: the job fails, never skips |
| `npm-pack-alpha1` | `gh attestation verify` given a wrong `--signer-workflow` |
| `npm-check-alpha1` (each of its four steps) | the same plants as `npm-check`'s, on the artifact's launcher (the artifact is rebuilt from the branch's launcher, so the plant reaches it) |
| `verify-assets.sh` with tarballs | runs only in `publish.yml`, at a human gate, so it can't be pushed red: its red is `verify_assets_names_a_missing_npm_tarball` seen failing in Task 4 (design-and-planning.md: logic of a gate-only job is tested offline) |

**Acceptance criteria:**
- [x] The draft pull request exists; its number and URL are in the Handover.
- [x] One red run linked per pushed row (eleven plants: five `npm-check` steps,
      Verdaccio missing, `npm-pack-alpha1`, four `npm-check-alpha1` steps), each with the
      failing step's name and the log line that names the plant. The Verdaccio plant
      breaks `start`, which both workflows run; its run must show both `npm-check` and
      `npm-check-alpha1` red at `start`.
- [x] After the last drop, the branch tip's run is green and the branch holds none of
      the plant commits (`git log origin/main..` shows only real commits).

## Phase acceptance

- [x] Tasks 1–7 ticked.
- [x] The gate passed on every commit of the phase (`git rebase --exec`), test count
      recorded.
- [x] The draft pull request's run is green: `npm-check` ×6, `npm-pack-alpha1`,
      `npm-check-alpha1` ×6, and every existing job (`global`, `install-check`, `perf`,
      `gates`, `dco`, `package`, `fuzz`).
- [x] The Handover holds: the run URL and ID with the `npm-v0.1.0-alpha.1` artifact,
      `integrities.txt` verbatim, the red runs, the six `npm-check` durations, the
      setup-node SHA and Verdaccio version.
- [x] Adversarial review in `reviews/m5-agents-mcp/phase-02-npm.md`, blockers and
      should-fix resolved; fixes pushed and their run recorded.
- [x] User-visible deviations from this plan listed for the human.

## HUMAN GATE H2 — the first npm publish (after this phase; agents stop at it)

Under design D9 (a), the human publishes alpha.1's seven packages by hand, which reserves
the names with the real alpha and lets trusted publishing be configured (npm requires a
package to exist before its trust can be set). **Agents only prepare it:** the run whose
artifact is published, and its integrities committed as
`packaging/npm/alpha1-integrities.txt`. Agents never publish, never log in to npm, never
configure trust, never create the environment. **Phase 3 starts without waiting for H2.**

**The artifact:** run **50057314459** (workflow "npm alpha.1", commit `39d66d3`), artifact
**`npm-v0.1.0-alpha.1`**, id **17118951320**, expires 2027-03-17. `npm-check-alpha1` ran
these seven tarballs green on the six runners in that run. Its main package is
`@vinexhq/vinex` (design D8, 2026-12-17); its six platform tarballs are byte for byte
those published on 2026-12-17 from run 49062639914 (artifact 16654741401, kept until
the human confirms H2). Those two are the only `npm-v0.1.0-alpha.1` artifacts kept on
the repository; the plant runs' and the superseded ones were deleted.

The human's steps, in a shell at the root of a checkout of `feat/mcp-server` (or of
`main` once #10 is merged: the scripts and the committed list are the same):

1. **Prerequisites.**
   - 2FA on for the npm account ("authorization and writes").
   - `npm --version` is 11.15.0 or later (`npm trust` needs it).
   - A granular access token that bypasses 2FA can publish (step 6) but can't set up
     trust (step 7): npm refuses `npm trust` from one with "Granular access tokens that
     bypass two-factor authentication may not perform this action". Step 7 runs with
     your 2FA, or through npmjs.com.
   - The account is an owner of the npm org `vinexhq`, so it can publish `@vinexhq/*`.
2. **Download the tarballs CI built and checked; nothing is rebuilt.**
   ```
   rm -rf out
   gh run download 50057314459 -R vinexhq/vinex -n npm-v0.1.0-alpha.1 -D out
   ```
   `out/` then holds seven `npm-*.tgz` and `integrities.txt`.
3. **Compare with the committed list.** It must print nothing and exit 0; if it prints
   anything, stop.
   ```
   diff packaging/npm/alpha1-integrities.txt out/integrities.txt
   ```
4. **Log in:** `npm login` (2FA prompts).
5. **Check the main package's name.** `npm view @vinexhq/vinex name` must fail with
   `E404` (no such package), or print `@vinexhq/vinex` with `npm owner ls @vinexhq/vinex`
   listing you. Anything else: stop, the name isn't ours. (Step 6 checks this too and
   publishes nothing if it fails.) The main package was the unscoped `vinex` until npm
   refused that name (design D8, §18, 2026-12-17).
6. **Publish** against the committed list, not the downloaded one:
   ```
   sh scripts/npm-publish.sh --expect packaging/npm/alpha1-integrities.txt out 0.1.0-alpha.1 alpha
   ```
   It refuses, before any publish, a tarball that isn't the one `npm-check-alpha1` ran (or
   is misnamed, or another version), and an `@vinexhq/vinex` that exists without you as
   an owner. Expected output: `@vinexhq/vinex is not on the registry yet`, then
   `skip @vinexhq/vinex-<key>@0.1.0-alpha.1` for the six platform packages (published
   on 2026-12-17 from run 49062639914's tarballs, byte for byte the same), then
   `published @vinexhq/vinex@0.1.0-alpha.1` (one 2FA prompt); exit 0. If it stops
   part-way, run the same command again: what's published is skipped (`skip …`).
7. **Trusted publishing**, for each of the seven packages:
   ```
   npm trust github @vinexhq/vinex --repo vinexhq/vinex --file publish.yml --env npm --allow-publish
   npm trust github @vinexhq/vinex-darwin-arm64 --repo vinexhq/vinex --file publish.yml --env npm --allow-publish
   npm trust github @vinexhq/vinex-darwin-x64 --repo vinexhq/vinex --file publish.yml --env npm --allow-publish
   npm trust github @vinexhq/vinex-linux-x64 --repo vinexhq/vinex --file publish.yml --env npm --allow-publish
   npm trust github @vinexhq/vinex-linux-arm64 --repo vinexhq/vinex --file publish.yml --env npm --allow-publish
   npm trust github @vinexhq/vinex-win32-x64 --repo vinexhq/vinex --file publish.yml --env npm --allow-publish
   npm trust github @vinexhq/vinex-win32-arm64 --repo vinexhq/vinex --file publish.yml --env npm --allow-publish
   ```
   (or each package's settings page on npmjs.com). At least one permission flag is
   required; `--allow-publish` defaults to false. Run them logged in with 2FA, not
   with a granular token that bypasses 2FA, which npm refuses here (step 1).
8. **Create the GitHub environment `npm`** (repository settings → Environments): required
   reviewer you, "allow administrators to bypass" off, deployment branches and tags
   `main` and `v*`, no secrets.
9. **Record U4:** whether `npm view @vinexhq/vinex dist-tags` shows `latest` after the first
   `--tag alpha` publish (nothing depends on it; configurations pin a version).
10. `rm -rf out`.

**If the artifact has expired** (90 days) before H2: you re-run the "npm alpha.1"
workflow (agents never dispatch or re-run); its `npm-check-alpha1` must be green; an
agent then replaces `packaging/npm/alpha1-integrities.txt` with the new run's
`integrities.txt` in a new commit, and the steps above use the new run ID. `npm pack` has
been reproducible across runs, so the list is expected to stay the same.

**Known gap, accepted:** alpha.1 on npm has no provenance (published by hand);
provenance starts with alpha.2, published by `publish.yml`. alpha.1's npm packages have
no `mcp` command: their description and README say the MCP server arrives in alpha.2.

## Handover

### Commits

`12e0109..2737a3a` on `feat/mcp-server` (base `12e0109`, phase 1's review resolution):

| Commit | Task |
|---|---|
| `74060af` feat(npm): the launcher and npm-packages.sh | 1 |
| `18a55bf` feat(npm): npm-publish.sh | 2 |
| `fff0437` feat(npm): mcp-smoke.py | 3 |
| `776f176` feat(release): the npm tarballs as release assets | 4 |
| `5ce2dea` ci(npm): npm-check with a pinned Verdaccio | 5 |
| `8773ff5` ci(npm): alpha.1's tarballs, built once and checked | 6 |
| `76bfcda` fix(mcp): the home-refusal test on Windows | first CI run (phase 1's test) |
| `2737a3a` test(mcp): the 50,000-key reader test allows 1 s | first CI run (phase 1's test) |

The last two fix phase 1 unit tests that the first Windows run of `gates` found
(phase 1 had compiled its Windows code with the Windows clippy only): the home-refusal
test expected the `\\?\` path that `display_path` strips; the 50,000-key reader test
took 209 ms on `windows-latest` against its 200 ms bound (now 1 s, which still catches a
quadratic reader; the 200 ms target is met locally, about 100 ms).

### Gate (per commit)

The gate script is phase 1's (`set -euo pipefail`; nextest, clippy, fmt, `calc --check
SPEC.md`, the oracle, the Windows clippy, chained with `&&`, logged per commit). Seen
exiting 1 with its first step made to fail and with its third (a stub `cargo` failing
`fmt`) before it was relied on.

`git rebase --exec <gate> 74060af` over `18a55bf..8773ff5`, after `74060af`'s own: PASS on
all six (811, 822, 827, 829, 829, 833 tests). `76bfcda` and `2737a3a` gated at commit
(`<gate> && git commit`): PASS, 833 tests each. A first `rebase --exec` stopped at the
tip on `npm_publish_gives_up_without_publishing_vinex` (1.02 s against its 1 s bound
under the whole suite's load); the bound became 5 s in Task 2's commit (fixup, branch
not yet pushed) and the range was re-gated.

**Tests at the tip: 833** (phase 1 ended at 811).

### Offline evidence

Every new script test was seen failing first, or, where the script came first, under a
mutation of the script (one per test; the mutants and their red results are in the
session log): publish's skip, other-integrity, empty, E404, other error, lag, give-up
(also with the interval ignored: 21.6 s), each `--expect` case, version and usage;
`mcp-smoke.py`'s five cases (the no-exit case also with the process-group kill removed:
the fake's child survived); `--release`'s attestation, checksum and tag checks.
`shellcheck` is clean on the four new shell scripts; `actionlint` on both workflows.

Timings: `npm_packages_*` about 1.4 s each (the group runs in parallel, < 5 s);
`npm_publish_*` 1–3 s each (the give-up run itself < 5 s, see deviations);
`mcp_smoke_passes_against_the_binary` 0.5 s (< 3 s); the no-exit case 5.1 s.

### Local run (Task 5)

On the author's machine (macOS arm64, Node 25.8.1, npm 11.5.2), scratch `HOME`, npm
config and caches, `RUNNER_TEMP=/private/tmp/m5local/runner`: the six alpha.1 archives
downloaded (`shasum -c sha256.sum`: OK), the darwin-arm64 one rebuilt in the same layout
with the branch's debug binary (`dist` isn't installed here, so not `dist build
--artifacts=local`), `npm-packages.sh` → seven tarballs, then `npm-check.sh` `start`
(12 s), `version`, `eval`, `smoke` (`mcp-smoke: ok (1 tools)`), `install-global`,
`omit-optional` (exit 2, the exact two lines with `darwin-arm64`), `stop`: all exit 0.
After `stop`, nothing listens on 127.0.0.1:4873 (`lsof`) and the state directory is gone.
The first local run found that `stop` left Verdaccio running: here `node` is a Volta
shim whose child is the real node; `stop` now stops the whole process tree (`pgrep -P`)
and waits for the port to close. A `version` run with no registry exits 1 with its
message.

`npm-packages.sh --release v0.1.0-alpha.1` run locally against the real release (read
only: download and `gh attestation verify`): exit 0, the same seven integrities as CI's
below. A real `gh attestation verify` of a tampered archive exits 1.

### CI

Draft pull request **#10**, https://github.com/vinexhq/vinex/pull/10 ("M5: agents (MCP)").

Pins: `actions/setup-node@8fccf151e3ba8038c300f83b40c8fd1e94f9c5ce # v7.2.0` (Node 24);
Verdaccio **7.2.0** (the latest 7.x on 2026-12-12), its lock 251 packages, all from
registry.npmjs.org. Verdaccio's user API worked as the plan says (`PUT
/-/user/org.couchdb.user:ci` → a token).

Green run of `2737a3a` before the plants: Release
[49052102091](https://github.com/vinexhq/vinex/actions/runs/49052102091), npm alpha.1
[49052102083](https://github.com/vinexhq/vinex/actions/runs/49052102083), CI 49052102106,
Dependencies 49052102085. `global` packs seven tarballs (seven `npm notice filename`
lines) and prints `integrities.txt`; the `dist` artifact holds the 25 files;
`install-check` green on all nine rows.

`npm-check` job durations (run 49052102091): ubuntu-22.04 31 s, ubuntu-22.04-arm 21 s,
macos-15 48 s, macos-15-intel 89 s, windows-2022 64 s, windows-11-arm 88 s (< 10 min
each). On windows-11-arm, `omit-optional` logged
`error[path]: the package @vinexhq/vinex-win32-arm64@0.1.0-alpha.1 is missing; …` and the
hint line, exactly; `eval`'s stdout was exactly `2\n`; `smoke` `mcp-smoke: ok (1 tools)`.

After the last drop, the tip `2737a3a` ran again, green: Release
[49057854608](https://github.com/vinexhq/vinex/actions/runs/49057854608), npm alpha.1
[49057854561](https://github.com/vinexhq/vinex/actions/runs/49057854561), CI
[49057854597](https://github.com/vinexhq/vinex/actions/runs/49057854597) (with `fuzz`),
Dependencies 49057854545: 42 checks pass, `draft-release` and `release-check` skipped
(dispatch only). `git log origin/main..` holds no plant commit.

### For H2: the artifact

**Run ID 49062639914** (npm alpha.1, commit `f08b548`, after the review fixes S1 and S2
and before any plant), artifact **`npm-v0.1.0-alpha.1`** (id 16654741401, eight files,
expires 2027-03-13): `gh run download 49062639914 -R vinexhq/vinex -n npm-v0.1.0-alpha.1
-D out`. `npm-check-alpha1` ran these files green on the six runners in that run,
including the new `npx-recovery` step. Downloaded and checked here: each integrity
matches its file; `npm-vinex.tgz`'s launcher carries the new hint and no plant; its
`package.json` description and README say the MCP server arrives in 0.1.0-alpha.2.
`integrities.txt` is committed verbatim as **`packaging/npm/alpha1-integrities.txt`**
(`66981bc`); H2 diffs the download against it and passes it to `--expect`. The six
platform tarballs' integrities are the same as the first build's (run 49052102083):
only `npm-vinex.tgz` changed.

Run 49052102083's artifact (the first clean build, superseded: old hint, MCP claim) and
every plant run's were deleted (`gh api -X DELETE
repos/vinexhq/vinex/actions/artifacts/<id>`: 16648383287, 16649796888, 16649820254,
16650970200, 16650991849, 16651195653, 16651696003, 16651750286, 16652190641,
16652619180, 16652741010, 16654986544). Later runs of the branch build their own
`npm-v0.1.0-alpha.1`; those are deleted too, so 16654741401 stays the only one (see
"Review fixes").

**2026-12-17: the main package is `@vinexhq/vinex`.** At H2, npm published the six
platform packages from run 49062639914's artifact, then refused the unscoped `vinex`:
"403 Package name too similar to existing packages vinyl, viem, vite, knex, vuex". The
human renamed the main package (design D8, §18). The new H2 artifact:
- **Run ID 50057314459** (npm alpha.1, commit `39d66d3`), artifact
  **`npm-v0.1.0-alpha.1`**, **id 17118951320**, eight files, expires 2027-03-17:
  `gh run download 50057314459 -R vinexhq/vinex -n npm-v0.1.0-alpha.1 -D out`.
  `npm-pack-alpha1` and `npm-check-alpha1` (six runners, `npx-recovery` included)
  green.
- Its `integrities.txt` is committed as `packaging/npm/alpha1-integrities.txt`
  (`b65985c`). Only the main package's line changed:
  `npm-vinex.tgz sha512-TVHZ9Ro/vKU/cS9O+Ap+CSnFZ7ybPW6KnOSEHHKOQpJicivOtvq3Abyamtq3URebVs3WXZWOpJ3nh/rD6aXVdQ==`.
- Checked here: each file matches its integrity; the six platform lines equal the old
  list and `npm view @vinexhq/vinex-<key>@0.1.0-alpha.1 dist.integrity` on
  registry.npmjs.org, for all six; a local build (`npm-packages.sh --release
  v0.1.0-alpha.1`, npm 11.5.2) gave the same seven integrities as CI.
  `npm-vinex.tgz` holds `"name": "@vinexhq/vinex"`, the hint `npm install
  @vinexhq/vinex@0.1.0-alpha.1 --include=optional; …`, and README lines `npx -y
  @vinexhq/vinex@0.1.0-alpha.1 eval "1 + 1"`. `npm view @vinexhq/vinex name`: E404.
- Kept: 17118951320. 16654741401 (run 49062639914's, published from) was kept until
  the human confirmed H2, then deleted. Every other `npm-v0.1.0-alpha.1` artifact, and
  those later runs of the branch build, are deleted.

**H2's outcome (2026-12-17).**
- **First attempt.** Run 49062639914's artifact published the six
  `@vinexhq/vinex-<key>@0.1.0-alpha.1` platform packages. npm then refused the unscoped
  `vinex` with E403 (name too similar to other packages). Those six platform versions
  are spent.
- **After the rename.** Run 50057314459's artifact matched the committed integrities.
  `npm-publish.sh --expect` skipped the six platform packages and published
  `@vinexhq/vinex@0.1.0-alpha.1`. A fresh `npx -y @vinexhq/vinex@0.1.0-alpha.1 eval
  "29 USD * (1 + 7%)"` printed `31.03 USD`.
- **U4 answered.** After the first `--tag alpha` publish, `npm view @vinexhq/vinex
  dist-tags` is `{"latest":"0.1.0-alpha.1","alpha":"0.1.0-alpha.1"}`: npm sets `latest`
  on a package's first publish.
- **Trusted publishing wasn't set up then** (it was later that day: below). npm refuses `npm trust` from a granular token
  that bypasses 2FA ("Granular access tokens that bypass two-factor authentication may
  not perform this action"). The human sets up the seven packages through npmjs.com, or
  runs `npm trust` with 2FA (step 7).
- **The GitHub environment `npm`** was created by the agent with the human's approval:
  the human (viniciusdacal) is its required reviewer, administrators can't bypass,
  deployments are allowed from branch `main` and tags `v*`, and it holds no secrets.
- **Artifacts.** Run 49062639914's artifact (16654741401) was deleted after H2;
  17118951320 is kept.

**npm trusted publishing, done 2026-12-17.**
- All seven packages (`@vinexhq/vinex` and the six `@vinexhq/vinex-<key>`) trust GitHub:
  repository `vinexhq/vinex`, workflow `publish.yml`, environment `npm`. `npm trust
  list` confirms each one.
- npm reports their permissions as "publish, stage publish", although only
  `--allow-publish` was passed.
- The human ran `npm trust` (npm 11.21.3) once per package, after one browser 2FA
  approval with the 5-minute skip. A granular token that bypasses 2FA gets a 403 from
  `npm trust` (step 1).

### Red runs (Task 7)

Each plant was pushed alone as `test(ci): plant — …, to be dropped`, its runs read, then
dropped (`git reset --hard HEAD~1`, `git push --force-with-lease`). The launcher and
script plants reach `npm-check-alpha1` too (its tarballs are rebuilt with the branch's
launcher and scripts), so one push shows both workflows' rows: eleven plants in seven
pushes.

| # | Check made red | Plant | Runs | Seen |
|---|---|---|---|---|
| 1 | npm-check / npm-check-alpha1 `npx --version` | launcher prints `vinex 0.0.0` under npx | Release 49053413277, npm alpha.1 49053413306 | 12 jobs red at `npx --version` only; log `vinex 0.0.0` then `npm-check: npx vinex@0.1.0-alpha.1 --version: expected exactly "vinex 0.1.0-alpha.1", exit 0` |
| 2 | npm-check / npm-check-alpha1 `npx eval` | launcher writes a space to stdout before running `eval` | Release 49053906061, npm alpha.1 49053906128 | 12 jobs red at `npx eval` only; log ` 2` then `npm-check: npx vinex@0.1.0-alpha.1 eval "1 + 1": expected exactly "2", an empty stderr, exit 0` |
| 3 | npm-check MCP smoke | `mcp-smoke.py` expects a tool named `vinex_nosuch` | Release 49054495676 (npm alpha.1 49054495655 green: no smoke step there) | 6 jobs red at `MCP smoke through npx` only; log `mcp-smoke: tools/list: no tool named vinex_eval (tools: ['vinex_eval'])` (the plant changed the condition, not the message), then `npm-check: the MCP smoke check failed` |
| 4 | npm-check / npm-check-alpha1 `npm install -g` | `vinex`'s `bin` renamed `vinex-plant` (removing it would also break every npx step: npx runs a package's only bin, whatever its name) | Release 49055351575, npm alpha.1 49055351713 | 12 jobs red at `npm install -g` only; log `…/global/bin/vinex: not found` (exit 127), then `npm-check: the installed vinex --version: expected exactly "vinex 0.1.0-alpha.1", exit 0` |
| 5 | npm-check / npm-check-alpha1 `npm install --omit=optional` | the expected hint changed by a word (`its cache` → `the cache`) | Release 49055941256, npm alpha.1 49055941257 | 12 jobs red at `npm install --omit=optional` only; the launcher's real lines in the log, then `npm-check: npx vinex --version without @vinexhq/vinex-<key>: expected exit 2, an empty stdout and exactly the launcher's two lines on stderr` |
| 6 | Verdaccio missing (`start`, both workflows) | `npm ci` of `packaging/verdaccio` skipped | Release 49056578708, npm alpha.1 49056578624 | 12 jobs red at `Start the registry…` (both workflows); the later steps skipped; log `Error: Cannot find module '…/verdaccio/node_modules/verdaccio/bin/verdaccio'`, then `npm-check: Verdaccio is not answering on http://127.0.0.1:4873/ after 30 s` |
| 7 | npm-pack-alpha1 | `gh attestation verify` given `--signer-workflow vinexhq/vinex/.github/workflows/plant.yml` | npm alpha.1 49057233809 (Release 49057233764 green: the first form doesn't attest) | `npm-pack-alpha1` red at `Build alpha.1's packages from its release`, `npm-check-alpha1` skipped; log `Error: verifying with issuer "sigstore.dev"` / `npm-packages: the attestation of vinex-aarch64-apple-darwin.tar.gz does not verify`, one pair per archive |

`verify-assets.sh` with the tarballs runs only in `publish.yml` at a human gate: its red
is `verify_assets_names_a_missing_npm_tarball`, seen failing in Task 4 (`unexpected
asset` for the other six before the list gained them).

### Deviations from this plan

- **PR title** "M5: agents (MCP)", as the coordinator asked (the plan: "feat: M5 —
  agents (MCP)").
- `npm_publish_gives_up_without_publishing_vinex` times the publish run (not the fixture
  build, about 1 s of `npm-packages.sh`) and allows 5 s, not 1 s: 1 s flaked at 1.02 s
  under the whole suite. 5 s still fails a script that ignores
  `NPM_PUBLISH_INTERVAL_S` (20 s).
- `npm_publish_treats_an_e404_as_not_published` expects all seven published, exit 0
  (the stub answers E404 only for what it hasn't stored).
- Plants: the `--version` plant fires only under npx (`npm_command=exec`), so `install
  -g`'s own `vinex --version` stays green; the `install -g` plant renames the `bin`
  (`vinex-plant`) instead of removing it, since npx needs a bin and every npx step would
  go red too.
- In both workflows each check step runs when `start` passed (`if: !cancelled() &&
  steps.start.outcome == 'success'`), so one failing step doesn't hide the next.
- `draft-release` also `needs: npm-check`: a release run drafts nothing whose npm
  tarballs failed their checks.
- `npm-pack-alpha1` has `attestations: read` (as `publish.yml`'s `verify-attestations`).
- `npm-publish.sh` reads the seven tarballs once with Python's `tarfile` (integrity,
  name, version), not `tar` per call: it needs npm and python3 only.
- The local run used a hand-built host archive (no `dist` here), as described above.
- User-visible, from the phase 1 fixes (already reported): a `HOME` (or `USERPROFILE`)
  that isn't a directory is refused with a message.

### Review fixes

The review (`reviews/m5-agents-mcp/phase-02-npm.md`: 0 blockers, 5 should-fix, 5 nits)
was answered in `b2d8786..66981bc`:

| Commit | Finding |
|---|---|
| `0d50ca4` fix(npm): a missing-package hint that works on npm 10, 11 and 12 | S1 |
| `54e2252` fix(npm): alpha.1's package says its MCP server arrives in alpha.2 | S2 |
| `bd811b5` fix(npm): npm-publish.sh gives npm absolute tarball paths | S4 |
| `42a8e33` fix(npm): npm-publish.sh checks the name vinex is free or ours first | S5 |
| `bafef1f` fix(npm): npm-publish.sh checks every tarball's name before any npm call | N2 |
| `e2ac192` fix(npm): the launcher doesn't raise SIGUSR1 on itself | N1 |
| `f08b548` fix(mcp): the home refusal's hint works for a user without a home | N5 |
| `66981bc` feat(npm): alpha.1's tarball integrities, committed for H2 | S3 |

N3 and N4 are recorded, not fixed (Resolution in the review file; N4 is carried to
phase 6's task 2).

**Gate.** Each commit gated at commit (`<gate> && git commit -s`); then
`git rebase --exec <gate> b2d8786` over `0d50ca4..f08b548`: PASS on all seven (834, 835,
836, 838, 839, 840, 840 tests). `66981bc` gated at commit: PASS, 841. The first gate of
`0d50ca4` failed once on `calc_keeps_acls_and_extended_attributes` (macOS showed the ACL
entry's UUID instead of `user:nobody`, an environment hiccup: the test passed on the
re-run and in every gate since, and the commit doesn't touch that code). **Tests at the
tip: 841.** Every new test seen failing first: `npm_launcher_names_the_missing_package`,
`npm_packages_says_alpha1_has_no_mcp_server`,
`npm_publish_passes_npm_an_absolute_tarball_path`,
`npm_publish_refuses_a_vinex_owned_by_someone_else`,
`npm_publish_goes_on_when_vinex_is_ours`,
`npm_publish_refuses_a_misnamed_tarball_before_any_publish`,
`npm_launcher_exits_at_once_after_sigusr1`, `alpha1_integrities_are_committed_for_h2`. `shellcheck` clean on the changed scripts; `actionlint` on both
workflows.

**S1, the hint, tried for real.** Local Verdaccio 7.2.0 on macOS arm64, Node 24.24.0
(SHASUMS-checked download: npm 12 needs Node ≥ 24.15), scratch `HOME`, npm config and
cache, alpha.1's seven tarballs published to it. For npm 10.9.11, 11.5.2, 11.21.3 and
12.2.3: `npx -y vinex@0.1.0-alpha.1 --version` with `npm_config_omit=optional` → exit 2,
the launcher's two lines; again → exit 2 (npx reuses the broken install in `_npx`);
`rm -rf "$(npm config get cache)/_npx"` and again without `omit` → `vinex
0.1.0-alpha.1`, exit 0. The same with the default cache (`~/.npm`) on 10.9.11 and
12.2.3. The review's `npm cache npx rm` exits 1 on all four. npm 12 also prints `npm
notice run npx …` on stderr (not npm 11, the runners'). Verdaccio stopped, its storage
deleted, nothing on port 4873 afterwards.

In CI, the new step `npx-recovery` (`npm-check.sh npx-recovery`, in both `npm-check`
and `npm-check-alpha1`, "npx recovery, the launcher's hint on npm 10, 11 and 12") does
the same on each runner with the runner's npm 11, npm 10.9.11 and npm 12.2.3 (each
installed from npmjs into the work directory with its own cache; on Windows the cache
path from `npm config get cache` goes through `cygpath -u`). Green on all six runners
(Linux, macOS, Windows; x64 and arm64) in npm alpha.1 run
[49062639914](https://github.com/vinexhq/vinex/actions/runs/49062639914).

**S5 against Verdaccio.** `npm view vinex name` on the empty registry failed with
`E404` (the case the script reads as "not on the registry yet"); with the seven
published, `npm-publish.sh` run with the relative `<dir>` `npm` (S4) printed
`vinex exists; ci is one of its owners` and seven `skip` lines.

**N1 under real node 24.24.0:** the launcher's exit for a child killed by TERM 143,
INT 130, HUP 129, SEGV 139, USR1 158 (no inspector), USR2 159, PIPE 141.

**Red run (the new CI step).** Plant `920e330` ("test(ci): plant — npx-recovery step, to
be dropped"): `npm-check.sh` deletes `$cache/_cacache` instead of `$cache/_npx`.
npm alpha.1 run 49063250038: the six `npm-check-alpha1` jobs red at "npx recovery…"
only, log `npm-check: npx after deleting /d/a/_temp/vinex-npm-check/work-npx-recovery/cache-runner/_npx: expected exactly "vinex 0.1.0-alpha.1", exit 0`
(windows-11-arm); Release run 49063250080: the six `npm-check` jobs red at the same
step only, log `npm-check: npx after deleting /home/runner/work/_temp/vinex-npm-check/work-npx-recovery/cache-runner/_npx: expected exactly "vinex 0.1.0-alpha.1", exit 0`
(ubuntu-22.04); the run was then cancelled by the drop's push (`perf` on Windows and
`draft-release` were still pending). The plant run's artifact was deleted. Dropped (`git reset --hard HEAD~1`,
`git push --force-with-lease`).

**CI after the fixes.** The tip `66981bc` after the drop, green: Release
[49063719405](https://github.com/vinexhq/vinex/actions/runs/49063719405) (`npm-check` ×6
with the new `npx-recovery` step), npm alpha.1
[49063719401](https://github.com/vinexhq/vinex/actions/runs/49063719401), CI
[49063719394](https://github.com/vinexhq/vinex/actions/runs/49063719394) (with `fuzz`),
Dependencies 49063719395: 42 checks pass, `draft-release` and `release-check` skipped.
Its `npm-v0.1.0-alpha.1` artifact's `integrities.txt` equals
`packaging/npm/alpha1-integrities.txt` byte for byte (`npm pack` reproducible again);
the artifact was then deleted, leaving 16654741401. `git log origin/main..` holds no
plant commit.

**Deviations (this round).**
- User-visible: the launcher's hint (S1), now
  `npm install vinex@<version> --include=optional; with npx, delete the _npx directory in npm's cache (the directory `npm config get cache` prints), then run the npx command again`.
- User-visible: alpha.1's npm description and README say the MCP server arrives in
  0.1.0-alpha.2 (S2; what D9 asked for, which the first build missed).
- User-visible: the HOME refusal's hint, "set HOME to an existing directory: your home
  directory, or any directory for a user without one" (N5; SPEC §15.1).
- `npm-publish.sh` gained the S5 preflight (`npm view vinex name`, `npm whoami`,
  `npm owner ls vinex`), so it now needs a logged-in npm when `vinex` exists.
- A new CI step, `npx-recovery`, in both workflows (installs npm 10 and 12 from npmjs).
- The H2 artifact is run 49062639914's, not 49052102083's; its list is committed as
  `packaging/npm/alpha1-integrities.txt`.
