# Roadmap — vinex 0.1.0, the first public release

- **Status:** signed off 2026-12-08 (draft 4, after three adversarial review rounds; the
  review file lives in PR #1's history, commit `4a9a4bb`). Decisions recorded in §11.
- **Date:** 2026-12-08
- **Kind:** roadmap. It sets the goal, the contract, the release criteria, the milestones and
  the decisions. **It is not a design doc.** Each milestone is a feature with its own design
  doc, adversarial design review, phases, phase reviews and PR, following `.claude/rules/`.

## 1. Goal

Anyone can install vinex with one command on macOS, Linux or Windows, connect it to an
agent with one line of config, and trust what it computes: no crash or hang on any input,
safe to run on files and requests it didn't write, every documented behaviour tested, every
spec example verified.

The launch story: **"your agent stops doing maths in its head."** An LLM calls vinex for any
calculation, and keeps models and data in `.vx` files people can read in a pull request.

**Audience for 0.1.0:** agent users (Claude Code, Claude Desktop, Cursor and similar), and
developers or analysts who want spreadsheet-style models as text in git. Not yet: teams
migrating Excel workbooks — Excel import and export move to 0.2.0 (D1).

## 2. The 0.1 contract

Frozen at the **release candidate** (M12), not earlier.

1. **File semantics** — what a file with `# vinex 0.1` evaluates to, and the display text
   written in annotations and computed cells. Changing it requires a new pragma
   (`# vinex 0.2`); tools evaluate each file by its pragma or refuse it with a clear error.
2. **CLI** — command names, flags, exit codes (SPEC §14.4).
3. **JSON schema v1** — one documented shape for values, errors and warnings across every
   command, with a `"schema": 1` field (SPEC §14.3, rewritten in M3a).
4. **MCP** — tool names, input schemas and result shapes (SPEC §15, rewritten in M5).

Items 2–4 have no per-request versioning: they change only in a new minor release (0.2.0),
announced in the CHANGELOG. Within 0.1.x, all four change only to fix bugs.

**Not covered** (may change in any 0.1.x release, documented as unstable):
- grids and `table … excel` (Excel mode), until 0.2's importer validates them against
  Excel's cached values (SPEC §10 gets an "unstable in 0.1" note); look-alikes of cell
  references (`А1`, Cyrillic, read where `A1` is meant) are left to grid stabilisation
  (M2 phase 3 review S4)
- the Rust library API (D11), message and hint wording, performance

**Limits and determinism.** A file's results must not depend on the machine or the shell:
- **Structural limits** — syntactic nesting depth, table rows, list size, file size —
  are measured on the input itself, so any implementation counts them the same way. They
  have fixed values in 0.1, are part of item 1, and are not configurable. Exceeding one
  gives a `limit` error value.
- **Resource limits** — evaluation work (steps), wall-clock time, memory, output size —
  depend on the implementation and the machine, so they are tool-level: the command fails
  (CLI exit 2, MCP `isError` with code `resource`) and the file being processed is not
  written. They have generous defaults and are configurable (flags, MCP server arguments),
  because they never change a result — only whether the command finishes. With several
  files, each file is written only if its own evaluation completes.

## 3. Release criteria (go / no-go for 0.1.0)

**Contract and spec**
- [ ] SPEC status is "0.1"; every §17 question resolved or listed as deferred; every
      feature implemented, marked "not in 0.1", or marked "unstable in 0.1"
- [ ] Conformance suite for 0.1: every `vinex isolated` block in SPEC, plus
      `tests/conformance/<section>/*.vx` with expected `*.json` (data files, usable by a
      second implementation), all passing; cases for unstable features (grids, Excel mode)
      live under `tests/conformance/unstable/`

**Correctness**
- [ ] Every built-in in SPEC §13 has characterisation tests: reference values checked
      against LibreOffice (pinned version), hand-verified Excel results, the Excel results
      printed in Microsoft's documentation of the function (cited by URL), or exact closed
      forms recomputed in CI by a script written from Excel's formulas and SPEC, not from
      vinex's code, that derives the unit and period handling itself (`scripts/oracle.py`);
      error cases; and unit flow. Behaviour no reference covers is a vinex rule written in SPEC (§13.6);
      Excel-mode results Excel doesn't document stay unverified until 0.2's importer checks
      them against Excel's cached values *(amended 2026-12-10, M3b design D1)*
- [ ] Irrational functions and solvers meet the SPEC §8.1 contract (§6), verified against
      a checked-in mpmath vector file, with identical output on every CI OS

**Robustness and security**
- [ ] No process abort on any input. Evaluation uses no stack proportional to
      dependency-chain length; the only depth limit is syntactic nesting
- [ ] Fuzzing: each target in this list runs 4 CPU-hours with `-timeout=10` and
      `-rss_limit_mb=2048`, with **zero unfixed findings**; every fixed finding has a
      regression test; a 10-minute fuzz job runs on every PR. Targets: lexer, expression
      parser, document parser, evaluator, `calc` write-back, Markdown block extraction
      (M1a), MCP request handling (M5), `fmt` (M6), CSV reader (M9)
- [ ] Performance, measured on the shipped release artifacts for `x86_64-unknown-linux-musl`,
      `aarch64-apple-darwin` and `x86_64-pc-windows-msvc`, each on a GitHub-hosted runner
      of the same OS and architecture, in a separate CI job; each case at most 3× its
      recorded baseline, under these ceilings, and within the default resource limits:
      - 100,000-row table, `prev()` running balance plus per-row share-of-total
        (`= value / SUM(t.value)`): 2 s
      - 1,000,000-row `prev()` running balance: 10 s
      - 100,000-cell grid chain (`B{n} = B{n-1} + 1`): 2 s
      - 100,000-row table with a per-row `SUMIFS` over the same table (M8): 3 s
      - 100,000-row orders table with a per-row `XLOOKUP` into a 100,000-row products
        table (M8): 3 s
      - 100,000-row table with a per-row range criterion,
        `COUNTIF(t.amount, ">" & amount)` (M8): 3 s
      - 10 MB file of 100,000 value declarations: 3 s
- [ ] Threat model (§7) implemented, specified in SPEC §14.6/§15, and tested
- [ ] `cargo deny` (advisories, licences, bans) clean; third-party notices bundled

**Distribution**
- [ ] Binaries for exactly these targets, each executed in CI (native runner or QEMU):
      `aarch64-apple-darwin`, `x86_64-apple-darwin`, `x86_64-unknown-linux-musl`,
      `aarch64-unknown-linux-musl`, `x86_64-pc-windows-msvc`, `aarch64-pc-windows-msvc`
- [ ] Installable via the install script (sh and PowerShell), `cargo install vinex`, the
      Homebrew tap and npm; every channel installs the same version, checked in CI from a
      clean runner
- [ ] Artifact attestations on every release artifact; npm published with provenance
      (from the first version published by `publish.yml`; the first, published by hand,
      has none: M5 design D9); signing decision D9 implemented

**Docs and proof**
- [ ] Docs site live; CI runs `vinex calc --check` on every page and transcript tests on
      every `console` block (README, SPEC §14.2, docs)
- [ ] Accuracy benchmark published under M11's methodology, re-scored on `0.1.0-rc.1`
- [ ] LICENSE, CHANGELOG, CONTRIBUTING (with D2's DCO), SECURITY present
- [ ] `REVIEW.md` and all `reviews/` files absent from `main` at every release

## 4. Where the prototype stands

From the design review (verified by running the prototype) and the author's checks. The M0
audit ([prototype-audit.md](prototype-audit.md), 2026-12-08) adds 112 distinct findings
and splits M1 and M3 into M1a/M1b and M3a/M3b (re-signed off 2026-12-08). Each
milestone's findings are listed in the audit's mapping.

| Area | State | Gap |
|------|-------|-----|
| Robustness | aborts: deep nesting (≈400 KB of parentheses), dependency chains ≥100k (debug) or ≥500k (release); quadratic share-of-total (4,000 rows: 5.9 s release); step limit doesn't count work inside aggregates; 1 GB stack workaround | iterative evaluation, nesting limit, row-invariant caching, work accounting |
| Safety | `calc` writes a pragma into any file (`calc s.py` edits Python); `check .env` echoes file contents; writes follow symlinks and aren't atomic; control characters printed raw | input rules, atomic writes, output sanitising |
| Text | UTF-8 BOM rejected; no confusable or bidi checks | M2 |
| Contract | JSON differs between `eval`, `get`, `check`; error `file`/`line`/`col`/`cause` partly missing; `get` error text differs from SPEC §12.3; `exact` inconsistent (`SQRT(4)` exact, `4^0.5` not) | JSON schema v1, consistent errors |
| Spec gaps | `check --overrides`; `A:A` / `1:1` ranges; `FLOOR`, `CEILING`; Excel mode incomplete (date serials in arithmetic, General format in `&`, uppercase `TRUE`/`FALSE`); `inputs` lacks stale warnings; huge magnitudes print every digit | M3a, M3b |
| Tests | 17 tests; ~70 built-ins effectively untested | characterisation tests (M3b, M8) |
| Precision | irrational results via platform f64 (~16 digits, may differ by OS) | M8 |
| Missing commands | `explain`, `add`, `delete`, `query`, `fmt`, `import` (between files), `mcp`, `--precision`, `--exact` | M5–M8 |
| Missing built-ins | ~45 (lookups, conditional aggregates, statistics, solvers, date and text functions) | M8 |
| Distribution, docs | none beyond `cargo build`, README, SPEC | M4, M10 |

## 5. Scope

**Deferred to 0.2.0** (each marked "not in 0.1" in SPEC):
- Excel `.xlsx` import **and** export (SPEC §16.1–16.4, the xlsx part of §16.6) — D1
- `vinex fx update`; currency conversion uses declared `rate` lines only
- SPEC §17 items 4–8: inline Markdown values, iterative calculation, dynamic arrays /
  `LAMBDA`, grouping, temperatures
- Language server and editor features beyond syntax highlighting; anything hosted

**In 0.1.0 but specified first** (spec text written in the milestone's design doc):
CSV import/export (§16.5 rewritten in full), resource-limit configuration,
`vinex agent-instructions`, the `month` note (D5), confusable and bidi rules.

## 6. Spec changes before the freeze

| Change | Milestone |
|--------|-----------|
| §1: Excel round-trip promise moved to 0.2 | M0 |
| §14.6: threat model (§7); input rules and the `--markdown` flag for stdin; safe writes; output sanitising; structural vs resource limits (§2), structural limit values fixed; new request-level error code `path` (outside the root, not an allowed input) and tool-level `resource` | M1a (limits: M1b) |
| §10: grids and Excel mode marked "unstable in 0.1" | M1a |
| §4.1: UTF-8 with optional BOM; UTF-16 and invalid UTF-8 rejected with a clear error | M2 |
| §4.3: confusable / mixed-script identifier warnings (UTS #39 skeletons); bidi controls rejected everywhere (strings use `\u{…}`; amended at M2 sign-off) | M2 |
| §10.2 / §4.3: `TRUE` / `FALSE` accepted in Excel mode | M3b |
| §11.2: compact display for huge and tiny magnitudes (scientific form beyond a threshold) | M3a |
| §14.3: JSON schema v1 for every command; error `cause` chain | M3a |
| §8.3: `convention` warning only for conversions between `month`/`year` and fixed-length time units (`day`, `week`, `h`, …); `month` ↔ `year` never warns (D5) | M3a |
| §15: MCP tool input schemas, result shapes, `isError` mapping, required `--root`, path resolution, which tools write, resource-limit arguments | M5 |
| §8.1: precision contract — results correctly rounded to 34 significant digits, half-even, identical on every platform; `exact` is true when the result is rational and within the 1,000-digit bound (so `4^0.5` is exact, `(1 + 1/3)^5000` is not) | M8 |
| §8.1 / §13.2: solver semantics — the root found by a specified bracketing method starting from `guess` (default 10%), searching outward; a sample point where the function is exactly zero is a root (so double roots such as Excel's 0% case are found); `domain` when neither a zero nor a sign change is found within the specified range; correct rounding applied to that root | M8 |
| §16.5: CSV import/export specified in full; §16.6 xlsx export marked 0.2 | M9 |
| §17.1: the conformance suite is SPEC isolated blocks + `tests/conformance/` data files | M12 |
| Status "draft" → "0.1" | M12 |

## 7. Threat model

vinex runs on files and MCP requests it didn't write. Written into SPEC §14.6 (M1a) and §15
(M5).

**Never:** execute anything; reach the network during evaluation; print raw control
characters (they're escaped); print the contents of a file that isn't an accepted input.

**Inputs.**
- Readable: files ending in `.vx`, `.md` or `.markdown` (case-insensitive), and `-` (stdin,
  read as `.vx` unless `--markdown`); `.csv` only by `vinex import`. Anything else: exit 2
  (`path`), nothing printed from it.
- Writable: `.vx`, `.md`, `.markdown`; `.csv` only as the `vinex export -o` target; never
  `-` (`calc -` prints the updated file to stdout).
- `import` resolves only inside the project root.

**Project root.**
- CLI: the directory of the target file, or `--root`.
- MCP: `--root` is **required**. The server refuses to start (exit 2, with a hint) when the
  resolved root is a filesystem or drive root, or the user's home directory, or a
  directory holding it, the mount point of the file system holding it or a directory
  holding that, or under WSL a Windows drive, a directory holding one, its `Users` or a
  profile in it (M5 design D6). Every copy-paste config includes `--root`.

**Writing.**
- Resolve the path fully; refuse (`path`) if the resolved file is outside the resolved
  root, or if the final path component is a symlink. Symlinked **parent** directories are
  fine (macOS `/tmp`, `/var`, monorepos).
- Write to a temporary file in the same directory with the target's permissions copied,
  then rename it over the target; on Windows, use the replace-file API and report a locked
  target as exit 2. If the target has several hard links, or the directory isn't writable,
  write the target in place instead (prepared in full first, so a failure leaves the
  original untouched up to the moment of writing); this case is documented.

**Running.** Deterministic limits bound every evaluation (§2). MCP requests also carry
wall-clock, memory and output-size limits and can be cancelled; exceeding one returns
`isError` with code `resource` and writes nothing.

## 8. Milestones

Each milestone: own branch, design doc in `plans/<milestone>.md`, adversarial design review,
phases with reviews, one PR, human merge. **Milestones run in sequence**, except M11, which
runs on its own branch alongside M6–M10 and touches only `bench/`. Sizes are relative
(S < M < L).

| # | Milestone | Size | Depends on |
|---|-----------|------|------------|
| M0 | Baseline | S | — |
| M1a | Safe files and no crashes | M | M0 |
| M1b | Evaluator rewrite | L | M1a |
| M2 | Text safety | S | M1b |
| M3a | Correct language core and JSON contract | L | M2 |
| M3b | Built-in semantics | M | M3a |
| M4 | Installable alpha | M | M3b; D2, D3, D8, D9 decided; D3's search done (D6 moved to M10 by M4 design D14) |
| M5 | Agents (MCP) | M | M4 |
| M6 | Read and edit commands | M | M5 |
| M7 | Imports between files | S | M6 |
| M8 | Precision and remaining built-ins | L | M7 |
| M9 | CSV import and export | M | M8 |
| M10 | Docs and editor | M | M9 |
| M11 | Accuracy benchmark | S | M5 (re-scored at M12) |
| M12 | Release candidate and launch | M | all |

**M0 — Baseline.** Merge PR #1 (done: `REVIEW.md` and `reviews/` were removed before the merge). Run a full adversarial
audit of the prototype (all of `src/` against SPEC) and record it in
`plans/prototype-audit.md`, which stays in the repo for later milestones. Re-baseline §4 and
the sizes; **human re-sign-off of this roadmap** if scope moves. Acceptance: the audit file
maps every finding to a milestone or rejects it with a reason. **Done 2026-12-08:** 112
distinct findings, none rejected; M1 and M3 split (re-signed off).

Each milestone below also owns the audit findings mapped to it in
[prototype-audit.md](prototype-audit.md), and settles the spec questions the audit assigns
to it.

**M1a — Safe files and no crashes.** *(Design `plans/m1a-safe-files.md` refines this: it also takes the parser nesting-depth limit from M1b and the date token and range from M3a/M3b, and `ROUND` with a huge digit count returns the value rather than an error.)* Phase 1 is the CI skeleton: the quality gates on
Linux, macOS and Windows, the performance job (building the shipped musl/macOS/Windows
release targets, with the allocator decision for musl made here), and the fuzz job. Then:
every crash and hang the audit found on one-line inputs (huge exponents and digit counts,
zero unit and rate factors, finance divisions by zero, date overflow, oversized exact
powers); correct and idempotent writes (short table rows, escaping of `|` and newlines,
`set --rate --write` targeting the right line, overlapping edits rejected, line endings
preserved); Markdown block extraction per CommonMark; input rules, atomic writes and
symlink rules (§7); output sanitising; grids and Excel mode marked unstable in SPEC; fuzz
targets for lexer, expression parser, document parser, `calc` write-back (asserting
idempotence) and Markdown block extraction. Acceptance (each a named test):
- `x = 1e999999`, `ROUND(1.5, 100000000)`, `PMT(0, 0, 100)`, `rate EUR = 0 USD` with a
  conversion, `DATE(9999999999, 1, 1)` → error values or `parse` errors, exit 1, within 1 s,
  no abort
- `calc` on a table with a short row, a computed text containing `|` and a newline, and a
  CRLF file → correct cells, every other line byte-identical, second `calc` changes nothing
- `set --rate "EUR=1.1 USD" --write` on a Markdown file with a `rate EUR` line in prose and
  in a `skip` block → only the evaluated declaration changes
- a ```` ```vinex ```` block nested inside a four-backtick fence is not evaluated
- `vinex calc s.py` → exit 2, file byte-identical; `vinex check .env` → exit 2, no content
  printed; `echo 'x = 2 * 3' | vinex get - x` → `6`; `calc -` prints to stdout and creates
  no file
- `calc` on a file whose final component is a symlink → exit 2 (`path`); `calc` through a
  symlinked parent directory (`/tmp` on macOS) → succeeds
- on Windows, `calc` on a read-only target → exit 2, original unchanged
- `calc` on a `chmod 600` file keeps mode `600`; on a hard-linked file both links see the
  update

**M1b — Evaluator rewrite.** A static resolution pass and dependency graph built before
evaluation (names, cycles and function recursion found without evaluating), then iterative
evaluation over it (no stack proportional to chain length; remove the 1 GB stack
workaround); nesting-depth limit in the parser; predicates see function parameters and the
current row, with a spec rule for the outer row; work accounting inside aggregates and
ranges, per value; row-invariant subexpression caching; structural limits fixed and
resource limits added (§2); evaluator fuzz target. Acceptance (each a named test):
- 1,000,000 nested parentheses → `error[limit]`, exit 1, no abort
- the 100,000-row, 1,000,000-row, grid-chain and 10 MB cases in §3 meet their ceilings
- `a = IFERROR(b, 0)` with `b = a + 1` → both `!cycle` regardless of declaration order or
  which name `get` asks for first; `check` reports the cycle path once
- `x = IF(false, nosuch, 1)` → `check` reports `unknown-name` for `nosuch`, exit 1
- `fn big(tab, n) = ROWS(tab where seats > n)` with a top-level `n = 1000` → `big(t, 20)`
  counts the rows with more than 20 seats
- the audit's false-cycle cases (computed-column warm-up, function recursion, a table
  filtering itself in its own computed column) → no `!cycle`, same result in any order

**M2 — Text safety.** UTF-8 BOM accepted; UTF-16 and invalid UTF-8 rejected; confusable and
mixed-script identifier warnings; warnings for names differing only by case; identifier
characters per XID; bidi rules. Acceptance: `price` and `prіce` (Cyrillic)
give a `confusable-name` warning naming both lines; a bidi override outside a string is a
`parse` error; a BOM file passes `check` with no warning.

**M3a — Correct language core and JSON contract.** Lexing and parsing (invalid dates are
errors, not subtraction; table operators inside function arguments; unclosed brackets);
tables and grids (typed columns scale units once, `‰` columns, `: text` columns,
accounting negatives, short and malformed rows, error locations per cell,
`check --overrides`, `A:A` and `1:1` ranges); annotations (every stale annotation found and
fixed, the annotation-marker rule); units and rates (value names inside unit expressions
are errors, rate conflicts found statically at every path length, contradictory rates and
unit redefinitions rejected, display that reads back, a current ISO 4217 table); display
(small per-unit currency amounts, huge and tiny magnitudes, percent rules); consistent
blank and error propagation; `inputs` reports errors and stale warnings; JSON schema v1 with
`cause` chains; error text identical to §12.3 everywhere; the `convention` warning.
Acceptance: a JSON Schema file in the repo validates the output of every command across
the CLI test suite; `x = 2026-02-29` → `parse` error at its column; `25 bp` in a `%`
column → `0.25%`; `100 USD/users` with a value named `users` → `unknown-unit` error;
`vinex eval "3 months to days" --json` carries a `convention` warning and the SPEC §13.2
`PMT` example carries none.

**M3b — Built-in semantics.** Characterisation tests for every existing built-in against
reference values (as §3), with
error cases and unit flow: finance units and Excel conventions (`FV`/`PV` with a payment
period, `type` as a 0/1 flag, `fv = 0` with a currency), text functions on raw values
rather than display text, lookups, counts, `MOD`, `TEXT`, `VALUE`, the date range and the
`DATE` year rule, text ordering, `FLOOR`, `CEILING`, and Excel-mode coercions including
`TRUE`/`FALSE`. Acceptance: `FV(6%/year, 10 years, -100 USD/month)` → `15,816.95 USD`;
`LEN(1234567)` → `7`; every built-in has a characterisation test.

**M4 — Installable alpha.** Release pipeline (`cargo-dist`, six targets, install scripts,
attestations, third-party notices); crates.io (first version by hand, then trusted
publishing; M4 design D6); LICENSE, CONTRIBUTING (DCO), SECURITY, CHANGELOG.
Phase 1 is one target and the sh installer only, with a red end-to-end test. Acceptance: on
a clean runner per target, the installer installs `0.1.0-alpha.N` and
`vinex eval "1 + 1"` prints `2`. Publishing the alpha is a human gate (§9).

**M5 — Agents.** `vinex mcp --root <dir>` exposing tools for the commands that exist
(`eval`, `get`, `set`, `check`, `calc`, `inputs`); later milestones add their tools with
their commands. SPEC §15 rewritten; `vinex agent-instructions`; MCP fuzz target. npm
packaging chosen by a POC that must answer: per-platform optional dependencies vs download;
publish ordering so a partial publish can't leave the main package pointing at missing
platform packages; behaviour with `--ignore-scripts`. Tested against a local registry
before any real publish. Copy-paste configs pin a version and include `--root`, with
absolute-path guidance for GUI apps. The Homebrew tap (moved from 0.1's channel list in
M4's scope; M4 design D6). Acceptance:
- `vinex mcp` started with cwd `/` and no `--root` → exit 2 with a hint
- a stdio test performs the handshake and lists exactly the six tools with their schemas
- `vinex_eval` with `{"expr": "29 USD + 7%"}` → `isError: true`, code `unit-mismatch`, hint
  `to increase by 7%, write  29 USD * (1 + 7%)`
- `vinex_set` on `examples/pricing.vx` (copied into the test's root) with
  `{"assignments": {"churn": "3%/month"}, "get": ["ltv"]}` → `966.67 USD`, was `725 USD`
- a `file` outside the root → `isError: true`, code `path`

The full request and response shapes are fixed in the M5 design doc. Human gates: npm
publish; Claude Desktop check from a Dock-launched app.

**M6 — Read and edit commands.** One phase per capability, each with its MCP tool:
`explain`; `query`; `add` and `delete`; `fmt` (with a fuzz target asserting idempotence).
Acceptance per phase: exact output on `tests/fixtures/` files; `fmt` is idempotent on every
example and on SPEC.

**M7 — Imports between files.** SPEC §6.5. Acceptance: tests for `..` escape, symlink
escape, import cycles, `unit` and `rate` propagation with conflicts, and `set` on an
imported input exiting 2 with the declaring file named. The static name pass
(`src/resolve.rs`, `Resolver::is_top`, `value_end`) must learn import aliases and imported
names: today `import "other.vx" as a` with `y = IF(false, a.price, 1)` adds a static
`unknown-name` for `a` on top of the `import` error (M1b phase 4 review N5).

**M8 — Precision and remaining built-ins.** Pure-Rust 34-digit arithmetic (no GMP; library
chosen by POC under the dependency policy); solver semantics (§6); `IRR`, `XIRR`, `RATE`,
`NPER`; `--precision` and `--exact`; the ~45 missing built-ins with characterisation tests;
per-table indexes so row-dependent lookups and conditional aggregates aren't quadratic:
hash indexes for exact matches (`SUMIFS`, `COUNTIFS`, `XLOOKUP`, `MATCH` exact) and sorted
indexes with prefix sums for range criteria (`">"`, `"<="`, …); the same for conditions
inside computed columns that M1b's row-invariant caching can't share (a `where` over the
formula's own table, `share = value / SUM((t where value > 0).value)`, and per-row override
formulas, both quadratic today: M1b phase 5 review N1, N2). Acceptance: the mpmath vector file (every irrational function
and solver, hard rounding cases, multi-root cash flows such as `[-100, 230, -132]` with a
stated expected root per guess, and `domain` cases) passes on every CI OS with identical
output; the `SUMIFS`, `XLOOKUP` and range-criterion performance cases in §3 meet their ceilings.

**M9 — CSV import and export.** SPEC §16.5 written in full first; CSV fuzz target.
Acceptance: fixtures for quoting, embedded newlines, BOM, `;` delimiters, locale decimals,
dates and blank cells; round trip `display(read(display(x))) == display(x)` for every cell.

**M10 — Docs and editor.** mdBook site (D6); tutorial, language guide, CLI and MCP
reference, agent guide, five worked examples; transcript tests for every `console` block;
VS Code grammar package (publishing is a human gate). Launch materials note that GitHub
won't highlight `.vx` until Linguist accepts the language, which needs real-world usage;
a Linguist PR is filed once its usage threshold is met. Acceptance: the tutorial runs as a
transcript test in CI on all three OSes.

**M11 — Accuracy benchmark.** 200 tasks with answers computed independently (Python
`decimal`/`fractions`, hand-checked) — never by vinex; currency tasks give rates in the
prompt; pinned model IDs; runs with and without vinex; raw transcripts published; the
claim is "re-scorable", not "reproducible". Built against the M5 build, then re-run on
`0.1.0-rc.1` before publishing. A null or negative result doesn't block the release; it
changes the launch message (D10). API keys stay with the human.

**M12 — Release candidate and launch.** Fuzz soak (§3); contract
freeze (SPEC "0.1"); `0.1.0-rc.1` through every channel from one tag; benchmark
re-run; fresh-runner install checks; then `0.1.0`. Human gates: every publish, the
announcement.

## 9. Human gates

The autonomous loop stops and asks at each of these; agents never hold the credentials:
- every publish: GitHub Release, crates.io, npm, Homebrew tap, VS Code Marketplace
- creating accounts and secrets: registry tokens, signing certificates, Apple developer
  account, benchmark API keys, the Homebrew tap repository
- manual checks: Claude Desktop from a Dock-launched app, the announcement
- re-sign-off of this roadmap after M0 if scope moves, and of each milestone design

## 10. Supply chain

- GitHub artifact attestations on every release artifact; `npm publish --provenance`;
  crates.io trusted publishing from CI
- Checksums signed with minisign at M12 (M4 design D8); the public key published in the README and in at least
  two places not deployed from the vinex repository (e.g. the maintainer's own website and
  the launch announcement), so a compromised repository alone can't swap it
- macOS notarisation and Windows signing per D9 (macOS notarisation: its own feature after
  M4, before M12; M4 design D7)
- GitHub immutable releases, on from M4 (M4 design D15)
- MCP configs pin a version (`npx -y @vinexhq/vinex@0.1.0 mcp --root …`); the docs explain the
  trade-off
- `cargo deny`, `cargo-about` notices, GitHub Actions pinned by commit SHA

## 11. Decisions

Signed off 2026-12-08: every recommendation accepted, except where the **Outcome** column says otherwise.

| # | Decision | Recommendation and outcome |
|---|----------|----------------|
| D1 | Excel `.xlsx` import and export | **Both in 0.2.0.** Overrides the policy note "never 0.2" for this purpose; CSV covers data exchange in 0.1.0. |
| D2 | Licensing | Code **MIT OR Apache-2.0**; spec text **CC BY 4.0**; contributions under the **DCO** (sign-off), not a CLA — the open-core plan builds paid products on top rather than relicensing the core. |
| D3 | Channels and name | Install script + GitHub Releases, crates.io, Homebrew tap, npm. Names are free on all four registries (checked 2026-12-07); **trademark search** (USPTO, EUIPO, INPI) and npm scope check before M4. *npm (2026-12-11): the `@vinex` scope was taken, so the human created the `vinexhq` organisation (scope `@vinexhq`); the unscoped `vinex` package name was still free. M5's npm POC picks the package layout (e.g. `vinex` with `@vinexhq/*` platform packages).* *Trademark screening (2026-12-11, agent, free databases: USPTO Trademark Search and WIPO Global Brand Database covering EUIPO, INPI-BR and Madrid; not legal advice): no live VINEX mark for software. Live VINEX marks are flame-resistant fabric and protective clothing (Milliken/Westex: US 24, EU 9/24/25, BR 9/24), asphalt chemicals (AECI, US 1/19), a wine exchange (Madrid 36) and sports goods (EU 28). Near marks in software: Winex (Winex Software GmbH, EU 9/39/42, registered 2024, logistics and AI software; identical in German pronunciation), VINIX (US 9/38/42, pending, business communication SaaS), VAINEX (BR 42, pending, software services). The human decided whether to proceed (see the M4 design, H1).* Names get reserved by publishing the real alpha, not placeholders. *(Amended 2026-12-11, M4 design D14: the trademark search and npm scope check were done before M4's phase 1; the human kept the name.)* *npm layout (M5 design D8): `vinex` with `@vinexhq/vinex-<os>-<cpu>` platform packages.* *(Amended 2026-12-17: at the first publish npm refused the unscoped `vinex` as "too similar to existing packages vinyl, viem, vite, knex, vuex", though it was free; the main package is `@vinexhq/vinex`, beside the six platform packages.)* |
| D4 | Compatibility | The §2 contract, frozen at M12. |
| D5 | `month` = 1/12 year | Keep, with the narrowly triggered `convention` warning (§6) on every surface and one line in the agent instructions. |
| D6 | Docs domain | mdBook on GitHub Pages. **Outcome: domain still open** — choose before M10 (M4 uses GitHub Release URLs; M4 design D14) (e.g. vinex.dev, availability not checked). |
| D7 | Telemetry | None. |
| D8 | Repository home | **Outcome: done 2026-12-08** — moved to the `vinexhq` organisation: `github.com/vinexhq/vinex`, public since creation; `plans/` and `reviews/` on branches and in pull-request history are public working artifacts (M4 design D13). |
| D9 | Signing | macOS notarisation (needs an Apple developer account) — recommended, since browser-downloaded binaries are blocked otherwise; Windows signing deferred, documented. *(M4 design D7: notarisation is its own feature after M4, before M12.)* |
| D10 | Benchmark outcome | Doesn't block the release; publish whatever it shows. |
| D11 | Rust library API | The crate keeps its library (fuzz targets and tests use it), but every module is `#[doc(hidden)]` and the README states there's no API promise in 0.1. |
| D12 | Mutation testing | 2026-12-11: mutation testing dropped (cost exceeded value; the characterisation tests with independent references and the oracle stay). |

## 12. Process changes (applied when this roadmap is signed off)

- `design-and-planning.md`: define **roadmaps** (goal, contract, criteria, milestones,
  decisions); each milestone needs its own design doc.
- `workflow.md`: the autonomous loop stops at the human gates in §9; the npm path is tested
  against a local registry before publishing.
- `policies.md`: 0.2.0 is allowed for features deferred by D1; after the M12 freeze,
  breaking changes go through §2 (new pragma for file semantics, new minor for items 2–4).
- `CLAUDE.md`: the performance job is the one place release builds are used.

## 13. Risks

| Risk | Mitigation |
|------|------------|
| The evaluator rewrite is an architectural change | M1b early, right after M1a makes I/O safe; fuzz and performance gates from then on |
| Untrusted files and MCP requests (DoS, writes, disclosure, confusables) | §7, M1a/M1b/M2/M5 tests, fuzzing |
| Supply chain compromise | §10 |
| 34-digit functions and solvers are subtle | mpmath vectors, hard cases, multi-root cases, all OSes |
| Freezing the contract too early | Freeze at M12, after every surface exists; Excel mode stays unstable until 0.2 |
| Structural limits too tight for real models | Sized against the §3 workloads with margin in M1b's design doc; changing them later needs a new pragma. Work limits are resource limits, so evaluator changes can't flip a committed result |
| Models don't call the tool unless prompted | M11 measures it; tool descriptions and instructions tuned |
| MCP protocol changes | Pin a protocol version; handshake test |
| Name or trademark conflict | D3 search before M4 |
| One maintainer, many channels | One release drives every channel: the human publishes the draft a checked run prepared, and that publish starts crates.io (M4 design D3); drop a channel rather than let it rot |
| A very wide table row parses in quadratic time and the parse can't be interrupted (one 128,000-cell row: 21 s, past `--timeout`; found in M6) | Fix before the contract freezes: charge or bound the parse per cell (`fuzz/KNOWN.md`, "Known issues found outside fuzzing") |
| Bad release after launch | Patch process: CHANGELOG, yank rules for crates.io and npm, MSRV stated |

## 14. Non-goals for 0.1.0

Excel parity; a GUI, web app or hosted service; live data connectors; network access during
evaluation; a stable Rust library API; guarantees beyond §2.
