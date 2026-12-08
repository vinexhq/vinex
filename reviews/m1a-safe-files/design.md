# Design review: M1a — Safe files and no crashes

- **Reviewer:** fresh adversarial reviewer agent (Claude Opus 5.5), not the author
- **Date:** 2026-12-08
- **Reviewed:** `plans/m1a-safe-files.md` draft 1 (untracked on `feat/safe-files`, base `acaa4ea`)
- **Method:** read the design against roadmap §2/§3/§7/§8, the audit (mapping and areas A–C), SPEC
  §4.4, §6.3, §8.1, §8.4, §9, §11, §12, §13.2, §14, and the rules. Reproduced claims with
  `target/debug/vinex` (debug build of `acaa4ea`) on files under `/tmp/vx-m1a-review/`.
  "Verified" means I ran it and saw the output quoted.

## Findings

### Blockers

#### B1 — The "estimate the size, then `limit`" rule breaks results that are correct today, including a 30-year mortgage
- **Where:** design §1.1, §2 row §8.1, Phase 1; SPEC §8.1
- **Scenario (verified today):** `vinex eval "PMT(4.5%/12, 360, 200000 USD)"` → `-1,013.37 USD`
  (`exact: false`). `4.5%/12 = 3/800`, so the exact `(803/800)^360` has about 1,046 digits, which
  is past the 1,000-digit bound. Today the power is computed and `checked()` rounds it to 34
  digits, as SPEC §8.1 says. The design's §8.1 change says that past the bound "the result is a
  `limit` error", so this standard mortgage becomes `error[limit]`. The same happens to
  `PMT(4.25%/12, 360, 200000)` (−983.88 today), `(1 + 4.5%/12)^360` (3.8477 today) and
  `2^5000` (inexact today). SPEC §8.1 says these results are inexact decimals, not errors.
- **What's wrong:** the cause of the hang is computing a *huge-magnitude* or *huge-digit* exact
  power. The fix the design gives also turns *small-magnitude* results with many digits into
  errors. Those results are cheap to get by rounding while computing.
- **Fix:** split the guard in two. (1) **Magnitude:** estimate `n · log10|base|`. Only when that
  is past a bound is the result `limit` (until M8). (2) **Digits:** when the exact result would
  pass 1,000 digits but its magnitude is in range, compute it by square-and-multiply, rounding
  to 34+ significant digits after each step. That is cheap, and it keeps SPEC §8.1 and today's
  results. Add `PMT(4.5%/12, 360, 200000 USD)` → `-1,013.37 USD` to the E2E as a
  no-regression case. Restate the §1.1 examples: `(1 + 1/3^2000)^1000` should be `≈1`
  (inexact), not `limit`.

#### B2 — Inexact values have unbounded magnitude, so a few lines of multiplication still hang; the literal and power guards don't close this
- **Where:** design §1.1, §2 (§4.4 and §8.1 rows); `src/num.rs` (`too_big` and `round_sig` bound
  the digits but not the exponent: an inexact value is still a `BigRational`)
- **Scenario (verified):**
  ```
  # vinex 0.1
  a0 = 1e1000
  a1 = a0 * a0
  …
  a8 = a7 * a7
  r = a8 > 0
  ```
  Every literal is inside the design's ±1,000 bound, and there is no `^` and no finance
  function. `get … r` takes 7.7 s with six squarings, more than 60 s with eight, and more than
  120 s with ten. Each squaring doubles the exponent, and a rounded rational of 10^256000 is
  still an 850,000-bit integer. The file is 150 bytes, so the Phase 4 `calc` write-back fuzz
  target can generate it, and the design says "findings fail the job".
- **Fix:** bound the **magnitude** of every result in one place (`checked()`): when
  |log10 x| passes a fixed bound, the result is `error[limit]` until M8. This one rule
  covers literals, powers, products and finance, so the literal-exponent rule and the power
  estimate become simple pre-checks that avoid building the value first. State the bound in
  §8.1 as part of item 1 of the contract (roadmap §2).

#### B3 — The fuzz job is specified to fail on issues the design defers to M1b, so CI can't stay green
- **Where:** design §1.6 (fuzz: "findings fail the job"), §3 non-goals ("deep nesting and long
  chains can still exhaust the stack until then; the 1 GB stack workaround stays"), Phase 1
  and Phase 4 targets
- **Scenario:** the expression-parser target (Phase 1) runs on libFuzzer's main thread (8 MB
  stack, ASan-sized frames), not on `main.rs`'s 1 GB worker. Input made of a few thousand
  `(`, `[` or `-` overflows the recursive-descent parser. The roadmap already records aborts
  at ≈400 KB with 1 GB, which is about 2.5 KB per level, so about 3,000 levels fit in 8 MB.
  The `calc` write-back target (Phase 4) evaluates arbitrary documents, so it is the
  evaluator fuzz target M1b was meant to add. It will hit evaluator panics the design doesn't
  plan to fix, for example `((1 m)^100000)^100000` (see S19). Either one makes the job fail,
  either on every PR or at random.
- **Fix:** decide this now and write it in the design. Options: (a) move a simple parser
  nesting-depth counter into M1a, with a provisional value that M1b fixes; (b) run harnesses
  on a big-stack thread and cap `-max_len`, and keep a written list of known findings owned
  by M1b; (c) restrict the `calc` target to the write-back layer (feed values through a stub)
  until M1b. Add this as an unknown and record which option was taken.

#### B4 — Date literals outside the range "don't lex as a date", which brings back silent subtraction
- **Where:** design §2 row §8.4; SPEC §4.4 ("`YYYY-MM-DD` with no spaces is always a date token")
- **Scenario (verified today):** `vinex eval "0000-01-01"` → `0000-01-01`, a date. Under the
  design's rule `0000-01-01` no longer lexes as a date, so it becomes `0 - 1 - 1` = `-2`,
  silently. A data cell `0000-01-01` in an untyped column becomes the number −2 the same way.
  `10000-01-01` already gives `9,998` today. This is the A11 class of bug, which the audit
  rates a blocker, and here the design adds it for new inputs.
- **Fix:** a date-shaped token outside 0001-01-01…9999-12-31 is an error, never subtraction:
  `parse`, or `domain` at the literal. Write it so M3a's A11 fix (invalid dates are parse
  errors) extends it rather than reversing it.

### Should-fix

#### S1 — The number-literal rule is underspecified, and a long mantissa still hangs
- **Where:** design §1.1, §2 row §4.4, §12.1
- **Scenarios:**
  - A 1 MB file `x = 1.000…0` (1,000,000 zeros) / `y = 1`: `get … y` didn't finish in 60 s
    (verified; with 100,000 zeros it takes 1.8 s). Is "implied exponent" the normalised
    exponent (0, so the literal is accepted and the file hangs) or the count of fraction
    digits? The rule must bound the number of mantissa digits too.
  - The hint says "at most 1,000 digits before or after the decimal point", but the rule is
    about the exponent. `0.1234…` with 1,500 digits passes the rule and breaks the hint;
    `1e1000` passes the rule and has 1,001 digits (C25).
  - `1e99999999999999999999` (exponent beyond `i64`) gives `invalid number`, a `parse` error,
    today, while `1.5e-9223372036854775808` would be `limit`. Choose one.
  - Data cells: an out-of-range `1e999999` in an untyped column would fall through to bare
    text (`parse_data_literal` returns `None`), silently. `VALUE("1e999999")` (through
    `parse_data_literal`) would be a `type` error, "is not a number", not `limit`.
  - §12.1 lists `limit` as **runtime**, but the design reports it as a literal with a caret.
    Is `x = 1e999999` a static error (so `IFERROR(x, 0)` can't catch it) or an error value?
    The §12.1 spec change doesn't say.
- **Fix:** state one rule for every reader (expression, data cell, `VALUE`, `set`, `--rate`):
  a bound on mantissa digits and on the exponent, the error code, static or value, and what a
  data cell does. Most of this goes away if B2's magnitude bound is the semantic rule.

#### S2 — Clamping `ROUND` digits at ±1,000 gives wrong values, and "returns x unchanged" isn't true
- **Where:** design §1.1, §2 row §8.1
- **Scenario:** `x = 1.5 / 10^1000` is in range: it is rounded to 34 digits, so its
  denominator is about 10^1001. `ROUNDDOWN(x, 5000)` is clamped to 1,000 places → `1e-1000`;
  the correct result is `x` unchanged. `ROUND(1/3, 5000)` returns a 1,000-digit decimal, not
  `1/3`, which contradicts §1.1's "with `n` beyond the value's own digits returns `x`
  unchanged".
- **Fix:** clamp relative to the value. If `n` is at least the number of decimal places the
  value has (for a power-of-ten denominator; otherwise pick a defined cap), return `x`. If `n`
  is below `-(floor_log10|x| + 1)`, return 0. Otherwise compute.

#### S3 — "Zero periods → `domain`" for `PV`/`FV`/`NPV` breaks valid results
- **Where:** design §2 row §13.2
- **Scenario (verified today):** `FV(5%, 0, -100, -1000)` → `1,000` and
  `PV(5%, 0, -100, 1000)` → `-1,000`, both Excel-compatible. The design makes them `domain`.
  `NPV` has no period-count argument at all. The only real failures are `PMT` with `nper = 0`
  (B1) and the zero divisors (`1 + r·type = 0`, `q = 0`).
- **Fix:** list the guard per function and per divisor: `PMT` with nper 0 → `domain`;
  `1 + rate·type = 0` or a rate of −100% where it divides → `div-zero`. Leave `PV`/`FV` with
  nper 0 alone. Give each case in E2E #6 an exact expected code.

#### S4 — `set --rate` is still partly unresolved (C3, C5)
- **Where:** design §1.4, §2 row §6.3, E2E #18
- **Scenarios:**
  - `vinex set r.vx --rate "EUR=0 USD" --get x` → panics with `denominator == 0` today
    (verified). The positivity rule is only stated for declarations, and `--rate` goes
    straight to `set_rate`.
  - C5's `fx.vx` has `rate EUR = 6 BRL` and `rate EUR = 1.08 USD`. "The `rate EUR`
    declaration that vinex evaluated" doesn't say which one `--rate "EUR=1.10 USD"` edits, and
    there are two. It also doesn't say what happens when only `rate USD = 0.92 EUR` (the
    reverse) exists, or when the declaration is in an `isolated` block that `set` doesn't
    evaluate.
- **Fix:** `--rate` with a non-positive value → exit 2. Match the exact pair (decide whether
  the reverse direction counts), only in the namespace `set` evaluates, and exit 2 when there
  is no match. Add E2E cases for the zero rate and the two-EUR-lines file.

#### S5 — `set --write` can still corrupt files (A9/C7/C6 not fully resolved, plus a new case)
- **Where:** design §1.4, §2 row §9.4/§11.1 ("when a **computed** cell in them is written"),
  Phase 4
- **Scenarios (verified):**
  - **Value targets:** `set inj3.vx $'x="a\ny = 5 # "' --write` → exit 0, "saved". The file
    gets a new line `y = 5 # "`: `check` then reports `unterminated string` and
    `duplicate-name`, `x` disappears and `get y` → `5`. A raw newline in a string lets an
    argument add declarations. The design only escapes cells.
  - **Data cells in short rows:** header `| a | b | c |`, row `| 1 |`,
    `set sd.vx 't[1].c=9' --write` → the row becomes `| 1 | 9 ` and `get t[1]` →
    `b: 9, c: blank`. Row completion is only promised for computed cells.
  - The cell-encoding rule (§2) is only stated for computed cells. A `set` text value with a
    newline, or the text `"12"`, needs the same rule.
  - C6's second scenario: `customers[1].seats=…` plus `customers[plan == "pro"].seats=…`.
    "The same target twice" must compare the resolved `(table, row, column)`, not the target
    text.
- **Fix:** one cell writer and one value writer, shared by `calc` and `set`. Values are
  re-serialised from the parsed value, or arguments that contain a line break are refused.
  Row completion applies to every cell write. Duplicates are detected after resolution. Add
  E2E cases for each.

#### S6 — Short rows with comments: the rule the completion depends on is undefined, and user text is destroyed
- **Where:** design §1.4 (`| 2 |  # note`), §2 row §9.4; SPEC §9.1 ("a `#` inside a cell is
  literal text", "anything after the first n+1 pipes must be a `#` comment (which may itself
  contain `|`)")
- **Scenario (verified today, and the design doesn't change it):** 3-column header, row
  `| 2 |  # see doc | appendix`. The "comment" is split into cells `b = "# see doc"` and
  `c = "appendix"`, and `calc` rewrites the row to `| 2 | 4          | 6       `, deleting the
  user's text. The design's E2E #14 only covers a comment without `|`. SPEC says `#` in a
  cell is literal, but the prototype treats trailing text starting with `#` as a comment only
  when no `|` follows. Neither is written down.
- **Fix:** state in §9.1 how a short row's trailing `#…` is read (for example, "in a row with
  fewer than n+1 pipes, text after the last pipe that starts with `#` is a comment, including
  any `|` in it"), and what completion does with it. Add this row to E2E #14.

#### S7 — The `calc` fuzz property (idempotence) doesn't detect corruption
- **Where:** design Phase 4 ("asserting idempotence"); roadmap §8
- **Scenario:** A6's newline corruption gives `| 1 | 1` / `\|x |`. A second `calc` on that file
  makes no edits, because the broken lines are parse errors, not cells. The property holds
  and the file is corrupted.
- **Fix:** also assert that `check` on the file before and after `calc` gives the same values
  and the same diagnostics, except stale annotations. A file that parsed cleanly must still
  parse cleanly after `calc`.

#### S8 — "Fences follow CommonMark" is promised, but only part of CommonMark is specified
- **Where:** design §1.5, §2 row §14.5
- **Scenarios:**
  - **Content indentation:** a fence indented 2 spaces (common inside a list item) with its
    content indented 2 spaces. CommonMark removes up to 2 spaces from each content line; vinex
    sees `  x = 1` → `unexpected indentation`. Annotation columns must map back to the
    original lines.
  - **Containers:** in `- item` / `     ```vinex` (5 spaces, nested list), CommonMark has a
    fenced block, but the design's rule "indented 4 or more → not a fence" says it isn't one.
    `> ```vinex` in a blockquote renders as a vinex block and is silently ignored.
  - **HTML blocks:** `<!--` / ```` ```vinex ```` / `secret = 1 / 0` / ```` ``` ```` / `-->`.
    CommonMark renders nothing, but vinex evaluates (and `calc` writes into) a block nobody
    can see.
  - **Unclosed fence:** not covered. CommonMark runs the block to the end of the document,
    so `calc` annotates whatever prose follows.
  - **"An info string starting with `vinex`"** would match ```` ```vinexml ````. It should
    be "whose first word is `vinex`". Upper case ```` ```Vinex ```` (A37e) isn't decided.
- **Fix:** state the exact subset: top level only, or list items and blockquotes too, with
  what happens to blocks inside containers (for example, not evaluated, plus a warning). Add
  content-indent stripping, HTML-block handling (or a documented exception) and unclosed
  fences, with an E2E case each.

#### S9 — An unknown fence attribute as a warning still lets typos pass CI (A16)
- **Where:** design §1.5, E2E #23; SPEC §14.4 (warnings don't change the exit code)
- **Scenario:** SPEC.md or a docs page has ```` ```vinex isolate ```` containing `x = 1 +`.
  `vinex check` and `calc --check` exit 0, and the CI job that should catch broken examples
  passes. That is A16's failure, only with a line of output that nobody reads.
  `vinex isolated extra` isn't covered either.
- **Fix:** make an unknown attribute an error (exit 1), or evaluate the block as `isolated`
  and warn. Say how several attributes are read.

#### S10 — `calc -` and `set - --write` write to stdout, but the output layout isn't defined
- **Where:** design §1.3, §2 row §14.1, E2E #10
- **Scenarios:** `printf 'x = 1+1\n' | vinex calc - > out.vx`. Where does the
  `-: ok, updated 1 result(s)` line go? On stdout it corrupts `out.vx`. `calc - --json`:
  both the JSON and the file on stdout? `calc a.vx - b.vx`: other files' summaries mixed in?
  `calc - --check`? `set - x=5 --write` prints `x = 5 (was …)` and the file on the same
  stream. Also, a file containing `ESC]0;…BEL` in a comment: is it echoed raw, which breaks
  "never print raw control characters", or escaped, so stdout is no longer the file?
- **Fix:** define it: file bytes only on stdout, everything else on stderr, `--json`
  refused or put in an envelope, and an explicit exception to the escaping rule for file
  contents written to stdout.

#### S11 — Atomic write details that matter for safety
- **Where:** design §1.3, §2 row §14.6, Phase 3, §4 Unknowns; roadmap §7
- **Scenarios:**
  - The design's own example `vinex calc /tmp/model.vx` puts the temporary file in
    world-writable `/tmp`. A predictable name (`.model.vx.tmp`) opened without `create_new`
    can be pre-planted as a symlink. A temporary file created with the default umask (0644)
    and `chmod 600` afterwards exposes a private model while it is being written.
  - No `fsync` before `rename`: after a power loss on ext4/XFS the result can be a
    zero-length file. That contradicts "never leaves a half-written file".
  - `rename` creates a new inode owned by the current user. In a group-shared repo
    (`alice:dev 664`) Bob's `calc` gives `bob:bob 664`, and the team loses group ownership.
    ACLs, xattrs and macOS tags are dropped as well.
  - On Unix, `rename` ignores the target's mode, so the read-only refusal needs an explicit
    check. Which one: mode bits, `access(W_OK)`, owner?
  - Windows: the design uses `std::fs::rename`, while roadmap §7 says "use the replace-file
    API". That is an unrecorded deviation (`ReplaceFileW` keeps attributes and ACLs).
- **Fix:** specify a random name with `create_new`, the target's mode set at creation,
  `fsync` of the file (and of the directory on Unix), what happens when the owner differs
  (try `chown`, or fall back to in-place), the read-only test, and the Windows API, or record
  the deviation from the roadmap.

#### S12 — Reading through symlinks and special files: DoS, and other files' contents printed
- **Where:** design §1.3 (the symlink rule covers writes only); roadmap §7 "Never: … print
  the contents of a file that isn't an accepted input"
- **Scenarios:** git stores symlinks, so an untrusted repo can contain
  `notes.vx -> ~/.aws/credentials`. An agent runs `vinex check notes.vx`, and the parse errors
  echo the credential lines into the agent's context. `model.vx -> /dev/zero` (or a FIFO
  named `x.vx`) → `read_to_string` grows until the process runs out of memory, or blocks
  forever.
- **Fix:** apply the extension rule to the fully resolved path, and accept only regular
  files. This fits the roadmap's "anything else: exit 2, nothing printed from it". Add an
  E2E case for each.

#### S13 — Roadmap M1a acceptance cases are missing or contradicted
- **Where:** design §6; roadmap §8 M1a acceptance
- **Scenarios:**
  - Missing: "on a hard-linked file both links see the update". Missing: "`calc` through a
    symlinked parent directory (`/tmp` on macOS) → succeeds" (it appears in §1.3 but not in
    §6).
  - The roadmap lists `ROUND(1.5, 100000000)` under "→ error values or `parse` errors,
    exit 1". The design returns `1.5`, exit 0. The design's behaviour is probably better, but
    it differs from a signed-off acceptance item and isn't recorded as a deviation.
  - Windows hard links: `MetadataExt::number_of_links` is unstable (`windows_by_handle`), so
    the unknown can already be answered. "Treat Windows files as single-link" would break the
    roadmap's hard-link acceptance on Windows. `windows-sys` is already in `Cargo.lock`
    (through `anstyle-wincon`), so `GetFileInformationByHandle` is available, at the cost of
    making it a direct dependency.
  - The roadmap's `DATE(9999999999, 1, 1)` case and the "second `calc` changes nothing" check
    for the CRLF file aren't in §6 as written.
- **Fix:** add the cases, record the `ROUND` deviation for sign-off, and resolve the Windows
  link count now.

#### S14 — Some E2E cases can't detect failure, or their expected output is ambiguous
- **Where:** design §6 #5, #6, #15, #16; §2 row §9.4/§11.1
- **Scenarios:**
  - #6 "each an error value or a number; never a panic": `PMT(0, 0, 100)` → `42` passes.
    §1.2 gives exact codes, and #6 should assert them.
  - #5 doesn't say what the conversions through `z` and `EUR` evaluate to (`unknown-unit`?
    `domain`?), so the error count isn't fixed.
  - Rows #15 and #16 and the §2 rule are inside Markdown tables, where `\|` renders as `|`.
    The expected bytes "cell written `a\|b`" display as `a|b`. The §2 condition "contains
    `\|`" reads as "contains `|` → quoted", which contradicts §1.4, where `set` writes
    `a|b` bare as `a\|b`.
- **Fix:** give exact expected stdout, stderr and file bytes for every case. Move the
  encoding rule and the byte-level expectations out of tables into code blocks.

#### S15 — The E2E approach and Phase 1 don't follow the planning rules, and the deviation isn't recorded
- **Where:** design §6 ("each phase adds the cases… always green"), §7 Phase 1;
  `design-and-planning.md` ("Phase 1 is the thinnest possible end-to-end path, and writes the
  feature's E2E acceptance test as a failing (red) test")
- **Scenario:** the E2E file never exists as a red test. Phase 1 bundles three-OS CI, a
  nightly fuzz job, a three-target release perf job, two POCs and three language fixes, which
  is not the thinnest path.
- **Fix:** either follow the rule (for example, write the full E2E in Phase 1 as the red test
  of its first TDD cycle, with a mechanism that keeps commits green), or record the deviation
  and its reason in the design for sign-off. Consider moving the CI and POC work into its own
  Phase 1 and the number fixes into Phase 2.

#### S16 — Windows CI: line-ending conversion on checkout isn't addressed
- **Where:** design §1.6, §4 Unknowns, E2E #19
- **Scenario:** GitHub's Windows runners check out with `core.autocrlf=true`. Committed
  fixtures, SPEC.md and examples arrive with CRLF, mixed-ending fixtures are normalised
  (which defeats a fixture-based #19), and any test comparing file bytes with LF strings
  fails only on Windows.
- **Fix:** add `.gitattributes` (`* text=auto eol=lf`, and `-text` for line-ending
  fixtures), or generate those fixtures at test time. List it under Unknowns or Phase 1.

#### S17 — The performance job and the allocator POC run cases that can't run in M1a
- **Where:** design §1.6 (perf: "runs the §3 performance cases"), §4 allocator POC; roadmap §3,
  §4
- **Scenario:** three §3 cases use M8 functions (`SUMIFS`, `XLOOKUP`, range `COUNTIF`), which
  don't exist yet. The 1,000,000-row `prev()` chain aborts in release (roadmap §4: chains of
  500k or more abort). A "report-only" job whose binary aborts is red, and the allocator POC
  can't time a case that crashes.
- **Fix:** list the cases that run in M1a, and say how an abort or timeout is recorded
  (reported, not failed) until M1b.

#### S18 — Panics from unit-exponent overflow (one-line inputs, not in the design)
- **Where:** `src/units.rs:41`, `src/units.rs:468`; design goal 1, Phase 2
- **Scenario (verified):** `vinex eval "((1 m)^100000)^100000"` → `panicked at
  src/units.rs:41:43: attempt to multiply with overflow`. `vinex eval "1 m^2147483647 * 1 m"`
  → `panicked at src/units.rs:468:17: attempt to add with overflow`. The audit didn't list
  these, but the `calc` fuzz target (Phase 4) will find them (see B3).
- **Fix:** use checked unit-exponent arithmetic, with a `limit` error past a fixed bound. Add
  both to E2E #6 or Phase 2.

### Nits

- **N1 — Line ending of inserted lines.** With per-line endings, the line ending of the
  `# vinex 0.1` line inserted into a CRLF-only file isn't specified. Use the first line's
  ending.
- **N2 — Which control characters are escaped.** Define the set: C0, DEL, and C1 including
  U+009B CSI, which some terminals treat as `ESC [`. Say whether file paths in messages are
  escaped too (a filename containing ESC). Say how carets line up after `\u{1b}` widens a
  line.
- **N3 — Timing asserts.** "Within 1 s" on debug builds on shared Windows runners will be
  flaky. A hang is the failure mode, so use a generous bound (for example 10 s).
- **N4 — Input-rule coverage and fixtures.** E2E #7 needs distinctive fixture content (for
  example `SECRET=hunter2`), or the path echoed in the message could match the "no file
  bytes" check. Say that the input rules apply to `eval -f` and every other file argument,
  and that `--markdown` with a file argument is a usage error or an override.
- **N5 — Fuzz settings.** Roadmap §3 asks for "a 10-minute fuzz job on every PR" and
  `-timeout=10 -rss_limit_mb=2048`. The design gives 60 s per target and no flags. Without
  `-timeout`, slow inputs (B2) are never reported in 60 s.
- **N6 — Audit mapping and remaining C2/B3 details.** The audit maps the date range question
  (B3/B-S19) to M3b and C29 to M3a. M1a now decides the range, so update the mapping.
  `10^4294967296` → `domain: result is not a finite number` (C2's last bullet) isn't
  addressed; under B2 it should be `limit`.
- **N7 — Spec text.** SPEC §9.1 says "`fmt` writes the missing cells". `calc` now completes
  rows, so add §9.1 to the spec-change table.
- **N8 — Summary line (C18).** "updated 0 result(s)" when only the pragma was inserted
  (C18's last bullet) isn't addressed.
- **N9 — Symlinks with nothing to write.** Say whether `calc` on a symlinked file refuses
  when nothing would change, and whether `calc --check` on a symlink is allowed.
- **N10 — Test file name.** `tests/m1a_acceptance.rs` organises tests by milestone. CLAUDE.md
  says end-to-end tests live in `tests/cli.rs`. Consider a behaviour-named file, or
  `tests/cli.rs`.

## Verdict

**CHANGES REQUESTED.** Four blockers:
- **B1:** the size guard turns correct inexact results, such as a 4.5% 30-year mortgage,
  into `limit` errors.
- **B2:** magnitude is unbounded, so short files still hang, and the planned fuzz target
  will find them.
- **B3:** the fuzz job is designed to fail on issues deferred to M1b.
- **B4:** out-of-range date literals silently become subtraction.

There are also 18 should-fix items. The most important are `set` corruption paths (S5), the
short-row comment rule (S6), a fuzz property that misses corruption (S7), CommonMark gaps
(S8), stdout layout for `-` (S10), atomic-write safety details (S11), reading through
symlinks and special files (S12), and missing roadmap acceptance cases (S13).

## Resolution

Author response, 2026-12-08: design draft 2. All findings accepted.

| Finding | Resolution in draft 2 |
|---------|-----------------------|
| B1 | §1.1 number model: results past the 1,000-digit bound are rounded to 34 digits during the computation, not refused; mortgage regression is E2E #4 |
| B2 | §1.1 rule 3: fixed magnitude range for every result; squaring file is E2E #6 |
| B3 | Parser nesting limit moved into M1a; fuzz `-max_len=4096` keeps chains below stack depth; the `calc` target's evaluator panics are in M1a's scope to fix (§1.10) |
| B4 | §1.2: every `DDDD-DD-DD` token is a date; invalid and pre-0001 dates are `parse` errors (A11 moved into M1a) |
| S1 | §1.1: literal digit limit (1,000) and magnitude check before building, everywhere numbers are parsed; `limit` can be static (§2 §12.1 row) |
| S2 | §1.1 ROUND rules (unchanged when exact, 34-digit inexact for non-terminating with n > 1000, 0 below −10000) |
| S3 | §1.3 and §2 §13.2 row: only `PMT` refuses zero periods; `FV`/`PV` with zero periods valid (E2E #9); NPV only div-zero |
| S4 | §1.3/§1.8: `--rate "EUR=0 USD"` → exit 2 `domain` (E2E #15); recorded declaration positions; duplicate pair declarations → exit 2 |
| S5 | §1.8: single-line, re-parse check for value writes (E2E #30); duplicates compared after resolution (E2E #31); short-row writes complete the row (E2E #29) |
| S6 | §1.7 row-comment rule; example with `|` in the comment |
| S7 | §1.10: round-trip target compares values and errors before/after, plus no edits on a second run |
| S8 | §1.9: pulldown-cmark; containers, unclosed fences, HTML/indented code, content indentation |
| S9 | Unknown attribute is an error (`fence-attribute`, exit 1) |
| S10 | §1.5: stdout carries the document, stderr status; `--json` puts the document in `content` |
| S11 | §1.5: same-directory unpredictable temp name, exclusive create with 0600, fsync, permissions copied, ownership change → in-place, `ReplaceFileW` on Windows |
| S12 | §1.4: symlinks resolved for reading; target must be a regular file with an allowed extension; 50 MB check before reading (E2E #18) |
| S13 | Hard-link and symlinked-parent cases (E2E #23, #25); ROUND outcome deviates from the roadmap list (value instead of error) — noted in the roadmap; Windows link count via windows-sys |
| S14 | E2E cases now have exact expected outputs (#9, #10, #12 …) |
| S15 | §6: Phase 1 writes every case; `PENDING` table asserted still-failing (no `#[ignore]`); rule clarification added to `design-and-planning.md` |
| S16 | `.gitattributes` `* text=auto eol=lf`; CRLF fixtures generated at runtime |
| S17 | Perf job runs only cases that exist, 120 s timeout, report-only; M8 adds its cases |
| S18 | §1.1: unit exponents within ±100 (E2E #13) |
| N1 | §1.5: inserted lines take the first line's ending |
| N2 | §1.6: C0 except tab, DEL, C1; paths too; caret aligned to escaped text |
| N3 | "No hang" = within 10 s on debug |
| N4 | E2E #16 fixture `SECRET=hunter2`; rules apply to every file argument incl. `eval -f`; `--markdown` with a file is a usage error |
| N5 | §1.10 fuzz flags and 10-minute budget |
| N6 | Audit mapping updated (A11, B-S19, C29 → M1a); `10^4294967296` → `limit` (E2E #2) |
| N7 | §2 §9.1 row |
| N8 | §1.5 summary line; E2E #34 |
| N9 | §1.5: writing commands refuse symlinks even with nothing to write; `calc --check` may follow |
| N10 | `tests/safety.rs` (behaviour-named) |

## Re-review (2026-12-08)

- **Reviewer:** the same adversarial reviewer agent (Claude Opus 5.5), not the author
- **Reviewed:** `plans/m1a-safe-files.md` draft 2, the Resolution table above, and the edits to
  `plans/prototype-audit.md`, `plans/roadmap-0.1.md` and `.claude/rules/design-and-planning.md`
- **Method:** checked each finding against what draft 2 now specifies, re-ran the earlier
  scenarios on today's binary (debug, `acaa4ea`) to compare, and hunted for problems the new
  text introduces. "Verified" means I ran it.

### Status of the first review's findings

| Finding | Status | Reason |
|---------|--------|--------|
| B1 | Resolved | §1.1 rule 2 rounds during the computation. E2E #4 (`PMT(4.5%/12, 360, 200000 USD)` → `-1,013.37 USD`) and #5 (`2^5000`) lock it. See R-S1 for a precision caveat. |
| B2 | Resolved | §1.1 rule 3 sets a magnitude range for every result. E2E #6: `a4` = 10^16000 is `limit`, as expected. |
| B3 | Partial | The nesting limit moved in and the fuzz flags are set. But the claim that "`-max_len` keeps chains far below the stack depth" relies on `main.rs`'s 1 GB thread, which a libFuzzer harness doesn't have, and binary-operator chains aren't counted by the nesting limit (R-S6). "Evaluator panics found by fuzzing are in M1a's scope" leaves the scope open (R-N10). |
| B4 | Partial | `0000-01-01` and `2026-02-29` are now `parse` errors. But the shape `DDDD-DD-DD` is too narrow, so `10000-01-01`, `2026-1-5` and `2026-01-011` are still silent subtraction (R-S2). |
| S1 | Resolved | Digit limit, magnitude check before building, every reader listed, static `limit` in §12.1. |
| S2 | Resolved | The `ROUND` rules are relative to the value. (`n = 1000` exactly already gives a 1,001-digit denominator; that is C25, owned by M8.) |
| S3 | Resolved | Only `PMT` refuses zero periods. E2E #9 has exact codes and `FV(5%, 0, -100, -1000)` → `1,000`. |
| S4 | Partial | A zero `--rate` → exit 2, and duplicate pairs → exit 2. Still unspecified: when only the reverse pair is declared (`rate USD = 0.92 EUR` with `--rate "EUR=1.10 USD"`), is it edited or exit 2? (R-N3) |
| S5 | Partial | Value injection, resolved duplicates and short-row `set` are fixed. But the new cell-encoding rule makes `set` on data cells lossy (R-B1). |
| S6 | Partial | There is now a clear rule, but it changes the meaning of cells that start with `#` (R-S3). |
| S7 | Resolved | The round trip compares values and errors before and after `calc`. |
| S8 | Resolved | `pulldown-cmark`; containers warn; HTML blocks, indented code, unclosed fences and content indentation are specified. Small gaps in R-N6. |
| S9 | Resolved | An unknown attribute is an error, exit 1. The code is missing from §12.1 (R-N2). |
| S10 | Resolved | Document on stdout, status on stderr, `--json` puts the document in `content`. The exception from control-character escaping for the document on stdout is only implied. |
| S11 | Partial | Exclusive 0600 temp file, `fsync`, `ReplaceFileW`, owner-based fallback. Group ownership is not covered, nor what happens with a locked target on Windows (R-S7). |
| S12 | Resolved | Resolved path, regular file, allowed extension, 50 MB. Small gaps in R-N7. The 50 MB rule's code contradicts the roadmap (R-S4). |
| S13 | Resolved | E2E #23 and #25 added; the `ROUND` deviation is recorded; Windows link count via `windows-sys`. The roadmap was edited, so the human sign-off must cover that edit too (R-N9). |
| S14 | Partial | #9, #10, #11 and others are now exact. #7 still accepts "a number or `limit`"; #27 and #29 give no exact bytes, and #29's `\| … \|` is still a Markdown-escaped placeholder (R-N4). |
| S15 | Partial | The PENDING approach answers the red/green tension and the rule is updated. `tdd.md` still says "never write multiple tests before implementing" (R-N1), pending cases can harm the machine running the tests (R-S5), and Phase 1 is still broad (R-N8). |
| S16 | Resolved | `.gitattributes` added; CRLF fixtures generated at runtime. |
| S17 | Resolved | Only existing cases, 120 s timeout, report-only. The 1M-row chain *aborts* rather than times out; report-only should say an abort is recorded, not failed. |
| S18 | Resolved | Unit exponents within ±100; E2E #13. |
| N1–N10 | Resolved | N1, N2, N3, N4, N5, N6, N7, N8, N9 and N10 are each addressed as described in the Resolution table. |

### New findings

#### Blocker

##### R-B1 — The cell-encoding rule makes `set --write` on data cells lose data
- **Where:** draft 2 §1.7 ("numbers, quantities, dates and booleans use their display form,
  which data cells read back"), §1.8 ("Cell values are encoded by the rule in §1.7"); Goal 2
  ("what they write reads back as the same values"); SPEC §11.2 display rules
- **Scenario (today's behaviour verified):** table `| plan | price: USD |` with row
  `| pro | 29 |`. `vinex set sp.vx 't[1].price=29.999' --write` writes `29.999` today, and
  `get` → `fraction: 29999/1000`. Display rounds to the currency's minor unit
  (`vinex eval "29.999 USD"` → `30 USD`), so under draft 2 the cell becomes `30 USD` and reads
  back as 30. More cases where the display form doesn't read back as the same value:
  - `0.0137%` displays `0.01%`;
  - `1/3` displays `0.333333`;
  - `1234567.123456` displays `1,234,567.1235`;
  - `2^5000` displays 1,506 digits, past the new 1,000-digit literal limit, so reading it back
    is `limit`;
  - `5 m / 1 s / 1 m` displays `5/s`, which doesn't read back (C15).

  The draft's own goal says writes read back as the same values.
- **Fix:** data cells (as opposed to computed output, which is ignored on read) need an
  **exact** encoding. Options:
  - write the user's literal text when the value is a literal;
  - otherwise write the shortest exact decimal with its unit;
  - for values with no finite decimal expansion (`1/3`) or values past the literal limits,
    write a `= …` formula cell, or exit 2.

  Add E2E cases: `t[1].price=29.999` → cell `29.999` (or `29.999 USD`), and `get` gives
  `fraction 29999/1000`.

#### Should-fix

##### R-S1 — Rounding at 34 digits during repeated squaring amplifies error; the "within ~30 digits" claim is false
- **Where:** draft 2 §1.1 rule 2, §3 ("M1a's inexact values are within ~30 digits")
- **Scenario:** `(1 + 1e-33)^(10^33)`. The true value is e ≈ 2.71828. Today it prints `1`
  (verified: the f64 path). Under draft 2 the base is exact; after about 5 squarings the
  value passes 1,000 digits and is rounded to 34 digits (relative error about 5·10⁻³⁴). Each
  of the remaining ~105 squarings doubles that relative error: 2¹⁰⁵ × 5·10⁻³⁴ ≈ 0.02 or
  more, so the result is a number marked inexact with about one correct digit.
  `(1 + 1e-12)^(10^12)` has about 21 correct digits, not "~30".
- **Fix:** carry guard digits: work at 34 + ⌈log₁₀ n⌉ + 3 digits during the power, then round
  to 34. Or give `limit` when n is large enough that 34-digit working precision can't
  guarantee the stated digits. Correct the §3 claim. Add a case such as
  `(1 + 1e-20)^(10^20)` → `2.718281828459045…` to at least 15 digits.

##### R-S2 — The date shape `DDDD-DD-DD` leaves near-dates as silent subtraction
- **Where:** draft 2 §1.2, §2 row §4.4; audit A11 (now owned by M1a)
- **Scenario (verified today, and draft 2 doesn't change these):**
  - `20260-01-01` → `20,258` (a five-digit year);
  - `2026-1-5` → `2,020` (a common typo);
  - `2026-01-011` → `2,014` (a typo with an extra digit; the lexer refuses the date because
    an alphanumeric follows, then subtracts).

  Since `10000-01-01` was part of B4's motivation, B4 isn't fully closed.
- **Fix:** define the shape broadly: digits `-` digits `-` digits with no spaces, for example
  `\d{4,}-\d{1,2}-\d{1,2}` not followed by an identifier or digit character, or any
  `\d+-\d+-\d+` without spaces. Anything of that shape that isn't a valid date in range is a
  `parse` error; SPEC already says to write spaces for subtraction. Say what a data cell of
  that shape does in an untyped column (error, or text) and in a `date` column (A11 asked for
  "invalid date", not "found text"). Add `2026-+1-+7` → `2,018` (A11) to E2E #11.

##### R-S3 — The row-comment rule silently empties cells that start with `#`
- **Where:** draft 2 §1.7 ("an unquoted `#` that is the first non-space character after a pipe
  starts the row comment"), §2 row §9.1; SPEC §9.1 ("A `#` inside a cell is literal text")
- **Scenario (today's behaviour verified):** table `| color | name |` with row
  `| #ff0000 | red |`. Today `t[1].name` → `"red"`. Under draft 2 the whole row after the
  first pipe is a comment, so both cells become blank, with only a `short-row` warning. Issue
  numbers (`| #42 |`) and hashtags behave the same way. Existing tables change meaning
  silently.
- **Fix:** start a row comment only at `#` followed by a space or end of line, the same way
  a Markdown heading needs a space (`| 2 |  # note | see appendix` still works; `#ff0000`
  and `#42` stay cells). Or only after the header's last cell. Or make a `#`-first cell an
  error rather than a silent comment. Say whether the rule applies to header rows.

##### R-S4 — The 50 MB rule's error code and exit code contradict the roadmap and the spec
- **Where:** draft 2 §1.4 ("up to 50 MB"; "Anything refused: exit 2, `error[path]`"), §2 row
  §14.6; roadmap §2 (file size is a **structural** limit: fixed, part of file semantics, gives
  a `limit` error value); SPEC §14.6 (50 MB is a configurable default limit giving `limit`)
- **Scenario:** a 60 MB `big.vx`. Under draft 2: exit 2, `error[path]`. Under roadmap §2: a
  `limit` error, exit 1. Under the current SPEC: `limit`, with a configurable threshold. The
  three disagree, and codes and exit codes are part of the contract.
- **Fix:** pick one rule and write it in §14.6 and roadmap §2, or leave the file-size limit
  to M1b, which owns structural limits, and keep only the non-regular-file refusal in M1a.

##### R-S5 — Pending E2E cases can hang or exhaust memory on every `cargo test` run
- **Where:** draft 2 §6 (the PENDING table "asserts that each pending case still fails"),
  `design-and-planning.md` edit; E2E #18
- **Scenario:** during Phases 1–2, case #18 (`zero.vx -> /dev/zero`) is pending, so every
  `cargo test` runs `vinex check zero.vx` with today's reader. `read_to_string` grows a String
  of zeros at GB/s for up to 10 s before the test kills it. That can trigger the OOM killer
  on a 7 GB GitHub runner, or heavy swapping on a laptop. Pending hang cases (#3, #6, #7) also
  add about 10 s each to every test run on three OSes.
- **Fix:** run pending cases with resource limits (address-space and CPU limits on the child
  process), or check dangerous pending cases by name only without running them, or order the
  phases so that the read rules land before #18 is executable. State this in §6 and in the
  rule text.

##### R-S6 — The fuzz harness's stack: the B3 resolution's premise isn't true for libFuzzer
- **Where:** draft 2 §1.10 ("`-max_len=4096` keeps dependency chains far below the depth that
  can exhaust the stack"; "the parser's nesting limit (256) covers nesting"), §2 row §4.5
  ("brackets, calls, unary chains")
- **Scenario:** the "far below" estimate uses the CLI's 1 GB worker thread. A `cargo fuzz`
  harness runs on libFuzzer's thread (8 MB, ASan-enlarged frames) unless it spawns its own.
  Inside 4 KB:
  - `x = 1+1+…+1` (2,000 terms) is a 2,000-deep left-nested AST. The nesting limit doesn't
    count binary chains, and evaluation and `Drop` recurse over it.
  - `2^1^1^…` recurses through `parse_unary` (`src/parser.rs:454-461`), and `not not …`
    through `parse_not`. They are probably covered by "unary chains", but the spec text
    should say "every recursive production".
  - About 680 two-letter declarations `ab=ac` chain the evaluator at several KB per hop.
- **Fix:** have every harness run the code on a large-stack thread, as `main.rs` does, and
  say so; or bound the AST depth (binary chains included) in the parser. Measure it in the
  Phase 1 fuzz POC.

##### R-S7 — Atomic replace still changes group ownership; locked targets on Windows unspecified
- **Where:** draft 2 §1.5 ("in-place … when its owner isn't the current user"); roadmap §7
  ("report a locked target as exit 2")
- **Scenario:** a group-shared repo where `model.vx` is `bob:dev 664` and Bob's primary group
  is `bob`. Bob runs `calc`, Bob is the owner, so the file is replaced, and the new file is
  `bob:bob 664` on Linux (on macOS it takes the directory's group). The team loses group
  write. On Windows, when the target is open in an editor without `FILE_SHARE_DELETE`,
  `ReplaceFileW` fails. The draft doesn't give the outcome; the roadmap says exit 2 with the
  original kept.
- **Fix:** compare the group too: `fchown` the temp file to the original group, and fall back
  to in-place if that fails. Document that xattrs, ACLs and SELinux labels are not preserved
  on Unix. State the Windows owner rule (`ReplaceFileW` keeps ACLs) and the locked-target
  outcome (exit 2, original untouched).

#### Nits

- **R-N1 — `tdd.md` contradicts the PENDING approach.** `tdd.md` still says "Never write
  multiple tests before implementing". Add the same exception for the E2E acceptance test
  there.
- **R-N2 — Diagnostic codes not in §12.1.** `fence-attribute` is a new error code and is
  missing from the §12.1 table. The new warning codes (`fence-container`, `unclosed-fence`)
  should be listed wherever warnings are documented.
- **R-N3 — `--rate` and the reverse pair.** With only `rate USD = 0.92 EUR` declared, say
  whether `--rate "EUR=1.10 USD" --write` exits 2 or edits the reverse line.
- **R-N4 — E2E cases still not exact.** #7 accepts either outcome. #27 and #29 give no exact
  bytes, and #29's `\| … \| … \| 9 \|` renders as `| … | … | 9 |` with placeholders. Give the
  exact line.
- **R-N5 — B-S19 is split between milestones.** The audit note moves B-S19 to M1a as a
  whole, but the design takes only the range, so the `DATE` year rule (`DATE(26, 1, 1)` →
  0026 or 1926) has no owner. Reword the note to keep the year rule in M3b.
- **R-N6 — `pulldown-cmark` details.** Use `default-features = false` (the default features
  add the `getopts` binary support and HTML). Include tabs in the content-indentation POC:
  CommonMark expands partial tabs, so a content line isn't always a substring of the source.
- **R-N7 — Read-rule details.**
  - A FIFO named `x.vx` blocks inside `open()`, before any metadata check on the handle. Use
    `lstat`/`stat` before opening, or open non-blocking.
  - Check the type and size on the opened handle (TOCTOU), and read at most 50 MB + 1 bytes
    in case the file grows.
  - stdin has no size bound.
  - `doc.md -> model.vx`: which name decides Markdown or `.vx`?
- **R-N8 — Phase 1 is still broad.** It holds the three-OS CI, fuzz and perf jobs, two
  POCs, 40 E2E cases, the literal limits, the date token (a language change) and the nesting
  limit. That is not the "thinnest path". Consider moving the date token to Phase 2.
- **R-N9 — Roadmap edit needs sign-off.** `plans/roadmap-0.1.md` is a signed-off document.
  Ask for the human sign-off on its edited M1a note explicitly, together with the design.
- **R-N10 — Open-ended fuzz scope.** "The `calc` target's evaluator panics are in M1a's scope
  to fix" has no upper bound. Add an escape hatch: a finding that needs M1b's evaluator
  rewrite is recorded in a known-findings list owned by M1b and excluded from the job with a
  reason.
- **R-N11 — The range may constrain M8.** The magnitude range 10^±10000 becomes file
  semantics. If M8's 34-digit library is decimal128-like (exponent about ±6144), values
  between those ranges can't be represented. Note it as an M8 POC constraint.

### Verdict

**CHANGES REQUESTED.** Draft 2 resolves most of the first review: B1, B2, S1–S3, S7–S10,
S12, S16–S18 and the nits. One new blocker remains, R-B1: the cell-encoding rule would make
`set --write` round numbers in data cells (`29.999` becomes `30 USD`). There are seven
should-fix items: R-S1 squaring precision, R-S2 date shape, R-S3 `#` cells becoming comments,
R-S4 the 50 MB code and exit, R-S5 dangerous pending cases, R-S6 the fuzz stack premise, and
R-S7 group ownership and locked targets on Windows. B3, B4, S4, S5, S6, S11, S14 and S15 are
only partially resolved; their gaps are covered by the findings above.

### Re-review resolution

Pending author response

Author response, 2026-12-08: design draft 3. All findings accepted.

| Finding | Resolution in draft 3 |
|---------|-----------------------|
| R-B1 | §1.7: two kinds of cells. Data cells written by `set` contain what the user typed (literal as typed, expression as `= …` formula, text encoded), re-parsed before writing; display form only for computed output. E2E #28b |
| R-S1 | §1.1 rule 2: working precision 34 + ⌈log₁₀ n⌉ + 10 digits during powers; E2E #7b `(1 + 1e-33)^(10^33)` |
| R-S2 | §1.2: any three-group digits-and-dashes token is a date token; E2E #11 covers `2026-1-5`, `20260-01-01`, `2026-01-011` |
| R-S3 | §1.7: `#` starts a comment only when followed by a space, tab or end of line; E2E #28c |
| R-S4 | §1.4: oversize input is `error[limit]`, exit 1, fixed 50 MB, stdin too; E2E #16b |
| R-S5 | §6: harmful pending cases marked `unsafe_while_pending` and not executed; others 2 s timeout |
| R-S6 | §1.10: fuzz targets run on a 1 GB-stack thread like the CLI; `fuzz/KNOWN.md` for findings owned by M1b |
| R-S7 | §1.5: group kept (else in-place); Windows locked target → exit 2, original kept, temp removed |
| R-N1 | `tdd.md` exception added |
| R-N2 | §2 §12.1 row lists `fence-attribute`, `fence-container`, `unclosed-fence` |
| R-N3 | §1.8 reverse pair → exit 2; E2E #32b |
| R-N4 | E2E #7, #27, #29 exact |
| R-N5 | Audit note: only the date range moves; `DATE` year rule stays in M3b |
| R-N6 | `default-features = false`; tabs in the POC |
| R-N7 | §1.4: `stat` before open, handle re-check, read cap 50 MB + 1, stdin bounded, resolved name decides the format |
| R-N8 | Phase 1 now CI + harness + literal range + lexer fuzz; date token and nesting limit moved to phase 2 |
| R-N9 | The human sign-off request names the roadmap's M1a note explicitly |
| R-N10 | `fuzz/KNOWN.md` escape hatch, owned by M1b |
| R-N11 | §1.1 notes the 10^±10000 range as an M8 constraint |


## Re-review 2 (2026-12-08)

- **Reviewer:** the same adversarial reviewer agent (Claude Opus 5.5), not the author
- **Reviewed:** `plans/m1a-safe-files.md` draft 3, the author's table under "Re-review
  resolution" above, and the edits to `.claude/rules/tdd.md` and `plans/prototype-audit.md`
- **Method:** checked each R-finding against draft 3's text, re-ran the scenarios on today's
  binary (debug, `acaa4ea`) to know the current behaviour, and hunted in the new rules for
  regressions. "Verified" means I ran it.

### Status of the re-review findings

| Finding | Status | Reason |
|---------|--------|--------|
| R-B1 | Partial | Data cells are now written as typed, with a re-parse check, and `29.999` and `1/3` are fixed (E2E #28b). But draft 3 doesn't say which typed values are "literals", which are "expressions" and which are "text", and the plain reading breaks common `set` calls (R2-S1). |
| R-S1 | Resolved | 34 + ⌈log₁₀ n⌉ + 10 working digits bounds the amplified error near 10⁻⁴⁴. E2E #7b's expected `2.7182818284590452353602874` is correct (the true value is e·(1 − 5·10⁻³⁴)). The power must accept integer exponents beyond `i64` (10^33); that is implied, so it is not a finding. |
| R-S2 | Partial | The near-dates I listed are now errors, but the rule is wider than needed and breaks working expressions (R2-S2). |
| R-S3 | Partial | `| #ff0000 | red |` is fixed (E2E #28c), but `#word` row comments now become cells (R2-S3). |
| R-S4 | Resolved | `limit`, exit 1, fixed 50 MB, stdin included. This matches roadmap §2. |
| R-S5 | Resolved | `unsafe_while_pending` covers #18 and the hang cases; the others have a 2 s timeout. I checked the other pending cases (#16b, #17, #21–#25): they touch only the test's own temporary files. |
| R-S6 | Partial | Fuzz inputs run on a 1 GB-stack thread. But the way `fuzz/KNOWN.md` excludes findings won't keep the job green (R2-S4). |
| R-S7 | Resolved | The group is kept, or the file is written in place; a locked target on Windows → exit 2, original kept. |
| R-N1, R-N2, R-N3 | Resolved | `tdd.md` exception added; §12.1 row lists the new codes; the reverse pair → exit 2 (E2E #32b). |
| R-N4 | Partial | #7 and #29 are exact now. #27's expected row is inside a Markdown table, where the `\|` inside the quoted string renders as `|`, so the bytes are still ambiguous (R2-N2). |
| R-N5, R-N6, R-N7, R-N8, R-N9, R-N10, R-N11 | Resolved | As listed in the author's table. |

### New findings

#### Should-fix

##### R2-S1 — `set`: how a typed value is classified is unspecified, and the plain reading breaks text and negative cells
- **Where:** draft 3 §1.7 ("a literal is written as typed …; an expression is written as a
  formula cell (`= 1/3`); text is encoded as below"); SPEC §14.1 ("Values given on the
  command line (`set`, `add`) are expressions"); SPEC §14.2 example
  `vinex add model.vx customers plan=startup …`; audit C17 (M3a)
- **Scenario (today's behaviour verified):** `vinex set c.vx 't[1].plan=startup' 't[2].qty=-7' --write`
  writes `| startup | …` and `| team | -7 | …`, and `get t[1].plan` → `"startup"`. Under
  draft 3 and SPEC §14.1:
  - `startup` is an expression (a name), so the cell becomes `= startup`. It evaluates to
    `!unknown-name`. The re-parse check passes, because the in-memory value is the same
    formula with the same error, so the file is written.
  - `-7` is not a literal in the expression grammar (`Neg`, the same reason `unit z = -2 m`
    was rejected in A2), so the cell becomes `= -7`, although data cells read `-7` as a
    number today.
  - Cells written as formulas then need `--force` on the next `set` and drop out of `inputs`.

  Setting a text or negative cell is a common operation, and it works today.
- **Fix:** state the classification order for typed values, with an E2E case for each:
  1. The data-cell reading of the typed string (§9.3: numbers including negatives and `,`
     grouping, percent, quantities, dates, booleans, quoted text) → write the string as
     typed.
  2. A lone identifier that doesn't resolve to a value in scope → bare text.
  3. Any other valid expression → `= …` formula.
  4. Anything else → encoded text.

  Add `plan=startup` → cell `startup`, and `qty=-7` → cell `-7`. Note that this decides part
  of C17 in M1a, and update the audit mapping.

##### R2-S2 — The wider date token turns working subtraction and date arithmetic into errors, and adds a new silent subtraction
- **Where:** draft 3 §1.2 ("Any run of digits and dashes with no spaces and exactly three
  digit groups … is a date token"), §2 row §4.4
- **Scenarios (today's results verified):**
  - `x = 10` / `y = x-1-2-3` → today `4`. Under draft 3, `1-2-3` is a date token, so
    `parse` error.
  - `vinex eval "100-20-5"` → today `75`. Under draft 3, `parse` error.
  - `vinex eval "2026-01-01-7 days"` → today `2025-12-25`. Under draft 3 the run
    `2026-01-01-7` has four groups, so it is not a date token. It lexes as
    `2026 - 1 - 1 - 7 days`, which is a unit-mismatch error. A working expression breaks.
  - `vinex eval "2026-01-01-1"` → today `error[type]: cannot add a plain number to a date`.
    Under draft 3 the four-group run is plain subtraction, `2023`, silently. That is a new
    silent wrong value, the A11 class again.
  - Data cells: `| 555-123-4567 |` and `| 12-34-56 |` are text today (verified). The draft
    doesn't say whether these three-group runs are now cell errors or still text (R-S2
    asked for this).
- **Fix:** anchor the token on a year-shaped first group and let a trailing `-` be an
  operator: a date token is `\d{4,}-\d+-\d+` at the start of a token (digit groups greedy),
  not followed by a digit or identifier character. Shapes with shorter first groups
  (`1-2-3`, `100-20-5`) stay subtraction. This still catches `2026-1-5`, `20260-01-01` and
  `2026-01-011`, and keeps `2026-01-01-7 days` working. State the data-cell rule: in an
  untyped column, an invalid date-shaped cell is text; in a `date` column it is a `parse` or
  `type` error ("invalid date"). Add E2E cases for `x-1-2-3` → `4`, `2026-01-01-7 days` →
  `2025-12-25`, and a phone-number cell.

##### R2-S3 — The `#`-and-space rule turns no-space row comments into cells, which `calc` then overwrites
- **Where:** draft 3 §1.7 (row comments start at `#` followed by a space, a tab or end of
  line); SPEC §9.1 ("Anything after that must be a `#` comment")
- **Scenario (verified today):** table `| a | b = a * 2 |` with the short row
  `| 2 |  #todo`. Today `#todo` is read as a row comment (`check`: one `short-row` warning).
  Under draft 3, `#todo` is not a comment start, so it is cell `b`, which is computed output.
  `calc` completes the row and writes `4` over it, deleting the user's note. It is also
  unclear whether `| 1 | 2 |  #todo` (after the header's last cell) is still a comment, or
  is now "row has more cells than the header".
- **Fix:** keep the space requirement only for `#` at the start of one of the header's
  first n cells, and say that any `#` after the last cell starts a comment. For short rows,
  either make `#` without a space at the start of a missing cell a `parse` error with the
  hint "quote it or add a space", or have row completion refuse to overwrite non-empty
  output that starts with `#`. Add `| 2 |  #todo` to E2E #26 or #28c with the exact expected
  row.

##### R2-S4 — `fuzz/KNOWN.md` can't actually exclude a known finding
- **Where:** draft 3 §1.10 ("goes on a known-findings list in `fuzz/KNOWN.md` … and is
  excluded from the job")
- **Scenario:** an evaluator stack-depth bug owned by M1b is listed with its input `crash-a1b2`.
  On the next run libFuzzer finds a different input with the same root cause (one more
  chained declaration, a different name). The job fails again. Listing inputs excludes
  nothing; libFuzzer has no per-input exclusion.
- **Fix:** each known finding must have a **predicate in the harness** (for example, "skip
  documents whose dependency-chain depth > N") that returns early for the whole class, and
  `KNOWN.md` records the predicate, the reason and the owner. Also, the harness must
  `join()` the 1 GB worker thread and re-raise its panic (`std::panic::resume_unwind`).
  Otherwise a panic on the worker thread is swallowed and never reported.

#### Nits

- **R2-N1 — §2 §9.1 row contradicts §1.7.** The row still says "cells starting with `#` are
  quoted". §1.7 now says only `#` followed by a space. Update the row.
- **R2-N2 — E2E #27 bytes still ambiguous.** #27's expected row sits in a Markdown table,
  so the `\|` inside `"1\n\|x"` renders the same as a structural pipe. Point to the §1.7 code
  block for the exact bytes instead.
- **R2-N3 — §3 overstates precision.** §3 says "M1a's inexact values are within ~30
  digits", while §1.3 says `SQRT` and other irrational results have ≥16 correct digits until
  M8. Say "powers and compounding: ≥30 digits; irrational functions: ≥16".
- **R2-N4 — Oversized files.** Say that `calc`/`set --write` on an over-50 MB file writes
  nothing. It can't, since the file wasn't fully read, but say so beside the 50 MB rule.

### Verdict

**CHANGES REQUESTED.** No blockers remain, and draft 3 resolves R-S1, R-S4, R-S5, R-S7 and
most nits. Four should-fix items are left: R2-S1 (how `set` classifies typed values:
`plan=startup` and `qty=-7` would become formula cells), R2-S2 (the date token is too wide:
`x-1-2-3` and `100-20-5` break, and `2026-01-01-1` becomes a silent `2023`), R2-S3
(`#todo` row comments overwritten by `calc`) and R2-S4 (the known-findings exclusion doesn't
work as specified). Each has a contained text fix. Once they're addressed I expect to
approve without another full round, provided the fixes don't introduce new rules.

### Re-review 2 resolution

Pending author response

Author response, 2026-12-08: design draft 4. All findings accepted; no blockers remained after
re-review 2, so per `design-and-planning.md` the review loop ends here and these edits go to
human sign-off without another round.

| Finding | Resolution in draft 4 |
|---------|-----------------------|
| R2-S1 | §1.7: classification order for typed values (literal → `=` formula → expression over declared names → text); E2E #28d |
| R2-S2 | §1.2: date token is `\d{4,}-\d+-\d+`; `100-20-5`, `x-1-2-3`, `555-123-4567` and `2026-01-01-7 days` keep today's meaning; E2E #11b |
| R2-S3 | §1.7: `#` starts a comment when followed by space/tab/EOL or with no later pipe; `#todo` stays a comment; E2E #28c |
| R2-S4 | §1.10: skip predicates in the harness for each known finding, removed by M1b; the harness joins the worker thread and re-raises its panic |
| Nits | §2 §9.1 row reworded; E2E #27 bytes spelled out; §3 precision claims split (≥30 digits for powers and finance, ≥16 via f64); oversize files are never written |

