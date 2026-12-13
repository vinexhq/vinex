# Phase 2: npm — seven packages, a launcher, a publish order that can't break installs

- **Reviewer:** fresh adversarial reviewer agent (Claude Opus 5.5), not the author
- **Commits:** 74060af..b2d8786 (base 12e0109)
- **Date:** 2026-12-13

## Changes
- packaging/npm/vinex.js (new)
- packaging/verdaccio/config.yaml, package.json, package-lock.json (new)
- scripts/npm-packages.sh, npm-publish.sh, npm-check.sh, mcp-smoke.py (new)
- scripts/draft-release.sh, scripts/verify-assets.sh (modified: 18 → 25 files)
- .github/workflows/release.yml (modified: `global` packs, `npm-check`, `draft-release`)
- .github/workflows/npm-alpha1.yml (new)
- tests/scripts.rs (modified), CLAUDE.md (layout row)
- src/mcp.rs, src/root.rs (phase 1 test fixes: the 1 s bound, `display_path`)
- plans/m5-agents-mcp/phase-02-npm.md (Handover)

## Gates
- Author's Handover: `git rebase --exec` gate PASS on every code commit (811 → 833 tests;
  `76bfcda` and `2737a3a` gated at commit), shellcheck and actionlint clean, the local
  Verdaccio run, the green CI runs 49052102091 / 49052102083 and the tip's
  49057854608 / 49057854561, and seven plant pushes (not re-run by the reviewer).
- The reviewer ran only targeted things: one debug build; the H2 artifact downloaded and
  taken apart; its binaries and licence files compared with the published alpha.1 archives;
  the staged launcher run under real `node` (paths with spaces and unicode, exit codes,
  stdin, six signals, EACCES and ENOENT); `npm-publish.sh` against its own stub registry
  (swapped tarballs, an extra tarball, a CRLF `--expect`, a refused `vinex`); real npm
  11.5.2, 11.21.3, 12.2.3 and 10.9.2 for `npm cache npx rm` and `npm trust github --help`;
  npm 11's `npm-package-arg` and a `npm publish --dry-run` against a dead registry for the
  tarball spec; read-only `npm view` and registry lookups for the names; `gh run view` /
  `gh api` for the red runs and the artifacts. No Verdaccio was started. The scratch state
  was deleted afterwards.

## Checklist
- [x] Delivers what the phase file asks for (seven packages, launcher, publish order,
      25 assets, `npm-check` ×6, `npm-pack-alpha1`, `npm-check-alpha1` ×6, draft PR)
- [~] TDD compliance — the Handover says some scripts came before their tests and were
      shown red by a mutation instead. tdd.md asks for the failing test first. Each test
      was still seen failing, so no finding is raised.
- [x] Matches the plan's package shapes: checked on the H2 artifact itself. Each
      platform package holds exactly six files, `bin/vinex` is 755, and `os`/`cpu` match
      the table. No package has `bin`, `scripts` or `libc`. `optionalDependencies` are
      exact (`0.1.0-alpha.1`, no range). `repository`, `license` and `homepage` are on all
      seven. The binaries and licence files are byte-identical to the published
      `v0.1.0-alpha.1` archives, all six.
- [ ] Edge cases: a relative `<dir>` (S4); the hint's commands on real npm versions (S1)
- [x] Errors: the launcher's two lines, exit 2 and an empty stdout, as specified. The
      hint's content is wrong (S1).
- [x] No unbounded walks: the scripts handle seven fixed packages and six archives

What held up under attack:
- **Launcher.** A path with spaces and `ü` works. Exit codes pass through (check → 1,
  usage → 2) and so does stdin (`eval -`). `eval` writes exactly `2\n` to stdout.
- **Launcher signals.** Under the real node binary, TERM/INT/HUP/KILL/SEGV in the child
  give 143/130/129/137/139. Under the author's Volta shim they all give 1; that is the
  shim, not the launcher.
- **Launcher failures.** EACCES gives `cannot run …`, exit 2. ENOENT gives the "missing"
  lines.
- **Platform mapping.** Rosetta (x64 node) and Windows on arm64 running x64 node both map
  to the x64 package. npm resolves the optional dependency from the same `process.arch`,
  so the launcher and npm agree.
- **musl.** No `libc` field is correct: the Linux binaries are static musl builds.
- **`npm-publish.sh`.** `--expect` refuses, with no npm call:
  - an altered integrity;
  - a swapped pair (linux-x64 ↔ linux-arm64);
  - an extra `npm-vinex-extra.tgz`;
  - a CRLF file (it fails closed).
- **Partial runs.** A re-run after a partial publish skips what is already there. A
  failure of `npm view` other than E404 stops the run. Nothing logs a token.
- **Missing versions.** npm 11 answers E404 ("No match found for version") for a missing
  version of an existing package, not an empty output. The script handles both.
- **CI pins and permissions.**
  - Verdaccio is pinned whole: 7.2.0 is `latest`. The lock holds 251 packages, all from
    registry.npmjs.org with integrities and no install scripts.
  - The setup-node SHA equals tag v7.2.0.
  - Permissions are least-privilege: `{}` at the top; `contents: read` (plus
    `attestations: read` for the pack job). No secrets.
  - A fork PR gets a read-only token. Its artifacts land in other run IDs, which H2 pins.
- **Red runs.** The red runs were spot-checked with `gh run view`. Each failed only its
  intended step, on all six runners, in both workflows where applicable. None of the
  planned-plant deviations weakens a check: `install -g` is independently exact on
  `vinex <v>\n`.
- **Deviations.** The loosened bounds still catch what they are for: 1 s against a
  quadratic reader over 50,000 keys, and 5 s against a script that ignores the interval
  (20 s).
- **H2 artifact.** Run 49052102083, attempt 1, head `2737a3a`, before every plant:
  - its integrities equal the Handover's;
  - its launcher equals `packaging/npm/vinex.js` with only the version substituted;
  - it expires on 2027-03-13.

## Findings

### S1 — should-fix: the "missing package" hint's npx command fails on every npm version
- **Where:** packaging/npm/vinex.js:36 (and design §1.5's wording, pinned by
  `npm-check.sh omit-optional`); baked into the H2 artifact's `npm-vinex.tgz`.
- **Scenario:** the hint gives two fixes. Both were tried:
  - `npm cache npx rm`:
    - npm 11.5.2 and 11.21.3 (Node 24's) and 12.2.3: `npm error code EUSAGE` /
      `Please use --force to remove entire npx cache`, exit 1.
    - npm 10.9.2 (bundled with Node 18/20/22): `npm cache` has no `npx` subcommand
      (usage error).
  - "delete ~/.npm/_npx": on Windows npx's cache is `%LocalAppData%\npm-cache\_npx`.
  - So on Windows with npm 10 neither fix works.
  - These are exactly the users the hint exists for: a cached broken npx install, which
    the POC showed keeps failing.
- **Expected:** commands that work as written: `npm cache npx rm --force` (npm ≥ 11),
  or "delete the `_npx` directory in npm's cache (`npm config get cache`)", which works on
  every version and OS.
- **Fix:** reword the hint in the design §1.5, the launcher and `npm-check.sh`. It is
  user-visible, so it needs the human's sign-off. alpha.1's artifact keeps the old text
  unless it is rebuilt (see S2).

### S2 — should-fix: alpha.1's npm package claims an MCP server that alpha.1 doesn't have
- **Where:** scripts/npm-packages.sh:201 (`description`) and :221 (README), as published
  in the H2 artifact's `npm-vinex.tgz`; design D9 says "alpha.1's npm packages have no
  MCP command (README says alpha.2)", and the phase file says "the README points at
  alpha.2".
- **Scenario:** at H2, `vinex@0.1.0-alpha.1` is published with this text:
  - The description says "a CLI and MCP server for agents".
  - The README says "and an MCP server for agents".
  - Nothing mentions alpha.2.
  - `npx -y vinex@0.1.0-alpha.1 mcp --root .` fails: alpha.1 has no `mcp` command.
  - A version's tarball and README can't be changed after publishing.
  - npmjs.com shows the README of the `latest` dist-tag. If the first `--tag alpha`
    publish also sets `latest` (U4, likely), alpha.1's text stays the package page
    until 0.1.0, because alpha.2–rc publish under `alpha`/`next`.
- **Expected:** what D9 promised: alpha.1's README (and description) say the MCP server
  arrives in alpha.2.
- **Fix:**
  - A version-conditional sentence in `npm-packages.sh`'s README/description for a
    version without `mcp` (or a `--release`-form README).
  - Then rebuild the H2 artifact: re-run `npm-pack-alpha1` on the pushed fix,
    `npm-check-alpha1` green, new integrities in the Handover.
  - Or the human explicitly accepts the text before H2.
  - Fixing this together with S1 costs one rebuild.

### S3 — should-fix: H2's `--expect` checks the artifact against itself; same-named plant artifacts would pass
- **Where:** phase-02-npm.md, H2 steps 2, 4 and 5; design §16 H2.
- **Scenario:**
  - Step 5 runs `--expect out/integrities.txt`, where `out/integrities.txt` comes from
    the same download as the tarballs. Any artifact named `npm-v0.1.0-alpha.1` is
    therefore self-consistent and passes.
  - Five other runs hold an unexpired artifact of that exact name until 2027-03-13:
    49053413306, 49053906128, 49055351713, 49055941257 and 49057854561.
  - Run 49053413306 is plant 1. Its `npm-vinex.tgz` differs from the clean one
    (`sha512-R2z+…k4w==` vs `sha512-bUnK…neQ==`). Its launcher prints `vinex 0.0.0`
    under npx.
  - A slip in the run ID at step 2 (for example, taking a run from the PR's checks list)
    therefore passes step 5. Only step 4, a by-eye comparison of seven 88-character
    base64 strings, stands between that and a permanent `vinex@0.1.0-alpha.1` with a
    planted launcher.
- **Expected:** the anchor is the Handover's text, checked mechanically.
- **Fix:**
  - Step 4 becomes: save the Handover's block to `expected.txt`, then
    `diff expected.txt out/integrities.txt`.
  - Step 5 passes `--expect expected.txt`.
  - Optionally, delete the plant runs' `npm-v0.1.0-alpha.1` artifacts
    (`gh api -X DELETE repos/vinexhq/vinex/actions/artifacts/<id>`) so that only the
    clean one remains.

### S4 — should-fix: a relative `<dir>` with one slash makes `npm publish` fetch from GitHub
- **Where:** scripts/npm-publish.sh:54 and :179 (`npm publish "$dir/$file"`).
- **Scenario:**
  - `sh scripts/npm-publish.sh out 0.1.0-alpha.1 alpha` (H2 writes `out/`; typing `out`
    is a one-character slip) runs `npm publish out/npm-vinex-darwin-arm64.tgz`.
  - npm's `npm-package-arg` (npm 11.5.2) parses `out/npm-vinex.tgz` as `type: git`, i.e.
    `github.com:out/npm-vinex.tgz`.
  - `npm publish out/npm-vinex.tgz --dry-run` ran
    `git ls-remote ssh://git@github.com/out/npm-vinex.tgz.git` (`Repository not found`).
    With `out//npm-vinex.tgz` (the documented `out/`) it took the local file.
  - So with a relative directory, npm publishes whatever the GitHub repository
    `<dir>/npm-vinex-<key>.tgz` holds, under the human's credentials. Whoever owns the
    GitHub user `out` (or `dist`, `tmp`, …) controls that repository.
  - `--expect` only hashes the local files. `wait_for` would report "another tarball"
    only after the foreign package is permanently published.
  - The tests pass absolute paths only, so they can't see it.
- **Expected:** `npm publish` always gets a file spec.
- **Fix:**
  - Make `dir` absolute at the start (`dir=$(CDPATH='' cd -- "$dir" && pwd)`), or
    prefix `./`.
  - Add a test that runs the script with a relative `<dir>` and asserts that the stub's
    `publish` argument starts with `/`.

### S5 — should-fix: nothing checks that the unscoped `vinex` is still publishable before six versions are burnt
- **Where:** scripts/npm-publish.sh:214–222; H2 steps 1–5.
- **Scenario:**
  - Someone publishes any version of `vinex` before H2 (the name was free on
    2026-12-13: registry 404).
  - At H2, `npm view vinex@0.1.0-alpha.1` gives E404 (or empty), so the run is read as
    "not published".
  - The six `@vinexhq/vinex-*@0.1.0-alpha.1` publish (with 2FA prompts) and become
    fetchable.
  - Then `npm publish npm-vinex.tgz` fails with E403. Reproduced with a stub that refuses
    `vinex`: six `published` lines, then
    `npm-publish: npm publish of vinex@0.1.0-alpha.1 failed`, exit 1.
  - The six versions are burnt, nothing points to them, and the design's layout (D8,
    unscoped `vinex`) is gone. H2 has no step for this.
- **Expected:** H2 stops before the first publish when `vinex` exists and isn't the
  human's.
- **Fix:** add an H2 step before step 5:
  - `npm view vinex name` must fail with E404;
  - otherwise `npm owner ls vinex` must list the human;
  - otherwise stop and come back to the design.

  Alternatively, a preflight in `npm-publish.sh` that refuses when `vinex` exists and
  `npm owner ls vinex` doesn't include `npm whoami`.

### N1 — nit: a child killed by SIGUSR1 opens Node's inspector for a second
- **Where:** packaging/npm/vinex.js:62.
- **Scenario:**
  - The binary exits by SIGUSR1, for example after `kill -USR1 <vinex pid>`.
  - `process.kill(process.pid, "SIGUSR1")` makes Node start its inspector. stderr shows
    `Debugger listening on ws://127.0.0.1:9229/…`.
  - The inspector stays open for the 1 s fallback, after which the exit code is 158.
  - Any local process can attach without credentials in that window.
- **Fix:** re-raise only the signals whose default Node action is to terminate (TERM,
  INT, HUP, QUIT, KILL, SEGV, ABRT, …). For the rest, exit `128 + n` at once.

### N2 — nit: a misnamed platform tarball is found only after the earlier ones are published
- **Where:** scripts/npm-publish.sh:218 (the name check sits in the publish loop, not in
  the up-front loop at :116).
- **Scenario:** without `--expect`, with `npm-vinex-linux-x64.tgz` and
  `npm-vinex-linux-arm64.tgz` swapped:
  - the run publishes darwin-arm64 and darwin-x64;
  - it then stops with `npm-vinex-linux-x64.tgz is not @vinexhq/vinex-linux-x64`.

  The version check is done for all seven before any npm call; the name check could be
  too.
- **Fix:** check `info "$file" 3` for all seven in the loop at :116.

### N3 — nit: `--release` doesn't pin the attestation to the tag's commit
- **Where:** scripts/npm-packages.sh:134–135.
- **Scenario:**
  - The archives are verified with `--source-ref refs/heads/main` only.
    `verify-assets.sh` also passes `--source-digest <tag's commit>`.
  - So an archive of the same version, attested by another `release.yml` dispatch on
    main (for example an abandoned draft re-dispatched), passes the attestation check.
  - `sha256.sum`, downloaded from the same release, isn't attestation-checked.
  - `npm-check-alpha1`'s `--version` would still catch a different version, but not a
    different build of the same version.
- **Fix:** resolve the tag's commit (`gh api repos/…/git/ref/tags/<tag>`) and pass
  `--source-digest`, as `verify-assets.sh` does.

### N4 — nit: the release's npm tarballs aren't bound to their names by a recorded digest
- **Where:** scripts/verify-assets.sh (its header says an attestation binds no name, so
  the archives are bound through `sha256.sum`).
- **Scenario:**
  - The release's `npm-vinex-linux-x64.tgz` and `npm-vinex-linux-arm64.tgz` are swapped,
    e.g. by a re-upload.
  - Both are attested by `release.yml` from the tag's commit, and neither is in
    `sha256.sum` or has a `.sha256` file.
  - So `verify-assets.sh` passes, and case 27's "each under the name its digest was
    recorded under" doesn't hold for 7 of the 25.
  - `npm-publish.sh`'s name check catches the swap later, after the platform packages
    before it are published (N2).
- **Fix:** check each `npm-*.tgz`'s `package/package.json` name against its asset name
  in `verify-assets.sh`. Alternatively, record the seven digests in a file the release
  attests.

### N5 — nit: the HOME refusal (phase 1's user-visible deviation) for a user without a home
- **Where:** src/root.rs:344–358.
- **Scenario:**
  - `HOME=/nonexistent vinex mcp --root /srv/p` gives
    `error[path]: cannot check the root against the home directory: HOME is /nonexistent, not a directory`,
    exit 2. That is Debian's `nobody`, e.g. `docker run -u nobody … vinex mcp --root /w`.
  - With HOME unset, the server falls back to the OS home and serves.
  - The refusal is defensible: there is no home to protect, but the real one is unknown.
    The hint "set HOME to your home directory" leaves a homeless service user no right
    answer, though any directory works.
  - The npx route fails earlier anyway (npm needs `~/.npm`), so phase 2 isn't affected.
- **Fix:** none required. Consider the hint "set HOME to an existing directory (your
  home directory)".

## Is the H2 artifact safe to publish as is?

Its content is correct:
- run 49052102083 is the pre-plant build;
- the seven integrities equal the Handover's;
- all six binaries and the licence and notices files are byte-identical to the attested
  `v0.1.0-alpha.1` archives;
- the launcher carries no plant;
- the `package.json` fields are as specified.

It also permanently carries S1's broken hint and S2's MCP claim. Fixing either means
rebuilding the artifact (new integrities, `npm-check-alpha1` green again), or the human
accepting the text. S3, S4 and S5 are about the procedure and the script, not the
artifact, and should be fixed before H2 whichever way that goes.

**CHANGES REQUESTED** (0 blockers, 5 should-fix, 5 nits).

## Resolution

Fix range `b2d8786..` (each fix commit gated, then `git rebase --exec` over the fixes;
evidence in the phase file's Handover, "Review fixes").

- **S1 — fixed, `0d50ca4`.** The hint is now
  `npm install vinex@<version> --include=optional; with npx, delete the _npx directory in npm's cache (the directory `npm config get cache` prints), then run the npx command again`.
  It names no command that differs between npm versions or platforms: `npm config get
  cache` exists on npm 10, 11 and 12 and prints the real cache on Windows too. Tried for
  real against a local Verdaccio 7.2.0 (macOS arm64, Node 24.24.0, scratch `HOME`, npm
  config and cache) with npm 10.9.11, 11.5.2, 11.21.3 and 12.2.3: npx with
  `omit=optional` exits 2, npx again still exits 2 (the cached broken install), deleting
  `_npx` in `npm config get cache`'s directory makes the next npx print
  `vinex 0.1.0-alpha.1`; also with the default cache (`~/.npm`) on 10.9.11 and 12.2.3.
  The old `npm cache npx rm` exits 1 on every one of them. The same sequence is a new CI
  step, `npx-recovery` (`npm-check.sh`; "npx recovery, the launcher's hint on npm 10, 11
  and 12" in both `npm-check` and `npm-check-alpha1`), which installs npm 10.9.11 and
  12.2.3 beside the runner's npm 11 and runs the three npx calls on each: green on all
  six runners (Linux, macOS and Windows, x64 and arm64) in run 49062639914; seen red
  with the deletion pointed at the wrong directory (run 49063250038; the Release run in
  the Handover). `npm-check`'s pinned text, design §1.5 (with a note on why) and the risk
  row follow; SPEC doesn't quote the hint. User-visible deviation, reported.
- **S2 — fixed, `54e2252`.** For `0.1.0-alpha.1` only, `vinex`'s description is
  "Plain-text, reactive calculations with exact arithmetic, units and currencies; a CLI;
  its MCP server arrives in 0.1.0-alpha.2" and its README says "This version has no MCP
  server: `vinex mcp` arrives in 0.1.0-alpha.2." (test
  `npm_packages_says_alpha1_has_no_mcp_server`). Other versions keep the MCP text. The
  H2 artifact was rebuilt from the clean commit `f08b548`: run **49062639914**,
  `npm-check-alpha1` green on six runners; its `npm-vinex.tgz` carries the new hint and
  text (checked in the download).
- **S3 — fixed, `66981bc`.** The integrities are committed as
  `packaging/npm/alpha1-integrities.txt` (run 49062639914's `integrities.txt`, checked
  against the downloaded files); `alpha1_integrities_are_committed_for_h2` checks its
  seven names and integrity form. H2 now diffs the download against it and passes it to
  `--expect`. Every other `npm-v0.1.0-alpha.1` artifact (eleven plant and superseded
  runs, including the old clean 16649796888, and this round's plant run) was deleted
  with `gh api -X DELETE …/actions/artifacts/<id>`; 16654741401 (run 49062639914) is the
  only one left.
- **S4 — fixed, `bd811b5`.** `npm-publish.sh` makes `<dir>` absolute
  (`CDPATH='' cd -- "$dir" && pwd`) before any npm call
  (`npm_publish_passes_npm_an_absolute_tarball_path`, `out` without the slash; seen red
  before the fix: npm was given `out/npm-vinex-….tgz`). Against Verdaccio, `npm` as `<dir>` worked.
- **S5 — fixed, `42a8e33`.** Before the first `npm view` of a platform package:
  `npm view vinex name`; `E404` → "vinex is not on the registry yet"; `vinex` →
  `npm whoami` must be among `npm owner ls vinex`, else exit 1 "the package vinex exists
  and <me> is not one of its owners (<owners>); nothing was published"; any other answer
  → exit 1. Tests `npm_publish_refuses_a_vinex_owned_by_someone_else` (no publish call
  made) and `npm_publish_goes_on_when_vinex_is_ours`. Checked against Verdaccio (E404,
  then "vinex exists; ci is one of its owners"). H2 step 5 checks it by hand too.
- **N1 — fixed, `e2ac192`.** The launcher re-raises only the signals whose default ends
  Node; for any other (SIGUSR1, SIGPIPE, …) it exits `128 + n` at once
  (`npm_launcher_exits_at_once_after_sigusr1`). Real node 24.24: TERM 143, INT 130,
  HUP 129, SEGV 139, USR1 158, USR2 159, PIPE 141.
- **N2 — fixed, `bafef1f`.** All seven names are checked in the first loop, before any
  npm call (`npm_publish_refuses_a_misnamed_tarball_before_any_publish`).
- **N3 — not fixed, recorded.** `--release` serves alpha.1 only, and `release.yml` was
  dispatched once for it (run 49009019876, `main` at `477a053`, which is the tag's
  commit), so no other attested build of that version exists to be substituted. The
  H2 tarballs are pinned by the committed integrities anyway. The job is removed after
  H2 (phase 6).
- **N4 — not fixed here, carried to phase 6.** With N2, a swapped release tarball can't
  publish anything (`npm-publish.sh` refuses before any npm call). The name binding in
  `verify-assets.sh` is added to phase 6's task 2 (`publish.yml` work), with its test
  `verify_assets_fails_when_npm_tarballs_are_swapped`.
- **N5 — fixed, `f08b548`.** The hint is "set HOME to an existing directory: your home
  directory, or any directory for a user without one" (`USERPROFILE` on Windows);
  SPEC §15.1 says so. User-visible, reported.
