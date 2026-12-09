# Phase 1: New evaluator core for expressions

- **Reviewer:** fresh adversarial reviewer agent (Claude Opus 5.5)
- **Commits:** 6df89c4..7089129 (code: 6df89c4, 9641fb8, 0df341a; 7089129 is plans only)
- **Date:** 2026-12-08

## Changes
- src/ast.rs (modified): `Expr` is an arena (`Vec<Node>` + `NodeId`), `Builder`, iterative walks
- src/parser.rs (modified): returns `NodeId`s into the builder
- src/eval.rs (modified): explicit-stack machine (`eval_at`, `start`, `resume`, `call_step`, row loops)
- src/functions.rs (modified): IF/IFS/SWITCH/IFERROR/IFNA moved to the evaluator; args by `NodeId`
- src/doc.rs, src/main.rs (modified): callers of the new AST
- tests/evaluator.rs (new), tests/cli.rs (modified), fuzz/KNOWN.md (modified)

## Gates
- [x] `cargo test`, `cargo clippy --all-targets -- -D warnings`, `cargo fmt --all -- --check`,
      and Windows clippy (`--target x86_64-pc-windows-msvc`) all pass at 7089129 (re-run by the reviewer)

## What was tried

- **Results parity against the pre-phase binary** (4d279d3 built in `/tmp` worktree, debug and
  release):
  - `calc` on copies of SPEC.md and README.md: written files byte-identical; `check --json` identical;
    every `.vx` in the repo: identical `check --json` / `calc --check --json`.
  - 220 hand-written expressions × (text, `--json`) through `vinex eval -f ctx.vx`, against a context
    with rates, percent, dates, text, blanks, an error value, lists, a normal and an `excel` table, a grid
    (ranges, Excel-mode `&`, `IF` on a number, div-zero), user functions (params, nested calls, arity,
    body parse error, self/mutual recursion, param shadowing, a `where` inside a body), every
    short-circuit form incl. arity errors, `??`, `and`/`or` errors, `to`, member/index on declared
    tables (number, negative, out-of-range, predicate, ambiguous, no match, error in predicate) and on
    computed tables, `sort`/`select`/`limit` errors, `$name`, `price + 7%` hint. **All identical**,
    including error locations, `row N:` prefixes and hints.
  - Random differential: 56 generated files × 400 declarations (22,400 expressions, depth ≤ 4, all
    forms above mixed), `get … --json`, `get` text, `check`, `check --json`: **no differences**.
  - `vinex set` (row by index, negative index, predicate, no match, out of range, error in selector,
    `--get`, `--json`, `--rate` negative): identical.
  - Step-limit behaviour (`where` over 200,000 rows hitting `MAX_STEPS`): identical messages and row
    number (`row 126583`), and later values see the exhausted budget the same way.
- **Recursion** (scratch crate linking the library, 2 MB thread stack, 100,000-long chains, parse +
  clone + eval + display + JSON + drop): `where`, `sort`, `select`, `limit`, `.a` member chains, `[1]`
  index chains, a 100,001-item list literal, `[1] & [1] & …`, a user-function call around a chain,
  100,001 `SUM` arguments, `chain == 1`, `(chain) to m`, percent chain, date chain, error chains with
  `+` and `&`: all evaluate. Through the binary, million-term `+`, `??`, `and`, `*`, `%`, comparison,
  `IF` branch, call argument and list: all evaluate (old binary: stack overflow on all but the list
  and `SUM`).
- **Nesting** (255 deep, minimum debug stack, old → new): `IF` 24 MB → 6 MB, user fn 12 → 6 MB,
  list 12 → 6 MB, `where` in parens 12 → 6 MB, unary minus 4 MB → 384 KB; `ABS(`/`SUM(` 24 → 24 MB
  (unchanged: other built-ins still recurse, ~96 KB per level in debug).
- **Performance** (release, best of 3): `scripts/perf.py` cases identical within noise (1M-row
  `prev()` 4.46 → 4.39 s, grid chain 0.34 → 0.35 s, 100k decls 0.83 → 0.83 s, max-range 0.13 → 0.13 s;
  the share case times out in both). Typical files: 100k-row table with `IF` and units 0.900 → 0.936 s
  (+4%), 50k declarations calling user functions 0.459 → 0.480 s (+5%), 50 `where` scans of 20k rows
  0.431 → 0.515 s (+19%), `where` to the step limit 0.71 → 0.79 s (+11%).
- **Acceptance test**: 9–10 s debug. Ran with `VINEX_EVALUATOR_VERBOSE=1 -- --nocapture`: every
  pending case fails for the reason its phase addresses (missing flags for 18/19; order-dependent
  `!cycle` for 4, 6, 7, 7b, 9, 10; `@` unlexed for 13; no static checks for 11, 16; scope for 12, 14;
  path text for 8; per-cell cycles for 17). Delivered cases assert real values (case 1 displays
  `1,000,000` in both name orders).
- **Fuzz**: `cargo +nightly fuzz run expr` 90 s (80,773 runs) and `calc` 60 s (23,727 runs): no
  findings. Targets compile against the arena AST unchanged (they use only `parse_expression`/`eval`).

## Checklist
- [x] Delivers what the phase file asks for (cases 1 and 22; POC recorded; KNOWN.md row removed)
- [ ] TDD compliance — every behaviour has a test that was seen failing (see S2)
- [x] Matches SPEC.md (no behaviour change found; none intended)
- [x] Edge cases: blank, empty, zero, negative, huge, malformed, unicode (differential above)
- [x] Errors: right code, location and hint (identical to pre-phase in every tried case)
- [ ] No panics on user input; no unbounded recursion or quadratic paths on large files
      (no panics or recursion found; memory see S1)

## Findings

### Blockers

None. I could not produce a single changed result, message, location or exit code.

### S1 — should-fix: memory per operator is ~200 bytes per input byte, so 10 MB chains already pass the 2 GB budget phase 5 plans to make the default
- **Where:** `src/ast.rs` `Node` (112 bytes, `Num` inline) and the tokens kept for the whole parse;
  design §7 records only the 1M-term number.
- **Scenario:** `x = 1+1+…+1` with 5,000,000 terms (10 MB file, a fifth of the 50 MB file limit):
  `vinex get add5m.vx x` (release) → correct, but **peak RSS 2.08 GB**. A 9 MB `true and true and …`
  peaks at 855 MB (debug), an 8 MB `1 USD * …` chain at 1.07 GB before it errors. Extrapolated, a
  50 MB chain needs ~10 GB. Before this phase these inputs aborted at ~1.4 GB; now they run the
  machine out of memory instead. Under phase 5's planned default (`--max-memory` 2 GB) every chain
  above ~10 MB will become `error[resource]` — a valid file the language accepts but can't evaluate
  by default.
- **Fix:** record the 10 MB / 2 GB data point in design §7 and add a phase-5 acceptance case (e.g. a
  25 or 50 MB chain completes under the default memory budget), or shrink now: box the `Num` payload
  (`Node` → ~40 bytes), and drop each declaration's tokens once its expression is built.

### S2 — should-fix: the moves of table operators, members, indexing and user-function calls onto the explicit stack have no test that asked for them
- **Where:** `src/eval.rs:1357` `every_kind_of_chain_evaluates_on_a_small_stack` covers `and`, `or`,
  `??`, `*`, `&`, an `IF` branch, list items and `SUM`, and nothing else. `tests/cli.rs`'s new test
  passes on the pre-phase binary as well (it pins results, not stack use).
- **Scenario:** replace `Node::Where`/`Sort`/`Select`/`Limit`/`Member`/`Index` or the user-function
  call in `start`/`resume` with a recursive `self.eval_at(...)` on the child: every test still passes,
  but `t where a > 0 where a > 0 …` (100,000 operators), `r.a.a.a…`, `l[1][1]…` or `f(1+1+…)`
  overflows a 2 MB stack (all evaluate today; verified with a scratch crate). The fuzz targets can't
  catch this either: they run on the CLI's 1 GB stack. Phase 2 and 3 rewrite this code, so the
  property needs a guard now (tdd.md: "Never write implementation code without a failing test that
  asked for it").
- **Fix:** add to the small-stack test, with a document containing a table, a row and a function:
  `t` + `" where a > 0"`×n, `" sort by a"`×n, `" select a"`×n, `" limit 5"`×n; `r` + `".a"`×n;
  `l` + `"[1]"`×n; `"[" + "1, "×n + "1]"`; `f(` + chain + `)`; `chain == 1`; `(chain km) to m`.
  (`eval_small_stack` needs a doc parameter; `files::from_text` + `parse_doc` works.)

### N1 — nit: `where`-heavy evaluation is 11–19% slower
- **Where:** `src/eval.rs` `start`/`resume` (`scope.clone()` per node), `next_row` (a `Frame`, an
  `Rc<Locals>` and a `Box<RowLoop>` move per row).
- **Scenario:** 20,000-row table with 50 `w = ROWS(t where a > k and b > k)`: `check` 0.431 → 0.515 s
  release. Other typical files +4–5%; perf.py cases unchanged.
- **Fix:** borrow the frame's scope instead of cloning it per node; reuse one row frame per loop and
  overwrite its locals. Fine to fold into phase 5.

### N2 — nit: `eval_at`'s doc comment understates the remaining recursion
- **Where:** `src/eval.rs:420-424`: "Name lookups and the arguments of the other built-ins still call
  back into evaluation, as deep as the expression nests (at most 256)".
- **Scenario:** name lookups recurse as deep as the **dependency chain**, not the nesting: a 100,000-cell
  grid chain read with `get g.B100000` is case 3, still unsafe. Built-in nesting also costs ~96 KB of
  debug stack per level (`SUM(`×255 needs 24 MB), which matters for design §3.3's stack sizing.
- **Fix:** say "name lookups recurse per dependency (phase 2); other built-ins per nesting level".

### N3 — nit: case 15 is delivered for an unrelated reason
- **Where:** `tests/evaluator.rs` case 15.
- **Scenario:** `x = @y + 1` fails today because the lexer doesn't know `@` ("unexpected character
  `@`"). When phase 3 lexes `@`, the test still only pins `parse` at 3:5, so a message such as "`@`
  only works in a table's computed column" is unguarded.
- **Fix:** in phase 3, also assert the message/hint text.

### Pre-existing, not regressions (for the later phases)
- Nested `where` doubles the row prefix: case 14's file gives "row 1: row 1: unknown name `id`"
  (same on 4d279d3). Phase 3's scope work should produce a single prefix.
- A function parameter is invisible inside a `where` in the body (`fn rowfn(x) = customers where
  seats > x` → unknown name `x`), same on 4d279d3; case 12 covers it.

**Verdict: CHANGES REQUESTED** (no blockers; S1 and S2 to address).

## Resolution
- S1: fixed. 40-byte nodes and one copy per distinct number literal (b979a5b); lexing as the parser goes, no per-character table (5d788f9). 5M-term chain: 2.06 GB → 577 MB (release); design §7 records it; phase 5 acceptance adds a 50 MB chain under the 2 GB default.
- S2: fixed (114b130). The small-stack test covers where, sort, select, limit, members, indexes, a long list literal, calls with a chain argument and a chain body, `==`, `to` and `??`; making where/sort/select/limit/member/index/a binary operator recurse on its child overflows it (each checked, not committed). A call's own recursion is one level per call, bounded by nesting.
- N1: deferred to phase 5 (performance ceilings, row-frame reuse).
- N2: fixed (114b130): the comment says lookups recurse per dependency (phase 2) and other built-ins per nesting level.
- N3: added to phase 3's acceptance (assert the `@` message and hint).
- Pre-existing (double "row 1:", parameters invisible in a body's `where`): added to phase 3's acceptance.
