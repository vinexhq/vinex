# Prototype audit — area C: numbers, units, dates, display, JSON, CLI

Branch `chore/prototype-audit`, binary from `cargo build` (debug). Every scenario was run
with `./target/debug/vinex` on files under `/tmp/vx-audit-c/`. In each scenario, `V` means
the vinex binary. The repository was not modified.

Things already listed in the brief were not re-reported. These were checked and are
**correct**:
- every built-in conversion factor (length, mass, time, data, volume, energy and power)
- `bp` and `‰`
- `ROUND`/`ROUNDBANK`/`ROUNDUP`/`ROUNDDOWN`, including negative digit counts
- the half-away rounding in display
- negative zero (`-0.004 USD` → `0 USD`)
- the JPY, BHD, KWD and ISK minor units
- thousands grouping on negatives
- rate direction (both ways) and chaining through two currencies
- `date - date`, `date + n days|weeks`, and the `EDATE` hint for months and years
- `calc` annotation placement and column keeping, and `#` inside strings
- `calc --check` exit codes and the 2 > 1 > 3 precedence across several files
- clap usage errors (exit 2)
- `set` index and predicate targets (out of range, ambiguous and no match all exit 2)
- `set --force` on formulas and computed cells
- cycles caused by `set`
- `get -`
- SPEC.md and README.md pass `calc --check`

Summary: **10 blocker, 15 should-fix, 11 nit** (36 findings).

---

## Blockers

### C1 — Invalid date literals silently become subtraction
- **Severity:** blocker
- **Where:** `src/lexer.rs:51-67` (falls through when `dates::parse_iso` returns `None`), `src/dates.rs:45-57`; SPEC §4.4 ("`YYYY-MM-DD` with no spaces is always a date token"), §8.4
- **Scenario:**
  - `V eval "2026-02-29"` → `1,995`; `V eval "1900-02-29"` → `1,869`; `V eval "2026-13-01"` → `2,012`.
  - A typo in a date input (`start = 2026-02-29`) silently becomes the number 1995. Every later date operation then fails with an unrelated `type` error, or worse, carries on as a number.
  - Expected: a `parse` error such as "invalid date `2026-02-29` (February 2026 has 28 days)".
- **Suggested milestone:** M3

### C2 — Exponents and digit counts are truncated to `u32`: wrong results, a panic and a hang
- **Severity:** blocker
- **Where:** `src/num.rs:18-28` (`pow10(n as u32)`, `pow10r` casts `e as u32` and `(-e) as u32`), `src/num.rs:50` (`exp - fp.len() as i64` overflows); SPEC §8.1
- **Scenario:**
  - `V eval "1e4294967296"` → `1`; `V eval "2e4294967296 == 2"` → `true`; `V eval "1e-4294967296"` → `1`.
  - `V eval "ROUND(1.23456, 4294967297)"` → `1.2` (expected `1.23456`). `V eval "ROUND(123456, -4294967298)"` → `123,500`.
  - `V eval "1.5e-9223372036854775808"` → panic `attempt to subtract with overflow` at `num.rs:50`, exit 2.
  - `V eval "1e9223372036854775807"` → hangs (killed by `timeout 10`).
  - Also, `V eval "10^4294967296"` → `error[domain]: result is not a finite number`. The value is finite: it should be inexact or a `limit` error.
  - Expected: exact handling, or a `limit` error, for exponents beyond a bound. Never a silent truncation.
- **Suggested milestone:** M1 (no abort and no hang on any input; the lexer and evaluator fuzz targets will find this) and M3 for the semantics

### C3 — A zero rate crashes the process
- **Severity:** blocker
- **Where:** `src/units.rs:491` (`R::one() / n` with `n = 0`); the rate declaration in `src/doc.rs` accepts 0; `src/main.rs:487` (`set --rate`)
- **Scenario:**
  - File: `rate EUR = 0.0 USD` / `x = 1 USD to EUR`. `V calc z2.vx` → `thread panicked … denominator == 0`, exit 2.
  - `V check` on a file that only declares `rate EUR = 0 USD` → `ok`, exit 0, so the bad rate passes CI and crashes later.
  - `V set fx.vx --rate "EUR=0 USD" --get usd` → the same panic.
  - Every conversion in the file crashes, even `EUR → USD`, because the reverse edge is built eagerly.
  - Expected: a static error on the declaration ("a rate must be positive"), and `--rate` rejected with exit 2.
- **Suggested milestone:** M3 (M1 for "no abort")

### C4 — Rate conflicts are missed when the paths differ in length, or when they disagree at an intermediate currency
- **Severity:** blocker. The spec requires an error; the prototype returns a number from whichever path the BFS reaches first.
- **Where:** `src/units.rs:487-523`. The conflict check only runs when `next == to` at the same BFS depth. SPEC §8.5 ("If two paths give results that differ by more than one part in 10⁹, it is a `rate-conflict` error unless a direct rate … is declared")
- **Scenario:**
  - `r4.vx` declares:
    ```
    rate EUR = 1.08 USD
    rate USD = 5 BRL
    rate EUR = 0.85 GBP
    rate GBP = 150 JPY
    rate JPY = 0.1 BRL
    a = 1 EUR to BRL
    ```
    Result: `# => 5.40 BRL`, exit 0. The other path gives 12.75 BRL. Expected: `!rate-conflict`.
  - `r5.vx` declares:
    ```
    rate EUR = 1.08 USD
    rate EUR = 0.85 GBP
    rate USD = 0.9 CHF
    rate GBP = 2 CHF
    rate CHF = 6 BRL
    a = 1 EUR to BRL
    b = 1 EUR to CHF
    ```
    Result: `a` → `5.83 BRL`, while `b` → `!rate-conflict`. The same file says EUR→CHF is inconsistent but happily converts EUR→BRL *through* CHF.
- **Suggested milestone:** M3

### C5 — `set --rate … --write` rewrites the wrong line (data loss)
- **Severity:** blocker
- **Where:** `src/main.rs:489-492`. It finds the first line of `file.lines` that starts with `rate ` and whose second word is the code. It ignores the target currency, block boundaries and Markdown prose. SPEC §14.1 ("`--rate` changes a `rate` line")
- **Scenario:**
  - `fx.vx` contains:
    ```
    rate EUR = 6 BRL  # 2026-12-01
    rate EUR = 1.08 USD  # 2026-12-01
    …
    ```
  - `V set fx.vx --rate "EUR=1.10 USD" --write` → exit 0, "saved". Line 2 becomes `rate EUR = 1.10 USD  # 2026-12-01`, so the BRL rate is destroyed. The original USD line is untouched.
  - `V check fx.vx` → `error[parse]: rate EUR is already declared as 11/10 USD` and `no rate converts EUR to BRL`, exit 1.
  - Markdown file `m1.md` (prose line `rate EUR = 9 USD is how prose might mention it.`, a `vinex skip` block with `rate EUR = 2 USD`, then the real shared block with `rate EUR = 1.08 USD`):
    - `V set m2.md --rate "EUR=1.20 USD" --write` rewrites the **prose line**.
    - With that line removed, it rewrites the line inside the **`vinex skip` block** instead.
    - The real rate is never changed, yet the command prints `usd = 12 USD (was 10.80 USD)` and "saved".
  - Expected: only the `rate` declaration for that exact pair, in the evaluated namespace, is edited. If it is missing, exit 2.
- **Suggested milestone:** M3. `set` is an existing command and M5 exposes it over MCP, so fix it before then.

### C6 — Two assignments to the same target with `--write` corrupt the line
- **Severity:** blocker
- **Where:** `src/main.rs:389-396` pushes one edit per assignment with no dedup. `src/files.rs:149-158` applies overlapping edits using stale byte offsets.
- **Scenario:**
  - `V set p.vx 'churn=10.5%/month' 'churn=3%/month' --write` (on `examples/pricing.vx`).
  - The file line becomes `churn   = 3%/monthnth`, and `V get p.vx churn` → `error[unknown-unit]: unknown unit 'monthnth'`.
  - The output also prints `churn = 3%/month (was 4%/month)` twice.
  - Expected: exit 2 ("`churn` is assigned twice"), or last-wins with a single edit.
  - The same applies to two spellings of one cell (`customers[1].seats=…` plus `customers[plan == "pro"].seats=…`). It happened to survive here only because the lengths matched.
- **Suggested milestone:** M3. Add a `files::apply` invariant (reject overlapping edits) to the M1 write-back fuzz target.

### C7 — Writes to rows with missing cells land in the wrong column (`calc` is not idempotent)
- **Severity:** blocker
- **Where:** `src/doc.rs:988-1001`. Missing cells get the span `(len, len)` at the end of the line, so `report.rs:143-162` and `main.rs:458-472` write there with no `|` separators. SPEC §9.1 (short rows are padded with blanks), §11.1, §14.6
- **Scenario:**
  - `short.vx` contains:
    ```
    table t
    | a | b | c = a + 1 |
    | - | - | - |
    | 1 |
    | 2 | 3 | |
    ```
  - First `V calc short.vx` → row 1 becomes `| 1 | 2 `. The computed value of `c` is now parsed as data column `b`: `V get s2.vx 't[1]'` → `row (a: 1, b: 2, c: 2)`.
  - Second `V calc` → `| 1 | 2  2 `, and `b` is now the text `"2  2"`.
  - `V set short.vx 't[1].c=9' --force --write` → `| 1 | = 9 `. The override lands in `b`, so `t[1]` → `b: 9`.
  - `V set short.vx 't[1].b=9' --write` → `| 1 | 9 `.
  - Expected: pad the row with the missing `|` cells before writing, or refuse to write that row.
- **Suggested milestone:** M1 (calc write-back fuzz target with an idempotence property)

### C8 — Computed text cells and `set` cell values are written raw (newline and `|` break the table)
- **Severity:** blocker
- **Where:** `src/value.rs:244-250` (`display_cell` escapes only `|`, not newlines or other control characters), `src/report.rs:144-161`, and `src/main.rs:459-465` (`set` writes `value` without escaping `|`); SPEC §9.1 ("`|` inside a cell must be escaped as `\|`"), §14.6
- **Scenario:**
  - Newline: a table `| a | c = "x\ny" & a |` with rows `1` and `2`. `V calc nl.vx` writes
    ```
    | 1 | x
    y1 |
    ```
    `V check` then gives 3 parse errors ("table row without a `table name` line"). `total = COUNT(t.a)` drops from `2` to `1`, so the results are wrong after corruption.
  - Pipe: `V set p.vx 'customers[1].plan=has|pipe' --write` writes `| has|pipe |  1234 | …`. `V check` → `error[parse]: row has more cells than the header`, plus `!type` cascades.
  - Expected: cells are escaped (`\|`) and newlines are refused or escaped (`\n`) when written. This is distinct from the known "control characters printed raw" item because here the *file* is corrupted.
- **Suggested milestone:** M1 (output sanitising and safe writes)

### C9 — A value name inside a unit expression silently divides, and declaring a unit flips the meaning
- **Severity:** blocker
- **Where:** `src/parser.rs:388-395` (the unit expression continues after `/` or `*` only if the next identifier is a known unit; otherwise the parser falls back to division by a *value*); SPEC §8.3 ("contains no spaces itself … Only unit names may appear in it", "unit names never clash with value names")
- **Scenario:**
  - `ua.vx` contains `users = 50` and `per_user = 100 USD/users`. `V calc` gives `per_user … # => 2 USD`.
  - Add `unit user` to the file (`ub.vx`): `V get ub.vx per_user` → `100 USD/user`. One declaration elsewhere silently changes this line's value from 2 USD to 100 USD/user.
  - Related: `V eval "5 km/foo"` → `error[unknown-name]: unknown name 'foo'`, where the spec implies `unknown-unit`.
  - Expected: `100 USD/users` is a unit expression; with no unit `users`, it is `error[unknown-unit]` with the hint "to divide by the value, write `100 USD / users`".
- **Suggested milestone:** M3

### C10 — A wrong annotation on an input is never updated or flagged
- **Severity:** blocker (the file shows a false result and CI can't detect it)
- **Where:** `src/report.rs:128` (`if !decl.is_literal() …` skips literals entirely, including their existing `# =>`); SPEC §11.1 (stale detection, "Inputs are not annotated")
- **Scenario:**
  - `fee.vx` contains `fee = 2 * 5 USD  # => 10 USD` and `total = fee * 3  # => 30 USD`.
  - `V set fee.vx 'fee=20 USD' --write`, then `V calc fee.vx`. The file now reads `fee = 20 USD  # => 10 USD` and `total … # => 60 USD`.
  - `V calc --check fee.vx` → exit 0, and `V check` → `ok`.
  - The same happens with a hand-written `a = 5  # => 7`.
  - Expected: `calc` removes the annotation on a literal input, or rewrites it, and `--check` reports it as stale (exit 3).
- **Suggested milestone:** M3

---

## Should-fix

### C11 — Currency minor-unit rounding hides per-unit prices
- **Severity:** should-fix
- **Where:** `src/value.rs:136-150`; SPEC §11.2 ("Currencies: the currency's minor unit")
- **Scenario:**
  - `V eval "0.0004 USD/kWh"` → `0 USD/kWh`; `V eval "0.0000002 USD"` → `0 USD`; `V eval "ABS(-0.0001 USD)"` → `0 USD`.
  - Typical cloud prices (USD per request, per GB-second, per token) are annotated as zero.
  - Expected: fall back to significant digits when minor-unit rounding would show 0 for a non-zero value, or apply minor units only to pure currency amounts.
- **Suggested milestone:** spec change (§11.2), implemented in M3

### C12 — Contradictory direct rates and self-rates are accepted
- **Severity:** should-fix
- **Where:** `src/units.rs:385-396` (`add_rate` compares only identical `(from, to)` pairs); SPEC §12.1 (`duplicate-name`: "rate defined twice with different definitions"), §8.5
- **Scenario:**
  - `rate EUR = 1.08 USD` plus `rate USD = 0.5 EUR`. `V calc` → `1 EUR to USD # => 1.08 USD`, `1 USD to EUR # => 0.93 EUR`, exit 0. The second declaration (which implies 2 USD per EUR) is silently ignored.
  - `rate EUR = 1.08 EUR` → no error. `set --rate "EUR=2 EUR"` → accepted, exit 0.
  - Expected: `duplicate-name` (or `rate-conflict`) on the reversed pair, and an error for a self-rate.
- **Suggested milestone:** M3

### C13 — `rate-conflict` is only raised at use sites, not statically
- **Severity:** should-fix
- **Where:** `src/units.rs:487` (only called during a conversion); SPEC §12.1 (the table lists `rate-conflict` as **static**)
- **Scenario:** `r6.vx` declares conflicting EUR→USD→BRL and EUR→GBP→BRL paths, plus `x = 1`. `V check r6.vx` → `ok`, exit 0.
  Expected: exit 1 with `rate-conflict` on the rate lines. Otherwise, decide in the spec that it is a runtime error.
- **Suggested milestone:** M3 (or a spec change to "runtime")

### C14 — `unit hour` / `unit meter` silently shadow built-in aliases
- **Severity:** should-fix
- **Where:** `src/units.rs:371-382`. `define` checks only `defs` (canonical names), not `aliases`, then overwrites the alias. SPEC §12.1 (`duplicate-name`: "unit … defined twice")
- **Scenario:**
  - `unit hour` followed by `d = 1 hour to min` → `!unit-mismatch: cannot convert hour to min`.
  - `V eval "1 hour + 1 hours" -f u1.vx` → `cannot add hour and h`: `hour` and `hours` now mean different dimensions.
  - `unit meter` → `5 meter + 1 m` → `!unit-mismatch`.
  - Expected: `duplicate-name` ("`hour` is a built-in unit (alias of `h`)").
- **Suggested milestone:** M3

### C15 — Units with only negative exponents display in a form that doesn't read back
- **Severity:** should-fix
- **Where:** `src/units.rs:525-549`, `src/value.rs:129-131, 163-165, 267`; SPEC §11.2, §9.3 ("results copied from display output read back correctly"), §14.3 (`unit`)
- **Scenario:**
  - `V eval "5 / 1 s"` → `5/s`. As a data cell, `5/s` is read as **text** (`get … --json` → `type: text`).
  - `V eval --json "5 / 1 s"` → `"unit":"/s"`; `V eval --json "4%/month"` → `"unit":"/month"`. `"/s"` is not a unit expression.
  - Expected: a canonical form such as `5 1/s` or `5 s^-1` in display, and `"1/s"` or `"s^-1"` in JSON. The grammar must accept whichever is chosen.
- **Suggested milestone:** M3 (JSON schema v1) plus a spec change to define the display of reciprocal units

### C16 — Unit literals with repeated dimensions aren't combined
- **Severity:** should-fix
- **Where:** unit literal parsing in `src/parser.rs`, which applies `Registry::normalize` but not `mul`; SPEC §8.3 rules 2 and 5
- **Scenario:**
  - `V eval "1 km*m"` → `1 km*m`, while `V eval "(1 km)*(1 m)"` → `0.001 km^2`.
  - `V eval "SQRT(4 km*m)"` → `error[unit-mismatch]: cannot take the square root of km*m`, although the dimension is length².
  - `V eval "SQRT(1 h*min)"` fails the same way.
  - Expected: literals follow the same "first unit wins" rule as `*`, so the result is `1 km*m` → `0.001 km^2`.
- **Suggested milestone:** M3

### C17 — `set` on a data cell stores expressions as text
- **Severity:** should-fix
- **Where:** `src/main.rs:450-455` (`parse_data_literal`, otherwise `Value::Text`); SPEC §14.1 ("Values given on the command line (`set`, `add`) are expressions")
- **Scenario:**
  - `V set p.vx 'customers[1].seats=5+1' --get total_mrr` → `total_mrr = !type (was 4,276 USD/month)`, with error `cannot multiply text and number`.
  - With `--write`, the text `5+1` is written into the table.
  - Expected: `6` (evaluate the expression, then write the result or an `=` formula).
- **Suggested milestone:** M3 (or M6 together with `add`, which shares the rule)

### C18 — `calc -` and `set - --write` create a file named `-`
- **Severity:** should-fix
- **Where:** `src/main.rs:644` and `src/main.rs:556` write to `file.path`, which is `-`; SPEC §14 ("File arguments accept `-` for stdin")
- **Scenario:**
  - `printf 'x = 1\n' | V calc -` → exit 0 and `-: ok, 1 warning(s), updated 0 result(s)`. The current directory now contains a file `./-` holding `# vinex 0.1\nx = 1`.
  - `printf 'x = 2\n' | V set - x=5 --write` → creates `./-` with `x = 5`.
  - The summary also says "updated 0 result(s)" when only the pragma was inserted.
  - Expected: write the result to stdout, or exit 2 ("cannot write to stdin; use `--check`").
- **Suggested milestone:** M1 (input rules and the `--markdown` stdin flag)

### C19 — Markdown fence detection is not CommonMark
- **Severity:** should-fix
- **Where:** `src/files.rs:84-136` (only backtick fences, any indentation, any line starting with ```` ``` ```` closes a fence); SPEC §14.5
- **Scenario** (`m1.md`, `m6.md`):
  - A `~~~` fence that contains a ```` ```vinex ```` example: the inner block is **evaluated and written to** (`inside_tilde = 1 + 1  # => 2`), and `inputs` lists `inside_tilde`.
  - A ```` ```vinex ```` block indented by 4 spaces (a CommonMark indented code block): it is evaluated, and `V calc m6.md` → `error[parse]: unexpected indentation`, exit 1.
  - A ```` ```vinex ```` line inside an open block closes it (CommonMark closing fences can't carry an info string). The rest of the block (`b = a + 1`) is then silently not evaluated.
  - A 4-backtick outer fence happens to work by accident.
  - Expected: CommonMark fence rules (fence char and length, ≤3 spaces of indent, a closing fence with no info string).
- **Suggested milestone:** M1 (Markdown block extraction fuzz target)

### C20 — One CRLF line makes `calc` rewrite every line to CRLF
- **Severity:** should-fix
- **Where:** `src/files.rs:43` (`crlf = text.contains("\r\n")`) and `src/files.rs:164`; SPEC §14.6 ("change only the lines they target")
- **Scenario:** create `mixed.vx` with `printf '# vinex 0.1\r\nx = 1\ny = x + 1\nz = 3  # note\r\n'`, then run `V calc mixed.vx`. The untouched line `x = 1\n` becomes `x = 1\r\n`, and so does `y`. Expected: per-line endings preserved.
- **Suggested milestone:** M1 (safe writes)

### C21 — `inputs` exits 0 and reports `"ok": true` for files with errors, and silently drops broken inputs
- **Severity:** should-fix
- **Where:** `src/main.rs:696-741` (always `0`, `"ok": true`, no `errors` in JSON); SPEC §14.4
- **Scenario:**
  - `in.vx` contains `a = 1 / 0`, `b = = 2` and `c = 3 foo`. `V inputs in.vx` prints two errors to stderr, then only `a = !div-zero`, and exits **0**.
  - `--json` → `{"inputs":[a], "ok":true}` with no errors. `b` and `c` are missing from the list.
  - Expected: exit 1, `ok: false`, and errors in the JSON.
- **Suggested milestone:** M3

### C22 — A list value that contains an error is not an error
- **Severity:** should-fix
- **Where:** `src/report.rs:36-37` (only `Value::Error` at the top level); SPEC §14.4
- **Scenario:** `x = [1, 1/0]`. `V calc le.vx` → `# => [1, !div-zero]`, `ok`, exit 0, with no diagnostic. Expected: exit 1 with a `div-zero` diagnostic, or a spec statement that nested errors don't count.
- **Suggested milestone:** spec change (§14.4) then M3

### C23 — Unknown pragma versions are accepted silently
- **Severity:** should-fix
- **Where:** `src/doc.rs:190-197` (`is_pragma` accepts any digits and dots); SPEC §4.1, roadmap §2.1 ("tools evaluate each file by its pragma or refuse it with a clear error")
- **Scenario:** `# vinex 0.2`, `# vinex 99` and `# vinex .` each with `x = 1` → `V check` → `ok`, exit 0. Expected: an error (or exit 2) for unsupported versions, and a malformed pragma reported.
- **Suggested milestone:** spec change (§4.1) plus M3

### C24 — The ISO 4217 table is incomplete and outdated
- **Severity:** should-fix
- **Where:** `src/units.rs:48-50`; SPEC §8.3 ("every ISO 4217 code")
- **Scenario:**
  - `V eval "1.23456 VED"`, as well as `ZWG`, `XCG`, `CLF`, `UYW`, `XDR` and `XAU` → `unknown-unit`.
  - `ZWL` (withdrawn in 2024) and `ANG` (replaced by `XCG`) are accepted.
  - `CLF` and `UYW` have **4** minor digits, a case the table can't express.
  - Expected: a generated table pinned to an ISO list amendment number, with minor units from the source. Also decide whether funds and metals codes (`X**`) count as currencies.
- **Suggested milestone:** M3

### C25 — The 1,000-digit exactness bound is off by one digit
- **Severity:** should-fix (contract boundary; M8 freezes it)
- **Where:** `src/num.rs:11` (`MAX_BITS = 3322`) and `src/num.rs:138-140`. 3322 bits covers integers up to 2^3322 − 1 ≈ 1.09·10^1000, which is 1,001 digits. SPEC §8.1
- **Scenario:** `V eval --json "10^1000"` → `exact: true` with a 1,001-digit numerator. The same goes for `10^1000 * 1.05`. Expected: `exact: false`. Count decimal digits, not bits.
- **Suggested milestone:** M8 (precision contract)

---

## Nits

### C26 — Naive plurals for custom units
- **Where:** `src/units.rs:379-381` and `src/units.rs:552-557`; SPEC §8.3
- **Scenario:**
  - `unit box`, then `V eval "3 box * 1" -f u1.vx` → `3 boxs`. `unit bus` → `2 buss`. `unit dozen = 12` → `36 to dozen` → `3 dozens`.
  - `3 boxes` → `unknown unit 'boxes'` with the hint "did you mean `boxs`".
  - Expected: allow `unit box (boxes)` or a plural override, or don't pluralise custom units.
- **Suggested milestone:** spec change plus M3

### C27 — Missing full-word and plural aliases
- **Where:** `src/units.rs:104-313`; SPEC §8.3 ("Full words and plurals are accepted")
- **Scenario:** `2 centimetres`, `2 millimetres` (while `metres` and `kilometres` work), `2 hrs`, `2 mins`, `2 secs`, `2 yrs`, `2 kilobytes`, `2 kilowatts` and `2 kilojoules` all give `unknown-unit`. Expected: a consistent alias set, listed in the spec.
- **Suggested milestone:** M3

### C28 — Percent display can hide small values, and the percent hint is kept inconsistently
- **Where:** `src/value.rs:124-135`; SPEC §8.2, §11.2
- **Scenario:**
  - `V eval "0.001%"` → `0%`, and `V eval "0.00004 to %"` → `0%`. A daily rate such as 0.0137% shows as `0.01%`.
  - `SUM([5%, 5%])` → `10%`, but `AVERAGE([5%, 6%])` → `0.055`.
  - Expected: the same significant-digit fallback as C11, and a list of the functions that keep the hint.
- **Suggested milestone:** spec change

### C29 — Dates outside 0000–9999 display in a form that doesn't read back
- **Where:** `src/dates.rs:59-62`; SPEC §8.4, §11.2
- **Scenario:** `V eval "2026-01-01 + 3000000 days"` → `10239-09-22`, which reads back as text in a data cell. `V eval "0000-01-01 - 1 day"` → `-001-12-31`. Expected: a `limit`/`domain` error outside the range, or a defined extended format.
- **Suggested milestone:** M3

### C30 — Unknown-unit hints are dominated by currency codes
- **Where:** `src/units.rs:564-578` (Levenshtein ≤ 2 over all aliases, including about 160 ISO codes)
- **Scenario:** `V eval "2 hrs"` → hint "did you mean `ARS`, `hr`, `BRL`?". `3 foo` → "`foot`, `AOA`, `BOB`". `2 tons` → "`RON`, `SOS`, `TJS`". Expected: rank by case-sensitive match and kind, and suggest currencies only for upper-case input.
- **Suggested milestone:** M3

### C31 — `set` CLI rough edges
- **Where:** `src/main.rs:49` (`--get` with `num_args = 1..`), `src/main.rs:316-322`, `src/main.rs:523-532`
- **Scenario:**
  - `V set p.vx --get ltv 'churn=3%/month'` → "nothing to set", exit 2, because `--get` swallowed the assignment.
  - `--get 'customers[1].mrr'` or `--get 'ltv * 2'` → `unknown-name`, while `get` accepts both.
  - `V set sa.vx 't[k == "a=b"].v=5'` → "cannot parse target `t[k == "a`", because the split happens on an `=` inside a string.
  - `V get ok.vx -x` is rejected by clap unless you add `--`.
- **Suggested milestone:** M3

### C32 — `get` ignores stale annotations in isolated Markdown blocks
- **Where:** `src/main.rs:217-234` (only the shared doc is analysed); SPEC §11.1
- **Scenario:** in `st.md`, `V get st.md a` → `2`, exit 0, with no warning. `V check st.md` reports `st.md:6: warning[stale-annotation]: '5' → '4'`.
- **Suggested milestone:** M3

### C33 — Rate error messages
- **Where:** `src/units.rs:391`, `src/ops.rs:158`
- **Scenario:**
  - A duplicate rate gives `error[parse]: rate EUR is already declared as 11/10 USD`: the value is a raw fraction instead of `1.10 USD`, and the code should be `duplicate-name`.
  - A missing rate gives the hint "declare one, e.g. `rate EUR = 1.08 JPY`", which invents an absurd number.
- **Suggested milestone:** M3

### C34 — `check --json` leaves stale annotations out of `warnings`
- **Where:** `src/main.rs:616-633` (text output adds `warning[stale-annotation]`, JSON only lists `changes`); SPEC §11.1
- **Scenario:** `V check stale.vx --json` → `"warnings":[]` with `"changes":[{"line":2,"old":"3","new":"2"}]`, while the text output counts `1 warning(s)`.
- **Suggested milestone:** M3 (JSON schema v1)

### C35 — Computed-column errors don't say which row
- **Where:** `src/report.rs:36-70, 240-244` (dedup by header location; `affects` is printed only when there are several names)
- **Scenario:** a table with `| a | b = 1 / a |` and a row `| 0 | |`. `V check te.vx` → `te.vx:3:11: error[div-zero]: division by zero`, pointing at the header line. Nothing says `t[1].b` (only the JSON `name` does).
- **Suggested milestone:** M3

### C36 — Date arithmetic accepts hours, minutes and seconds
- **Where:** date `+` in `src/ops.rs`; SPEC §8.4 ("`n` is in `days` or `weeks`")
- **Scenario:** `V eval "2026-01-01 + 24 h"` → `2026-01-02` and `+ 86400 s` → `2026-01-02`, while `+ 36 h` → "dates can only move by whole days". Either is defensible, but the spec should say which.
- **Suggested milestone:** spec change
