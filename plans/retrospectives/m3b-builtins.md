# Retrospective — M3b: built-in semantics

- **Date:** 2026-12-11
- **Design:** `plans/m3b-builtins.md` (draft 3 signed off 2026-12-10, decisions D1–D3;
  deviations in §11)
- **Phases:** the thinnest path (`FV`, harness, oracle) · finance with units · text on raw
  values · numbers, lookups and counts · dates, ordering and the rest · Excel mode ·
  mutation testing (cut short)
- **Outcome:** all 46 remaining cases (1–45 and 4a) of `tests/builtins.rs` pass (`PENDING` empty; cases
  46 and 47 removed with phase 7's tooling); all 73 built-ins are characterised in
  `tests/builtins/*.vx` against Microsoft's documented results, a cited vinex rule or a
  closed form that `scripts/oracle.py` recomputes; 716 tests pass.

## What went well

- **Phase reviews found real bugs**, not style points. Phase 6's F1: Excel-mode `NPV`
  counted a blank cell as a 0 cash flow (`NPV(10%, A1, A9, A6)` was 166.0406; Excel gives
  173.5537), a silent wrong number the phase had introduced. Phase 6's F2: a blank cell's
  `YEAR` fed `DATE` and landed in 3799. Phase 3's F1: `CONCAT` of multibyte text was
  quadratic (600,000 rows, 46.5 s) and invisible to `--max-steps`. Phase 4's F1: the
  whole-number hint for `LEFT("abcdef", 1.9999999)` offered `ROUNDDOWN(2)`, which gives
  a different answer. Phase 2's S1: payment and rate periods were compared by unit name,
  so `unit qtr = 3 months` and `quarter` disagreed. Phase 5's F1: the oracle evaluated
  `XLOOKUP`'s fallback and list errors eagerly, so it would have confirmed a wrong value.
- **Independent references.** The oracle, written from Excel's formulas and SPEC rather
  than vinex's code, and Microsoft's documented examples caught disagreements the
  characterisation files alone would have accepted; the coverage guard kept every
  built-in at a value case, an error case and a reference.
- **The Excel-mode differential** over 66,376 files (SPEC.md, README.md, `examples/`,
  `tests/builtins/`, every fuzz corpus; exit code, stdout, stderr and the written file):
  2 differed, SPEC.md and `tests/builtins/excel.vx`, only in grid cells, exactly the
  classes phase 6 listed. A broad change to coercions shipped with evidence that nothing
  outside grids and `excel` tables moved.
- **The `PENDING` acceptance test** again made progress visible phase by phase.

## What went wrong

- **The per-commit gate could pass a failing commit.** The gate script piped `cargo
  nextest run` through `tail` without `pipefail`, so the pipeline's status was `tail`'s
  (0) and a commit with failing tests passed `git rebase --exec`. It was fixed during
  phase 5 (review resolution); phases 1–4 had never been checked with a correct gate.
  Re-checked at the end of M3b: all 138 branch commits pass the full gate (tests, clippy
  for the host and `x86_64-pc-windows-msvc`, fmt, `calc --check SPEC.md`, the oracle
  where it exists), so no broken commit slipped through, by luck rather than by check.
- **`set -e` is not enough on its own.** Writing the re-check's script showed that
  `set -e` ignores a failure inside an `&&` chain that isn't the script's last command:
  a chain followed by `echo PASS` printed PASS and exited 0 with its first step
  replaced by `false`.
- **Commits were chained with `;`** (`<gate>; git commit …`), so a commit went in even
  when the gate before it failed.
- **Mutation testing cost far more than it returned.** The design POC already estimated
  5.6 hours for a full run; phase 7 measured 13.9 s per mutant, about 7.2 hours serial
  for 1,863 mutants, and 86 minutes for `src/functions.rs` alone at `-j 3`. Full local
  runs, alongside the phase's own builds, overloaded the laptop until it rebooted. It
  did find one real bug (`SUBSTITUTE` compared byte lengths against the character limit,
  phase 3) and 43 survivors in `src/functions.rs`, 32 of them untested paths, but the per-phase runs were
  deferred for three phases waiting for a decision, and the human dropped it on
  2026-12-11. The tests it prompted stay; the tooling is gone.
- **N × M shapes still reached review** despite the `policies.md` rule: `CONCAT` (phase
  3), `XLOOKUP` charging both whole lists per call and `COUNT` copying its list per call
  (phase 4), `AND`/`OR`/`XOR` over a large range not timed (phase 6).

## How to avoid it

| Problem | Concrete action |
|---------|-----------------|
| A gate that passes on a failure | Rule added to `phases.md` and `workflow.md`: a gate script starts with `set -euo pipefail` and chains its steps with `&&`; its output is never piped through `tail`/`head` (redirect it to a log and read the log). Before trusting a new gate script, run it once on a commit with a deliberately failing test and see it exit non-zero |
| A commit made after a failed gate | Same rule: `<gate> && git commit …`, never `;` |
| Phases checked with a broken gate | At the end of M3b every branch commit was re-checked with `git rebase --exec` and the corrected gate: 138 of 138 green, none rewritten |
| `set -e` skipping a failed `&&` chain | Rule in `phases.md`: the `&&` chain is the script's last command (anything after it, such as a PASS line, joins the chain with `&&`) |
| Tooling whose cost is hours of machine time | Rule added to `design-and-planning.md`: a POC that measures a run in hours puts that cost to the human as an explicit decision before sign-off, not only in Unknowns. Long local runs use bounded parallelism and run alone, never alongside the phase's builds |
| N × M shapes found in review | Rule added to `policies.md` (its N × M rule alone didn't stop these): each phase task whose code walks a collection names its many-readers shape and target time as an acceptance criterion, and the implementer times it before review |

## Process changes adopted

- `phases.md`, `workflow.md`: gate scripts run with `set -euo pipefail`, steps chained
  with `&&`, output never piped; commits follow the gate with `&&`.
- `design-and-planning.md`: hour-scale tooling costs are a decision for the human.
- `policies.md`: a task's N × M shape and target time are acceptance criteria in the
  phase file.
- Mutation testing dropped from vinex (roadmap D12).
