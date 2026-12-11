# Known surviving mutants

Mutation testing (`cargo-mutants`, configured in `.cargo/mutants.toml`) runs on
`src/functions.rs`, `src/ops.rs`, `src/units.rs` and `src/num.rs`: weekly in CI
(`.github/workflows/mutants.yml`), and in full at M3b and M12. Every surviving mutant is
killed by a test, excluded in `.cargo/mutants.toml` as equivalent (with its reason), or
recorded below with the milestone that owns it. Roadmap §3: at M12 none is left here.

`scripts/mutants.py` compares a run with this file and fails on a survivor that is
neither excluded nor recorded:

```bash
python3 -I scripts/mutants.py --known mutants/KNOWN.md mutants.out
```

Rows are keyed without line or column numbers, so edits elsewhere don't invalidate them.
*Mutation* is cargo-mutants' description without its `file:line:col:` prefix; *Source
line* is the mutated line, trimmed; *Occurrence* is the 1-based index of that line among
identical trimmed lines of the same function. A `|` in a cell is written `\|`. The
script prints new survivors as rows ready to paste here.

## Last full run

No full run recorded yet.

## Survivors

| File | Function | Mutation | Source line | Occurrence | Owner | Note |
|------|----------|----------|-------------|-----------:|-------|------|
