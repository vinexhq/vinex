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
    pub locals: Option<&'a HashMap<String, Value>>,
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
    fn locate(&self, v: Value, ctx: Ctx, span: Span) -> Value {
        match v {
            Value::Error(e) if e.origin.is_none() => {
                let mut e = (*e).clone();
                e.origin = Some((ctx.src, span));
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
                ctx,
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
        self.locate(v, ctx, span)
    }

    /// Evaluates a whole expression.
    pub fn eval(&self, e: &Expr, ctx: Ctx) -> Value {
        self.eval_at(e, e.root(), ctx)
    }

    /// Evaluates the sub-expression `id` of `ast`.
    pub fn eval_at(&self, ast: &Expr, id: NodeId, ctx: Ctx) -> Value {
        let s = self.steps.get() + 1;
        self.steps.set(s);
        if s > MAX_STEPS {
            return Value::err("limit", "evaluation step limit exceeded");
        }
        let span = ast[id].span();
        let v = self.eval_inner(ast, id, ctx);
        self.locate(v, ctx, span)
    }

    fn eval_inner(&self, ast: &Expr, id: NodeId, ctx: Ctx) -> Value {
        let reg = &self.reg;
        let e = &ast[id];
        match e {
            Node::Num { v, unit, pct, .. } => Value::Num(crate::value::Num {
                v: v.clone(),
                unit: unit.clone(),
                pct: *pct,
                exact: true,
            }),
            Node::Str(s, _) => Value::Text(s.clone()),
            Node::Bool(b, _) => Value::Bool(*b),
            Node::Date(d, _) => Value::Date(*d),
            Node::Blank(_) => Value::Blank,
            Node::List(items, _) => Value::List(Rc::new(
                items.iter().map(|x| self.eval_at(ast, *x, ctx)).collect(),
            )),
            Node::Name(n, span) => self.lookup(n, *span, ctx),
            Node::Top(n, span) => self.lookup_top(n, *span, ctx),
            Node::Neg(x, _) => ops::neg(self.eval_at(ast, *x, ctx), reg, ctx.excel),
            Node::Not(x, _) => {
                match ops::as_bool(
                    &self.eval_at(ast, *x, ctx),
                    ctx.excel,
                    "the operand of `not`",
                ) {
                    Ok(b) => Value::Bool(!b),
                    Err(e) => e,
                }
            }
            Node::Bin(BinOp::Cat, a, b, _) => {
                let (a, b) = (self.eval_at(ast, *a, ctx), self.eval_at(ast, *b, ctx));
                for v in [&a, &b] {
                    if v.is_error() {
                        return v.clone();
                    }
                    if matches!(v, Value::Blank) && !ctx.excel {
                        return Value::err_hint(
                            "blank",
                            "cannot join a blank value",
                            "give it a default with `?? \"\"`",
                        );
                    }
                }
                Value::Text(format!("{}{}", to_text(&a, reg), to_text(&b, reg)))
            }
            Node::Bin(op, a, b, _) => {
                let av = self.eval_at(ast, *a, ctx);
                if av.is_error() {
                    return av;
                }
                let bv = self.eval_at(ast, *b, ctx);
                let pct_rhs = match &bv {
                    Value::Num(n) if n.pct && n.unit.is_none() => {
                        Some(crate::value::fmt_num(n, reg))
                    }
                    _ => None,
                };
                let r = ops::binary(*op, av.clone(), bv, reg, ctx.excel);
                // Hint for `price + 7%` (§8.2).
                if let (Value::Error(err), Some(p), BinOp::Add | BinOp::Sub) = (&r, pct_rhs, op) {
                    if err.code == "unit-mismatch" && err.hint.is_none() {
                        let left = self
                            .source(ctx.src)
                            .slice(ast[*a].span())
                            .trim()
                            .to_string();
                        let (verb, sign) = if *op == BinOp::Add {
                            ("increase", "+")
                        } else {
                            ("decrease", "-")
                        };
                        let mut err = (**err).clone();
                        err.hint =
                            Some(format!("to {verb} by {p}, write  {left} * (1 {sign} {p})"));
                        return Value::Error(Rc::new(err));
                    }
                }
                r
            }
            Node::And(a, b, _) | Node::Or(a, b, _) => {
                let is_and = matches!(e, Node::And(..));
                let what = if is_and {
                    "an operand of `and`"
                } else {
                    "an operand of `or`"
                };
                match ops::as_bool(&self.eval_at(ast, *a, ctx), ctx.excel, what) {
                    Err(e) => e,
                    Ok(x) if x != is_and => Value::Bool(x),
                    Ok(_) => match ops::as_bool(&self.eval_at(ast, *b, ctx), ctx.excel, what) {
                        Ok(y) => Value::Bool(y),
                        Err(e) => e,
                    },
                }
            }
            Node::Coalesce(a, b, _) => match self.eval_at(ast, *a, ctx) {
                Value::Blank => self.eval_at(ast, *b, ctx),
                v => v,
            },
            Node::To { e, unit, pct, .. } => match self.eval_at(ast, *e, ctx) {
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
            Node::Call(name, args, span) => self.call(name, ast, args, ctx, *span),
            Node::Member(base, name, _) => self.member(ast, *base, name, ctx),
            Node::Range(base, a, b, _) => {
                let g = match base {
                    Some(b) => match self.eval_at(ast, *b, ctx) {
                        Value::Grid(g) => g,
                        Value::Error(e) => return Value::Error(e),
                        other => {
                            return Value::err(
                                "type",
                                format!("ranges need a grid, found {}", other.type_name()),
                            )
                        }
                    },
                    None => match ctx.grid {
                        Some(g) => g,
                        None => {
                            return Value::err_hint(
                                "ref",
                                "cell ranges only work inside grids",
                                "name the grid: `grid_name.B1:B12`",
                            )
                        }
                    },
                };
                self.range(g, a, b)
            }
            Node::Index(base, idx, _) => self.index(ast, *base, *idx, ctx),
            Node::Where(base, pred, _) => {
                let t = match self.table_of(ast, *base, ctx) {
                    Ok(t) => t,
                    Err(e) => return e,
                };
                let mut rows = Vec::new();
                for (i, row) in t.rows.iter().enumerate() {
                    let locals: HashMap<String, Value> =
                        t.cols.iter().cloned().zip(row.iter().cloned()).collect();
                    let rctx = Ctx {
                        src: ctx.src,
                        locals: Some(&locals),
                        row: None,
                        grid: None,
                        excel: ctx.excel,
                    };
                    match ops::as_bool(
                        &self.eval_at(ast, *pred, rctx),
                        ctx.excel,
                        "the `where` condition",
                    ) {
                        Ok(true) => rows.push(row.clone()),
                        Ok(false) => {}
                        Err(Value::Error(err)) => return self.row_error(err, i, ctx),
                        Err(other) => return other,
                    }
                }
                Value::Table(Rc::new(TableVal {
                    cols: t.cols.clone(),
                    rows,
                }))
            }
            Node::Sort(base, keys, _) => {
                let t = match self.table_of(ast, *base, ctx) {
                    Ok(t) => t,
                    Err(e) => return e,
                };
                let mut idx: Vec<(usize, bool)> = Vec::new();
                for (k, desc) in keys {
                    match t.cols.iter().position(|c| c == k) {
                        Some(i) => idx.push((i, *desc)),
                        None => return self.no_column(&t, k),
                    }
                }
                // Keys are built and checked up front, so the sort itself
                // never meets a failing or inconsistent comparison.
                let mut keys: Vec<Vec<Option<ops::SortKey>>> = vec![Vec::new(); t.rows.len()];
                for &(i, _) in &idx {
                    let column: Vec<&Value> = t.rows.iter().map(|r| &r[i]).collect();
                    match ops::sort_keys(&column, reg, ctx.excel) {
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
            Node::Select(base, cols, _) => {
                let t = match self.table_of(ast, *base, ctx) {
                    Ok(t) => t,
                    Err(e) => return e,
                };
                let mut idx = Vec::new();
                for c in cols {
                    match t.cols.iter().position(|x| x == c) {
                        Some(i) => idx.push(i),
                        None => return self.no_column(&t, c),
                    }
                }
                let rows = t
                    .rows
                    .iter()
                    .map(|r| idx.iter().map(|&i| r[i].clone()).collect())
                    .collect();
                Value::Table(Rc::new(TableVal {
                    cols: Rc::new(cols.clone()),
                    rows,
                }))
            }
            Node::Limit(base, n, _) => {
                let t = match self.table_of(ast, *base, ctx) {
                    Ok(t) => t,
                    Err(e) => return e,
                };
                let n = match ops::as_int(&self.eval_at(ast, *n, ctx), "`limit`") {
                    Ok(n) if n >= 0 => n as usize,
                    Ok(_) => return Value::err("arg", "`limit` must not be negative"),
                    Err(e) => return e,
                };
                let rows = t.rows.iter().take(n).cloned().collect();
                Value::Table(Rc::new(TableVal {
                    cols: t.cols.clone(),
                    rows,
                }))
            }
        }
    }

    /// Names the row when a row condition itself fails; errors that started
    /// elsewhere (in a table cell, say) pass through unchanged.
    fn row_error(&self, err: Rc<VxError>, i: usize, ctx: Ctx) -> Value {
        match err.origin {
            Some((src, _)) if src == ctx.src => {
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

    fn table_of(&self, ast: &Expr, e: NodeId, ctx: Ctx) -> Result<Rc<TableVal>, Value> {
        match self.eval_at(ast, e, ctx) {
            Value::Table(t) => Ok(t),
            Value::Error(err) => Err(Value::Error(err)),
            other => Err(Value::err(
                "type",
                format!("expected a table, found {}", other.type_name()),
            )),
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

    fn member(&self, ast: &Expr, base: NodeId, name: &str, ctx: Ctx) -> Value {
        // table.col without materialising the whole table.
        if let Node::Name(t, _) = &ast[base] {
            if let Some(t) = self.declared_table(t, ctx) {
                return match self.doc.tables[t].col(name) {
                    Some(c) => self.column(t, c),
                    None => self.no_column_decl(t, name),
                };
            }
        }
        // table[i].col reads one cell.
        if let Node::Index(inner, idx, _) = &ast[base] {
            if let Node::Name(t, _) = &ast[*inner] {
                if let Some(t) = self.declared_table(t, ctx) {
                    if !ast.is_predicate(*idx) {
                        let Some(c) = self.doc.tables[t].col(name) else {
                            return self.no_column_decl(t, name);
                        };
                        return match self.row_index(t, ast, *idx, ctx) {
                            Ok(Some(r)) => self.cell(t, r, c),
                            Ok(None) => Value::Blank,
                            Err(e) => e,
                        };
                    }
                }
            }
        }
        match self.eval_at(ast, base, ctx) {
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

    /// Integer row index into a declared table. `Ok(None)` is out of range
    /// for a computed self-reference that should read as blank.
    fn row_index(
        &self,
        t: usize,
        ast: &Expr,
        idx: NodeId,
        ctx: Ctx,
    ) -> Result<Option<usize>, Value> {
        let n = self.doc.tables[t].rows.len() as i64;
        let i = ops::as_int(&self.eval_at(ast, idx, ctx), "a row index")?;
        resolve_index(i, n).map(Some)
    }

    fn index(&self, ast: &Expr, base: NodeId, idx: NodeId, ctx: Ctx) -> Value {
        if let Node::Name(t, _) = &ast[base] {
            if let Some(t) = self.declared_table(t, ctx) {
                if !ast.is_predicate(idx) {
                    return match self.row_index(t, ast, idx, ctx) {
                        Ok(Some(r)) => self.row_value(t, r),
                        Ok(None) => Value::Blank,
                        Err(e) => e,
                    };
                }
            }
        }
        let b = self.eval_at(ast, base, ctx);
        match b {
            Value::Error(_) => b,
            Value::Table(t) => {
                if ast.is_predicate(idx) {
                    let mut found = Vec::new();
                    for (i, row) in t.rows.iter().enumerate() {
                        let locals: HashMap<String, Value> =
                            t.cols.iter().cloned().zip(row.iter().cloned()).collect();
                        let rctx = Ctx {
                            src: ctx.src,
                            locals: Some(&locals),
                            row: None,
                            grid: None,
                            excel: ctx.excel,
                        };
                        match ops::as_bool(
                            &self.eval_at(ast, idx, rctx),
                            ctx.excel,
                            "the row condition",
                        ) {
                            Ok(true) => found.push(i),
                            Ok(false) => {}
                            Err(Value::Error(err)) => return self.row_error(err, i, ctx),
                            Err(o) => return o,
                        }
                    }
                    let src = self
                        .source(ctx.src)
                        .slice(ast[idx].span())
                        .trim()
                        .to_string();
                    return match found.len() {
                        1 => Value::Row(Rc::new(RowVal {
                            cols: t.cols.clone(),
                            vals: t.rows[found[0]].clone(),
                        })),
                        0 => Value::err("not-found", format!("no row matches `{src}`")),
                        k => Value::err_hint(
                            "ambiguous",
                            format!("{k} rows match `{src}`"),
                            "use `where` to get all of them as a table",
                        ),
                    };
                }
                match ops::as_int(&self.eval_at(ast, idx, ctx), "a row index")
                    .and_then(|i| resolve_index(i, t.rows.len() as i64))
                {
                    Ok(r) => Value::Row(Rc::new(RowVal {
                        cols: t.cols.clone(),
                        vals: t.rows[r].clone(),
                    })),
                    Err(e) => e,
                }
            }
            Value::List(items) => {
                match ops::as_int(&self.eval_at(ast, idx, ctx), "a list index")
                    .and_then(|i| resolve_index(i, items.len() as i64))
                {
                    Ok(i) => items[i].clone(),
                    Err(e) => e,
                }
            }
            other => Value::err("type", format!("cannot index {}", other.type_name())),
        }
    }

    pub fn call(&self, name: &str, ast: &Expr, args: &[NodeId], ctx: Ctx, span: Span) -> Value {
        if let Some(f) = self.doc.fns.get(name) {
            if self.fn_stack.borrow().iter().any(|n| n == name) {
                return Value::err("cycle", format!("function `{name}` calls itself"));
            }
            if args.len() != f.params.len() {
                return Value::err(
                    "arg",
                    format!(
                        "`{name}` takes {} argument(s), got {}",
                        f.params.len(),
                        args.len()
                    ),
                );
            }
            let locals: HashMap<String, Value> = f
                .params
                .iter()
                .cloned()
                .zip(args.iter().map(|a| self.eval_at(ast, *a, ctx)))
                .collect();
            let body = match &f.body {
                Ok(b) => b,
                Err(pe) => return parse_error_value(pe, f.src),
            };
            self.fn_stack.borrow_mut().push(name.to_string());
            let v = self.eval(
                body,
                Ctx {
                    src: f.src,
                    locals: Some(&locals),
                    row: None,
                    grid: None,
                    excel: false,
                },
            );
            self.fn_stack.borrow_mut().pop();
            return v;
        }
        self.builtin(&name.to_uppercase(), ast, args, ctx, span)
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
            return self.row_index(t, ast, sel, ctx).map(|r| r.unwrap_or(0));
        }
        let Value::Table(tv) = self.table(t) else {
            return Err(Value::err("ref", "table did not evaluate"));
        };
        let mut found = Vec::new();
        for (i, row) in tv.rows.iter().enumerate() {
            let locals: HashMap<String, Value> =
                tv.cols.iter().cloned().zip(row.iter().cloned()).collect();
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
