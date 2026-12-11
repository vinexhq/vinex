#!/usr/bin/env python3
"""Surviving mutants compared with the recorded ones (plans/m3b-builtins/phase-07).

    python3 -I scripts/mutants.py --known mutants/KNOWN.md [--root DIR] RUN...

Each RUN is a cargo-mutants output directory (`mutants.out`, or a directory
holding one). The missed mutants of every run are keyed without line or
column numbers, so edits elsewhere in a file don't invalidate a record:

    (file, function, mutation, source line, occurrence)

*Mutation* is cargo-mutants' description without its `file:line:col:`
prefix; *source line* is the mutated line's text, trimmed, read from the
checkout at `--root` (default: the current directory); *occurrence* is the
1-based index of that line among identical trimmed lines of the same
function.

Prints a Markdown summary and exits 1 when a survivor is not recorded in
KNOWN.md, naming each. Standard library only.
"""

import argparse
import datetime
import json
import os
import re
import sys

PREFIX = re.compile(r"^[^:]*:\d+:\d+: ")


class Usage(Exception):
    """Input the script can't read: exit 2."""


def outcomes_file(run):
    for d in (run, os.path.join(run, "mutants.out")):
        path = os.path.join(d, "outcomes.json")
        if os.path.isfile(path):
            return path
    raise Usage(f"{run}: no outcomes.json")


class Run:
    """One cargo-mutants run: `tested` is [(mutant, summary, seconds)], the
    mutant as cargo-mutants describes it, its summary (`CaughtMutant`,
    `MissedMutant`, `Timeout`, `Unviable`) and its build and test time."""

    def __init__(self, path):
        self.path = path
        file = outcomes_file(path)
        try:
            with open(file, encoding="utf-8") as f:
                doc = json.load(f)
            self.start = doc.get("start_time")
            self.end = doc.get("end_time")
            self.tested = [
                (
                    mutant(o["scenario"]["Mutant"]),
                    o["summary"],
                    sum(float(r["duration"]) for r in o.get("phase_results", [])),
                )
                for o in doc["outcomes"]
                if isinstance(o["scenario"], dict)
            ]
        except (OSError, ValueError, KeyError, TypeError, AttributeError) as e:
            raise Usage(f"{file}: not a cargo-mutants outcomes.json ({e!r})") from None


def mutant(m):
    """What a key needs of cargo-mutants' description of a mutant:
    (name, file, line, function name, the function's first line)."""
    name, file, line = m["name"], m["file"], int(m["span"]["start"]["line"])
    function = m.get("function")
    if function:
        return name, file, line, function["function_name"], int(function["span"]["start"]["line"])
    return name, file, line, "", 1


TIMESTAMP = re.compile(r"(\d{4})-(\d\d)-(\d\d)T(\d\d):(\d\d):(\d\d)(\.\d+)?Z")


def seconds(timestamp):
    """A cargo-mutants UTC timestamp (RFC 3339, `Z`) in seconds, or None."""
    m = TIMESTAMP.fullmatch(timestamp or "")
    if not m:
        return None
    y, mo, d, h, mi, s = (int(g) for g in m.groups()[:6])
    days = datetime.date(y, mo, d).toordinal()
    return ((days * 24 + h) * 60 + mi) * 60 + s + float(m.group(7) or 0)


def durations(runs):
    """Each run's start, duration and mean time per caught and missed mutant."""
    print("| Run | Mutants | Started | Duration | Mean caught | Mean missed |")
    print("|-----|--------:|---------|---------:|------------:|------------:|")
    for run in runs:
        start, end = seconds(run.start), seconds(run.end)
        took = "unfinished" if start is None or end is None else hms(end - start)
        started = run.start[:19] + "Z" if start is not None else "?"

        def mean(summary):
            times = [t for _, s, t in run.tested if s == summary]
            return f"{sum(times) / len(times):.0f} s" if times else "-"

        cells = [code(run.path), str(len(run.tested)), started, took]
        print("| " + " | ".join(cells + [mean("CaughtMutant"), mean("MissedMutant")]) + " |")
    print()


def hms(secs):
    secs = int(secs)
    h, m, s = secs // 3600, secs // 60 % 60, secs % 60
    return f"{h}h {m:02}m {s:02}s" if h else f"{m}m {s:02}s"


class Sources:
    """Source files' lines, read once each from the checkout."""

    def __init__(self, root):
        self.root = root
        self.files = {}

    def lines(self, file):
        if file not in self.files:
            path = os.path.join(self.root, *file.split("/"))
            try:
                with open(path, encoding="utf-8") as f:
                    self.files[file] = f.read().split("\n")
            except OSError as e:
                raise Usage(f"{path}: {e.strerror}") from None
        return self.files[file]


def key(mutant, sources):
    """A mutant's key: (file, function, mutation, source line, occurrence)."""
    name, file, line, function, first = mutant
    lines = sources.lines(file)
    if not 1 <= first <= line <= len(lines):
        raise Usage(f"{file}:{line}: no such line in the checkout")
    text = lines[line - 1].strip()
    occurrence = sum(1 for t in lines[first - 1 : line] if t.strip() == text)
    return (file, function, PREFIX.sub("", name, count=1), text, occurrence)


def split_row(line):
    """A Markdown table row's cells: `\\|` is a literal bar."""
    cells, cell, i = [], "", 0
    body = line.strip()
    body = body[1:] if body.startswith("|") else body
    while i < len(body):
        c = body[i]
        if c == "\\" and i + 1 < len(body) and body[i + 1] == "|":
            cell += "|"
            i += 2
            continue
        if c == "|":
            cells.append(cell)
            cell = ""
        else:
            cell += c
        i += 1
    if cell.strip():
        cells.append(cell)
    return [unquote(c.strip()) for c in cells]


def unquote(cell):
    """A cell's text without its code-span backticks."""
    m = re.fullmatch(r"(`+)(.*?)\1", cell, re.S)
    if not m:
        return cell
    inner = m.group(2)
    if len(inner) > 1 and inner.startswith(" ") and inner.endswith(" ") and inner.strip():
        inner = inner[1:-1]
    return inner


def code(text):
    """`text` as a table cell's code span: the inverse of `unquote` after
    `split_row`. A bar is `\\|`; the fence is longer than any run of
    backticks inside, padded where the text starts or ends with one."""
    run = max((len(r) for r in re.findall(r"`+", text)), default=0)
    fence = "`" * (run + 1)
    pad = " " if text.startswith("`") or text.endswith("`") else ""
    return fence + pad + text.replace("|", "\\|") + pad + fence


HEADER = ["File", "Function", "Mutation", "Source line", "Occurrence", "Owner", "Note"]


def known(path):
    """The recorded survivors: {key: (owner, note)}."""
    try:
        with open(path, encoding="utf-8") as f:
            text = f.read()
    except OSError as e:
        raise Usage(f"{path}: {e.strerror}") from None
    rows, in_table = {}, False
    for n, line in enumerate(text.split("\n"), 1):
        if not line.lstrip().startswith("|"):
            in_table = False
            continue
        cells = split_row(line)
        if cells == HEADER:
            in_table = True
            continue
        if not in_table or all(re.fullmatch(r":?-+:?", c) for c in cells):
            continue
        if len(cells) != len(HEADER) or not cells[4].isdigit():
            raise Usage(f"{path}:{n}: a row needs {len(HEADER)} cells, occurrence a number")
        file, function, mutation, source, occurrence, owner, note = cells
        rows[(file, function, mutation, source, int(occurrence))] = (owner, note)
    return rows


def main(argv):
    p = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    p.add_argument("--known", required=True, help="the recorded survivors (KNOWN.md)")
    p.add_argument("--root", default=".", help="the checkout the runs mutated")
    p.add_argument("runs", nargs="+", metavar="RUN", help="a cargo-mutants output directory")
    args = p.parse_args(argv)
    try:
        recorded = known(args.known)
        sources = Sources(args.root)
        runs = [Run(path) for path in args.runs]
        results = [(key(m, sources), s) for run in runs for m, s, _ in run.tested]
    except Usage as e:
        print(f"mutants.py: {e}", file=sys.stderr)
        return 2
    survivors = {k for k, s in results if s == "MissedMutant"}
    new = sorted(k for k in survivors if k not in recorded)
    now_caught = sorted({k for k, _ in results if k in recorded} - survivors)
    # Rows of files the runs examined that no mutant's key matches: the
    # line changed, or the mutant is now excluded. Other files' rows are
    # left alone (a run of one file says nothing about the others).
    files = {k[0] for k, _ in results}
    keys = {k for k, _ in results}
    unmatched = sorted(k for k in recorded if k[0] in files and k not in keys)
    print("## Mutation testing\n")
    counts(results)
    durations(runs)
    if new:
        print(f"### New survivors ({len(new)})\n")
        table(new)
    if now_caught:
        print(f"### Recorded survivors now caught ({len(now_caught)}): delete their rows\n")
        table(now_caught, recorded)
    if unmatched:
        print(f"### Recorded rows no mutant matches ({len(unmatched)}): update or delete them\n")
        table(unmatched, recorded)
    return 1 if new else 0


OUTCOMES = ["CaughtMutant", "MissedMutant", "Timeout", "Unviable"]


def counts(results):
    """Each file's mutants by outcome, and the total."""
    by_file = {}
    for k, summary in results:
        row = by_file.setdefault(k[0], dict.fromkeys(OUTCOMES, 0))
        row[summary] = row.get(summary, 0) + 1
    print("| File | Mutants | Caught | Missed | Timeouts | Unviable |")
    print("|------|--------:|-------:|-------:|---------:|---------:|")
    total = {}
    for file in sorted(by_file):
        row = by_file[file]
        for o, n in row.items():
            total[o] = total.get(o, 0) + n
        print(f"| {code(file)} | {sum(row.values())} | " + " | ".join(str(row[o]) for o in OUTCOMES) + " |")
    if len(by_file) > 1:
        print(f"| total | {sum(total.values())} | " + " | ".join(str(total[o]) for o in OUTCOMES) + " |")
    print()


def table(keys, recorded=None):
    print("| " + " | ".join(HEADER) + " |")
    print("|" + "|".join("-" * (len(h) + 2) for h in HEADER) + "|")
    for k in keys:
        file, function, mutation, source, occurrence = k
        owner, note = (recorded or {}).get(k, ("", ""))
        cells = [code(file), code(function), code(mutation), code(source), str(occurrence)]
        print("| " + " | ".join(cells + [owner, note]) + " |")
    print()


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
