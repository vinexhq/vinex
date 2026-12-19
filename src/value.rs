//! Runtime values, display rules (§11.2) and JSON encoding (§14.3).

use crate::dates;
use crate::num::{self, R};
use crate::text::escaped_at;
use crate::units::{Registry, Unit};
use num_traits::{One, Zero};
use serde_json::{json, Value as Json};
use std::cell::OnceCell;
use std::collections::HashMap;
use std::rc::Rc;

/// How a dimensionless number is shown (§8.2): `7%`, `5‰`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Hint {
    #[default]
    None,
    Percent,
    PerMille,
}

impl Hint {
    pub fn is_some(self) -> bool {
        self != Hint::None
    }
    /// What the number is multiplied by when shown: 100 or 1000.
    pub fn scale(self) -> i64 {
        match self {
            Hint::PerMille => 1000,
            _ => 100,
        }
    }
    pub fn symbol(self) -> &'static str {
        match self {
            Hint::None => "",
            Hint::Percent => "%",
            Hint::PerMille => "‰",
        }
    }
    /// JSON `display_hint`.
    pub fn name(self) -> Option<&'static str> {
        match self {
            Hint::None => None,
            Hint::Percent => Some("percent"),
            Hint::PerMille => Some("permille"),
        }
    }
    /// The hint `+` and `-` keep: both sides' when they agree, a percent
    /// when both have one, otherwise none.
    pub fn join(self, other: Hint) -> Hint {
        match (self, other) {
            (a, b) if a == b => a,
            (Hint::None, _) | (_, Hint::None) => Hint::None,
            _ => Hint::Percent,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Num {
    pub v: R,
    pub unit: Unit,
    /// Percent or per mille display hint (§8.2).
    pub hint: Hint,
    pub exact: bool,
}

impl Num {
    pub fn plain(v: R) -> Num {
        Num {
            v,
            unit: Unit::none(),
            hint: Hint::None,
            exact: true,
        }
    }
    pub fn with_unit(v: R, unit: Unit) -> Num {
        Num {
            v,
            unit,
            hint: Hint::None,
            exact: true,
        }
    }
    /// Rounds oversized exact values to 34 significant digits (§8.1).
    pub fn checked(mut self) -> Num {
        if num::too_big(&self.v) {
            self.v = num::round_sig(&self.v, num::SIG_DIGITS);
            self.exact = false;
        }
        self
    }
}

/// Where an error started: (source index, byte span).
pub type Origin = Option<(usize, (usize, usize))>;

/// What an error is: its code, message, hint and where it started.
#[derive(Clone, Debug, PartialEq)]
pub struct ErrInfo {
    pub code: &'static str,
    pub msg: String,
    pub hint: Option<String>,
    pub origin: Origin,
    /// It wins at the point of reading, like `cycle` and `unknown-name`: a
    /// static `ref` error (§12.2).
    pub wins: bool,
    /// The argument, by index, that must be a whole number and isn't: the
    /// evaluator writes the hint to round it, with its source (§13.4).
    pub round_arg: Option<usize>,
}

/// A place an error passed through on its way to a value (§12.2 `cause`).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Frame {
    /// A top-level value, by index.
    Value(u32),
    /// A table cell: table, row, column.
    Cell(u32, u32, u32),
    /// A grid cell: grid, row, column.
    GridCell(u32, u32, u32),
    /// A call to a user function the error came back from.
    Call(Rc<CallSite>),
}

/// Where a user function was called: its name, and the call's source and
/// byte offset.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct CallSite {
    pub name: String,
    pub src: usize,
    pub at: usize,
}

/// An error value: what it is, and the places it passed through, nearest
/// first. Each place is one shared link prepended to the chain below it
/// (O(1) per value, cell or call), so error values stay shared however many
/// read them; each link keeps the place nearest the origin that output
/// shows, so the frames shown are found in O(20) however long the chain.
#[derive(Clone)]
pub struct VxError {
    info: Rc<ErrInfo>,
    link: Option<Link>,
}

#[derive(Clone)]
struct Link {
    frame: Frame,
    /// The error as it was before passing through `frame`.
    next: Rc<VxError>,
    /// Frames in the chain, this one included.
    len: usize,
    /// In a chain of more than [`CAUSE_END`] frames, the link that many
    /// frames from the origin: the frames from there down are shown.
    end: Option<Rc<VxError>>,
}

/// The most frames of a chain shown nearest the reported value, and nearest
/// the origin (§12.2).
pub const CAUSE_END: usize = 10;

impl VxError {
    pub fn new(code: &'static str, msg: String, hint: Option<String>, origin: Origin) -> VxError {
        VxError {
            info: Rc::new(ErrInfo {
                code,
                msg,
                hint,
                origin,
                wins: false,
                round_arg: None,
            }),
            link: None,
        }
    }

    /// `e` having passed through `frame`.
    pub fn through(e: &Rc<VxError>, frame: Frame) -> Rc<VxError> {
        let below = e.cause_len();
        let end = match &e.link {
            _ if below == CAUSE_END => Some(e.clone()),
            Some(l) if below > CAUSE_END => l.end.clone(),
            _ => None,
        };
        Rc::new(VxError {
            info: e.info.clone(),
            link: Some(Link {
                frame,
                next: e.clone(),
                len: below + 1,
                end,
            }),
        })
    }

    /// How many places the error passed through.
    pub fn cause_len(&self) -> usize {
        self.link.as_ref().map_or(0, |l| l.len)
    }

    /// The nearest place it passed through.
    pub fn head(&self) -> Option<&Frame> {
        self.link.as_ref().map(|l| &l.frame)
    }

    /// The error as it was before its nearest place.
    pub fn below_head(e: &Rc<VxError>) -> Rc<VxError> {
        match &e.link {
            Some(l) if Rc::ptr_eq(&l.next.info, &e.info) => l.next.clone(),
            Some(l) => Rc::new(VxError {
                info: e.info.clone(),
                link: l.next.link.clone(),
            }),
            None => e.clone(),
        }
    }

    /// The frames shown (§12.2): every one of a chain of up to 20, else the
    /// 10 nearest the value and the 10 nearest the origin; and how many are
    /// left out between them.
    pub fn cause(&self) -> (Vec<&Frame>, usize) {
        let len = self.cause_len();
        fn walk(from: &VxError, n: usize) -> Vec<&Frame> {
            let mut out = Vec::with_capacity(n);
            let mut at = from;
            while let (Some(l), true) = (&at.link, out.len() < n) {
                out.push(&l.frame);
                at = &l.next;
            }
            out
        }
        if len <= 2 * CAUSE_END {
            return (walk(self, len), 0);
        }
        let mut frames = walk(self, CAUSE_END);
        let end = self.link.as_ref().and_then(|l| l.end.as_deref());
        frames.extend(end.map(|e| walk(e, CAUSE_END)).unwrap_or_default());
        (frames, len - 2 * CAUSE_END)
    }
}

impl std::ops::Deref for VxError {
    type Target = ErrInfo;
    fn deref(&self) -> &ErrInfo {
        &self.info
    }
}

impl std::ops::DerefMut for VxError {
    fn deref_mut(&mut self) -> &mut ErrInfo {
        Rc::make_mut(&mut self.info)
    }
}

/// Errors are equal when they are the same error, wherever they passed.
impl PartialEq for VxError {
    fn eq(&self, other: &VxError) -> bool {
        Rc::ptr_eq(&self.info, &other.info) || self.info == other.info
    }
}

impl std::fmt::Debug for VxError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("VxError")
            .field("info", &self.info)
            .field("cause_len", &self.cause_len())
            .finish()
    }
}

/// A chain of millions of links is dropped one link at a time.
impl Drop for VxError {
    fn drop(&mut self) {
        let mut next = self.link.take().map(|l| l.next);
        while let Some(e) = next {
            next = match Rc::try_unwrap(e) {
                Ok(mut e) => e.link.take().map(|l| l.next),
                Err(_) => None,
            };
        }
    }
}

/// How deep values nested in lists, rows and tables are shown and read for
/// output: the nesting limit of an expression (§4.5). Deeper values come
/// only from declarations that nest each other.
pub const SHOWN_DEPTH: usize = 256;

/// The longest text a value may hold, in characters (§14.6): a structural
/// limit, checked before the text is built.
pub const MAX_TEXT: usize = 10_000_000;

/// The `limit` error of a text longer than [`MAX_TEXT`].
pub fn text_limit_error() -> Value {
    Value::err("limit", TEXT_TOO_LONG)
}

pub const TEXT_TOO_LONG: &str = "text longer than 10,000,000 characters";

/// Whether `parts` together hold more than [`MAX_TEXT`] characters.
pub fn too_long(parts: &[&str]) -> bool {
    let bytes: usize = parts.iter().map(|p| p.len()).sum();
    // A character takes 1 to 4 bytes.
    bytes > MAX_TEXT
        && (bytes > 4 * MAX_TEXT
            || parts.iter().map(|p| p.chars().count()).sum::<usize>() > MAX_TEXT)
}

/// The rows of a declared table a table value shows, in order.
#[derive(Clone, Debug, PartialEq)]
pub enum Rows {
    /// The first `n` rows.
    First(usize),
    /// These rows.
    Picked(Rc<Vec<usize>>),
}

impl Rows {
    pub fn len(&self) -> usize {
        match self {
            Rows::First(n) => *n,
            Rows::Picked(r) => r.len(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// The declared row shown at position `i`.
    pub fn get(&self, i: usize) -> usize {
        match self {
            Rows::First(_) => i,
            Rows::Picked(r) => r[i],
        }
    }
}

/// A table value: a view of some rows and columns of a declared table
/// (§9.6). Its cells are read only when something uses them; once read,
/// they are kept in `cells`.
#[derive(Clone, Debug, PartialEq)]
pub struct TableVal {
    /// The declared table.
    pub table: usize,
    /// Column names, and each one's column in the declared table.
    pub cols: Rc<Vec<String>>,
    pub col_idx: Rc<Vec<usize>>,
    pub rows: Rows,
    /// The cells, row by row, once read.
    pub cells: OnceCell<Vec<Vec<Value>>>,
}

impl TableVal {
    /// The row at position `i`, as a row value (its cells not read yet).
    pub fn row(&self, i: usize) -> RowVal {
        RowVal {
            table: self.table,
            row: self.rows.get(i),
            cols: self.cols.clone(),
            col_idx: self.col_idx.clone(),
            vals: OnceCell::new(),
        }
    }

    /// The same columns over other rows.
    pub fn with_rows(&self, rows: Rows) -> TableVal {
        TableVal {
            table: self.table,
            cols: self.cols.clone(),
            col_idx: self.col_idx.clone(),
            rows,
            cells: OnceCell::new(),
        }
    }

    /// The cells once read; none before (the evaluator reads them before
    /// anything that shows or computes with them, unless a resource limit
    /// stopped it: then what is built is dropped for the `resource` error).
    pub fn loaded(&self) -> &[Vec<Value>] {
        debug_assert!(
            self.cells.get().is_some() || crate::limits::exceeded().is_some(),
            "table cells used before reading"
        );
        self.cells.get().map(Vec::as_slice).unwrap_or_default()
    }
}

/// A row value: one row of a declared table, with some of its columns.
#[derive(Clone, Debug, PartialEq)]
pub struct RowVal {
    pub table: usize,
    /// The declared row.
    pub row: usize,
    pub cols: Rc<Vec<String>>,
    pub col_idx: Rc<Vec<usize>>,
    /// The cells, once read.
    pub vals: OnceCell<Vec<Value>>,
}

impl RowVal {
    /// The cells once read (see [`TableVal::loaded`]).
    pub fn loaded(&self) -> &[Value] {
        debug_assert!(
            self.vals.get().is_some() || crate::limits::exceeded().is_some(),
            "row cells used before reading"
        );
        self.vals.get().map(Vec::as_slice).unwrap_or_default()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Num(Rc<Num>),
    Text(String),
    Bool(bool),
    Date(i64),
    Blank,
    Error(Rc<VxError>),
    List(Rc<Vec<Value>>),
    Row(Rc<RowVal>),
    Table(Rc<TableVal>),
    Grid(usize),
}

impl From<Num> for Value {
    fn from(n: Num) -> Value {
        Value::Num(Rc::new(n))
    }
}

impl Value {
    pub fn num(v: R) -> Value {
        Value::from(Num::plain(v))
    }
    pub fn err(code: &'static str, msg: impl Into<String>) -> Value {
        Value::Error(Rc::new(VxError::new(code, msg.into(), None, None)))
    }
    pub fn err_hint(code: &'static str, msg: impl Into<String>, hint: impl Into<String>) -> Value {
        Value::Error(Rc::new(VxError::new(
            code,
            msg.into(),
            Some(hint.into()),
            None,
        )))
    }
    pub fn is_error(&self) -> bool {
        matches!(self, Value::Error(_))
    }
    pub fn type_name(&self) -> &'static str {
        match self {
            Value::Num(_) => "number",
            Value::Text(_) => "text",
            Value::Bool(_) => "bool",
            Value::Date(_) => "date",
            Value::Blank => "blank",
            Value::Error(_) => "error",
            Value::List(_) => "list",
            Value::Row(_) => "row",
            Value::Table(_) => "table",
            Value::Grid(_) => "grid",
        }
    }
}

/// Drops `values` without recursing as deep as they nest: values that hold
/// each other (`v2 = [v1]`, …) nest without limit, and dropping the
/// outermost would free them one inside the other.
pub fn drop_flat(mut values: Vec<Value>) {
    while let Some(v) = values.pop() {
        // A container dropped here is the last owner of what it holds only
        // after its contents have moved onto the stack.
        match v {
            Value::List(items) => {
                if let Ok(items) = Rc::try_unwrap(items) {
                    values.extend(items);
                }
            }
            Value::Row(r) => {
                if let Ok(r) = Rc::try_unwrap(r) {
                    values.extend(r.vals.into_inner().into_iter().flatten());
                }
            }
            Value::Table(t) => {
                if let Ok(t) = Rc::try_unwrap(t) {
                    values.extend(t.cells.into_inner().into_iter().flatten().flatten());
                }
            }
            _ => {}
        }
    }
}

/// Formats a number with the display rules in §11.2.
pub fn fmt_num(n: &Num, reg: &Registry) -> String {
    // A plain whole number, the commonest kind: its digits, grouped.
    if !n.hint.is_some() && n.unit.is_none() && n.v.denom().is_one() {
        if let Some(i) = num_traits::ToPrimitive::to_i64(n.v.numer()) {
            let digits = num::group_thousands(&i.unsigned_abs().to_string());
            return if i < 0 { format!("-{digits}") } else { digits };
        }
    }
    if n.hint.is_some() {
        // Unreduced: display divides once and never needs a gcd.
        let v = R::new_raw(n.v.numer() * n.hint.scale(), n.v.denom().clone());
        let s = shown(&v, Style::Percent);
        let per = match reg.display_per(&n.unit) {
            Some(per) => per,
            None if n.unit.is_none() => String::new(),
            None => format!(" {}", reg.display(&n.unit)),
        };
        return format!("{s}{}{per}", n.hint.symbol());
    }
    let currency = n
        .unit
        .0
        .iter()
        .find(|(u, e)| *e > 0 && reg.is_currency(u))
        .and_then(|(u, _)| reg.def(u).minor);
    let s = shown(&n.v, currency.map_or(Style::Plain, Style::Currency));
    if n.unit.is_none() {
        return s;
    }
    let is_one = s == "1" || s == "-1";
    format!("{s} {}", reg.display_plural(&n.unit, is_one))
}

/// How the digits of a shown number are chosen (§11.2).
#[derive(Clone, Copy)]
enum Style {
    /// 4 decimals, or 6 significant digits when that shows more.
    Plain,
    /// The minor unit's decimals, none for a whole amount.
    Currency(u32),
    /// Up to 2 decimals, trailing zeros trimmed (percent and per mille).
    Percent,
}

/// Magnitudes from 10^21, and non-zero ones below 10^-6, are shown in
/// scientific form (§11.2).
const SCI_FROM: i64 = 21;
const SCI_BELOW: i64 = -6;

/// The digits of a shown number `v` (already scaled for `%`/`‰`). Works
/// from `v`'s decimal exponent, so a value near 10^±10000 never formats
/// all its digits.
fn shown(v: &R, style: Style) -> String {
    if v.is_zero() {
        return "0".into();
    }
    let e = num::floor_log10(v);
    let small = match style {
        Style::Plain => false,
        Style::Currency(d) => small(v, d, e),
        Style::Percent => small(v, 2, e),
    };
    // The decimals the plain form shows.
    let dp = match style {
        _ if small => sig3_dp(e),
        Style::Plain if e >= 0 => 4,
        Style::Plain => (5 - e).max(4) as u32,
        Style::Currency(d) => d,
        Style::Percent => 2,
    };
    // The shown number's magnitude decides the form: rounding can carry a
    // value just below 10^21 or 10^-6 up to it (one more digit at most).
    let shown_e = if e == SCI_FROM - 1 || e == SCI_BELOW - 1 {
        let q = num::round_scaled(v, dp);
        if q.is_zero() {
            e
        } else {
            q.to_string().len() as i64 - 1 - dp as i64
        }
    } else {
        e
    };
    if !(SCI_BELOW..SCI_FROM).contains(&shown_e) {
        return num::scientific(v, if small { 3 } else { 6 });
    }
    if small {
        return fmt_decimal(v, dp, true);
    }
    match style {
        Style::Plain => fmt_decimal(v, dp, true),
        Style::Currency(d) if (num::round_scaled(v, d) % num::pow10(d)).is_zero() => {
            fmt_decimal(v, 0, true)
        }
        Style::Currency(d) => fmt_decimal(v, d, false),
        Style::Percent => fmt_decimal(v, 2, true),
    }
}

/// Whether a non-zero amount `v` (decimal exponent `e`) shown with `d`
/// decimals (a currency's minor unit, or a percent's 2) is small enough
/// that `d` decimals would show it as 0 or with one significant digit, and
/// rounding to them changes it (§11.2). A value that rounds up to
/// `10^(1-d)` at three digits isn't small.
fn small(v: &R, d: u32, e: i64) -> bool {
    let below = 1 - d as i64;
    let dp = sig3_dp(e);
    e < below
        && (e < below - 1 || num::round_scaled(v, dp) < num::pow10((below + dp as i64) as u32))
        && !(v.numer() * num::pow10(d) % v.denom()).is_zero()
}

/// Decimals that show three significant digits of a number whose decimal
/// exponent is `e`.
fn sig3_dp(e: i64) -> u32 {
    (2 - e).max(0) as u32
}

/// `dp` decimals with `,` grouping; trailing zeros trimmed when `trim`.
pub fn fmt_decimal(v: &R, dp: u32, trim: bool) -> String {
    let (neg, ip, fp) = num::fixed_parts(v, dp);
    let fp = if trim {
        fp.trim_end_matches('0').to_string()
    } else {
        fp
    };
    let is_zero = ip.chars().all(|c| c == '0') && fp.chars().all(|c| c == '0');
    let mut s = String::new();
    if neg && !is_zero {
        s.push('-');
    }
    s.push_str(&num::group_thousands(&ip));
    if !fp.is_empty() {
        s.push('.');
        s.push_str(&fp);
    }
    s
}

/// `s` with control, reordering, tag and invisible characters shown as
/// `\u{1b}`-style escapes, except emoji joiners and selectors inside an emoji
/// ([`crate::text::escape`]), so output never carries them raw (SPEC §11,
/// §14.6).
pub fn escape_controls(s: &str) -> std::borrow::Cow<'_, str> {
    crate::text::escape(s)
}

pub fn quote(s: &str) -> String {
    quote_within(s, usize::MAX)
}

/// `s` quoted, escapes and all, while it fits in `cap` bytes; past that,
/// cut after the last whole character or escape that fits, with `…` for
/// the closing quote.
fn quote_within(s: &str, cap: usize) -> String {
    let mut out = String::from("\"");
    let mut buf = [0; 4];
    for (i, c) in s.char_indices() {
        let escape;
        let piece = match c {
            '"' => "\\\"",
            '\\' => "\\\\",
            '\n' => "\\n",
            '\t' => "\\t",
            c if escaped_at(s, i, c) => {
                escape = crate::text::escaped_char(c);
                escape.as_str()
            }
            c => c.encode_utf8(&mut buf),
        };
        if out.len() + piece.len() > cap {
            out.push('…');
            return out;
        }
        out.push_str(piece);
    }
    out.push('"');
    out
}

/// Display text for annotations and CLI output. A row shows its cells, but
/// a row of a table already being shown around it (a table holding itself)
/// shows as `row (…)`. Lists, rows and tables nested more than
/// [`SHOWN_DEPTH`] levels deep show as `…`.
pub fn display(v: &Value, reg: &Registry) -> String {
    display_around(v, reg, &[])
}

/// [`display`] of a value shown inside rows or tables of the declared
/// tables `around` (a cell of table `t`: `&[t]`).
pub fn display_around(v: &Value, reg: &Registry, around: &[usize]) -> String {
    let mut out = Shown {
        text: String::new(),
        cap: usize::MAX,
        seen: HashMap::new(),
    };
    write_display(&mut out, v, reg, 0, &mut around.to_vec());
    out.text
}

/// The display of `v` in a message: cut with `…` after about 1,000 bytes.
pub fn display_brief(v: &Value, reg: &Registry) -> String {
    const BRIEF: usize = 1000;
    let mut out = Shown {
        text: String::new(),
        cap: BRIEF,
        seen: HashMap::new(),
    };
    write_display(&mut out, v, reg, 0, &mut Vec::new());
    if out.cut() {
        let mut at = BRIEF;
        while !out.text.is_char_boundary(at) {
            at -= 1;
        }
        out.text.truncate(at);
        out.text.push('…');
    }
    out.text
}

/// The display of `v`, cut with `…` after `chars` characters.
pub fn display_within(v: &Value, reg: &Registry, chars: usize) -> String {
    let mut out = Shown {
        text: String::new(),
        cap: 4 * chars,
        seen: HashMap::new(),
    };
    write_display(&mut out, v, reg, 0, &mut Vec::new());
    if let Some((at, _)) = out.text.char_indices().nth(chars) {
        out.text.truncate(at);
        out.text.push('…');
    }
    out.text
}

/// `s` quoted for a message, as [`display_brief`] shows a text: cut with
/// `…` after about 1,000 bytes, without quoting the rest; shown whole, with
/// its closing quote, when it fits.
pub fn quote_brief(s: &str) -> String {
    quote_within(s, 1000)
}

/// [`display_around`] as text (§11.2), or a `limit` error when it would be
/// longer than [`MAX_TEXT`] characters: found before it is built in full.
fn display_text(v: &Value, reg: &Registry, around: &[usize]) -> Result<String, Value> {
    let mut out = Shown {
        text: String::new(),
        cap: 4 * MAX_TEXT,
        seen: HashMap::new(),
    };
    write_display(&mut out, v, reg, 0, &mut around.to_vec());
    if out.cut() || too_long(&[&out.text]) {
        return Err(text_limit_error());
    }
    Ok(out.text)
}

/// Display text being written, the bytes it may hold, and the text of the
/// shared lists already shown (by address, depth and the tables around).
struct Shown {
    text: String,
    cap: usize,
    seen: HashMap<(usize, usize, Vec<usize>), Rc<str>>,
}

impl Shown {
    /// Whether the text went past its cap, or out of memory (§14.6), and
    /// stopped.
    fn cut(&self) -> bool {
        self.text.len() > self.cap || crate::limits::exceeded().is_some()
    }
    fn push(&mut self, c: char) {
        self.text.push(c);
    }
    fn push_str(&mut self, s: &str) {
        // Growing the text must fit in the memory limit.
        let need = self.text.len() + s.len();
        if need > self.text.capacity() && !crate::limits::afford(need.max(2 * self.text.capacity()))
        {
            return;
        }
        // A long piece adds no more than takes the text past its cap.
        let room = self.cap.saturating_sub(self.text.len()).saturating_add(1);
        if s.len() <= room {
            self.text.push_str(s);
        } else {
            let mut at = room;
            while !s.is_char_boundary(at) {
                at += 1;
            }
            self.text.push_str(&s[..at]);
        }
    }
}

fn is_nested(v: &Value) -> bool {
    matches!(v, Value::List(_) | Value::Row(_) | Value::Table(_))
}

#[cfg(test)]
thread_local! {
    /// Values shown by [`write_display`] (for tests).
    static SHOWN: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Appends `v`'s display at `depth` levels of nesting to `out` (one buffer,
/// so deep values take time in proportion to what is shown), inside rows
/// of the tables `around`.
fn write_display(
    out: &mut Shown,
    v: &Value,
    reg: &Registry,
    depth: usize,
    around: &mut Vec<usize>,
) {
    #[cfg(test)]
    SHOWN.with(|n| n.set(n.get() + 1));
    if out.cut() {
        return;
    }
    if depth >= SHOWN_DEPTH && is_nested(v) {
        out.push('…');
        return;
    }
    match v {
        Value::Num(n) => out.push_str(&fmt_num(n, reg)),
        Value::Text(s) => out.push_str(&quote(s)),
        Value::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        Value::Date(d) => out.push_str(&dates::fmt_iso(*d)),
        Value::Blank => out.push_str("blank"),
        Value::Error(e) => {
            out.push('!');
            out.push_str(e.code);
        }
        Value::List(items) => {
            // A list held in several places (`v2 = [v1, v1]`) shows the
            // same each time at the same depth: shown once, then copied, so
            // values that hold each other take time in proportion to their
            // text, not to the number of ways through them. Only a list
            // holding two or more lists, rows or tables can make many ways.
            let branches = items.iter().take(10).filter(|x| is_nested(x)).count();
            let key = (Rc::strong_count(items) > 1 && branches > 1)
                .then(|| (Rc::as_ptr(items) as usize, depth, around.clone()));
            if let Some(text) = key.as_ref().and_then(|k| out.seen.get(k)) {
                let text = text.clone();
                out.push_str(&text);
                return;
            }
            let start = out.text.len();
            out.push('[');
            for (i, x) in items.iter().take(10).enumerate() {
                if i > 0 {
                    out.push_str(", ");
                }
                write_display(out, x, reg, depth + 1, around);
            }
            if items.len() > 10 {
                out.push_str(&format!(", … ({} items)", items.len()));
            }
            out.push(']');
            if let (Some(k), false) = (key, out.cut()) {
                if !crate::limits::afford(out.text.len() - start) {
                    return;
                }
                let text: Rc<str> = out.text[start..].into();
                out.seen.insert(k, text);
            }
        }
        Value::Row(r) if around.contains(&r.table) => out.push_str("row (…)"),
        Value::Row(r) => {
            around.push(r.table);
            out.push_str("row (");
            for (i, (c, x)) in r.cols.iter().zip(r.loaded()).enumerate() {
                if i > 0 {
                    out.push_str(", ");
                }
                out.push_str(c);
                out.push_str(": ");
                write_display(out, x, reg, depth + 1, around);
            }
            out.push(')');
            around.pop();
        }
        Value::Table(t) => out.push_str(&format!(
            "table ({} {})",
            t.rows.len(),
            if t.rows.len() == 1 { "row" } else { "rows" }
        )),
        Value::Grid(_) => out.push_str("grid"),
    }
}

/// Display text inside a cell of declared table `table`: like `display`
/// with `|` written `\|`, but text is bare when it reads back as the same
/// text (§9.3).
pub fn display_cell(v: &Value, reg: &Registry, table: usize) -> String {
    match v {
        Value::Text(s) => text_cell(s, reg),
        Value::Blank => String::new(),
        _ => display_around(v, reg, &[table]).replace('|', "\\|"),
    }
}

/// Text as a table cell: bare when a data cell holding it reads back as the
/// same text, otherwise quoted with escapes; `|` is always `\|`. Quoted when
/// it is empty, holds a control character, starts with `=` or `"` or reads
/// as a row comment (`#` then a space, a tab or nothing), has leading or
/// trailing spaces, or would read as another literal (`12`, `true`).
pub fn text_cell(s: &str, reg: &Registry) -> String {
    let bare = s.replace('|', "\\|");
    let comment = s
        .strip_prefix('#')
        .is_some_and(|r| r.is_empty() || r.starts_with([' ', '\t']));
    let quoted = s.is_empty()
        || crate::text::needs_escape(s)
        || s.starts_with(['=', '"'])
        || comment
        || s.trim() != s
        || bare.replace("\\|", "|") != s
        || crate::doc::parse_data_literal(&bare, reg).is_some();
    if quoted {
        quote(s).replace('|', "\\|")
    } else {
        bare
    }
}

/// What text made from a list or row has found (§12.2): the first error
/// each shared list holds, by its address, depth and the tables around it,
/// so text made from the same list again (`s = x & L` in each of 10,000
/// rows) doesn't look through its items again. Each entry holds a weak
/// reference: the list's address isn't reused while the entry lives.
#[derive(Default)]
pub struct HeldErrors {
    found: std::cell::RefCell<HeldMap>,
}

type HeldMap = HashMap<(usize, usize, Vec<usize>), (std::rc::Weak<Vec<Value>>, Option<Value>)>;

/// The first error a list or row holds, at any depth its display reaches
/// ([`SHOWN_DEPTH`]), every item included (not only the 10 shown). Rows of
/// a table already around aren't looked into, as they show as `row (…)`;
/// tables show as `table (N rows)` and aren't either. Each shared list is
/// looked through once per place it can show differently (`held`), and
/// every item looked at is an evaluation step (§14.6).
pub fn held_error(v: &Value, around: &[usize], held: &HeldErrors) -> Option<Value> {
    fn walk(
        v: &Value,
        depth: usize,
        around: &mut Vec<usize>,
        held: &mut HeldMap,
        steps: &mut u64,
    ) -> Option<Value> {
        if depth >= SHOWN_DEPTH && is_nested(v) {
            return None;
        }
        match v {
            Value::Error(_) => Some(v.clone()),
            Value::List(items) => {
                let key = (Rc::strong_count(items) > 1)
                    .then(|| (Rc::as_ptr(items) as usize, depth, around.clone()));
                if let Some((_, found)) = key.as_ref().and_then(|k| held.get(k)) {
                    return found.clone();
                }
                *steps += items.len() as u64;
                let found = items
                    .iter()
                    .find_map(|x| walk(x, depth + 1, around, held, steps));
                if let Some(k) = key {
                    held.insert(k, (Rc::downgrade(items), found.clone()));
                }
                found
            }
            Value::Row(r) if !around.contains(&r.table) => {
                around.push(r.table);
                *steps += r.cols.len() as u64;
                let found = r
                    .loaded()
                    .iter()
                    .find_map(|x| walk(x, depth + 1, around, held, steps));
                around.pop();
                found
            }
            _ => None,
        }
    }
    match v {
        Value::List(_) | Value::Row(_) => {
            let mut steps = 0;
            let found = walk(
                v,
                0,
                &mut around.to_vec(),
                &mut held.found.borrow_mut(),
                &mut steps,
            );
            // Past the budget, evaluation stops at its next step.
            crate::limits::step(steps);
            found
        }
        _ => None,
    }
}

/// The errors lists hold (§14.4), found once per list however many values
/// hold it.
#[derive(Default)]
pub struct ListErrors {
    /// Lists held by more than one value, by address: the list (kept alive,
    /// so the address stays its), the depth it was looked through from, and
    /// the shallowest error found in it, with how many lists down it sits.
    walked: HashMap<usize, Walked>,
}

/// A shared list looked through: see [`ListErrors::walked`].
type Walked = (Rc<Vec<Value>>, usize, Option<(Value, usize)>);

/// An error found in a list: the path to it (or to the list holding it
/// that was already looked through), the error, and the depth of the list
/// it is an item of.
type Found = (Vec<usize>, Value, usize);

impl ListErrors {
    /// The errors list `v` holds at any depth its display reaches
    /// ([`SHOWN_DEPTH`]), each named by its path from `name`: `x[2]`,
    /// `l[2][2]`. A list already looked through from as shallow a depth is
    /// named once, as a whole, by the path to it (`y[1]`, `w`), with the
    /// shallowest error it holds: each holder costs one name, not a walk,
    /// so the work is linear in the lists' sizes, which building them
    /// already counted (§14.6).
    pub fn find(&mut self, v: &Value, name: &str) -> Vec<(String, Value)> {
        let Value::List(items) = v else {
            return Vec::new();
        };
        let mut found = Vec::new();
        self.walk(items, 0, &mut Vec::new(), &mut found);
        found
            .into_iter()
            .map(|(path, e, _)| {
                let mut n = name.to_string();
                for i in path {
                    n.push_str(&format!("[{i}]"));
                }
                (n, e)
            })
            .collect()
    }

    fn walk(
        &mut self,
        items: &Rc<Vec<Value>>,
        depth: usize,
        path: &mut Vec<usize>,
        found: &mut Vec<Found>,
    ) {
        let ptr = Rc::as_ptr(items) as usize;
        let shared = Rc::strong_count(items) > 1;
        if shared {
            if let Some((_, d, first)) = self.walked.get(&ptr) {
                if *d <= depth {
                    if let Some((e, down)) = first {
                        if depth + down < SHOWN_DEPTH {
                            found.push((path.clone(), e.clone(), depth + down));
                        }
                    }
                    return;
                }
            }
        }
        let start = found.len();
        for (i, x) in items.iter().enumerate() {
            path.push(i + 1);
            match x {
                Value::Error(_) => found.push((path.clone(), x.clone(), depth)),
                Value::List(inner) if depth + 1 < SHOWN_DEPTH => {
                    self.walk(inner, depth + 1, path, found)
                }
                _ => {}
            }
            path.pop();
        }
        if shared {
            let mut first: Option<(Value, usize)> = None;
            for (_, e, at) in &found[start..] {
                if first.as_ref().is_none_or(|(_, down)| at - depth < *down) {
                    first = Some((e.clone(), at - depth));
                }
            }
            self.walked.insert(ptr, (items.clone(), depth, first));
        }
    }
}

/// The text Excel mode makes of a plain number, a bool, a date or a blank
/// (§10.2): the number's General format (`num::general`), `TRUE` or
/// `FALSE`, the date's serial, `""`. `None` for any other value.
pub fn excel_text(v: &Value) -> Option<String> {
    match v {
        Value::Num(n) if n.unit.is_none() => Some(crate::num::general(&n.v)),
        Value::Bool(b) => Some(if *b { "TRUE" } else { "FALSE" }.into()),
        Value::Date(d) => Some(crate::num::general(&crate::num::int(
            crate::dates::excel_serial(*d),
        ))),
        Value::Blank => Some(String::new()),
        _ => None,
    }
}

/// Text for `&` concatenation: numbers use display rules, text is raw; the
/// first error a list or row holds; a `limit` error when it would be
/// longer than [`MAX_TEXT`] characters.
pub fn to_text(v: &Value, reg: &Registry, held: &HeldErrors) -> Result<String, Value> {
    to_text_around(v, reg, &[], held)
}

/// [`to_text`] of a value inside rows or tables of the tables `around`.
pub fn to_text_around(
    v: &Value,
    reg: &Registry,
    around: &[usize],
    held: &HeldErrors,
) -> Result<String, Value> {
    match v {
        Value::Text(s) => Ok(s.clone()),
        Value::Blank => Ok(String::new()),
        _ => match held_error(v, around, held) {
            Some(e) => Err(e),
            None => display_text(v, reg, around),
        },
    }
}

/// The JSON encoding of a value (§14.3). A row or table of a table already
/// being shown around it, and a list, row or table nested more than
/// [`SHOWN_DEPTH`] levels deep, are short: `{"type", "columns", "display",
/// "truncated": true}` (as displayed).
pub fn to_json(v: &Value, reg: &Registry) -> Json {
    to_json_at(v, reg, &nowhere)
}

/// Where an error value started, for its JSON `error`: `(file, line,
/// col)`, 1-based, each `null` when unknown (§14.3).
pub type Locate<'a> = &'a dyn Fn(&Origin) -> (Json, Json, Json);

/// Locates nothing: error values with `file`, `line` and `col` null.
fn nowhere(_: &Origin) -> (Json, Json, Json) {
    (Json::Null, Json::Null, Json::Null)
}

/// [`to_json`], with error values located by `at`.
pub fn to_json_at(v: &Value, reg: &Registry, at: Locate) -> Json {
    json_at(v, reg, at, 0, &mut Vec::new())
}

fn json_at(v: &Value, reg: &Registry, at: Locate, depth: usize, around: &mut Vec<usize>) -> Json {
    // Out of memory (§14.6): the command fails, whatever is built here.
    if !crate::limits::check() {
        return Json::Null;
    }
    let deep = depth >= SHOWN_DEPTH && is_nested(v);
    let held = match v {
        Value::Row(r) => Some(r.table),
        Value::Table(t) => Some(t.table),
        _ => None,
    };
    if deep || held.is_some_and(|t| around.contains(&t)) {
        return truncated_json(v, reg, deep, around);
    }
    around.extend(held);
    // Nested values recurse here, with a small frame; the rest is built
    // apart (`json!` needs a lot of stack in a debug build).
    let mut inner = |x: &Value| json_at(x, reg, at, depth + 1, around);
    let (kind, key, items): (_, _, Json) = match v {
        Value::List(items) => ("list", "items", items.iter().map(&mut inner).collect()),
        Value::Row(r) => ("row", "values", r.loaded().iter().map(&mut inner).collect()),
        Value::Table(t) => (
            "table",
            "rows",
            t.loaded()
                .iter()
                .map(|row| row.iter().map(&mut inner).collect::<Json>())
                .collect(),
        ),
        _ => return scalar_json(v, reg, at),
    };
    if held.is_some() {
        around.pop();
    }
    nested_json(v, reg, kind, key, items, around)
}

#[inline(never)]
fn columns_into(o: &mut serde_json::Map<String, Json>, v: &Value) {
    match v {
        Value::Row(r) => {
            o.insert("columns".into(), json!(*r.cols));
        }
        Value::Table(t) => {
            o.insert("columns".into(), json!(*t.cols));
        }
        _ => {}
    }
}

#[inline(never)]
fn truncated_json(v: &Value, reg: &Registry, deep: bool, around: &[usize]) -> Json {
    let mut o = serde_json::Map::new();
    o.insert("type".into(), v.type_name().into());
    columns_into(&mut o, v);
    let shown = if deep {
        "…".to_string()
    } else {
        display_around(v, reg, around)
    };
    o.insert("display".into(), shown.into());
    o.insert("truncated".into(), true.into());
    Json::Object(o)
}

#[inline(never)]
fn nested_json(
    v: &Value,
    reg: &Registry,
    kind: &str,
    key: &str,
    items: Json,
    around: &[usize],
) -> Json {
    let mut o = serde_json::Map::new();
    o.insert("type".into(), kind.into());
    columns_into(&mut o, v);
    // The display is made of the items' displays, as `write_display` would
    // show them: each level is shown once, not again for every level above.
    let shown = |j: &Json| j["display"].as_str().unwrap_or("").to_string();
    let display = match (v, items.as_array()) {
        (Value::List(list), Some(items)) => {
            let mut s = "[".to_string();
            s.push_str(
                &items
                    .iter()
                    .take(10)
                    .map(shown)
                    .collect::<Vec<_>>()
                    .join(", "),
            );
            if list.len() > 10 {
                s.push_str(&format!(", … ({} items)", list.len()));
            }
            s.push(']');
            s
        }
        (Value::Row(r), Some(items)) => {
            let cells: Vec<String> = r
                .cols
                .iter()
                .zip(items)
                .map(|(c, j)| format!("{c}: {}", shown(j)))
                .collect();
            format!("row ({})", cells.join(", "))
        }
        _ => display_around(v, reg, around),
    };
    o.insert(key.into(), items);
    o.insert("display".into(), display.into());
    o.insert("truncated".into(), false.into());
    Json::Object(o)
}

/// The most digits a JSON `fraction`'s numerator or denominator has
/// (§8.1's exactness bound); beyond it, `fraction` is `null`.
const FRACTION_DIGITS: u64 = 1_000;

/// A number's JSON `fraction`: `"n/d"` when it is exact and fits.
fn fraction(n: &Num) -> Json {
    let fits = |b: &num_bigint::BigInt| num::digits_at_most(b, FRACTION_DIGITS);
    if n.exact && fits(n.v.numer()) && fits(n.v.denom()) {
        Json::String(format!("{}/{}", n.v.numer(), n.v.denom()))
    } else {
        Json::Null
    }
}

#[inline(never)]
fn scalar_json(v: &Value, reg: &Registry, at: Locate) -> Json {
    match v {
        Value::Num(n) => json!({
            "type": "number",
            "value": num::to_decimal_string(&n.v),
            "fraction": fraction(n),
            "unit": if n.unit.is_none() { Json::Null } else { Json::String(reg.display(&n.unit)) },
            "display_hint": n.hint.name().map_or(Json::Null, |h| Json::String(h.into())),
            "display": fmt_num(n, reg),
            "exact": n.exact,
        }),
        Value::Text(s) => json!({"type": "text", "value": s, "display": quote(s)}),
        Value::Bool(b) => json!({"type": "bool", "value": b, "display": b.to_string()}),
        Value::Date(d) => {
            json!({"type": "date", "value": dates::fmt_iso(*d), "display": dates::fmt_iso(*d)})
        }
        Value::Blank => json!({"type": "blank", "value": null, "display": "blank"}),
        Value::Error(e) => {
            let (file, line, col) = at(&e.origin);
            json!({
                "type": "error",
                "display": format!("!{}", e.code),
                "error": {
                    "code": e.code,
                    "message": escape_controls(&e.msg),
                    "hint": e.hint.as_deref().map(escape_controls),
                    "file": file,
                    "line": line,
                    "col": col,
                },
            })
        }
        Value::Grid(_) => json!({"type": "grid", "display": "grid"}),
        Value::List(_) | Value::Row(_) | Value::Table(_) => unreachable!("nested values recurse"),
    }
}

/// [`to_json`] as text, written as it goes: the same text as serializing
/// the tree, without holding the tree (a table of millions of cells would
/// take gigabytes as a `serde_json::Value`). Keys are in serde_json's
/// order (sorted). Stops early once a resource limit is exceeded (§14.6).
pub fn json_text(v: &Value, reg: &Registry) -> String {
    json_text_at(v, reg, &nowhere, usize::MAX)
}

/// [`json_text`], with error values located by `at`. Past `budget` bytes
/// it stops: the text is then longer than `budget`, and incomplete (the
/// report it was for is too large to send, SPEC §15.6).
pub fn json_text_at(v: &Value, reg: &Registry, at: Locate, budget: usize) -> String {
    let mut around = Vec::new();
    let mut room = budget;
    let shown = displays(v, reg, 0, &mut around, &mut room);
    let mut out = String::new();
    let cx = Writing { reg, at, budget };
    write_json(&mut out, v, &cx, 0, &mut around, &shown);
    out
}

/// What [`write_json`] writes with.
struct Writing<'a> {
    reg: &'a Registry,
    at: Locate<'a>,
    /// Past this many bytes, nothing more is written.
    budget: usize,
}

/// The displays of a value's lists, rows and tables (`kids`: those among
/// its items, in order), made before its JSON is written: a container's
/// `display` comes before its items in the JSON, and is made of theirs.
struct Displays {
    text: String,
    kids: Vec<Displays>,
}

/// Whether `v` is shown short in JSON at `depth` inside the tables
/// `around`: nested too deep, or a row or table of a table around it.
fn json_short(v: &Value, depth: usize, around: &[usize]) -> bool {
    let held = match v {
        Value::Row(r) => Some(r.table),
        Value::Table(t) => Some(t.table),
        _ => None,
    };
    (depth >= SHOWN_DEPTH && is_nested(v)) || held.is_some_and(|t| around.contains(&t))
}

fn held_table(v: &Value) -> Option<usize> {
    match v {
        Value::Row(r) => Some(r.table),
        Value::Table(t) => Some(t.table),
        _ => None,
    }
}

/// The items a list, row or table holds, in JSON order.
fn items_of(v: &Value) -> Box<dyn Iterator<Item = &Value> + '_> {
    match v {
        Value::List(items) => Box::new(items.iter()),
        Value::Row(r) => Box::new(r.loaded().iter()),
        Value::Table(t) => Box::new(t.loaded().iter().flatten()),
        _ => Box::new(std::iter::empty()),
    }
}

/// `room`: the bytes of display text still worth making; at 0 the rest is
/// left empty (the text written is longer than the budget by then).
fn displays(
    v: &Value,
    reg: &Registry,
    depth: usize,
    around: &mut Vec<usize>,
    room: &mut usize,
) -> Displays {
    if *room == 0 {
        return Displays {
            text: String::new(),
            kids: Vec::new(),
        };
    }
    if !is_nested(v) || json_short(v, depth, around) || !crate::limits::check() {
        let text = if depth >= SHOWN_DEPTH && is_nested(v) {
            "…".to_string()
        } else {
            display_around(v, reg, around)
        };
        *room = room.saturating_sub(text.len());
        return Displays {
            text,
            kids: Vec::new(),
        };
    }
    let held = held_table(v);
    around.extend(held);
    let mut kids = Vec::new();
    let mut shown: Vec<String> = Vec::new();
    let take = match v {
        Value::List(_) => 10,
        Value::Row(_) => usize::MAX,
        _ => 0,
    };
    for (i, x) in items_of(v).enumerate() {
        if *room == 0 {
            break;
        }
        let kid = is_nested(x).then(|| displays(x, reg, depth + 1, around, room));
        if i < take {
            shown.push(match &kid {
                Some(k) => k.text.clone(),
                None => display_around(x, reg, around),
            });
        }
        kids.extend(kid);
    }
    if held.is_some() {
        around.pop();
    }
    let text = match v {
        Value::List(list) => {
            let mut s = format!("[{}", shown.join(", "));
            if list.len() > 10 {
                s.push_str(&format!(", … ({} items)", list.len()));
            }
            s.push(']');
            s
        }
        Value::Row(r) => {
            let cells: Vec<String> = r
                .cols
                .iter()
                .zip(&shown)
                .map(|(c, d)| format!("{c}: {d}"))
                .collect();
            format!("row ({})", cells.join(", "))
        }
        _ => display_around(v, reg, around),
    };
    *room = room.saturating_sub(text.len());
    Displays { text, kids }
}

/// A JSON string.
fn json_str(out: &mut String, s: &str) {
    out.push_str(&Json::from(s).to_string());
}

fn write_json(
    out: &mut String,
    v: &Value,
    cx: &Writing,
    depth: usize,
    around: &mut Vec<usize>,
    shown: &Displays,
) {
    if !crate::limits::check() || out.len() > cx.budget {
        return;
    }
    let columns = |out: &mut String, cols: &[String]| {
        out.push_str("\"columns\":[");
        for (i, c) in cols.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            json_str(out, c);
        }
        out.push_str("],");
    };
    let cols: Option<&[String]> = match v {
        Value::Row(r) => Some(&r.cols),
        Value::Table(t) => Some(&t.cols),
        _ => None,
    };
    if !is_nested(v) {
        out.push_str(&scalar_json(v, cx.reg, cx.at).to_string());
        return;
    }
    out.push('{');
    if let Some(c) = cols {
        columns(out, c);
    }
    out.push_str("\"display\":");
    json_str(out, &shown.text);
    if json_short(v, depth, around) {
        out.push_str(",\"truncated\":true,\"type\":");
        json_str(out, v.type_name());
        out.push('}');
        return;
    }
    let held = held_table(v);
    around.extend(held);
    let mut kids = shown.kids.iter();
    let mut item = |out: &mut String, x: &Value, around: &mut Vec<usize>| {
        let none = Displays {
            text: String::new(),
            kids: Vec::new(),
        };
        let kid = if is_nested(x) { kids.next() } else { None };
        write_json(out, x, cx, depth + 1, around, kid.unwrap_or(&none));
    };
    match v {
        Value::List(items) => {
            out.push_str(",\"items\":[");
            for (i, x) in items.iter().enumerate() {
                if out.len() > cx.budget {
                    break;
                }
                if i > 0 {
                    out.push(',');
                }
                item(out, x, around);
            }
            out.push_str("],\"truncated\":false,\"type\":\"list\"}");
        }
        Value::Row(r) => {
            out.push_str(",\"truncated\":false,\"type\":\"row\",\"values\":[");
            for (i, x) in r.loaded().iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                item(out, x, around);
            }
            out.push_str("]}");
        }
        Value::Table(t) => {
            out.push_str(",\"rows\":[");
            for (i, row) in t.loaded().iter().enumerate() {
                if out.len() > cx.budget {
                    break;
                }
                if i > 0 {
                    out.push(',');
                }
                out.push('[');
                for (j, x) in row.iter().enumerate() {
                    if j > 0 {
                        out.push(',');
                    }
                    item(out, x, around);
                }
                out.push(']');
            }
            out.push_str("],\"truncated\":false,\"type\":\"table\"}");
        }
        _ => {}
    }
    if held.is_some() {
        around.pop();
    }
}

/// Renders a table value as a Markdown table (for `vinex query`/`get`).
pub fn table_markdown(t: &TableVal, reg: &Registry) -> String {
    let rows = t.loaded();
    // Each cell's display and its display width (§3.6), found once.
    let width = |s: &str| s.chars().map(crate::text::display_width).sum::<usize>();
    let cells: Vec<Vec<(String, usize)>> = rows
        .iter()
        .map(|r| {
            r.iter()
                .map(|v| {
                    let s = display_cell(v, reg, t.table);
                    let w = width(&s);
                    (s, w)
                })
                .collect()
        })
        .collect();
    let numeric: Vec<bool> = (0..t.cols.len())
        .map(|i| {
            rows.iter()
                .all(|r| matches!(r[i], Value::Num(_) | Value::Blank))
                && !rows.is_empty()
        })
        .collect();
    let widths: Vec<usize> = (0..t.cols.len())
        .map(|i| {
            cells
                .iter()
                .map(|r| r[i].1)
                .chain([width(&t.cols[i]), 3])
                .max()
                .unwrap()
        })
        .collect();
    let pad = |(s, sw): (&str, usize), w: usize, right: bool| {
        let n = w.saturating_sub(sw);
        if right {
            format!("{}{s}", " ".repeat(n))
        } else {
            format!("{s}{}", " ".repeat(n))
        }
    };
    let mut out = String::new();
    let row = |vals: Vec<String>| format!("| {} |\n", vals.join(" | "));
    out.push_str(&row(t
        .cols
        .iter()
        .enumerate()
        .map(|(i, c)| pad((c, width(c)), widths[i], numeric[i]))
        .collect()));
    out.push_str(&row(widths
        .iter()
        .enumerate()
        .map(|(i, w)| {
            if numeric[i] {
                format!("{}:", "-".repeat(w - 1))
            } else {
                "-".repeat(*w)
            }
        })
        .collect()));
    for r in &cells {
        out.push_str(&row(r
            .iter()
            .enumerate()
            .map(|(i, (c, w))| pad((c, *w), widths[i], numeric[i]))
            .collect()));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::num::parse_decimal;

    fn n(s: &str) -> Num {
        Num::plain(parse_decimal(s).unwrap())
    }

    /// A table of `rows` rows over columns `a` and `b`, and its first row,
    /// neither read.
    fn unread(rows: usize) -> (TableVal, RowVal) {
        let t = TableVal {
            table: 0,
            cols: Rc::new(vec!["a".into(), "b".into()]),
            col_idx: Rc::new(vec![0, 1]),
            rows: Rows::First(rows),
            cells: OnceCell::new(),
        };
        let r = t.row(0);
        (t, r)
    }

    #[test]
    fn cells_left_unread_by_a_limit_that_ran_out_read_as_none() {
        // The evaluator stops reading cells once a limit runs out; what is
        // built from them then is dropped for the `resource` error.
        std::thread::spawn(|| {
            crate::limits::set(crate::limits::Limits {
                steps: 1,
                ..Default::default()
            });
            assert!(!crate::limits::step(2));
            let (t, r) = unread(3);
            assert!(t.loaded().is_empty());
            assert!(r.loaded().is_empty());
        })
        .join()
        .unwrap();
    }

    #[cfg(debug_assertions)]
    #[test]
    #[should_panic(expected = "row cells used before reading")]
    fn a_row_used_before_reading_is_a_bug_in_debug_builds() {
        unread(3).1.loaded();
    }

    #[cfg(debug_assertions)]
    #[test]
    #[should_panic(expected = "table cells used before reading")]
    fn a_table_used_before_reading_is_a_bug_in_debug_builds() {
        unread(3).0.loaded();
    }

    #[test]
    fn text_shows_control_characters_as_escapes() {
        assert_eq!(
            quote("a\u{1b}[31m\u{7f}\u{9b}\n\tb"),
            "\"a\\u{1b}[31m\\u{7f}\\u{9b}\\n\\tb\""
        );
    }

    #[test]
    fn bidirectional_controls_are_escaped() {
        assert_eq!(
            escape_controls("a\u{202e}b\u{2066}c\u{2069}"),
            "a\\u{202e}b\\u{2066}c\\u{2069}"
        );
        // The line and paragraph separators too: editors show a line break.
        assert_eq!(
            escape_controls("\u{2028}\u{2029}\u{202f}"),
            "\\u{2028}\\u{2029}\u{202f}"
        );
    }

    #[test]
    fn invisible_and_tag_characters_are_escaped_but_emoji_joiners_are_not() {
        assert_eq!(
            escape_controls("a\u{200b}\u{feff}\u{3164}\u{e0041}\u{2065}b"),
            "a\\u{200b}\\u{feff}\\u{3164}\\u{e0041}\\u{2065}b"
        );
        let emoji = "\u{1f468}\u{200d}\u{1f469}\u{200d}\u{1f467} \u{2764}\u{fe0f} a\u{b7}b";
        assert_eq!(escape_controls(emoji), emoji);
        assert_eq!(quote(emoji), format!("\"{emoji}\""));
        assert_eq!(quote("admin\u{200b}"), "\"admin\\u{200b}\"");
        // Outside an emoji, a joiner or a selector is just invisible.
        assert_eq!(quote("admin\u{200d}"), "\"admin\\u{200d}\"");
        assert_eq!(quote("admin\u{fe0f}"), "\"admin\\u{fe0f}\"");
        let reg = Registry::new();
        assert_eq!(text_cell("admin\u{200d}", &reg), "\"admin\\u{200d}\"");
        assert_eq!(text_cell(emoji, &reg), emoji);
    }

    #[test]
    fn values_nested_deeper_than_the_nesting_limit_show_as_an_ellipsis() {
        let reg = Registry::new();
        let nest = |depth: usize| {
            let mut v = Value::num(num::int(1));
            for _ in 0..depth {
                v = Value::List(Rc::new(vec![v]));
            }
            v
        };
        // 256 levels show in full, as an expression can write them (§4.5).
        let full = format!("{}1{}", "[".repeat(256), "]".repeat(256));
        assert_eq!(display(&nest(256), &reg), full);
        let deep = display(&nest(1000), &reg);
        assert_eq!(deep, format!("{}…{}", "[".repeat(256), "]".repeat(256)));
        // JSON stops at the same depth.
        let mut j = &to_json(&nest(1000), &reg);
        for _ in 0..256 {
            j = &j["items"][0];
        }
        assert_eq!(
            j,
            &json!({"type": "list", "display": "…", "truncated": true})
        );
    }

    #[test]
    fn json_fraction_is_null_beyond_1000_digits() {
        let reg = Registry::new();
        let big = |e: u32| Value::num(R::from_integer(num::pow10(e)));
        let j = to_json(&big(999), &reg);
        assert_eq!(j["fraction"], format!("1{}/1", "0".repeat(999)));
        let j = to_json(&big(1000), &reg);
        assert_eq!(j["fraction"], Json::Null);
        assert_eq!(j["exact"], true);
        assert_eq!(j["value"], "1e1000");
        let tiny = Value::num(R::new(1.into(), num::pow10(1000)));
        assert_eq!(to_json(&tiny, &reg)["fraction"], Json::Null);
    }

    #[test]
    fn json_lists_rows_and_tables_always_say_whether_they_are_truncated() {
        let reg = Registry::new();
        let list = Value::List(Rc::new(vec![Value::num(num::int(1))]));
        assert_eq!(to_json(&list, &reg)["truncated"], false);
        assert_eq!(json_text(&list, &reg), to_json(&list, &reg).to_string());
    }

    fn chain(n: u32) -> Rc<VxError> {
        let mut e = Rc::new(VxError::new(
            "div-zero",
            "division by zero".into(),
            None,
            None,
        ));
        for i in 0..n {
            e = VxError::through(&e, Frame::Value(i));
        }
        e
    }

    #[test]
    fn a_cause_shows_up_to_20_frames_nearest_first_and_counts_the_rest() {
        let values = |e: &VxError| -> (Vec<u32>, usize) {
            let (frames, omitted) = e.cause();
            let v = frames.iter().map(|f| match f {
                Frame::Value(i) => *i,
                _ => unreachable!(),
            });
            (v.collect(), omitted)
        };
        assert_eq!(values(&chain(0)), (vec![], 0));
        assert_eq!(values(&chain(3)), (vec![2, 1, 0], 0));
        assert_eq!(values(&chain(20)), ((0..20).rev().collect(), 0));
        let mut shown: Vec<u32> = (15..25).rev().collect();
        shown.extend((0..10).rev());
        assert_eq!(values(&chain(25)), (shown, 5));
        let e = chain(25);
        assert_eq!(e.head(), Some(&Frame::Value(24)));
        let below = VxError::below_head(&e);
        assert_eq!(
            (below.cause_len(), below.head()),
            (24, Some(&Frame::Value(23)))
        );
    }

    #[test]
    fn a_chain_of_a_million_frames_is_dropped_on_a_small_stack() {
        std::thread::Builder::new()
            .stack_size(64 * 1024)
            .spawn(|| drop(chain(1_000_000)))
            .unwrap()
            .join()
            .unwrap();
    }

    #[test]
    fn json_error_values_say_where_they_started() {
        let reg = Registry::new();
        let mut e = VxError::new(
            "div-zero",
            "division by zero\u{202e}".into(),
            None,
            Some((0, (6, 13))),
        );
        let at = |o: &Origin| match o {
            Some((0, (6, _))) => (json!("f.vx"), json!(4), json!(7)),
            _ => (Json::Null, Json::Null, Json::Null),
        };
        let v = Value::List(Rc::new(vec![Value::Error(Rc::new(e.clone()))]));
        let j = to_json_at(&v, &reg, &at);
        assert_eq!(
            j["items"][0],
            json!({"type": "error", "display": "!div-zero", "error": {"code": "div-zero",
                   "message": "division by zero\\u{202e}", "hint": null, "file": "f.vx",
                   "line": 4, "col": 7}})
        );
        assert_eq!(json_text_at(&v, &reg, &at, usize::MAX), j.to_string());
        e.origin = None;
        let j = to_json_at(&Value::Error(Rc::new(e)), &reg, &at);
        assert_eq!(j["error"]["line"], Json::Null);
    }

    #[test]
    fn json_of_a_deep_value_shows_each_level_once() {
        let reg = Registry::new();
        let mut v = Value::num(num::int(1));
        for _ in 0..256 {
            v = Value::List(Rc::new(vec![v, Value::num(num::int(2))]));
        }
        SHOWN.with(|n| n.set(0));
        let j = to_json(&v, &reg);
        assert_eq!(j["display"], display(&v, &reg));
        assert_eq!(j["items"][0]["display"], display(&j_inner(&v), &reg));
        // Not the 256 × 256 / 2 values of showing every level again.
        let shown = SHOWN.with(|n| n.get());
        assert!(shown < 2_000, "{shown} values shown");
    }

    /// The first item of list `v`.
    fn j_inner(v: &Value) -> Value {
        let Value::List(items) = v else {
            panic!("a list")
        };
        items[0].clone()
    }

    #[test]
    fn whole_numbers_show_as_any_number_does() {
        let reg = Registry::new();
        let mut ints: Vec<i64> = (-2_000..2_000).collect();
        ints.extend([
            i64::MIN,
            i64::MAX,
            -1_000_000,
            999_999,
            1_000_000,
            1234567890123,
        ]);
        for i in ints {
            let n = Num::plain(num::int(i));
            assert_eq!(fmt_num(&n, &reg), fmt_decimal(&n.v, 4, true), "{i}");
        }
    }

    #[test]
    fn json_text_is_the_json_of_a_value_written_as_it_goes() {
        let reg = Registry::new();
        let table = |t: usize, rows: Vec<Vec<Value>>| {
            let cols = Rc::new(vec!["a".to_string(), "b|c".to_string()]);
            let tv = TableVal {
                table: t,
                cols: cols.clone(),
                col_idx: Rc::new(vec![0, 1]),
                rows: Rows::First(rows.len()),
                cells: OnceCell::new(),
            };
            let _ = tv.cells.set(rows);
            Rc::new(tv)
        };
        let row = |t: usize, vals: Vec<Value>| {
            let r = RowVal {
                table: t,
                row: 0,
                cols: Rc::new(vec!["a".to_string(), "b".to_string()]),
                col_idx: Rc::new(vec![0, 1]),
                vals: OnceCell::new(),
            };
            let _ = r.vals.set(vals);
            Value::Row(Rc::new(r))
        };
        let usd = Unit::single("USD");
        let mut deep = Value::num(num::int(1));
        for _ in 0..300 {
            deep = Value::List(Rc::new(vec![deep, Value::Text("\u{9b}\"x".into())]));
        }
        let inner = Value::Table(table(1, vec![vec![Value::Blank, Value::Bool(true)]]));
        let own = row(0, vec![Value::Date(19_000), inner.clone()]);
        let values = vec![
            Value::num(num::int(-1234567)),
            Value::from(Num {
                v: R::new(1.into(), 3.into()),
                unit: usd.clone(),
                hint: Hint::None,
                exact: false,
            }),
            Value::from(Num {
                v: R::new(7.into(), 100.into()),
                unit: Unit::none(),
                hint: Hint::Percent,
                exact: true,
            }),
            Value::Text("tab\tquote\" \u{1b}".into()),
            Value::err_hint("ref", "no column `x`", "did you mean `y`?"),
            Value::err("div-zero", "division by zero"),
            Value::Grid(0),
            Value::List(Rc::new((0..12).map(|i| Value::num(num::int(i))).collect())),
            deep,
            own.clone(),
            Value::Table(table(
                0,
                vec![
                    vec![own.clone(), inner.clone()],
                    vec![Value::Blank, row(0, vec![])],
                ],
            )),
            Value::List(Rc::new(vec![inner, own])),
        ];
        for v in values {
            let tree = serde_json::to_string(&to_json(&v, &reg)).unwrap();
            assert_eq!(json_text(&v, &reg), tree);
        }
    }

    #[test]
    fn plain_numbers() {
        let reg = Registry::new();
        assert_eq!(fmt_num(&n("6.206896551724"), &reg), "6.2069");
        assert_eq!(fmt_num(&n("0.000123456789"), &reg), "0.000123457");
        assert_eq!(fmt_num(&n("2815.239486"), &reg), "2,815.2395");
        assert_eq!(fmt_num(&n("1204000"), &reg), "1,204,000");
        assert_eq!(fmt_num(&n("0.5"), &reg), "0.5");
        assert_eq!(
            fmt_num(&Num::plain(-parse_decimal("1798.6515").unwrap()), &reg),
            "-1,798.6515"
        );
    }

    #[test]
    fn per_mille_is_a_display_hint_like_percent() {
        let reg = Registry::new();
        let e = crate::parser::parse_expression("0.005 to ‰", &reg).unwrap();
        let crate::ast::Node::To { hint, .. } = e.root_node() else {
            panic!()
        };
        let mut p = n("0.005");
        p.hint = *hint;
        let j = to_json(&Value::from(p), &reg);
        assert_eq!(
            (j["display"].clone(), j["display_hint"].clone()),
            (json!("5‰"), json!("permille"))
        );
    }

    #[test]
    fn currency_and_percent() {
        let reg = Registry::new();
        let usd = |s: &str| Num::with_unit(parse_decimal(s).unwrap(), Unit::single("USD"));
        assert_eq!(fmt_num(&usd("725"), &reg), "725 USD");
        assert_eq!(fmt_num(&usd("295.8"), &reg), "295.80 USD");
        assert_eq!(fmt_num(&usd("12.5"), &reg), "12.50 USD");
        let mut p = n("0.04");
        p.hint = Hint::Percent;
        assert_eq!(fmt_num(&p, &reg), "4%");
        p.unit = Unit(vec![("month".into(), -1)]);
        assert_eq!(fmt_num(&p, &reg), "4%/month");
        let months = Num::with_unit(parse_decimal("6.2068").unwrap(), Unit::single("month"));
        assert_eq!(fmt_num(&months, &reg), "6.2068 months");
    }

    #[test]
    fn small_currency_amounts_show_three_significant_digits() {
        let reg = Registry::new();
        let usd = |s: &str| Num::with_unit(parse_decimal(s).unwrap(), Unit::single("USD"));
        assert_eq!(fmt_num(&usd("0.015"), &reg), "0.015 USD");
        // Rounding up to the minor unit's range shows the minor unit.
        assert_eq!(fmt_num(&usd("0.09996"), &reg), "0.10 USD");
    }

    #[test]
    fn huge_numbers_show_in_scientific_form() {
        let reg = Registry::new();
        assert_eq!(fmt_num(&n("1e30"), &reg), "1e30");
        let two_200 = Num::plain(num::pow10r(0) * num::int(2).pow(200));
        assert_eq!(fmt_num(&two_200, &reg), "1.60694e60");
        assert_eq!(fmt_num(&Num::plain(-n("1e21").v), &reg), "-1e21");
        assert_eq!(
            fmt_num(&n("999999999999999999999"), &reg),
            "999,999,999,999,999,999,999"
        );
        assert_eq!(fmt_num(&n("9999995e15"), &reg), "1e22");
        let usd = |s: &str| Num::with_unit(parse_decimal(s).unwrap(), Unit::single("USD"));
        assert_eq!(fmt_num(&usd("1e21"), &reg), "1e21 USD");
        assert_eq!(fmt_num(&usd("1.5e25"), &reg), "1.5e25 USD");
        let idr = Num::with_unit(parse_decimal("3.3e15").unwrap(), Unit::single("IDR"));
        assert_eq!(fmt_num(&idr, &reg), "3,300,000,000,000,000 IDR");
        let mut p = n("1e19");
        p.hint = Hint::Percent;
        assert_eq!(fmt_num(&p, &reg), "1e21%");
    }

    #[test]
    fn tiny_numbers_show_in_scientific_form() {
        let reg = Registry::new();
        assert_eq!(fmt_num(&n("1e-30"), &reg), "1e-30");
        assert_eq!(fmt_num(&n("1e-7"), &reg), "1e-7");
        assert_eq!(fmt_num(&n("1e-6"), &reg), "0.000001");
        assert_eq!(
            fmt_num(&Num::plain(-n("1.234567e-7").v), &reg),
            "-1.23457e-7"
        );
        // The small-value rule applies first: 3 significant digits.
        let usd = |s: &str| Num::with_unit(parse_decimal(s).unwrap(), Unit::single("USD"));
        assert_eq!(fmt_num(&usd("2e-8"), &reg), "2e-8 USD");
        assert_eq!(fmt_num(&usd("1.23456e-7"), &reg), "1.23e-7 USD");
        let mut p = n("1e-12");
        p.hint = Hint::Percent;
        assert_eq!(fmt_num(&p, &reg), "1e-10%");
        let near_limit = Num::plain(num::pow10r(-10_000) * num::int(3));
        assert_eq!(fmt_num(&near_limit, &reg), "3e-10000");
    }

    #[test]
    fn scientific_displays_read_back_as_data_cells() {
        let reg = Registry::new();
        for written in [
            "1e30",
            "1.60694e60",
            "-1e21",
            "1e-30",
            "-1.23457e-7",
            "1e21 USD",
            "2e-8 USD",
            "1.23e-7 USD/kWh",
            "1e-10%",
            "1e21%",
            "3e-10000",
        ] {
            let lines: Vec<crate::doc::SrcLine> = ["table t", "| a |", "| - |"]
                .into_iter()
                .map(String::from)
                .chain([format!("| {written} |")])
                .enumerate()
                .map(|(no, text)| crate::doc::SrcLine::new(no, text))
                .collect();
            let doc = crate::doc::parse_doc(&lines);
            let ev = crate::eval::Evaluator::new(&doc);
            match ev.cell(0, 0, 0) {
                Value::Num(n) => assert_eq!(fmt_num(&n, &reg), written),
                v => panic!("{written:?} read back as {v:?}"),
            }
        }
    }

    #[test]
    fn small_percents_show_three_significant_digits() {
        let reg = Registry::new();
        let pct = |s: &str| {
            let mut p = n(s);
            p.hint = Hint::Percent;
            fmt_num(&p, &reg)
        };
        assert_eq!(pct("0.00001"), "0.001%");
        assert_eq!(pct("0.000137"), "0.0137%");
    }

    #[test]
    fn units_with_only_negative_exponents_read_back() {
        let reg = Registry::new();
        let per = |pairs: &[(&str, i32)], v: &str| {
            let unit = Unit(pairs.iter().map(|(u, e)| (u.to_string(), *e)).collect());
            let n = Num::with_unit(parse_decimal(v).unwrap(), unit);
            (
                fmt_num(&n, &reg),
                to_json(&Value::from(n), &reg)["unit"].clone(),
            )
        };
        assert_eq!(per(&[("s", -1)], "5"), ("5 s^-1".into(), json!("s^-1")));
        assert_eq!(per(&[("s", -1)], "1"), ("1 s^-1".into(), json!("s^-1")));
        assert_eq!(
            per(&[("month", -1)], "2"),
            ("2 month^-1".into(), json!("month^-1"))
        );
        assert_eq!(
            per(&[("s", -1), ("m", -2)], "5"),
            ("5 s^-1*m^-2".into(), json!("s^-1*m^-2"))
        );
        assert_eq!(
            per(&[("km", 1), ("h", -1)], "5"),
            ("5 km/h".into(), json!("km/h"))
        );
        let mut p = n("0.04");
        p.hint = Hint::Percent;
        p.unit = Unit(vec![("month".into(), -1)]);
        let j = to_json(&Value::from(p), &reg);
        assert_eq!(
            (&j["display"], &j["unit"]),
            (&json!("4%/month"), &json!("month^-1"))
        );
    }

    #[test]
    fn text_in_a_cell_is_bare_only_when_it_reads_back_as_the_same_text() {
        let reg = Registry::new();
        let cell = |s: &str| display_cell(&Value::Text(s.into()), &reg, 0);
        for (text, written) in [
            ("startup", "startup"),
            ("São Paulo", "São Paulo"),
            ("#ff0000", "#ff0000"),
            ("Item #3", "Item #3"),
            ("a|b", r"a\|b"),
            (r"a\b", r"a\b"),
            ("12", r#""12""#),
            ("1,000", r#""1,000""#),
            ("true", r#""true""#),
            ("blank", r#""blank""#),
            ("2026-01-01", r#""2026-01-01""#),
            ("5 USD", r#""5 USD""#),
            ("=1", r#""=1""#),
            ("\"x", r#""\"x""#),
            ("# 3", r##""# 3""##),
            ("#\tx", r##""#\tx""##),
            ("#", r##""#""##),
            (" a", r#"" a""#),
            ("a ", r#""a ""#),
            ("", r#""""#),
            ("1\n|x", r#""1\n\|x""#),
            ("x\u{1b}[2Jy", r#""x\u{1b}[2Jy""#),
            ("a\u{2028}b\u{2029}", r#""a\u{2028}b\u{2029}""#),
        ] {
            assert_eq!(cell(text), written, "{text:?}");
            // A data cell holding it reads back as the same text.
            let lines: Vec<crate::doc::SrcLine> = ["table t", "| a |", "| - |"]
                .into_iter()
                .map(String::from)
                .chain([format!("| {written} |")])
                .enumerate()
                .map(|(no, text)| crate::doc::SrcLine::new(no, text))
                .collect();
            let doc = crate::doc::parse_doc(&lines);
            let ev = crate::eval::Evaluator::new(&doc);
            match ev.cell(0, 0, 0) {
                Value::Text(t) => assert_eq!(t, text),
                v => panic!("{text:?} read back as {v:?}"),
            }
        }
        // Other values: `|` is escaped too.
        let list = Value::List(Rc::new(vec![Value::Text("a|b".into())]));
        assert_eq!(display_cell(&list, &reg, 0), r#"["a\|b"]"#);
    }
}
