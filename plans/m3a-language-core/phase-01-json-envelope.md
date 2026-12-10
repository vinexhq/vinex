# Phase 1: JSON envelope, values and diagnostics

## Context

Milestone M3a ("correct language core and JSON contract"), signed-off design
`plans/m3a-language-core.md` (draft 3, decisions D1–D13 as recommended). M3a fixes 55 open
audit findings and defines **JSON schema v1**, contract item 3 of the 0.1 release
(`plans/roadmap-0.1.md` §2): one envelope, one value shape and one diagnostic shape for every
command, with `"schema": 1`, described by a checked-in JSON Schema that the tests validate
every `--json` output against. Agents (M5, MCP) build on it.

This phase is the thinnest contract slice: every command's `--json` output gets the v1
envelope and shapes; nothing changes in text output yet. It also writes the milestone's E2E
acceptance test, `tests/contract.rs`, with every case and a `PENDING` list.

Read in the design: **§1.1** (the whole JSON contract: envelope, "which errors", Diagnostic,
Value, number `value`/`fraction`/`unit`, schema file, open schema + closed overlay, the test
helper, stability, request-level codes), **§3** "Breaking changes / JSON" items 1–5, 8, 9,
**§5** (validator unknown, output size), **§7** (all cases — you write them all now), §8
phase 1.

**Rules.** `CLAUDE.md` and `.claude/rules/` (strict TDD, one test at a time; gates green
before every commit: `cargo test && cargo clippy --all-targets -- -D warnings && cargo fmt
--all -- --check`, plus `cargo run -q -- calc --check SPEC.md` and Windows clippy
`cargo clippy --all-targets --target x86_64-pc-windows-msvc -- -D warnings`). Commit as the
configured git identity, body ending `Co-Authored-By: Claude Opus 5.5
<noreply@anthropic.com>`; don't push; never bare `git stash`. SPEC changes land in the same
phase as the code. At the end of the phase, list user-visible deviations from the design.

### What today looks like (verified at `c4db55c`)

- `eval --json` → `{"errors", "ok", "value"}`; `get --json` → `{"errors", "ok", "values",
  "warnings": [string]}`; `set --json` → `{"ok", "values": {name: {"value", "was"}},
  "written"}` (no `errors`; usage errors `{"errors": [{"code": "arg", "message"}], "ok"}`);
  `check`/`calc --json` → `{"files": [{"changes", "errors", "file", "warnings",
  "written"}], "ok"}`; `inputs --json` → `{"inputs", "ok": true}`.
- Diagnostics in `check`/`calc` have `code, message, hint, file, line, col, name` (`name`
  comma-separated); in `get`/`eval` errors have only `name, code, message, hint`.
- Error values are `{"type": "error", "code", "message", "hint", "display"}`.
- JSON is built in `src/value.rs` (`to_json`, `json_text`, `scalar_json`), `src/report.rs`
  (`diag_json`), `src/main.rs` (`errors_json`, `resource_json`, `cmd_*`).

### The shapes this phase delivers (from design §1.1)

Envelope: `schema` (1), `ok` (true ⇔ `errors` empty ⇔ exit 0 or 3), `errors`, `warnings`,
then `value` (eval), `values` (get, set — set's are `{"value", "was"}`), `written` (set),
`files` (check, calc: `[{"file", "ok", "written", "changes"}]`), `inputs`, and `content`/
`stdout` for `-`. Command fields are absent when a request-level error stopped the command
(check/calc still give each file its entry).

Diagnostic: `severity, code, message, hint, file, line, col, names, cause, cause_omitted`.
`file` is the path for every file-level problem (`path`, `resource`, the 50 MB `limit`);
`null` only for `usage`, `internal` and command-line expressions. `names` is an array.
In this phase `cause` is always `[]` and `cause_omitted` `0` (phase 3 fills them).

Value: `type` + `display` always; number: `value`, `fraction`, `unit`, `display_hint`,
`exact`; error: `"error": {code, message, hint, file, line, col}`; list/row/table: items,
`truncated` always present. Number `value` canonical (≤ 34 significant digits, no trailing
fractional zeros, no `-0`, plain for decimal exponents −6…33, else scientific with mantissa
in [1, 10)); `fraction` `null` when numerator or denominator exceeds 1,000 digits.
`unit` strings stay as today in this phase (phase 3 changes `/s` → `s^-1`).

Which errors: `check`/`calc` one per origin (as today, moved to the top level); `get`/
`eval`/`set` one per requested value that is or holds an error (§14.4's set); `inputs` its
input errors plus every static error.

## Tasks

### Task 1: `tests/common` helper and `tests/contract.rs` with every case
**Files:**
- `tests/common/mod.rs` (new)
- `tests/contract.rs` (new)

**What to implement:** `tests/common/mod.rs`: a builder that runs `CARGO_BIN_EXE_vinex`
with args, optional stdin, optional time limit, returning code/stdout/stderr; when the args
contain `--json`, it validates stdout against the **closed overlay** of `schema/v1.json`
for the subcommand (validation arrives in task 3; until then a no-op hook).
`tests/contract.rs`: every case of design §7 (1–64) through the helper, with
`const PENDING: &[&str]` holding every case id that doesn't pass yet, following the pattern
of `tests/text.rs` (a pending case must **still fail**; a delivered case must pass; a case
that newly passes fails the test until it leaves `PENDING`; crashes always fail). No case
asserts a time. Cases already true today (16, regression of A11) are delivered guards.

**Acceptance criteria:**
- [x] `cargo test --test contract` passes with all non-guard cases in `PENDING`
- [x] removing any id from `PENDING` makes the test fail with "case N fails"

### Task 2: move the other test files onto the helper
**Files:** (type of change that can't be smaller: one `mod common;` and call sites each)
- `tests/cli.rs`, `tests/safety.rs`, `tests/text.rs`, `tests/evaluator.rs`, `tests/order.rs`

**What to implement:** every binary run goes through `tests/common`; keep each file's own
timing/stdin needs through builder options. Add a test (in `tests/contract.rs`'s guard
cases) that greps `tests/` and finds `CARGO_BIN_EXE_vinex` only in `tests/common/mod.rs`.

**Acceptance criteria:**
- [x] `grep -rn CARGO_BIN_EXE_vinex tests/` lists only `tests/common/mod.rs`
- [x] the full suite passes unchanged

### Task 3: validator POC and `schema/v1.json`
**Files:**
- `Cargo.toml` (dev-dependency, D8)
- `schema/v1.json` (new)
- `tests/common/mod.rs`
- `plans/m3a-language-core/phase-01-json-envelope.md` (POC notes)

**What to implement:** POC `jsonschema` (`default-features = false`) vs `boon` as a
dev-dependency: build-time cost on a clean `cargo test` build, number of new crates,
2020-12 support, `unevaluatedProperties`. Record the numbers below and pick one (fallback: a
~200-line validator in `tests/common` for the keywords used). Write `schema/v1.json`
(2020-12): `$defs` for each command's envelope (`eval`, `get`, `set`, `check`, `calc`,
`inputs`, request-error), `Diagnostic`, `Frame`, `ErrorRef`, `Value` (one branch per type,
plus a catch-all requiring `type` **not** in the known set), `FileReport`, `Change`,
`Override`, `Input`. Published schema is **open** (no `additionalProperties: false`; open
enums for `code`, `type`, `display_hint`, frame `kind`). The helper builds the **closed
overlay** in memory (adds `unevaluatedProperties: false` to every object, closes the enums
to SPEC §12.1's codes) and validates against the subcommand's `$def`. The schema validation
is turned on only for commands already converted (a list in the helper that grows each
task; empty now — every command converts in task 4–5).

**Acceptance criteria:**
- [x] POC numbers recorded in "Notes"; choice made
- [x] a unit test in `tests/common` proves the published schema accepts an object with an
      extra field and the overlay rejects it; and a `number` value missing `fraction` fails
      both (case 1 parts)

### Task 4: value and diagnostic shapes
**Files:**
- `src/value.rs` (`scalar_json`, `json_text`, number `value`/`fraction` formatting)
- `src/num.rs` (canonical decimal string, scientific form)
- `src/report.rs` (`diag_json`: `severity`, `names` array, `cause: []`, `cause_omitted: 0`)
- `src/main.rs` (`errors_json`, `resource_json`, path errors keep `file`)
- `SPEC.md` §14.3

**What to implement:** the Value and Diagnostic shapes of §1.1; error values carry the short
`error` ref (with the origin's file/line/col); `truncated` on every list/row/table;
`fraction` bounded at 1,000 digits; canonical `value`.

**Acceptance criteria:**
- [x] `vinex eval "1e5000" --json` → `"fraction": null, "exact": true, "value": "1e5000"`
- [x] `vinex eval "2^200" --json` → `"value": "1.606938044258990275541962092341163e60"`
- [x] `vinex eval "12.50" --json` → `"value": "12.5"`; `eval "-0" --json` → `"value": "0"`
- [x] case 5 delivered

### Task 5: the envelope for every command
**Files:**
- `src/main.rs` (`cmd_eval`, `cmd_get`, `cmd_set`, `cmd_check`, `cmd_inputs`, request errors)
- `src/report.rs` (check/calc: diagnostics to the top level, `files[].ok`)
- `tests/cli.rs` (existing JSON assertions updated to v1)
- `SPEC.md` §14.3, §14.4
- `README.md` (if it shows JSON)

**What to implement:** `schema`, `ok`, `errors`, `warnings` everywhere; command fields per
§1.1; "which errors" per command; `check`/`calc` diagnostics at the top level with `file`
(B1); `inputs` gains `errors`/`warnings` (exit codes change in phase 2). Turn schema
validation on for every command in the helper.

**Acceptance criteria:**
- [x] `vinex eval "1 + 1" --json` → exactly `{"schema":1,"ok":true,"errors":[],"warnings":[],"value":{"type":"number","value":"2","fraction":"2/1","unit":null,"display_hint":null,"exact":true,"display":"2"}}` (any key order) — case 2
- [x] `vinex check c.vx nosuch.vx missing.vx --json` (c.vx of design §1.1) → exit 2; two
      top-level `path` errors, `file` `"nosuch.vx"` / `"missing.vx"`, `line`/`col` null;
      `files[1].ok == files[2].ok == false` — case 4
- [x] `vinex get c.vx total --json` → the §1.1 object except `cause`; `get c.vx ltv total`
      → two diagnostics — case 3
- [x] every `--json` run in the whole suite validates against the closed overlay — case 1
- [x] SPEC §14.3 rewritten from §1.1 and links `schema/v1.json`

## Adversarial inputs to time (release; report in Notes, never as test assertions)
- `get t --json` on a 100,000-row table with an error in every cell: time, output size and
  peak memory before/after; with `--max-memory 64M` it fails with `resource`, printing
  nothing partial.
- `eval --json` of a 10,000,000-item list.

## Differential check
Build the pre-phase commit and this phase's last commit; run over SPEC.md, README.md,
`examples/` and the fuzz corpora: `check --json`, `get --json` of every top-level name,
`calc -` (stdout). Expected differences: JSON shape only (envelope, `names`, nested error
refs, `truncated`, `value` notation, `fraction` null beyond 1,000 digits). Text output and
`calc` documents must be byte-identical. Report every other difference.

## Phase acceptance
- [x] cases 1–5 delivered (16 as a guard); others in `PENDING`
- [x] gates green (incl. Windows clippy, `calc --check SPEC.md`); SPEC §14.3/§14.4 updated
- [x] timings and differential run reported; user-visible deviations listed

## Notes (implementation)

### Task 1–2: tests/common and tests/contract.rs
- `tests/common/mod.rs`: `common::vinex(args).dir(..).stdin(..).limit(..).env(..)
  .peak_memory().run()` → `Out {code, stdout, stderr, timed_out, elapsed, peak_mb}`. Peak
  memory moved here from `tests/evaluator.rs` (`/usr/bin/time -l` on macOS, `/proc` VmHWM
  on Linux). `tests/order.rs` doesn't run the binary, so it is unchanged.
- The guard "no test names the binary outside tests/common" is case `1a` of
  `tests/contract.rs` (delivered in task 2).
- Case 42 (deviation, test-only): the design writes `y = 1` and `z = 2`, which are literal
  inputs; case 41 (A39) says literal inputs aren't annotated, so case 42 would contradict
  it. The case uses `y = 1 + 0` and `z = 1 + 1`; it is still only about which `# =>` is
  the marker.
- Case 13 uses `run = (prev(run) ?? 0) + 1 / a` (the design's `prev(run) ?? 0 + 1 / a`
  parses as `prev(run) ?? (0 + 1 / a)`).
- Case 55 accepts the error code `unit-mismatch` (today's) or `rate-conflict`: the design
  fixes only the hint.

### Task 3: validator POC (D8)
Measured on an Apple M-series, 10 cores, toolchain 1.100.1, debug, clean target dir each:

| | clean `cargo test --no-run` of vinex | crates added | 2020-12 | `unevaluatedProperties` |
|---|---:|---:|---|---|
| none (`55798df`) | 8.4 s | — | — | — |
| `jsonschema =0.65.0`, `default-features = false` | 17.7 s (+9.3 s) | 44 | yes | yes |
| `boon =0.6.1` | 12.9 s (+4.5 s) | 47 | yes | yes |

Both validate the closed overlay correctly (checked on a scratch schema with an `allOf`
base and `unevaluatedProperties: false`: extra property refused, `required` enforced).
`boon` errors name the instance path and the schema keyword (`at '/c'
[S#/$defs/ext/unevaluatedProperties]`), `jsonschema`'s gave an empty path for the same
case. **Chosen: `boon`** (pinned, dev-dependency only, nothing ships): half the build cost
for the same coverage and clearer errors. The extra crates are `url`/`idna`/ICU data,
compiled once.

- The overlay (`tests/common::schema::overlay`): `unevaluatedProperties: false` on every
  `"type": "object"` schema with `properties` (not on maps such as `values`); an `anyOf`
  holding an `enum` drops its `{"type": "string"}` alternative (open sets: `Code`, frame
  `kind`, `display_hint`); a `oneOf` drops the branch whose `type` is `not` a known one.
- The unit tests of task 3 are in `tests/contract.rs`
  (`the_published_schema_is_open_and_the_overlay_closed`, and
  `schema_codes_are_the_codes_spec_lists`, which keeps the schema's `Code` set equal to
  SPEC §12.1's tables) rather than in `tests/common`, which every test binary compiles: a
  `#[test]` there would run six times.
- Each `--json` run is validated against the command's `$def`, or else against
  `request-error`.

### Tasks 4–5: shapes and envelope
- **One commit for tasks 4 and 5** (process deviation): the value and diagnostic shapes
  change what `tests/cli.rs`, `safety.rs`, `text.rs` and `evaluator.rs` assert, so task 4
  can't be green without the test updates task 5 lists; the library parts (`num.rs`,
  `value.rs`, `report.rs`) came from their own failing unit tests
  (`decimal_strings_are_canonical`, `json_fraction_is_null_beyond_1000_digits`,
  `json_lists_rows_and_tables_always_say_whether_they_are_truncated`,
  `json_error_values_say_where_they_started`, `json_diagnostics_have_one_shape`), the
  commands from contract cases 1–5.
- Error values are located by `main.rs::locate`: in the document, `file` is the file as
  given, `line`/`col` its position (Markdown columns via `Doc::file_col`); in a
  command-line expression `file` is `null` and `line`/`col` are within the expression.
  An error with no origin (none today reach output without one) gets `null`s.
  `Evaluator::json` stays location-free: `set`'s read-back compares values with it.
- `report::Analysis::changes` became `Vec<Change {line, col, old, new}>`: the byte column
  of the `# =>` (or the cell's text) for the `stale-annotation` warnings.
- **Stale annotations in JSON** (design §3 items 3 and 5): `get` lists one
  `stale-annotation` warning per stale annotation (at its `# =>`, hint ``run `vinex calc` ``)
  and `annotations-unchecked` (line/col `null`) when that check ran out; `check` and
  `calc --check` list them in `warnings` too (not `calc`, which fixes them). So case 10
  (planned for phase 2) is delivered now; phase 2 keeps the text side and C32 (isolated
  blocks). Both codes were added to SPEC §12.1's warning table (the schema's code set must
  equal §12.1's, a test checks it), and §11.1's `stale-annotations` is now written
  `stale-annotation`.
- `inputs` entries gain `file` and `col` now (design §3 item 11 lists them with phase 2's
  C21): the schema's `Input` has them, so there's one shape from the start. Its `errors`
  are every static error and each input whose value is an error (deduplicated by code and
  position); its exit code stays 0 until phase 2 (as planned), so until then `inputs`
  can print `"ok": false` with exit 0.
- `set`'s usage errors keep the code `arg` (phase 2 makes them `usage`) in the
  request-error envelope, `file` `null`.
- Case 64 passes now (SPEC, README and examples have no diagnostics), so it left `PENDING`
  as a guard.
- Test-only: `serde_json`'s `unbounded_depth` feature as a dev-dependency feature, and the
  helper validates on a 256 MB-stack thread: a 256-level-deep value is ~520 JSON levels,
  beyond serde_json's default limit of 128.
- The 50 MB `limit` error's JSON `col` is `null` (design §1.1); its text keeps `:1:1`
  (phase 2 owns text).

### Differential check (pre-phase `55798df` — same `src/` as `8451d68` — vs phase end, release)
61,047 inputs: SPEC.md, README.md, `examples/`, and the six fuzz corpora (each copied to a
`.vx`, `markdown` to a `.md`). For each: `check --json` and `check` (text), `calc -`
(stdout, stderr, exit), and `get` of every top-level name (first 40; `name =`, `table`,
`grid` at column 0) with and without `--json`. The script (`/tmp`, not checked in)
converts the old JSON to the v1 shape and compares: diagnostics moved to the top level,
`name` split into `names`, `severity`/`cause`/`cause_omitted` added, the 50 MB limit's
`col` null, `files[].ok`, `stale-annotation` warnings counted against the old stale
changes; values compared with error refs unwrapped (`file`/`line`/`col` not compared;
`message` compared after unescaping `\u{…}`), number `value` compared as decimals to 33
digits, `fraction` allowed `null` only beyond 1,000 digits, `truncated` required.
**Result: 0 inputs with any other difference**; exit codes, text output and `calc`
documents byte-identical everywhere. Pre-existing, unchanged: `get --json` on a Markdown
file with no shared `vinex` block prints a text error and empty stdout in both builds
(SPEC.md, README.md, most `markdown` corpus files): a request-level error that isn't JSON
yet — left for phase 2 with the other request errors (`usage`).

### Timings (release, Apple M-series, 10 cores, 17 GB; pre-phase → phase end, 2 runs each)

| Shape | before | after |
|---|---|---|
| `get t --json`, 100,000 rows, an error in every cell: time / peak RSS / stdout | 0.53–0.56 s / 340 MB / 28.7 MB | 0.63–0.73 s / 403–421 MB / 41.2 MB |
| same, `--max-memory 64M` | exit 2, 189 B (`resource` only) | exit 2, 261 B (`resource` only) |
| `eval -f l.vx l --json`, 10,000,000-item list (default 2G limit) | exit 2 `resource`, 32 s | exit 2 `resource`, 18 s |
| same, `--max-memory 8G`: time / peak RSS / stdout | 33.3–33.5 s / 3.4 GB / 1.06 GB | 19.1–19.8 s / 3.4 GB / 1.06 GB |
| `get l.vx l --json` (same list) | 34.3 s / 3.1–3.4 GB | 20.2–20.8 s / 3.9–4.5 GB¹ |

The table's output grows 44% (100,000 diagnostics with every field, and nested error refs
with their location). Under a memory limit the command never prints part of it: at 64M,
128M, 200M, 220M and 225M it fails with the one `resource` error; from 230M it prints the
whole valid output (230M–235M with an `annotations-unchecked` warning: the stale check ran
out, the values didn't). The number `value` (via `sig_digits`, no zero-padded string) made
the 10,000,000-number outputs ~40% faster. ¹ Measured before the envelope fix: the first
version copied a value's JSON text twice when wrapping it in the envelope (eval peaked at
4.2–4.3 GB); `envelope` now copies it once into a string of the right size (eval back to
3.4 GB); `get` was not re-measured.

### After the review (`adbc8f8`..`14a88f9`)
Fixes for B1, B2, S1–S7, N1–N5, N7 (see the review's Resolution). User-visible changes
beyond the plan:
- `inputs` exits 1 when it reports an error (planned for phase 2), so `ok` follows the exit
  code.
- Errors of literal data and grid cells start at the cell, and a failed conversion to a
  column's unit at the formula: `check` text and JSON point there and give one diagnostic
  per cell (A24, case 35, planned for phase 5).
- A Markdown file with no shared `vinex` block is a JSON `path` error under `--json`
  (`get`, `set`, `inputs`, `eval -f`).
- `stale-annotation` warnings name their value or cell; a request repeated in `get` or
  `set --get` is reported once in JSON.
