# Phase 4: Writing tools, limits, cancellation

- **Reviewer:** Claude Opus 5.5 (fresh adversarial reviewer agent)
- **Commits:** d633c72..7cfee53 (fixes 865ee29..34b3838)
- **Date:** 2026-12-13

## Changes
- `src/commands.rs` (modified: `set` moved in; `calc` writes after the report for MCP; `save` with the `SAVING` lock, the debug pause hook and the MCP recheck)
- `src/files.rs` (modified: `Dest` (Unix: held directory fd, `openat`/`renameat`/`unlinkat`), D7 streaming compare `File::matches_reader`, `FileError::Changed`)
- `src/root.rs` (modified: `RequestPath::dest`, `RequestPath::recheck`, the last name's `link`)
- `src/limits.rs` (modified: `Exceeded::Cancelled`, per-thread cancel flag)
- `src/mcp.rs` (modified: reader/worker split, queue of 16, in-flight ids, cancellation, bounded drain, exit under `SAVING`)
- `src/tools.rs` (modified: `vinex_set`, `vinex_calc`, ordered `assignments`/`rates`)
- `src/main.rs` (modified: `cmd_set` and `calc` moved out)
- `SPEC.md` (modified: §12.1, §14.6, §15.2, §15.3, §15.4, §15.5, §15.6)
- `scripts/npm-release.sh`, `scripts/verify-npm.sh` (new); `scripts/npm-publish.sh` (`--owners-from`)
- `.github/workflows/publish.yml` (`publish-npm`, `verify-npm`)
- `tests/mcp.rs`, `tests/cli.rs`, `tests/common/mod.rs`, `tests/scripts.rs`

## Gates
- Author's Handover: not yet in the phase file. The draft notes (`/private/tmp/m5p4/handover.md`) record timings, the seen-failing evidence, `actionlint`/`shellcheck` runs and the release-binary `strings` check, but the per-commit gate table (`GATE_ROWS`), the test count and the CI run (`CI_LINES`) are still placeholders (not re-run by the reviewer; see finding 3).
- Reviewer ran: `cargo build` once; scenario scripts against `target/debug/vinex mcp` and the CLI in `/private/tmp/rv4`; one mutation (dropped `dir(&again) == dir(self)` in `RequestPath::recheck`) with `cargo nextest run --test mcp m5_acceptance`: only `relinked-while-writing` failed, as it should; `src/root.rs` restored with `git checkout`, tree clean.

## Checklist
- [x] Delivers what the phase file asks for (task 9's Handover still open)
- [x] TDD compliance: every behaviour has a test that was seen failing (per the notes; one mutation re-checked by the reviewer)
- [ ] Matches SPEC.md (and the spec was updated where behaviour changed): findings 1, 2, 5
- [x] Edge cases: blank, empty, zero, negative, huge, malformed, unicode (D7 round-trips NEL, LS, FF, lone CR, CRCRLF, double BOM, NFD, CRLF Markdown, no pragma: all written, no false "changed")
- [ ] Errors: right code, location and hint: finding 2
- [x] No panics on user input; no unbounded recursion or quadratic paths on large files

What the reviewer tried that held:
- `--max-output 2K` `vinex_calc` on a 5,000-change model and `--max-output 1K` `vinex_set` `write: true` with a large `get`: `resource`, file byte-identical.
- Cancel during `vinex_calc` (200,000 rows) at 0.05–3.5 s and during `vinex_set` `write: true` (14 s in debug) at 1–13 s: no response for the id, next call answered within 0.04–0.25 s, file never written. `--timeout 3s` on the same `set`: `resource` at 3.1 s, nothing written.
- End of input with `VINEX_TEST_PAUSE_BEFORE_SAVE_MS=2000`, `--timeout 500ms`: exit 0 at 2.15 s, file written, no response: the exit waits for `SAVING`.
- Assignment order: `{"customers[ 1 ].seats":…,"customers[1].seats":…}` and the reverse give the two different "are the same cell" messages; also with `params` keys reordered and an extra nested `arguments` elsewhere in the line.
- `--root /tmp/rv4/r1` with `file` `/tmp/…/pricing.vx` and `/private/tmp/…/./pricing.vx`: written; `/private/tmp/rv4/r1/../r1/pricing.vx`: refused, outside the root.
- CLI `calc` in a `-wx` (unlistable) directory still writes through the new `Dest::path` (`O_SEARCH`).
- Release binary: 0 occurrences of `VINEX_TEST_PAUSE_BEFORE_SAVE_MS` (debug: 1).
- Scripts: tag mapping, the seven-tarball set (hidden files included), the npm version awk, the audit parsing (counts must equal `audited`; `missing|invalid` anywhere fails; a CR-terminated line fails closed), the `--owners-from` awk (an empty owners file fails closed). No hole found.

## Findings

### 1. should-fix: a `tools/call` reusing a running call's `id` is answered when it fails a protocol check
**Where:** `src/mcp.rs:576-584` (`respond` turns a bad `tools/call` into `Step::Answer` with the id), `src/mcp.rs:984-986` (the reader writes it), the in-flight check only at `src/mcp.rs:1006`; SPEC §15.2 ("A `tools/call` reusing the `id` of a call waiting or running is ignored too").

**Scenario:** `vinex mcp --root r --timeout 60s`, `initialize`, then `tools/call` id `1` `vinex_calc` `{"file":"m200k.vx","check":true}`; 300 ms later, still running:
```
{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"nope"}}
{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"vinex_eval","arguments":[1]}}
{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"vinex_eval","arguments":{"expr":"1+1"}}}
```
Actual: at 0.31 s two responses with `"id":1` (`-32602 unknown tool`, `-32602 arguments must be an object`), then at 3.78 s the calc's result, also `"id":1`: three responses for one id; only the third duplicate gets the stderr line. Expected (SPEC §15.2): all three ignored with a stderr line, and exactly one response with id 1 (the calc's). A client matching responses by id takes the `-32602` as call 1's answer and drops the real one. The same holds for a duplicate refused by the era rows (`-32602` before `initialize`, `-32022`). Case 23b only sends a well-formed duplicate, so it can't see this.

**Fix:** have `respond` report that the line is a `tools/call` with this id before any `tools/call`-specific check (e.g. `Step::Refused { id, line }` or a `tools_call_id` peek), and check `in_flight` in `serve` before writing its error. Add the malformed duplicate to case 23b.

### 2. should-fix: `vinex_set` out of time reports `usage` (with `file: null`), not `resource`
**Where:** `src/commands.rs:2203-2205` (`select_row`'s error goes through `fail`, which is `usage`); SPEC §15.6 ("Running out of one is `error[resource]`"), §12.1 (`resource` row).

**Scenario:** a 200,000-row prev model `m200k.vx` in the root; `vinex mcp --root r --timeout 1s`; `vinex_set` `{"file":"m200k.vx","assignments":{"t[1].value":"5"},"write":true}`. Actual, at 1.04 s: `isError: true`, `{"code":"usage","file":null,"hint":null,"message":"t[1].value: a resource limit was exceeded"}`. Expected: `resource`, `file` `"m200k.vx"`, `` `m200k.vx` took longer than 1s; restart vinex mcp with a higher --timeout `` (what `--timeout 3s` on the same call gives). Loading the file uses up the time; the first step is in `select_row`. The CLI does the same (`vinex --timeout 1s set m200k.vx 't[1].value=5'`: `error[usage]: t[1].value: a resource limit was exceeded`, exit 2). That bug predates the phase, but this phase is what puts it in front of agents, and the `usage` code tells them their arguments are wrong.

**Fix:** in `set`, check `ran_out` (or `limits::exceeded()`) before turning a `select_row` error into `usage`, as `read_back` already does. Add the case with `--timeout` to `tests/mcp.rs` and the CLI.

### 3. should-fix: Handover evidence missing
**Where:** `plans/m5-agents-mcp/phase-04-writing-tools.md` §Handover (empty); draft `/private/tmp/m5p4/handover.md`.

**Scenario:** the draft has placeholders for the per-commit gate table (`GATE_ROWS`), the flake line and the CI run (`CI_LINES`). There's no record that each of the 8 commits passed the gate, no test count, and no CI URL. Task 9's boxes and task 8's last box are unchecked. The reviewer can't confirm "every commit green".

**Fix:** fill them in before the phase closes, as task 9 requires.

### 4. nit: a response being written when the end-of-input bound runs out is cut mid-line
**Where:** `src/mcp.rs:1032-1062` and `exit_between_writes` (`src/mcp.rs:1067-1073`): the exit waits for `SAVING` but not for a line in progress.

**Scenario:** `--timeout 1s`; on stdin, `initialize` and `vinex_get` `{"file":"m5k.vx","names":["t"]}` (a 1 MB result), then stdin closed; the client reads stdout only after the process exits. Actual: exit 0 at 1.02 s; stdout holds the `initialize` line and then 64,301 bytes of the call's line, with no `\n`, ending inside a JSON string (`…\"unit\":null,\"v`). Expected: complete lines only (§15.2 "One message per line"), or no line. A client that keeps reading while it waits for the exit never sees this, so it's a nit.

**Fix:** either say in §15.6 that a response still being written at the bound may be cut, or, at the bound, wait a little for the `out` lock (bounded) before exiting.

### 5. nit: SPEC §15.1 still says the server answers everything at end of input
**Where:** `SPEC.md:3058-3065`.

**Scenario:** §15.1 says "When stdin closes, the server answers the calls it has received and exits 0", without the bound. Per §15.6 (and the code), calls are answered for at most one `--timeout` and the rest are dropped: `printf '<init>\n<calc on a 200,000-row model>\n' | vinex mcp --root . --timeout 3s` prints only the `initialize` response (case 20b).

**Fix:** add "(for at most one `--timeout`, [§15.6](#156-calls-cancellation-and-limits))".

### 6. nit: CLI `set --write` prints the new values before a D7 refusal
**Where:** `src/commands.rs:2631-2655` (values are printed, then `save`).

**Scenario:** `VINEX_TEST_PAUSE_BEFORE_SAVE_MS=1500 vinex set p2.vx churn=3%/month --get ltv --write`, with another program writing `x = 1` to `p2.vx` 0.5 s in. stdout: `ltv = 966.67 USD    (was 725 USD)`; stderr: ``error[path]: `p2.vx` changed since vinex read it; nothing was written``; exit 2. §12.1's `path` row says "Nothing from the file is printed." Any save failure behaved this way before, but D7 now makes it a normal outcome. The `--json` and MCP paths are correct.

**Fix:** buffer the text output until the save succeeds (as `--json` does), or relax the §12.1 sentence for a failed write.

### 7. nit: cancellation and `--timeout` aren't checked while a large file is read and parsed
**Where:** the load/parse path before evaluation (`files::load` → `parse_doc`), which never calls `limits::check`.

**Scenario:** `huge.vx`, 1,500,000 declarations (32 MB). `vinex_check`, then `notifications/cancelled` 0.3 s later. The next call is answered at 8.9 s in debug; release takes about 1.1 s before the first check (`vinex --timeout 100ms check huge.vx`: 1.14 s). §15.6 limits the promise to "between evaluation steps", so this matches the spec. Noted because the phase asked whether a big loop never checks.

**Fix:** none needed for this phase. Optionally, `limits::check()` every N lines in the parser.

### 8. nit: timings in release, and one target mislabelled
**Where:** the draft Handover's timing table.

**Scenario:** the plan's rule is "debug build, median of 5 runs, unless the task says otherwise"; the table says "release build unless said". Task 6's target is "within +3%" in the plan but the table shows "within 5%". The measured 1.001× meets both.

**Fix:** either state why release was used (the ratios are what's compared) or add the debug numbers, and correct task 6's target.

**Recorded deviations, no finding:** case 17a's response is about 86 KB (the 1,000 changes appear in both `content` and `structuredContent`), not under 64 KB, and the test bound is raised to 128 KB. The cap behaves as designed. This is listed for the human in the notes.

## Resolution

Fix commits `865ee29..34b3838`. Each of `865ee29..85d8fa2` was gated (`git rebase --exec /private/tmp/m5p4/gate.sh 7cfee53`, all PASS). `40f3e8f` and `34b3838` were each gated before they were committed. The head has 880 tests. There were no blockers, so there was no re-review.

- **CI red on `85d8fa2`**, fixed in `40f3e8f`. On Windows:
  - Case 18 took 2.06 s at best of three. Reading and parsing alone take about 2 s there, so the case is now bounded by the same call with `--timeout 1ms`, plus 1 s. It was seen red with the timeout tripping 1.5 s late.
  - `caps` differed from the CLI. The default 30 s limit ran out under load, against a CLI that has no limit, so `caps` now runs with `--timeout 10m`.

  On `62bfa0e`, `max-output-before-memory` timed out on ubuntu and macos. `m5_acceptance` started every case at once, which overloaded the runners. `34b3838` runs the cases on a pool of CPU-count workers, and CI was green on it.

  On macOS, a `printf … | grep -q` broken-pipe race in `draft-release.sh` (an existing script) failed one test. It isn't fixed here and is listed in the Handover for the human.

- **CI red on `7cfee53`** (not a finding; found after the review started): `865ee29`. Run 49094553788 was red on all three `gates` jobs, in `m5_acceptance`:
  - `ping-while-a-call-runs`: 273–293 ms against 200 ms.
  - Case 18: 2.18–2.40 s against 2 s. The file is read and parsed before the first step.
  - Case 23a on Windows: the serving line was counted before it left the pipe.

  The fixes:
  - The ping case keeps the fastest of three tries and requires every ping to be answered before call 1. With the calls run inline, it fails: "call 1 was answered before the pings".
  - Case 18 keeps the fastest of three calls. With the timeout tripping 2.1 s late, it fails.
  - Case 23a waits for the serving line before counting.

  CI run 49096487610 on `865ee29` was green.
- **1 (should-fix), fixed in `ef91260`.** `Step::Refused { key, line }` carries the error for a `tools/call`, and `serve` writes it only when no call holds the id. Otherwise it logs the same "ignored a tools/call reusing the id" line. The era rows and the -32600 rows go through it too. Case 23b now sends an unknown tool and `arguments: [1]` with id 1 while call 1 runs, and requires three stderr lines and one response, the calculation's. That was seen red first: the `-32602` came back with id 1.
- **2 (should-fix), fixed in `80c8be1`.** Reading stops once a limit is exceeded (`doc.rs` checks every 1,024 lines and rows), so a file read in part lacked the table. With `--timeout 1ms`, the error was `no table t`, not `t[1].value: …`. `set`'s usage errors now report `ran_out` first; `get` and `eval` already did. Two tests were each seen red: the CLI test `set_out_of_time_selecting_a_row_is_a_resource_error` (exact stderr, exit 2, file unchanged) and the MCP case `set-out-of-time` (`resource`, `file` `"m.vx"`, the MCP message, file unchanged).
- **3 (should-fix), fixed in the Handover commit.** The Handover has the per-commit table for the 8 phase commits and the 5 fixes, the test counts (879 at the phase tip, 880 at the head), the CI run URLs and the red run, plus the timings, the seen-red evidence and the deviations.
- **4 (nit), documented in `85d8fa2`.** §15.6 now says that a response the client hasn't read when the server exits may be cut short, and that a client reads stdout until it closes. A bounded wait for the output lock wouldn't help the scenario: a client that reads nothing until the exit leaves the writer blocked on a full pipe for as long as the server waits. Waiting forever is the hang the end-of-input bound exists to prevent.
- **5 (nit), fixed in `85d8fa2`.** §15.1 now says the server answers the calls it has received "for at most one `--timeout` (§15.6)".
- **6 (nit), fixed in `902973d`.** On the CLI, `set` saves before it prints. MCP still builds its result first and writes after it. `set_write_refuses_to_write_a_file_changed_since_it_was_read` now uses `--get ltv` and requires an empty stdout; it was seen red with `ltv = 966.67 USD    (was 725 USD)`.
- **7 (nit), not changed.** §15.6 promises cancellation and `--timeout` only between evaluation steps. The parser does check limits every 1,024 lines and table rows, and stops reading once one is exceeded. The time before the first check is the read of the file and its split into lines. Checking inside those is a later phase's change if it's wanted; it's out of this phase's tasks.
- **8 (nit), fixed in the Handover.** Each timing row now names its build and its number of runs, and the Handover says why tasks 1–4 and 6 were timed on release builds: their targets are ratios between two runs of one build, and the 1,000-write loops take minutes in debug. They weren't re-measured in debug. Task 6's target now reads +3%, which the measured 1.001× meets.
