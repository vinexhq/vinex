# Phase 1: JSON envelope, values and diagnostics

- **Reviewer:** fresh adversarial agent (Claude Opus 5.5), not the author
- **Commits:** 034e8ab..84bec21 (`git diff 8451d68..84bec21`)
- **Date:** 2026-12-09

## Changes
- Cargo.toml, Cargo.lock (dev-dependencies `boon =0.6.1`, `serde_json/unbounded_depth`)
- schema/v1.json (new)
- SPEC.md (§11.1, §12.1, §14.3)
- src/main.rs, src/num.rs, src/report.rs, src/value.rs (modified)
- tests/common/mod.rs, tests/contract.rs (new); tests/cli.rs, safety.rs, text.rs, evaluator.rs (modified)
- plans/m3a-language-core/phase-01-json-envelope.md

## Gates
- [x] `cargo test`, `clippy --all-targets -D warnings`, `fmt --check`, `calc --check SPEC.md` re-run by the reviewer at 84bec21: all pass (Windows clippy not re-run)

## Checklist
- [x] Delivers what the phase file asks for (cases 1–5, 10, 16, 64; acceptance criteria hold)
- [x] TDD compliance: drift experiment below shows the suite fails on an extra field
- [ ] Matches SPEC.md: S1, S3, S4, S8 and N1 contradict or blur the new §14.3
- [ ] Edge cases: data cells (S1, S2), Markdown with no shared block (S4)
- [x] Errors: right code, location and hint (except S1)
- [ ] No panics, no quadratic paths: B1 and S5 are quadratic; no panics found

## What was tried
- A scratch validator (`/tmp/vx-m3a-p1/validator`, the helper's `schema` module copied
  verbatim, boon 0.6.1) run on about 120 hand-written invocations: every command;
  errors as values in tables, rows, lists, nested lists 256 deep, grids; dates at the
  range ends; `2^200`, `1e5000`, `1e-5000`, `2^-5000`, `9.99…e33` (rounds to `1e34`),
  inexact values, percent, per mille, units; `set` with `--write`, `--rate`, `--get`,
  `-`, `--force`, every usage refusal; `calc -`, `calc --markdown -`, `check - -`;
  multi-file `check`/`calc --check` with good, stale, error, missing, directory, UTF-16,
  empty and Markdown files; `--max-steps` / `--max-memory`; the 50 MB limit; CRLF and
  non-ASCII columns; `inputs` with sections and descriptions in an indented Markdown fence.
  Every output that is JSON validates against the closed overlay.
- A sweep over 600 randomly sampled fuzz-corpus files (calc, document, markdown, eval):
  `check`, `calc --check`, `inputs`, `get` of up to 7 names, `eval`. No crash, no
  invalid JSON from `check`/`calc`/`eval`, `ok == (errors == [])` always. Results are in
  S1, S4 and N7.
- Drift check: a scratch copy of 84bec21 with one extra field on diagnostics and on
  error refs. 2 unit tests and 8 `tests/cli.rs` tests fail with clear boon paths
  (`at '/values/t[1]/values/1' [S#/$defs/Value/oneOf]`), so the closed overlay catches
  drift.
- Pre-phase build (8451d68) used for the timings below, debug, same machine.

## Findings

### B1 — blocker: `inputs --json` is quadratic in the number of erroring inputs
- **Where:** `src/main.rs` `cmd_inputs`: `if !errors.iter().any(same)` for every
  input's error.
- **Scenario:** `x0 = 1/0` … `x{n-1} = 1/0` (one per line), `vinex inputs f.vx --json`:

  | n | 84bec21 | 8451d68 |
  |---:|---:|---:|
  | 5,000 | 6.6 s | 0.23 s |
  | 10,000 | 28.0 s | 0.46 s |
  | 20,000 | 118.7 s | 0.92 s |

  At 100,000 inputs it runs for most of an hour (no default `--timeout`). Rules: "no
  quadratic paths".
- **Fix:** dedupe with a `HashSet<(code, line, col)>` built from the static errors. Add
  this shape to `scripts/perf.py`.

### B2 — blocker: `scripts/perf.py` still expects the old envelope, so the enforced CI perf job fails
- **Where:** `scripts/perf.py:148-150`, case "1,000,000-row balance, `get --json t`",
  expected prefix `'{"errors":[],"ok":true,'`.
- **Scenario:** `vinex get --json balance.vx t` now starts with
  `{"schema":1,"ok":true,"errors":[],…`. `run_case` returns "wrong output", the case
  is marked FAIL, and on the three `enforce: true` CI targets `perf.py --enforce` exits 1.
- **Fix:** expect `{"schema":1,"ok":true,"errors":[],` and grep the repo (scripts,
  workflows) for other JSON consumers. The phase's differential check never ran the perf
  script.

### S1 — should-fix: errors from data cells have `file`/`line`/`col` null in `get`/`set`/`inputs`
- **Where:** `src/main.rs::locate` (origin `None`). The data-cell errors themselves have no
  origin (typed-column mismatch, out-of-range literal, invalid date, unit mismatch).
- **Scenario:** the table `| k: text | v: number | w: date |` with row `| b | x | nodate |`.
  `vinex get o.vx t --json` gives
  `{"code":"type","file":null,"line":null,"col":null,"names":["t[2].v"]}`, and the nested
  `error` ref has the same nulls. `check` puts the same error at `o.vx:6:1`. The fuzz
  sweep found it in 20 `get` runs (`column \`seat_price\` holds USD/month values, found
  text`, `cannot convert USD/month to USD`, …). This contradicts SPEC §14.3 ("`file` …
  is `null` only for usage and `internal` errors and for command-line expressions"). It
  also contradicts the phase note "An error with no origin (none today reach output
  without one)".
- **Fix:** give data-cell errors an origin (the cell's span, as `check` locates them).
  Add a contract or cli assertion on `get t --json` with a bad data cell.

### S2 — should-fix: `check`/`calc` merge different data-cell errors of a row into one diagnostic
- **Where:** `report::analyze` grouping by origin; the data-cell errors have none (S1).
- **Scenario:** the row from S1. `vinex check o.vx --json` gives **one** diagnostic:
  `type` at 6:1, message "column `v` holds number values, found text", names
  `["t[2].v","t[2].w","t[2].p"]`. The messages for `w` ("holds date values") and `p` are
  lost, and the one message is wrong for two of the three names. `get` reports three
  distinct messages. This predates the phase, but §14.3 now promises "one diagnostic per
  origin".
- **Fix:** comes with S1 (distinct origins). Assert one diagnostic per cell.

### S3 — should-fix: SPEC §14.3 now contains raw invisible and bidi characters
- **Where:** SPEC.md, the "**Text.**" paragraph (around line 1610).
- **Scenario:** `grep -P '[\x{202A}-\x{202E}]' SPEC.md` finds the line. The rewrite
  turned the examples `` `‮` ``, `` `‍` `` and `` `󠁁` `` into the
  raw characters U+202E (RIGHT-TO-LEFT OVERRIDE), U+200D and U+E0041. The text now shows
  empty backticks where it should show the escapes, and the spec carries a bidi override,
  the very thing vinex warns about.
- **Fix:** restore the escaped forms. A test that SPEC.md prose has no
  `Cf`/bidi characters would keep them out.

### S4 — should-fix: Markdown with no shared block prints no JSON, and phase 2 doesn't list it
- **Where:** the `has no shared ```vinex blocks` path of `get`, `set`, `inputs` and
  `eval -f`.
- **Scenario:** `vinex get noblock.md x --json` (also `iso.md`, which has only
  `vinex isolated` blocks): exit 2, empty stdout, text on stderr. The same happens for
  `set`, `inputs` and `eval -f`; the sweep found 86 cases. New §14.3: "With `--json`,
  every command prints one JSON object". The phase note says this is "left for phase 2".
  But `phase-02-error-text.md` only lists clap and `set` usage errors, so nothing tracks it.
- **Fix:** print the request-error envelope now (code `path` or `usage`, with `file`), or
  add it explicitly to phase 2's tasks with a contract case.

### S5 — should-fix: locating error refs is quadratic on a long line
- **Where:** `main.rs::locate` → `Doc::file_col` → `report::char_col`. It counts chars
  from the start of the line for every error value.
- **Scenario:** `x = [1/0, 1/0, …]` on one line, `vinex get f.vx x --json`:

  | items | 84bec21 | 8451d68 |
  |---:|---:|---:|
  | 160,000 | 6.7 s | 3.1 s |
  | 480,000 (2.4 MB file) | 35.1 s | 9.1 s |

  The added time grows ×9 for ×3 items. A 10 MB line, well under the 50 MB limit, adds
  minutes.
- **Fix:** use byte column + 1 when the line is ASCII (the common case), or a per-line
  prefix index of char offsets built once.

### S6 — should-fix: the helper silently skips validation when global options come first
- **Where:** `tests/common/mod.rs::subcommand`, which takes the first argument not
  starting with `-`.
- **Scenario:** `vinex --max-steps 1 check f --json` (`tests/cli.rs:814`, `:851`): the
  subcommand found is `"1"`, which is not in `VALIDATED`, so nothing is validated. That
  path, `resource` in `check`, is exactly the kind that drifts. (It does validate today:
  checked by hand.)
- **Fix:** skip the values of `--max-steps`/`--max-memory`/`--timeout`. And when `--json`
  is present but no known subcommand is found, fail instead of returning `Ok(())`.

### S7 — should-fix: the `request-error` fallback is too permissive, and its documented trigger is incomplete
- **Where:** `tests/common::schema::check_output` (`validate(cmd).or_else(request-error)`);
  the schema's `request-error` description and SPEC §14.3 ("When a request-level error
  (`path`, `resource`, `internal`, a usage error) stops a command…").
- **Scenario (a):** a regression that makes `get c.vx total --json` drop `values`
  (`{"schema":1,"ok":false,"errors":[…],"warnings":[]}`) passes validation as a
  request error. So does `check`/`calc` without `files`, though SPEC says they always
  have it.
- **Scenario (b):** `vinex get big.vx x --json` (51 MB) and `get bin.vx x --json` (UTF-16)
  print the request-error envelope with codes `limit` and `parse` and **exit 1**. Neither
  is a "request-level error" in §12.1 or §14.3, so the documented rule for when command
  fields are absent doesn't cover them.
- **Fix:** no fallback for `check`/`calc`. Widen the §14.3 sentence and the schema text
  to "an error that stops reading the file (the 50 MB `limit`, a file that isn't UTF-8
  text) or a request-level error".

### N1 — nit: the schema's number patterns accept non-canonical values
- **Where:** `schema/v1.json` `Value` number `value` and `fraction`.
- **Scenario:** `"value": "-0"`, `"1e5"` and `"1.5e0"` all validate, but §14.3 forbids
  `-0` and scientific notation inside 10⁻⁶…10³³. `"fraction": "-0/1"` validates too. A
  regression in `to_decimal_string` would not fail a test that only checks the schema.
- **Fix:** plain `^(0|-?(0\.[0-9]*[1-9]|[1-9][0-9]*(\.[0-9]*[1-9])?))$`; scientific
  exponent `e(-([7-9]|[1-9][0-9]+)|3[4-9]|[4-9][0-9]|[1-9][0-9]{2,})$`.

### N2 — nit: `stale-annotation` warnings have `names: []`
- **Scenario:** `vinex check stale.vx --json` gives a warning at 2:12 with `names: []`.
  An agent has to map the line back to `x` (or to `t[2].b` for a computed cell). §12.1
  says "at its `# =>`", but computed cells are located at the cell's text.
- **Fix:** name the value or cell, and adjust the §12.1 wording.

### N3 — nit: duplicate requests give duplicate diagnostics
- **Scenario:** `vinex get c.vx total total --json` gives two diagnostics and one key in
  `values` (this predates the phase). §14.3 says "one per requested value".
- **Fix:** dedupe the requests, or document it.

### N4 — nit: `envelope()` deep-clones every diagnostic
- **Where:** `Json::from(errors.to_vec())`, `Json::from(warnings.to_vec())`.
- **Scenario:** `get t --json` with 100,000 erroring cells copies 100,000 `serde_json`
  trees only to serialise them. Debug, 30,000 cells: RSS 118 → 130 MB, stdout 8.95 →
  12.9 MB (+44%, matching the author's figure).
- **Fix:** `serde_json::to_string(errors)`.

### N5 — nit: `peak_memory()` with `limit()` on macOS doesn't kill vinex
- **Where:** `tests/common::spawn_and_wait`: the child is `/usr/bin/time`.
- **Scenario:** on timeout, `child.kill()` kills `time` and leaves vinex running.
  Reproduced: kill -9 on `/usr/bin/time -l sleep 30` leaves `sleep 30` alive. vinex
  holds the pipes, so the drains block until it exits, and the limit has no effect. No
  test combines the two today.
- **Fix:** refuse the combination, or kill the process group.

### N6 — nit: errors from different command-line values are indistinguishable in error refs
- **Scenario:** `set s.vx a=1/0 b=1/0 --json`: both nested `error` refs are
  `{"file":null,"line":1,"col":1}`, with nothing saying which argument. Text output has
  `<expr N>` (phase 2).
- **Fix:** consider an expression index for phase 2's `<expr N>`.

### N7 — nit: `inputs` prints `"ok": false` with exit 0
- **Scenario:** the sweep found 74 of the sampled corpus files where `inputs --json`
  prints `"ok": false` and exits 0. This contradicts the §14.3 invariant and the schema's
  `Ok` description at this commit. It is documented as phase 2 (C21).
- **Fix:** move the one-line exit-code change into this phase. Or accept it, since it is
  fixed before the PR.

### Output size (+44%)
Acceptable. The growth comes from per-error locations and the nested error ref the design
asks for. The memory limit fails cleanly (author's figures; not re-measured in release
here). N4 is the only avoidable cost found.

## Deviations (reviewer's view)
- Tasks 4 and 5 in one commit: sensible, the shapes and the tests can't be green apart.
- Case 42 (`y = 1 + 0`) and case 13 (parenthesised): correct; the design's versions
  contradicted case 41 or parsed differently.
- Case 55 accepts `unit-mismatch` or `rate-conflict`: tolerable now, but it weakens the
  acceptance test. Pin one code when phase 6 decides.
- Stale-annotation warnings in `check`/`get` JSON delivered early (case 10), with codes
  added to §12.1: sensible and documented.
- `inputs` entries gain `file`/`col` now: sensible, one shape from the start.
- `inputs` `ok:false` with exit 0 until phase 2: acceptable only on the branch; see N7.
- `set` usage errors keep `arg` until phase 2: fine, documented.
- The 50 MB `limit` with `col` null: as designed.
- Markdown files with no shared block left as text: **not** tracked by phase 2 (S4).
- `serde_json/unbounded_depth` and a 256 MB validator thread, test-only: fine.

## Verdict
**CHANGES REQUESTED** (B1, B2; S1–S7).

## Resolution
- **B1** fixed (`e033075`): dedupe with a `HashSet` of (code, line, col). 20,000 erroring inputs, debug: 1.4 s (was 118.7 s); 100,000: 7.2 s; release 100,000: 1.4 s. Shape added to `scripts/perf.py` (`c721bf3`, a case may now expect exit 1).
- **B2** fixed (`adbc8f8`): perf.py expects `{"schema":1,"ok":true,"errors":[],`; no other JSON consumer in `scripts/` or `.github/`. `perf.py target/release/vinex --enforce aarch64-apple-darwin` at `14a88f9` (local M-series): every case within its limit, exit 0 (`get --json t` 5.87 s, `inputs --json` 1.01 s).
- **S1/S2** fixed (`6c247db`): a literal data or grid cell's error starts at the cell (its own source); a failed conversion to a column's unit starts at the formula (cell or column). `get`/`set`/`inputs` locate them; `check` gives one diagnostic per cell (case 35 delivered early). Text output of `check` now points at the cell, not column 1.
- **S3** fixed (`0fbbc36`): escapes restored; `spec_md_holds_no_raw_dangerous_or_invisible_characters` refuses raw reordering, tag and invisible characters (emoji joiners aside). Cause: the shell turned `\u202e` in a here-document into the character.
- **S4** fixed (`181b67a`): `get`/`set`/`inputs`/`eval -f` print the request-error envelope, code `path` with `file`; SPEC §12.1 `path` lists it. Text unchanged.
- **S5** fixed (`221210d`): character marks every 256 bytes for long lines (`Doc::file_col`) and for command-line expressions. 480,000 errors on one 2.4 MB line, `get --json`, debug: 12.4 s (was 35.1 s; pre-phase 9.1 s); 160,000: 4.1 s (linear).
- **S6** fixed (`f0cede0`): the helper skips `--max-steps`/`--max-memory`/`--timeout` values; a `--json` run with no known command fails validation (test).
- **S7** fixed (`09d5fad`): no fallback for `check`/`calc`; the `request-error` def allows only codes `path`, `resource`, `internal`, `usage`, `arg` (set's usage code until phase 2), `limit`, `parse`, with `names` `[]`; SPEC §14.3 and the schema list the 50 MB `limit` and non-UTF-8 `parse` (exit 1).
- **N1** fixed (`67bd3e5`): canonical patterns (plain exponent −6…33, scientific outside; fraction `0/1` for zero, no `-0`, no leading zeros).
- **N2** fixed (`1df8df6`): `names` is the value or cell; §12.1 wording updated.
- **N3** fixed (`ee0bf27`): a request repeated in `get` or `set --get` is reported once in JSON (text unchanged).
- **N4** fixed (`b5d4d31`): diagnostics written as text, no tree copy.
- **N5** fixed (`14a88f9`): `peak_memory()` with `limit()` panics in the helper (test).
- **N6** deferred to phase 2 (`<expr N>`): a command-line value's position will be named there.
- **N7** fixed (`52f09fa`): `inputs` exits 1 on any static error or erroring input, text and JSON; SPEC §14.4 says so.
- Case 55's two accepted codes: to pin in phase 6.

## Fix re-review (2026-12-10)

Scope: `git diff 84bec21..646c239`, checked against the findings above. Gates re-run at
646c239: `cargo test`, clippy, fmt and `calc --check SPEC.md` all pass. I also re-ran the
earlier scratch batteries (eval values, multi-file check/calc, `set` paths, resource and
50 MB paths) against the new schema: all valid. A fresh 480-file corpus sweep found no
invalid output, no `ok`/exit mismatch, and no error ref without a location in a file.

| # | Status | Checked |
|---|--------|---------|
| B1 | fixed | 20,000 erroring inputs, `inputs --json`, debug: 1.8 s (was 118.7 s), exit 1, 20,000 errors, valid |
| B2 | fixed | `perf.py target/release/vinex --enforce aarch64-apple-darwin`: every case within its limit, exit 0 (`get --json t` 5.98 s, new `inputs --json` case 0.99 s) |
| S1 | fixed | `get o.vx t --json`: each data-cell error at its cell (6:7, 6:11, 6:20, 7:7, 7:17) with `file` |
| S2 | fixed | `check o.vx`: one diagnostic per cell with its own message; text points at the cell |
| S3 | fixed | escapes restored; the only remaining match in SPEC is the allowed emoji ZWJ example (line 293) |
| S4 | fixed | `get`/`set`/`inputs`/`eval -f` on Markdown with no shared block: request-error envelope, `path`, exit 2, valid |
| S5 | fixed | 160,002 errors on one line: 4.15 s (was 6.7 s); first and last columns correct (11 and 800,011, with a non-ASCII character before them) |
| S6 | fixed | `subcommand` skips global option values; an unknown command with `--json` is now an error |
| S7 | fixed | no fallback for check/calc; `request-error` restricted to stopping codes with `names: []`; SPEC and schema list `limit`/`parse` |
| N1 | fixed | canonical patterns: plain exponent −6…33, scientific outside, no `-0`, `0/1` for zero; earlier values still validate |
| N2 | fixed | `stale-annotation` names `["x"]` and `["t[1].b"]` |
| N3 | fixed | `get c.vx total total` and `set … --get total --get total`: one diagnostic each |
| N4 | fixed | read only, not measured |
| N5 | fixed | the helper refuses `peak_memory()` with `limit()` |
| N6 | deferred to phase 2 | accepted |
| N7 | fixed, with a gap (R1) | `inputs` exits 1 with `ok: false` on parse/domain errors and on erroring inputs; exits 0 on a clean file |

### New finding

**R1 — should-fix: `inputs` misses the static errors that only `check`'s analysis finds**
- **Where:** `src/main.rs` `cmd_inputs`, which takes its static errors from `doc.diags`
  only.
- **Scenario:** a file with `a = 1` and `x = IF(false, nosuch, 1)`.
  `vinex inputs un2.vx --json` gives `{"ok": true, "errors": []}` and exit 0, while
  `vinex check un2.vx` exits 1 with `unknown-name`. This contradicts SPEC §14.3
  ("`inputs`: … every static error") and the §14.4 sentence the N7 fix added
  ("`inputs`: any static error"). The phase didn't introduce it, but the N7 fix now
  promises it in the spec.
- **Fix:** take the static errors from the same source `check` uses (the analysis's static
  diagnostics), or narrow the SPEC wording. Add a case with `x = IF(false, nosuch, 1)`.

### Verdict
No blockers left. **APPROVE once R1 is resolved**, either fixed or with the SPEC wording
narrowed and the change recorded. Everything else is verified.

### Resolution of the fix re-review
- **R1** fixed: `inputs` takes its static errors from `report::static_errors`, the document's errors plus those `check`'s name resolution finds (`unknown-name`, …), in text and JSON; `x = IF(false, nosuch, 1)` → `inputs` exit 1 with `unknown-name` at 3:15 (`inputs_reports_the_static_errors_check_finds`, seen failing first).
