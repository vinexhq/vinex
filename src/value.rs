//! Runtime values, display rules (§11.2) and JSON encoding (§14.3).

use crate::dates;
use crate::num::{self, R};
use crate::units::{Registry, Unit};
use num_traits::{Signed, Zero};
use serde_json::{json, Value as Json};
use std::cell::OnceCell;
use std::rc::Rc;

#[derive(Clone, Debug, PartialEq)]
pub struct Num {
    pub v: R,
    pub unit: Unit,
    /// Percent display hint (§8.2).
    pub pct: bool,
    pub exact: bool,
}

impl Num {
    pub fn plain(v: R) -> Num {
        Num {
            v,
            unit: Unit::none(),
            pct: false,
            exact: true,
        }
    }
    pub fn with_unit(v: R, unit: Unit) -> Num {
        Num {
            v,
            unit,
            pct: false,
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

#[derive(Clone, Debug, PartialEq)]
pub struct VxError {
    pub code: &'static str,
    pub msg: String,
    pub hint: Option<String>,
    pub origin: Origin,
}

/// How deep values nested in lists, rows and tables are shown and read for
/// output: the nesting limit of an expression (§4.5). Deeper values come
/// only from declarations that nest each other.
pub const SHOWN_DEPTH: usize = 256;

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
    /// anything that shows or computes with them).
    pub fn loaded(&self) -> &[Vec<Value>] {
        debug_assert!(
            self.cells.get().is_some(),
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
        debug_assert!(self.vals.get().is_some(), "row cells used before reading");
        self.vals.get().map(Vec::as_slice).unwrap_or_default()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Num(Num),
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

impl Value {
    pub fn num(v: R) -> Value {
        Value::Num(Num::plain(v))
    }
    pub fn err(code: &'static str, msg: impl Into<String>) -> Value {
        Value::Error(Rc::new(VxError {
            code,
            msg: msg.into(),
            hint: None,
            origin: None,
        }))
    }
    pub fn err_hint(code: &'static str, msg: impl Into<String>, hint: impl Into<String>) -> Value {
        Value::Error(Rc::new(VxError {
            code,
            msg: msg.into(),
            hint: Some(hint.into()),
            origin: None,
        }))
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

/// Formats a number with the display rules in §11.2.
pub fn fmt_num(n: &Num, reg: &Registry) -> String {
    if n.pct {
        let v = &n.v * num::int(100);
        let s = fmt_decimal(&v, 2, true);
        let per = if n.unit.is_none() {
            String::new()
        } else if n.unit.0.iter().all(|(_, e)| *e < 0) {
            reg.display(&n.unit)
        } else {
            format!(" {}", reg.display(&n.unit))
        };
        return format!("{s}%{per}");
    }
    let currency = n
        .unit
        .0
        .iter()
        .find(|(u, e)| *e > 0 && reg.is_currency(u))
        .map(|(u, _)| reg.def(u).minor);
    let s = match currency {
        Some(minor) => {
            let whole = num::round_dp(&n.v, minor as i64);
            if num::is_integer(&whole) {
                fmt_decimal(&n.v, 0, true)
            } else {
                fmt_decimal(&n.v, minor, false)
            }
        }
        None => {
            let dp = if n.v.is_zero() || n.v.abs() >= num::int(1) {
                4
            } else {
                (5 - num::floor_log10(&n.v)).max(4) as u32
            };
            fmt_decimal(&n.v, dp, true)
        }
    };
    if n.unit.is_none() {
        return s;
    }
    if n.unit.0.iter().all(|(_, e)| *e < 0) {
        return format!("{s}{}", reg.display(&n.unit));
    }
    let is_one = s == "1" || s == "-1";
    format!("{s} {}", reg.display_plural(&n.unit, is_one))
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

/// Whether `c` is a control character a terminal could act on: C0 except
/// tab, DEL, C1 (U+0080–U+009F), the bidirectional embeddings, overrides
/// and isolates (U+202A–U+202E, U+2066–U+2069) that reorder what is shown,
/// and the line and paragraph separators (U+2028, U+2029).
pub fn is_control(c: char) -> bool {
    (c.is_control() && c != '\t')
        || ('\u{80}'..='\u{9f}').contains(&c)
        || ('\u{202a}'..='\u{202e}').contains(&c)
        || ('\u{2066}'..='\u{2069}').contains(&c)
        || c == '\u{2028}'
        || c == '\u{2029}'
}

/// `s` with control characters shown as `\u{1b}`-style escapes, so output
/// never carries them raw (SPEC §14.6).
pub fn escape_controls(s: &str) -> std::borrow::Cow<'_, str> {
    if !s.chars().any(is_control) {
        return s.into();
    }
    let mut out = String::with_capacity(s.len() + 8);
    for c in s.chars() {
        if is_control(c) {
            out.push_str(&format!("\\u{{{:x}}}", c as u32));
        } else {
            out.push(c);
        }
    }
    out.into()
}

pub fn quote(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            c if is_control(c) => out.push_str(&escape_controls(c.encode_utf8(&mut [0; 4]))),
            _ => out.push(c),
        }
    }
    out.push('"');
    out
}

/// Display text for annotations and CLI output.
pub fn display(v: &Value, reg: &Registry) -> String {
    match v {
        Value::Num(n) => fmt_num(n, reg),
        Value::Text(s) => quote(s),
        Value::Bool(b) => b.to_string(),
        Value::Date(d) => dates::fmt_iso(*d),
        Value::Blank => "blank".into(),
        Value::Error(e) => format!("!{}", e.code),
        Value::List(items) => {
            let mut parts: Vec<String> = items.iter().take(10).map(|x| display(x, reg)).collect();
            if items.len() > 10 {
                parts.push(format!("… ({} items)", items.len()));
            }
            format!("[{}]", parts.join(", "))
        }
        Value::Row(r) => {
            let parts: Vec<String> = r
                .cols
                .iter()
                .zip(r.loaded())
                .map(|(c, v)| format!("{c}: {}", display(v, reg)))
                .collect();
            format!("row ({})", parts.join(", "))
        }
        Value::Table(t) => {
            format!(
                "table ({} {})",
                t.rows.len(),
                if t.rows.len() == 1 { "row" } else { "rows" }
            )
        }
        Value::Grid(_) => "grid".into(),
    }
}

/// Display text inside a table cell: like `display` with `|` written `\|`,
/// but text is bare when it reads back as the same text (§9.3).
pub fn display_cell(v: &Value, reg: &Registry) -> String {
    match v {
        Value::Text(s) => text_cell(s, reg),
        Value::Blank => String::new(),
        _ => display(v, reg).replace('|', "\\|"),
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
        || s.chars().any(is_control)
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

/// Text for `&` concatenation: numbers use display rules, text is raw.
pub fn to_text(v: &Value, reg: &Registry) -> String {
    match v {
        Value::Text(s) => s.clone(),
        Value::Blank => String::new(),
        _ => display(v, reg),
    }
}

pub fn to_json(v: &Value, reg: &Registry) -> Json {
    match v {
        Value::Num(n) => json!({
            "type": "number",
            "value": num::to_decimal_string(&n.v),
            "fraction": if n.exact { Json::String(format!("{}/{}", n.v.numer(), n.v.denom())) } else { Json::Null },
            "unit": if n.unit.is_none() { Json::Null } else { Json::String(reg.display(&n.unit)) },
            "display_hint": if n.pct { Json::String("percent".into()) } else { Json::Null },
            "display": fmt_num(n, reg),
            "exact": n.exact,
        }),
        Value::Text(s) => json!({"type": "text", "value": s, "display": quote(s)}),
        Value::Bool(b) => json!({"type": "bool", "value": b, "display": b.to_string()}),
        Value::Date(d) => {
            json!({"type": "date", "value": dates::fmt_iso(*d), "display": dates::fmt_iso(*d)})
        }
        Value::Blank => json!({"type": "blank", "value": null, "display": "blank"}),
        Value::Error(e) => json!({
            "type": "error", "code": e.code, "message": e.msg, "hint": e.hint, "display": format!("!{}", e.code)
        }),
        Value::List(items) => json!({
            "type": "list", "items": items.iter().map(|x| to_json(x, reg)).collect::<Vec<_>>(), "display": display(v, reg)
        }),
        Value::Row(r) => json!({
            "type": "row",
            "columns": *r.cols,
            "values": r.loaded().iter().map(|x| to_json(x, reg)).collect::<Vec<_>>(),
            "display": display(v, reg),
        }),
        Value::Table(t) => json!({
            "type": "table",
            "columns": *t.cols,
            "rows": t.loaded().iter().map(|row| row.iter().map(|x| to_json(x, reg)).collect::<Vec<_>>()).collect::<Vec<_>>(),
            "display": display(v, reg),
        }),
        Value::Grid(_) => json!({"type": "grid", "display": "grid"}),
    }
}

/// Renders a table value as a Markdown table (for `vinex query`/`get`).
pub fn table_markdown(t: &TableVal, reg: &Registry) -> String {
    let rows = t.loaded();
    let cells: Vec<Vec<String>> = rows
        .iter()
        .map(|r| r.iter().map(|v| display_cell(v, reg)).collect())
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
                .map(|r| r[i].chars().count())
                .chain([t.cols[i].chars().count(), 3])
                .max()
                .unwrap()
        })
        .collect();
    let pad = |s: &str, w: usize, right: bool| {
        let n = w.saturating_sub(s.chars().count());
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
        .map(|(i, c)| pad(c, widths[i], numeric[i]))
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
            .map(|(i, c)| pad(c, widths[i], numeric[i]))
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
            escape_controls("\u{2028}\u{2029}\u{202f}\u{2065}"),
            "\\u{2028}\\u{2029}\u{202f}\u{2065}"
        );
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
    fn currency_and_percent() {
        let reg = Registry::new();
        let usd = |s: &str| Num::with_unit(parse_decimal(s).unwrap(), Unit::single("USD"));
        assert_eq!(fmt_num(&usd("725"), &reg), "725 USD");
        assert_eq!(fmt_num(&usd("295.8"), &reg), "295.80 USD");
        assert_eq!(fmt_num(&usd("12.5"), &reg), "12.50 USD");
        let mut p = n("0.04");
        p.pct = true;
        assert_eq!(fmt_num(&p, &reg), "4%");
        p.unit = Unit(vec![("month".into(), -1)]);
        assert_eq!(fmt_num(&p, &reg), "4%/month");
        let months = Num::with_unit(parse_decimal("6.2068").unwrap(), Unit::single("month"));
        assert_eq!(fmt_num(&months, &reg), "6.2068 months");
    }

    #[test]
    fn text_in_a_cell_is_bare_only_when_it_reads_back_as_the_same_text() {
        let reg = Registry::new();
        let cell = |s: &str| display_cell(&Value::Text(s.into()), &reg);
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
        assert_eq!(display_cell(&list, &reg), r#"["a\|b"]"#);
    }
}
