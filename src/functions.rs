//! Built-in functions (§13).

use crate::dates;
use crate::eval::{Ctx, Evaluator};
use crate::num::{self, int, RoundMode, R};
use crate::ops::{self, as_bool, as_int};
use crate::units::{Registry, Unit};
use crate::value::{
    text_limit_error, to_text_around, too_long, Hint, Num, Value, VxError, MAX_TEXT,
};
use num_bigint::BigInt;
use num_integer::Integer;
use num_traits::{One, Signed, ToPrimitive, Zero};
use std::cmp::Ordering;
use std::rc::Rc;

/// Built-ins that look only at the shape of a table or row (its rows, or
/// whether it is one), not at its cells: given one, they don't read it.
pub const SHAPE_ONLY: &[&str] = &[
    "ROWS", "FIRST", "LAST", "ISERROR", "ISBLANK", "ISNUMBER", "ISTEXT",
];

/// Built-ins that take an error argument as a value (the lazy `IFERROR` and
/// `IFNA` are handled where they are evaluated); every other one given an
/// error returns the first (§12.2).
pub const SEE_ERRORS: &[&str] = &["ISERROR", "ISBLANK", "ISNUMBER", "ISTEXT"];

/// Built-ins that, in Excel mode, take an error argument as Excel does:
/// `COUNT` skips it, `COUNTA` counts it, `COUNTBLANK` doesn't (§10.2).
pub const EXCEL_COUNTS: &[&str] = &["COUNT", "COUNTA", "COUNTBLANK"];

/// Built-ins that, in Excel mode, skip text and booleans read from a
/// reference and convert given ones (§10.2); `AND`, `OR` and `XOR` read
/// booleans and numbers from a reference and skip text there.
pub const REFERENCE_RULE: &[&str] = &[
    "SUM", "PRODUCT", "AVERAGE", "MEDIAN", "MIN", "MAX", "COUNT", "AND", "OR", "XOR",
];

/// Built-ins that take a blank argument outside Excel mode: the ones that
/// look at it and the aggregates, which skip blanks (§9.7). Every other one
/// given a blank is a `blank` error.
pub const SEE_BLANKS: &[&str] = &[
    "ISERROR",
    "ISBLANK",
    "ISNUMBER",
    "ISTEXT",
    "SUM",
    "PRODUCT",
    "MIN",
    "MAX",
    "COUNT",
    "COUNTA",
    "COUNTBLANK",
    "AVERAGE",
    "MEDIAN",
];

/// How many arguments built-in `name` takes, for the ones that evaluate
/// all their arguments: checked before any is evaluated, so a wrong count
/// is the error whatever the arguments hold (§12.2).
pub fn arity_of(name: &str) -> Option<(usize, usize)> {
    const ANY: usize = usize::MAX;
    Some(match name {
        "ROW" | "PI" => (0, 0),
        "ISERROR" | "ISBLANK" | "ISNUMBER" | "ISTEXT" | "NOT" | "ABS" | "SIGN" | "INT" | "SQRT"
        | "EXP" | "LN" | "LOG10" | "LEN" | "UPPER" | "LOWER" | "TRIM" | "PROPER" | "VALUE"
        | "YEAR" | "MONTH" | "DAY" | "ROWS" | "FIRST" | "LAST" | "UNITOF" => (1, 1),
        "ROUND" | "ROUNDUP" | "ROUNDDOWN" | "ROUNDBANK" | "LOG" | "LEFT" | "RIGHT" | "WEEKDAY" => {
            (1, 2)
        }
        "MOD" | "FLOOR" | "CEILING" | "POWER" | "TEXT" | "EDATE" | "EOMONTH" | "DAYS"
        | "NUMBER" => (2, 2),
        "FIND" => (2, 3),
        "MID" | "DATE" => (3, 3),
        "SUBSTITUTE" => (3, 4),
        "PMT" | "PV" | "FV" => (3, 5),
        "AND" | "OR" | "XOR" | "SUM" | "PRODUCT" | "AVERAGE" | "MEDIAN" | "MIN" | "MAX"
        | "COUNT" | "COUNTA" | "COUNTBLANK" | "CONCAT" => (1, ANY),
        "NPV" => (2, ANY),
        "TEXTJOIN" => (3, ANY),
        _ => return None,
    })
}

/// The error of built-in `name` given a blank argument (§9.7).
pub fn blank_argument(name: &str) -> Value {
    Value::err_hint(
        "blank",
        format!("{name} was given a blank value"),
        ops::BLANK_HINT,
    )
}

/// The error for calling `written`, a function that is no built-in and not
/// declared in `doc`: refused (§13.1) or unknown, named as written, with the
/// closest function's name if `suggest`.
pub fn not_provided(written: &str, doc: &crate::doc::Doc, suggest: bool) -> Value {
    let upper = written.to_uppercase();
    let name = upper.as_str();
    if matches!(name, "TODAY" | "NOW" | "RAND" | "RANDBETWEEN") {
        return Value::err_hint(
            "unknown-name",
            format!("{name}() is not available: vinex files are deterministic"),
            if name == "TODAY" || name == "NOW" {
                "declare an input such as `as_of = 2026-12-07`"
            } else {
                "declare the value as an input"
            },
        );
    }
    let msg = format!("unknown function `{}`", crate::text::brief(written));
    if !suggest {
        return Value::err("unknown-name", msg);
    }
    let mut names: Vec<String> = BUILTINS.iter().map(|s| s.to_string()).collect();
    names.extend(doc.fns.keys().cloned());
    let sugg = crate::util::closest(name, names.iter());
    if sugg.is_empty() {
        Value::err("unknown-name", msg)
    } else {
        Value::err_hint("unknown-name", msg, format!("did you mean `{}`?", sugg[0]))
    }
}

pub const BUILTINS: &[&str] = &[
    "SUM",
    "PRODUCT",
    "MIN",
    "MAX",
    "ABS",
    "SIGN",
    "ROUND",
    "ROUNDUP",
    "ROUNDDOWN",
    "ROUNDBANK",
    "FLOOR",
    "CEILING",
    "INT",
    "MOD",
    "POWER",
    "SQRT",
    "EXP",
    "LN",
    "LOG",
    "LOG10",
    "PI",
    "COUNT",
    "COUNTA",
    "COUNTBLANK",
    "AVERAGE",
    "MEDIAN",
    "IF",
    "IFS",
    "SWITCH",
    "AND",
    "OR",
    "NOT",
    "XOR",
    "IFERROR",
    "IFNA",
    "ISBLANK",
    "ISERROR",
    "ISNUMBER",
    "ISTEXT",
    "XLOOKUP",
    "CONCAT",
    "TEXTJOIN",
    "LEN",
    "LEFT",
    "RIGHT",
    "MID",
    "UPPER",
    "LOWER",
    "PROPER",
    "TRIM",
    "SUBSTITUTE",
    "FIND",
    "TEXT",
    "VALUE",
    "DATE",
    "YEAR",
    "MONTH",
    "DAY",
    "WEEKDAY",
    "EDATE",
    "EOMONTH",
    "DAYS",
    "PMT",
    "PV",
    "FV",
    "NPV",
    "ROWS",
    "FIRST",
    "LAST",
    "NUMBER",
    "UNITOF",
    "PREV",
    "ROW",
];

/// The `div-zero` error of a finance function whose rate is -100%.
fn finance_div_zero(name: &str) -> Value {
    Value::err(
        "div-zero",
        format!("{name} with a rate of -100% divides by zero"),
    )
}

pub(crate) fn arg_err(msg: impl Into<String>) -> Value {
    Value::err("arg", msg)
}

fn num_arg(v: &Value, what: &str) -> Result<Num, Value> {
    match v {
        Value::Num(n) => Ok((**n).clone()),
        Value::Error(_) => Err(v.clone()),
        Value::Blank => Err(Value::err_hint(
            "blank",
            format!("{what} is blank"),
            "give it a default with `?? 0`",
        )),
        other => Err(Value::err(
            "type",
            format!("{what} must be a number, found {}", other.type_name()),
        )),
    }
}

fn plain_arg(v: &Value, what: &str, ev: &Evaluator) -> Result<R, Value> {
    let n = num_arg(v, what)?;
    if !ev.reg.dims(&n.unit).is_empty() {
        return Err(Value::err(
            "unit-mismatch",
            format!(
                "{what} must be a plain number, found {}",
                ops::unit_text(&n, &ev.reg)
            ),
        ));
    }
    Ok(ops::value_in(&n, &Unit::none(), &ev.reg)?.0)
}

fn text_arg(v: &Value, ev: &Evaluator) -> Result<String, Value> {
    text_arg_around(v, ev, &[])
}

/// The text a character function reads (§13.3): a plain number (a percent
/// or per mille too) as its canonical text, the JSON `value` of §14.3.
/// A quantity with a unit is a `type` error, and so are a bool and a date
/// (Excel mode has made text of them already, §10.2).
fn raw_text_arg(name: &str, v: &Value, ev: &Evaluator) -> Result<String, Value> {
    match v {
        Value::Num(n) if n.unit.is_none() => Ok(num::to_decimal_string(&n.v)),
        Value::Num(n) => {
            let unit = ops::unit_text(n, &ev.reg);
            Err(Value::err_hint(
                "type",
                format!("{name} takes text, found a quantity in {unit}"),
                format!(
                    "for its digits use `TEXT(x, \"0.00\")`; for the number, `NUMBER(x, \"{unit}\")`"
                ),
            ))
        }
        Value::Bool(_) | Value::Date(_) => {
            let hint = if matches!(v, Value::Bool(_)) {
                "write the text you mean: `IF(x, \"yes\", \"no\")`"
            } else {
                "write the date as text: `TEXT(x, \"yyyy-mm-dd\")`"
            };
            Err(Value::err_hint(
                "type",
                format!("{name} takes text, found {}", v.type_name()),
                hint,
            ))
        }
        Value::List(_) => Err(Value::err_hint(
            "type",
            format!("{name} takes text, found list"),
            "join its items: `TEXTJOIN(\", \", true, x)`",
        )),
        Value::Row(r) => {
            let msg = format!("{name} takes text, found row");
            Err(match r.cols.first() {
                Some(col) => {
                    Value::err_hint("type", msg, format!("read one of its cells: `x.{col}`"))
                }
                None => Value::err("type", msg),
            })
        }
        other => text_arg(other, ev),
    }
}

/// A part of `CONCAT` or `TEXTJOIN`, in a range too, as Excel mode writes
/// it (§10.2).
fn excel_part(v: Value, excel: bool) -> Value {
    match crate::value::excel_text(&v).filter(|_| excel) {
        Some(t) => Value::Text(t),
        None => v,
    }
}

/// How to make text of a table's values (§9.6).
pub const TABLE_TEXT_HINT: &str = "join a column's values with `TEXTJOIN(\", \", true, t.column)`";

/// [`text_arg`] of a value inside rows or tables of the tables `around`.
fn text_arg_around(v: &Value, ev: &Evaluator, around: &[usize]) -> Result<String, Value> {
    match v {
        Value::Error(_) => Err(v.clone()),
        // As for `&` (§9.6): a table's text would read none of its cells.
        Value::Table(_) => Err(Value::err_hint(
            "type",
            "cannot make text of a table",
            TABLE_TEXT_HINT,
        )),
        other => to_text_around(other, &ev.reg, around, &ev.held),
    }
}

fn date_range_error() -> Value {
    Value::err("domain", dates::RANGE_ERROR)
}

fn date_arg(v: &Value, what: &str) -> Result<i64, Value> {
    match v {
        Value::Date(d) => Ok(*d),
        Value::Error(_) => Err(v.clone()),
        other => Err(Value::err(
            "type",
            format!("{what} must be a date, found {}", other.type_name()),
        )),
    }
}

/// Calls `f` on each item of `vals`, lists and tables flattened and read in
/// place (nothing copied); the flag marks items that came from a collection
/// (Excel skips text and booleans inside ranges).
fn each_item(
    vals: &[Value],
    mut f: impl FnMut(&Value, bool) -> Result<(), Value>,
) -> Result<(), Value> {
    for v in vals {
        match v {
            Value::List(items) => items.iter().try_for_each(|x| f(x, true))?,
            Value::Table(t) => {
                for r in t.loaded() {
                    r.iter().try_for_each(|x| f(x, true))?;
                }
            }
            other => f(other, false)?,
        }
    }
    Ok(())
}

/// A running sum (`+`, §8.3): whole numbers in the unit of the sum so far,
/// both exact, are added as machine integers, and everything else through
/// [`ops::add`]; the same total, with far less work an item.
#[derive(Default)]
struct Summing {
    acc: Option<Num>,
    /// Whole numbers in `acc`'s unit not yet added to it.
    ints: i128,
}

impl Summing {
    fn add(&mut self, n: &Num, reg: &Registry) -> Result<(), Value> {
        let Some(a) = &mut self.acc else {
            self.acc = Some(n.clone());
            return Ok(());
        };
        if a.exact && n.exact && a.unit == n.unit && n.v.is_integer() {
            if let Some(i) = n.v.numer().to_i64() {
                if let Some(sum) = self.ints.checked_add(i128::from(i)) {
                    self.ints = sum;
                    a.hint = a.hint.join(n.hint);
                    return Ok(());
                }
            }
        }
        self.flush(reg)?;
        let a = self.acc.as_mut().expect("set above");
        *a = ops::add(a, n, reg, false)?;
        Ok(())
    }

    /// Adds the whole numbers kept aside to the sum.
    fn flush(&mut self, reg: &Registry) -> Result<(), Value> {
        let ints = std::mem::take(&mut self.ints);
        if let (Some(a), false) = (&mut self.acc, ints == 0) {
            let n = Num {
                v: R::from_integer(ints.into()),
                ..a.clone()
            };
            *a = ops::add(a, &n, reg, false)?;
        }
        Ok(())
    }

    /// The total: 0 for no numbers.
    fn total(mut self, reg: &Registry) -> Result<Num, Value> {
        self.flush(reg)?;
        Ok(self.acc.unwrap_or_else(|| Num::plain(int(0))))
    }
}

/// Each value of `args`, lists and tables flattened as [`flatten`] does,
/// read in place: nothing copied.
fn each_flat(args: &[Value], mut f: impl FnMut(&Value)) {
    for v in args {
        match v {
            Value::List(items) => items.iter().for_each(&mut f),
            Value::Table(t) => {
                for r in t.loaded() {
                    r.iter().for_each(&mut f);
                }
            }
            other => f(other),
        }
    }
}

/// Text arguments flattened like [`flatten`], each with the table it is a
/// cell of: it shows as in that table (§11.2).
fn flatten_text(vals: &[Value]) -> Vec<(Value, Vec<usize>)> {
    let mut out = Vec::new();
    for v in vals {
        match v {
            Value::List(items) => out.extend(items.iter().map(|x| (x.clone(), Vec::new()))),
            Value::Table(t) => {
                for r in t.loaded() {
                    out.extend(r.iter().map(|x| (x.clone(), vec![t.table])));
                }
            }
            other => out.push((other.clone(), Vec::new())),
        }
    }
    out
}

/// A whole-number argument of any size: beyond `i64` it saturates, so a
/// huge digit count or month count gives the same result as any count that
/// large (unchanged value, or a date out of range) instead of an `arg` error.
/// A fraction is `arg` (§13.4); [`arg_whole`] marks the argument, so the
/// evaluator hints to round it as written.
pub(crate) fn whole(v: &Value, what: &str, reg: &Registry) -> Result<i64, Value> {
    let n = whole_big(v, what, reg)?;
    Ok(n.to_i64()
        .unwrap_or(if n.is_negative() { i64::MIN } else { i64::MAX }))
}

/// [`whole`] without saturating: the whole number exactly.
pub(crate) fn whole_big(v: &Value, what: &str, reg: &Registry) -> Result<BigInt, Value> {
    match v {
        Value::Num(n) if n.unit.is_none() && num::is_integer(&n.v) => Ok(n.v.numer().clone()),
        Value::Num(n) if n.unit.is_none() => {
            let mut e = VxError::new(
                "arg",
                format!("{what} must be a whole number, found {}", not_whole(&n.v)),
                None,
                None,
            );
            // A fraction, to round: which argument, [`round_arg`] says.
            e.round_arg = Some(usize::MAX);
            Err(Value::Error(Rc::new(e)))
        }
        Value::Num(n) => Err(arg_err(format!(
            "{what} must be a whole number, found a quantity in {}",
            ops::unit_text(n, reg)
        ))),
        _ => as_int(v, what).map(BigInt::from),
    }
}

/// Argument `i` as a whole number ([`whole`]); a fraction's error names
/// the argument, for the evaluator's hint.
fn arg_whole(args: &[Value], i: usize, what: &str, reg: &Registry) -> Result<i64, Value> {
    whole(&args[i], what, reg).map_err(|e| round_arg(e, i))
}

/// `e` naming argument `i` as the one to round, when it is a fraction's
/// ([`whole`]).
pub(crate) fn round_arg(mut e: Value, i: usize) -> Value {
    if let Value::Error(err) = &mut e {
        if err.round_arg.is_some() {
            Rc::make_mut(err).round_arg = Some(i);
        }
    }
    e
}

/// The hint to round `written`, an argument that must be whole (§13.4).
/// An argument written in more than about 200 bytes isn't repeated.
pub(crate) fn round_hint(written: &str) -> String {
    if written.len() > 200 {
        return "round it first with `ROUNDDOWN` (toward zero, as Excel does) or `ROUND`".into();
    }
    format!(
        "round it first: `ROUNDDOWN({written})` (toward zero, as Excel does) or `ROUND({written})`"
    )
}

/// `r`, which isn't whole, written so that it doesn't look whole: its
/// decimal to 34 significant digits, or, where those round to a whole
/// number, the fraction (cut after about 1,000 bytes).
fn not_whole(r: &R) -> String {
    let decimal = num::to_decimal_string(r);
    let magnitude = decimal.strip_prefix('-').unwrap_or(&decimal);
    if num::parse_decimal(magnitude).is_ok_and(|d| !num::is_integer(&d)) {
        return decimal;
    }
    let mut fraction = format!("{}/{}", r.numer(), r.denom());
    if fraction.len() > 1000 {
        fraction.truncate(1000);
        fraction.push('…');
    }
    fraction
}

/// Argument `i` of a character function as a whole number that must be at
/// least `min` (§13.3): a length (0) or a position (1). Beyond `usize` it
/// saturates, as [`whole`] does.
fn at_least(
    args: &[Value],
    i: usize,
    what: &str,
    min: i64,
    reg: &Registry,
) -> Result<usize, Value> {
    let n = arg_whole(args, i, what, reg)?;
    if n < min {
        return Err(arg_err(format!(
            "{what} must be {min} or more, found {}",
            crate::value::display(&args[i], reg)
        )));
    }
    Ok(usize::try_from(n).unwrap_or(usize::MAX))
}

/// `XLOOKUP`'s lookup and return lists have the same length (§13.4):
/// checked before any item is read.
fn same_lengths(keys: &[Value], vals: &[Value]) -> Result<(), Value> {
    if keys.len() == vals.len() {
        return Ok(());
    }
    let items = if keys.len() == 1 { "item" } else { "items" };
    Err(arg_err(format!(
        "XLOOKUP's lookup list has {} {items} and its return list {}",
        keys.len(),
        vals.len()
    )))
}

/// ⌊a/b⌋, or ⌈a/b⌉ when `up` (b ≠ 0). A quotient above 10^10000 in size is
/// `limit` (§13.4); one below 10^-10000 rounds to 0 or ±1 by its sign.
fn rounded_quotient(a: &R, b: &R, exact: bool, up: bool) -> Result<R, Value> {
    match num::mul(a, &num::recip(b), exact) {
        Ok(q) if up => Ok(q.ceil()),
        Ok(q) => Ok(q.floor()),
        Err(num::NumError::OutOfRange { above: false }) => {
            let positive = a.is_positive() == b.is_positive();
            Ok(int(match (positive, up) {
                (true, true) => 1,
                (false, false) => -1,
                _ => 0,
            }))
        }
        Err(e) => Err(ops::range_of(e)),
    }
}

/// Whether `x to first` converts `unit` into `first`: only when they differ
/// by a currency alone and a rate is declared between the two.
fn converts_by_rate(reg: &Registry, unit: &Unit, first: &Unit) -> bool {
    ops::currency_swap(reg, unit, first)
        .is_some_and(|(from, to)| matches!(reg.find_rate(&from, &to), Ok(Some(_))))
}

fn round_mode(name: &str) -> RoundMode {
    match name {
        "ROUNDUP" => RoundMode::Up,
        "ROUNDDOWN" => RoundMode::Down,
        "ROUNDBANK" => RoundMode::HalfEven,
        _ => RoundMode::HalfAway,
    }
}

fn float_result(f: f64) -> Value {
    match num::from_f64(f) {
        Some(v) => Value::from(Num {
            v,
            unit: Unit::none(),
            hint: crate::value::Hint::None,
            exact: false,
        }),
        None => Value::err("domain", "result is not a finite number"),
    }
}

/// The money of one finance call (§13.2): the first unit given, with the
/// argument that gave it and its value as written.
/// How time is in a unit, by its dimensions (§13.2).
#[derive(PartialEq)]
enum Timed {
    /// Time exponent 0.
    Amount,
    /// Time exponent -1, per the time unit at this index.
    Per(usize),
    /// Time exponent -1, written per no time unit (`W/kJ`).
    NoPeriod,
    /// Any other time exponent.
    Other,
}

struct Money<'a> {
    name: &'a str,
    first: Option<(Unit, String, Num)>,
}

impl Money<'_> {
    /// The call's money unit; plain when no argument gave one.
    fn unit(&self) -> Unit {
        self.first
            .as_ref()
            .map_or_else(Unit::none, |(u, _, _)| u.clone())
    }
}

/// What a parameter of a built-in takes, for Excel mode's argument
/// coercion (§10.2).
#[derive(Clone, Copy, PartialEq)]
enum Takes {
    Number,
    /// A whole number: a fraction is truncated toward zero.
    Whole,
    /// The finance `type`: a non-zero number is 1 (as LibreOffice).
    Timing,
    Text,
    Date,
    /// Anything: the built-in reads its argument itself.
    Any,
}

/// What parameter `i` of built-in `name` takes (§10.2).
fn takes(name: &str, i: usize) -> Takes {
    match (name, i) {
        ("ROUND" | "ROUNDUP" | "ROUNDDOWN" | "ROUNDBANK", 1)
        | ("DATE", _)
        | ("LEFT" | "RIGHT" | "WEEKDAY" | "EDATE" | "EOMONTH", 1)
        | ("MID", 1 | 2)
        | ("FIND", 2)
        | ("SUBSTITUTE", 3) => Takes::Whole,
        ("PMT" | "PV" | "FV", 4) => Takes::Timing,
        (
            "ABS" | "SIGN" | "INT" | "SQRT" | "EXP" | "LN" | "LOG10" | "LOG" | "ROUND" | "ROUNDUP"
            | "ROUNDDOWN" | "ROUNDBANK" | "MOD" | "FLOOR" | "CEILING" | "POWER" | "PMT" | "PV"
            | "FV" | "UNITOF",
            _,
        )
        // `NPV`'s values read their own arguments (the reference rule).
        | ("NUMBER" | "NPV", 0) => Takes::Number,
        ("YEAR" | "MONTH" | "DAY" | "DAYS", _) | ("WEEKDAY" | "EDATE" | "EOMONTH", 0) => {
            Takes::Date
        }
        ("LEN" | "UPPER" | "LOWER" | "TRIM" | "PROPER" | "CONCAT", _)
        | ("LEFT" | "RIGHT" | "MID" | "TEXTJOIN", 0)
        | ("TEXTJOIN", 2..)
        | ("SUBSTITUTE", 0..=2)
        | ("FIND", 0 | 1)
        | ("TEXT", 1) => Takes::Text,
        _ => Takes::Any,
    }
}

/// Argument `v` as Excel takes it where a parameter takes `kind` (§10.2):
/// a list, row, table or error is left to the built-in.
fn excel_arg(v: &Value, kind: Takes, reg: &Registry) -> Value {
    match (kind, v) {
        (Takes::Number, Value::Blank | Value::Bool(_) | Value::Text(_) | Value::Date(_)) => {
            ops::excel_num(v, reg)
        }
        (Takes::Timing, _) => match excel_arg(v, Takes::Number, reg) {
            Value::Num(n) if n.unit.is_none() && !n.v.is_zero() => Value::num(int(1)),
            n => n,
        },
        (Takes::Whole, _) => match excel_arg(v, Takes::Number, reg) {
            Value::Num(n) if n.unit.is_none() && !n.v.is_integer() => Value::num(n.v.trunc()),
            n => n,
        },
        (Takes::Text, _) => excel_part(v.clone(), true),
        (Takes::Date, Value::Blank) => Value::Date(dates::SERIAL_0),
        (Takes::Date, Value::Num(n)) if n.unit.is_none() => serial_date(&n.v),
        (Takes::Date, Value::Bool(b)) => serial_date(&int(i64::from(*b))),
        // Text reads as a data cell: a date, or a number's serial.
        (Takes::Date, Value::Text(t)) => match crate::doc::data_literal(t, reg).0 {
            Some(d @ (Value::Date(_) | Value::Error(_))) => d,
            Some(Value::Num(n)) if n.unit.is_none() => serial_date(&n.v),
            _ => Value::err(
                "type",
                format!("cannot use text {} as a date", crate::value::quote_brief(t)),
            ),
        },
        _ => v.clone(),
    }
}

/// Excel's (year, month, day) of `v` where a date is needed, when it is a
/// serial from 0 to 60 rather than a date: Excel's calendar counts a 29
/// February 1900 (serial 60) and shows serial 0 as 1900-01-00 (§10.2).
fn excel_early_parts(v: &Value, reg: &Registry) -> Option<(i64, i64, i64)> {
    let n = match v {
        Value::Date(_) | Value::Error(_) => return None,
        // Text reads as a data cell: a date's text is that date.
        Value::Text(t) => match crate::doc::data_literal(t, reg).0 {
            Some(Value::Num(n)) => n,
            _ => return None,
        },
        _ => match ops::excel_num(v, reg) {
            Value::Num(n) => n,
            _ => return None,
        },
    };
    if !n.unit.is_none() {
        return None;
    }
    match n.v.floor().to_integer().to_i64()? {
        n @ 0..=31 => Some((1900, 1, n)),
        n @ 32..=60 => Some((1900, 2, n - 31)),
        _ => None,
    }
}

/// The date of Excel serial `n` (§10.2); a fraction is a time of that day.
fn serial_date(n: &R) -> Value {
    if n.is_negative() {
        return Value::err(
            "domain",
            format!(
                "a date serial must be 0 or more, found {}",
                num::to_decimal_string(n)
            ),
        );
    }
    let days = n
        .floor()
        .to_integer()
        .to_i128()
        .map(dates::excel_serial_date);
    match days.and_then(dates::in_range) {
        Some(d) => Value::Date(d),
        None => date_range_error(),
    }
}

/// A group of built-ins: the value of `name` when it is one of the group's.
type Group<'d> = fn(&Evaluator<'d>, &str, &[Value], Ctx) -> Result<Option<Value>, Value>;

impl<'d> Evaluator<'d> {
    /// Numbers from aggregate arguments, skipping blanks.
    fn numbers(&self, args: &[Value], ctx: Ctx, fname: &str) -> Result<Vec<Rc<Num>>, Value> {
        let mut out = Vec::new();
        self.each_number(args, ctx, fname, |n| {
            out.push(n.clone());
            Ok(())
        })?;
        Ok(out)
    }

    /// Each number of `args`, lists and tables flattened, read in place
    /// (nothing copied): blanks skipped, and in Excel mode dates read as
    /// serials, text and bools in a collection skipped and given ones read
    /// as numbers.
    fn each_number(
        &self,
        args: &[Value],
        ctx: Ctx,
        fname: &str,
        mut f: impl FnMut(&Rc<Num>) -> Result<(), Value>,
    ) -> Result<(), Value> {
        let one = |v: &Value, coll: bool| match v {
            Value::Error(_) => Err(v.clone()),
            Value::Blank => Ok(()),
            Value::Num(n) => f(n),
            Value::Text(_) | Value::Bool(_) if ctx.excel && coll => Ok(()),
            // Dates are serials, in a range too (§10.2).
            Value::Date(d) if ctx.excel => match ops::serial(*d) {
                Value::Num(n) => f(&n),
                e => Err(e),
            },
            Value::Text(_) | Value::Bool(_) if ctx.excel => match ops::excel_num(v, &self.reg) {
                Value::Num(n) => f(&n),
                e => Err(e),
            },
            other => Err(Value::err(
                "type",
                format!("{fname} needs numbers, found {}", other.type_name()),
            )),
        };
        each_item(args, one)
    }

    fn sum<N: std::borrow::Borrow<Num>>(&self, nums: &[N]) -> Result<Num, Value> {
        let mut acc = Summing::default();
        for n in nums {
            acc.add(n.borrow(), &self.reg)?;
        }
        acc.total(&self.reg)
    }

    pub(crate) fn arity(&self, name: &str, n: usize, min: usize, max: usize) -> Option<Value> {
        if n < min || n > max {
            let want = if min == max {
                format!("{min}")
            } else if max == usize::MAX {
                format!("at least {min}")
            } else {
                format!("{min} to {max}")
            };
            return Some(arg_err(format!("{name} takes {want} argument(s), got {n}")));
        }
        None
    }

    /// Built-in `name` applied to its evaluated arguments. The ones that
    /// short-circuit, `PREV` and `XLOOKUP`'s fallback are evaluated on the
    /// work stack (`Evaluator::eval_at`).
    pub fn builtin(&self, name: &str, args: Vec<Value>, ctx: Ctx) -> Value {
        match self.builtin_inner(name, &args, ctx) {
            Ok(v) => v,
            Err(e) => e,
        }
    }

    fn builtin_inner(&self, name: &str, args: &[Value], ctx: Ctx) -> Result<Value, Value> {
        // Checked before the arguments were evaluated, and again here: the
        // arms below index `args` within these counts.
        if let Some(e) = arity_of(name).and_then(|(lo, hi)| self.arity(name, args.len(), lo, hi)) {
            return Err(e);
        }
        // Excel's calendar before 1900-03-01 (§10.2): `YEAR`, `MONTH` and
        // `DAY` of a serial from 0 to 60.
        if ctx.excel && matches!(name, "YEAR" | "MONTH" | "DAY") {
            if let Some((y, m, d)) = excel_early_parts(&args[0], &self.reg) {
                return Ok(Value::num(int(match name {
                    "YEAR" => y,
                    "MONTH" => m,
                    _ => d,
                })));
            }
        }
        // Excel mode converts each argument by what its parameter takes.
        let converted: Vec<Value>;
        let args = if ctx.excel {
            converted = (args.iter().enumerate())
                .map(
                    |(i, v)| match (name, i, excel_arg(v, takes(name, i), &self.reg)) {
                        // Microsoft's EDATE page: a start that isn't a valid date is
                        // #VALUE! (EOMONTH's page: #NUM!, `domain`).
                        ("EDATE", 0, Value::Error(e)) if e.code == "domain" && !v.is_error() => {
                            Value::err("type", format!("EDATE's start must be a date: {}", e.msg))
                        }
                        (.., v) => v,
                    },
                )
                .collect();
            &converted[..]
        } else {
            args
        };
        // One method per group of built-ins (§13.1); each returns `None`
        // for a name that isn't one of its own.
        let groups: [Group<'d>; 6] = [
            Self::logic,
            Self::maths,
            Self::text,
            Self::dates,
            Self::finance,
            Self::lookups,
        ];
        for group in groups {
            if let Some(v) = group(self, name, args, ctx)? {
                return Ok(v);
            }
        }
        Err(not_provided(name, self.doc, true))
    }

    /// `b`, the second argument of `MOD`, `FLOOR` or `CEILING`, in the
    /// unit of `a`, the first (§8.3 rule 5): a plain number is taken in it.
    fn in_unit_of(&self, name: &str, a: &Num, b: &Num) -> Result<(R, bool), Value> {
        let reg = &self.reg;
        // A plain number is taken in `a`'s unit; a percent isn't, as with `+`
        // (`MOD(4%/month, 1%)`: percentage points per month are `1%/month`).
        if b.unit.is_none() && (b.hint == Hint::None || a.unit.is_none()) {
            return Ok((b.v.clone(), b.exact));
        }
        if b.unit.is_none() {
            let msg = format!(
                "{name} cannot mix {} and {}",
                ops::describe_unit(a, reg),
                ops::describe_unit(b, reg)
            );
            return Err(match reg.display_per(&a.unit) {
                Some(per) if a.hint != Hint::None => {
                    let words = per.trim_start_matches('/').replace('/', " per ");
                    let b = crate::value::fmt_num(b, reg);
                    Value::err_hint(
                        "unit-mismatch",
                        msg,
                        format!("write it per {words}: `{b}{per}`"),
                    )
                }
                _ => Value::err("unit-mismatch", msg),
            });
        }
        if reg.dims(&a.unit) != reg.dims(&b.unit) {
            let first = ops::describe_unit(a, reg);
            let msg = format!(
                "{name} cannot mix {first} and {}",
                ops::describe_unit(b, reg)
            );
            return Err(if converts_by_rate(reg, &b.unit, &a.unit) {
                Value::err_hint(
                    "unit-mismatch",
                    msg,
                    format!("convert one of them with `to {first}` first"),
                )
            } else {
                Value::err("unit-mismatch", msg)
            });
        }
        ops::value_in(b, &a.unit, reg)
    }

    /// Logic: `ISERROR`, `NOT`, `AND`, …; the ones that short-circuit are
    /// evaluated on the work stack.
    fn logic(&self, name: &str, args: &[Value], ctx: Ctx) -> Result<Option<Value>, Value> {
        let ev = |i: usize| args[i].clone();
        Ok(Some(match name {
            // ---- logic -------------------------------------------------
            // IF, IFS, SWITCH, IFERROR and IFNA short-circuit: they are
            // evaluated on the work stack (`Evaluator::eval_at`).
            "ISERROR" | "ISBLANK" | "ISNUMBER" | "ISTEXT" => {
                let v = ev(0);
                Value::Bool(match name {
                    "ISERROR" => v.is_error(),
                    "ISBLANK" => matches!(v, Value::Blank),
                    // A date is a number, its serial, in Excel mode (§10.2).
                    "ISNUMBER" => {
                        matches!(v, Value::Num(_)) || (ctx.excel && matches!(v, Value::Date(_)))
                    }
                    _ => matches!(v, Value::Text(_)),
                })
            }
            "NOT" => Value::Bool(!as_bool(&ev(0), ctx.excel, "the NOT argument")?),
            "AND" | "OR" | "XOR" => {
                let what = format!("an {name} argument");
                // Logical values read, and how many were true.
                let (mut seen, mut trues) = (0usize, 0usize);
                each_item(args, |v, coll| {
                    // Excel reads bools and numbers from a range, and a date
                    // as its serial (`as_bool`), and skips text and blanks
                    // there.
                    if let Value::Text(_) | Value::Blank = v {
                        if ctx.excel && coll {
                            return Ok(());
                        }
                    }
                    seen += 1;
                    trues += usize::from(as_bool(v, ctx.excel, &what)?);
                    Ok(())
                })?;
                if ctx.excel && seen == 0 {
                    return Err(arg_err(format!(
                        "{name} was given no logical value (Excel's #VALUE!)"
                    )));
                }
                Value::Bool(match name {
                    "AND" => trues == seen,
                    "OR" => trues > 0,
                    _ => trues % 2 == 1,
                })
            }
            _ => return Ok(None),
        }))
    }

    /// Maths, aggregates, counts and units.
    fn maths(&self, name: &str, args: &[Value], ctx: Ctx) -> Result<Option<Value>, Value> {
        let reg = &self.reg;
        let ev = |i: usize| args[i].clone();
        Ok(Some(match name {
            // ---- aggregates ---------------------------------------------
            "SUM" => {
                let mut acc = Summing::default();
                self.each_number(args, ctx, name, |n| acc.add(n, reg))?;
                Value::from(acc.total(reg)?)
            }
            "PRODUCT" => {
                let mut acc = Num::plain(R::one());
                for n in self.numbers(args, ctx, name)? {
                    acc = ops::mul(&acc, &n, reg, false)?;
                }
                Value::from(acc)
            }
            "AVERAGE" => {
                let nums = self.numbers(args, ctx, name)?;
                if nums.is_empty() {
                    return Err(Value::err("div-zero", "AVERAGE of no values"));
                }
                let s = self.sum(&nums)?;
                let mut mean = ops::mul(&s, &Num::plain(int(nums.len() as i64)), reg, true)?;
                // The mean of percents is a percent (§8.2): the sum kept
                // the hint only if every value had it.
                mean.hint = s.hint;
                Value::from(mean)
            }
            "MEDIAN" => {
                let mut nums = self.numbers(args, ctx, name)?;
                if nums.is_empty() {
                    return Err(Value::err("domain", "MEDIAN of no values"));
                }
                // A percent only when every value is one (§8.2).
                let hint = nums.iter().map(|n| n.hint).reduce(Hint::join);
                let m = nums.len() / 2;
                // The middle value, and the one below it for an even count.
                let (below, middle) = if nums.iter().all(|n| n.unit == nums[0].unit) {
                    // One unit: selected in place, in linear time, with no
                    // copy but the list of numbers.
                    nums.select_nth_unstable_by(m, |a, b| a.v.cmp(&b.v));
                    let below = (nums.len() % 2 == 0)
                        .then(|| nums[..m].iter().max_by(|a, b| a.v.cmp(&b.v)).cloned())
                        .flatten();
                    (below, nums[m].clone())
                } else {
                    // Keys are checked up front: mixed units are an error,
                    // never an inconsistent sort.
                    let values: Vec<Value> = nums.iter().cloned().map(Value::Num).collect();
                    let keys = ops::sort_keys(&values.iter().collect::<Vec<_>>(), reg, false)?;
                    let mut order: Vec<usize> = (0..nums.len()).collect();
                    order.sort_by(|&a, &b| keys[a].cmp(&keys[b]));
                    let below = (nums.len() % 2 == 0).then(|| nums[order[m - 1]].clone());
                    (below, nums[order[m]].clone())
                };
                let mut mid = match below {
                    None => (*middle).clone(),
                    Some(below) => {
                        let s = ops::add(&below, &middle, reg, false)?;
                        ops::mul(&s, &Num::plain(int(2)), reg, true)?
                    }
                };
                mid.hint = hint.unwrap_or(Hint::None);
                Value::from(mid)
            }
            "MIN" | "MAX" => {
                let mut best: Option<Value> = None;
                // A percent only when every number is one (§8.2).
                let mut hint: Option<Hint> = None;
                each_item(args, |v, coll| {
                    // Given text and booleans are numbers in Excel mode.
                    let converted;
                    let v = match v {
                        Value::Text(_) | Value::Bool(_) if ctx.excel && !coll => {
                            converted = ops::excel_num(v, reg);
                            &converted
                        }
                        v => v,
                    };
                    match v {
                        Value::Error(_) => return Err(v.clone()),
                        Value::Blank => return Ok(()),
                        Value::Text(_) | Value::Bool(_) if ctx.excel && coll => return Ok(()),
                        Value::Num(n) => hint = Some(hint.map_or(n.hint, |h| h.join(n.hint))),
                        Value::Date(_) => {}
                        other => {
                            return Err(Value::err(
                                "type",
                                format!(
                                    "{name} needs numbers or dates, found {}",
                                    other.type_name()
                                ),
                            ))
                        }
                    }
                    let better = match &best {
                        None => true,
                        Some(b) => {
                            // In the order written: the first one is the left side.
                            let o = ops::compare(b, v, reg, ctx.excel)?;
                            (name == "MIN") == (o == Ordering::Greater) && o != Ordering::Equal
                        }
                    };
                    if better {
                        best = Some(v.clone());
                    }
                    Ok(())
                })?;
                match best {
                    Some(Value::Num(n)) if hint.is_some_and(|h| h != n.hint) => {
                        let mut n = (*n).clone();
                        n.hint = hint.unwrap_or(Hint::None);
                        Value::from(n)
                    }
                    Some(b) => b,
                    None => Value::num(int(0)),
                }
            }
            "COUNT" | "COUNTA" | "COUNTBLANK" => {
                let mut n: i64 = 0;
                // Excel's COUNT counts given bools and numeric text too.
                if ctx.excel && name == "COUNT" {
                    for v in args {
                        n += i64::from(match v {
                            Value::Bool(_) => true,
                            Value::Text(_) => matches!(ops::excel_num(v, reg), Value::Num(_)),
                            _ => false,
                        });
                    }
                }
                each_flat(args, |v| {
                    n += i64::from(match name {
                        "COUNT" => matches!(v, Value::Num(_) | Value::Date(_)),
                        "COUNTA" => !matches!(v, Value::Blank),
                        // Excel counts cells holding "" as blank.
                        _ if ctx.excel => match v {
                            Value::Text(t) => t.is_empty(),
                            _ => matches!(v, Value::Blank),
                        },
                        _ => matches!(v, Value::Blank),
                    })
                });
                Value::num(int(n))
            }
            // ---- maths -------------------------------------------------
            "ROUND" | "ROUNDUP" | "ROUNDDOWN" | "ROUNDBANK" => {
                let mut n = num_arg(&ev(0), "the value")?;
                let dp = if args.len() == 2 {
                    arg_whole(args, 1, "the number of digits", reg)?
                } else {
                    0
                };
                let (v, exact) = num::round_digits(&n.v, dp, round_mode(name))
                    .map_err(|_| ops::range_error(true))?;
                n.v = v;
                n.exact &= exact;
                Value::from(n)
            }
            "ABS" => {
                let mut n = num_arg(&ev(0), "the value")?;
                n.v = n.v.abs();
                Value::from(n)
            }
            "SIGN" => {
                let n = num_arg(&ev(0), "the value")?;
                Value::num(int(if n.v.is_positive() {
                    1
                } else if n.v.is_negative() {
                    -1
                } else {
                    0
                }))
            }
            "INT" => {
                let mut n = num_arg(&ev(0), "the value")?;
                n.v = n.v.floor();
                Value::from(n)
            }
            "MOD" => {
                let a = num_arg(&ev(0), "the dividend")?;
                let b = num_arg(&ev(1), "the divisor")?;
                let (bv, b_exact) = self.in_unit_of(name, &a, &b)?;
                if bv.is_zero() {
                    return Err(Value::err(
                        "div-zero",
                        "MOD with a divisor of 0 divides by zero",
                    ));
                }
                let exact = a.exact && b_exact;
                // a − b·⌊a/b⌋ (§13.4), in a's unit.
                let fl = rounded_quotient(&a.v, &bv, exact, false)?;
                let prod = num::mul(&bv, &fl, exact).map_err(ops::range_of)?;
                let v = num::add(&a.v, &-prod, exact).map_err(ops::range_of)?;
                Value::from(ops::fit(Num {
                    v,
                    unit: a.unit.clone(),
                    // A percent when both are one, as `+` and `-` (§8.2).
                    hint: a.hint.join(b.hint),
                    exact,
                })?)
            }
            "FLOOR" | "CEILING" => {
                let x = num_arg(&ev(0), "the value")?;
                let s = num_arg(&ev(1), "the significance")?;
                let (sv, s_exact) = self.in_unit_of(name, &x, &s)?;
                // As Excel: `CEILING(x, 0)` is 0, `FLOOR(x, 0)` `#DIV/0!`.
                if sv.is_zero() && name == "CEILING" {
                    return Ok(Some(Value::from(Num { v: R::zero(), ..x })));
                }
                if sv.is_zero() {
                    return Err(Value::err(
                        "div-zero",
                        "FLOOR with a significance of 0 divides by zero",
                    ));
                }
                if x.v.is_positive() && sv.is_negative() {
                    return Err(Value::err(
                        "domain",
                        format!("{name} of a positive number needs a positive significance"),
                    ));
                }
                let exact = x.exact && s_exact;
                // s·⌊x/s⌋ or s·⌈x/s⌉ (§13.4), in x's unit, with x's hint.
                let q = rounded_quotient(&x.v, &sv, exact, name == "CEILING")?;
                Value::from(ops::fit(Num {
                    v: num::mul(&sv, &q, exact).map_err(ops::range_of)?,
                    exact,
                    ..x
                })?)
            }
            "POWER" => {
                let pow = if ctx.excel { ops::excel_pow } else { ops::pow };
                Value::from(pow(
                    &num_arg(&ev(0), "the base")?,
                    &num_arg(&ev(1), "the exponent")?,
                    reg,
                )?)
            }
            "SQRT" => {
                let n = num_arg(&ev(0), "the value")?;
                if n.v.is_negative() {
                    return Err(Value::err("domain", "square root of a negative number"));
                }
                if n.unit.0.iter().any(|(_, e)| e % 2 != 0) {
                    return Err(Value::err(
                        "unit-mismatch",
                        format!("cannot take the square root of {}", ops::unit_text(&n, reg)),
                    ));
                }
                let unit = Unit(n.unit.0.iter().map(|(u, e)| (u.clone(), e / 2)).collect());
                match num::exact_sqrt(&n.v) {
                    Some(v) => Value::from(Num {
                        v,
                        unit,
                        hint: crate::value::Hint::None,
                        exact: n.exact,
                    }),
                    None => {
                        // f64 while it holds the value (16 digits), integers
                        // beyond its range (never an f64 overflow or zero).
                        let f = num::to_f64(&n.v);
                        let v = if f.is_normal() {
                            num::from_f64(f.sqrt()).unwrap_or_else(|| num::sqrt_inexact(&n.v))
                        } else {
                            num::sqrt_inexact(&n.v)
                        };
                        Value::from(Num {
                            v,
                            unit,
                            hint: crate::value::Hint::None,
                            exact: false,
                        })
                    }
                }
            }
            "EXP" | "LN" | "LOG10" | "LOG" => {
                let x = plain_arg(&ev(0), "the value", self)?;
                if name != "EXP" && !x.is_positive() {
                    return Err(Value::err(
                        "domain",
                        format!("{name} needs a positive number"),
                    ));
                }
                // Across the whole number range, 16 digits (§8.1). LOG10
                // is LOG to base 10.
                let v = match name {
                    "EXP" => num::exp(&x).map_err(ops::range_of)?,
                    "LN" => num::ln(&x),
                    _ => {
                        let base = if args.len() == 2 {
                            plain_arg(&ev(1), "the base", self)?
                        } else {
                            int(10)
                        };
                        // As Excel: LN(x) / LN(1) divides by zero.
                        if base.is_one() {
                            return Err(Value::err(
                                "div-zero",
                                "LOG to base 1 divides by zero (LN(1) is 0)",
                            ));
                        }
                        if !base.is_positive() {
                            return Err(Value::err(
                                "domain",
                                "LOG needs a positive base other than 1",
                            ));
                        }
                        if base == int(10) {
                            num::log10(&x)
                        } else {
                            num::round_sig(&(num::ln(&x) / num::ln(&base)), 16)
                        }
                    }
                };
                Value::from(Num {
                    v,
                    unit: Unit::none(),
                    hint: crate::value::Hint::None,
                    exact: false,
                })
            }
            "PI" => float_result(std::f64::consts::PI),
            // ---- units --------------------------------------------------
            "NUMBER" => {
                let n = num_arg(&ev(0), "the value")?;
                let u = text_arg(&ev(1), self)?;
                let (unit, hint) = crate::parser::parse_unit_text(&u, reg)
                    .map_err(|e| Value::err(e.code, e.msg))?;
                let c = ops::convert(&n, &unit, crate::value::Hint::None, reg)?;
                Value::num(if hint.is_some() {
                    c.v * int(hint.scale())
                } else {
                    c.v
                })
            }
            "UNITOF" => {
                let n = num_arg(&ev(0), "the value")?;
                Value::Text(if n.hint.is_some() && n.unit.is_none() {
                    n.hint.symbol().into()
                } else {
                    // `%/year`, which `NUMBER` reads back (§8.2).
                    ops::unit_text(&n, reg)
                })
            }
            _ => return Ok(None),
        }))
    }

    /// Text.
    fn text(&self, name: &str, args: &[Value], ctx: Ctx) -> Result<Option<Value>, Value> {
        let reg = &self.reg;
        let ev = |i: usize| args[i].clone();
        Ok(Some(match name {
            // ---- text --------------------------------------------------
            "CONCAT" => {
                // Each part's characters are counted once (§14.6).
                let (mut s, mut chars) = (String::new(), 0);
                for (v, around) in flatten_text(args) {
                    let v = excel_part(v, ctx.excel);
                    let part = text_arg_around(&v, self, &around)?;
                    chars += part.chars().count();
                    if chars > MAX_TEXT {
                        return Err(text_limit_error());
                    }
                    s.push_str(&part);
                }
                Value::Text(s)
            }
            "TEXTJOIN" => {
                let sep = text_arg(&ev(0), self)?;
                let skip = as_bool(&ev(1), ctx.excel, "ignore_empty")?;
                let mut parts = Vec::new();
                for (v, around) in flatten_text(&args[2..]) {
                    let v = excel_part(v, ctx.excel);
                    let t = text_arg_around(&v, self, &around)?;
                    if !(skip && t.is_empty()) {
                        parts.push(t);
                    }
                }
                let mut pieces: Vec<&str> = parts.iter().map(String::as_str).collect();
                pieces.extend(std::iter::repeat_n(
                    sep.as_str(),
                    parts.len().saturating_sub(1),
                ));
                if too_long(&pieces) {
                    return Err(text_limit_error());
                }
                Value::Text(parts.join(&sep))
            }
            "LEN" => Value::num(int(raw_text_arg(name, &ev(0), self)?.chars().count() as i64)),
            "UPPER" | "LOWER" | "TRIM" | "PROPER" => {
                let t = raw_text_arg(name, &ev(0), self)?;
                if name != "TRIM"
                    && may_case_map_past_limit(&t)
                    && case_mapped_len(name, &t) > MAX_TEXT
                {
                    return Err(text_limit_error());
                }
                let t = match name {
                    "UPPER" => t.to_uppercase(),
                    "LOWER" => t.to_lowercase(),
                    "TRIM" => t
                        .split(' ')
                        .filter(|w| !w.is_empty())
                        .collect::<Vec<_>>()
                        .join(" "),
                    _ => proper(&t).collect(),
                };
                Value::Text(t)
            }
            "LEFT" | "RIGHT" => {
                let t: Vec<char> = raw_text_arg(name, &ev(0), self)?.chars().collect();
                let n = if args.len() == 2 {
                    at_least(args, 1, "the length", 0, reg)?
                } else {
                    1
                };
                let n = n.min(t.len());
                Value::Text(if name == "LEFT" {
                    t[..n].iter().collect()
                } else {
                    t[t.len() - n..].iter().collect()
                })
            }
            "MID" => {
                let t: Vec<char> = raw_text_arg(name, &ev(0), self)?.chars().collect();
                let start = at_least(args, 1, "the start", 1, reg)? - 1;
                let n = at_least(args, 2, "the length", 0, reg)?;
                Value::Text(t.iter().skip(start).take(n).collect())
            }
            "SUBSTITUTE" => {
                let t = raw_text_arg(name, &ev(0), self)?;
                let (from, to) = (
                    raw_text_arg(name, &ev(1), self)?,
                    raw_text_arg(name, &ev(2), self)?,
                );
                let instance = match args.len() > 3 {
                    true => Some(at_least(args, 3, "the instance", 1, reg)?),
                    false => None,
                };
                if from.is_empty() {
                    return Ok(Some(Value::Text(t)));
                }
                // The one occurrence replaced, if any; else every one.
                let one = match instance {
                    Some(k) => match t.match_indices(&from).nth(k - 1) {
                        Some((i, _)) => Some(i),
                        None => return Ok(Some(Value::Text(t))),
                    },
                    None => None,
                };
                // Its length is known before the text is built.
                // The limit counts characters, not bytes; each occurrence
                // replaced adds `grow` of them.
                let grow = to.chars().count().saturating_sub(from.chars().count());
                if grow != 0 {
                    let k = match one {
                        Some(_) => 1,
                        None => t.matches(from.as_str()).count(),
                    };
                    if t.chars().count().saturating_add(k.saturating_mul(grow)) > MAX_TEXT {
                        return Err(text_limit_error());
                    }
                }
                Value::Text(match one {
                    Some(i) => [&t[..i], &to, &t[i + from.len()..]].concat(),
                    None => t.replace(&from, &to),
                })
            }
            "FIND" => {
                let needle = raw_text_arg(name, &ev(0), self)?;
                let hay = raw_text_arg(name, &ev(1), self)?;
                let len = hay.chars().count();
                let start = match args.get(2) {
                    Some(_) => match arg_whole(args, 2, "the start", reg)? {
                        s @ 1.. if s as u64 <= len as u64 + 1 => s as usize,
                        _ => {
                            return Err(arg_err(format!(
                                "the start must be from 1 to {}, found {}",
                                len + 1,
                                crate::value::display(&args[2], reg)
                            )))
                        }
                    },
                    None => 1,
                };
                // The byte where the search starts: `start - 1` characters in.
                let from = hay
                    .char_indices()
                    .nth(start - 1)
                    .map_or(hay.len(), |(i, _)| i);
                // A needle longer than the text left can't be in it: no
                // searcher is built over it (that costs more than its steps).
                let found = if needle.len() > hay.len() - from {
                    None
                } else {
                    hay[from..].find(&needle)
                };
                match found {
                    Some(i) => {
                        Value::num(int((start + hay[from..from + i].chars().count()) as i64))
                    }
                    None => Value::err(
                        "not-found",
                        format!("{} not found", crate::value::quote_brief(&needle)),
                    ),
                }
            }
            "VALUE" => {
                // A number or a date is already a value, kept exactly.
                match ev(0) {
                    v @ (Value::Num(_) | Value::Date(_)) => return Ok(Some(v)),
                    Value::Bool(_) => {
                        return Err(Value::err_hint(
                            "type",
                            "VALUE takes text, a number or a date, found bool",
                            "write the number you mean: `IF(x, 1, 0)`",
                        ))
                    }
                    v @ (Value::List(_) | Value::Row(_)) => {
                        return Err(Value::err(
                            "type",
                            format!(
                                "VALUE takes text, a number or a date, found {}",
                                v.type_name()
                            ),
                        ))
                    }
                    _ => {}
                }
                let t = text_arg(&ev(0), self)?;
                match crate::doc::data_literal(&t, reg) {
                    (Some(v @ (Value::Num(_) | Value::Date(_) | Value::Error(_))), pair) => {
                        if let Some(pair) = pair {
                            reg.note(pair);
                        }
                        v
                    }
                    _ => Value::err(
                        "type",
                        format!("{} is not a number", crate::value::quote_brief(&t)),
                    ),
                }
            }
            "TEXT" => {
                let v = ev(0);
                // A format is written as text, never read from a display.
                let fmt = match ev(1) {
                    Value::Text(t) => t,
                    e @ Value::Error(_) => return Err(e),
                    other => {
                        // A format that suits the value, so the hint pastes.
                        let like = if matches!(v, Value::Date(_)) {
                            "yyyy-mm-dd"
                        } else {
                            "0.00"
                        };
                        return Err(Value::err_hint(
                            "type",
                            format!("TEXT's format is text, found {}", other.type_name()),
                            format!("write the format in quotes, such as `\"{like}\"`"),
                        ));
                    }
                };
                if ctx.excel {
                    return Ok(Some(Value::Text(excel_text_format(v, &fmt, reg)?)));
                }
                Value::Text(text_format(&v, &fmt)?)
            }
            _ => return Ok(None),
        }))
    }

    /// Dates.
    fn dates(&self, name: &str, args: &[Value], ctx: Ctx) -> Result<Option<Value>, Value> {
        let ev = |i: usize| args[i].clone();
        Ok(Some(match name {
            // ---- dates -------------------------------------------------
            "DATE" => {
                // Parts of any size (§8.4): they may cancel.
                let part = |i: usize, what: &str| {
                    whole_big(&args[i], what, &self.reg).map_err(|e| round_arg(e, i))
                };
                let (y, m, d) = (
                    part(0, "the year")?,
                    part(1, "the month")?,
                    part(2, "the day")?,
                );
                // Microsoft's DATE page: a year below 0 or from 10000 is
                // #NUM!. Outside Excel mode only the result's range counts.
                if ctx.excel && (y.is_negative() || y >= BigInt::from(10_000)) {
                    return Err(Value::err(
                        "domain",
                        format!("Excel's DATE takes a year from 0 to 9999, found {y}"),
                    ));
                }
                // And a year from 0 to 1899 is 1900 years later.
                let y = match ctx.excel && y < BigInt::from(1900) {
                    true => y + 1900,
                    false => y,
                };
                Value::Date(dates::date(&y, &m, &d).ok_or_else(date_range_error)?)
            }
            "YEAR" | "MONTH" | "DAY" => {
                let d = date_arg(&ev(0), "the argument")?;
                let (y, m, dd) = dates::civil_from_days(d);
                Value::num(int(match name {
                    "YEAR" => y,
                    "MONTH" => m,
                    _ => dd,
                }))
            }
            "WEEKDAY" => {
                let d = date_arg(&ev(0), "the argument")?;
                // Excel's weekdays before 1900-03-01 are a day early.
                let d = if ctx.excel {
                    dates::excel_weekday_date(d)
                } else {
                    d
                };
                let ty = if args.len() > 1 {
                    whole_big(&args[1], "the type", &self.reg).map_err(|e| round_arg(e, 1))?
                } else {
                    BigInt::one()
                };
                let (start, base) = match ty.to_i64() {
                    Some(1) => (6, 1),
                    Some(2) => (0, 1),
                    Some(3) => (0, 0),
                    Some(t @ 11..=17) => (t - 11, 1),
                    // The type as the whole number it is, every digit.
                    _ => {
                        return Err(Value::err(
                            "domain",
                            format!("WEEKDAY's type must be 1, 2, 3 or 11 to 17, found {ty}"),
                        ))
                    }
                };
                Value::num(int(dates::weekday_from(d, start) + base))
            }
            "EDATE" | "EOMONTH" => {
                let d = date_arg(&ev(0), "the start date")?;
                let n = arg_whole(args, 1, "the number of months", &self.reg)?;
                let moved = if name == "EDATE" {
                    dates::add_months(d, n)
                } else {
                    dates::end_of_month(d, n)
                };
                Value::Date(moved.ok_or_else(date_range_error)?)
            }
            "DAYS" => {
                let days =
                    int(date_arg(&ev(0), "the end date")? - date_arg(&ev(1), "the start date")?);
                if ctx.excel {
                    Value::num(days)
                } else {
                    Value::from(Num::with_unit(days, Unit::single("day")))
                }
            }
            _ => return Ok(None),
        }))
    }

    /// Finance (§13.2).
    fn finance(&self, name: &str, args: &[Value], ctx: Ctx) -> Result<Option<Value>, Value> {
        Ok(Some(match name {
            "PMT" | "PV" | "FV" => self.finance_annuity(name, args)?,
            "NPV" => self.finance_npv(args, ctx)?,
            _ => return Ok(None),
        }))
    }

    /// Rows, tables and lists (`XLOOKUP` is evaluated on the work stack).
    fn lookups(&self, name: &str, args: &[Value], ctx: Ctx) -> Result<Option<Value>, Value> {
        let ev = |i: usize| args[i].clone();
        Ok(Some(match name {
            // ---- rows ----------------------------------------------------
            "ROW" => match ctx.row {
                Some((_, r)) => Value::num(int(r as i64 + 1)),
                None => return Err(arg_err("row() only works inside a table's computed column")),
            },
            // ---- tables, lists ---------------------------------------------
            "ROWS" => match ev(0) {
                Value::Table(t) => Value::num(int(t.rows.len() as i64)),
                Value::List(l) => Value::num(int(l.len() as i64)),
                Value::Error(e) => Value::Error(e),
                other => {
                    return Err(Value::err(
                        "type",
                        format!("ROWS needs a table or list, found {}", other.type_name()),
                    ))
                }
            },
            "FIRST" | "LAST" => match ev(0) {
                Value::Table(t) if t.rows.is_empty() => {
                    Value::err("not-found", "the table is empty")
                }
                Value::Table(t) => {
                    let i = if name == "FIRST" { 0 } else { t.rows.len() - 1 };
                    Value::Row(Rc::new(t.row(i)))
                }
                Value::List(l) => {
                    let x = if name == "FIRST" { l.first() } else { l.last() };
                    x.cloned()
                        .unwrap_or_else(|| Value::err("not-found", "the list is empty"))
                }
                Value::Error(e) => Value::Error(e),
                other => {
                    return Err(Value::err(
                        "type",
                        format!("{name} needs a table or list, found {}", other.type_name()),
                    ))
                }
            },
            _ => return Ok(None),
        }))
    }

    /// `XLOOKUP(key, keys, values)`: the value matching `key`, or `None`.
    pub(crate) fn xlookup(
        &self,
        key: &Value,
        keys: &Value,
        vals: &Value,
        excel: bool,
    ) -> Result<Option<Value>, Value> {
        let (Value::List(keys), Value::List(vals)) = (keys, vals) else {
            return Err(Value::err(
                "type",
                "XLOOKUP needs two lists, e.g. XLOOKUP(\"pro\", t.plan, t.seats)",
            ));
        };
        same_lengths(keys, vals)?;
        ops::lookup_key(key, excel)?;
        // A step for the key and for each key compared, and for the value
        // returned, with their text (§14.6), counted as the scan goes: an
        // early match is cheap. Out of steps, it stops; the caller sees the
        // budget run out.
        let cost = |v: &Value| match v {
            Value::Text(s) => 1 + (s.len() / crate::eval::TEXT_STEP) as u64,
            _ => 1,
        };
        let mut owed = cost(key);
        for (i, (k, v)) in keys.iter().zip(vals.iter()).enumerate() {
            owed += cost(k);
            if i % 1024 == 1023 && !crate::limits::step(std::mem::take(&mut owed)) {
                return Ok(None);
            }
            if ops::matches(key, k, &self.reg, excel)? {
                crate::limits::step(owed + cost(v));
                return Ok(Some(v.clone()));
            }
        }
        crate::limits::step(owed);
        Ok(None)
    }

    /// A rate: plain per-period number, or percent per time (§13.2).
    fn finance_rate(&self, v: &Value) -> Result<(R, Option<Unit>), Value> {
        let n = num_arg(v, "the rate")?;
        if n.unit.is_none() {
            return Ok((n.v, None));
        }
        match n.unit.0.as_slice() {
            [(u, -1)] if self.reg.dims(&Unit::single(u)) == self.reg.dims(&Unit::single("s")) => {
                Ok((n.v, Some(Unit::single(u))))
            }
            _ => Err(arg_err(format!(
                "a rate must be a plain number or a percent per time (e.g. 6%/year), found {}",
                ops::unit_text(&n, &self.reg)
            ))),
        }
    }

    fn finance_periods(&self, v: &Value, r: &R, period: &Option<Unit>) -> Result<R, Value> {
        let n = num_arg(v, "the number of periods")?;
        if n.unit.is_none() {
            return Ok(n.v);
        }
        let time = self.reg.dims(&Unit::single("s"));
        if self.reg.dims(&n.unit) != time {
            return Err(arg_err(format!(
                "the number of periods must be a count or a time, found {}",
                ops::unit_text(&n, &self.reg)
            )));
        }
        match period {
            Some(p) => Ok(ops::value_in(&n, p, &self.reg)?.0),
            None => {
                let msg = "a time period count needs a rate with a period";
                match n.unit.0.as_slice() {
                    [(u, 1)] => Err(Value::err_hint("arg", msg, self.finance_give_period(r, u))),
                    _ => Err(arg_err(msg)),
                }
            }
        }
    }

    /// A period's name in words, its plural and its adjective (`yearly`):
    /// `second`, `seconds` for `s`; a unit of the file's own by its name.
    fn finance_period_name(&self, unit: &str) -> (String, String, Option<&'static str>) {
        const WORDS: [(&str, &str, Option<&str>); 8] = [
            ("ms", "millisecond", None),
            ("s", "second", None),
            ("min", "minute", None),
            ("h", "hour", Some("hourly")),
            ("day", "day", Some("daily")),
            ("week", "week", Some("weekly")),
            ("month", "month", Some("monthly")),
            ("year", "year", Some("yearly")),
        ];
        match WORDS.iter().find(|(u, ..)| *u == unit) {
            Some((_, word, adjective)) => (word.to_string(), format!("{word}s"), *adjective),
            None => (unit.to_string(), self.reg.def(unit).plural.clone(), None),
        }
    }

    /// The hint giving the rate `r` the period `per`: `5%/month`.
    fn finance_give_period(&self, r: &R, per: &str) -> String {
        let rate = Num {
            v: r.clone(),
            unit: Unit(vec![(per.to_string(), -1)]),
            hint: crate::value::Hint::Percent,
            exact: true,
        };
        format!("give the rate a period: `{}`", self.finance_shown(rate))
    }

    /// `n` as a hint shows it: as displayed, ungrouped so it pastes into a
    /// call (`300000 USD`, `33.33%/month`).
    fn finance_shown(&self, n: Num) -> String {
        crate::value::display(&Value::from(n), &self.reg).replace(',', "")
    }

    /// A payment and `k`, the rate's periods per payment (§13.2). A payment
    /// per a time shorter than the rate's period is converted into that
    /// period (`k` = 1): the payments of each period are summed and earn
    /// from its end. `-100 USD/month` with a `%/year` rate is
    /// `-1,200 USD/year`. Such a payment earns from the period's end
    /// wherever it is made in it, so a `type` other than 0 would be
    /// ignored: it is an `arg` error. A payment per a longer time is
    /// returned as it is, with `k` = its time over the period. An amount is
    /// one payment per period.
    ///
    /// `count` is the period count and the argument giving it, for `FV` and
    /// `PV`; `None` for an `NPV` value, which is one period's cash flow, so
    /// never per a longer time.
    fn finance_payment(
        &self,
        pmt: Num,
        period: &Option<Unit>,
        typ: &R,
        count: Option<(&R, &Value)>,
        rate: &Value,
    ) -> Result<(Num, R), Value> {
        let (the, a) = match count {
            Some(_) => ("the payment", "a payment"),
            None => ("an NPV value", "an NPV value"),
        };
        let i = match self.finance_time(&pmt.unit) {
            Timed::Amount => return Ok((pmt, R::one())),
            Timed::Per(i) => i,
            Timed::NoPeriod => {
                return Err(arg_err(format!(
                    "{the} is per time but names no period, found {}",
                    ops::unit_text(&pmt, &self.reg)
                )))
            }
            Timed::Other => {
                return Err(arg_err(format!(
                    "{the} must be an amount or an amount per time, found {}",
                    ops::unit_text(&pmt, &self.reg)
                )))
            }
        };
        let q = &pmt.unit.0[i].0;
        let Some(p) = period else {
            let r = num_arg(rate, "the rate")?.v;
            return Err(Value::err_hint(
                "arg",
                format!("{a} per time needs a rate with a period"),
                self.finance_give_period(&r, q),
            ));
        };
        let p_name = &p.0[0].0;
        // size(Q) / size(P): no more than 1 for a period no longer.
        let (ratio, _) = self.reg.ratio(&Unit::single(q), p).map_err(ops::range_of)?;
        // Periods of one size are one period, whatever their names.
        if ratio.is_one() {
            if let Some(pair) = self.reg.convention(&Unit::single(q), p) {
                self.reg.note(pair);
            }
            return Ok((pmt, R::one()));
        }
        if ratio > R::one() {
            let Some((n, nper)) = count else {
                return Err(arg_err(format!(
                    "{the} is one {}'s cash flow, found {}",
                    self.finance_period_name(p_name).0,
                    ops::unit_text(&pmt, &self.reg)
                )));
            };
            if !num::is_integer(&ratio) {
                let q = self.finance_period_name(q).0;
                return Err(arg_err(format!(
                    "{} {q} is not a whole number of {}",
                    article(&q),
                    self.finance_period_name(p_name).1
                )));
            }
            // N = n / k payments.
            if !num::is_integer(&(n / &ratio)) {
                let payments = match self.finance_period_name(q) {
                    (_, _, Some(adjective)) => format!("{adjective} payments"),
                    (q, _, None) => format!("payments per {q}"),
                };
                let nper = match nper {
                    Value::Num(x) if !x.unit.is_none() => crate::value::display(nper, &self.reg),
                    _ => crate::value::display(
                        &Value::from(Num::with_unit(n.clone(), p.clone())),
                        &self.reg,
                    ),
                };
                return Err(arg_err(format!(
                    "{nper} is not a whole number of {payments}"
                )));
            }
            // Counting a payment's periods converts between them (§8.3).
            if let Some(pair) = self.reg.convention(&Unit::single(q), p) {
                self.reg.note(pair);
            }
            return Ok((pmt, ratio));
        }
        if !typ.is_zero() {
            let (name, _, adjective) = self.finance_period_name(q);
            let q = self.reg.display(&Unit::single(q));
            let adjective = match adjective {
                Some(adjective) => format!("{} {adjective} rate", article(adjective)),
                None => format!("a rate per {name}"),
            };
            return Err(Value::err_hint(
                "arg",
                format!("payments at the start of each {name} need {adjective}"),
                format!(
                    "give the rate the payment's period: `{} to %/{q}`",
                    crate::value::display(rate, &self.reg)
                ),
            ));
        }
        let mut unit = pmt.unit.clone();
        unit.0[i].0 = p_name.clone();
        let (v, exact) = ops::value_in(&pmt, &unit, &self.reg)?;
        let pmt = Num {
            v,
            unit,
            hint: pmt.hint,
            exact,
        };
        Ok((pmt, R::one()))
    }

    /// `type`, the payment timing: 0 (end of period) or 1 (start), §13.2.
    fn finance_timing(&self, v: &Value) -> Result<R, Value> {
        let n = num_arg(v, "the payment timing")?;
        if self.reg.dims(&n.unit).is_empty() {
            let t = ops::value_in(&n, &Unit::none(), &self.reg)?.0;
            if t.is_zero() || t.is_one() {
                return Ok(t);
            }
        }
        Err(arg_err(format!(
            "the payment timing must be 0 (end of period) or 1 (start of period), found {}",
            crate::value::display(v, &self.reg)
        )))
    }

    /// How time is in `unit`, by its dimensions (§13.2).
    fn finance_time(&self, unit: &Unit) -> Timed {
        let exponent = self.reg.dims(unit).get("time").copied().unwrap_or(0);
        match exponent {
            0 => Timed::Amount,
            -1 => {
                // Its period: the one time unit it is written per.
                let time = self.reg.dims(&Unit::single("s"));
                let mut found = unit
                    .0
                    .iter()
                    .enumerate()
                    .filter(|(_, (u, _))| self.reg.dims(&Unit::single(u)) == time);
                match (found.next(), found.next()) {
                    (Some((i, (_, -1))), None) => Timed::Per(i),
                    _ => Timed::NoPeriod,
                }
            }
            _ => Timed::Other,
        }
    }

    /// `n`'s unit without its period.
    fn finance_untimed(&self, n: &Num) -> Unit {
        let mut unit = n.unit.clone();
        if let Timed::Per(i) = self.finance_time(&n.unit) {
            unit.0.remove(i);
        }
        unit
    }

    /// A present or future value: an amount, with no time in its unit (§13.2).
    fn finance_amount(&self, n: Num, role: &str) -> Result<Num, Value> {
        let msg = format!(
            "{role} must be an amount, found {}",
            ops::unit_text(&n, &self.reg)
        );
        match self.finance_time(&n.unit) {
            Timed::Amount => Ok(n),
            // A value per a period: the number as written, without it.
            Timed::Per(_) => {
                let unit = self.finance_untimed(&n);
                let written = self.finance_shown(Num { unit, ..n });
                Err(Value::err_hint(
                    "arg",
                    msg,
                    format!("an amount has no period: write `{written}`"),
                ))
            }
            Timed::NoPeriod | Timed::Other => Err(arg_err(msg)),
        }
    }

    /// `v`, the value of the argument `given` (`role`) with `unit` its unit
    /// without its period, in the call's one money unit (§13.2): the first
    /// unit given sets it and compatible units convert to it; currencies
    /// never convert (§8.5), even with a declared rate; a plain 0 goes with
    /// any unit, and another plain number beside a quantity is a mismatch.
    fn finance_money(
        &self,
        money: &mut Money,
        given: &Num,
        v: R,
        unit: Unit,
        role: &dyn Fn() -> String,
    ) -> Result<R, Value> {
        if unit.is_none() && v.is_zero() {
            return Ok(v);
        }
        let reg = &self.reg;
        let Some((first, first_role, first_given)) = &money.first else {
            money.first = Some((unit, role(), given.clone()));
            return Ok(v);
        };
        if *first == unit {
            return Ok(v);
        }
        if reg.dims(first) == reg.dims(&unit) {
            let n = Num {
                v,
                unit,
                ..given.clone()
            };
            return Ok(ops::value_in(&n, first, reg)?.0);
        }
        if first.is_none() || unit.is_none() {
            let (plain, plain_role, quantity, quantity_role) = if unit.is_none() {
                (given, role(), first, first_role.clone())
            } else {
                (first_given, first_role.clone(), &unit, role())
            };
            // The plain number, with the money unit.
            let unit = reg.mul(quantity, &plain.unit, 1).map_err(ops::range_of)?.2;
            let written = self.finance_shown(Num {
                unit,
                ..plain.clone()
            });
            return Err(Value::err_hint(
                "unit-mismatch",
                format!(
                    "{plain_role} is a plain number, {quantity_role} is in {}",
                    reg.display(quantity)
                ),
                format!("write `{written}`"),
            ));
        }
        let (a, b) = (reg.display(first), reg.display(&unit));
        let msg = format!("{} cannot mix {a} and {b}", money.name);
        if !converts_by_rate(reg, &unit, first) {
            return Err(Value::err("unit-mismatch", msg));
        }
        Err(Value::err_hint(
            "unit-mismatch",
            msg,
            format!("convert one of them with `to {a}` first"),
        ))
    }

    /// `PMT`, `FV` and `PV` (§13.2): Excel's formulas, with `k` of the
    /// rate's periods per payment of `FV` and `PV`, and `N = n / k`
    /// payments earning `R = (1 + r)^k - 1` per payment period.
    /// `NPV(rate, values…)` (§13.2): each value is one period's cash flow,
    /// discounted by `(1 + r)^i` (`num::discounted_sum`, §8.1).
    fn finance_npv(&self, args: &[Value], ctx: Ctx) -> Result<Value, Value> {
        let (r, period) = self.finance_rate(&args[0])?;
        let base = R::one() + &r;
        if base.is_zero() {
            return Err(finance_div_zero("NPV"));
        }
        let mut money = Money {
            name: "NPV",
            first: None,
        };
        // In Excel mode only numbers are cash flows, given or in a range:
        // blanks, booleans and text are skipped (Microsoft's NPV page).
        let given: Vec<Value>;
        let rest = if ctx.excel {
            given = (args[1..].iter())
                .filter(|v| !matches!(v, Value::Blank | Value::Bool(_) | Value::Text(_)))
                .cloned()
                .collect();
            &given[..]
        } else {
            &args[1..]
        };
        let values = self.numbers(rest, ctx, "NPV")?;
        let mut flows = Vec::with_capacity(values.len());
        // The last unit read, with its factor into the rate's period and
        // the money unit it gives: a list's values are classified and
        // converted once, not once each.
        let mut last: Option<(Unit, R, bool, Unit)> = None;
        for (i, v) in values.into_iter().enumerate() {
            let (x, exact, unit) = match &last {
                Some((u, f, f_exact, to)) if *u == v.unit => {
                    let exact = v.exact && *f_exact;
                    let x = num::mul(&v.v, f, exact).map_err(ops::range_of)?;
                    (x, exact, to.clone())
                }
                _ => {
                    let (flow, _) =
                        self.finance_payment((*v).clone(), &period, &R::zero(), None, &args[0])?;
                    if !v.unit.is_none() {
                        let (f, f_exact) =
                            self.reg.ratio(&v.unit, &flow.unit).map_err(ops::range_of)?;
                        let to = self.finance_untimed(&flow);
                        last = Some((v.unit.clone(), f, f_exact, to));
                    }
                    let unit = self.finance_untimed(&flow);
                    (flow.v, flow.exact, unit)
                }
            };
            let role = || format!("value {}", i + 1);
            let x = self.finance_money(&mut money, &v, x, unit, &role)?;
            flows.push((x, exact));
        }
        let (v, exact) = num::discounted_sum(&flows, &base).map_err(ops::range_of)?;
        Ok(Value::from(ops::fit(Num {
            v,
            unit: money.unit(),
            hint: crate::value::Hint::None,
            exact,
        })?))
    }

    fn finance_annuity(&self, name: &str, args: &[Value]) -> Result<Value, Value> {
        let reg = &self.reg;
        let (r, period) = self.finance_rate(&args[0])?;
        let n = self.finance_periods(&args[1], &r, &period)?;
        let typ = if args.len() >= 5 {
            self.finance_timing(&args[4])?
        } else {
            R::zero()
        };
        let mut money = Money { name, first: None };
        // The payment of FV and PV, in the money unit, and k.
        let (pmt, k) = if name == "PMT" {
            (R::zero(), R::one())
        } else {
            let given = num_arg(&args[2], "an amount")?;
            let (pmt, k) =
                self.finance_payment(given.clone(), &period, &typ, Some((&n, &args[1])), &args[0])?;
            let unit = self.finance_untimed(&pmt);
            let v =
                self.finance_money(&mut money, &given, pmt.v, unit, &|| "the payment".into())?;
            (v, k)
        };
        let power = |e: &R| {
            num::pow_int(&(R::one() + &r), e.numer()).map_err(|e| match e {
                num::PowError::DivZero => finance_div_zero(name),
                num::PowError::OutOfRange { above } => ops::range_error(above),
            })
        };
        // (1 + r)^n: the power of §8.1 for whole n, f64 otherwise.
        let (q, q_exact) = if num::is_integer(&n) {
            power(&n)?
        } else {
            (
                num::from_f64(num::to_f64(&(R::one() + &r)).powf(num::to_f64(&n)))
                    .ok_or_else(|| Value::err("domain", "result is not finite"))?,
                false,
            )
        };
        // R; k is whole, at least 1.
        let (big_r, r_exact) = if k.is_one() {
            (r.clone(), true)
        } else {
            let (x, e) = power(&k)?;
            (x - R::one(), e)
        };
        let exact = q_exact && r_exact;
        // Arithmetic that rounds instead of building huge exact values.
        let mul = |x: &R, y: &R| num::mul(x, y, exact).map_err(ops::range_of);
        let add = |x: &R, y: &R| num::add(x, y, exact).map_err(ops::range_of);
        // Divisors are checked to be non-zero before they are used.
        let div = |x: &R, y: &R| mul(x, &num::recip(y));
        let finish = |v: R, unit: Unit| -> Result<Value, Value> {
            Ok(Value::from(ops::fit(Num {
                v,
                unit,
                hint: crate::value::Hint::None,
                exact,
            })?))
        };
        // An amount (`role`) in the call's money unit.
        let amount = |money: &mut Money, i: usize, role: &'static str| -> Result<R, Value> {
            if i >= args.len() {
                return Ok(R::zero());
            }
            let n = self.finance_amount(num_arg(&args[i], "an amount")?, role)?;
            self.finance_money(money, &n, n.v.clone(), n.unit.clone(), &|| role.to_string())
        };
        let one = R::one();
        let timing = add(&one, &mul(&big_r, &typ)?)?;
        if name == "PMT" {
            if n.is_zero() {
                return Err(Value::err(
                    "domain",
                    "PMT needs a non-zero number of periods",
                ));
            }
            if timing.is_zero() {
                return Err(Value::err(
                    "div-zero",
                    "PMT divides by zero (1 + rate × type = 0)",
                ));
            }
            let pv = amount(&mut money, 2, "the present value")?;
            let fv = amount(&mut money, 3, "the future value")?;
            let v = if r.is_zero() {
                -div(&add(&pv, &fv)?, &n)?
            } else if q.is_one() {
                return Err(Value::err(
                    "div-zero",
                    "PMT divides by zero ((1 + rate)^periods = 1)",
                ));
            } else {
                let owed = mul(&r, &add(&mul(&pv, &q)?, &fv)?)?;
                -div(&owed, &mul(&timing, &add(&q, &-one.clone())?)?)?
            };
            // The money unit per period.
            let unit = match &period {
                Some(p) => reg.mul(&money.unit(), p, -1).map_err(ops::range_of)?.2,
                None => money.unit(),
            };
            return finish(v, unit);
        }
        let other = if name == "FV" {
            amount(&mut money, 3, "the present value")?
        } else {
            amount(&mut money, 3, "the future value")?
        };
        // With no growth per payment period, each payment is added.
        let growth = if big_r.is_zero() {
            div(&n, &k)?
        } else {
            div(&add(&q, &-one.clone())?, &big_r)?
        };
        let annuity = mul(&mul(&pmt, &timing)?, &growth)?;
        let v = if name == "FV" {
            -add(&mul(&other, &q)?, &annuity)?
        } else if q.is_zero() {
            return Err(finance_div_zero(name));
        } else {
            -div(&add(&other, &annuity)?, &q)?
        };
        finish(v, money.unit())
    }
}

/// `PROPER` (§13.3): a letter that follows a non-letter (or starts the
/// text) is capitalised, every other letter lowercased. A combining mark
/// is part of the letter before it: kept, and the next letter follows it.
fn proper(t: &str) -> impl Iterator<Item = char> + '_ {
    t.chars()
        .scan(false, |after_letter, c| {
            if unicode_normalization::char::is_combining_mark(c) {
                return Some((c, false, false));
            }
            let letter = c.is_alphabetic();
            let first = letter && !*after_letter;
            *after_letter = letter;
            Some((c, letter, first))
        })
        .flat_map(|(c, letter, first)| {
            let (upper, lower) = (c.to_uppercase(), c.to_lowercase());
            let kept = (!letter).then_some(c);
            upper
                .filter(move |_| first)
                .chain(lower.filter(move |_| letter && !first))
                .chain(kept)
        })
}

/// Whether `UPPER`, `LOWER` or `PROPER` of `t` may hold more than
/// [`MAX_TEXT`] characters: at most three for one, so a text of up to a
/// third of the limit fits and only a longer one is counted
/// ([`case_mapped_len`]). A bound, so `>=` would only count more texts.
fn may_case_map_past_limit(t: &str) -> bool {
    t.len().saturating_mul(3) > MAX_TEXT
}

/// The characters `UPPER`, `LOWER` or `PROPER` of `t` holds, counted
/// without building it (§14.6). `LOWER`'s final sigma is one character
/// either way.
fn case_mapped_len(name: &str, t: &str) -> usize {
    match name {
        "UPPER" => t.chars().map(|c| c.to_uppercase().count()).sum(),
        "LOWER" => t.chars().map(|c| c.to_lowercase().count()).sum(),
        _ => proper(t).count(),
    }
}

/// `a` or `an` before `word`.
fn article(word: &str) -> &'static str {
    if word.starts_with(['a', 'e', 'i', 'o', 'u']) || word.starts_with("hour") {
        "an"
    } else {
        "a"
    }
}

/// The forms of format `TEXT` reads, for its `arg` hint.
const TEXT_FORMATS: &str =
    "supported: 0, #, #,##0, 0.00, 0.0#, 0%, and dates such as yyyy-mm-dd or d mmm yyyy";

/// `TEXT` in Excel mode (§10.2): a blank is 0, numeric text its number or
/// date and other text unchanged; a date with a number format is its
/// serial, a number with a date format the date of that serial.
fn excel_text_format(v: Value, fmt: &str, reg: &Registry) -> Result<String, Value> {
    // An empty format makes empty text.
    if fmt.is_empty() {
        return Ok(String::new());
    }
    let v = match v {
        Value::Blank => Value::num(int(0)),
        Value::Text(t) => match crate::doc::data_literal(&t, reg).0 {
            Some(n @ (Value::Num(_) | Value::Date(_))) => n,
            _ => return Ok(t),
        },
        v => v,
    };
    let v = match (&v, NumberFormat::parse(fmt).is_some()) {
        (Value::Date(d), true) => ops::serial(*d),
        (Value::Num(n), false) if n.unit.is_none() && date_format(fmt).is_some() => {
            serial_date(&n.v)
        }
        _ => v,
    };
    if v.is_error() {
        return Err(v);
    }
    text_format(&v, fmt)
}

/// `TEXT(x, format)` (§13.3): a number in a number format, a date in a
/// date format. Another kind of `x`, or of format for it, is `type`;
/// another format, `arg`.
fn text_format(v: &Value, fmt: &str) -> Result<String, Value> {
    let found = |hint: &str| {
        let msg = format!("TEXT formats a number or a date, found {}", v.type_name());
        Err(match hint {
            "" => Value::err("type", msg),
            _ => Value::err_hint("type", msg, hint),
        })
    };
    match v {
        Value::Num(_) | Value::Date(_) => {}
        Value::Text(_) => return found("for text that holds a number, `VALUE(x)`"),
        Value::Bool(_) => return found("write the number you mean: `IF(x, 1, 0)`"),
        _ => return found(""),
    }
    let shown = crate::value::quote(&crate::text::brief(fmt));
    let mismatch = |what: &str, kind: &str, hint: &str| {
        Err(Value::err_hint(
            "type",
            format!("TEXT cannot format {what} with the {kind} format {shown}"),
            hint,
        ))
    };
    let number = NumberFormat::parse(fmt);
    let date = match number {
        Some(_) => None,
        None => date_format(fmt),
    };
    match (v, number, date) {
        (Value::Num(n), Some(f), _) => f.format(&n.v),
        (Value::Date(d), _, Some(parts)) => format_date(*d, &parts),
        (Value::Num(_), None, Some(_)) => {
            mismatch("a number", "date", "use a number format such as `\"0.00\"`")
        }
        (Value::Date(_), Some(_), None) => mismatch(
            "a date",
            "number",
            "use a date format such as `\"yyyy-mm-dd\"`",
        ),
        _ => Err(Value::err_hint(
            "arg",
            format!("unsupported TEXT format {shown}"),
            TEXT_FORMATS,
        )),
    }
}

/// A piece of a date format of `TEXT` (§13.3).
#[derive(Clone, Copy)]
enum DatePart {
    /// `yyyy`, `yy`.
    Year(usize),
    /// `m` to `mmmm`.
    Month(usize),
    /// `d` to `dddd`.
    Day(usize),
    Sep(char),
}

/// The pieces of a date format: the tokens `yyyy yy mmmm mmm mm m dddd ddd
/// dd d` in any letter case, separated by `-`, `/`, `.`, `,` or spaces.
fn date_format(fmt: &str) -> Option<Vec<DatePart>> {
    let mut parts = Vec::new();
    let mut chars = fmt.chars().peekable();
    while let Some(c) = chars.next() {
        let lower = c.to_ascii_lowercase();
        if matches!(lower, 'y' | 'm' | 'd') {
            let mut run = 1;
            while chars.next_if(|n| n.to_ascii_lowercase() == lower).is_some() {
                run += 1;
            }
            parts.push(match (lower, run) {
                ('y', 2 | 4) => DatePart::Year(run),
                ('m', 1..=4) => DatePart::Month(run),
                ('d', 1..=4) => DatePart::Day(run),
                _ => return None,
            });
        } else if matches!(c, '-' | '/' | '.' | ',' | ' ') {
            parts.push(DatePart::Sep(c));
        } else {
            return None;
        }
    }
    parts
        .iter()
        .any(|p| !matches!(p, DatePart::Sep(_)))
        .then_some(parts)
}

/// Date `d` written with `parts`, in English; a `limit` error, found
/// before it is built, when longer than [`MAX_TEXT`].
fn format_date(d: i64, parts: &[DatePart]) -> Result<String, Value> {
    const MONTHS: [&str; 12] = [
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ];
    const DAYS: [&str; 7] = [
        "Sunday",
        "Monday",
        "Tuesday",
        "Wednesday",
        "Thursday",
        "Friday",
        "Saturday",
    ];
    let (y, m, day) = dates::civil_from_days(d);
    let month = MONTHS[(m - 1) as usize];
    let weekday = DAYS[dates::weekday_from(d, 6) as usize];
    let len: usize = parts
        .iter()
        .map(|part| match *part {
            DatePart::Year(n) => n,
            DatePart::Month(1) => {
                if m < 10 {
                    1
                } else {
                    2
                }
            }
            DatePart::Day(1) => {
                if day < 10 {
                    1
                } else {
                    2
                }
            }
            DatePart::Month(2) | DatePart::Day(2) => 2,
            DatePart::Month(3) | DatePart::Day(3) => 3,
            DatePart::Month(_) => month.len(),
            DatePart::Day(_) => weekday.len(),
            DatePart::Sep(_) => 1,
        })
        .sum();
    if len > MAX_TEXT {
        return Err(text_limit_error());
    }
    let mut s = String::with_capacity(len);
    for part in parts {
        match *part {
            DatePart::Year(4) => s.push_str(&format!("{y:04}")),
            DatePart::Year(_) => s.push_str(&format!("{:02}", y % 100)),
            DatePart::Month(1) => s.push_str(&m.to_string()),
            DatePart::Month(2) => s.push_str(&format!("{m:02}")),
            DatePart::Month(3) => s.push_str(&month[..3]),
            DatePart::Month(_) => s.push_str(month),
            DatePart::Day(1) => s.push_str(&day.to_string()),
            DatePart::Day(2) => s.push_str(&format!("{day:02}")),
            DatePart::Day(3) => s.push_str(&weekday[..3]),
            DatePart::Day(_) => s.push_str(weekday),
            DatePart::Sep(c) => s.push(c),
        }
    }
    Ok(s)
}

/// A number format of `TEXT` (§13.3): `int [ "." frac ] [ "%" ]`, `int`
/// being `#`s then `0`s (a `,` between two of them groups thousands) and
/// `frac` `0`s then `#`s.
struct NumberFormat {
    /// The `0`s of `int`: the fewest integer digits.
    int_zeros: usize,
    grouped: bool,
    point: bool,
    /// The `0`s of `frac`, and all its placeholders: the fewest and the
    /// most decimals.
    frac_zeros: usize,
    frac_max: usize,
    percent: bool,
}

impl NumberFormat {
    fn parse(fmt: &str) -> Option<NumberFormat> {
        let (body, percent) = match fmt.strip_suffix('%') {
            Some(b) => (b, true),
            None => (fmt, false),
        };
        let (int, frac) = match body.split_once('.') {
            Some((i, f)) => (i, Some(f)),
            None => (body, None),
        };
        // `int`: `#`s then `0`s, a `,` only between two of them.
        let placeholders: String = int.chars().filter(|&c| c != ',').collect();
        let commas_inside = int
            .split(',')
            .all(|part| !part.is_empty() || !int.contains(','));
        let int_ok = placeholders
            .trim_start_matches('#')
            .bytes()
            .all(|b| b == b'0')
            && int.chars().all(|c| matches!(c, '#' | '0' | ','))
            && commas_inside;
        let frac = frac.unwrap_or("");
        let frac_ok = frac.trim_end_matches('#').bytes().all(|b| b == b'0');
        if !int_ok || !frac_ok || placeholders.len() + frac.len() == 0 {
            return None;
        }
        Some(NumberFormat {
            int_zeros: placeholders.bytes().filter(|&b| b == b'0').count(),
            grouped: int.contains(','),
            point: body.contains('.'),
            frac_zeros: frac.bytes().filter(|&b| b == b'0').count(),
            frac_max: frac.len(),
            percent,
        })
    }

    /// `v` written in this format, rounded half away from zero; a `limit`
    /// error, found before it is built, when longer than [`MAX_TEXT`].
    fn format(&self, v: &R) -> Result<String, Value> {
        let v = if self.percent {
            v * int(100)
        } else {
            v.clone()
        };
        let (ip, mut fp) = fixed_digits(&v, self.frac_max);
        // Optional decimals: trailing zeros dropped down to the `0`s.
        let keep = fp.iter().rposition(|&b| b != b'0').map_or(0, |i| i + 1);
        fp.truncate(keep.max(self.frac_zeros));
        // No sign when every digit printed is 0.
        let neg = v.is_negative() && (!ip.is_zero() || keep > 0);
        // The integer digits: at least `int_zeros`, none for a 0 without them.
        let ip = if ip.is_zero() {
            String::new()
        } else {
            ip.to_string()
        };
        let int_len = ip.len().max(self.int_zeros);
        let commas = if self.grouped {
            int_len.saturating_sub(1) / 3
        } else {
            0
        };
        let len = [neg, self.point, self.percent]
            .map(usize::from)
            .iter()
            .sum::<usize>()
            + int_len
            + commas
            + fp.len();
        if len > MAX_TEXT {
            return Err(text_limit_error());
        }
        let mut digits = "0".repeat(int_len - ip.len());
        digits.push_str(&ip);
        let mut s = String::with_capacity(len);
        if neg {
            s.push('-');
        }
        if self.grouped {
            s.push_str(&num::group_thousands(&digits));
        } else {
            s.push_str(&digits);
        }
        if self.point {
            s.push('.');
            // ASCII digits.
            s.extend(fp.iter().map(|&b| b as char));
        }
        if self.percent {
            s.push('%');
        }
        Ok(s)
    }
}

/// `|v|`'s integer part and its first `places` decimals (ASCII digits),
/// rounded half away from zero. Long division, 19 digits at a time, so the
/// work is linear in `places`: `10^places` is never built.
fn fixed_digits(v: &R, places: usize) -> (BigInt, Vec<u8>) {
    let d = v.denom();
    let (mut ip, mut r) = v.numer().abs().div_rem(d);
    let mut digits = Vec::with_capacity(places);
    while digits.len() < places {
        let k = (places - digits.len()).min(19);
        let (q, rem) = (r * BigInt::from(10u64.pow(k as u32))).div_rem(d);
        r = rem;
        // `q` < 10^k: its digits, with the leading zeros.
        let q = q.to_string();
        digits.extend(std::iter::repeat_n(b'0', k - q.len()));
        digits.extend(q.bytes());
    }
    if r * 2 >= *d {
        // Carry: …999 becomes …000 and one more on the left.
        match digits.iter().rposition(|&b| b != b'9') {
            Some(i) => {
                digits[i] += 1;
                digits[i + 1..].fill(b'0');
            }
            None => {
                digits.fill(b'0');
                ip += 1;
            }
        }
    }
    (ip, digits)
}

#[cfg(test)]
mod tests {
    use crate::doc::{parse_doc, Source, SrcLine};
    use crate::eval::{Ctx, Evaluator};
    use crate::parser::parse_expression;
    use crate::value::Value;

    /// `src` evaluated in a document holding `decls`: its display, or
    /// `!code: message` with `(hint: …)` when it has one; then each
    /// warning it raised, `[convention month ↔ day]`.
    fn eval_in(decls: &str, src: &str) -> String {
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
        let mut out = match ev.eval(&e, Ctx::top(id)) {
            Value::Error(e) => match &e.hint {
                Some(h) => format!("!{}: {} (hint: {h})", e.code, e.msg),
                None => format!("!{}: {}", e.code, e.msg),
            },
            v => crate::value::display(&v, &ev.reg),
        };
        for w in ev.warnings() {
            out.push_str(&format!(" [{} {} ↔ {}]", w.code, w.cal, w.fixed));
        }
        out
    }

    fn eval(src: &str) -> String {
        eval_in("", src)
    }

    #[test]
    fn a_not_whole_fraction_is_cut_only_beyond_1000_bytes() {
        // 10 + 1/10^k shows as 10 to 34 digits, so it is written as a
        // fraction: k = 498 takes 500 + 1 + 499 bytes.
        let near_ten = |k: u32| {
            let ten = num_bigint::BigInt::from(10);
            super::R::new(ten.pow(k + 1) + 1, ten.pow(k))
        };
        let exact = super::not_whole(&near_ten(498));
        assert!(exact.len() == 1000 && !exact.ends_with('…'), "{exact}");
        let cut = super::not_whole(&near_ten(499));
        assert!(
            cut.ends_with('…') && cut.len() == 1000 + '…'.len_utf8(),
            "{cut}"
        );
    }

    #[test]
    fn the_rounding_hint_repeats_an_argument_written_in_200_bytes_or_fewer() {
        let at_most = "1".repeat(200);
        assert!(super::round_hint(&at_most).contains(&format!("`ROUND({at_most})`")));
        let longer = "1".repeat(201);
        assert!(!super::round_hint(&longer).contains(&longer));
    }

    #[test]
    fn a_clock_function_suggests_a_date_input_and_a_random_one_an_input() {
        let date = "(hint: declare an input such as `as_of = 2026-12-07`)";
        let input = "(hint: declare the value as an input)";
        for (call, hint) in [("TODAY()", date), ("NOW()", date), ("RAND()", input)] {
            let out = eval(call);
            assert!(out.ends_with(hint), "{call}: {out}");
        }
    }

    #[test]
    fn an_argument_of_the_wrong_kind_is_a_type_error() {
        for (call, msg) in [
            ("ABS(\"a\")", "the value must be a number, found text"),
            ("SIGN([1])", "the value must be a number, found list"),
            ("UNITOF(\"a\")", "the value must be a number, found text"),
            (
                "YEAR(\"2011-04-15\")",
                "the argument must be a date, found text",
            ),
            (
                "DAYS(2021-03-15, 5)",
                "the start date must be a date, found number",
            ),
            (
                "WEEKDAY(2026-12-10, \"2\")",
                "the type must be a whole number, found text",
            ),
            (
                "DATE([2026], 1, 1)",
                "the year must be a whole number, found list",
            ),
            (
                "EDATE(2026-01-01, true)",
                "the number of months must be a whole number, found bool",
            ),
            ("ROWS(5)", "ROWS needs a table or list, found number"),
            ("LAST(5)", "LAST needs a table or list, found number"),
            (
                "PV(5%, 10, \"a\")",
                "an amount must be a number, found text",
            ),
        ] {
            assert_eq!(eval(call), format!("!type: {msg}"), "{call}");
        }
        // The right kind with a value that breaks the function's rule stays `arg`.
        assert!(eval("LEFT(\"abc\", 1.5)").starts_with("!arg: "));
        assert!(eval("LEFT(\"abc\", 2 m)").starts_with("!arg: "));
        assert!(eval("PMT(5%, 30, 100, 0, 2)").starts_with("!arg: "));
    }

    #[test]
    fn a_percent_by_a_rate_is_hinted_per_its_period_only_when_the_rate_is_a_percent() {
        assert_eq!(
            eval("MOD(4%/month, 1%)"),
            "!unit-mismatch: MOD cannot mix %/month and a dimensionless percent \
             (hint: write it per month: `1%/month`)"
        );
        assert_eq!(
            eval("MOD(4 months / 1 month^2, 1%)"),
            "!unit-mismatch: MOD cannot mix month^-1 and a dimensionless percent"
        );
    }

    #[test]
    fn outside_excel_mode_a_date_given_to_and_is_named_a_date() {
        assert_eq!(
            eval("AND(2026-01-01)"),
            "!type: an AND argument must be true or false, found date"
        );
    }

    #[test]
    fn excel_modes_edate_names_itself_only_for_a_start_out_of_the_calendar() {
        let grid = "grid g\n  A1: = EDATE(-1, 1)\n  A2: = EDATE(\"x\", 1)";
        assert_eq!(
            eval_in(grid, "g.A1"),
            "!type: EDATE's start must be a date: a date serial must be 0 or more, found -1"
        );
        assert_eq!(
            eval_in(grid, "g.A2"),
            "!type: cannot use text \"x\" as a date"
        );
    }

    #[test]
    fn excel_mode_refuses_a_date_year_below_0_or_from_10000() {
        let grid = "grid g\n  A1: = DATE(10000, -1, 1)\n  A2: = DATE(-1, 25, 1)\n  \
                    A3: = DATE(9999, 1, 1)";
        for (cell, year) in [("g.A1", "10000"), ("g.A2", "-1")] {
            assert_eq!(
                eval_in(grid, cell),
                format!("!domain: Excel's DATE takes a year from 0 to 9999, found {year}")
            );
        }
        assert_eq!(eval_in(grid, "g.A3"), "9999-01-01");
    }

    #[test]
    fn date_parts_of_any_size_cancel_exactly() {
        // 9.6e18 months are 2e15 cycles of 400 years, 2.92194e20 days.
        assert_eq!(
            eval("DATE(2000, 1 + 9600000000000000000, 1 - 292194000000000000000)"),
            "2000-01-01"
        );
        assert_eq!(
            eval("DATE(2000 + 800000000000000000, 1 - 9600000000000000000, 1)"),
            "2000-01-01"
        );
        assert_eq!(
            eval("DATE(1e30, 1, 1)"),
            format!("!domain: {}", crate::dates::RANGE_ERROR)
        );
    }

    #[test]
    fn weekday_counts_from_monday_with_type_2() {
        // 2026-12-10 is a Thursday.
        assert_eq!(eval("WEEKDAY(2026-12-10, 2)"), "4");
    }

    #[test]
    fn weekday_counts_from_monday_as_0_with_type_3() {
        assert_eq!(eval("WEEKDAY(2026-12-10, 3)"), "3");
        assert_eq!(eval("WEEKDAY(2026-12-07, 3)"), "0");
    }

    #[test]
    fn weekday_types_11_to_17_start_the_week_on_monday_to_sunday() {
        // 2026-12-10 is a Thursday.
        let got: Vec<String> = (11..=17)
            .map(|t| eval(&format!("WEEKDAY(2026-12-10, {t})")))
            .collect();
        assert_eq!(got, ["4", "3", "2", "1", "7", "6", "5"]);
    }

    #[test]
    fn weekday_types_other_than_excels_are_a_domain_error() {
        for (t, found) in [
            ("4", "4"),
            ("0", "0"),
            ("-1", "-1"),
            ("10", "10"),
            ("18", "18"),
            ("100000", "100000"),
            ("1e30", "1000000000000000000000000000000"),
            ("12345678901234567890123", "12345678901234567890123"),
            ("400%", "4"),
        ] {
            assert_eq!(
                eval(&format!("WEEKDAY(2026-12-10, {t})")),
                format!("!domain: WEEKDAY's type must be 1, 2, 3 or 11 to 17, found {found}"),
            );
        }
    }

    #[test]
    fn a_fractional_weekday_type_hints_to_round_it() {
        assert_eq!(
            eval("WEEKDAY(2026-12-10, 1.5)"),
            "!arg: the type must be a whole number, found 1.5 \
             (hint: round it first: `ROUNDDOWN(1.5)` (toward zero, as Excel does) \
             or `ROUND(1.5)`)"
        );
    }

    #[test]
    fn the_payment_timing_is_0_or_1() {
        assert_eq!(
            eval("PMT(5%, 30, 100, 0, 2)"),
            "!arg: the payment timing must be 0 (end of period) or 1 (start of period), found 2"
        );
    }

    #[test]
    fn a_present_or_future_value_is_an_amount() {
        assert_eq!(
            eval("PMT(0.5%/month, 360, 300000 USD/month)"),
            "!arg: the present value must be an amount, found USD/month \
             (hint: an amount has no period: write `300000 USD`)"
        );
    }

    #[test]
    fn each_present_and_future_value_is_named() {
        let hint = "(hint: an amount has no period: write `10 USD`)";
        for (src, role) in [
            (
                "PMT(0.5%/month, 360, 1 USD, 10 USD/month)",
                "the future value",
            ),
            (
                "FV(0.5%/month, 360, 1 USD, 10 USD/month)",
                "the present value",
            ),
            (
                "PV(0.5%/month, 360, 1 USD, 10 USD/month)",
                "the future value",
            ),
        ] {
            assert_eq!(
                eval(src),
                format!("!arg: {role} must be an amount, found USD/month {hint}")
            );
        }
    }

    #[test]
    fn a_payment_per_time_needs_a_rate_with_a_period() {
        assert_eq!(
            eval("FV(5%, 10, -100 USD/month)"),
            "!arg: a payment per time needs a rate with a period \
             (hint: give the rate a period: `5%/month`)"
        );
        assert_eq!(
            eval("PV(0.05, 10, -100 USD/week)"),
            "!arg: a payment per time needs a rate with a period \
             (hint: give the rate a period: `5%/week`)"
        );
    }

    #[test]
    fn a_payment_is_an_amount_or_per_time() {
        for (src, unit) in [
            ("FV(5%, 10, -100 USD/month^2)", "USD/month^2"),
            ("FV(0.5%/month, 10, -100 USD*month)", "USD*month"),
            ("PV(0.5%/month, 10, -100 years)", "year"),
        ] {
            assert_eq!(
                eval(src),
                format!("!arg: the payment must be an amount or an amount per time, found {unit}")
            );
        }
    }

    #[test]
    fn a_future_or_present_value_is_an_amount_in_the_money_unit() {
        assert_eq!(eval("FV(6%/year, 10 years, -100)"), "1,318.0795");
        assert_eq!(eval("FV(0.5%/month, 12 months, -100 USD)"), "1,233.56 USD");
        assert_eq!(eval("PV(0.5%/month, 12, -100 kg)"), "1,161.8932 kg");
    }

    #[test]
    fn a_plain_zero_goes_with_any_unit() {
        assert_eq!(
            eval("PMT(0.5%/month, 360 months, 300000 USD, 0, 1)"),
            "-1,789.70 USD/month"
        );
        assert_eq!(eval("FV(5%, 10, 0, -100 kg)"), "162.8895 kg");
        assert_eq!(eval("PV(5%, 10, 0, 0)"), "0");
    }

    #[test]
    fn a_plain_number_beside_a_quantity_is_a_mismatch() {
        assert_eq!(
            eval("PMT(5%, 10, 100 USD, 10)"),
            "!unit-mismatch: the future value is a plain number, the present value is in USD \
             (hint: write `10 USD`)"
        );
        assert_eq!(
            eval("FV(5%, 10, -100, 1000 USD)"),
            "!unit-mismatch: the payment is a plain number, the present value is in USD \
             (hint: write `-100 USD`)"
        );
        assert_eq!(
            eval("FV(0.5%/month, 10, -100 month^-1, 1000 USD)"),
            "!unit-mismatch: the payment is a plain number, the present value is in USD \
             (hint: write `-100 USD/month`)"
        );
    }

    #[test]
    fn currencies_never_convert_even_with_a_declared_rate() {
        assert_eq!(
            eval_in("rate EUR = 1.1 USD", "PMT(5%, 10, 100 USD, 10 EUR)"),
            "!unit-mismatch: PMT cannot mix USD and EUR \
             (hint: convert one of them with `to USD` first)"
        );
        assert_eq!(
            eval_in("rate EUR = 1.1 USD", "FV(5%, 10, -1 EUR, (10 USD to EUR))"),
            "-2.23 EUR"
        );
    }

    #[test]
    fn compatible_units_convert_to_the_first_given() {
        assert_eq!(eval("FV(5%, 10, -1 km, -1000 m)"), "14.2068 km");
        assert_eq!(
            eval("FV(5%, 10, -1 kg, -1 USD)"),
            "!unit-mismatch: FV cannot mix kg and USD"
        );
    }

    #[test]
    fn a_payment_per_a_longer_period_earns_from_its_own_period_end() {
        assert_eq!(
            eval("FV(0.5%/month, 30 years, -12000 USD/year)"),
            "977,189.38 USD"
        );
    }

    #[test]
    fn a_longer_payment_period_is_a_whole_number_of_periods() {
        assert_eq!(
            eval("FV(1%/week, 52, -100 USD/month)"),
            "!arg: a month is not a whole number of weeks"
        );
    }

    #[test]
    fn longer_payments_are_a_whole_number() {
        assert_eq!(
            eval("FV(0.5%/month, 30.5 years, -12000 USD/year)"),
            "!arg: 30.5 years is not a whole number of yearly payments"
        );
        assert_eq!(
            eval("PV(0.5%/month, 366, -12000 USD/year)"),
            "!arg: 366 months is not a whole number of yearly payments"
        );
    }

    #[test]
    fn longer_payments_at_the_start_of_their_period() {
        assert_eq!(
            eval("FV(0.5%/month, 30 years, -12000 USD/year, 0, 1)"),
            "1,037,460.28 USD"
        );
        assert_eq!(
            eval("PV(0.5%/month, 30 years, -12000 USD/year)"),
            "162,254.41 USD"
        );
        assert_eq!(eval("FV(0.5%/month, 1 year, -1200 USD/year)"), "1,200 USD");
    }

    #[test]
    fn with_no_growth_per_payment_period_each_payment_is_added() {
        for src in [
            "FV(0%/month, 30 years, -12000 USD/year)",
            "FV(0%/month, 30 years, -12000 USD/year, 0, 1)",
            "PV(0%/month, 30 years, -12000 USD/year)",
        ] {
            assert_eq!(eval(src), "360,000 USD", "{src}");
        }
        assert_eq!(eval("FV(0%, 10, -100)"), "1,000");
        // -200% a week: (1 - 2)^2 = 1 over a fortnight's two weeks.
        let decls = "unit fortnight = 2 weeks";
        assert_eq!(
            eval_in(
                decls,
                "FV(-200%/week, 4 weeks, -100 USD/fortnight, -10 USD)"
            ),
            "210 USD"
        );
    }

    #[test]
    fn a_longer_calendar_payment_with_a_fixed_period_warns() {
        assert_eq!(
            eval("FV(0%/s, 2629746, -1 USD/month)"),
            "1 USD [convention month ↔ s]"
        );
    }

    #[test]
    fn an_npv_value_is_one_periods_cash_flow() {
        assert_eq!(eval("NPV(5%/month, 100 USD/month)"), "95.24 USD");
    }

    #[test]
    fn an_npv_value_per_time_needs_a_period_no_longer_than_the_rates() {
        assert_eq!(
            eval("NPV(5%, 100 USD/month)"),
            "!arg: an NPV value per time needs a rate with a period \
             (hint: give the rate a period: `5%/month`)"
        );
        assert_eq!(
            eval("NPV(5%/month, 100 USD/year)"),
            "!arg: an NPV value is one month's cash flow, found USD/year"
        );
        assert_eq!(
            eval("NPV(5%/month, 100 USD/month^2)"),
            "!arg: an NPV value must be an amount or an amount per time, found USD/month^2"
        );
        assert_eq!(eval("NPV(5%/year, 100 USD/month)"), "1,142.86 USD");
    }

    #[test]
    fn the_values_of_npv_have_one_unit() {
        assert_eq!(
            eval_in("rate EUR = 1.1 USD", "NPV(10%, 110 USD, 121 EUR)"),
            "!unit-mismatch: NPV cannot mix USD and EUR \
             (hint: convert one of them with `to USD` first)"
        );
        assert_eq!(
            eval("NPV(10%, 110 USD, 121)"),
            "!unit-mismatch: value 2 is a plain number, value 1 is in USD \
             (hint: write `121 USD`)"
        );
        assert_eq!(
            eval("NPV(10%, 0, [121 USD, 1331 m])"),
            "!unit-mismatch: NPV cannot mix USD and m"
        );
        assert_eq!(eval("NPV(10%, 0, [121 km, 1331 m])"), "101 km");
    }

    #[test]
    fn converting_npv_values_between_calendar_and_fixed_time_warns_once() {
        assert_eq!(
            eval("NPV(1%/month, 100 USD/week, 200 USD/week)"),
            "1,283 USD [convention month ↔ week]"
        );
    }

    #[test]
    fn a_long_npv_whose_tail_is_too_small_to_count_is_a_value() {
        // 11^10000 is beyond 10^10000: the discount of the last values
        // is below the range, so small it can't change the sum.
        let mut decls = "table t\n| v |\n| - |\n".to_string();
        decls.push_str(&"| 1 |\n".repeat(10_000));
        assert_eq!(eval_in(&decls, "NPV(1000%, t.v)"), "0.1");
        assert_eq!(
            eval_in(&decls, "NPV(-95%, t.v)"),
            "!limit: result is out of range (beyond 10^10000)"
        );
    }

    #[test]
    fn periods_of_one_size_are_one_period_whatever_their_names() {
        let decls = "unit qtr = 3 months\nunit quarter = 3 months\n\
                     unit fortnight = 2 weeks\nunit biweek = 14 days";
        assert_eq!(
            eval_in(decls, "FV(1%/qtr, 8, -100 USD/quarter, 0, 1)"),
            "836.85 USD"
        );
        assert_eq!(
            eval_in(decls, "FV(1%/fortnight, 10, -100 USD/biweek, 0, 1)"),
            "1,056.68 USD"
        );
    }

    #[test]
    fn time_in_a_unit_is_read_by_dimension() {
        // Energy has time exponent -2, however it is written.
        for unit in ["kWh", "kW*h"] {
            assert_eq!(
                eval(&format!("FV(5%, 10, -100 {unit})")),
                format!("!arg: the payment must be an amount or an amount per time, found {unit}")
            );
            assert_eq!(
                eval(&format!("NPV(5%, 100 {unit})")),
                format!("!arg: an NPV value must be an amount or an amount per time, found {unit}")
            );
            assert!(
                eval(&format!("PV(5%, 10, 0, 100 {unit})")).starts_with(&format!(
                    "!arg: the future value must be an amount, found {unit}"
                ))
            );
        }
        // Per time, with its period named.
        assert_eq!(eval("FV(1%/h, 2, -10 km/h)"), "20.1 km");
        // Per time, with no period named.
        assert_eq!(
            eval("FV(5%/month, 10, -100 W/kJ)"),
            "!arg: the payment is per time but names no period, found W/kJ"
        );
    }

    /// Each finance hint, pasted where it points, gives a value; where no
    /// paste could, there is no hint.
    #[test]
    fn a_finance_hint_pasted_gives_a_value() {
        let decls = "unit seat\nrate EUR = 1.1 USD";
        // The call with `{}` where the hint applies, and what is there.
        let hinted = [
            ("PMT(0.5%/month, 360, {})", "300000 USD/month"),
            ("PV(5%/month, 10, 0, {})", "100 month^-1"),
            ("FV({}, 10, -100 USD/month)", "5%"),
            ("NPV({}, 100 USD/month)", "1/3"),
            ("PMT({}, 30 years, 1000)", "0.5%"),
            ("FV({}, 10 years, -100 USD/month, 0 USD, 1)", "6%/year"),
            ("PMT(5%, 10, 100 USD, {})", "10"),
            ("PMT(5%, 10, {}, 10 USD)", "100"),
            ("NPV(10%, 110 USD, {})", "121"),
            ("NPV(5%, {}, 10 USD)", "1/3"),
            ("PMT(5%, 10, 100 USD, {})", "10 EUR"),
            ("PMT(5%, 10, 100 USD/kg, {})", "10 EUR/kg"),
        ];
        for (call, given) in hinted {
            let src = call.replace("{}", given);
            let out = eval_in(decls, &src);
            let code = out
                .split_once("(hint: ")
                .and_then(|(_, h)| h.split('`').nth(1))
                .unwrap_or_else(|| panic!("{src}: no hint in {out}"));
            // `to USD` converts what is there; anything else replaces it.
            let pasted = if code.starts_with("to ") {
                format!("{given} {code}")
            } else {
                code.to_string()
            };
            let fixed = call.replace("{}", &pasted);
            let got = eval_in(decls, &fixed);
            assert!(!got.starts_with('!'), "{src} -> {fixed}: {got}");
        }
        let unhinted = [
            "PV(5%, 10, 0, 100 kW*h)",
            "FV(5%, 10, 0, 100 h)",
            "FV(5%, 10, 0, 100 USD/month^2)",
            "PMT(5%/month, 10, 100 W/kJ)",
            "PMT(5%, 10, 100 USD/seat, 10 USD)",
            "FV(5%, 10, -100 USD, 10 EUR/seat)",
            "PMT(5%, 10, 100 USD, 10 GBP)",
            "PMT(5%, 10, 100 kg, 10 USD)",
        ];
        for src in unhinted {
            let out = eval_in(decls, src);
            assert!(
                out.starts_with('!') && !out.contains("hint"),
                "{src}: {out}"
            );
        }
    }

    #[test]
    fn a_zero_rate_payment_repays_in_equal_parts() {
        assert_eq!(eval("PMT(0%, 10, 100)"), "-10");
        assert_eq!(eval("PMT(0%/month, 10, 100 USD)"), "-10 USD/month");
    }

    #[test]
    fn a_rate_per_a_unit_other_than_time_is_not_a_rate() {
        assert_eq!(
            eval("FV(5%/kg, 10, -100)"),
            "!arg: a rate must be a plain number or a percent per time (e.g. 6%/year), \
             found %/kg"
        );
    }

    #[test]
    fn npv_values_per_time_convert_to_the_first_values_unit() {
        assert_eq!(
            eval("NPV(5%/month, 1 t, 100 kg/week)"),
            "1.3468 t [convention month ↔ week]"
        );
    }

    /// `src`'s number and whether it is exact.
    fn eval_exact(src: &str) -> (String, bool) {
        let doc = parse_doc(&[]);
        let mut ev = Evaluator::new(&doc);
        let id = ev.add_source(Source {
            text: src.into(),
            map: vec![(0, usize::MAX, 0)],
        });
        let e = parse_expression(src, &ev.reg).unwrap();
        match ev.eval(&e, Ctx::top(id)) {
            Value::Num(n) => {
                let exact = n.exact;
                (crate::value::display(&Value::Num(n), &ev.reg), exact)
            }
            v => panic!("{src}: {}", crate::value::display(&v, &ev.reg)),
        }
    }

    #[test]
    fn a_fractional_period_count_compounds_inexactly() {
        // 100 · (1.05^2.5 − 1) / 0.05 = 259.4526…
        assert_eq!(eval_exact("FV(5%, 2.5, -100)"), ("259.4526".into(), false));
    }

    #[test]
    fn rounding_an_inexact_value_leaves_it_inexact() {
        assert_eq!(eval_exact("ROUND(SQRT(2), 2)"), ("1.41".into(), false));
        assert_eq!(eval_exact("ROUND(2 / 3, 2)"), ("0.67".into(), true));
    }

    #[test]
    fn a_remainder_of_an_inexact_value_is_inexact() {
        assert!(!eval_exact("MOD(SQRT(2), 1)").1);
        assert!(!eval_exact("MOD(3, SQRT(2))").1);
    }

    #[test]
    fn an_npv_with_an_inexact_value_is_inexact() {
        let src = "NPV(5%/month, 100 USD/week, 2^0.5 * 1 USD/week)";
        assert!(!eval_exact(src).1, "{src} is exact");
    }

    #[test]
    fn a_finance_hint_shows_numbers_as_displayed() {
        let hint = |src: &str| eval(src).split_once("(hint: ").unwrap().1.to_string();
        assert_eq!(
            hint("NPV(1/3, 100 USD/month)"),
            "give the rate a period: `33.33%/month`)"
        );
        assert_eq!(
            hint("PMT({}, 30 years, 1000)".replace("{}", "1/3").as_str()),
            "give the rate a period: `33.33%/year`)"
        );
        assert_eq!(hint("NPV(5%, 1/3, 10 USD)"), "write `0.33 USD`)");
        assert_eq!(
            hint("PMT(0.5%/month, 360, 411522.3333 USD/month)"),
            "an amount has no period: write `411522.33 USD`)"
        );
    }

    #[test]
    fn finance_messages_name_time_units_in_words() {
        let decls = "unit decade = 10 years";
        let msg = |src: &str| {
            let out = eval_in(decls, src);
            out.split(" (hint").next().unwrap().to_string()
        };
        assert_eq!(
            msg("NPV(5%/s, 100 USD/min)"),
            "!arg: an NPV value is one second's cash flow, found USD/min"
        );
        assert_eq!(
            msg("FV(1%/h, 12, -100 USD/month)"),
            "!arg: a month is not a whole number of hours"
        );
        assert_eq!(
            eval("FV(1%/min, 10, -100 USD/s, 0, 1)"),
            "!arg: payments at the start of each second need a rate per second \
             (hint: give the rate the payment's period: `1%/min to %/s`)"
        );
        for (src, start) in [
            (
                "FV(1%/decade, 1, -1 USD/year, 0, 1)",
                "each year need a yearly rate",
            ),
            (
                "FV(1%/year, 1, -1 USD/month, 0, 1)",
                "each month need a monthly rate",
            ),
            (
                "FV(1%/month, 1, -1 USD/week, 0, 1)",
                "each week need a weekly rate",
            ),
            (
                "FV(1%/week, 1, -1 USD/day, 0, 1)",
                "each day need a daily rate",
            ),
            (
                "FV(1%/day, 1, -1 USD/h, 0, 1)",
                "each hour need an hourly rate",
            ),
        ] {
            assert_eq!(msg(src), format!("!arg: payments at the start of {start}"));
        }
        for (src, whole) in [
            (
                "FV(1%/month, 18, -1 USD/year)",
                "18 months is not a whole number of yearly",
            ),
            (
                "FV(1%/day, 45, -1 USD/week)",
                "45 days is not a whole number of weekly",
            ),
            (
                "FV(1%/h, 36, -1 USD/day)",
                "36 h is not a whole number of daily",
            ),
            (
                "FV(1%/min, 90, -1 USD/h)",
                "90 min is not a whole number of hourly",
            ),
        ] {
            assert_eq!(msg(src), format!("!arg: {whole} payments"));
        }
        assert_eq!(
            msg("FV(1%/s, 90, -1 USD/min)"),
            "!arg: 90 s is not a whole number of payments per minute"
        );
        assert_eq!(
            msg("FV(1%/s, 1, -1 USD/month)"),
            "!arg: 1 s is not a whole number of monthly payments"
        );
    }

    #[test]
    fn character_functions_read_a_plain_numbers_canonical_text() {
        assert_eq!(eval("LEN(1234567)"), "7");
        for (src, want) in [
            ("LEFT(1234.5, 2)", "\"12\""),
            ("RIGHT(1234.5, 3)", "\"4.5\""),
            ("MID(1234567, 4, 2)", "\"45\""),
            ("FIND(5, 12345)", "5"),
            ("SUBSTITUTE(1234, 2, 9)", "\"1934\""),
            ("UPPER(5)", "\"5\""),
            ("LOWER(1e40)", "\"1e40\""),
            ("PROPER(1234567)", "\"1234567\""),
            ("TRIM(1234567)", "\"1234567\""),
            ("LEN(1/3)", "36"),
            ("LEN(10%)", "3"),
            ("LEN(5‰)", "5"),
        ] {
            assert_eq!(eval(src), want, "{src}");
        }
    }

    #[test]
    fn a_quantity_in_a_character_function_is_a_type_error() {
        assert_eq!(
            eval("LEN(5 USD)"),
            "!type: LEN takes text, found a quantity in USD \
             (hint: for its digits use `TEXT(x, \"0.00\")`; for the number, `NUMBER(x, \"USD\")`)"
        );
    }

    #[test]
    fn a_bool_or_a_date_in_a_character_function_is_a_type_error() {
        assert_eq!(
            eval("LEN(true)"),
            "!type: LEN takes text, found bool (hint: write the text you mean: `IF(x, \"yes\", \"no\")`)"
        );
        assert_eq!(
            eval("UPPER(2026-01-05)"),
            "!type: UPPER takes text, found date \
             (hint: write the date as text: `TEXT(x, \"yyyy-mm-dd\")`)"
        );
    }

    #[test]
    fn excel_mode_reads_a_number_bool_or_date_in_a_character_function_as_excel_writes_it() {
        assert_eq!(excel("LEN(A3)"), "4");
        assert_eq!(excel("LEFT(A3, 1)"), "\"T\"");
        assert_eq!(excel("LEN(A5)"), "5");
        assert_eq!(excel("LEN(1/3)"), "17");
        assert_eq!(excel("SUBSTITUTE(1234567, 4, A1)"), "\"1235567\"");
        assert_eq!(excel("FIND(3, 1/3)"), "3");
        assert_eq!(
            excel("LEN(5 USD)"),
            "!type: LEN takes text, found a quantity in USD (hint: for its digits use \
             `TEXT(x, \"0.00\")`; for the number, `NUMBER(x, \"USD\")`)"
        );
    }

    #[test]
    fn value_of_a_number_or_a_date_is_that_value() {
        assert_eq!(eval("VALUE(1/3) * 3"), "1");
        assert_eq!(eval("VALUE(12.5%)"), "12.5%");
        assert_eq!(eval("VALUE(5 USD)"), "5 USD");
        assert_eq!(eval("VALUE(2026-01-05)"), "2026-01-05");
    }

    #[test]
    fn value_of_a_bool_is_a_type_error() {
        assert_eq!(
            eval("VALUE(true)"),
            "!type: VALUE takes text, a number or a date, found bool \
             (hint: write the number you mean: `IF(x, 1, 0)`)"
        );
    }

    #[test]
    fn a_text_hint_pasted_gives_a_value() {
        let decls = "unit seat\nn = 3\ntable t\n| name |\n| ---- |\n| ab |";
        // The call with `{}` where the hint applies, and what is there.
        let hinted = [
            ("LEN({})", "[1234567, 5]"),
            ("LEFT({}, 1)", "t[1]"),
            ("LEN({})", "5 USD"),
            ("LEN({})", "5 kg"),
            ("LEFT({}, 2)", "12.5 USD/month"),
            ("FIND(\"5\", {})", "50 km/h"),
            ("UPPER({})", "4%/month"),
            ("TRIM({})", "3 m^2"),
            ("LEN({})", "30 USD/seat"),
            ("LEN({})", "true"),
            ("MID({}, 1, 4)", "2026-01-05"),
            ("VALUE({})", "false"),
            ("TEXT({}, \"0\")", "\"5\""),
            ("TEXT({}, \"0\")", "true"),
            ("TEXT(5, {})", "\"yyyy-mm-dd\""),
            ("TEXT(1234.5, {})", "0.00"),
            ("TEXT(2026-03-05, {})", "2026-01-01"),
            ("LEFT(\"abc\", {})", "1.9"),
            ("ROUND(1.25, {})", "1234567.5"),
            ("DATE(2026, {}, 1)", "1.5"),
            ("LEFT(\"abcdef\", {})", "n / 2"),
            ("LEFT(\"abcdef\", {})", "1.9999999"),
            ("TEXT(2026-03-05, {})", "\"0\""),
        ];
        for (call, given) in hinted {
            let src = call.replace("{}", given);
            let out = eval_in(decls, &src);
            let hint = out
                .split_once("(hint: ")
                .map(|(_, h)| h)
                .unwrap_or_else(|| panic!("{src}: no hint in {out}"));
            // Each piece of code in the hint, `x` being what is there.
            let codes: Vec<&str> = hint.split('`').skip(1).step_by(2).collect();
            assert!(!codes.is_empty(), "{src}: {out}");
            for code in codes {
                let fixed = call.replace("{}", &code.replace('x', &format!("({given})")));
                let got = eval_in(decls, &fixed);
                assert!(!got.starts_with('!'), "{src} -> {fixed}: {got}");
            }
        }
    }

    #[test]
    fn proper_capitalises_a_letter_after_a_non_letter() {
        assert_eq!(
            eval("PROPER(\"hello-world o'neil 2-way\")"),
            "\"Hello-World O'Neil 2-Way\""
        );
        assert_eq!(eval("PROPER(\"76BudGet\")"), "\"76Budget\"");
        assert_eq!(eval("PROPER(\"éCOLE  ÜBER\")"), "\"École  Über\"");
    }

    #[test]
    fn trim_removes_only_spaces() {
        assert_eq!(eval("TRIM(\"  a \t b  \")"), "\"a \\t b\"");
        assert_eq!(
            eval("TRIM(\" First   Quarter\\nEarnings \")"),
            "\"First Quarter\\nEarnings\""
        );
        assert_eq!(eval("TRIM(\"\u{a0}a\u{a0}\")"), "\"\u{a0}a\u{a0}\"");
        assert_eq!(eval("TRIM(\"   \")"), "\"\"");
    }

    #[test]
    fn a_length_below_0_or_a_start_below_1_is_an_arg_error() {
        for (src, want) in [
            (
                "LEFT(\"abc\", -1)",
                "!arg: the length must be 0 or more, found -1",
            ),
            (
                "RIGHT(\"abc\", -2)",
                "!arg: the length must be 0 or more, found -2",
            ),
            (
                "MID(\"abcdef\", 2, -1)",
                "!arg: the length must be 0 or more, found -1",
            ),
            (
                "MID(\"abcdef\", 0, 2)",
                "!arg: the start must be 1 or more, found 0",
            ),
            ("LEFT(\"abc\", 0)", "\"\""),
            ("MID(\"abc\", 4, 1)", "\"\""),
            ("MID(\"Fluid Flow\", 7, 20)", "\"Flow\""),
        ] {
            assert_eq!(eval(src), want, "{src}");
        }
    }

    #[test]
    fn substitute_replaces_one_instance_or_all() {
        for (src, want) in [
            ("SUBSTITUTE(\"abc\", \"\", \"x\")", "\"abc\""),
            ("SUBSTITUTE(\"abc\", \"\", \"x\", 1)", "\"abc\""),
            ("SUBSTITUTE(\"a-b-c\", \"-\", \"+\", 2)", "\"a-b+c\""),
            ("SUBSTITUTE(\"a-b-c\", \"-\", \"+\", 3)", "\"a-b-c\""),
            ("SUBSTITUTE(\"aaaa\", \"aa\", \"b\", 2)", "\"aab\""),
            (
                "SUBSTITUTE(\"Quarter 1, 2011\", \"1\", \"2\", 3)",
                "\"Quarter 1, 2012\"",
            ),
            (
                "SUBSTITUTE(\"a-b\", \"-\", \"+\", 0)",
                "!arg: the instance must be 1 or more, found 0",
            ),
        ] {
            assert_eq!(eval(src), want, "{src}");
        }
    }

    #[test]
    fn find_searches_from_a_start() {
        for (src, want) in [
            ("FIND(\"b\", \"abcb\", 3)", "4"),
            ("FIND(\"M\", \"Miriam McGovern\", 3)", "8"),
            ("FIND(\"\", \"abc\")", "1"),
            ("FIND(\"\", \"abc\", 4)", "4"),
            ("FIND(\"c\", \"👍🏽c\", 2)", "3"),
            (
                "FIND(\"b\", \"abc\", 5)",
                "!arg: the start must be from 1 to 4, found 5",
            ),
            (
                "FIND(\"b\", \"abc\", 0)",
                "!arg: the start must be from 1 to 4, found 0",
            ),
            ("FIND(\"a\", \"abc\", 2)", "!not-found: \"a\" not found"),
        ] {
            assert_eq!(eval(src), want, "{src}");
        }
    }

    #[test]
    fn concat_takes_at_least_one_argument() {
        assert_eq!(
            eval("CONCAT()"),
            "!arg: CONCAT takes at least 1 argument(s), got 0"
        );
        assert_eq!(eval("CONCAT([])"), "\"\"");
    }

    #[test]
    fn characters_are_code_points() {
        for (src, want) in [
            ("LEN(\"👍🏽\")", "2"),
            ("LEFT(\"👍🏽x\", 1)", "\"👍\""),
            ("RIGHT(\"x👍🏽\", 1)", "\"🏽\""),
            ("MID(\"é👍🏽x\", 3, 2)", "\"🏽x\""),
            ("FIND(\"x\", \"👍🏽x\")", "3"),
        ] {
            assert_eq!(eval(src), want, "{src}");
        }
    }

    /// Each `TEXT(x, format)` call and the text it gives.
    fn texts(cases: &[(&str, &str)]) {
        for (src, want) in cases {
            assert_eq!(eval(src), format!("\"{want}\""), "{src}");
        }
    }

    #[test]
    fn text_zeros_set_the_minimum_integer_digits() {
        texts(&[
            ("TEXT(5, \"00\")", "05"),
            ("TEXT(1234, \"0000000\")", "0001234"),
            ("TEXT(12345, \"00\")", "12345"),
            ("TEXT(5, \"#\")", "5"),
            ("TEXT(0, \"#\")", ""),
            ("TEXT(0, \"0\")", "0"),
            ("TEXT(2.5, \"0\")", "3"),
            ("TEXT(-2.5, \"0\")", "-3"),
        ]);
    }

    #[test]
    fn text_decimals_are_zeros_then_optional_hashes() {
        texts(&[
            ("TEXT(5, \"000.0\")", "005.0"),
            ("TEXT(5, \"0.0#\")", "5.0"),
            ("TEXT(5.25, \"0.0#\")", "5.25"),
            ("TEXT(5.255, \"0.0#\")", "5.26"),
            ("TEXT(5, \"0.\")", "5."),
            ("TEXT(5, \"0.##\")", "5."),
            ("TEXT(0.5, \"#.00\")", ".50"),
            ("TEXT(0.5, \".00\")", ".50"),
            ("TEXT(1234.56, \"0.00\")", "1234.56"),
            ("TEXT(9.995, \"0.00\")", "10.00"),
        ]);
    }

    #[test]
    fn text_groups_thousands_with_a_comma_between_placeholders() {
        texts(&[
            ("TEXT(1234.567, \"#,##0.00\")", "1,234.57"),
            ("TEXT(1234567, \"0,000\")", "1,234,567"),
            ("TEXT(12200000, \"#,###\")", "12,200,000"),
            ("TEXT(-1234.56, \"#,##0.00\")", "-1,234.56"),
            ("TEXT(5, \"0,000\")", "0,005"),
            ("TEXT(0, \"#,###\")", ""),
        ]);
        for fmt in [
            "#,##0,", ",0", "0,,0", "0.0,", "0#", "0.#0", "", "%", ".", "0 USD", "0%%",
        ] {
            let src = format!("TEXT(1234, \"{fmt}\")");
            assert!(
                eval(&src).starts_with("!arg: unsupported TEXT format"),
                "{src}"
            );
        }
    }

    #[test]
    fn text_percent_sign_and_units() {
        texts(&[
            ("TEXT(-0.4, \"0\")", "0"),
            ("TEXT(-0.004, \"0.00\")", "0.00"),
            ("TEXT(-0.4, \"#\")", ""),
            ("TEXT(-0.005, \"0.00\")", "-0.01"),
            ("TEXT(0.125, \"0.0%\")", "12.5%"),
            ("TEXT(0.244740088, \"0%\")", "24%"),
            ("TEXT(0.244740088, \"0.00%\")", "24.47%"),
            ("TEXT(12.5%, \"0%\")", "13%"),
            ("TEXT(5 USD, \"0.00\")", "5.00"),
            ("TEXT(1.5 km, \"0\")", "2"),
            ("TEXT(4%/month, \"0.0%\")", "4.0%"),
        ]);
    }

    #[test]
    fn text_formats_dates_with_tokens_and_separators() {
        texts(&[
            (
                "TEXT(2026-03-05, \"dddd d mmmm yyyy\")",
                "Thursday 5 March 2026",
            ),
            ("TEXT(2026-03-05, \"dd/mm/yy\")", "05/03/26"),
            ("TEXT(2026-03-05, \"YYYY-MM-DD\")", "2026-03-05"),
            ("TEXT(2026-03-05, \"mmm yyyy\")", "Mar 2026"),
            ("TEXT(2026-03-05, \"ddd, d.m.yy\")", "Thu, 5.3.26"),
            (
                "TEXT(2016-10-12, \"m mm mmm mmmm d dd ddd dddd yy yyyy\")",
                "10 10 Oct October 12 12 Wed Wednesday 16 2016",
            ),
            ("TEXT(0001-01-01, \"yyyy yy\")", "0001 01"),
        ]);
        for fmt in ["yyy", "y", "mmmmm", "ddddd", "yyyy_mm", "hh:mm", "d m Y Q"] {
            let src = format!("TEXT(2026-03-05, \"{fmt}\")");
            assert!(
                eval(&src).starts_with("!arg: unsupported TEXT format"),
                "{src}"
            );
        }
    }

    #[test]
    fn text_kind_mismatches_are_type_errors_and_other_formats_arg() {
        for (src, want) in [
            (
                "TEXT(\"abc\", \"0\")",
                "!type: TEXT formats a number or a date, found text \
                 (hint: for text that holds a number, `VALUE(x)`)",
            ),
            (
                "TEXT(true, \"0\")",
                "!type: TEXT formats a number or a date, found bool \
                 (hint: write the number you mean: `IF(x, 1, 0)`)",
            ),
            (
                "TEXT(5, \"yyyy-mm-dd\")",
                "!type: TEXT cannot format a number with the date format \"yyyy-mm-dd\" \
                 (hint: use a number format such as `\"0.00\"`)",
            ),
            (
                "TEXT(2026-03-05, \"0\")",
                "!type: TEXT cannot format a date with the number format \"0\" \
                 (hint: use a date format such as `\"yyyy-mm-dd\"`)",
            ),
            (
                "TEXT(5, \"0.0 USD\")",
                "!arg: unsupported TEXT format \"0.0 USD\" (hint: supported: 0, #, #,##0, \
                 0.00, 0.0#, 0%, and dates such as yyyy-mm-dd or d mmm yyyy)",
            ),
        ] {
            assert_eq!(eval(src), want, "{src}");
        }
    }

    #[test]
    fn text_with_a_long_format_gives_every_digit() {
        let zeros = "0".repeat(100_000);
        let decls = format!("f = \"0.{zeros}\"\ng = \"{zeros}\"");
        assert_eq!(eval_in(&decls, "LEN(TEXT(1/3, f))"), "100,002");
        assert_eq!(eval_in(&decls, "RIGHT(TEXT(2/3, f), 3)"), "\"667\"");
        assert_eq!(eval_in(&decls, "LEFT(TEXT(5, g), 3)"), "\"000\"");
        assert_eq!(eval_in(&decls, "LEN(TEXT(5, g))"), "100,000");
    }

    #[test]
    fn a_text_result_over_the_text_limit_is_a_limit_error() {
        // `z19` is 2^23 zeros, `d20` 2^20 times `dddd `: 8,388,609 digits and
        // 2,796,202 commas; 10 characters for every 5 of the format.
        let mut decls = "z0 = \"0000000000000000\"\nd0 = \"dddd \"\n".to_string();
        for i in 1..=20 {
            let j = i - 1;
            decls.push_str(&format!("z{i} = z{j} & z{j}\nd{i} = d{j} & d{j}\n"));
        }
        decls.push_str("g = \"#,##0\" & z19\nd = d20\n");
        let limit = "!limit: text longer than 10,000,000 characters";
        assert_eq!(eval_in(&decls, "TEXT(5, g)"), limit);
        assert_eq!(eval_in(&decls, "TEXT(2026-03-04, d)"), limit);
        assert_eq!(
            eval_in(&decls, "LEN(TEXT(5, LEFT(g, 7000000)))"),
            "9,333,327"
        );
    }

    /// Declarations of `name`: `piece` repeated `times` times, made by
    /// doubling (no long literal to parse).
    fn repeated(name: &str, piece: &str, times: usize) -> String {
        let mut decls = format!("{name}_0 = \"{piece}\"\n");
        let bits = usize::BITS - times.leading_zeros();
        for i in 1..bits {
            decls.push_str(&format!(
                "{name}_{i} = {name}_{j} & {name}_{j}\n",
                j = i - 1
            ));
        }
        let parts: Vec<String> = (0..bits)
            .filter(|i| times >> i & 1 == 1)
            .map(|i| format!("{name}_{i}"))
            .collect();
        decls.push_str(&format!("{name} = {}\n", parts.join(" & ")));
        decls
    }

    #[test]
    fn substitute_counts_characters_against_the_text_limit() {
        // 2 bytes each way, 1 character made 2: 16,777,216 characters.
        let decls = repeated("t", "é", 8_388_608);
        assert_eq!(
            eval_in(&decls, "SUBSTITUTE(t, \"é\", \"ab\")"),
            "!limit: text longer than 10,000,000 characters"
        );
    }

    #[test]
    fn substitute_may_make_a_text_of_exactly_the_limit() {
        // 2,500,000 "ab" made "abcd": 10,000,000 characters.
        let decls = repeated("t", "ab", 2_500_000);
        assert_eq!(
            eval_in(&decls, "LEN(SUBSTITUTE(t, \"ab\", \"abcd\"))"),
            "10,000,000"
        );
        let decls = repeated("t", "ab", 2_500_001);
        assert_eq!(
            eval_in(&decls, "SUBSTITUTE(t, \"ab\", \"abcd\")"),
            "!limit: text longer than 10,000,000 characters"
        );
    }

    #[test]
    fn text_of_a_list_is_a_type_error_without_a_hint() {
        assert_eq!(
            eval("TEXT([1], \"0\")"),
            "!type: TEXT formats a number or a date, found list"
        );
    }

    #[test]
    fn text_may_make_a_text_of_exactly_the_limit() {
        let limit = "!limit: text longer than 10,000,000 characters";
        // A month or a day of one digit is one character, of two digits two.
        let months = repeated("m", "m ", 5_000_000);
        let fewer = repeated("f", "m ", 4_000_000);
        let decls = format!("{months}{fewer}");
        assert_eq!(eval_in(&decls, "LEN(TEXT(2026-03-05, m))"), "10,000,000");
        assert_eq!(eval_in(&decls, "TEXT(2026-10-05, f)"), limit);
        let days = repeated("d", "d ", 5_000_000);
        let fewer = repeated("f", "d ", 4_000_000);
        let decls = format!("{days}{fewer}");
        assert_eq!(eval_in(&decls, "LEN(TEXT(2026-03-05, d))"), "10,000,000");
        assert_eq!(eval_in(&decls, "TEXT(2026-03-10, f)"), limit);
        let zeros = repeated("z", "0", 10_000_000);
        assert_eq!(eval_in(&zeros, "LEN(TEXT(5, z))"), "10,000,000");
    }

    #[test]
    fn concat_counts_characters_against_the_text_limit() {
        // 5,000,000 two-byte characters twice: 10,000,000 characters.
        let decls = repeated("t", "é", 5_000_000);
        assert_eq!(eval_in(&decls, "LEN(CONCAT(t, t))"), "10,000,000");
        assert_eq!(
            eval_in(&decls, "CONCAT(t, t, \"é\")"),
            "!limit: text longer than 10,000,000 characters"
        );
    }

    /// The message of `src`'s error, with `decls`.
    fn message(decls: &str, src: &str) -> String {
        let shown = eval_in(decls, src);
        assert!(
            shown.starts_with('!'),
            "{src}: {}",
            &shown[..shown.len().min(80)]
        );
        shown
    }

    #[test]
    fn find_shows_a_long_text_cut() {
        let decls = format!("big = \"{}\"", "x".repeat(5_000));
        let want = format!("!not-found: \"{}… not found", "x".repeat(999));
        assert_eq!(message(&decls, "FIND(big, \"a\")"), want);
    }

    #[test]
    fn a_quoted_text_shown_whole_is_not_marked_cut() {
        let decls = format!("big = \"{}\"", "x".repeat(999));
        let want = format!("!not-found: \"{}\" not found", "x".repeat(999));
        assert_eq!(message(&decls, "FIND(big, \"a\")"), want);
    }

    #[test]
    fn a_quoted_text_is_cut_between_escapes() {
        // `\u{1}` is shown as its 5-byte escape: 199 of them fit.
        let decls = format!("big = \"{}\"", "\\u{1}".repeat(600));
        let want = format!("!not-found: \"{}… not found", "\\u{1}".repeat(199));
        assert_eq!(message(&decls, "FIND(big, \"a\")"), want);
    }

    #[test]
    fn value_shows_a_long_text_cut() {
        let decls = format!("big = \"{}\"", "é".repeat(5_000));
        let shown = message(&decls, "VALUE(big)");
        let want = format!("!type: \"{}… is not a number", "é".repeat(499));
        assert_eq!(shown.split(" (hint").next(), Some(want.as_str()));
    }

    #[test]
    fn excel_mode_shows_a_long_text_used_as_a_number_cut() {
        let decls = format!("big = \"{}\"\ngrid g\n  A1: = big + 1", "x".repeat(5_000));
        let want = format!("!type: cannot use text \"{}… as a number", "x".repeat(999));
        assert_eq!(message(&decls, "g.A1"), want);
    }

    #[test]
    fn a_list_in_a_character_function_is_a_type_error() {
        assert_eq!(
            eval("LEFT([1234567], 3)"),
            "!type: LEFT takes text, found list \
             (hint: join its items: `TEXTJOIN(\", \", true, x)`)"
        );
    }

    #[test]
    fn a_row_in_a_character_function_is_a_type_error() {
        let decls = "table t\n| name | n |\n| ---- | - |\n| ab | 1 |";
        assert_eq!(
            eval_in(decls, "LEN(t[1])"),
            "!type: LEN takes text, found row (hint: read one of its cells: `x.name`)"
        );
    }

    #[test]
    fn value_of_a_list_or_a_row_is_a_type_error() {
        let decls = "table t\n| name |\n| ---- |\n| 5 |";
        for (src, kind) in [("VALUE([5])", "list"), ("VALUE(t[1])", "row")] {
            assert_eq!(
                eval_in(decls, src),
                format!("!type: VALUE takes text, a number or a date, found {kind}")
            );
        }
    }

    #[test]
    fn a_format_that_is_not_text_is_a_type_error() {
        assert_eq!(
            eval("TEXT(1234.5, 0.00)"),
            "!type: TEXT's format is text, found number \
             (hint: write the format in quotes, such as `\"0.00\"`)"
        );
    }

    #[test]
    fn a_format_that_is_not_text_hints_one_for_a_dates_kind() {
        assert_eq!(
            eval("TEXT(2026-01-01, 2026-01-01)"),
            "!type: TEXT's format is text, found date \
             (hint: write the format in quotes, such as `\"yyyy-mm-dd\"`)"
        );
    }

    #[test]
    fn a_case_mapped_length_is_known_before_the_text_is_built() {
        for (name, t, chars) in [
            ("UPPER", "Straße", 7),
            ("UPPER", "\u{390}", 3),
            ("LOWER", "\u{130}", 2),
            ("LOWER", "ΣΑΣ", 3),
            ("PROPER", "ßa", 3),
            ("PROPER", "ab", 2),
        ] {
            assert_eq!(super::case_mapped_len(name, t), chars, "{name}({t})");
        }
    }

    #[test]
    fn case_mapping_past_the_text_limit_is_a_limit_error() {
        let limit = "!limit: text longer than 10,000,000 characters";
        // U+0390 uppercases to 3 characters, U+0130 lowercases to 2.
        let decls = repeated("t", "\u{390}", 3_333_333);
        assert_eq!(eval_in(&decls, "LEN(UPPER(t & \"a\"))"), "10,000,000");
        assert_eq!(eval_in(&decls, "UPPER(t & \"ab\")"), limit);
        let decls = repeated("t", "\u{130}", 5_000_001);
        assert_eq!(eval_in(&decls, "LOWER(t)"), limit);
        let decls = repeated("t", " \u{390}", 2_500_001);
        assert_eq!(eval_in(&decls, "PROPER(t)"), limit);
    }

    #[test]
    fn a_fraction_where_a_whole_number_is_needed_is_an_arg_error_with_a_hint() {
        assert_eq!(
            eval("LEFT(\"abc\", 1.9)"),
            "!arg: the length must be a whole number, found 1.9 \
             (hint: round it first: `ROUNDDOWN(1.9)` (toward zero, as Excel does) or `ROUND(1.9)`)"
        );
    }

    #[test]
    fn a_fraction_where_a_whole_number_is_needed_is_shown_as_it_is_not_as_displayed() {
        let got = eval("LEFT(\"abcdef\", 1.9999999)");
        assert!(
            got.starts_with("!arg: the length must be a whole number, found 1.9999999 "),
            "{got}"
        );
        let got = eval("RIGHT(\"abc\", -1.5)");
        assert!(got.contains(", found -1.5 "), "{got}");
        let got = eval("LEFT(\"abcdef\", -1234567.5)");
        assert!(got.contains(", found -1234567.5 "), "{got}");
        let got = eval("LEFT(\"abcdef\", 1e40 + 0.5)");
        assert!(
            got.starts_with(
                "!arg: the length must be a whole number, found \
                 20000000000000000000000000000000000000001/2 "
            ),
            "{got}"
        );
    }

    #[test]
    fn the_whole_number_hint_rounds_the_argument_as_written() {
        assert_eq!(
            eval_in("n = 3", "LEFT(\"abcdef\", n  /  2 )"),
            "!arg: the length must be a whole number, found 1.5 \
             (hint: round it first: `ROUNDDOWN(n  /  2)` (toward zero, as Excel does) \
             or `ROUND(n  /  2)`)"
        );
        let got = eval("DATE(2026, 2.9999999, 1)");
        assert!(got.contains("`ROUNDDOWN(2.9999999)`"), "{got}");
    }

    #[test]
    fn the_whole_number_hint_for_a_long_argument_names_the_functions() {
        let long = format!("1.5{}", " + 0".repeat(400));
        let got = eval(&format!("LEFT(\"abc\", {long})"));
        assert!(
            got.ends_with(
                "(hint: round it first with `ROUNDDOWN` (toward zero, as Excel does) \
                 or `ROUND`)"
            ),
            "{got}"
        );
    }

    #[test]
    fn a_plain_percent_is_not_taken_in_the_first_arguments_unit() {
        assert_eq!(
            eval("MOD(4%/month, 1%)"),
            "!unit-mismatch: MOD cannot mix %/month and a dimensionless percent \
             (hint: write it per month: `1%/month`)"
        );
        assert_eq!(
            eval("FLOOR(10 USD, 5%)"),
            "!unit-mismatch: FLOOR cannot mix USD and a dimensionless percent"
        );
        assert_eq!(eval("MOD(4%/month, 1%/month)"), "0%/month");
        assert_eq!(eval("MOD(25%, 10%)"), "5%");
        assert_eq!(eval("MOD(10 USD, 3)"), "1 USD");
    }

    #[test]
    fn limits_and_indexes_take_whole_numbers_of_any_size() {
        let decls = "table t\n| a |\n| - |\n| 1 |\n| 2 |";
        assert_eq!(eval_in(decls, "ROWS(t limit 1e30)"), "2");
        assert_eq!(
            eval("[1, 2][1e30]"),
            "!ref: item 1e30 is out of range (1 to 2)"
        );
        assert_eq!(eval("[1, 2][5]"), "!ref: item 5 is out of range (1 to 2)");
        assert_eq!(
            eval("[1, 2][9223372036854775807]"),
            "!ref: item 9223372036854775807 is out of range (1 to 2)"
        );
        assert_eq!(
            eval_in(decls, "t[-1e30]"),
            "!ref: row -1e30 is out of range (1 to 2)"
        );
        assert_eq!(
            eval("[1, 2, 3][3 / 2]"),
            "!arg: a list index must be a whole number, found 1.5 \
             (hint: round it first: `ROUNDDOWN(3 / 2)` (toward zero, as Excel does) \
             or `ROUND(3 / 2)`)"
        );
        assert_eq!(
            eval_in(decls, "ROWS(t limit 1.5)"),
            "!arg: `limit` must be a whole number, found 1.5 \
             (hint: round it first: `ROUNDDOWN(1.5)` (toward zero, as Excel does) \
             or `ROUND(1.5)`)"
        );
    }

    #[test]
    fn a_quantity_where_a_whole_number_is_needed_names_its_unit() {
        assert_eq!(
            eval("LEFT(\"abc\", 2 m)"),
            "!arg: the length must be a whole number, found a quantity in m"
        );
        assert_eq!(
            eval("DATE(2026, 1, 4%/month)"),
            "!arg: the day must be a whole number, found a quantity in %/month"
        );
    }

    #[test]
    fn mod_takes_a_plain_divisor_in_the_dividends_unit() {
        assert_eq!(eval("MOD(10 USD, 3)"), "1 USD");
    }

    #[test]
    fn mod_by_zero_is_div_zero() {
        assert_eq!(
            eval("MOD(5 USD, 0)"),
            "!div-zero: MOD with a divisor of 0 divides by zero"
        );
    }

    #[test]
    fn mod_keeps_a_percent_when_both_arguments_are_percents() {
        assert_eq!(eval("MOD(25%, 10%)"), "5%");
        assert_eq!(eval("MOD(25%, 0.1)"), "0.05");
        assert_eq!(eval("MOD(0.25, 10%)"), "0.05");
    }

    #[test]
    fn mod_of_other_dimensions_is_a_unit_mismatch() {
        assert_eq!(
            eval("MOD(10, 3 USD)"),
            "!unit-mismatch: MOD cannot mix a plain number and USD"
        );
        assert_eq!(
            eval("MOD(10 USD, 3 m)"),
            "!unit-mismatch: MOD cannot mix USD and m"
        );
        assert_eq!(
            eval("MOD(10 USD, 3 EUR)"),
            "!unit-mismatch: MOD cannot mix USD and EUR"
        );
        assert_eq!(
            eval_in("rate EUR = 1.1 USD", "MOD(10 USD, 3 EUR)"),
            "!unit-mismatch: MOD cannot mix USD and EUR \
             (hint: convert one of them with `to USD` first)"
        );
    }

    #[test]
    fn mod_of_a_quotient_below_the_range_is_exact() {
        assert_eq!(eval("MOD(1e-9999, 1e9999) == 1e-9999"), "true");
        assert_eq!(eval("MOD(-1e-9999, 1e9999) == 1e9999 - 1e-9999"), "true");
        assert_eq!(eval("MOD(1e-9999, -1e9999) == 1e-9999 - 1e9999"), "true");
    }

    #[test]
    fn mod_of_a_quotient_above_the_range_is_a_limit_error() {
        assert_eq!(
            eval("MOD(1e9999, 1e-9999)"),
            "!limit: result is out of range (beyond 10^10000)"
        );
    }

    #[test]
    fn floor_rounds_down_to_a_multiple_of_the_significance() {
        for (src, want) in [
            ("FLOOR(3.7, 2)", "2"),
            ("FLOOR(-2.5, -2)", "-2"),
            ("FLOOR(-2.5, 2)", "-4"),
            ("FLOOR(1.58, 0.1)", "1.5"),
            ("FLOOR(0.234, 0.01)", "0.23"),
        ] {
            assert_eq!(eval(src), want, "{src}");
        }
    }

    #[test]
    fn floor_with_a_significance_of_0_is_div_zero() {
        assert_eq!(
            eval("FLOOR(5, 0)"),
            "!div-zero: FLOOR with a significance of 0 divides by zero"
        );
    }

    #[test]
    fn floor_by_an_inexact_significance_is_inexact() {
        assert!(!eval_exact("FLOOR(3, SQRT(2))").1);
        assert!(eval_exact("FLOOR(3, 2)").1);
    }

    #[test]
    fn floor_of_a_positive_number_by_a_negative_significance_is_a_domain_error() {
        assert_eq!(
            eval("FLOOR(2.5, -2)"),
            "!domain: FLOOR of a positive number needs a positive significance"
        );
        assert_eq!(eval("FLOOR(0, -2)"), "0");
        assert_eq!(
            eval("CEILING(2.5, -2)"),
            "!domain: CEILING of a positive number needs a positive significance"
        );
    }

    #[test]
    fn ceiling_rounds_up_to_a_multiple_of_the_significance() {
        for (src, want) in [
            ("CEILING(2.5, 1)", "3"),
            ("CEILING(-2.5, -2)", "-4"),
            ("CEILING(-2.5, 2)", "-2"),
            ("CEILING(1.5, 0.1)", "1.5"),
            ("CEILING(0.234, 0.01)", "0.24"),
        ] {
            assert_eq!(eval(src), want, "{src}");
        }
    }

    #[test]
    fn ceiling_with_a_significance_of_0_is_0() {
        assert_eq!(eval("CEILING(5, 0)"), "0");
        assert_eq!(eval("CEILING(5 USD, 0)"), "0 USD");
    }

    #[test]
    fn count_counts_numbers_and_dates() {
        assert_eq!(eval("COUNT([2026-01-01, 1])"), "2");
        assert_eq!(eval("COUNT(2026-01-01, \"a\", true, 2 USD, [blank])"), "2");
    }

    #[test]
    fn xlookup_lists_of_different_lengths_are_an_arg_error() {
        assert_eq!(
            eval("XLOOKUP(1, [1, 2], [3])"),
            "!arg: XLOOKUP's lookup list has 2 items and its return list 1"
        );
        assert_eq!(
            eval("XLOOKUP(9, [1], [3, 4], 0)"),
            "!arg: XLOOKUP's lookup list has 1 item and its return list 2"
        );
        assert_eq!(eval("XLOOKUP(2, [1, 2], [3, 4])"), "4");
    }

    #[test]
    fn the_median_is_the_middle_of_values_in_any_order() {
        for (formula, want) in [
            ("MEDIAN(3, 1, 2)", "2"),
            ("MEDIAN(6, 1, 5, 2, 4, 3)", "3.5"),
            ("MEDIAN(4, 4, 1, 9)", "4"),
            ("MEDIAN(-1, 7, 0.5, -3)", "-0.25"),
            ("MEDIAN(40 EUR, 10 EUR, 30 EUR, 20 EUR)", "25 EUR"),
            ("MEDIAN(2 km, 500 m, 1 km)", "1 km"),
            ("MEDIAN(2 km, 500 m, 1 km, 3000 m)", "1.5 km"),
        ] {
            assert_eq!(eval(formula), want, "{formula}");
        }
    }

    #[test]
    fn the_median_of_no_values_is_a_domain_error() {
        assert_eq!(eval("MEDIAN([])"), "!domain: MEDIAN of no values");
    }

    #[test]
    fn log_to_base_1_is_div_zero() {
        assert_eq!(
            eval("LOG(8, 1)"),
            "!div-zero: LOG to base 1 divides by zero (LN(1) is 0)"
        );
        assert_eq!(
            eval("LOG(8, 0)"),
            "!domain: LOG needs a positive base other than 1"
        );
    }

    #[test]
    fn messages_name_a_percent_per_time_as_written() {
        assert_eq!(
            eval("5 USD + 4%/month"),
            "!unit-mismatch: cannot add USD and %/month"
        );
        assert_eq!(
            eval("6%/year < 5‰/year * 1 m"),
            "!unit-mismatch: cannot compare %/year with m/year"
        );
    }

    #[test]
    fn adding_a_percent_to_a_percent_per_time_hints_percentage_points() {
        assert_eq!(
            eval("4%/month + 1%"),
            "!unit-mismatch: cannot add %/month and a dimensionless percent \
             (hint: to add percentage points per month, write `4%/month + 1%/month`)"
        );
        assert_eq!(
            eval("6%/year - 5‰"),
            "!unit-mismatch: cannot subtract a dimensionless percent from %/year \
             (hint: to subtract percentage points per year, write `6%/year - 5‰/year`)"
        );
        assert_eq!(eval("4%/month + 1%/month"), "5%/month");
        assert_eq!(eval("6%/year - 5‰/year"), "5.5%/year");
    }

    #[test]
    fn a_rate_per_time_to_a_percent_hints_a_rate_per_another_period() {
        assert_eq!(
            eval("6%/year to %"),
            "!unit-mismatch: cannot convert %/year to % (hint: to a monthly rate: `to %/month`)"
        );
        assert_eq!(
            eval("6%/month to ‰"),
            "!unit-mismatch: cannot convert %/month to ‰ (hint: to a yearly rate: `to ‰/year`)"
        );
        assert_eq!(eval("6%/year to %/month"), "0.5%/month");
        assert_eq!(eval("6%/month to ‰/year"), "720‰/year");
    }

    #[test]
    fn unitof_a_percent_per_time_is_written_as_one() {
        assert_eq!(eval("UNITOF(6%/year)"), "\"%/year\"");
        assert_eq!(eval("UNITOF(5‰/month)"), "\"‰/month\"");
        assert_eq!(eval("NUMBER(6%/year, UNITOF(6%/year))"), "6");
        assert_eq!(eval("UNITOF(5%)"), "\"%\"");
        assert_eq!(eval("UNITOF(6 year^-1)"), "\"year^-1\"");
    }

    #[test]
    fn sum_is_the_values_added_with_plus() {
        let cases = [
            "1, 2, 0.5, 3",
            "9223372036854775807, 9223372036854775807, 1",
            "-9223372036854775808, -1, 1/3",
            "5%, 10%, 1%",
            "5%, 1, 2",
            "5‰, 1‰",
            "1 m, 2 m, 50 cm, 3 m",
            "1 USD, 2 USD, 0.25 USD",
            "1 USD, 2",
            "SQRT(2), 1, 2",
            "1, SQRT(2), 3",
            "9e9999, 9e9999",
            "1e9999, -1e9999, 1",
        ];
        for list in cases {
            let plus = list.replace(", ", " + ");
            assert_eq!(eval(&format!("SUM({list})")), eval(&plus), "SUM({list})");
            assert_eq!(
                eval(&format!("SUM([{list}])")),
                eval(&plus),
                "SUM([{list}])"
            );
        }
    }

    #[test]
    fn currencies_with_other_units_get_no_hint_to_convert() {
        let decls = "rate EUR = 1.1 USD";
        assert_eq!(
            eval_in(decls, "25 EUR > 1 USD/month"),
            "!unit-mismatch: cannot compare EUR with USD/month"
        );
        assert_eq!(
            eval_in(decls, "25 EUR + 1 USD/month"),
            "!unit-mismatch: cannot add EUR and USD/month"
        );
    }

    #[test]
    fn a_currency_hint_pasted_gives_a_value() {
        let decls = "rate EUR = 1.1 USD";
        // The call with `{}` where the second currency's value goes.
        for call in [
            "25 EUR > {}",
            "25 EUR + {}",
            "25 EUR/month - {}",
            "MIN(25 EUR, {})",
            "MAX([25 EUR, {}])",
            "MEDIAN(25 EUR, 30 EUR, {})",
        ] {
            let second = if call.contains("/month") {
                "1 USD/month"
            } else {
                "1 USD"
            };
            let src = call.replace("{}", second);
            let out = eval_in(decls, &src);
            let hint = out
                .split_once("(hint: ")
                .map(|(_, h)| h)
                .unwrap_or_else(|| panic!("{src}: no hint in {out}"));
            let code = hint.split('`').nth(1).expect("a code");
            let fixed = call.replace("{}", &format!("({second} {code})"));
            let got = eval_in(decls, &fixed);
            assert!(!got.starts_with('!'), "{src} -> {fixed}: {got}");
        }
    }

    #[test]
    fn min_and_max_name_the_currencies_in_the_order_written() {
        assert_eq!(
            eval("MIN(25 EUR, 1 USD)"),
            "!unit-mismatch: cannot compare EUR with USD \
             (hint: convert one side with `to EUR`)"
        );
        assert_eq!(
            eval("MAX([25 EUR, 1 USD])"),
            "!unit-mismatch: cannot compare EUR with USD \
             (hint: convert one side with `to EUR`)"
        );
    }

    #[test]
    fn comparing_two_currencies_hints_the_left_ones() {
        assert_eq!(
            eval("25 EUR > 1 USD"),
            "!unit-mismatch: cannot compare EUR with USD \
             (hint: convert one side with `to EUR`)"
        );
        assert_eq!(
            eval_in("rate EUR = 1.1 USD", "25 EUR > (1 USD to EUR)"),
            "true"
        );
        assert_eq!(
            eval("25 EUR > 1 m"),
            "!unit-mismatch: cannot compare EUR with m"
        );
    }

    #[test]
    fn a_percent_per_time_in_a_character_function_is_named_as_written() {
        assert_eq!(
            eval("UPPER(4%/month)"),
            "!type: UPPER takes text, found a quantity in %/month \
             (hint: for its digits use `TEXT(x, \"0.00\")`; for the number, `NUMBER(x, \"%/month\")`)"
        );
    }

    #[test]
    fn every_message_names_a_percent_per_time_as_written() {
        let msg = |src: &str| eval(src).split(" (hint").next().unwrap().to_string();
        for (src, want) in [
            (
                "LN(5%/month)",
                "!unit-mismatch: the value must be a plain number, found %/month",
            ),
            (
                "SQRT(5%/month)",
                "!unit-mismatch: cannot take the square root of %/month",
            ),
            (
                "PMT(5%, 10, 4%/month)",
                "!arg: the present value must be an amount, found %/month",
            ),
            (
                "PMT(5%, 4%/month, 100)",
                "!arg: the number of periods must be a count or a time, found %/month",
            ),
            (
                "2026-01-01 + 4%/day",
                "!unit-mismatch: cannot add %/day to a date",
            ),
        ] {
            assert_eq!(msg(src), want, "{src}");
        }
    }

    #[test]
    fn proper_reads_a_combining_mark_as_part_of_its_letter() {
        // "école" decomposed: e, U+0301, c, o, l, e.
        assert_eq!(eval("PROPER(\"e\u{301}cole\") == \"E\u{301}cole\""), "true");
    }

    /// The input cells of the Excel-mode grid `g` (`A9` is left empty).
    const EXCEL_GRID: &str = "grid g\n  A1: 5\n  A3: true\n  A4: \"5\"\n  A5: 2026-01-01\n";

    /// `formula` as a cell of the Excel-mode grid `g` ([`EXCEL_GRID`]).
    fn excel(formula: &str) -> String {
        eval_in(&format!("{EXCEL_GRID}  B1: = {formula}\n"), "g.B1")
    }

    #[test]
    fn excel_mode_date_parts_of_a_serial_before_march_1900_are_excels() {
        // Excel's calendar: serial 1 is 1900-01-01, 60 its 29 February, and
        // serial 0 (an empty cell) is 1900-01-00.
        for (formula, want) in [
            ("YEAR(A9)", "1,900"),
            ("MONTH(A9)", "1"),
            ("DAY(A9)", "0"),
            ("DATE(YEAR(A9), MONTH(A9) + 1, 1)", "1900-02-01"),
            ("DATE(YEAR(A9), 1, 1)", "1900-01-01"),
            ("YEAR(TRUE)", "1,900"),
            ("DAY(TRUE)", "1"),
            ("DAY(31)", "31"),
            ("MONTH(32)", "2"),
            ("DAY(60)", "29"),
            ("DAY(61)", "1"),
            ("MONTH(61)", "3"),
            ("DAY(\"60\")", "29"),
            // A date is its own day.
            ("DAY(1900-01-01)", "1"),
            ("DAY(\"1900-01-01\")", "1"),
        ] {
            assert_eq!(excel(formula), want, "{formula}");
        }
    }

    #[test]
    fn excel_mode_a_date_before_march_1900_keeps_its_day_through_its_serial() {
        // Excel's serial of 1900-01-15 is 15 (1900-01-01 is 1), and back.
        let grid = "grid g\n  A7: 1900-01-15\n";
        for (formula, want) in [
            ("DAY(A7 * 1)", "15"),
            ("A7 * 1", "15"),
            ("EDATE(15, 0)", "1900-01-15"),
            ("EDATE(A7 * 1, 0) == A7", "true"),
            ("A7 == 15", "true"),
            ("TEXT(A7, \"0\")", "\"15\""),
            ("1900-03-01 * 1", "61"),
        ] {
            let got = eval_in(&format!("{grid}  B1: = {formula}\n"), "g.B1");
            assert_eq!(got, want, "{formula}");
        }
    }

    #[test]
    fn excel_mode_weekday_before_march_1900_is_excels() {
        // Excel's calendar has a 29 February 1900, so its weekdays before
        // 1900-03-01 are a day early: serial 0 a Saturday, 1 a Sunday.
        let grid = "grid g\n  A1: 1900-01-01\n  A2: 1900-02-28\n";
        for (formula, want) in [
            ("WEEKDAY(A9)", "7"),
            ("WEEKDAY(1)", "1"),
            ("WEEKDAY(A1)", "1"),
            ("WEEKDAY(A2)", "3"),
            ("WEEKDAY(61)", "5"),
        ] {
            let got = eval_in(&format!("{grid}  B1: = {formula}\n"), "g.B1");
            assert_eq!(got, want, "{formula}");
        }
    }

    #[test]
    fn excel_mode_npv_counts_only_numbers() {
        // Microsoft's NPV page: blanks, booleans and text are ignored, given or
        // in a reference, so A9, A3, TRUE and "5" are not periods (173.5537,
        // not 166.0406).
        let grid = "grid g\n  A1: 100\n  A3: true\n  A6: 100\n";
        for formula in [
            "NPV(10%, A1, A9, A6)",
            "NPV(10%, A1, A3, A6)",
            "NPV(10%, A1:A6)",
            "NPV(10%, 100, TRUE, \"5\", 100)",
        ] {
            let got = eval_in(&format!("{grid}  B1: = {formula}\n"), "g.B1");
            assert!(got.starts_with("173.55"), "{formula} = {got}");
        }
    }

    #[test]
    fn excel_mode_reads_true_and_false_in_any_case_as_booleans() {
        assert_eq!(excel("TRUE + 1"), "2");
        let decls = "TRUE = 5\ngrid g\n  B1: = $TRUE\n  B2: = TRUE\n  B3: = fAlSe\n";
        assert_eq!(eval_in(decls, "g.B1"), "5");
        assert_eq!(eval_in(decls, "g.B2"), "true");
        assert_eq!(eval_in(decls, "g.B3"), "false");
    }

    #[test]
    fn excel_mode_data_cells_true_and_false_in_any_case_are_booleans() {
        let decls = "grid g\n  A1: TRUE\n  A2: False\n  A3: \"TRUE\"\n\
                     table t excel\n| a |\n| - |\n| TRUE |\n\
                     table u\n| a |\n| - |\n| TRUE |\n";
        for (cell, shown) in [
            ("g.A1", "true"),
            ("g.A2", "false"),
            ("g.A3", "\"TRUE\""),
            ("t[1].a", "true"),
            ("u[1].a", "\"TRUE\""),
        ] {
            assert_eq!(eval_in(decls, cell), shown, "{cell}");
        }
    }

    #[test]
    fn excel_mode_reads_a_blank_as_0_where_a_number_is_needed() {
        assert_eq!(excel("ABS(A9)"), "0");
        assert_eq!(excel("ROUND(A9, 0)"), "0");
        assert_eq!(excel("MOD(A9, 2)"), "0");
    }

    #[test]
    fn excel_mode_reads_a_blank_as_empty_text_where_text_is_needed() {
        assert_eq!(excel("LEN(A9)"), "0");
        assert_eq!(excel("UPPER(A9)"), "\"\"");
        assert_eq!(excel("SUBSTITUTE(\"abc\", \"b\", A9)"), "\"ac\"");
        assert_eq!(excel("CONCAT(\"a\", A9)"), "\"a\"");
    }

    #[test]
    fn excel_mode_reads_a_blank_as_serial_0_where_a_date_is_needed() {
        // Excel's calendar for the date parts (serial 0 is 1900-01-00), vinex's
        // date elsewhere.
        assert_eq!(excel("YEAR(A9)"), "1,900");
        assert_eq!(excel("DAY(A9)"), "0");
        // Serial 0's date is 1899-12-31, so EDATE moves it as Excel does.
        assert_eq!(excel("EDATE(A9, 0)"), "1899-12-31");
        assert_eq!(excel("EDATE(A9, 1)"), "1900-01-31");
    }

    #[test]
    fn excel_mode_reads_a_number_as_the_date_of_that_serial() {
        assert_eq!(excel("YEAR(45000)"), "2,023");
        assert_eq!(excel("EDATE(46023, 0)"), "2026-01-01");
        // A fraction is a time of that day.
        assert_eq!(excel("DAY(46023.75)"), "1");
        assert_eq!(
            excel("YEAR(-1)"),
            "!domain: a date serial must be 0 or more, found -1"
        );
        assert_eq!(
            excel("YEAR(2958466)"),
            "!domain: date is out of range (0001-01-01 to 9999-12-31)"
        );
    }

    #[test]
    fn excel_mode_reads_a_date_as_its_serial_in_arithmetic() {
        assert_eq!(excel("A5 * 1"), "46,023");
        assert_eq!(excel("46100 - A5"), "77");
        assert_eq!(excel("A5 / 2"), "23,011.5");
        assert_eq!(excel("-A5"), "-46,023");
        // A date moved by a number is a date; two dates' difference a number.
        assert_eq!(excel("A5 + 31"), "2026-02-01");
        assert_eq!(excel("1 + A5"), "2026-01-02");
        assert_eq!(excel("A5 - A5"), "0");
    }

    #[test]
    fn excel_mode_compares_a_date_with_a_number_by_its_serial() {
        assert_eq!(excel("A5 > 40000"), "true");
        assert_eq!(excel("A5 < 46024"), "true");
        assert_eq!(excel("A5 == 46023"), "true");
        assert_eq!(excel("46023 != A5"), "false");
    }

    #[test]
    fn excel_mode_converts_bools_numeric_text_and_dates_where_a_number_is_needed() {
        assert_eq!(excel("ABS(A3)"), "1");
        assert_eq!(excel("ABS(A4)"), "5");
        assert_eq!(excel("ABS(A5)"), "46,023");
        assert_eq!(excel("POWER(\"2\", FALSE)"), "1");
        assert_eq!(
            excel("ABS(\"x\")"),
            "!type: cannot use text \"x\" as a number"
        );
    }

    #[test]
    fn excel_mode_converts_bools_and_text_where_a_date_is_needed() {
        assert_eq!(excel("YEAR(TRUE)"), "1,900");
        assert_eq!(excel("DAY(A3)"), "1");
        assert_eq!(excel("YEAR(\"2026-01-01\")"), "2,026");
        assert_eq!(excel("YEAR(\"46023\")"), "2,026");
        assert_eq!(excel("ABS(\"2026-01-01\")"), "46,023");
        assert_eq!(
            excel("YEAR(\"x\")"),
            "!type: cannot use text \"x\" as a date"
        );
    }

    #[test]
    fn excel_mode_aggregates_read_a_date_as_its_serial() {
        assert_eq!(excel("SUM(A1:A5)"), "46,028");
        assert_eq!(excel("SUM(A5, 1)"), "46,024");
        assert_eq!(excel("AVERAGE(A5, 46025)"), "46,024");
        // Outside Excel mode a date is no number to add.
        assert_eq!(
            eval("SUM(2026-01-01, 1)"),
            "!type: SUM needs numbers, found date"
        );
    }

    #[test]
    fn excel_mode_converts_counts_and_positions_as_numbers() {
        assert_eq!(excel("EDATE(A5, A9)"), "2026-01-01");
        assert_eq!(excel("LEFT(\"abc\", TRUE)"), "\"a\"");
        assert_eq!(excel("MID(\"abc\", \"2\", A3)"), "\"b\"");
        assert_eq!(excel("WEEKDAY(A5, \"2\")"), "4");
        assert_eq!(excel("FIND(\"c\", \"abc\", A3)"), "3");
        assert_eq!(
            excel("SUBSTITUTE(\"a-b-c\", \"-\", \"+\", \"2\")"),
            "\"a-b+c\""
        );
    }

    #[test]
    fn excel_mode_aggregates_skip_text_and_bools_from_a_reference() {
        assert_eq!(excel("SUM(A3)"), "0");
        assert_eq!(excel("SUM(A3, A4, A1)"), "5");
        assert_eq!(excel("SUM(TRUE, 1)"), "2");
        assert_eq!(excel("SUM(A3 + 0, A4 & \"\")"), "6");
        assert_eq!(excel("PRODUCT(A3, A4, 2)"), "2");
        assert_eq!(excel("AVERAGE(A3, A4, 4)"), "4");
        assert_eq!(excel("MEDIAN(A3, 1, 3)"), "2");
        assert_eq!(excel("MIN(A3, 2)"), "2");
        let other = format!("{EXCEL_GRID}grid h\n  B1: = SUM(g.A3, g.A1)\n");
        assert_eq!(eval_in(&other, "h.B1"), "5");
    }

    #[test]
    fn excel_mode_min_and_max_convert_given_text_and_bools_only() {
        assert_eq!(excel("MAX(A4, 3)"), "3");
        assert_eq!(excel("MAX(A3, 0)"), "0");
        assert_eq!(excel("MAX(\"5\", 3)"), "5");
        assert_eq!(excel("MIN(TRUE, 3)"), "1");
        assert_eq!(
            excel("MAX(\"x\", 3)"),
            "!type: cannot use text \"x\" as a number"
        );
    }

    #[test]
    fn excel_mode_count_counts_given_bools_and_numeric_text_only() {
        assert_eq!(excel("COUNT(A1:A5)"), "2");
        assert_eq!(excel("COUNT(A3, A4)"), "0");
        assert_eq!(excel("COUNT(TRUE, \"5\", \"x\", 1/0, A9)"), "2");
        assert_eq!(excel("COUNT(\"2026-01-01\")"), "1");
    }

    #[test]
    fn excel_mode_logic_reads_bools_and_numbers_from_a_reference_and_skips_text() {
        assert_eq!(excel("AND(A3)"), "true");
        assert_eq!(excel("OR(A1:A4)"), "true");
        assert_eq!(excel("AND(A3, A4, A9)"), "true");
        assert_eq!(excel("XOR(A1, A3)"), "false");
        assert_eq!(excel("XOR(A4, A3)"), "true");
        assert_eq!(excel("AND(A5, A3, 0)"), "false");
        assert_eq!(
            excel("AND(A9)"),
            "!arg: AND was given no logical value (Excel's #VALUE!)"
        );
        assert_eq!(
            excel("OR(A4)"),
            "!arg: OR was given no logical value (Excel's #VALUE!)"
        );
        // Outside Excel mode, no value is a filter that matches nothing.
        assert_eq!(eval("AND([])"), "true");
    }

    #[test]
    fn excel_mode_countblank_counts_empty_text() {
        let decls = "grid g\n  A1: 5\n  A2: \"\"\n  A4: = \"\"\n  B1: = COUNTBLANK(A1:A4)\n";
        assert_eq!(eval_in(decls, "g.B1"), "3");
        assert_eq!(eval("COUNTBLANK([\"\", 1])"), "0");
    }

    #[test]
    fn excel_mode_reads_a_column_in_its_row_as_a_reference() {
        let decls = "table t excel\n| a | c = a + 1 | s = SUM(a) | ok = AND(a) |\n\
                     | - | - | - | - |\n| TRUE | | | |\n| \"5\" | | | |\n| | | | |\n";
        for (cell, shown) in [
            ("t[1].c", "2"),
            ("t[2].c", "6"),
            ("t[3].c", "1"),
            ("t[1].s", "0"),
            ("t[2].s", "0"),
            ("t[1].ok", "true"),
        ] {
            assert_eq!(eval_in(decls, cell), shown, "{cell}");
        }
    }

    #[test]
    fn excel_mode_joins_numbers_in_general_format() {
        assert_eq!(excel("\"x\" & 1/3"), "\"x0.333333333333333\"");
        assert_eq!(excel("\"x\" & 1234567"), "\"x1234567\"");
        assert_eq!(
            excel("\"x\" & 10^17 * 1.23456789012346"),
            "\"x1.23456789012346E+17\""
        );
        assert_eq!(excel("\"x\" & 10^-10"), "\"x1E-10\"");
        assert_eq!(excel("A3 & A5 & A9 & 10%"), "\"TRUE460230.1\"");
        // Outside Excel mode `&` joins display text.
        assert_eq!(eval("\"x\" & 1234567"), "\"x1,234,567\"");
    }

    #[test]
    fn excel_mode_concat_and_textjoin_write_a_range_as_excel_does() {
        assert_eq!(
            excel("CONCAT(A1:A5, 1/3)"),
            "\"5TRUE5460230.333333333333333\""
        );
        assert_eq!(excel("TEXTJOIN(\",\", TRUE, A1:A5)"), "\"5,TRUE,5,46023\"");
        assert_eq!(excel("TEXTJOIN(\",\", FALSE, A1:A3)"), "\"5,,TRUE\"");
    }

    #[test]
    fn excel_mode_edate_of_an_invalid_start_is_type_as_excels_value_error() {
        // Microsoft's pages: EDATE's invalid start is #VALUE!, EOMONTH's #NUM!.
        assert_eq!(
            excel("EDATE(-1, 1)"),
            "!type: EDATE's start must be a date: a date serial must be 0 or more, found -1"
        );
        assert_eq!(
            excel("EOMONTH(-1, 0)"),
            "!domain: a date serial must be 0 or more, found -1"
        );
    }

    #[test]
    fn excel_mode_text_reads_a_blank_format_as_empty_text() {
        // §10.2: a blank is "" in every built-in argument, and an empty format
        // makes empty text.
        assert_eq!(excel("TEXT(1, A9)"), "\"\"");
        assert_eq!(excel("TEXT(1, \"\")"), "\"\"");
        // A number format given as a number is its text (General format).
        assert_eq!(excel("TEXT(1.5, 0)"), "\"2\"");
    }

    #[test]
    fn excel_mode_text_formats_a_date_as_its_serial_and_numeric_text() {
        assert_eq!(excel("TEXT(A5, \"0\")"), "\"46023\"");
        assert_eq!(excel("TEXT(46023, \"yyyy-mm-dd\")"), "\"2026-01-01\"");
        assert_eq!(excel("TEXT(A4, \"0.00\")"), "\"5.00\"");
        assert_eq!(excel("TEXT(\"abc\", \"0\")"), "\"abc\"");
        assert_eq!(excel("TEXT(A9, \"0.0\")"), "\"0.0\"");
        assert_eq!(excel("TEXT(\"2026-01-01\", \"0\")"), "\"46023\"");
    }

    #[test]
    fn excel_mode_compares_a_blank_as_the_empty_value_of_the_other_side() {
        assert_eq!(excel("A9 >= \"\""), "true");
        assert_eq!(excel("A9 < \"a\""), "true");
        assert_eq!(excel("A9 <= FALSE"), "true");
        assert_eq!(excel("A9 < TRUE"), "true");
        assert_eq!(excel("A9 >= 0"), "true");
        assert_eq!(excel("A9 < A5"), "true");
        assert_eq!(excel("\"A\" < \"a\""), "false");
        assert_eq!(excel("\"a\" == \"A\""), "true");
    }

    #[test]
    fn excel_mode_sorts_text_by_its_lowercase_keeping_equal_keys_in_order() {
        let decls = "table t\n| name |\n| - |\n| b |\n| A |\n| a |\n| B |\n\
                     grid g\n  B1: = TEXTJOIN(\",\", TRUE, (t sort by name).name)\n";
        assert_eq!(eval_in(decls, "g.B1"), "\"A,a,b,B\"");
        assert_eq!(
            eval_in(decls, "TEXTJOIN(\",\", true, (t sort by name).name)"),
            "\"A,B,a,b\""
        );
    }

    #[test]
    fn excel_mode_date_adds_1900_to_a_year_from_0_to_1899() {
        assert_eq!(excel("DATE(26, 1, 1)"), "1926-01-01");
        assert_eq!(excel("DATE(108, 1, 2)"), "2008-01-02");
        assert_eq!(excel("DATE(0, 1, 1)"), "1900-01-01");
        assert_eq!(excel("DATE(1899, 12, 31)"), "3799-12-31");
        assert_eq!(excel("DATE(1900, 1, 1)"), "1900-01-01");
        assert_eq!(eval("DATE(26, 1, 1)"), "0026-01-01");
    }

    #[test]
    fn excel_mode_truncates_a_fraction_where_a_whole_number_is_needed() {
        assert_eq!(excel("LEFT(\"abc\", 1.9)"), "\"a\"");
        assert_eq!(excel("EDATE(A5, 1.5)"), "2026-02-01");
        assert_eq!(excel("EDATE(A5, -1.5)"), "2025-12-01");
        assert_eq!(excel("ROUND(1.25, 1.9)"), "1.3");
        assert_eq!(excel("MID(\"abcdef\", 2.7, 2.2)"), "\"bc\"");
        assert_eq!(excel("DATE(2026.9, 1.5, 1.99)"), "2026-01-01");
        assert_eq!(excel("WEEKDAY(A5, 2.5)"), "4");
        assert_eq!(
            excel("SUBSTITUTE(\"a-b-c\", \"-\", \"+\", 2.5)"),
            "\"a-b+c\""
        );
        assert_eq!(excel("FIND(\"c\", \"abc\", 1.5)"), "3");
        assert_eq!(excel("RIGHT(\"abc\", 1.5)"), "\"c\"");
    }

    #[test]
    fn excel_mode_0_to_the_power_0_is_a_domain_error() {
        let msg = "!domain: 0^0 is Excel's #NUM!";
        assert_eq!(excel("0^0"), msg);
        assert_eq!(excel("POWER(A9, 0)"), msg);
        assert_eq!(excel("POWER(0, A9)"), msg);
        assert_eq!(excel("0^1"), "0");
        assert_eq!(eval("0^0"), "1");
        assert_eq!(eval("POWER(0, 0)"), "1");
    }

    #[test]
    fn excel_mode_reads_a_non_zero_payment_timing_as_1() {
        let start = excel("PMT(5%, 30, 100, 0, 1)");
        assert_eq!(start, "-6.1954");
        for timing in ["2", "-0.5", "TRUE", "\"3\""] {
            assert_eq!(
                excel(&format!("PMT(5%, 30, 100, 0, {timing})")),
                start,
                "{timing}"
            );
        }
        assert_eq!(excel("PMT(5%, 30, 100, 0, A9)"), excel("PMT(5%, 30, 100)"));
        assert!(eval("PMT(5%, 30, 100, 0, 2)").starts_with("!arg: "));
    }

    #[test]
    fn excel_mode_isnumber_of_a_date_is_true() {
        assert_eq!(excel("ISNUMBER(A5)"), "true");
        assert_eq!(excel("ISNUMBER(A4)"), "false");
        assert_eq!(eval("ISNUMBER(2026-01-01)"), "false");
    }

    #[test]
    fn excel_mode_conditions_read_the_text_true_or_false_and_dates() {
        assert_eq!(excel("IF(\"TRUE\", 1, 2)"), "1");
        assert_eq!(excel("IF(\"false\", 1, 2)"), "2");
        assert_eq!(excel("NOT(\"True\")"), "false");
        assert_eq!(excel("IFS(\"FALSE\", 1, \"TRUE\", 2)"), "2");
        assert_eq!(excel("AND(\"TRUE\", 1)"), "true");
        assert_eq!(excel("IF(A5, 1, 2)"), "1");
        assert_eq!(
            excel("IF(\"yes\", 1, 2)"),
            "!type: the IF condition must be true or false, found text"
        );
        assert_eq!(
            eval("IF(\"TRUE\", 1, 2)"),
            "!type: the IF condition must be true or false, found text"
        );
    }
}
