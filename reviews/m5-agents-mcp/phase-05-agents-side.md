# Phase 5: The agents' side (`agent-instructions`, the spec, the fuzz target, the version)

- **Reviewer:** Claude Opus 5.5 (a fresh adversarial reviewer agent)
- **Commits:** 706be78..fa1e8f4 (base 45d05d5)
- **Date:** 2026-12-13

## Changes
- `src/tools.rs`: `INSTRUCTIONS` without a final newline
- `src/main.rs`: `agent-instructions`
- `src/mcp.rs`: call budget, `queue_full_message`
- `src/limits.rs`: the clock is read after a charge of 1,024 steps or more
- `schema/v1.json`: `$defs/agent-instructions`
- `SPEC.md`: §14 intro, §14.1, §14.3, §15.3, §15.7, §15.8
- `README.md`: "Agents (MCP)", version, status
- `CHANGELOG.md`: `0.1.0-alpha.2`
- `Cargo.toml`, `Cargo.lock`, `fuzz/Cargo.lock`: version
- `fuzz/fuzz_targets/mcp.rs` (new), `fuzz/mcp.dict` (new), `fuzz/seeds/mcp/*` (new), `fuzz/Cargo.toml`, `fuzz/KNOWN.md`
- `.github/workflows/ci.yml`: seeds as a second corpus
- `CLAUDE.md`
- `tests/cli.rs`, `tests/mcp.rs`, `tests/common/mod.rs`, `tests/release_files.rs`

## Gates
- Author's Handover: `git rebase --exec /private/tmp/m5p5/gate.sh 45d05d5` PASS on every commit, ending at 892 tests. The gate covers nextest, clippy, fmt, `calc --check SPEC.md`, the oracle and Windows clippy. CI run 49112173813 was green, and red run 49110687350 shows `fuzz targets with findings: mcp`. Not re-run by the reviewer.
- The reviewer built once (debug) and ran only targeted scenarios: the CLI under `--timeout`, a manual `vinex mcp` session, `set`/`calc --check` on `examples/pricing.vx`, and the broken-pipe check. It also read the current client docs: code.claude.com/docs/en/mcp, code.visualstudio.com/docs/copilot/reference/mcp-configuration, Cursor's MCP page (now served at docs.grok.com/build/agents-window/mcp) and modelcontextprotocol.io's "Connect to local MCP servers".

## Checklist
- [x] Delivers what the phase file asks for. Deviations are recorded in the Handover.
- [x] TDD compliance: each behaviour has a test seen failing, per the Handover. The limits unit test fails without the fix, by reading: `step(1)` moves `tick` off 0, so only the new clause can read the clock.
- [x] Matches SPEC.md. One stale example remains (N3).
- [ ] Client configurations match the clients' current docs (S1, S2, S3).
- [x] Edge cases: tried `--timeout` with charges just below and above 1,024 steps, a 10,000,000-character result, and a 6,000-declaration file. See "Probed, no finding".
- [x] Errors: right code, location and hint. The H3 prompts give the expected `unit-mismatch` hint and `path` message (checked through `vinex mcp --root <repo>/examples`).
- [x] No panics on user input that this phase added. The `agent-instructions` broken-pipe panic (exit 2) is the same as `eval`'s, so it predates this phase.

## Findings

### S1 (should-fix): the README's VS Code setup uses the format VS Code has deprecated
- **Where:** README.md:288-311, "Cursor and VS Code".
- **Scenario:** A user follows the README: they run **MCP: Open User Configuration** and paste the `{"servers": {"vinex": {...}}}` block. VS Code's MCP configuration reference (page dated 12/9/2026) says that command "Open[s] the editor-managed profile `mcp.json`, not the Copilot user file". It also says that file uses "the deprecated Local harness's editor-managed `servers` format". The page continues: "The Local harness is deprecated and will be removed in February 2027", and "For new Copilot configurations, use these native destinations, not `.vscode/mcp.json` or profile `mcp.json`."
  - Today the README's VS Code block configures a deprecated harness that new Copilot setups don't read.
  - After February 2027 it configures nothing.
  - The Handover's deviation ("VS Code ... names servers under `servers` ... read 2026-12-13") cites the same page but misses this.
- **Expected:** The user-level file is the portable Copilot file, `$COPILOT_HOME/mcp-config.json` (`~/.copilot/mcp-config.json` when `COPILOT_HOME` is unset), with a top-level `mcpServers`. The same page describes it.
- **Also:** The README says the workspace-root `.mcp.json` "is Claude Code's project file above, so one committed file can serve both". VS Code reads that file as a portable `mcpServers` file, and it expands `${NAME:-default}`. So `${CLAUDE_PROJECT_DIR:-.}` gives `--root .`. But the page says `cwd` is "not offered in the workspace-root form" and gives no default working directory for it. "Workspace folder by default" is stated only for the deprecated `servers` format.
  - If VS Code spawns the server in its own working directory (`/` when it is launched from the Dock), vinex refuses `/` as a root and the server never starts.
  - The section opens with "Not yet checked by hand", but this sentence still states the claim as fact.
- **Fix:**
  - Give `~/.copilot/mcp-config.json` with `mcpServers`, `"type": "stdio"`, an absolute command and an absolute `--root`.
  - Drop "one committed file can serve both", or mark it unverified until H3 sees it working.
  - Drop or update the Handover deviation, and adjust case 27's comment ("VS Code's `servers`") if the `servers` branch is no longer needed.

### S2 (should-fix): the README's reason why `${CLAUDE_PROJECT_DIR:-.}` is `.` contradicts Claude Code's docs
- **Where:** README.md:238-240.
- **Scenario:** The README says "Claude Code 2.1.339 doesn't set `CLAUDE_PROJECT_DIR` for MCP servers". Claude Code's MCP docs say the opposite: "Claude Code sets `CLAUDE_PROJECT_DIR` in the spawned server's environment ... This variable is set in the server's environment, not in Claude Code's own environment, so referencing it via `${VAR}` expansion in the `command` or `args` of a project-scoped `.mcp.json` entry ... requires a default such as `${CLAUDE_PROJECT_DIR:-.}`."
  - U3's `record.sh` logged only `pwd` and the arguments, not the environment, so it couldn't tell the two apart.
  - The observed outcome (`--root .`, the start directory) is consistent with the docs. The stated cause is not.
- **Result:**
  - A reader concludes Claude Code never gives servers the project directory, which is false.
  - The `${CLAUDE_PROJECT_DIR:-.}` form looks as if it could ever resolve to the project directory. Per the docs it is always `.` in a project `.mcp.json`, so it is noise that equals `--root .`.
- **Fix:**
  - Reword: "Claude Code sets `CLAUDE_PROJECT_DIR` in the server's environment, not for expanding `args`, so `${CLAUDE_PROJECT_DIR:-.}` is always `.`, the server's working directory."
  - Optionally ask the human (as the Handover already suggests) whether to give plain `--root .`.
  - Recording the server's environment in a re-run of U3 would confirm it.

### S3 (should-fix): Cursor requires `"type": "stdio"`, which the README's Cursor guidance omits
- **Where:** README.md:288-290 ("Cursor reads `~/.cursor/mcp.json`, the same `mcpServers` object as Claude Desktop's").
- **Scenario:** Cursor's MCP page lists the stdio fields as "**type** (required): connection type, set to `"stdio"`" and "**command** (required)". A user copies the Claude Desktop block, which has no `type`, into `~/.cursor/mcp.json` as the README says. They end up with a configuration that doesn't meet Cursor's documented schema. Whether Cursor tolerates it hasn't been checked (H3 is optional for Cursor).
- **Fix:** Show Cursor's block explicitly with `"type": "stdio"`, or add `"type": "stdio"` to the Claude Desktop blocks too. Claude Code's docs treat an entry without `type` as stdio, and a `type` is harmless there.

### N1 (nit): `a_large_charge_of_steps_reads_the_clock` has a 1 ms window
- **Where:** src/limits.rs:384-392.
- **Scenario:** The test sets a 1 ms timeout, then asserts `step(1)` is `true`. That `step(1)` reads the clock, because `tick` is 0. If the test thread is preempted for more than 1 ms between `set` and `step(1)` (on a loaded runner, or on Windows with its ~15.6 ms scheduler quantum, under `cargo test`'s parallel threads), the first assertion fails. That is a red CI for a reason unrelated to the change.
- **Fix:** Use a timeout of about 50 ms and a sleep of about 100 ms. The test still fails without the fix, since the second check comes before the 1,024th tick.

### N2 (nit): a formatting pass after evaluation still overshoots `--timeout` (predates this phase)
- **Where:** the display/JSON of a long text result. The clock is read before and after, not during.
- **Scenario (debug build):** Run `vinex --timeout 700ms --json eval 'SUBSTITUTE(SUBSTITUTE(TEXT(1e999,"0"),"0",TEXT(1e999,"0")),"0","0000000000")'`.
  - It exits with `error[resource] ... took longer than 700ms` after **1.68 s**.
  - With 300 ms it stops at 0.62 s; without a timeout it succeeds in 2.22 s.
  - The single 10,000,000-character operation and its formatting are each not interruptible.
  - The overshoot is bounded by the 10,000,000-character text limit, and for MCP by `--max-output`. The fix in `bc4cb92` does what it claims.
- **Fix:** None needed for this phase. Optionally note in fuzz/KNOWN.md or SPEC §14.6 that one built-in's work and one result's formatting can pass the timeout.

### N3 (nit): SPEC §14 still gives `vinex 0.1.0-alpha.1` as the `--version` example
- **Where:** SPEC.md:2508: "in a release build is the release's SemVer version (`vinex 0.1.0-alpha.1`)".
- **Scenario:** `vinex --version` now prints `vinex 0.1.0-alpha.2`. The example shows a version that is no longer the crate's.
- **Fix:** Use `vinex 0.1.0-alpha.2`, or a placeholder that doesn't age.

### N4 (nit): the drift tests don't cover the README's tool list or the SPEC §15.3 table's "Runs" column
- **Where:** README.md:203-205 ("as six tools: `vinex_eval`, … `vinex_inputs`"); SPEC §15.3's table; `Tool::cli`.
- **Scenario:** Rename `vinex_inputs` to `vinex_list_inputs` in `src/tools.rs`, in SPEC §15.3's block heading and table, in `INSTRUCTIONS` and in `SIX`.
  - Drift tests 1-4 and cases 5b, 6b and 27 all pass.
  - The README still advertises `vinex_inputs`, and the CHANGELOG lists the old name.
  - Likewise, changing a tool's `cli` string (for example dropping `[--overrides]`) leaves SPEC §15.3's "Runs" column unchecked.
- **Fix:** In case 27, check that every `vinex_[a-z_]+` in README.md is a tool and that every tool is named. Optionally compare §15.3's table rows with `Tool::cli`.

### N5 (nit): no seed writes a file that actually changes
- **Where:** fuzz/seeds/mcp/session-2026.jsonl, lines 3-4.
- **Scenario:**
  - `examples/pricing.vx` (the world's `a.vx`) already has `churn = 4%/month` and up-to-date `# =>` results. `calc --check examples/pricing.vx` prints `ok`.
  - `set churn=4%/month --write` leaves the bytes identical (diff: same).
  - So the seed's `vinex_calc` and `vinex_set ... "write":true` change nothing, and the cold corpus never reaches the restore-by-content path or a real rename.
  - `session-2025`'s `set` has no `write`.
  - The mutator will find `3%` quickly, so this is a nit. The seeds followed the plan's text exactly.
- **Fix:** Make the write seed `"3%/month"`, so it changes the file and the following `vinex_calc` rewrites `# =>`.

### N6 (nit): a leftover world directory turns a PID reuse into a false crash
- **Where:** fuzz/fuzz_targets/mcp.rs:69-71 (`create_dir` ... `expect("create the fuzz world")`); fuzz/KNOWN.md.
- **Scenario:** Locally (not in CI, whose runner is fresh), every process leaves `$TMPDIR/vinex-fuzz-mcp-<pid>`.
  - `cargo fuzz tmin mcp <crash>` and `-fork`/`-merge` runs start a child process per attempt, each leaving one directory.
  - macOS reuses PIDs below 100,000. Once a later fuzz process gets a PID with a leftover directory, `World::create` panics at its first input, and libFuzzer reports a "crash" in the `mcp` target that has nothing to do with vinex.
- **Fix:** Remove a stale `vinex-fuzz-mcp-<pid>` before `create_dir` (the PID is ours now, so the directory is stale), or add a random suffix. Or say in KNOWN.md how to clean up.

### N7 (nit): the CHANGELOG doesn't mention the npm tarballs as release assets
- **Where:** CHANGELOG.md `[0.1.0-alpha.2]` "Added".
- **Scenario:** `776f176` (phase 2) makes each GitHub release carry the seven npm tarballs, attested: 25 files, checked by `verify-assets.sh`. Someone verifying a release's assets sees new files that no CHANGELOG line explains.
- **Fix:** Add half a line to the npm bullet: "(also attached to the GitHub release, with attestations)".

### Probed, no finding
- **One source.**
  - `INSTRUCTIONS` is the only copy in `src/`. `main.rs` and both `mcp.rs` results read it.
  - SPEC §15.7 is compared byte for byte (drift 1), and `tests/cli.rs` holds a literal.
  - The schemas in SPEC §15.3 are compared by `Value` equality, descriptions included (drift 2, case 5c).
  - Annotations are pinned by `six_tools` and `read_tools`.
  - A changed schema, a renamed tool or a changed annotation each fails a test, by reading the code paths. The author's planted-fault evidence covers drifts 1-5.
- **`bc4cb92`.**
  - Charges just under 1,024 steps don't let the timeout slip: the `step(1)` node checks keep the tick count moving. A file of 6,000 `LEN(UPPER(LOWER(SUBSTITUTE(t,…))))` over a 99,901-character text stops at 0.20 s under `--timeout 200ms` and at 0.07 s under `50ms`; it takes 4.49 s without a timeout. The 102,898-character variant behaves the same.
  - Results can't change except for a timeout reached sooner: `clock` is a no-op without a deadline.
  - The cost is one `Instant::now()` per ≥ 102,400 bytes of text work.
- **The fuzz target's budget and steps.**
  - The budget is applied in `Server::step` to `Step::Run` only, and `serve_stdio` sets none.
  - `examples/pricing.vx` checks, sets and calcs within 1,000 steps, so 10⁵ steps per call doesn't starve the write paths.
  - The 10,000,000-character text limit bounds a single uncharged operation.
- **Version.**
  - `Cargo.toml`, `Cargo.lock`, `fuzz/Cargo.lock`, README and CHANGELOG all say alpha.2.
  - The remaining alpha.1 references are correct: `npm-alpha1.yml`, `scripts/npm-packages.sh`'s alpha.1 case, `CONTRIBUTING.md`'s first-publish history, `tests/scripts.rs` fixtures, and `packaging/npm/alpha1-integrities.txt` (untouched).
  - The one exception is N3.
- **`PENDING = []`.**
  - Cases 5c and 6c can pass vacuously only if the server drops `instructions` *and* the command's stdout loses its final newline, and `agent_instructions_prints_the_snippet` pins the latter.
  - 6a checks `ttlMs`, `cacheScope` and `resultType` exactly.
  - Case 27 fails when there is no `mcpServers`/`servers` block.
  - Several older cases return `Ok(())` on Windows (symlinks, mode 000, hard links). That is from earlier phases and was reviewed there.
- **H3.**
  - The plan's steps add a `"vinex"` key under the existing `mcpServers` rather than replacing the file.
  - The log path `~/Library/Logs/Claude/mcp-server-vinex.log` matches the MCP docs.
  - The expected outputs were reproduced:
    - `29 USD + 7%` → `unit-mismatch` with the hint `to increase by 7%, write  29 USD * (1 + 7%)`
    - `../README.md` → `path`, "is outside the root `<repo>/examples`"
    - `set churn=3%/month --get ltv` → `966.67 USD (was 725 USD)`, file unchanged
  - The reviewer didn't see the H3 message itself, only the plan's section.
- **Claude Desktop.** The paths (macOS `~/Library/Application Support/Claude/…`, Windows `%APPDATA%\Claude\…`), `mcpServers`, absolute paths and "quit and restart" all match the MCP docs.

**CHANGES REQUESTED**: 0 blockers, 3 should-fix, 7 nits.

## Resolution

Fixes `fa1e8f4..18d966a`, each commit gated (`git rebase --exec /private/tmp/m5p5/gate.sh
fa1e8f4`: PASS on all five, 892 tests each). No re-review, per the coordinator.

- **S1, fixed in `2667fab`.** README "### VS Code" gives `~/.copilot/mcp-config.json`
  (`$COPILOT_HOME/mcp-config.json` when set) with `mcpServers`, `"type": "stdio"` and
  absolute paths, and says the editor-managed `servers` format is deprecated. "One committed
  file can serve both" is gone. The workspace-root `.mcp.json` "may be read too, but where
  VS Code then starts the server isn't documented: from the Dock that could be `/`, which
  vinex refuses". Unverified ("Not yet checked by hand"); added to H3's optional checks.
  Case 27 drops its `servers` branch, and the Handover's deviation is rewritten.
- **S2, fixed in `2667fab`.** U3 re-run with `record.sh` logging the environment too
  (Claude Code 2.1.339, scratch `HOME` and `CLAUDE_CONFIG_DIR`, no model call):
  `CLAUDE_PROJECT_DIR=/private/tmp/m5-u3b/proj` from `proj/`, `…/proj/sub` from
  `proj/sub/`, and `--root .` both times. The variable is in the server's environment and
  not expanded in `args`, as the docs say. The README now says that. The signed-off
  `${CLAUDE_PROJECT_DIR:-.}` form stays; plain `--root .` is the human's decision.
- **S3, fixed in `2667fab`.** "### Cursor" has its own `mcpServers` block with
  `"type": "stdio"` and absolute paths, still marked not checked by hand.
- **N1, fixed in `4380455`.** 50 ms timeout, 100 ms sleep. Still red with the large-charge
  clock read removed, green with it.
- **N2, not fixed (pre-existing, bounded).** One built-in's work on a text and one result's
  formatting aren't interruptible. The overshoot is bounded by the 10,000,000-character text
  limit and, over MCP, by `--max-output`; making them interruptible is beyond this phase.
  `bc4cb92` fixed the unbounded part (five passes for one call).
- **N3, fixed in `0ed9c88`.** SPEC §14: "(`vinex 0.1.0-alpha.2` for the second alpha)".
- **N4, fixed in `c544d98`.**
  - Case 27 fails when README.md names a `vinex_[a-z_]+` that isn't a tool, or leaves a tool
    out.
  - Drift 2 fails when a §15.3 table row's first backticked text in the Runs column isn't
    `Tool::cli`.
  - Each was seen red with a plant (README `vinex_list_inputs`, a tool's name dropped, a
    changed Runs cell), and passes on the real files.
- **N5, fixed in `18d966a`.** The write seed sets `churn` to `3%/month` and now comes before
  the seed's `vinex_calc`. A temporary probe in the target (not committed) showed the world
  changed after the set and again after the calc (the `# =>` rewrite). The next pass
  started from the restored world. All three seeds pass (`cargo +nightly fuzz run mcp
  <seed>`: 12, 34 and 79–85 ms).
  - Over stdio the seed's `notifications/cancelled` for request 4 can cancel that write; the
    target runs calls inline, so it can't.
- **N6, fixed in `18d966a` (cheap).** `World::create` removes a `vinex-fuzz-mcp-<pid>` left
  by an earlier process with the same id before `create_dir`. fuzz/KNOWN.md says so and
  gives the clean-up command.
- **N7, fixed in `0ed9c88`.** The CHANGELOG's npm bullet adds "Their tarballs are also
  attached to the GitHub release, with attestations". Checked against `release.yml` (attests
  `npm-vinex*.tgz`) and `verify-assets.sh` (lists them).
