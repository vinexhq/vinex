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
- [ ] 100,000-row table `t` with `a` (0 in row 1, 1 elsewhere) and
      `run = prev(run) ?? 0 + 1 / a`: `vinex get f.vx 't[-1].run' --json` → 20 frames of
      kind `cell`, the last `t[1].run`, `cause_omitted` 99,979 — case 13
- [ ] `fn f(x) = 1 / x` / `y = f(0)`: `get y --json` → diagnostic at 2:11, `cause`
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
- [ ] `vinex eval "5 / 1 s"` → `5 s^-1`; `vinex eval "4%/month" --json` → `"unit":
      "month^-1"`, `"display_hint": "percent"`, `"display": "4%/month"`
- [ ] a data cell `5 s^-1` reads back as the number 5 s^-1 — case 15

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
- [ ] cases 13–15 delivered; 3 and 6 fully delivered
- [ ] gates green; SPEC §11.2, §12.2, §12.3, §14.3 updated
- [ ] POC, timings and differential run reported; user-visible deviations listed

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
