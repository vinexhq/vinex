# Adversarial review of SPEC.md (vinex v0.1)

## Draft 2 re-review (2026-12-07)

Draft 2 resolves every finding from the draft 1 review below except where
noted here. All worked numbers still check out, including the new ones: the
seat change to 14 gives 4,334 USD/month, the grid sums to 331, and the loan
example gives -1,798.65 USD/month. All `isolated` blocks are self-contained
and would evaluate cleanly under the rules as written.

### Third pass (2026-12-07, after the draft 2 revision)

All thirteen items below are resolved. Excel Tables import as `table … excel`
in Excel mode; `??` accepts a signed right operand; cell counting uses the
header; formula cells cannot carry comments; a heading ends a description
block; Appendix B is now `isolated` with an inline rate and evaluates cleanly;
headers accept `percent_unit`; forward self-references are runtime cycles;
column names follow the sheet mangling rule; `nper` with a dimensionless rate
is an `arg` error; stdin uses the current directory as root; `set --force` on
a computed cell writes an override; the review reference is gone.

Three leftovers from those edits:

1. §12.1 still says `cycle` is runtime "only through `OFFSET`/`INDIRECT`",
   but §6.6 now also lists self-table indexing with a computed index.
2. §12.1 says `blank` is an error "outside a grid"; §9.7 and §13.1 now say
   "outside Excel mode", which includes `excel` tables.
3. §16.4 puts the mismatch comment above the cell, which works for grids.
   In an `excel` table a cell cannot carry a comment, so say the comment goes
   after the row and lists the mismatching columns.

### Items from the draft 2 re-review (all resolved)

1. **Excel Tables in the faithful pass use strict semantics.** §16.2 says the
   faithful pass reproduces Excel exactly and puts every sheet in Excel mode
   except Excel Tables, which become strict `table` blocks. A calculated
   column such as `=[@qty]*[@price]` over a blank or text cell gives 0 in
   Excel and a `blank` or `type` error in vinex. Either import Excel Tables
   in Excel mode too (a table attribute, or a grid with a table shape) or
   route them through the same mismatch comment as grid cells.

2. **The right operand of `??` cannot be negative.** With `??` at level 2,
   the grammar is `coalesce = postfix { "??" postfix }`, so `x ?? -1` is a
   parse error and needs `x ?? (-1)`. Also `x ?? 2 * 3` is `(x ?? 2) * 3`,
   the opposite of JS and C#. The tight binding is a deliberate choice that
   makes the §9.5 example read well, but allow a unary on the right side and
   add a hint for the parse error.

3. **Trailing row comments and cell counting.** §9.1 allows a comment after
   the final `|`, and a comment may itself contain `|`. The parser can only
   tell the final `|` from a cell delimiter by using the header's column
   count. Say that, and say what happens when a row has fewer or more cells
   than the header.

4. **`#` inside formula cells.** `#` is now literal inside cells, so
   `| = seats * 2 # note |` is a parse error in the expression. State that
   formula cells cannot carry comments and point to the row comment.

5. **A `##` heading between a comment and a declaration.** §4.2 says headings
   are never part of a description, but not whether a heading ends the
   description block. With `# note` above `## Assumptions` above `price`,
   is "note" the description of `price`?

6. **Appendix B is never checked.** The flagship example is `skip` because
   it imports `fx.vx`. Replace the import with an inline `rate EUR = 1.08 USD`
   so it can be `isolated` and `vinex check SPEC.md` actually exercises it.

7. **Percent column headers.** §9.2 allows `churn: %` and the grammar allows
   only a bare `"%"` in a header, but `percent_unit` elsewhere allows
   `%/month`. A `churn: %/month` column is the natural form for the §3
   example. Use `percent_unit` in `header_cell`.

8. **Forward self-references in tables.** §9.5 allows
   `sales[row() - 12].revenue`, and the index is a runtime value. A forward
   reference such as `row() + 1` creates a cycle that cannot be found
   statically. §6.6 describes runtime cycles only for grids; extend it to
   self-table indexing.

9. **Column-name mangling on import.** §16.2 gives a mangling rule for sheet
   names but not for Excel Table column names, which commonly contain spaces
   and punctuation. Say the same rule applies.

10. **`nper` as a time quantity with a dimensionless rate.** §13.2 covers the
    case where the rate has a period. `PMT(0.5%, 30 years, loan)` is
    unspecified; presumably an `arg` error with a hint.

11. **Project root for stdin.** §14.6 defines the root as the directory of
    the file on the command line. With `-` there is no such directory.

12. **`vinex set` on a computed cell.** The new cell targets cover data
    cells. Whether `--force` on a computed cell writes a `=` override is not
    stated.

13. **Status line references `REVIEW.md`.** Remove before publishing.

### Resolved from draft 1

Contextual keywords replace the reserved list; `##` headings separate banners
from descriptions; `#` is literal in cells; cell-shaped names are ordinary
outside grids; `fmt` is the only realigning command; `n * 1 day` is the unit
idiom; typed computed columns never convert currencies; grids evaluate lazily
with runtime cycles; imports are confined to a project root; the Markdown
fence attributes `isolated` and `skip` let the spec check itself; `DAYS`
returns days; unit algebra on `*` and `/` is defined; temperatures are
deferred; rates are bidirectional with `rate-conflict`; `to` and `??`
precedence are fixed; predicate errors fail the expression; `%` is a column
unit; rationals cap at 1,000 digits; data cells accept `,` grouping; stale
annotations warn on every read; finance functions have unit rules; `prev`
takes a lag; cells can be set and rows deleted; the pragma is inserted by
tools; exit codes are defined; `IF` requires bool and text compare is
case-sensitive; grids have a full Excel mode; `^` associativity and postfix
`%` are mapped; unit inference moved to the readable pass with a fallback;
verification handles `TODAY()`, zero, missing and error values; export has a
full mapping and a renaming rule; all the smaller items.

---

# Draft 1 review (2026-12-07, superseded)

Reviewed 2026-12-07.

The spec is internally coherent on its arithmetic. Every worked number in §3,
§9.5, §14.2 and Appendix B checks out, including the 326-day tenure and the
EUR conversion. The problems are in rules that contradict each other, rules
that the spec's own examples violate, and claims that the design cannot
deliver. Findings are ranked by how much they would hurt.

## 1. Contradictions the spec's own text or examples violate

1. **A reserved word is used as a parameter.** §4.3 reserves `rate`, yet §6.2
   declares `fn with_tax(amount, rate)`. Beyond the example, `rate`, `limit`,
   `select`, `unit` and `to` are among the most common names in financial
   models. Consider making table operators and declaration keywords contextual
   rather than reserved identifiers.

2. **Section banners become descriptions.** §4.2 says a comment block directly
   above a declaration is its description. In Appendix B the line
   `# ---- Assumptions ----` sits directly above `price`, so `vinex inputs`
   would describe `price` as "---- Assumptions ----". Same for the unit
   economics and customers banners. Either add blank lines in the example or
   exclude banner-shaped comments from the rule.

3. **Comment rule breaks table rows.** §4.2 says `#` starts a comment anywhere
   outside a string, but §9.1 and the grammar allow a row comment only after
   the final `|`. A bare-text cell such as `Item #3` swallows the rest of the
   row under the first rule. Pick one rule and state that `#` in bare text
   must be quoted.

4. **Cell-shaped names are both forbidden and merely warned.** §10 says
   top-level names "cannot be shaped like a cell reference", then says `check`
   warns. The grammar lists `CELL_REF` as a global primary, so `Q1`, `Q4`,
   `H2` and `FY27` would lex as cells everywhere. Those are exactly the names
   finance users reach for. Restrict cell tokens to grid blocks and the
   `grid.` member position.

5. **Alignment versus one-line diffs.** Principle 4 promises one-line diffs,
   `fmt` aligns the `=` column and table columns, and §14.6 says writing
   commands touch only the lines they target while listing `fmt` among them.
   Adding a longer name or a wider computed value forces realignment of every
   neighbouring line. The `vinex query` example in §14.2 is itself
   misaligned. Decide whether alignment or minimal diffs wins and say so.

6. **Units only after literals, but §8.4 writes `date + n days`.** Under §8.3
   a unit may follow only a numeric literal, so `n days` with a name is a
   parse error. There is also no stated way to attach a unit to a computed
   number. Document the idiom, probably `n * 1 day`, or allow a unit suffix
   on any primary.

7. **Typed computed columns convert, currencies never convert.** §9.2 says
   `name: unit = expr` converts the result to the unit. §8.5 says currencies
   never convert implicitly even when a rate is known. Which rule applies when
   the expression yields EUR and the header says USD?

8. **Static graph versus INDIRECT and OFFSET.** §6.6 builds the dependency
   graph statically and reports cycles statically. §10 allows `INDIRECT` and
   `OFFSET` in grids, which make dependencies runtime values. Say that grids
   are evaluated lazily and that cycles through them are runtime errors, or
   drop those two functions.

9. **"Safe without sandboxing" versus import.** §6.5 allows relative paths
   with `..`, and §12.3 echoes the offending source line in error messages. A
   hostile file can import any readable file and leak its first line through a
   parse error, including over MCP. Forbid traversal above the root file's
   directory, or stop echoing source from imported files.

10. **The spec fails its own checker.** §14.5 says all `vinex` blocks in a
    Markdown file share one namespace. SPEC.md redefines `price`, `ltv` and
    `customers` in several blocks and contains intentional errors, so
    `vinex check SPEC.md` would fail. Add a per-block opt-out such as a fence
    attribute (` ```vinex example `).

## 2. Semantics that are underspecified in ways that will bite

1. **Unit algebra on multiplication.** §8.3 covers only identical units
   cancelling. Define what `2 min * 60 km/h` yields, whether `km*m`
   normalises, and what `SQRT` does with an odd exponent.

2. **Kelvin is ambiguous.** `20 degC - 15 degC` yields `5 K` as a difference,
   but `0 degC to K` yields an absolute 273.15 K. The same unit means two
   things, so `5 K to degC` has two answers. Introduce a delta unit or state
   the rule.

3. **Rates.** State whether `rate EUR = 1.08 USD` is bidirectional, what
   happens when two equal-length paths disagree, and what happens when two
   imports, or an import and the importing file, declare the same rate or
   unit.

4. **Precedence of `to` and `??`.** With `to` at level 7,
   `a to km + b to km` is a parse error, and `d to km * 2` is ambiguous
   between a unit expression and multiplication. With `??` below comparison,
   `seats ?? 0 > 20` parses as `seats ?? false`, the opposite of what every
   author wants. Consider making `to` a postfix on primaries and moving `??`
   above comparison.

5. **Errors inside predicates.** §9.6 keeps rows where the predicate is
   `true`. §12.2 says any operation on an error returns the error. If one row
   has a blank date, does `where since > d` drop that row or fail the whole
   table? Both readings are defensible and they produce different totals.

6. **Bare numbers in a `: percent` column.** §9.2 lists `percent` as a type,
   not a unit, so whether a bare `4` means 4% or 400% is undefined. Treating
   `%` as the column unit resolves it.

7. **Exact rationals have no size bound.** A compounding column over hundreds
   of rows produces numerators with thousands of digits. Define a digit cap at
   which values become inexact decimal128, otherwise the step and memory
   limits are the only guard.

8. **Display output is not valid input.** §11.2 writes `4,276` but §4.4
   accepts only `_` as a digit separator. An agent that pastes a result from
   `vinex query` into a data cell gets bare text, silently. Since `.` is
   always the decimal point, accepting `,` as a thousands separator in
   literals costs nothing.

9. **Stale annotations are a trust hazard for the primary audience.** The
   parser ignores them, but a model reading the raw file will not. Consider
   having `vinex_get` and the other MCP tools refuse or warn when annotations
   are stale.

10. **Finance functions and units.** §13 says all functions propagate units
    "as described in §8.3", but §8.3 describes only `SUM`, `SQRT`, `LN` and
    `EXP`. Users will write `5%/year` and call `PMT`. Say what the rate
    argument must be and what unit the result carries. Relatedly, `DAYS(a, b)`
    under Excel semantics returns a plain number while `a - b` returns `days`,
    so the two are not comparable.

11. **Lag greater than one.** `prev` looks back one row only. Seasonality and
    trailing-twelve-month figures need `table[row() - 12].col`, and whether a
    computed column may name its own table is not stated.

12. **No way to edit a table cell or delete a row.** The CLI and MCP surface
    has `add` but no update or delete, and `set` syntax for cells is absent.
    Tables hold most of the inputs in any real model. Also unstated: whether
    `vinex set` can target a `rate` line.

13. **Optional version pragma.** Assuming the latest version when the pragma
    is absent breaks the reproducibility promise the moment semantics change.
    Have `fmt` insert it.

14. **Exit code 1 on any error value.** A file with a deliberate `IFERROR`
    fallback or an illustrative `bad = 1 / 0` fails CI forever. Count only
    unhandled top-level errors, and define precedence between exit codes 1
    and 3 when both apply.

15. **`IF` with a non-boolean condition and text equality.** Neither says
    whether `IF(seats, ...)` is a type error nor whether `"a" == "A"`. Excel
    says truthy and true respectively; the no-coercion rule implies the
    opposite. State both.

## 3. Excel claims that the current rules cannot meet

1. **No-coercion rules defeat the faithful pass.** Real workbooks are full of
   `=A1+30` on dates, `=TRUE+1`, `=IF(A1, ...)` on numbers, text cells
   holding digits, `=A1=""` tests against blanks, and `SUM` over ranges
   containing text. Excel also compares text case-insensitively, and `&`
   formats numbers with General format. Grids relax only blank handling.
   Every one of those will fail verification. Either widen the Excel-mode
   relaxations inside grids or specify the fallback when a converted formula
   does not match.

2. **Operator mapping is incomplete.** Excel's `^` is left-associative, so
   `=2^3^2` is 64 in Excel and 512 in vinex. Excel's postfix `%` operator
   (`=A1%`) has no vinex form. Neither appears in the §16.2 table.

3. **Unit inference from number formats will produce mismatches.** A subtotal
   formatted as currency added to an unformatted input is a `unit-mismatch`.
   Say what the importer does when inference breaks verification, presumably
   drop the inferred unit for that region and warn.

4. **Verification against cached values has holes.** Replacing `TODAY()` with
   the import date guarantees mismatches against values cached on the save
   date; use the workbook's last calculation date instead. Also handle
   missing cached values, cached error values, and a relative tolerance
   against zero.

5. **Export cannot be total.** §1 says any `.vx` exports. Excel defined names
   are case-insensitive and may not look like cell references, so `Revenue`
   and `revenue` collide and `Q1` is illegal. There is no mapping given for
   `fn`, `where`, `sort by`, `prev`, or `to`. List what is lossy or
   unexportable.

## 4. Smaller items

- The grammar's `postfix` rule lacks `"." CELL_REF`, so `grid.B2` does not
  parse as written.
- `bp` is a unit in §8.3 but absent from the `percent` grammar rule, while
  `‰` is present in both.
- The `# =>` sequence on a standalone comment line is undefined.
- §14.6 allows one million table rows but caps files at 50 MB; the two cannot
  both hold.
- JSON reports `exact: true` next to a `value` string truncated to 34 digits.
  Document that `fraction` is authoritative.
- JSON encoding of the percent display hint is unspecified.
- `TEXT` is in the standard library, but §17 says no format language exists in
  v0.1.
- Sheet names mangled to identifiers (`sheet2`) can collide; define the
  mangling and collision rule.
- `VALUE` does not say which number syntax it parses.
- The canonical example in Appendix B shadows top-level `price` with a column
  of the same name, so the flagship file emits a shadowing warning under §9.5.
