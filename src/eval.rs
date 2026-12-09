//! Lazy, memoised evaluation over the dependency graph (§6.6).

use crate::ast::{BinOp, Expr, Node, NodeId, Span};
use crate::doc::{CellContent, ColSpec, Doc, Source};
use crate::ops;
use crate::parser::ParseError;
use crate::units::Registry;
use crate::util::{cell_name, closest, is_cell_ref, parse_cell_ref};
use crate::value::{to_text, RowVal, TableVal, Value, VxError};
use std::cell::{Cell as StdCell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

pub const MAX_STEPS: u64 = 10_000_000;

/// Something evaluated once and memoised: a value, a table cell, a grid
/// cell, a whole table or a column.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Key {
    Val(usize),
    Cell(usize, usize, usize),
    GCell(usize, usize, usize),
    Table(usize),
    Col(usize, usize),
}

#[derive(Clone, Copy)]
pub struct Ctx<'a> {
    pub src: usize,
    pub locals: Option<&'a Rc<Locals>>,
    /// Declared table and row being computed.
    pub row: Option<(usize, usize)>,
    pub grid: Option<usize>,
    pub excel: bool,
}

impl<'a> Ctx<'a> {
    pub fn top(src: usize) -> Ctx<'static> {
        Ctx {
            src,
            locals: None,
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
    memo: RefCell<HashMap<Key, Slot>>,
    steps: StdCell<u64>,
    warmed: RefCell<HashSet<(usize, usize)>>,
    extra: Vec<Source>,
    pub value_overrides: HashMap<usize, (Result<Expr, ParseError>, usize)>,
    pub cell_overrides: HashMap<(usize, usize, usize), CellContent>,
}

pub fn parse_error_value(e: &ParseError, src: usize) -> Value {
    Value::Error(Rc::new(VxError {
        code: e.code,
        msg: e.msg.clone(),
        hint: e.hint.clone(),
        origin: Some((src, e.span)),
    }))
}

/// Errors that win at the point of reading (§12.2): a value that reads one is
/// that error, whatever it does with it.
fn is_taint(v: &Value) -> bool {
    matches!(v, Value::Error(e) if e.code == "cycle" || e.code == "unknown-name")
}

impl<'d> Evaluator<'d> {
    pub fn new(doc: &'d Doc) -> Evaluator<'d> {
        Evaluator {
            doc,
            reg: doc.reg.clone(),
            memo: RefCell::new(HashMap::new()),
            steps: StdCell::new(0),
            warmed: RefCell::new(HashSet::new()),
            extra: Vec::new(),
            value_overrides: HashMap::new(),
            cell_overrides: HashMap::new(),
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

    pub fn reset(&self) {
        self.memo.borrow_mut().clear();
        self.warmed.borrow_mut().clear();
    }

    fn key_name(&self, k: &Key) -> String {
        match k {
            Key::Val(i) => self.doc.values[*i].name.clone(),
            Key::Cell(t, r, c) => {
                let t = &self.doc.tables[*t];
                format!("{}[{}].{}", t.name, r + 1, t.cols[*c].name)
            }
            Key::GCell(g, r, c) => format!("{}.{}", self.doc.grids[*g].name, cell_name(*c, *r)),
            Key::Table(t) => self.doc.tables[*t].name.clone(),
            Key::Col(t, c) => format!(
                "{}.{}",
                self.doc.tables[*t].name, self.doc.tables[*t].cols[*c].name
            ),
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
        if let Some(&i) = self.doc.value_idx.get(name) {
            return Some(self.value(i));
        }
        if let Some(&t) = self.doc.table_idx.get(name) {
            return Some(self.table(t));
        }
        None
    }

    fn cell_content(&self, t: usize, r: usize, c: usize) -> &CellContent {
        self.cell_overrides
            .get(&(t, r, c))
            .unwrap_or(&self.doc.tables[t].rows[r][c].content)
    }

    pub fn cell(&self, t: usize, r: usize, c: usize) -> Value {
        self.demand(Key::Cell(t, r, c))
    }

    pub fn column(&self, t: usize, c: usize) -> Value {
        self.demand(Key::Col(t, c))
    }

    pub fn table(&self, t: usize) -> Value {
        self.demand(Key::Table(t))
    }

    pub fn grid_cell(&self, g: usize, row: usize, col: usize) -> Value {
        self.demand(Key::GCell(g, row, col))
    }

    /// The expression a key evaluates and its source, or `None` for keys
    /// built from other keys (tables and columns) and cells that hold no
    /// formula.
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
            Key::Table(_) | Key::Col(..) => None,
        }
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
            Key::Val(_) | Key::Table(_) | Key::Col(..) => None,
            Key::Cell(t, r, c) => Some(match self.cell_content(t, r, c) {
                CellContent::Lit(v) => v.clone(),
                _ => Value::Blank,
            }),
            Key::GCell(g, row, col) => Some(match self.doc.grids[g].cells.get(&(row, col)) {
                Some((_, cell)) => match &cell.content {
                    CellContent::Lit(v) => v.clone(),
                    _ => Value::Blank,
                },
                None => Value::Blank,
            }),
        }
    }

    /// A key's value, evaluated on a new machine if it isn't known yet.
    fn demand(&self, key: Key) -> Value {
        let mut m = Machine::new();
        match self.read(&mut m, key) {
            Read::Now(v) => v,
            Read::Later(k) => {
                self.enter(&mut m, k);
                self.run(m)
            }
            Read::Stop => self.run(m),
        }
    }

    /// Reads `key` for the key being evaluated (the top of `m.active`).
    /// `Later` means the caller must schedule what it does with the value,
    /// then [`Evaluator::enter`] the key; `Stop` means the reader was
    /// aborted (it read a cycle) and the caller must return.
    fn read(&self, m: &mut Machine, key: Key) -> Read {
        if let Some(v) = self.immediate(key) {
            return Read::Now(v);
        }
        // Evaluate a computed column top to bottom the first time a cell of
        // it is read with nothing else being evaluated, so `prev()` chains
        // stay short. Only then: warming rows up while other keys are being
        // evaluated could read them and see a cycle that isn't there.
        if let Key::Cell(t, r, c) = key {
            if r > 0
                && m.active.len() == 1
                && self.doc.tables[t].cols[c].formula.is_some()
                && self.warmed.borrow_mut().insert((t, c))
            {
                for k in 0..r {
                    self.cell(t, k, c);
                }
            }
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
        let many = match key {
            Key::Col(t, c) => Many::Col(t, c),
            Key::Table(t) => Many::Table(t),
            _ => {
                let (Some((Ok(ast), src)), Some(scope)) = (self.key_expr(key), self.key_scope(key))
                else {
                    unreachable!("keys without a formula are immediate")
                };
                m.frames.push(Frame {
                    ast,
                    scope: Scope { src, ..scope },
                });
                let f = (m.frames.len() - 1) as u32;
                m.tasks.push(Task::Eval(f, ast.root()));
                return;
            }
        };
        let n = match many {
            Many::Table(t) => self.doc.tables[t].rows.len() * self.doc.tables[t].cols.len(),
            Many::Col(t, _) => self.doc.tables[t].rows.len(),
            _ => unreachable!("only tables and columns are gathered keys"),
        };
        m.tasks.push(Task::Gather(Box::new(Gather {
            many,
            i: 0,
            n,
            out: Vec::new(),
            at: None,
            waiting: false,
        })));
    }

    /// The scope a key's formula is evaluated in (its source is set apart).
    fn key_scope(&self, key: Key) -> Option<Scope> {
        let scope = Scope {
            src: 0,
            locals: None,
            row: None,
            grid: None,
            excel: false,
        };
        match key {
            Key::Val(_) => Some(scope),
            Key::Cell(t, r, _) => Some(Scope {
                row: Some((t, r)),
                excel: self.doc.tables[t].excel,
                ..scope
            }),
            Key::GCell(g, _, _) => Some(Scope {
                grid: Some(g),
                excel: true,
                ..scope
            }),
            Key::Table(_) | Key::Col(..) => None,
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
                memo.insert(*k, Slot::Done(err.clone()));
            }
            err
        } else {
            let v = settle(self.post_process(key, v), a.taint);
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
        Value::Error(Rc::new(VxError {
            code: "cycle",
            msg: format!("circular dependency: {}", names.join(" → ")),
            hint: None,
            origin,
        }))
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
            (CellContent::Formula(..), Some(ColSpec::Unit(u, false)), Value::Num(n))
                if col.formula.is_none() && n.unit.is_none() && !n.pct && !u.is_none() =>
            {
                crate::doc::apply_spec(v, &col.spec, &self.reg, &col.name)
            }
            _ => v,
        };
        self.apply_col_spec(v, &col.spec)
    }

    /// Runs the machine until its work stack is empty: the root's value.
    fn run<'e>(&'e self, mut m: Machine<'e>) -> Value {
        while let Some(task) = m.tasks.pop() {
            match task {
                Task::Eval(f, id) => self.start(&mut m, f, id),
                Task::Cont(f, id, step) => self.resume(&mut m, f, id, step),
                Task::Locate(f, id) => {
                    let v = m.pop();
                    self.done(&mut m, f, id, v);
                }
                Task::Leave { call } => {
                    m.frames.pop();
                    if call {
                        m.active.last_mut().expect("a caller").fns.pop();
                    }
                }
                Task::Rows(f, id, rows) => self.row_checked(&mut m, f, id, rows),
                Task::Finish => self.finish(&mut m),
                Task::Gather(g) => self.gather(&mut m, g),
            }
        }
        let root = m.active.pop().expect("the root");
        let v = m.pop();
        settle(v, root.taint)
    }

    /// Reads the keys of a column, a table, a row or a range one by one,
    /// then builds the value.
    fn gather<'e>(&'e self, m: &mut Machine<'e>, mut g: Box<Gather>) {
        if g.waiting {
            let v = m.pop();
            self.saw(m, &v);
            g.out.push(v);
            g.i += 1;
            g.waiting = false;
        }
        while g.i < g.n {
            let key = g.key(self.doc, g.i);
            match self.read(m, key) {
                Read::Now(v) => {
                    self.saw(m, &v);
                    g.out.push(v);
                    g.i += 1;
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
        let v = g.build(self.doc);
        match g.at {
            Some((f, id)) => self.done(m, f, id, v),
            None => m.vals.push(v),
        }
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
    /// between currencies (§9.2).
    fn apply_col_spec(&self, v: Value, spec: &Option<ColSpec>) -> Value {
        let Some(spec) = spec else { return v };
        match (spec, &v) {
            (ColSpec::Unit(u, pct), Value::Num(n)) => {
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
                match ops::convert(n, u, *pct || (u.is_none() && n.pct), &self.reg) {
                    Ok(n) => Value::Num(n),
                    Err(e) => e,
                }
            }
            _ => v,
        }
    }

    /// A declared table named `name` that isn't shadowed in this context.
    fn declared_table(&self, name: &str, ctx: Ctx) -> Option<usize> {
        if ctx.locals.map(|l| l.contains_key(name)).unwrap_or(false) {
            return None;
        }
        if let Some((t, _)) = ctx.row {
            if self.doc.tables[t].col(name).is_some() {
                return None;
            }
        }
        self.doc.table_idx.get(name).copied()
    }

    /// What a name means here: a key to read, or a value.
    fn lookup(&self, name: &str, span: Span, ctx: Ctx) -> Result<Key, Value> {
        if let Some(v) = ctx.locals.and_then(|l| l.get(name)) {
            return Err(v.clone());
        }
        if let Some((t, r)) = ctx.row {
            if let Some(c) = self.doc.tables[t].col(name) {
                return Ok(Key::Cell(t, r, c));
            }
        }
        if let Some(g) = ctx.grid {
            if is_cell_ref(name) {
                let (col, row) = parse_cell_ref(name).unwrap();
                return Ok(Key::GCell(g, row, col));
            }
        }
        self.lookup_top(name, span, ctx)
    }

    fn lookup_top(&self, name: &str, span: Span, ctx: Ctx) -> Result<Key, Value> {
        if let Some(&i) = self.doc.value_idx.get(name) {
            return Ok(Key::Val(i));
        }
        if let Some(&t) = self.doc.table_idx.get(name) {
            return Ok(Key::Table(t));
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
                ctx.src,
                span,
            ));
        }
        let mut names: Vec<&String> = self
            .doc
            .value_idx
            .keys()
            .chain(self.doc.table_idx.keys())
            .chain(self.doc.grid_idx.keys())
            .collect();
        let mut cols = Vec::new();
        if let Some((t, _)) = ctx.row {
            cols.extend(self.doc.tables[t].cols.iter().map(|c| &c.name));
        }
        if let Some(l) = ctx.locals {
            cols.extend(l.keys());
        }
        names.extend(cols);
        let sugg = closest(name, names.into_iter());
        let v = if sugg.is_empty() {
            Value::err("unknown-name", format!("unknown name `{name}`"))
        } else {
            Value::err_hint(
                "unknown-name",
                format!("unknown name `{name}`"),
                format!(
                    "did you mean {}?",
                    sugg.iter()
                        .map(|s| format!("`{s}`"))
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
            )
        };
        Err(self.locate(v, ctx.src, span))
    }

    /// Evaluates a whole expression.
    pub fn eval(&self, e: &Expr, ctx: Ctx) -> Value {
        self.eval_at(e, e.root(), ctx)
    }

    /// Evaluates the sub-expression `id` of `ast` with an explicit work stack:
    /// operator chains, short-circuiting functions, user-function calls,
    /// table operators and the values, cells and columns read along the way
    /// never recurse on the Rust stack.
    pub fn eval_at<'e>(&'e self, ast: &'e Expr, id: NodeId, ctx: Ctx) -> Value {
        let mut m = Machine::new();
        m.frames.push(Frame {
            ast,
            scope: Scope::of(ctx),
        });
        m.tasks.push(Task::Eval(0, id));
        self.run(m)
    }

    /// Pushes node `id`'s value, located at the node.
    fn done(&self, m: &mut Machine, f: u32, id: NodeId, v: Value) {
        let frame = &m.frames[f as usize];
        let v = self.locate(v, frame.scope.src, frame.ast[id].span());
        self.saw(m, &v);
        m.vals.push(v);
    }

    /// Starts evaluating node `id`: computes a leaf, or schedules the first
    /// child and the node's continuation.
    fn start<'e>(&'e self, m: &mut Machine<'e>, f: u32, id: NodeId) {
        let s = self.steps.get() + 1;
        self.steps.set(s);
        if s > MAX_STEPS {
            m.vals
                .push(Value::err("limit", "evaluation step limit exceeded"));
            return;
        }
        let ast = m.frames[f as usize].ast;
        let scope = m.frames[f as usize].scope.clone();
        let ctx = scope.ctx();
        let v = match &ast[id] {
            Node::Num(k, _) => {
                let n = ast.num(*k);
                Value::Num(crate::value::Num {
                    v: n.v.clone(),
                    unit: n.unit.clone(),
                    pct: n.pct,
                    exact: true,
                })
            }
            Node::Str(s, _) => Value::Text(s.clone()),
            Node::Bool(b, _) => Value::Bool(*b),
            Node::Date(d, _) => Value::Date(*d),
            Node::Blank(_) => Value::Blank,
            Node::Name(n, span) => match self.lookup(n, span.get(), ctx) {
                Ok(key) => return self.read_at(m, f, id, key),
                Err(v) => v,
            },
            Node::Top(n, span) => match self.lookup_top(n, span.get(), ctx) {
                Ok(key) => return self.read_at(m, f, id, key),
                Err(v) => v,
            },
            Node::List(items, _) => return m.then_all(f, id, 0, items),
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
                // table.col without materialising the whole table.
                if let Some(t) = self.declared_name(ast, *base, ctx) {
                    match self.doc.tables[t].col(name) {
                        Some(c) => return self.read_at(m, f, id, Key::Col(t, c)),
                        None => self.no_column_decl(t, name),
                    }
                } else if let Some((t, idx)) = self.declared_row(ast, *base, ctx) {
                    // table[i].col reads one cell.
                    match self.doc.tables[t].col(name) {
                        Some(_) => return m.then(f, id, 1, idx),
                        None => self.no_column_decl(t, name),
                    }
                } else {
                    return m.then(f, id, 0, *base);
                }
            }
            Node::Index(..) => match self.declared_row(ast, id, ctx) {
                Some((_, idx)) => return m.then(f, id, 1, idx),
                None => {
                    let Node::Index(base, ..) = &ast[id] else {
                        unreachable!()
                    };
                    return m.then(f, id, 0, *base);
                }
            },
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
                            None => return m.then_all(f, id, 0, &args[..3]),
                        },
                        "PREV" => return self.prev(m, f, id, args),
                        _ => None,
                    };
                    match arity {
                        Some(Some(e)) => e,
                        Some(None) => return m.then(f, id, 0, args[0]),
                        // Other built-ins evaluate all their arguments first;
                        // unknown and refused ones none.
                        None if crate::functions::BUILTINS.contains(&upper.as_str()) => {
                            return m.then_all(f, id, 0, args)
                        }
                        None => self.builtin(&upper, Vec::new(), ctx),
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
        let scope = m.frames[f as usize].scope.clone();
        let ctx = scope.ctx();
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
            (Node::To { unit, pct, .. }, _) => match m.pop() {
                Value::Num(n) => match ops::convert(&n, unit, *pct, reg) {
                    Ok(n) => Value::Num(n),
                    Err(e) => e,
                },
                Value::Error(err) => Value::Error(err),
                other => Value::err(
                    "type",
                    format!("cannot convert {} to a unit", other.type_name()),
                ),
            },
            (Node::Bin(op, _, b, _), 0) => {
                // `&` reports either side's error; the others stop at the left.
                if *op == BinOp::Cat || !m.vals.last().is_some_and(Value::is_error) {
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
            (Node::Member(_, name, _), 0) => match m.pop() {
                Value::Grid(g) => match parse_cell_ref(name) {
                    Some((c, r)) => return self.read_at(m, f, id, Key::GCell(g, r, c)),
                    None => Value::err("ref", format!("`{name}` is not a cell reference")),
                },
                base => self.member_of(base, name),
            },
            (Node::Member(base, name, _), _) => {
                let (t, _) = self
                    .declared_row(ast, *base, ctx)
                    .expect("checked when the member started");
                let c = self.doc.tables[t].col(name).expect("checked too");
                match self.row_of(t, &m.pop()) {
                    Ok(r) => return self.read_at(m, f, id, Key::Cell(t, r, c)),
                    Err(e) => e,
                }
            }
            (Node::Index(..), 1) => {
                let (t, _) = self
                    .declared_row(ast, id, ctx)
                    .expect("checked when the index started");
                match self.row_of(t, &m.pop()) {
                    Ok(r) => {
                        let gather = Gather {
                            many: Many::Row(t, r),
                            i: 0,
                            n: self.doc.tables[t].cols.len(),
                            out: Vec::new(),
                            at: Some((f, id)),
                            waiting: false,
                        };
                        return self.gather(m, Box::new(gather));
                    }
                    Err(e) => e,
                }
            }
            (Node::Index(_, idx, _), 0) => match m.pop() {
                Value::Table(t) if ast.is_predicate(*idx) => {
                    let rows = RowLoop {
                        t,
                        i: 0,
                        found: Vec::new(),
                    };
                    return self.next_row(m, f, id, Box::new(rows));
                }
                b @ (Value::Table(_) | Value::List(_)) => {
                    m.vals.push(b);
                    return m.then(f, id, 2, *idx);
                }
                b @ Value::Error(_) => b,
                other => Value::err("type", format!("cannot index {}", other.type_name())),
            },
            (Node::Index(..), _) => {
                let iv = m.pop();
                match m.pop() {
                    Value::Table(t) => match ops::as_int(&iv, "a row index")
                        .and_then(|i| resolve_index(i, t.rows.len() as i64))
                    {
                        Ok(r) => Value::Row(Rc::new(RowVal {
                            cols: t.cols.clone(),
                            vals: t.rows[r].clone(),
                        })),
                        Err(e) => e,
                    },
                    Value::List(items) => match ops::as_int(&iv, "a list index")
                        .and_then(|i| resolve_index(i, items.len() as i64))
                    {
                        Ok(i) => items[i].clone(),
                        Err(e) => e,
                    },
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
            (Node::Sort(_, keys, _), _) => match as_table(m.pop()) {
                Ok(t) => self.sort(&t, keys, ctx.excel),
                Err(e) => e,
            },
            (Node::Select(_, cols, _), _) => match as_table(m.pop()) {
                Ok(t) => self.select(&t, cols),
                Err(e) => e,
            },
            (Node::Limit(_, n, _), 0) => match as_table(m.pop()) {
                Ok(t) => {
                    m.vals.push(Value::Table(t));
                    return m.then(f, id, 1, *n);
                }
                Err(e) => e,
            },
            (Node::Limit(..), _) => {
                let n = m.pop();
                match (m.pop(), ops::as_int(&n, "`limit`")) {
                    (Value::Table(t), Ok(n)) if n >= 0 => Value::Table(Rc::new(TableVal {
                        cols: t.cols.clone(),
                        rows: t.rows.iter().take(n as usize).cloned().collect(),
                    })),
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
        let excel = m.frames[f as usize].scope.excel;
        if let Some(func) = doc.fns.get(name) {
            let at = m.vals.len() - args.len();
            let vals = m.vals.split_off(at);
            let body = match &func.body {
                Ok(b) => b,
                Err(pe) => return Some(parse_error_value(pe, func.src)),
            };
            let locals: Locals = func.params.iter().cloned().zip(vals).collect();
            m.active.last_mut().expect("a caller").fns.push(name);
            m.frames.push(Frame {
                ast: body,
                scope: Scope {
                    src: func.src,
                    locals: Some(Rc::new(locals)),
                    row: None,
                    grid: None,
                    excel: false,
                },
            });
            let body_frame = (m.frames.len() - 1) as u32;
            m.tasks.push(Task::Locate(f, id));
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
                    1
                } else {
                    let case = m.pop();
                    let subject = m.vals.last().expect("the SWITCH subject");
                    if ops::equal(subject, &case, &self.reg, excel).unwrap_or(false) {
                        m.pop();
                        m.tail(f, id, args[k + 1]);
                        return None;
                    }
                    k + 2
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
                match self.xlookup(&vals[0], &vals[1], &vals[2], excel) {
                    Ok(Some(v)) => Some(v),
                    Ok(None) if args.len() == 4 => {
                        m.tail(f, id, args[3]);
                        None
                    }
                    Ok(None) => Some(Value::err(
                        "not-found",
                        format!("{} not found", crate::value::display(&vals[0], &self.reg)),
                    )),
                    Err(e) => Some(e),
                }
            }
            upper => {
                let vals = m.vals.split_off(m.vals.len() - args.len());
                let ctx = m.frames[f as usize].scope.ctx();
                Some(self.builtin(upper, vals, ctx))
            }
        }
    }

    /// Tests the next row of a `where` or `t[pred]`, or finishes.
    fn next_row(&self, m: &mut Machine, f: u32, id: NodeId, rows: Box<RowLoop>) {
        let frame = &m.frames[f as usize];
        let (ast, src, excel) = (frame.ast, frame.scope.src, frame.scope.excel);
        let (Node::Where(_, pred, _) | Node::Index(_, pred, _)) = &ast[id] else {
            unreachable!("rows are tested for `where` and `t[pred]` only")
        };
        let t = &rows.t;
        let Some(row) = t.rows.get(rows.i) else {
            let v = self.rows_found(ast, id, src, &rows);
            return self.done(m, f, id, v);
        };
        let locals: Locals = t.cols.iter().cloned().zip(row.iter().cloned()).collect();
        m.frames.push(Frame {
            ast,
            scope: Scope {
                src,
                locals: Some(Rc::new(locals)),
                row: None,
                grid: None,
                excel,
            },
        });
        let row_frame = (m.frames.len() - 1) as u32;
        let pred = *pred;
        m.tasks.push(Task::Rows(f, id, rows));
        m.tasks.push(Task::Leave { call: false });
        m.tasks.push(Task::Eval(row_frame, pred));
    }

    /// A row's condition is on the value stack.
    fn row_checked(&self, m: &mut Machine, f: u32, id: NodeId, mut rows: Box<RowLoop>) {
        let frame = &m.frames[f as usize];
        let (src, excel) = (frame.scope.src, frame.scope.excel);
        let what = match frame.ast[id] {
            Node::Where(..) => "the `where` condition",
            _ => "the row condition",
        };
        match ops::as_bool(&m.pop(), excel, what) {
            Ok(true) => rows.found.push(rows.i),
            Ok(false) => {}
            Err(Value::Error(err)) => {
                let v = self.row_error(err, rows.i, src);
                return self.done(m, f, id, v);
            }
            Err(other) => return self.done(m, f, id, other),
        }
        rows.i += 1;
        self.next_row(m, f, id, rows);
    }

    /// The result of a finished row loop.
    fn rows_found(&self, ast: &Expr, id: NodeId, src: usize, rows: &RowLoop) -> Value {
        let t = &rows.t;
        match &ast[id] {
            Node::Index(_, idx, _) => {
                let text = self.source(src).slice(ast[*idx].span()).trim().to_string();
                match rows.found.len() {
                    1 => Value::Row(Rc::new(RowVal {
                        cols: t.cols.clone(),
                        vals: t.rows[rows.found[0]].clone(),
                    })),
                    0 => Value::err("not-found", format!("no row matches `{text}`")),
                    k => Value::err_hint(
                        "ambiguous",
                        format!("{k} rows match `{text}`"),
                        "use `where` to get all of them as a table",
                    ),
                }
            }
            _ => Value::Table(Rc::new(TableVal {
                cols: t.cols.clone(),
                rows: rows.found.iter().map(|&i| t.rows[i].clone()).collect(),
            })),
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
        Value::Text(format!(
            "{}{}",
            to_text(&a, &self.reg),
            to_text(&b, &self.reg)
        ))
    }

    fn binary(&self, ast: &Expr, a: NodeId, op: BinOp, av: Value, bv: Value, ctx: Ctx) -> Value {
        let reg = &self.reg;
        let pct_rhs = match &bv {
            Value::Num(n) if n.pct && n.unit.is_none() => Some(crate::value::fmt_num(n, reg)),
            _ => None,
        };
        let r = ops::binary(op, av, bv, reg, ctx.excel);
        // Hint for `price + 7%` (§8.2).
        if let (Value::Error(err), Some(p), BinOp::Add | BinOp::Sub) = (&r, pct_rhs, op) {
            if err.code == "unit-mismatch" && err.hint.is_none() {
                let left = self.source(ctx.src).slice(ast[a].span()).trim().to_string();
                let (verb, sign) = if op == BinOp::Add {
                    ("increase", "+")
                } else {
                    ("decrease", "-")
                };
                let mut err = (**err).clone();
                err.hint = Some(format!("to {verb} by {p}, write  {left} * (1 {sign} {p})"));
                return Value::Error(Rc::new(err));
            }
        }
        r
    }

    fn sort(&self, t: &TableVal, keys: &[(String, bool)], excel: bool) -> Value {
        let mut idx: Vec<(usize, bool)> = Vec::new();
        for (k, desc) in keys {
            match t.cols.iter().position(|c| c == k) {
                Some(i) => idx.push((i, *desc)),
                None => return self.no_column(t, k),
            }
        }
        // Keys are built and checked up front, so the sort itself never
        // meets a failing or inconsistent comparison.
        let mut keys: Vec<Vec<Option<ops::SortKey>>> = vec![Vec::new(); t.rows.len()];
        for &(i, _) in &idx {
            let column: Vec<&Value> = t.rows.iter().map(|r| &r[i]).collect();
            match ops::sort_keys(&column, &self.reg, excel) {
                Ok(ks) => {
                    for (row, k) in keys.iter_mut().zip(ks) {
                        row.push(k);
                    }
                }
                Err(e) => return e,
            }
        }
        let mut order: Vec<usize> = (0..t.rows.len()).collect();
        order.sort_by(|&x, &y| {
            for (k, &(_, desc)) in idx.iter().enumerate() {
                // Blanks sort last either way.
                let o = match (&keys[x][k], &keys[y][k]) {
                    (None, None) => std::cmp::Ordering::Equal,
                    (None, _) => return std::cmp::Ordering::Greater,
                    (_, None) => return std::cmp::Ordering::Less,
                    (Some(a), Some(b)) if desc => b.cmp(a),
                    (Some(a), Some(b)) => a.cmp(b),
                };
                if o != std::cmp::Ordering::Equal {
                    return o;
                }
            }
            std::cmp::Ordering::Equal
        });
        let rows: Vec<_> = order.into_iter().map(|i| t.rows[i].clone()).collect();
        Value::Table(Rc::new(TableVal {
            cols: t.cols.clone(),
            rows,
        }))
    }

    fn select(&self, t: &TableVal, cols: &[String]) -> Value {
        let mut idx = Vec::new();
        for c in cols {
            match t.cols.iter().position(|x| x == c) {
                Some(i) => idx.push(i),
                None => return self.no_column(t, c),
            }
        }
        let rows = t
            .rows
            .iter()
            .map(|r| idx.iter().map(|&i| r[i].clone()).collect())
            .collect();
        Value::Table(Rc::new(TableVal {
            cols: Rc::new(cols.to_vec()),
            rows,
        }))
    }

    /// Names the row when a row condition itself fails; errors that started
    /// elsewhere (in a table cell, say) pass through unchanged.
    fn row_error(&self, err: Rc<VxError>, i: usize, src: usize) -> Value {
        match err.origin {
            Some((s, _)) if s == src => {
                let mut err = (*err).clone();
                err.msg = format!("row {}: {}", i + 1, err.msg);
                Value::Error(Rc::new(err))
            }
            _ => Value::Error(err),
        }
    }

    fn no_column(&self, t: &TableVal, name: &str) -> Value {
        let sugg = closest(name, t.cols.iter());
        if sugg.is_empty() {
            Value::err(
                "ref",
                format!("no column `{name}`; columns are {}", t.cols.join(", ")),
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
        let (Some((c1, r1)), Some((c2, r2))) = (parse_cell_ref(a), parse_cell_ref(b)) else {
            return self.done(
                m,
                f,
                id,
                Value::err("ref", format!("invalid range {a}:{b}")),
            );
        };
        let (r1, r2) = (r1.min(r2), r1.max(r2));
        let (c1, c2) = (c1.min(c2), c1.max(c2));
        let n = (r2 - r1 + 1) * (c2 - c1 + 1);
        if n > 1_000_000 {
            return self.done(m, f, id, Value::err("limit", "range too large"));
        }
        let gather = Gather {
            many: Many::Range(g, r1, c1, c2 - c1 + 1),
            i: 0,
            n,
            out: Vec::new(),
            at: Some((f, id)),
            waiting: false,
        };
        self.gather(m, Box::new(gather));
    }

    /// `prev(col)` or `prev(col, k)`: checks it, then evaluates the lag (if
    /// any) and reads the cell.
    fn prev<'e>(&'e self, m: &mut Machine<'e>, f: u32, id: NodeId, args: &[NodeId]) {
        if let Some(e) = self.arity("PREV", args.len(), 1, 2) {
            return self.done(m, f, id, e);
        }
        let frame = &m.frames[f as usize];
        let ast = frame.ast;
        let Some((t, _)) = frame.scope.row else {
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
        let (t, r) = frame.scope.row.expect("checked by prev()");
        let Node::Name(col, _) = &frame.ast[args[0]] else {
            unreachable!("checked by prev()")
        };
        let c = self.doc.tables[t].col(col).expect("checked by prev()");
        let k = match ops::as_int(lag, "the prev() lag") {
            Ok(k) => k,
            Err(e) => return self.done(m, f, id, e),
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

    /// The declared table that node `id` names, unless shadowed here.
    fn declared_name(&self, ast: &Expr, id: NodeId, ctx: Ctx) -> Option<usize> {
        match &ast[id] {
            Node::Name(t, _) => self.declared_table(t, ctx),
            _ => None,
        }
    }

    /// `t[i]` on a declared table with a row number (not a condition): the
    /// table and the index expression.
    fn declared_row(&self, ast: &Expr, id: NodeId, ctx: Ctx) -> Option<(usize, NodeId)> {
        match &ast[id] {
            Node::Index(base, idx, _) if !ast.is_predicate(*idx) => {
                Some((self.declared_name(ast, *base, ctx)?, *idx))
            }
            _ => None,
        }
    }

    /// `.name` read from a value.
    fn member_of(&self, base: Value, name: &str) -> Value {
        match base {
            Value::Row(r) => match r.cols.iter().position(|c| c == name) {
                Some(i) => r.vals[i].clone(),
                None => Value::err(
                    "ref",
                    format!("no column `{name}`; columns are {}", r.cols.join(", ")),
                ),
            },
            Value::Table(t) => match t.cols.iter().position(|c| c == name) {
                Some(i) => Value::List(Rc::new(t.rows.iter().map(|r| r[i].clone()).collect())),
                None => self.no_column(&t, name),
            },
            Value::Error(e) => Value::Error(e),
            other => Value::err(
                "type",
                format!("cannot read `.{name}` from {}", other.type_name()),
            ),
        }
    }

    fn no_column_decl(&self, t: usize, name: &str) -> Value {
        let table = &self.doc.tables[t];
        let cols: Vec<String> = table.cols.iter().map(|c| c.name.clone()).collect();
        self.no_column(
            &TableVal {
                cols: Rc::new(cols),
                rows: vec![],
            },
            name,
        )
    }

    /// The row of declared table `t` that index value `i` selects.
    fn row_of(&self, t: usize, i: &Value) -> Result<usize, Value> {
        let n = self.doc.tables[t].rows.len() as i64;
        resolve_index(ops::as_int(i, "a row index")?, n)
    }
}

/// Variables in scope: function parameters, or the columns of a tested row.
pub type Locals = HashMap<String, Value>;

/// What a frame evaluates in: an owned [`Ctx`].
#[derive(Clone)]
struct Scope {
    src: usize,
    locals: Option<Rc<Locals>>,
    row: Option<(usize, usize)>,
    grid: Option<usize>,
    excel: bool,
}

impl Scope {
    fn of(ctx: Ctx) -> Scope {
        Scope {
            src: ctx.src,
            locals: ctx.locals.cloned(),
            row: ctx.row,
            grid: ctx.grid,
            excel: ctx.excel,
        }
    }

    fn ctx(&self) -> Ctx<'_> {
        Ctx {
            src: self.src,
            locals: self.locals.as_ref(),
            row: self.row,
            grid: self.grid,
            excel: self.excel,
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
    /// Leave a function body or a tested row.
    Leave { call: bool },
    /// A tested row's condition is on the value stack.
    Rows(u32, NodeId, Box<RowLoop>),
    /// The key on top of the active stack has its value on the value stack.
    Finish,
    /// Read the next keys of a column, table, row or range.
    Gather(Box<Gather>),
}

/// The state of a `where` or `t[pred]` over a table.
struct RowLoop {
    t: Rc<TableVal>,
    i: usize,
    found: Vec<usize>,
}

/// What a [`Gather`] reads and builds.
#[derive(Clone, Copy)]
enum Many {
    /// A declared column, as a list.
    Col(usize, usize),
    /// A declared table, row by row.
    Table(usize),
    /// A row of a declared table.
    Row(usize, usize),
    /// A grid range: grid, first row, first column, columns per row.
    Range(usize, usize, usize, usize),
}

struct Gather {
    many: Many,
    /// The next item to read, and how many there are.
    i: usize,
    n: usize,
    out: Vec<Value>,
    /// The node whose value this is, or `None` for a key's own value.
    at: Option<(u32, NodeId)>,
    /// Item `i` is being evaluated; its value will be on the value stack.
    waiting: bool,
}

impl Gather {
    fn key(&self, doc: &Doc, i: usize) -> Key {
        match self.many {
            Many::Col(t, c) => Key::Cell(t, i, c),
            Many::Table(t) => {
                let w = doc.tables[t].cols.len();
                Key::Cell(t, i / w, i % w)
            }
            Many::Row(t, r) => Key::Cell(t, r, i),
            Many::Range(g, r1, c1, w) => Key::GCell(g, r1 + i / w, c1 + i % w),
        }
    }

    fn build(&mut self, doc: &Doc) -> Value {
        let out = std::mem::take(&mut self.out);
        let cols = |t: usize| -> Rc<Vec<String>> {
            Rc::new(doc.tables[t].cols.iter().map(|c| c.name.clone()).collect())
        };
        match self.many {
            Many::Col(..) | Many::Range(..) => Value::List(Rc::new(out)),
            Many::Row(t, _) => Value::Row(Rc::new(RowVal {
                cols: cols(t),
                vals: out,
            })),
            Many::Table(t) => {
                let w = doc.tables[t].cols.len().max(1);
                let mut rows = Vec::with_capacity(out.len() / w);
                let mut it = out.into_iter();
                for _ in 0..doc.tables[t].rows.len() {
                    rows.push(it.by_ref().take(w).collect());
                }
                Value::Table(Rc::new(TableVal {
                    cols: cols(t),
                    rows,
                }))
            }
        }
    }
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
}

impl Machine<'_> {
    fn new() -> Self {
        Machine {
            frames: Vec::new(),
            tasks: Vec::new(),
            vals: Vec::new(),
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

    /// `id`'s value is `child`'s.
    fn tail(&mut self, f: u32, id: NodeId, child: NodeId) {
        self.tasks.push(Task::Locate(f, id));
        self.tasks.push(Task::Eval(f, child));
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
        let ctx = Ctx::top(src);
        if !ast.is_predicate(sel) {
            return self.row_of(t, &self.eval_at(ast, sel, ctx));
        }
        let Value::Table(tv) = self.table(t) else {
            return Err(Value::err("ref", "table did not evaluate"));
        };
        let mut found = Vec::new();
        for (i, row) in tv.rows.iter().enumerate() {
            let locals = Rc::new(tv.cols.iter().cloned().zip(row.iter().cloned()).collect());
            let rctx = Ctx {
                src,
                locals: Some(&locals),
                row: None,
                grid: None,
                excel: false,
            };
            if ops::as_bool(&self.eval_at(ast, sel, rctx), false, "the row condition")? {
                found.push(i);
            }
        }
        match found.len() {
            1 => Ok(found[0]),
            0 => Err(Value::err("not-found", "no row matches")),
            k => Err(Value::err(
                "ambiguous",
                format!("{k} rows match; select one row"),
            )),
        }
    }
}

/// 1-based index, negative from the end.
fn resolve_index(i: i64, n: i64) -> Result<usize, Value> {
    let k = if i < 0 { n + i } else { i - 1 };
    if i == 0 || k < 0 || k >= n {
        return Err(Value::err(
            "ref",
            format!("row {i} is out of range (1 to {n})"),
        ));
    }
    Ok(k as usize)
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
}
