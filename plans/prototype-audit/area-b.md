# Prototype audit — area B: evaluation semantics and built-in functions

- Scope: `src/eval.rs`, `src/ops.rs`, `src/functions.rs` (plus the helpers they call in
  `src/num.rs`, `src/dates.rs`, `src/value.rs`) against SPEC §5, §6.6, §7, §8.2–8.5,
  §9.5–9.7, §10.2–10.3, §12, §13.
- Commit: `941c108` (branch `chore/prototype-audit`), debug build.
- Every scenario below was reproduced with `./target/debug/vinex eval "…"` or `get`/`check`/`calc`
  on files under `/tmp/vx-audit-b/`. File contents are given inline where needed.
- Known items not re-reported: deep recursion/long chains, quadratic per-row aggregates, step
  limit not counting aggregate work, f64 irrationals, ~45 missing built-ins, the listed
  Excel-mode gaps (date serials in arithmetic, General format in `&`, `TRUE`/`FALSE`), `exact`
  for `SQRT(4)` vs `4^0.5`, `import`.

**Counts:** 13 blocker · 20 should-fix · 9 nit (42 total)

---

## Blockers

### B1 — Division-by-zero panics in finance functions
- **Severity:** blocker (crash)
- **Where:** `src/functions.rs:961-965` (PMT), `:976-986` (PV/FV), `:752-756` (NPV); §13, §13.2
- **Scenario:**
  - `PMT(0, 0, 100)` → `panicked … num-rational … denominator == 0`, exit 2
  - `PMT(5%, 0, 100)` → same panic (`q - 1 = 0`)
  - `PMT(-1, 2, 100, 0, 1)` → `panicked … attempt to divide by zero` (`1 + r·type = 0`)
  - `PV(-1, 2, 100)` → panic (`/ q` with `q = 0`)
  - `NPV(-1, 100)` → panic (`/ q` with `q = 0`)
  - Expected: error values. Excel gives `#NUM!` for `PMT(…, nper = 0, …)` and `#DIV/0!` for
    `NPV(-1, …)`; vinex should map these to `div-zero` / `domain`.
- **Suggested milestone:** M1 (no process abort on any input; evaluator fuzz target will hit these)

### B2 — `SQRT` panics on large non-square values
- **Severity:** blocker (crash)
- **Where:** `src/functions.rs:558` (`num::from_f64(...).unwrap()`); §8.1, §13
- **Scenario:** `SQRT(2 * 10^400)` → `panicked at src/functions.rs:558:73: called Option::unwrap() on a None value`.
  The value is exact (1,330 bits < the 3,322-bit bound), `to_f64` overflows to ∞/NaN and the
  result is unwrapped. Expected: `1.4142…e200` (inexact), or at worst a `domain`/`limit` error.
- **Suggested milestone:** M1 (crash); the correct value arrives with M8's 34-digit arithmetic

### B3 — Integer overflow panics in date arithmetic and date functions
- **Severity:** blocker (crash in debug; silent wrap-around to wrong dates in release)
- **Where:** `src/ops.rs:254` (`d + k`), `src/dates.rs:10` (`era * 146097`), `src/dates.rs:67`
  (`y * 12 + … + months`), `src/functions.rs:709` (`+ d - 1`); §8.4, §13
- **Scenario:**
  - `2026-01-01 + 9223372036854775000 days` → `panicked at src/ops.rs:254:56: attempt to add with overflow`
  - `DATE(1000000000000000000, 1, 1)` → `panicked at src/dates.rs:10:5: attempt to multiply with overflow`
  - `DATE(2026, 9223372036854775807, 1)`, `EDATE(2026-01-01, 9223372036854775000)`,
    `EOMONTH(2026-01-01, 9223372036854775000)` → `panicked at src/dates.rs:67:17`
  - `DATE(2026, 1, 9223372036854775807)` → `panicked at src/functions.rs:709:29`
  - Related (no panic, but out-of-range output): `2026-01-01 + 100000000000 days` →
    `273792726-09-14`; `2026-01-01 - 9223372036854775000 days` → `-25252734927764527-08-23`.
- **Expected:** a date range in the spec (Excel: 1900-01-01 … 9999-12-31, `#NUM!` outside;
  vinex probably 0001-01-01 … 9999-12-31 so every result can be written back as a
  `YYYY-MM-DD` literal) and a `domain` (or `limit`) error outside it, with checked arithmetic.
- **Suggested milestone:** M1 (crash), plus a §8.4 spec line for the range

### B4 — `ROUND` digit count: silent wrap, panic and hang
- **Severity:** blocker (wrong result, crash, hang)
- **Where:** `src/num.rs:23-28` (`pow10r`: `e as u32`, `(-e) as u32`), called from
  `src/functions.rs:481-491`; §8.1, §13
- **Scenario:**
  - `ROUND(1.5, 4294967296)` → `2` (`4294967296 as u32 == 0`, so it rounds to 0 places). Expected `1.5`
    (Excel returns the number unchanged when the digit count exceeds its precision).
  - `ROUND(1, -9223372036854775808)` → `panicked at src/num.rs:26:37: attempt to negate with overflow`
  - `ROUND(1.5, 100000000)` → still running after 60 s (builds 10^100000000); not counted by the step limit
  - Same code path for `ROUNDUP`, `ROUNDDOWN`, `ROUNDBANK`.
- **Expected:** clamp the digit count (any `|digits|` beyond the value's own digits leaves
  the value unchanged or gives 0), never wrap.
- **Suggested milestone:** M1

### B5 — Exact exponentiation has no size bound before computing (hangs)
- **Severity:** blocker (hang on a one-line input)
- **Where:** `src/ops.rs:103-118` (`a.v.pow(n)` for `|n| ≤ 100000`), `src/functions.rs:926-927`
  (`(1 + r).pow(k)` for any `i32` k); §8.1, §14.6
- **Scenario:**
  - `(1 + 1/3^2000)^100` → 16.2 s (debug) to print `1`; `^1000` → killed after 10 s
  - `PMT(5%, 20000, 100)` → 6.0 s; `PMT(5%, 1000000, 100)` → killed after 10 s
  - The 1,000-digit bound (§8.1) is applied by `checked()` *after* the exact power is built,
    and none of this work counts toward `MAX_STEPS`.
- **Expected:** estimate the result size (bits × exponent) first and switch to inexact
  arithmetic (or `limit`) before computing, so `PMT` over a 1,000,000-period schedule is instant.
- **Suggested milestone:** M1 (no hang; work accounting), finalised in M8 (precision)

### B6 — Cycle detection is dynamic, so `IFERROR`/`ISERROR` observe cycles and results depend on evaluation order
- **Severity:** blocker (non-deterministic results)
- **Where:** `src/eval.rs:121-146` (`memo` detects cycles only on the active stack and memoises
  the partial result), `src/functions.rs:299-322`; §6.6, §12.1–12.2
- **Scenario:** `cyc1.vx`
  ```
  # vinex 0.1
  a = IFERROR(b, 0)
  b = a + 1
  ```
  - `vinex get cyc1.vx a b` → `a = 0`, `b: error[cycle] a → b → a`
  - `vinex get cyc1.vx b a` → `b = 1`, `a = 0`
  - `vinex check cyc1.vx` → 1 error; the same file with the two lines swapped (`cyc2.vx`) →
    `cyc2.vx: ok`.
- **Expected (§6.6):** a cycle is found while building the graph, reported with its path, and
  *both* `a` and `b` are `cycle` errors regardless of order or of which values are requested.
  Error-handling functions must not be able to turn a static cycle into a value.
- **Suggested milestone:** M1 (the iterative evaluator needs a real dependency graph anyway)

### B7 — Function "recursion" false positive, order-dependent
- **Severity:** blocker (spurious error; `check` and `get` disagree)
- **Where:** `src/eval.rs:856-858` (`fn_stack` check is dynamic and global); §6.2, §6.6
- **Scenario:** `fn6.vx`
  ```
  # vinex 0.1
  fn f(x) = IF(x > 0, x + a, 0)
  b = f(1)
  a = f(0)
  ```
  - `vinex check fn6.vx` → `error[cycle]: function f calls itself`, `affects: b, a`
  - The same file with `a` declared before `b` (`fn5.vx`) → `check: ok`, `a = 0`, `b = 1`.
  - `vinex get fn6.vx a b` → `a = 0`, `b = 1` (so `get` and `check` disagree on the same file).
  - There is no recursion: `f(1)` reads `a`, which calls `f(0)`, which doesn't read `a`.
- **Expected:** `check: ok`, `a = 0`, `b = 1` in any order. Recursion should be detected
  statically on the function call graph (see S13), not by "is `f` anywhere on the stack".
- **Suggested milestone:** M1

### B8 — Computed-column warm-up creates false cycles (order-dependent)
- **Severity:** blocker (spurious `!cycle` written into the file)
- **Where:** `src/eval.rs:190-200` (warm-up evaluates rows `0..r` of a column while unrelated
  cells are still active); §6.6, §9.5
- **Scenario:** `warm.vx`
  ```
  # vinex 0.1
  table t
  | k | a = IF(row() == 1, t[3].b, 1) | b = IF(row() == 3, 7, a) |
  | - | - | - |
  | 1 | | |
  | 2 | | |
  | 3 | | |
  x = t[1].a
  y = t[1].b
  ```
  - `vinex get warm.vx x y` → `x = 7`, `y: error[cycle]: t[1].a → t[1].b → t[1].a`
  - `vinex get warm.vx y x` → `y = 7`, `x = 7`
  - `vinex calc` writes `!cycle` into `t[1].b`.
  - Real dependencies: `a[1] → b[3]` (constant 7), `b[1] → a[1]`: no cycle.
- **Expected:** `x = 7`, `y = 7` regardless of order.
- **Suggested milestone:** M1 (iterative evaluation replaces the warm-up)

### B9 — A table's own `where`/`select`/`t[pred]` inside its computed column: inconsistent rows and a poisoned table
- **Severity:** blocker (same formula gives a value in one row and `!cycle` in another)
- **Where:** `src/eval.rs:260-275` (`table()` materialises every column, including the one being
  computed, and memoises the cycle errors inside `Key::Table`), `:541-568`; §6.6 ("dependencies
  are tracked per cell")
- **Scenario:** `self.vx`
  ```
  # vinex 0.1
  table t
  | g | v | cnt = ROWS(t where g == "x") | share = v / SUM(t.v) |
  | - | - | - | - |
  | x | 1 | | |
  | y | 3 | | |
  a2 = (t select cnt)[1].cnt
  ```
  - `vinex calc` writes `cnt` = `1` in row 1 and `!cycle` in row 2.
  - `t[1].cnt = 1` but `a2: error[cycle]: t[1].cnt → t → t[1].cnt`, and `SUM(t.cnt)` is a cycle.
  - The same applies to `t[pred]` inside `t` (it materialises the whole table).
- **Expected:** either every row is a `cycle` error (whole-table semantics) or every row is
  `1` (per-cell semantics, as §6.6 promises). Never a mix, and `t` itself must not be poisoned.
- **Suggested milestone:** M1

### B10 — `where` / `t[pred]` predicates lose the enclosing scope (function parameters, current row)
- **Severity:** blocker (silently wrong results)
- **Where:** `src/eval.rs:546-556` and `:800-810` (predicate `Ctx` has `locals` = the table's
  columns only and `row: None`); §6.2, §9.5, §9.6
- **Scenario 1 (function parameters):** `fw.vx`
  ```
  # vinex 0.1
  n = 1000
  table t
  | plan | seats |
  | - | - |
  | pro | 12 |
  | team | 40 |
  | ent | 200 |
  fn big(tab, n) = ROWS(tab where seats > n)
  fn pick(tab, p) = tab[plan == p].seats
  a = big(t, 20)
  b = pick(t, "team")
  ```
  → `a = 0` (used the top-level `n = 1000`); expected `2`. `b: error[unknown-name]: row 1: unknown name p`; expected `40`.
- **Scenario 2 (current row of a computed column):** `cw.vx`
  ```
  # vinex 0.1
  limit_v = 0
  table u
  | v |
  | - |
  | 1 |
  | 5 |
  | 9 |
  table w
  | limit_v | n = ROWS(u where v > limit_v) |
  | - | - |
  | 4 | |
  | 8 | |
  ```
  → `w[1].n = 3`, `w[2].n = 3` (used the top-level `limit_v`); expected `2` and `1` by §9.5 rule 1.
- **Spec gap:** when the inner table has a column with the same name as the outer row
  (`n = ROWS(u where g == g)`), there is no way to reach the outer value; the predicate is a
  tautology and nothing warns. The spec needs a rule (e.g. inner columns shadow outer
  names, plus a syntax for the outer row, plus a `check` warning).
- **Suggested milestone:** M3 (correct core); spec change for the shadowing rule

### B11 — "Static" errors are runtime-only: typos are hidden by untaken branches and by `IFERROR`
- **Severity:** blocker (silently wrong result while `check` says ok)
- **Where:** `src/eval.rs:345-398` (`lookup_top`), `src/functions.rs:856-866` (unknown function);
  §12.1 (`unknown-name` is static), §6.6
- **Scenario:** `st.vx`
  ```
  # vinex 0.1
  x = IF(false, FOO(1), 2)
  y = IF(false, nosuch, 2)
  w = IFERROR(nosuch, 0)
  v = ISERROR(FOO(1))
  ```
  → `vinex check st.vx` → `st.vx: ok`; `w = 0`, `v = true`.
- **Expected:** four `unknown-name` errors from `check` (static, by §12.1), and `w`/`v`
  failing with them. `IFERROR(revnue, 0)` evaluating to `0` is exactly the silent spreadsheet
  bug vinex promises to prevent.
- **Suggested milestone:** M3 (name resolution pass); naturally falls out of M1's graph build

### B12 — `FV`/`PV` ignore the payment's period when it differs from the rate's
- **Severity:** blocker (wrong result by a factor of 12)
- **Where:** `src/functions.rs:934-939` (`per` keeps only `reg.mul(…).1`, discarding the
  scale), `:969-981`; §8.3 rule 2, §13.2
- **Scenario:** `FV(6%/year, 10 years, -100 USD/month)` → `1,318.08 USD` (treats −100/month as
  −100 per year). Expected `15,816.95 USD` (= `FV(6%/year, 10 years, -1200 USD/year)`, which
  vinex computes correctly), or a `unit-mismatch` error asking for `to USD/year`.
  `PV(…)` has the same bug.
- **Suggested milestone:** M3

### B13 — Text functions format numbers with display rules (thousands separators, 4–6 digits)
- **Severity:** blocker (wrong results, and an inexact value reported as exact)
- **Where:** `src/functions.rs:122-127` (`text_arg` → `to_text` → `display`); §5 (no implicit
  conversion), §13 (Excel semantics)
- **Scenario:**
  - `LEN(1234567)` → `9` (Excel `7`)
  - `LEFT(1234.5, 2)` → `"1,"` (Excel `"12"`)
  - `FIND(5, 12345)` → `6` (Excel `5`)
  - `VALUE(1/3)` → `0.333333` with JSON `"exact": true, "fraction": "333333/1000000"`
  - `UPPER(5)` → `"5"`; `CONCAT("a", 1/3)` → `"a0.333333"`
- **Expected:** outside Excel mode a number passed to a text parameter is a `type` error
  (§5: "no implicit conversion"; the `&` operator is the documented exception). In Excel mode,
  Excel's General format (`LEN(5/3)` = 17 in Excel; vinex gives 6 in a grid).
- **Suggested milestone:** M3

---

## Should-fix

### S1 — Finance results get nonsense units with plain or per-period money
- **Where:** `src/functions.rs:934-939`, `:955-987`; §13.2
- **Scenario:**
  - `FV(6%/year, 10 years, -100)` → `1,318.0795 years`
  - `FV(0.5%/month, 12 months, -100 USD)` → `1,233.56 USD*month`
  - `PMT(0.5%/month, 360, 300000 USD/month)` → `-1,798.65 USD/month^2`
- **Expected:** plain result for plain money; `USD` for a plain-currency payment (taken
  per period, like a plain `nper`), or a clear `unit-mismatch`/`arg` error. §13.2 should
  state what unit the payment argument of `FV`/`PV` may carry.
- **Suggested milestone:** M3 (+ §13.2 spec text)

### S2 — Excel-style `fv = 0` rejected when the loan has a currency
- **Where:** `src/functions.rs:957-958`, `:972-973` (`to_unit` converts plain → currency and fails)
- **Scenario:** `PMT(0.5%/month, 360 months, 300000 USD, 0, 1)` →
  `error[unit-mismatch]: cannot convert a plain number to USD`. Expected `-1,789.70 USD/month`
  (what `… , 0 USD, 1)` gives). Every model that writes Excel's `PMT(r, n, pv, 0, 1)` hits this.
- **Suggested milestone:** M3

### S3 — Payment `type` is used as a multiplier instead of a flag
- **Where:** `src/functions.rs:920-924`, `:964`, `:981`
- **Scenario:** `PMT(5%, 30, 100, 0, 2)` → `-5.9138` (uses `1 + 2r`). Excel documents `type`
  as 0 or 1; LibreOffice treats any non-zero value as 1 (→ `-6.1954`). Expected: `arg` error
  for anything but 0/1, or non-zero = 1; never `1 + type·r`.
- **Suggested milestone:** M3

### S4 — Errors replaced or swallowed instead of propagated
- **Where:** `src/functions.rs:288` and `:814` (`ops::equal(...).unwrap_or(false)`), `:808-812`,
  `:693-701`; `src/eval.rs:583-597`; `src/value.rs:253-258`; §12.2 ("any operation on an error
  returns that error")
- **Scenario:**
  - `XLOOKUP(1/0, [1,2], [3,4])` → `error[not-found]: !div-zero not found` (expected `div-zero`)
  - `XLOOKUP(1, nosuch, [3,4])` → `error[arg]: XLOOKUP needs two lists` (expected `unknown-name`)
  - `SWITCH(1, 1/0, "x", "y")` → `"y"` (expected `div-zero`)
  - `TEXT(1/0, "0.00")` → `error[arg]: unsupported TEXT format "0.00"` (expected `div-zero`)
  - `t sort by b` where one `b` is `10 / 0` → `error[type]: cannot compare error with number`
    (expected the cell's `div-zero` with its origin)
  - `"a" & [1, 1/0]` → `"a[1, !div-zero]"` (error turned into text; expected `div-zero`)
  - `"a" & t` → `"atable (4 rows)"` (expected `type` error)
  - `XLOOKUP(5, [1 USD, 5 USD], [3, 4])` → `not-found` (the `unit-mismatch` is hidden)
- **Suggested milestone:** M3

### S5 — Blank handling inconsistent across operators and functions
- **Where:** `src/functions.rs:122-127` (blank → `""`), `:288`, `:814`, `:129-138`;
  `src/eval.rs:502-512`; §9.7
- **Scenario:** with `x` = an empty table cell and `y` = an empty text cell (`bl.vx`):
  - `"a" & x` → `error[blank]`, but `CONCAT("a", x)` → `"a"`, `LEN(y)` → `0`, `UPPER(y)` → `""`, `LEFT(y, 1)` → `""`
  - `SWITCH(x, 1, "one", "other")` → `"other"`; `XLOOKUP(x, t.a, t.b)` → matches the blank key, returns `blank`
  - `x to km` → `error[type]: cannot convert blank to a unit` (should be `blank`)
  - `YEAR(blank_date)` → `error[arg]` (should be `blank`)
- **Expected:** one rule: outside Excel mode a blank argument is a `blank` error unless the
  function is documented to skip blanks (aggregates) or test for them (`ISBLANK`, `??`).
- **Suggested milestone:** M3

### S6 — `XLOOKUP` incomplete and lenient
- **Where:** `src/functions.rs:805-826`; §13.1
- **Scenario:**
  - `XLOOKUP(1, [1, 2], [3])` → `3`; `XLOOKUP(2, [1, 2], [3])` → `not-found` (lists of
    different length are silently truncated; Excel `#VALUE!`)
  - `match_mode` / `search_mode` (5th/6th arguments) → `arg` error. Approximate match
    (`-1`/`1`) is the standard way to do tier and bracket lookups.
  - A table as the return array (to return a row) is rejected.
- **Suggested milestone:** M3 (length check), M8 (match/search modes)

### S7 — Integer arguments rejected instead of truncated (Excel truncates)
- **Where:** `src/ops.rs:473-483` (`as_int`), used by ROUND*, LEFT/RIGHT/MID, DATE, EDATE,
  EOMONTH, `prev(col, k)`; §13 ("semantics match Excel")
- **Scenario:** `ROUND(1.5, 1.5)`, `LEFT("abc", 1.9)`, `EDATE(2026-01-31, 1.5)` → `error[arg]: … must be a whole number`.
  Excel: `1.5`, `"a"`, `2026-02-28` (Excel docs for EDATE: "If months is not an integer, it is truncated").
- **Expected:** truncate as Excel does, or state the deviation in §13. Erroring is defensible,
  but it must be a deliberate, documented choice.
- **Suggested milestone:** M3 or spec change

### S8 — Text functions deviate from Excel
- **Where:** `src/functions.rs:620-681`; §13
- **Scenario:**
  - `PROPER("hello-world o'neil 2-way")` → `"Hello-world O'neil 2-way"`; Excel capitalises
    after any non-letter → `"Hello-World O'Neil 2-Way"`
  - `TRIM("  a \t b  ")` → `"a b"`; Excel removes only spaces (char 32) → `"a \t b"`
  - `LEFT("abc", -1)` → `""`, `MID("abcdef", 0, 2)` → `"ab"`, `MID("abcdef", 2, -1)` → `""`; Excel `#VALUE!` for all three
  - `SUBSTITUTE("abc", "", "x")` → `"xaxbxcx"`; Excel returns `"abc"`
  - `SUBSTITUTE(t, old, new, instance)`, `FIND(needle, hay, start)` and `WEEKDAY(d, type)` →
    `arg` error (optional Excel arguments not supported; `WEEKDAY(d, 2)` is very common)
- **Suggested milestone:** M3 (M8 if the extra arguments are counted as "remaining built-ins")

### S9 — `TEXT` accepts format codes it can't render and renders them wrongly
- **Where:** `src/functions.rs:1011-1025`; §13.1 (the supported subset)
- **Scenario:** `TEXT(5, "00")` → `"5"` (Excel `"05"`); `TEXT(5, "000.0")` → `"5.0"` (`"005.0"`);
  `TEXT(5, "0.0#")` → `"5.00"` (`"5.0"`); `TEXT(0, "#")` → `"0"` (`""`); `TEXT(5, ".")` → `"5"` (`"5."`).
  Also `TEXT("abc", "0")` / `TEXT(true, "0")` → `unsupported TEXT format "0"` (a misleading message).
- **Expected:** accept exactly the §13.1 subset and give `arg` for anything else, or implement
  the codes properly.
- **Suggested milestone:** M3

### S10 — `COUNT` ignores dates; `COUNT`/`COUNTBLANK` drop errors
- **Where:** `src/functions.rs:467-479`; §13, §12.2
- **Scenario:** `COUNT([2026-01-01, 1])` → `1` (Excel `2`: dates are numbers, and
  `COUNT(customers.since)` is a common idiom). `COUNT([1, 1/0])` → `1`, with no error: Excel
  agrees, but §12.2 says operations on errors return the error.
- **Expected:** count dates; decide in the spec whether counting functions are an exception
  to §12.2 (Excel compatibility) and write it down.
- **Suggested milestone:** M3 (+ spec note)

### S11 — `MOD` fails for a quantity divided by a plain number
- **Where:** `src/functions.rs:515-528` (the floor quotient is rebuilt as a plain number,
  then `b × floor` loses the dividend's unit)
- **Scenario:** `MOD(10 USD, 3)` → `error[unit-mismatch]: cannot subtract a plain number from USD`.
  Expected `1 USD`. (`MOD(10 days, 3 days)` → `1 day` works.)
- **Suggested milestone:** M3

### S12 — `VALUE("(5)")` returns +5
- **Where:** `src/functions.rs:682-692` → `src/doc.rs:274-281` (`parse_data_literal` parses an
  expression, so parentheses are grouping)
- **Scenario:** `VALUE("(5)")` → `5`. Excel `-5` (accounting negative). Expected `-5` or a `type`
  error. §9.3 doesn't list parenthesised numbers, so accepting them as positive is the worst option.
- **Suggested milestone:** M3

### S13 — Static cycles and recursion are not detected when the branch isn't taken
- **Where:** `src/eval.rs:121-146`, `:856-858`; §6.2 ("Recursion, direct or indirect, is a
  `cycle` error"), §6.6 ("Cycles found while building the graph are static errors")
- **Scenario:**
  - `a = IF(false, b, 1)` / `b = a` → `check: ok`, `a = 1`, `b = 1`
  - `fn f(n) = IF(false, f(n), n)` / `x = f(1)` → `check: ok`, `x = 1`
- **Expected:** both are static `cycle` errors per the spec, or the spec relaxes §6.6 to
  "cycles on evaluated paths" (and then B6/B7 still need deterministic answers).
- **Suggested milestone:** M1, or spec change

### S14 — `t[pred]` vs `t[i]` is decided syntactically
- **Where:** `src/ast.rs:128-134` (`is_predicate`), `src/eval.rs:783-852`; §7.4
- **Scenario:** with `since: date` and `plan` columns:
  - `t[ISBLANK(since)].plan` → `error[arg]: a row index must be a whole number, found bool`
  - `t[IF(true, plan == "team", false)].plan` → `error[unknown-name]: unknown name plan`
- **Expected:** a boolean-valued index selects by predicate (row context), or the spec defines
  the syntactic rule and the error names it ("wrap the condition in a comparison").
- **Suggested milestone:** M3

### S15 — Step counter is global per command: one expensive value turns every later value into `!limit`
- **Where:** `src/eval.rs:400-405` (`steps` is never reset between top-level values)
- **Scenario:** `lim.vx` = a 2,000-row table `t(v)` plus
  `x = IFERROR(ROWS(t where ROWS(t where v > 0) > 0), -1)` and `y = ROWS(t where v > 0)`:
  `vinex get lim.vx x y` → `x` and `y` both `error[limit]`; `vinex get lim.vx y` → `y = 2,000`.
  `calc` writes `!limit` into unrelated values declared after an expensive one.
- **Expected:** the roadmap's model (§2): a resource limit fails the command (exit 2), never a
  per-value result that depends on what else was requested.
- **Suggested milestone:** M1

### S16 — Excel mode: built-ins and comparisons don't follow Excel's coercions
- **Where:** `src/functions.rs:92-106` (`num_arg` has no Excel branch), `:434-466`, `:185-207`;
  `src/ops.rs:400-418`; §10.2
- **Scenario** (grid `g`, `A9` empty, `A3: true`, `A4: "5"`, `A5: 2026-01-01`):
  - `ROUND(A9, 0)`, `ABS(A9)`, `POWER(A9, 2)`, `MOD(A9, 2)` → `error[blank]`; Excel `0`.
    In `table … excel`, `e = ROUND(b, 0)` with blank `b` also fails.
  - `MIN(A4, 3)` → `type` error (Excel `3`); `MAX(A3, 0)` → `type` error (Excel `1`)
  - `SUM(A1:A5)` → `error[type]: SUM needs numbers, found date` (Excel includes the serial);
    `COUNT(A1:A5)` → `1` (Excel `2`)
  - `A5 > 40000` → `false`: dates are compared with numbers as **days since 1970**, not Excel
    serials (`2026-01-01` = 46023 in Excel → `TRUE`). This is a silently wrong comparison, not just
    a missing feature.
  - `A9 >= ""` → `false` (Excel `TRUE`: blank equals `""`)
- **Suggested milestone:** M3 (Excel-mode fixes; Excel mode is "unstable in 0.1")

### S17 — Text ordering is code-point order
- **Where:** `src/ops.rs:393-397`; §5 (only equality is specified)
- **Scenario:** `"a" < "B"` → `false`; `"Z" < "a"` → `true`; `"é" > "f"` → `true`. `sort by name`
  puts `"Zebra"` before `"apple"`. Excel collates case-insensitively.
- **Expected:** the spec states the ordering (code point is defensible and deterministic, but
  it must be written down because it differs from what every spreadsheet user expects).
- **Suggested milestone:** spec change

### S18 — Invalid date literals silently become subtraction
- **Where:** lexer (cross-area; noted here because the visible effect is a wrong numeric result);
  §4.4 ("`YYYY-MM-DD` with no spaces is always a date token")
- **Scenario:** `2023-02-29` → `1,992`; `2026-13-01` → `2,012`; `2026-02-30 + 1 day` →
  `unit-mismatch: cannot add a plain number and day`.
- **Expected:** a `parse` error such as "2023-02-29 is not a valid date".
- **Suggested milestone:** M3 (or wherever area A puts lexer fixes)

### S19 — `DATE` year semantics and range are unspecified
- **Where:** `src/functions.rs:703-710`; §8.4, §13
- **Scenario:** `DATE(26, 1, 1)` → `0026-01-01` (Excel `1926-01-01`); `DATE(-1, 1, 1)` →
  `-001-01-01`; `DATE(10000, 1, 1)` → `10000-01-01` (Excel `#NUM!`). Neither output can be
  read back as a date literal.
- **Expected:** the spec says whether `DATE` follows Excel's 0–1899 rule (proleptic years make
  "no" reasonable, but it must be stated) and what the valid date range is (see B3).
- **Suggested milestone:** spec change + M3

### S20 — `POWER(0, 0)` / `0^0` = 1
- **Where:** `src/ops.rs:103-117`; §13
- **Scenario:** `POWER(0, 0)` → `1`; Excel `#NUM!`. The operator may keep the maths convention,
  but `POWER` claims Excel semantics.
- **Suggested milestone:** M3 or spec note

---

## Nits

### N1 — Percent hint dropped inconsistently by aggregates
- **Where:** `src/functions.rs:395-433`; §8.2
- **Scenario:** `SUM([10%, 20%])` → `30%`, `MAX(...)` → `20%`, `AVERAGE([10%, 20%])` → `0.15`,
  `MEDIAN([10%, 20%, 30%])` → `20%` but `MEDIAN([10%, 20%])` → `0.15`.
- **Expected:** keep the hint for AVERAGE/MEDIAN of all-percent inputs (or say in §8.2 that
  they drop it). Even- vs odd-count MEDIAN shouldn't differ.
- **Suggested milestone:** M3

### N2 — Messages and hints with percent-per-time and odd units
- **Where:** `src/ops.rs:10-20`, `src/eval.rs:458-479`, `src/functions.rs:836-844`, `src/ops.rs:227-256`
- **Scenario:**
  - `4%/month + 1%` → "cannot add /month and a dimensionless percent", hint "write 4%/month * (1 + 1%)" (misleading)
  - `6%/year to %` → "cannot convert /year to %"; `UNITOF(6%/year)` → `"/year"` (should be `%/year`)
  - `25 EUR > 1 USD` → `unit-mismatch` without the "convert one side with `to USD`" hint that `+` gives
  - `2026-01-01 + 1 quarter` (`unit quarter = 3 months`) → "dates can only move by whole days" (no EDATE hint)
  - `2026-01-01 + 1e30 days` → "dates can only move by whole days"
  - `LN(10^-400)` → "LN needs a positive number"
- **Suggested milestone:** M3

### N3 — Error codes differ from Excel's mapping
- **Where:** `src/functions.rs`
- **Scenario:** `FIND("a", "b")` → `not-found` (Excel `#VALUE!`, so `IFNA` catches it in vinex
  but not in Excel); `MEDIAN([])` → `arg` (Excel `#NUM!` → `domain`); `LOG(8, 1)` → `domain`
  (Excel `#DIV/0!`); `AND([])` → `true`, `XOR([])` → `false`, `CONCAT()` → `""` (Excel `#VALUE!` / arity error).
- **Suggested milestone:** M3

### N4 — `select` allows duplicate columns
- **Where:** `src/eval.rs:613-634`; §9.2 ("column names … must be unique")
- **Scenario:** `t select plan, plan` → a table with two `plan` columns; `.plan` reads the first.
- **Suggested milestone:** M3

### N5 — `blank == blank` is `true`, contradicting §9.7
- **Where:** `src/ops.rs:352`; §9.7 ("arithmetic or comparison on blank is a blank error")
- **Scenario:** `x == blank` → `true`, `x == x` → `true` for a blank `x`. Useful, but the spec
  should say so (or reserve it for `ISBLANK`).
- **Suggested milestone:** spec change

### N6 — Function cycle messages lack the path
- **Where:** `src/eval.rs:857`, `:129-137`; §6.6 ("reported with its full path")
- **Scenario:** `fn f(x) = x + a`, `a = f(1) - 1` → "circular dependency: a → a" (the function
  is missing) or "function `f` calls itself", depending on declaration order.
- **Suggested milestone:** M1

### N7 — `LEN` counts code points; unspecified
- **Where:** `src/functions.rs:616-619`
- **Scenario:** `LEN("👍🏽")` → `2` (Excel counts UTF-16 units → `4`; users expect `1`).
  The spec should pick one (code points are fine and deterministic).
- **Suggested milestone:** spec change

### N8 — Exponent guard is size-blind
- **Where:** `src/ops.rs:103-109`, `:131-139`
- **Scenario:** `1^200000` → `error[limit]: exponent too large` (trivial result);
  `2^3000000000` → `domain: result is not a finite number` (should be `limit`/inexact).
- **Suggested milestone:** M8 (with B5)

### N9 — Excel-mode `IF` rejects `"TRUE"` text
- **Where:** `src/ops.rs:449-470`
- **Scenario:** grid `B13: = IF("TRUE", 1, 2)` → `type` error (Excel accepts the text
  `"TRUE"`/`"FALSE"` as a condition). Low impact; listed for the Excel-mode test matrix.
- **Suggested milestone:** M3

---

## Checked and found correct

So later milestones don't re-audit these: `??` precedence and signed right side; `and`/`or`
short-circuit (including blank and error on the skipped side); `IF` laziness and bool-only
conditions; case-sensitive `==`; `-2^2 = -4`, `2^3^2 = 512`; percent `+`/`-`/`to %`/`to bp`;
`price + 7%` and `price - 7%` hints; first-unit-wins `*`/`/` (`2 min * 60 km/h`,
`10 USD/month * 6 weeks`, `1 kWh / 1 h to W`); currency `to` with direct and chained rates (direct
wins); currencies never implicit in `+` or comparisons; `date ± days/weeks/h`, `date - date`,
the month/year EDATE hint; EDATE/EOMONTH month-end and leap years; DATE month/day overflow and
underflow; WEEKDAY type 1; ROUND half-away/ROUNDBANK half-even/ROUNDUP/ROUNDDOWN signs; INT;
MOD signs; `where` blank errors with row numbers; stable `sort by` with blanks last in both
directions; `limit 0`; `t[0]`, `t[-n]`, out-of-range `ref`; `t[pred]` `not-found`/`ambiguous`;
`prev()` before the first row and with a lag; `set` invalidation of warmed `prev()` columns;
computed-column header conversion and the currency `to` hint; SPEC §13.2's `PMT` example.
