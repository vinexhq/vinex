# Design review: M5, Agents (MCP)

- **Reviewer:** a fresh adversarial reviewer agent (Claude Opus 5.5), not the author
- **Commit:** `b7e7ffa` (`plans/m5-agents-mcp.md`, draft 1)
- **Date:** 2026-12-12

## Changes
- plans/m5-agents-mcp.md (added)

## Gates
- [x] Not applicable. This is a design doc and nothing is built.

## Material read
- `plans/m5-agents-mcp.md` in full; `plans/roadmap-0.1.md` §2, §3, §6, §7, M5, §9, §10,
  §11 (D3, D5), §13, §14
- SPEC §12.1, §14 (intro, §14.1, §14.3, §14.4, §14.6), §15
- `.claude/rules/design-and-planning.md`, `phases.md`, `policies.md`, `workflow.md`,
  `tdd.md`; `.claude/templates/adversarial-review.md`
- `src/files.rs` (`load`, `save`, `check_writable`, `same_file`), `src/limits.rs`,
  `src/main.rs` (`cmd_check`, the command list), `Cargo.toml`, `.github/workflows/ci.yml`
  (fuzz job), `publish.yml`, `release.yml` (triggers, environments)

## What was verified, and how
Scratch work was in `/tmp/m5rev-*`, removed afterwards. Nothing was pushed or published,
and no registry was logged into.

- **MCP schemas.** Downloaded `schema/{2025-06-18,2025-11-25,2026-07-28}/schema.json` from
  `modelcontextprotocol/modelcontextprotocol@main` and read the definitions the design
  relies on. Also read the 2026-07-28 changelog, `basic/index`, `basic/versioning`,
  `basic/transports/stdio`, `basic/patterns/cancellation`, `server/discover` and
  `server/tools`, plus the 2025-11-25 `basic/index`, `lifecycle` and `cancellation`.
  - **These claims hold:**
    - the handshake was removed in 2026-07-28 and `server/discover` is a MUST;
    - `resultType` is required on every result;
    - `ping` was removed;
    - `-32022` carries `data: {supported, requested}`;
    - batching was removed in 2025-06-18;
    - the dual-era wording quoted in §2.1 is accurate;
    - the rule splitting unknown tools (`-32602`) from input-validation errors (`isError`);
    - the `SHOULD also return the serialized JSON in a TextContent block` text;
    - the `ToolAnnotations` fields;
    - the initialize version-negotiation rule (answer with a supported version).
  - **These claims are wrong or missing:** see B1, B2, S1, N1, N2, N4, N5.
- **CLI byte-equality.** Ran the existing debug binary (`target/debug/vinex`, 0.1.0-alpha.1):
  - `eval "29 USD + 7%" --json` prints exactly §1.2's `structuredContent`, exit 1.
  - `set examples/pricing.vx churn=3%/month --get ltv --json` prints exactly §1.2's
    what-if.
  - On a scratch copy, `set … --write --json`, then `get`, then `calc --json` gave the
    shapes case 14 expects.
  - `tests/fixtures/` doesn't exist, so the roadmap amendment in §17 is needed.
- **npm `trust` and Homebrew tap trust:** read `docs.npmjs.com/cli/v11/commands/npm-trust`
  and `docs.brew.sh/Tap-Trust`. See S12.
- **The dev-dependency `serde_json/unbounded_depth`:** a scratch crate with the same
  `Cargo.toml` pattern showed that the **binary** built by `cargo test` keeps serde_json's
  128 limit. Only the library linked into test harnesses loses it (N22).
- **npm name similarity:** `vinex`, `vin-ex`, `vine-x`, `vin.ex`, `vin_ex` and others all
  return 404 on registry.npmjs.org, so npm's typosquat refusal can't block the name.

## Findings

### Blockers

**B1. Errors for an unreadable request carry `"id": null`, which MCP forbids. The design
also validates every line it writes against MCP's schema, so its own acceptance cases
contradict each other.**
- **Where:** §1.2 (batch example), §2.3 table (`-32700`, `-32600` "`id` `null`"), SPEC
  §15.2 error table (proposed), §6 fuzz assertion 2, cases 21 and 22, and §11 ("Every line
  the server writes is validated against MCP's published JSON schema for its revision").
- **What MCP says:** in 2025-11-25 and 2026-07-28, `JSONRPCErrorResponse.id` is optional,
  and when present it is `RequestId` = `["string","integer"]`. `basic/index`:
  `id?: string | number`. "Error responses MUST include the same ID as the request they
  correspond to (except in error cases where the ID could not be read due to a malformed
  request)". Requests "MUST NOT" have a `null` id.
- **Scenario:** case 21 sends `ff fe`. The server answers
  `{"jsonrpc":"2.0","id":null,"error":{"code":-32700,…}}`. Validated against
  `schema-2026-07-28.json`, `id` fails (`null` is neither string nor integer). Case 21
  can't pass both its stated expectation and the schema check.
- The 2025-06-18 schema (also served, D1) is worse: its `JSONRPCError` **requires** `id`,
  so no valid parse-error response exists under that revision (N3).
- **Fix:** omit `id` when it can't be read. Change §1.2, §2.3, SPEC §15.2, the fuzz
  assertion and cases 21 and 22. Say what happens when `id` *is* readable but invalid
  (`1.5`, `null`, `true`): omit it too.

**B2. The proposed SPEC §15.2 contract omits the fields 2026-07-28 requires on
`server/discover` and `tools/list`.**
- **Where:** §1.2 discover result; SPEC §15.2 method table (`server/discover`,
  `tools/list` rows); U2.
- **What MCP says:** 2026-07-28 `DiscoverResult.required` is `["cacheScope",
  "capabilities", "resultType", "supportedVersions", "ttlMs"]`. `ListToolsResult.required`
  is `["cacheScope", "resultType", "tools", "ttlMs"]`. The changelog the design quotes in
  §2.1 says it outright (minor change 5: "Require `ttlMs` and `cacheScope` fields on
  results returned by `server/discover`, `tools/list` …").
- **Scenario:** a modern client sends §1.2's exact `server/discover`. It receives §1.2's
  result, which has no `ttlMs` and no `cacheScope`. A client that validates results
  (MCP: "Clients SHOULD validate") rejects the probe. Per the stdio backward-compatibility
  rules it may then decide vinex is legacy, or simply fail.
- U2 calls this an unknown, and treats the fix as "an internal deviation". It is neither:
  the requirement is published, and the method table is contract item 4 (roadmap §2)
  that the human signs at H1.
- **Fix:**
  - Put `ttlMs` and `cacheScope` (`"public"`: nothing in either result is user-specific)
    into §1.2 and SPEC §15.2, with the values pinned.
  - Close U2 against the schema now.
  - Re-read every 2026 result shape against `schema.json` before sign-off. `tools/call`
    is fine: `CallToolResult` requires only `content` and `resultType`.

### Should-fix

**S1. Era selection is underspecified, and §2.1 contradicts the spec's dual-era rule.**
- **What the design says:** §2.1 says "the only state is the era chosen by `initialize`,
  which changes only result framing".
- **What MCP says:** versioning says a request "carrying modern per-request `_meta` is
  served statelessly according to this revision", whatever came before.
- **Unpinned scenarios:**
  - (a) The first line is `tools/call` with no `_meta` and no prior `initialize`. Is it
    served? With or without `resultType`? Or is it refused?
  - (b) After a legacy `initialize`, a `tools/call` carries 2026 `_meta`. Which framing?
  - (c) `ping` with 2026 `_meta`: `-32601`, or `{}` with `resultType`?
  - (d) `_meta.protocolVersion` that isn't a string.
- The fuzz target will produce all four, so the fuzz assertions can't be written until
  these are pinned.
- **Fix:** add a rule table: the framing chosen per request from (`_meta` present?) ×
  (`initialize` seen?). Put it in SPEC §15.2.

**S2. A notification carrying `tools/call` isn't defined. If it runs, a file can be
written silently.**
- **What the design says:** §2.3 says "A notification never gets a response, even a
  malformed one". It never says whether `tools/call` *without an `id`* is executed.
- **Scenario:** the client sends
  `{"jsonrpc":"2.0","method":"tools/call","params":{"name":"vinex_calc","arguments":{"file":"pricing.vx"}}}`.
  If the dispatcher keys on `method`, `pricing.vx` is rewritten and nobody is told. The
  agent never sees `written`, and no response correlates the write.
- **Fix:** state that only the notifications in the table (`notifications/initialized`,
  `notifications/cancelled`) have effects. Any other method sent without an `id` is
  ignored and never executed. Add it to cases 22 and 23 and to the fuzz assertions (a
  notification changes no file).

**S3. Other wire cases are left open. The design doesn't pin any of these:**
- **Cancellation matching:** does `requestId: "1"` cancel the call with `id: 1`?
  (JSON-RPC ids are typed; say they must not.)
- **Two in-flight calls with the same `id`.** MCP: the client MUST NOT reuse one.
  Which call does a cancel hit, and does the second call run?
- **A repeated `id` key:** `{"id":1,"id":2,…}` is `-32600`, but with which `id` in the
  response? With B1, none.
- **A final line with no `\n` before EOF:** processed or dropped?
- **A JSON-RPC response from the client** (`{"jsonrpc":"2.0","id":5,"result":{}}`): the
  table would answer `-32600` (`method` not text). Replying to a response invites
  ping-pong with a buggy client. JSON-RPC says never reply to one.
- **A string with a lone surrogate** (`"expr":"\ud800"`): valid JSON grammar, but
  serde_json refuses it. The `-32700` that results carries no `id`, so the client hangs
  until its own timeout. The design should say whether the line is read with its `id`
  recovered or answered as unreadable.
- **Fix:** one row each in §2.3 and SPEC §15.2, and each in case 22 or the fuzz
  assertions.

**S4. End of input drops requests that were received, and the design's own smoke test
races with this.**
- **What the design says:** §4.5: "End of input: cancel the running call …, drop the
  queue, exit 0".
- **Scenario 1:** `printf '%s\n' '<initialize>' '<tools/call vinex_eval 1+1>' | vinex mcp --root .`
  `initialize` is answered on the reader thread, then EOF arrives and the call is
  cancelled or dropped. No response, exit 0. Scripted and one-shot use, which agents do
  all the time, silently gets nothing.
- **Scenario 2:** `scripts/mcp-smoke.py` (§8.2) "sends `initialize`, `tools/list`, a
  `vinex_eval` call, closes stdin; expects … `isError: false`". Under §4.5 that expectation
  holds only if the script waits for the response before closing. As written it is a
  race, and the `npm-check` acceptance would flake.
- **Scenario 3:** the running call is blocked in I/O, not in evaluation. Examples: an
  iCloud "optimised storage" (dataless) `.vx` in `~/Documents` being downloaded, or a
  stalled network share.
  - `--timeout` and cancellation are read only in `limits::step`/`check`, so neither can
    stop it.
  - If EOF handling *joins* the worker (to "complete a write in progress"), the server
    never exits, and the client must kill it.
- **Fix:**
  - Pin the EOF rule. Either answer the calls already received, with a bound, or keep
    today's rule and say so in SPEC §15.1 with an example.
  - Make the smoke script wait for each response.
  - Say that EOF exits without waiting for a worker that is blocked anywhere but in
    `files::save`.
  - Document that `--timeout` doesn't interrupt a blocking read.

**S5. The order of the path checks makes the server an oracle for whether any path on the
machine exists.**
- **What the design says:** §4.2 step 3 resolves with `canonicalize` and reports a missing
  file as `cannot read …` *before* step 4's containment check.
- **Scenario:**
  - `{"file":"/Users/alice/.ssh/id_ed25519"}` → "`…` is outside the root" (it exists).
  - `{"file":"/Users/alice/.ssh/id_rsa"}` → "cannot read `…`: No such file or directory"
    (it doesn't).
  - `EACCES` against `ENOENT` leaks permissions the same way.
- The design hides a symlink's target for exactly this reason ("it may be the very thing
  the request is probing for"). The order of the steps undoes that.
- **Fix:**
  - When resolving fails, decide containment on the lexically normalised path (root
    joined with the request, `..` folded).
  - If that is outside, report "outside the root" whatever the error was.
  - Report `cannot read` only for paths whose spelling is inside.
  - Add the missing-outside case to case 10.

**S6. "A filesystem or drive root" has no definition. Read literally it misses roots that
hold every home directory; read as "any mount point" it breaks common setups.**
- **Where:** §4.1, SPEC §15.1, D6.
- **Scenarios:**
  - **WSL:** `--root /mnt/c` is the Windows `C:` drive. It is not `/`, and not an
    ancestor of the Linux `HOME`, so it is served, `C:\Users\alice` included.
  - **macOS:** `--root /System/Volumes/Data` is the data volume's root and holds
    `/System/Volumes/Data/Users/*`. It has a different identity from `/` and isn't on
    `HOME`'s ancestor walk (`/Users/alice`, `/Users`, `/`), so it is served.
  - **Devcontainers and Codespaces:** if "filesystem root" means a mount point, the
    project at `/workspaces/<repo>` is a bind mount and is refused.
- **Fix:** define the test, and settle it as a human decision in D6. One option: refuse
  `/`, drive roots, `\\server\share`, home and its ancestors, and any root holding
  another user's home (a `Users`/`home` child that holds `HOME`'s parent's identity).
  Add the WSL and devcontainer cases to case 2's description.

**S7. `--max-output 4M` makes `vinex_calc` unusable on the large models the roadmap
targets, and the agent has no way around it.**
- **What the design says:** §4.4 says a `calc` whose change list exceeds the limit
  "writes nothing; the hint says how to proceed".
- **Scenario:** a 100,000-row table with a computed column (the roadmap §3 workload).
  - Run `vinex_set` `{"assignments":{"churn":"3%/month"},"write":true}`, then
    `vinex_calc` `{"file":"model.vx"}`.
  - Every row's computed cell changes. At about 45 bytes per `{"line","old","new"}`
    entry that is about 4.5 MB of JSON, over 4M, so `resource` and nothing is written.
  - The instructions (§1.4) tell the agent to "run `vinex_calc` after editing a file".
- MCP offers the agent no fix: D5 forbids request-level limits, and `vinex_calc` has no
  argument to leave out `changes`. The only fix is the human restarting the server with a
  flag.
- The CLI has no such limit, so the same model works there and fails over MCP.
- **Fix (one of):**
  - `calc` over MCP returns a capped `changes` (first N plus `changes_omitted`). That is an
    additive field under schema 1, like `cause_omitted`.
  - Exempt `changes` from the output budget.
  - Add a decision row for it. Whichever is chosen, test it on the 100,000-row model.

**S8. `vinex_calc` is declared `destructiveHint: false`, which contradicts MCP's
definition, and the annotations are contract.**
- **What MCP says:** `ToolAnnotations.destructiveHint`: "If false, the tool performs only
  additive updates."
- **What `calc` does:** it replaces `# =>` text, removes annotations (`"removed": true`,
  SPEC §14.3) and overwrites computed cells.
- **Scenario:** a person hand-types `# => 700 USD` as a target next to `ltv`, and
  `vinex_calc` overwrites it. A client that auto-approves non-destructive tools approves
  that without asking.
- **Fix:** `destructiveHint: true` for `vinex_calc`, or justify the `false` against MCP's
  wording in §3.1 and SPEC §15.3.

**S9. The acceptance plan contradicts itself across phases.**
- **Six tools before they exist:**
  - §8.2 `mcp-smoke.py` "expects six tools", and `npm-check` green is phase 2's
    acceptance. But phase 2 has one tool (`vinex_eval`); six exist only after phase 4.
  - Case 6 ("the same six tools") is phase 1's, with no `PENDING` carve-out. Only case 5
    has one.
- **Case 5 needs phase 5's work:**
  - It asserts "instructions equal `vinex agent-instructions`" and "each `inputSchema`
    equal to SPEC §15.3's block".
  - The command and the SPEC §15.3 blocks arrive in phase 5. Yet case 5 is a phase 1
    case, and phase 4 claims "`PENDING` empty".
- **`PENDING` can't be empty in phase 4:** case 27 is in phase 5's acceptance, so phase 4
  can't empty the list.
- **Case 27 against the version bump:**
  - Case 27 (phase 5) requires every README `vinex@<v>` to equal `CARGO_PKG_VERSION`. The
    bump to `0.1.0-alpha.2` happens in phase 6.
  - So in phase 5 the README must say `vinex@0.1.0-alpha.1 mcp …`. Under D9 that npm
    version has no `mcp` command.
- **Case 26 for case 10:** there is no CLI equivalent. `vinex get ../outside.vx x --json`
  *reads the file* (the CLI has no root; `--root` doesn't exist in `src/main.rs`, N13).
  So `structuredContent` can't be byte-equal to it.
- **Fix:** re-derive the `PENDING` schedule per case and per phase, then:
  - give smoke and case 6 a tool count that grows with the phases;
  - move the version bump before the README configs, or exempt case 27 until phase 6;
  - drop case 10 from case 26.

**S10. npm packages have no `repository` field, so the first provenance publish fails at a
human gate, after the GitHub release and crates.io are out.**
- **Where:** §8.1 lists the package fields (`bin`, `engines`, `optionalDependencies`,
  `os`, `cpu`, `preferUnplugged`). No `repository`.
- **Why it fails:** provenance from trusted publishing checks `package.json`'s
  `repository.url` against the publishing repository. An empty or missing one fails with
  `E422 … "repository.url" is "", expected to match "https://github.com/vinexhq/vinex"`.
- **Scenario:** H6 approves `npm`. `publish-npm` publishes `@vinexhq/vinex-darwin-arm64`
  and gets E422. Nothing is published, but GitHub and crates.io already have alpha.2, so
  the channels disagree (roadmap §3, "every channel installs the same version").
- Alpha.1 doesn't catch it, because it is published by hand without provenance (D9).
- **Fix:**
  - `repository: {"type":"git","url":"git+https://github.com/vinexhq/vinex.git"}` (plus
    `license`, `homepage`) in all seven.
  - `tests/scripts.rs` asserts them on `npm-packages.sh`'s output.

**S11. D9 publishes alpha.1 to npm from tarballs that no CI check has seen.**
- D10's rationale is "the bytes checked by `npm-check` … are the bytes published (M4's
  rule)".
- Under D9 (a), H2 builds alpha.1's seven tarballs on the human's machine
  (`npm-packages.sh --release v0.1.0-alpha.1`) and publishes them. The launcher JS in
  them comes from an unmerged branch.
- `npm-check` only ever runs on the PR's own build, never on these tarballs. So the
  first real npm publish is a version whose packaging was never checked. That is what
  workflow.md forbids ("never by publishing a real version to see what happens").
- **Scenario:** a launcher bug that shows only with alpha.1's archive layout (for
  example a Windows archive with a different path) reaches npm as an immutable `vinex`
  version and `latest` (U4: the first `--tag` publish also sets `latest` on Verdaccio).
- **Fix:** in phase 2, have `npm-check` also run on `--release v0.1.0-alpha.1`'s tarballs
  on the six runners. H2 then publishes tarballs whose `sha512` matches the ones CI
  checked, recorded in the Handover. Also state the roadmap §3/§10 provenance gap in D9
  itself, not only in §17.

**S12. H2's trust command fails as written.**
- **What the design says:** H2: `npm trust github <pkg> --repo vinexhq/vinex --file
  publish.yml --env npm`.
- **What npm's docs say** (npm-trust, read 2026-12-12): "When creating a trust
  relationship, you must specify at least one permission flag … `--allow-publish` …
  `--allow-stage-publish`. At least one of these flags is required". `--allow-publish`
  defaults to `false`.
- **Scenario:** the human runs H2 as written, and each of the seven commands is refused.
- **Fix:** add `--allow-publish`, and check the remaining prerequisites against the same
  page (account 2FA on; no GAT with bypass-2FA).

**S13. The launcher's error is not actionable in the one failure the POC proved
persistent.**
- **What the POC found:** §13 Q1 (2) found that a broken install "stays in npx's cache"
  after the platform packages appear.
- **Why ordering doesn't prevent it:** §8.3's ordering prevents it only from vinex's side.
  - It still happens with `omit=optional` in a user or corporate `.npmrc`.
  - It happens with a registry mirror (Artifactory, Nexus) that synced `vinex` before
    the platform package.
  - It happens with a CDN edge that cached the platform package's 404 from
    `npm-publish.sh`'s own pre-publish `npm view`.
- **Scenario:** in that state, `npx -y vinex@0.1.0-alpha.2 mcp …` prints "reinstall vinex
  without --omit=optional …". An `npx` user installed nothing, and the cached
  `~/.npm/_npx/<hash>` keeps failing on every launch.
- **Fix:** the message also names the npx cache (`npm cache npx rm` / `~/.npm/_npx`) and
  `npm install vinex@<v> --include=optional`. Pin the text in `npm-check`'s negative case.

**S14. `brew-check` checks a different formula from the one published.**
- **What the design says:** §9: `brew-check` installs the formula generated with
  `<base-url>` = a 127.0.0.1 server. The release asset `vinex.rb` is generated with the
  GitHub URLs. D10 claims "(a): the bytes checked by `npm-check`/`brew-check` are the
  bytes published".
- **Why that's false here:** the published `vinex.rb` is first installed by the tap's
  `test.yml`, *after* `update.yml` has committed it, that is after publishing.
- **Scenario:** the URL template differs between the two modes. An example: the local
  server path lacks `/v<version>/`, so `brew-check`'s formula needs `version "…"` and the
  real one doesn't (or the reverse). Then a URL or version bug reaches
  `vinexhq/homebrew-tap` and is live for every `brew install`.
- **Fix:** have `update.yml` install and test the downloaded `vinex.rb` (from the public
  release) in a local tap *before* committing it. Correct D10's claim.

**S15. The tap's `test.yml` never runs after `update.yml` commits.**
- **What the design says:** §9: `update.yml` "commits `Formula/vinex.rb` with the tap's
  own `GITHUB_TOKEN`", and "`test.yml` installs and tests the committed formula".
- **What GitHub does:** events caused by `GITHUB_TOKEN` (except `workflow_dispatch` and
  `repository_dispatch`) don't start workflow runs.
- **Scenario:** the human dispatches `update.yml`, which pushes the formula, and no
  `test.yml` run appears.
- **Fix:** test inside `update.yml` (S14), or call `test.yml` as a reusable workflow
  (`workflow_call`) from it. Add a test that would see it not run.

**S16. The fuzz target's per-input time is unbounded relative to libFuzzer's
`-timeout=10`.**
- **What the design says:** §6 runs every `tools/call` line inline with a 2 s, 10⁶-step
  budget *per call*.
- **Scenario:** CI uses `-max_len=4096`, which fits about 40 call lines.
  - Each line can be a `vinex_eval` of a 10⁶-step expression (for example
    `SUM(SEQUENCE(…))`), at roughly 0.2–1 s each in a sanitizer build.
  - One input then takes over 10 s. libFuzzer reports a timeout that is not a bug.
- The 4-CPU-hour soak needs "zero unfixed findings" (roadmap §3), so false timeouts block
  the release.
- **Fix:** one deadline and step budget per *input* (or cap the calls per input), stated
  in §6.

**S17. The plan for seeing new CI checks fail once is incomplete, and it conflicts with
keeping the branch local.**
- **What the design says:** §12 says "the branch stays local until the PR, except phases 2
  and 6". Phase 5's acceptance is "the fuzz job green with the new target". That job runs
  only on GitHub, and the new target is a new check inside an existing step (`for target
  in $(cargo fuzz list)`). phases.md requires each such check to be seen red on its own,
  on a pushed-then-dropped commit.
- **Not planned:**
  - Phase 5 has no push.
  - `npm-check` runs five checks in one job (`--version`, `eval`, smoke, `install -g`,
    `--omit=optional`). Each must be made red on its own; the plan names only "its
    negative cases".
  - `verify-npm`'s logic (`npx … --version`, `npm audit signatures`) runs only after a
    publish, so it must live in a script tested offline with stubs
    (design-and-planning.md). §8.4 puts it inline in the workflow.
- **Fix:** list, per phase, each new check, how it is made red and where the run is
  recorded. Give phase 5 its push. Move `verify-npm`'s steps into a tested script.

### Nits

- **N1.** §2.1 says "Nothing older: those allow batches". 2024-11-05 had no batching:
  batching was *added* in 2025-03-26 (its changelog: "Added support for JSON-RPC
  batching") and removed in 2025-06-18. The reason for refusing 2024-11-05 is something
  else (no `structuredContent`, no `title`). Say so, and say that 2025-03-26 clients
  are turned away.
- **N2.** 2026-07-28: "servers SHOULD identify themselves in each result's `_meta`
  (`io.modelcontextprotocol/serverInfo`)". The design puts it only on `server/discover`.
- **N3.** D1 serves 2025-06-18, but only the 2025-11-25 and 2026-07-28 schemas are
  vendored (§11, U2). Vendor 2025-06-18 too, and note that its `JSONRPCError` requires
  `id`, so an unreadable line can't be answered validly in that revision.
- **N4.** 2026-07-28 stdio: on cancellation servers "MUST NOT send any further messages
  for it". §4.5 sends the response of a call cancelled mid-write. The cancellation page
  does allow ignoring a cancellation that can't be honoured, so the spec contradicts
  itself. Name the conflict in SPEC §15.6, and say that the client will ignore the
  response, so a write it believes cancelled may have happened.
- **N5.** The versioning page's own `-32022` example for a dual-era server lists
  `"supported": ["2026-07-28", "2025-11-25"]`. Vinex lists only `2026-07-28` and answers
  `_meta` version `2025-11-25` with `-32022`. That's defensible, but say why.
- **N6.** §1.1 and case 3: `vinex mcp --json` refusals write a non-MCP JSON line to stdout.
  The stdio rule is "MUST NOT write anything to its stdout that is not a valid MCP
  message". A client that launches the server with a stray `--json` sees a parse error,
  not the refusal. Consider stderr-only refusals for `mcp`.
- **N7.** The design doesn't say what happens when the client closes the server's stdout
  (it exits without closing stdin). A `println!`-style write panics on `EPIPE`. State
  "exit 0 quietly" and test it.
- **N8.** Windows: `std::fs::canonicalize` returns `\\?\C:\…`. §1.1's "serving <root>" and
  the "outside the root `<root>`" messages would show that prefix. An agent that copies
  the path back as an absolute `file` is then refused by step 1 (`\\?\` paths). Pin the
  display form (strip the verbatim prefix).
- **N9.** Windows identity: `GetFileInformationByHandle`'s 64-bit `nFileIndex` isn't
  guaranteed unique on ReFS (Dev Drive). Use `FileIdInfo` (128-bit) through
  `GetFileInformationByHandleEx`.
- **N10.** macOS step 6 (`F_GETPATH`) can return *another* name of a hard-linked file.
  - **Scenario:** `ln /tmp/out.vx root/in.vx`, then `cat /tmp/out.vx` (which refreshes
    the name cache), then `vinex_get in.vx` refuses the read.
  - But SPEC §15.5 (proposed) says such a link "is read and written".
  - **Fix:** fall back to step 3's identity when the path check fails.
- **N11.** §1.3 says that with the wrong working directory "`--root .` fails closed (it
  resolves to some other directory …)". Resolving to another directory isn't failing
  closed. Claude Code started in `~/src` serves every repository under it.
- **N12.** VS Code reads a workspace-root `.mcp.json` only with the experimental
  `chat.mcp.workspaceRootConfig.enabled` (VS Code's MCP configuration reference). It is
  also the same file as Claude Code's project `.mcp.json`, so one committed file serves
  both clients. The README needs one form that works in both (or a note) and must not
  commit `/Users/alice/…` absolute paths into a shared file.
- **N13.** §10.2 says "Nothing else" changes. Yet:
  - SPEC §14.6's resource table still says wall-clock default "none" and "for the whole
    command", where `vinex mcp` is 30 s and per call.
  - §14.6's first bullet keeps "or `--root` when given" for the CLI, which has no
    `--root` flag (`grep root src/main.rs`).
- **N14.** `npm-check` runs `npx -y verdaccio@7.2.0`, which pins only the top package.
  Hundreds of transitive dependencies float on every CI run, against the spirit of
  roadmap §10's pinning. Use a committed lockfile or a pinned image digest.
- **N15.** The fuzz world restores files "when their length or mtime changed". A
  same-length `calc` edit (`# => 725 USD` → `# => 726 USD`) within the mtime granularity
  isn't restored, so inputs stop being reproducible. Compare content.
- **N16.** Case 19's split ("one runs, 16 wait, the other 3 get `-32603`") depends on
  whether the worker has dequeued call 1 before call 18 arrives: it could be 3 or 4
  rejections. Also state the server's `--timeout` for the case. With 30 s and debug
  builds, 17 × 200,000-row `calc`s exceed the helper's 10 s wait.
- **N17.** H4 says "or let the agent push them once it exists". That push would go to the
  tap's default branch, against CLAUDE.md's "never push directly to `main`" (in spirit,
  for a repo whose content users install). Use a PR in the tap, or the human only.
- **N18.** SPEC §14.6's D7 sentence ("So is a file whose content changed since vinex read
  it") overstates the guarantee. An edit that lands between the re-read and the
  rename/`ReplaceFileW` is still lost. Say "checked just before writing".
- **N19.** Phase 1 isn't the thinnest path. It includes:
  - moving all six commands into `src/commands.rs`;
  - both eras;
  - the whole error table (cases 21–23);
  - root refusals;
  - vendored schemas.

  `vinex_eval` needs only `eval` moved. Consider moving the other commands in the
  phases that expose them.
- **N20.** Case 2 on Windows sets `USERPROFILE`, but §4.1 says "the profile directory
  Windows reports". If that means `SHGetKnownFolderPath(FOLDERID_Profile)`, the test can't
  redirect it. Say which source is used.
- **N21.** Phase 2's "a run where one platform tarball is withheld → `npm-publish.sh`
  exits non-zero" leaves the 10-minute propagation wait (§8.3 step 2) open. The stub
  tests should cover the timeout path with an injectable clock or retry count, so CI
  doesn't wait 10 minutes.
- **N22.** `Cargo.toml`'s dev-dependency turns on `serde_json/unbounded_depth` for the
  library as linked into test harnesses (verified: the *binary* keeps the 128 limit).
  - Any in-process unit test of `Server::handle_line` loses the 128 limit.
  - A 1 MiB `[[[…` line in such a test overflows the reader's stack.
  - **Fix:** count depth in the hand-written visitor itself, so the limit doesn't depend
    on a cargo feature.

## Summary

CHANGES REQUESTED: 2 blockers, 17 should-fix, 22 nits.

## Resolution

All in draft 2 of `plans/m5-agents-mcp.md`. Every protocol claim below was re-checked
against the published `schema.json` of `2025-06-18`, `2025-11-25` and `2026-07-28`
(`modelcontextprotocol/modelcontextprotocol@main`, downloaded 2026-12-12).

### Blockers

- **B1 — fixed.** An error whose `id` can't be read (not JSON, over 1 MiB, deeper than
  128, a repeated `id` key) or is invalid (`1.5`, `null`, `true`) has no `id` member; no
  response ever has `"id": null`. In a process initialized at `2025-06-18` (whose
  `JSONRPCError` requires `id`) such a line gets no response, only a stderr line. Changed:
  §1.2 (batch example and the paragraph after it), §2.2 ("Errors without `id`"), §2.3
  table, SPEC §15.2 (§10.1: transport bullet, notification paragraph, error table), §6
  fuzz assertion 2, cases 21, 22 and 23a, U2.
- **B2 — fixed.** `server/discover` and `tools/list` under 2026-07-28 carry `"ttlMs":
  3600000` and `"cacheScope": "public"`, pinned in §1.2 (both results shown, with the
  reason for the values) and SPEC §15.2's method table; case 6a asserts them. U2 is
  closed against the schema (§14.2). Every 2026 result shape was re-read: `Result`
  requires `resultType`; `CallToolResult` requires `content` and `resultType`;
  `serverInfo` goes in `_meta` (N2).

### Should-fix

- **S1 — fixed.** §2.2 gains the era table (first matching row: malformed modern `_meta`
  → `-32602`; another version → `-32022`; `initialize`/`ping` with 2026 `_meta` →
  `-32601`; other methods with 2026 `_meta` → 2026 framing whatever came before;
  `initialize` negotiates; `ping` → `{}`; `server/discover` without `_meta` → `-32602`;
  `tools/*` without `_meta` → the negotiated revision, or `-32602` before `initialize`).
  The same table is in SPEC §15.2; §2.1's "only state" sentence corrected; case 7a; fuzz
  assertion 3.
- **S2 — fixed.** Only `notifications/cancelled` and `notifications/initialized` act; any
  other id-less message, `tools/call` included, is never run or answered (§2.2, SPEC
  §15.2). Case 23a (a `vinex_calc` notification leaves the stale file byte-identical);
  fuzz assertion 2a (a notification changes no file); §4.6 writes row.
- **S3 — fixed.** §2.2 and SPEC §15.2: ids compared by type (`"1"` ≠ `1`); a `tools/call`
  reusing an in-progress `id` → `-32600` with that `id`, not run, and a cancel reaches the
  earlier call; a repeated `id` key → `-32600` without `id`; a last line without `\n` is
  read; a client's response is ignored with a stderr line; a lone surrogate makes the
  line unreadable (`-32700` without `id`; the `id` is deliberately not recovered, reason
  given). Cases 22, 23a, 23b.
- **S4 — fixed (bounded drain).** §4.5 and SPEC §15.1/§15.6: at end of input the calls
  received are answered within one `--timeout` in total, then the rest is cancelled
  (a write in progress completes) and the server exits 0, never waiting on a worker
  blocked outside `files::save`. SPEC §15.6 says `--timeout` and cancellation don't
  interrupt a blocking read. `mcp-smoke.py` waits for each response before closing
  (§8.2). Cases 4a, 20b.
- **S5 — fixed.** §4.2 steps 3–4: lexical containment (`.`/`..` folded) decides the
  message when resolving fails: lexically outside → "is outside the root" whatever the
  error; lexically inside → the deepest resolvable ancestor's containment decides
  between "resolves outside the root" and the OS's reason. Acceptance is still decided by
  identity only. SPEC §15.5; case 10 (missing and mode-000 files outside), case 11
  (missing file through an outward symlink).
- **S6 — fixed; D6 redefined.** §4.1: refuse a path with no parent (`/`, drive and share
  roots), home and its ancestors, a directory whose `Users`/`home` child is home's
  parent (`/System/Volumes/Data`), and under WSL `/mnt/<letter>` and
  `/mnt/<letter>/Users`; other mount points (devcontainers' `/workspaces/<repo>`) are
  served. D6's options are now (a) this, (b) every mount point too, (c) the roadmap's
  literal list. SPEC §15.1, §17 amendment, case 2 (data-volume shape, devcontainer
  shape, WSL predicate unit tests).
- **S7 — fixed; new D15.** §3.3: in MCP results, report lists (`changes`, `errors`,
  `warnings`, `names`, `overrides`, `inputs`) keep their first 1,000 items plus
  `<list>_omitted`; values are never cut. §4.4 rewritten (a 100,000-row `calc` writes and
  returns about 50 KB). SPEC §15.4, §10.2 (§14.3), §7 (`schema/v1.json`), performance
  shape in §7, case 17a.
- **S8 — fixed.** `vinex_calc` is `destructiveHint: true` (still idempotent), with MCP's
  wording quoted: §3.1 table and paragraph, SPEC §15.3, case 5b.
- **S9 — fixed.** §11 gains a phase column and a per-phase delivery list. Case 5 splits
  into 5a (phase 1: handshake, `vinex_eval`), 5b (phase 4: six tools) and 5c (phase 5:
  instructions and SPEC schema blocks); case 6 into 6a/6b/6c the same way. The smoke
  script checks `vinex_eval` is listed, not a count (§8.2). The version bump and its
  CHANGELOG section move to phase 5 (D14), so `PENDING` empties in phase 5 and case 27
  holds. Case 10 dropped from case 26 (the CLI has no root).
- **S10 — fixed.** §8.1: all seven packages carry `license`, `homepage` and
  `repository` (`git+https://github.com/vinexhq/vinex.git`); `tests/scripts.rs` asserts
  them (phase 2).
- **S11 — fixed.** §8.2: in phase 2, `npm-check` also runs on the tarballs built with
  `--release v0.1.0-alpha.1`, and the Handover records their integrities; H2 publishes
  with `npm-publish.sh --expect`, which refuses any other tarball (§8.3, §16 H2). D9
  states the provenance gap itself.
- **S12 — fixed.** H2's command is `npm trust github <pkg> --repo vinexhq/vinex --file
  publish.yml --env npm --allow-publish`, with the prerequisites (2FA on, npm ≥ 11.15.0,
  no bypass-2FA granular token) in §8.4 and H2; U7 updated.
- **S13 — fixed.** §1.5 and §8.1: the launcher's hint names `npm install vinex@<v>
  --include=optional` and clearing npx's cache (`npm cache npx rm`, or
  `~/.npm/_npx`), with the ways a user gets there without a bad publish; `npm-check`'s
  `--omit=optional` step pins both lines exactly (§8.2).
- **S14 — fixed.** §9: the tap's `update.yml` installs, tests and audits the downloaded
  `vinex.rb` on macOS and Linux before a job that needs both commits it; `brew-check`
  gains a step checking the local-URL formula equals the release formula once the base
  URL is substituted. D10's claim corrected.
- **S15 — fixed.** §9: testing lives inside `update.yml` because `GITHUB_TOKEN` pushes
  start no workflow; `test.yml` stays for human pushes and PRs. The logic is
  `packaging/homebrew-tap/update.sh`, tested offline (a failing `brew test` → no commit).
- **S16 — fixed.** §6: at most 16 `tools/call` lines run per input (later ones `-32603`),
  each with 200 ms and 10⁶ steps: about 3.2 s per input at most, under `-timeout=10`.
- **S17 — fixed.** §12: a draft PR from phase 2; every later phase pushes and records its
  CI run. Per phase, a table of each new check and the planted change that makes it red
  (phase 2: the five `npm-check` steps one by one, a missing Verdaccio, `verify-assets`;
  phase 5: the fuzz `mcp` target; phase 6: the four `brew-check` steps and
  `verify-assets`). `verify-npm`'s logic moves to `scripts/verify-npm.sh`, tested
  offline with a stub `npm`/`npx` (§8.4, phase 4).

### Nits

- **N1 — fixed.** §2.1: batching added in 2025-03-26, removed in 2025-06-18; 2024-11-05
  refused for lacking `structuredContent` and `title`; both answered `2025-11-25`; case
  7 adds `2025-03-26`.
- **N2 — fixed.** `serverInfo` in `_meta` on every 2026 result (§1.2, SPEC §15.2, case
  6a).
- **N3 — fixed.** The 2025-06-18 schema is vendored too, and its `id` requirement handled
  (B1) (§11).
- **N4 — fixed.** A call cancelled after saving started gets no response (2026's MUST
  NOT); the write completes; SPEC §15.6 says the client must read the file to know
  (§4.5, case 20c).
- **N5 — fixed (kept, with the reason).** `supported` stays `["2026-07-28"]`: only 2026
  has per-request versions; the legacy ones are reached through `initialize` (§2.1, SPEC
  §15.2's `-32022` row).
- **N6 — fixed.** `vinex mcp` refusals are always text on stderr; `--json` is accepted
  and ignored (§1.1, SPEC §15.1, §10.2 §14 intro, case 3).
- **N7 — fixed.** A failed stdout write (`EPIPE`) exits 0 quietly; writes never use
  `println!` (§4.5, SPEC §15.1, case 4b).
- **N8 — fixed.** Windows paths shown without `\\?\` (§1.1, §4.1, §4.2 step 8, SPEC
  §15.1, case 13).
- **N9 — fixed.** Windows identity is `FileIdInfo` via `GetFileInformationByHandleEx`
  (§4.1, §7).
- **N10 — fixed.** §4.2 step 7: when the opened handle's path is outside, the file is
  accepted if its identity equals the resolved file's (hard links); case 12.
- **N11 — fixed.** §1.3 says plainly that `--root .` serves whatever the working
  directory is, and shows the `claude mcp add` form only once verified (U3).
- **N12 — fixed.** §1.3: absolute paths only in user-level configs; the VS Code
  experimental setting and the shared `.mcp.json` are named; case 27 checks no absolute
  path in a block meant to be committed; SPEC §15.8.
- **N13 — fixed.** §10.2: §14.6's first bullet (the CLI has no `--root`) and its resource
  table (per-call time for `vinex mcp`, `30s`, `--max-output`) change.
- **N14 — fixed.** Verdaccio is installed from a committed `packaging/verdaccio`
  lockfile with `npm ci` (§8.2).
- **N15 — fixed.** The fuzz world compares content and restores after every input (§6).
- **N16 — fixed.** Case 19 asserts 3 or 4 rejections, server `--timeout 60s`, a
  50,000-row model and a 120 s wait.
- **N17 — fixed.** H4 is the human only (§16).
- **N18 — fixed.** "checked just before writing", and the remaining window is stated
  (§4.3, §10.2).
- **N19 — partly rejected.** Accepted: phase 1 moves only `eval` and the shared helpers;
  `get`/`check`/`inputs` move in phase 3 and `set`/`calc` in phase 4; the wire edge cases
  move to phase 3 (23a) and 4 (23b). Rejected: both eras and the basic error rows stay
  in phase 1, because which revision each client speaks is unknown (U1) and a client
  can't connect at all with the wrong one, so the thinnest *usable* path needs both; the
  vendored schemas stay too, since they are how phase 1's messages are checked; root
  refusals stay because `--root` with no refusals would ship an unsafe server even for a
  phase.
- **N20 — fixed.** The home directory is `HOME`/`USERPROFILE` from the environment
  (redirectable in tests), falling back to the OS's lookup (§4.1).
- **N21 — fixed.** `npm-publish.sh`'s wait takes `NPM_PUBLISH_TRIES` and
  `NPM_PUBLISH_INTERVAL_S`; the stub test runs the give-up path (§8.3, phase 2).
- **N22 — fixed.** The visitor counts depth itself (128), independent of
  `serde_json/unbounded_depth` (§2.3, §7).

### Decisions changed

- **D6** redefined (S6). **D15** new (S7). **D9** states the provenance gap and the
  CI-checked alpha.1 tarballs (S11). **D10**'s claim corrected (S14). **D14**: the bump
  moves to phase 5 (S9). Added to Settled: the era table, `destructiveHint: true` for
  `vinex_calc`, no response after a cancelled write, the bounded end-of-input drain,
  stderr-only refusals, the uniform answer for outside paths.

## Re-review (draft 2)

- **Reviewer:** the same adversarial reviewer agent (Claude Opus 5.5), scoped fix re-review
- **Diff:** `git diff b7e7ffa..c6d9891` (`plans/m5-agents-mcp.md` draft 2, the Resolution
  above)
- **Date:** 2026-12-12

**Verified resolved:**
- **B1:** no `"id": null` anywhere. Errors without an id omit the member, which
  `JSONRPCErrorResponse` of 2025-11-25 and 2026-07-28 allows, and 2025-06-18 is handled
  by not answering.
- **B2:** `ttlMs`/`cacheScope` (plus `resultType`, and `serverInfo` in `_meta`) are on
  `server/discover` and `tools/list`, matching `required` in the 2026-07-28 schema.
- **S1, S2, S3, S8, S10, S12, S13, S14, S15, S16, S17.**
- **S4, S5, S6, S7, S9, S11:** resolved except for the points below.
- The era table matches the schema and the versioning page:
  - `server/discover` requires `params._meta`;
  - `ping` and `initialize` don't exist in 2026-07-28;
  - the 2026 `_meta` rule holds regardless of earlier messages.

Still open, or introduced by draft 2:

### Should-fix

**R1. S11 is not resolved: phase 2's alpha.1 acceptance can't pass.**
- **What draft 2 says:**
  - §8.2: in phase 2, `npm-check` "also runs on the seven tarballs `npm-packages.sh
    --release v0.1.0-alpha.1` builds".
  - §12, phase 2's acceptance: "`npm-check` green on six runners … **and** for alpha.1's
    tarballs".
  - One of `npm-check`'s five steps is `mcp-smoke.py`, which runs `npx -y
    vinex@<version> mcp --root <scratch>` and expects `vinex_eval` in `tools/list`.
- **Why it can't pass:** `0.1.0-alpha.1` has no `mcp` command (D9 says so itself).
- **Scenario:** `npm-check` on alpha.1's tarballs, smoke step. `vinex mcp` exits 2
  (`error[usage]`, an unknown command), so the step is red. Phase 2 can never meet its
  acceptance, and H2 is blocked.
- **Fix:** for alpha.1's tarballs, run the four steps that apply (`--version`, `eval`,
  `install -g`, `--omit=optional`) and say why the smoke step is skipped.

**R2. S11's `--expect` assumes `npm pack` gives identical bytes across machines. Nothing
shows that, and draft 2 doesn't say which integrities are recorded.**
- **What draft 2 says:**
  - §8.2: each of the six runners builds alpha.1's tarballs and "prints each tarball's
    `sha512`".
  - H2 rebuilds them on the human's machine (`npm-packages.sh --release … out/`), then
    publishes with `--expect <phase 2's Handover integrities>`.
- **Why that's not enough:** the POC (§13 Q1 (6)) only showed that a tarball's integrity
  equals the registry's copy *of that same tarball*. It never showed that two builds on
  different machines agree.
- **What can make builds differ:** gzip output follows the zlib bundled with each Node
  version, and mode bits can differ when packing on Windows (`bin/vinex` 755).
- **Scenarios:**
  - The windows-latest runner and the macos-15 runner print different integrities for
    `@vinexhq/vinex-linux-x64`, and nothing says which one goes in the Handover.
  - The human's Node 25 rebuild matches neither, so `--expect` refuses at H2 and there's
    no recovery path.
- **Fix:** build the tarballs once, in one job, and upload them as a run artifact. Every
  `npm-check` runner tests those same files. H2 downloads that artifact (`gh run
  download <run>`) and publishes it with `--expect`, so nothing is rebuilt locally. Or, if
  rebuilding is kept, prove cross-machine determinism in phase 2 (the same integrities
  from all six runners and from the human's machine).

**R3. S5 leaves an oracle open: `..` is folded lexically after a symlink.**
- **What draft 2 says:**
  - §4.2 step 3 folds `.` and `..` "without touching the file system".
  - Step 4: when resolving fails and the folded spelling is inside, "canonicalize the
    deepest ancestor that resolves". It doesn't say whether that is an ancestor of the
    folded path or of the path as joined.
- **Why folding goes wrong:** the OS resolves `link/..` to the *parent of `link`'s
  target*, so folding it to the root's path is wrong.
- **Scenario:**
  - A cloned repository holds `link → /Users/alice/.aws/x` (git stores symlinks).
  - `{"file":"link/../credentials.vx"}` folds to `<root>/credentials.vx`, which is
    lexically inside.
  - If the file exists, it resolves to `/Users/alice/.aws/credentials.vx` and the
    answer is "resolves outside the root".
  - If it's missing, canonicalize fails and the deepest resolvable ancestor *of the
    folded path* is `<root>`, which is inside. The answer is then "cannot read
    `link/../credentials.vx`: No such file or directory".
  - So existence outside the root is revealed through any outward symlink in the
    repository. Case 11 covers `dirlink/missing.vx` but not `dirlink/../x.vx`.
- **Fix:**
  - Take the deepest resolvable prefix of the **unfolded** joined path. If it resolves
    outside by identity, answer "resolves outside", whatever the folded spelling says.
  - Add `dirlink/../missing.vx` and `dirlink/../outside.vx` to case 11, expecting the
    same message for both.

**R4. S6's new rules still serve directories that hold a home directory.**
- **The Windows home under WSL:** draft 2 refuses `/mnt/<letter>` and
  `/mnt/<letter>/Users`, and case 2 asserts `/mnt/c/Users/alice/p` is served. It never
  refuses `/mnt/c/Users/alice`, the Windows home directory.
  - **Scenario:** `vinex mcp --root /mnt/c/Users/alice` under WSL is served (it holds
    `.ssh`, `AppData` and every project). Natively, `vinex.exe mcp --root
    C:\Users\alice` is refused, so the same directory is refused on one path and served
    on the other.
- **WSL drives mounted elsewhere:** the rule names `/mnt/` literally. WSL's
  `/etc/wsl.conf` `[automount] root = /` (a common setting) mounts the drives at `/c`,
  `/d`, so `--root /c` is served.
- **macOS, one level up:** the new "child `Users` or `home`" rule catches
  `/System/Volumes/Data` but not its parent.
  - **Scenario:** `--root /System/Volumes`. It has no parent issue, isn't on
    `/Users/alice`'s ancestor walk, and has no direct child `Users` (its child is
    `Data`), so it is served while holding `Data/Users/*`.
- **Fix:** replace the shape-based rules with one that follows mounts:
  - Find the mount point of the filesystem that holds the home directory (`statfs`
    `f_mntonname` on macOS, `/proc/self/mountinfo` on Linux). Refuse that mount point and
    every path ancestor of it, in addition to home and its ancestors. That gives
    `/System/Volumes/Data`, `/System/Volumes` and `/System` on macOS, and only `/` in a
    devcontainer, where `/workspaces/<repo>` stays served.
  - Under WSL, take the Windows drives from `/proc/self/mountinfo` (filesystem types
    `9p`/`drvfs`) rather than `/mnt/<letter>`, and refuse each drive root, its `Users`,
    and the `Users` children. Add `/mnt/c/Users/alice` and `/System/Volumes` to case 2.

**R5. D15 caps `inputs`, which contradicts its own "values are never capped" and leaves
the agent stuck.**
- **What draft 2 says:** §3.3 and SPEC §15.4: "Values are never capped: a list, a table
  or a column the request asked for is whole or refused". Yet `inputs`' `inputs` list is
  capped at 1,000.
- **Why that's a value:** each entry carries the input's `value`, and the list is exactly
  what `vinex_inputs` was asked for. Over MCP there is no paging or filter argument.
- **Scenario:** a model with 1,500 inputs. `vinex_inputs` returns 1,000 entries and
  `"inputs_omitted": 500`. The agent can't learn the omitted inputs' names, so it can't
  `vinex_get` them either: a dead end the CLI doesn't have.
- **SPEC §14.4 isn't amended:** it still says "all of them in JSON `errors`", while D15
  caps `errors` at 1,000 in MCP results, and §10.2 still says "Nothing else" changes.
- **Fix (one of):**
  - Treat `inputs` as a value: whole, or `--max-output`'s `resource`. A 1,500-input
    list is a few hundred KB, well under 4M.
  - Keep the cap and add paging (`offset`) to `vinex_inputs`. That is new contract.

  Either way, amend §14.4's sentence for MCP results.

### Nits

- **R6.** SPEC §15.4 (draft 2) says `<list>_omitted` appears "when that is above 0, as
  `cause_omitted` does". SPEC §14.3's `cause_omitted` is always present (`0`
  otherwise). Either always emit the new members, or drop "as `cause_omitted` does".
- **R7.** Duplicate in-flight `id` (§2.2, case 23b): the reply is `-32600` *with `id`
  `1`*, and then call `1`'s own result follows. The client receives two responses
  carrying id `1` and correlates the first, an error, to its pending request. Ignoring
  the duplicate with a stderr line (as for client responses) avoids the ambiguous
  response. The client broke a MUST NOT, so this is low stakes.
- **R8.** §4.4 says "the agent can always run the `calc` its instructions tell it to".
  Caps are per list, so up to 1,000 diagnostics, each with up to 1,000 `names`, can still
  exceed 4M. A `calc` that hits `--max-output` writes nothing (§15.6). Say "nearly
  always", or count capped report lists outside `--max-output`.
- **R9.** End-of-input drain (§4.5): when the client has exited, the queued calls still
  run, and a queued `vinex_set` `write: true` writes the file. Only the first
  response's `EPIPE` stops the rest. That's reasonable, but SPEC §15.6 should say that
  calls received before end of input may write after the client is gone.

**Verdict:** no blockers; 5 should-fix (R1–R5) and 4 nits remain. CHANGES REQUESTED,
scoped to these items.

### Resolution (draft 3)

All in draft 3 of `plans/m5-agents-mcp.md`.

- **R1 — fixed.** alpha.1's tarballs run in a separate `npm-check-alpha1` job with the
  four steps alpha.1 can pass (`--version`, `eval`, `install -g`, `--omit=optional`); the
  smoke step is left out because alpha.1 has no `mcp`, and the branch's own tarballs
  still run it in `npm-check`. §8.2, phase 2's acceptance and red-check table (§12).
- **R2 — fixed (the reviewer's first option).** `npm-pack-alpha1` builds the seven
  tarballs once, on one runner, and uploads them with `integrities.txt` as the run
  artifact `npm-v0.1.0-alpha.1` (90 days); `npm-check-alpha1` (×6) tests those files.
  H2 downloads the artifact (`gh run download`), checks `integrities.txt` against the
  Handover's copy and publishes with `npm-publish.sh --expect out/integrities.txt`.
  Nothing is rebuilt, so cross-machine `npm pack` determinism is never assumed; an
  expired artifact means the human re-runs the job and the new integrities are
  re-recorded. §8.2, §8.3 (`--expect` refuses unlisted tarballs), §12 phase 2, §15 D9,
  §16 H2.
- **R3 — fixed.** §4.2 step 4: when resolving fails and the spelling is lexically
  inside, the longest OS-resolvable prefix of the **unfolded** joined path decides
  ("resolves outside" if that prefix is outside, the OS's reason only if it is inside);
  step 3 says folding never stands in for resolving (`link/..` is the parent of the
  target). Case 11 adds `outdir/../outside.vx` and `outdir/../missing.vx`, expecting the
  same message form.
- **R4 — fixed; D6 changed.** §4.1 replaces the per-layout rules with one refused set,
  compared by identity: home and its ancestors; the mount point of the file system
  holding home (`statfs` `f_mntonname`, `/proc/self/mountinfo`, `GetVolumePathNameW`) and
  its ancestors; under WSL, each Windows drive found in `mountinfo` (`drvfs`, or `9p`
  with `aname=drvfs`), its ancestors, its `Users` and every directory in it. That
  covers `/System/Volumes`, `/mnt/c/Users/alice` and drives mounted at `/c`, and serves
  `/workspaces/<repo>` (home's mount is `/` in a devcontainer). SPEC §15.1, case 2 (unit
  tests with an injected mount table for macOS, devcontainer, WSL at `/mnt` and at `/`),
  D6, §17 amendment, §4.6.
- **R5 — fixed; D15 changed.** What a call asks for is never capped: values,
  `vinex_inputs`' `inputs` and, for the same reason, `vinex_check`'s `overrides` with
  `overrides: true`. Only by-product lists are capped (`changes`, `errors`, `warnings`,
  a diagnostic's `names`). §3.3, SPEC §15.4, D15, phase 3. §10.2 now amends SPEC §14.4's
  exit-1 row ("all of them in JSON `errors`") for MCP results.
- **R6 — fixed.** `<list>_omitted` stays present only when above 0, so short results are
  byte-equal to the CLI's; the wording now says "unlike `cause_omitted`" (§3.3, SPEC
  §15.4, §10.2's §14.3 entry).
- **R7 — fixed.** A `tools/call` reusing an in-progress `id` is ignored with a stderr
  line, never answered (§2.2, §2.3 table, SPEC §15.2, case 23b: exactly one response
  with `id` `1`).
- **R8 — fixed.** §4.4 says "nearly always", and names the remaining case (1,000
  diagnostics × 1,000 names over 4M writes nothing; the hint says to fix errors first or
  raise `--max-output`).
- **R9 — fixed.** §4.5 and SPEC §15.6: a call received before end of input, a write
  included, may run after the client is gone; a closed stdout stops the rest.

**Decision changes:** D6 (a) is redefined (mount-based refused set instead of
per-layout rules); D15 (a) is narrowed (`inputs` and `overrides` never capped). D9's
recommendation is unchanged; its procedure now publishes CI's artifact instead of a local
rebuild. Added to Settled: duplicate in-flight ids ignored; `..` after a symlink gives
no existence oracle.
