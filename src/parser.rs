//! Expression parser (§7.1 precedence, Appendix A).

use crate::ast::{BinOp, Builder, Call, Expr, Node, NodeId, Range, Span};
use crate::lexer::{LexError, Lexer, Tok, Token};
use crate::num::{parse_decimal_parts, NumError};
use crate::units::{Registry, Unit, KEYWORDS, MAX_UNIT_EXP, UNIT_EXP_ERROR};
use crate::util::{is_range, is_row_ref};
use crate::value::{Hint, Num};
use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::rc::{Rc, Weak};

#[derive(Clone, Debug)]
pub struct ParseError {
    pub code: &'static str,
    pub msg: String,
    pub hint: Option<String>,
    pub span: Span,
}

type PResult<T> = Result<T, ParseError>;

pub struct Parser<'a> {
    /// Tokens are lexed as the parser goes: a long expression's tokens would
    /// outweigh its syntax tree.
    lx: Lexer<'a>,
    /// The next two tokens (fewer at the end, or before a lex error).
    ahead: VecDeque<Token>,
    /// The first lex error, met as the end of the tokens.
    lex_err: Option<LexError>,
    /// End of the last token taken.
    prev_end: usize,
    reg: &'a Registry,
    src: &'a str,
    /// Names of values in scope, for hints.
    known: &'a dyn Fn(&str) -> Option<&'static str>,
    /// Where the number literal whose unit is being read starts.
    lit_start: Option<usize>,
    end: usize,
    /// Brackets, calls and unary operators currently open (§4.5).
    depth: usize,
    /// Inside call arguments or a `[ … ]` list (not within a `( … )` or an
    /// index there): `,` ends a `sort by` or `select` list (§9.6).
    in_args: bool,
    /// Most items in a list or arguments in a call ([`MAX_ITEMS`]).
    max_items: usize,
    b: Builder,
}

/// Deepest nesting of brackets, calls and unary chains (§4.5).
pub const MAX_NESTING: usize = 256;

/// Most items in a list, or arguments in a call (§14.6).
pub const MAX_ITEMS: usize = 10_000_000;

fn perr(msg: impl Into<String>, span: Span) -> ParseError {
    ParseError {
        code: "parse",
        msg: msg.into(),
        hint: None,
        span,
    }
}

fn number_error(e: NumError, text: &str, span: Span) -> ParseError {
    if e == NumError::Invalid {
        let mut e = perr(format!("invalid number `{text}`"), span);
        if text.contains('_') {
            e.hint = Some("`_` goes only between two digits: `1_000`".into());
        }
        return e;
    }
    ParseError {
        code: "limit",
        msg: e.message().into(),
        hint: None,
        span,
    }
}

impl From<LexError> for ParseError {
    fn from(e: LexError) -> ParseError {
        ParseError {
            code: "parse",
            msg: e.msg,
            hint: e.hint,
            span: (e.pos, e.end),
        }
    }
}

/// Lexes and parses a complete expression.
pub fn parse_expression(src: &str, reg: &Registry) -> PResult<Expr> {
    parse_from(src, 0, reg)
}

/// Parses `src` from byte `from` (just after a declaration's `=`) to its end.
/// A lex error anywhere in that text wins over a parse error.
pub fn parse_from(src: &str, from: usize, reg: &Registry) -> PResult<Expr> {
    parse_in(src, from, reg, false, &|_| None)
}

/// Parses the formula of a computed column or a table cell, where `@name`
/// may be a column of the current row.
pub fn parse_in_row(src: &str, reg: &Registry) -> PResult<Expr> {
    parse_in(src, 0, reg, true, &|_| None)
}

/// [`parse_from`] (or, `in_row`, [`parse_in_row`]) where `known` tells what
/// a name in scope is (`value`, `parameter`, `cell`): a unit literal naming
/// one hints how to divide or multiply by it (§8.3).
pub fn parse_known(
    src: &str,
    from: usize,
    reg: &Registry,
    in_row: bool,
    known: &dyn Fn(&str) -> Option<&'static str>,
) -> PResult<Expr> {
    parse_in(src, from, reg, in_row, known)
}

fn parse_in(
    src: &str,
    from: usize,
    reg: &Registry,
    in_row: bool,
    known: &dyn Fn(&str) -> Option<&'static str>,
) -> PResult<Expr> {
    let mut p = Parser::new(src, from, reg, known);
    let r = p.whole_expression();
    match p.lex_err.take().or_else(|| p.lx.first_error()) {
        Some(e) => Err(e.into()),
        None => r.and_then(|e| match misplaced_at(&e, in_row) {
            Some(err) => Err(err),
            None => Ok(e),
        }),
    }
}

/// The first `@name` with no row around the row it skips: outside two
/// nested row conditions, unless the formula has a current row (§9.5).
fn misplaced_at(e: &Expr, in_row: bool) -> Option<ParseError> {
    if in_row {
        return None;
    }
    // Each node with the number of row conditions around it.
    let mut stack = vec![(e.root(), 0)];
    while let Some((id, depth)) = stack.pop() {
        let inner = |c: NodeId| match &e[id] {
            Node::Where(_, p, _) if *p == c => depth + 1,
            Node::Index(_, p, _) if *p == c && e.may_be_condition(c) => depth + 1,
            _ => depth,
        };
        if let Node::At(name, span) = &e[id] {
            if depth < 2 {
                let (msg, hint) = at_without_row(name);
                return Some(ParseError {
                    code: "parse",
                    msg,
                    hint: Some(hint),
                    span: span.get(),
                });
            }
        }
        let kids = e[id].children();
        stack.extend(kids.into_iter().rev().map(|c| (c, inner(c))));
    }
    None
}

/// The message and hint for `@name` with no enclosing row.
pub fn at_without_row(name: &str) -> (String, String) {
    (
        format!("`@{name}` has no enclosing row"),
        format!(
            "`@{name}` is a column of the current row of a computed column, or of the outer \
             row in a nested `where`; here, write `{name}`"
        ),
    )
}

/// Parses a unit or percent unit on its own: `USD/month`, `%`, `%/month`.
pub fn parse_unit_text(src: &str, reg: &Registry) -> PResult<(Unit, Hint)> {
    let mut p = Parser::new(src, 0, reg, &|_| None);
    let r = p.parse_unit_target().and_then(|r| match p.peek() {
        Some(t) => Err(perr(
            format!("unexpected {}", describe(&t.tok)),
            (t.start, t.end),
        )),
        None => Ok(r),
    });
    match p.lex_err.take().or_else(|| p.lx.first_error()) {
        Some(e) => Err(e.into()),
        None => r,
    }
}

fn describe(t: &Tok) -> String {
    match t {
        Tok::Num(s) => format!("number `{s}`"),
        Tok::Str(_) => "text".into(),
        Tok::Date(_) => "date".into(),
        Tok::Ident(s) => format!("`{s}`"),
        Tok::Dollar(s) => format!("`${s}`"),
        Tok::At(s) => format!("`@{s}`"),
        Tok::Sym(s) => format!("`{s}`"),
    }
}

impl<'a> Parser<'a> {
    fn new(
        src: &'a str,
        from: usize,
        reg: &'a Registry,
        known: &'a dyn Fn(&str) -> Option<&'static str>,
    ) -> Parser<'a> {
        let mut p = Parser {
            lx: Lexer::at(src, from),
            ahead: VecDeque::with_capacity(2),
            lex_err: None,
            prev_end: from,
            reg,
            src,
            known,
            lit_start: None,
            end: src.len(),
            depth: 0,
            in_args: false,
            max_items: MAX_ITEMS,
            b: Builder::default(),
        };
        p.fill();
        p
    }

    fn whole_expression(&mut self) -> PResult<Expr> {
        if self.peek().is_none() {
            return Err(perr("expected an expression", (self.end, self.end)));
        }
        let e = self.parse_expr()?;
        if let Some(t) = self.peek() {
            let mut err = perr(format!("unexpected {}", describe(&t.tok)), (t.start, t.end));
            if t.tok == Tok::Sym("=") {
                err.hint = Some("use `==` for comparison".into());
            }
            return Err(err);
        }
        Ok(std::mem::take(&mut self.b).finish(e))
    }

    fn fill(&mut self) {
        while self.ahead.len() < 2 && self.lex_err.is_none() {
            match self.lx.next() {
                Some(Ok(t)) => self.ahead.push_back(t),
                Some(Err(e)) => self.lex_err = Some(e),
                None => break,
            }
        }
    }

    fn peek(&self) -> Option<&Token> {
        self.ahead.front()
    }
    fn peek_at(&self, k: usize) -> Option<&Token> {
        self.ahead.get(k)
    }
    fn bump(&mut self) -> Token {
        let t = self.ahead.pop_front().expect("bump after peek");
        self.prev_end = t.end;
        self.fill();
        t
    }
    fn is_sym(&self, s: &str) -> bool {
        matches!(self.peek(), Some(Token { tok: Tok::Sym(x), .. }) if *x == s)
    }
    fn is_sym_tight(&self, s: &str) -> bool {
        matches!(self.peek(), Some(Token { tok: Tok::Sym(x), sp: false, .. }) if *x == s)
    }
    fn is_kw(&self, kw: &str) -> bool {
        matches!(self.peek(), Some(Token { tok: Tok::Ident(x), .. }) if x == kw)
    }
    fn here(&self) -> Span {
        self.peek()
            .map(|t| (t.start, t.end))
            .unwrap_or((self.end, self.end))
    }
    fn prev_end(&self) -> usize {
        self.prev_end
    }
    fn expect_sym(&mut self, s: &str) -> PResult<()> {
        if self.is_sym(s) {
            self.bump();
            Ok(())
        } else {
            let found = self
                .peek()
                .map(|t| describe(&t.tok))
                .unwrap_or("end of expression".into());
            Err(perr(format!("expected `{s}`, found {found}"), self.here()))
        }
    }
    fn expect_ident(&mut self, what: &str) -> PResult<String> {
        match self.peek() {
            Some(Token {
                tok: Tok::Ident(n), ..
            }) => {
                let n = n.clone();
                self.bump();
                Ok(n)
            }
            _ => Err(perr(format!("expected {what}"), self.here())),
        }
    }

    /// Runs `f` one nesting level deeper; `at` is the token that opens it.
    fn nested<T>(&mut self, at: Span, f: impl FnOnce(&mut Self) -> PResult<T>) -> PResult<T> {
        if self.depth >= MAX_NESTING {
            return Err(ParseError {
                code: "limit",
                msg: format!("expression is nested more than {MAX_NESTING} deep"),
                hint: None,
                span: at,
            });
        }
        self.depth += 1;
        let r = f(self);
        self.depth -= 1;
        r
    }

    /// Runs `f` with `in_args` set to `on`, then restores it.
    fn with_args<T>(&mut self, on: bool, f: impl FnOnce(&mut Self) -> PResult<T>) -> PResult<T> {
        let was = std::mem::replace(&mut self.in_args, on);
        let r = f(self);
        self.in_args = was;
        r
    }

    /// A `,` followed by a name continues a `sort by` or `select` list.
    fn list_continues(&self) -> bool {
        !self.in_args && self.comma_name()
    }

    /// Notes `select`/`sort by` node `e` if a `,` and a name follow it in
    /// arguments: outside them, the name would have joined its list.
    fn note_cut(&mut self, e: NodeId) {
        if self.in_args && self.comma_name() {
            self.b.cut(e);
        }
    }

    fn comma_name(&self) -> bool {
        self.is_sym(",")
            && matches!(
                self.peek_at(1),
                Some(Token {
                    tok: Tok::Ident(_),
                    ..
                })
            )
    }

    /// [`Self::nested`] inside a `(` or `[` at `at`: running out of input
    /// before it closes is "unclosed `(`" at the bracket (§4.5).
    fn bracket<T>(
        &mut self,
        at: Span,
        open: char,
        f: impl FnOnce(&mut Self) -> PResult<T>,
    ) -> PResult<T> {
        let end = self.end;
        self.nested(at, f).map_err(|e| {
            if e.code == "parse" && e.span.0 >= end && self.peek().is_none() {
                ParseError {
                    code: "parse",
                    msg: format!("unclosed `{open}`"),
                    hint: Some(format!(
                        "close it with `{}`",
                        if open == '[' { ']' } else { ')' }
                    )),
                    span: at,
                }
            } else {
                e
            }
        })
    }

    pub fn parse_expr(&mut self) -> PResult<NodeId> {
        let mut e = self.parse_or()?;
        let start = self.b.span(e).0;
        loop {
            if self.is_kw("where") {
                self.bump();
                let p = self.parse_or()?;
                e = self
                    .b
                    .add(Node::Where(e, p, (start, self.prev_end()).into()));
            } else if self.is_kw("sort") {
                self.bump();
                if !self.is_kw("by") {
                    return Err(perr("expected `by` after `sort`", self.here()));
                }
                self.bump();
                let mut keys = Vec::new();
                loop {
                    let at = self.here();
                    let col = self.expect_ident("a column name")?;
                    let mut desc = false;
                    if self.is_kw("desc") {
                        desc = true;
                        self.bump();
                    } else if self.is_kw("asc") {
                        self.bump();
                    }
                    keys.push((col, desc, at.into()));
                    if self.list_continues() {
                        self.bump();
                    } else {
                        break;
                    }
                }
                e = self.b.add(Node::Sort(
                    e,
                    Box::new(keys),
                    (start, self.prev_end()).into(),
                ));
                self.note_cut(e);
            } else if self.is_kw("select") {
                self.bump();
                let at = self.here();
                let mut cols: Vec<(String, crate::ast::Sp)> =
                    vec![(self.expect_ident("a column name")?, at.into())];
                while self.list_continues() {
                    self.bump();
                    let at = self.here();
                    let col = self.expect_ident("a column name")?;
                    // A column selected twice (§9.6).
                    if cols.iter().any(|(c, _)| *c == col) {
                        return Err(ParseError {
                            code: "duplicate-name",
                            msg: format!("column `{col}` is selected twice"),
                            hint: None,
                            span: at,
                        });
                    }
                    cols.push((col, at.into()));
                }
                e = self.b.add(Node::Select(
                    e,
                    Box::new(cols),
                    (start, self.prev_end()).into(),
                ));
                self.note_cut(e);
            } else if self.is_kw("limit") {
                self.bump();
                let n = self.parse_or()?;
                e = self
                    .b
                    .add(Node::Limit(e, n, (start, self.prev_end()).into()));
            } else {
                break;
            }
        }
        Ok(e)
    }

    fn parse_or(&mut self) -> PResult<NodeId> {
        let mut e = self.parse_and()?;
        while self.is_kw("or") {
            self.bump();
            let r = self.parse_and()?;
            let span = (self.b.span(e).0, self.b.span(r).1);
            e = self.b.add(Node::Or(e, r, span.into()));
        }
        Ok(e)
    }

    fn parse_and(&mut self) -> PResult<NodeId> {
        let mut e = self.parse_not()?;
        while self.is_kw("and") {
            self.bump();
            let r = self.parse_not()?;
            let span = (self.b.span(e).0, self.b.span(r).1);
            e = self.b.add(Node::And(e, r, span.into()));
        }
        Ok(e)
    }

    fn parse_not(&mut self) -> PResult<NodeId> {
        if self.is_kw("not") {
            let at = self.here();
            let start = self.bump().start;
            let e = self.nested(at, |p| p.parse_not())?;
            let span = (start, self.b.span(e).1);
            return Ok(self.b.add(Node::Not(e, span.into())));
        }
        self.parse_compare()
    }

    fn compare_op(&self) -> Option<BinOp> {
        match self.peek() {
            Some(Token {
                tok: Tok::Sym(s), ..
            }) => match *s {
                "==" => Some(BinOp::Eq),
                "!=" | "<>" => Some(BinOp::Ne),
                "<" => Some(BinOp::Lt),
                "<=" => Some(BinOp::Le),
                ">" => Some(BinOp::Gt),
                ">=" => Some(BinOp::Ge),
                _ => None,
            },
            _ => None,
        }
    }

    fn parse_compare(&mut self) -> PResult<NodeId> {
        let l = self.parse_concat()?;
        if self.is_sym("=") {
            let mut err = perr("`=` is only for declarations", self.here());
            err.hint = Some("use `==` for comparison".into());
            return Err(err);
        }
        if let Some(op) = self.compare_op() {
            self.bump();
            let r = self.parse_concat()?;
            if self.compare_op().is_some() {
                let mut err = perr("comparisons cannot be chained", self.here());
                err.hint = Some("combine them with `and`: a < b and b < c".into());
                return Err(err);
            }
            let span = (self.b.span(l).0, self.b.span(r).1);
            return Ok(self.b.add(Node::Bin(op, l, r, span.into())));
        }
        Ok(l)
    }

    fn parse_concat(&mut self) -> PResult<NodeId> {
        let mut e = self.parse_convert()?;
        while self.is_sym("&") {
            self.bump();
            let r = self.parse_convert()?;
            let span = (self.b.span(e).0, self.b.span(r).1);
            e = self.b.add(Node::Bin(BinOp::Cat, e, r, span.into()));
        }
        Ok(e)
    }

    fn parse_convert(&mut self) -> PResult<NodeId> {
        let e = self.parse_additive()?;
        if self.is_kw("to") {
            let at = u32::try_from(self.here().0).unwrap_or(u32::MAX);
            self.bump();
            let (unit, hint) = self.parse_unit_target()?;
            let span = (self.b.span(e).0, self.prev_end());
            if ["+", "-", "*", "/", "^"].iter().any(|s| self.is_sym(s)) {
                let mut err = perr("arithmetic cannot follow a `to` conversion", self.here());
                err.hint = Some("add parentheses: (a to km) + (b to km)".into());
                return Err(err);
            }
            return Ok(self.b.add(Node::To {
                e,
                unit: Box::new((unit, at)),
                hint,
                span: span.into(),
            }));
        }
        Ok(e)
    }

    /// After `to`: a unit expression, `%`, `‰`, or `%/month`.
    fn parse_unit_target(&mut self) -> PResult<(Unit, Hint)> {
        if self.is_sym("%") || self.is_sym("‰") {
            let hint = if self.is_sym("‰") {
                Hint::PerMille
            } else {
                Hint::Percent
            };
            self.bump();
            let mut unit = Vec::new();
            if self.is_sym_tight("/") {
                self.bump();
                self.parse_unit_factors(&mut unit, -1, true)?;
            }
            return Ok((Unit(unit), hint));
        }
        let mut unit = Vec::new();
        self.parse_unit_factors(&mut unit, 1, true)?;
        Ok((Unit(unit), Hint::None))
    }

    /// Reads `name[^n] { (*|/) name[^n] }` with no spaces between parts.
    fn parse_unit_factors(
        &mut self,
        out: &mut Vec<(String, i32)>,
        mut sign: i32,
        first_may_space: bool,
    ) -> PResult<()> {
        let mut first = true;
        let start = self.here().0;
        // The operator before the current name, and where it is.
        let mut op: Option<(char, usize)> = None;
        loop {
            let t = match self.peek() {
                Some(t) => t,
                None => return Err(perr("expected a unit", self.here())),
            };
            if (!first || !first_may_space) && t.sp {
                return Err(perr("units cannot contain spaces", (t.start, t.end)));
            }
            let name = match &t.tok {
                Tok::Ident(n) => n.clone(),
                _ => return Err(perr("expected a unit", (t.start, t.end))),
            };
            let canon = match self.reg.resolve(&name) {
                Some(c) => c.to_string(),
                None => {
                    let mut e = unknown_unit(self.reg, &name, (t.start, t.end));
                    // `100 USD/users` where `users` is a value (§8.3).
                    if let (Some((c, at)), Some(lit)) = (op, self.lit_start) {
                        if let Some(kind) = (self.known)(&name) {
                            let verb = if c == '/' { "divide" } else { "multiply" };
                            let left = &self.src[lit..at];
                            // The name with its exponent, as written.
                            let rest = self.src.get(t.end..).unwrap_or("");
                            let exp = rest.strip_prefix('^').map_or(0, |x| {
                                let sign = usize::from(x.starts_with('-'));
                                let digits = x[sign..].bytes().take_while(u8::is_ascii_digit);
                                match digits.count() {
                                    0 => 0,
                                    n => 1 + sign + n,
                                }
                            });
                            let right = self.src.get(t.start..t.end + exp).unwrap_or(&name);
                            e.hint = Some(format!(
                                "to {verb} by the {kind} `{name}`, write `{left} {c} {right}`"
                            ));
                        }
                    }
                    return Err(e);
                }
            };
            self.bump();
            let mut exp = 1;
            if self.is_sym_tight("^") {
                self.bump();
                let neg = if self.is_sym_tight("-") {
                    self.bump();
                    true
                } else {
                    false
                };
                match self.peek() {
                    Some(Token {
                        tok: Tok::Num(n),
                        sp: false,
                        ..
                    }) if n.chars().all(|c| c.is_ascii_digit()) => {
                        exp = match n.parse::<i32>() {
                            Ok(e) if e <= MAX_UNIT_EXP => e,
                            _ => {
                                return Err(ParseError {
                                    code: "limit",
                                    msg: UNIT_EXP_ERROR.into(),
                                    hint: None,
                                    span: self.here(),
                                })
                            }
                        };
                        if neg {
                            exp = -exp;
                        }
                        self.bump();
                    }
                    _ => return Err(perr("expected an integer exponent", self.here())),
                }
            }
            out.push((canon, exp * sign));
            first = false;
            // Across `*` and `/` without spaces, every name is a unit.
            let next_is_name = matches!(
                self.peek_at(1),
                Some(Token {
                    tok: Tok::Ident(_),
                    sp: false,
                    ..
                })
            );
            if self.is_sym_tight("*") && next_is_name {
                sign = 1;
                op = Some(('*', self.here().0));
                self.bump();
            } else if self.is_sym_tight("/") && next_is_name {
                sign = -1;
                op = Some(('/', self.here().0));
                self.bump();
            } else {
                // `m^60*m^60` is m^120: the merged exponents count.
                let mut merged: Vec<(&str, i64)> = Vec::new();
                for (name, e) in out.iter() {
                    match merged.iter_mut().find(|(n, _)| n == name) {
                        Some(x) => x.1 += i64::from(*e),
                        None => merged.push((name, i64::from(*e))),
                    }
                }
                if merged
                    .iter()
                    .any(|(_, e)| e.abs() > i64::from(MAX_UNIT_EXP))
                {
                    return Err(ParseError {
                        code: "limit",
                        msg: UNIT_EXP_ERROR.into(),
                        hint: None,
                        span: (start, self.prev_end()),
                    });
                }
                return Ok(());
            }
        }
    }

    fn parse_additive(&mut self) -> PResult<NodeId> {
        let mut e = self.parse_term()?;
        loop {
            let op = if self.is_sym("+") {
                BinOp::Add
            } else if self.is_sym("-") {
                BinOp::Sub
            } else {
                break;
            };
            self.bump();
            let r = self.parse_term()?;
            let span = (self.b.span(e).0, self.b.span(r).1);
            e = self.b.add(Node::Bin(op, e, r, span.into()));
        }
        Ok(e)
    }

    fn parse_term(&mut self) -> PResult<NodeId> {
        let mut e = self.parse_unary()?;
        loop {
            let op = if self.is_sym("*") {
                BinOp::Mul
            } else if self.is_sym("/") {
                BinOp::Div
            } else {
                break;
            };
            self.bump();
            let r = self.parse_unary()?;
            let span = (self.b.span(e).0, self.b.span(r).1);
            e = self.b.add(Node::Bin(op, e, r, span.into()));
        }
        Ok(e)
    }

    fn parse_unary(&mut self) -> PResult<NodeId> {
        if self.is_sym("-") {
            let at = self.here();
            let start = self.bump().start;
            let e = self.nested(at, |p| p.parse_unary())?;
            let span = (start, self.b.span(e).1);
            return Ok(self.b.add(Node::Neg(e, span.into())));
        }
        if self.is_sym("+") {
            let at = self.here();
            self.bump();
            return self.nested(at, |p| p.parse_unary());
        }
        self.parse_power()
    }

    fn parse_power(&mut self) -> PResult<NodeId> {
        let base = self.parse_coalesce()?;
        if self.is_sym("^") {
            let at = self.here();
            self.bump();
            let exp = self.nested(at, |p| p.parse_unary())?;
            let span = (self.b.span(base).0, self.b.span(exp).1);
            return Ok(self.b.add(Node::Bin(BinOp::Pow, base, exp, span.into())));
        }
        Ok(base)
    }

    fn parse_coalesce(&mut self) -> PResult<NodeId> {
        let mut e = self.parse_postfix()?;
        while self.is_sym("??") {
            self.bump();
            let neg_start = if self.is_sym("-") {
                Some(self.bump().start)
            } else {
                if self.is_sym("+") {
                    self.bump();
                }
                None
            };
            let mut r = self.parse_postfix()?;
            if let Some(s) = neg_start {
                let span = (s, self.b.span(r).1);
                r = self.b.add(Node::Neg(r, span.into()));
            }
            let span = (self.b.span(e).0, self.b.span(r).1);
            e = self.b.add(Node::Coalesce(e, r, span.into()));
        }
        Ok(e)
    }

    fn parse_postfix(&mut self) -> PResult<NodeId> {
        let mut e = self.parse_primary()?;
        loop {
            if self.is_sym(".") {
                self.bump();
                let at = self.here();
                // `g.1:1`: a whole row, which only its grid's cells write.
                let row = |t: Option<&Token>| matches!(t, Some(Token { tok: Tok::Num(n), .. }) if is_row_ref(n));
                let colon = matches!(
                    self.peek_at(1),
                    Some(Token {
                        tok: Tok::Sym(":"),
                        ..
                    })
                );
                if row(self.peek()) && colon {
                    let end = self.peek_at(1).map_or(at.1, |t| t.end);
                    return Err(ParseError {
                        code: "parse",
                        msg: "expected a name after `.`".into(),
                        hint: Some(
                            "a whole row is written only inside its grid; from outside, \
                             name its cells, e.g. `grid.A1:D1`"
                                .into(),
                        ),
                        span: (at.0, end),
                    });
                }
                let name = self.expect_ident("a name after `.`")?;
                let is_range = self.is_sym(":")
                    && matches!(self.peek_at(1), Some(Token { tok: Tok::Ident(n), .. }) if is_range(&name, n));
                if is_range {
                    let start = self.b.span(e).0;
                    e = self.range(Some(e), (name, at), start)?;
                } else {
                    let span = (self.b.span(e).0, self.prev_end());
                    e = self.b.add(Node::Member(e, Box::new(name), span.into()));
                }
            } else if self.is_sym("[") {
                let at = self.here();
                self.bump();
                let idx = self.bracket(at, '[', |p| {
                    let idx = p.with_args(false, Self::parse_expr)?;
                    p.expect_sym("]")?;
                    Ok(idx)
                })?;
                let span = (self.b.span(e).0, self.prev_end());
                e = self.b.add(Node::Index(e, idx, span.into()));
            } else {
                return Ok(e);
            }
        }
    }

    /// The grid range `from:to`, at its `:`; both ends within Excel's sheet
    /// (§10.1).
    fn range(
        &mut self,
        grid: Option<NodeId>,
        from: (String, Span),
        start: usize,
    ) -> PResult<NodeId> {
        self.bump();
        let t = self.bump();
        let to = match t.tok {
            Tok::Ident(n) | Tok::Num(n) => (n, (t.start, t.end)),
            _ => unreachable!("checked by the caller"),
        };
        for (r, sp) in [&from, &to] {
            if let Some(past) = crate::util::past_sheet(r) {
                return Err(perr(format!("`{r}` is {past}"), *sp));
            }
        }
        Ok(self.b.add(Node::Range(
            Box::new(Range {
                grid,
                from: from.0,
                to: to.0,
            }),
            (start, self.prev_end()).into(),
        )))
    }

    fn parse_args(&mut self, close: &str) -> PResult<Vec<NodeId>> {
        let mut args = Vec::new();
        if self.is_sym(close) {
            self.bump();
            return Ok(args);
        }
        loop {
            let at = self
                .peek()
                .map_or((self.end, self.end), |t| (t.start, t.end));
            let item = self.parse_expr()?;
            if args.len() == self.max_items {
                return Err(ParseError {
                    code: "limit",
                    msg: format!(
                        "more than {} items",
                        crate::num::group_thousands(&self.max_items.to_string())
                    ),
                    hint: None,
                    span: (at.0, self.prev_end),
                });
            }
            args.push(item);
            if self.is_sym(",") {
                self.bump();
            } else {
                self.expect_sym(close)?;
                return Ok(args);
            }
        }
    }

    fn parse_primary(&mut self) -> PResult<NodeId> {
        if self.peek().is_none() {
            return Err(perr("expected a value", (self.end, self.end)));
        }
        let t = self.bump();
        let span = (t.start, t.end);
        match t.tok {
            // `1:3`: whole rows of a grid (§10.1).
            Tok::Num(text)
                if is_row_ref(&text)
                    && self.is_sym_tight(":")
                    && matches!(self.peek_at(1), Some(Token { tok: Tok::Num(n), sp: false, .. }) if is_row_ref(n)) =>
            {
                self.range(None, (text, span), span.0)
            }
            Tok::Num(text) => self.parse_number(&text, span),
            Tok::Str(s) if crate::value::too_long(&[&s]) => Err(ParseError {
                code: "limit",
                msg: crate::value::TEXT_TOO_LONG.into(),
                hint: None,
                span,
            }),
            Tok::Str(s) => Ok(self.b.add(Node::Str(Box::new(s), span.into()))),
            Tok::Date(d) => Ok(self.b.add(Node::Date(d, span.into()))),
            Tok::Dollar(n) => Ok(self.b.add(Node::Top(Box::new(n), span.into()))),
            Tok::At(n) => Ok(self.b.add(Node::At(Box::new(n), span.into()))),
            Tok::Ident(name) => {
                match name.as_str() {
                    "true" => return Ok(self.b.add(Node::Bool(true, span.into()))),
                    "false" => return Ok(self.b.add(Node::Bool(false, span.into()))),
                    "blank" => return Ok(self.b.add(Node::Blank(span.into()))),
                    "and" | "or" | "not" => {
                        return Err(perr(format!("expected a value, found `{name}`"), span));
                    }
                    _ => {}
                }
                if self.is_sym("(") {
                    let at = self.here();
                    self.bump();
                    let args =
                        self.bracket(at, '(', |p| p.with_args(true, |p| p.parse_args(")")))?;
                    return Ok(self.b.add(Node::Call(
                        Box::new(Call { name, args }),
                        (span.0, self.prev_end()).into(),
                    )));
                }
                let is_range = self.is_sym(":")
                    && matches!(self.peek_at(1), Some(Token { tok: Tok::Ident(n), .. }) if is_range(&name, n));
                if is_range {
                    return self.range(None, (name, span), span.0);
                }
                Ok(self.b.add(Node::Name(Box::new(name), span.into())))
            }
            Tok::Sym("(") => self.bracket(span, '(', |p| {
                let e = p.with_args(false, Self::parse_expr)?;
                p.expect_sym(")")?;
                Ok(e)
            }),
            Tok::Sym("[") => {
                let items =
                    self.bracket(span, '[', |p| p.with_args(true, |p| p.parse_args("]")))?;
                Ok(self.b.add(Node::List(
                    Box::new(items),
                    (span.0, self.prev_end()).into(),
                )))
            }
            other => Err(perr(
                format!("expected a value, found {}", describe(&other)),
                span,
            )),
        }
    }

    fn parse_number(&mut self, text: &str, span: (usize, usize)) -> PResult<NodeId> {
        let digits = parse_decimal_parts(text).map_err(|e| number_error(e, text, span))?;
        let mut unit = Vec::new();
        let mut hint = Hint::None;
        let mut shift = 0;
        if self.is_sym_tight("%") || self.is_sym_tight("‰") {
            let per_mille = self.is_sym("‰");
            self.bump();
            (shift, hint) = if per_mille {
                (-3, Hint::PerMille)
            } else {
                (-2, Hint::Percent)
            };
            let next_ident = matches!(
                self.peek_at(1),
                Some(Token {
                    tok: Tok::Ident(_),
                    sp: false,
                    ..
                })
            );
            if self.is_sym_tight("/") && next_ident {
                self.bump();
                self.parse_unit_factors(&mut unit, -1, false)?;
            }
        } else if let Some(Token {
            tok: Tok::Ident(name),
            sp: true,
            start,
            end,
        }) = self.peek()
        {
            if !KEYWORDS.contains(&name.as_str()) {
                if self.reg.resolve(name).is_some() {
                    self.lit_start = Some(span.0);
                    let r = self.parse_unit_factors(&mut unit, 1, true);
                    self.lit_start = None;
                    r?;
                } else {
                    return Err(unknown_unit(self.reg, name, (*start, *end)));
                }
            }
        }
        // `%`, `‰` and dimensionless units scale the written number; only the
        // scaled value has to be in range (§4.4).
        let span = (span.0, self.prev_end());
        let key = format!("{text} {shift} {unit:?}");
        let reg = self.reg;
        // Units mean what the file declares: only plain numbers are shared
        // beyond the expression.
        let key = unit.is_empty().then_some(key);
        let key_here = key
            .clone()
            .unwrap_or_else(|| format!("{text} {shift} {unit:?}"));
        self.b.num(&key_here, span, || {
            if let Some(n) = key.as_deref().and_then(shared_literal) {
                return Ok((n, None));
            }
            let (scale, _, unit, pair) = reg
                .combine(Unit(unit))
                .map_err(|e| number_error(e, text, span))?;
            if !unit.in_bounds() {
                return Err(ParseError {
                    code: "limit",
                    msg: UNIT_EXP_ERROR.into(),
                    hint: None,
                    span,
                });
            }
            let (factor, unit, _) = reg
                .normalize(scale, unit)
                .map_err(|e| number_error(e, text, span))?;
            let v = digits
                .build(shift, &factor)
                .map_err(|e| number_error(e, text, span))?;
            let n = crate::value::Num {
                v,
                unit,
                hint,
                exact: true,
            };
            let n = match &key {
                Some(key) => share_literal(key, n),
                None => Rc::new(n),
            };
            Ok((n, pair))
        })
    }
}

thread_local! {
    /// Large number literals by how they were written (number, then units),
    /// while something holds them.
    static LARGE: RefCell<HashMap<String, Weak<Num>>> = RefCell::new(HashMap::new());
}

/// Numbers with more bits than this are kept once, however many
/// expressions write them (§14.6: shared, not copied).
const LARGE_BITS: u64 = 4096;

/// The large number literal written as `key`, if one is held.
fn shared_literal(key: &str) -> Option<Rc<Num>> {
    LARGE.with(|l| l.borrow().get(key).and_then(Weak::upgrade))
}

/// `n`, written as `key`: a large one is kept, without spare capacity, for
/// the next expression that writes it.
fn share_literal(key: &str, n: Num) -> Rc<Num> {
    if n.v.numer().bits().max(n.v.denom().bits()) <= LARGE_BITS {
        return Rc::new(n);
    }
    let n = Rc::new(Num {
        v: crate::num::R::new_raw(n.v.numer().clone(), n.v.denom().clone()),
        ..n
    });
    LARGE.with(|l| {
        let mut l = l.borrow_mut();
        // Forget the ones nothing holds any more, now and then.
        if l.len() >= 64 && l.len().is_power_of_two() {
            l.retain(|_, w| w.strong_count() > 0);
        }
        l.insert(key.to_string(), Rc::downgrade(&n));
    });
    n
}

fn unknown_unit(reg: &Registry, name: &str, span: Span) -> ParseError {
    let sugg = reg.suggest(name);
    // `m2`, also how `m²` reads (NFKC): a known unit and a power.
    let base = name.trim_end_matches(|c: char| c.is_ascii_digit());
    let power = base.len() < name.len()
        && reg
            .resolve(base)
            .is_some_and(|canon| !reg.is_currency(canon));
    ParseError {
        code: "unknown-unit",
        msg: format!("unknown unit `{}`", crate::text::brief(name)),
        hint: if let Some(h) = reg.withdrawn(name) {
            Some(h)
        } else if power {
            Some(format!(
                "for a power, write `{base}^{}`",
                &name[base.len()..]
            ))
        } else if name == "percent" {
            Some("write `%`".into())
        } else if sugg.is_empty() {
            Some(format!(
                "declare it with `unit {name}`, or check the spelling"
            ))
        } else {
            Some(format!(
                "did you mean {}?",
                sugg.iter()
                    .map(|s| format!("`{s}`"))
                    .collect::<Vec<_>>()
                    .join(", ")
            ))
        },
        span,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::num::int;

    fn p(s: &str) -> Node {
        let e = parse_expression(s, &Registry::new()).unwrap_or_else(|e| panic!("{s}: {}", e.msg));
        e.root_node().clone()
    }

    #[test]
    fn a_misplaced_underscore_is_an_invalid_number_with_a_hint() {
        let e = parse_expression("1__2", &Registry::new()).unwrap_err();
        assert_eq!((e.code, e.msg.as_str()), ("parse", "invalid number `1__2`"));
        assert_eq!(
            e.hint.as_deref(),
            Some("`_` goes only between two digits: `1_000`")
        );
    }

    #[test]
    fn a_bracket_open_at_the_end_is_unclosed_at_the_bracket() {
        for (src, msg, at) in [
            ("SUM(1, 2", "unclosed `(`", 3),
            ("SUM(1, ", "unclosed `(`", 3),
            ("(1 + [2, (3)", "unclosed `[`", 5),
            ("f(g(1)", "unclosed `(`", 1),
            ("t[1", "unclosed `[`", 1),
        ] {
            let e = perr_of(src);
            assert_eq!((e.msg.as_str(), e.span.0), (msg, at), "{src}");
        }
        assert_eq!(perr_of("(1 + -").msg, "unclosed `(`");
        assert_eq!(perr_of("SUM(1 2)").msg, "expected `)`, found number `2`");
    }

    #[test]
    fn a_comma_in_arguments_ends_a_sort_or_select_list() {
        let args = |s: &str| match p(s) {
            Node::Call(c, _) => c.args.len(),
            Node::List(items, _) => items.len(),
            other => panic!("{s}: {other:?}"),
        };
        assert_eq!(args("ROWS(t sort by a desc, n)"), 2);
        assert_eq!(args("IF(c, t select a, b)"), 3);
        assert_eq!(args("[t select a, b]"), 2);
        assert_eq!(args("ROWS((t select a, b))"), 1);
        assert_eq!(args("ROWS(x[t select a, b])"), 1);
        assert!(matches!(p("t select a, b"), Node::Select(..)));
        assert!(matches!(p("t sort by a, b desc"), Node::Sort(..)));
    }

    #[test]
    fn selecting_a_column_twice_is_a_duplicate_name() {
        let e = perr_of("t select plan, plan");
        assert_eq!(
            (e.code, e.msg.as_str(), e.span),
            (
                "duplicate-name",
                "column `plan` is selected twice",
                (15, 19)
            )
        );
    }

    #[test]
    fn precedence() {
        assert!(matches!(p("-2^2"), Node::Neg(..)));
        assert!(matches!(p("a ?? 0 + b ?? 0"), Node::Bin(BinOp::Add, ..)));
        assert!(matches!(p("x ?? -1"), Node::Coalesce(..)));
        assert!(matches!(p("a + b to km"), Node::To { .. }));
        assert!(matches!(
            p("\"x\" & total to EUR"),
            Node::Bin(BinOp::Cat, ..)
        ));
        assert!(matches!(
            p("t where seats > limit limit 5"),
            Node::Limit(..)
        ));
        assert!(parse_expression("a to km + b to km", &Registry::new()).is_err());
        assert!(parse_expression("a = b", &Registry::new()).is_err());
        assert!(parse_expression("a < b < c", &Registry::new()).is_err());
    }

    #[test]
    fn units() {
        let lit = |s: &str| {
            let e = parse_expression(s, &Registry::new()).unwrap();
            match e.root_node() {
                Node::Num(k, _) => e.num(*k).clone(),
                n => panic!("{n:?}"),
            }
        };
        assert_eq!(
            lit("29 USD/month").unit,
            Unit(vec![("USD".into(), 1), ("month".into(), -1)])
        );
        let n = lit("4%/month");
        assert_eq!(n.hint, Hint::Percent);
        assert_eq!(n.unit, Unit(vec![("month".into(), -1)]));
        assert_eq!(lit("12 months").unit, Unit::single("month"));
        assert!(matches!(p("20 days/2"), Node::Bin(BinOp::Div, ..)));
        assert_eq!(
            parse_expression("5 kmh", &Registry::new())
                .unwrap_err()
                .code,
            "unknown-unit"
        );
    }

    #[test]
    fn every_name_in_a_literal_unit_must_be_a_unit() {
        let reg = Registry::new();
        let src = "100 USD/users";
        let e = parse_expression(src, &reg).unwrap_err();
        assert_eq!((e.code, e.span), ("unknown-unit", (8, 13)));
        assert_eq!(e.msg, "unknown unit `users`");
        let known = |n: &str| (n == "users").then_some("value");
        let e = parse_known(src, 0, &reg, false, &known).unwrap_err();
        assert_eq!(
            e.hint.as_deref(),
            Some("to divide by the value `users`, write `100 USD / users`")
        );
        let e = parse_known("2 h*rate", 0, &reg, false, &|n| {
            (n == "rate").then_some("value")
        })
        .unwrap_err();
        assert_eq!(
            e.hint.as_deref(),
            Some("to multiply by the value `rate`, write `2 h * rate`")
        );
        let e = parse_known("100 USD/users^2", 0, &reg, false, &known).unwrap_err();
        assert_eq!(
            e.hint.as_deref(),
            Some("to divide by the value `users`, write `100 USD / users^2`")
        );
        // With a space, or a number after the operator, it is arithmetic.
        assert!(matches!(p("100 USD / users"), Node::Bin(BinOp::Div, ..)));
        assert!(matches!(p("20 days/2"), Node::Bin(BinOp::Div, ..)));
    }

    #[test]
    fn repeated_dimensions_in_a_literal_combine_into_the_first_unit() {
        let reg = Registry::new();
        let lit = |s: &str| {
            let e = parse_expression(s, &reg).unwrap();
            match e.root_node() {
                Node::Num(k, _) => e.num(*k).clone(),
                n => panic!("{n:?}"),
            }
        };
        let lit = |s: &str| {
            let n = lit(s);
            (n.v.clone(), n.unit.clone())
        };
        let n = lit("1 km*m");
        assert_eq!(
            n,
            (
                crate::num::parse_decimal("0.001").unwrap(),
                Unit(vec![("km".into(), 2)])
            )
        );
        let n = lit("3 h/min");
        assert_eq!(n, (int(180), Unit::none()));
        let n = lit("2 USD/month*year");
        assert_eq!(n, (int(24), Unit::single("USD")));
    }

    fn perr_of(s: &str) -> ParseError {
        parse_expression(s, &Registry::new()).expect_err(s)
    }

    #[test]
    fn a_whole_row_after_a_grid_name_says_where_it_is_written() {
        let e = perr_of("SUM(g.1:1)");
        assert_eq!(e.msg, "expected a name after `.`");
        assert_eq!(
            e.hint.as_deref(),
            Some(
                "a whole row is written only inside its grid; from outside, name its \
                 cells, e.g. `grid.A1:D1`"
            )
        );
        assert_eq!(e.span, (6, 8));
    }

    #[test]
    fn a_lex_error_anywhere_wins_over_a_parse_error() {
        // Tokens are lexed as the parser goes; the reported error is still
        // the text's first lex error, as if it had been lexed up front.
        for (src, msg, span) in [
            ("1 + ) 2 3 4 \"abc", "unterminated string", (12, 13)),
            (") 1 2 3 # 2", "unexpected character `#`", (8, 9)),
            (
                "1 2 3 4 2026-02-30",
                "2026-02-30 is not a valid date",
                (8, 18),
            ),
        ] {
            let e = perr_of(src);
            assert!(e.msg.starts_with(msg), "{src}: {}", e.msg);
            assert_eq!(e.span, span, "{src}");
        }
        assert_eq!(
            parse_from("x = 1 +", 3, &Registry::new()).unwrap_err().msg,
            "expected a value"
        );
    }

    #[test]
    fn number_literals_beyond_the_limits_are_limit_errors() {
        let e = perr_of("2 * 1e999999");
        assert_eq!(e.code, "limit");
        assert_eq!(e.msg, "number is out of range (beyond 10^10000)");
        assert_eq!(e.span, (4, 12));
        let e = perr_of("1.5e-9223372036854775808");
        assert_eq!(e.code, "limit");
        assert_eq!(e.msg, "number is out of range (below 10^-10000)");
        let e = perr_of(&"1".repeat(1001));
        assert_eq!(e.code, "limit");
        assert_eq!(e.msg, "number has more than 1,000 digits");
        assert_eq!(e.span, (0, 1001));
    }

    #[test]
    fn text_literals_longer_than_ten_million_characters_are_limit_errors() {
        let ok = format!("\"{}\"", "é".repeat(10_000_000));
        assert!(parse_expression(&ok, &Registry::new()).is_ok());
        let long = format!("1 & \"{}\"", "a".repeat(10_000_001));
        let Err(e) = parse_expression(&long, &Registry::new()) else {
            panic!("a text of 10,000,001 characters parses")
        };
        assert_eq!(e.code, "limit");
        assert_eq!(e.msg, "text longer than 10,000,000 characters");
        assert_eq!(e.span, (4, long.len()));
    }

    /// Parses `src` allowing at most `n` items in a list or a call.
    fn parse_with_max_items(src: &str, n: usize) -> PResult<Expr> {
        let reg = Registry::new();
        let mut p = Parser::new(src, 0, &reg, &|_| None);
        p.max_items = n;
        p.whole_expression()
    }

    #[test]
    fn lists_and_calls_of_more_than_ten_million_items_are_limit_errors() {
        assert_eq!(MAX_ITEMS, 10_000_000);
        assert!(parse_with_max_items("[1, 2, 3]", 3).is_ok());
        for src in ["[1, 2, 3, 4 + 4]", "SUM(1, 2, 3, 4 + 4)"] {
            let e = parse_with_max_items(src, 3).expect_err(src);
            assert_eq!(e.code, "limit");
            assert_eq!(e.msg, "more than 3 items");
            assert_eq!(&src[e.span.0..e.span.1], "4 + 4");
        }
    }

    #[test]
    fn a_large_number_literal_is_shared_by_every_expression_that_writes_it() {
        let reg = Registry::new();
        let lit = |src: &str| {
            let e = parse_expression(src, &reg).unwrap();
            let Node::Num(k, _) = e.root_node() else {
                panic!("{src} is a number")
            };
            e.num(*k).clone()
        };
        let (a, b) = (lit("1e10000"), lit("1e10000"));
        assert!(Rc::ptr_eq(&a, &b));
        assert!(!Rc::ptr_eq(&a, &lit("1e9999")));
        assert!(!Rc::ptr_eq(&lit("1e10000%"), &a));
        // A unit means what the file declares: not shared beyond it.
        assert!(!Rc::ptr_eq(&lit("1e10000 m"), &lit("1e10000 m")));
        // Small ones are cheap to make again.
        assert!(!Rc::ptr_eq(&lit("12"), &lit("12")));
    }

    #[test]
    fn scaling_a_literal_past_the_range_is_a_limit_error() {
        for (src, msg) in [
            ("1e-10000%", "below 10^-10000"),
            ("1e-9999‰", "below 10^-10000"),
            ("1e-10000 bp", "below 10^-10000"),
            ("1e10000 km/m", "beyond 10^10000"),
        ] {
            let e = perr_of(src);
            assert_eq!(e.code, "limit", "{src}");
            assert_eq!(e.msg, format!("number is out of range ({msg})"), "{src}");
        }
        assert!(parse_expression("1e-9998%", &Registry::new()).is_ok());
        assert!(parse_expression("1e10000 km", &Registry::new()).is_ok());
    }

    #[test]
    fn only_the_scaled_value_has_to_be_in_range() {
        // The written number is beyond 10^10000; the value isn't.
        for src in ["1e10002%", "1e10003‰", "1e10001 bp"] {
            assert!(parse_expression(src, &Registry::new()).is_ok(), "{src}");
        }
        assert_eq!(perr_of("1.1e10002%").code, "limit");
        assert_eq!(perr_of("1e999999%").code, "limit");
    }

    #[test]
    fn a_bad_date_token_is_a_parse_error_with_a_hint() {
        let e = perr_of("2026-1-5 + 1");
        assert_eq!(e.code, "parse");
        assert_eq!(e.msg, "dates are written YYYY-MM-DD: 2026-01-05");
        assert_eq!(e.span, (0, 8));
        assert_eq!(
            e.hint.as_deref(),
            Some("for subtraction, put spaces around `-`: 2026 - 1 - 5")
        );
    }

    /// Runs `f` on a thread with a CLI-sized stack: deep expressions need it.
    fn big_stack<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> T {
        std::thread::Builder::new()
            .stack_size(crate::STACK_SIZE)
            .spawn(f)
            .unwrap()
            .join()
            .unwrap()
    }

    #[test]
    fn brackets_nest_at_most_256_deep() {
        big_stack(|| {
            let ok = format!("{}1{}", "(".repeat(256), ")".repeat(256));
            assert!(parse_expression(&ok, &Registry::new()).is_ok());
            let deep = format!("{}1{}", "(".repeat(257), ")".repeat(257));
            let e = perr_of(&deep);
            assert_eq!(e.code, "limit");
            assert_eq!(e.msg, "expression is nested more than 256 deep");
            assert_eq!(e.span, (256, 257));
        });
    }

    #[test]
    fn unary_chains_calls_and_powers_count_towards_the_nesting_limit() {
        big_stack(|| {
            for deep in [
                format!("{}1", "-".repeat(300)),
                format!("{}1", "+".repeat(300)),
                format!("{}true", "not ".repeat(300)),
                format!("{}1", "2^".repeat(300)),
                format!("{}1{}", "ABS(".repeat(300), ")".repeat(300)),
                format!("{}1{}", "[".repeat(300), "]".repeat(300)),
                format!("x{}", "[1".repeat(300) + &"]".repeat(300)),
            ] {
                assert_eq!(perr_of(&deep).code, "limit", "{}", &deep[..20]);
            }
            assert!(parse_expression(&format!("{}1", "-".repeat(256)), &Registry::new()).is_ok());
        });
    }

    #[test]
    fn a_million_term_chain_parses_and_drops_on_a_small_stack() {
        let src = format!("{}1", "1+".repeat(999_999));
        std::thread::Builder::new()
            .stack_size(2 << 20)
            .spawn(move || {
                let e = parse_expression(&src, &Registry::new()).unwrap();
                assert_eq!(e.span(), (0, src.len()));
                drop(e);
            })
            .unwrap()
            .join()
            .unwrap();
    }

    #[test]
    fn unit_exponents_are_within_100() {
        let t = std::time::Instant::now();
        for src in [
            "1 m^101",
            "1 bp^20000",
            "1 m^2147483647",
            "1 m^99999999999999999999",
            "1 USD/m^-101",
            "2 to m^101",
            "1 m^100*m^100",
            "2 to m^60*m^60",
        ] {
            let e = perr_of(src);
            assert_eq!(e.code, "limit", "{src}");
            assert_eq!(
                e.msg, "unit exponent is out of range (beyond ±100)",
                "{src}"
            );
        }
        assert!(t.elapsed().as_millis() < 200);
        assert!(parse_expression("1 m^100 + 1 m^-100 * 0", &Registry::new()).is_ok());
    }

    #[test]
    fn a_unit_with_a_trailing_power_hints_the_exponent() {
        // `m²` is the name `m2` (NFKC); the exponent is written `^2`.
        let reg = Registry::new();
        for src in ["2 m\u{b2}", "2 m2"] {
            let e = parse_expression(src, &reg).unwrap_err();
            assert_eq!(e.msg, "unknown unit `m2`", "{src}");
            assert_eq!(e.hint.as_deref(), Some("for a power, write `m^2`"), "{src}");
        }
        // A currency and a number is more likely a missing space.
        let e = parse_expression("2 USD5", &reg).unwrap_err();
        assert!(e.hint.unwrap().starts_with("did you mean"));
    }
}
