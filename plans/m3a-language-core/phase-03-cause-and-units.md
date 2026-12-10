# Phase 3: Where errors come from, and units that read back

## Context

Milestone M3a, signed-off design `plans/m3a-language-core.md` (draft 3, D1–D13 as
recommended). Phases 1–2 delivered the JSON v1 envelope (diagnostics with `cause: []`) and
the §12.3 text layout everywhere. This phase fills **`cause`** (D1: an error is located
where it started; `cause` lists what it passed through to reach the reported value) and
makes **unit strings read back** (C15, D3: `5 / 1 s` displays `5 s^-1`, JSON `"s^-1"`).

Read in the design: **§1.1** Diagnostic (`cause`, frames, `cause_omitted`), Value (`unit`),
**§1.2** (`affects … (through …)`), **§5** rows "Cost of `cause` chains" and "Output size",
§2 row C15, §7 cases 13–15 (and 3, 6 — whose `cause`/`affects` parts case 14 owns).

**Rules.** `CLAUDE.md` and `.claude/rules/` (strict TDD; gates green before every commit:
`cargo test && cargo clippy --all-targets -- -D warnings && cargo fmt --all -- --check`,
`cargo run -q -- calc --check SPEC.md`, `cargo clippy --all-targets --target
x86_64-pc-windows-msvc -- -D warnings`). Commit trailer `Co-Authored-By: Claude Opus 5.5
<noreply@anthropic.com>`; don't push; never bare `git stash`. SPEC in the same phase. List
user-visible deviations at the end.

### `cause` (design §1.1, D1)

- Frames, nearest the reported value first: `{"kind", "name", "file", "line", "col"}`.
  `kind` `"value"` (located where its formula starts), `"cell"` (located at the cell: its
  row's line and the cell's column; named `t[2].b`), `"call"` (a user-function call the
  error came back from, named by the function, located at the call site).
- `[]` when the error started in the reported value's own formula outside any call; always
  `[]` in `check`/`calc` (one diagnostic per origin, every affected name in `names`).
- At most 20 frames: the 10 nearest the reported value and the 10 nearest the origin;
  `cause_omitted` counts those between.
- Error **values** (`values.x.error`) carry no `cause` (short ref).
- Text: `affects: total (through ltv)`, `(through f() at 2:5)`,
  `(through t[99999].run → … 99,979 more … → t[1].run)`.
- Implementation constraint (§5): a shared list, O(1) per value, cell or call the error
  passes through (one node prepended per boundary; the 10 frames nearest the origin kept
  with the list), output O(20) per diagnostic. Error values are memoised and shared, so the
  chain must not be copied per reader.

## Tasks

### Task 1: POC — chain representation and cost
**Files:**
- `src/value.rs` (`VxError` gains the shared chain)
- `src/eval.rs` (prepend a frame when an error value leaves a value, cell or call)
- `plans/m3a-language-core/phase-03-cause-and-units.md` (POC notes)

**What to implement:** the chain on a branch of the evaluator, then measure (release) the
two shapes below against the pre-phase build: time and peak memory. Record the design
chosen and the numbers in Notes before going on.

**Acceptance criteria:**
- [x] numbers recorded; time and peak memory within 1.1× of the pre-phase build on both
      shapes (or a recorded deviation with the reason)

### Task 2: `cause` in JSON and text
**Files:**
- `src/report.rs` (frames to JSON, `cause_omitted`, `(through …)` text)
- `src/main.rs` (`get`/`eval`/`set` diagnostics use the reported value's chain)
- `schema/v1.json` (`Frame` final)
- `SPEC.md` §12.2 (`cause`), §12.3, §14.3

**Acceptance criteria:**
- [x] 100,000-row table `t` with `a` (0 in row 1, 1 elsewhere) and
      `run = prev(run) ?? 0 + 1 / a`: `vinex get f.vx 't[-1].run' --json` → 20 frames of
      kind `cell`, the last `t[1].run`, `cause_omitted` 99,979 — case 13
- [x] `fn f(x) = 1 / x` / `y = f(0)`: `get y --json` → diagnostic at 2:11, `cause`
      `[{"kind": "call", "name": "f", "file": …, "line": 3, "col": 5}]`; `vinex get c.vx
      total` → last line `  affects: total (through ltv)` — case 14 (and the `cause` part of
      case 3, the `affects` part of case 6)

### Task 3: reciprocal units read back
**Files:**
- `src/units.rs` (`display`, `display_plural`: units with only negative exponents as
  `s^-1`, never pluralised)
- `src/value.rs` (JSON `unit` is a `unit_expr`: `"s^-1"`, `"month^-1"` for `4%/month`)
- `tests/cli.rs`
- `SPEC.md` §11.2, §14.3

**Acceptance criteria:**
- [x] `vinex eval "5 / 1 s"` → `5 s^-1`; `vinex eval "4%/month" --json` → `"unit":
      "month^-1"`, `"display_hint": "percent"`, `"display": "4%/month"`
- [x] a data cell `5 s^-1` reads back as the number 5 s^-1 — case 15

## Adversarial inputs to time (release; Notes, not assertions)
- Case 13 at 1,000,000 rows (`get --json` of the last cell, and of the whole column).
- 50,000 values each reading one error; `get --json` of all of them.
- `get t --json` on a 100,000-row table with an error in every cell (size and memory, as in
  phase 1).

## Differential check
Pre-phase vs phase build over SPEC.md, README.md, `examples/` and the fuzz corpora.
Expected differences: `cause`/`cause_omitted` in `get`/`eval`/`set` JSON, `(through …)` in
their text, `/s`-style units now `s^-1` in display, annotations and JSON. Any other change
is a regression.

## Phase acceptance
- [x] cases 13–15 delivered; 3 and 6 fully delivered
- [x] gates green; SPEC §11.2, §12.2, §12.3, §14.3 updated
- [x] POC, timings and differential run reported; user-visible deviations listed

## Notes (implementation)

### Task 1: POC — chain representation and cost
- **Design chosen.** `VxError` is now a link of a shared chain: `{info: Rc<ErrInfo>, link:
  Option<Link {frame, next: Rc<VxError>, len, end}>}`; `ErrInfo` holds `code`, `msg`,
  `hint`, `origin` (reached through `Deref`, so readers are unchanged). A frame
  (`value::Frame`: `Value(i)`, `Cell(t, r, c)`, `GridCell(g, r, c)`, `Call(site)`) is 16
  bytes; a link is one 64-byte allocation. `end` is the link 10 frames from the origin, so
  `cause()` walks at most 20 links whatever the length. Drop is iterative (a 1,000,000-link
  chain drops on a 64 KB stack).
- **Where frames are added** (one link per boundary, shared by every reader): a key
  (value, table cell, grid cell) finishing with an error is memoised as that error through
  itself; a data cell or unparsable formula read as an error (not memoised) gets its link
  when read; a user-function call returning an error gets a `call` link (`Task::Return`);
  every member of a cycle gets its own link. What a request *is* is reported without its
  own link: `ev.value(i)`, `ev.cell(..)`, and an expression whose whole value is a read of a
  key (`t[-1].run`, `ltv`) drop the head when it names that key (O(1): the link below is
  the error as it was). Columns are not frames.
- **Equality** of errors ignores the chain (same code, message, hint, origin).
- **Numbers** (release, Apple M-series, 2 runs each; pre-phase `3d91668` → POC):

| Shape | before | POC |
|---|---|---|
| 100,000-row `prev()` chain, row 1 an error: `get 't[-1].run' --json` | 0.20 s / 167 MB | 0.21 s / 173 MB |
| same file, `check --json` | 0.28–0.29 s / 251 MB | 0.29 s / 252 MB |
| same at 1,000,000 rows: `get 't[-1].run' --json` | 2.74 s / 1,689 MB | 2.79–2.82 s / 1,751 MB |
| 50,000 values `vN = e + N` reading `e = 1 / 0`: `get` of all, `--json` | 0.40 s / 188–189 MB | 0.40 s / 192 MB |

  All within 1.1× (worst: memory at 1,000,000 rows, 1.04×: one link per erroring cell).

### Task 2: `cause` in JSON and text
- `get`, `eval`, `set` (and `inputs`, which shares the code; an input reads nothing, so
  its `cause` is `[]`) fill `cause`/`cause_omitted` from the reported value's chain;
  `check`/`calc` keep `[]`. A table's or row's cell is reported without itself as head.
- Frames: `value` at the first byte of its formula (an override from `set` is in its
  `<value of x>` text: `file` null); `cell` at the cell's text, one space into an empty
  cell; a **grid** cell is kind `cell`, named `g.A1`, located at its formula (a literal
  grid cell: the `grid` line) — the design locates table cells only; `call` at the call.
- Text: each name in `affects` is followed by ` (through …)`, the **same frames as JSON**:
  up to 20, with `… 99,979 more …` between the 10 nearest the value and the 10 nearest the
  origin (the design's `(through t[9].run → … 99,979 more … → t[1].run)` shows one frame
  each side). A call is `f() at 3:5`; a call in a command-line expression
  `f() at <expr 2>:1:1`.
- A request that is a read of one value or cell (`ltv`, `t[-1].run`, `g.A1`) is reported
  as that value or cell (case 13's 99,979 needs it); `t[-1].run * 2` lists `t[100000].run`.
- Not followed: places an error passes inside a list (`x = [1, 1/0]`, `y = SUM(x)`: `y`'s
  `cause` is `[]`; a list item isn't a frame). Columns (`t.b` as a list) aren't frames
  either, but their cells are (`SUM(t.b)` → `[t[2].b]`). SPEC §14.3 says so.
- Schema: `Frame.line`/`col` are integers (never null); `cause` has `maxItems: 20`.
- `errors_json` writes each diagnostic as JSON text, and each frame's text once (frames
  are shared by up to 20 diagnostics in a chain): `get t --json` on a 100,000-row chain of
  errors went from 3.6 s / 2.4 GB (first version, `serde_json` trees) to 1.3 s / 0.7 GB,
  byte-identical (`21b66fa`). `inputs` dedups by the error's code and place, read from the
  value instead of its JSON.
- Existing tests updated for the new text: `affects: ltv (through churn)`,
  `affects: x, <expr 2> (through x)`, `affects: <expr> (through x)` (`tests/cli.rs`).

### Task 3: reciprocal units
- `Registry::display` writes a unit with only negative exponents as `s^-1`,
  `s^-1*m^-2` (factors in order); everything with a positive factor is unchanged
  (`km/h`). A number shows it after a space like any unit (`5 s^-1`, never plural). A
  percent keeps its per-form through `Registry::display_per` (`4%/month`, `4%/s/m^2`), its
  JSON `unit` `"month^-1"`. Messages that name such units change with them (`cannot
  convert month^-1 to %`).
- SPEC §11.2 gains the units bullet and an isolated example (`5 / 1 s  # => 5 s^-1`, a data
  cell `5 s^-1` equal to it); §14.3 says `unit` is a unit expression.

### Differential check (pre-phase `3d91668` vs phase end, release)
3,603 inputs: SPEC.md, README.md, `examples/`, and 600 files from each fuzz corpus (seeded
sample; `markdown` as `.md`). For each: `check --json`, `check`, `calc --check`, `calc -`,
and `get` of the first 10 top-level names, text and `--json` (18,624 runs). 239 runs
differ, every one in an expected class once normalised (new output with `cause` emptied
and ` (through …)` removed; old output with `/s`-style units rewritten as `s^-1`): `get`
text `cause` 88, `get --json` `cause` 51, `get --json` units 63, both 37 — and SPEC.md's
`check`/`calc`, where the pre-phase build disagrees with the new §11.2 example
(`5 s^-1` → `5/s`). No corpus file's `check`, `calc` or annotations changed. Not compared
mechanically: `eval`/`set` text (no corpus of command lines).

### Timings (release, Apple M-series, 2 runs each; pre-phase `3d91668` → phase end)

| Shape | before | after |
|---|---|---|
| case 13 at 1,000,000 rows: `get 't[-1].run' --json` | 2.72 s / 1,689 MB / 379 B | 2.79–2.83 s / 1,751 MB / 1,833 B |
| same file, `get 't.run' --json` (the whole column, a list: no diagnostics) | 3.72–3.89 s / 1,507 MB / 142 MB | 3.83 s / 1,568 MB / 142 MB |
| 50,000 values each reading one error, `get` of all `--json` | 0.40–0.42 s / 188–191 MB / 15.6 MB | 0.44–0.46 s / 155 MB / 18.7 MB |
| `get t --json`, 100,000 rows, an error in every cell (each its own origin) | 0.66 s / 372 MB / 42.0 MB | 0.64–0.65 s / 288–290 MB / 42.0 MB |
| `get t --json`, case 13's table at 100,000 rows (99,999 diagnostics of 20 frames) | 0.69–0.70 s / 360 MB / 42.2 MB | 1.33–1.73 s / 701 MB / 188.8 MB |

The last row's output is 4.5× larger by design (20 frames per diagnostic); its time
follows the output. `scripts/perf.py` gains the first and third shapes (report-only):
`python3 scripts/perf.py target/release/vinex --enforce aarch64-apple-darwin` → every case
within its limit (1,000,000-row error chain 2.82 s; 50,000 readers 0.51 s).

### Deviations
User-visible (beyond the design's text):
- **`(through …)` shows the same frames as JSON** (up to 20, `… N more …` between), not
  one frame each side of the gap as the design's example.
- **Calls in a command-line expression** are `f() at <expr 2>:1:1` in text.
- **Grid cells** are `cell` frames located at their formula.
- **A request that is a read of a value or cell is reported as it** (its own frame left
  out), in text and JSON.
- **Errors passing through lists are not followed** (`cause` `[]` there).
- `cause` in `inputs` too (always `[]` in practice: inputs read nothing).

Internal / process:
- Task 1's chain and the evaluator hooks were written before their tests ran red (it was
  the POC); each test of tasks 1–2 was then seen failing by breaking the code it covers.
- `scripts/perf.py` (not in a task's file list) gains two report-only cases.

### After the review (`974039b`..)
Fixes for B1, S1–S5, N1, N2 (see the review's Resolution). Changes to the notes above:
- Text `(through …)` follows the design: up to 3 places, else nearest → `… N more …` →
  first (N the true count between them, `99,997` in case 13's shape); JSON keeps 20.
- Grid cells are located at the cell (literal or formula), not at their formula.
- A request that is a read of one value or cell is named as it in `affects`.
- SPEC §14.3 says exactly which reads `cause` follows; `[]` means "no followed read".
- JSON output is printed part by part and the memory limit is checked while diagnostics
  are built: `get t --json` on a 300,000-row chain under `--max-memory 1G` peaks at
  1.08 GB (was 2.1 GB); `get t` (text) on the 100,000-row chain takes 0.69 s (was 25.9 s;
  pre-phase 9.5 s).

User-visible deviations from the design now: calls in a command-line expression are
`f() at <expr 2>:1:1`; grid cells are `cell` frames; errors held in lists, rows and tables
(and the rest of a cycle) aren't followed; `cause` in `inputs` (always `[]`).
