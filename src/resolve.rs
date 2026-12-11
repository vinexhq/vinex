//! Static name resolution (SPEC §9.5, §12.1): the names that can't mean
//! anything where they are written, found without evaluating, so a typo in
//! a branch that isn't taken is still reported.
//!
//! Names resolve as when evaluated (`Evaluator::lookup`): in a row
//! condition, a column of the tested row, then of each enclosing tested row;
//! a column of the current row; a grid cell; a parameter; a top-level name.
//! The rows a condition tests are known when its table is a declared table,
//! or a value, `where`, `sort by`, `limit` or `select` of one. Otherwise
//! (a function's parameter, say) a table value is still a view of some
//! declared table, so a name that is no column of any declared table can't
//! be one of its columns either; any other name there is left to
//! evaluation.

use crate::ast::{BinOp, Expr, Node, NodeId, Span};
use crate::doc::{CellContent, Diag, Doc, Sev};
use crate::util::{closest, is_cell_ref};
use crate::value::Value;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

/// `unknown name `name``, with the closest of `candidates` as a hint.
pub fn unknown_name<'a>(
    name: &str,
    candidates: impl Iterator<Item = &'a String>,
) -> (String, Option<String>) {
    let msg = format!("unknown name `{}`", crate::text::brief(name));
    // `TRUE` outside Excel mode, where only `true` is the boolean (§4.3).
    if let Some(b) = crate::eval::excel_bool(name) {
        return (msg, Some(format!("did you mean `{b}`?")));
    }
    // A name this long has no near miss worth the work.
    if name.chars().nth(200).is_some() {
        return (msg, None);
    }
    let sugg = closest(name, candidates);
    if sugg.is_empty() {
        return (msg, None);
    }
    let list: Vec<String> = sugg.iter().map(|s| format!("`{s}`")).collect();
    (msg, Some(format!("did you mean {}?", list.join(", "))))
}

/// `$name` where `name` is only `what` (a column or a parameter).
pub fn not_top_level(name: &str, what: &str) -> (String, String) {
    (
        format!("no top-level name `{name}`"),
        format!("`{name}` is {what} here: write `{name}`, without `$`"),
    )
}

/// `@name` where no enclosing row has a column `name`, with the closest of
/// the enclosing rows' columns as a hint.
pub fn no_enclosing<'a>(
    name: &str,
    columns: impl Iterator<Item = &'a String>,
) -> (String, Option<String>) {
    let msg = format!("no enclosing row has a column `{name}`");
    let hint = closest(name, columns)
        .first()
        .map(|c| format!("did you mean `@{c}`?"));
    (msg, hint)
}

/// The columns a row condition's rows have: known, or only known to be
/// columns of some declared table.
#[derive(Clone)]
enum Shape {
    /// The columns, and the declared table or value they are of (none for
    /// a `select`).
    Known(Rc<Vec<String>>, Option<Rc<str>>),
    Unknown,
}

/// A row condition being resolved: its rows' columns, and the condition
/// around it.
struct Tested {
    shape: Shape,
    outer: Option<usize>,
}

/// Where a formula is: its source, the declared table of its row (computed
/// column or cell formula), whether it is in a grid, a function's
/// parameters, and what to call it in a diagnostic.
struct Place<'d> {
    src: usize,
    row: Option<usize>,
    grid: bool,
    /// Excel rules apply: a grid, or an `excel` table's row (§10.2).
    excel: bool,
    params: Option<&'d [String]>,
    label: Option<String>,
    /// The table column the formula computes (a computed column, or a
    /// cell formula in it): its warnings are reported once for the column.
    column: Option<(usize, usize)>,
}

/// Where a name that hides another one was found (§9.5).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Found {
    /// A column of the row being tested.
    Tested,
    /// A column of an enclosing tested row.
    Enclosing,
    /// A column of the current row.
    Current,
    /// Both sides of a comparison (`==`, `<`, …) are the same column of the
    /// row being tested, which an enclosing row also has: a forgotten `@`.
    Compared(&'static str),
}

/// A name that hides a parameter or a top-level name (`shadowed-name`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shadow {
    pub src: usize,
    pub span: Span,
    pub name: String,
    pub found: Found,
    /// It hides a parameter (else a top-level name).
    pub param: bool,
}

impl Shadow {
    /// The warning's message and hint.
    pub fn text(&self) -> (String, String) {
        let n = &self.name;
        let what = match self.found {
            Found::Tested => "a column of the row being tested",
            Found::Enclosing => "a column of an enclosing row",
            Found::Current => "a column of the current row",
            Found::Compared(op) => {
                return (
                    format!("`{n} {op} {n}` compares the row being tested with itself"),
                    format!("write `@{n}` for the enclosing row's `{n}`"),
                )
            }
        };
        // `@name` keeps a column of the current or an enclosing row, and
        // says so; the tested row's column has no such form.
        let at = match self.found {
            Found::Current => Some("this row's column"),
            Found::Enclosing => Some("the enclosing row's column"),
            Found::Tested | Found::Compared(_) => None,
        };
        let (msg, other) = if self.param {
            (
                format!("`{n}` here is {what}, not the parameter `{n}`"),
                "rename the parameter".to_string(),
            )
        } else {
            (
                format!("`{n}` here is {what}, not the top-level `{n}`"),
                format!("`${n}` for the top-level `{n}`"),
            )
        };
        let hint = match (at, self.param) {
            (Some(col), _) => format!("write `@{n}` for {col}, or {other}"),
            (None, true) => "rename the parameter or the column".into(),
            (None, false) => format!("write {other}"),
        };
        (msg, hint)
    }
}

/// What a name means at some point of a formula.
#[derive(PartialEq)]
enum Res {
    Column(Found),
    /// Possibly a column of a row whose table isn't known statically.
    Maybe,
    Cell,
    Param,
    Top,
    Function,
    Unknown,
}

/// What a value's expression ends in, following its table operators.
enum End {
    Shape(Shape),
    Value(usize),
}

struct Resolver<'d> {
    doc: &'d Doc,
    /// Every column name of every declared table.
    columns: HashSet<&'d str>,
    /// The columns of each value that is a table.
    values: HashMap<usize, Shape>,
    diags: Vec<Diag>,
    /// The names each formula writes as `$name`, by source.
    dollars: HashMap<usize, HashSet<String>>,
    /// Names hiding another one, with the formulas (or cells) they are in,
    /// and the table column they compute.
    shadows: Vec<Noted>,
    /// Unknown names given a suggestion so far (at most [`HINTS`]).
    hints: usize,
    /// The static `ref` errors found (§12.1), by node.
    refs: Vec<StaticRef>,
    /// The text of a source the document doesn't hold (a command-line
    /// expression): its index and text.
    extra: Option<(usize, &'d str)>,
    /// Formulas that replace values' (`set`'s what-if overrides).
    overrides: Overrides<'d>,
}

/// Values' formulas replaced for an evaluation, by value index.
pub type Overrides<'d> = HashMap<usize, &'d Expr>;

/// A column a known shape lacks (§12.1): where, and the error.
pub struct StaticRef {
    pub src: usize,
    pub node: NodeId,
    pub msg: String,
    pub hint: Option<String>,
    pub span: Span,
}

/// How many unknown names in a file get a suggestion: each costs a pass
/// over every name in the file.
const HINTS: usize = 100;

/// The `unknown-name` errors and `shadowed-name` warnings of every formula
/// in `doc`, in file order.
pub fn check(doc: &Doc) -> Vec<Diag> {
    check_with(doc, Vec::new())
}

/// Like [`check`], with the shadowing evaluation found (`seen`: in
/// conditions in function bodies, over tables only known when called).
pub fn check_with(doc: &Doc, seen: Vec<Shadow>) -> Vec<Diag> {
    let mut r = Resolver::new(doc, None);
    if !r.walk() {
        return Vec::new();
    }
    let mut shadows = std::mem::take(&mut r.shadows);
    shadows.extend(seen.into_iter().map(|sh| (sh, Vec::new(), None)));
    let dollars = std::mem::take(&mut r.dollars);
    // A formula that writes `$name` knows the bare name is the column.
    shadows.retain(|(sh, _, _)| {
        sh.param
            || matches!(sh.found, Found::Compared(_))
            || !dollars.get(&sh.src).is_some_and(|d| d.contains(&sh.name))
    });
    r.diags.extend(warnings(doc, shadows));
    r.diags.sort_by_key(|d| (d.line, d.col));
    r.diags
}

/// Every static `ref` error of the document's formulas (§12.1), with
/// `overrides` in place of the values' formulas they replace.
pub fn static_refs<'d>(doc: &'d Doc, overrides: Overrides<'d>) -> Vec<StaticRef> {
    let mut r = Resolver::new(doc, None);
    r.overrides = overrides;
    r.walk();
    r.refs
}

/// The static `ref` errors of `e`, a top-level expression the document
/// doesn't hold (a command-line expression or an override), with source
/// index `src` and text `text`.
pub fn static_refs_in<'d>(
    doc: &'d Doc,
    overrides: Overrides<'d>,
    e: &Expr,
    src: usize,
    text: &'d str,
) -> Vec<StaticRef> {
    let mut r = Resolver::new(doc, Some((src, text)));
    r.overrides = overrides;
    let place = Place {
        src,
        row: None,
        grid: false,
        excel: false,
        params: None,
        label: None,
        column: None,
    };
    r.formula(e, &place);
    r.refs
}

impl<'d> Resolver<'d> {
    fn new(doc: &'d Doc, extra: Option<(usize, &'d str)>) -> Resolver<'d> {
        Resolver {
            doc,
            columns: doc
                .tables
                .iter()
                .flat_map(|t| t.cols.iter().map(|c| c.name.as_str()))
                .collect(),
            values: HashMap::new(),
            diags: Vec::new(),
            shadows: Vec::new(),
            dollars: HashMap::new(),
            hints: 0,
            refs: Vec::new(),
            extra,
            overrides: HashMap::new(),
        }
    }

    /// Resolves every formula of the document; `false` if a resource limit
    /// ran out.
    fn walk(&mut self) -> bool {
        let doc = self.doc;
        let r = self;
        for v in &doc.values {
            if !crate::limits::check() {
                return false;
            }
            if let Ok(e) = &v.expr {
                let place = Place {
                    src: v.src,
                    row: None,
                    grid: false,
                    excel: false,
                    params: None,
                    label: Some(v.name.clone()),
                    column: None,
                };
                r.formula(e, &place);
            }
        }
        for (t, table) in doc.tables.iter().enumerate() {
            let cell =
                |r: usize, c: usize| format!("{}[{}].{}", table.name, r + 1, table.cols[c].name);
            let row = |src, label, c| Place {
                src,
                row: Some(t),
                grid: false,
                excel: table.excel,
                params: None,
                label,
                column: Some((t, c)),
            };
            for (c, col) in table.cols.iter().enumerate() {
                if let Some((Ok(e), src)) = &col.formula {
                    let label = (!table.rows.is_empty()).then(|| cell(0, c));
                    r.formula(e, &row(*src, label, c));
                }
            }
            for (i, cells) in table.rows.iter().enumerate() {
                if i.is_multiple_of(1024) && !crate::limits::check() {
                    return false;
                }
                for (c, x) in cells.iter().enumerate() {
                    if let CellContent::Formula(Ok(e), src) = &x.content {
                        r.formula(e, &row(*src, Some(cell(i, c)), c));
                    }
                }
            }
        }
        for grid in &doc.grids {
            for (name, cell) in grid.cells.values() {
                if let CellContent::Formula(Ok(e), src) = &cell.content {
                    let place = Place {
                        src: *src,
                        row: None,
                        grid: true,
                        excel: true,
                        params: None,
                        label: Some(format!("{}.{name}", grid.name)),
                        column: None,
                    };
                    r.formula(e, &place);
                }
            }
        }
        let mut fns: Vec<_> = doc.fns.values().collect();
        fns.sort_by_key(|f| f.line);
        for f in fns {
            if let Ok(e) = &f.body {
                let place = Place {
                    src: f.src,
                    row: None,
                    grid: false,
                    excel: false,
                    params: Some(&f.params),
                    label: None,
                    column: None,
                };
                r.formula(e, &place);
            }
        }
        true
    }
}

/// A name hiding another one, the formulas or cells it is in, and the
/// table column it computes.
type Noted = (Shadow, Vec<String>, Option<(usize, usize)>);

/// What makes `shadowed-name` warnings the same one: in a function body or
/// a table column, its name and kind (§9.5); elsewhere, its place.
#[derive(PartialEq, Eq, Hash)]
enum ShadowKey {
    Body(usize, String, Found, bool),
    Column(usize, usize, String, Found, bool),
    Place(usize, usize),
}

/// The `shadowed-name` warnings for `shadows`, each named after its
/// formula: one per place, and in a function body one per name, at its
/// first place (§9.5).
fn warnings(doc: &Doc, shadows: Vec<Noted>) -> Vec<Diag> {
    let bodies: HashSet<usize> = doc.fns.values().map(|f| f.src).collect();
    // The first place (in file order) of each warning, and every formula or
    // cell it is in.
    let mut first: HashMap<ShadowKey, (Shadow, Vec<String>, HashSet<String>)> = HashMap::new();
    for (sh, labels, column) in shadows {
        let key = match column {
            _ if bodies.contains(&sh.src) => {
                ShadowKey::Body(sh.src, sh.name.clone(), sh.found, sh.param)
            }
            Some((t, c)) => ShadowKey::Column(t, c, sh.name.clone(), sh.found, sh.param),
            None => ShadowKey::Place(sh.src, sh.span.0),
        };
        let place = |s: &Shadow| (doc.sources[s.src].loc(s.span.0), s.span.0);
        let entry = first
            .entry(key)
            .or_insert_with(|| (sh.clone(), Vec::new(), HashSet::new()));
        if place(&sh) < place(&entry.0) {
            entry.0 = sh;
        }
        for l in labels {
            if entry.2.insert(l.clone()) {
                entry.1.push(l);
            }
        }
    }
    first
        .into_values()
        .map(|(sh, labels, _)| {
            let label = (!labels.is_empty()).then(|| labels.join(", "));
            let (msg, hint) = sh.text();
            let (line, col) = doc.sources[sh.src].loc(sh.span.0);
            Diag {
                sev: Sev::Warning,
                code: "shadowed-name".into(),
                msg,
                hint: Some(hint),
                line,
                col,
                len: sh.span.1.saturating_sub(sh.span.0).max(1),
                name: label,
            }
        })
        .collect()
}

impl<'d> Resolver<'d> {
    fn formula(&mut self, e: &Expr, place: &Place) {
        let mut tested: Vec<Tested> = Vec::new();
        let mut shapes: HashMap<usize, Shape> = HashMap::new();
        let mut stack: Vec<(NodeId, Option<usize>)> = vec![(e.root(), None)];
        let mut walked = 0u32;
        while let Some((id, scope)) = stack.pop() {
            // Within the time and memory limits (§14.6); the file fails once
            // one is exceeded, whatever is found here.
            walked = walked.wrapping_add(1);
            if walked.is_multiple_of(4096) && !crate::limits::check() {
                return;
            }
            match &e[id] {
                // Excel mode's booleans (§4.3).
                Node::Name(n, _) if place.excel && crate::eval::excel_bool(n).is_some() => {}
                Node::Name(n, sp) => match self.resolve(n, scope, &tested, place) {
                    Res::Unknown => {
                        let (msg, hint) = self.unknown(n, scope, &tested, place);
                        self.error(place, sp.get(), msg, hint);
                    }
                    Res::Column(found) => self.hides(n, sp.get(), found, place),
                    Res::Cell => self.past_sheet(n, sp.get(), place),
                    _ => {}
                },
                Node::Top(n, sp) => {
                    let dollars = self.dollars.entry(place.src).or_default();
                    dollars.insert((**n).clone());
                    if !self.is_top(n) && !self.doc.fns.contains_key(&**n) {
                        let (msg, hint) = self.not_top(n, scope, &tested, place);
                        self.error(place, sp.get(), msg, hint);
                    }
                }
                Node::At(n, sp) => {
                    let outer = scope.and_then(|i| tested[i].outer);
                    if let Some((msg, hint)) = self.enclosing(n, outer, &tested, place) {
                        self.error(place, sp.get(), msg, hint);
                    }
                }
                Node::Bin(op, a, b, sp) if op.is_compare() && scope.is_some() => {
                    self.self_comparison(e, (*op, *a, *b), sp.get(), scope, &tested, place);
                    stack.extend([(*a, scope), (*b, scope)]);
                }
                Node::Member(a, col, sp) => {
                    let grid = match &e[*a] {
                        Node::Name(g, _) => {
                            matches!(self.resolve(g, scope, &tested, place), Res::Top)
                                && self.doc.grid_idx.contains_key(&**g)
                        }
                        Node::Top(g, _) => self.doc.grid_idx.contains_key(&**g),
                        _ => false,
                    };
                    if grid {
                        self.past_sheet(col, sp.get(), place);
                    }
                    let shape = self.shape(e, *a, scope, &tested, place, &mut shapes);
                    let span = self.column_span(place, sp.get());
                    self.missing_columns(&shape, std::iter::once((&**col, span)), place, id);
                    stack.push((*a, scope));
                }
                Node::Sort(a, keys, _) => {
                    let shape = self.shape(e, *a, scope, &tested, place, &mut shapes);
                    let cols = keys.iter().map(|(c, _, sp)| (c, sp.get()));
                    self.missing_columns(&shape, cols, place, id);
                    stack.push((*a, scope));
                }
                Node::Select(a, cols, _) => {
                    let shape = self.shape(e, *a, scope, &tested, place, &mut shapes);
                    let cols = cols.iter().map(|(c, sp)| (c, sp.get()));
                    self.missing_columns(&shape, cols, place, id);
                    stack.push((*a, scope));
                }
                Node::Where(a, p, _) => {
                    let shape = self.shape(e, *a, scope, &tested, place, &mut shapes);
                    tested.push(Tested {
                        shape,
                        outer: scope,
                    });
                    stack.push((*a, scope));
                    stack.push((*p, Some(tested.len() - 1)));
                }
                // A row condition when it names a column of the table (§7.4):
                // of the known shape, or, unknown, of any declared table.
                Node::Index(a, i, _)
                    if e.may_be_condition(*i) && {
                        let doc = self.doc;
                        let cols_of = |id| {
                            let t = &doc.tables[doc.table_named(e, id)?];
                            Some(Rc::new(t.cols.iter().map(|c| c.name.clone()).collect()))
                        };
                        match self.shape(e, *a, scope, &tested, place, &mut shapes) {
                            Shape::Known(cols, _) => e.is_condition_with(*i, &cols, &cols_of),
                            Shape::Unknown => e
                                .bracket_names_with(*i, &cols_of)
                                .into_iter()
                                .any(|n| self.columns.contains(n)),
                        }
                    } =>
                {
                    let shape = self.shape(e, *a, scope, &tested, place, &mut shapes);
                    tested.push(Tested {
                        shape,
                        outer: scope,
                    });
                    stack.push((*a, scope));
                    stack.push((*i, Some(tested.len() - 1)));
                }
                // `prev(col)` names a column of the current row, checked
                // when evaluated (a `ref` error).
                Node::Call(c, _)
                    if !self.doc.fns.contains_key(&c.name) && c.name.to_uppercase() == "PREV" =>
                {
                    let col = matches!(c.args.first().map(|&a| &e[a]), Some(Node::Name(..)));
                    let rest = c.args.iter().skip(usize::from(col));
                    stack.extend(rest.map(|&a| (a, scope)));
                }
                Node::Call(c, sp) => {
                    let upper = c.name.to_uppercase();
                    // A rejected function's declaration has the error.
                    if !self.doc.fns.contains_key(&c.name)
                        && !crate::functions::BUILTINS.contains(&upper.as_str())
                        && !self.doc.rejected_fns.contains_key(&c.name)
                    {
                        let suggest = self.hints < HINTS;
                        self.hints += usize::from(suggest);
                        let v = crate::functions::not_provided(&c.name, self.doc, suggest);
                        if let Value::Error(err) = v {
                            self.error(place, sp.get(), err.msg.clone(), err.hint.clone());
                        }
                    }
                    self.ambiguous(e, &c.args, (scope, &tested), place, &mut shapes);
                    stack.extend(c.args.iter().map(|&a| (a, scope)));
                }
                Node::List(items, _) => {
                    self.ambiguous(e, items, (scope, &tested), place, &mut shapes);
                    stack.extend(items.iter().map(|&a| (a, scope)));
                }
                node => stack.extend(node.children().into_iter().map(|c| (c, scope))),
            }
        }
    }

    /// What `name` means in the row condition `scope` (or outside any).
    fn resolve(&self, name: &str, scope: Option<usize>, tested: &[Tested], place: &Place) -> Res {
        let mut s = scope;
        while let Some(i) = s {
            match &tested[i].shape {
                Shape::Known(cols, _) if cols.iter().any(|c| c == name) => {
                    return Res::Column(if s == scope {
                        Found::Tested
                    } else {
                        Found::Enclosing
                    })
                }
                Shape::Unknown if self.columns.contains(name) => return Res::Maybe,
                _ => {}
            }
            s = tested[i].outer;
        }
        if place
            .row
            .is_some_and(|t| self.doc.tables[t].col(name).is_some())
        {
            return Res::Column(Found::Current);
        }
        if place.grid && is_cell_ref(name) {
            return Res::Cell;
        }
        if place.params.is_some_and(|p| p.iter().any(|x| x == name)) {
            return Res::Param;
        }
        if self.is_top(name) {
            return Res::Top;
        }
        if self.doc.fns.contains_key(name) {
            return Res::Function;
        }
        Res::Unknown
    }

    /// The error for `$name`, `name` being no top-level name.
    fn not_top(
        &mut self,
        name: &str,
        scope: Option<usize>,
        tested: &[Tested],
        place: &Place,
    ) -> (String, Option<String>) {
        let names = self.scope_names(scope, tested, place);
        if !names.iter().any(|n| n == name) {
            return self.unknown(name, scope, tested, place);
        }
        let what = match place.params {
            Some(p) if p.iter().any(|x| x == name) => "a parameter",
            _ => "a column",
        };
        let (msg, hint) = not_top_level(name, what);
        (msg, Some(hint))
    }

    /// The error for `@name` in the row condition whose enclosing one is
    /// `outer`: none when an enclosing row has (or may have) the column, or
    /// when there is no enclosing row (a `parse` error).
    fn enclosing(
        &self,
        name: &str,
        outer: Option<usize>,
        tested: &[Tested],
        place: &Place,
    ) -> Option<(String, Option<String>)> {
        let mut s = outer;
        while let Some(i) = s {
            match &tested[i].shape {
                Shape::Known(cols, _) if cols.iter().any(|c| c == name) => return None,
                Shape::Unknown if self.columns.contains(name) => return None,
                _ => {}
            }
            s = tested[i].outer;
        }
        let row = place.row.map(|t| &self.doc.tables[t]);
        if row.is_some_and(|t| t.col(name).is_some()) || (outer.is_none() && row.is_none()) {
            return None;
        }
        let row_cols = row.into_iter().flat_map(|t| t.cols.iter().map(|c| &c.name));
        let mut cols = Vec::new();
        let mut s = outer;
        while let Some(i) = s {
            if let Shape::Known(c, _) = &tested[i].shape {
                cols.extend(c.iter());
            }
            s = tested[i].outer;
        }
        Some(no_enclosing(name, cols.into_iter().chain(row_cols)))
    }

    /// The error for a name that means nothing here, with a suggestion for
    /// the first [`HINTS`] in the file.
    fn unknown(
        &mut self,
        name: &str,
        scope: Option<usize>,
        tested: &[Tested],
        place: &Place,
    ) -> (String, Option<String>) {
        if self.hints == HINTS {
            return unknown_name(name, std::iter::empty());
        }
        self.hints += 1;
        let names = self.scope_names(scope, tested, place);
        unknown_name(name, self.top_names().chain(names.iter()))
    }

    /// Notes `name`, a column found as `found`, if it hides a parameter or
    /// a top-level name. (A parameter hiding a top-level name is declared
    /// right there: no warning.)
    fn hides(&mut self, name: &str, span: Span, found: Found, place: &Place) {
        let param = place.params.is_some_and(|p| p.iter().any(|x| x == name));
        if param || self.is_top(name) {
            let sh = Shadow {
                src: place.src,
                span,
                name: name.to_string(),
                found,
                param,
            };
            self.note(sh, place);
        }
    }

    /// Warns about `left op right` in the row condition `scope` if both
    /// sides are the same column of the row being tested and an enclosing
    /// row has that column too (a forgotten `@`, §9.5).
    fn self_comparison(
        &mut self,
        e: &Expr,
        (op, left, right): (BinOp, NodeId, NodeId),
        span: Span,
        scope: Option<usize>,
        tested: &[Tested],
        place: &Place,
    ) {
        let (Node::Name(a, _), Node::Name(b, _)) = (&e[left], &e[right]) else {
            return;
        };
        if a != b || self.resolve(a, scope, tested, place) != Res::Column(Found::Tested) {
            return;
        }
        let mut outer = scope.and_then(|i| tested[i].outer);
        let mut around = place
            .row
            .is_some_and(|t| self.doc.tables[t].col(a).is_some());
        while let Some(i) = outer {
            if let Shape::Known(cols, _) = &tested[i].shape {
                around |= cols.iter().any(|c| c == &**a);
            }
            outer = tested[i].outer;
        }
        if !around {
            return;
        }
        let op = match op {
            BinOp::Eq => "==",
            BinOp::Ne => "!=",
            BinOp::Lt => "<",
            BinOp::Le => "<=",
            BinOp::Gt => ">",
            _ => ">=",
        };
        let sh = Shadow {
            src: place.src,
            span,
            name: (**a).clone(),
            found: Found::Compared(op),
            param: false,
        };
        self.note(sh, place);
    }

    /// Records warning `sh`, with the formulas or cells it is in.
    fn note(&mut self, sh: Shadow, place: &Place) {
        {
            let labels = match place.column {
                // A computed column: every cell it computes.
                Some((t, c)) if place.src == self.column_src(t, c) => {
                    let table = &self.doc.tables[t];
                    let computed = table.rows.iter().enumerate().filter(|(_, cells)| {
                        matches!(
                            cells.get(c).map(|x| &x.content),
                            Some(CellContent::Output(_))
                        )
                    });
                    computed
                        .map(|(r, _)| format!("{}[{}].{}", table.name, r + 1, table.cols[c].name))
                        .collect()
                }
                _ => place.label.clone().into_iter().collect(),
            };
            self.shadows.push((sh, labels, place.column));
        }
    }

    /// The column name of member access `t.col` spanning `span`: the name
    /// characters it ends with.
    fn column_span(&self, place: &Place, span: Span) -> Span {
        let text = self.text(place.src);
        let end = span.1.min(text.len());
        let start = text[..end]
            .char_indices()
            .rev()
            .take_while(|&(_, c)| crate::text::is_name_char(c))
            .last()
            .map_or(end, |(i, _)| i);
        (start, end)
    }

    /// The text of source `src`.
    fn text(&self, src: usize) -> &'d str {
        match self.extra {
            Some((i, text)) if i == src => text,
            _ => &self.doc.sources[src].text,
        }
    }

    /// The source of table `t`'s column `c` formula, if it has one.
    fn column_src(&self, t: usize, c: usize) -> usize {
        match &self.doc.tables[t].cols[c].formula {
            Some((_, src)) => *src,
            None => usize::MAX,
        }
    }

    fn is_top(&self, name: &str) -> bool {
        let d = self.doc;
        d.value_idx.contains_key(name)
            || d.table_idx.contains_key(name)
            || d.grid_idx.contains_key(name)
    }

    fn top_names(&self) -> impl Iterator<Item = &'d String> {
        let d = self.doc;
        d.value_idx
            .keys()
            .chain(d.table_idx.keys())
            .chain(d.grid_idx.keys())
    }

    /// The column and parameter names known in `scope`, innermost first.
    fn scope_names(&self, scope: Option<usize>, tested: &[Tested], place: &Place) -> Vec<String> {
        let mut out = Vec::new();
        let mut s = scope;
        while let Some(i) = s {
            if let Shape::Known(cols, _) = &tested[i].shape {
                out.extend(cols.iter().cloned());
            }
            s = tested[i].outer;
        }
        if let Some(t) = place.row {
            out.extend(self.doc.tables[t].cols.iter().map(|c| c.name.clone()));
        }
        out.extend(place.params.into_iter().flatten().cloned());
        out
    }

    /// The columns of the rows of table expression `id`, which is in
    /// `scope`: known for the known shapes of §12.1 — a declared table, a
    /// value whose formula is a known shape, `where`, `sort by`, `limit`
    /// and `select` of a known shape and its rows `t[i]`, `t[pred]` — and
    /// for nothing else. Memoised per node, so a long chain is walked once.
    fn shape(
        &mut self,
        e: &Expr,
        id: NodeId,
        scope: Option<usize>,
        tested: &[Tested],
        place: &Place,
        memo: &mut HashMap<usize, Shape>,
    ) -> Shape {
        let mut chain = Vec::new();
        let mut at = id;
        let mut cur = loop {
            if let Some(s) = memo.get(&at.index()) {
                break s.clone();
            }
            match &e[at] {
                Node::Where(a, ..)
                | Node::Sort(a, ..)
                | Node::Limit(a, ..)
                | Node::Select(a, ..)
                | Node::Index(a, ..) => {
                    chain.push(at);
                    at = *a;
                }
                Node::Name(n, _) if self.resolve(n, scope, tested, place) == Res::Top => {
                    break self.top_shape(n)
                }
                Node::Top(n, _) => break self.top_shape(n),
                _ => break Shape::Unknown,
            };
        };
        memo.insert(at.index(), cur.clone());
        for n in chain.into_iter().rev() {
            if let (Node::Select(_, cols, _), Shape::Known(..)) = (&e[n], &cur) {
                cur = Shape::Known(Rc::new(cols.iter().map(|(c, _)| c.clone()).collect()), None);
            }
            memo.insert(n.index(), cur.clone());
        }
        cur
    }

    /// The columns of top-level name `name`, if it is a table (or a row of
    /// one) of a known shape, named `name`.
    fn top_shape(&mut self, name: &str) -> Shape {
        let shape = if let Some(&i) = self.doc.value_idx.get(name) {
            self.value_shape(i)
        } else {
            match self.doc.table_idx.get(name) {
                Some(&t) => self.table_shape(t),
                None => Shape::Unknown,
            }
        };
        match shape {
            Shape::Known(cols, _) => Shape::Known(cols, Some(name.into())),
            Shape::Unknown => Shape::Unknown,
        }
    }

    fn table_shape(&self, t: usize) -> Shape {
        let table = &self.doc.tables[t];
        let cols = table.cols.iter().map(|c| c.name.clone());
        Shape::Known(Rc::new(cols.collect()), Some(table.name.as_str().into()))
    }

    /// The columns of value `i`, if it is a known shape. Values naming
    /// values are followed without recursion, each once.
    fn value_shape(&mut self, i: usize) -> Shape {
        let mut pending = vec![i];
        let mut open = HashSet::from([i]);
        while let Some(&v) = pending.last() {
            if self.values.contains_key(&v) {
                pending.pop();
                continue;
            }
            let (end, select) = self.value_end(v);
            let selected = |s: Shape| match (s, &select) {
                (Shape::Known(..), Some(cols)) => Shape::Known(cols.clone(), None),
                (s, _) => s,
            };
            match end {
                End::Shape(s) => {
                    self.values.insert(v, selected(s));
                }
                End::Value(w) => match self.values.get(&w) {
                    Some(s) => {
                        let s = selected(s.clone());
                        self.values.insert(v, s);
                    }
                    // A cycle: evaluation reports it.
                    None if open.contains(&w) => {
                        self.values.insert(v, Shape::Unknown);
                    }
                    None => {
                        open.insert(w);
                        pending.push(w);
                    }
                },
            }
        }
        self.values[&i].clone()
    }

    /// Where value `i`'s expression leads, through its table operators and
    /// rows, and the columns of the outermost `select` on the way.
    fn value_end(&self, i: usize) -> (End, Option<Rc<Vec<String>>>) {
        let e = match self.overrides.get(&i) {
            Some(&e) => e,
            None => match &self.doc.values[i].expr {
                Ok(e) => e,
                Err(_) => return (End::Shape(Shape::Unknown), None),
            },
        };
        let mut select = None;
        let mut at = e.root();
        loop {
            match &e[at] {
                Node::Where(a, ..)
                | Node::Sort(a, ..)
                | Node::Limit(a, ..)
                | Node::Index(a, ..) => at = *a,
                Node::Select(a, cols, _) => {
                    if select.is_none() {
                        select = Some(Rc::new(cols.iter().map(|(c, _)| c.clone()).collect()));
                    }
                    at = *a;
                }
                Node::Name(n, _) | Node::Top(n, _) => {
                    if let Some(&w) = self.doc.value_idx.get(&**n) {
                        return (End::Value(w), select);
                    }
                    let shape = match self.doc.table_idx.get(&**n) {
                        Some(&t) => self.table_shape(t),
                        None => Shape::Unknown,
                    };
                    return (End::Shape(shape), select);
                }
                _ => return (End::Shape(Shape::Unknown), None),
            }
        }
    }

    /// Warns `ambiguous-select` where a `,` in arguments ended a `select`
    /// or `sort by` list and the next argument is a bare name that is a
    /// column of the table selected or sorted (§9.6): written outside
    /// arguments, it would have joined the list.
    fn ambiguous(
        &mut self,
        e: &Expr,
        args: &[NodeId],
        (scope, tested): (Option<usize>, &[Tested]),
        place: &Place,
        shapes: &mut HashMap<usize, Shape>,
    ) {
        for w in args.windows(2) {
            let (Node::Name(n, sp), true) = (&e[w[1]], e.is_cut(w[0])) else {
                continue;
            };
            let (base, what, op) = match &e[w[0]] {
                Node::Select(a, ..) => (*a, "a column of the `select`", "select"),
                Node::Sort(a, ..) => (*a, "a key of the `sort by`", "sort by"),
                _ => continue,
            };
            let Shape::Known(cols, _) = self.shape(e, base, scope, tested, place, shapes) else {
                continue;
            };
            if !cols.iter().any(|c| c == &**n) {
                continue;
            }
            let text = self.text(place.src);
            let (a, b) = e[w[0]].span();
            let written = text.get(a..b).unwrap_or("");
            let (line, col) = match self.doc.sources.get(place.src) {
                Some(s) => s.loc(sp.get().0),
                None => (0, sp.get().0),
            };
            self.diags.push(Diag {
                sev: Sev::Warning,
                code: "ambiguous-select".into(),
                msg: format!("`{n}` is read as the next argument, not {what}"),
                hint: Some({
                    let w = crate::text::brief(written);
                    format!(
                        "to {op} it too, parenthesise: `({w}, {n})`; \
                         to keep it as the next argument: `({w}), {n}`"
                    )
                }),
                line,
                col,
                len: sp.get().1.saturating_sub(sp.get().0).max(1),
                name: place.label.clone(),
            });
        }
    }

    /// A static `ref` error for each of `cols` (with their spans) that the
    /// known shape `shape` lacks (§12.1).
    fn missing_columns<'c>(
        &mut self,
        shape: &Shape,
        cols: impl Iterator<Item = (&'c String, Span)>,
        place: &Place,
        node: NodeId,
    ) {
        let Shape::Known(have, label) = shape else {
            return;
        };
        for (col, span) in cols {
            if have.iter().any(|c| c == col) {
                continue;
            }
            let name = crate::text::brief(col);
            let msg = match label {
                Some(l) => format!("no column `{name}` in `{}`", crate::text::brief(l)),
                None => format!("no column `{name}`"),
            };
            let hint = match closest(col, have.iter()).first() {
                Some(c) => format!("did you mean `{c}`?"),
                None => {
                    let shown: Vec<&str> = have.iter().take(20).map(String::as_str).collect();
                    let more = have.len().saturating_sub(20);
                    let more = if more > 0 {
                        format!(" and {more} more")
                    } else {
                        String::new()
                    };
                    format!("the columns are {}{more}", shown.join(", "))
                }
            };
            self.error_code(place, span, "ref", msg.clone(), Some(hint.clone()));
            self.refs.push(StaticRef {
                src: place.src,
                node,
                msg,
                hint: Some(hint),
                span,
            });
        }
    }

    /// A cell reference past Excel's sheet is a `parse` error (§10.1).
    fn past_sheet(&mut self, r: &str, span: Span, place: &Place) {
        if let Some(past) = crate::util::past_sheet(r) {
            self.error_code(place, span, "parse", format!("`{r}` is {past}"), None);
        }
    }

    fn error(&mut self, place: &Place, span: Span, msg: String, hint: Option<String>) {
        self.error_code(place, span, "unknown-name", msg, hint);
    }

    fn error_code(
        &mut self,
        place: &Place,
        span: Span,
        code: &str,
        msg: String,
        hint: Option<String>,
    ) {
        let (line, col) = match self.doc.sources.get(place.src) {
            Some(s) => s.loc(span.0),
            None => (0, span.0),
        };
        self.diags.push(Diag {
            sev: Sev::Error,
            code: code.into(),
            msg,
            hint,
            line,
            col,
            len: span.1.saturating_sub(span.0).max(1),
            name: place.label.clone(),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::doc::{parse_doc, SrcLine};

    /// `line:col code: message` (1-based) for each static diagnostic.
    fn found(src: &str) -> Vec<String> {
        let lines: Vec<SrcLine> = src
            .lines()
            .enumerate()
            .map(|(no, l)| SrcLine::new(no, l))
            .collect();
        let doc = parse_doc(&lines);
        check(&doc)
            .iter()
            .filter(|d| d.code == "unknown-name")
            .map(|d| format!("{}:{} {}: {}", d.line + 1, d.col + 1, d.code, d.msg))
            .collect()
    }

    /// `line:col message (hint)` for each static `ref` error.
    fn refs(src: &str) -> Vec<String> {
        let lines: Vec<SrcLine> = src
            .lines()
            .enumerate()
            .map(|(no, l)| SrcLine::new(no, l))
            .collect();
        let doc = parse_doc(&lines);
        check(&doc)
            .iter()
            .filter(|d| d.code == "ref")
            .map(|d| {
                let hint = d.hint.as_deref().unwrap_or("-");
                format!("{}:{} {} ({hint})", d.line + 1, d.col + 1, d.msg)
            })
            .collect()
    }

    #[test]
    fn a_missing_column_of_a_known_shape_is_a_static_ref() {
        let items = "table items\n| name | qty |\n| - | - |\n| x | 1 |\n";
        let at = |body: &str| refs(&format!("{items}{body}"));
        let qty = "no column `qtty` in `items` (did you mean `qty`?)";
        assert_eq!(
            at("a = IF(false, SUM(items.qtty), 1)"),
            [format!("5:25 {qty}")]
        );
        assert_eq!(at("a = ROWS(items sort by qtty)"), [format!("5:24 {qty}")]);
        assert_eq!(
            at("a = ROWS((items select name, qtty))"),
            [format!("5:30 {qty}")]
        );
        // Known shapes: a value naming one, where/sort/limit/select of one,
        // and its rows.
        let in_v = "no column `qtty` in `v` (did you mean `qty`?)";
        assert_eq!(
            at("v = items where qty > 0\na = v.qtty"),
            [format!("6:7 {in_v}")]
        );
        assert_eq!(at("a = (items limit 1)[1].qtty"), [format!("5:24 {qty}")]);
        assert_eq!(at("a = items[name == \"x\"].qtty"), [format!("5:24 {qty}")]);
        assert_eq!(
            at("a = (items select name).qty"),
            ["5:25 no column `qty` (the columns are name)"]
        );
        // Nothing else is a known shape.
        assert!(at("fn f(t) = t.qtty\na = IF(true, items, items).qtty").is_empty());
        assert!(at("a = items.qty + ROWS(items sort by qty desc)").is_empty());
    }

    #[test]
    fn a_column_read_as_the_next_argument_after_select_warns() {
        let warned = |body: &str| -> Vec<String> {
            let src = format!("table t\n| a | b |\n| - | - |\n| 1 | 2 |\nb = 10\n{body}");
            let lines: Vec<SrcLine> = src
                .lines()
                .enumerate()
                .map(|(no, l)| SrcLine::new(no, l))
                .collect();
            check(&parse_doc(&lines))
                .iter()
                .filter(|d| d.code == "ambiguous-select")
                .map(|d| format!("{}:{} {}", d.line + 1, d.col + 1, d.msg))
                .collect()
        };
        assert_eq!(
            warned("x = SUM(t select a, b)"),
            ["6:21 `b` is read as the next argument, not a column of the `select`"]
        );
        assert_eq!(
            warned("y = COUNT(t sort by a, b)"),
            ["6:24 `b` is read as the next argument, not a key of the `sort by`"]
        );
        assert_eq!(warned("z = [t select a, b]").len(), 1);
        // Parenthesised, a name that is no column, or no `select`: quiet.
        assert!(warned("x = SUM((t select a, b))").is_empty());
        assert!(warned("x = SUM((t select a), b)").is_empty());
        assert!(warned("n = 2\nx = ROWS(t select a, n)").is_empty());
        assert!(warned("x = SUM(t.a, b)").is_empty());
    }

    #[test]
    fn the_ambiguous_select_hint_offers_both_readings() {
        let src = "table t\n| a | b |\n| - | - |\n| 1 | 2 |\nb = 10\nx = SUM(t select a, b)";
        let lines: Vec<SrcLine> = src
            .lines()
            .enumerate()
            .map(|(no, l)| SrcLine::new(no, l))
            .collect();
        let hints: Vec<Option<String>> = check(&parse_doc(&lines))
            .into_iter()
            .filter(|d| d.code == "ambiguous-select")
            .map(|d| d.hint)
            .collect();
        assert_eq!(
            hints,
            [Some(
                "to select it too, parenthesise: `(t select a, b)`; \
                 to keep it as the next argument: `(t select a), b`"
                    .to_string()
            )]
        );
    }

    #[test]
    fn a_name_in_a_branch_never_taken_is_unknown() {
        assert_eq!(
            found("x = IF(false, nosuch, 1)\ny = 2"),
            ["1:15 unknown-name: unknown name `nosuch`"]
        );
    }

    #[test]
    fn formulas_in_tables_grids_and_function_bodies_are_resolved() {
        let src = "table t\n| a | b = a + nob |\n| - | - |\n| 1 | |\n| 2 | =a + noc |\n\
                   grid g\n  A1: 1\n  A2: = A1 + nod\n\
                   fn f(p) = p + noe\n";
        assert_eq!(
            found(src),
            [
                "2:15 unknown-name: unknown name `nob`",
                "5:12 unknown-name: unknown name `noc`",
                "8:14 unknown-name: unknown name `nod`",
                "9:15 unknown-name: unknown name `noe`",
            ]
        );
    }

    #[test]
    fn names_resolve_as_when_evaluated() {
        // Columns of tested, enclosing and current rows, grid cells,
        // parameters, values, tables, grids and functions: nothing unknown.
        let src = "n = 1\ntable c\n| id | seats |\n| - | - |\n| 1 | 2 |\n\
                   table o\n| customer | k = ROWS(o where customer == @customer) + n |\n| - | - |\n| 1 | |\n\
                   a = c where ROWS(o where customer == id and k > seats) > 0\n\
                   b = (c select id) where id > 1\nb2 = b where id > 0\nb3 = b2 limit 1\n\
                   d = c[seats > 1].id + f(1) + ROWS(b3 where id > 0)\n\
                   grid g\n  A1: 1\n  A2: = A1 + g.A1\n\
                   fn f(p) = p + n + ROWS(p where seats > p)\nfn h(t) = t where customer > 0\n";
        assert_eq!(found(src), Vec::<String>::new());
    }

    #[test]
    fn excel_mode_knows_true_and_false_in_any_case() {
        let src = "grid g\n  A1: = TRUE + False\n\
                   table t excel\n| a | b = a and tRUE |\n| - | - |\n| 1 | |\n\
                   table u\n| a | b = TRUE |\n| - | - |\n| 1 | |\nx = FALSE\n";
        assert_eq!(
            found(src),
            [
                "8:11 unknown-name: unknown name `TRUE`",
                "11:5 unknown-name: unknown name `FALSE`",
            ]
        );
    }

    #[test]
    fn true_in_another_case_outside_excel_mode_hints_the_keyword() {
        let lines: Vec<SrcLine> = ["y = TRUE", "z = False"]
            .iter()
            .enumerate()
            .map(|(no, l)| SrcLine::new(no, *l))
            .collect();
        let doc = parse_doc(&lines);
        let hints: Vec<Option<String>> = check(&doc).iter().map(|d| d.hint.clone()).collect();
        assert_eq!(
            hints,
            [
                Some("did you mean `true`?".to_string()),
                Some("did you mean `false`?".to_string())
            ]
        );
    }

    #[test]
    fn a_condition_over_a_known_table_sees_only_its_columns() {
        // `kind` is a column of `o` only.
        let src = "table c\n| id | seats |\n| - | - |\n| 1 | 2 |\n\
                   a = c where kind > 1\nb = (c select id) where seats > 1\nv = c\nw = v where kind > 1\n\
                   table o\n| kind |\n| - |\n| 1 |\n";
        assert_eq!(
            found(src),
            [
                "5:13 unknown-name: unknown name `kind`",
                "6:25 unknown-name: unknown name `seats`",
                "8:13 unknown-name: unknown name `kind`",
            ]
        );
    }

    #[test]
    fn a_condition_over_an_unknown_table_sees_the_columns_of_every_table() {
        // `seats` may be a column of `p`; `zz` is no column of any table.
        let src = "table c\n| id | seats |\n| - | - |\n| 1 | 2 |\n\
                   fn f(p) = ROWS(p where seats > zz)\nx = IF(true, c, c)[id > zz2]\n";
        assert_eq!(
            found(src),
            [
                "5:32 unknown-name: unknown name `zz`",
                "6:25 unknown-name: unknown name `zz2`",
            ]
        );
    }

    #[test]
    fn dollar_and_at_names_are_resolved_too() {
        let src = "n = 1\ntable s\n| v | total |\n| - | - |\n| 1 | 2 |\n\
                   a = IF(false, ROWS(s where $v > $n + $nx), 1)\n\
                   b = IF(false, ROWS(s where ROWS(s where v > @totl + @total) > 0), 1)\n\
                   fn f(p) = IF(false, $p, 1)\n";
        assert_eq!(
            found(src),
            [
                "6:28 unknown-name: no top-level name `v`",
                "6:38 unknown-name: unknown name `nx`",
                "7:45 unknown-name: no enclosing row has a column `totl`",
                "8:21 unknown-name: no top-level name `p`",
            ]
        );
    }

    #[test]
    fn the_column_prev_takes_is_no_name() {
        // `prev(balance)` with no column `balance` is a `ref` error, when
        // evaluated; its lag is a name like any other.
        let src = "table t\n| a | b = prev(balance, lag) ?? PREV(a) |\n| - | - |\n| 1 | |\n";
        assert_eq!(found(src), ["2:25 unknown-name: unknown name `lag`"]);
    }

    /// The names `check` finds unknown without evaluating that meant
    /// something when evaluated, in the `.vx` or Markdown file `path`.
    fn unknown_but_found(path: &std::path::Path) -> Vec<String> {
        let Ok(text) = std::fs::read_to_string(path) else {
            return Vec::new();
        };
        let md = path.extension().is_some_and(|e| e == "md");
        let file = crate::files::from_text(path, &text, md);
        let mut out = Vec::new();
        for unit in &file.units {
            let doc = parse_doc(&unit.lines);
            let ev = crate::eval::Evaluator::new(&doc);
            crate::report::analyze(&doc, &ev, md);
            let found: HashSet<(usize, usize)> = ev
                .resolved
                .borrow()
                .iter()
                .map(|&(src, off)| ev.source(src).loc(off))
                .collect();
            for d in check(&doc).into_iter().filter(|d| d.code == "unknown-name") {
                if found.contains(&(d.line, d.col)) {
                    out.push(format!(
                        "{}:{}:{} {}",
                        path.display(),
                        d.line + 1,
                        d.col + 1,
                        d.msg
                    ));
                }
            }
        }
        out
    }

    #[test]
    fn no_name_found_unknown_means_something_when_evaluated() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let mut files = vec![
            root.join("SPEC.md"),
            root.join("README.md"),
            root.join("examples/pricing.vx"),
        ];
        // More files to try, e.g. a fuzz corpus copied to `.vx` files.
        if let Ok(dir) = std::env::var("VINEX_RESOLVE_FILES") {
            let entries = std::fs::read_dir(dir).expect("a directory");
            files.extend(entries.map(|e| e.expect("an entry").path()));
        }
        // On the CLI's stack: files may nest as deep as allowed.
        let wrong = std::thread::Builder::new()
            .stack_size(crate::STACK_SIZE)
            .spawn(move || -> Vec<String> {
                files.iter().flat_map(|p| unknown_but_found(p)).collect()
            })
            .expect("a thread")
            .join()
            .expect("no panic");
        assert!(wrong.is_empty(), "{wrong:#?}");
    }

    #[test]
    fn only_the_first_100_unknown_names_get_a_suggestion() {
        // Suggesting costs a pass over every name: bounded per file.
        let mut src: String = (0..101)
            .map(|i| format!("x{i} = IF(false, x{i}a, 1)\n"))
            .collect();
        src.push_str("y = IF(false, SUMM(1), 1)\n");
        let lines: Vec<SrcLine> = src
            .lines()
            .enumerate()
            .map(|(no, l)| SrcLine::new(no, l))
            .collect();
        let doc = parse_doc(&lines);
        let hints: Vec<bool> = check(&doc).iter().map(|d| d.hint.is_some()).collect();
        assert_eq!(hints.len(), 102);
        assert!(hints[..100].iter().all(|&h| h) && !hints[100] && !hints[101]);
    }

    #[test]
    fn unknown_and_refused_functions_are_found_too() {
        let src = "fn g(x) = x\nx = IF(false, SUMM(1) + today() + g(1) + sum(2) + Rand(), 1)\n";
        assert_eq!(
            found(src),
            [
                "2:15 unknown-name: unknown function `SUMM`",
                "2:25 unknown-name: TODAY() is not available: vinex files are deterministic",
                "2:51 unknown-name: RAND() is not available: vinex files are deterministic",
            ]
        );
    }

    #[test]
    fn a_bracket_naming_a_column_resolves_as_a_condition() {
        let t = "table t\n| plan | since |\n| - | - |\n| a | 1 |\nn = 1\n";
        assert!(found(&format!("{t}x = t[ISBLANK(since)].plan")).is_empty());
        assert!(found(&format!("{t}fn f(u) = u[ISBLANK(since)]\ny = f(t)")).is_empty());
        assert_eq!(
            found(&format!("{t}x = t[n + nosuch]")),
            ["6:11 unknown-name: unknown name `nosuch`"]
        );
    }

    #[test]
    fn a_nested_row_index_is_part_of_the_outer_bracket() {
        // `u[k]` is an index of `u` (no column `k`), so `k` is `t`'s column
        // and `t[…]` a condition.
        let tu = "table t\n| k | name |\n| - | - |\n| 1 | a |\n\
                  table u\n| x |\n| - |\n| 10 |\n";
        assert!(found(&format!("{tu}r = t[u[k].x == 10].name")).is_empty());
    }

    #[test]
    fn an_unknown_function_is_named_as_written() {
        assert_eq!(
            found("x = IF(false, summ(1), 1)"),
            ["1:15 unknown-name: unknown function `summ`"]
        );
    }

    /// `line:col: message (hint)` for each `shadowed-name` warning.
    fn shadowed(src: &str) -> Vec<String> {
        let lines: Vec<SrcLine> = src
            .lines()
            .enumerate()
            .map(|(no, l)| SrcLine::new(no, l))
            .collect();
        let doc = parse_doc(&lines);
        check(&doc)
            .iter()
            .filter(|d| d.code == "shadowed-name")
            .map(|d| {
                let hint = d.hint.as_deref().unwrap_or("");
                format!("{}:{}: {} ({hint})", d.line + 1, d.col + 1, d.msg)
            })
            .collect()
    }

    #[test]
    fn a_column_hiding_a_top_level_value_is_a_warning() {
        let src =
            "n = 5\ntable t\n| n | m = n + 1 |\n| - | - |\n| 1 | |\nx = ROWS(t where n > 3)\n";
        assert_eq!(
            shadowed(src),
            [
                "3:11: `n` here is a column of the current row, not the top-level `n` \
                 (write `@n` for this row's column, or `$n` for the top-level `n`)",
                "6:18: `n` here is a column of the row being tested, not the top-level `n` \
                 (write `$n` for the top-level `n`)",
            ]
        );
    }

    #[test]
    fn a_function_body_warns_once_per_function_and_name() {
        // `seats`: once in `f`, at the first place; `k` is a column of `c`
        // hiding the parameter. A parameter named like a top-level value is
        // no warning: it is declared right there (sign-off, review S1).
        let src = "n = 1\nseats = 2\ntable c\n| seats | k |\n| - | - |\n| 1 | 2 |\n\
                   fn f(n, k) = n + n + ROWS(c where seats > n and k > 0 and seats > 0)\n\
                   fn tax(n) = n * 2\n";
        assert_eq!(
            shadowed(src),
            [
                "7:35: `seats` here is a column of the row being tested, not the top-level `seats` \
                 (write `$seats` for the top-level `seats`)",
                "7:49: `k` here is a column of the row being tested, not the parameter `k` \
                 (rename the parameter or the column)",
            ]
        );
    }

    #[test]
    fn no_warning_where_nothing_is_hidden_or_it_is_unknown_what_is() {
        // A tested row's column hiding the current row's (`@` reaches it),
        // `$n` and `@n`, and a condition over a parameter (left to
        // evaluation).
        let src = "n = 1\ntable o\n| customer | t = ROWS(o where customer == @customer) + $n |\n\
                   | - | - |\n| 1 | |\nfn f(p) = ROWS(p where customer > 0)\nfn g(q) = q\n";
        assert_eq!(shadowed(src), Vec::<String>::new());
    }

    #[test]
    fn a_function_body_warns_once_per_name_and_kind() {
        // The condition's `qty` is the column, not the argument: that
        // warning must not be merged into the parameter's (review S2).
        let src = "qty = 3\ntable items\n| qty |\n| - |\n| 2 |\n\
                   fn f(qty) = qty + qty + ROWS(items where qty > 1) + ROWS(items where qty > 2)\n";
        assert_eq!(
            shadowed(src),
            [
                "6:42: `qty` here is a column of the row being tested, not the parameter `qty` \
                 (rename the parameter or the column)",
            ]
        );
    }

    #[test]
    fn the_hint_offers_at_name_where_it_keeps_the_column() {
        // `@n` means the same column and says so (review S3).
        let src = "n = 5\ntable t\n| n | m = n + 1 |\n| - | - |\n| 1 | |\n\
                   x = ROWS(t where ROWS(o where n > 3) > 0)\ntable o\n| k |\n| - |\n| 1 |\n\
                   fn f(n) = ROWS(t where ROWS(o where n > 3) > 0)\n";
        assert_eq!(
            shadowed(src),
            [
                "3:11: `n` here is a column of the current row, not the top-level `n` \
                 (write `@n` for this row's column, or `$n` for the top-level `n`)",
                "6:31: `n` here is a column of an enclosing row, not the top-level `n` \
                 (write `@n` for the enclosing row's column, or `$n` for the top-level `n`)",
                "11:37: `n` here is a column of an enclosing row, not the parameter `n` \
                 (write `@n` for the enclosing row's column, or rename the parameter)",
            ]
        );
        // Taking the hint silences the warning.
        let silenced = src
            .replace("m = n", "m = @n")
            .replace("o where n", "o where @n");
        assert_eq!(shadowed(&silenced), Vec::<String>::new());
    }

    #[test]
    fn a_formula_writing_dollar_name_is_no_warning_for_that_name() {
        // Its author knows the bare name is the column (sign-off, review S1).
        let src = "price = 3\ntable items\n| price |\n| - |\n| 2 |\n\
                   big = items where price > $price\nsmall = items where price < 1\n";
        assert_eq!(
            shadowed(src),
            ["7:21: `price` here is a column of the row being tested, not the top-level `price` \
              (write `$price` for the top-level `price`)"]
        );
    }

    #[test]
    fn a_condition_comparing_a_column_with_itself_where_a_row_around_has_it_warns() {
        // A forgotten `@` (sign-off, review N3): always true, so the total
        // sums every order.
        let src = "table orders\n| customer | amount |\n| - | - |\n| a | 1 |\n\
                   table customers\n\
                   | customer | total = SUM((orders where customer == customer).amount) |\n\
                   | - | - |\n| a | |\n\
                   x = customers where ROWS(orders where customer != customer) > 0\n\
                   ok = orders where customer == customer\n\
                   fine = customers where ROWS(orders where customer == @customer) > 0\n";
        assert_eq!(
            shadowed(src),
            [
                "6:40: `customer == customer` compares the row being tested with itself \
                 (write `@customer` for the enclosing row's `customer`)",
                "9:39: `customer != customer` compares the row being tested with itself \
                 (write `@customer` for the enclosing row's `customer`)",
            ]
        );
    }
}
