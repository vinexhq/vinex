# M1a — Safe files and no crashes

- **Status:** signed off 2026-12-08 (draft 4, after three adversarial review rounds in
  `reviews/m1a-safe-files/design.md`), including the number model, the date-token rule, the
  new dependencies and the roadmap's M1a note
- **Date:** 2026-12-08
- **Roadmap:** `plans/roadmap-0.1.md`, milestone M1a
- **Audit findings owned:** A1, A2, A5, A6, A7 (write side), A8, A9, A10, A11, A16, A20,
  A27, A37, A42, B1, B2, B3, B4, B5, B-S19 (the date range only; the `DATE` year rule stays
  in M3b), C2, C6, C18, C29 (date range) —
  see `plans/prototype-audit.md` and `plans/prototype-audit/area-*.md`. A11, B-S19 and C29
  move here from M3a/M3b because this milestone decides the date range and the date token.
- **Moved in from M1b:** the parser's nesting-depth limit (needed for fuzzing to stay green;
  internal deviation, noted in the roadmap).

## Goal

After M1a, running vinex on any file, expression or Markdown document is safe:

1. **No crash or hang** on any input the audit or this design's review found, and none the
   fuzz targets find.
2. **Every write is correct and idempotent:** `calc` and `set --write` change only the
   bytes they mean to change; what they write reads back as the same values; a second
   `calc` changes nothing.
3. **vinex only touches its own files:** it reads `.vx` and Markdown files, refuses
   anything else without printing it, never writes through a symlink or over a read-only
   file, and never leaves a half-written file.
4. **CI** runs the quality gates on Linux, macOS and Windows, plus fuzzing and a
   performance job.

The evaluator is rewritten in M1b. M1a fixes crashes inside today's evaluator with targeted
checks and makes I/O safe, so M1b can be built against fuzzing and CI.

## 1. Surface

Message wording below is illustrative and not part of the 0.1 contract (roadmap §2); error
codes, exit codes, values and file contents are.

### 1.1 The number model

Three rules replace "build the exact value, then check its size":

1. **Exact while small.** A number stays an exact fraction while its numerator and
   denominator have at most 1,000 digits each (unchanged from SPEC §8.1).
2. **Rounded during the computation, not after.** When an operation's exact result would
   pass that bound, vinex computes it inexactly and rounds the result to 34 significant
   digits. Powers use repeated squaring; once past the bound, intermediate values carry
   34 + ⌈log₁₀ n⌉ + 10 working digits, so rounding errors amplified by later squarings stay
   below the 34th digit's neighbourhood (at least 30 correct digits). `x^n` costs about
   log₂(n) multiplications. Finance compounding uses the same power.
3. **A fixed magnitude range.** Every non-zero number has magnitude between 10⁻¹⁰⁰⁰⁰ and
   10¹⁰⁰⁰⁰. A result outside it is a `limit` error. Literals are checked the same way
   before they are built.

Plus two limits on literals and units:
- a number literal has at most 1,000 digits (exponent digits not counted); longer is a
  `limit` error. This applies wherever a number is parsed: expressions, data cells, grid
  cells, `VALUE()`, CLI values;
- a unit's exponent in any literal or result is within ±100; beyond that is a `limit` error.

```console
$ vinex eval "PMT(4.5%/12, 360, 200000 USD)"     # works today; keeps working
-1,013.37 USD
$ vinex eval "(1 + 4.5%/12)^360"
3.8477
$ vinex eval "2^5000" --json | jq -r .value.value | cut -c1-16
1412467032139426                                  # inexact, magnitude 10^1505

$ vinex eval "1e999999"                           # used to hang
error[limit]: number is out of range (beyond 10^10000)
  | 1e999999
  | ^^^^^^^^
$ vinex eval "1.5e-9223372036854775808"           # used to panic
error[limit]: number is out of range (below 10^-10000)
$ vinex eval "10^4294967296"                      # used to say "not a finite number"
error[limit]: result is out of range (beyond 10^10000)
```

An 8-line file that squares `1e1000` repeatedly now stops at the fourth square with
`!limit` instead of running for minutes. `(1 + 1e-33)^(10^33)` gives `2.71828…` with at
least 30 correct digits (today: `1`).

The range is part of file semantics, so it constrains M8: the 34-digit library M8 chooses
must represent magnitudes up to 10^±10000 (a decimal128-style exponent range of ±6144 isn't
enough).

**ROUND, ROUNDUP, ROUNDDOWN, ROUNDBANK with digit count `n`:**
- `n` beyond the value's exact decimal places: the value is returned unchanged
  (`ROUND(1.5, 4294967296)` → `1.5`);
- a value without a finite decimal expansion (`1/3`) and `n > 1000`: the result is the
  value rounded to 34 significant digits, inexact (the exact answer would pass the 1,000-digit
  bound);
- `n < -10000`: `0` (every number is below 10¹⁰⁰⁰⁰);
- no digit count is ever truncated to 32 bits or wrapped.

```console
$ vinex eval "ROUND(1.5, 100000000)"              # used to hang
1.5
$ vinex eval "ROUND(1234, -9223372036854775808)"  # used to panic
0
```

### 1.2 Dates

Dates range from **0001-01-01 to 9999-12-31**. A **date token** is a group of four or more
digits, a dash, digits, a dash, digits, with no spaces (`\d{4,}-\d+-\d+`), not followed by
another digit: `2026-01-05`, `2026-1-5`, `20260-01-01`, `2026-01-011`. Only `YYYY-MM-DD`
with a valid calendar date in range is accepted; any other date token is a `parse` error
with a hint, never silent subtraction (audit A11). Shorter first groups aren't date tokens,
so `100-20-5` is still subtraction (`75`), `x-1-2-3` still works, and a data cell
`555-123-4567` is still text. `2026-01-01-7 days` is a date minus seven days, as today.

```console
$ vinex eval "2026-02-29"
error[parse]: 2026-02-29 is not a valid date (February 2026 has 28 days)
  hint: for subtraction, put spaces around `-`: 2026 - 02 - 29
$ vinex eval "0000-01-01"
error[parse]: dates start at 0001-01-01
$ vinex eval "2026-1-5"
error[parse]: dates are written YYYY-MM-DD: 2026-01-05
  hint: for subtraction, put spaces around `-`: 2026 - 1 - 5
$ vinex eval "DATE(1000000000000000000, 1, 1)"
error[domain]: date is out of range (0001-01-01 to 9999-12-31)
$ vinex eval "2026-01-01 + 9223372036854775000 days"
error[domain]: date is out of range (0001-01-01 to 9999-12-31)
```

All date arithmetic uses checked integers.

### 1.3 Evaluations that used to crash

```vinex skip
unit z = 0 m          # error[domain]: a unit's size must be positive
rate EUR = 0 USD      # error[domain]: a rate must be positive
rate GBP = -2 USD     # error[domain]: a rate must be positive
```

```console
$ vinex eval "PMT(0, 0, 100)"
error[domain]: PMT needs a non-zero number of periods
$ vinex eval "FV(5%, 0, -100, -1000)"             # zero periods is fine for FV and PV
1,000
$ vinex eval "PMT(-1, 2, 100, 0, 1)"
error[div-zero]: PMT divides by zero (1 + rate × type = 0)
$ vinex eval "PV(-1, 2, 100)"
error[div-zero]: PV with a rate of -100% divides by zero
$ vinex eval "NPV(-1, 100)"
error[div-zero]: NPV with a rate of -100% divides by zero
$ vinex eval "SQRT(2 * 10^400)" --json | jq -r .value.value | cut -c1-13
1414213562373                                     # inexact; ≥16 correct digits until M8
$ vinex eval "((1 m)^100000)^100000"
error[limit]: unit exponent is out of range (beyond ±100)
$ vinex set model.vx --rate "EUR=0 USD"
error[domain]: a rate must be positive
$ echo $?
2
```

### 1.4 Which files vinex reads

- **Readable:** regular files whose name ends in `.vx`, `.md` or `.markdown`
  (case-insensitive), and `-` (stdin). This applies to every file argument, including
  `eval -f`.
- **Symlinks** are followed for reading only; the resolved file must itself be a regular
  file with an allowed extension, and the **resolved** name decides `.vx` vs Markdown. A
  symlink `notes.vx → ~/.aws/credentials` or `zero.vx → /dev/zero` is refused.
- The type is checked with `stat` **before** opening (so a FIFO named `x.vx` can't block),
  and again on the opened handle.
- Anything refused: exit 2, `error[path]`, and nothing from the file is printed.
- **Size:** files and stdin are read up to 50 MB (+1 byte to detect more). A larger input
  is the structural `limit` error of roadmap §2: exit 1, `error[limit]` at line 1, nothing
  from the file printed, and the file is never written. The 50 MB value is fixed, not configurable (SPEC §14.6 changes).
- **stdin** is read as `.vx`, or as Markdown with `--markdown`. `--markdown` with a file
  argument is a usage error (exit 2).

```console
$ vinex check secrets.env
error[path]: vinex reads .vx and Markdown files; refusing `secrets.env`
$ vinex check NOTES.MD
NOTES.MD: ok
$ printf 'x = 2 * 3\n' | vinex get - x
6
```

### 1.5 Which files vinex writes

- Only files it may read, never `-`, never through a symlink (`calc --check` and read-only
  commands may follow a symlink; `calc` and `set --write` on a symlink are refused even if
  nothing would change).
- **Read-only** files (no write permission for the current user) are refused: exit 2,
  `error[path]`, file unchanged.
- **Atomic replace:** write a new file in the **same directory** with an unpredictable name
  (`.<name>.vinex-<random>`), created exclusively with mode `0600`; write and `fsync` it;
  set its permissions and group to the original file's; rename it over the original (Unix)
  or `ReplaceFileW` (Windows); `fsync` the directory where supported. On Windows, if the
  target is locked by another program, exit 2: the original is kept and the temporary file
  removed.
- **In-place instead of replace** when replacing would change the file's identity: the file
  has several hard links, its owner isn't the current user, its group can't be kept, or the
  temporary file can't be created. The new content is prepared in full first. This case is
  documented.
- **Line endings:** each line keeps its own ending; a new line (the version line) takes the
  first line's ending.
- **stdin:** `calc -` and `set - --write` write the updated document to stdout. Status lines
  and diagnostics go to stderr. With `--json`, stdout is the JSON report and the document is
  in its `content` field. The document is the file's content, so it isn't escaped (§1.6
  applies to diagnostics only).

```console
$ vinex calc link.vx
error[path]: refusing to write through the symlink `link.vx`; run vinex on its target
$ chmod 444 locked.vx && vinex calc locked.vx
error[path]: `locked.vx` is read-only
$ chmod 600 private.vx && vinex calc private.vx && stat -c %a private.vx   # Linux
600
$ printf 'x = 1\n' | vinex calc -
# vinex 0.1
x = 1
$ ls ./-
ls: ./-: No such file or directory
```

The summary line says what changed, e.g. `model.vx: ok, added the version line` instead of
`updated 0 result(s)`.

### 1.6 What vinex prints

Diagnostics, file paths and source lines never contain raw control characters: C0 controls
except tab, DEL, and C1 controls (U+0080–U+009F, including U+009B) are shown as `\u{1b}`
style escapes, and the caret under a source line is aligned to the escaped text. Text
values display the same escapes, and `\u{…}` (1–6 hex digits) is a new string escape, so
displayed text reads back as the same text.

### 1.7 Table rows and cells written by `calc` and `set --write`

**Row comments.** In a table row, an unquoted `#` that is the first non-space character
after a pipe starts the row comment when it is followed by a space, a tab or the end of the
line, **or** when no `|` follows it on the line. The rest of the line is comment, even if it
contains `|`. So:
- `| #ff0000 | red |` is two cells (`#` followed by text and a later pipe);
- `| 2 |  # note | see appendix` is one cell and a comment;
- `| 2 |  #todo` is one cell and a comment (no later pipe), as today.

A cell whose text starts with `#` followed by a space, or a cell starting with `#` that is
the row's last and has no closing pipe, must be quoted (`"# 3"`).

**Cell encoding.** There are two kinds of written cell:
- **Computed-column output** (written by `calc`) is ignored on read, so it uses the display
  form. It only has to be unambiguous: never mistaken for an override or a comment.
- **Data cells** (written by `set --write`) are input, so they must read back as exactly the
  same value. `set` writes **what the user typed**, never a display form, classifying the
  typed value in this order:
  1. a data-cell literal (number, negative number, percent, quantity, date, `true`/`false`,
     quoted text, `,` grouping allowed) → written as typed (`29.999`, `-7`, `5 USD`);
  2. starts with `=` → a formula cell, written as typed;
  3. parses as an expression that is constant or references only names declared in the
     file → a formula cell `= …` (`1/3` → `= 1/3`, `price * 2` → `= price * 2`);
  4. anything else → text, encoded as below (`startup`, `São Paulo`, `a|b`).

  So `plan=startup` writes the text `startup` (no name `startup` exists); to store text that
  happens to be a declared name, quote it (`plan="price"`). After building the cell, `set`
  re-parses it and exits 2 if it doesn't give the same value.
- **Text** is written bare when bare text parses back to the same text; otherwise it's
  quoted with escapes. Quoting is needed when the text contains a control character, starts
  with `=` or `"` or with `#` and a space, has leading or trailing spaces, or would parse as
  another literal (`12`, `true`, `2026-01-01`, `5 USD`). `|` is always written `\|`.

**Row completion.** When `calc` or `set --write` writes a cell in a row that has fewer cells
than the header, or no closing pipe, it rebuilds that row: existing cells kept verbatim,
missing data cells empty, missing computed cells filled, the closing pipe added, then the
row comment unchanged. Rows never gain more cells than the header; separator rows are never
touched.

```vinex skip
# before calc
table t
| a | b = a * 2 | c = a * 3 |
| - | --------- | --------- |
| 1 |
| 2 |  # note | see appendix
| 3 | 6

# after calc; a second calc changes nothing
table t
| a | b = a * 2 | c = a * 3 |
| - | --------- | --------- |
| 1 | 2 | 3 |
| 2 | 4 | 6 |  # note | see appendix
| 3 | 6 | 9 |
```

```vinex skip
table t
| k | s = k & "\n\|x" | eq = "=" & k |
| - | --------------- | ------------ |
| 1 | "1\n\|x"       | "=1"         |
```

### 1.8 `set --write` rules

- Targets are resolved before writing; two assignments that resolve to the same value or the
  same cell (`customers[1].seats` and `customers[plan == "pro"].seats`) are a usage error,
  exit 2, nothing written.
- A value assignment's text must be one line with no control characters, and the declaration
  line after the edit must parse back to the same expression (so `#` outside a string, or a
  newline, can't inject a comment or a new declaration). Otherwise: exit 2, nothing written.
- Cell values are encoded by the data-cell rule in §1.7; writing to a short row completes
  it.
- `--rate "EUR=1.10 USD" --write` edits the `rate EUR` declaration the parser recorded in the
  evaluated namespace — never prose, a `skip` block or another file. If the namespace
  declares the same pair more than once, exit 2 naming the lines. If only the reverse pair
  is declared (`rate USD = 0.92 EUR`), exit 2: "only the reverse rate is declared (line N);
  edit it by hand".

```console
$ vinex set f.vx 't[1].name=a|b' --write && grep '^| a' f.vx
| a\|b | 1 |
$ vinex set p.vx $'x="a\ny = 5 # "' --write
error: the value must be a single line
$ vinex set p.vx 'churn=5%/month' 'churn=3%/month' --write
error: `churn` is assigned more than once
```

### 1.9 Markdown

Blocks are found with a CommonMark parser (`pulldown-cmark`, `default-features = false`),
not by matching lines:
- fences of backticks or tildes; an info string whose first word is `vinex` opens a vinex
  block; attributes: none, `isolated`, `skip`;
- an unknown attribute (```` ```vinex isolate ````) is an **error** (`fence-attribute`,
  exit 1), so a typo can't silently turn a block off;
- only top-level blocks are evaluated. A vinex fence inside a list item or a blockquote gets
  a `fence-container` warning and is not evaluated or written;
- an unclosed fence runs to the end of the document (CommonMark) and gets an
  `unclosed-fence` warning;
- code inside other blocks, HTML blocks and indented code is never treated as a fence;
- content indentation follows CommonMark (a fence indented by *n* spaces strips up to *n*
  from its content lines), and writes map back to the original bytes;
- each block is a syntactic unit: a bracket still open at the end of a block is a `parse`
  error at the block's last line.
- *(phase 5 deviation, user-visible)* a block whose content can't be mapped back to the
  file's bytes (a tab in the indentation an indented fence removes) is evaluated with a
  `fence-indent` warning and never written: `calc` leaves it, `set --write` exits 2.

### 1.10 CI

`.github/workflows/ci.yml` on every PR and push to `main`, plus `.gitattributes` setting
`* text=auto eol=lf` so Windows checkouts keep LF (CRLF fixtures are generated by the tests).

| Job | Runs on | What |
|-----|---------|------|
| gates | ubuntu, macos, windows | `cargo test`, `cargo clippy --all-targets -- -D warnings`, `cargo fmt --all -- --check` |
| fuzz | ubuntu, nightly | each target 2 minutes (10 minutes total) with `-timeout=10 -rss_limit_mb=2048 -max_len=4096`; corpora cached; any finding fails the job and uploads the input |
| perf | ubuntu (musl release), macos (arm64 release), windows (x64 release) | the roadmap §3 cases that exist in M1a, each with a 120 s timeout; **report-only** (ceilings enforced from M1b). Share-of-total is expected to time out and the 1M-row chain to abort until M1b — both are
recorded, not failed; `SUMIFS`, `XLOOKUP` and range-criterion cases are added in M8 |

Fuzz targets: lexer, expression parser, document parser, Markdown extraction, and `calc`
round trip. The round-trip target asserts: no panic; applying `calc`'s edits and running
`check` gives the same values and the same errors as before; a second `calc` makes no edits.
Each fuzz target runs its input on a thread with the same 1 GB stack the CLI uses, so
evaluator recursion behaves as it does in the binary; with `-max_len=4096`, dependency and
operator chains stay far below that depth until M1b removes the recursion. The parser's
nesting limit (256) covers nesting. The harness joins the worker thread and re-raises its panic, so crashes there are reported.
A finding whose fix needs M1b's evaluator rewrite is recorded in `fuzz/KNOWN.md` (owned by
M1b: the input, the cause and the reason) **and** gets a skip predicate in the harness that
recognises that cause (e.g. "evaluation of a dependency chain deeper than N"), so libFuzzer
doesn't keep rediscovering it; M1b removes the predicates. Everything else is fixed in M1a.

## 2. Spec changes

| Section | Change |
|---------|--------|
| §4.4 | Number literals: at most 1,000 digits; magnitude within 10⁻¹⁰⁰⁰⁰…10¹⁰⁰⁰⁰; otherwise `limit`. Any three-group digits-and-dashes token is a date token; only valid `YYYY-MM-DD` dates from 0001 on are accepted, anything else is a `parse` error. New text escape `\u{…}`. |
| §4.5 / Appendix A | Nesting depth (brackets, calls, unary chains) at most 256; deeper is a `limit` error. |
| §6.3 | A unit's size and a rate must be positive; otherwise a `domain` error at the declaration. |
| §8.1 | The three-rule number model in §1.1; unit exponents within ±100; `ROUND` family rules. |
| §8.4 | Date range 0001-01-01 … 9999-12-31; computed dates outside it are `domain` errors. |
| §9.1 | The row-comment rule in §1.7 (`#` followed by a space, tab or end of line, or with no later pipe); cells that would read as a comment are quoted. `calc` and `set --write` complete short rows (§1.7); this replaces "`fmt` writes the missing cells". |
| §9.4, §11.1 | Cell encoding (§1.7). |
| §10 | Grids and `table … excel` marked "unstable in 0.1". |
| §12.1 | `domain` and `limit` can be static (declarations, literals, file size) as well as runtime. New codes: `path` (request-level), `fence-attribute` (static). New warning codes listed with the others: `fence-container`, `unclosed-fence`. |
| §13.2 | `PMT` with zero periods → `domain`; zero divisors in `PMT`, `PV`, `FV`, `NPV` → `div-zero`; `FV` and `PV` with zero periods are valid. |
| §14.1 | `--markdown`; `set` rules (§1.8); `calc -` and `set - --write` output to stdout. |
| §14.5 | Markdown rules (§1.9). |
| §14.6 | Read and write rules (§1.4, §1.5), output escaping (§1.6); the 50 MB file limit is fixed (no longer "configurable") and applies to stdin too. |

## 3. Non-goals

- Correctly rounded 34-digit results — M8 (M1a's inexact powers and finance results have at
  least 30 correct digits; `SQRT` and other functions computed through f64 have at least 16)
- Static name resolution, iterative evaluation and step accounting — M1b. Long dependency
  chains can still exhaust the stack until then; the 1 GB stack workaround stays
- Project-root confinement for imports (M7) and MCP root rules (M5)
- Reading-side fix for files already containing unquoted `=…` output (A7 read side) — M3a
- BOM, confusables, bidi — M2

## 4. Unknowns

| Unknown | Resolution |
|---------|------------|
| Allocator for musl builds | POC in phase 1: time the perf cases on musl with the default allocator and with `mimalloc`; choose by measurement |
| Fuzzing in GitHub Actions (nightly, corpora, artifacts) | POC in phase 1: one target end to end in CI |
| Windows atomic replace and hard-link count | `ReplaceFileW` and `GetFileInformationByHandle` through `windows-sys` (a direct dependency on Windows only; already in the tree via `clap`, checked with `cargo tree --target x86_64-pc-windows-msvc`). Phase 3 tests on the Windows runner |
| `pulldown-cmark` offsets for fences with indented content | POC in phase 5 before the rewrite: map every content line back to its original bytes on the §6 Markdown cases, including tab-indented fences (CommonMark expands partial tabs, so a content line isn't always a substring of the source) |

**New dependencies** (policy: each needs a reason): `pulldown-cmark` (CommonMark is too
subtle to hand-roll — the audit found five fence bugs), `windows-sys` on Windows (atomic
replace and link counts aren't in `std`), `libfuzzer-sys` in the separate `fuzz/` crate
only, possibly `mimalloc` for musl (phase 1 POC decides).

## 5. POC results

Phase 1's POCs and phase 5's (`pulldown-cmark` offsets) are recorded below.

### Fuzzing in GitHub Actions (phase 1)

- **Question:** does the fuzz job design work: nightly, `cargo-fuzz`, a target that runs
  each input on a 1 GB-stack thread, cached corpora, and crashing inputs uploaded?
- **Tried (locally, macOS arm64):** nightly 2026-12-05 and `cargo-fuzz` 0.13.2; built
  `fuzz/` (a standalone crate with its own `[workspace]`) and ran
  `cargo +nightly fuzz run lexer -- -max_total_time=30 -timeout=10 -rss_limit_mb=2048
  -max_len=4096`. Then planted a panic in the worker thread to check that crashes are seen.
- **Learned:** 783,658 runs in 31 s (about 25,000 inputs/s, including a thread spawn per
  input), no findings, corpus of 917 inputs in `fuzz/corpus/lexer`. The planted panic was
  reported as `deadly signal` and the input written to `fuzz/artifacts/lexer/crash-…`, the
  path the CI job uploads: libfuzzer-sys's panic hook aborts the process from the worker
  thread, and `resume_unwind` in the harness is the fallback. The main crate's gates are
  unaffected by `fuzz/`. A first build takes about 20 s locally.
- **Not yet verified:** the job itself on GitHub (nightly install, `cargo install
  cargo-fuzz --locked`, corpus cache keyed per run with a prefix restore, artifact upload).
  It runs for the first time when the branch is pushed for the PR; check its log then.

### Allocator for musl builds (phase 1)

- **Question:** is musl's default allocator slow enough on the perf cases to justify
  `mimalloc` for the musl release builds?
- **Tried:** no `cross` or `musl-gcc` on the host, so release builds were made in Docker
  (`rust:alpine`, rustc 1.100.1) for **`aarch64`-unknown-linux-musl** (the Docker VM's
  architecture, 6 CPUs, 3.8 GB) with the default allocator and with `--features mimalloc`,
  then `scripts/perf.py` ran each binary once. One run each, in a VM: indicative only.

  | Case | musl default | musl + mimalloc |
  |------|--------------|-----------------|
  | 100,000-row table, `prev()` balance + share of total | timeout (120 s) | timeout (120 s) |
  | 1,000,000-row `prev()` running balance | 10.17 s | 7.79 s |
  | 100,000-cell grid chain | 0.68 s | 0.61 s |
  | 10 MB file of 100,000 value declarations | 2.11 s | 1.58 s |

  For reference, the macOS arm64 release build (system allocator) took 5.76 s, 0.44 s and
  1.36 s on the last three cases, and also timed out on the first.
- **Learned:** `mimalloc` is about 25% faster on the allocation-heavy cases (the 1M-row
  chain and the 10 MB parse) and about 10% on the grid chain; it can't help the
  share-of-total case, whose cost is the evaluator's (M1b). The 1M-row chain didn't abort
  on musl or macOS. **Recommendation:** use `mimalloc` for the musl release artifacts,
  confirmed on x86_64 by CI: the `perf` job has a second `x86_64-unknown-linux-musl` entry
  built with `--features mimalloc`, so the first push produces both numbers on the
  shipped target. `mimalloc` is an optional dependency behind the `mimalloc` feature; it
  stays off by default until the release packaging milestone decides.

### `pulldown-cmark` offsets for fenced content (phase 5)

- **Question:** can every content line of a fenced block be mapped back to its exact bytes
  in the source, so `calc` writes land in the right place, including indented and
  tab-indented fences?
- **Tried:** `pulldown-cmark` 0.13.6 (`default-features = false`), `Parser::new(src)
  .into_offset_iter()`, printing each event's range and text for: plain, tilde, 1–3-space
  indented fences (content more and less indented than the fence), a 4-space and a
  tab-indented "fence", content starting with a tab under a 0- and a 2-space fence, a fence
  in a list item (also after `-\t`) and in a blockquote, unclosed fences (with and without
  a final newline), CRLF (also indented), a lone CR in content, NUL, a four-backtick block
  holding a ```` ```vinex ```` example, an HTML block, inline ```` ```vinex``` ````, info
  strings with a tab, a backtick, an entity (`vin&#101;x`), and a BOM before the fence.
- **Learned:**
  - `Start(CodeBlock(Fenced(info)))`'s range starts at the fence's first character (after
    its indentation) and ends after the closing fence, or at the end of the document for
    an unclosed one. Content comes as `Text` events whose ranges are the source bytes;
    indentation stripped per CommonMark is simply not in any range, and CRLF's `\r` is
    skipped (`"x = 1"` then `"\ny = 2"`). NUL is passed through unchanged.
  - **The one unmappable case is a partial tab:** under a fence indented by 2, a content
    line `\tx = 1` yields a synthetic `Text("  ")` with an *empty* range, then `x = 1`. The
    text isn't a substring of the source. A lone CR inside content stays in the text
    (pulldown doesn't split there either), but our line model and CommonMark's can still
    disagree on such input.
  - Container fences (list item, blockquote) come between `Start(Item)`/`Start(BlockQuote)`
    and their `End`, so "top level" is "no open container tag". A 4-space or tab-indented
    fence is an indented code block; a four-backtick block's content, HTML blocks and inline
    code never produce a vinex fence. The info string is entity- and escape-decoded
    (`vin&#101;x` reads as `vinex`), as CommonMark renderers show it; a backtick fence's info
    string can't contain a backtick. A BOM before the first fence makes it a paragraph
    (BOM handling is M2).
- **Decision:** each content line is rebuilt from the `Text` events (line, byte column,
  text) and checked against the file: a block is *exact* when every content line is the
  suffix of its own file line from that column, on consecutive lines after the fence.
  Exact blocks are evaluated and written. A block that isn't exact (a partial tab, or a
  line break the two line models see differently) is evaluated from the parser's text, but
  `calc` and `set --write` don't write into it, with a warning, rather than guess.

## 6. E2E acceptance test

`tests/safety.rs` drives the real binary. **Phase 1 writes every case below.** Cases not yet
delivered are listed in the file's `PENDING` table, and the test asserts that each pending
case still fails (with a 2 s timeout) — so the tree stays green, the red state stays
visible, and when a phase makes a case pass the test fails until the case moves out of
`PENDING`. Pending cases that could harm the machine running the tests today (#18's
`/dev/zero`, the hang cases #1, #3, #6) are marked `unsafe_while_pending` and are not executed
until delivered. At the end of M1a, `PENDING` is empty. No `#[ignore]`.

"No hang" means the command finishes within 10 s on a debug build.

| # | Input | Expected |
|---|-------|----------|
| 1 | `vinex eval "1e999999"` | exit 1, `error[limit]`, no hang |
| 2 | `vinex eval "1.5e-9223372036854775808"`, `"10^4294967296"` | exit 1, `error[limit]` each, no panic |
| 3 | `vinex eval "ROUND(1.5, 100000000)"`, `"ROUND(1.5, 4294967296)"`, `"ROUND(1234, -9223372036854775808)"` | `1.5`, `1.5`, `0`; no hang |
| 4 | `vinex eval "PMT(4.5%/12, 360, 200000 USD)"` | `-1,013.37 USD` |
| 5 | `vinex eval "2^5000" --json` | `value` starts with `1412467032139426`, `exact` false |
| 6 | file: `a0 = 1e1000`, `a1 = a0 * a0` … `a7 = a6 * a6`; `vinex check` | exit 1, `a4`…`a7` are `!limit`, no hang |
| 7 | `vinex eval "PMT(5%, 1000000, 100)"` | exit 1, `error[limit]` (1.05^1000000 ≈ 10^21189 is out of range; M8 may return `-5` instead), no hang |
| 7b | `vinex eval "(1 + 1e-33)^(10^33)" --json` | `value` starts with `2.7182818284590452353602874` |
| 8 | file with `unit z = 0 m`, `rate EUR = 0 USD`, `rate GBP = -2 USD` and conversions through them | `check` exit 1, `error[domain]` at each declaration, no panic |
| 9 | `PMT(0, 0, 100)`; `PMT(-1, 2, 100, 0, 1)`; `PV(-1, 2, 100)`; `NPV(-1, 100)`; `FV(5%, 0, -100, -1000)` | `error[domain]`; `error[div-zero]`; `error[div-zero]`; `error[div-zero]`; `1,000` |
| 10 | `vinex eval "SQRT(2 * 10^400)" --json` | `value` starts with `1414213562373`, `exact` false |
| 11 | `vinex eval` of `"2026-02-29"`, `"0000-01-01"`, `"2026-1-5"`, `"20260-01-01"`, `"2026-01-011"` | exit 1, `error[parse]` at column 1 each |
| 11b | `vinex eval "100-20-5"`; `"2026-01-01-7 days"`; a data cell `555-123-4567` | `75`; `2025-12-25`; the text `555-123-4567` |
| 12 | `DATE(1000000000000000000, 1, 1)`; `EDATE(2026-01-01, 9223372036854775000)`; `2026-01-01 + 9223372036854775000 days` | `error[domain]` each, no panic |
| 13 | `vinex eval "((1 m)^100000)^100000"`; `"1 m^2147483647 * 1 m"` | `error[limit]` each, no panic |
| 14 | 300 nested parentheses around `1` | `error[limit]`, no abort |
| 15 | `vinex set model.vx --rate "EUR=0 USD"` | exit 2, `error[domain]` |
| 16 | `vinex check secrets.env` (contains `SECRET=hunter2`) | exit 2, `error[path]`, `hunter2` appears in neither stdout nor stderr |
| 16b | a 51 MB `.vx` file; and 51 MB on stdin | exit 1, `error[limit]` each; nothing from the input printed |
| 17 | `vinex calc script.py` | exit 2, file byte-identical |
| 18 | `notes.vx` symlink to a file named `credentials`; `zero.vx` symlink to `/dev/zero` (Unix) | `check` exit 2, `error[path]` each, nothing printed from the targets |
| 19 | `printf 'x = 2 * 3\n' \| vinex get - x` | `6` |
| 20 | `printf 'x = 1\n' \| vinex calc -` | stdout is `# vinex 0.1\nx = 1\n`; no file named `-` |
| 21 | `calc` on a symlink to a `.vx` file | exit 2, `error[path]`, target unchanged |
| 22 | `calc` on a read-only `.vx` file | exit 2, `error[path]`, file unchanged |
| 23 | `calc` through a symlinked parent directory | succeeds; the file in the real directory is updated |
| 24 | `calc` on a `chmod 600` file (Unix) | mode still `600` |
| 25 | `calc` on a file with two hard links (Unix, Windows) | both names show the update |
| 26 | the short-rows table in §1.7 | after `calc`, exactly the "after" text; a second `calc` changes nothing |
| 27 | the `s`/`eq` table in §1.7 with its output cells empty | after `calc`, cell `s` holds exactly the 8 characters `"1\n\|x"` (quote, 1, backslash, n, backslash, pipe, x, quote) on one line and cell `eq` holds `"=1"`; `get t.s` gives the text 1, newline, \|x; a second `calc` changes nothing |
| 28 | `vinex set f.vx 't[1].name=a\|b' --write` | cell is `a\|b`; `check` ok; `get` gives `"a\|b"` |
| 28b | `vinex set sp.vx 't[1].price=29.999' --write` (column `price: USD`); and `'t[1].price=1/3'` | cell is `29.999`, `get` fraction `29999/1000`; then cell is `= 1/3`, `get` fraction `1/3` |
| 28c | a row `\| #ff0000 \| red \|` in a two-column table; and a row `\| 2 \|  #todo` in a three-column table | first: two cells, `#ff0000` and `red`; second: one cell and a comment, and `calc` keeps `#todo` |
| 28d | `set f.vx 't[1].plan=startup' 't[1].qty=-7' --write` | cells `startup` (text) and `-7` (number); `get` gives `"startup"` and `-7` |
| 29 | table `t` with header `\| a \| b \| c \|` and row `\| 1 \|`; `vinex set f.vx 't[1].c=9' --write` | the row is exactly `\| 1 \|  \| 9 \|` (b empty, c `9`) |
| 30 | `vinex set p.vx $'x="a\ny = 5 # "' --write` | exit 2, file unchanged |
| 31 | `set p.vx 'churn=5%/month' 'churn=3%/month' --write`; and `customers[1].seats=5` with `customers[plan == "pro"].seats=6` | exit 2 each, file unchanged |
| 32 | Markdown with `rate EUR` in prose, in a `skip` block and in a `vinex` block; `set --rate "EUR=1.1 USD" --write` | only the `vinex` block's declaration changes |
| 32b | only `rate USD = 0.92 EUR` declared; `set --rate "EUR=1.10 USD" --write` | exit 2, file unchanged |
| 33 | file with LF lines and one CRLF line; `calc` | each untouched line keeps its ending |
| 34 | empty `.vx`; `calc` | file is exactly `# vinex 0.1\n`; summary says the version line was added |
| 35 | four-backtick block containing a ```` ```vinex ```` example; `calc` | file byte-identical |
| 36 | inline ```` ```vinex``` ```` in prose, then two real blocks with `1 / 0` | `check` exit 1 with both `div-zero` errors |
| 37 | ```` ```vinex isolate ```` | `check` exit 1, `error[fence-attribute]` |
| 38 | a vinex fence inside a list item | `fence-container` warning; block not evaluated or written |
| 39 | a block ending in `a = SUM(1,` and a later block starting `2)` | `error[parse]` at the first block's last line |
| 40 | a `.vx` line containing an ESC byte in an error | stderr shows `\u{1b}`; no raw ESC |

## 7. Phases

### Phase 1 — CI and numbers that can't hang (thinnest path)

`.github/workflows/ci.yml` (gates on three OSes; fuzz job; perf job, report-only);
`.gitattributes`; the allocator and fuzz POCs; `tests/safety.rs` with **all** §6 cases and
the `PENDING` table; the number-literal range and digit limit; lexer fuzz target.
Acceptance: §6 case 1 delivered; CI green on all three OSes.

### Phase 2 — Arithmetic that can't hang or crash

The date token and range with checked arithmetic; the parser nesting limit; magnitude check
on every result; rounding during powers and compounding; `ROUND` rules; unit exponent bound;
positive units and rates; finance guards; `SQRT` without `unwrap`; expression-parser and
document-parser fuzz targets.
Acceptance: §6 cases 2–15 (including 7b, 11b).

### Phase 3 — Safe file access

Read rules (extensions, regular files, symlinks resolved, 50 MB); stdin and `--markdown`;
write refusals (symlink, read-only, stdin); atomic replace and in-place fallback on Unix and
Windows; output escaping and the `\u{…}` escape.
Acceptance: §6 cases 16–25 (including 16b) and 40, on all three OSes where they apply.

### Phase 4 — Correct writes

One write engine (non-overlapping edits checked); per-line endings; empty files and the
summary line; row comments; cell encoding; row completion; `set` validation, resolved
duplicate targets and recorded rate positions; `calc` round-trip fuzz target.
Acceptance: §6 cases 26–34 (including 28b, 28c, 28d, 32b).

### Phase 5 — Markdown per CommonMark

`pulldown-cmark` POC, then block extraction with it; attributes, containers, unclosed fences;
blocks as syntactic units; Markdown fuzz target; SPEC §10 unstable note.
Acceptance: §6 cases 35–39; `vinex calc --check SPEC.md` still passes.

## Decisions at PR review (2026-12-08)

The human approved every user-visible refinement listed in PR #3's "Decisions needed before
merge" (rounding half to even for inexact results, `ROUND`-family edge cases, extra finance
`div-zero` cases, real error codes in declarations, read-only files refused up front,
column units for plain-number formulas, strings can't span lines, `get` cell encoding,
`--markdown` as a global flag, stdin JSON fields, `fence-indent` and the open Markdown
rules). Open question N4 is settled: `set` keeps the signed-off rule 3 — a value that parses
as an expression over declared names is written as a formula, even if it evaluates to an
error.
