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
- [ ] `cargo test --test contract` passes with all non-guard cases in `PENDING`
- [ ] removing any id from `PENDING` makes the test fail with "case N fails"

### Task 2: move the other test files onto the helper
**Files:** (type of change that can't be smaller: one `mod common;` and call sites each)
- `tests/cli.rs`, `tests/safety.rs`, `tests/text.rs`, `tests/evaluator.rs`, `tests/order.rs`

**What to implement:** every binary run goes through `tests/common`; keep each file's own
timing/stdin needs through builder options. Add a test (in `tests/contract.rs`'s guard
cases) that greps `tests/` and finds `CARGO_BIN_EXE_vinex` only in `tests/common/mod.rs`.

**Acceptance criteria:**
- [ ] `grep -rn CARGO_BIN_EXE_vinex tests/` lists only `tests/common/mod.rs`
- [ ] the full suite passes unchanged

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
- [ ] POC numbers recorded in "Notes"; choice made
- [ ] a unit test in `tests/common` proves the published schema accepts an object with an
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
- [ ] `vinex eval "1e5000" --json` → `"fraction": null, "exact": true, "value": "1e5000"`
- [ ] `vinex eval "2^200" --json` → `"value": "1.606938044258990275541962092341163e60"`
- [ ] `vinex eval "12.50" --json` → `"value": "12.5"`; `eval "-0" --json` → `"value": "0"`
- [ ] case 5 delivered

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
- [ ] `vinex eval "1 + 1" --json` → exactly `{"schema":1,"ok":true,"errors":[],"warnings":[],"value":{"type":"number","value":"2","fraction":"2/1","unit":null,"display_hint":null,"exact":true,"display":"2"}}` (any key order) — case 2
- [ ] `vinex check c.vx nosuch.vx missing.vx --json` (c.vx of design §1.1) → exit 2; two
      top-level `path` errors, `file` `"nosuch.vx"` / `"missing.vx"`, `line`/`col` null;
      `files[1].ok == files[2].ok == false` — case 4
- [ ] `vinex get c.vx total --json` → the §1.1 object except `cause`; `get c.vx ltv total`
      → two diagnostics — case 3
- [ ] every `--json` run in the whole suite validates against the closed overlay — case 1
- [ ] SPEC §14.3 rewritten from §1.1 and links `schema/v1.json`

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
- [ ] cases 1–5 delivered (16 as a guard); others in `PENDING`
- [ ] gates green (incl. Windows clippy, `calc --check SPEC.md`); SPEC §14.3/§14.4 updated
- [ ] timings and differential run reported; user-visible deviations listed

## Notes (implementation)
