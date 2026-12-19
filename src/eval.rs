//! Lazy, memoised evaluation over the dependency graph (§6.6).

use crate::ast::{BinOp, Expr, Node, NodeId, Span};
use crate::doc::{CellContent, ColSpec, Column, Doc, LitAt, Source};
use crate::ops;
use crate::parser::ParseError;
use crate::resolve::{Found, Shadow};
use crate::units::Registry;
use crate::util::{cell_name, closest, is_cell_ref, parse_cell_ref, past_sheet};
use crate::value::SHOWN_DEPTH;
use crate::value::{to_text, CallSite, Frame as Place, RowVal, Rows, TableVal, Value, VxError};
use std::cell::{Cell as StdCell, OnceCell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

/// Something evaluated once and memoised: a value, a table cell, a grid
/// cell or a column. (A whole table is a view, read cell by cell.)
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Key {
    Val(usize),
    Cell(usize, usize, usize),
    GCell(usize, usize, usize),
    Col(usize, usize),
    /// A grid range, by its index in [`Evaluator::ranges`].
    Range(u32),
}

/// Where a formula is evaluated: its source, the row of a computed column
/// or cell formula, its grid, and whether Excel rules apply.
#[derive(Clone, Copy)]
pub struct Ctx {
    pub src: usize,
    /// Declared table and row being computed.
    pub row: Option<(usize, usize)>,
    pub grid: Option<usize>,
    pub excel: bool,
}

impl Ctx {
    pub fn top(src: usize) -> Ctx {
        Ctx {
            src,
            row: None,
            grid: None,
            excel: false,
        }
    }
}

/// Where a key's evaluation stands.
enum Slot {
    Done(Value),
    /// Being evaluated: its position on the machine's `active` stack.
    Active(u32),
    /// Finished as part of a cycle whose last member is still being
    /// evaluated: its Tarjan index.
    Pending(u32),
}

pub struct Evaluator<'d> {
    pub doc: &'d Doc,
    pub reg: Registry,
    memo: RefCell<crate::util::FastMap<Key, Slot>>,
    /// Each declared table's column names and indexes, shared by its views.
    columns: Vec<Columns>,
    /// Shared lists known to hold no table or row within so many levels,
    /// kept alive so their address stays theirs: showing values that hold
    /// each other then walks each list once.
    plain_lists: RefCell<PlainLists>,
    /// Lists walked looking for tables and rows to read, and cells read
    /// into tables and rows (for tests).
    lists_walked: StdCell<u64>,
    cells_loaded: StdCell<u64>,
    /// Parts of computed columns' formulas that are the same in every row
    /// (formula, node), once computed, and for each formula which parts
    /// those are.
    invariant: RefCell<crate::util::FastMap<(usize, usize), Value>>,
    invariant_parts: RefCell<HashMap<usize, Rc<Vec<bool>>>>,
    /// The grid ranges read so far (grid and bounds), each a key of its
    /// own so that a range is gathered once however many formulas read it.
    ranges: RefCell<(Vec<GridRange>, HashMap<GridRange, u32>)>,
    /// The lists grid ranges gathered, by address (kept alive so their
    /// address stays theirs), and built-ins applied to nothing but them:
    /// `= A1 / SUM(A:A)` down a column sums the column once.
    range_lists: RefCell<HashMap<*const Vec<Value>, Rc<Vec<Value>>>>,
    range_calls: RefCell<HashMap<RangeCall, Value>>,
    /// The errors lists hold, for text made from them (§12.2).
    pub(crate) held: crate::value::HeldErrors,
    /// Top-level names by length, once a suggestion needs them.
    top_names: OnceCell<Vec<(usize, String)>>,
    /// The most tasks a machine held at once (for tests).
    #[cfg(test)]
    most_tasks: StdCell<usize>,
    extra: Vec<Source>,
    /// Static `ref` errors (§12.1), found when a column is first missing.
    static_refs: RefCell<StaticRefs>,
    pub value_overrides: HashMap<usize, (Result<Expr, ParseError>, usize)>,
    pub cell_overrides: HashMap<(usize, usize, usize), CellContent>,
    /// Names in conditions in function bodies found hiding another one
    /// (`shadowed-name`), and where, so each is noted once.
    shadows: RefCell<Shadows>,
    /// Warnings raised while evaluating (`convention`, §12.1), in the order
    /// they were raised, each once per formula or column and what it is
    /// about. Commands that answer a request report those raised by it.
    warnings: RefCell<(Vec<RtWarning>, HashSet<WarnKey>)>,
    /// The literal cells' conversions warned already, by scope and pair.
    lit_raised: RefCell<HashSet<(WarnScope, u32)>>,
    /// The names that meant something when evaluated, by source and
    /// offset (for the static resolution's tests).
    #[cfg(test)]
    pub(crate) resolved: RefCell<std::collections::HashSet<(usize, usize)>>,
    /// `explain`'s read recorder (design D14): `None` for every other
    /// command, and checked at reference nodes only.
    pub(crate) recorder: Option<crate::explain::Recorder>,
}

/// Static `ref` errors by (source, node): the document's, once looked
/// for, and those of each command-line expression looked in.
#[derive(Default)]
struct StaticRefs {
    doc_done: bool,
    done: HashSet<usize>,
    at: HashMap<(usize, usize), Value>,
}

/// A warning found while evaluating, where it was found: a `convention`
/// warning about converting between calendar unit `cal` and fixed unit
/// `fixed` (§8.3). Its text is made when it is reported.
#[derive(Clone, Debug, PartialEq)]
pub struct RtWarning {
    pub code: &'static str,
    pub cal: String,
    pub fixed: String,
    /// The source and bytes it is about.
    pub origin: (usize, Span),
}

/// What a warning is noted once for: a formula (by source) or a column.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum WarnScope {
    Formula(usize),
    Column(usize, usize),
}

/// A warning's scope and the units it is about: noted once.
type WarnKey = (WarnScope, String, String);

/// Names found hiding another one, and their places (source, offset).
type Shadows = (Vec<Shadow>, HashSet<(usize, usize)>);

/// Lists known to hold no table or row within so many levels, by address.
type PlainLists = HashMap<*const Vec<Value>, (usize, Rc<Vec<Value>>)>;

/// A grid and the bounds of a range of it: first and last column, first
/// and last row.
type GridRange = (usize, [usize; 4]);

/// A built-in, whether Excel rules apply, and the range lists it is given.
type RangeCall = (String, bool, Vec<*const Vec<Value>>);

/// Column names, and each one's column in a declared table.
type Columns = (Rc<Vec<String>>, Rc<Vec<usize>>);

pub fn parse_error_value(e: &ParseError, src: usize) -> Value {
    Value::Error(Rc::new(VxError::new(
        e.code,
        e.msg.clone(),
        e.hint.clone(),
        Some((src, e.span)),
    )))
}

impl Drop for Evaluator<'_> {
    fn drop(&mut self) {
        self.reset();
    }
}

/// An error with a hint, if there is one.
fn err_with(code: &'static str, msg: String, hint: Option<String>) -> Value {
    match hint {
        Some(h) => Value::err_hint(code, msg, h),
        None => Value::err(code, msg),
    }
}

/// Errors that win at the point of reading (§12.2): a value that reads one is
/// that error, whatever it does with it.
fn is_taint(v: &Value) -> bool {
    matches!(v, Value::Error(e) if e.code == "cycle" || e.code == "unknown-name" || e.wins)
}

/// The place a key is in an error's `cause` (§12.2); columns are none.
fn place_of(key: Key) -> Option<Place> {
    let n = |i: usize| i as u32;
    match key {
        Key::Val(i) => Some(Place::Value(n(i))),
        Key::Cell(t, r, c) => Some(Place::Cell(n(t), n(r), n(c))),
        Key::GCell(g, r, c) => Some(Place::GridCell(n(g), n(r), n(c))),
        Key::Col(..) | Key::Range(_) => None,
    }
}

/// `v`, an error read from `key`, having passed through it.
fn through(v: Value, key: Key) -> Value {
    match (v, place_of(key)) {
        (Value::Error(e), Some(p)) => Value::Error(VxError::through(&e, p)),
        (v, _) => v,
    }
}

/// `v` as reported for `key` itself: its error without `key` as the
/// nearest place it passed through.
pub fn as_own(v: Value, key: Key) -> Value {
    match v {
        Value::Error(e) if e.head().is_some() && e.head() == place_of(key).as_ref() => {
            Value::Error(VxError::below_head(&e))
        }
        v => v,
    }
}

/// Where a place in an error's `cause` is (§12.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlaceAt {
    /// A byte offset in a source.
    Src(usize, usize),
    /// A 0-based file line and a byte column in it.
    Line(usize, usize),
}

impl<'d> Evaluator<'d> {
    pub fn new(doc: &'d Doc) -> Evaluator<'d> {
        Evaluator {
            doc,
            reg: doc.reg.clone(),
            memo: RefCell::new(Default::default()),
            columns: doc
                .tables
                .iter()
                .map(|t| {
                    let names = t.cols.iter().map(|c| c.name.clone()).collect();
                    (Rc::new(names), Rc::new((0..t.cols.len()).collect()))
                })
                .collect(),
            plain_lists: RefCell::new(HashMap::new()),
            lists_walked: StdCell::new(0),
            cells_loaded: StdCell::new(0),
            invariant: RefCell::new(Default::default()),
            invariant_parts: RefCell::new(HashMap::new()),
            ranges: RefCell::default(),
            range_lists: RefCell::default(),
            range_calls: RefCell::default(),
            held: Default::default(),
            top_names: OnceCell::new(),
            #[cfg(test)]
            most_tasks: StdCell::new(0),
            extra: Vec::new(),
            static_refs: RefCell::default(),
            value_overrides: HashMap::new(),
            cell_overrides: HashMap::new(),
            shadows: RefCell::new(Default::default()),
            warnings: RefCell::default(),
            lit_raised: RefCell::default(),
            #[cfg(test)]
            resolved: RefCell::new(Default::default()),
            recorder: None,
        }
    }

    pub fn add_source(&mut self, s: Source) -> usize {
        self.extra.push(s);
        self.doc.sources.len() + self.extra.len() - 1
    }

    pub fn source(&self, id: usize) -> &Source {
        if id < self.doc.sources.len() {
            &self.doc.sources[id]
        } else {
            &self.extra[id - self.doc.sources.len()]
        }
    }

    /// Forgets `key`'s value, if it has one, so that the next read
    /// evaluates it again (`explain`, after a target's condition read it).
    pub(crate) fn forget(&self, key: Key) {
        let mut memo = self.memo.borrow_mut();
        if let Some(Slot::Done(_)) = memo.get(&key) {
            memo.remove(&key);
        }
    }

    /// Forgets every value, without recursing through values that hold
    /// each other.
    pub fn reset(&self) {
        let mut values: Vec<Value> = self
            .memo
            .borrow_mut()
            .drain()
            .filter_map(|(_, slot)| match slot {
                Slot::Done(v) => Some(v),
                _ => None,
            })
            .collect();
        let plain = self.plain_lists.borrow_mut().drain().collect::<Vec<_>>();
        values.extend(plain.into_iter().map(|(_, (_, l))| Value::List(l)));
        values.extend(self.invariant.borrow_mut().drain().map(|(_, v)| v));
        values.extend(self.range_calls.borrow_mut().drain().map(|(_, v)| v));
        let lists = self.range_lists.borrow_mut().drain().collect::<Vec<_>>();
        values.extend(lists.into_iter().map(|(_, l)| Value::List(l)));
        // Formulas are known by address: overrides added later may reuse one.
        self.invariant_parts.borrow_mut().clear();
        // Static `ref` errors follow the overrides, which may change.
        *self.static_refs.borrow_mut() = StaticRefs::default();
        crate::value::drop_flat(values);
    }

    fn key_name(&self, k: &Key) -> String {
        match k {
            Key::Val(i) => self.doc.values[*i].name.clone(),
            Key::Cell(t, r, c) => {
                let t = &self.doc.tables[*t];
                format!("{}[{}].{}", t.name, r + 1, t.cols[*c].name)
            }
            Key::GCell(g, r, c) => format!("{}.{}", self.doc.grids[*g].name, cell_name(*c, *r)),
            Key::Col(t, c) => format!(
                "{}.{}",
                self.doc.tables[*t].name, self.doc.tables[*t].cols[*c].name
            ),
            Key::Range(i) => {
                let (g, [c1, c2, r1, r2]) = self.ranges.borrow().0[*i as usize];
                let (a, b) = (cell_name(c1, r1), cell_name(c2, r2));
                format!("{}.{a}:{b}", self.doc.grids[g].name)
            }
        }
    }

    /// The name of a place in an error's `cause`: `ltv`, `t[2].b`, `g.A1`,
    /// or the function called.
    pub fn frame_name(&self, p: &Place) -> String {
        let u = |i: u32| i as usize;
        match p {
            Place::Value(i) => self.key_name(&Key::Val(u(*i))),
            Place::Cell(t, r, c) => self.key_name(&Key::Cell(u(*t), u(*r), u(*c))),
            Place::GridCell(g, r, c) => self.key_name(&Key::GCell(u(*g), u(*r), u(*c))),
            Place::Call(site) => site.name.clone(),
        }
    }

    /// Where a place in an error's `cause` is: a value where its formula
    /// starts, a table or grid cell at the cell, a call at the call. (A grid
    /// cell that isn't written is blank: never an error, never a place.)
    pub fn frame_at(&self, p: &Place) -> PlaceAt {
        let u = |i: u32| i as usize;
        let formula = |key: Key| {
            let (e, src) = self.key_expr(key)?;
            let start = match e {
                Ok(e) => e.span().0,
                Err(_) => {
                    let text = &self.source(src).text;
                    text.len() - text.trim_start().len()
                }
            };
            Some(PlaceAt::Src(src, start))
        };
        match p {
            Place::Value(i) => formula(Key::Val(u(*i))).unwrap_or_else(|| {
                let d = &self.doc.values[u(*i)];
                PlaceAt::Src(d.src, 0)
            }),
            Place::Cell(t, r, c) => {
                let cell = &self.doc.tables[u(*t)].rows[u(*r)][u(*c)];
                let text = self
                    .doc
                    .line_text
                    .get(&cell.line)
                    .map_or("", String::as_str);
                let raw = text.get(cell.start..cell.end).unwrap_or("");
                // Its text, or one space into an empty cell.
                let lead = match raw.len() - raw.trim_start().len() {
                    n if n == raw.len() => n.min(1),
                    n => n,
                };
                PlaceAt::Line(cell.line, cell.start + lead)
            }
            Place::GridCell(g, r, c) => {
                let grid = &self.doc.grids[u(*g)];
                match grid.cells.get(&(u(*r), u(*c))) {
                    Some((_, cell)) => PlaceAt::Line(cell.line, cell.col),
                    None => PlaceAt::Line(grid.line, 0),
                }
            }
            Place::Call(site) => PlaceAt::Src(site.src, site.at),
        }
    }

    /// Attaches the location to an error that doesn't have one yet.
    fn locate(&self, v: Value, src: usize, span: Span) -> Value {
        match v {
            Value::Error(e) if e.origin.is_none() => {
                let mut e = (*e).clone();
                e.origin = Some((src, span));
                Value::Error(Rc::new(e))
            }
            v => v,
        }
    }

    pub fn value(&self, idx: usize) -> Value {
        self.demand(Key::Val(idx))
    }

    pub fn value_by_name(&self, name: &str) -> Option<Value> {
        // A file for another vinex version answers every request with
        // its error (§4.1).
        if let Some(v) = &self.doc.refused {
            return Some(v.clone());
        }
        if let Some(&i) = self.doc.value_idx.get(name) {
            return Some(self.value(i));
        }
        if let Some(&t) = self.doc.table_idx.get(name) {
            return Some(self.table(t));
        }
        None
    }

    /// A view of all of declared table `t`.
    fn view(&self, t: usize) -> TableVal {
        let (cols, col_idx) = &self.columns[t];
        TableVal {
            table: t,
            cols: cols.clone(),
            col_idx: col_idx.clone(),
            rows: Rows::First(self.doc.tables[t].rows.len()),
            cells: OnceCell::new(),
        }
    }

    /// The `limit` error of a declared table with too many rows (§14.6).
    fn too_many_rows(&self, t: usize) -> Option<Value> {
        let table = &self.doc.tables[t];
        table.too_many_rows.then(|| {
            let max = crate::num::group_thousands(&crate::doc::MAX_ROWS.to_string());
            Value::err(
                "limit",
                format!("table `{}` has more than {max} rows", table.name),
            )
        })
    }

    fn cell_content(&self, t: usize, r: usize, c: usize) -> &CellContent {
        self.cell_overrides
            .get(&(t, r, c))
            .unwrap_or(&self.doc.tables[t].rows[r][c].content)
    }

    /// A value known without evaluating anything: a literal, or one
    /// evaluated already.
    fn known(&self, key: Key) -> Option<Value> {
        self.immediate(key)
            .or_else(|| match self.memo.borrow().get(&key) {
                Some(Slot::Done(v)) => Some(v.clone()),
                _ => None,
            })
    }

    pub fn cell(&self, t: usize, r: usize, c: usize) -> Value {
        self.demand(Key::Cell(t, r, c))
    }

    /// What computed column `c`'s formula gives in row `r`, whatever the
    /// cell holds (a per-row override, `check --overrides`): its `parse`
    /// error when it doesn't parse, `None` when the column has no formula.
    pub fn column_formula_value(&self, t: usize, r: usize, c: usize) -> Option<Value> {
        let table = &self.doc.tables[t];
        let col = &table.cols[c];
        let (e, src) = col.formula.as_ref()?;
        // A formula that doesn't parse gives its error in every row.
        let e = match e {
            Ok(e) => e,
            Err(pe) => return Some(parse_error_value(pe, *src)),
        };
        let ctx = Ctx {
            src: *src,
            row: Some((t, r)),
            grid: None,
            excel: table.excel,
        };
        Some(self.apply_col_spec(self.eval(e, ctx), col))
    }

    pub fn column(&self, t: usize, c: usize) -> Value {
        self.demand(Key::Col(t, c))
    }

    /// Declared table `t`, its cells read.
    pub fn table(&self, t: usize) -> Value {
        if let Some(e) = self.too_many_rows(t) {
            return e;
        }
        let v = Value::Table(Rc::new(self.view(t)));
        self.load_cells(&v);
        v
    }

    /// Reads the cells of every table and row in `v` that JSON or a
    /// Markdown table shows. A value from this evaluator has only the cells
    /// its display shows read (rows, not tables).
    pub fn load_cells(&self, v: &Value) {
        if crate::limits::exceeded().is_some() {
            return;
        }
        let mut m = Machine::new();
        m.vals.push(v.clone());
        m.tasks.push(Task::LoadTop(1, Reads::All));
        self.drain(&mut m);
    }

    /// The JSON of `v` (§14.3), its cells read.
    pub fn json(&self, v: &Value) -> serde_json::Value {
        self.load_cells(v);
        crate::value::to_json(v, &self.reg)
    }

    /// [`Evaluator::json`] as text, written without building the tree.
    pub fn json_text(&self, v: &Value) -> String {
        self.load_cells(v);
        crate::value::json_text(v, &self.reg)
    }

    pub fn grid_cell(&self, g: usize, row: usize, col: usize) -> Value {
        self.demand(Key::GCell(g, row, col))
    }

    /// The expression a key evaluates and its source, or `None` for keys
    /// built from other keys (columns) and cells that hold no formula.
    fn key_expr(&self, key: Key) -> Option<(&Result<Expr, ParseError>, usize)> {
        match key {
            Key::Val(i) => Some(match self.value_overrides.get(&i) {
                Some((e, s)) => (e, *s),
                None => (&self.doc.values[i].expr, self.doc.values[i].src),
            }),
            Key::Cell(t, r, c) => match self.cell_content(t, r, c) {
                CellContent::Formula(e, src) => Some((e, *src)),
                CellContent::Output(_) => self.doc.tables[t].cols[c]
                    .formula
                    .as_ref()
                    .map(|(e, src)| (e, *src)),
                CellContent::Blank | CellContent::Lit(_) => None,
            },
            Key::GCell(g, row, col) => match self.doc.grids[g].cells.get(&(row, col)) {
                Some((_, cell)) => match &cell.content {
                    CellContent::Formula(e, src) => Some((e, *src)),
                    _ => None,
                },
                None => None,
            },
            Key::Col(..) | Key::Range(_) => None,
        }
    }

    /// The formula a key evaluates, if it has one that parses: the
    /// expression, its source, and where the formula starts in the source's
    /// text (after a value's `=`).
    pub(crate) fn formula_of(&self, key: Key) -> Option<(&Expr, usize, usize)> {
        let (Ok(e), src) = self.key_expr(key)? else {
            return None;
        };
        let from = match key {
            Key::Val(_) => self.source(src).text.find('=').map_or(0, |k| k + 1),
            _ => 0,
        };
        Some((e, src, from))
    }

    /// A key's value when it needs no evaluation: data cells, empty cells
    /// and formulas that didn't parse.
    fn immediate(&self, key: Key) -> Option<Value> {
        if let Some((e, src)) = self.key_expr(key) {
            return match e {
                Ok(_) => None,
                Err(pe) => Some(parse_error_value(pe, src)),
            };
        }
        match key {
            Key::Val(_) | Key::Col(..) | Key::Range(_) => None,
            Key::Cell(t, r, c) => Some(match self.cell_content(t, r, c) {
                CellContent::Lit(v) => {
                    if !self.doc.lit_conventions.is_empty()
                        && !self.cell_overrides.contains_key(&(t, r, c))
                    {
                        self.lit_convention(LitAt::Cell(t, r, c), WarnScope::Column(t, c));
                    }
                    v.clone()
                }
                _ => Value::Blank,
            }),
            Key::GCell(g, row, col) => Some(match self.doc.grids[g].cells.get(&(row, col)) {
                Some((_, cell)) => match &cell.content {
                    CellContent::Lit(v) => {
                        if !self.doc.lit_conventions.is_empty() {
                            let at = LitAt::GCell(g, row, col);
                            if let Some(&(_, src)) = self.doc.lit_conventions.get(&at) {
                                self.lit_convention(at, WarnScope::Formula(src));
                            }
                        }
                        v.clone()
                    }
                    _ => Value::Blank,
                },
                None => Value::Blank,
            }),
        }
    }

    /// Reading literal cell `at`: when its unit converts between calendar
    /// and fixed time, the `convention` warning, once per `scope` and unit
    /// pair, at the cell (§8.3).
    fn lit_convention(&self, at: LitAt, scope: WarnScope) {
        let Some(&(k, src)) = self.doc.lit_conventions.get(&at) else {
            return;
        };
        if !self.lit_raised.borrow_mut().insert((scope, k)) {
            return;
        }
        let (cal, fixed) = &self.doc.convention_pairs[k as usize];
        let origin = (src, self.as_written(src));
        self.raise(scope, (cal.clone(), fixed.clone()), origin);
    }

    /// A key's value, evaluated on a new machine if it isn't known yet.
    fn demand(&self, key: Key) -> Value {
        // Out of a resource: the work on the file is over (§14.6).
        if crate::limits::exceeded().is_some() {
            return resource_error();
        }
        // Known already, and with no cells to read for output.
        let known = match self.immediate(key) {
            Some(v) => Some(v),
            None => match self.memo.borrow().get(&key) {
                Some(Slot::Done(v)) => Some(v.clone()),
                _ => None,
            },
        };
        if let Some(v) = known.filter(|v| !is_container(v)) {
            return as_own(v, key);
        }
        let mut m = Machine::new();
        m.direct = Some(key);
        match self.read(&mut m, key) {
            Read::Now(v) => m.vals.push(v),
            Read::Later(k) => self.enter(&mut m, k),
            Read::Stop => {}
        }
        self.run(m)
    }

    /// Reads `key` for the key being evaluated (the top of `m.active`).
    /// `Later` means the caller must schedule what it does with the value,
    /// then [`Evaluator::enter`] the key; `Stop` means the reader was
    /// aborted (it read a cycle) and the caller must return.
    fn read(&self, m: &mut Machine, key: Key) -> Read {
        if let Some(v) = self.immediate(key) {
            return Read::Now(through(v, key));
        }
        let found = match self.memo.borrow().get(&key) {
            None => None,
            Some(Slot::Done(v)) => return Read::Now(v.clone()),
            Some(Slot::Active(pos)) => Some(m.active[*pos as usize].index),
            Some(Slot::Pending(index)) => Some(*index),
        };
        match found {
            None => Read::Later(key),
            Some(index) => {
                // A cycle: the reader is part of it.
                let a = m.active.last_mut().expect("a reader");
                a.low = a.low.min(index);
                a.cyclic = true;
                a.last = Some(key);
                self.abort(m, Value::err("cycle", "circular dependency"));
                Read::Stop
            }
        }
    }

    /// Reads `key` as the value of node `id`.
    fn read_at<'e>(&'e self, m: &mut Machine<'e>, f: u32, id: NodeId, key: Key) {
        // What an expression is, it is reported as: `t[-1].b` is that cell.
        if m.active.len() == 1 && m.root == Some((f, id)) {
            m.direct = Some(key);
        }
        if self.recorder.is_some() {
            if let Some((r, i)) = self.recorded(m, f, id) {
                r.reading(i, key);
            }
        }
        match self.read(m, key) {
            Read::Now(v) => self.done(m, f, id, v),
            Read::Later(k) => {
                m.tasks.push(Task::Locate(f, id));
                self.enter(m, k);
            }
            Read::Stop => {}
        }
    }

    /// Stops evaluating the key on top of `m.active`: its value is `err`.
    fn abort(&self, m: &mut Machine, err: Value) {
        let a = m.active.last_mut().expect("a key being evaluated");
        m.tasks.truncate(a.tasks);
        m.vals.truncate(a.vals);
        m.frames.truncate(a.frames);
        a.fns.clear();
        m.vals.push(err);
    }

    /// Starts evaluating `key`: its [`Task::Finish`] runs once its value is
    /// on the value stack.
    fn enter<'e>(&'e self, m: &mut Machine<'e>, key: Key) {
        m.tasks.push(Task::Finish);
        if let Some(reader) = m.active.last_mut() {
            reader.last = Some(key);
        }
        let index = m.next_index;
        m.next_index += 1;
        self.memo
            .borrow_mut()
            .insert(key, Slot::Active(m.active.len() as u32));
        m.active.push(Active {
            key: Some(key),
            tasks: m.tasks.len(),
            vals: m.vals.len(),
            frames: m.frames.len(),
            fns: Vec::new(),
            index,
            low: index,
            cyclic: false,
            last: None,
            taint: None,
        });
        if let Key::Col(t, c) = key {
            let n = self.doc.tables[t].rows.len();
            m.tasks.push(Task::Gather(Box::new(Gather::new(
                Many::Col(t, c),
                n,
                None,
            ))));
            return;
        }
        if let Key::Range(i) = key {
            let many = self.grid_cells(i);
            m.tasks
                .push(Task::Gather(Box::new(Gather::new(many, 0, None))));
            return;
        }
        let (Some((Ok(ast), src)), Some(mut ctx)) = (self.key_expr(key), self.key_ctx(key)) else {
            unreachable!("keys without a formula are immediate")
        };
        ctx.src = src;
        m.frames.push(Frame {
            ast,
            scope: Scope::of(ctx),
        });
        let f = (m.frames.len() - 1) as u32;
        m.tasks.push(Task::Eval(f, ast.root()));
    }

    /// Where a key's formula is evaluated (its source is set apart).
    fn key_ctx(&self, key: Key) -> Option<Ctx> {
        let ctx = Ctx::top(0);
        match key {
            Key::Val(_) => Some(ctx),
            Key::Cell(t, r, _) => Some(Ctx {
                row: Some((t, r)),
                excel: self.doc.tables[t].excel,
                ..ctx
            }),
            Key::GCell(g, _, _) => Some(Ctx {
                grid: Some(g),
                excel: true,
                ..ctx
            }),
            Key::Col(..) | Key::Range(_) => None,
        }
    }

    /// The key on top of `m.active` is evaluated: its value is on the value
    /// stack. Memoises it, or, when it is part of a cycle, waits for the
    /// cycle's first-entered member and then gives every member the cycle's
    /// error (Tarjan's algorithm, run on the evaluation itself).
    fn finish(&self, m: &mut Machine) {
        let a = m.active.pop().expect("a key being evaluated");
        let key = a.key.expect("the root never finishes");
        let v = m.pop();
        m.frames.truncate(a.frames);
        if a.low < a.index {
            // Part of a cycle that continues below: the reader is in it too.
            self.memo.borrow_mut().insert(key, Slot::Pending(a.index));
            m.pending.push(PendingKey {
                key,
                index: a.index,
                last: a.last.expect("a cycle member read the next one"),
            });
            let reader = m.active.last_mut().expect("a reader");
            reader.low = reader.low.min(a.low);
            reader.cyclic = true;
            self.abort(m, Value::err("cycle", "circular dependency"));
            return;
        }
        let v = if a.cyclic {
            let mut members = vec![(key, a.last.expect("a cycle member read the next one"))];
            while m.pending.last().is_some_and(|p| p.index > a.index) {
                let p = m.pending.pop().expect("checked");
                members.push((p.key, p.last));
            }
            let err = self.cycle_error(&members);
            let mut memo = self.memo.borrow_mut();
            for (k, _) in &members {
                memo.insert(*k, Slot::Done(through(err.clone(), *k)));
            }
            through(err, key)
        } else {
            let v = through(settle(self.post_process(key, v), a.taint), key);
            self.memo.borrow_mut().insert(key, Slot::Done(v.clone()));
            v
        };
        m.vals.push(v);
    }

    /// The error every member of a cycle gets: located at the formula of its
    /// first member in file order, with the path from there.
    fn cycle_error(&self, members: &[(Key, Key)]) -> Value {
        let next: HashMap<Key, Key> = members.iter().copied().collect();
        let first = members
            .iter()
            .filter_map(|(k, _)| Some((self.key_pos(*k)?, *k)))
            .min_by_key(|(pos, _)| *pos)
            .map(|(_, k)| k)
            .unwrap_or(members[0].0);
        // Each member read exactly one other member last: following those
        // reads from `first` goes round the cycle once.
        let mut path = vec![first];
        let mut k = next.get(&first).copied();
        while let Some(n) = k.filter(|n| *n != first && path.len() < members.len()) {
            path.push(n);
            k = next.get(&n).copied();
        }
        const SHOWN: usize = 10;
        let mut names: Vec<String> = path.iter().take(SHOWN).map(|k| self.key_name(k)).collect();
        if path.len() > SHOWN {
            names.push(format!("… ({} more)", path.len() - SHOWN));
        }
        names.push(self.key_name(&first));
        let origin = self
            .key_expr(first)
            .and_then(|(e, src)| Some((src, e.as_ref().ok()?.span())));
        Value::Error(Rc::new(VxError::new(
            "cycle",
            format!("circular dependency: {}", names.join(" → ")),
            None,
            origin,
        )))
    }

    /// Where a key's formula is in the file, for ordering cycle members:
    /// line, column, then row (the cells of a computed column share one
    /// formula). `None` for tables and columns.
    fn key_pos(&self, key: Key) -> Option<(usize, usize, usize)> {
        let (e, src) = self.key_expr(key)?;
        let (line, col) = self.source(src).loc(e.as_ref().ok()?.span().0);
        let row = match key {
            Key::Cell(_, r, _) | Key::GCell(_, r, _) => r,
            _ => 0,
        };
        Some((line, col, row))
    }

    /// A key's value as stored: cells take their column's unit (§9.2).
    fn post_process(&self, key: Key, v: Value) -> Value {
        let Key::Cell(t, r, c) = key else { return v };
        let col = &self.doc.tables[t].cols[c];
        // In a data column with a unit, a plain number takes the unit, as a
        // bare number does (§9.2).
        let v = match (self.cell_content(t, r, c), &col.spec, &v) {
            (
                CellContent::Formula(..),
                Some(ColSpec::Unit(u, crate::value::Hint::None)),
                Value::Num(n),
            ) if col.formula.is_none() && n.unit.is_none() && !n.hint.is_some() && !u.is_none() => {
                crate::doc::apply_spec(v, &col.spec, &self.reg, &col.name, true)
            }
            _ => v,
        };
        let v = self.apply_col_spec(v, col);
        // Into the column's unit between calendar and fixed time: the
        // formula (the cell's, or the column's) warns (§8.3).
        if self.reg.noted() {
            match self.key_expr(key) {
                Some((_, src)) => self.formula_conventions(src),
                None => drop(self.reg.take_notes()),
            }
        }
        match v {
            // Taking the column's unit failed: it starts in the formula
            // (the cell's, or the column's).
            Value::Error(e) if e.origin.is_none() => match self.key_expr(key) {
                Some((_, src)) => {
                    let mut e = (*e).clone();
                    e.origin = Some((src, self.as_written(src)));
                    Value::Error(Rc::new(e))
                }
                None => Value::Error(e),
            },
            v => v,
        }
    }

    /// Runs the machine until its work stack is empty: the root's value,
    /// with the cells of the tables and rows in it read (for output).
    fn run<'e>(&'e self, m: Machine<'e>) -> Value {
        self.run_read(m).0
    }

    /// [`Evaluator::run`], and the key the root's value is a read of.
    fn run_read<'e>(&'e self, mut m: Machine<'e>) -> (Value, Option<Key>) {
        self.drain(&mut m);
        let v = m.pop();
        let taint = m.active.last_mut().expect("the root").taint.take();
        let mut v = settle(v, taint);
        let direct = m.direct;
        if let Some(key) = direct {
            v = as_own(v, key);
        }
        m.vals.push(v);
        (self.output(m), direct)
    }

    /// Reads the cells of the tables and rows in the value on `m`'s value
    /// stack, for output: what they read is not a dependency of anything.
    fn output<'e>(&'e self, mut m: Machine<'e>) -> Value {
        m.tasks.push(Task::LoadTop(1, Reads::Shown));
        self.drain(&mut m);
        m.pop()
    }

    /// Runs tasks until the work stack is empty, or a resource limit is
    /// exceeded.
    fn drain<'e>(&'e self, m: &mut Machine<'e>) {
        while let Some(task) = m.tasks.pop() {
            #[cfg(test)]
            self.most_tasks
                .set(self.most_tasks.get().max(m.tasks.len() + 1));
            if crate::limits::exceeded().is_some() {
                return self.stop(m);
            }
            match task {
                Task::Eval(f, id) => self.start(m, f, id),
                Task::Cont(f, id, step) => self.resume(m, f, id, step),
                Task::Locate(f, id) => {
                    let v = m.pop();
                    self.done(m, f, id, v);
                }
                Task::Return(f, id) => {
                    let v = m.pop();
                    let v = self.returned(m, f, id, v);
                    self.done(m, f, id, v);
                }
                Task::Leave { call } => {
                    m.frames.pop();
                    if call {
                        m.active.last_mut().expect("a caller").fns.pop();
                    }
                }
                Task::Rows(f, id, rows) => self.row_checked(m, f, id, rows),
                Task::Finish => self.finish(m),
                Task::Gather(g) => self.gather(m, g),
                Task::LoadTop(n, reads) => self.load_top(m, n as usize, reads),
                Task::Keep(key) => {
                    let a = m.active.last().expect("a key being evaluated");
                    if a.taint.is_none() {
                        let v = m.vals.last().expect("the part's value").clone();
                        self.invariant.borrow_mut().insert(key, v);
                    }
                }
                Task::Spine(mut spine) => {
                    let (f, id) = (spine.f, spine.ops.pop().expect("never empty"));
                    if !spine.ops.is_empty() {
                        m.tasks.push(Task::Spine(spine));
                    }
                    self.resume(m, f, id, 0);
                }
                Task::Load(l) => self.load(m, l),
            }
        }
    }

    /// Stops the machine once a resource limit is exceeded (§14.6): the
    /// keys it was evaluating and its result are `resource` errors. Nothing
    /// evaluated after that is a result: the command fails.
    fn stop(&self, m: &mut Machine) {
        let err = resource_error();
        let mut memo = self.memo.borrow_mut();
        let keys = m.active.iter().filter_map(|a| a.key);
        for k in keys.chain(m.pending.iter().map(|p| p.key)) {
            memo.insert(k, Slot::Done(err.clone()));
        }
        m.tasks.clear();
        m.frames.clear();
        m.pending.clear();
        m.active.truncate(1);
        crate::value::drop_flat(std::mem::take(&mut m.vals));
        m.vals.push(err);
    }

    /// Reads the keys of a column, a range or a view's cells one by one,
    /// then builds the value.
    fn gather<'e>(&'e self, m: &mut Machine<'e>, mut g: Box<Gather>) {
        if g.waiting {
            let v = m.pop();
            self.saw(m, &v);
            g.put(v);
            g.waiting = false;
        }
        while g.i < g.n {
            if !crate::limits::step(1) {
                return self.stop(m);
            }
            let key = g.key(g.i);
            match self.read(m, key) {
                Read::Now(v) => {
                    self.saw(m, &v);
                    g.put(v);
                }
                Read::Later(k) => {
                    g.waiting = true;
                    m.tasks.push(Task::Gather(g));
                    self.enter(m, k);
                    return;
                }
                Read::Stop => return,
            }
        }
        let v = g.build();
        if let (Many::Grid(..), Value::List(l)) = (&g.many, &v) {
            self.range_lists
                .borrow_mut()
                .insert(Rc::as_ptr(l), l.clone());
        }
        match g.at {
            Some((f, id)) => self.done(m, f, id, v),
            None => m.vals.push(v),
        }
    }

    /// Reads the cells of the tables and rows among the top `n` values on
    /// the value stack (see [`Load`]), then leaves them there.
    fn load_top<'e>(&'e self, m: &mut Machine<'e>, n: usize, reads: Reads) {
        let todo: Vec<Walk> = m.vals[m.vals.len() - n..]
            .iter()
            .filter(|v| is_container(v))
            .map(|v| Walk {
                v: v.clone(),
                depth: 0,
                around: Rc::new(Vec::new()),
            })
            .collect();
        if !todo.is_empty() {
            let l = Load {
                todo,
                reads,
                seen: HashSet::new(),
                filling: None,
            };
            self.load(m, Box::new(l));
        }
    }

    /// Walks [`Load::todo`]: reads the cells of the tables and rows that
    /// would be shown in full (one gather at a time), notes the errors among
    /// them, and walks what they hold.
    fn load<'e>(&'e self, m: &mut Machine<'e>, mut l: Box<Load>) {
        if let Some(w) = l.filling.take() {
            let Value::List(cells) = m.pop() else {
                unreachable!("a view's cells are gathered as a list")
            };
            let cells = Rc::unwrap_or_clone(cells);
            let read = self.cells_loaded.get() + cells.len() as u64;
            self.cells_loaded.set(read);
            match &w.v {
                Value::Table(t) => {
                    let n = t.cols.len();
                    let mut it = cells.into_iter();
                    let rows = (0..t.rows.len())
                        .map(|_| it.by_ref().take(n).collect())
                        .collect();
                    let _ = t.cells.set(rows);
                }
                Value::Row(r) => {
                    let _ = r.vals.set(cells);
                }
                _ => unreachable!("only tables and rows are read"),
            }
            self.expand(m, &mut l, &w);
        }
        while let Some(w) = l.todo.pop() {
            let (ptr, held) = match &w.v {
                Value::List(items) => (Rc::as_ptr(items) as *const (), None),
                Value::Table(t) => (Rc::as_ptr(t) as *const (), Some(t.table)),
                Value::Row(r) => (Rc::as_ptr(r) as *const (), Some(r.table)),
                _ => unreachable!("only containers are walked"),
            };
            // Shown short inside its own table (§11.2), or a table whose
            // cells aren't needed: nothing to read.
            let table_needed = match l.reads {
                Reads::Shown => false,
                Reads::Args => w.depth == 0,
                Reads::All => true,
            };
            if held.is_some_and(|t| w.around.contains(&t))
                || (matches!(w.v, Value::Table(_)) && !table_needed)
                || !l.seen.insert((ptr, w.around.clone()))
            {
                continue;
            }
            let (loaded, many) = match &w.v {
                Value::List(items) => {
                    self.lists_walked.set(self.lists_walked.get() + 1);
                    let d = w.depth;
                    if d < SHOWN_DEPTH && self.holds_views(items, SHOWN_DEPTH - d) {
                        let inner = items.iter().filter(|x| is_container(x));
                        l.todo.extend(inner.map(|x| Walk {
                            v: x.clone(),
                            depth: d + 1,
                            around: w.around.clone(),
                        }));
                    }
                    continue;
                }
                Value::Table(t) => (
                    t.cells.get().is_some(),
                    (
                        Many::Cells(t.clone(), t.col_idx.clone()),
                        t.rows.len() * t.cols.len(),
                    ),
                ),
                Value::Row(r) => (
                    r.vals.get().is_some(),
                    (Many::RowCells(r.clone()), r.cols.len()),
                ),
                _ => unreachable!("only containers are walked"),
            };
            if loaded {
                self.expand(m, &mut l, &w);
            } else {
                let (many, n) = many;
                l.filling = Some(w);
                m.tasks.push(Task::Load(l));
                return self.gather(m, Box::new(Gather::new(many, n, None)));
            }
        }
    }

    /// The cells of a table or row read: notes their errors and walks what
    /// they hold, inside that table.
    fn expand(&self, m: &mut Machine, l: &mut Load, w: &Walk) {
        let (table, cells): (usize, Vec<&Value>) = match &w.v {
            Value::Table(t) => (t.table, t.loaded().iter().flatten().collect()),
            Value::Row(r) => (r.table, r.loaded().iter().collect()),
            _ => unreachable!("only tables and rows are expanded"),
        };
        let mut around: Option<Rc<Vec<usize>>> = None;
        for c in cells {
            self.saw(m, c);
            if is_container(c) && w.depth < SHOWN_DEPTH {
                let around = around
                    .get_or_insert_with(|| {
                        let mut a = (*w.around).clone();
                        a.push(table);
                        a.sort_unstable();
                        Rc::new(a)
                    })
                    .clone();
                l.todo.push(Walk {
                    v: c.clone(),
                    depth: w.depth + 1,
                    around,
                });
            }
        }
    }

    /// Whether `list` holds a table or a row within `levels` levels of
    /// lists. Shared lists found to hold none are remembered.
    fn holds_views(&self, list: &Rc<Vec<Value>>, levels: usize) -> bool {
        let mut plain = self.plain_lists.borrow_mut();
        let known = |plain: &PlainLists, l: &Rc<Vec<Value>>, need: usize| {
            plain.get(&Rc::as_ptr(l)).is_some_and(|(k, _)| *k >= need)
        };
        if known(&plain, list, levels) {
            return false;
        }
        // Lists being looked through: the list, its next item, its levels.
        let mut stack = vec![(list.clone(), 0, levels)];
        while let Some(top) = stack.last_mut() {
            let (i, lv) = (top.1, top.2);
            let Some(x) = top.0.get(i).cloned() else {
                let (l, _, lv) = stack.pop().expect("checked");
                self.lists_walked.set(self.lists_walked.get() + 1);
                // Held elsewhere too (beyond this walk): worth remembering.
                if Rc::strong_count(&l) > 2 {
                    plain.insert(Rc::as_ptr(&l), (lv, l));
                }
                continue;
            };
            top.1 += 1;
            match x {
                Value::Row(_) | Value::Table(_) => return true,
                Value::List(c) if lv > 1 && !known(&plain, &c, lv - 1) => {
                    stack.push((c, 0, lv - 1));
                }
                _ => {}
            }
        }
        false
    }

    /// Notes a cycle or unknown-name error the current key has seen.
    fn saw(&self, m: &mut Machine, v: &Value) {
        if is_taint(v) {
            let a = m.active.last_mut().expect("a key being evaluated");
            if a.taint.is_none() {
                a.taint = Some(v.clone());
            }
        }
    }

    /// A computed column's header unit converts within a dimension and never
    /// between currencies (§9.2); a formula's result of another type than
    /// the column's is a `type` error (§9.3).
    fn apply_col_spec(&self, v: Value, col: &Column) -> Value {
        let Some(spec) = &col.spec else { return v };
        match (spec, &v) {
            (ColSpec::Unit(u, hint), Value::Num(n)) => {
                let (cn, ct) = (self.reg.currencies(&n.unit), self.reg.currencies(u));
                if !cn.is_empty() && !ct.is_empty() && cn != ct {
                    return Value::err_hint(
                        "unit-mismatch",
                        format!(
                            "the column holds {}, the formula gives {}",
                            self.reg.display(u),
                            self.reg.display(&n.unit)
                        ),
                        format!("write `= (expression) to {}`", self.reg.display(u)),
                    );
                }
                // Of another dimension: a `type` error, as for a literal
                // cell (§9.3).
                if self.reg.dims(&n.unit) != self.reg.dims(u) {
                    return crate::doc::apply_spec(v, &col.spec, &self.reg, &col.name, false);
                }
                let hint = match hint {
                    crate::value::Hint::None if u.is_none() => n.hint,
                    h => *h,
                };
                match ops::convert(n, u, hint, &self.reg) {
                    Ok(n) => Value::from(n),
                    Err(e) => e,
                }
            }
            _ => crate::doc::apply_spec(v, &col.spec, &self.reg, &col.name, false),
        }
    }

    /// The column and parameter names in scope, innermost first.
    fn scope_names<'s>(&'s self, scope: &'s Scope) -> impl Iterator<Item = &'s String> {
        let tested = tested_rows(scope.tested.as_ref()).flat_map(|t| t.view.cols.iter());
        let row = scope
            .ctx
            .row
            .into_iter()
            .flat_map(|(t, _)| self.doc.tables[t].cols.iter().map(|c| &c.name));
        let params = scope.params.iter().flat_map(|l| l.keys());
        tested.chain(row).chain(params)
    }

    /// A declared table named `name` that isn't shadowed in this scope.
    fn declared_table(&self, name: &str, scope: &Scope) -> Option<usize> {
        if self.scope_names(scope).any(|n| n == name) {
            return None;
        }
        let t = self.doc.table_idx.get(name).copied()?;
        (!self.doc.tables[t].too_many_rows).then_some(t)
    }

    /// What a name means here (§9.5): a key to read, or a value. In order:
    /// a column of the tested rows, innermost first; of the current row;
    /// a grid cell; a parameter; a top-level name.
    fn lookup(&self, name: &str, span: Span, scope: &Scope) -> Result<Key, Value> {
        let mut tested = tested_rows(scope.tested.as_ref()).enumerate();
        if let Some((depth, k)) = tested.find_map(|(i, t)| t.col(name).map(|k| (i, k))) {
            let found = if depth == 0 {
                Found::Tested
            } else {
                Found::Enclosing
            };
            self.note_shadow(name, span, scope, found);
            return Ok(k);
        }
        if let Some((t, r)) = scope.ctx.row {
            if let Some(c) = self.doc.tables[t].col(name) {
                return Ok(Key::Cell(t, r, c));
            }
        }
        if let Some(g) = scope.ctx.grid {
            if is_cell_ref(name) {
                return match parse_cell_ref(name) {
                    _ if past_sheet(name).is_some() => Err(past_sheet_error(name)),
                    Some((col, row)) => Ok(Key::GCell(g, row, col)),
                    None => Err(Value::err("ref", format!("no cell `{name}`"))),
                };
            }
        }
        if let Some(v) = scope.params.as_ref().and_then(|l| l.get(name)) {
            return Err(v.clone());
        }
        self.lookup_top(name, span, scope)
    }

    /// The top-level names (values, tables, grids), by length in lowercase
    /// characters, for suggestions.
    fn top_names(&self) -> &[(usize, String)] {
        self.top_names.get_or_init(|| {
            let d = self.doc;
            let mut names: Vec<(usize, String)> = d
                .value_idx
                .keys()
                .chain(d.table_idx.keys())
                .chain(d.grid_idx.keys())
                .map(|n| (n.to_lowercase().chars().count(), n.clone()))
                .collect();
            names.sort();
            names
        })
    }

    /// Notes `name`, a column found as `found` in a condition in a function
    /// body, if it hides a parameter or a top-level name: what the static
    /// pass can't know there (§9.5).
    fn note_shadow(&self, name: &str, span: Span, scope: &Scope, found: Found) {
        let (Some(params), Some(_)) = (&scope.params, &scope.tested) else {
            return;
        };
        let param = params.contains_key(name);
        let d = self.doc;
        let top = d.value_idx.contains_key(name)
            || d.table_idx.contains_key(name)
            || d.grid_idx.contains_key(name);
        if !param && !top {
            return;
        }
        let mut shadows = self.shadows.borrow_mut();
        if shadows.1.insert((scope.ctx.src, span.0)) {
            shadows.0.push(Shadow {
                src: scope.ctx.src,
                span,
                name: name.to_string(),
                found,
                param,
            });
        }
    }

    /// The warnings raised so far, in the order they were raised. A
    /// command answering a request reads how many there are once the
    /// request is evaluated: those are the request's (§12.1).
    pub fn warnings(&self) -> Vec<RtWarning> {
        self.warnings.borrow().0.clone()
    }

    /// How many warnings were raised so far.
    pub fn warning_count(&self) -> usize {
        self.warnings.borrow().0.len()
    }

    /// Raises a `convention` warning at `origin` for each conversion
    /// between calendar and fixed-length time noted since the last look,
    /// once per `scope` and unit pair (§8.3).
    pub fn conventions(&self, scope: WarnScope, origin: (usize, Span)) {
        for pair in self.reg.take_notes() {
            self.raise(scope, pair, origin);
        }
    }

    /// Raises a `convention` warning for the calendar and fixed units of
    /// `pair` at `origin`, unless `scope` raised it for them already.
    fn raise(&self, scope: WarnScope, (cal, fixed): (String, String), origin: (usize, Span)) {
        let mut ws = self.warnings.borrow_mut();
        let key = (scope, cal, fixed);
        if ws.1.contains(&key) {
            return;
        }
        ws.0.push(RtWarning {
            code: "convention",
            cal: key.1.clone(),
            fixed: key.2.clone(),
            origin,
        });
        ws.1.insert(key);
    }

    /// Raises the conversions noted as `convention` warnings at formula
    /// source `src`, as written (without its surrounding blanks).
    fn formula_conventions(&self, src: usize) {
        self.conventions(WarnScope::Formula(src), (src, self.as_written(src)));
    }

    /// The span of source `src`'s text without its surrounding blanks.
    fn as_written(&self, src: usize) -> Span {
        let text = &self.source(src).text;
        let start = text.len() - text.trim_start().len();
        (start, text.trim_end().len().max(start))
    }

    /// A warning's message and hint.
    pub fn warning_text(&self, w: &RtWarning) -> (String, String) {
        self.reg.convention_text(&w.cal, &w.fixed)
    }

    /// The names evaluation found hiding another one in conditions in
    /// function bodies.
    pub fn shadowed(&self) -> Vec<Shadow> {
        self.shadows.borrow().0.clone()
    }

    /// `@name`: column `name` of the nearest row around the one being tested
    /// (or, outside a row condition, of the current row) that has it.
    fn lookup_enclosing(&self, name: &str, span: Span, scope: &Scope) -> Result<Key, Value> {
        let outer = scope.tested.as_ref().and_then(|t| t.outer.as_ref());
        if let Some(k) = tested_rows(outer).find_map(|t| t.col(name)) {
            return Ok(k);
        }
        if let Some((t, r)) = scope.ctx.row {
            if let Some(c) = self.doc.tables[t].col(name) {
                return Ok(Key::Cell(t, r, c));
            }
        }
        let v = if outer.is_some() || scope.ctx.row.is_some() {
            let tested = tested_rows(outer).flat_map(|t| t.view.cols.iter());
            let row = scope
                .ctx
                .row
                .into_iter()
                .flat_map(|(t, _)| self.doc.tables[t].cols.iter().map(|c| &c.name));
            let (msg, hint) = crate::resolve::no_enclosing(name, tested.chain(row));
            err_with("unknown-name", msg, hint)
        } else {
            // Found when parsing (§9.5); kept so evaluation never assumes it.
            let (msg, hint) = crate::parser::at_without_row(name);
            Value::err_hint("parse", msg, hint)
        };
        Err(self.locate(v, scope.ctx.src, span))
    }

    fn lookup_top(&self, name: &str, span: Span, scope: &Scope) -> Result<Key, Value> {
        let src = scope.ctx.src;
        if let Some(&i) = self.doc.value_idx.get(name) {
            return Ok(Key::Val(i));
        }
        if let Some(&t) = self.doc.table_idx.get(name) {
            if let Some(e) = self.too_many_rows(t) {
                return Err(self.locate(e, src, span));
            }
            return Err(Value::Table(Rc::new(self.view(t))));
        }
        if let Some(&g) = self.doc.grid_idx.get(name) {
            return Err(Value::Grid(g));
        }
        if self.doc.fns.contains_key(name) {
            return Err(self.locate(
                Value::err_hint(
                    "type",
                    format!("`{name}` is a function"),
                    format!("call it: `{name}(…)`"),
                ),
                src,
                span,
            ));
        }
        // `$name` where `name` is only a column or a parameter.
        if self.scope_names(scope).any(|n| n == name) {
            let what = match &scope.params {
                Some(p) if p.contains_key(name) => "a parameter",
                _ => "a column",
            };
            let (msg, hint) = crate::resolve::not_top_level(name, what);
            return Err(self.locate(Value::err_hint("unknown-name", msg, hint), src, span));
        }
        // A typo is within two characters of the name's length: only those
        // top-level names are compared, and each comparison is a step.
        let len = name.to_lowercase().chars().count();
        let top = self.top_names();
        let from = top.partition_point(|(n, _)| *n + 2 < len);
        let to = top.partition_point(|(n, _)| *n <= len + 2);
        let near = &top[from..to];
        if !crate::limits::step(near.len() as u64) {
            return Err(resource_error());
        }
        let names = near.iter().map(|(_, n)| n).chain(self.scope_names(scope));
        let (msg, hint) = crate::resolve::unknown_name(name, names);
        Err(self.locate(err_with("unknown-name", msg, hint), src, span))
    }

    /// Evaluates a whole expression.
    pub fn eval(&self, e: &Expr, ctx: Ctx) -> Value {
        self.eval_at(e, e.root(), ctx)
    }

    /// [`Evaluator::eval`], and the value or cell `e` is a read of, if its
    /// value is one read directly (`ltv`, `t[-1].run`): what it is
    /// reported as.
    pub fn eval_read(&self, e: &Expr, ctx: Ctx) -> (Value, Option<Key>) {
        if crate::limits::exceeded().is_some() {
            return (resource_error(), None);
        }
        let mut m = Machine::new();
        m.frames.push(Frame {
            ast: e,
            scope: Scope::of(ctx),
        });
        m.tasks.push(Task::Eval(0, e.root()));
        m.root = Some((0, e.root()));
        self.run_read(m)
    }

    /// The name of what a key is: `ltv`, `t[2].b`, `g.A1`, `t.b`.
    pub fn key_label(&self, key: Key) -> String {
        self.key_name(&key)
    }

    /// Evaluates the sub-expression `id` of `ast` with an explicit work stack:
    /// operator chains, short-circuiting functions, user-function calls,
    /// table operators and the values, cells and columns read along the way
    /// never recurse on the Rust stack.
    pub fn eval_at<'e>(&'e self, ast: &'e Expr, id: NodeId, ctx: Ctx) -> Value {
        self.eval_in(ast, id, Scope::of(ctx))
    }

    fn eval_in<'e>(&'e self, ast: &'e Expr, id: NodeId, scope: Scope) -> Value {
        if crate::limits::exceeded().is_some() {
            return resource_error();
        }
        let mut m = Machine::new();
        m.frames.push(Frame { ast, scope });
        m.tasks.push(Task::Eval(0, id));
        m.root = Some((0, id));
        self.run(m)
    }

    /// `v`, returned by the user-function call `id`, having passed through
    /// the call.
    fn returned(&self, m: &Machine, f: u32, id: NodeId, v: Value) -> Value {
        let Value::Error(e) = v else { return v };
        let frame = &m.frames[f as usize];
        let Node::Call(c, _) = &frame.ast[id] else {
            unreachable!("only calls return")
        };
        let site = CallSite {
            name: c.name.clone(),
            src: frame.scope.ctx.src,
            at: frame.ast[id].span().0,
        };
        Value::Error(VxError::through(&e, Place::Call(Rc::new(site))))
    }

    /// Pushes node `id`'s value, located at the node.
    fn done(&self, m: &mut Machine, f: u32, id: NodeId, v: Value) {
        let frame = &m.frames[f as usize];
        if self.reg.noted() {
            let span = match &frame.ast[id] {
                Node::To { span, unit, .. } => (unit.1 as usize, span.get().1),
                n => n.span(),
            };
            self.conventions(
                WarnScope::Formula(frame.scope.ctx.src),
                (frame.scope.ctx.src, span),
            );
        }
        let v = self.locate(v, frame.scope.ctx.src, frame.ast[id].span());
        if self.recorder.is_some() {
            if let Some((r, i)) = self.recorded(m, f, id) {
                r.saw(i, &v);
            }
        }
        self.saw(m, &v);
        m.vals.push(v);
    }

    /// Whether frame `f` evaluates the formula `explain` records, for the
    /// key it explains (another row of the same column formula doesn't).
    fn recording(&self, m: &Machine, f: u32) -> Option<&crate::explain::Recorder> {
        let r = self.recorder.as_ref()?;
        let explained = r.is_formula(m.frames[f as usize].ast)
            && m.active.last().and_then(|a| a.key) == Some(r.key());
        explained.then_some(r)
    }

    /// The recorder and the reference node `id` of frame `f` is, when what
    /// it reads is recorded: in the explained key's own evaluation, and
    /// not a column of a row being tested (§9.5 steps 1–2; `@name` reaching
    /// such a row).
    fn recorded(
        &self,
        m: &Machine,
        f: u32,
        id: NodeId,
    ) -> Option<(&crate::explain::Recorder, usize)> {
        let r = self.recording(m, f)?;
        let i = r.reference(id)?;
        let tested = m.frames[f as usize].scope.tested.as_ref();
        let in_tested = match r.root(i) {
            crate::explain::Root::Name(n) => tested_rows(tested).any(|t| t.col(n).is_some()),
            crate::explain::Root::At(n) => {
                tested_rows(tested.and_then(|t| t.outer.as_ref())).any(|t| t.col(n).is_some())
            }
            crate::explain::Root::Free => false,
        };
        (!in_tested).then_some((r, i))
    }

    /// Starts evaluating node `id`: computes a leaf, or schedules the first
    /// child and the node's continuation.
    fn start<'e>(&'e self, m: &mut Machine<'e>, f: u32, id: NodeId) {
        if !crate::limits::step(1) {
            return self.stop(m);
        }
        let ast = m.frames[f as usize].ast;
        let scope = m.frames[f as usize].scope.clone();
        let ctx = scope.ctx;
        if let (Some((t, _)), None, None) = (ctx.row, &scope.tested, &scope.params) {
            // `explain` records what its formula's own evaluation reads.
            let recording = self.recorder.is_some() && self.recording(m, f).is_some();
            if !recording && self.invariant_parts(ast, t)[id.index()] {
                let key = (ast as *const Expr as usize, id.index());
                if let Some(v) = self.invariant.borrow().get(&key) {
                    return self.done(m, f, id, v.clone());
                }
                let clean = m.active.last().is_some_and(|a| a.taint.is_none());
                if clean {
                    m.tasks.push(Task::Keep(key));
                }
            }
        }
        let v = match &ast[id] {
            Node::Num(k, _) => {
                if let Some(pair) = ast.num_convention(*k) {
                    self.reg.note(pair.clone());
                }
                Value::Num(ast.num(*k).clone())
            }
            Node::Str(s, _) => Value::Text((**s).clone()),
            Node::Bool(b, _) => Value::Bool(*b),
            Node::Date(d, _) => Value::Date(*d),
            Node::Blank(_) => Value::Blank,
            // Excel mode's booleans, in any case; `$TRUE` is a name (§4.3).
            Node::Name(n, _) if ctx.excel && excel_bool(n).is_some() => {
                Value::Bool(excel_bool(n).expect("checked"))
            }
            Node::Name(n, span) | Node::Top(n, span) | Node::At(n, span) => {
                let found = match &ast[id] {
                    Node::Name(..) => self.lookup(n, span.get(), &scope),
                    Node::Top(..) => self.lookup_top(n, span.get(), &scope),
                    _ => self.lookup_enclosing(n, span.get(), &scope),
                };
                #[cfg(test)]
                if !matches!(&found, Err(Value::Error(e)) if e.code == "unknown-name") {
                    self.resolved.borrow_mut().insert((ctx.src, span.get().0));
                }
                match found {
                    Ok(key) => return self.read_at(m, f, id, key),
                    Err(v) => v,
                }
            }
            Node::List(items, _) => return m.then_all(f, id, 0, items),
            Node::Bin(_, a, _, _)
            | Node::And(a, _, _)
            | Node::Or(a, _, _)
            | Node::Coalesce(a, _, _)
                if chain_depth(ast, *a, SPINE) == SPINE =>
            {
                // A left-deep chain (`1 + 2 + 3 + …`): its operators wait in
                // one list, 4 bytes each, rather than a task each.
                let (mut spine, mut low) = (vec![id], *a);
                while let Some(next) = chain_left(&ast[low]) {
                    if !crate::limits::step(1) {
                        return self.stop(m);
                    }
                    spine.push(low);
                    low = next;
                }
                m.tasks.push(Task::Spine(Box::new(Spine { f, ops: spine })));
                m.tasks.push(Task::Eval(f, low));
                return;
            }
            Node::Neg(a, _)
            | Node::Not(a, _)
            | Node::To { e: a, .. }
            | Node::Bin(_, a, _, _)
            | Node::And(a, _, _)
            | Node::Or(a, _, _)
            | Node::Coalesce(a, _, _)
            | Node::Where(a, _, _)
            | Node::Sort(a, _, _)
            | Node::Select(a, _, _)
            | Node::Limit(a, _, _) => return m.then(f, id, 0, *a),
            Node::Range(r, _) if r.grid.is_some() => {
                return m.then(f, id, 0, r.grid.expect("checked"))
            }
            Node::Range(r, _) => match ctx.grid {
                Some(g) => return self.range(m, f, id, g, &r.from, &r.to),
                None => Value::err_hint(
                    "ref",
                    "cell ranges only work inside grids",
                    "name the grid: `grid_name.B1:B12`",
                ),
            },
            Node::Member(base, name, _) => {
                // A declared column is a key of its own (memoised).
                if let Some(t) = self.declared_name(ast, *base, &scope) {
                    match self.doc.tables[t].col(name) {
                        Some(c) => return self.read_at(m, f, id, Key::Col(t, c)),
                        None => self
                            .static_ref(ast, ctx.src, id)
                            .unwrap_or_else(|| self.no_column_decl(t, name)),
                    }
                } else {
                    return m.then(f, id, 0, *base);
                }
            }
            Node::Index(base, ..) => return m.then(f, id, 0, *base),
            Node::Call(call, _) => {
                let (name, args) = (&call.name, &call.args);
                let doc: &'d Doc = self.doc;
                if let Some(func) = doc.fns.get(name) {
                    let fns = &m.active.last().expect("a key").fns;
                    if let Some(at) = fns.iter().position(|n| n == name) {
                        let mut path = fns[at..].to_vec();
                        path.push(name);
                        Value::err(
                            "cycle",
                            format!("function `{name}` calls itself: {}", path.join(" → ")),
                        )
                    } else if args.len() != func.params.len() {
                        Value::err(
                            "arg",
                            format!(
                                "`{name}` takes {} argument(s), got {}",
                                func.params.len(),
                                args.len()
                            ),
                        )
                    } else {
                        return m.then_all(f, id, 0, args);
                    }
                } else {
                    let upper = name.to_uppercase();
                    let arity = match upper.as_str() {
                        "IF" => Some(self.arity(&upper, args.len(), 2, 3)),
                        "SWITCH" => Some(self.arity(&upper, args.len(), 3, usize::MAX)),
                        "IFERROR" | "IFNA" => Some(self.arity(&upper, args.len(), 2, 2)),
                        "IFS" if args.len() < 2 || !args.len().is_multiple_of(2) => Some(Some(
                            crate::functions::arg_err("IFS takes condition, value pairs"),
                        )),
                        "IFS" => Some(None),
                        "XLOOKUP" => match self.arity(&upper, args.len(), 3, 4) {
                            Some(e) => Some(Some(e)),
                            None => return m.then_all_loaded(f, id, 0, &args[..3]),
                        },
                        "PREV" => return self.prev(m, f, id, args),
                        // The others' counts are checked before any argument
                        // is evaluated.
                        _ => crate::functions::arity_of(&upper)
                            .and_then(|(lo, hi)| self.arity(&upper, args.len(), lo, hi))
                            .map(Some),
                    };
                    match arity {
                        Some(Some(e)) => e,
                        Some(None) => return m.then(f, id, 0, args[0]),
                        // Other built-ins evaluate all their arguments first
                        // (and read the tables and rows in them, unless they
                        // only look at their shape); unknown and refused
                        // ones none.
                        None if crate::functions::SHAPE_ONLY.contains(&upper.as_str()) => {
                            return m.then_all(f, id, 0, args)
                        }
                        None if crate::functions::BUILTINS.contains(&upper.as_str()) => {
                            return m.then_all_loaded(f, id, 0, args)
                        }
                        // A function rejected at its declaration is its error.
                        None => match doc.rejected_fns.get(name) {
                            Some(e) => e.clone(),
                            None => crate::functions::not_provided(name, doc, true),
                        },
                    }
                }
            }
        };
        self.done(m, f, id, v);
    }

    /// Continues node `id` once the child scheduled at `step` is on the value
    /// stack.
    fn resume<'e>(&'e self, m: &mut Machine<'e>, f: u32, id: NodeId, step: u32) {
        let ast = m.frames[f as usize].ast;
        let ctx = m.frames[f as usize].scope.ctx;
        let reg = &self.reg;
        let v = match (&ast[id], step) {
            (Node::List(items, _), _) => {
                let at = m.vals.len() - items.len();
                Value::List(Rc::new(m.vals.split_off(at)))
            }
            (Node::Neg(..), _) => ops::neg(m.pop(), reg, ctx.excel),
            (Node::Not(..), _) => match ops::as_bool(&m.pop(), ctx.excel, "the operand of `not`") {
                Ok(b) => Value::Bool(!b),
                Err(e) => e,
            },
            (Node::To { unit, hint, .. }, _) => match m.pop() {
                Value::Num(n) => match ops::convert(&n, &unit.0, *hint, reg) {
                    Ok(n) => Value::from(n),
                    Err(e) => e,
                },
                Value::Error(err) => Value::Error(err),
                Value::Blank if !ctx.excel => {
                    Value::err_hint("blank", "cannot convert a blank value", ops::BLANK_HINT)
                }
                other => Value::err(
                    "type",
                    format!("cannot convert {} to a unit", other.type_name()),
                ),
            },
            (Node::Bin(op, _, b, _), 0) => {
                // `&` reports either side's error, and shows rows read; the
                // others stop at the left.
                if *op == BinOp::Cat {
                    m.tasks.push(Task::Cont(f, id, 1));
                    m.tasks.push(Task::LoadTop(2, Reads::Shown));
                    m.tasks.push(Task::Eval(f, *b));
                    return;
                }
                if !m.vals.last().is_some_and(Value::is_error) {
                    return m.then(f, id, 1, *b);
                }
                m.pop()
            }
            (Node::Bin(op, a, _, _), _) => {
                let bv = m.pop();
                let av = m.pop();
                if *op == BinOp::Cat {
                    self.concat(av, bv, ctx.excel)
                } else {
                    self.binary(ast, *a, *op, av, bv, ctx)
                }
            }
            (Node::And(_, b, _) | Node::Or(_, b, _), step) => {
                let is_and = matches!(ast[id], Node::And(..));
                let what = if is_and {
                    "an operand of `and`"
                } else {
                    "an operand of `or`"
                };
                match ops::as_bool(&m.pop(), ctx.excel, what) {
                    Err(e) => e,
                    Ok(x) if step == 0 && x == is_and => return m.then(f, id, 1, *b),
                    Ok(x) => Value::Bool(x),
                }
            }
            (Node::Coalesce(_, b, _), _) => match m.pop() {
                Value::Blank => return m.tail(f, id, *b),
                v => v,
            },
            (Node::Range(r, _), _) => match m.pop() {
                Value::Grid(g) => return self.range(m, f, id, g, &r.from, &r.to),
                Value::Error(e) => Value::Error(e),
                other => Value::err(
                    "type",
                    format!("ranges need a grid, found {}", other.type_name()),
                ),
            },
            (Node::Member(_, name, _), _) => match m.pop() {
                Value::Grid(g) => match parse_cell_ref(name) {
                    _ if past_sheet(name).is_some() => past_sheet_error(name),
                    Some((c, r)) => return self.read_at(m, f, id, Key::GCell(g, r, c)),
                    None => Value::err("ref", format!("`{name}` is not a cell reference")),
                },
                // A view's column reads its cells in the view's rows.
                Value::Table(t) => match t.cols.iter().position(|c| c == &**name) {
                    Some(i) => {
                        let n = t.rows.len();
                        let many = Many::Cells(t.clone(), Rc::new(vec![t.col_idx[i]]));
                        return self.gather(m, Box::new(Gather::new(many, n, Some((f, id)))));
                    }
                    None => self
                        .static_ref(ast, ctx.src, id)
                        .unwrap_or_else(|| self.no_column(&t.cols, name)),
                },
                Value::Row(r) => match r.cols.iter().position(|c| c == &**name) {
                    Some(i) => {
                        return self.read_at(m, f, id, Key::Cell(r.table, r.row, r.col_idx[i]))
                    }
                    None => self
                        .static_ref(ast, ctx.src, id)
                        .unwrap_or_else(|| self.no_column(&r.cols, name)),
                },
                Value::Error(e) => Value::Error(e),
                other => Value::err(
                    "type",
                    format!("cannot read `.{name}` from {}", other.type_name()),
                ),
            },
            (Node::Index(_, idx, _), 0) => match m.pop() {
                Value::Table(t) if ast.is_condition_with(*idx, &t.cols, &self.cols_of(ast)) => {
                    let rows = RowLoop {
                        t,
                        i: 0,
                        found: Vec::new(),
                    };
                    return self.next_row(m, f, id, Box::new(rows));
                }
                b @ (Value::Table(_) | Value::List(_)) => {
                    m.vals.push(b);
                    return m.then(f, id, 1, *idx);
                }
                b @ Value::Error(_) => b,
                other => Value::err("type", format!("cannot index {}", other.type_name())),
            },
            (Node::Index(_, idx, _), _) => {
                let iv = m.pop();
                match m.pop() {
                    Value::Table(t) => {
                        match self.index_of(&iv, "a row index", t.rows.len(), ast, *idx, ctx.src) {
                            Ok(r) => Value::Row(Rc::new(t.row(r))),
                            // Not a number: say why it was read as an index (§7.4).
                            Err(Value::Error(e))
                                if !matches!(iv, Value::Num(_) | Value::Error(_)) =>
                            {
                                let written = self.source(ctx.src).slice(ast[*idx].span()).trim();
                                let col = t.cols.first().map_or("col", String::as_str);
                                let mut e = (*e).clone();
                                e.hint = Some(format!(
                                    "`[{}]` names no column of the table, so it is a row index; \
                                 a row condition names one, as in `[{col} == …]`",
                                    crate::text::brief(written)
                                ));
                                Value::Error(Rc::new(e))
                            }
                            Err(e) => e,
                        }
                    }
                    Value::List(items) => {
                        match self.index_of(&iv, "a list index", items.len(), ast, *idx, ctx.src) {
                            Ok(i) => items[i].clone(),
                            Err(e) => e,
                        }
                    }
                    other => other,
                }
            }
            (Node::Where(..), _) => match as_table(m.pop()) {
                Ok(t) => {
                    let rows = RowLoop {
                        t,
                        i: 0,
                        found: Vec::new(),
                    };
                    return self.next_row(m, f, id, Box::new(rows));
                }
                Err(e) => e,
            },
            (Node::Sort(_, keys, _), 0) => match as_table(m.pop()) {
                // Reads the key columns, then sorts.
                Ok(t) => match self.columns_of(&t, keys.iter().map(|(k, _, _)| k)) {
                    Ok(cols) => {
                        let n = t.rows.len() * cols.len();
                        let cols = cols.iter().map(|&i| t.col_idx[i]).collect();
                        let many = Many::Cells(t.clone(), Rc::new(cols));
                        m.vals.push(Value::Table(t));
                        m.tasks.push(Task::Cont(f, id, 1));
                        return self.gather(m, Box::new(Gather::new(many, n, None)));
                    }
                    Err(e) => self.static_ref(ast, ctx.src, id).unwrap_or(e),
                },
                Err(e) => e,
            },
            (Node::Sort(_, keys, _), _) => {
                let Value::List(cells) = m.pop() else {
                    unreachable!("the sort keys are gathered as a list")
                };
                let Value::Table(t) = m.pop() else {
                    unreachable!("the sorted table stays below its keys")
                };
                self.sort(&t, &cells, keys, ctx.excel)
            }
            (Node::Select(_, cols, _), _) => match as_table(m.pop()) {
                Ok(t) => match self.columns_of(&t, cols.iter().map(|(c, _)| c)) {
                    Ok(idx) => Value::Table(Rc::new(TableVal {
                        table: t.table,
                        cols: Rc::new(cols.iter().map(|(c, _)| c.clone()).collect()),
                        col_idx: Rc::new(idx.iter().map(|&i| t.col_idx[i]).collect()),
                        rows: t.rows.clone(),
                        cells: OnceCell::new(),
                    })),
                    Err(e) => self.static_ref(ast, ctx.src, id).unwrap_or(e),
                },
                Err(e) => e,
            },
            (Node::Limit(_, n, _), 0) => match as_table(m.pop()) {
                Ok(t) => {
                    m.vals.push(Value::Table(t));
                    return m.then(f, id, 1, *n);
                }
                Err(e) => e,
            },
            (Node::Limit(_, count, _), _) => {
                let n = m.pop();
                let whole = crate::functions::whole(&n, "`limit`", &self.reg).map_err(|e| {
                    self.with_round_hint(
                        crate::functions::round_arg(e, 0),
                        ast,
                        std::slice::from_ref(count),
                        ctx.src,
                    )
                });
                match (m.pop(), whole) {
                    (Value::Table(t), Ok(n)) if n >= 0 => {
                        let n = (n as usize).min(t.rows.len());
                        let rows = match &t.rows {
                            Rows::First(_) => Rows::First(n),
                            Rows::Picked(r) => Rows::Picked(Rc::new(r[..n].to_vec())),
                        };
                        Value::Table(Rc::new(t.with_rows(rows)))
                    }
                    (_, Ok(_)) => Value::err("arg", "`limit` must not be negative"),
                    (_, Err(e)) => e,
                }
            }
            (Node::Call(c, _), step) => match self.call_step(m, f, id, &c.name, &c.args, step) {
                Some(v) => v,
                None => return,
            },
            (node, _) => unreachable!("no continuation for {node:?}"),
        };
        self.done(m, f, id, v);
    }

    /// Continues a call: enters a user function once its arguments are
    /// evaluated, or takes the next step of a short-circuiting built-in.
    /// `None` when more work was scheduled.
    fn call_step<'e>(
        &'e self,
        m: &mut Machine<'e>,
        f: u32,
        id: NodeId,
        name: &'e str,
        args: &[NodeId],
        step: u32,
    ) -> Option<Value> {
        let doc: &'d Doc = self.doc;
        let excel = m.frames[f as usize].scope.ctx.excel;
        if let Some(func) = doc.fns.get(name) {
            let at = m.vals.len() - args.len();
            let vals = m.vals.split_off(at);
            let body = match &func.body {
                Ok(b) => b,
                Err(pe) => return Some(self.returned(m, f, id, parse_error_value(pe, func.src))),
            };
            let locals: Locals = func.params.iter().cloned().zip(vals).collect();
            m.active.last_mut().expect("a caller").fns.push(name);
            m.frames.push(Frame {
                ast: body,
                scope: Scope {
                    params: Some(Rc::new(locals)),
                    ..Scope::of(Ctx::top(func.src))
                },
            });
            let body_frame = (m.frames.len() - 1) as u32;
            m.tasks.push(Task::Return(f, id));
            m.tasks.push(Task::Leave { call: true });
            m.tasks.push(Task::Eval(body_frame, body.root()));
            return None;
        }
        let k = step as usize;
        match name.to_uppercase().as_str() {
            "IF" => match ops::as_bool(&m.pop(), excel, "the IF condition") {
                Err(e) => Some(e),
                Ok(true) => {
                    m.tail(f, id, args[1]);
                    None
                }
                Ok(false) if args.len() == 3 => {
                    m.tail(f, id, args[2]);
                    None
                }
                Ok(false) => Some(Value::Bool(false)),
            },
            "IFS" => match ops::as_bool(&m.pop(), excel, "an IFS condition") {
                Err(e) => Some(e),
                Ok(true) => {
                    m.tail(f, id, args[k + 1]);
                    None
                }
                Ok(false) if k + 2 < args.len() => {
                    m.then(f, id, step + 2, args[k + 2]);
                    None
                }
                Ok(false) => Some(Value::err_hint(
                    "not-found",
                    "no IFS condition is true",
                    "add `true, default` as the last pair",
                )),
            },
            "SWITCH" => {
                // The subject stays on the value stack while cases are tried.
                let next = if k == 0 {
                    if m.vals.last().is_some_and(Value::is_error) {
                        return Some(m.pop());
                    }
                    if let Err(e) = ops::lookup_key(m.vals.last().expect("a subject"), excel) {
                        m.pop();
                        return Some(e);
                    }
                    1
                } else {
                    let case = m.pop();
                    if case.is_error() {
                        m.pop();
                        return Some(case);
                    }
                    let subject = m.vals.last().expect("the SWITCH subject");
                    match ops::matches(subject, &case, &self.reg, excel) {
                        Ok(true) => {
                            m.pop();
                            m.tail(f, id, args[k + 1]);
                            return None;
                        }
                        Ok(false) => k + 2,
                        Err(e) => {
                            m.pop();
                            return Some(e);
                        }
                    }
                };
                if next + 1 < args.len() {
                    m.then(f, id, next as u32, args[next]);
                    return None;
                }
                m.pop();
                if next < args.len() {
                    m.tail(f, id, args[next]);
                    return None;
                }
                Some(Value::err("not-found", "no SWITCH case matches"))
            }
            "IFERROR" => match m.pop() {
                Value::Error(_) => {
                    m.tail(f, id, args[1]);
                    None
                }
                v => Some(v),
            },
            "IFNA" => match m.pop() {
                Value::Error(e) if e.code == "not-found" => {
                    m.tail(f, id, args[1]);
                    None
                }
                v => Some(v),
            },
            "PREV" => {
                let lag = m.pop();
                self.prev_at(m, f, id, args, &lag);
                None
            }
            "XLOOKUP" => {
                let vals = m.vals.split_off(m.vals.len() - 3);
                if let Some(e) = vals.iter().find(|v| v.is_error()) {
                    return Some(e.clone());
                }
                // It checks the lists' lengths before any item is read
                // (§13.4), and counts the keys it compares as it goes.
                let found = self.xlookup(&vals[0], &vals[1], &vals[2], excel);
                if !crate::limits::step(0) {
                    self.stop(m);
                    return None;
                }
                match found {
                    Ok(Some(v)) => Some(v),
                    Ok(None) if args.len() == 4 => {
                        m.tail(f, id, args[3]);
                        None
                    }
                    Ok(None) => Some(Value::err(
                        "not-found",
                        format!(
                            "{} not found",
                            crate::value::display_brief(&vals[0], &self.reg)
                        ),
                    )),
                    Err(e) => Some(e),
                }
            }
            upper => {
                let vals = m.vals.split_off(m.vals.len() - args.len());
                let ctx = m.frames[f as usize].scope.ctx;
                // An error given as an argument is the result, except to the
                // functions that look at errors (§12.2), and, in Excel mode,
                // to the counts, which count them as Excel does (§10.2).
                if !crate::functions::SEE_ERRORS.contains(&upper)
                    && !(ctx.excel && crate::functions::EXCEL_COUNTS.contains(&upper))
                {
                    if let Some(e) = vals.iter().find(|v| v.is_error()) {
                        return Some(e.clone());
                    }
                }
                // So is a blank, outside Excel mode, except to the functions
                // that look at it and the aggregates, which skip blanks (§9.7).
                if !ctx.excel
                    && !crate::functions::SEE_BLANKS.contains(&upper)
                    && vals.iter().any(|v| matches!(v, Value::Blank))
                {
                    return Some(crate::functions::blank_argument(upper));
                }
                let key = self.range_call(upper, &vals, ctx.excel);
                if let Some(v) = key
                    .as_ref()
                    .and_then(|k| self.range_calls.borrow().get(k).cloned())
                {
                    return Some(v);
                }
                // Aggregates work through every value they are given.
                if !crate::limits::step(work(&vals)) {
                    self.stop(m);
                    return None;
                }
                // Excel's reference rule (§10.2): a value read from a
                // reference is a range of one cell to the functions that
                // skip text and booleans there.
                let vals = if ctx.excel && crate::functions::REFERENCE_RULE.contains(&upper) {
                    let ast = m.frames[f as usize].ast;
                    (vals.into_iter().zip(args))
                        .map(|(v, &a)| match v {
                            Value::List(_) => v,
                            v if self.is_reference(ast, a, ctx) => Value::List(Rc::new(vec![v])),
                            v => v,
                        })
                        .collect()
                } else {
                    vals
                };
                let v = self.builtin(upper, vals, ctx);
                let v = self.with_round_hint(v, m.frames[f as usize].ast, args, ctx.src);
                // And through the text it makes.
                if let Value::Text(s) = &v {
                    if !crate::limits::step((s.len() / TEXT_STEP) as u64) {
                        self.stop(m);
                        return None;
                    }
                }
                if let Some(k) = key {
                    self.range_calls.borrow_mut().insert(k, v.clone());
                }
                Some(v)
            }
        }
    }

    /// Whether argument `id` of `ast` is a reference in Excel's sense
    /// (§10.2): a cell reference or a range, or in an `excel` table a
    /// column read in its row.
    fn is_reference(&self, ast: &Expr, id: NodeId, ctx: Ctx) -> bool {
        match &ast[id] {
            Node::Range(..) => true,
            Node::Name(n, _) if excel_bool(n).is_some() => false,
            Node::Name(n, _) => {
                (ctx.grid.is_some() && is_cell_ref(n))
                    || ctx
                        .row
                        .is_some_and(|(t, _)| self.doc.tables[t].col(n).is_some())
            }
            Node::Member(base, name, _) => {
                is_cell_ref(name)
                    && matches!(&ast[*base], Node::Name(g, _) | Node::Top(g, _)
                        if self.doc.grid_idx.contains_key(&**g))
            }
            _ => false,
        }
    }

    /// A whole-number argument's error with the hint to round it as written
    /// (§13.4), so that pasting it keeps the formula.
    fn with_round_hint(&self, v: Value, ast: &Expr, args: &[NodeId], src: usize) -> Value {
        let Value::Error(e) = &v else { return v };
        let Some(&arg) = e.round_arg.and_then(|i| args.get(i)) else {
            return v;
        };
        let written = self.source(src).slice(ast[arg].span()).trim();
        Value::err_hint("arg", e.msg.clone(), crate::functions::round_hint(written))
    }

    /// Tests the next row of a `where` or `t[pred]`, or finishes.
    fn next_row(&self, m: &mut Machine, f: u32, id: NodeId, rows: Box<RowLoop>) {
        let frame = &m.frames[f as usize];
        let ast = frame.ast;
        let (Node::Where(_, pred, _) | Node::Index(_, pred, _)) = &ast[id] else {
            unreachable!("rows are tested for `where` and `t[pred]` only")
        };
        if rows.i == rows.t.rows.len() {
            let v = self.rows_found(ast, id, frame.scope.ctx.src, &rows);
            return self.done(m, f, id, v);
        }
        // The row's columns come first, then what the predicate is in.
        let scope = Scope {
            tested: Some(Rc::new(Tested {
                view: rows.t.clone(),
                row: rows.t.rows.get(rows.i),
                outer: frame.scope.tested.clone(),
            })),
            ..frame.scope.clone()
        };
        m.frames.push(Frame { ast, scope });
        let row_frame = (m.frames.len() - 1) as u32;
        let pred = *pred;
        m.tasks.push(Task::Rows(f, id, rows));
        m.tasks.push(Task::Leave { call: false });
        m.tasks.push(Task::Eval(row_frame, pred));
    }

    /// A row's condition is on the value stack.
    fn row_checked(&self, m: &mut Machine, f: u32, id: NodeId, mut rows: Box<RowLoop>) {
        let frame = &m.frames[f as usize];
        let (ast, src, excel) = (frame.ast, frame.scope.ctx.src, frame.scope.ctx.excel);
        let (what, pred) = match ast[id] {
            Node::Where(_, pred, _) => ("the `where` condition", pred),
            Node::Index(_, pred, _) => ("the row condition", pred),
            _ => unreachable!("rows are tested for `where` and `t[pred]` only"),
        };
        match ops::as_bool(&m.pop(), excel, what) {
            Ok(true) => rows.found.push(rows.i),
            Ok(false) => {}
            // Not true or false: say why it was read as a condition (§7.4).
            Err(Value::Error(err)) if err.code == "type" && matches!(ast[id], Node::Index(..)) => {
                let mut err = (*err).clone();
                let scope = &m.frames[f as usize].scope;
                err.hint = Some(self.condition_hint(ast, pred, &rows.t, scope));
                return self.done(m, f, id, Value::Error(Rc::new(err)));
            }
            Err(Value::Error(err)) => {
                let v = self.row_error(ast, id, err, &rows, src);
                return self.done(m, f, id, v);
            }
            Err(other) => return self.done(m, f, id, other),
        }
        rows.i += 1;
        self.next_row(m, f, id, rows);
    }

    /// Why `t[pred]` is a row condition (a bracket name is a column of
    /// `t`), and how to write a row number instead.
    fn condition_hint(&self, ast: &Expr, pred: NodeId, t: &TableVal, scope: &Scope) -> String {
        let names = ast.bracket_names_with(pred, &self.cols_of(ast));
        let col = names
            .into_iter()
            .find(|n| t.cols.iter().any(|c| c == n))
            .unwrap_or("x");
        let written = self.source(scope.ctx.src).slice(ast[pred].span()).trim();
        let table = &self.doc.tables[t.table].name;
        let mut ways = Vec::new();
        if scope.ctx.row.is_some() || scope.tested.is_some() {
            ways.push(format!("`[@{col}]` (this row's value)"));
        }
        if self.doc.value_idx.contains_key(col) {
            ways.push(format!("`[${col}]` (the top-level value)"));
        }
        let why = format!(
            "`[{written}]` names the column `{col}` of `{table}`, so it is a row condition"
        );
        if ways.is_empty() {
            format!("{why}: compare it, e.g. `[{col} > 0]`")
        } else {
            format!("{why}; for a row number write {}", ways.join(" or "))
        }
    }

    /// The result of a finished row loop.
    fn rows_found(&self, ast: &Expr, id: NodeId, src: usize, rows: &RowLoop) -> Value {
        let t = &rows.t;
        match &ast[id] {
            Node::Index(_, idx, _) => {
                let text = self.source(src).slice(ast[*idx].span()).trim().to_string();
                match rows.found.len() {
                    1 => Value::Row(Rc::new(t.row(rows.found[0]))),
                    0 => Value::err("not-found", format!("no row matches `{text}`")),
                    k => Value::err_hint(
                        "ambiguous",
                        format!("{k} rows match `{text}`"),
                        "use `where` to get all of them as a table",
                    ),
                }
            }
            _ => {
                let picked = rows.found.iter().map(|&i| t.rows.get(i)).collect();
                Value::Table(Rc::new(t.with_rows(Rows::Picked(Rc::new(picked)))))
            }
        }
    }

    fn concat(&self, a: Value, b: Value, excel: bool) -> Value {
        for v in [&a, &b] {
            if v.is_error() {
                return v.clone();
            }
            if matches!(v, Value::Blank) && !excel {
                return Value::err_hint(
                    "blank",
                    "cannot join a blank value",
                    "give it a default with `?? \"\"`",
                );
            }
        }
        if [&a, &b].iter().any(|v| matches!(v, Value::Table(_))) {
            return Value::err_hint(
                "type",
                "cannot join a table to text",
                crate::functions::TABLE_TEXT_HINT,
            );
        }
        // Excel mode writes numbers, bools and dates as Excel does (§10.2).
        let (a, b) = match excel {
            true => (excel_scalar_text(a), excel_scalar_text(b)),
            false => (a, b),
        };
        // The left side's text grows in place: a long `&` chain copies each
        // part once.
        let mut left = match a {
            Value::Text(s) => s,
            other => match to_text(&other, &self.reg, &self.held) {
                Ok(s) => s,
                Err(e) => return e,
            },
        };
        let right = match &b {
            Value::Text(s) => std::borrow::Cow::Borrowed(s.as_str()),
            other => match to_text(other, &self.reg, &self.held) {
                Ok(s) => std::borrow::Cow::Owned(s),
                Err(e) => return e,
            },
        };
        if crate::value::too_long(&[&left, &right]) {
            return crate::value::text_limit_error();
        }
        left.push_str(&right);
        Value::Text(left)
    }

    fn binary(&self, ast: &Expr, a: NodeId, op: BinOp, av: Value, bv: Value, ctx: Ctx) -> Value {
        let reg = &self.reg;
        let pct_rhs = match &bv {
            Value::Num(n) if n.hint.is_some() && n.unit.is_none() => {
                Some(crate::value::fmt_num(n, reg))
            }
            _ => None,
        };
        // `/month` when the left side is a percent per time (`4%/month`).
        let pct_per_lhs = match &av {
            Value::Num(n) if n.hint.is_some() => reg.display_per(&n.unit),
            _ => None,
        };
        let r = ops::binary(op, av, bv, reg, ctx.excel);
        // Hint for `price + 7%` and `4%/month + 1%` (§8.2).
        if let (Value::Error(err), Some(p), BinOp::Add | BinOp::Sub) = (&r, pct_rhs, op) {
            if err.code == "unit-mismatch" && err.hint.is_none() {
                let left = self.source(ctx.src).slice(ast[a].span()).trim().to_string();
                let add = op == BinOp::Add;
                let sign = if add { "+" } else { "-" };
                let hint = match pct_per_lhs {
                    Some(per) => {
                        let verb = if add { "add" } else { "subtract" };
                        let words = per.trim_start_matches('/').replace('/', " per ");
                        format!(
                            "to {verb} percentage points per {words}, write `{left} {sign} {p}{per}`"
                        )
                    }
                    None => {
                        let verb = if add { "increase" } else { "decrease" };
                        format!("to {verb} by {p}, write  {left} * (1 {sign} {p})")
                    }
                };
                let mut err = (**err).clone();
                err.hint = Some(hint);
                return Value::Error(Rc::new(err));
            }
        }
        r
    }

    /// The positions of columns `names` in `t`.
    fn columns_of<'n>(
        &self,
        t: &TableVal,
        names: impl Iterator<Item = &'n String>,
    ) -> Result<Vec<usize>, Value> {
        names
            .map(|k| {
                t.cols
                    .iter()
                    .position(|c| c == k)
                    .ok_or_else(|| self.no_column(&t.cols, k))
            })
            .collect()
    }

    /// `t` sorted by `keys`, given the key columns' cells row by row.
    fn sort(
        &self,
        t: &TableVal,
        cells: &[Value],
        keys: &[(String, bool, crate::ast::Sp)],
        excel: bool,
    ) -> Value {
        let k = keys.len();
        // Keys are built and checked up front, so the sort itself never
        // meets a failing or inconsistent comparison.
        let mut sk: Vec<Vec<Option<ops::SortKey>>> = vec![Vec::new(); t.rows.len()];
        for j in 0..k {
            let column: Vec<&Value> = cells.iter().skip(j).step_by(k).collect();
            match ops::sort_keys(&column, &self.reg, excel) {
                Ok(ks) => {
                    for (row, key) in sk.iter_mut().zip(ks) {
                        row.push(key);
                    }
                }
                Err(e) => return e,
            }
        }
        let mut order: Vec<usize> = (0..t.rows.len()).collect();
        order.sort_by(|&x, &y| {
            for (j, (_, desc, _)) in keys.iter().enumerate() {
                // Blanks sort last either way.
                let o = match (&sk[x][j], &sk[y][j]) {
                    (None, None) => std::cmp::Ordering::Equal,
                    (None, _) => return std::cmp::Ordering::Greater,
                    (_, None) => return std::cmp::Ordering::Less,
                    (Some(a), Some(b)) if *desc => b.cmp(a),
                    (Some(a), Some(b)) => a.cmp(b),
                };
                if o != std::cmp::Ordering::Equal {
                    return o;
                }
            }
            std::cmp::Ordering::Equal
        });
        let rows = order.into_iter().map(|i| t.rows.get(i)).collect();
        Value::Table(Rc::new(t.with_rows(Rows::Picked(Rc::new(rows)))))
    }

    /// Names the row when row condition `pred` itself fails; errors that
    /// started elsewhere (in a table cell, say, or in a nested condition,
    /// which names its own row) pass through unchanged.
    /// A comparison with a blank cell also names its column and hints both
    /// ways out (§9.6).
    fn row_error(
        &self,
        ast: &Expr,
        id: NodeId,
        err: Rc<VxError>,
        rows: &RowLoop,
        src: usize,
    ) -> Value {
        let (Node::Where(_, pred, _) | Node::Index(_, pred, _)) = ast[id] else {
            unreachable!("rows are tested for `where` and `t[pred]` only")
        };
        let inside = |(a, b): Span, (x, y): Span| a <= x && y <= b;
        match err.origin {
            // A static error reads the same everywhere (§12.1).
            Some((s, at))
                if s == src
                    && !err.wins
                    && !ast
                        .inner_predicates(pred)
                        .any(|p| inside(ast[p].span(), at)) =>
            {
                let mut err = (*err).clone();
                let blank = (err.code == "blank")
                    .then(|| self.blank_in_condition(ast, id, at, rows, src))
                    .flatten();
                err.msg = match &blank {
                    Some((col, _)) => format!("row {}: `{col}` is blank: {}", rows.i + 1, err.msg),
                    None => format!("row {}: {}", rows.i + 1, err.msg),
                };
                if let Some((_, hint)) = blank {
                    err.hint = Some(hint);
                }
                Value::Error(Rc::new(err))
            }
            _ => Value::Error(err),
        }
    }

    /// For a `blank` error of the comparison at `at` in the condition of
    /// `where` or `t[…]` node `id`, when one side is a column of the rows
    /// tested: that column, and a hint giving both ways out, `not
    /// ISBLANK(r) and …` and `(r ?? "") == …`.
    fn blank_in_condition(
        &self,
        ast: &Expr,
        id: NodeId,
        at: Span,
        rows: &RowLoop,
        src: usize,
    ) -> Option<(String, String)> {
        let (Node::Where(_, pred, _) | Node::Index(_, pred, _)) = ast[id] else {
            return None;
        };
        let (a, b) = ast.comparison_at(pred, at)?;
        // A side that is a column of the rows tested whose cell in this
        // row is blank (read already, by the comparison).
        let t = &rows.t;
        let blank_column = |x: NodeId| match &ast[x] {
            Node::Name(n, _) => {
                let i = t.cols.iter().position(|c| c == n.as_str())?;
                let key = Key::Cell(t.table, t.rows.get(rows.i), t.col_idx[i]);
                matches!(self.known(key), Some(Value::Blank)).then(|| n.to_string())
            }
            _ => None,
        };
        let (col, other) = match (blank_column(a), blank_column(b)) {
            (Some(c), _) => (c, b),
            (None, Some(c)) => (c, a),
            (None, None) => return None,
        };
        let default = match &ast[other] {
            Node::Str(..) => "\"\"",
            Node::Num(k, _) if ast.num(*k).unit.is_none() => "0",
            Node::Bool(..) => "false",
            _ => "…",
        };
        let text = self.source(src).slice((0, usize::MAX));
        // The condition as written, with the parentheses its span leaves
        // out, on one line.
        let (p0, p1) = balanced(text, ast[pred].span());
        let written = match ast[pred].span() == at {
            true => one_line(&text[p0..p1]),
            false => format!("({})", one_line(&text[p0..p1])),
        };
        // Every reading of the column given the default, not only the one
        // that failed.
        let mut defaulted = String::new();
        let mut from = p0;
        for (s0, s1) in ast.name_spans(pred, &col) {
            if s0 < from || s1 > p1 {
                continue;
            }
            defaulted.push_str(&text[from..s0]);
            defaulted.push_str(&format!("({col} ?? {default})"));
            from = s1;
        }
        defaulted.push_str(&text[from..p1]);
        let defaulted = one_line(&defaulted);
        let way = |cond: &str| match ast[id] {
            Node::Where(..) => format!("`where {cond}`"),
            _ => format!("`[{cond}]`"),
        };
        let hint = format!(
            "skip blank rows with {}, or give a default with {}",
            way(&format!("not ISBLANK({col}) and {written}")),
            way(&defaulted)
        );
        Some((col, hint))
    }

    /// The static `ref` error of node `id` of `ast` (source `src`), if its
    /// column is missing from a known shape (§12.1): it wins where it is
    /// read (§12.2).
    fn static_ref(&self, ast: &Expr, src: usize, id: NodeId) -> Option<Value> {
        let mut s = self.static_refs.borrow_mut();
        // What-if overrides replace values' formulas: shapes follow them.
        let overrides = || -> crate::resolve::Overrides {
            (self.value_overrides.iter())
                .filter_map(|(i, (e, _))| e.as_ref().ok().map(|e| (*i, e)))
                .collect()
        };
        let found = if src < self.doc.sources.len() {
            if std::mem::replace(&mut s.doc_done, true) {
                Vec::new()
            } else {
                crate::resolve::static_refs(self.doc, overrides())
            }
        } else if s.done.insert(src) {
            let text = &self.source(src).text;
            crate::resolve::static_refs_in(self.doc, overrides(), ast, src, text)
        } else {
            Vec::new()
        };
        for r in found {
            let mut e = VxError::new("ref", r.msg, r.hint, Some((r.src, r.span)));
            e.wins = true;
            s.at.insert((r.src, r.node.index()), Value::Error(Rc::new(e)));
        }
        s.at.get(&(src, id.index())).cloned()
    }

    fn no_column(&self, cols: &[String], name: &str) -> Value {
        let sugg = closest(name, cols.iter());
        if sugg.is_empty() {
            Value::err(
                "ref",
                format!("no column `{name}`; columns are {}", cols.join(", ")),
            )
        } else {
            Value::err_hint(
                "ref",
                format!("no column `{name}`"),
                format!("did you mean `{}`?", sugg[0]),
            )
        }
    }

    /// The cells of a grid range, as a list: the value of node `id`.
    fn range<'e>(&'e self, m: &mut Machine<'e>, f: u32, id: NodeId, g: usize, a: &str, b: &str) {
        let last = self.doc.grids[g].last;
        let Some([c1, c2, r1, r2]) = crate::util::range_bounds(a, b, last) else {
            return self.done(
                m,
                f,
                id,
                Value::err("ref", format!("invalid range {a}:{b}")),
            );
        };
        let width = (c2 + 1).saturating_sub(c1);
        let n = (r2 + 1).saturating_sub(r1).saturating_mul(width);
        if n > 1_000_000 {
            // A range that couldn't be built is no value to count or test:
            // it wins at the point of reading (§12.2).
            let mut e = VxError::new("limit", "range too large".into(), None, None);
            e.wins = true;
            return self.done(m, f, id, Value::Error(Rc::new(e)));
        }
        let range = (g, [c1, c2, r1, r2]);
        let i = {
            let mut ranges = self.ranges.borrow_mut();
            let (list, index) = &mut *ranges;
            *index.entry(range).or_insert_with(|| {
                list.push(range);
                (list.len() - 1) as u32
            })
        };
        self.read_at(m, f, id, Key::Range(i));
    }

    /// The columns of the declared table a node of `ast` names, for
    /// deciding nested brackets (§7.4).
    fn cols_of<'a>(&'a self, ast: &'a Expr) -> impl Fn(NodeId) -> Option<Rc<Vec<String>>> + 'a {
        move |id| Some(self.columns[self.doc.table_named(ast, id)?].0.clone())
    }

    /// The key under which built-in `upper` applied to `vals` is kept: when
    /// every argument is a grid range's list.
    fn range_call(&self, upper: &str, vals: &[Value], excel: bool) -> Option<RangeCall> {
        let lists = self.range_lists.borrow();
        let ptrs = vals
            .iter()
            .map(|v| match v {
                Value::List(l) if lists.contains_key(&Rc::as_ptr(l)) => Some(Rc::as_ptr(l)),
                _ => None,
            })
            .collect::<Option<Vec<_>>>()?;
        (!ptrs.is_empty()).then(|| (upper.to_string(), excel, ptrs))
    }

    /// The cells of range `i` that are declared, at their places in it (row
    /// by row): the others are blank, and nothing reads them.
    fn grid_cells(&self, i: u32) -> Many {
        let (g, [c1, c2, r1, r2]) = self.ranges.borrow().0[i as usize];
        let width = c2 + 1 - c1;
        let cells = self.doc.grids[g]
            .cells
            .range((r1, c1)..=(r2, c2))
            .map(|(&rc, _)| rc)
            .filter(|&(_, c)| (c1..=c2).contains(&c))
            .map(|(r, c)| ((r - r1) * width + c - c1, r, c))
            .collect();
        let len = (r2 + 1 - r1) * width;
        Many::Grid(g, len, Rc::new(cells))
    }

    /// `prev(col)` or `prev(col, k)`: checks it, then evaluates the lag (if
    /// any) and reads the cell.
    fn prev<'e>(&'e self, m: &mut Machine<'e>, f: u32, id: NodeId, args: &[NodeId]) {
        if let Some(e) = self.arity("PREV", args.len(), 1, 2) {
            return self.done(m, f, id, e);
        }
        let frame = &m.frames[f as usize];
        let ast = frame.ast;
        let Some((t, _)) = frame.scope.ctx.row else {
            let e = crate::functions::arg_err("prev() only works inside a table's computed column");
            return self.done(m, f, id, e);
        };
        let Node::Name(col, _) = &ast[args[0]] else {
            let e = crate::functions::arg_err("prev() takes a column name, e.g. prev(balance)");
            return self.done(m, f, id, e);
        };
        if self.doc.tables[t].col(col).is_none() {
            let e = Value::err(
                "ref",
                format!("no column `{col}` in `{}`", self.doc.tables[t].name),
            );
            return self.done(m, f, id, e);
        }
        if args.len() == 2 {
            return m.then(f, id, 1, args[1]);
        }
        self.prev_at(m, f, id, args, &Value::num(crate::num::int(1)));
    }

    /// `prev()` once its lag is known.
    fn prev_at<'e>(
        &'e self,
        m: &mut Machine<'e>,
        f: u32,
        id: NodeId,
        args: &[NodeId],
        lag: &Value,
    ) {
        let frame = &m.frames[f as usize];
        let (t, r) = frame.scope.ctx.row.expect("checked by prev()");
        let Node::Name(col, _) = &frame.ast[args[0]] else {
            unreachable!("checked by prev()")
        };
        let c = self.doc.tables[t].col(col).expect("checked by prev()");
        let k = match crate::functions::whole(lag, "the prev() lag", &self.reg) {
            Ok(k) => k,
            Err(e) => {
                let e = crate::functions::round_arg(e, 1);
                let e = self.with_round_hint(e, frame.ast, args, frame.scope.ctx.src);
                return self.done(m, f, id, e);
            }
        };
        if k < 1 {
            let e = crate::functions::arg_err("the prev() lag must be at least 1");
            return self.done(m, f, id, e);
        }
        if (r as i64) - k < 0 {
            return self.done(m, f, id, Value::Blank);
        }
        self.read_at(m, f, id, Key::Cell(t, r - k as usize, c));
    }

    /// The nodes of `ast`, a formula of declared table `t`, worth computing
    /// once for all its rows: the largest parts that don't depend on the
    /// row (no column of `t`, `@name`, `row()` or `prev()` in them), other
    /// than names and literals.
    fn invariant_parts(&self, ast: &Expr, t: usize) -> Rc<Vec<bool>> {
        let key = ast as *const Expr as usize;
        if let Some(parts) = self.invariant_parts.borrow().get(&key) {
            return parts.clone();
        }
        let table = &self.doc.tables[t];
        let n = ast.len();
        // Children come before their parents.
        let mut varies = vec![false; n];
        for i in 0..n {
            let node = &ast[NodeId::from_index(i)];
            varies[i] = match node {
                Node::Name(name, _) => table.col(name).is_some(),
                Node::At(..) => true,
                Node::Call(c, _) if matches!(c.name.to_uppercase().as_str(), "ROW" | "PREV") => {
                    true
                }
                _ => node.children().iter().any(|c| varies[c.index()]),
            };
        }
        let leaf = |node: &Node| node.children().is_empty();
        let mut parts: Vec<bool> = (0..n)
            .map(|i| !varies[i] && !leaf(&ast[NodeId::from_index(i)]))
            .collect();
        // Only the largest: a part inside another isn't kept apart.
        for i in 0..n {
            if !varies[i] {
                for c in ast[NodeId::from_index(i)].children() {
                    parts[c.index()] = false;
                }
            }
        }
        let parts = Rc::new(parts);
        self.invariant_parts.borrow_mut().insert(key, parts.clone());
        parts
    }

    /// The declared table that node `id` names, unless shadowed here.
    fn declared_name(&self, ast: &Expr, id: NodeId, scope: &Scope) -> Option<usize> {
        match &ast[id] {
            Node::Name(t, _) => self.declared_table(t, scope),
            _ => None,
        }
    }

    fn no_column_decl(&self, t: usize, name: &str) -> Value {
        self.no_column(&self.columns[t].0, name)
    }

    /// The row of declared table `t` that index value `i` selects.
    fn row_of(
        &self,
        t: usize,
        i: &Value,
        ast: &Expr,
        sel: NodeId,
        src: usize,
    ) -> Result<usize, Value> {
        let n = self.doc.tables[t].rows.len();
        self.index_of(i, "a row index", n, ast, sel, src)
    }

    /// The item or row of `n` that index value `iv`, written at `idx`,
    /// selects: a whole number of any size (§8.4), from the end when
    /// negative; a fraction hints to round it as written.
    fn index_of(
        &self,
        iv: &Value,
        what: &str,
        n: usize,
        ast: &Expr,
        idx: NodeId,
        src: usize,
    ) -> Result<usize, Value> {
        let i = crate::functions::whole(iv, what, &self.reg).map_err(|e| {
            let e = crate::functions::round_arg(e, 0);
            self.with_round_hint(e, ast, std::slice::from_ref(&idx), src)
        })?;
        let noun = if what == "a list index" {
            "item"
        } else {
            "row"
        };
        resolve_index(i, n as i64).ok_or_else(|| {
            // Beyond `i64`, named as written but without grouping.
            let written = match i {
                i64::MIN | i64::MAX => crate::value::display(iv, &self.reg).replace(',', ""),
                _ => i.to_string(),
            };
            Value::err(
                "ref",
                format!("{noun} {written} is out of range (1 to {n})"),
            )
        })
    }
}

/// A function's parameters.
pub type Locals = HashMap<String, Value>;

/// A row being tested by `where` or `t[pred]`, and the rows tested around
/// it (correlated predicates, §9.6).
struct Tested {
    view: Rc<TableVal>,
    /// The declared row.
    row: usize,
    outer: Option<Rc<Tested>>,
}

impl Tested {
    /// Column `name` of this row, if the table has it.
    fn col(&self, name: &str) -> Option<Key> {
        let i = self.view.cols.iter().position(|c| c == name)?;
        Some(Key::Cell(self.view.table, self.row, self.view.col_idx[i]))
    }
}

/// The tested rows from `first` outwards.
fn tested_rows(first: Option<&Rc<Tested>>) -> impl Iterator<Item = &Tested> {
    std::iter::successors(first.map(|t| &**t), |t| t.outer.as_deref())
}

/// What a frame evaluates in: where (its [`Ctx`]), the rows being tested
/// and the parameters of the function whose body it is.
#[derive(Clone)]
struct Scope {
    ctx: Ctx,
    tested: Option<Rc<Tested>>,
    params: Option<Rc<Locals>>,
}

impl Scope {
    fn of(ctx: Ctx) -> Scope {
        Scope {
            ctx,
            tested: None,
            params: None,
        }
    }
}

/// An expression being evaluated in a scope: the caller's, a function body's
/// or a tested row's.
struct Frame<'e> {
    ast: &'e Expr,
    scope: Scope,
}

/// Work on the explicit stack. `u32`s are frame indices.
enum Task {
    /// Evaluate a node and push its value.
    Eval(u32, NodeId),
    /// Continue a node at a step, its last child's value on the value stack.
    Cont(u32, NodeId, u32),
    /// Locate the value on top at the node (its result came from a child).
    Locate(u32, NodeId),
    /// Locate the value a user-function call `node` returned, on top, at
    /// the call.
    Return(u32, NodeId),
    /// Leave a function body or a tested row.
    Leave { call: bool },
    /// A tested row's condition is on the value stack.
    Rows(u32, NodeId, Box<RowLoop>),
    /// The key on top of the active stack has its value on the value stack.
    Finish,
    /// Read the next keys of a column, a range or a view.
    Gather(Box<Gather>),
    /// Read the cells of the tables and rows among the top `n` values.
    LoadTop(u32, Reads),
    /// Continue the operators of a left-deep chain.
    Spine(Box<Spine>),
    /// Keep the value on top, a part of a computed column's formula that
    /// is the same in every row (formula, node), unless the key saw a cycle
    /// or an unknown name meanwhile.
    Keep((usize, usize)),
    /// Continue reading cells.
    Load(Box<Load>),
}

/// The operators of a left-deep chain still to continue, in frame `f`, the
/// lowest last; the value of the operand below the last is on the value
/// stack.
struct Spine {
    f: u32,
    ops: Vec<NodeId>,
}

/// The state of a `where` or `t[pred]` over a table.
struct RowLoop {
    t: Rc<TableVal>,
    i: usize,
    found: Vec<usize>,
}

/// What a [`Gather`] reads.
enum Many {
    /// A declared column, as a list.
    Col(usize, usize),
    /// A grid range of so many places: its grid, and its declared cells
    /// (place, row, column); the other places are blank.
    Grid(usize, usize, Rc<Vec<(usize, usize, usize)>>),
    /// These declared columns of a view's rows, row by row, as a list.
    Cells(Rc<TableVal>, Rc<Vec<usize>>),
    /// A row's cells, as a list.
    RowCells(Rc<RowVal>),
}

/// Reads `n` keys one by one into a list.
struct Gather {
    many: Many,
    /// The next item to read, and how many there are.
    i: usize,
    n: usize,
    out: Vec<Value>,
    /// The node whose value this is, or `None` to push the list.
    at: Option<(u32, NodeId)>,
    /// Item `i` is being evaluated; its value will be on the value stack.
    waiting: bool,
}

impl Gather {
    fn new(many: Many, n: usize, at: Option<(u32, NodeId)>) -> Gather {
        let (n, out) = match &many {
            Many::Grid(_, len, cells) => (cells.len(), vec![Value::Blank; *len]),
            _ => (n, Vec::new()),
        };
        Gather {
            many,
            i: 0,
            n,
            out,
            at,
            waiting: false,
        }
    }

    /// Item `i`'s value is `v`.
    fn put(&mut self, v: Value) {
        match &self.many {
            Many::Grid(_, _, cells) => self.out[cells[self.i].0] = v,
            _ => self.out.push(v),
        }
        self.i += 1;
    }

    fn key(&self, i: usize) -> Key {
        match &self.many {
            Many::Col(t, c) => Key::Cell(*t, i, *c),
            Many::Grid(g, _, cells) => Key::GCell(*g, cells[i].1, cells[i].2),
            Many::Cells(t, cols) => {
                let w = cols.len();
                Key::Cell(t.table, t.rows.get(i / w), cols[i % w])
            }
            Many::RowCells(r) => Key::Cell(r.table, r.row, r.col_idx[i]),
        }
    }

    fn build(&mut self) -> Value {
        Value::List(Rc::new(std::mem::take(&mut self.out)))
    }
}

/// Reads the cells of the tables and rows in some values, and in the lists,
/// tables and rows they hold (to [`SHOWN_DEPTH`]), so that what shows or
/// computes with them sees their cells; notes the cycles and unknown names
/// among the cells, as any read does. A table or row inside a row or table
/// of its own table shows short (§11.2): its cells are not read.
struct Load {
    /// Lists, tables and rows still to walk.
    todo: Vec<Walk>,
    reads: Reads,
    /// Those already walked, with the tables around them (values share
    /// what they hold).
    seen: HashSet<(*const (), Rc<Vec<usize>>)>,
    /// The table or row whose cells are being gathered.
    filling: Option<Walk>,
}

/// Which tables' cells a [`Load`] reads (rows always show their cells).
#[derive(Clone, Copy)]
enum Reads {
    /// None: a table shows as `table (N rows)` (display, `&`).
    Shown,
    /// The tables given to a built-in, which may compute with their cells.
    Args,
    /// Every table, as JSON and Markdown show them.
    All,
}

/// A list, table or row to walk: how deep it is, and the declared tables
/// whose rows or tables are shown around it (sorted).
struct Walk {
    v: Value,
    depth: usize,
    around: Rc<Vec<usize>>,
}

fn is_container(v: &Value) -> bool {
    matches!(v, Value::List(_) | Value::Table(_) | Value::Row(_))
}

/// A key being evaluated (or, at the bottom, the expression a command
/// asked for).
struct Active<'e> {
    key: Option<Key>,
    /// Lengths of the machine's stacks when it started: it owns what is
    /// above them.
    tasks: usize,
    vals: usize,
    frames: usize,
    /// User functions being called within this key's evaluation.
    fns: Vec<&'e str>,
    /// Tarjan's index and low link.
    index: u32,
    low: u32,
    /// It read a key that was still being evaluated, directly or not.
    cyclic: bool,
    /// The last key it read.
    last: Option<Key>,
    /// The first cycle or unknown-name error it saw: its value (§12.2).
    taint: Option<Value>,
}

/// A key that finished as part of a cycle not yet complete.
struct PendingKey {
    key: Key,
    index: u32,
    /// The member it read next.
    last: Key,
}

enum Read {
    Now(Value),
    Later(Key),
    Stop,
}

struct Machine<'e> {
    frames: Vec<Frame<'e>>,
    tasks: Vec<Task>,
    vals: Vec<Value>,
    active: Vec<Active<'e>>,
    pending: Vec<PendingKey>,
    next_index: u32,
    /// The node the machine evaluates, if it evaluates one.
    root: Option<(u32, NodeId)>,
    /// The key whose value the root's value is, read directly.
    direct: Option<Key>,
}

impl Machine<'_> {
    fn new() -> Self {
        // Room for a typical formula: a machine per value or cell read from
        // outside would otherwise grow its stacks a few times.
        Machine {
            frames: Vec::with_capacity(4),
            tasks: Vec::with_capacity(32),
            vals: Vec::with_capacity(16),
            active: vec![Active {
                key: None,
                tasks: 0,
                vals: 0,
                frames: 0,
                fns: Vec::new(),
                index: 0,
                low: 0,
                cyclic: false,
                last: None,
                taint: None,
            }],
            pending: Vec::new(),
            next_index: 1,
            root: None,
            direct: None,
        }
    }

    fn pop(&mut self) -> Value {
        self.vals.pop().expect("a value on the value stack")
    }

    /// Evaluates `child`, then continues `id` at `step`.
    fn then(&mut self, f: u32, id: NodeId, step: u32, child: NodeId) {
        self.tasks.push(Task::Cont(f, id, step));
        self.tasks.push(Task::Eval(f, child));
    }

    /// Evaluates `children` in order, then continues `id` at `step`.
    fn then_all(&mut self, f: u32, id: NodeId, step: u32, children: &[NodeId]) {
        self.tasks.push(Task::Cont(f, id, step));
        self.tasks
            .extend(children.iter().rev().map(|&c| Task::Eval(f, c)));
    }

    /// Like [`Machine::then_all`], reading the cells of the tables and rows
    /// among the children's values before continuing.
    fn then_all_loaded(&mut self, f: u32, id: NodeId, step: u32, children: &[NodeId]) {
        self.tasks.push(Task::Cont(f, id, step));
        self.tasks
            .push(Task::LoadTop(children.len() as u32, Reads::Args));
        self.tasks
            .extend(children.iter().rev().map(|&c| Task::Eval(f, c)));
    }

    /// `id`'s value is `child`'s.
    fn tail(&mut self, f: u32, id: NodeId, child: NodeId) {
        self.tasks.push(Task::Locate(f, id));
        self.tasks.push(Task::Eval(f, child));
    }
}

/// What anything evaluated once a resource limit is exceeded is: never
/// shown, since the command fails (§14.6).
fn resource_error() -> Value {
    Value::err("resource", "a resource limit was exceeded")
}

/// How long a left-deep chain must be to wait in a [`Spine`]: shorter ones
/// take a task per operator, which costs no allocation.
const SPINE: usize = 16;

/// How many operators chain to the left from `id`, counting up to `most`.
fn chain_depth(ast: &Expr, mut id: NodeId, most: usize) -> usize {
    let mut n = 0;
    while let (Some(next), true) = (chain_left(&ast[id]), n < most) {
        n += 1;
        id = next;
    }
    n
}

/// The left operand of an operator that chains to the left (`a + b`,
/// `a and b`, `a ?? b`, …).
fn chain_left(n: &Node) -> Option<NodeId> {
    match n {
        Node::Bin(_, a, _, _)
        | Node::And(a, _, _)
        | Node::Or(a, _, _)
        | Node::Coalesce(a, _, _) => Some(*a),
        _ => None,
    }
}

/// A key's value: the first cycle or unknown-name error it saw, if any, wins
/// over what it computed (§12.2).
fn settle(v: Value, taint: Option<Value>) -> Value {
    match taint {
        Some(t) if !is_taint(&v) => t,
        _ => v,
    }
}

/// `span` of `text` widened over the parentheses it leaves out (a
/// parenthesised operand's span doesn't cover them), so it is balanced.
fn balanced(text: &str, (mut s, mut e): Span) -> Span {
    let b = text.as_bytes();
    // (lowest depth reached, depth at the end), outside strings.
    let depths = |s: usize, e: usize| {
        let (mut d, mut low, mut quoted, mut escaped) = (0i64, 0i64, false, false);
        for &c in &b[s..e] {
            match c {
                _ if escaped => escaped = false,
                b'\\' if quoted => escaped = true,
                b'"' => quoted = !quoted,
                b'(' if !quoted => d += 1,
                b')' if !quoted => {
                    d -= 1;
                    low = low.min(d);
                }
                _ => {}
            }
        }
        (low, d)
    };
    loop {
        let (low, end) = depths(s, e);
        let mut grew = false;
        if low < 0 {
            let mut i = s;
            while i > 0 && b[i - 1].is_ascii_whitespace() {
                i -= 1;
            }
            if i > 0 && b[i - 1] == b'(' {
                s = i - 1;
                grew = true;
            }
        }
        if end - low > 0 {
            let mut i = e;
            while i < b.len() && b[i].is_ascii_whitespace() {
                i += 1;
            }
            if i < b.len() && b[i] == b')' {
                e = i + 1;
                grew = true;
            }
        }
        if !grew {
            return (s, e);
        }
    }
}

/// Source text on one line: comments dropped, each run of whitespace
/// outside strings one space.
fn one_line(text: &str) -> String {
    let mut out = String::new();
    let (mut quoted, mut escaped, mut comment, mut space) = (false, false, false, false);
    for c in text.chars() {
        if comment {
            comment = c != '\n';
            space |= c == '\n';
            continue;
        }
        if quoted {
            out.push(c);
            match c {
                _ if escaped => escaped = false,
                '\\' => escaped = true,
                '"' => quoted = false,
                _ => {}
            }
            continue;
        }
        match c {
            '#' => comment = true,
            c if c.is_whitespace() => space = true,
            c => {
                if space && !out.is_empty() {
                    out.push(' ');
                }
                space = false;
                quoted = c == '"';
                out.push(c);
            }
        }
    }
    out
}

/// `v` as Excel mode's text when it is a plain number, a bool, a date or a
/// blank ([`crate::value::excel_text`]); any other value unchanged.
fn excel_scalar_text(v: Value) -> Value {
    match crate::value::excel_text(&v) {
        Some(t) => Value::Text(t),
        None => v,
    }
}

/// The boolean an Excel-mode name `TRUE` or `FALSE`, in any letter case,
/// stands for (§4.3).
pub(crate) fn excel_bool(name: &str) -> Option<bool> {
    if name.eq_ignore_ascii_case("true") {
        Some(true)
    } else if name.eq_ignore_ascii_case("false") {
        Some(false)
    } else {
        None
    }
}

/// The steps a built-in takes over `args`: one per value in them, and one
/// more per [`TEXT_STEP`] bytes of a text it reads, given or in a list
/// (§14.6); the text it makes is counted once made.
fn work(args: &[Value]) -> u64 {
    let bytes = |items: &[Value]| -> usize {
        items
            .iter()
            .map(|v| match v {
                Value::Text(s) => s.len(),
                _ => 0,
            })
            .sum()
    };
    let size = |v: &Value| match v {
        Value::List(items) => items.len() + bytes(items) / TEXT_STEP,
        Value::Table(t) => t.rows.len() * t.cols.len(),
        Value::Row(r) => r.cols.len(),
        Value::Text(s) => 1 + s.len() / TEXT_STEP,
        _ => 1,
    };
    args.iter().map(|v| size(v) as u64).sum()
}

/// The bytes of text a built-in reads or makes in one evaluation step: a
/// step is roughly 100 ns, and scanning a byte under 1 ns.
pub(crate) const TEXT_STEP: usize = 100;

fn as_table(v: Value) -> Result<Rc<TableVal>, Value> {
    match v {
        Value::Table(t) => Ok(t),
        Value::Error(err) => Err(Value::Error(err)),
        other => Err(Value::err(
            "type",
            format!("expected a table, found {}", other.type_name()),
        )),
    }
}

impl<'d> Evaluator<'d> {
    /// Row selected by `t[3]` or `t[plan == "pro"]`, for `vinex set`.
    pub fn select_row(
        &self,
        t: usize,
        ast: &Expr,
        sel: NodeId,
        src: usize,
    ) -> Result<usize, Value> {
        let found = self.select_rows(t, ast, sel, src)?;
        match found.len() {
            1 => Ok(found[0]),
            0 => Err(Value::err("not-found", "no row matches")),
            k => Err(Value::err(
                "ambiguous",
                format!("{k} rows match; select one row"),
            )),
        }
    }

    /// The rows (0-based, ascending) of table `t` that the selector `sel`
    /// of `ast` names: the one an index names, or every row a condition
    /// matches (`delete --all`). An index out of range, or a condition that
    /// is an error for some row, is the error.
    pub fn select_rows(
        &self,
        t: usize,
        ast: &Expr,
        sel: NodeId,
        src: usize,
    ) -> Result<Vec<usize>, Value> {
        let ctx = Ctx::top(src);
        let view = Rc::new(self.view(t));
        if !ast.is_condition_with(sel, &view.cols, &self.cols_of(ast)) {
            return self
                .row_of(t, &self.eval_at(ast, sel, ctx), ast, sel, src)
                .map(|r| vec![r]);
        }
        let mut found = Vec::new();
        for i in 0..view.rows.len() {
            let scope = Scope {
                tested: Some(Rc::new(Tested {
                    view: view.clone(),
                    row: i,
                    outer: None,
                })),
                ..Scope::of(ctx)
            };
            if ops::as_bool(&self.eval_in(ast, sel, scope), false, "the row condition")? {
                found.push(i);
            }
        }
        Ok(found)
    }
}

/// 1-based index, negative from the end; `None` when out of range.
fn resolve_index(i: i64, n: i64) -> Option<usize> {
    let k = if i < 0 { n + i } else { i - 1 };
    (i != 0 && k >= 0 && k < n).then_some(k as usize)
}

/// The `parse` error for a grid reference past Excel's sheet (§10.1).
fn past_sheet_error(r: &str) -> Value {
    let past = past_sheet(r).unwrap_or("past Excel's sheet");
    Value::err("parse", format!("`{r}` is {past}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::doc::{parse_doc, SrcLine};
    use crate::parser::parse_expression;

    /// Evaluates each of `srcs`, in order, in a document holding `decls`, on
    /// a thread with a 2 MB stack: far less than any chain below would need
    /// if evaluating it recursed once per operator or per dependency. Errors
    /// show as `!code: message @ line:col` (0-based file line, byte column).
    fn results_in_small_stack(decls: String, srcs: Vec<String>) -> Vec<String> {
        std::thread::Builder::new()
            .stack_size(2 << 20)
            .spawn(move || {
                let lines: Vec<SrcLine> = decls
                    .lines()
                    .enumerate()
                    .map(|(no, text)| SrcLine::new(no, text))
                    .collect();
                let doc = parse_doc(&lines);
                let mut ev = Evaluator::new(&doc);
                let mut out = Vec::new();
                for src in srcs {
                    let id = ev.add_source(Source {
                        text: src.clone(),
                        map: vec![(0, usize::MAX, 0)],
                    });
                    let e = parse_expression(&src, &ev.reg).unwrap();
                    out.push(match ev.eval(&e, Ctx::top(id)) {
                        Value::Error(e) => {
                            let (line, col) = e
                                .origin
                                .map(|(s, span)| ev.source(s).loc(span.0))
                                .unwrap_or_default();
                            format!("!{}: {} @ {line}:{col}", e.code, e.msg)
                        }
                        v => crate::value::display(&v, &ev.reg),
                    });
                }
                out
            })
            .unwrap()
            .join()
            .unwrap()
    }

    /// The places the error `src` is in `decls` passed through, named, and
    /// how many are left out (§12.2 `cause`).
    fn cause_of(decls: &str, src: &str) -> (Vec<String>, usize) {
        let lines: Vec<SrcLine> = decls
            .lines()
            .enumerate()
            .map(|(no, text)| SrcLine::new(no, text))
            .collect();
        let doc = parse_doc(&lines);
        let mut ev = Evaluator::new(&doc);
        let id = ev.add_source(Source {
            text: src.into(),
            map: vec![(0, usize::MAX, 0)],
        });
        let e = parse_expression(src, &ev.reg).unwrap();
        let Value::Error(e) = ev.eval(&e, Ctx::top(id)) else {
            panic!("{src} is not an error")
        };
        let (frames, omitted) = e.cause();
        (frames.iter().map(|f| ev.frame_name(f)).collect(), omitted)
    }

    #[test]
    fn a_fractional_prev_lag_is_an_arg_error_with_a_hint() {
        let decls = "table t\n| a | p = prev(a, 1.5) |\n| - | - |\n| 1 | |\n| 2 | |\n";
        let got = results_in_small_stack(decls.into(), vec!["t[2].p".into()]);
        assert!(
            got[0].starts_with("!arg: the prev() lag must be a whole number, found 1.5 @"),
            "{got:?}"
        );
    }

    #[test]
    fn a_fractional_prev_lag_hints_to_round_the_lag_as_written() {
        let decls = "n = 3\ntable t\n| a | p = prev(a, n / 2) |\n| - | - |\n| 1 | |\n| 2 | |\n";
        let lines: Vec<SrcLine> = decls
            .lines()
            .enumerate()
            .map(|(no, text)| SrcLine::new(no, text))
            .collect();
        let doc = parse_doc(&lines);
        let mut ev = Evaluator::new(&doc);
        let id = ev.add_source(Source {
            text: "t[2].p".into(),
            map: vec![(0, usize::MAX, 0)],
        });
        let e = parse_expression("t[2].p", &ev.reg).unwrap();
        let Value::Error(e) = ev.eval(&e, Ctx::top(id)) else {
            panic!("not an error")
        };
        assert_eq!(
            e.hint.as_deref(),
            Some(
                "round it first: `ROUNDDOWN(n / 2)` (toward zero, as Excel does) \
                 or `ROUND(n / 2)`"
            )
        );
    }

    #[test]
    fn a_prev_lag_of_any_size_reads_before_the_first_row() {
        let decls = "table t\n| a | p = prev(a, 1e30) ?? 0 |\n| - | - |\n| 1 | |\n";
        let got = results_in_small_stack(decls.into(), vec!["t[1].p".into()]);
        assert_eq!(got, ["0"]);
    }

    #[test]
    fn an_error_names_the_values_it_was_read_through_nearest_first() {
        let decls = "a = 1 / 0\nb = a * 2\nc = b + 1\n";
        assert_eq!(cause_of(decls, "a"), (vec![], 0));
        assert_eq!(cause_of(decls, "c"), (vec!["b".into(), "a".into()], 0));
        assert_eq!(
            cause_of(decls, "c + 1"),
            (vec!["c".into(), "b".into(), "a".into()], 0)
        );
    }

    #[test]
    fn an_error_names_the_cells_it_was_read_through_the_10_nearest_each_end() {
        let mut decls =
            String::from("table t\n| a | run = (prev(run) ?? 0) + 1 / a |\n| - | - |\n");
        decls.push_str("| 0 | |\n");
        decls.push_str(&"| 1 | |\n".repeat(29));
        let run = |r: usize| format!("t[{r}].run");
        let mut shown: Vec<String> = (20..30).rev().map(run).collect();
        shown.extend((1..11).rev().map(run));
        // The cell asked for is what is reported, not a place it passed.
        assert_eq!(cause_of(&decls, "t[-1].run"), (shown, 9));
        assert_eq!(cause_of(&decls, "t[3].run"), (vec![run(2), run(1)], 0));
        assert_eq!(cause_of(&decls, "t[3].run * 2").0[0], run(3));
    }

    #[test]
    fn values_holding_an_error_in_a_list_row_or_table_are_not_places_it_passed() {
        let decls = "table t\n| a | b = 1 / a |\n| - | - |\n| 1 | |\n| 0 | |\n\
                     c = t.b\nr = t[2]\nx = [1, 1 / 0]\ny = SUM(x)\n";
        let cell = || (vec!["t[2].b".to_string()], 0);
        assert_eq!(cause_of(decls, "SUM(c)"), cell());
        assert_eq!(cause_of(decls, "r.b + 1"), cell());
        assert_eq!(cause_of(decls, "SUM(x)"), (vec![], 0));
        assert_eq!(cause_of(decls, "y + 1"), (vec!["y".into()], 0));
    }

    #[test]
    fn an_error_names_the_function_calls_it_came_back_from() {
        let decls = "fn f(x) = 1 / x\nfn g(x) = f(x) + 1\ny = g(0)\n";
        assert_eq!(cause_of(decls, "y"), (vec!["g".into(), "f".into()], 0));
        assert_eq!(cause_of(decls, "f(0)"), (vec!["f".into()], 0));
    }

    /// The display of `src`'s value (`!code` for an error).
    fn eval_in_small_stack(decls: String, src: String) -> String {
        let shown = results_in_small_stack(decls, vec![src]).remove(0);
        match shown.split_once(':') {
            Some((code, _)) if shown.starts_with('!') => code.to_string(),
            _ => shown,
        }
    }

    /// `names` evaluated in `decls` in every order (for up to four names;
    /// rotations beyond that): each gives the same result whatever is
    /// evaluated first. The results, in the order given.
    fn in_any_order(decls: &str, names: &[&str]) -> Vec<String> {
        let mut orders: Vec<Vec<usize>> = vec![(0..names.len()).collect()];
        permutations(names.len().min(4), &mut Vec::new(), &mut orders);
        let mut seen: Option<Vec<String>> = None;
        for order in orders {
            let srcs = order.iter().map(|&i| names[i].to_string()).collect();
            let got = results_in_small_stack(decls.to_string(), srcs);
            let mut by_name = vec![String::new(); names.len()];
            for (k, &i) in order.iter().enumerate() {
                by_name[i] = got[k].clone();
            }
            match &seen {
                None => seen = Some(by_name),
                Some(first) => assert_eq!(&by_name, first, "order {order:?}"),
            }
        }
        seen.unwrap()
    }

    fn permutations(n: usize, prefix: &mut Vec<usize>, out: &mut Vec<Vec<usize>>) {
        if prefix.len() == n {
            out.push(prefix.clone());
            return;
        }
        for i in 0..n {
            if !prefix.contains(&i) {
                prefix.push(i);
                permutations(n, prefix, out);
                prefix.pop();
            }
        }
    }

    fn eval_small_stack(src: String) -> String {
        eval_in_small_stack(String::new(), src)
    }

    #[test]
    fn a_million_term_chain_evaluates_on_a_small_stack() {
        let src = format!("{}1", "1+".repeat(999_999));
        assert_eq!(eval_small_stack(src), "1,000,000");
    }

    #[test]
    fn every_kind_of_chain_evaluates_on_a_small_stack() {
        let n = 100_000;
        let chain = |op: &str, last: &str| format!("{}{last}", op.repeat(n));
        for (src, shown) in [
            (chain("true and ", "true"), "true"),
            (chain("false or ", "true"), "true"),
            (chain("blank ?? ", "3"), "3"),
            (chain("1 * ", "2"), "2"),
            (chain("\"\" & ", "\"x\""), "\"x\""),
            (format!("IF(true, {}, 0)", chain("1 - ", "1")), "-99,999"),
            (
                format!("IFERROR([{}][1], 0)", chain("1 + ", "1")),
                "100,001",
            ),
            (format!("SUM([{}])", chain("1, ", "1")), "100,001"),
        ] {
            assert_eq!(eval_small_stack(src.clone()), shown, "{}", &src[..30]);
        }
    }

    #[test]
    fn a_long_chain_of_values_evaluates_on_a_small_stack() {
        let n = 50_000;
        let mut decls = "v0 = 1\n".to_string();
        for i in 1..n {
            decls.push_str(&format!("v{i} = v{} + 1\n", i - 1));
        }
        assert_eq!(eval_in_small_stack(decls, format!("v{}", n - 1)), "50,000");
    }

    #[test]
    fn showing_values_that_hold_each_other_walks_each_list_once() {
        let n = 2_000;
        let mut decls = "v0 = [1]\n".to_string();
        for i in 1..n {
            decls.push_str(&format!("v{i} = [v{}, 2]\n", i - 1));
        }
        let lines: Vec<SrcLine> = decls
            .lines()
            .enumerate()
            .map(|(no, text)| SrcLine::new(no, text))
            .collect();
        let doc = parse_doc(&lines);
        let ev = Evaluator::new(&doc);
        for i in 0..n {
            ev.value(i);
        }
        // Not 256 lists for each value (review B1).
        let walked = ev.lists_walked.get();
        assert!(walked < 3 * n as u64, "{walked} lists walked");
    }

    #[test]
    fn values_holding_each_other_are_dropped_on_a_small_stack() {
        let n = 30_000;
        let mut decls = "v0 = 1\n".to_string();
        for i in 1..n {
            decls.push_str(&format!("v{i} = [v{}]\n", i - 1));
        }
        // However the memo happens to be ordered when it is dropped.
        for _ in 0..3 {
            let decls = decls.clone();
            std::thread::Builder::new()
                .stack_size(2 << 20)
                .spawn(move || {
                    let lines: Vec<SrcLine> = decls
                        .lines()
                        .enumerate()
                        .map(|(no, text)| SrcLine::new(no, text))
                        .collect();
                    let doc = parse_doc(&lines);
                    let ev = Evaluator::new(&doc);
                    for i in 0..n {
                        ev.value(i);
                    }
                })
                .unwrap()
                .join()
                .unwrap();
        }
    }

    #[test]
    fn a_long_grid_chain_evaluates_on_a_small_stack() {
        let n = 50_000;
        let mut decls = "grid g\n  B1: 1\n".to_string();
        for i in 2..=n {
            decls.push_str(&format!("  B{i}: = B{} + 1\n", i - 1));
        }
        assert_eq!(eval_in_small_stack(decls, format!("g.B{n}")), "50,000");
    }

    /// A running balance over `n` rows of 1s, and `x`, a value reading its
    /// last row: read from a value, the column isn't warmed up first.
    fn running_balance(n: usize) -> String {
        let mut decls =
            "x = t[-1].run\ntable t\n| a | run = prev(run) ?? 0 + a |\n| - | - |\n".to_string();
        decls.push_str(&"| 1 | |\n".repeat(n));
        decls
    }

    #[test]
    fn a_long_prev_chain_evaluates_on_a_small_stack() {
        assert_eq!(
            eval_in_small_stack(running_balance(50_000), "x".into()),
            "50,000"
        );
    }

    #[test]
    fn a_cycle_is_the_same_error_on_every_member_and_reader_in_any_order() {
        let decls = "d = 1\na = IFERROR(b, 0)\nb = a + 1\nc = IFERROR(a, 5)\n";
        let cycle = "!cycle: circular dependency: a → b → a @ 1:4";
        assert_eq!(
            in_any_order(decls, &["a", "b", "c", "d"]),
            [cycle, cycle, cycle, "1"]
        );
    }

    #[test]
    fn recursion_is_found_within_the_evaluation_of_one_value() {
        let decls = "fn f(x) = IF(x > 0, x + a, 0)\nb = f(1)\na = f(0)\n\
                     fn g(n) = h(n) + 1\nfn h(n) = g(n - 1)\ny = IFERROR(g(3), 0)\n";
        assert_eq!(
            in_any_order(decls, &["a", "b", "y"]),
            [
                "0",
                "1",
                "!cycle: function `g` calls itself: g → h → g @ 4:10"
            ]
        );
    }

    #[test]
    fn whatever_reads_a_cycle_is_the_cycle() {
        for p in [
            "IFERROR((1/0) & q, 7)",
            "IF(ISNUMBER(q), 1, 2)",
            "ISERROR(q)",
            "COUNT([q, 1])",
            "XLOOKUP(2, [1, 2], [q, 5])",
            "AND(false, q)",
            "q ?? 1",
            "IFNA(q, 1)",
        ] {
            let decls = format!("p = {p}\nq = p + 1\n");
            let cycle = "!cycle: circular dependency: p → q → p @ 0:4";
            assert_eq!(in_any_order(&decls, &["p", "q"]), [cycle, cycle], "{p}");
        }
        // Not read: no cycle.
        for (p, shown) in [
            ("false and q", "false"),
            ("XLOOKUP(1, [1], [3], q)", "3"),
            ("IF(false, q, 4)", "4"),
        ] {
            let decls = format!("p = {p}\nq = p + 1\n");
            let q = in_any_order(&decls, &["p", "q"]);
            assert_eq!(q[0], shown, "{p}");
        }
    }

    #[test]
    fn a_name_in_a_predicate_is_the_tested_row_then_outer_rows_current_row_parameters_top() {
        let decls = "n = 1000\nk = 7\n\
                     table c\n| id | k |\n| - | - |\n| 1 | 1 |\n| 2 | 2 |\n| 3 | 3 |\n\
                     table o\n| customer | n |\n| - | - |\n| 1 | 5 |\n| 3 | 6 |\n\
                     table x\n| m | hits = ROWS(c where id >= m) |\n| - | - |\n| 2 | |\n\
                     fn big(tab, n) = ROWS(tab where id > n)\n\
                     fn rowfn(m) = c where id > m\n";
        assert_eq!(
            in_any_order(
                decls,
                &[
                    // `id`: the outer row; `n`: the tested row's own column.
                    "(c where ROWS(o where customer == id and n > 5) > 0).id",
                    // `k`: the tested row (c) before the top-level `k`.
                    "(c where k > 1).id",
                    // `m`: the current row of the computed column.
                    "x.hits",
                    // `n`, `m`: parameters before top-level names.
                    "[big(c, 1), ROWS(rowfn(2))]",
                ]
            ),
            ["[3]", "[2, 3]", "[2]", "[2, 1]"]
        );
    }

    #[test]
    fn at_name_is_the_nearest_enclosing_row_with_that_column() {
        let decls = "table o\n\
                     | customer | amount | total = SUM((o where customer == @customer).amount) |\n\
                     | - | - | - |\n| a | 1 | |\n| a | 2 | |\n| b | 4 | |\n\
                     table c\n| customer | min |\n| - | - |\n| a | 2 |\n| b | 5 |\n\
                     big = (c where ROWS(o where customer == @customer and amount >= @min) > 0).customer\n\
                     none = c where ROWS(o where amount > @nosuch) > 0\n";
        assert_eq!(
            in_any_order(decls, &["o.total", "big", "none"]),
            [
                "[3, 3, 4]",
                "[\"a\"]",
                "!unknown-name: row 1: no enclosing row has a column `nosuch` @ 12:37"
            ]
        );
    }

    #[test]
    fn showing_each_cell_of_a_table_holding_itself_reads_it_once() {
        let n = 300;
        let mut decls = "table t\n| a | c = t |\n| - | - |\n".to_string();
        decls.push_str(&"| 1 | |\n".repeat(n));
        let lines: Vec<SrcLine> = decls
            .lines()
            .enumerate()
            .map(|(no, l)| SrcLine::new(no, l))
            .collect();
        let doc = parse_doc(&lines);
        let ev = Evaluator::new(&doc);
        for r in 0..n {
            for c in 0..2 {
                ev.cell(0, r, c);
            }
        }
        // Showing a table needs none of its cells (review S4).
        let read = ev.cells_loaded.get();
        assert!(read < 10 * n as u64, "{read} cells read");
    }

    #[test]
    fn rows_of_other_tables_inside_cells_show_in_full() {
        let decls = "table s\n| k |\n| - |\n| 5 |\n\
                     table t\n| a | r = FIRST(s) | l = [s] |\n| - | - | - |\n| 1 | | |\n| 2 | | |\n";
        let got = results_in_small_stack(
            decls.into(),
            [
                "t[1]",
                "TEXTJOIN(\",\", true, t)",
                "LEN(t[1] & \"\")",
                "t.r",
            ]
            .map(String::from)
            .to_vec(),
        );
        assert_eq!(
            got,
            [
                "row (a: 1, r: row (k: 5), l: [table (1 row)])",
                "\"1,row (k: 5),[table (1 row)],2,row (k: 5),[table (1 row)]\"",
                "45",
                "[row (k: 5), row (k: 5)]",
            ]
        );
        let lines: Vec<SrcLine> = decls
            .lines()
            .enumerate()
            .map(|(no, l)| SrcLine::new(no, l))
            .collect();
        let doc = parse_doc(&lines);
        let ev = Evaluator::new(&doc);
        let json = ev.json(&ev.table(1));
        assert_eq!(json["rows"][0][1]["values"][0]["display"], "5", "{json}");
        assert_eq!(json["rows"][0][2]["items"][0]["rows"][0][0]["display"], "5");
    }

    #[test]
    fn rows_and_tables_inside_cells_show_short() {
        let decls = "table t\n| a | r = t[1] | l = [t[2]] |\n| - | - | - |\n| 1 | | |\n| 2 | | |\n";
        let got = results_in_small_stack(
            decls.into(),
            ["t[2]", "[t[1]]", "CONCAT((t select r, l))", "t.r"]
                .map(String::from)
                .to_vec(),
        );
        assert_eq!(
            got,
            [
                "row (a: 2, r: row (…), l: [row (…)])",
                "[row (a: 1, r: row (…), l: [row (…)])]",
                "\"row (…)[row (…)]row (…)[row (…)]\"",
                "[row (a: 1, r: row (…), l: [row (…)]), row (a: 1, r: row (…), l: [row (…)])]",
            ]
        );
    }

    #[test]
    fn dollar_and_at_names_that_miss_say_what_is_there() {
        let decls = "table s\n| v | total |\n| - | - |\n| 1 | 2 |\n\
                     c = ROWS(s where $v > 0)\nd = ROWS(s where ROWS(s where v > @totl) > 0)\n\
                     fn f(p) = ROWS(s where v > $p)\ne = f(1)\n";
        let lines: Vec<SrcLine> = decls
            .lines()
            .enumerate()
            .map(|(no, l)| SrcLine::new(no, l))
            .collect();
        let doc = parse_doc(&lines);
        let ev = Evaluator::new(&doc);
        let err = |i| match ev.value(i) {
            Value::Error(e) => (e.msg.clone(), e.hint.clone().unwrap_or_default()),
            v => panic!("{v:?}"),
        };
        assert_eq!(
            err(0),
            (
                "row 1: no top-level name `v`".into(),
                "`v` is a column here: write `v`, without `$`".into()
            )
        );
        assert_eq!(
            err(1),
            (
                "row 1: no enclosing row has a column `totl`".into(),
                "did you mean `@total`?".into()
            )
        );
        assert_eq!(
            err(2),
            (
                "row 1: no top-level name `p`".into(),
                "`p` is a parameter here: write `p`, without `$`".into()
            )
        );
    }

    #[test]
    fn a_cell_reference_beyond_any_row_number_is_past_the_sheet() {
        let decls = "grid g\n  A1: = B99999999999999999999999 + 1\n".to_string();
        let got = results_in_small_stack(decls, vec!["g.A1".into()]);
        assert_eq!(
            got,
            ["!parse: `B99999999999999999999999` is past row 1,048,576 @ 1:8"]
        );
    }

    #[test]
    fn a_missing_column_of_a_row_suggests_the_closest() {
        let decls = "table t\n| name | seats |\n| - | - |\n| a | 1 |\n\
                     x = LAST(t).nme\ny = FIRST(t).seat\nz = FIRST(t).qqqq\n";
        let got = results_in_small_stack(decls.into(), vec!["[x, y, z]".into()]);
        assert_eq!(got, ["[!ref, !ref, !ref]"]);
        let doc = parse_doc(
            &decls
                .lines()
                .enumerate()
                .map(|(no, l)| SrcLine::new(no, l))
                .collect::<Vec<_>>(),
        );
        let ev = Evaluator::new(&doc);
        let hint = |i| match ev.value(i) {
            Value::Error(e) => (e.msg.clone(), e.hint.clone()),
            v => panic!("{v:?}"),
        };
        assert_eq!(
            hint(0),
            (
                "no column `nme`".into(),
                Some("did you mean `name`?".into())
            )
        );
        assert_eq!(
            hint(1),
            (
                "no column `seat`".into(),
                Some("did you mean `seats`?".into())
            )
        );
        assert_eq!(
            hint(2),
            ("no column `qqqq`; columns are name, seats".into(), None)
        );
    }

    #[test]
    fn a_failing_nested_predicate_names_its_row_once() {
        let decls = "a = c where ROWS(o where customer == idd) > 0\n\
                     table c\n| id |\n| - |\n| 1 |\n\
                     table o\n| customer |\n| - |\n| 1 |\n";
        let got = results_in_small_stack(decls.into(), vec!["a".into()]);
        assert_eq!(got, ["!unknown-name: row 1: unknown name `idd` @ 0:37"]);
    }

    #[test]
    fn whatever_reads_an_unknown_name_is_that_error() {
        let decls =
            "y = IFERROR(nosuch, 0)\nz = ISERROR(y)\nfn f(x) = IFERROR(x, 1)\nw = f(nosuch)\n\
                     table t\n| a |\n| - |\n| 1 |\nv = t where nosuch > 1\n";
        let unknown = |col| format!("!unknown-name: unknown name `nosuch` @ {col}");
        assert_eq!(
            in_any_order(decls, &["y", "z", "w", "v"]),
            [
                unknown("0:12"),
                unknown("0:12"),
                unknown("3:6"),
                // A failing row condition still names its row.
                "!unknown-name: row 1: unknown name `nosuch` @ 8:12".to_string()
            ]
        );
    }

    #[test]
    fn a_static_missing_column_wins_where_it_is_read() {
        let decls = "table items\n| name | qty |\n| - | - |\n| x | 1 |\n\
                     a = IF(false, SUM(items.qtty), 1)\n\
                     b = IFERROR(SUM(items.qtty), 0)\n\
                     c = IFERROR(ROWS(items sort by qtty), 0)\n\
                     d = ISERROR((items where qty > 0 select qtty))\n\
                     e = b + 1\n\
                     fn f(t) = IFERROR(SUM(t.qtty), 0)\n\
                     g = f(items)\n";
        let names = ["a", "b", "c", "d", "e", "g"].map(String::from).to_vec();
        let got = results_in_small_stack(decls.into(), names);
        let qtty = "!ref: no column `qtty` in `items`";
        assert_eq!(got[0], "1");
        for k in [1, 2, 4] {
            assert!(got[k].starts_with(qtty), "{k}: {}", got[k]);
        }
        assert!(got[3].starts_with("!ref: no column `qtty`"), "{}", got[3]);
        // Found only when evaluating (a parameter): catchable.
        assert_eq!(got[5], "0");
        // A command-line expression reads it the same way.
        let got = results_in_small_stack(decls.into(), vec!["IFERROR(items.qtty, 0)".into()]);
        assert!(got[0].starts_with(qtty), "{}", got[0]);
    }

    #[test]
    fn a_static_missing_column_reads_the_same_inside_a_condition() {
        let decls = "table items\n| name | qty |\n| - | - |\n| x | 1 |\n| y | 2 |\n\
                     s = items where qty > 1 and items.qtty > 0\n";
        let got = results_in_small_stack(decls.into(), vec!["s".into()]);
        assert!(
            got[0].starts_with("!ref: no column `qtty` in `items`"),
            "{}",
            got[0]
        );
    }

    #[test]
    fn refused_and_unknown_functions_are_unknown_names_nothing_can_catch() {
        let decls = "x = IFERROR(TODAY(), 0)\ny = ISERROR(RAND())\nz = IFERROR(FOO(1), 0)\n";
        let got = in_any_order(decls, &["x", "y", "z"]);
        for (shown, start) in got.iter().zip([
            "!unknown-name: TODAY() is not available",
            "!unknown-name: RAND() is not available",
            "!unknown-name: unknown function `FOO`",
        ]) {
            assert!(shown.starts_with(start), "{shown}");
        }
    }

    #[test]
    fn an_unknown_function_is_named_as_written_when_evaluated() {
        let got = in_any_order("z = IFERROR(foo(1), 0)\n", &["z"]);
        assert!(
            got[0].starts_with("!unknown-name: unknown function `foo`"),
            "{got:?}"
        );
    }

    #[test]
    fn a_cycle_path_starts_at_its_first_member_in_file_order() {
        let decls = "c = a\nb = c + 1\na = b * 2\n";
        let cycle = "!cycle: circular dependency: c → a → b → c @ 0:4";
        assert_eq!(in_any_order(decls, &["a", "b", "c"]), [cycle; 3]);
        // A long one shows its start.
        let mut decls = "v0 = v199 + 1\n".to_string();
        for i in 1..200 {
            decls.push_str(&format!("v{i} = v{} + 1\n", i - 1));
        }
        let shown = results_in_small_stack(decls, vec!["v57".into()]).remove(0);
        assert_eq!(
            shown,
            "!cycle: circular dependency: v0 → v199 → v198 → v197 → v196 → v195 → v194 \
             → v193 → v192 → v191 → … (190 more) → v0 @ 0:5"
        );
    }

    #[test]
    fn cells_of_a_computed_column_are_cycles_on_their_own() {
        let decls = "table t\n| k | a = IFERROR(t[3 - row()].a + row(), 0) | c = c + 1 | d = k |\n\
                     | - | - | - | - |\n| 1 | | | |\n| 2 | | | |\n";
        assert_eq!(
            in_any_order(decls, &["t[1].a", "t[2].a", "t[2].c", "t.d"]),
            [
                "!cycle: circular dependency: t[1].a → t[2].a → t[1].a @ 1:10",
                "!cycle: circular dependency: t[1].a → t[2].a → t[1].a @ 1:10",
                "!cycle: circular dependency: t[2].c → t[2].c @ 1:51",
                "[1, 2]",
            ]
        );
    }

    #[test]
    fn a_table_operator_reads_only_the_rows_and_columns_it_uses() {
        let decls = "table s\n| v | bigger = ROWS(s where v > 1) |\n| - | - |\n| 1 | |\n| 2 | |\n\
                     y = ROWS(s)\nz = (s where v > 1).v\n";
        assert_eq!(
            in_any_order(decls, &["s.bigger", "s[1].bigger", "y", "z"]),
            ["[1, 1]", "1", "2", "[2]"]
        );
    }

    #[test]
    fn sort_index_select_limit_and_first_read_only_the_columns_they_use() {
        let decls = "table t\n\
                     | a | top = (t sort by a desc)[1].a | n = ROWS(t select a limit 1) | f = FIRST(t).a |\n\
                     | - | - | - | - |\n| 1 | | | |\n| 2 | | | |\n";
        assert_eq!(
            in_any_order(decls, &["t.top", "t[2].n", "t.f", "t[1].top"]),
            ["[2, 2]", "1", "[1, 1]", "2"]
        );
    }

    #[test]
    fn what_shows_or_computes_with_a_table_or_row_reads_its_cells() {
        let decls = "table t\n| a | b = a * 10 |\n| - | - |\n| 1 | |\n| 2 | |\n";
        let got = results_in_small_stack(
            decls.into(),
            [
                "SUM(t where a > 1)",
                "\"x \" & FIRST(t)",
                "[t[2], [t[1]]]",
                "COUNT(t select b)",
                "(t sort by b desc).b",
            ]
            .map(String::from)
            .to_vec(),
        );
        assert_eq!(
            got,
            [
                "22",
                "\"x row (a: 1, b: 10)\"",
                "[row (a: 2, b: 20), [row (a: 1, b: 10)]]",
                "2",
                "[20, 10]"
            ]
        );
    }

    #[test]
    fn chains_of_table_operators_members_indexes_and_calls_evaluate_on_a_small_stack() {
        let n = 50_000;
        let chain = |op: &str| op.repeat(n);
        let sum = format!("1{}", chain(" + 1"));
        let decls = format!(
            "table t\n| a |\n| - |\n| 1 |\n| 2 |\n\
             r = t[1]\nl = [1, 2]\nfn f(p) = p\nfn g(p) = p{}\n",
            chain(" + p")
        );
        for (src, shown) in [
            (format!("ROWS(t{})", chain(" where a > 0")), "2"),
            (format!("ROWS(t{})", chain(" sort by a")), "2"),
            (format!("ROWS(t{})", chain(" select a")), "2"),
            (format!("ROWS(t{})", chain(" limit 5")), "2"),
            (format!("r{}", chain(".a")), "!type"),
            (format!("l{}", chain("[1]")), "!type"),
            (format!("[{}1][1]", chain("1, ")), "1"),
            (format!("f({sum})"), "50,001"),
            ("g(1)".to_string(), "50,001"),
            (format!("{sum} == 1"), "false"),
            (format!("({}1 km) to m", chain("1 km + ")), "50,001,000 m"),
            (format!("{sum} ?? 0"), "50,001"),
        ] {
            assert_eq!(
                eval_in_small_stack(decls.clone(), src.clone()),
                shown,
                "{}",
                &src[..30]
            );
        }
    }

    /// Values doubling a text: `t{k}` holds `10 × 2^k` characters.
    fn doubling_texts(levels: usize) -> String {
        let mut decls = "t0 = \"aaaaaaaaaa\"\n".to_string();
        for i in 1..=levels {
            decls.push_str(&format!("t{i} = t{} & t{}\n", i - 1, i - 1));
        }
        decls
    }

    #[test]
    fn text_longer_than_ten_million_characters_is_a_limit_error() {
        let got = results_in_small_stack(
            doubling_texts(20),
            vec!["LEN(t19)".into(), "LEN(t20)".into()],
        );
        assert_eq!(got[0], "5,242,880");
        assert!(
            got[1].starts_with("!limit: text longer than 10,000,000 characters"),
            "{}",
            got[1]
        );
    }

    #[test]
    fn text_made_from_a_value_whose_display_is_too_long_is_a_limit_error() {
        let mut decls = "v0 = 1\n".to_string();
        for i in 1..=40 {
            decls.push_str(&format!("v{i} = [v{}, v{}]\n", i - 1, i - 1));
        }
        let got = results_in_small_stack(
            decls,
            vec![
                "LEN(v3 & \"\")".into(),
                "LEN(v40 & \"\")".into(),
                "LEN(CONCAT(v40))".into(),
                "XLOOKUP(v40, [1], [1])".into(),
            ],
        );
        assert_eq!(got[0], "36");
        for g in &got[1..3] {
            assert!(g.starts_with("!limit: text longer than"), "{g}");
        }
        // Messages show a long value cut short.
        assert!(got[3].starts_with("!not-found: [[[[["), "{}", &got[3][..50]);
        assert!(got[3].len() < 1100, "{}", got[3].len());
    }

    #[test]
    fn built_ins_that_make_text_longer_than_ten_million_characters_give_a_limit_error() {
        let mut decls = doubling_texts(19);
        decls.push_str("s0 = \"ßßßßßßßßßß\"\n");
        for i in 1..=19 {
            decls.push_str(&format!("s{i} = s{} & s{}\n", i - 1, i - 1));
        }
        let srcs = [
            "LEN(CONCAT(t19, t19))",
            "LEN(CONCAT([t19, t19]))",
            "LEN(TEXTJOIN(\"\", true, t19, t19))",
            "LEN(TEXTJOIN(t19, true, \"a\", \"b\", \"c\"))",
            "LEN(SUBSTITUTE(t19, \"a\", \"aa\"))",
            "LEN(UPPER(s19))",
            "LEN(SUBSTITUTE(t19, \"a\", t19, 1))",
        ];
        let got = results_in_small_stack(decls, srcs.iter().map(|s| s.to_string()).collect());
        for (src, g) in srcs.iter().zip(&got) {
            assert!(g.starts_with("!limit: text longer than"), "{src}: {g}");
        }
    }

    #[test]
    fn a_data_cell_with_text_longer_than_ten_million_characters_is_a_limit_error() {
        let long = "a".repeat(10_000_001);
        let decls = format!(
            "table t\n| a |\n| - |\n| {long} |\n| \"{long}\" |\n| ok |\ngrid g\n  A1: {long}\n"
        );
        let got = results_in_small_stack(
            decls,
            vec![
                "t[1].a".into(),
                "t[2].a".into(),
                "t[3].a".into(),
                "g.A1".into(),
            ],
        );
        for g in [&got[0], &got[1], &got[3]] {
            assert!(g.starts_with("!limit: text longer than"), "{}", &g[..50]);
        }
        assert_eq!(got[2], "\"ok\"");
    }

    #[test]
    fn a_table_of_more_than_ten_million_rows_is_a_limit_error() {
        assert_eq!(crate::doc::MAX_ROWS, 10_000_000);
        let text = "table t\n| a | b = a * 2 |\n| - | - |\n| 1 | |\n| 2 | |\n| 3 | |\n\
                    table u\n| a |\n| - |\n| 1 |\n| 2 |\n\
                    x = SUM(t.a)\ny = ROWS(t)\nz = IFERROR(t[1].a, 0)\nw = SUM(u.a)\n";
        let lines: Vec<SrcLine> = text
            .lines()
            .enumerate()
            .map(|(no, t)| SrcLine::new(no, t))
            .collect();
        let doc = crate::doc::parse_doc_with_max_rows(&lines, 2);
        let limits: Vec<_> = doc.diags.iter().filter(|d| d.code == "limit").collect();
        assert_eq!(limits.len(), 1, "{:?}", doc.diags);
        assert_eq!(
            (limits[0].line, limits[0].msg.as_str()),
            (5, "table `t` has more than 2 rows")
        );
        let ev = Evaluator::new(&doc);
        let shown = |name: &str| crate::value::display(&ev.value_by_name(name).unwrap(), &ev.reg);
        assert_eq!(shown("x"), "!limit");
        assert_eq!(shown("y"), "!limit");
        assert_eq!(shown("z"), "0");
        assert_eq!(shown("t"), "!limit");
        assert_eq!(shown("w"), "3");
    }

    /// Whether evaluating `srcs` in `decls`, in order, runs out of `steps`
    /// evaluation steps.
    fn runs_out_of_steps(decls: &str, srcs: &[&str], steps: u64) -> bool {
        let (decls, srcs): (String, Vec<String>) =
            (decls.into(), srcs.iter().map(|s| s.to_string()).collect());
        std::thread::spawn(move || {
            let lines: Vec<SrcLine> = decls
                .lines()
                .enumerate()
                .map(|(no, text)| SrcLine::new(no, text))
                .collect();
            let doc = parse_doc(&lines);
            let ev = Evaluator::new(&doc);
            crate::limits::set(crate::limits::Limits {
                steps,
                ..Default::default()
            });
            for src in srcs {
                let e = parse_expression(&src, &ev.reg).unwrap();
                ev.eval(&e, Ctx::top(0));
            }
            crate::limits::exceeded().is_some()
        })
        .join()
        .unwrap()
    }

    #[test]
    fn aggregates_count_a_step_per_value() {
        let decls = format!("l = [{}1]\n", "1, ".repeat(999));
        let sums = ["SUM(l)"; 10].join(" + ");
        assert!(!runs_out_of_steps(&decls, &["l"], 3_000));
        assert!(runs_out_of_steps(&decls, &[&sums], 3_000));
        assert!(!runs_out_of_steps(&decls, &[&sums], 20_000));
    }

    #[test]
    fn xlookup_lists_of_different_lengths_fail_before_any_item_is_read() {
        let list = |n: usize| format!("[{}]", vec!["1"; n].join(", "));
        let decls = format!(
            "L = {}\nM = {}\nN = {}\n",
            list(50_000),
            list(49_999),
            list(50_000)
        );
        // Building two lists fits the budget; comparing every key doesn't.
        let budget = 140_000;
        assert!(!runs_out_of_steps(&decls, &["L", "N"], budget));
        assert!(runs_out_of_steps(&decls, &["XLOOKUP(2, L, N)"], budget));
        assert!(!runs_out_of_steps(&decls, &["XLOOKUP(1, L, M)"], budget));
    }

    #[test]
    fn an_xlookup_counts_the_keys_it_compares_not_its_lists() {
        let list = (1..=50_000).map(|k| k.to_string()).collect::<Vec<_>>();
        let decls = format!("L = [{}]\nN = L\n", list.join(", "));
        // Building the list fits the budget, and so does finding its first
        // key; comparing all 50,000 keys doesn't.
        let budget = 80_000;
        assert!(!runs_out_of_steps(&decls, &["L", "N"], budget));
        assert!(!runs_out_of_steps(&decls, &["XLOOKUP(1, L, N)"], budget));
        assert!(runs_out_of_steps(&decls, &["XLOOKUP(50000, L, N)"], budget));
        assert!(runs_out_of_steps(&decls, &["XLOOKUP(0, L, N)"], budget));
    }

    #[test]
    fn an_xlookup_counts_a_step_per_text_key_and_per_100_bytes_of_it() {
        // Ten keys of 10,000 bytes: 101 steps each, ten times over.
        let long = format!(
            "big = \"{}\"\nL = [{}, \"x\"]\nV = [{}]\n",
            "a".repeat(10_000),
            ["big"; 10].join(", "),
            ["1"; 11].join(", ")
        );
        let finds = ["XLOOKUP(\"x\", L, V)"; 10].join(" + ");
        assert!(!runs_out_of_steps(&long, &["L", "V"], 3_000));
        assert!(runs_out_of_steps(&long, &[&finds], 3_000));
        assert!(!runs_out_of_steps(&long, &[&finds], 20_000));
        // 50,000 short keys: a step each.
        let keys = (1..=50_000).map(|k| format!("\"k{k}\""));
        let short = format!("L = [{}]\nN = L\n", keys.collect::<Vec<_>>().join(", "));
        let budget = 80_000;
        assert!(!runs_out_of_steps(&short, &["L", "N"], budget));
        assert!(runs_out_of_steps(
            &short,
            &["XLOOKUP(\"none\", L, N)"],
            budget
        ));
    }

    #[test]
    fn an_xlookup_counts_the_text_it_returns_once() {
        // A value of 10,000 bytes found 20 times: about 100 steps for each
        // return and as many for LEN reading it, 4,204 in all.
        let decls = format!("big = \"{}\"\nL = [\"x\"]\nV = [big]\n", "a".repeat(10_000));
        let finds = ["LEN(XLOOKUP(\"x\", L, V))"; 20].join(" + ");
        assert!(runs_out_of_steps(&decls, &[&finds], 4_000));
        assert!(!runs_out_of_steps(&decls, &[&finds], 5_000));
    }

    #[test]
    fn text_given_to_a_built_in_counts_a_step_per_100_bytes() {
        let decls = format!("big = \"{}\"\n", "a".repeat(100_000));
        let lens = ["LEN(big)"; 10].join(" + ");
        assert!(!runs_out_of_steps(&decls, &["big"], 3_000));
        assert!(runs_out_of_steps(&decls, &[&lens], 3_000));
        assert!(!runs_out_of_steps(&decls, &[&lens], 20_000));
    }

    #[test]
    fn text_in_a_list_given_to_a_built_in_counts_a_step_per_100_bytes() {
        // 10 texts of 10,000 bytes in a list: 1,000 steps each time.
        let decls = format!(
            "big = \"{}\"\nL = [{}]\n",
            "a".repeat(10_000),
            ["big"; 10].join(", ")
        );
        let counts = vec!["COUNTA(L)"; 10];
        assert!(runs_out_of_steps(&decls, &counts, 3_000));
        assert!(!runs_out_of_steps(&decls, &counts, 20_000));
    }

    #[test]
    fn text_a_built_in_makes_counts_a_step_per_100_bytes() {
        // 1,000 characters each made 100: 100,000 bytes.
        let decls = format!(
            "s = \"{}\"\nr = \"{}\"\n",
            "a".repeat(1_000),
            "b".repeat(100)
        );
        let made = vec!["SUBSTITUTE(s, \"a\", r)"; 10];
        assert!(runs_out_of_steps(&decls, &made, 3_000));
        assert!(!runs_out_of_steps(&decls, &made, 20_000));
    }

    #[test]
    fn a_chain_of_operators_needs_little_work_stack() {
        let n = 100_000;
        let chain = |op: &str, last: &str| format!("{}{last}", op.repeat(n));
        for (src, shown) in [
            (chain("1 + ", "1"), "100,001"),
            (chain("2 * 1 - ", "1"), "-199,997"),
            (chain("true and ", "true"), "true"),
            (chain("false or ", "true"), "true"),
            (chain("blank ?? ", "3"), "3"),
            (chain("\"\" & ", "\"x\""), "\"x\""),
            (format!("1 / 0{}", chain(" + 1", "")), "!div-zero"),
        ] {
            let doc = parse_doc(&[]);
            let ev = Evaluator::new(&doc);
            let e = parse_expression(&src, &ev.reg).unwrap();
            let v = ev.eval(&e, Ctx::top(0));
            assert_eq!(crate::value::display(&v, &ev.reg), shown, "{}", &src[..20]);
            let most = ev.most_tasks.get();
            assert!(most < 100, "{}: {most} tasks", &src[..20]);
        }
    }

    /// A table `t` of `n` rows with a column `value` and the computed
    /// columns `cols` (`name = formula`).
    fn table_of(n: usize, cols: &[&str]) -> String {
        let mut s = format!("table t\n| value | {} |\n| - |", cols.join(" | "));
        s.push_str(&" - |".repeat(cols.len()));
        s.push('\n');
        for i in 0..n {
            s.push_str(&format!("| {} |{}\n", i % 7 + 1, " |".repeat(cols.len())));
        }
        s
    }

    #[test]
    fn what_a_computed_column_computes_the_same_in_every_row_is_computed_once() {
        let decls = table_of(2_000, &["share = value / SUM(t.value)"]);
        // Once per row, `SUM` alone would take 2,000 × 2,000 steps.
        assert!(!runs_out_of_steps(&decls, &["t.share"], 100_000));
        let got = results_in_small_stack(
            table_of(3, &["share = value / SUM(t.value)", "k = SUM(t.value) * 2"]),
            vec!["t.share".into(), "t.k".into()],
        );
        assert_eq!(got, ["[0.166667, 0.333333, 0.5]", "[12, 12, 12]"]);
    }

    #[test]
    fn a_part_of_a_computed_column_that_reads_a_cycle_is_that_cycle_in_every_row() {
        let decls = format!(
            "p = q + 1\nq = p + 1\n{}",
            table_of(3, &["c = IFERROR(p, 0) + value", "d = IFERROR(nosuch, 0)"])
        );
        let names = ["t[1].c", "t[3].c", "t[3].d", "t[1].d"];
        for got in in_any_order(&decls, &names) {
            assert!(
                got.starts_with("!cycle") || got.starts_with("!unknown-name"),
                "{got}"
            );
        }
    }

    #[test]
    fn suggesting_a_name_looks_only_at_names_of_a_close_length_and_counts_the_work() {
        let n = 4_000;
        let decls = |unknown: &str| -> String {
            (0..n).map(|i| format!("x{i} = {unknown}{i}\n")).collect()
        };
        let all: Vec<String> = (0..n).map(|i| format!("x{i}")).collect();
        let all: Vec<&str> = all.iter().map(String::as_str).collect();
        // `nosuchN` is too long to be a typo of any `xN`: nothing to compare.
        assert!(!runs_out_of_steps(&decls("nosuch"), &all, 100_000));
        // `yN` could be one of any `xN` of its length: that work counts.
        assert!(runs_out_of_steps(&decls("y"), &all, 100_000));
        let got = results_in_small_stack(decls("y"), vec!["x12".into()]);
        assert!(
            got[0].starts_with("!unknown-name: unknown name `y12`"),
            "{}",
            got[0]
        );
    }

    /// Each of `srcs` evaluated in a document holding `decls`.
    fn shown(decls: &str, srcs: &[&str]) -> Vec<String> {
        results_in_small_stack(decls.into(), srcs.iter().map(|s| s.to_string()).collect())
    }

    #[test]
    fn a_cell_written_with_a_unit_converts_into_the_column_and_is_not_scaled_again() {
        let decls = "unit dozen = 12
table t
| qty: dozen | spread: bp | r: % |
\
                     | - | - | - |\n| 2 dozen | 25 bp | 25 bp |\n| 2 | 25 | 25 |\n";
        assert_eq!(
            shown(decls, &["t[1].qty", "t[1].spread", "t[1].r"]),
            ["24", "0.0025", "0.25%"]
        );
        // Bare numbers take the column's unit.
        assert_eq!(
            shown(decls, &["t[2].qty", "t[2].spread", "t[2].r"]),
            ["24", "0.0025", "25%"]
        );
    }

    #[test]
    fn a_percent_per_period_column_takes_a_percent_as_written() {
        let decls = "table t\n| churn: %/month |\n| - |\n| 4% |\n| 5 EUR |\n| 4 |\n";
        assert_eq!(
            shown(decls, &["t[1].churn", "t[2].churn", "t[3].churn"]),
            [
                "4%/month",
                "!type: column `churn` holds %/month values, found EUR @ 4:2",
                "4%/month"
            ]
        );
    }

    #[test]
    fn a_text_column_holds_its_cells_as_written() {
        let decls =
            "table t\n| zip: text |\n| - |\n| 02134 |\n| true |\n|  |\n| \"\" |\n| 1,000 USD |\n";
        assert_eq!(
            shown(
                decls,
                &["t[1].zip", "t[2].zip", "t[3].zip", "t[4].zip", "t[5].zip"]
            ),
            ["\"02134\"", "\"true\"", "blank", "\"\"", "\"1,000 USD\""]
        );
    }

    #[test]
    fn a_per_mille_column_scales_bare_numbers_by_a_thousandth() {
        let decls = "table t\n| pm: ‰ |\n| - |\n| 5 |\n| 0.5% |\n";
        assert_eq!(
            shown(decls, &["t[1].pm", "t[1].pm == 0.005", "t[2].pm"]),
            ["5‰", "true", "5‰"]
        );
    }

    #[test]
    fn a_bracket_naming_a_column_is_a_condition_otherwise_an_index() {
        let decls = "table t\n| plan | since: date |\n| - | - |\n| a | 2026-01-01 |\n\
                     | b | 2026-02-01 |\n| c | |\nn = 2\nflag = true\n";
        assert_eq!(
            shown(
                decls,
                &["t[ISBLANK(since)].plan", "t[n].plan", "t[ROWS(t) - 1].plan"]
            ),
            ["\"c\"", "\"b\"", "\"b\""]
        );
        let got = shown(decls, &["t[flag]", "t[plan]", "t[n > 1]"]);
        assert!(got[0].starts_with("!type: a row index must be a whole number, found bool"));
        assert!(
            got[1].starts_with("!type: the row condition must be true or false, found text"),
            "{got:?}"
        );
        assert!(got[2].starts_with("!type: a row index must be a whole number, found bool"));
    }

    #[test]
    fn a_nested_row_index_is_part_of_the_outer_bracket() {
        let decls = "table t\n| k | name |\n| - | - |\n| 1 | a |\n| 2 | b |\n\
                     table u\n| x |\n| - |\n| 10 |\n| 20 |\n";
        assert_eq!(
            shown(
                decls,
                &["t[u[k].x == 20].name", "t[u[2].x == 20 and k == 2].name"]
            ),
            ["\"b\"", "\"b\""]
        );
    }

    #[test]
    fn whole_column_and_row_ranges_end_at_the_last_declared_cell() {
        let decls = "grid g\n  A1: 1\n  A2: 2\n  B1: 3\n  C1: = SUM(A:A)\n  C2: = SUM(1:1)\n";
        assert_eq!(
            shown(decls, &["g.C1", "g.C2", "SUM(g.A:A)"]),
            ["3", "7", "3"]
        );
    }

    #[test]
    fn whole_columns_and_rows_of_an_empty_grid_hold_no_cell() {
        let decls = "grid g\n\ngrid h\n  A1: = SUM(B:B) + SUM(2:2)\n";
        assert_eq!(
            shown(decls, &["g.A:B", "h.A1", "h.A:A"]),
            ["[]", "0", "[0]"]
        );
    }

    #[test]
    fn a_range_too_large_to_build_is_the_error_of_whatever_reads_it() {
        let decls = "grid g\n  A1: 1\n  A2: 2\n  A1000001: 3\n";
        let got = shown(
            decls,
            &[
                "COUNTA(g.A:A)",
                "COUNT(g.A:A)",
                "COUNTBLANK(g.A:A)",
                "ISERROR(g.A:A)",
                "IFERROR(g.A:A, 0)",
            ],
        );
        assert!(
            got.iter().all(|v| v.starts_with("!limit: range too large")),
            "{got:?}"
        );
    }
}
