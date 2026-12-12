#!/usr/bin/env python3
"""Performance cases from roadmap §3 (plans/roadmap-0.1.md).

Usage: python3 scripts/perf.py <path-to-vinex> [--enforce TARGET]

Generates each case into a temporary directory, runs it with a timeout and
prints a Markdown table of the results: seconds, "timeout", "exit N" or
"wrong output". Every case runs under vinex's default resource limits and
must exit 0.

Report-only by default: always exits 0. With `--enforce TARGET` (a target
triple, e.g. aarch64-apple-darwin), exits 1 unless every case exits 0
with the output expected and every timed case takes at most its limit on
TARGET. Standard library only.

Limits come from what TARGET's CI runner was seen to take, not from a
laptop: shared GitHub runners vary from job to job.

- OBSERVED[TARGET][case] is (median, worst): the times this script printed
  for the case on TARGET's CI perf job, over the runs named above OBSERVED.
- A timed case's limit is the least of 3x its median (roadmap §3: at most
  3x its recorded baseline), 1.5x its worst (headroom over the noise seen)
  and, for a ROADMAP case, its roadmap §3 ceiling; never under MIN_LIMIT_S,
  below which a time is mostly starting the process.
- A case not in OBSERVED[TARGET] (a new case, or a new target) is held to
  its provisional ceiling in CEILINGS until its times are recorded.

Noise:
- Every case runs once. Then each timed case over its limit runs up to
  RETRIES more times, keeping its fastest time. The retries come after all
  the other cases, minutes later: a slow spell on a shared runner lasts
  minutes (retried at once, 10,000 MAX over 100,000 numbers stayed at
  42.3 s on Windows, 3.7x its fastest time there). A real slowdown is
  slow every time.
- On a NORMALISED target (macOS), the whole job runs faster or slower
  from one runner to the next (its cases' median of time / median ran
  from 0.6 to 1.6 on the macOS jobs seen; at most 1.35 on Linux and 1.15
  on Windows). There the runner's speed is measured without vinex, so
  that a slower vinex can't raise its own limits: a fixed Python
  workload (`bench`), timed before and after the cases, the faster of the
  two over BENCH_REF[TARGET]. Its limits are multiplied by that speed,
  kept between 1 and SPEED_CAP. The roadmap §3 ceilings hold as they
  are, except those in SCALED_CEILINGS[TARGET]: only balance.vx's 10 s on
  aarch64-apple-darwin, checked against the time divided by the speed
  (human decision on PR #9). Until BENCH_REF has TARGET, the speed is 1.

To update OBSERVED, collect the "times measured" and "speed" lines of
each enforcing perf job over the last ~20 CI runs; for each case take the
median and the worst, on macOS the worst of time / the speed applied (at
least 1). To update BENCH_REF, take the median over those jobs of the
benchmark's seconds / the cases' speed (the "speed" line has both).
"""

import itertools
import os
import random
import re
import statistics
import subprocess
import sys
import tempfile
import time

TIMEOUT_S = 120

# Provisional ceilings, in seconds, by case file: the limit on a target
# whose times for the case aren't in OBSERVED yet. The ROADMAP cases'
# ceilings are roadmap §3's, and cap their limit on every target.
CEILINGS = {
    "share.vx": 2.0,
    "balance.vx": 10.0,
    "grid.vx": 2.0,
    "decls.vx": 3.0,
    # Not from the roadmap: whole-column ranges stay linear (M3a phase 5
    # review S3; quadratic, they ran out of memory at 10,000 rows).
    "gridshare.vx": 2.0,
    "gridsparse.vx": 2.0,
    # Not from the roadmap (M3a phase 6): the rate graph is built and checked
    # in near-linear time, and a convention warning costs once per column.
    "rates.vx": 2.0,
    "convention.vx": 2.0,
    # Not from the roadmap (M3a phase 7): showing a number costs divisions
    # on its own size, never a gcd or all the digits of 10^±10000 (20 s
    # before, in text and JSON).
    "magnitudes.vx": 5.0,
    "magnitudes_json.vx": 6.0,
    # M3a phase 7 review F1: text made from a list looks through it once,
    # not once per row (35 s before).
    "textlist.vx": 3.0,
    # M3a phase 7 review F8: each value holding a shared list with errors
    # is named once, not once per error (out of memory if it were).
    "holders.vx": 3.0,
    # M3b phase 3: each FIND reads its text once, from its start (N x M:
    # 10,000 cells over one 1,000,000-character text; 5.2 s on a laptop,
    # about 12 s expected on the Windows runner, 2.3x slower). Quadratic,
    # it would take hours.
    "findmany.vx": 30.0,
    # M3b phase 3 review F1: CONCAT counts each part's characters once
    # (48 s before, quadratic past 10 MB; 1.7 s on a laptop, about 4 s
    # expected on Windows).
    "concatmany.vx": 10.0,
    # M3b phase 3 fix re-review R1: a needle longer than the text is not
    # found before a searcher is built over it (6.9 s for 1,000 rows
    # before, so about 70 s for these 10,000; 0.9 s after).
    "findneedle.vx": 10.0,
    # M3b phase 4: XLOOKUP's lists of different lengths fail before an item
    # is read (10,000 cells over a 1,000,000-row table: 2.3 s on a laptop,
    # mostly reading the file; reading the lists, it would run out of
    # steps). And a lookup near the end of a column costs a step per item
    # (1,000 cells over 100,000 rows).
    "xlookuplengths.vx": 15.0,
    "xlookupmany.vx": 15.0,
    # M3b phase 4 review F2: XLOOKUP counts the keys it compares, so 10,000
    # early matches in a 1,000,000-row column fit the step budget (it was
    # `resource` after 7.3 s, counting both lists per call; 3.6 s after on
    # a laptop).
    "xlookupearly.vx": 15.0,
    # M3b phase 4 review F3: COUNT counts a column in place, without
    # copying it, so 1,000 cells each counting a 1,000,000-row column with
    # their own `k` take 3.3 s on a laptop (24.5 s before).
    "countmany.vx": 10.0,
    # M3b phase 4 review F6: SUM reads in place and adds whole numbers of
    # one unit as machine integers, about 39 ns an item (221 ns before,
    # 2.5 times the ~90 ns a step the budget assumes): 100 cells each
    # summing a 1,000,000-row column with their own `k`, 5.6 s on a laptop
    # (24.0 s before).
    "summany.vx": 15.0,
    # M3b phase 5: WEEKDAY, EDATE and EOMONTH columns over 1,000,000 dates
    # (4.0 s on a laptop, half of it reading the file), and sorting
    # 1,000,000 texts by code point, twice (3.9 s).
    "datecols.vx": 10.0,
    "sorttext.vx": 10.0,
    # M3b phase 6: Excel mode. A 100,000-cell text chain in General format
    # (0.2 s on a laptop), SUM over 1,000,000 date cells as serials (1.5 s,
    # mostly reading the file) and 10,000 rows of an excel table each
    # AND(a). And N x M: 10,000 cells each MAX over a 100,000-cell column of
    # text and booleans, skipped one by one in place (2.7 s on a laptop, 1e9
    # items; 12.3 s copying them, before review F5).
    "exceltext.vx": 3.0,
    "excelserials.vx": 6.0,
    "excelmax.vx": 7.0,
    # M3b phase 6 review F5: MIN/MAX and AND/OR/XOR walk a range in place,
    # and MEDIAN selects its middle in place from one list of the numbers
    # (no sort): 10,000 cells each MAX over 100,000 numbers 11.6 s on a
    # laptop (25.7 s before; 1e9 items), 10,000 each OR over 100,000
    # booleans 4.5 s (46.6 s before), 1,000 each MEDIAN over 100,000
    # distinct numbers 3.0 s (35.0 s sorting them before). Ceilings about
    # 2.5 times the laptop, the Windows runner's factor.
    "excelmaxnum.vx": 30.0,
    "excelor.vx": 12.0,
    "excelmedian.vx": 8.0,
    "exceland.vx": 2.0,
}

# The cases whose CEILINGS entry is roadmap §3's ceiling.
ROADMAP = {"share.vx", "balance.vx", "grid.vx", "decls.vx"}
# The roadmap ceilings scaled by the runner's speed, by target: only the
# 1,000,000-row balance on macOS, which exceeded 10 s on slow runners
# alone (11.5 s to 13.3 s with the other cases at 1.2x to 1.6x their
# median). Every other roadmap ceiling, on every target, isn't scaled.
SCALED_CEILINGS = {"aarch64-apple-darwin": {"balance.vx"}}

# (median, worst) seconds by target and case file.
#
# x86_64-unknown-linux-musl and aarch64-apple-darwin: the binaries of the
# release archives (dist profile, thin LTO; musl with mimalloc), timed by
# release.yml's perf job on ubuntu-latest and macos-15, runs 48923614809,
# 48924275738 and 48924921023 (2026-12-12, M4 phase 2). The median is of
# those three jobs. Three jobs show too little of a runner's noise, so the
# worst is the larger of theirs and the median times the case's worst /
# median over the 24 earlier runs below (ci.yml's `cargo build --release`):
# the binary sets the level, the runner the spread.
#
# x86_64-pc-windows-msvc: the binary of the release archive (dist profile,
# static CRT), timed by release.yml's perf job on windows-latest, runs
# 48933367257, 48934115975 and 48934780035 (2026-12-12, M4 phase 3), the
# same way: the earlier runs are ci.yml's perf jobs of runs 48576973567
# (2026-12-10, M3a merged) to 48888565626 (2026-12-11), 24 runs of
# `cargo build --release`. (Those runs gave the earlier Linux and macOS
# entries too, 18 on macOS: on macOS the worst is of time / the job's
# speed, at least 1, and those jobs had no benchmark, so their speed was
# their cases' median of time / median.)
#
# Noisy on Windows: 10,000 MAX over 100,000 numbers (11.3 s to 42.3 s on
# the same code: its limit there guards against hangs and blow-ups only;
# copying the range, its 2.2x regression, is caught on Linux and macOS,
# where its worst is 1.3x and 1.0x its median), a 1,000,000-character
# needle (3.8 s to 10.3 s) and XLOOKUP near the end of 100,000 rows (1.5 s
# to 15.0 s once; held to 3x its median, which a retry is expected to
# meet).
OBSERVED = {
    "x86_64-unknown-linux-musl": {
        "balance.vx": (3.39, 4.14), "concatmany.vx": (1.47, 2.02),
        "convention.vx": (0.58, 0.71), "countmany.vx": (3.28, 4.58),
        "datecols.vx": (4.06, 4.42), "decls.vx": (1.16, 1.46), "exceland.vx": (0.02, 0.03),
        "excelmax.vx": (3.01, 4.32), "excelmaxnum.vx": (17.15, 22.26),
        "excelmedian.vx": (4.03, 5.08), "excelor.vx": (3.86, 5.59),
        "excelserials.vx": (1.48, 1.89), "exceltext.vx": (0.22, 0.27),
        "findmany.vx": (4.84, 6.56), "findneedle.vx": (0.86, 2.24), "grid.vx": (0.38, 0.49),
        "gridshare.vx": (0.71, 0.89), "gridsparse.vx": (0.03, 0.04),
        "holders.vx": (1.02, 1.95), "magnitudes.vx": (0.93, 1.1),
        "magnitudes_json.vx": (1.66, 1.96), "names.vx": (0.37, 0.5),
        "rates.vx": (0.06, 0.09), "share.vx": (0.57, 0.73), "sorttext.vx": (2.84, 3.56),
        "summany.vx": (2.96, 4.42), "textlist.vx": (0.58, 0.98),
        "xlookupearly.vx": (2.57, 3.91), "xlookuplengths.vx": (1.64, 2.06),
        "xlookupmany.vx": (1.89, 4.42),
    },
    "aarch64-apple-darwin": {
        "balance.vx": (6.76, 8.96), "concatmany.vx": (2.85, 3.33),
        "convention.vx": (0.71, 1.53), "countmany.vx": (6.08, 8.02),
        "datecols.vx": (8.35, 10.75), "decls.vx": (1.64, 2.48), "exceland.vx": (0.03, 0.04),
        "excelmax.vx": (4.69, 5.14), "excelmaxnum.vx": (18.94, 23.9),
        "excelmedian.vx": (4.86, 5.65), "excelor.vx": (3.97, 7.8),
        "excelserials.vx": (3.72, 4.36), "exceltext.vx": (0.32, 0.35),
        "findmany.vx": (9.09, 10.14), "findneedle.vx": (2.01, 2.44), "grid.vx": (0.7, 0.96),
        "gridshare.vx": (0.99, 1.33), "gridsparse.vx": (0.07, 0.13),
        "holders.vx": (1.19, 1.57), "magnitudes.vx": (1.9, 2.36),
        "magnitudes_json.vx": (3.19, 3.74), "names.vx": (0.61, 0.98),
        "rates.vx": (0.07, 0.17), "share.vx": (0.87, 1.03), "sorttext.vx": (9.41, 11.77),
        "summany.vx": (9.15, 12.36), "textlist.vx": (0.78, 0.96),
        "xlookupearly.vx": (4.07, 6.12), "xlookuplengths.vx": (2.87, 4.35),
        "xlookupmany.vx": (3.67, 5.11),
    },
    "x86_64-pc-windows-msvc": {
        "balance.vx": (6.74, 8.34), "concatmany.vx": (2.98, 3.19),
        "convention.vx": (1.02, 1.1), "countmany.vx": (6.08, 7.26),
        "datecols.vx": (7.17, 7.91), "decls.vx": (2.23, 2.47), "exceland.vx": (0.03, 0.05),
        "excelmax.vx": (5.58, 6.53), "excelmaxnum.vx": (25.45, 44.46),
        "excelmedian.vx": (4.76, 6.62), "excelor.vx": (5.23, 7.48),
        "excelserials.vx": (2.59, 2.79), "exceltext.vx": (0.44, 0.49),
        "findmany.vx": (12.52, 18.14), "findneedle.vx": (6.27, 10.93),
        "grid.vx": (0.75, 0.91), "gridshare.vx": (1.33, 1.44), "gridsparse.vx": (0.06, 0.08),
        "holders.vx": (1.41, 1.51), "magnitudes.vx": (1.66, 1.8),
        "magnitudes_json.vx": (2.88, 3.14), "names.vx": (0.73, 0.94),
        "rates.vx": (0.11, 0.12), "share.vx": (1.09, 1.17), "sorttext.vx": (6.55, 7.29),
        "summany.vx": (8.19, 9.32), "textlist.vx": (1.11, 1.17),
        "xlookupearly.vx": (5.01, 6.85), "xlookuplengths.vx": (3.59, 4.27),
        "xlookupmany.vx": (3.7, 13.51),
    },
}
BASELINE_FACTOR = 3
HEADROOM = 1.5
MIN_LIMIT_S = 1.0
# Targets whose limits are scaled by the runner's speed (see the docstring).
NORMALISED = {"aarch64-apple-darwin"}
# Seconds `bench` takes on a runner of TARGET's usual speed. Provisional,
# from the three macos-15 jobs that gave OBSERVED (0.507, 0.611 and
# 0.652 s, their cases at 0.80, 1.04 and 1.00 times their medians; the
# median of benchmark / cases' speed); refresh it from more jobs as the
# docstring says.
BENCH_REF = {"aarch64-apple-darwin": 0.63}
SPEED_MIN_S = 0.5
SPEED_CAP = 1.5
# Runs more of a case over its limit, when enforcing (see `main`).
RETRIES = 2


def table_with_share(rows):
    """100,000-row table: prev() running balance plus per-row share of total."""
    out = [
        "# vinex 0.1",
        "table t",
        "| value | balance = (prev(balance) ?? 0) + value | share = value / SUM(t.value) |",
        "| ----- | -------------------------------------- | ---------------------------- |",
    ]
    out += [f"| {i % 97 + 1} |  |  |" for i in range(rows)]
    return "\n".join(out) + "\n"


def running_balance(rows):
    """prev() running balance over `rows` rows."""
    out = [
        "# vinex 0.1",
        "table t",
        "| value | balance = (prev(balance) ?? 0) + value |",
        "| ----- | -------------------------------------- |",
    ]
    out += [f"| {i % 97 + 1} |  |" for i in range(rows)]
    return "\n".join(out) + "\n"


def grid_chain(cells):
    """Grid chain: B1 = 1, B{n} = B{n-1} + 1."""
    out = ["# vinex 0.1", "grid g", "  B1: 1"]
    out += [f"  B{n}: = B{n - 1} + 1" for n in range(2, cells + 1)]
    return "\n".join(out) + "\n"


def many_declarations(count, line_bytes=100):
    """`count` independent value declarations of about `line_bytes` bytes each."""
    out = ["# vinex 0.1"]
    for i in range(count):
        line = f"v_{i:06} = ({i} + 1) * 2 + {i} / 7 - 3"
        pad = line_bytes - 1 - len(line) - len("  # ")
        out.append(line + "  # " + "x" * max(pad, 0))
    return "\n".join(out) + "\n"


def max_range_literals(count):
    """`count` declarations of the largest literal, 10^10000 (memory-heavy)."""
    out = ["# vinex 0.1"] + [f"v{i} = 1e10000" for i in range(count)]
    return "\n".join(out) + "\n"


def nested_values(count):
    """`count` values, each a list holding the one before (deeply nested)."""
    out = ["# vinex 0.1", "v0 = 1"]
    out += [f"v{i} = [v{i - 1}]" for i in range(1, count)]
    return "\n".join(out) + "\n"


def distinct_names(count):
    """`count` distinct names, half of them non-ASCII (M2 look-alike checks)."""
    out = ["# vinex 0.1"]
    out += [f"{'v' if i % 2 == 0 else 'α'}{i} = {i}" for i in range(count)]
    return "\n".join(out) + "\n"


def erroring_inputs(count):
    """`count` inputs whose values are errors (M3a review B1)."""
    out = ["# vinex 0.1"] + [f"x{i} = 1/0" for i in range(count)]
    return "\n".join(out) + "\n"


def error_chain(rows):
    """A `rows`-row prev() chain whose row 1 is an error (M3a case 13)."""
    out = ["# vinex 0.1", "table t", "| a | run = (prev(run) ?? 0) + 1 / a |",
           "| - | - |", "| 0 | |"]
    out += ["| 1 | |"] * (rows - 1)
    return "\n".join(out) + "\n"


def values_reading_one_error(count):
    """`count` values each reading the error `e` (M3a phase 3)."""
    out = ["# vinex 0.1", "e = 1 / 0"] + [f"v{i} = e + {i}" for i in range(count)]
    return "\n".join(out) + "\n"


def grid_column(cells):
    """A grid column of `cells` cells summed with `A:A` (M3a phase 5)."""
    out = ["# vinex 0.1", "grid g"] + [f"  A{i}: 1" for i in range(1, cells + 1)]
    out += ["  B1: = SUM(A:A)", "total = g.B1"]
    return "\n".join(out) + "\n"


def grid_share(rows):
    """A grid's share of total: `Bi: = Ai / SUM(A:A)` down `rows` rows."""
    out = ["# vinex 0.1", "grid g"] + [f"  A{i}: {i}" for i in range(1, rows + 1)]
    out += [f"  B{i}: = A{i} / SUM(A:A)" for i in range(1, rows + 1)]
    return "\n".join(out) + "\n"


def grid_sparse(cells):
    """`cells` cells summing column A of a grid with two numbers in it, a
    million rows apart."""
    out = ["# vinex 0.1", "grid g", "  A1: 1", "  A1000000: 2"]
    out += [f"  B{i}: = SUM(A:A)" for i in range(1, cells + 1)]
    return "\n".join(out) + "\n"


def overrides(rows):
    """A computed column with a per-row override in each of `rows` rows."""
    out = ["# vinex 0.1", "table t", "| a | b = a * 2 |", "| - | - |"]
    out += [f"| {i} | = {i} |" for i in range(rows)]
    return "\n".join(out) + "\n"


def iso_codes():
    """The ISO 4217 codes vinex knows, read from its generated table."""
    here = os.path.dirname(os.path.abspath(__file__))
    with open(os.path.join(here, "..", "src", "iso4217.rs"), encoding="utf-8") as f:
        table = f.read().split("CURRENCIES", 1)[1].split("WITHDRAWN", 1)[0]
    return sorted(set(re.findall(r'\("([A-Z]{3})"', table)))


def rates(count):
    """`count` consistent rates between distinct pairs of every ISO 4217
    currency (loops everywhere), and two conversions that use them."""
    codes = iso_codes()
    pairs = list(itertools.combinations(codes, 2))
    random.Random(1).shuffle(pairs)
    # Sizes 2^i * 10^j: every rate is an exact decimal, so loops agree exactly.
    size = {c: (i % 10, i // 10) for i, c in enumerate(codes)}

    def rate(a, b):
        two, ten = size[a][0] - size[b][0], size[a][1] - size[b][1]
        if two < 0:  # 2^-k = 5^k / 10^k
            m, e = 5 ** -two, ten + two
        else:
            m, e = 2 ** two, ten
        return f"{m}e{e}"

    out = ["# vinex 0.1"]
    out += [f"rate {a} = {rate(a, b)} {b}" for a, b in pairs[:count]]
    out += [f"x = 1 {codes[0]} to {codes[-1]}", f"y = 1 {codes[5]} to {codes[100]}"]
    return "\n".join(out) + "\n"


def convention_column(rows):
    """A computed column converting months to days in each of `rows` rows:
    one `convention` warning."""
    out = ["# vinex 0.1", "table t", "| m: months | d = m to days |", "| - | - |"]
    out += ["| 1 | |"] * rows
    out.append("s = SUM(t.d)")
    return "\n".join(out) + "\n"


def magnitudes(rows):
    """A table of `rows` 61-digit numbers near 10^9900 and 10^-9900, plain,
    in USD and in percent: every one shown in scientific form."""
    rng = random.Random(7)
    out = ["# vinex 0.1", "table t", "| a |", "| - |"]
    for i in range(rows):
        digits = "".join(rng.choice("0123456789") for _ in range(60))
        exp = 9900 if i % 2 == 0 else -9900
        unit = ["", " USD", "%"][i % 3]
        out.append(f"| 1.{digits}e{exp}{unit} |")
    return "\n".join(out) + "\n"


def list_holders(holders, errors):
    """`holders` values each holding one list of `errors` distinct errors."""
    items = ", ".join(["1/0"] * errors)
    out = ["# vinex 0.1", f"x = [{items}]"]
    out += [f"y{i} = [x]" for i in range(holders)]
    return "\n".join(out) + "\n"


def text_of_list(rows, items):
    """A list of `items` items joined to text in each of `rows` rows."""
    out = ["# vinex 0.1", "L = [" + ",".join(["1"] * items) + "]", "table t",
           '| a | s = TEXT(a, "0") & L |', "| - | - |"]
    out += ["| 1 | |"] * rows
    out.append("n = COUNTA(t.s)")
    return "\n".join(out) + "\n"


def find_in_one_text(rows, chars):
    """`rows` cells each looking, from its own start, for a number that a
    `chars`-character text doesn't hold: every one reads it to the end."""
    out = ["# vinex 0.1", 'big = "' + "x" * chars + '"', "table t",
           "| k | at = IFNA(FIND(k, big, k), 0) |", "| - | - |"]
    out += [f"| {i} | |" for i in range(1, rows + 1)]
    out.append("n = COUNT(t.at)")
    return "\n".join(out) + "\n"


def find_long_needle(rows, chars):
    """`rows` cells each looking for one `chars`-character text in a short
    one: the needle is longer than the text, so it isn't searched for."""
    out = ["# vinex 0.1", 'big = "' + "x" * chars + '"', "table t",
           '| k | at = IFNA(FIND(big, "y" & k), 0) |', "| - | - |"]
    out += [f"| {i} | |" for i in range(1, rows + 1)]
    out.append("n = COUNT(t.at)")
    return "\n".join(out) + "\n"


def xlookup_readers(rows, readers, formula):
    """A `rows`-row table `t` (`a`, `b`) and `readers` cells each computing
    `formula` (with `k`, the reader's number) from it."""
    out = ["# vinex 0.1", "table t", "| a | b |", "| - | - |"]
    out += [f"| {i} | {2 * i} |" for i in range(rows)]
    out += ["table r", f"| k | c = {formula} |", "| - | - |"]
    out += [f"| {i} | |" for i in range(1, readers + 1)]
    out.append("n = COUNT(r.c)")
    return "\n".join(out) + "\n"


def concat_multibyte(rows, chars):
    """`CONCAT` of a `rows`-row column of `chars` two-byte characters each:
    past 10 MB, every part counted against the text limit once."""
    out = ["# vinex 0.1", "table t", "| s |", "| - |"]
    out += ["| " + "\u00e9" * chars + " |"] * rows
    out.append("n = LEN(CONCAT(t.s))")
    return "\n".join(out) + "\n"


def date_columns(rows):
    """`rows` dates spread over 2000-01-01…9939 (2,900,000 days from 2000),
    each read by WEEKDAY, EDATE and EOMONTH columns, summed and counted."""
    first = 730120  # 2000-01-01 as a proleptic Gregorian ordinal
    out = ["# vinex 0.1", "table t",
           "| d: date | w = WEEKDAY(d, 2) | e = EDATE(d, 1) | m = EOMONTH(d, -1) |",
           "| - | - | - | - |"]
    for i in range(rows):
        d = date_of_ordinal(first + (i * 7919) % 2_900_000)
        out.append(f"| {d} | | | |")
    out += ["n = SUM(t.w)", "c = COUNT(t.e, t.m)"]
    return "\n".join(out) + "\n"


def date_of_ordinal(n):
    import datetime

    return datetime.date.fromordinal(n).isoformat()


# The least and greatest of `text_sort`'s texts by code point: random texts
# are 3 to 12 of these letters, `A` is a prefix of any that starts with `A`,
# and `é` (U+00E9) is above every other letter.
SORT_LEAST = "A"
SORT_GREATEST = "\u00e9" * 14


def text_sort(rows):
    """`rows` random texts (ASCII letters and `é`) with the least and the
    greatest in the middle, sorted both ways: `first` and `last` read the
    least and the greatest."""
    rng = random.Random(5)
    letters = "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ\u00e9"
    out = ["# vinex 0.1", "table s", "| name |", "| - |"]
    for i in range(rows):
        if i == rows // 2:
            out += [f"| {SORT_GREATEST} |", f"| {SORT_LEAST} |"]
        out.append("| " + "".join(rng.choice(letters) for _ in range(rng.randint(3, 12))) + " |")
    out += ["first = FIRST(s sort by name).name", "last = FIRST(s sort by name desc).name"]
    return "\n".join(out) + "\n"


def excel_text_chain(cells):
    """An Excel-mode text chain: A1 = 1/3, A{n} = A{n-1} & "" (each step
    writes its number, then its text, in General format)."""
    out = ["# vinex 0.1", "grid g", "  A1: = 1/3"]
    out += [f'  A{n}: = A{n - 1} & ""' for n in range(2, cells + 1)]
    out.append(f"last = g.A{cells}")
    return "\n".join(out) + "\n"


def excel_serial(days):
    """The Excel serial of 2000-01-01 plus `days` (2000-01-01 is 36526)."""
    return 36526 + days


def excel_date_cells(cells):
    """`cells` date cells in a grid summed as serials with `SUM(A1:A…)`."""
    import datetime

    first = datetime.date(2000, 1, 1)
    out = ["# vinex 0.1", "grid g"]
    out += [f"  A{i}: {(first + datetime.timedelta(days=i % 3000)).isoformat()}"
            for i in range(1, cells + 1)]
    out += [f"  B1: = SUM(A1:A{cells})", "total = g.B1"]
    return "\n".join(out) + "\n"


def excel_date_total(cells):
    return sum(excel_serial(i % 3000) for i in range(1, cells + 1))


def excel_readers(rows, readers, cell, formula, total):
    """A grid column A of `rows` cells (`cell(i)` for row i) and `readers`
    cells each computing `formula` with its own row `k`, so no two formulas
    are the same and none is shared; `total` reads every reader."""
    out = ["# vinex 0.1", "grid g"]
    out += [f"  A{i}: {cell(i)}" for i in range(1, rows + 1)]
    out += [f"  B{k}: = {formula.format(k=k, rows=rows)}" for k in range(1, readers + 1)]
    out += [f"  C1: = {total.format(readers=readers)}", "total = g.C1"]
    return "\n".join(out) + "\n"


def text_and_bools(rows):
    """Text and booleans the reference rule skips, with one number, 5, last."""
    return lambda i: 5 if i == rows else ("x", "TRUE", "FALSE")[i % 3]


def excel_and_rows(rows):
    """An `excel` table of `rows` rows each `AND(a)` of its own cell."""
    out = ["# vinex 0.1", "table t excel", "| a | b = IF(AND(a), 1, 0) |", "| - | - |"]
    out += [f"| {('TRUE', 'FALSE')[i % 2]} | |" for i in range(rows)]
    out.append("n = SUM(t.b)")
    return "\n".join(out) + "\n"


def operator_chain(terms):
    """One declaration `x = 1+1+…+1` (2 bytes a term: 25,000,000 is 50 MB)."""
    return "# vinex 0.1\nx = " + "1+" * (terms - 1) + "1\n"


# (name, file, generate, command after the file, expected stdout, timeout,
# and optionally the exit code expected). Every case exits 0 unless it says
# otherwise: these files fit within the default resource limits, and have
# no errors unless the case is about them.
CASES = [
    ("100,000-row table, prev() balance + share of total", "share.vx",
     lambda: table_with_share(100_000), ["check"], None, TIMEOUT_S),
    ("1,000,000-row prev() running balance", "balance.vx",
     lambda: running_balance(1_000_000), ["check"], None, TIMEOUT_S),
    ("100,000-cell grid chain", "grid.vx", lambda: grid_chain(100_000),
     ["check"], None, TIMEOUT_S),
    ("10 MB file of 100,000 value declarations", "decls.vx",
     lambda: many_declarations(100_000), ["check"], None, TIMEOUT_S),
    ("20,000 max-range literals (1e10000)", "maxrange.vx",
     lambda: max_range_literals(20_000), ["check"], None, TIMEOUT_S),
    ("300,000 values nested in each other", "nested.vx",
     lambda: nested_values(300_000), ["check"], None, TIMEOUT_S),
    # M2: look-alike and case checks over many names (design case 22).
    ("100,000 distinct names, half non-ASCII", "names.vx",
     lambda: distinct_names(100_000), ["check"], None, TIMEOUT_S),
    # M1b: a 50 MB chain gives its value within the default memory limit.
    ("50 MB operator chain, `get x`", "chain.vx",
     lambda: operator_chain(25_000_000), ["get", "{file}", "x"], "25,000,000", 600),
    # JSON of a large table within the default memory limit (review S3).
    ("1,000,000-row balance, `get --json t`", "balance_json.vx",
     lambda: running_balance(1_000_000), ["get", "--json", "{file}", "t"],
     '{"schema":1,"ok":true,"errors":[],', TIMEOUT_S),
    # M3a: one JSON error per erroring input, in linear time (review B1).
    ("100,000 erroring inputs, `inputs --json`", "inputs.vx",
     lambda: erroring_inputs(100_000), ["inputs", "--json", "{file}"],
     '{"schema":1,"ok":false,', TIMEOUT_S, 1),
    # M3a: `cause` costs O(1) per cell an error passes, O(20) to show.
    ("1,000,000-row prev() chain of an error, `get --json 't[-1].run'`", "errchain.vx",
     lambda: error_chain(1_000_000), ["get", "--json", "{file}", "t[-1].run"],
     '{"schema":1,"ok":false,', TIMEOUT_S, 1),
    ("100,000-row prev() chain of an error, `get t` (text)", "errchain_text.vx",
     lambda: error_chain(100_000), ["get", "{file}", "t"], None, TIMEOUT_S, 1),
    # M3a phase 5: whole-column ranges and `check --overrides`.
    ("1,000,000-cell grid column, `get total` of `SUM(A:A)`", "gridcol.vx",
     lambda: grid_column(1_000_000), ["get", "{file}", "total"], "1,000,000", TIMEOUT_S),
    ("100,000-row grid share of total, `= Ai / SUM(A:A)`", "gridshare.vx",
     lambda: grid_share(100_000), ["check"], None, TIMEOUT_S),
    ("1,000 `SUM(A:A)` over a sparse million-row column", "gridsparse.vx",
     lambda: grid_sparse(1_000), ["check"], None, TIMEOUT_S),
    ("100,000 per-row overrides, `check --overrides --json`", "overrides.vx",
     lambda: overrides(100_000), ["check", "--overrides", "--json", "{file}"],
     '{"schema":1,"ok":true,', TIMEOUT_S),
    # 3,000 names keep the command line under Windows' 32,767-character limit.
    ("50,000 values reading one error, `get --json` of 3,000", "readers.vx",
     lambda: values_reading_one_error(50_000),
     ["get", "--json", "{file}"] + [f"v{i}" for i in range(0, 48_000, 16)],
     '{"schema":1,"ok":false,', TIMEOUT_S, 1),
    # M3a phase 6: the rate graph and the `convention` warning.
    ("10,000 rates between the 176 ISO 4217 currencies", "rates.vx",
     lambda: rates(10_000), ["check"], None, TIMEOUT_S),
    ("100,000-row column converting months to days", "convention.vx",
     lambda: convention_column(100_000), ["check"], None, TIMEOUT_S),
    # M3a phase 7: display of huge and tiny magnitudes.
    ("50,000 values near 10^±9900, `get t` (text)", "magnitudes.vx",
     lambda: magnitudes(50_000), ["get", "{file}", "t"], None, TIMEOUT_S),
    ("50,000 values near 10^±9900, `get --json t`", "magnitudes_json.vx",
     lambda: magnitudes(50_000), ["get", "--json", "{file}", "t"],
     '{"schema":1,"ok":true,', TIMEOUT_S),
    ("10,000 rows each joining a 1,000,000-item list to text", "textlist.vx",
     lambda: text_of_list(10_000, 1_000_000), ["get", "{file}", "n"], "10,000", TIMEOUT_S),
    ("300 values each holding a 100,000-error list, `check --json`", "holders.vx",
     lambda: list_holders(300, 100_000), ["check", "--json", "{file}"],
     '{"schema":1,"ok":false,', TIMEOUT_S, 1),
    # M3b phase 3: text built-ins on many cells reading one large text.
    ("10,000 cells each FIND in one 1,000,000-character text", "findmany.vx",
     lambda: find_in_one_text(10_000, 1_000_000), ["get", "{file}", "n"], "10,000",
     TIMEOUT_S),
    ("10,000 cells each FIND a 1,000,000-character needle in a short text",
     "findneedle.vx", lambda: find_long_needle(10_000, 1_000_000), ["get", "{file}", "n"],
     "10,000", TIMEOUT_S),
    # M3b phase 4: lookups walking a column, read by many cells.
    ("10,000 cells each XLOOKUP with lists of different lengths (1,000,000 rows)",
     "xlookuplengths.vx",
     lambda: xlookup_readers(1_000_000, 10_000, "IFERROR(XLOOKUP(k, t.a, [k]), 0)"),
     ["get", "{file}", "n"], "10,000", TIMEOUT_S),
    ("10,000 cells each XLOOKUP near the start of a 1,000,000-row column",
     "xlookupearly.vx", lambda: xlookup_readers(1_000_000, 10_000, "XLOOKUP(k, t.a, t.b)"),
     ["get", "{file}", "n"], "10,000", TIMEOUT_S),
    ("1,000 cells each COUNT a 1,000,000-row column and their own number",
     "countmany.vx", lambda: xlookup_readers(1_000_000, 1_000, "COUNT(t.a, k)"),
     ["get", "{file}", "n"], "1,000", TIMEOUT_S),
    ("100 cells each SUM a 1,000,000-row column and their own number",
     "summany.vx", lambda: xlookup_readers(1_000_000, 100, "SUM(t.a, k)"),
     ["get", "{file}", "n"], "100", TIMEOUT_S),
    ("1,000 cells each XLOOKUP near the end of a 100,000-row column", "xlookupmany.vx",
     lambda: xlookup_readers(100_000, 1_000, "XLOOKUP(98999 + k, t.a, t.b)"),
     ["get", "{file}", "n"], "1,000", TIMEOUT_S),
    ("CONCAT of 600,000 rows of 10 two-byte characters", "concatmany.vx",
     lambda: concat_multibyte(600_000, 10), ["get", "{file}", "n"], "6,000,000",
     TIMEOUT_S),
    # M3b phase 5: date built-ins over a large column, and text ordering.
    ("WEEKDAY, EDATE and EOMONTH columns over 1,000,000 dates", "datecols.vx",
     lambda: date_columns(1_000_000), ["get", "{file}", "c"], "2,000,000", TIMEOUT_S),
    ("1,000,000 texts sorted by code point, both ways", "sorttext.vx",
     lambda: text_sort(1_000_000), ["get", "{file}", "first", "last"],
     f'first = "{SORT_LEAST}"\nlast = "{SORT_GREATEST}"', TIMEOUT_S),
    # M3b phase 6: Excel mode (grids and `excel` tables).
    ("100,000-cell Excel-mode text chain, `= A{n-1} & \"\"`", "exceltext.vx",
     lambda: excel_text_chain(100_000), ["get", "{file}", "last"],
     '"0.333333333333333"', TIMEOUT_S),
    ("SUM over 1,000,000 date cells (serials)", "excelserials.vx",
     lambda: excel_date_cells(1_000_000), ["get", "{file}", "total"],
     f"{excel_date_total(1_000_000):,}", TIMEOUT_S),
    ("10,000 cells each MAX a 100,000-cell column of text and booleans",
     "excelmax.vx",
     lambda: excel_readers(100_000, 10_000, text_and_bools(100_000),
                           "MAX(A1:A{rows}, -{k})", "SUM(B1:B{readers})"),
     ["get", "{file}", "total"], "50,000", TIMEOUT_S),
    # M3b phase 6 review F5: MIN/MAX, MEDIAN and AND/OR/XOR read in place.
    ("10,000 cells each MAX a 100,000-cell column of numbers", "excelmaxnum.vx",
     lambda: excel_readers(100_000, 10_000, lambda i: 5 if i == 100_000 else i % 3,
                           "MAX(A1:A{rows}, -{k})", "SUM(B1:B{readers})"),
     ["get", "{file}", "total"], "50,000", TIMEOUT_S),
    ("10,000 cells each OR a 100,000-cell column of booleans", "excelor.vx",
     lambda: excel_readers(100_000, 10_000, lambda i: "TRUE" if i % 7 else "FALSE",
                           "OR(A1:A{rows}, -{k})", "AND(B1:B{readers})"),
     ["get", "{file}", "total"], "true", TIMEOUT_S),
    ("1,000 cells each MEDIAN a 100,000-cell column of numbers", "excelmedian.vx",
     lambda: excel_readers(100_000, 1_000, lambda i: (i * 7919) % 100_003,
                           "MEDIAN(A1:A{rows}, -{k})", "COUNT(B1:B{readers})"),
     ["get", "{file}", "total"], "1,000", TIMEOUT_S),
    ("10,000 rows of an excel table each AND(a)", "exceland.vx",
     lambda: excel_and_rows(10_000), ["get", "{file}", "n"], "5,000", TIMEOUT_S),
]


def run_case(vinex, path, command, expected, timeout, exit_code=0):
    """(seconds or None, note): None when it didn't finish normally."""
    args = [a.replace("{file}", path) for a in command]
    if "{file}" not in command:
        args.append(path)
    start = time.monotonic()
    try:
        proc = subprocess.run(
            [vinex] + args,
            stdout=subprocess.PIPE,
            stderr=subprocess.DEVNULL,
            timeout=timeout,
        )
    except subprocess.TimeoutExpired:
        return None, "timeout"
    elapsed = time.monotonic() - start
    # Otherwise 1 would mean errors appeared, 2 a resource limit (or an abort).
    if proc.returncode != exit_code:
        return None, f"exit {proc.returncode}"
    if expected is not None:
        got = proc.stdout.decode("utf-8", "replace").strip()
        if not got.startswith(expected):
            return None, f"wrong output: {got[:40]!r}"
    return elapsed, ""


def limit_of(target, filename, speed=1.0):
    """The case's limit in seconds on `target` for a runner of `speed`, or
    None if the case isn't timed (see the docstring). A roadmap §3
    ceiling is scaled only if SCALED_CEILINGS[target] has the case."""
    observed = OBSERVED.get(target, {}).get(filename) if target else None
    scaled = filename not in ROADMAP or filename in SCALED_CEILINGS.get(target, ())
    if observed is None:
        limit = CEILINGS.get(filename)
        return limit * (speed if scaled else 1.0) if limit is not None else None
    median, worst = observed
    limit = max(min(BASELINE_FACTOR * median, HEADROOM * worst), MIN_LIMIT_S) * speed
    if filename in ROADMAP:
        limit = min(limit, CEILINGS[filename] * (speed if scaled else 1.0))
    return limit


def bench():
    """Seconds a fixed Python workload takes here, the best of three: a
    measure of the runner's speed that doesn't run vinex (sorting,
    hashing, integer arithmetic and text, on a few MB)."""
    best = None
    for _ in range(3):
        start = time.monotonic()
        rng = random.Random(11)
        xs = [rng.random() for _ in range(1_000_000)]
        xs.sort()
        squares = {i: i * i for i in range(1_000_000)}
        total = sum(squares[i] % 7 for i in range(0, 1_000_000, 3))
        text = ",".join(str(x) for x in xs[::3])
        total += len(text.split(","))
        elapsed = time.monotonic() - start
        best = elapsed if best is None else min(best, elapsed)
    return best


def cases_speed(target, seconds):
    """The median of time / observed median over the cases of `seconds`
    (file -> seconds or None) observed to take at least SPEED_MIN_S on
    `target`, or None: reported, to keep BENCH_REF and OBSERVED current."""
    observed = OBSERVED.get(target, {})
    ratios = [
        s / observed[f][0]
        for f, s in seconds.items()
        if s is not None and f in observed and observed[f][0] >= SPEED_MIN_S
    ]
    return statistics.median(ratios) if len(ratios) >= 5 else None


def runner_speed(target, bench_s):
    """The speed applied to `target`'s limits, from the benchmark's
    seconds: 1 unless the target is NORMALISED and has a BENCH_REF."""
    if target not in NORMALISED or target not in BENCH_REF:
        return 1.0
    return min(SPEED_CAP, max(1.0, bench_s / BENCH_REF[target]))


def main():
    args = sys.argv[1:]
    target = None
    if "--enforce" in args:
        i = args.index("--enforce")
        if i + 1 >= len(args):
            print(__doc__.strip())
            return 2
        target = args[i + 1]
        del args[i:i + 2]
    if len(args) != 1:
        print(__doc__.strip())
        return 0 if target is None else 2
    vinex = os.path.abspath(args[0])
    with tempfile.TemporaryDirectory(prefix="vinex-perf-") as tmp:

        def run(case):
            """(file size, seconds or None, note) of one run of `case`."""
            _, filename, generate, command, expected, timeout, *exit_code = case
            path = os.path.join(tmp, filename)
            try:
                with open(path, "w", encoding="utf-8", newline="\n") as f:
                    f.write(generate())
                size = f"{os.path.getsize(path) / 1_000_000:.1f} MB"
                seconds, note = run_case(vinex, path, command, expected, timeout, *exit_code)
            except Exception as e:  # reported, and a failure when enforcing
                size, seconds, note = "-", None, f"error ({e})"
            finally:
                if os.path.exists(path):
                    os.remove(path)  # keep at most one large file on disk
            return size, seconds, note

        bench_s = bench() if target else None
        # [case, file size, seconds or None, note, runs]
        results = [[case, *run(case), 1] for case in CASES]
        speed_seen, speed = None, 1.0
        if target:
            bench_s = min(bench_s, bench())
            speed_seen = cases_speed(target, {r[0][1]: r[2] for r in results})
            speed = runner_speed(target, bench_s)
        limits = {r[0][1]: limit_of(target, r[0][1], speed) for r in results}
        # Retried after every case has run once (see the docstring).
        for r in results if target else []:
            limit = limits[r[0][1]]
            while r[4] <= RETRIES and r[2] is not None and limit is not None and r[2] > limit:
                _, again, why = run(r[0])
                r[4] += 1
                if again is None:  # a run that fails fails the case
                    r[2], r[3] = None, why
                    break
                r[2] = min(r[2], again)
    rows = []
    failed = []
    measured = {}
    for (name, filename, *_), size, seconds, note, runs in results:
        limit = limits[filename]
        if seconds is None:
            result, ok = note, False
        else:
            best = f" (best of {runs})" if runs > 1 else ""
            result, ok = f"{seconds:.2f} s{note}{best}", limit is None or seconds <= limit
            if limit is not None:
                measured[filename] = round(seconds, 2)
        if not ok:
            failed.append(name)
        shown_limit = f"{limit:.2f} s" if limit is not None else "-"
        rows.append((name, size, result, shown_limit, "ok" if ok else "FAIL"))
    print("| Case | File size | Time | Limit | |")
    print("|------|-----------|------|-------|-|")
    for row in rows:
        print("| " + " | ".join(row) + " |")
    if target is None:
        return 0
    print()
    seen = f"{speed_seen:.2f}" if speed_seen is not None else "-"
    print(
        f"speed ({target}): benchmark {bench_s:.3f} s; cases at {seen} times "
        f"their observed medians; limits scaled by {speed:.2f}"
    )
    print(f"times measured ({target}): {measured!r}")
    if failed:
        print(f"perf ({target}): over the limit or not finished: {', '.join(failed)}")
        return 1
    print(f"perf ({target}): every case within its limit")
    return 0


if __name__ == "__main__":
    enforcing = "--enforce" in sys.argv
    try:
        sys.exit(main())
    except Exception as e:  # report-only: never fail the job
        print(f"perf.py failed: {e}")
        sys.exit(1 if enforcing else 0)
