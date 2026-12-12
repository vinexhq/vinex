# vinex

Plain-text, reactive calculations that humans and LLMs can both read, write,
diff and trust. Spreadsheets, the way Markdown does documents.

```vinex skip
# vinex 0.1
price   = 29 USD/month
churn   = 4%/month
cac     = 180 USD

ltv     = price / churn   # => 725 USD
payback = cac / price     # => 6.2069 months

table customers
| plan | seats | seat_price: USD/month | mrr = seats * seat_price |
| ---- | ----: | --------------------: | -----------------------: |
| pro  |    12 |                    29 |            348 USD/month |
| team |    40 |                  23.2 |            928 USD/month |

total_mrr = SUM(customers.mrr)  # => 1,276 USD/month
```

The language is defined in [SPEC.md](SPEC.md). This repository holds the
**prototype** implementation in Rust.

## Build

```console
cargo build --release
./target/release/vinex --help
```

## Use

```console
$ vinex eval "1250 * 1.07^12"
2,815.2395

$ vinex eval "PMT(6%/year to %/month, 30 years, 300_000 USD)"
-1,798.65 USD/month

$ vinex calc examples/pricing.vx          # recompute and write `# =>` results
$ vinex calc --check examples/pricing.vx  # CI: exit 3 if results are out of date
$ vinex check examples/pricing.vx         # errors and warnings, writes nothing

$ vinex get examples/pricing.vx ltv payback
ltv = 725 USD
payback = 6.2069 months

$ vinex set examples/pricing.vx churn=3%/month --get ltv
ltv = 966.67 USD    (was 725 USD)

$ vinex get examples/pricing.vx "customers where seats > 20 select plan, mrr"
| plan |             mrr |
| ---- | --------------: |
| team |   928 USD/month |
| ent  | 3,000 USD/month |

$ vinex inputs examples/pricing.vx
```

Every command accepts `--json`. Markdown files work too: only ` ```vinex `
blocks are read and written (`isolated` and `skip` attributes are supported).
`vinex calc --check SPEC.md` recomputes every example in the spec and is part
of the test suite.

## Prototype status

Implemented from the spec:

- exact rational arithmetic, percents, units and unit algebra, currencies and
  `rate` declarations (with `rate-conflict` detection), dates
- value declarations, `fn`, `unit`, `##` sections and descriptions
- tables: typed and unit columns, computed columns, per-row overrides,
  `prev()`, `row()`, `where`, `sort by`, `select`, `limit`, `t[i]`, `t[pred]`
- grids with A1 references and ranges, and `table … excel`, in Excel mode
- error values with codes, locations and hints; cycle detection
- CLI: `eval`, `get`, `set` (including table cells, `--rate`, `--write`),
  `check`, `calc`, `inputs`; Markdown files; `--json`; exit codes
- 73 built-in functions (logic, aggregates, maths, text, dates, `PMT`,
  `PV`, `FV`, `NPV`, `XLOOKUP`, `NUMBER`, `UNITOF`)
- safety (milestone M1a): no crash or hang on any known input; numbers bounded
  to 10^±10000 and rounded to 34 digits past 1,000; dates 0001-01-01 to
  9999-12-31; vinex reads and writes only `.vx` and Markdown files, never
  through symlinks, and replaces files atomically; `calc` and `set --write`
  edits are exact and idempotent; Markdown blocks found per CommonMark; CI on
  Linux, macOS and Windows with fuzzing
- evaluator (milestone M1b): demand-driven and iterative, so long chains of
  values, rows and operators never exhaust the stack; results don't depend on
  evaluation order; cycles and unknown names can't be hidden by `IFERROR`;
  `check` finds misspelled names without evaluating and warns about shadowed
  names; `@name` for the enclosing row in filters; lazy tables; resource
  limits (`--max-steps`, `--max-memory`, `--timeout`) that never change a
  result; performance ceilings enforced in CI
- text safety (milestone M2): UTF-8 with an optional BOM; UTF-16/UTF-32 and
  invalid bytes reported with their location; bidi, line-structure, tag and
  invisible characters refused in code and comments (Trojan Source) and
  escaped in all output; names normalised to NFKC; `confusable-name`
  (including look-alikes of built-ins, units and keywords) and `case-name`
  warnings
- language core and JSON contract (milestone M3a): every `--json` output has
  one envelope, value shape and diagnostic shape (`"schema": 1`), described by
  [schema/v1.json](schema/v1.json) and validated by the tests; errors and
  warnings in one compiler layout everywhere, located where they started with
  the values and cells they passed through (`cause`); the `convention`
  warning for month and year conversions; small amounts show 3 significant
  digits (`0.015 USD`, `0.0137%`) and huge or tiny ones scientific form
  (`1.60694e60`, `2e-8 USD`); errors and blanks in built-in arguments,
  lookups and conditions follow one rule; `check --overrides`; `A:A` and
  `1:1` ranges; ISO 4217 currencies
- built-in semantics (milestone M3b): every built-in has one written meaning
  (SPEC §13) and is characterised against an independent reference in
  `tests/builtins/*.vx`: Microsoft's documented results, a vinex rule citing
  its spec section, or a closed form that `scripts/oracle.py` (Python,
  standard library only) recomputes without vinex's code. Finance with units
  and a payment period (`FV(6%/year, 10 years, -100 USD/month)` is
  `15,816.95 USD`), text functions on raw values (`LEN(1234567)` is `7`),
  `FLOOR` and `CEILING` (`s·⌊x/s⌋`, `s·⌈x/s⌉`: `FLOOR(-2.5, 2)` is `-4`), the
  `DATE` year rule, text ordering, and Excel mode's coercions (`TRUE`/`FALSE`,
  dates as serials on Excel's calendar, the reference rule)

Not built yet:

- `import` between files, `vinex fmt`, `explain`, `add`, `delete`, `query`
  (use `get` with a table expression), `fx update`, the MCP server
- Excel and CSV import/export
- `OFFSET`, `INDIRECT`, `INDEX`, `MATCH`, `VLOOKUP`, `HLOOKUP`, the
  conditional aggregates (`SUMIFS`, …), most statistics,
  `IRR`/`XIRR`/`RATE`/`NPER`, and a few text and date functions
- irrational results (`SQRT(2)`, `LN`, fractional powers) are accurate to
  about 16 digits instead of 34; they are flagged as inexact (M8)
- `--precision` / `--exact`
- per-row conditional aggregates and lookups are O(rows²) (`SUMIFS`, `XLOOKUP`
  over the same table; indexes come in M8)

## Test

```console
cargo test
python3 -I scripts/oracle.py --check tests/builtins/
```

The first runs every test, including the spec's examples and the built-ins'
characterisation files; the second recomputes those files' closed-form
references independently.

## Licence

Copyright © 2026 The vinex contributors.

The code is licensed under either the [MIT licence](LICENSE-MIT) or the
[Apache License 2.0](LICENSE-APACHE), at your option. The specification,
[SPEC.md](SPEC.md), is licensed under
[CC BY 4.0](https://creativecommons.org/licenses/by/4.0/). The third-party
software in the release binaries, with its licences, is listed in
[THIRD-PARTY-NOTICES.txt](THIRD-PARTY-NOTICES.txt).
