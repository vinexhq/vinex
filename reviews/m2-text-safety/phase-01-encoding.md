# Phase 1: Encoding

- **Reviewer:** Claude Opus 5.5 (fresh agent, adversarial)
- **Commits:** 1576064..2a19126 (diff `git diff 7469f3f..2a19126`)
- **Date:** 2026-12-09

## Changes
- SPEC.md (modified: §4.1, §12.1, §14.6)
- plans/m2-text-safety/phase-01-encoding.md (modified)
- src/files.rs (modified: `decode`, `File::bom`, `from_text`, `apply`)
- src/main.rs (modified: `file_error` renders `FileError::Encoding`)
- src/markdown.rs (modified: BOM skip removed)
- tests/text.rs (new: M2 acceptance test, `PENDING`)

## Gates
- [x] test + clippy + fmt passed at 2a19126 (re-run by the reviewer; `calc --check SPEC.md` ok)

## Checklist
- [x] Delivers what the phase file asks for (cases 1–5, 23; guards 14, 15, 18, 21, 22)
- [x] TDD compliance — each commit carries its tests; PENDING shrinks per commit (1, 5 in
      fb96d06; 2, 3, 4 in 2a19126). Red runs can't be seen from history.
- [x] Matches SPEC.md (and the spec was updated where behaviour changed) — one nit (N1)
- [ ] Edge cases: blank, empty, zero, negative, huge, malformed, unicode — see S1
- [x] Errors: right code, location and hint
- [x] No panics on user input; no unbounded recursion or quadratic paths on large files

### What was tried and held

Built at 2a19126 and run in `/tmp/vx-m2-p1/`:

- BOM: `.vx` `calc` inserts the version line after the BOM (LF and CRLF files); BOM-only
  file → BOM + `# vinex 0.1\n`; BOM + `\n`; Markdown with the fence on line 1 after a BOM
  (`check`, `calc`, parse error at `2:5` / `4:5` correct); `calc -`, `calc --check -`
  (exit 0 / 3 with `--json`), `set f x=5 --write`, `set - x=5 --write` (BOM on stdout);
  `get`, `eval -f`, `inputs` all accept it. A parse error on line 1 after a BOM is at `1:5`,
  not `1:6`. `calc --check` on an up-to-date BOM file exits 0 and doesn't rewrite.
- Invalid UTF-8: CRLF line (`2:7` after `é`), BOM + `0xFF` (`1:5`, and `1:1` right after the
  BOM), truncated 3-byte sequence at EOF (`0xE2` at `1:6`), overlong `C0 AF`, UTF-8-encoded
  surrogate `ED A0 80`, `F4 90 80 80` (> U+10FFFF), lone `EF BB` (truncated BOM → `1:1`),
  tab, lone CR mid-line (counted in the line, consistent with `from_text`). Every command
  (`check`, `calc`, `set --write`, `get`, `eval -f`, `inputs`, `--json` for each) exits 1
  with the located `parse` error, prints no file text, and leaves the file byte-identical;
  `calc ok.vx bad.vx` writes the good file and not the bad one.
- UTF-16 with BOM (LE, BE, Markdown) and BOM-less `x 00 y 00` / `00 x 00 y`: 1:1 + hint,
  nothing else printed. No false positive found: the pattern needs a NUL, which no UTF-8 text
  file contains.
- No panic path in `decode`: `valid_up_to ≥ 3` whenever the BOM prefix is present, and
  `bytes[at]` exists whenever decoding failed.
- 50 MB inputs (debug): 8,000,000 lines + `0xFF` 0.24 s; one line of 25 M `é` + `0xFF`
  0.07 s; 49,000,000 empty lines + `0xFF` 1.40 s (the `matches('\n')` count; linear, fine);
  `calc` on the 50 MB bad file 0.25 s and unchanged.

## Findings

### S1 — should-fix: UTF-32 and BOM-less UTF-16 not starting with Latin-1 are accepted, echoed and written into

- **Where:** `src/files.rs` `decode`; SPEC §4.1; design §3 non-goal "Encodings other than
  UTF-8/UTF-16 (reported as invalid UTF-8)".
- **Scenario:**
  - `python3 -c "open('u3.vx','wb').write('x = 1\nsecret = 2\n'.encode('utf-32-le'))"`;
    `vinex check u3.vx` → exit 1 with three `unexpected character \u{0}` errors whose
    source lines print the whole file (`s\u{0}\u{0}\u{0}e…`, i.e. `secret`). `vinex calc u3.vx`
    → "failed, 3 error(s), added the version line" and the file is now a UTF-8 pragma line
    followed by UTF-32 text (mixed encodings). UTF-32 BE (`00 00 00 x`) the same.
  - `'中 = 1\nsecret = 2\n'.encode('utf-16-le')` (BOM-less; bytes `2D 4E 20 00 …`): not
    detected (the first four bytes aren't `x 00 y 00`), every byte is valid UTF-8, so
    `check` prints `-N \u{0}=\u{0}…` and the `secret` line; `calc` inserts a UTF-8 line into
    the UTF-16 file. Same for UTF-16 BE `中`.
  - `'x'.encode('utf-16-le')` (`78 00`, 2 bytes, below the 4-byte rule): accepted, `x\u{0}`
    printed.
  - Expected (design): other encodings are refused as not UTF-8, nothing printed, never
    written. ASCII-range UTF-32 can never be "invalid UTF-8" byte-wise, so the design's
    claim can't hold with the current rule.
- **Not a regression** (pre-M2 behaves the same); the phase's guarantee "nothing printed,
  never written" just doesn't cover these encodings.
- **Fix:** treat a NUL byte as "not UTF-8 text" in `decode`: a NUL in the first four bytes →
  `this file is UTF-16 or UTF-32; vinex reads UTF-8` at 1:1 (hint `save it as UTF-8`); a NUL
  anywhere else → `error[parse]` at its location (`NUL byte: this isn't UTF-8 text`).
  Design §1.1 already makes C0 controls errors in code and comments, so only Markdown prose
  changes. This is user-visible (SPEC §4.1 rule), so it needs the human's sign-off as a
  design deviation; if declined, amend the design's non-goal to say UTF-32 and BOM-less
  non-Latin UTF-16 are not detected.

### S2 — should-fix: a crash in a pending case keeps the acceptance test green

- **Where:** `tests/text.rs` `run_case` / `m2_acceptance`.
- **Scenario:** `run_case` turns any crash into `Err`, and `(true, Err(_)) => Ok(())`
  accepts it as "still fails". If phase 2 makes the lexer panic on U+200C, case 9 (pending)
  panics and `m2_acceptance` stays green; same for phase 3 and cases 16, 17, 19, 20. In
  `tests/safety.rs` crashes *were* the pending failures; in M2 they never are.
- **Fix:** for a pending case, fail the test when `cx.crashes` is non-empty ("pending case N
  crashed"); only an ordinary assertion failure counts as "still pending". Return the crash
  list separately from `run_case`.

### S3 — should-fix: case 22's ratio is unverified on CI and measured under in-test contention

- **Where:** `tests/text.rs` case 22, `PRE_M2_RATIO = 2.96`; CI runs `cargo test` (debug) on
  ubuntu, macos and windows.
- **Scenario (sensitivity, not an observed failure):** on this machine (10-core M1 Pro) the
  ratio is 2.88 standalone and 2.88 inside `cargo test --test text`. With the CPU
  oversubscribed 2× (`yes > /dev/null` × 20), it rises to 3.12–3.35 (+16%): `names.vx` is
  allocation/memory-heavy, `rows.vx` isn't, so contention doesn't cancel out. The bound is
  4.44, so the margin drops from 54% to about 32% before M2 has changed anything; phases 2–3
  will spend part of the remaining margin legitimately. All ~28 cases run at once in
  `std::thread::scope`, so on a 2–4 vCPU runner case 22 is timed while case 23 checks
  SPEC.md/README/examples and other cases spawn processes. The per-OS ratio (Windows'
  allocator in a debug build especially) has never been measured; "a ratio, so it holds on
  any machine" is an assumption.
- **Fix:** run case 22 after the parallel pool finishes (alone), and print the measured
  ratio (e.g. under `VINEX_TEXT_VERBOSE`, or always on stderr with `--nocapture`) so the
  first CI run records the pre-phase-3 ratio on each OS; if any OS exceeds 2.96 noticeably,
  take the maximum as the baseline before phase 3 lands.

### N1 — nit: §14.6 says "at the first byte that isn't", but UTF-16 is reported at 1:1

- **Where:** SPEC §14.6, the added paragraph.
- **Scenario:** a UTF-16 LE file `FF FE 78 00 …`: the first non-UTF-8 byte is `FF` at 1:1,
  fine; but a BOM-less `78 00 3D 00` is valid UTF-8 byte-wise and still reported at 1:1 as
  UTF-16, contradicting "at the first byte that isn't".
- **Fix:** "is `error[parse]` (exit 1, [§4.1](#41-files))" and leave the location rule to §4.1.

### N2 — nit: no test pins a second BOM or a diagnostic column on line 1 after a BOM

- **Where:** `tests/text.rs` case 1, `src/files.rs` tests.
- **Scenario:** `printf '\xEF\xBB\xBF\xEF\xBB\xBFx = 1\n'` → `1:1: error[parse]: unexpected
  character \`﻿\`` with the raw U+FEFF in the message and source line (invisible). Behaviour
  is acceptable for phase 1 (design §1.1 makes U+FEFF after the start an invisible
  character, phase 2 territory), but phase 2's plan doesn't mention U+FEFF, so nothing makes
  sure it becomes `U+FEFF` / `\u{feff}`. Likewise `﻿ x = )` → `1:5` is right but only
  pinned indirectly (case 3's decode column, the Markdown BOM test).
- **Fix:** add to phase 2's plan (or case 15c) "a second BOM is `error[parse]` naming
  U+FEFF, shown as `\u{feff}`", and one unit test that a parse error on line 1 after a BOM
  is at column 5.

## Verdict

**CHANGES REQUESTED** — no blockers; three should-fix items (S1 needs a human decision on the
rule, S2 and S3 are test-harness fixes).

## Resolution
- S1: fixed in f07d02e — NUL in the first four bytes (or a UTF-16 BOM) → 1:1 "UTF-16 or UTF-32"; NUL elsewhere → located `parse` naming U+0000; SPEC §4.1/§14.6 and design §1.4/§3 updated; unit tests + case 4 (UTF-32 LE/BE, located NUL).
- S2: fixed in 8c41261 — `run_case` returns `Run::{Passed, Failed, Crashed}` and a crash fails the test even for a pending case (unit test `a_crash_fails_the_test_even_in_a_pending_case`). Not changed in `tests/safety.rs`/`tests/evaluator.rs`: their `PENDING` lists are empty (M1a/M1b done), and there a pending case's expected failure was a crash by design.
- S3: fixed in 8c41261 — case 22 runs alone after the parallel pool and always prints its ratio on stderr (uncaptured); phase file notes that the first CI run records per-OS ratios and the bound is adjusted then if needed.
- N1: fixed in f07d02e — §14.6 leaves the location rule to §4.1.
- N2: fixed in 8c41261 — case 1 pins `1:5` after a BOM (seen failing with `1:6`); pending case 15c pins a second BOM and a mid-file U+FEFF (`error[parse]` naming U+FEFF, shown `\u{feff}`), added to phase 2's plan.
