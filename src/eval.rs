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

#[derive(Clone, PartialEq, Eq, Hash, Debug)]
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

pub struct Evaluator<'d> {
    pub doc: &'d Doc,
    pub reg: Registry,
    memo: RefCell<HashMap<Key, Value>>,
    active: RefCell<Vec<Key>>,
    active_set: RefCell<HashSet<Key>>,
    fn_stack: RefCell<Vec<String>>,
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

impl<'d> Evaluator<'d> {
    pub fn new(doc: &'d Doc) -> Evaluator<'d> {
        Evaluator {
            doc,
            reg: doc.reg.clone(),
            memo: RefCell::new(HashMap::new()),
            active: RefCell::new(Vec::new()),
            active_set: RefCell::new(HashSet::new()),
            fn_stack: RefCell::new(Vec::new()),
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

    fn memo(&self, key: Key, f: impl FnOnce() -> Value) -> Value {
        if let Some(v) = self.memo.borrow().get(&key) {
            return v.clone();
        }
        let cycle = if !self.active_set.borrow().contains(&key) {
            None
        } else {
            let active = self.active.borrow();
            active.iter().position(|k| *k == key).map(|pos| {
                let mut path: Vec<String> =
                    active[pos..].iter().map(|k| self.key_name(k)).collect();
                path.push(self.key_name(&key));
                path.join(" → ")
            })
        };
        if let Some(path) = cycle {
            return Value::err("cycle", format!("circular dependency: {path}"));
        }
        self.active.borrow_mut().push(key.clone());
        self.active_set.borrow_mut().insert(key.clone());
        let v = f();
        self.active.borrow_mut().pop();
        self.active_set.borrow_mut().remove(&key);
        self.memo.borrow_mut().insert(key, v.clone());
        v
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
        self.memo(Key::Val(idx), || {
            let decl = &self.doc.values[idx];
            let (expr, src) = match self.value_overrides.get(&idx) {
                Some((e, s)) => (e, *s),
                None => (&decl.expr, decl.src),
            };
            match expr {
                Ok(e) => self.eval(e, Ctx::top(src)),
                Err(pe) => parse_error_value(pe, src),
            }
        })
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
        // Evaluate a computed column top to bottom the first time any of its
        // cells is needed, so `prev()` chains don't recurse once per row.
        if r > 0
            && self.doc.tables[t].cols[c].formula.is_some()
            && self.warmed.borrow_mut().insert((t, c))
        {
            for k in 0..r {
                self.cell(t, k, c);
            }
        }
        self.memo(Key::Cell(t, r, c), || {
            let table = &self.doc.tables[t];
            let col = &table.cols[c];
            let ctx = |src| Ctx {
                src,
                locals: None,
                row: Some((t, r)),
                grid: None,
                excel: table.excel,
            };
            let v = match self.cell_content(t, r, c) {
                CellContent::Blank => return Value::Blank,
                CellContent::Lit(v) => return v.clone(),
                CellContent::Formula(Ok(e), src) => {
                    let v = self.eval(e, ctx(*src));
                    // In a data column with a unit, a plain number takes the
                    // unit, as a bare number does (§9.2).
                    match (&col.spec, &v) {
                        (Some(ColSpec::Unit(u, false)), Value::Num(n))
                            if col.formula.is_none()
                                && n.unit.is_none()
                                && !n.pct
                                && !u.is_none() =>
                        {
                            crate::doc::apply_spec(v, &col.spec, &self.reg, &col.name)
                        }
                        _ => v,
                    }
                }
                CellContent::Formula(Err(pe), src) => return parse_error_value(pe, *src),
                CellContent::Output(_) => match &col.formula {
                    Some((Ok(e), src)) => self.eval(e, ctx(*src)),
                    Some((Err(pe), src)) => return parse_error_value(pe, *src),
                    None => return Value::Blank,
                },
            };
            self.apply_col_spec(v, &col.spec)
        })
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

    pub fn column(&self, t: usize, c: usize) -> Value {
        self.memo(Key::Col(t, c), || {
            let n = self.doc.tables[t].rows.len();
            Value::List(Rc::new((0..n).map(|r| self.cell(t, r, c)).collect()))
        })
    }

    pub fn table(&self, t: usize) -> Value {
        self.memo(Key::Table(t), || {
            let table = &self.doc.tables[t];
            let cols = Rc::new(
                table
                    .cols
                    .iter()
                    .map(|c| c.name.clone())
                    .collect::<Vec<_>>(),
            );
            let rows = (0..table.rows.len())
                .map(|r| (0..table.cols.len()).map(|c| self.cell(t, r, c)).collect())
                .collect();
            Value::Table(Rc::new(TableVal { cols, rows }))
        })
    }

    fn row_value(&self, t: usize, r: usize) -> Value {
        let table = &self.doc.tables[t];
        let cols = Rc::new(
            table
                .cols
                .iter()
                .map(|c| c.name.clone())
                .collect::<Vec<_>>(),
        );
        let vals = (0..table.cols.len()).map(|c| self.cell(t, r, c)).collect();
        Value::Row(Rc::new(RowVal { cols, vals }))
    }

    pub fn grid_cell(&self, g: usize, row: usize, col: usize) -> Value {
        self.memo(Key::GCell(g, row, col), || {
            let grid = &self.doc.grids[g];
            match grid.cells.get(&(row, col)) {
                None => Value::Blank,
                Some((_, cell)) => match &cell.content {
                    CellContent::Blank | CellContent::Output(_) => Value::Blank,
                    CellContent::Lit(v) => v.clone(),
                    CellContent::Formula(Ok(e), src) => self.eval(
                        e,
                        Ctx {
                            src: *src,
                            locals: None,
                            row: None,
                            grid: Some(g),
                            excel: true,
                        },
                    ),
                    CellContent::Formula(Err(pe), src) => parse_error_value(pe, *src),
                },
            }
        })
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

    fn lookup(&self, name: &str, span: Span, ctx: Ctx) -> Value {
        if let Some(v) = ctx.locals.and_then(|l| l.get(name)) {
            return v.clone();
        }
        if let Some((t, r)) = ctx.row {
            if let Some(c) = self.doc.tables[t].col(name) {
                return self.cell(t, r, c);
            }
        }
        if let Some(g) = ctx.grid {
            if is_cell_ref(name) {
                let (col, row) = parse_cell_ref(name).unwrap();
                return self.grid_cell(g, row, col);
            }
        }
        self.lookup_top(name, span, ctx)
    }

    fn lookup_top(&self, name: &str, span: Span, ctx: Ctx) -> Value {
        if let Some(&i) = self.doc.value_idx.get(name) {
            return self.value(i);
        }
        if let Some(&t) = self.doc.table_idx.get(name) {
            return self.table(t);
        }
        if let Some(&g) = self.doc.grid_idx.get(name) {
            return Value::Grid(g);
        }
        if self.doc.fns.contains_key(name) {
            return self.locate(
                Value::err_hint(
                    "type",
                    format!("`{name}` is a function"),
                    format!("call it: `{name}(…)`"),
                ),
                ctx.src,
                span,
            );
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
        self.locate(v, ctx.src, span)
    }

    /// Evaluates a whole expression.
    pub fn eval(&self, e: &Expr, ctx: Ctx) -> Value {
        self.eval_at(e, e.root(), ctx)
    }

    /// Evaluates the sub-expression `id` of `ast` with an explicit work stack:
    /// operator chains, short-circuiting functions, user-function calls and
    /// table operators never recurse on the Rust stack. Two paths still call
    /// back into evaluation: name lookups recurse once per dependency (a value,
    /// cell or column reading another; phase 2 moves them onto the stack), and
    /// the arguments of the other built-ins once per nesting level (at most
    /// 256, §4.5; about 96 KB of stack per level in a debug build).
    pub fn eval_at(&self, ast: &Expr, id: NodeId, ctx: Ctx) -> Value {
        let mut m = Machine {
            frames: vec![Frame {
                ast,
                scope: Scope::of(ctx),
            }],
            tasks: vec![Task::Eval(0, id)],
            vals: Vec::new(),
        };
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
                        self.fn_stack.borrow_mut().pop();
                    }
                }
                Task::Rows(f, id, rows) => self.row_checked(&mut m, f, id, rows),
            }
        }
        m.pop()
    }

    /// Pushes node `id`'s value, located at the node.
    fn done(&self, m: &mut Machine, f: u32, id: NodeId, v: Value) {
        let frame = &m.frames[f as usize];
        let v = self.locate(v, frame.scope.src, frame.ast[id].span());
        m.vals.push(v);
    }

    /// Starts evaluating node `id`: computes a leaf, or schedules the first
    /// child and the node's continuation.
    fn start<'e>(&self, m: &mut Machine<'e>, f: u32, id: NodeId)
    where
        'd: 'e,
    {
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
            Node::Name(n, span) => self.lookup(n, span.get(), ctx),
            Node::Top(n, span) => self.lookup_top(n, span.get(), ctx),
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
                Some(g) => self.range(g, &r.from, &r.to),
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
                        Some(c) => self.column(t, c),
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
            Node::Call(call, span) => {
                let (name, args) = (&call.name, &call.args);
                let doc: &'d Doc = self.doc;
                if let Some(func) = doc.fns.get(name) {
                    if self.fn_stack.borrow().iter().any(|n| n == name) {
                        Value::err("cycle", format!("function `{name}` calls itself"))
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
                        "IF" => Some(self.arity(&upper, args, 2, 3)),
                        "SWITCH" => Some(self.arity(&upper, args, 3, usize::MAX)),
                        "IFERROR" | "IFNA" => Some(self.arity(&upper, args, 2, 2)),
                        "IFS" if args.len() < 2 || !args.len().is_multiple_of(2) => Some(Some(
                            crate::functions::arg_err("IFS takes condition, value pairs"),
                        )),
                        "IFS" => Some(None),
                        _ => None,
                    };
                    match arity {
                        Some(Some(e)) => e,
                        Some(None) => return m.then(f, id, 0, args[0]),
                        None => self.builtin(&upper, ast, args, ctx, span.get()),
                    }
                }
            }
        };
        self.done(m, f, id, v);
    }

    /// Continues node `id` once the child scheduled at `step` is on the value
    /// stack.
    fn resume<'e>(&self, m: &mut Machine<'e>, f: u32, id: NodeId, step: u32)
    where
        'd: 'e,
    {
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
                Value::Grid(g) => self.range(g, &r.from, &r.to),
                Value::Error(e) => Value::Error(e),
                other => Value::err(
                    "type",
                    format!("ranges need a grid, found {}", other.type_name()),
                ),
            },
            (Node::Member(_, name, _), 0) => self.member_of(m.pop(), name),
            (Node::Member(base, name, _), _) => {
                let (t, _) = self
                    .declared_row(ast, *base, ctx)
                    .expect("checked when the member started");
                let c = self.doc.tables[t].col(name).expect("checked too");
                match self.row_of(t, &m.pop()) {
                    Ok(r) => self.cell(t, r, c),
                    Err(e) => e,
                }
            }
            (Node::Index(..), 1) => {
                let (t, _) = self
                    .declared_row(ast, id, ctx)
                    .expect("checked when the index started");
                match self.row_of(t, &m.pop()) {
                    Ok(r) => self.row_value(t, r),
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
        &self,
        m: &mut Machine<'e>,
        f: u32,
        id: NodeId,
        name: &str,
        args: &[NodeId],
        step: u32,
    ) -> Option<Value>
    where
        'd: 'e,
    {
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
            self.fn_stack.borrow_mut().push(name.to_string());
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
            other => unreachable!("{other} has no continuation"),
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

    fn range(&self, g: usize, a: &str, b: &str) -> Value {
        let (Some((c1, r1)), Some((c2, r2))) = (parse_cell_ref(a), parse_cell_ref(b)) else {
            return Value::err("ref", format!("invalid range {a}:{b}"));
        };
        let (r1, r2) = (r1.min(r2), r1.max(r2));
        let (c1, c2) = (c1.min(c2), c1.max(c2));
        if (r2 - r1 + 1) * (c2 - c1 + 1) > 1_000_000 {
            return Value::err("limit", "range too large");
        }
        let mut out = Vec::new();
        for r in r1..=r2 {
            for c in c1..=c2 {
                out.push(self.grid_cell(g, r, c));
            }
        }
        Value::List(Rc::new(out))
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
            Value::Grid(g) => match parse_cell_ref(name) {
                Some((c, r)) => self.grid_cell(g, r, c),
                None => Value::err("ref", format!("`{name}` is not a cell reference")),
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
}

/// The state of a `where` or `t[pred]` over a table.
struct RowLoop {
    t: Rc<TableVal>,
    i: usize,
    found: Vec<usize>,
}

struct Machine<'e> {
    frames: Vec<Frame<'e>>,
    tasks: Vec<Task>,
    vals: Vec<Value>,
}

impl Machine<'_> {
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

    /// Evaluates `src` in a document holding `decls`, on a thread with a
    /// 2 MB stack: far less than any chain below would need if evaluating it
    /// recursed once per operator.
    fn eval_in_small_stack(decls: String, src: String) -> String {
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
                let id = ev.add_source(Source {
                    text: src.clone(),
                    map: vec![(0, usize::MAX, 0)],
                });
                let e = parse_expression(&src, &ev.reg).unwrap();
                crate::value::display(&ev.eval(&e, Ctx::top(id)), &ev.reg)
            })
            .unwrap()
            .join()
            .unwrap()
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
