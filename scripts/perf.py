#!/usr/bin/env python3
"""Performance cases from roadmap §3 that exist in M1a.

Usage: python3 scripts/perf.py <path-to-vinex>

Generates each case into a temporary directory, runs `vinex check` on it with a
120 s timeout and prints a Markdown table of the results: seconds, "timeout",
or "abort (exit code N)". Report-only: always exits 0. Standard library only.
"""

import os
import subprocess
import sys
import tempfile
import time

TIMEOUT_S = 120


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


CASES = [
    ("100,000-row table, prev() balance + share of total", "share.vx",
     lambda: table_with_share(100_000)),
    ("1,000,000-row prev() running balance", "balance.vx",
     lambda: running_balance(1_000_000)),
    ("100,000-cell grid chain", "grid.vx", lambda: grid_chain(100_000)),
    ("10 MB file of 100,000 value declarations", "decls.vx",
     lambda: many_declarations(100_000)),
    ("20,000 max-range literals (1e10000)", "maxrange.vx",
     lambda: max_range_literals(20_000)),
    ("300,000 values nested in each other", "nested.vx",
     lambda: nested_values(300_000)),
]


def run_case(vinex, path):
    start = time.monotonic()
    try:
        proc = subprocess.run(
            [vinex, "check", path],
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
            timeout=TIMEOUT_S,
        )
    except subprocess.TimeoutExpired:
        return "timeout"
    elapsed = time.monotonic() - start
    # 0 = ok, 1 = the file has errors, 3 = stale: all finished normally.
    if proc.returncode in (0, 1, 3):
        note = "" if proc.returncode == 0 else f" (exit {proc.returncode})"
        return f"{elapsed:.2f} s{note}"
    return f"abort (exit code {proc.returncode})"


def main():
    if len(sys.argv) != 2:
        print(__doc__.strip())
        return 0
    vinex = os.path.abspath(sys.argv[1])
    rows = []
    with tempfile.TemporaryDirectory(prefix="vinex-perf-") as tmp:
        for name, filename, generate in CASES:
            path = os.path.join(tmp, filename)
            try:
                with open(path, "w", encoding="utf-8", newline="\n") as f:
                    f.write(generate())
                size = f"{os.path.getsize(path) / 1_000_000:.1f} MB"
                result = run_case(vinex, path)
            except Exception as e:  # report-only: never fail the job
                size, result = "-", f"error ({e})"
            rows.append((name, size, result))
            if os.path.exists(path):
                os.remove(path)  # keep at most one large file on disk
    print("| Case | File size | `vinex check` |")
    print("|------|-----------|---------------|")
    for name, size, result in rows:
        print(f"| {name} | {size} | {result} |")
    return 0


if __name__ == "__main__":
    try:
        sys.exit(main())
    except Exception as e:  # report-only: never fail the job
        print(f"perf.py failed: {e}")
        sys.exit(0)
