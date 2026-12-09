# Phase 4: Static name checks and warnings

- **Reviewer:** fresh adversarial reviewer agent (Claude Opus 5.5)
- **Commits:** 94adb02..cec6d27 (diff `cfe6236..cec6d27`)
- **Date:** 2026-12-09

## Changes
- src/resolve.rs (new: static resolution pass, `unknown-name`, `shadowed-name`)
- src/report.rs (static errors merged with evaluation's, warnings)
- src/eval.rs (shared messages, `note_shadow` in function-body conditions, test record `resolved`, cell-ref overflow fix)
- src/functions.rs (`not_provided`), src/util.rs (`closest` without allocation, length cut-off), src/lib.rs
- tests/evaluator.rs (`fn f(x)` → `fn f(q)`), SPEC.md §9.5, §12.1, warnings table; plan

## Gates
- [x] test + clippy + fmt re-run by the reviewer at cec6d27: all green
- [x] `check` over SPEC.md / README.md / examples/pricing.vx: only the intended SPEC §9.5 warning

## Checklist
- [x] Delivers what the phase file asks for (cases 11, 16)
- [x] TDD compliance: each behaviour has a unit or CLI test (pass, untaken branches, functions, `$`/`@`, `prev`, HINTS cap, shadow kinds, cell-ref overflow)
- [~] Matches SPEC.md / design: matches §12.1; the `shadowed-name` hint drops the design's `@name` (S3) and function-body dedup loses a warning kind (S2)
- [x] Edge cases: Markdown shared/isolated namespaces, grids and cell refs (incl. `$A1`, lowercase `a1`, overflowing refs), unicode names, CRLF, units vs names, `select` of a missing column, imports
- [~] Errors: right code/location; JSON `name` of a static-only error is ambiguous (N2)
- [x] No panics found; no quadratic path found (timings below)

## What was tried

Base build at cfe6236 in `/tmp/vx-m1b-p4/base` for differential runs; files in `/tmp/vx-m1b-p4/`.

**False `unknown-name` hunt (none found).** Each agreed with evaluation:
- function body naming a column of the caller's row (`fn dbl() = qty * 2` used in a computed column): static error, and evaluation gives the same `unknown-name` (lexical scope).
- `select` of a column no table has, then a condition over it inside a function (`fn f(t) = ROWS(t where foo > 0)`, `f(items select foo)`): static error; evaluation fails earlier with `ref: no column foo`, so no value ever reaches the condition.
- correlated predicates (inner known / outer unknown and vice versa), `@name` in computed columns and nested conditions, `prev(col)`, `t[pred]` over lists, `limit` count, `sort by` keys, member access, `$f` on a function, a value used as a function, user-fn case mismatch, grid cells shadowing a top-level `A1`, Markdown: a shared block's name read from an isolated one and vice versa (correctly unknown both ways), unicode names (`preço2`, column correct), CRLF.
- bare unit words (`km`, `USD`, `widget`, `pi`, `TRUE`, `today`) are unknown statically exactly as they are when evaluated.

**Performance (debug).** 300 `IF(false, $nosuchN, 1)` columns over a 1,000-column table: 0.09 s. 20,000 rows with `=price + i` cell formulas hiding a top-level `price`: 0.75 s (20,000 warnings, see N1). 20,000 values chaining `vN = v(N-1) where c499 > …` over a 500-column table, 10,000 static unknowns: 2.0 s. Nothing quadratic.

**Differential vs base.** `set --force`, `get`, `eval` unchanged. `calc` on `x = IF(false, nosuch, 1)` now exits 1 but still writes `# => 1` (deviation 1, as documented).

## Findings

### S1 — should-fix (design, needs the human): `shadowed-name` is noisy on ordinary models and often cannot be silenced
- **Where:** src/resolve.rs `hides`, `Shadow::text`; SPEC §9.5, warnings table; design §2.2; deviation 3.
- **Scenarios:**
  1. `price = 100`, `rate = 0.2`, `fn tax(price) = price * rate`, `fn net(amount, rate) = amount * (1 - rate)` → two warnings. The parameter is declared in the signature on the same line, so the reader can see it; every mainstream language resolves it the same way without warning (pylint's equivalent, `redefined-outer-name`, is one of its most-disabled checks). **The only way to silence it is renaming the parameter**: `$price` means the other thing, and `@` doesn't reach parameters. SPEC's own §9.5 example (`fn big(tab, n)`, commented "n is the parameter") now warns.
  2. `table items | name | price |`, `price = 3`, `big = items where price > $price` → warns on `price` even though the author has explicitly written `$price` for the top-level one. In a tested row **nothing silences it**: `@price` is a parse error there ("here, write `price`"), and that brings the warning back.
  3. `table orders | region | amount |` and `table region | code | vat |`: `eu = orders where region == "EU"` → "`region` here is a column of the row being tested, not the top-level `region`". A lookup table named after its key column is a normal relational layout; this can't be silenced either.
  4. The hint "write `$price` for the top-level `price`" on a warning that is almost always a false alarm invites agents, which act on `check` output, to "fix" it by adding `$`. That silently changes the result.
- Meanwhile the classic bug, a correlated condition missing `@` (`| customer | total = SUM((orders where customer == customer).amount) |`), is silent by design and gives 12 instead of 5 (see N3).
- **Recommendation:** narrow it, and make every remaining warning silenceable:
  - **drop "a parameter hides a top-level name"** (deviation 3). It is lexical, visible in the signature, and can only be silenced by renaming.
  - **keep "a column hides a parameter"**, the real trap in function bodies (`fn g(qty) = ROWS(items where qty > 1)`).
  - for a column hiding a top-level name: don't warn when the same formula writes `$name` (the author has shown they know). Either give tested rows a way to say "the column" or don't warn there. Otherwise every model with a `price` input and a `price` column carries warnings it can't remove.
  - update SPEC §9.5, the warnings table and design §2.2, and get the human's sign-off. This changes signed-off behaviour.

### S2 — should-fix: function-body dedup merges different warnings and drops the dangerous one
- **Where:** src/resolve.rs `warnings()`: the key is `(src, name, 0)` for bodies.
- **Scenario:** `qty = 3`, table `items` with column `qty`, `fn f(qty) = qty + ROWS(items where qty > 1)` → one warning, at 7:13: "`qty` here is a parameter, not the top-level `qty`". The second one, "`qty` here is a column of the row being tested, not the parameter `qty`" at 7:36 (the condition compares the column, not the argument), is swallowed. `fn g(qty) = ROWS(items where qty > 1)` alone does report it.
- **Fix:** include the kind (`found`/`param`, or at least `param`) in the key, so it is once per function, name and kind. Add a test with both kinds in one body.

### S3 — should-fix: the hint drops `@name`, which the design asked for and which is the way to keep the column
- **Where:** `Shadow::text`; deviation 3's second half.
- **Scenario:** `| total = price * qty | share = total / $total |` next to `total = SUM(items.total)` → warning on `total` with hint "write `$total` for the top-level `total`". Writing `@total / $total` silences it: `Node::At` doesn't call `hides`, and the reviewer confirmed this. The hint never says so. The deviation's reasoning ("`@name` never reaches a parameter or a top-level name") misreads the design: `@name` isn't offered to reach the hidden thing. It is how the author says "yes, the column", for `Found::Current` and `Found::Enclosing`.
- **Fix:** for `Current`/`Enclosing`, hint "write `@total` for this row's column, or `$total` for the top-level one". `Tested` has no such form (S1).

### N1 — nit: one warning per cell formula
- **Scenario:** 20,000 rows `| {i} | =price + {i} |` with a top-level `price` → 20,000 identical warnings (0.75 s; fine for speed, but buries anything else).
- **Fix:** for cell formulas, once per table, column and name (as is already done per function).

### N2 — nit: JSON `name` of a static-only error names a value that is fine
- **Scenario:** `x = IF(false, nosuch, 1)`. `check --json` gives `{"code":"unknown-name", …, "name":"x"}` with `ok:false`, while `get --json x` gives `1` with `ok:true` and `calc` writes `# => 1`. For evaluated errors `name` means "affected values"; here it means "the formula it is written in". SPEC (JSON section) doesn't define `name`.
- **Fix:** define `name` in SPEC as "the formulas where it is written or that read it", or keep static-only errors' formula out of `name` and put it in a separate field.

### N3 — nit (design follow-up): the missing-`@` correlated bug isn't caught
- **Scenario:** above in S1: `orders where customer == customer` inside `customers`' computed column. It is a tautology, gives 12 (all orders) and gets no diagnostic. A name compared with itself, where both sides resolve to the tested row's column while the current row has the same column, is a cheap, high-value warning. That is a better use of `shadowed-name` than parameters.

### N4 — nit: typos in column names in untaken branches still pass `check`
- **Scenario:** `x = IF(false, SUM(items.qtty), 1)`, `IF(false, ROWS(items sort by qtty), 1)` and `IF(false, ROWS(items select qtty), 1)` → `check` is ok. They are `ref` errors, not `unknown-name`, so this is outside the phase's remit. The pass now knows shapes (`Shape::Known`), so a static `ref` for `.col`/`sort by`/`select` on known shapes is a cheap follow-up.

### N5 — nit: import aliases
- **Scenario:** `import "other.vx" as a` then `y = IF(false, a.price, 1)` → a new static `unknown-name` for `a`, on top of the `import` error. That is acceptable while imports are unsupported, but `is_top` must learn aliases when imports land. Leave a TODO/test hook.

## Verdict

**CHANGES REQUESTED.** No false `unknown-name` was found, and the "agrees with evaluation" claim held against every construct tried. Performance is fine and order independence/tests are green. The changes are about `shadowed-name`: S2 is a plain bug; S1 and S3 need the human's call on the signed-off design.

## Resolution

- **S1:** the human approved the narrowing (sign-off in the phase file); implemented in
  `d600c35`. A parameter named like a top-level value is no warning (SPEC §9.5's
  `fn big(tab, n)` no longer warns); a column hiding a parameter still warns; a column
  hiding a top-level name is no warning in a formula that writes `$name`
  (`items where price > $price`). Tests: `a_function_body_warns_once_per_function_and_name`
  (incl. `fn tax(n)`), `a_function_body_warns_once_per_name_and_kind`,
  `a_formula_writing_dollar_name_is_no_warning_for_that_name`. SPEC §9.5 and the warnings
  table updated.
- **S2:** fixed in `b309f35`. Function-body warnings are deduplicated by function, name and
  kind (`ShadowKey::Body`). Test `a_function_body_warns_once_per_name_and_kind` uses the
  reviewer's `fn f(qty) = qty + … ROWS(items where qty > 1)`: both warnings, at 6:13 and
  6:42. SPEC warnings table: "once per name and kind".
- **S3:** fixed in `937fb36`. For a column of the current or an enclosing row, the hint is
  "write `@n` for this row's column / the enclosing row's column, or `$n` for the top-level
  `n`" (or "…, or rename the parameter"). A column of the tested row keeps "write `$n`…"
  (no `@` form; part of S1). The test also checks that following the hint silences the
  warning. SPEC warnings table updated.
- **N1:** fixed in `7fbf808`. A table column's warnings (its formula and the cell formulas
  in it) are reported once per name and kind, at the first place in file order, with every
  cell as `name` ("affects N cells"). The computed column's cells are those it computes,
  not cell formulas overriding it. 100,000 cell formulas `=price + i` (debug): one warning
  per column, 3.8 s. Test `a_warning_in_the_cells_of_one_column_is_reported_once`.
- **N2:** `17b3475`. SPEC §14.3 defines `name` for errors and warnings: the declarations
  whose formula contains the problem plus those that read it, not necessarily error values;
  `null` for a function body no value reads. §14.4: `calc` still writes results and exits 1
  when the only error is static (`x = IF(false, nosuch, 1)` gets `# => 1`).
- **N3:** approved with S1; implemented in `d600c35` under the same code
  (`shadowed-name`): a condition comparing a column of the row being tested with itself
  (`==`, `!=`, `<`, …) while an enclosing row (outer tested row or current row) has that
  column, hint "write `@customer` for the enclosing row's `customer`". Test
  `a_condition_comparing_a_column_with_itself_where_a_row_around_has_it_warns`
  (`orders where customer == customer` in a computed column of `customers`; no warning
  without an enclosing row or with `@customer`). Static only.
- **N4:** recorded for M3a in `plans/prototype-audit.md` (`2206702`).
- **N5:** recorded in the M7 roadmap item (`plans/roadmap-0.1.md`, `2206702`).

Gates (test, clippy, Windows clippy, fmt, `calc --check SPEC.md`) green at `2206702` and
at `d600c35` (`calc_keeps_acls_and_extended_attributes` failed once in a full run and
passed alone and on the re-run: environmental flake, unrelated).
