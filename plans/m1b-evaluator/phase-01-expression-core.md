# Phase 1: New evaluator core for expressions

## Context

vinex is a plain-text reactive calculation format (Rust CLI; `SPEC.md` is the source of
truth). Milestone M1b rewrites the evaluator so results never depend on evaluation order and
nothing proportional to the input uses the Rust call stack. The signed-off design is
`plans/m1b-evaluator.md` — read §1 (evaluation model), §6 (unknowns), §8 (E2E cases) and §9.

This phase is the thinnest slice: **expressions** are stored in an arena and evaluated with an
explicit stack, so a million-term `1+1+…` works and drops without recursion. Dependencies
between values still go through today's evaluator; phase 2 replaces that.

Rules: `CLAUDE.md`, `.claude/rules/tdd.md`, `workflow.md`, `policies.md`, `phases.md`. Strict
TDD; gates green before every commit (`cargo test && cargo clippy --all-targets -- -D
warnings && cargo fmt --all -- --check`, `cargo run -q -- calc --check SPEC.md`, and
`cargo clippy --all-targets --target x86_64-pc-windows-msvc -- -D warnings`). Commit body ends
with `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`. Don't push.

## Tasks (≤ 5 files each; split if needed)

### Task 1: the acceptance test with a PENDING list ✅
**Files:** `tests/evaluator.rs` (new)
Every case in design §8 (1–22, incl. 7b), same pattern as `tests/safety.rs` (read it): a case
table, a `PENDING` list asserted still-failing, crash detection, timeouts, cases that could
hang or exhaust memory marked unsafe-while-pending. Cases already passing aren't pending.
**Acceptance:** `cargo test --test evaluator` passes with the right cases pending.

### Task 2: POC — arena AST and explicit-stack evaluation ✅
**Files:** `plans/m1b-evaluator.md` (§7 POC results), scratch tests
Answer: arena layout (`Vec<Node>` + indices, spans kept); iterative parse of operator chains
(precedence climbing in a loop, no recursion per operator); an explicit-stack evaluator that
handles short-circuiting (`IF`, `IFS`, `AND`, `OR`, `IFERROR`, `IFNA`, `??`), user-function
calls (frames on the explicit stack), table operators, and calls into today's lookup of
names. Record the design chosen.

### Task 3: arena AST and iterative parsing ✅
**Files:** `src/ast.rs`, `src/parser.rs`, callers as needed
Expressions live in an arena; no `Box` recursion; dropping is iterative by construction.
Operator chains parse iteratively; nesting still recurses (bounded at 256 by M1a).
**Acceptance:** a million-term chain parses and drops without stack overflow (unit test on a
thread with a 2 MB stack).

### Task 4: explicit-stack expression evaluation ✅
**Files:** `src/eval.rs`, `src/functions.rs`, `src/ops.rs`
Evaluate an expression with an explicit stack; same results for every existing test and SPEC
example; name lookups still call the existing value/cell evaluation (phase 2 changes that).
**Acceptance:** design case 1 delivered; case 22 (all existing suites and `calc --check
SPEC.md`) unchanged; remove the `fuzz/KNOWN.md` operator-chain row.

## Phase acceptance

- [x] cases 1 and 22 pass; `tests/evaluator.rs` has every case
- [x] gates green; POC recorded in design §7
- [x] user-visible deviations (if any) listed for the human at the end of the phase

## Status

| Task | Commit |
|------|--------|
| 1. Acceptance test with `PENDING` | `test(eval): M1b acceptance test with a PENDING list` |
| 2. POC | design §7 (recorded with the phase) |
| 3. Arena AST | `refactor(ast): expressions in an arena of nodes` |
| 4. Explicit-stack evaluation | `feat(eval): evaluate expressions with an explicit work stack` |

`tests/evaluator.rs` after phase 1: delivered 1, 2, 5, 15, 21, 22; pending 3, 4, 6–14 (incl.
7b), 16–20.

## Deviations

None user-visible: no result, message or CLI behaviour changed.

Internal:
- **Task 3 touched six files** (`ast`, `parser`, `doc`, `eval`, `functions`, `main`): the
  `Expr` type change doesn't compile in a smaller subset, and a compatibility shim would be
  dead code one commit later.
- **Task 4 added `tests/cli.rs`** (a test pinning the short-circuiting built-ins, which had
  none) instead of touching `src/ops.rs` (no change needed there).
- **Task 2 was not a throwaway**: the POC was built in place (tasks 3–4) and measured; the
  design is recorded in design §7.
- **Cases already passing before M1b**: 2 (100,000-row `prev()`, thanks to today's warm-up),
  15 (`@x` is a parse error today: "unexpected character"), 21 and 22. They are delivered
  and guard later phases (phase 3 replaces the warm-up and the 1 GB stack).
- **`IF`, `IFS`, `SWITCH`, `IFERROR`, `IFNA` moved** from `functions.rs` into the evaluator
  (they are continuations on the work stack).
- **Memory** for a million-term chain is 560 MB (release): noted in design §7 for phase 5.

