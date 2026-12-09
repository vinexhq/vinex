# M1b — Evaluator rewrite

- **Status:** signed off 2026-12-08 (draft 3, after two adversarial review rounds in
  `reviews/m1b-evaluator/design.md`), with decisions D1 (`@name`), uncatchable `cycle` and
  `unknown-name`, and the limits in §3
- **Date:** 2026-12-08
- **Roadmap:** `plans/roadmap-0.1.md`, milestone M1b
- **Audit findings owned:** B6, B7, B8, B9, B10, B11, B-S13, B-S15, B-N6, and the memory
  amplification of max-range literals (`plans/prototype-audit.md`, M1b section)
- **Known fuzz finding owned:** long operator chains overflow the stack (`fuzz/KNOWN.md`)

## Goal

1. **Same result in any order.** A file's values never depend on which value is evaluated
   first or which names a command asks for.
2. **No stack exhaustion.** Long dependency chains (a 1,000,000-row running balance) and long
   expressions (`1+1+…` with a million terms) work. The 1 GB stack thread is replaced by a
   fixed, measured stack sized for the 256-level nesting limit.
3. **Names checked up front.** Misspelled names are found by `check` without evaluating,
   wherever they can be resolved statically.
4. **Bounded and fast.** Structural limits fixed; resource limits fail the command cleanly;
   the roadmap §3 performance ceilings enforced in CI.

## 1. How evaluation works after M1b

**Demand-driven, iterative, memoised.** A value is evaluated when something needs it, and
only the parts actually needed are evaluated (an `IF` evaluates its taken branch; a table
operator reads only the columns it uses). Evaluation uses an explicit work stack, never the
Rust call stack, for both expressions and dependencies. Every value, cell and column is
memoised.

**Cycles are detected on what is actually evaluated.** A cycle is a value that, while being
evaluated, needs itself. Dependencies in branches that aren't taken don't count, so
`a = IF(use_b, b, 1)` with `b = a + 1` and `use_b = false` gives `a = 1`, `b = 2`, as today.

**A cycle wins at the point of reading.** If evaluating a value **reads** a value that is
`!cycle` (or is still being evaluated, which is how a cycle is found), the reading value is
`!cycle` too — whatever the operation does with what it read. `IFERROR`, `ISERROR`, `IFNA`,
`ISNUMBER`, `COUNT`, `&` reporting an earlier error, `XLOOKUP` skipping a list element: none
of them can turn a cycle into something else. The same rule applies to `unknown-name`
(§2.3). What makes results order-independent is that a value reading a value still being
evaluated stops there (its evaluation is aborted and it becomes part of the cycle), so the
reads each value makes never depend on where evaluation started (B6, B9); the "wins at the
point of reading" rule is the specified result for everything that reads a cycle, and it
is what keeps `IFERROR` from hiding one.

**Function recursion is detected per value.** The set of functions being called is reset
whenever evaluation of a value, cell or column starts; a call that re-enters a function
already being called **within that evaluation** is a cycle. A function called again while
evaluating a different value it reads is not recursion (B7).

```vinex skip
a = IFERROR(b, 0)
b = a + 1
```

```console
$ vinex get cycle.vx b a      # same in any order
b: error[cycle]: circular dependency: a → b → a
  --> line 1:5
  | a = IFERROR(b, 0)
a: error[cycle]: circular dependency: a → b → a
  --> line 1:5
  | a = IFERROR(b, 0)
$ vinex check cycle.vx
cycle.vx:1:5: error[cycle]: circular dependency: a → b → a
 1 | a = IFERROR(b, 0)
   |     ^^^^^^^^^^^^^
  affects: a, b
```

- **One error per cycle.** `check` reports each cycle once: at its first member in file
  order, with the path starting there. The path and the `affects` list are computed after
  evaluation from the reads that were recorded (the cycle's strongly connected component),
  so they don't depend on where evaluation started. For a cycle inside a computed column, the error is
  reported once per formula with "affects N cells" (not once per row).
- **Function recursion** follows the per-value rule above (B7: `fn f(x) = IF(x > 0, x + a,
  0)` with `a = f(0)` and `b = f(1)` gives values). The message gives the call path (B-N6).
- **No false cycles** (B8, B9): dependencies are per cell and per column, and they are the
  ones actually read. Examples that now give values in any order:

```vinex skip
table t
| a | run = prev(run) ?? 0 + a | share = a / SUM(t.a) | top = (t sort by a desc)[1].a |
| - | ------------------------ | -------------------- | ----------------------------- |
| 1 |                          |                      |                               |
| 2 |                          |                      |                               |

table s
| v | bigger = ROWS(s where v > 1) |
| - | ---------------------------- |
| 1 |                              |
| 2 |                              |
```

`ROWS(s where v > 1)` reads column `v` only; `t sort by a desc` reads column `a` and the
indexed row reads `a` only. A table value is a lazy view: rows and columns are evaluated
when read.

## 2. Names and scope

### 2.1 Resolution order

In a formula, a bare name resolves to the first of:

1. **in a predicate** (`where`, `t[pred]`): a column of the row being tested;
2. a column of each enclosing tested row, innermost first (correlated predicates);
3. a column of the current row, when the formula is a computed column or a cell formula;
4. a function parameter;
5. a top-level name.

`$name` skips straight to 5. **`@name` skips level 1**: it means `name` in the nearest
enclosing row that has a column `name` — an outer tested row, or the current row of the
computed column (decision D1). `@name` with no enclosing row is a `parse` error; with
enclosing rows but none having `name`, an `unknown-name` error.

```vinex skip
n = 1000
fn big(tab, n) = ROWS(tab where seats > n)   # n is the parameter
x = big(customers, 20)

table orders
| customer | amount | customer_total = SUM((orders where customer == @customer).amount) |

active = customers where ROWS(orders where customer == id) > 0   # id: the outer row
```

`sort by` keys are column names of the sorted table, as today.

### 2.2 Shadowing warning

`check` warns `shadowed-name` when a name at one level hides the same name at a later
level that the formula could plausibly mean: a column hiding a function parameter or a
top-level value, or a parameter hiding a top-level value. The hint suggests `@name` or
`$name`. Outside function bodies the warning is static. Inside a function body, a predicate
over a parameter is only known when the function is called, so the warning comes from
evaluation (once per function and name, deduplicated).

### 2.3 Static name checks

Before evaluating, `check` resolves every name it can:
- everything outside predicates;
- predicates over a declared table (`customers where seats > 20`): its columns are known.

Inside a function body, a predicate over a parameter (`tab where seats > n`) can't be
resolved statically. There, a name is a static `unknown-name` only if it is no parameter, no
top-level name and no column of **any** declared table; otherwise it is checked when
evaluated. Either way, `unknown-name` can't be caught by `IFERROR`, so a typo in a branch
that isn't taken today is still reported by `check` (B11), and a runtime one can't be
silenced.

## 3. Limits

### 3.1 Structural limits (fixed; part of file semantics)

| Limit | Value |
|-------|------:|
| File size (M1a) | 50 MB |
| Nesting depth (M1a) | 256 |
| Table rows | 10,000,000 |
| List length | 10,000,000 |
| Range cells (grids) | 1,000,000 (already enforced) |
| Text length | 10,000,000 characters, checked **before** building the text |

Exceeding one is a `limit` error value. They are not configurable (SPEC §14.6 changes).

### 3.2 Resource limits (never change a result)

| Limit | Default | Flag |
|-------|--------:|------|
| Evaluation steps, per file | 10,000,000,000 | `--max-steps N` |
| Memory | 2 GB | `--max-memory 512M` |
| Wall-clock, per command | none | `--timeout 30s` |

- Exceeding one: exit 2, `error[resource]` naming the limit and the file, and that file is
  not written. With several files, the others are still processed and written (the budget
  is per file, so argument order never matters).
- Steps count work inside aggregates, ranges and table operators. One step costs about
  85 ns in release, so the default is roughly 15 minutes of work: it stops runaway formulas,
  not real models. `--timeout` is the usual way to bound time.
- Memory is measured by a counting allocator (bytes in use, including parsing), checked at
  every step. A single step's allocations are bounded by the number model (M1a) and the
  structural limits (including text length, checked before allocating), so the check
  happens before memory can run away.
- Large numbers are shared, not copied: the 20,000-line `1e10000` file (237 MB today) must
  stay under 100 MB.
- MCP (M5) passes its own limits per request.

### 3.3 Stack

Evaluation and parsing of operator chains are iterative. Parsing still recurses on nesting,
which the 256 limit bounds. The CLI runs on a worker thread with a fixed stack sized by a
test: the deepest allowed nesting, in a debug build, on every CI OS, with a 2× margin
(expected 16–64 MB). The fuzz targets measure their own size, since sanitizer builds use
larger stack frames, and run with small resource limits (e.g. `--max-steps 10000000`,
`--max-memory 256M`).

## 4. Spec changes

| Section | Change |
|---------|--------|
| §6.6 | Demand-driven evaluation; cycles are what's actually evaluated; per-cell, per-column dependencies; table values are lazy views; one error per cycle, "affects N cells" for columns; function recursion is a cycle when a call re-enters. |
| §7.3 | Untaken branches are never evaluated and never create dependencies (already true; now stated with cycles). |
| §9.5 | Resolution order (§2.1), `@name`, `shadowed-name` warning. |
| §9.6 | Correlated predicates. |
| §12.1 | `cycle` and `unknown-name` win at the point of reading; new `resource` code (exit 2); `shadowed-name` in the warnings table. |
| §12.2 | A value that reads a `cycle` or `unknown-name` error is that error, whatever function reads it (`IFERROR`, `IS…`, `COUNT`, `&`, …). |
| §14.1 | `--max-steps`, `--max-memory`, `--timeout`. |
| §14.6 | Structural limits fixed (§3.1, including text length); resource limits (§3.2) replace "10 million steps, 256 MB, configurable". |
| Appendix A | `@` IDENT as a primary. |

**Output changes users will see:** `check` prints one error per cycle instead of one per
member; `IFERROR(nosuch, 0)` and `IFERROR(<cycle>, 0)` are now errors instead of `0`.

## 5. Non-goals

- Changing any result that is correct today, other than the cycle and unknown-name cases
  above. Every SPEC example and existing test keeps its value.
- Indexed lookups (`SUMIFS` per row is still O(rows²); M8 adds indexes), parallel or
  incremental evaluation, 34-digit precision, imports.

## 6. Unknowns

| Unknown | Resolution |
|---------|------------|
| Recursive `Drop` of a deep `Box` tree overflows the stack | POC in phase 1: arena AST (`Vec<Node>` with indices) |
| Explicit-stack evaluator with short-circuiting (`IF`, `AND`, `OR`, `IFERROR`, `??`), user functions and table operators | POC in phase 1 on the expression subset; record the design in §7 |
| Order-independence of uncatchable runtime cycles | Phase 2 property test: for random small files, every permutation of evaluation order gives the same values |
| Counting-allocator overhead | Phase 5: perf cases with and without it |
| Stack size for 256-deep nesting on each OS | Phase 3 test on CI |
| `@` and Excel's implicit-intersection `@` in the 0.2 importer | The importer translates Excel's `@`; noted for the 0.2 design |

## 7. POC results

### Phase 1: arena AST and explicit-stack expression evaluation

**Question.** Can expressions be stored and evaluated without recursion per operator, with
short-circuiting, user-function calls, table operators and today's name lookup, and with
every existing result unchanged?

**Tried.** Built directly in `src/ast.rs`, `src/parser.rs` and `src/eval.rs`; scratch
measurements on a 1,000,000-term `1+1+…+1` (2 MB file) and on chains of `and`, `or`, `??`,
`&`, `*`, list items and an `IF` branch on a 2 MB thread stack.

**Design chosen.**
- **Arena.** `Expr { nodes: Vec<Node>, root: NodeId }`; `NodeId` is a `u32` index; children
  are pushed before their parents. Nodes own only leaf data (`String`, `R`, `Unit`) and
  `Vec<NodeId>` for argument lists, so drop, clone and `Debug` are flat. Spans stay on every
  node. Walks (`names`, `is_constant`) use an explicit stack over `Node::children`.
- **Parsing.** The parser already climbed precedence in loops (one loop per level), so
  operator chains never recursed; it now pushes nodes into a `Builder` and returns
  `NodeId`s. Nesting (brackets, calls, unary chains, `^`) still recurses, bounded at 256.
- **Evaluation.** `Evaluator::eval_at(ast, id, ctx)` runs a machine with three stacks:
  `frames` (an `&Expr` and an owned scope: source, `Rc` locals, current row, grid, Excel
  mode), `tasks` and `vals`. Tasks are `Eval(frame, node)`, `Cont(frame, node, step)` (the
  node's continuation once its last scheduled child's value is on `vals`), `Locate` (a
  result that came from a child: an `IF` branch, `??`'s right side, a function body),
  `Leave` (pop a function or row frame) and `Rows` (the next row of `where` / `t[pred]`).
  A task is 24 bytes; a left-deep chain needs one `Cont` per pending operator.
- **Short-circuiting** is a continuation step: `and`/`or`/`??`, binary operators stopping at
  a left error, `IF`, `IFS`, `SWITCH` (the subject stays on `vals` while cases are tried),
  `IFERROR` and `IFNA`. These five built-ins left `functions.rs`.
- **User-function calls** evaluate their arguments on the stack, then push a frame for the
  body with the parameters as `Rc` locals, a `Leave` that pops the frame and the function,
  and a `Locate` at the call.
- **Table operators**: `where` and `t[pred]` push a frame per tested row; `sort`, `select`,
  `limit`, members and indexing are continuations.
- **Not yet on the stack** (bounded, or phase 2): name lookups call `value()`/`cell()`,
  which evaluate their own expression with a new machine; other built-ins evaluate their
  arguments with `eval_at` (one machine per argument), so Rust recursion follows the
  expression's nesting (≤ 256) plus the dependency chain (phase 2).

**Learned.**
- Results unchanged: every unit, CLI and safety test and `calc --check SPEC.md` pass
  without edits to expected values. `SWITCH` and `IFNA` had no tests; a CLI test now pins
  that each short-circuiting form evaluates only what it returns.
- Memory (after the phase 1 review, S1). Nodes are 40 bytes (spans as `u32` pairs, calls and
  ranges boxed), each distinct number literal is stored once per expression (keyed by how
  it was written), and the parser lexes as it goes (two tokens of lookahead; a declaration
  reader lexes only up to its `=`, after checking that the whole text lexes). Release, macOS
  arm64, peak RSS:

  | Input (one declaration) | End of phase 1 | After S1 |
  |-------------------------|---------------:|---------:|
  | `1+1+…+1`, 5,000,000 terms (10 MB), `get` | 2.06 GB | 577 MB |
  | same, `check` | — | 576 MB |
  | 1,430,000 distinct 6-digit numbers summed (10.5 MB), `get` | — | 474 MB |
  | `true and …`, 1,100,000 terms (9.9 MB), `get` | — | 171 MB |

  About 58 bytes per input byte for the worst shape (single-character operands), so a 50 MB
  chain needs about 2.9 GB: phase 5 must bring it under its 2 GB default (its acceptance
  says so). Remaining costs: the nodes, the work stack (24-byte tasks, one per pending
  operator) and the values.
- `&` chains are quadratic in the text length (each step copies the text so far), as before;
  phase 5's text-length limit bounds it.

### Phase 2: dependencies on the stack, order-independent cycles

**Question.** Can reads of values, cells and columns share the expression machine's work
stack, and are uncatchable runtime cycles ("a cycle wins at the point of reading")
order-independent?

**Design chosen.**
- **Keys on the stack.** Reading a value, table cell, grid cell, column or whole table that
  isn't memoised pushes a `Finish` task, an entry on an `active` stack (the key, the lengths
  of the machine's stacks when it started, its user functions being called, its Tarjan
  index and low link, the last key it read and the first `cycle`/`unknown-name` error it
  saw) and the key's formula frame. Columns, tables, rows (`t[i]`) and grid ranges are
  `Gather` tasks that read their cells one by one. Built-ins other than the short-circuiting
  ones get their arguments evaluated on the stack first; `PREV` and `XLOOKUP`'s fallback are
  continuations. Memo slots are `Done(value)`, `Active(position)` or `Pending(index)`.
- **Cycles: online Tarjan.** The evaluation is a depth-first search over keys, so Tarjan's
  algorithm runs on it directly (iteratively, no separate pass). Reading a key that is
  `Active` (or `Pending`) lowers the reader's low link and **aborts** the reader: its
  stacks are cut back to where it started and its value becomes a placeholder. A key that
  finishes with a low link below its index is `Pending`, and aborts its reader in turn.
  When the cycle's first-entered member finishes, the pending keys above it are the
  strongly connected component. Because each member stops at the read that made it part
  of the cycle, each has exactly one successor in the component: the component is one
  simple cycle, and the path is that successor chain from the first member in file order.
  Every member gets one error (located at that member's formula, path shown up to 10
  names); readers outside the cycle read it as a finished value.
- **Taints.** A key that sees a `cycle` or `unknown-name` error (read from another key, or
  made by its own lookups or a recursive call) keeps evaluating, then its value is that
  error unless what it computed is already one (so `row 1: unknown name …` keeps its row).
  Only reading a key still being evaluated aborts, since there is no value to continue
  with.
- **Recursion** uses the `fns` list of the key on top of the active stack, so it resets per
  value, cell and column.
- **Warm-up** of computed columns (kept until phase 3) runs only when nothing else is being
  evaluated: warming rows up while a key is being evaluated could read it and make a false
  cycle (B8).

**Learned.**
- Property test (`tests/order.rs`): 500 random files (five values each with a reader
  `rK = IFERROR(vK, 0)`, a function reading a value, a function calling itself, a 3-row
  table with two computed columns, a 4-cell grid with ranges; `IF`, `IFS`, `SWITCH`,
  `IFERROR`, `ISERROR`, `ISNUMBER`, `COUNT`, `&`, `XLOOKUP`, `AND`, `and`, `or`, `??`,
  `IFNA`, `SUM` over columns and ranges, `where` over the table, `prev`, computed row
  indexes, `1/0`, text and unknown names), each with its 22 targets (values, readers,
  cells, columns, the table, grid cells) evaluated in 12 orders: every order gives the
  same values, errors, messages and locations, and every reader of a `!cycle` value is
  that cycle. Most files have a cycle somewhere; about half of the results are values,
  the rest `cycle`, `unknown-name`, `type`, `div-zero` and `blank` errors. It fails on
  the pre-phase-2 evaluator (seed 1), on this one if the warm-up is allowed while a key
  is being evaluated, and if `cycle` stops winning at the point of reading (review N1:
  the abort alone already gives order independence, so the reader check is what guards
  the rule).
- Every SPEC example and the existing suites are unchanged (case 22).
- A table read as a whole reads every cell, so until phase 3 makes tables lazy a cycle or
  unknown name in one cell makes `ROWS(t)` and `t where …` that error too.
- Performance (release, `scripts/perf.py`, macOS arm64) is unchanged: 1,000,000-row
  `prev()` balance 4.87 s → 4.43 s, 100,000-cell grid chain 0.35 s → 0.35 s, 100,000
  declarations 0.88 s → 0.89 s, 20,000 `1e10000` 0.13 s → 0.13 s; the 100,000-row
  share-of-total case times out before and after (phase 5's row-invariant caching).

### Phase 3: lazy tables, scope, stack

**Design chosen.**
- **Views.** A table value is (declared table, rows, columns, cells once read); a row value
  the same for one row. Operators build views (`where`, `sort by` reading only their
  columns; `select`, `limit`, `t[i]`, `FIRST`, `ROWS` reading nothing). A `Load` task on the
  work stack reads a view's cells (noting cycles and unknown names) before a built-in that
  uses cells, `&`, `XLOOKUP` and output; output reads are nobody's dependency.
- **Scopes** hold a chain of tested rows, the current row, the grid and the parameters;
  tested-row columns are cells read when named. `@name` starts the chain one row out, and
  is checked when parsing.
- **Stack.** The CLI thread has 32 MB (`vinex::STACK_SIZE`). What still recurses is bounded
  by the 256 nesting limit: parsing (about 30 KB per level in a debug build: 256 levels need
  about 7.8 MB on macOS arm64) and showing values, which now stops at 256 levels
  (values holding each other nest without limit). The test re-runs itself as a child doing
  `check` and `get --json` on the deepest files on half the stack, on every CI OS. Fuzz
  targets measured 2.5 MB at most under ASan and use 8 MB.

**Learned.**
- Freeing the memo could recurse through values holding each other (`v2 = [v1]`, …), as
  deep as the chain, depending on the memo's order; found while measuring the stack, fixed
  with an explicit-stack drop.
- `to_json` of a 256-deep value builds a display string per level (quadratic in depth);
  harmless for one value, slow for 50,000 of them (`set`, the calc fuzz target). Left for
  phase 5.

### Phase 5

**Question.** What does counting every allocation cost, and can the limits be checked
without changing results?

**Design chosen.** `src/limits.rs`: a thread-local budget (steps per file, memory, deadline)
and `Counting<A>`, a global allocator that keeps the bytes in use (around `System`, or
`mimalloc` with that feature). Every step checks steps and memory; the clock is read every
1,024 checks; displays and JSON check memory as they grow. Running out stops the machine and
the command reports `error[resource]` for the file without printing or writing anything
evaluated after.

**Learned.**
- Overhead of the counting allocator (release, macOS arm64, three runs each): within noise,
  at most about 2% (1M-row balance 2.37–2.41 s with it, 2.33–2.36 s without). musl, with
  and without mimalloc: CI only.
- One copy per declaration of `1e10000` can't stay under 100 MB (20,000 × 4.6 KB of
  malloc-rounded digits is 92 MB): plain literals over 4,096 bits are shared per thread, and
  case 20 uses `--max-memory 10M` (the file needs about 21 MB).
- The 50 MB chain needed 24-byte nodes and a spine for left-deep operator chains: 1.76 GB
  resident under the 2 GB default (it was 2.5 GB).
- Measurements and deviations: `plans/m1b-evaluator/phase-05-limits-and-performance.md`.

## 8. E2E acceptance test

`tests/evaluator.rs`, written in full in phase 1 with a `PENDING` list. Debug-build timings
use sizes that run in seconds; the large sizes run in the release perf job.

| # | Input | Expected |
|---|-------|----------|
| 1 | `x = 1+1+…+1` with 1,000,000 terms; `get x` | `1,000,000` |
| 2 | 100,000-row `prev()` running balance of 1s; `get t[-1].run` (debug); 1,000,000 rows in the perf job | `100,000` / `1,000,000` |
| 3 | grid `B1 = 1`, `B{n} = B{n-1} + 1` for 100,000 cells; `get g.B100000` | `100,000` |
| 4 | `a = IFERROR(b, 0)`, `b = a + 1`; `get a b` and `get b a` | `a = !cycle`, `b = !cycle` in both orders; `check` exit 1, exactly one `cycle` error, at line 1, path `a → b → a` |
| 5 | `use_b = false`, `a = IF(use_b, b, 1)`, `b = a + 1` | `a = 1`, `b = 2`, `check` ok |
| 6 | B8: `a = IF(row()==1, t[3].b, 1)`, `b = IF(row()==3, 7, a)` in a 3-row table | no `!cycle`; values as the audit expects |
| 7 | B7: `fn f(x) = IF(x > 0, x + a, 0)`, `a = f(0)`, `b = f(1)`; `get a b` and `get b a` | `a = 0`, `b = 1` in both orders, `check` ok |
| 7b | `p = IFERROR((1/0) & q, 7)`, `q = p + 1`; and `p = IF(ISNUMBER(q), 1, 2)`; and `p = COUNT([q, 1])` (each with `q = p + 1`), both orders | `p` and `q` `!cycle` in every file and order |
| 8 | `fn f(n) = f(n - 1) + 1`, `x = f(3)` | `x = !cycle`, path `f → f` |
| 9 | the `t` and `s` tables in §1, every column, in every order | values, never `!cycle` |
| 10 | `a = IFERROR(t[3 - row()].a + row(), 0)` in a 2-row table | both cells `!cycle`, whichever is asked first |
| 11 | `x = IF(false, nosuch, 1)`; `y = IFERROR(nosuch, 0)` | `check` exit 1, `unknown-name` at each `nosuch` |
| 12 | `n = 1000`, `fn big(tab, n) = ROWS(tab where seats > n)`, table with seats 10, 25, 30; `big(t, 20)` | `2` |
| 13 | the `orders` table in §2.1 with customers a, a, b and amounts 1, 2, 4 | `customer_total` = `3, 3, 4` |
| 14 | `active` in §2.1 with customers 1, 2, 3 and orders for 1 and 3 | rows for customers 1 and 3 |
| 15 | `@x` in a plain value declaration | `parse` error |
| 16 | top-level `n = 5`; table `t` with column `n`; `x = ROWS(t where n > 3)` | `check` warning `shadowed-name` at `n` in the predicate |
| 17 | 20-row table with `c = c + 1` | one `cycle` error, "affects 20 cells" |
| 18 | `--max-steps 1000` on `SUM` over 2,000 rows, with `calc` | exit 2, `error[resource]`, file unchanged |
| 19 | `calc a.vx b.vx --max-steps N` where only `a.vx` exceeds N | `a.vx` unchanged with `error[resource]`; `b.vx` written; exit 2 |
| 20 | `--max-memory 10M` (was 50M; phase 5) on the 20,000-line `1e10000` file | exit 2, `error[resource]`; without the flag `check` succeeds with peak memory under 100 MB (measured by the test) |
| 21 | 256-deep nesting on a debug build, every CI OS | evaluates, no abort |
| 22 | every SPEC example and the existing suites | unchanged |

## 9. Phases

### Phase 1 — New evaluator core for expressions

Arena AST; iterative parse of operator chains; explicit-stack expression evaluation with
short-circuiting and user-function calls, behind the existing interface;
`tests/evaluator.rs` with every case and `PENDING`; POCs. Acceptance: cases 1, 22.

### Phase 2 — Demand-driven dependencies and cycles

Explicit-stack evaluation across values, cells and columns; memoisation; uncatchable,
order-independent cycles (a cycle wins at the point of reading) reported once per cycle
with paths from the recorded reads; per-value recursion detection; permutation property
test covering `IFERROR`, `IS…`, `COUNT`, `&`, `XLOOKUP`, `AND`/`OR`, `??` and lazy tables. Acceptance: cases 2–10 (incl. 7b), 17, 22.

### Phase 3 — Lazy tables, scope and `@`

Tables as lazy views (per-column reads through operators, rows and function arguments);
resolution order; correlated predicates; `@name`; fixed stack thread sized by test.
Acceptance: cases 9 (table parts), 12–15, 21.

### Phase 4 — Static name checks and warnings

Static resolution pass; `unknown-name` uncatchable; `shadowed-name`. Acceptance: cases 11,
16.

### Phase 5 — Limits and performance

Structural limits; resource limits and flags (per file); counting allocator; shared large
numbers; text-length limit; row-invariant subexpression caching; evaluator fuzz target
(small limits); perf ceilings enforced in CI. Acceptance: cases 18–20 and roadmap §3 ceilings.

## Decisions at PR review (2026-12-09)

The human approved phase 5's user-visible deviations (fail fast with `error[resource]` when
displays can't fit in memory; `get` still prints values when only its stale check runs out;
long values in messages cut at about 1,000 bytes; static `limit` for tables and lists over
10M; `UPPER`/`LOWER`/`PROPER` checked after building, bounded at 3×; musl ships with
`mimalloc`, to be confirmed in M4; the limit flags and their error text) and merged PR #4.
