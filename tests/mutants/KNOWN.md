# Known surviving mutants (fixture)

A fixture for `scripts/mutants.py`: one survivor, recorded when `clamp` began on line 3
of `src/sample.rs`; the run in `run/` reports it 7 lines lower.

| File | Function | Mutation | Source line | Occurrence | Owner | Note |
|------|----------|----------|-------------|-----------:|-------|------|
| `src/sample.rs` | `clamp` | `replace > with >= in clamp` | `if n > top {` | 1 | M12 | fixture |
