//! `vinex explain` (SPEC §14.1): a formula's references, the read recorder
//! that notes the values evaluating that formula read (design D14), and the
//! formula with those values substituted.

use crate::ast::{Expr, Node, NodeId, Span};
use crate::doc::{CellContent, Doc};
use crate::eval::{Evaluator, Key};
use crate::value::Value;
use std::cell::RefCell;
use std::rc::Rc;

/// A reference in a formula: a name, `$name` or `@name`, a member or index
/// chain rooted in one, or a `prev(…)` or `row()` call.
#[derive(Clone, Debug)]
pub struct Reference {
    pub id: NodeId,
    pub span: Span,
    root: Root,
    /// A name alone: recorded only when it read a value or cell (not a
    /// table, a grid, or a name that means nothing).
    bare: bool,
}

/// What a reference's chain starts from: a name (`seats`, `t.mrr`), which
/// may be a column of a row being tested; `@name`, which may be one of a
/// row around it; or what never is (`$name`, `prev(…)`, `row()`).
#[derive(Clone, Debug)]
pub(crate) enum Root {
    Name(String),
    At(String),
    Free,
}

/// What evaluating a formula read for one of its references.
#[derive(Clone, Debug)]
pub struct Read {
    /// The reference as written, on one line.
    pub text: String,
    /// The value or cell read, when it is one (`get`'s name for it).
    pub key: Option<Key>,
    pub value: Value,
    /// The value's display, cut at [`SHOWN`] characters.
    pub display: String,
}

/// A value or cell explained: its value, its formula as written on one line
/// ([`formula_text`]), that formula with the values it read, and those
/// reads.
#[derive(Debug)]
pub struct Explained {
    pub value: Value,
    pub formula: String,
    pub substituted: Option<String>,
    pub reads: Vec<Read>,
}

/// The longest display substituted, in characters; longer ones are cut
/// with `…`.
pub const SHOWN: usize = 200;

/// Evaluates `key` (a value, a table cell or a grid cell) in `ev`,
/// recording what its formula read.
pub fn explain(ev: &mut Evaluator, key: Key) -> Explained {
    let formula = ev.formula_of(key).map(|(e, src, from)| {
        let text = &ev.source(src).text;
        let refs = references(e);
        let recorder = Recorder::new(key, e, &refs);
        (refs, text.clone(), from, recorder)
    });
    let refs = match formula {
        Some((refs, text, from, recorder)) => {
            // Evaluated again if it was already (a target's condition may
            // have read it), so that its reads are recorded.
            ev.forget(key);
            ev.recorder = Some(recorder);
            Some((refs, text, from))
        }
        None => None,
    };
    let value = match key {
        Key::Val(i) => ev.value(i),
        Key::Cell(t, r, c) => ev.cell(t, r, c),
        Key::GCell(g, r, c) => ev.grid_cell(g, r, c),
        Key::Col(t, c) => ev.column(t, c),
        Key::Range(_) => unreachable!("ranges are never explained"),
    };
    let recorder = ev.recorder.take();
    let formula = formula_text(ev, key);
    let (Some((refs, text, from)), Some(recorder)) = (refs, recorder) else {
        return Explained {
            value,
            formula,
            substituted: None,
            reads: Vec::new(),
        };
    };
    let record = recorder.record(&refs, &text, ev);
    let substituted = substitute((&text, from), &refs, &record);
    let mut listed = std::collections::HashSet::new();
    let reads = substituted_refs(&refs, &record)
        .filter(|(_, r)| listed.insert(r.text.as_str()))
        .map(|(_, r)| r.clone())
        .collect();
    Explained {
        value,
        formula,
        substituted,
        reads,
    }
}

/// What `key` is computed from, as written, on one line: a value's text
/// after its `=` (whether it parses or not), a cell formula's or a per-row
/// override's after its `=`, a computed cell's column formula, a data
/// cell's text (`blank` when empty).
pub fn formula_text(ev: &Evaluator, key: Key) -> String {
    let doc = ev.doc;
    let text = |src: usize| ev.source(src).text.as_str();
    match key {
        Key::Val(i) => {
            let t = text(doc.values[i].src);
            one_line(&t[t.find('=').map_or(0, |k| k + 1)..])
        }
        Key::Cell(t, r, c) => {
            let table = &doc.tables[t];
            let cell = &table.rows[r][c];
            match (&cell.content, &table.cols[c].formula) {
                (CellContent::Formula(_, src), _) | (_, Some((_, src))) => one_line(text(*src)),
                _ => {
                    let line = doc.line_text.get(&cell.line).map_or("", String::as_str);
                    match line.get(cell.start..cell.end).map(str::trim) {
                        Some(raw) if !raw.is_empty() => raw.to_string(),
                        _ => "blank".into(),
                    }
                }
            }
        }
        Key::GCell(..) | Key::Col(..) | Key::Range(_) => String::new(),
    }
}

/// Where what `key` names is declared: a value at its name, a table cell or
/// column at its column's header, a grid cell at the cell (0-based line,
/// byte column).
pub fn declared_at(doc: &Doc, key: Key) -> Option<(usize, usize)> {
    match key {
        // Declarations start their line.
        Key::Val(i) => Some((doc.values[i].line, 0)),
        Key::Cell(t, _, c) | Key::Col(t, c) => {
            let t = &doc.tables[t];
            Some((t.header, t.cols[c].at.0))
        }
        Key::GCell(g, r, c) => {
            let (_, cell) = doc.grids[g].cells.get(&(r, c))?;
            Some((cell.line, cell.col))
        }
        Key::Range(_) => None,
    }
}

/// The references of `e`, in order of where they start (a chain before the
/// references inside it).
pub fn references(e: &Expr) -> Vec<Reference> {
    let mut refs = Vec::new();
    // Each node's chain root, if it is a name or a chain rooted in one
    // (children come before their parents).
    let mut roots: Vec<Option<Root>> = Vec::with_capacity(e.len());
    for i in 0..e.len() {
        let id = NodeId::from_index(i);
        let (root, bare) = match &e[id] {
            Node::Name(n, _) => (Some(Root::Name(n.to_string())), true),
            Node::At(n, _) => (Some(Root::At(n.to_string())), true),
            Node::Top(..) => (Some(Root::Free), true),
            Node::Member(base, ..) | Node::Index(base, ..) => (roots[base.index()].clone(), false),
            Node::Call(c, _) if matches!(c.name.to_uppercase().as_str(), "PREV" | "ROW") => {
                refs.push(reference(e, id, Root::Free, false));
                (None, false)
            }
            _ => (None, false),
        };
        if let Some(root) = &root {
            refs.push(reference(e, id, root.clone(), bare));
        }
        roots.push(root);
    }
    refs.sort_by_key(|r| (r.span.0, std::cmp::Reverse(r.span.1)));
    refs
}

fn reference(e: &Expr, id: NodeId, root: Root, bare: bool) -> Reference {
    Reference {
        id,
        span: e[id].span(),
        root,
        bare,
    }
}

/// The references to substitute, with what they read, in order.
fn substituted_refs<'r>(
    refs: &'r [Reference],
    record: &'r [Option<Read>],
) -> impl Iterator<Item = (&'r Reference, &'r Read)> {
    refs.iter()
        .zip(record)
        .filter_map(|(r, read)| Some((r, read.as_ref()?)))
}

/// The formula in `source` (its text, and where the formula starts in it)
/// on one line, each reference in `record` (one per reference, none
/// inside another) replaced by its display (in parentheses when it starts
/// with `-`); `None` when nothing was recorded.
pub fn substitute(
    (text, from): (&str, usize),
    refs: &[Reference],
    record: &[Option<Read>],
) -> Option<String> {
    let mut out = String::new();
    let mut at = from;
    for (r, read) in substituted_refs(refs, record) {
        let (s, e) = r.span;
        out.push_str(&text[at..s]);
        if read.display.starts_with('-') {
            out.push('(');
            out.push_str(&read.display);
            out.push(')');
        } else {
            out.push_str(&read.display);
        }
        at = e;
    }
    if at == from {
        return None;
    }
    out.push_str(&text[at..]);
    Some(one_line(&out))
}

/// Formula text on one line: each line break, with the blanks around it,
/// one space, or none after `(` or `[` and before `)` or `]`. (Comments are
/// gone from a declaration's source already.)
pub fn one_line(text: &str) -> String {
    let mut out = String::new();
    for line in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
        let tight = out.ends_with(['(', '[']) || line.starts_with([')', ']']);
        if !out.is_empty() && !tight {
            out.push(' ');
        }
        out.push_str(line);
    }
    out
}

/// What a reference was reached with, so far.
#[derive(Clone, Debug)]
enum Seen {
    Never,
    One(Value, Option<Key>),
    /// More than one value: dropped from the record.
    Many,
}

/// The read recorder (design D14): for the explained value or cell's
/// formula, by reference node, what evaluating that formula read. The
/// evaluator asks it at reference nodes only, and only while it holds one.
pub struct Recorder {
    key: Key,
    /// The formula, by address.
    ast: usize,
    /// Each node's reference: its index in `refs` + 1, or 0.
    slot: Vec<u32>,
    roots: Vec<(Root, bool)>,
    seen: RefCell<Vec<Seen>>,
    /// The key each reference is reading, until its value comes.
    reading: RefCell<Vec<Option<Key>>>,
}

impl Recorder {
    fn new(key: Key, e: &Expr, refs: &[Reference]) -> Recorder {
        let mut slot = vec![0; e.len()];
        for (i, r) in refs.iter().enumerate() {
            slot[r.id.index()] = i as u32 + 1;
        }
        Recorder {
            key,
            ast: e as *const Expr as usize,
            slot,
            roots: refs.iter().map(|r| (r.root.clone(), r.bare)).collect(),
            seen: RefCell::new(vec![Seen::Never; refs.len()]),
            reading: RefCell::new(vec![None; refs.len()]),
        }
    }

    /// The key whose formula is recorded.
    pub(crate) fn key(&self) -> Key {
        self.key
    }

    /// Whether `ast` is the recorded formula.
    pub(crate) fn is_formula(&self, ast: &Expr) -> bool {
        ast as *const Expr as usize == self.ast
    }

    /// The reference node `id` of the recorded formula is, if it is one.
    pub(crate) fn reference(&self, id: NodeId) -> Option<usize> {
        match self.slot.get(id.index()) {
            Some(&k) if k > 0 => Some(k as usize - 1),
            _ => None,
        }
    }

    /// What reference `i` starts from.
    pub(crate) fn root(&self, i: usize) -> &Root {
        &self.roots[i].0
    }

    /// Reference `i` is reading `key`.
    pub(crate) fn reading(&self, i: usize, key: Key) {
        self.reading.borrow_mut()[i] = Some(key);
    }

    /// Reference `i` was reached with `v`.
    pub(crate) fn saw(&self, i: usize, v: &Value) {
        let key = self.reading.borrow_mut()[i].take();
        if matches!(v, Value::Table(_) | Value::Grid(_)) || (self.roots[i].1 && key.is_none()) {
            return;
        }
        let mut seen = self.seen.borrow_mut();
        seen[i] = match &seen[i] {
            Seen::Never => Seen::One(v.clone(), key),
            Seen::One(w, k) if *k == key && same(v, w) => return,
            _ => Seen::Many,
        };
    }

    /// What each of `refs` (the references of the formula, whose source
    /// text is `text`) read, if recorded; written and displayed only when
    /// substituted (a reference inside another one substituted isn't).
    fn record(&self, refs: &[Reference], text: &str, ev: &Evaluator) -> Vec<Option<Read>> {
        let seen = self.seen.borrow();
        // What the chain starting where `refs[i]` does was read from (`h`
        // for `h[2]`, `big` for `big[1].seats`): the longest of the
        // references inside it that start there and read a key.
        let base = |i: usize| {
            let start = refs[i].span.0;
            refs[i + 1..]
                .iter()
                .zip(&seen[i + 1..])
                .take_while(|(r, _)| r.span.0 == start)
                .find_map(|(_, s)| match s {
                    Seen::One(_, key) => *key,
                    _ => None,
                })
        };
        let mut end = 0;
        refs.iter()
            .zip(seen.iter())
            .enumerate()
            .map(|(i, (r, s))| match s {
                Seen::One(v, key) if r.span.0 >= end => {
                    end = r.span.1;
                    ev.load_cells(v);
                    Some(Read {
                        text: one_line(text.get(r.span.0..r.span.1).unwrap_or("")),
                        key: key.or_else(|| base(i)),
                        value: v.clone(),
                        display: crate::value::display_within(v, &ev.reg, SHOWN),
                    })
                }
                _ => None,
            })
            .collect()
    }
}

/// Whether `a` and `b` are the same value, cheaply: lists, tables and
/// errors by address.
fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::List(x), Value::List(y)) => Rc::ptr_eq(x, y),
        (Value::Table(x), Value::Table(y)) => Rc::ptr_eq(x, y),
        (Value::Error(x), Value::Error(y)) => Rc::ptr_eq(x, y),
        (Value::Row(x), Value::Row(y)) => x.table == y.table && x.row == y.row && x.cols == y.cols,
        (Value::List(_) | Value::Table(_) | Value::Error(_) | Value::Row(_), _) => false,
        _ => a == b,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::doc::{parse_doc, Doc, SrcLine};

    fn doc_of(text: &str) -> Doc {
        let lines: Vec<SrcLine> = text
            .lines()
            .enumerate()
            .map(|(no, t)| SrcLine::new(no, t))
            .collect();
        parse_doc(&lines)
    }

    /// The key `name` names in `doc`: `x`, or `t[2].c`.
    fn key_of(doc: &Doc, name: &str) -> Key {
        match name.split_once('[') {
            None => Key::Val(doc.value_idx[name]),
            Some((t, rest)) => {
                let (r, c) = rest.split_once("].").expect("t[r].c");
                let t = doc.table_idx[t];
                let r: usize = r.parse().expect("a row number");
                Key::Cell(t, r - 1, doc.tables[t].col(c).expect("a column"))
            }
        }
    }

    /// What explaining `name` in `text` read: each read's text and display.
    fn reads(text: &str, name: &str) -> Vec<(String, String)> {
        let doc = doc_of(text);
        let mut ev = Evaluator::new(&doc);
        let key = key_of(&doc, name);
        explain(&mut ev, key)
            .reads
            .into_iter()
            .map(|r| (r.text, r.display))
            .collect()
    }

    /// Explaining `name` in `text`: the substituted line, and each read's
    /// text, `get`'s name for what it read, and display.
    fn explained(text: &str, name: &str) -> (Option<String>, Vec<[String; 3]>) {
        let doc = doc_of(text);
        let mut ev = Evaluator::new(&doc);
        let key = key_of(&doc, name);
        let x = explain(&mut ev, key);
        let reads = x
            .reads
            .into_iter()
            .map(|r| {
                let name = r.key.map_or("-".into(), |k| ev.key_label(k));
                [r.text, name, r.display]
            })
            .collect();
        (x.substituted, reads)
    }

    fn triples(t: &[[&str; 3]]) -> Vec<[String; 3]> {
        t.iter().map(|r| r.map(String::from)).collect()
    }

    fn pairs(p: &[(&str, &str)]) -> Vec<(String, String)> {
        p.iter()
            .map(|(a, b)| (a.to_string(), b.to_string()))
            .collect()
    }

    const CASH: &str = include_str!("../tests/fixtures/cash.vx");
    const IF: &str = include_str!("../tests/fixtures/if.vx");
    const ACTIVE: &str = include_str!("../tests/fixtures/active.vx");
    const PRICING: &str = include_str!("../tests/fixtures/pricing.vx");

    #[test]
    fn only_what_evaluating_this_formula_read_is_recorded() {
        assert_eq!(
            reads(CASH, "cash[2].balance"),
            pairs(&[("prev(balance)", "5,000 USD"), ("flow", "1,200 USD")])
        );
        assert_eq!(reads(IF, "x"), pairs(&[("a", "-5")]));
        assert_eq!(explained(IF, "x").0.as_deref(), Some("IF((-5) > 0, b, 0)"));
    }

    #[test]
    fn a_read_names_what_it_read_and_a_negative_is_parenthesised() {
        let (line, reads) = explained(CASH, "cash[1].balance");
        assert_eq!(line.as_deref(), Some("blank ?? 10,000 USD + (-5,000 USD)"));
        assert_eq!(
            reads,
            triples(&[
                ["prev(balance)", "-", "blank"],
                ["opening", "opening", "10,000 USD"],
                ["flow", "cash[1].flow", "-5,000 USD"],
            ])
        );
        let (line, reads) = explained(CASH, "cash[2].balance");
        assert_eq!(line.as_deref(), Some("5,000 USD ?? opening + 1,200 USD"));
        assert_eq!(reads[0][1], "cash[1].balance");
    }

    #[test]
    fn a_column_of_a_row_being_tested_is_not_recorded() {
        // `customer` and `id` are columns of rows being tested; `customers`
        // and `orders` are tables.
        assert_eq!(explained(ACTIVE, "active"), (None, vec![]));
        // One row, so one value each: still a tested row's column. `@a`
        // reaching the explained cell's own row is recorded; reaching a
        // tested row (`x`'s inner `where`) it isn't.
        let text = "# vinex 0.1\n\
            lim = 5\n\
            table o\n| k |\n| - |\n| 1 |\n\n\
            table t\n| a | n = ROWS(o where k == @a and k < lim) |\n| - | - |\n| 1 | |\n\n\
            x = ROWS(t where ROWS(o where k == @a) > 0)\n";
        assert_eq!(explained(text, "x"), (None, vec![]));
        assert_eq!(
            explained(text, "t[1].n"),
            (
                Some("ROWS(o where k == 1 and k < 5)".into()),
                triples(&[["@a", "t[1].a", "1"], ["lim", "lim", "5"]])
            )
        );
    }

    #[test]
    fn names_columns_and_cells_of_the_row_are_recorded_as_get_names_them() {
        assert_eq!(
            explained(PRICING, "customers[2].mrr"),
            (
                Some("40 * 23.20 USD/month".into()),
                triples(&[
                    ["seats", "customers[2].seats", "40"],
                    ["seat_price", "customers[2].seat_price", "23.20 USD/month"],
                ])
            )
        );
        assert_eq!(
            explained(PRICING, "total_mrr"),
            (
                Some("SUM([348 USD/month, 928 USD/month, 3,000 USD/month])".into()),
                triples(&[[
                    "customers.mrr",
                    "customers.mrr",
                    "[348 USD/month, 928 USD/month, 3,000 USD/month]"
                ]])
            )
        );
        assert_eq!(
            explained(PRICING, "ltv").0.as_deref(),
            Some("29 USD/month / 4%/month")
        );
        // A cell named by a condition, read after it.
        let text = format!("{PRICING}x = customers[plan == \"team\"].seats * 2\n");
        assert_eq!(
            explained(&text, "x"),
            (
                Some("40 * 2".into()),
                triples(&[[
                    "customers[plan == \"team\"].seats",
                    "customers[2].seats",
                    "40"
                ]])
            )
        );
    }

    #[test]
    fn a_value_evaluated_before_it_is_explained_still_records_its_reads() {
        // As when a target's condition (`customers[mrr == …]`) reads it.
        let doc = doc_of(PRICING);
        let mut ev = Evaluator::new(&doc);
        let Key::Cell(t, r, c) = key_of(&doc, "customers[2].mrr") else {
            unreachable!()
        };
        ev.cell(t, r, c);
        let x = explain(&mut ev, Key::Cell(t, r, c));
        assert_eq!(x.substituted.as_deref(), Some("40 * 23.20 USD/month"));
        assert_eq!(x.reads.len(), 2);
    }

    #[test]
    fn an_item_of_a_value_is_named_by_the_value_it_is_read_from() {
        // What to explain next is `h` (`h[2]` is an expression); a row of a
        // value holding a table reads the table's own cell.
        let text = format!("{PRICING}h = [7, 8]\ny = h[2] + $h[1]\nbig = customers where seats > 20\nz = big[1].seats\n");
        assert_eq!(
            explained(&text, "y").1,
            triples(&[["h[2]", "h", "8"], ["$h[1]", "h", "7"]])
        );
        assert_eq!(
            explained(&text, "z").1,
            triples(&[["big[1].seats", "customers[2].seats", "40"]])
        );
    }

    #[test]
    fn a_reference_reached_with_different_values_is_dropped() {
        // `o[n].v` reads 10, then 20; `o[1].v` reads 10 both times.
        let text = "# vinex 0.1\n\
            table o\n| k | v |\n| - | - |\n| 1 | 10 |\n| 2 | 20 |\n\n\
            table p\n| n |\n| - |\n| 1 |\n| 2 |\n\n\
            x = ROWS(p where o[n].v > 5 and o[1].v > 0)\n";
        assert_eq!(
            explained(text, "x"),
            (
                Some("ROWS(p where o[n].v > 5 and 10 > 0)".into()),
                triples(&[["o[1].v", "o[1].v", "10"]])
            )
        );
    }

    #[test]
    fn row_records_the_row_number() {
        let text = "# vinex 0.1\ntable t\n| a | r = row() * a | p = prev(a, 2) ?? prev(a) |\n\
            | - | - | - |\n| 3 | | |\n| 4 | | |\n| 5 | | |\n";
        assert_eq!(
            explained(text, "t[2].r"),
            (
                Some("2 * 4".into()),
                triples(&[["row()", "-", "2"], ["a", "t[2].a", "4"]])
            )
        );
        assert_eq!(
            explained(text, "t[3].p"),
            (
                Some("3 ?? prev(a)".into()),
                triples(&[["prev(a, 2)", "t[1].a", "3"]])
            )
        );
    }

    #[test]
    fn the_formula_is_rebuilt_on_one_line_without_comments() {
        let text = "# vinex 0.1\nb = (2 +\n  3)  # => 5\nc = SUM(  # the parts\n  [1,\n   2]\n)\nd = 1  +  2\n";
        let doc = doc_of(text);
        let mut ev = Evaluator::new(&doc);
        let formula = |ev: &mut Evaluator, name| explain(ev, key_of(&doc, name)).formula;
        assert_eq!(formula(&mut ev, "b"), "(2 + 3)");
        assert_eq!(formula(&mut ev, "c"), "SUM([1, 2])");
        // Spacing within a line is as written (design D8).
        assert_eq!(formula(&mut ev, "d"), "1  +  2");
    }

    #[test]
    fn a_part_computed_once_for_every_row_is_still_read_by_the_explained_row() {
        // Row 1, read through `prev`, computes `SUM(o.v)` for every row.
        let text = "# vinex 0.1\ntable o\n| v |\n| - |\n| 2 |\n\n\
            table t\n| a | s = (prev(s) ?? 0) + SUM(o.v) |\n| - | - |\n| 1 | |\n| 1 | |\n";
        assert_eq!(
            explained(text, "t[2].s"),
            (
                Some("(2 ?? 0) + SUM([2])".into()),
                triples(&[["prev(s)", "t[1].s", "2"], ["o.v", "o.v", "[2]"]])
            )
        );
    }

    #[test]
    fn a_long_display_is_cut_at_200_characters() {
        let text = format!("# vinex 0.1\ns = \"{}\"\nx = s & \"!\"\n", "é".repeat(300));
        let (line, reads) = explained(&text, "x");
        let shown = format!("\"{}…", "é".repeat(199));
        assert_eq!(reads[0][2], shown);
        assert_eq!(line, Some(format!("{shown} & \"!\"")));
    }

    #[test]
    fn a_value_is_declared_at_its_name_and_a_column_at_its_header() {
        let doc = doc_of(PRICING);
        let at = |name: &str| declared_at(&doc, key_of(&doc, name));
        // 0-based lines and byte columns.
        assert_eq!(at("price"), Some((5, 0)));
        assert_eq!(at("customers[2].seats"), Some((20, 9)));
        let mrr = Key::Col(doc.table_idx["customers"], 3);
        assert_eq!(declared_at(&doc, mrr), Some((20, 41)));
    }

    #[test]
    fn explaining_takes_the_steps_getting_takes() {
        let mut text = String::from("# vinex 0.1\ntable t\n| amount |\n| - |\n");
        for i in 0..1000 {
            text.push_str(&format!("| {} |\n", i % 10));
        }
        text.push_str("x = ROWS(t where amount > 5)\n");
        let doc = doc_of(&text);
        let x = doc.value_idx["x"];
        // Whether evaluating `x` (by `explain` or not) fits in `steps`.
        let fits = |steps: u64, explained: bool| {
            crate::limits::set(crate::limits::Limits {
                steps,
                ..Default::default()
            });
            let mut ev = Evaluator::new(&doc);
            let v = if explained {
                explain(&mut ev, Key::Val(x)).value
            } else {
                ev.value(x)
            };
            let ok = crate::limits::exceeded().is_none();
            assert!(!ok || crate::value::display(&v, &ev.reg) == "400");
            ok
        };
        let (mut lo, mut hi) = (1, 1_000_000);
        while lo < hi {
            let mid = (lo + hi) / 2;
            if fits(mid, false) {
                hi = mid;
            } else {
                lo = mid + 1;
            }
        }
        assert!(lo > 1000 && !fits(lo - 1, false));
        assert!(fits(lo, true), "explain needs more than get's {lo} steps");
        crate::limits::set(crate::limits::Limits::default());
    }
}
