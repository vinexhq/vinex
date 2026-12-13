# Phase 4: Writing tools, limits, cancellation

## Context

Milestone M5, "Agents (MCP)" (roadmap `plans/roadmap-0.1.md`), makes vinex usable by
agents: `vinex mcp --root <dir>` serves six tools over the Model Context Protocol on
stdio, each running one CLI command and returning that command's `--json` report. The
signed-off design is `plans/m5-agents-mcp.md` (signed off 2026-12-12, every
recommendation taken). This file holds everything phase 4 needs; you don't need to read
the design or the other phases.

Phase 4 adds the two tools that **write**, and makes the server safe while they do:

- `vinex_set` (a what-if, or a saved change with `write: true`) and `vinex_calc`
  (recompute and rewrite a file's results), both annotated destructive;
- the write rules of MCP: the path is resolved and checked again just before saving,
  the result is built before anything is written, and (design D7, **for the CLI too**) a
  write is refused when the file changed since vinex read it;
- D15's cap on `calc`'s `changes` list, so a 100,000-row `calc` works over MCP;
- a worker thread: calls run one at a time off the reader thread, at most 16 wait,
  a duplicate in-flight `id` is ignored, `notifications/cancelled` stops a call, end of
  input answers what was received within one `--timeout`, a closed stdout ends quietly;
- `publish.yml`'s `publish-npm` and `verify-npm` jobs, their logic in scripts tested
  offline.

**Preconditions (phases 1–3, reviewed and closed):**
- `src/commands.rs` holds `eval`, `get`, `check` and `inputs`, writing to an `Output`
  (CLI streams, or an MCP buffer capped at `--max-output`) and worded by a `Surface`
  (`Cli` or `Mcp`). `set` and `calc` are still in `src/main.rs` (`cmd_set`; `calc` is
  `cmd_check` with `calc: Some(_)`). If phase 3 moved `cmd_check` whole, its `calc`
  path is already in `src/commands.rs`: then task 3 only wires the tool. Say which in
  the Handover.
- `src/mcp.rs`: `Server::handle_line(&mut self, &[u8]) -> Vec<String>` (the synchronous
  core) and `serve_stdio` (reads stdin, **runs calls inline on the reader**, writes
  responses); both eras (2026-07-28 per request; `initialize` at 2025-11-25/2025-06-18);
  the error table; the wire rules (notifications other than `cancelled`/`initialized`
  never run; client responses ignored; ids compared with their type; errors without a
  readable `id` carry none). End of input and `EPIPE` already exit 0 for the inline loop
  (cases 4, 4a, 4b).
- `src/root.rs`: root checks (D6's refused set) and request paths (§4.2 steps 1–8 below),
  used by every tool that names a `file`.
- `src/tools.rs`: the tool table (name, title, description, `inputSchema`, annotations,
  CLI form), argument checking (§3.4's pattern), the D15 caps for `errors`, `warnings`
  and a diagnostic's `names`.
- `src/limits.rs`: per-call reset of steps and the deadline (case 16 passes); MCP's
  `resource` wording (`restart vinex mcp with a higher --max-steps`, …).
- `tests/mcp.rs` with the `Mcp` helper (`tests/common/mod.rs`: `call(request) -> Json`
  waiting up to 10 s or a given time, `send_raw`, `notify`, `silent_for(ms)`,
  `close() -> Out`), schema validation of every line, and the `PENDING` list.
- `scripts/npm-publish.sh` (phase 2: `npm-publish.sh [--expect <file>] <dir> <version>
  <dist-tag>`, platform packages first, waits, then `vinex`; tested offline with a stub
  `npm` in `tests/scripts.rs`).
- The branch `feat/mcp-server` is a draft pull request (since phase 2).

**Depends on:** phases 1–3. Not on H2 (the human's first npm publish): `publish-npm` is
only defined here; it first runs at H6.
**Base:** the tip of `feat/mcp-server` after phase 3's review fixes.

**Not in this phase:** `vinex agent-instructions`, SPEC §15.3's schema blocks, §15.7,
§15.8, the fuzz target, the README, the version bump and **the CHANGELOG** (all phase 5);
Homebrew (phase 6).

## Rules

- `CLAUDE.md` and `.claude/rules/` apply. **Strict TDD**: one failing test, seen failing
  for the right reason, then the least code; one behaviour per cycle. A test that passes
  at once is made to fail by breaking the code briefly before it is trusted.
- **Every commit:** `git commit -s`, format `<type>(<scope>): <description>` (e.g.
  `feat(mcp): vinex_calc`), configured identity (Vinicius Dacal), body ending with
  `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>` (the `Signed-off-by` follows
  it). Never bare `git stash`.
- **Gate before every commit** outside `plans/`, `reviews/`, `.claude/` and `CLAUDE.md`.
  Save it outside the repository, see it exit non-zero once with a step made to fail, then
  commit with `<gate> && git commit -s …`:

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

  Never pipe gate output through `tail`/`head`. Before review, check every commit of the
  phase with `git rebase --exec '<gate>' <phase base>`.
- **SPEC.md changes in the same task as the behaviour** (the texts are inline below).
- **No panics on user input; no unbounded recursion or quadratic paths.** Every task
  that walks a collection names its N × M shape and target time; the implementer times
  it before review and records the numbers in the Handover (debug build, median of 5
  runs, unless the task says otherwise).
- **Tests never touch the developer's machine**: scratch directories, a scratch `HOME`
  for the server, `isolated()` (`tests/scripts.rs`) for scripts.
- **Agents never** dispatch a workflow, approve an environment, push a tag, publish
  anything, log in to npm or hold a publishing credential. `publish-npm` and `verify-npm`
  run for the first time at the human's gate H6 (after the PR merges).
- No new crate dependency.
- List user-visible deviations from this plan at the end of the phase.

## Reference material (inline)

### The two tools

Tool table rows (`src/tools.rs`; `tools/list` returns the six tools in this order:
`vinex_eval`, `vinex_get`, `vinex_set`, `vinex_check`, `vinex_calc`, `vinex_inputs`):

| Tool | Runs | Writes | `readOnlyHint` | `destructiveHint` | `idempotentHint` | `openWorldHint` |
|---|---|---|---|---|---|---|
| `vinex_set` | `vinex set <file> <t>=<v>… [--rate "<C>=<r>"]… [--get <g>]… [--write] [--force]` | with `write` | `false` | `true` | `true` | `false` |
| `vinex_calc` | `vinex calc <file> [--check]` | unless `check` | `false` | `true` | `true` | `false` |

Each has a `title` (`Set inputs (what-if)`, `Recompute results`; wording, not contract).
`vinex_set` is destructive because it can overwrite an input or, with `force`, a formula;
`vinex_calc` because MCP's `destructiveHint` is false only when "the tool performs only
additive updates", and `calc` replaces `# =>` text, removes annotations (`"removed":
true`) and overwrites computed cells (a `# =>` a person typed as a target is
overwritten). Both stay idempotent: a second identical call changes nothing.

`inputSchema`s, exactly (JSON Schema 2020-12; property `description`s are wording):

```json
{"name": "vinex_set", "inputSchema": {
  "type": "object",
  "properties": {
    "file": {"type": "string", "description": "A .vx or Markdown file under the root"},
    "assignments": {"type": "object", "additionalProperties": {"type": "string"},
                    "description": "Target → value, both text: {\"churn\": \"3%/month\", \"customers[2].seats\": \"14\"}"},
    "rates": {"type": "object", "additionalProperties": {"type": "string"},
              "description": "Currency → rate: {\"EUR\": \"1.10 USD\"}"},
    "get": {"type": "array", "items": {"type": "string"},
            "description": "Values or expressions to show after the change, with what they were"},
    "write": {"type": "boolean", "default": false, "description": "Save the change to the file"},
    "force": {"type": "boolean", "default": false, "description": "Allow overriding formulas and computed cells"}
  },
  "required": ["file"],
  "additionalProperties": false}}
{"name": "vinex_calc", "inputSchema": {
  "type": "object",
  "properties": {
    "file": {"type": "string", "description": "A .vx or Markdown file under the root"},
    "check": {"type": "boolean", "default": false, "description": "Write nothing; list what would change"}
  },
  "required": ["file"],
  "additionalProperties": false}}
```

`outputSchema` of every tool (exists since phase 1):

```json
{"type": "object",
 "description": "A vinex JSON report, schema 1: https://github.com/vinexhq/vinex/blob/main/schema/v1.json",
 "properties": {"schema": {"const": 1}, "ok": {"type": "boolean"},
                "errors": {"type": "array"}, "warnings": {"type": "array"}},
 "required": ["schema", "ok", "errors", "warnings"]}
```

Mapping to the command:
- `assignments` → `<target>=<value>` arguments **in the order the object lists them**
  (the request reader keeps key order). A repeated key is already a protocol error
  (`-32600`), so "assigned more than once" arises only from two targets naming the same
  cell, as on the CLI.
- `rates` → one `--rate "<code>=<rate>"` per key, in order.
- `get` → `--get` per item; `write` → `--write`; `force` → `--force`; `check` →
  `calc --check`.
- `vinex_calc` takes one `file` (the CLI takes several); its result still has `files: [
  … ]`, one entry.

### Results

- `structuredContent` is the report the command prints with `--json` (SPEC §14.3), the
  same bytes as the CLI's for the same file and arguments, except §3.5's rewordings and
  report lists over 1,000 items (D15). `content` is one `text` item holding the same
  JSON. `isError` is `true` exactly when `ok` is `false`.
- `vinex_calc` with `check: true` and stale results (CLI exit 3) is **not** an error:
  `isError: false`, `files[0].changes` lists them, nothing is written.
- **D15, the `changes` cap (this phase's part):** in an MCP result, a `calc` file entry's
  `changes` longer than 1,000 keeps its first 1,000, and the entry gains
  `"changes_omitted": <count left out>`, **present only when above 0** (so short results
  stay byte-equal to the CLI's; unlike `cause_omitted`, which is always present). All
  changes are still written; the file is the record. The cap is applied to the list
  **before** it is serialised (never build 100,000 entries' JSON to throw most away). The
  CLI never caps.

Example, §1.2 of the design (case 9):

```
→ {"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"vinex_set","arguments":{"file":"pricing.vx","assignments":{"churn":"3%/month"},"get":["ltv"]}}}
← structuredContent: {"schema":1,"ok":true,"errors":[],"warnings":[],"values":{"ltv":{"value":{"display":"966.67 USD","display_hint":null,"exact":true,"fraction":"2900/3","type":"number","unit":"USD","value":"966.6666666666666666666666666666667"},"was":{"display":"725 USD","display_hint":null,"exact":true,"fraction":"725/1","type":"number","unit":"USD","value":"725"}}},"written":false}
   isError: false
```

### Argument errors (§3.4, this phase's rows)

A `usage` request-error result (`isError: true`, the error's `file` `null`), checked
before anything is read, through the existing checker in `src/tools.rs`:

| Arguments | `message` | `hint` |
|---|---|---|
| `vinex_set` `{"file":"p.vx","assignments":{"churn":"3%"},"wrte":true}` | ``vinex_set has no argument `wrte` `` | `its arguments are file, assignments, rates, get, write and force` |
| `vinex_set` `{"file":"p.vx","assignments":{"seats":14}}` | `` `assignments.seats` must be text, not a number `` | `write it as text: "14"` |
| `vinex_set` `{"file":"p.vx"}` (or `assignments` `{}` and no `rates`) | `nothing to set: give assignments or rates` | — |
| `vinex_calc` `{"file":"p.vx","check":"yes"}` | `` `check` must be true or false, not text `` | `its arguments are file (text) and check (true or false)` |

Case 24 also checks phase 3's two `vinex_get` rows (``vinex_get needs `file` `` / `its
arguments are file (text) and names (a list of text)`; `` `names` is empty `` / `give
at least one name or expression`), which must still pass.

### Messages that name CLI syntax (§3.5, this phase's rows)

Worded by `Surface` (wording, not contract):

| Where (today in `src/main.rs`) | CLI | MCP |
|---|---|---|
| `nothing to set` | ``nothing to set: give `name=value` or --rate`` | `nothing to set: give assignments or rates` |
| a formula target | `` `ltv` is a formula, not an input; use --force to override it `` | `` `ltv` is a formula, not an input; set "force": true to override it `` |
| a computed column | `` `customers.mrr` is a computed column; use --force to write a per-row override `` | `` `customers.mrr` is a computed column; set "force": true to write a per-row override `` |
| a rate named in a message | `` `--rate EUR` `` | `` `rates.EUR` `` |
| a malformed rate | ``--rate expects "EUR=1.10 USD", got `…` `` | ``rates expects {"EUR": "1.10 USD"}, got `…` `` |
| `set --write` status (stderr, text mode) | ``saved p.vx; run `vinex calc p.vx` to update annotations`` | none (`written: true` says it) |

The `stale-annotation` hint (``call vinex_calc with {"file": "pricing.vx"}``) and the
`resource` hints were worded in phase 3.

### Writes (design §4.3, D7)

`vinex_set` with `write: true` and `vinex_calc` without `check` write through M1a's
engine, `files::save` (atomic replace, permissions/ACLs/xattrs kept, in-place fallback
for hard-linked files, symlink and read-only refusals checked before evaluating). In
this order, after evaluation:

1. **The result is built first**, whole, within `--max-output`: an output limit, a
   resource limit or a cancellation stops the call while nothing has been written.
2. **Last limits check:** `limits::check()` (time and cancellation). False → nothing
   written; `resource` (or, if cancelled, no response at all).
3. **Re-resolution (MCP only):** §4.2 steps 3–5 (below) run again on the request's
   `file`; the resolved file must still have the identity it had when read, and the root
   still its identity. Otherwise `error[path]`, nothing written:
   `` `pricing.vx` was moved or replaced since vinex read it; nothing was written ``,
   hint `run the command again`; for the root, `` the root `<root>` was moved or
   replaced; restart vinex mcp ``.
4. **The test hook** (debug builds only, `#[cfg(debug_assertions)]`): if
   `VINEX_TEST_PAUSE_BEFORE_SAVE_MS` is set to a number, sleep that many milliseconds.
   It executes nothing, reads nothing else, and doesn't exist in release builds.
5. **Save**, under the process-wide save lock (`static SAVING: Mutex<()>` in
   `src/commands.rs`, held for the whole of `files::save`; exit paths take it before
   exiting, so a write in progress always completes). Inside `files::save`, **D7, for
   the CLI too:** re-read the file (bounded at 50 MB, as `files::load` reads) and compare
   its bytes with the bytes vinex read. Different → `error[path]`, exit 2 on the CLI,
   nothing written:
   `` `pricing.vx` changed since vinex read it; nothing was written ``, hint
   `run the command again`. Then the replace.

D7 narrows the race; it doesn't close it: an edit saved between the re-read and the
rename (`ReplaceFileW` on Windows) is still lost, and SPEC says "checked just before
writing", not more. Likewise (written into SPEC §15.5 in phase 3): a process that renames
directories inside the root while a write is in flight can redirect that one write.

**The bytes vinex read:** `files::File` keeps `bom`, `lines` and `endings` exactly as
read, so the original bytes are `BOM? + Σ(line + ending)`. Add
`File::original_bytes(&self) -> Vec<u8>` (or compare streaming, without the copy) and a
unit test that it equals the file's bytes for: a BOM, CRLF, a lone `\r` last line, no
final newline, a Markdown file with prose and two blocks. If any case can't round-trip,
keep the read bytes' length and a SipHash of them in `File` instead, and say so in the
Handover. The re-read counts towards `--max-memory` (`limits::afford`).

**Request paths (§4.2, for reference; implemented in phase 3 in `src/root.rs`):**
1. refuse empty, `-`, NUL, and on Windows UNC/device/drive-relative/root-relative paths
   and any other `:`; 2. join a relative path to the root; 3. fold `.`/`..` lexically to
   choose the message only; 4. resolve fully (`canonicalize`), and on failure decide the
   message from the unfolded path's resolvable prefix; 5. containment by identity (an
   ancestor of the resolved path has the root's identity); 6. SPEC §14.6's file rules;
   7. after opening, the handle's own path (or identity) checked again; 8. the report
   names the file as given.

### Calls, the queue, cancellation, end of input (design §4.5, §2.2)

- **Threads.** The reader thread reads stdin and answers `initialize`, `ping`,
  `server/discover`, `tools/list` and protocol errors itself, at once, even while a call
  runs. It queues each `tools/call` for **one worker thread** (spawned with
  `std::thread::Builder::new().stack_size(vinex::STACK_SIZE)`, 32 MB). The worker runs
  calls one at a time in arrival order and writes each response when done. Both threads
  write through one `Mutex`-guarded stdout writer: one line per `write_all`, then
  `flush`; never `println!`.
- **The queue.** At most **16 calls wait** (the running call is not counted). A
  `tools/call` arriving when 16 wait gets, at once from the reader:
  `{"jsonrpc":"2.0","id":<its id>,"error":{"code":-32603,"message":"16 calls are already waiting; send the next one when one is answered"}}`.
- **Duplicate in-flight ids (R7).** A `tools/call` whose `id` equals that of a call
  waiting or running (same type and value: `"1"` is not `1`) is **ignored**: not run, no
  response, one line on stderr (`vinex mcp: ignored a tools/call reusing the id 1 of a
  call in progress`). The earlier call is unaffected. Keep the in-flight ids in a
  `HashSet` keyed by the typed id: O(1) per call.
- **Cancellation.** `notifications/cancelled` with `params.requestId` naming:
  - a waiting call → it is removed from the queue; no response;
  - the running call → its cancel flag is set. `limits` gains `Exceeded::Cancelled` and a
    per-thread cancel flag (`Arc<AtomicBool>`, installed by the worker for each call,
    e.g. `limits::set_cancel(Option<Arc<AtomicBool>>)`); `limits::step` and
    `limits::check` read it (one relaxed atomic load) and return `false` with
    `Exceeded::Cancelled`, so evaluation stops at its next step. `Exceeded::message`
    covers it (`` `{what}` was cancelled ``), though it is never sent.
  - **No response is ever sent for a cancelled call**, even when it had passed the last
    check (write step 2) and its save completed: 2026-07-28's stdio rule is that after a
    cancellation the server "MUST NOT send any further messages for it". The worker
    checks the call's flag before writing its response. A cancelled call either wrote
    nothing or wrote exactly what it was asked; the client is not told which.
  - a call not in progress (done, unknown, or an id of another type) → ignored.
- **End of input.** The reader stops reading and lets the queue run for **at most one
  `--timeout` in total** (30 s by default) from end of input; then it sets the running
  call's cancel flag, drops the waiting calls without responses, takes the save lock
  (so a write in progress completes) and the process exits 0. It never waits on a worker
  blocked anywhere but in `files::save` (a read of a dataless cloud file, a stalled
  network share): after the bound the process exits and the OS ends the thread. A call
  received before end of input, a `vinex_set` with `write: true` included, may run and
  write after the client has gone (end of input doesn't tell "closed" from "died").
- **stdout closed (`EPIPE`).** The first failed write to stdout ends the server: cancel
  the running call, drop the queue, take the save lock, exit 0, write nothing more.
- **Panics (backstop).** The worker runs each call under `catch_unwind` and answers
  `internal` (`internal error: …; nothing was written (please report this)`), then serves
  the next call.

### SPEC text (this phase)

**§15.3**, the tool table gains the two rows:

```markdown
| `vinex_set` | `vinex set <file> <target>=<value>… [--rate "<C>=<rate>"]… [--get <get>]… [--write] [--force]`, in the order the object lists them | when `write` is true |
| `vinex_calc` | `vinex calc <file> [--check]` | unless `check` is true |
```

and its annotations sentence reads: "`vinex_eval`, `vinex_get`, `vinex_check` and
`vinex_inputs` are `readOnlyHint: true`; `vinex_set` and `vinex_calc` are
`destructiveHint: true` (they replace text: `calc` rewrites and removes `# =>` results
and computed cells) and `idempotentHint: true`; every tool is `openWorldHint: false`."
(The per-tool schema blocks are phase 5's.)

**§15.4**, the caps bullet lists `changes` first: "A report list longer than 1,000 items
(`changes`, `errors`, `warnings`, a diagnostic's `names`) keeps its first 1,000, and the
object holding it gets `<list>_omitted`, the number left out, only when that is above 0.
What a call asks for is never cut (values, `vinex_inputs`' `inputs`, `vinex_check`'s
`overrides`): one too large for `--max-output` is `error[resource]`." Also: "`vinex_calc`
with `check` and stale results (exit 3) is not an error; its `changes` list them."

**§15.6**, whole:

```markdown
### 15.6 Calls, cancellation and limits

- Calls run one at a time, in the order received; at most 16 wait.
  `initialize`, `ping`, `server/discover` and `tools/list` are answered while
  a call runs.
- The limits of [§14.6](#146-limits-and-safety) apply to each call: its steps
  and its time (`--timeout` defaults to `30s` for `vinex mcp`); memory is the
  server's in use. `--max-output SIZE` (default `4M`) bounds a result's JSON.
  Running out of one is `error[resource]` and nothing is written: a call that
  writes builds its result before writing. Only server flags set the limits;
  a request can't change them.
- `notifications/cancelled` for a waiting call removes it; for the running
  call, stops it at its next evaluation step. No response is sent for a
  cancelled call. It writes nothing, unless it had started writing: then the
  write completes, still without a response, so a client that cancelled a
  writing call reads the file to know whether it was written.
- `--timeout` and cancellation act between evaluation steps: a call blocked
  reading a file (a network share, a cloud file being downloaded) isn't
  interrupted.
- When stdin closes, the calls received are answered for at most one
  `--timeout` in total; then the server cancels the rest and exits 0, without
  waiting for a call blocked reading a file. A call received before stdin
  closed may therefore write after the client is gone; when stdout is
  closed, nothing more runs.
```

**§15.2**, the `-32603` row: "16 calls are already waiting, or an internal error outside
a tool." The notification paragraph already says a `tools/call` reusing an in-progress
`id` is ignored (phase 1/3 wrote it; check it is there).

**§14.6, Writing**, after "a file swapped for a symlink or another file while vinex
works is refused and not written":

> So is a file whose content changed since vinex read it, checked just before writing
> (another program saved it): `` `model.vx` changed since vinex read it; nothing was
> written ``, exit 2. An edit saved in the instant between that check and the write is
> still lost.

**§14.6, resource table** (add what phases 1–3 didn't; check first): the time row
"Wall-clock time, for the whole command (for `vinex mcp`, per call) | none (`vinex
mcp`: `30s`) | `--timeout DURATION` (`30s`, `500ms`, `2m`)"; the steps row "Evaluation
steps, per file (per call for `vinex mcp`)"; a row "Size of an MCP result's JSON | `4M` |
`--max-output SIZE` (`vinex mcp` only)".

**§12.1 request-level table**, `path` gains "or a file changed since it was read" (the
MCP root clauses are phase 3's).

## E2E acceptance test (phase 4 part)

All in `tests/mcp.rs` (through the binary) unless marked CLI (`tests/cli.rs`). Each test
has a scratch root holding a copy of `examples/pricing.vx` as `pricing.vx`, with
`outside.vx` beside the root, a scratch `HOME`, and every server line validated against
the vendored MCP schema of its revision. Generated models:

- **prev model** (`N` rows, written by the test into the root):

  ```text
  # vinex 0.1
  table t
  | value | balance = (prev(balance) ?? 0) + value |
  | - | - |
  | 1 |  |
  | 2 |  |        (row i: value = i % 97 + 1, computed cell blank, so calc writes it)
  ```

- **wide model** (case 17a, 100,000 rows, up to date as written; check with
  `vinex calc --check` exit 0 in the test's setup):

  ```text
  # vinex 0.1
  rate = 2
  table t
  | a | b = a * rate |
  | - | - |
  | 1 | 2 |        (row i: a = i, b = 2 * i)
  ```

| # | Input | Expected |
|---|---|---|
| 5b | `initialize` (2025-11-25), `notifications/initialized`, `tools/list` | exactly six tools, names in the order `vinex_eval`, `vinex_get`, `vinex_set`, `vinex_check`, `vinex_calc`, `vinex_inputs`; annotations as the table above (`vinex_calc` `destructiveHint: true`), the read-only four `readOnlyHint: true`, all `openWorldHint: false`; `vinex_set`'s and `vinex_calc`'s `inputSchema` equal to the blocks above |
| 6b | `tools/list` with `_meta` `{"io.modelcontextprotocol/protocolVersion":"2026-07-28","io.modelcontextprotocol/clientCapabilities":{}}` | the same six tools, with `resultType`, `ttlMs` `3600000`, `cacheScope` `"public"` |
| 9 | `vinex_set` `{"file":"pricing.vx","assignments":{"churn":"3%/month"},"get":["ltv"]}` (roadmap) | `isError: false`; `structuredContent` byte-equal to the example above (`values.ltv.value.display` `966.67 USD`, `values.ltv.was.display` `725 USD`, `written: false`); `pricing.vx` byte-identical |
| 14 | `vinex_set` `{"file":"pricing.vx","assignments":{"churn":"3%/month"},"write":true}`, then `vinex_calc` `{"file":"pricing.vx"}` twice, then `vinex_check` `{"file":"pricing.vx"}` | `set`: `written: true`, no status text anywhere; first `calc`: `isError: false`, `files[0].changes` the stale annotation lines (`ltv` to `966.67 USD`, `ltv_cac`), entries equal to the CLI's for the same file; second `calc`: `changes` `[]`; `check`: `ok: true` |
| 15 | `vinex_calc` `{"file":"pricing.vx","check":true}` on a stale `pricing.vx`; then `vinex_calc` `{"file":"in/link-in.vx"}` with `in/link-in.vx` → `../pricing.vx` (a symlink inside the root; Unix, and Windows where the test can create one) | first: `isError: false`, `changes` non-empty, file byte-identical; second: `isError: true`, `path`, message ``refusing to write through the symlink `in/link-in.vx`; run vinex on its target``; nothing written |
| 17a | wide model `big.vx`: `vinex_set` `{"file":"big.vx","assignments":{"rate":"3"},"write":true}`, then `vinex_calc` `{"file":"big.vx"}` (D15) | `isError: false`; `files[0].changes` 1,000 items, `files[0].changes_omitted` `99000`; the whole response line under 64 KB; then CLI `vinex calc --check big.vx` exits 0 (every row written); also: a `calc` with ≤ 1,000 changes has no `changes_omitted` member |
| 18 | server `--timeout 200ms`; `vinex_calc` on a 200,000-row prev model | within 2 s: `isError: true`, `resource`, message `` `model.vx` took longer than 200ms; restart vinex mcp with a higher --timeout ``; file byte-identical |
| 19 | server `--timeout 60s`; 20 `vinex_calc` calls (ids 1–20) on a 50,000-row prev model, written to stdin in one write | 3 or 4 responses with `-32603` and the queue message, each at once (4 if the worker hadn't taken call 1 off the queue when call 20 arrived); every other call answered with a result, in arrival order; the helper waits up to 120 s |
| 20 | server `--timeout 60s`; `vinex_calc` (id 7) on the 200,000-row prev model; after 100 ms `notifications/cancelled` `{"requestId":7}`; then `ping` | no line with `id` 7 within 5 s; `ping` answered `{}`; file byte-identical |
| 20b | server `--timeout 3s`; `vinex_calc` on the 200,000-row prev model; close stdin at once | exit 0 within 6 s; at most one response (a `resource` result); file byte-identical **or** fully rewritten (`vinex calc --check` exit 0), never partial |
| 20c | `VINEX_TEST_PAUSE_BEFORE_SAVE_MS=500` in the server's environment; `vinex_calc` (id 3) on a stale `pricing.vx`; `notifications/cancelled` `{"requestId":3}` 200 ms after the call | no line with `id` 3 within 3 s; the file written (`vinex calc --check pricing.vx` exit 0) |
| 23b | call `1` (`vinex_calc` on the 200,000-row prev model, server `--timeout 60s`) running; `notifications/cancelled` `{"requestId":"1"}`; a `tools/call` `vinex_eval` `{"expr":"1 + 1"}` with `id` `1` | exactly one response with `id` `1`, call 1's own `calc` result; one stderr line for the duplicate; the duplicate's `eval` never ran |
| 24 | §3.4's rows: the two `vinex_get` rows and the four rows above | each `isError: true`, code `usage`, `file` `null`, that `message` and `hint` |
| 25 | `VINEX_TEST_PAUSE_BEFORE_SAVE_MS=1000`: (CLI) `vinex calc pricing.vx` on a stale file, and (MCP) `vinex_calc` `{"file":"pricing.vx"}`; during the pause the test writes `x = 1\n` to `pricing.vx` | CLI: exit 2, stderr `` error[path]: `pricing.vx` changed since vinex read it; nothing was written `` with hint `run the command again`; MCP: `isError: true`, `path`, the same message (named as given); in both, `pricing.vx` is `x = 1\n` |
| 26 | cases 9 and 14 (and phase 1's 8): the CLI equivalent with `--json` (`vinex set pricing.vx churn=3%/month --get ltv --json`; `vinex set … --write --json`, `vinex calc pricing.vx --json`) on a fresh copy | `structuredContent` byte-equal to the CLI's stdout, after mapping §3.5's MCP-worded messages to the CLI's (none expected in these cases; if one appears, the Handover says which) |

**`PENDING` after this phase:** 5c, 6c, 27 only (phase 5 empties it). Each case above
leaves `PENDING` in the task that makes it pass; the test fails if a case passes while
still listed.

## Tasks

### Task 1: `vinex_set` without writing (cases 9, 24 partly, 26 for case 9)

**Files:**
- `src/main.rs` (modified: `cmd_set` moves out; clap and dispatch stay)
- `src/commands.rs` (modified: `set` behind `Output` and `Surface`)
- `src/tools.rs` (modified: the `vinex_set` row, its arguments, the mapping)
- `tests/mcp.rs` (modified)
- `SPEC.md` (modified: §15.3's `vinex_set` row)

**What to implement:** move `cmd_set` into `src/commands.rs` unchanged in behaviour (the
CLI's tests in `tests/cli.rs` still pass untouched); word §3.5's `set` messages by
`Surface`; add `vinex_set` to the tool table with the exact schema and annotations above;
map `assignments`/`rates`/`get`/`force` to the command in object order; `write: true` is
refused in this task with `internal` "not yet" only if needed to keep commits green, or
left out of the schema until task 4 (say which in the Handover; never ship a silently
ignored `write`).

**Timing (N × M):** `assignments` with 1,000 keys on `pricing.vx`-sized files: argument
mapping linear, the call within the CLI's time for the same 1,000 `name=value`
arguments + 10%.

**Acceptance criteria:**
- [x] case 9 passes; `pricing.vx` byte-identical afterwards
- [x] case 24's `vinex_set` rows (`wrte`, a number, nothing to set) pass
- [x] case 26 for case 9: byte-equal to `vinex set pricing.vx churn=3%/month --get ltv --json`
- [x] `vinex_set` `{"file":"pricing.vx","assignments":{"ltv":"1"}}` → `isError: true`, message `` `ltv` is a formula, not an input; set "force": true to override it ``
- [x] every existing `set` test in `tests/cli.rs` passes unchanged
- [x] 9 and the passing part of 24 leave `PENDING` (24 leaves in task 3)

### Task 2: D7 — refuse a write when the file changed since it was read (CLI; case 25's CLI half)

**Files:**
- `src/files.rs` (modified: `File::original_bytes`, the re-read and compare in `save`,
  `FileError` gains the case; unit tests)
- `src/commands.rs` (modified: callers; the debug-only pause hook before `files::save`;
  the `SAVING` lock)
- `src/main.rs` (modified: the remaining `files::save` caller, `calc`, if still here;
  the error's rendering if it lives here)
- `tests/cli.rs` (modified)
- `SPEC.md` (modified: §14.6 Writing, §12.1 `path`)

This is a signature change of `files::save` (it needs what was read: e.g.
`save(file: &File, text: &str)`), so every caller changes with it; five files.

**What to implement:** §"Writes" steps 4–5 above. `File::original_bytes` with its
round-trip unit tests (BOM, CRLF, lone `\r` last line, no final newline, Markdown). In
`files::save`, before creating the temporary file: re-read the path (bounded, 50 MB,
`limits::afford` for the size), compare with the original bytes; different → the new
`path` error. The hook: `#[cfg(debug_assertions)]`, reads only
`VINEX_TEST_PAUSE_BEFORE_SAVE_MS`, sleeps, nothing else. SPEC text above.

**Timing (N × M):** one re-read per write, ≤ 50 MB. Shape: CLI `vinex calc` on the
200,000-row prev model (about 4 MB written), median of 5 before and after: within +5%.
And `set --write` on `pricing.vx` 1,000 times in a loop: within +5%.

**Acceptance criteria:**
- [x] case 25, CLI half: exit 2, `` error[path]: `pricing.vx` changed since vinex read it; nothing was written ``, hint `run the command again`; the file is the other writer's `x = 1\n`
- [x] the same for `vinex set pricing.vx churn=3%/month --write` with the pause
- [x] without the env var, every existing write test passes unchanged; a release build (`cargo build --release`, checked once, recorded) contains no `VINEX_TEST_PAUSE_BEFORE_SAVE_MS` string (`strings`/`grep -c` = 0)
- [x] `original_bytes` unit tests, each seen failing first (break one ending)
- [x] `calc --check SPEC.md` passes with the new §14.6 sentence

### Task 3: `vinex_calc`, the `changes` cap, six tools (cases 5b, 6b, 14, 15, 17a, 18, 24, 26)

**Files:**
- `src/commands.rs` (modified: `calc` reachable from MCP, `check` flag)
- `src/main.rs` (modified: `calc`'s CLI path moves, if phase 3 didn't move it)
- `src/tools.rs` (modified: the `vinex_calc` row, its arguments, the `changes` cap)
- `tests/mcp.rs` (modified)
- `SPEC.md` (modified: §15.3 `vinex_calc` row and annotations sentence, §15.4 caps bullet)

**What to implement:** the `vinex_calc` tool with the exact schema and annotations;
`check: true` → `calc --check` (`isError: false` with stale results); writes go through
task 2's path (result built first, last `limits::check`, hook, save lock, `files::save`).
D15's `changes` cap applied to the change list before serialising, `changes_omitted`
only when above 0. `vinex_set` `write: true` stays for task 4 if task 1 held it back.

**Timing (N × M):** the wide model's 100,000 changes, one call: `vinex_calc` result
< 64 KB, and the call within the CLI `vinex calc big.vx`'s time + 10% (the cap must not
serialise the 100,000 entries). The 1,000-entry cap is a truncation, O(1) beyond the
list the command already built.

**Acceptance criteria:**
- [x] case 5b and 6b: six tools in order, annotations and the two schemas exact
- [x] case 14 (with task 1's `set`, `write: true` if available; otherwise the file is made stale by the test writing `churn = 3%/month` itself, and task 4 re-runs case 14 as written)
- [x] case 15: the `check` result and the symlink refusal, file byte-identical
- [x] case 17a: 1,000 changes, `changes_omitted` `99000`, response < 64 KB, `calc --check` exit 0 afterwards
- [x] case 18: `resource` within 2 s with the MCP-worded `--timeout` message, file unchanged
- [x] case 24 all six rows (including `vinex_calc` `"check":"yes"`)
- [x] case 26 for case 14's `calc` (byte-equal to `vinex calc pricing.vx --json` on an identical copy)
- [x] `PENDING`: 5b, 6b, 15, 17a, 18, 24 leave it (14 and 26 when fully as written)

### Task 4: Writing over MCP: `vinex_set` with `write`, re-resolution (cases 14 as written, 25 MCP half, 26)

**Files:**
- `src/commands.rs` (modified: the write path takes an MCP re-check callback)
- `src/root.rs` (modified: `recheck(request, read_identity) -> Result<(), PathError>`)
- `src/tools.rs` (modified: `write` accepted)
- `tests/mcp.rs` (modified)

**What to implement:** `vinex_set` `write: true` through the same write path as
`vinex_calc`. Before saving (step 3 above), `root::recheck` re-runs §4.2 steps 3–5 on
the request's `file` and compares the resolved file's identity with the one recorded at
read time, and the root's identity with the one at start; failures are `path` with the
messages above and nothing written. No status line over MCP (`written: true` says it).

**Timing (N × M):** re-resolution is O(path depth) per write; 1,000 `vinex_set`
`write: true` calls on `pricing.vx` in one session, total within 1,000 × the CLI's
`set --write` time + 10%.

**Acceptance criteria:**
- [x] case 14 exactly as written (set with `write: true`, two `calc`s, `check`)
- [x] case 25, MCP half: `isError: true`, `path`, `` `pricing.vx` changed since vinex read it; nothing was written ``; file is `x = 1\n`
- [x] with the pause hook, the test renames the root's `sub/` to `sub2/` and puts a symlink `sub → ../` in its place during the pause; `vinex_set` `{"file":"sub/c.vx",…,"write":true}` → `path`, `` `sub/c.vx` was moved or replaced since vinex read it; nothing was written ``; `outside.vx`-side files untouched (Unix)
- [x] case 26 for cases 9 and 14 byte-equal to the CLI's `--json`
- [x] 14, 25, 26 leave `PENDING`

### Task 5: The worker thread and the queue (cases 19, 23b; 4, 4a, 4b still pass)

**Files:**
- `src/mcp.rs` (modified: `serve_stdio` gets the reader/worker split, the shared
  writer, the queue, in-flight ids)
- `tests/mcp.rs` (modified)
- `tests/common/mod.rs` (modified, only if the helper needs `send_raw` of many lines in
  one write or a longer wait)

**What to implement:** §"Calls, the queue …" above, without cancellation: reader thread
answers non-call messages at once; `tools/call` queued (bounded 16 waiting, `-32603`
with the exact message beyond); the worker (32 MB stack) runs calls in order; one
`Mutex`-guarded writer, `write_all` + `flush` per line; duplicate in-flight ids ignored
with the stderr line (`HashSet` of typed ids, removed when a call's response is
written or dropped); `catch_unwind` backstop → `internal`. `Server::handle_line` stays
synchronous (the fuzz target of phase 5 uses it); the threading is only in `serve_stdio`.

**Timing (N × M):** queue admission, removal and the duplicate check are O(1) per call
(`VecDeque` + `HashSet`); 1,000 sequential `vinex_eval` `"1 + 1"` calls, each sent after
the previous response, in under 2 s (debug), as in phase 1; 1,000 calls sent in one
write with 16 waiting at most: every reply is `-32603` or a result, total under 4 s.

**Acceptance criteria:**
- [x] case 19: 3 or 4 `-32603` at once with the message above; the others answered in arrival order
- [x] while call 1 (a 200,000-row `calc`) runs, `ping` and `tools/list` are answered within 200 ms
- [x] case 23b: one response with `id` `1`, one stderr line, the duplicate never ran
- [x] a panic injected in a test-only tool path (`#[cfg(test)]` unit test of the worker loop, not the binary) yields `internal` and the next call is served
- [x] cases 4, 4a, 4b (end of input, `EPIPE`) still pass with the worker
- [x] 19 and 23b leave `PENDING`

### Task 6: Cancellation (cases 20, 20c)

**Files:**
- `src/limits.rs` (modified: `Exceeded::Cancelled`, the cancel flag read by `step` and
  `check`, `set_cancel`)
- `src/mcp.rs` (modified: `notifications/cancelled` for waiting and running calls; no
  response for a cancelled call)
- `src/commands.rs` (modified: the last `limits::check` before the hook and the save,
  if task 2 didn't already place it)
- `tests/mcp.rs` (modified)
- `SPEC.md` (modified: §15.6 whole, §15.2's `-32603` row)

**What to implement:** §"Cancellation" above. The worker installs a fresh
`Arc<AtomicBool>` per call; the reader sets it for a matching `requestId` (typed
match), or removes a waiting call. After a call returns, the worker writes its response
only if the flag is clear. `limits` unit tests: `step` and `check` return `false` with
`Exceeded::Cancelled` once the flag is set; a cleared flag costs nothing else.

**Timing (N × M):** one relaxed atomic load per `limits::step`. Shape: CLI `vinex calc
--check` on the 200,000-row prev model, median of 5, before and after: within +3%; and
`scripts/perf.py`'s cases unchanged within their limits (record the run).

**Acceptance criteria:**
- [x] case 20: no response for id 7 within 5 s; `ping` answered; file byte-identical
- [x] case 20c: no response for id 3; the file written (`calc --check` exit 0)
- [x] cancelling a **waiting** call: two slow calls, cancel the second while the first runs → only the first is answered
- [x] `notifications/cancelled` with `{"requestId":"7"}` for call `7` (integer) changes nothing: call 7 is answered
- [x] `limits` unit tests for `Exceeded::Cancelled`, seen failing first
- [x] SPEC §15.6 as above; `calc --check SPEC.md` passes
- [x] 20 and 20c leave `PENDING`

### Task 7: End of input with a worker, the save lock, `EPIPE` (case 20b)

**Files:**
- `src/mcp.rs` (modified: the bounded drain, exit paths take the save lock)
- `src/commands.rs` (modified: `SAVING` exposed to the exit path, if not already)
- `tests/mcp.rs` (modified)

**What to implement:** §"End of input" and §"stdout closed" above, with the worker: at
end of input, run the queue for at most one `--timeout` in total; then cancel the
running call, drop the rest without responses, lock `SAVING`, exit 0. On the first
failed stdout write: cancel, drop, lock `SAVING`, exit 0, write nothing more. Never join
the worker.

**Timing:** the drain is bounded by `--timeout` (case 20b: exit within 2 × 3 s). Shape: a
worker blocked on a read that never returns (a test-only stub behind `#[cfg(test)]`, or
a FIFO with no writer as the `file` on Unix): exit within `--timeout` + 1 s.

**Acceptance criteria:**
- [x] case 20b: exit 0 within 6 s, at most one response, file byte-identical or fully rewritten
- [x] case 4a with a `vinex_set` `write: true` before end of input: both responses and the file written (the "may write after the client is gone" rule, observed)
- [x] Unix: `vinex_get` `{"file":"fifo.vx"}` on a FIFO with no writer, server `--timeout 1s`, then close stdin → exit 0 within 2.5 s (refused as not a regular file by §14.6 is also a pass; record which)
- [x] case 4b (stdout closed) passes with a call running: exit 0, no panic on stderr
- [x] 20b leaves `PENDING`; `PENDING` is now 5c, 6c, 27

### Task 8: `publish-npm` and `verify-npm` (logic in scripts, tested offline)

**Files:**
- `.github/workflows/publish.yml` (modified)
- `scripts/npm-release.sh` (new)
- `scripts/verify-npm.sh` (new)
- `tests/scripts.rs` (modified)

**What to implement:**

`scripts/npm-release.sh <dir> <version>` (called by `publish-npm` after it downloads
the release's seven `.tgz` assets into `<dir>`):
1. exactly the seven expected tarballs are present (`vinex-<v>.tgz` and
   `vinexhq-vinex-<os>-<cpu>-<v>.tgz` for `darwin-arm64`, `darwin-x64`, `linux-x64`,
   `linux-arm64`, `win32-x64`, `win32-arm64`; use phase 2's names), else exit 1;
2. each verifies with `gh attestation verify <tgz> --repo vinexhq/vinex
   --signer-workflow vinexhq/vinex/.github/workflows/release.yml --source-ref
   refs/heads/main`, else exit 1 before anything is published;
3. the dist-tag from the version: `0.1.0-alpha.N` → `alpha`, `-rc.N` → `next`, no
   prerelease → `latest`; any other prerelease → exit 2;
4. `npm --version` ≥ 11.5.1 (trusted publishing needs it), else exit 1;
5. `scripts/npm-publish.sh <dir> <version> <dist-tag>`.

`scripts/verify-npm.sh <version>` (each `verify-npm` runner):
1. in a scratch npm cache (`npm_config_cache`), `npx -y vinex@<version> --version`
   prints exactly `vinex <version>`;
2. in a scratch project: `npm init -y`, `npm install --save-exact vinex@<version>`, then
   `npm audit signatures`; it must exit 0, report every installed package (on one
   runner: `vinex` and that runner's platform package, 2) as having verified registry
   signatures **and** verified attestations, and report none missing or invalid. The six
   runners together cover all seven packages.

`publish.yml` (both jobs follow the file's rules: `permissions: {}` at the top, per-job
permissions, `persist-credentials: false`, actions pinned by SHA):
- `publish-npm`: `needs: [tag, verify-release, verify-attestations]`; `environment:
  npm` (the human's approval; created by the human at H2); `permissions: contents:
  read, attestations: read, id-token: write`; `actions/setup-node` (pinned) with Node
  ≥ 22.14 (`node-version: 22`), `registry-url: https://registry.npmjs.org`; steps:
  checkout at the tag, `gh release download "$TAG" --repo vinexhq/vinex --pattern
  '*.tgz' --dir "$RUNNER_TEMP/npm"`, `sh scripts/npm-release.sh "$RUNNER_TEMP/npm"
  "$VERSION"`. No token: npm's trusted publishing uses the OIDC token; provenance is
  automatic.
- `verify-npm`: `needs: [tag, publish-npm]`, matrix on the six install-check runners
  (M4's), `permissions: {}`, Node set up as above, `sh scripts/verify-npm.sh "$VERSION"`.

Recovery (CONTRIBUTING "Releasing" gains it in phase 6): a wrong `vinex` version is
deprecated and the next published (the number can never be reused); a failed
`verify-npm` with a good release is a wrong check: re-run it.

**Tests** (`tests/scripts.rs`, `isolated()`, stub `npm`, `npx` and `gh` on `PATH` that
log their calls and print canned output chosen by an env var):
- `npm_release_publishes_with_the_alpha_tag_after_verifying_every_tarball`
- `npm_release_maps_rc_to_next_and_a_release_to_latest`
- `npm_release_refuses_an_unknown_prerelease`
- `npm_release_stops_before_publishing_when_an_attestation_fails`
- `npm_release_refuses_a_missing_or_extra_tarball`
- `npm_release_refuses_npm_older_than_11_5_1`
- `verify_npm_passes_when_version_signatures_and_attestations_check_out`
- `verify_npm_fails_on_a_wrong_version`
- `verify_npm_fails_when_an_attestation_is_missing`
- `verify_npm_fails_when_npx_fails`
- `verify_npm_exits_2_without_a_version`

**Acceptance criteria:**
- [x] the eleven tests pass, each seen failing first (break the script line it guards)
- [x] `publish-npm` and `verify-npm` contain no logic beyond downloading inputs and calling the scripts (review it)
- [x] `actionlint` (or the repository's existing workflow lint, if any) clean on `publish.yml`; recorded
- [x] the Handover states: these jobs run only at H6 and can't be seen red before it; the offline stub tests stand in (design-and-planning.md)

### Task 9: Close the phase

**Files:** this phase file (Handover) only; no code.

**What to do:** check `PENDING` is exactly 5c, 6c, 27; run `git rebase --exec '<gate>'
<phase base>` over every commit; record per-commit results, the test count and every
timing above; push to the draft PR (`git push`, never force without `--force-with-lease`)
and record the CI run's URL and per-job results; request the adversarial review (a fresh
agent, given `git diff <first>^..<last>`, this file and SPEC §12.1, §14.6, §15.2–15.6);
fix, re-gate, re-push; record the resolution.

**New CI checks:** none in this phase that can be seen red before a human gate.
`publish-npm` and `verify-npm` exist only in `publish.yml`, which runs when the human
publishes a release (H6); a pushed-then-dropped commit can't trigger them. Their logic is
covered by task 8's offline tests, which run in CI's existing test job. Everything else
in this phase is in `cargo nextest run`, already a CI check.

**Acceptance criteria:**
- [x] `PENDING` = `["5c", "6c", "27"]`
- [x] every commit of the phase green under the gate (count recorded)
- [x] the draft PR's CI run for the phase tip green, URL recorded
- [x] review file `reviews/m5-agents-mcp/phase-04-writing-tools.md` written, blockers and should-fix resolved

## Human gates around this phase

- **H2** (after phase 2: the human publishes alpha.1 to npm and configures trusted
  publishing, creating the `npm` environment) may or may not have happened; this phase
  doesn't need it. `publish-npm` names `environment: npm`, which H2 creates.
- **H6** (after the PR merges, by the human): the first `publish-npm` and `verify-npm`
  runs, for `0.1.0-alpha.2`. Agents prepare; the human approves the `npm` environment.

## Phase acceptance

- [x] Cases 5b, 6b, 9, 14, 15, 17a, 18, 19, 20, 20b, 20c, 23b, 24, 25, 26 pass; `PENDING`
      is 5c, 6c, 27
- [x] D7 holds for the CLI (`calc` and `set --write`) and MCP
- [x] SPEC §12.1, §14.6, §15.2–15.4 (this phase's parts) and §15.6 updated; `calc --check
      SPEC.md` passes
- [x] Timings of tasks 1–7 recorded and within their targets
- [x] Task 8's eleven script tests pass
- [x] Gate green on every commit; CI green on the pushed tip
- [x] Adversarial review resolved
- [x] User-visible deviations from this plan listed for the human (none expected)

## Handover

**Commits** (base `a15edbf`), every one signed off:

| Commit | Task | Gate (`git rebase --exec /private/tmp/m5p4/gate.sh a15edbf`) | Tests |
|---|---|---|---|
| `d633c72` feat(mcp): vinex_set, without writing | 1 | PASS | 858 |
| `0110c57` feat(cli): refuse to write a file changed since vinex read it | 2 | PASS | 862 |
| `69587a3` feat(mcp): vinex_calc, written once its result is built | 3 | PASS | 863 |
| `05bffd1` feat(mcp): vinex_set writes, and a write re-walks its path first | 4 | PASS | 864 |
| `d72d26f` feat(mcp): calls run on a worker thread, behind a queue of 16 | 5 | PASS | 865 |
| `8c839ad` feat(mcp): notifications/cancelled stops or removes a call | 6 | PASS | 866 |
| `9cf4d51` feat(mcp): the end of input is bounded by --timeout; exits wait for a write | 7 | PASS | 867 |
| `7cfee53` feat(release): publish-npm and verify-npm, their logic in scripts | 8 | PASS | 879 |

Review fixes (`git rebase --exec /private/tmp/m5p4/gate.sh 7cfee53`, over these only):

| Commit | Finding | Gate | Tests |
|---|---|---|---|
| `865ee29` test(mcp): time-bound cases hold on loaded CI runners | CI red on `7cfee53` | PASS | 879 |
| `ef91260` fix(mcp): a refused tools/call reusing a call's id is ignored too | S1 | PASS | 879 |
| `80c8be1` fix(set): out of time or memory is a resource error, not a usage one | S2 | PASS | 880 |
| `902973d` fix(set): the CLI saves before it prints the values set | N6 | PASS | 880 |
| `85d8fa2` docs(spec): end of input is bounded in §15.1; a line may be cut at exit | N4, N5 | PASS | 880 |
| `40f3e8f` test(mcp): case 18 bounded by a call out of time at once; caps unlimited | CI red on `85d8fa2` | PASS (gated before the commit; the only commit after the rebase) | 880 |
| `34b3838` test(mcp): the acceptance cases run as many at a time as there are CPUs | CI red on `62bfa0e` | PASS (gated before the commit) | 880 |

The gate is the full one: nextest, clippy, fmt, `calc --check SPEC.md`, the oracle, and
clippy for `x86_64-pc-windows-msvc`. `PENDING` is 5c, 6c, 27.
`calc_keeps_acls_and_extended_attributes` (the known macOS flake) passed on every commit; no test was retried.

**Timings** (macOS). The plan's default is a debug build, median of 5. Tasks 1–4 and 6
were measured on release builds instead (before and after interleaved; the number of runs
per row is given): their targets are ratios between two runs of one build, which a release
build gives as well, and the long `set --write` loops take minutes in debug. They were
not re-measured in debug. Tasks 5 and 7 are debug, as their targets are.

| Task | Shape | Before / CLI | After / MCP | Target |
|---|---|---|---|---|
| 1 | 1,000 assignments, `vinex_set` without `write` vs `set` (release) | CLI 0.051 s | MCP 0.048 s (0.94×) | ≤ CLI + 10% |
| 2 | `calc` on the 200,000-row `prev` model, D7's compare added (release, median of 5) | 0.526 s | 0.535 s (1.016×) | within +5% |
| 2 | 1,000 × `set pricing.vx churn=… --write` (release, median of 5) | 14.420 s | 14.490 s (1.005×) | within +5% |
| 3 | the wide model's 100,000 changes, one call (release) | `calc --json` 0.397 s | `vinex_calc` 0.287 s (0.72×) | ≤ CLI + 10% |
| 4 | 1,000 set writes on `pricing.vx` (release, median of 3) | CLI 14.381 s | MCP, one session, 13.003 s (0.90×) | ≤ CLI + 10% |
| 5 | 1,000 sequential `vinex_eval` `"1 + 1"` (debug) | | 0.904 s | < 2 s |
| 5 | 1,000 calls in one write (debug) | | 0.041 s: 41 answered, 959 refused with -32603 | < 4 s, 16 waiting at most |
| 6 | `calc --check` on the 200,000-row model, the cancel flag in `step` (release, median of 7) | 0.529 s | 0.530 s (1.001×) | within +3% |
| 7 | end of input with a call blocked forever, `--timeout 500ms` (debug, unit test) | | `serve` returned in 0.531 s | ≤ one timeout + slack |

- `scripts/perf.py --enforce aarch64-apple-darwin` on the task 6 release build: exit 0,
  every case at about 0.61× its observed median.
- The release binary holds `VINEX_TEST_PAUSE_BEFORE_SAVE_MS` 0 times (debug: 1): the
  pause hook is debug-only.
- Case 17a's response is 85,909 bytes (87,715 for the plan's wide model), not under
  64 KB: the 1,000 change entries are in both `content` and `structuredContent`. The cap
  is as designed; the bound in the test is 128 KB; design doc §7 has the note.

**Seen failing** (tdd.md):
- D7 (task 2): both CLI tests were red before the compare. The streaming compare's unit
  test failed with the compare reading only the first piece.
- Results built first (tasks 3, 4): calc-result-first and set-result-first wrote the file
  before; the two `…_out_of_time_once_its_report_is_built_writes_nothing` unit tests fail
  with `limits::check()` removed from `last_check`; case 25 fails with the re-print off.
- Recheck (task 4): moved-while-writing, root-moved-while-writing and
  relinked-while-writing (fails without the last directory's identity) were red first.
- Worker (task 5): ping-while-a-call-runs (the ping took 4.8 s); the panic unit test.
- Cancellation (task 6): cancel-a-waiting-call and cancel-names-the-id-with-its-type;
  the limits unit test (compile first, then behaviour).
- End of input (task 7): the blocked-call unit test (still serving after 5 s);
  exit-waits-for-a-write, red with the pause before the lock and with the exit not
  taking it.
- Two cases passed by timing alone and were strengthened to close stdin and check the
  exit, the output and the file: case 20 (task 5) and cancel-a-waiting-call (task 6).
- Task 8: all twelve script tests were red with the scripts missing. Then 22 guarded
  lines of `npm-release.sh` and `verify-npm.sh`, and 3 of the owner check, were each
  broken and their test seen red (`/private/tmp/m5p4/mut/t8.py`, `t8b.py`).
  `verify_npm_fails_when_npx_fails` stayed green with its guard removed (the version
  check caught it), so it now pins npx's message.

**Task 8: `publish-npm` and `verify-npm`.** These jobs run only when the human publishes
a release (H6); a pushed-then-dropped commit can't trigger them, so they can't be seen red
before it. The offline stub tests stand in (design-and-planning.md): twelve tests in
`tests/scripts.rs`, run by CI's existing test jobs. `actionlint` (Homebrew) on
`publish.yml`: exit 0, no output. `shellcheck` on `npm-release.sh`, `verify-npm.sh` and
`npm-publish.sh`: exit 0. Both jobs only download inputs and call the scripts.

**CI:**
- `7cfee53` (the phase tip), run [49094553788](https://github.com/vinexhq/vinex/actions/runs/49094553788):
  `gates` was red on all three runners, in `m5_acceptance`, each for a timing bound or a
  race under CI's load:
  - `ping-while-a-call-runs`: a ping took 273–293 ms, against 200 ms.
  - Case 18: 2.18–2.40 s, against 2 s, on macOS and Windows. Reading and parsing the
    200,000-row file come before the first step.
  - Case 23a on Windows: the serving line was still in the pipe when stderr was counted.

  fuzz, dco and package were green, and so were Release
  [49094553785](https://github.com/vinexhq/vinex/actions/runs/49094553785), Dependencies
  [49094553807](https://github.com/vinexhq/vinex/actions/runs/49094553807) and npm alpha.1
  [49094553776](https://github.com/vinexhq/vinex/actions/runs/49094553776).
- `865ee29` fixes the three cases:
  - The ping case keeps the fastest of three pings, and requires every ping answered
    before call 1. It was seen red with the calls run inline.
  - Case 18 keeps the fastest of three calls. It was seen red with the timeout tripping
    2.1 s late.
  - Case 23a waits for the serving line.

  Its run, [49096487610](https://github.com/vinexhq/vinex/actions/runs/49096487610), was
  green on all jobs, as were Release, Dependencies and npm alpha.1.
- `85d8fa2`, run [49097963295](https://github.com/vinexhq/vinex/actions/runs/49097963295):
  `gates` was red on Windows and macOS. Ubuntu, dco, package, Release, Dependencies and
  npm alpha.1 were green.
  - Windows, case 18: 2.06 s at best of three. Reading and parsing alone take about 2 s
    on that runner.
  - Windows, `caps`: "errors differ from the CLI's". The server's default `--timeout
    30s`, under load, against a CLI that has no limit.
  - macOS: `draft_release_refuses_a_missing_or_unexpected_asset_before_calling_github`
    got an extra stderr line, `draft-release.sh: line 109: printf: write error: Broken
    pipe`. That is a race already in `printf … | grep -q` (also in `verify-assets.sh:78`):
    `grep -q` exits at its match while `printf` is still writing. It predates this phase,
    no test can make it happen on demand, and it isn't fixed here. **Listed for the
    human.**
- `40f3e8f`:
  - Case 18 now times the same call with `--timeout 1ms` (out of time at once) and
    requires the 200 ms call to take less than a second more. It was seen red with the
    timeout tripping 1.5 s late.
  - `caps` runs with `--timeout 10m` and prints both lists if it fails.

  Its runs were all green: CI
  [49099361949](https://github.com/vinexhq/vinex/actions/runs/49099361949) (gates on
  ubuntu, macos and windows; fuzz, dco and package), Release
  [49099361947](https://github.com/vinexhq/vinex/actions/runs/49099361947), Dependencies
  [49099361948](https://github.com/vinexhq/vinex/actions/runs/49099361948) and npm alpha.1
  [49099361966](https://github.com/vinexhq/vinex/actions/runs/49099361966).
- `62bfa0e` (the Handover commit), run
  [49100657832](https://github.com/vinexhq/vinex/actions/runs/49100657832): `gates` was red
  on ubuntu and macos. `max-output-before-memory` got no response within 10 s.
  `m5_acceptance` started every case at once, each with its own vinex, so a 3- or 4-CPU
  runner ran dozens of servers, and each push failed a different case's time bound.
- `34b3838` runs the cases on a pool of `available_parallelism()` workers. Locally that
  takes 32 s (35 s with 3 workers), as before. Its runs were all green: CI
  [49102297476](https://github.com/vinexhq/vinex/actions/runs/49102297476) (gates on all
  three OS, fuzz, dco, package), Release
  [49102297448](https://github.com/vinexhq/vinex/actions/runs/49102297448), Dependencies
  [49102297441](https://github.com/vinexhq/vinex/actions/runs/49102297441) and npm alpha.1
  [49102297497](https://github.com/vinexhq/vinex/actions/runs/49102297497).
- **No new CI check** in this phase, so there was nothing to see red on a dropped commit.
  `publish-npm` and `verify-npm` run only when the human publishes a release (H6): a
  pushed-then-dropped commit can't trigger them, and they can't be seen red before H6. The
  twelve offline stub tests in `tests/scripts.rs` stand in, and they run in CI's existing
  `gates` jobs (design-and-planning.md).

**Deviations from this plan.** User-visible (wording only):
- `vinex_set`'s hint lists the inputs typed and in the schema's order.
- A text given where another type is wanted reads "not a text", not the plan's "not
  text": `` `check` must be true or false, not a text ``.

Design claim, for the human:
- Case 17a's response is about 86 KB, not under 64 KB (above). The cap is unchanged.

Release CI (task 8), not user-visible:
- Under trusted publishing `npm whoami` has no login (npm's trusted-publishers page,
  read 2026-12-13: other commands "still require traditional authentication methods";
  `npm whoami` "is not a check of trusted publishing permissions"). Phase 2's owner check
  would have failed `publish-npm` at H6 for every release once `vinex` exists.
  `npm-publish.sh` gains `--owners-from <pkg>`, and `npm-release.sh` passes
  `@vinexhq/vinex-linux-x64`: an existing `vinex` must share an owner with the scope's
  package. This adds a 12th test (`npm_release_checks_the_owners_of_vinex_without_a_login`)
  and a 5th file to the task. Design §8.4 missed it.
- Node 24, not `node-version: 22`. Node 22 bundles npm 10, which step 4 refuses. Node 24
  is npm's own example and what the repository's other jobs use.
  `package-manager-cache: false`.
- `verify-npm` has `permissions: contents: read`, not `{}`: it checks out the tag for
  the script, as `verify-release` does.
- The tarballs keep phase 2's names, `npm-vinex.tgz` and `npm-vinex-<key>.tgz`, as the
  task says.
- The npm fixture's `script` helper runs through `isolated()` with a scratch `TMPDIR`.

Review fixes, user-visible:
- `vinex set … --write` on the CLI now saves before it prints. A refused write prints
  nothing (N6).
- A `set` out of time or memory is `error[resource]`, not `usage` (S2).
- A failing `tools/call` that reuses a call's id gets no response (S1).

Internal:
- `vinex_set`'s `write` was held back until task 4.
- Tasks 1 and 3 touched 6 files each. Task 3 added `root.rs` and `files.rs` for the
  walk-based `Dest`.
- On Unix the CLI's write engine works from a directory fd: `openat`, `renameat` and
  `unlinkat` in the file's held directory.
- D7 compares by streaming (a 64 KB `BufReader`, stopping at the first difference). It
  never reads past the original plus 64 KB, so it needs no `limits::afford`.
- The test pause hook runs inside the save lock (the plan put it before), so the exit's
  lock can be tested. The recheck and D7 follow it, inside the lock.
- Cases left `PENDING` at different times than planned: 20b, 25 and 15 earlier (task 3),
  17a and 24 later (task 4).
- Case 18's bound is relative, not the plan's 2 s: under 1 s more than the same call
  out of time at once. The ping case keeps the fastest of three, plus an ordering check.
  These are CI's load (see CI above).
- Case 17a's model starts at row 1, because row 0 never changes.
- Case 25 retries up to 3 times when vinex read the file only after the other write. So
  does the CLI helper `write_during_the_pause`, because a new binary's first launch is
  slow on macOS.
- `tests/common`'s id map keeps a request until its response arrives.
- A FIFO is refused by §14.6 at once ("vinex reads .vx and Markdown files; refusing
  `fifo.vx`"). The fifo case accepts that.
