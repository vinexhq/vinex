# Phase 7: Mutation testing (cut short)

## Context

Milestone M3b ("built-in semantics", design `plans/m3b-builtins.md`) planned phase 7 as a
weekly, sharded `cargo-mutants` job over `src/functions.rs`, `src/ops.rs`, `src/units.rs`
and `src/num.rs`, failing on an unrecorded survivor, with every survivor in
`src/functions.rs` killed or excluded as equivalent by the end of M3b.

**Dropped on 2026-12-11 (human decision).** Mutation testing doesn't pay for itself:
running it cost hours per pass, and full local runs overloaded the laptop until it
rebooted. The phase ended early, and the tooling it had built (`scripts/mutants.py` and
its fixture, `mutants/KNOWN.md`, `.cargo/mutants.toml`, `.github/workflows/mutants.yml`,
E2E cases 46 and 47) was removed in `chore(mutants): drop mutation testing`. The
characterisation tests with independent references and `scripts/oracle.py` stay. Roadmap
D12; design §1.7 and §11.

## What it delivered

**Tests.** One run of `src/functions.rs` at `967a437` (671 mutants: 592 caught, 43
missed, 36 unviable) found 43 survivors. 32 were killed by 22 new tests, each seen failing
with the mutation applied by hand:

- 12 characterisation cases, each with its reference: 7 in `tests/builtins/excel.vx`
  (`DAYS(TRUE, FALSE)`, `YEAR(5 USD)`, `YEAR("5 USD")`, `LEFT("abcdef", 2.5 kg)`,
  `YEAR` of a 1899-12-31 cell and of its text, `TEXT(5 USD, "yyyy")`), 3 in `maths.vx`
  (`ceiling_tiny_quotient`, `sum_numeric_text`, `min_list_text`), 1 in `logic.vx`
  (`and_list_text`) and 1 in `tables.vx` (`last_row`);
- 10 unit tests (8 in `src/functions.rs`, 2 in `src/eval.rs`) for what the
  characterisation files can't see: the `TODAY`/`NOW`/`RAND` hints, the length limits on a
  hint's argument and on a fraction in a message, `EDATE`'s calendar message,
  the per-month hint for a percent rate, a date given to `AND`, `ROUND`'s and `MOD`'s
  `exact` flag, and `XLOOKUP`'s step accounting per text key, per 100 bytes and for the
  text it returns.

SPEC §10.2's wording was sharpened (no behaviour change) so the Excel-mode cases can cite
it: a date and its text keep their own parts; only a plain number is a serial.

**Three refactors and a rename** (behaviour unchanged): XLOOKUP's redundant early length
check removed (`Evaluator::xlookup` checks first); AND/OR/XOR's own date arm removed
(`as_bool` reads a date as its serial in Excel mode); `LOG10` is `LOG` to base 10. The
rename: the case-mapping bound of `UPPER`/`LOWER`/`PROPER` is named
`may_case_map_past_limit`.

The other 11 survivors were 4 removed with the redundant code above and 7 equivalent.

**Timings measured** (10-core laptop, debug build, cargo-nextest, cargo-mutants 27.1.0):

| Run | Mutants | Time | Per mutant |
|-----|--------:|------|------------|
| shard 0/20 at `ab6a39e`, `-j 1` | 94 (76 caught, 6 missed, 12 unviable) | 22m 36s | caught 13 s, missed 35 s; 13.9 s over all outcomes |
| `src/functions.rs` at `967a437`, `-j 3` | 671 | 86 min | about 7.7 s wall-clock |
| shard 4/20 at `d8128cf`, `-j 3`, slowest 8 tests filtered out | 93 (89 caught, 4 unviable) | 10m 36s | about 6.8 s wall-clock |

- Baseline: 21 s build, 28 s test. The design POC with `cargo test` measured 13–30 s per
  caught mutant and 65–107 s per missed one; nextest brought a missed one down to 35 s.
- All four files: 1,863 mutants × 13.9 s ≈ 7.2 hours serial.
- Filtering the slowest resource and stack tests out lost no kill on its shard, but saved
  only 18% of a missed mutant's time (22.0 s instead of 26.8 s of tests).

## Not done

The workflow's first run, the full run over the four files, the recorded baseline of
survivors in `src/ops.rs`, `src/units.rs` and `src/num.rs`.
