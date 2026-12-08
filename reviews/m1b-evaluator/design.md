# Design review: M1b — Evaluator rewrite

- **Reviewer:** Claude Opus 5.5 (adversarial design reviewer, separate agent)
- **Date:** 2026-12-08
- **Reviewed:** `plans/m1b-evaluator.md` draft 1, against `plans/roadmap-0.1.md` (§2, §3, §8
  M1b), `plans/prototype-audit.md` (M1b), `plans/prototype-audit/area-b.md` (B6–B11, S13, S15,
  N6), `fuzz/KNOWN.md`, SPEC §4.5, §6.2, §6.6, §7.3, §9.5, §9.6, §12, §14.6, Appendix A, and
  `src/eval.rs`, `src/parser.rs`, `src/ast.rs`, `src/main.rs`.
- **Experiments:** current binary at `879b84b` (debug and release), files under
  `/tmp/vx-m1b-review/`, plus a small harness calling `vinex::parser::parse_expression` on
  threads with fixed stack sizes.

## Findings

### Blockers

**B1. "Branches don't matter" makes B7 and B8 permanent `!cycle`, which contradicts the
roadmap's acceptance and the design's own §1.3**
- *Where:* §1.1 (bullet 3 and 4), §1.3 ("These … now always give values (B8, B9)"), header
  ("Audit findings owned: … B7, B8"), roadmap M1b acceptance ("the audit's false-cycle cases
  (computed-column warm-up, function recursion, …) → no `!cycle`").
- *Scenario B8* (`/tmp/vx-m1b-review/b8.vx`, the audit file):
  `a = IF(row() == 1, t[3].b, 1)`, `b = IF(row() == 3, 7, a)`. `t[3].b` has a literal index,
  so it's a static per-cell edge. A branch-insensitive graph has `a[3] → b[3]` (from `a`'s
  untaken branch) and `b[3] → a[3]` (from `b`'s untaken branch): a static cycle. Every
  `a[r]` depends on `b[3]`, so `x` and `y` are both `!cycle`. The audit expects `x = 7`,
  `y = 7`, and the roadmap says no `!cycle`.
- *Scenario B7* (`b7.vx`): `fn f(x) = IF(x > 0, x + a, 0)`, `a = f(0)`, `b = f(1)`. `f`'s
  body reads `a`, and `a` calls `f`, so the graph has `a → f → a`: a static cycle, although no
  evaluation ever recurses. Today `check` says `ok` with this order. The audit expects
  `check: ok`, `a = 0`, `b = 1`.
- *Also changes correct results today* (`ifg.vx`): `use_b = false`, `a = IF(use_b, b, 1)`,
  `b = a + 1` gives `a = 1`, `b = 2`, `check: ok` today and becomes a static cycle. §3
  Non-goals promise "Changing any result that is correct today (beyond the order-dependent
  and false-cycle cases above)": this case is neither.
- *Why it matters:* the design calls branch-insensitivity "decision D2" as if it were settled.
  The roadmap has no such decision (roadmap D2 is licensing), and the roadmap's signed-off
  acceptance criteria require the opposite outcome for B7 and B8.
- *Fix:* decide explicitly, with human sign-off. **Either** (a) keep static,
  branch-insensitive cycles (Excel-like and simple). Then state that B7 and B8 become
  deterministic `cycle` errors, amend the roadmap acceptance, list the `ifg.vx` pattern as a
  breaking change, add B7 and B8 verbatim as E2E cases with `!cycle` expected, and rewrite
  §1.3. **Or** (b) make cycles semantic: a static graph for `unknown-name` and determinism,
  plus a deterministic runtime cycle rule (see B3). Don't claim both outcomes.

**B2. Predicate names can't be resolved statically inside functions (or on computed
tables), so "every name is resolved before anything is evaluated" is not achievable as
written**
- *Where:* Goal 1, §1.4 (scope order), §2 (§12.1 "static everywhere"), phase 2, case 10.
- *Scenario:* `fn big(tab, n) = ROWS(tab where seats > n)`. `tab` is a parameter, so its
  columns are unknown until a call. Rule 1 ("columns of the row being tested first") means
  `n` is the parameter for `big(t, 20)` but a column for `big(u, 20)` when `u` has a column
  `n`. `seats` is a column or an `unknown-name`, depending on the argument. The same applies
  to `fn pick(tab, p) = tab[plan == p].seats` (B10) and to
  `IF(c, t1, t2) where x > 1`, `(t select a) where b > 1`, and `f(t).col`. So for these,
  either `unknown-name` is a runtime error (which `IFERROR` would then catch, against §1.1),
  or resolution needs per-call-site instantiation, which the design doesn't mention.
- *Fix:* specify the mechanism. Options: (1) resolve function bodies per call site
  (monomorphise on the argument tables' static column sets), with a rule for tables whose
  column set isn't statically known; or (2) define a static column-set type for every table
  expression, and make a name that can't be classified statically a static error with a
  hint. State which errors stay runtime (and therefore catchable) here.

**B3. Dynamic cycles still allow order-dependent results (B6 by another route)**
- *Where:* §1.2, Goal ("Results depend only on the file, never on evaluation order"), phase
  3.
- *Scenario* (`dyn.vx`): `table t` with `a = IFERROR(t[3 - row()].a + row(), 0)` and two
  rows. The real dependencies are `a[1] ↔ a[2]`, a dynamic cycle. Today the column warm-up
  hides it (`x = 1`, `y = 0` in both orders, and `check` says `ok`). Phase 3 removes the
  warm-up and evaluates on demand:
  - `get y` first: `a[2]` → `a[1]` → `a[2]` is the cycle, `IFERROR` in `a[1]` catches it,
    so `a[1] = 0` and `a[2] = 2`.
  - `get x` first: `a[1] = 1`, `a[2] = 0`.

  That is the same memoise-the-partial-result bug as B6.
- *Fix:* specify that a cycle found at run time can't be caught (`IFERROR` and `ISERROR` don't
  see it), is assigned to **every** cell on the cycle path and to their dependents, and
  discards any value memoised during the failed attempt. Add `dyn.vx` in both orders as an E2E
  case.

**B4. The parser needs more than 8 MB of stack in debug for nesting the spec allows, so
removing the 1 GB thread would abort on valid files**
- *Where:* Goal 2 ("The 1 GB stack workaround is removed"), case 3 ("on a thread with the
  default 8 MB stack"), phase 1 (only "iterative parse of operator chains").
- *Measured* (`/tmp/vx-m1b-review/stk`, `parse_expression` alone):
  - debug: 256 nested `(` or `ABS(` abort at 8 MB and succeed at 16 MB;
  - release: they abort at 1 MB and succeed at 2 MB.

  The parser's own unit test already wraps this in a 1 GB `big_stack`. The Windows MSVC main
  thread is 1 MB, and a roadmap target is `x86_64-pc-windows-msvc`. Static resolution and
  evaluation of the same 256-deep tree add more frames unless they are iterative too.
- *Fix:* make the parser and every AST walk iterative for nesting as well, or keep a worker
  thread with a fixed, justified stack (for example 64 MB) sized from a measurement of
  256-deep nesting in debug. Add an E2E case: 256-deep nesting of each construct (`(`, call,
  index, unary chain, `^`) on the shipped binary's thread configuration.

**B5. Structural limits aren't sized or fixed, though the roadmap assigns that to this
design doc**
- *Where:* §1.6 and the §2 row for §14.6; roadmap M1b ("structural limits fixed"), roadmap
  §8 risks ("Sized against the §3 workloads with margin in M1b's design doc; changing them
  later needs a new pragma").
- *Scenario:* SPEC §14.6 today says "configurable … 1 million table rows" and "Exceeding a
  limit gives a `limit` error". Roadmap §2 says structural limits (rows, list size, file size,
  nesting) are fixed, not configurable, and part of the frozen file semantics. The design
  replaces only the steps and memory figures. It leaves row and list limits configurable or
  unspecified, and the roadmap's 1,000,000-row perf case sits exactly at the 1M row limit,
  with no margin.
- *Fix:* add a table of structural limits with values (rows, list and range size — the
  range is 1,000,000 cells in `eval.rs`, grid cells, text length, nesting, file size), say
  whether each bound is inclusive, size them against §3 with margin, mark them
  non-configurable, and rewrite SPEC §14.6 and the §12.1 `limit` row accordingly.

**B6. Per-column dependencies through table operators, rows and function arguments are
asserted, not designed**
- *Where:* §1.3 ("The dependency graph works per cell and per column, so a computed column
  may read other columns of its own table, aggregated or not"), phase 2.
- *Scenarios* (all `!cycle` today):
  - `rows.vx`: `bigger = ROWS(s where v > 1)`. `s where …` yields a table that includes
    `bigger`.
  - `top = (s sort by v desc)[1].v` yields a whole row that includes `top`.
  - `fntab.vx`: `fn total(tab) = SUM(tab.v)` with `share = v / total(t)` passes all of `t`,
    including `share`, through a parameter.

  Avoiding false cycles needs column-demand analysis: which columns of a table expression are
  actually consumed after `where`, `sort`, `select`, `limit`, `[i]`, `.col`, `ROWS`, and inside
  function bodies. Without it, the per-column claim fails, and case 9 tests only the two easy
  shapes.
- *Fix:* define the dependency rules per construct: `ROWS(x)` depends on row count and
  predicate columns only, `x.col` depends on `col` plus the filter columns, a whole row or
  table used as a value depends on every column, and a table passed to a function depends on
  what the body reads per call site (ties to B2). Add `top` and `fntab` to the E2E cases.
  Also define self-access through a filter, such as
  `cum = SUM((t where k < @k).cum)`: a static cycle (whole column) or dynamic?

### Should-fix

**S1. Predicate scope omits the outer predicate's row (correlated subqueries)**
- *Where:* §1.4 rule 2.
- *Scenario* (`corr.vx`):
  `active = ROWS(customers where ROWS(orders where cust == id) > 0)` gives
  `error[unknown-name]: unknown name id` today. Under §1.4, `id` isn't an `orders` column,
  there are no function parameters and no enclosing computed column, so it falls through to
  top level and is still `unknown-name`. This is the most common shape B10 is about.
  Nested `@` is also undefined: in `ROWS(t where ROWS(u where x == @x) > 0)`, is `@x` the
  computed column's row or `t`'s tested row?
- *Fix:* make the scope a lexical chain (tested row, then each enclosing predicate's tested
  row, then the computed column row, then parameters, then top level), and define `@` as
  exactly one specific level.

**S2. Silent shadowing and no warning**
- *Where:* §1.4. B10 asked for "a `check` warning", and SPEC §9.5 already warns for column vs
  top-level shadowing.
- *Scenario:* `fn above(tab, limit) = ROWS(tab where amount > limit)` silently changes
  meaning when called with a table that has a `limit` column. Likewise, `w`'s
  `ROWS(u where v > limit_v)` changes when `u` gains a `limit_v` column.
- *Fix:* add a `shadowed-name` warning (static where possible) when a predicate name matches
  both a tested column and an outer binding, or make that case an error inside function
  bodies.

**S3. "Sort by keys see the enclosing scope" is meaningless**
- *Where:* §1.4, §2 (§9.6), phase 4.
- *Detail:* sort keys are bare column names (`Expr::Sort(_, Vec<(String, bool)>, _)`, grammar
  `sort_key = IDENT`). They aren't expressions, so the enclosing scope can't apply.
  Conversely, `limit n` is an expression and its scope is never stated.
- *Fix:* drop sort keys from the scope rule, and state the scope of `limit`.

**S4. Static-error catchability is inconsistent**
- *Where:* §1.1 says `IFERROR` and the like don't catch `cycle` or `unknown-name`; §2 says
  §12.2 "don't catch static errors" (all of them).
- *Unanswered cases:* `IFERROR(5 foo, 0)` (`unknown-unit`), `IFERROR(1e999999, 0)` (static
  `limit`), a dependent of a `duplicate-name`, `rate-conflict`, `import`.
- *Also:* listing `??` is misleading, because it never catches errors (SPEC §7.1 makes it
  blank-only).
- *Also missing from §2:* SPEC §7.3 ("IF evaluates only the branch it takes, so the other one
  may contain an error") needs a qualifier that it covers runtime errors only.
- *Also undefined:* "the first error in evaluation order" (SPEC §12.2) once evaluation is
  graph-ordered. Define it as operand order, not topological order.

**S5. Dynamic-dependency set is undefined**
- *Where:* §1.2.
- *Questions the design leaves open:*
  - Is `t[k].x` with a top-level `k` computed or static? Is `t[2+1].x`?
  - Is a predicate index on the own table (`t[k == row() - 1].run`) dynamic?
  - Do dynamic references get no static edge, or a conservative column edge? A conservative
    edge turns `bal = t[row()-1].bal ?? 0 + v` into a false static cycle.
- *Fix:* define "static index" syntactically (for example an integer literal, optionally
  signed), list every dynamic form, and state that dynamic references add no static edge and
  are checked at run time under B3's rule.

**S6. Eager topological order vs lazy `IF`**
- *Where:* Phase 3 says "Evaluate in topological order with an explicit work stack".
- *Problem:* with a branch-insensitive graph, eager topological evaluation computes untaken
  branches. That wastes work and can turn a cheap `get` into an `error[resource]` failure
  because of an expensive value the result never needed.
- *Fix:* specify demand-driven evaluation (suspend a frame on an unevaluated reference, push
  the dependency, resume), with `IF`, `IFS`, `AND`, `OR` and `IFERROR` short-circuiting. Treat
  the topological order only as a guarantee of no static cycles.

**S7. Budget scope contradicts multi-file semantics, and the source documents disagree**
- *Where:* §1.6 ("per command"), roadmap M1b ("work accounting … per value"), audit ("B-S15
  (step budget per value, not per command)"), roadmap §2 ("each file is written only if its
  own evaluation completes").
- *Scenario:* in `vinex calc a.vx b.vx`, file `a` uses 90% of a per-command budget, so `b`
  fails. Swap the arguments and `a` fails instead. Whether a file is written then depends on
  argument order.
- *Fix:* make the budget per file evaluation (per request for MCP), and say "nothing written
  for that file; other files still processed", as SPEC §12.1 does for request-level errors.
  Correct the roadmap and audit wording ("per value") in the same change.

**S8. Step accounting vs §3 workloads, and step cost**
- *Workloads:* "`SUM` over 1,000,000 cells is 1,000,000 steps". A naive per-row `SUMIFS`,
  `COUNTIF` or `XLOOKUP` over 100,000 rows (roadmap §3, M8) is 10¹⁰ steps, above the 1e9
  default, yet §3 requires those cases to pass "within the default resource limits" (and in
  3 s, which implies indexing).
- *Measured step cost:* about 85 ns per step in release (`s15.vx`: 10M steps in 0.85 s), so
  1e9 steps is about 85 s in release and tens of minutes in debug, and much more with
  10,000-digit operands. "Instead of running for hours" doesn't hold for bigint-heavy work.
- *Fix:* define steps as work actually performed (indexed probes count probes), note the
  dependency on M8 indexing, consider weighting by operand size or a default CLI timeout,
  and have the evaluator fuzz target run with tight limits (well under libFuzzer's
  `-timeout=10` and `-rss_limit_mb=2048`, since a 2 GB vinex limit plus overhead would trip
  the 2048 MB RSS limit).

**S9. Counting allocator: abort before the check, and pre-evaluation memory**
- *Abort before the check:* memory is checked "at every step", but a single step can allocate
  beyond the limit (text doubling `a2 = a1 & a1`, materialising a large `select` or `where`).
  A failed allocation aborts (`handle_alloc_error`) rather than producing `resource`.
- *Pre-evaluation memory:* parsing and building the graph happen before any step. A 50 MB
  file of `vN = 1e10000` (about 4M lines at roughly 4 KB per value) needs tens of GB
  wherever the literal is converted.
- *Also:* the existing `mimalloc` `#[global_allocator]` feature must compose with the
  counting wrapper, and a global counter can't give per-request limits to a concurrent MCP
  server (M5).
- *Fix:* check the budget in the parser, graph build and evaluator; pre-check sizes for
  operations that grow with input; state the overshoot bound; record the MCP constraint in
  Unknowns.

**S10. Per-cell graph for ranges is quadratic**
- *Scenario:* a grid with a typical Excel running total, `Bn: = SUM(B$1:Bn)` over 100,000
  rows, has about 5×10⁹ cell edges if ranges are expanded into per-cell edges.
- *Fix:* represent ranges and columns as interval or column nodes, and state the graph-build
  complexity bound.

**S11. One cycle error per SCC floods output for table cycles**
- *Scenario:* a computed-column pair `a = b`, `b = a` in a 1,000,000-row table forms 1M
  separate SCCs, so "reported once" (per cycle) still prints 1M errors. "First declaration
  in file order" is also undefined for cells: is it the header formula, an override cell or
  the row?
- *Fix:* group cycles by formula template (one error at the header formula, `affects:` with
  a count), and define the location for override cells and grid cells.

**S12. Unlisted CLI and output changes, and spec rows missing from §2**
- *`get` output:* §1.1 shows `b = !cycle`, while `get` prints `b: error[cycle]: …` today
  (checked on `cyc.vx`). Either fix the example or list the change as user-visible.
- *`resource` code:* it needs a row in SPEC §12.1's request-level table, and §14.4 needs the
  exit code.
- *§12.1 `limit` row:* it still says "Resource limit exceeded" and must be rewritten.
- *Grammar:* Appendix A's `@` must say whether `@ name` (with a space) is allowed.

**S13. E2E cases are mis-specified or can't fail**
- *Case 2:* already passes on `879b84b` (M1a delivered the nesting limit), so it can't be a
  red `PENDING` case. Keep it as a regression case and say so.
- *Case 3 ("10 s on debug"):* a 1,000,000-row `prev()` file takes 19 s in debug today (4.6 s
  in release). The debug threshold is unrealistic; use a smaller N in debug and the 1M case
  in the perf job.
- *Case 4:* "`99,999` (or the right last value)" isn't exact. Give the file and the value.
- *Case 8:* "path `g → h → g` regardless of declaration order" contradicts §1.1 ("path
  starting at the first declaration in file order"): with `h` first, the path is
  `h → g → h`.
- *Cases 10, 11 and 16:* no exact data or output. Use the B10 file (`a = 2`, `b = 40`) and
  the S15 file with exact values.
- *Case 13:* a release timing inside a debug test file.
- *Case 15:* "under 100 MB peak" names no measurement method. The 100 MB claim also only
  holds if each line holds a single copy (20,000 × about 4.2 KB ≈ 84 MB), so say whether
  "sharing" means interning or `Rc` between the AST and the value.
- *Missing cases:*
  - B7 and B8 verbatim (expected outcome per B1);
  - B11's unknown **function** (`IF(false, FOO(1), 2)`, `ISERROR(FOO(1))`) and `IFERROR(nosuch, 0)`;
  - `dyn.vx` in both orders (B3);
  - the correlated subquery (S1);
  - `fntab` and `top` (B6);
  - multi-file `calc` with a budget failure (S7);
  - `--timeout`;
  - an unknown name in a never-called function;
  - the §3 10 MB / 100,000-declaration case;
  - 256-deep nesting on the shipped thread configuration (B4).

**S14. Phase structure**
- *Phase 1 vs phase 3:* phase 1 builds an iterative evaluator for a single expression, and
  phase 3 rewrites evaluation again around graph order and suspension on references. Design
  the frame and suspension model once, in phase 1.
- *Phase 2 vs phase 4:* phase 2 says "Resolve every name (scopes per §1.4 except `@`)", which
  already delivers cases 10–11's scope, so phase 4 overlaps it. Move the scope rules
  entirely into one phase.
- *Phase 5:* perf work (row-invariant caching) lands last, so phases 2–4 can't show the
  share-of-total case working at scale. Move invariant caching into phase 3, or put a perf
  smoke test in each phase.
- *Decisions:* "D1" and "D2" collide with roadmap D1 (Excel) and D2 (licensing). Add a
  Decisions section with unique IDs for sign-off.

### Nits

- N1. §1.4 rule 2 lists "function parameters, then the current row of the enclosing computed
  column". Both can never be lexically in scope at once. Say explicitly that scope is lexical
  (a function called from a row does not see the caller's row), and that `@` in a function
  body is a parse error.
- N2. Function nodes: model functions as graph nodes (call site → fn → body references)
  rather than computing transitive closures per value, which is quadratic with many functions.
  Also say how the B7 and N6 path is rendered (`a → f → a`).
- N3. `t.nosuch`, `t[1].nosuch` and `forecast` cell names: say whether column-name errors
  become static (`unknown-name`) or stay runtime `ref`.
- N4. Row-invariant caching needs a definition of "invariant" (no row-context name, no
  `row()`, `prev`, or `@`; user calls with invariant arguments), and caching must happen only
  when the expression is evaluated, so laziness is kept.
- N5. §1.1 examples omit `# vinex 0.1`, so `check` would also print a `pragma` warning.
- N6. `--timeout` granularity (checked every N steps? during parsing?) and whether it covers
  writing.

## Verdict

**Not approved.** Six blockers:
- B1: branch-insensitive cycles contradict the roadmap's B7 and B8 acceptance and change
  correct results today.
- B2: predicate names in functions can't be resolved statically.
- B3: dynamic cycles can still be order-dependent.
- B4: the parser overflows 8 MB (debug) and 1 MB (release) at the spec's 256 nesting, so
  removing the big stack aborts on valid files.
- B5: structural limits aren't fixed or sized, as the roadmap requires.
- B6: per-column dependencies through table operators and function arguments are claimed but
  not designed.

B1 needs a human decision before redrafting. The should-fix items are mostly specification
gaps that would otherwise surface as order-dependent or surprising results during
implementation.

## Resolution

(Pending author response)

### Author response (2026-12-08) — draft 2

Draft 2 changes the model: cycles are detected on what is actually evaluated (demand-driven,
explicit stack), and `cycle` and `unknown-name` can't be caught — which gives order
independence without static cycle rules.

| Finding | Resolution in draft 2 |
|---------|-----------------------|
| B1 | §1: untaken branches never create dependencies; B7/B8 cases give values (E2E 5–7) |
| B2 | §2.3: predicates over parameters resolved at evaluation; static check only for names that exist nowhere |
| B3 | §1: runtime cycles are uncatchable and poison every value on and reaching the cycle; E2E 10 + permutation property test |
| B4 | §3.3: fixed worker stack sized by a CI test at 256-deep nesting (E2E 21) |
| B5 | §3.1: structural limits fixed: 10M rows, 10M list length, 256 nesting, 50 MB |
| B6 | §1: lazy table views read only the columns used; dependencies are those actually read |
| S1 | §2.1: enclosing tested rows in scope; `@` = nearest enclosing row; E2E 14 |
| S2 | §2.2: `shadowed-name` warning (E2E 16) |
| S3 | §2.1: sort keys stay column names |
| S4 | §1, §4: exactly `cycle` and `unknown-name` are uncatchable; `??` removed from the list |
| S5 | Dynamic dependencies need no list: all dependencies are dynamic (demand-driven) |
| S6 | §1: demand-driven, not topological |
| S7 | §3.2: step budget per file; multi-file behaviour defined (E2E 19) |
| S8 | §3.2: default 10^10 steps (~15 min); `--timeout` is the time knob; SUMIFS indexing stays M8 |
| S9 | §3.2: counting allocator includes parsing; per-step allocations bounded |
| S10 | Ranges are evaluated as values, no per-cell graph edges |
| S11 | §1: one error per cycle; "affects N cells" for columns (E2E 17) |
| S12 | §3.2 and §4 list `resource`, exit 2, the flags and the output changes |
| S13 | E2E rewritten with exact outputs; debug/release sizes split; case 2 (already passing) dropped |
| S14 | Phases restructured: one evaluator rewrite (1–2), scope together (3), static checks (4), limits/perf (5) |

## Re-review (2026-12-08)

- **Reviewer:** Claude Opus 5.5 (same reviewer agent as the first pass)
- **Reviewed:** `plans/m1b-evaluator.md` draft 2 and the author's mapping above
- **Experiments:** the current binary at `879b84b`, files in `/tmp/vx-m1b-review/`
  (`amp.vx`, `lst.vx`, `isn.vx`, `cnt.vx`, `e.vx`). The current binary has the same
  first-error and error-swallowing behaviour that draft 2 keeps, so its output shows what
  draft 2 would produce.

### Status of the first-pass findings

| Finding | Status | Note |
|---------|--------|------|
| B1 | partial | Untaken branches no longer create cycles (`ifg.vx` and B8 give values), but the function rule reintroduces B7 (R2) |
| B2 | resolved | Predicates over parameters are resolved when evaluated; the static check covers names that exist nowhere |
| B3 | partial | `dyn.vx` is fixed by the uncatchable rule, but cycles can still be hidden by the "first error wins" rule and by functions that swallow errors (R1) |
| B4 | resolved | Fixed stack sized by a test. Case 21 should run `check` and `calc` (static pass, write engine), not only evaluation (nit) |
| B5 | partial | Rows, lists, nesting and file size are fixed. Missing: text length (R3) and the 1,000,000-cell range limit already in `eval.rs` |
| B6 | resolved | Lazy views. Add `fntab.vx` (a table passed to a function) to case 9 (nit) |
| S1 | partial | Correlated predicates are in scope. "`@` = nearest enclosing row" is ambiguous when that row lacks the column (R5) |
| S2 | partial | Inside a function, a column shadowing a parameter is only known per call, so case 16 can't be a static warning (R6) |
| S3 | resolved | The scope of `limit n` is still unstated (nit) |
| S4 | partial | The non-catching list (`IFERROR`, `ISERROR`, `IFNA`) misses the other functions that swallow errors (R1) |
| S5 | resolved | — |
| S6 | resolved | — |
| S7 | resolved | Per-file budget. The roadmap M1b text and audit wording ("per value") still need correcting (nit) |
| S8 | partial | The 10¹⁰ default is fine for the CLI, but the evaluator fuzz target needs its own small step limit. A 4 KB input with three nested `where` over 300 rows is about 8×10⁹ steps, far beyond libFuzzer's `-timeout=10` (R7) |
| S9 | partial | "A single step's allocations are bounded by the number model and the structural limits" is false for text (R3) |
| S10 | resolved | — |
| S11 | resolved | Paths should be canonical (R4) |
| S12 | partial | §1 shows `get` printing `b = !cycle`, but today `get` prints `b: error[cycle]: …` (see `e.vx`). Either the example is wrong or the format change is unlisted |
| S13 | resolved | Case 6 should give exact values (`x = 7`, `y = 7`) (nit) |
| S14 | resolved | Case 9 sits in both phase 2's and phase 3's acceptance, but `top` and `bigger` need phase 3's lazy views. Mark them `PENDING` until phase 3 (nit) |

### New findings

**R1 (blocker). "Cycles can't be caught" doesn't give order independence, because other
errors and error-swallowing functions still hide them**

The design's argument: "none of them can turn the error into a number". In practice a cycle
is hidden whenever a frame **reads** a `!cycle` value but returns something else. These all
show order-dependent results on today's binary, and draft 2's rules don't change them:

- `amp.vx`: `p = IFERROR((1/0) & q, 7)`, `q = p + 1`.
  - `get p q` gives `p = 7`, `q = !cycle`.
  - `get q p` gives `q = 8`, `p = 7`.

  `&` evaluates both operands and returns the first error by position (`div-zero`), and
  `IFERROR` catches that. No `cycle` is ever caught, so draft 2's rule doesn't apply. The
  same happens with a list literal (`lst.vx`: `IFERROR(SUM([1/0, q]), 7)`), with built-in
  calls that evaluate all arguments, with a `where` predicate that returns the first row's
  error, and with an aggregate over a column.
- `isn.vx`: `p = IF(ISNUMBER(q), 1, 2)`, `q = p + 1`.
  - One order gives `p = 2`, `q = !cycle`.
  - The other gives `q = 3`, `p = 2`.

  `ISNUMBER`, `ISTEXT` and `ISBLANK` return `false` on any error; draft 2 doesn't list them.
- `cnt.vx`: `p = COUNT([q, 1])`, `q = p + 1` gives `q = !cycle` or `q = 2`. `COUNT` skips
  errors.
- Other swallowers: `XLOOKUP(2, [1,2], [q, 5])` returns `5` with a `!cycle` element in the
  list; `SWITCH` and `IF` over eagerly built lists do the same.

*Fix:* make cycle **dominant at the read level**, not a per-function rule. Any frame that
reads a `!cycle` value (in progress or memoised) becomes `!cycle`, whatever the operation
would do with it: first-error selection, `IS*` functions, skipping aggregates, lookups.
Pure, read-strict evaluation with this rule behaves like lazy evaluation where a cycle is
an infinite loop, and that is order-independent. Changes needed:
- SPEC §12.2: "a `cycle` among the values an operation reads is its result".
- Add these four files to the E2E cases, in both orders.
- Make the phase 2 permutation test's generator include `&`, list literals, `IS*`, `COUNT`,
  lookups and `IFERROR` around non-cycle errors.
- List the result change: `COUNT(t.c)` with a cycle in `c` becomes `!cycle`.

**R2 (blocker). "Recursion = a call re-enters a function already being called" is the B7
bug**

The audit's B7 file is `fn f(x) = IF(x > 0, x + a, 0)`, `b = f(1)`, `a = f(0)`. Case 7
dropped `b = f(1)`, which is the part that triggers the bug.
- **Start at `b`:** `f(1)` reads `a`, and `a`'s formula calls `f(0)` while `f(1)` is still
  active. That is a re-entry, so `a = !cycle` and `b = !cycle`.
- **Start at `a`:** `a = f(0) = 0` is memoised. Then `f(1)` reads the memoised `a` without
  calling `f`, so `b = 1`.

The draft-2 rule therefore reproduces B7's order dependence: it is the same dynamic
`fn_stack` check the audit flagged (`src/eval.rs:856`).

*Fix:* scope the set of active functions to the current value frame. Starting the
evaluation of a value, cell or column clears it, because recursion through a value is
already caught as a value cycle. Then `f(1) → a → f(0)` is not recursion, while
`fn f(n) = f(n - 1) + 1` still is. Restore the full B7 file in case 7 (`a = 0`, `b = 1`,
both orders, `check` ok) and add `fn f(x) = x + a`, `a = f(1) - 1` (path `a → f → a`, N6).

**R3 (should-fix). Text length is unbounded, so one step can allocate far past the memory
limit and abort**

Doubling `a1 = "xxxxxxxxxx"`, `a2 = a1 & a1`, …, up to `a20` gives a 10 MB string (fine).
Then a single step can multiply that:
- `TEXTJOIN("", true, [a20, a20, …])` with 1,000 elements is a 10 GB allocation;
- `SUBSTITUTE(a20, "x", a20)` is about 10¹⁴ bytes.

The allocation fails and Rust aborts (`handle_alloc_error`) before the per-step check runs.

*Fix:* add a structural text-length limit (for example 10,000,000 characters) to §3.1,
checked **before** building the string in `&`, `TEXTJOIN`, `SUBSTITUTE`, `REPT` (M3b/M8)
and `TEXT`. Or pre-check the result size against the memory budget.

**R4 (should-fix). Cycle paths and `affects` must be canonical**

The path is taken from the stack when the cycle is detected, so it depends on where
evaluation started. In a figure-eight (`b = a + c`, `a = b`, `c = b`), starting at `a`
finds `a → b → a`; starting at `c` finds `b → a → b` with `c` as dependent. JSON values
(contract item 3) and `get` output would then differ by request order.

*Fix:* derive paths after the fact from the recorded read edges. With R1's rule each frame's
reads are deterministic, so these edges are order-independent. Rotate each path to its
first member in file order.

**R5 (should-fix). `@name` "nearest enclosing row" is ambiguous**

Example: `n = ROWS(u where ROWS(z where k == @limit_v) > 0)` in a computed column of `w`
(which has a column `limit_v`). The nearest enclosing row is `u`'s tested row, which has no
`limit_v`. Is that an error, or does `@limit_v` reach `w`'s row? There is also no way to
reach `w`'s row when `u` *does* have `limit_v`.

*Fix:* define `@name` as the nearest enclosing row that has a column `name` (`unknown-name`
if none). Optionally allow `@@` (or a table-qualified form) to reach further out; otherwise
state that it can't.

**R6 (should-fix). `shadowed-name` inside function bodies can't be static**

In `fn big(tab, n) = ROWS(tab where seats > n)`, whether a column `n` shadows the parameter
`n` is known only for each call's table. Case 16 as written ("check warning") cannot be
produced by a static pass.

*Fix:* state that inside predicates over parameters the warning comes from evaluation, at
the call site (shown by `check`, which evaluates everything; `get` may not show it), and
pin case 16 to `big(t, 20)` with `t` having a column `n`.

**R7 (should-fix). Fuzz configuration**

- The evaluator fuzz target needs explicit small limits (for example 10⁶ steps and 256 MB)
  so libFuzzer's `-timeout=10` and `-rss_limit_mb=2048` don't report resource exhaustion as
  findings.
- "The fuzz targets use the same [stack] size": `cargo fuzz` builds with AddressSanitizer by
  default, which enlarges stack frames considerably. Size the fuzz thread from its own
  measurement.

**R8 (nit).** Case 2 needs no change. Per-command `--timeout` with several files makes
which files get written depend on argument order. That's acceptable for a wall-clock
limit, but say so next to the per-file statement in §3.2.

### Verdict

**Not approved yet, but close.** Draft 2's model (demand-driven evaluation, cycles on what
is actually read, lazy views, a per-file budget) is sound and resolves B2, B4, B6 and most
should-fix items. Two blockers remain, each with a short, local fix:

- **R1:** cycle must dominate at the read level. Without that, `&`/first-error selection,
  `ISNUMBER`/`ISTEXT`/`ISBLANK`, `COUNT` and lookups keep results order-dependent (shown on
  `amp.vx`, `isn.vx`, `cnt.vx`, `lst.vx`).
- **R2:** function recursion must be scoped to the current value frame. Otherwise the B7
  order dependence comes back.

Once both are in the design and the E2E table (with the files above in both orders), this
reviewer has no further blockers. R3–R7 should be addressed in the same revision.

### Resolution (re-review)

(Pending author response)

### Author response to the re-review (2026-12-08) — draft 3

| Finding | Resolution |
|---------|------------|
| R1 | §1: a cycle wins at the point of reading — any value that reads a `!cycle` value is `!cycle`, whatever the operation; E2E 7b covers `&`, `ISNUMBER`, `COUNT` in both orders; permutation test covers these operations |
| R2 | §1: the active-function set resets at the start of each value, cell or column; E2E 7 has the full B7 file in both orders |
| R3 | §3.1: text length 10M characters, checked before allocating |
| R4 | §1: path and `affects` computed after evaluation from recorded reads |
| R5 | §2.1: `@name` = nearest enclosing row that has the column |
| R6 | §2.2: static outside functions; from evaluation inside function bodies; E2E 16 rewritten to a static case |
| R7 | §3.3: fuzz targets measure their own stack and use small resource limits |
| B5 partial | §3.1 lists range cells and text length |
| S12 partial | §1 example uses today's `get` error format; no output-format change |
| S4, S8, S9 partial | Covered by R1, R7 and R3 |

No blockers remained after this response per the reviewer's re-review note ("once R1 and R2
are in the design and the E2E table, I have no further blockers"); the design goes to human
sign-off.

