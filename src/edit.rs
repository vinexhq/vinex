//! What `add` and `delete` share: the before/after comparison that refuses
//! an edit making a value or cell an error (SPEC §14.1, "add and delete, no
//! new errors"), and row edits.

use crate::doc::{Diag, Sev};
use crate::eval::Evaluator;
use crate::value::{Frame, Value};
use std::collections::{HashMap, HashSet};

/// How the rows of the edited table move between the file before the edit
/// and after it. Every other table keeps its rows.
pub enum RowMap {
    /// Row `row` (0-based) of table `table` is new; the rows before it
    /// keep their numbers.
    Added { table: usize, row: usize },
    /// These rows (0-based, ascending) of table `table` are gone; the rows
    /// after each move up.
    Deleted { table: usize, rows: Vec<usize> },
}

/// A value or cell the edit would make an error, or a static error it would
/// add to the file.
#[derive(Debug)]
pub enum NewError {
    /// Its name (`ana_cost`, `staff[3].rate`) and the error, located in the
    /// file after the edit.
    Value(String, Value),
    /// A static error of the file after the edit, at its line there.
    Static(Diag),
}

/// What was an error in the file before the edit, by name: so the file as
/// read needn't be kept while the edited one is evaluated (a large file
/// held twice would need twice the memory).
#[derive(Default)]
pub struct Before {
    /// The values, cells and grid cells that are errors themselves.
    errors: HashSet<Spot>,
    /// The errors lists hold, by the value or cell holding the list and
    /// where each error came from (not its position, which an edit moves:
    /// a deleted row shifts a column's items), and how many of each.
    items: HashMap<(Spot, Spot), usize>,
    /// The tables, by name: their index as read.
    tables: HashMap<String, usize>,
    /// The static errors, by code, name and line (a message can cite
    /// lines, which an edit moves: `rate-conflict`), and how many of each.
    statics: HashMap<StaticKey, usize>,
}

/// A static error as the comparison knows it: its code, the name it is
/// reported for, and its line in the file as read.
type StaticKey = (String, Option<String>, usize);

/// A place in the file as read, by name: a value; a table cell (table, row,
/// column); a grid cell (grid, row, column); or, for an error that passed
/// through none, where it arose: its code, and line and column.
#[derive(Clone, PartialEq, Eq, Hash)]
enum Spot {
    Value(String),
    Cell(String, usize, String),
    Grid(String, usize, usize),
    Origin(&'static str, Option<(usize, usize)>),
}

/// How positions of the file evaluated map to the file as read: a table's
/// row (by the table's name), and a line. `None` for one the edit wrote.
struct AsRead<'a> {
    row: &'a dyn Fn(&str, usize) -> Option<usize>,
    line: &'a dyn Fn(usize) -> Option<usize>,
}

impl AsRead<'_> {
    /// Place `p` of `ev`'s file, in the file as read.
    fn spot(&self, ev: &Evaluator, p: &Place) -> Option<Spot> {
        let doc = ev.doc;
        Some(match *p {
            Place::Value(name) => Spot::Value(name.to_string()),
            Place::Cell(t, r, c) => {
                let table = &doc.tables[t];
                let r = (self.row)(&table.name, r)?;
                Spot::Cell(table.name.clone(), r, table.cols[c].name.clone())
            }
            Place::Grid(g, row, col) => Spot::Grid(doc.grids[g].name.clone(), row, col),
        })
    }

    /// Where error `e`, an item of a list of `ev`'s file, came from, in the
    /// file as read: the place it last passed through, else where it arose.
    fn source(&self, ev: &Evaluator, e: &Value) -> Option<Spot> {
        let Value::Error(x) = e else {
            return None;
        };
        let doc = ev.doc;
        let n = |i: u32| i as usize;
        match x.head() {
            Some(Frame::Value(i)) => self.spot(ev, &Place::Value(&doc.values[n(*i)].name)),
            Some(Frame::Cell(t, r, c)) => self.spot(ev, &Place::Cell(n(*t), n(*r), n(*c))),
            Some(Frame::GridCell(g, r, c)) => self.spot(ev, &Place::Grid(n(*g), n(*r), n(*c))),
            Some(Frame::Call(_)) | None => {
                let at = match x.origin {
                    Some((src, span)) if src < doc.sources.len() => {
                        let (line, col) = ev.source(src).loc(span.0);
                        Some(((self.line)(line)?, col))
                    }
                    _ => None,
                };
                Some(Spot::Origin(x.code, at))
            }
        }
    }
}

/// A value, table cell (table, row, column) or grid cell (grid, row,
/// column) that is an error or holds one (SPEC §14.4).
#[derive(Clone)]
enum Place<'a> {
    Value(&'a str),
    Cell(usize, usize, usize),
    Grid(usize, usize, usize),
}

/// Calls `f` for every value, table cell and grid cell of `ev`'s file that
/// is an error or holds one at any depth, as `check` finds them (§14.4):
/// the place, the path in it, the error. `false` when a resource ran out.
fn each_error<'a>(ev: &'a Evaluator, mut f: impl FnMut(Place<'a>, String, Value)) -> bool {
    let mut lists = crate::value::ListErrors::default();
    let mut found = |place: Place<'a>, v: Value| match &v {
        Value::Error(_) => f(place, String::new(), v),
        Value::List(_) => {
            for (path, e) in lists.find(&v, "") {
                f(place.clone(), path, e);
            }
        }
        _ => {}
    };
    for (i, d) in ev.doc.values.iter().enumerate() {
        if out_of() {
            return false;
        }
        found(Place::Value(&d.name), ev.value(i));
    }
    for (t, table) in ev.doc.tables.iter().enumerate() {
        for r in 0..table.rows.len() {
            if out_of() {
                return false;
            }
            for c in 0..table.cols.len() {
                found(Place::Cell(t, r, c), ev.cell(t, r, c));
            }
        }
    }
    for (g, grid) in ev.doc.grids.iter().enumerate() {
        for &(row, col) in grid.cells.keys() {
            if out_of() {
                return false;
            }
            found(Place::Grid(g, row, col), ev.grid_cell(g, row, col));
        }
    }
    true
}

/// Out of a resource, the work stops; the caller reports it (nothing is
/// written).
fn out_of() -> bool {
    crate::limits::exceeded().is_some()
}

/// Evaluates every value, table cell and grid cell of `ev`'s file, and
/// records which are errors or hold one.
pub fn errors_before(ev: &Evaluator) -> Before {
    let doc = ev.doc;
    let mut b = Before {
        tables: (doc.tables.iter().enumerate())
            .map(|(t, table)| (table.name.clone(), t))
            .collect(),
        ..Before::default()
    };
    let as_read = AsRead {
        row: &|_, r| Some(r),
        line: &Some,
    };
    let done = each_error(ev, |place, path, e| {
        let Some(at) = as_read.spot(ev, &place) else {
            return;
        };
        if path.is_empty() {
            b.errors.insert(at);
        } else if let Some(from) = as_read.source(ev, &e) {
            *b.items.entry((at, from)).or_default() += 1;
        }
    });
    if !done {
        return b;
    }
    for d in doc.diags.iter().filter(|d| d.sev == Sev::Error) {
        *b.statics
            .entry((d.code.clone(), d.name.clone(), d.line))
            .or_default() += 1;
    }
    b
}

/// The values and cells of the file after the edit (`after`) that are
/// errors or hold one and weren't or didn't before (`before`), with a cell
/// of a row the edit added always new; and the static errors `after`'s
/// file gains: one is the one it was when its code and name are, at its
/// line as read (`back` maps a line of `after`'s file to it; `None` for a
/// line the edit wrote). An error a list holds is the one it was when the
/// same value or cell holds it, come from the same place (§14.1).
pub fn new_errors(
    before: &Before,
    after: &Evaluator,
    rows: &RowMap,
    back: &dyn Fn(usize) -> Option<usize>,
) -> Vec<NewError> {
    let mut out = Vec::new();
    let doc = after.doc;
    let row = |name: &str, r: usize| match before.tables.get(name) {
        Some(&bt) => rows.before(bt, r),
        None => Some(r),
    };
    let as_read = AsRead {
        row: &row,
        line: back,
    };
    let mut items = before.items.clone();
    each_error(after, |place, path, e| {
        let at = as_read.spot(after, &place);
        let was = match (&at, path.is_empty()) {
            (Some(at), true) => before.errors.contains(at),
            (Some(at), false) => as_read
                .source(after, &e)
                .and_then(|from| items.get_mut(&(at.clone(), from)))
                .is_some_and(|n| {
                    let had = *n > 0;
                    *n = n.saturating_sub(1);
                    had
                }),
            (None, _) => false,
        };
        if !was {
            let name = match place {
                Place::Value(name) => format!("{name}{path}"),
                Place::Cell(t, r, c) => {
                    let table = &doc.tables[t];
                    format!("{}[{}].{}{path}", table.name, r + 1, table.cols[c].name)
                }
                Place::Grid(g, row, col) => {
                    let grid = &doc.grids[g];
                    format!("{}.{}{path}", grid.name, grid.cells[&(row, col)].0)
                }
            };
            out.push(NewError::Value(name, e));
        }
    });
    if out_of() {
        return out;
    }
    let mut had = before.statics.clone();
    for d in doc.diags.iter().filter(|d| d.sev == Sev::Error) {
        let was = back(d.line).and_then(|l| had.get_mut(&(d.code.clone(), d.name.clone(), l)));
        match was {
            Some(n) if *n > 0 => *n -= 1,
            _ => out.push(NewError::Static(d.clone())),
        }
    }
    out
}

impl RowMap {
    /// Row `r` (0-based) after the edit of the table that is `bt` before
    /// it: its number before the edit, or `None` for a new row.
    fn before(&self, bt: usize, r: usize) -> Option<usize> {
        match self {
            RowMap::Added { table, row } if *table == bt => (r != *row).then_some(r),
            // The first row number `b` with `r` rows kept before it.
            RowMap::Deleted { table, rows } if *table == bt => {
                let mut k = 0;
                loop {
                    let b = r + k;
                    let gone = rows.partition_point(|&d| d <= b);
                    if gone == k {
                        return Some(b);
                    }
                    k = gone;
                }
            }
            _ => Some(r),
        }
    }
}

/// Where the lines of a file go when an edit inserts and removes whole
/// lines: so a diagnostic is shown at its line in the file as it is when
/// the command ends.
pub struct LineMap {
    /// Lines in the file before the edit.
    lines: usize,
    /// Lines (0-based, before the edit, ascending) a new line is inserted
    /// before; `lines` for one added at the end.
    inserted: Vec<usize>,
    /// Lines (0-based, before the edit, ascending) removed.
    removed: Vec<usize>,
}

impl LineMap {
    pub fn new(lines: usize, mut inserted: Vec<usize>, mut removed: Vec<usize>) -> LineMap {
        inserted.sort_unstable();
        removed.sort_unstable();
        LineMap {
            lines,
            inserted,
            removed,
        }
    }

    /// Where line `l` would be after the edit, if it was kept.
    fn position(&self, l: usize) -> usize {
        l + self.inserted.partition_point(|&i| i <= l) - self.removed.partition_point(|&r| r < l)
    }

    /// Line `l` before the edit (0-based): where it is after it, or `None`
    /// when it is removed.
    pub fn forward(&self, l: usize) -> Option<usize> {
        if self.removed.binary_search(&l).is_ok() {
            return None;
        }
        Some(self.position(l))
    }

    /// Line `a` after the edit (0-based): where it was before it, or `None`
    /// for a line the edit inserted.
    pub fn back(&self, a: usize) -> Option<usize> {
        // `position` never decreases: the first line at or past `a`, then
        // past the removed lines that share its position.
        let (mut l, mut hi) = (0, self.lines);
        while l < hi {
            let mid = l + (hi - l) / 2;
            if self.position(mid) < a {
                l = mid + 1;
            } else {
                hi = mid;
            }
        }
        while l < self.lines && self.position(l) == a {
            if self.removed.binary_search(&l).is_err() {
                return Some(l);
            }
            l += 1;
        }
        None
    }
}

/// How a column's separator cell aligns it: `---`, `---:` or `:---:`.
#[derive(Clone, Copy, PartialEq)]
enum Align {
    Left,
    Right,
    Center,
}

/// Each cell of a separator row: its width (its dashes and colons) and
/// alignment.
fn separator_cells(sep: &str) -> Vec<(usize, Align)> {
    // A separator cell holds no `#` or `|`: a comment starts at the first `#`.
    let code = sep.split('#').next().unwrap_or("");
    let segs: Vec<&str> = code.split('|').skip(1).collect();
    let n = segs.len();
    segs.into_iter()
        .enumerate()
        .filter(|(k, seg)| k + 1 < n || !seg.trim().is_empty())
        .map(|(_, seg)| {
            let t = seg.trim();
            let align = match (t.starts_with(':'), t.ends_with(':')) {
                (true, true) => Align::Center,
                (_, true) => Align::Right,
                _ => Align::Left,
            };
            (t.len(), align)
        })
        .collect()
}

/// The width of `s` on a terminal: East Asian wide characters count two.
fn width(s: &str) -> usize {
    s.chars().map(crate::text::display_width).sum()
}

/// A table row of these cells (their text as written), each padded to the
/// width of its column's cell in the separator row `sep`, with its
/// alignment, where it fits (D6); one space each side of every cell.
pub fn row_text(cells: &[String], sep: Option<&str>) -> String {
    let widths = sep.map(separator_cells).unwrap_or_default();
    let mut out = String::from("|");
    for (k, c) in cells.iter().enumerate() {
        let (w, align) = widths.get(k).copied().unwrap_or((0, Align::Left));
        let pad = w.saturating_sub(width(c));
        let (left, right) = match align {
            Align::Left => (0, pad),
            Align::Right => (pad, 0),
            Align::Center => (pad / 2, pad - pad / 2),
        };
        out.push(' ');
        out.extend(std::iter::repeat_n(' ', left));
        out.push_str(c);
        out.extend(std::iter::repeat_n(' ', right));
        out.push_str(" |");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    const TEAM: &str = "# vinex 0.1
table staff
| name | rate: USD/h | hours: h | cost = rate * hours |
| ---- | ----------: | -------: | ------------------: |
| ana  |          50 |       10 |             500 USD |
| bo   |          40 |       20 |             800 USD |

ana_cost = staff[name == \"ana\"].cost  # => 500 USD
total    = SUM(staff.cost)            # => 1,300 USD
";

    /// The new errors of `after` against `before`: `name code line`, the
    /// line 1-based in `after` (0 for none).
    fn compare(before: &str, after: &str, rows: RowMap) -> Vec<String> {
        compare_with(before, after, rows, crate::doc::MAX_ROWS)
    }

    /// [`compare`] with tables of at most `max_rows` rows.
    fn compare_with(before: &str, after: &str, rows: RowMap, max_rows: usize) -> Vec<String> {
        let doc = |t: &str| {
            let f = crate::files::from_text(Path::new("x.vx"), t, false);
            crate::doc::parse_doc_with_max_rows(&f.units[0].lines, max_rows)
        };
        let (bd, ad) = (doc(before), doc(after));
        let (be, ae) = (Evaluator::new(&bd), Evaluator::new(&ad));
        // The lines the edit inserts or removes, from the table as read.
        let lines = before.lines().count();
        let map = match &rows {
            RowMap::Added { table, .. } => {
                let t = &bd.tables[*table];
                let last = t
                    .rows
                    .last()
                    .map_or(t.sep.unwrap_or(t.header), |r| r[0].line);
                LineMap::new(lines, vec![last + 1], Vec::new())
            }
            RowMap::Deleted { table, rows } => {
                let t = &bd.tables[*table];
                LineMap::new(
                    lines,
                    Vec::new(),
                    rows.iter().map(|&r| t.rows[r][0].line).collect(),
                )
            }
        };
        new_errors(&errors_before(&be), &ae, &rows, &|l| map.back(l))
            .into_iter()
            .map(|e| match e {
                NewError::Value(name, Value::Error(x)) => {
                    let line = x
                        .origin
                        .map_or(0, |(src, span)| ae.source(src).loc(span.0).0 + 1);
                    format!("{name} {} {line}", x.code)
                }
                NewError::Value(name, v) => format!("{name} not an error: {v:?}"),
                NewError::Static(d) => format!("static {} {}", d.code, d.line + 1),
            })
            .collect()
    }

    /// `text` with `line` inserted so that it is line `n` (1-based).
    fn insert_line(text: &str, n: usize, line: &str) -> String {
        let mut lines: Vec<String> = text.lines().map(|l| format!("{l}\n")).collect();
        lines.insert(n - 1, format!("{line}\n"));
        lines.concat()
    }

    #[test]
    fn a_second_matching_row_makes_a_lookup_ambiguous() {
        let after = insert_line(TEAM, 7, "| ana | 60 | 1 | |");
        assert_eq!(
            compare(TEAM, &after, RowMap::Added { table: 0, row: 2 }),
            ["ana_cost ambiguous 9"]
        );
    }

    #[test]
    fn deleting_the_row_a_lookup_finds_makes_it_not_found() {
        let after = TEAM.replace(
            "| ana  |          50 |       10 |             500 USD |\n",
            "",
        );
        assert_eq!(
            compare(
                TEAM,
                &after,
                RowMap::Deleted {
                    table: 0,
                    rows: vec![0]
                }
            ),
            ["ana_cost not-found 7"]
        );
    }

    #[test]
    fn the_cells_of_a_new_row_are_compared_with_nothing() {
        let after = insert_line(TEAM, 7, "| cy | 1 + | 1 | |");
        assert_eq!(
            compare(TEAM, &after, RowMap::Added { table: 0, row: 2 }),
            [
                "total type 7",
                "staff[3].rate type 7",
                "staff[3].cost type 7"
            ]
        );
    }

    #[test]
    fn an_error_that_was_one_already_is_not_new() {
        let before = format!("{TEAM}broken = 1 / 0\n");
        let after = insert_line(&before, 7, "| cy | 10 | 1 | |");
        assert!(compare(&before, &after, RowMap::Added { table: 0, row: 2 }).is_empty());
        // Nor a value that changes without becoming an error.
        assert!(compare(
            TEAM,
            &insert_line(TEAM, 7, "| cy | 10 | 1 | |"),
            RowMap::Added { table: 0, row: 2 }
        )
        .is_empty());
    }

    #[test]
    fn rows_after_a_deleted_one_are_compared_under_their_new_numbers() {
        let before = TEAM.replace("| bo   |          40 |", "| bo   |        1 + |");
        let after = before.replace(
            "| ana  |          50 |       10 |             500 USD |\n",
            "",
        );
        assert_eq!(
            compare(
                &before,
                &after,
                RowMap::Deleted {
                    table: 0,
                    rows: vec![0]
                }
            ),
            ["ana_cost not-found 7"]
        );
    }

    #[test]
    fn a_static_error_the_file_gains_is_new() {
        let after = insert_line(TEAM, 7, "| cy | 10 | 1 | |");
        let found = compare_with(TEAM, &after, RowMap::Added { table: 0, row: 2 }, 2);
        assert!(found.contains(&"static limit 7".to_string()), "{found:?}");
    }

    #[test]
    fn a_static_error_whose_lines_moved_is_not_new() {
        // `rate-conflict`'s message cites the rates' lines, which move.
        let before = "# vinex 0.1\ntable t\n| a |\n| - |\n| 1 |\n\nrate EUR = 1.1 USD\nrate GBP = 1.2 EUR\nrate USD = 0.5 GBP\nx = 1\n";
        let after = insert_line(before, 6, "| 2 |");
        assert_eq!(
            compare(before, &after, RowMap::Added { table: 0, row: 1 }),
            Vec::<String>::new()
        );
        let after = before.replace("| 1 |\n", "");
        assert_eq!(
            compare(
                before,
                &after,
                RowMap::Deleted {
                    table: 0,
                    rows: vec![0]
                }
            ),
            Vec::<String>::new()
        );
    }

    #[test]
    fn grid_cells_are_compared_too() {
        let before = format!("{TEAM}grid g\n  A1: = staff[2].cost\n");
        let after = before.replace(
            "| bo   |          40 |       20 |             800 USD |\n",
            "",
        );
        assert_eq!(
            compare(
                &before,
                &after,
                RowMap::Deleted {
                    table: 0,
                    rows: vec![1]
                }
            ),
            ["g.A1 ref 10"]
        );
    }

    #[test]
    fn a_list_that_comes_to_hold_an_error_is_new() {
        let before =
            "# vinex 0.1\ntable t\n| a |\n| - |\n| 1 |\n| 2 |\n\nl = [10 / (SUM(t.a) - 8)]\n";
        let after = insert_line(before, 7, "| 5 |");
        assert_eq!(
            compare(before, &after, RowMap::Added { table: 0, row: 2 }),
            ["l[1] div-zero 9"]
        );
        // In a cell, named by its row after the edit.
        let before = "# vinex 0.1\ntable t\n| a | b = [10 / (SUM(t.a) - a - 3)] |\n| - | - |\n| 1 | |\n| 3 | |\n| 2 | |\n";
        let after = before.replace("| 1 | |\n", "");
        assert_eq!(
            compare(
                before,
                &after,
                RowMap::Deleted {
                    table: 0,
                    rows: vec![0]
                }
            ),
            ["t[2].b[1] div-zero 3"]
        );
    }

    #[test]
    fn an_error_a_list_held_is_not_new_at_another_position() {
        let before = "# vinex 0.1\ntable t\n| a | b = 10 / (a - 3) |\n| - | ---------------- |\n| 1 | |\n| 2 | |\n| 3 | |\n| 4 | |\n\nl = t.b\n";
        let after = before.replacen("| 1 | |\n", "", 1);
        let deleted = RowMap::Deleted {
            table: 0,
            rows: vec![0],
        };
        assert_eq!(compare(before, &after, deleted), Vec::<String>::new());
        // An added row that sorts first moves it too.
        let before = "# vinex 0.1\ntable t\n| a | b = 10 / (a - 3) |\n| - | ---------------- |\n| 1 | |\n| 3 | |\n\ntop = (t sort by a desc).b\n";
        let after = insert_line(before, 7, "| 9 | |");
        let added = RowMap::Added { table: 0, row: 2 };
        assert_eq!(compare(before, &after, added), Vec::<String>::new());
    }

    /// Every value's and cell's display, and the static errors (code,
    /// name, line as `line` maps it), of `doc`.
    fn everything(doc: &crate::doc::Doc, line: &dyn Fn(usize) -> usize) -> Vec<String> {
        let ev = Evaluator::new(doc);
        let show = |v: Value| crate::value::display(&v, &doc.reg);
        let mut out: Vec<String> = (0..doc.values.len())
            .map(|i| format!("{} = {}", doc.values[i].name, show(ev.value(i))))
            .collect();
        for (t, table) in doc.tables.iter().enumerate() {
            for r in 0..table.rows.len() {
                for c in 0..table.cols.len() {
                    out.push(format!(
                        "{}[{}][{c}] = {}",
                        table.name,
                        r + 1,
                        show(ev.cell(t, r, c))
                    ));
                }
            }
        }
        // What `check` reports: the parser's diagnostics and evaluation's.
        for d in crate::report::analyze(doc, &ev, false).diags {
            out.push(format!(
                "{:?} {} {:?} {} {}",
                d.sev,
                d.code,
                d.name,
                line(d.line),
                d.col
            ));
        }
        out.sort();
        out
    }

    #[test]
    fn removing_rows_from_a_parsed_file_is_parsing_it_without_them() {
        let text = "# vinex 0.1
table t
| k | d: days | v = prev(v) ?? 0 + ROW() |
| - | ------- | ------------------------ |
| a | 3       |  |
| b | 1 month | = 1 + |
| c | 4       |  |
| d | 3       | = nosuch |
| e | 2 month |

n = ROWS(t)
s = SUM(t.d)
last = t[-1].v
c = t[k == \"c\"].v
";
        let gone = [1, 3];
        let f = crate::files::from_text(Path::new("x.vx"), text, false);
        let mut doc = crate::doc::parse_doc(&f.units[0].lines);
        let lines: Vec<usize> = gone
            .iter()
            .map(|&r| doc.tables[0].rows[r][0].line)
            .collect();
        let map = LineMap::new(f.lines.len(), Vec::new(), lines);
        doc.remove_rows(0, &gone);
        let patched = everything(&doc, &|l| map.forward(l).unwrap());
        let edited: String = text
            .lines()
            .enumerate()
            .filter(|(i, _)| ![5, 7].contains(i))
            .map(|(_, l)| format!("{l}\n"))
            .collect();
        let f = crate::files::from_text(Path::new("x.vx"), &edited, false);
        let reparsed = everything(&crate::doc::parse_doc(&f.units[0].lines), &|l| l);
        assert_eq!(patched, reparsed);
    }

    #[test]
    fn lines_move_by_the_lines_inserted_and_removed_before_them() {
        // Before: 0 1 2 3 4. A line inserted before 1 and one before 5 (at
        // the end); 2 and 3 removed. After: 0 new 1 4 new.
        let m = LineMap::new(5, vec![1, 5], vec![2, 3]);
        let forward: Vec<Option<usize>> = (0..5).map(|l| m.forward(l)).collect();
        assert_eq!(forward, [Some(0), Some(2), None, None, Some(3)]);
        let back: Vec<Option<usize>> = (0..6).map(|l| m.back(l)).collect();
        assert_eq!(back, [Some(0), None, Some(1), Some(4), None, None]);
    }

    #[test]
    fn a_new_row_is_padded_to_the_separator_where_its_values_fit() {
        let cells = |v: &[&str]| v.iter().map(|c| c.to_string()).collect::<Vec<_>>();
        let sep = "| ---- | ----: | :---: | --------------------: |";
        assert_eq!(
            row_text(&cells(&["startup", "5", "ab", ""]), Some(sep)),
            "| startup |     5 |  ab   |                       |"
        );
        // East Asian wide characters count two columns.
        assert_eq!(row_text(&cells(&["日本"]), Some("|------|")), "| 日本   |");
        // Compact, without a closing pipe, with a comment.
        assert_eq!(
            row_text(&cells(&["x", "1"]), Some("|---|--:  # c")),
            "| x   |   1 |"
        );
        // No separator: the cells as they are.
        assert_eq!(row_text(&cells(&["x", ""]), None), "| x |  |");
    }
}
