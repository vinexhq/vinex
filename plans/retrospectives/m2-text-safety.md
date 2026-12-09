# Retrospective — M2: text safety

- **Date:** 2026-12-09
- **Design:** `plans/m2-text-safety.md` (signed off after two adversarial review rounds)
- **Phases:** encoding · characters and identifiers · look-alike names
- **Outcome:** every case in `tests/text.rs` passes; no new diagnostic on SPEC, README or
  examples; 0 `confusable-name` hits and 11 genuine `case-name` duplicates over 58,858 files.

## What went well

- **Adversarial reviews were essential for a security feature.** Every round found a real
  bypass the author missed: invisible characters admitted by XID, the stretched-string
  attack with bidi as a warning, raw dangerous characters in JSON, ZWJ hiding text next to
  emoji, a decoy name silencing a warning, keyword look-alikes (`truе`), unit plurals.
- **The design-time noise check** (a lesson from M1b) kept the warnings quiet on real files;
  the phase 3 review still found physics names noisy, and the rule was narrowed.
- **Measuring dependency cost before sign-off** (+~400 KB) turned a vague concern into a
  decision.

## What went wrong

- **The design under-specified Unicode.** Two design rounds and every phase review found
  new classes of characters and new places to check. Unicode safety is a long tail.
- **An agent was stopped mid-phase** and couldn't be resumed; a fresh agent had to
  reconstruct its state from commits. It worked because every task was committed.
- **Deviations kept arriving at the end of each phase** for the human to approve — reported
  promptly (per the M1b rule), but many small decisions.

## How to avoid it

| Problem | Concrete action |
|---------|-----------------|
| Unicode long tail | For text-handling features, the design review gets a checklist of known attack classes (UTS #39, UTS #55, Trojan Source, default-ignorables, NFKC collisions, emoji sequences) |
| Lost agent context | Keep committing per task; phase files keep a "where it stands" section an agent can resume from |
| Many small approvals | Bundle a phase's deviations into one yes/no with a recommendation (done since M1b phase 2) |

## Process changes adopted

- None new; the M1b rules (end-of-phase deviation reports, design-time noise checks,
  differential runs against the pre-phase commit) were applied and worked.
