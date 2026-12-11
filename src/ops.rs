//! Arithmetic, comparison and conversion on values (§5, §8, §10.2).

use crate::ast::BinOp;
use crate::num::{self, int, R};
use crate::units::{Dims, Registry, Unit};
use crate::value::{fmt_num, Hint, Num, Value};
use num_traits::{Signed, ToPrimitive, Zero};
use std::cmp::Ordering;

pub fn describe_unit(n: &Num, reg: &Registry) -> String {
    if n.unit.is_none() {
        if n.hint.is_some() {
            "a dimensionless percent".into()
        } else {
            "a plain number".into()
        }
    } else {
        unit_text(n, reg)
    }
}

/// `n`'s unit as it is written (§8.2): a percent per time is `%/month`, not
/// `month^-1`.
pub fn unit_text(n: &Num, reg: &Registry) -> String {
    match reg.display_per(&n.unit) {
        Some(per) if n.hint.is_some() => format!("{}{per}", n.hint.symbol()),
        _ => reg.display(&n.unit),
    }
}

pub fn add(a: &Num, b: &Num, reg: &Registry, sub: bool) -> Result<Num, Value> {
    let (da, db) = (reg.dims(&a.unit), reg.dims(&b.unit));
    if da != db {
        let verb = if sub { "subtract" } else { "add" };
        let msg = if sub {
            format!(
                "cannot {verb} {} from {}",
                describe_unit(b, reg),
                describe_unit(a, reg)
            )
        } else {
            format!(
                "cannot {verb} {} and {}",
                describe_unit(a, reg),
                describe_unit(b, reg)
            )
        };
        return Err(mismatch(msg, a, b, reg));
    }
    let (bv, b_exact) = value_in(b, &a.unit, reg)?;
    let exact = a.exact && b_exact;
    let bv = if sub { -bv } else { bv };
    let v = num::add(&a.v, &bv, exact).map_err(range_of)?;
    // A dimensionless left side adopts the right side's compound unit.
    let unit = if a.unit.is_none() && !b.unit.is_none() && da.is_empty() {
        Unit::none()
    } else {
        a.unit.clone()
    };
    fit(Num {
        v,
        unit,
        hint: a.hint.join(b.hint),
        exact,
    })
}

/// The `unit-mismatch` of `a` and `b` in `+`, `-` or a comparison: when
/// they differ by a currency alone, the hint to convert to the left side's
/// (§8.5).
fn mismatch(msg: String, a: &Num, b: &Num, reg: &Registry) -> Value {
    if currency_swap(reg, &b.unit, &a.unit).is_some() {
        let hint = format!("convert one side with `to {}`", reg.display(&a.unit));
        Value::err_hint("unit-mismatch", msg, hint)
    } else {
        Value::err("unit-mismatch", msg)
    }
}

/// The currencies `(from, to)` when `unit` and `first` each have one, and
/// `unit` with `from` written as `to` has `first`'s dimensions: they
/// differ by a currency alone.
pub fn currency_swap(reg: &Registry, unit: &Unit, first: &Unit) -> Option<(String, String)> {
    let (fc, uc) = (reg.currencies(first), reg.currencies(unit));
    let ([(to, _)], [(from, _)]) = (fc.as_slice(), uc.as_slice()) else {
        return None;
    };
    if from == to {
        return None;
    }
    let mut swapped = unit.clone();
    for entry in swapped.0.iter_mut() {
        if entry.0 == *from {
            entry.0 = to.clone();
        }
    }
    (reg.dims(&swapped) == reg.dims(first)).then(|| (from.clone(), to.clone()))
}

pub fn mul(a: &Num, b: &Num, reg: &Registry, div: bool) -> Result<Num, Value> {
    if div && b.v.is_zero() {
        return Err(Value::err("div-zero", "division by zero"));
    }
    let (scale, scale_exact, unit) = reg
        .mul(&a.unit, &b.unit, if div { -1 } else { 1 })
        .map_err(range_of)?;
    if !unit.in_bounds() {
        return Err(unit_exp_error());
    }
    let exact = a.exact && b.exact && scale_exact;
    let bv = if div { num::recip(&b.v) } else { b.v.clone() };
    let bv = num::mul(&bv, &scale, exact).map_err(range_of)?;
    let v = num::mul(&a.v, &bv, exact).map_err(range_of)?;
    let (v, unit, folded_exact) = reg.normalize(v, unit).map_err(range_of)?;
    fit(Num {
        v,
        unit,
        hint: Hint::None,
        exact: exact && folded_exact,
    })
}

/// `a^b` in Excel mode, where `0^0` is `#NUM!` (§10.2).
pub fn excel_pow(a: &Num, b: &Num, reg: &Registry) -> Result<Num, Value> {
    if a.v.is_zero() && b.v.is_zero() {
        return Err(Value::err("domain", "0^0 is Excel's #NUM!"));
    }
    pow(a, b, reg)
}

pub fn pow(a: &Num, b: &Num, reg: &Registry) -> Result<Num, Value> {
    if !reg.dims(&b.unit).is_empty() {
        return Err(Value::err(
            "unit-mismatch",
            "an exponent must be a plain number",
        ));
    }
    let (e, _) = value_in(b, &Unit::none(), reg)?;
    if num::is_integer(&e) {
        let n = e.numer();
        let unit = if a.unit.is_none() {
            Unit::none()
        } else {
            n.to_i64()
                .and_then(|k| a.unit.pow(k))
                .ok_or_else(unit_exp_error)?
        };
        let (v, exact) = num::pow_int(&a.v, n).map_err(|e| match e {
            num::PowError::DivZero => Value::err("div-zero", "zero raised to a negative power"),
            num::PowError::OutOfRange { above } => range_error(above),
        })?;
        let (v, unit, folded_exact) = reg.normalize(v, unit).map_err(range_of)?;
        return fit(Num {
            v,
            unit,
            hint: Hint::None,
            exact: exact && folded_exact && a.exact && b.exact,
        });
    }
    if !a.unit.is_none() {
        return Err(Value::err(
            "unit-mismatch",
            "a quantity with a unit can only be raised to an integer power",
        ));
    }
    if a.v.is_negative() {
        return Err(Value::err(
            "domain",
            "a negative number cannot be raised to a fractional power",
        ));
    }
    if a.v.is_zero() {
        return if e.is_positive() {
            Ok(Num::plain(R::zero()))
        } else {
            Err(Value::err("div-zero", "zero raised to a negative power"))
        };
    }
    Ok(Num {
        v: num::pow_frac(&a.v, &e).map_err(range_of)?,
        unit: Unit::none(),
        hint: Hint::None,
        exact: false,
    })
}

fn unit_exp_error() -> Value {
    Value::err("limit", crate::units::UNIT_EXP_ERROR)
}

/// The `limit` error for a result beyond 10^±10000 (§8.1).
pub fn range_error(above: bool) -> Value {
    Value::err(
        "limit",
        if above {
            "result is out of range (beyond 10^10000)"
        } else {
            "result is out of range (below 10^-10000)"
        },
    )
}

/// The `limit` error for a number beyond the range or the digit limit.
pub fn range_of(e: num::NumError) -> Value {
    match e {
        num::NumError::OutOfRange { above } => range_error(above),
        other => Value::err("limit", other.message()),
    }
}

/// Checks that a result is within 10^-10000 … 10^10000 and rounds it to
/// 34 significant digits when it is inexact or too large to keep exact (§8.1).
pub fn fit(mut n: Num) -> Result<Num, Value> {
    if let Err(num::NumError::OutOfRange { above }) = num::check_range(&n.v) {
        return Err(range_error(above));
    }
    if !n.exact && !n.v.is_zero() {
        n.v = num::round_sig(&n.v, num::SIG_DIGITS);
    }
    Ok(n.checked())
}

/// `n`'s value expressed in `to` (same dimensions) and whether it is exact.
/// The conversion factor is estimated before it is built: a factor or a
/// result beyond 10^±10000 is a `limit` error (§8.1).
pub fn value_in(n: &Num, to: &Unit, reg: &Registry) -> Result<(R, bool), Value> {
    if n.unit == *to {
        return Ok((n.v.clone(), n.exact));
    }
    if let Some(pair) = reg.convention(&n.unit, to) {
        reg.note(pair);
    }
    let (f, f_exact) = reg.ratio(&n.unit, to).map_err(range_of)?;
    let exact = n.exact && f_exact;
    Ok((num::mul(&n.v, &f, exact).map_err(range_of)?, exact))
}

/// `x to unit` (§7.2, §8.5).
pub fn convert(n: &Num, target: &Unit, hint: Hint, reg: &Registry) -> Result<Num, Value> {
    let mut src = n.clone();
    // Explicit currency conversion through declared rates.
    let sc = reg.currencies(&src.unit);
    let tc = reg.currencies(target);
    if sc.len() == 1 && tc.len() == 1 && sc[0].0 != tc[0].0 && sc[0].1 == tc[0].1 {
        let (from, e) = sc[0].clone();
        let to = tc[0].0.clone();
        match reg.find_rate(&from, &to) {
            Err(e) => {
                return Err(Value::Error(std::rc::Rc::new(crate::value::VxError::new(
                    e.code, e.msg, e.hint, e.origin,
                ))))
            }
            Ok(None) => {
                return Err(Value::err_hint(
                    "unit-mismatch",
                    format!("no rate converts {from} to {to}"),
                    format!("declare how many {to} one {from} is worth: `rate {from} = n {to}`"),
                ))
            }
            Ok(Some((rate, rate_exact))) => {
                // The power of §8.1: a huge rate to a high power is refused
                // before it is built.
                let (f, exact) = num::pow_int(&rate, &e.into()).map_err(|e| match e {
                    num::PowError::OutOfRange { above } => range_error(above),
                    num::PowError::DivZero => Value::err("div-zero", "division by zero"),
                })?;
                let exact = exact && rate_exact && src.exact;
                src.v = num::mul(&src.v, &f, exact).map_err(range_of)?;
                src.exact = exact;
                for entry in src.unit.0.iter_mut() {
                    if entry.0 == from {
                        entry.0 = to.clone();
                    }
                }
            }
        }
    }
    if reg.dims(&src.unit) != reg.dims(target) {
        let what = if target.is_none() {
            if hint.is_some() {
                hint.symbol().to_string()
            } else {
                "a plain number".to_string()
            }
        } else {
            reg.display(target)
        };
        let msg = format!("cannot convert {} to {what}", describe_unit(n, reg));
        // A rate per time has no plain percent: offer one per another period.
        let per_time = reg.dims(&n.unit) == Dims::from([("time".to_string(), -1)]);
        return Err(match &n.unit.0[..] {
            [(per, -1)] if per_time && target.is_none() && hint.is_some() => {
                let (other, rate) = if per == "month" {
                    ("year", "yearly")
                } else {
                    ("month", "monthly")
                };
                Value::err_hint(
                    "unit-mismatch",
                    msg,
                    format!("to a {rate} rate: `to {what}/{other}`"),
                )
            }
            _ => Value::err("unit-mismatch", msg),
        });
    }
    let (v, exact) = value_in(&src, target, reg)?;
    fit(Num {
        v,
        unit: target.clone(),
        hint,
        exact,
    })
}

fn blank_error() -> Value {
    Value::err_hint(
        "blank",
        "arithmetic on a blank value",
        "give it a default with `?? 0`, or fill in the missing input",
    )
}

/// Excel mode coercion to a number (§10.2).
pub fn excel_num(v: &Value, reg: &Registry) -> Value {
    match v {
        Value::Blank => Value::num(int(0)),
        Value::Bool(b) => Value::num(int(*b as i64)),
        Value::Text(s) => match crate::doc::data_literal(s, reg) {
            (Some(v @ (Value::Num(_) | Value::Error(_))), pair) => {
                if let Some(pair) = pair {
                    reg.note(pair);
                }
                v
            }
            (Some(Value::Date(d)), _) => serial(d),
            _ => Value::err(
                "type",
                format!(
                    "cannot use text {} as a number",
                    crate::value::quote_brief(s)
                ),
            ),
        },
        Value::Date(d) => serial(*d),
        other => other.clone(),
    }
}

/// Date `d`'s Excel serial (§10.2, [`crate::dates::excel_serial`]).
pub fn serial(d: i64) -> Value {
    Value::num(int(crate::dates::excel_serial(d)))
}

fn type_err(op: &str, a: &Value, b: &Value) -> Value {
    Value::err(
        "type",
        format!("cannot {op} {} and {}", a.type_name(), b.type_name()),
    )
}

fn date_shift(d: i64, n: &Num, reg: &Registry, excel: bool, sub: bool) -> Value {
    let days = if n.unit.is_none() {
        if !excel {
            return Value::err_hint(
                "type",
                "cannot add a plain number to a date",
                "give it a unit: `date + n * 1 day`",
            );
        }
        n.v.clone()
    } else {
        // Calendar time (`month`, `year`, units declared from them, §8.3).
        if reg.calendar(&n.unit) != 0 {
            return Value::err_hint(
                "type",
                "calendar months and years have different lengths",
                "use `EDATE(date, n)` to move by months",
            );
        }
        if reg.dims(&n.unit) != reg.dims(&Unit::single("day")) {
            return Value::err(
                "unit-mismatch",
                format!("cannot add {} to a date", unit_text(n, reg)),
            );
        }
        match value_in(n, &Unit::single("day"), reg) {
            Ok((v, _)) => v,
            Err(e) => return e,
        }
    };
    if !num::is_integer(&days) {
        let msg = if n.unit.is_none() || n.unit == Unit::single("day") {
            "dates move by whole days".to_string()
        } else {
            let shown = fmt_num(&Num::with_unit(days, Unit::single("day")), reg);
            format!("dates move by whole days; {} is {shown}", fmt_num(n, reg))
        };
        return Value::err("type", msg);
    }
    let moved = num::to_i64(&days)
        .and_then(|k| {
            if sub {
                d.checked_sub(k)
            } else {
                d.checked_add(k)
            }
        })
        .and_then(|t| crate::dates::in_range(t.into()));
    match moved {
        Some(t) => Value::Date(t),
        None => Value::err("domain", crate::dates::RANGE_ERROR),
    }
}

pub fn binary(op: BinOp, a: Value, b: Value, reg: &Registry, excel: bool) -> Value {
    if let Value::Error(_) = a {
        return a;
    }
    if let Value::Error(_) = b {
        return b;
    }
    match op {
        BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::Pow => {
            let (a, b) = if excel {
                let fix = |v: &Value| {
                    if matches!(v, Value::Date(_)) {
                        v.clone()
                    } else {
                        excel_num(v, reg)
                    }
                };
                let (a, b) = (fix(&a), fix(&b));
                // A date moved by a number stays a date, and two dates'
                // difference is a number; otherwise a date is its serial.
                let dated = matches!(
                    (op, &a, &b),
                    (BinOp::Add | BinOp::Sub, Value::Date(_), Value::Num(_))
                        | (BinOp::Add, Value::Num(_), Value::Date(_))
                        | (BinOp::Sub, Value::Date(_), Value::Date(_))
                );
                if dated {
                    (a, b)
                } else {
                    (excel_num(&a, reg), excel_num(&b, reg))
                }
            } else {
                (a, b)
            };
            if let Value::Error(_) = a {
                return a;
            }
            if let Value::Error(_) = b {
                return b;
            }
            if matches!(a, Value::Blank) || matches!(b, Value::Blank) {
                return blank_error();
            }
            let sub = op == BinOp::Sub;
            let res = match (op, &a, &b) {
                (BinOp::Add | BinOp::Sub, Value::Num(x), Value::Num(y)) => add(x, y, reg, sub),
                (BinOp::Mul, Value::Num(x), Value::Num(y)) => mul(x, y, reg, false),
                (BinOp::Div, Value::Num(x), Value::Num(y)) => mul(x, y, reg, true),
                (BinOp::Pow, Value::Num(x), Value::Num(y)) if excel => excel_pow(x, y, reg),
                (BinOp::Pow, Value::Num(x), Value::Num(y)) => pow(x, y, reg),
                (BinOp::Add | BinOp::Sub, Value::Date(d), Value::Num(n)) => {
                    return date_shift(*d, n, reg, excel, sub)
                }
                (BinOp::Add, Value::Num(n), Value::Date(d)) => {
                    return date_shift(*d, n, reg, excel, false)
                }
                (BinOp::Sub, Value::Date(x), Value::Date(y)) => {
                    let days = int(x - y);
                    return if excel {
                        Value::num(days)
                    } else {
                        Value::from(Num::with_unit(days, Unit::single("day")))
                    };
                }
                _ => {
                    let name = match op {
                        BinOp::Add => "add",
                        BinOp::Sub => "subtract",
                        BinOp::Mul => "multiply",
                        BinOp::Div => "divide",
                        _ => "raise",
                    };
                    return type_err(name, &a, &b);
                }
            };
            match res {
                Ok(n) => Value::from(n),
                Err(e) => e,
            }
        }
        BinOp::Eq | BinOp::Ne => match equal(&a, &b, reg, excel) {
            Ok(eq) => Value::Bool(if op == BinOp::Eq { eq } else { !eq }),
            Err(e) => e,
        },
        BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => match compare(&a, &b, reg, excel) {
            Ok(o) => Value::Bool(match op {
                BinOp::Lt => o == Ordering::Less,
                BinOp::Le => o != Ordering::Greater,
                BinOp::Gt => o == Ordering::Greater,
                _ => o != Ordering::Less,
            }),
            Err(e) => e,
        },
        BinOp::Cat => unreachable!("handled by the evaluator"),
    }
}

pub fn equal(a: &Value, b: &Value, reg: &Registry, excel: bool) -> Result<bool, Value> {
    match (a, b) {
        (Value::Text(x), Value::Text(y)) => Ok(if excel {
            x.to_lowercase() == y.to_lowercase()
        } else {
            x == y
        }),
        (Value::Bool(x), Value::Bool(y)) => Ok(x == y),
        (Value::Date(x), Value::Date(y)) => Ok(x == y),
        (Value::Num(_), Value::Num(_)) => Ok(compare(a, b, reg, excel)? == Ordering::Equal),
        (Value::Blank, Value::Blank) if excel => Ok(true),
        // A date is its serial beside a number (§10.2).
        (Value::Date(_), Value::Num(_)) | (Value::Num(_), Value::Date(_)) if excel => {
            Ok(compare(a, b, reg, excel)? == Ordering::Equal)
        }
        _ if excel => {
            if matches!(a, Value::Blank) || matches!(b, Value::Blank) {
                let other = if matches!(a, Value::Blank) { b } else { a };
                return Ok(match other {
                    Value::Num(n) => n.v.is_zero(),
                    Value::Text(s) => s.is_empty(),
                    Value::Bool(b) => !b,
                    _ => false,
                });
            }
            Ok(false)
        }
        (Value::Blank, _) | (_, Value::Blank) => Err(Value::err_hint(
            "blank",
            "comparison with a blank value",
            BLANK_HINT,
        )),
        _ => Err(Value::err(
            "type",
            format!("cannot compare {} with {}", a.type_name(), b.type_name()),
        )),
    }
}

/// A blank lookup key is a `blank` error outside Excel mode (§9.7).
pub fn lookup_key(key: &Value, excel: bool) -> Result<(), Value> {
    match key {
        Value::Blank if !excel => Err(Value::err_hint("blank", "a blank lookup key", BLANK_HINT)),
        _ => Ok(()),
    }
}

/// How to get past a `blank` error.
pub const BLANK_HINT: &str = "check with `ISBLANK(x)` first, or give a default with `x ?? …`";

/// Whether a lookup key (`XLOOKUP`'s, a `SWITCH` subject) matches `b`, a
/// candidate: values of different kinds and error candidates never match,
/// but quantities of different dimensions are a `unit-mismatch` (§12.2).
pub fn matches(key: &Value, b: &Value, reg: &Registry, excel: bool) -> Result<bool, Value> {
    if b.is_error() || matches!(b, Value::Blank) {
        return Ok(false);
    }
    match equal(key, b, reg, excel) {
        Err(Value::Error(e)) if e.code == "type" => Ok(false),
        r => r,
    }
}

pub fn compare(a: &Value, b: &Value, reg: &Registry, excel: bool) -> Result<Ordering, Value> {
    match (a, b) {
        // The same unit: no dimensions to check or conversion to make.
        (Value::Num(x), Value::Num(y)) if x.unit == y.unit => Ok(x.v.cmp(&y.v)),
        (Value::Num(x), Value::Num(y)) => {
            if reg.dims(&x.unit) != reg.dims(&y.unit) {
                let msg = format!(
                    "cannot compare {} with {}",
                    describe_unit(x, reg),
                    describe_unit(y, reg)
                );
                return Err(mismatch(msg, x, y, reg));
            }
            let (yv, _) = value_in(y, &x.unit, reg)?;
            Ok(x.v.cmp(&yv))
        }
        (Value::Text(x), Value::Text(y)) => Ok(if excel {
            x.to_lowercase().cmp(&y.to_lowercase())
        } else {
            x.cmp(y)
        }),
        (Value::Date(x), Value::Date(y)) => Ok(x.cmp(y)),
        (Value::Bool(x), Value::Bool(y)) => Ok(x.cmp(y)),
        // A blank is the other side's empty value: "", false or 0 (§10.2).
        (Value::Blank, Value::Text(_)) if excel => {
            compare(&Value::Text(String::new()), b, reg, excel)
        }
        (Value::Text(_), Value::Blank) if excel => {
            compare(a, &Value::Text(String::new()), reg, excel)
        }
        (Value::Blank, Value::Bool(_)) if excel => compare(&Value::Bool(false), b, reg, excel),
        (Value::Bool(_), Value::Blank) if excel => compare(a, &Value::Bool(false), reg, excel),
        _ if excel => {
            let rank = |v: &Value| match v {
                Value::Num(_) | Value::Blank | Value::Date(_) => 0,
                Value::Text(_) => 1,
                _ => 2,
            };
            let (ra, rb) = (rank(a), rank(b));
            if ra != rb {
                return Ok(ra.cmp(&rb));
            }
            let na = excel_num(a, reg);
            let nb = excel_num(b, reg);
            match (&na, &nb) {
                (Value::Num(_), Value::Num(_)) => compare(&na, &nb, reg, excel),
                _ => Ok(Ordering::Equal),
            }
        }
        (Value::Blank, _) | (_, Value::Blank) => Err(Value::err_hint(
            "blank",
            "comparison with a blank value",
            BLANK_HINT,
        )),
        _ => Err(Value::err(
            "type",
            format!("cannot compare {} with {}", a.type_name(), b.type_name()),
        )),
    }
}

/// A value's place in a sort: keys of one column are built against the same
/// unit, so they compare exactly and in a total order.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum SortKey {
    Num(R),
    Text(String),
    Date(i64),
    Bool(bool),
    /// Excel mode: numbers and dates, then text, then the rest (§10.2).
    Excel(u8, R, String),
    /// A value that sorts with no order (a list alone in its column).
    Other,
}

/// Sort keys for `values` (`None` for blanks), or the error comparing two of
/// them gives. Every value is checked and converted up front, so a sort never
/// meets a comparison that fails or isn't consistent.
pub fn sort_keys(
    values: &[&Value],
    reg: &Registry,
    excel: bool,
) -> Result<Vec<Option<SortKey>>, Value> {
    let pivot = values.iter().copied().find(|v| !matches!(v, Value::Blank));
    let pivot_num = values.iter().find_map(|v| match v {
        Value::Num(n) => Some(n),
        _ => None,
    });
    let several = values.iter().filter(|v| !matches!(v, Value::Blank)).count() > 1;
    let mut keys = Vec::with_capacity(values.len());
    // A key cell that is an error is the sort's error (§9.6).
    if let Some(e) = values.iter().find(|v| v.is_error()) {
        return Err((*e).clone());
    }
    for &v in values {
        if matches!(v, Value::Blank) {
            keys.push(None);
            continue;
        }
        let num_key = |n: &Num| -> Result<R, Value> {
            let p = pivot_num.expect("a number was seen");
            compare(&Value::Num(p.clone()), &Value::from(n.clone()), reg, excel)?;
            Ok(value_in(n, &p.unit, reg)?.0)
        };
        let key = if excel {
            match v {
                Value::Num(n) => SortKey::Excel(0, num_key(n)?, String::new()),
                Value::Date(d) => SortKey::Excel(0, R::from_integer((*d).into()), String::new()),
                Value::Text(t) => SortKey::Excel(1, R::zero(), t.to_lowercase()),
                other => match excel_num(other, reg) {
                    Value::Num(n) => SortKey::Excel(2, n.v.clone(), String::new()),
                    _ => SortKey::Excel(2, R::zero(), String::new()),
                },
            }
        } else {
            // A lone value of a kind with no order (a list) still sorts.
            if several {
                compare(pivot.expect("a value was seen"), v, reg, false)?;
            }
            match v {
                Value::Num(n) => SortKey::Num(num_key(n)?),
                Value::Text(t) => SortKey::Text(t.clone()),
                Value::Date(d) => SortKey::Date(*d),
                Value::Bool(b) => SortKey::Bool(*b),
                _ => SortKey::Other,
            }
        };
        keys.push(Some(key));
    }
    Ok(keys)
}

pub fn neg(v: Value, reg: &Registry, excel: bool) -> Value {
    let v = if excel { excel_num(&v, reg) } else { v };
    match v {
        Value::Num(n) => {
            let mut n = std::rc::Rc::unwrap_or_clone(n);
            n.v = -n.v;
            Value::from(n)
        }
        Value::Error(_) => v,
        Value::Blank => blank_error(),
        other => Value::err("type", format!("cannot negate {}", other.type_name())),
    }
}

/// Truthiness for conditions: strict needs bool; Excel mode accepts numbers,
/// dates and the text `TRUE` or `FALSE` (§10.2).
pub fn as_bool(v: &Value, excel: bool, what: &str) -> Result<bool, Value> {
    match v {
        Value::Bool(b) => Ok(*b),
        Value::Error(_) => Err(v.clone()),
        Value::Num(n) if excel => Ok(!n.v.is_zero()),
        Value::Blank if excel => Ok(false),
        // Excel mode's conditions read the text TRUE or FALSE in any case,
        // and a date as its serial (§10.2).
        Value::Text(t) if excel && crate::eval::excel_bool(t).is_some() => {
            Ok(crate::eval::excel_bool(t).expect("checked"))
        }
        Value::Date(d) if excel => Ok(*d != crate::dates::SERIAL_0),
        Value::Blank => Err(Value::err_hint(
            "blank",
            format!("{what} is blank"),
            "check with `ISBLANK(x)` first, or give a default with `x ?? false`",
        )),
        Value::Num(_) => Err(Value::err_hint(
            "type",
            format!("{what} must be true or false, found a number"),
            "compare it, e.g. `x > 0`",
        )),
        other => Err(Value::err(
            "type",
            format!("{what} must be true or false, found {}", other.type_name()),
        )),
    }
}

/// Integer argument helper.
pub fn as_int(v: &Value, what: &str) -> Result<i64, Value> {
    match v {
        Value::Num(n) if n.unit.is_none() => num::to_i64(&n.v)
            .ok_or_else(|| Value::err("arg", format!("{what} must be a whole number"))),
        Value::Error(_) => Err(v.clone()),
        other => Err(Value::err(
            "type",
            format!("{what} must be a whole number, found {}", other.type_name()),
        )),
    }
}

pub fn fmt_for_hint(v: &Num, reg: &Registry) -> String {
    fmt_num(v, reg)
}

pub fn to_usize(r: &R) -> Option<usize> {
    if num::is_integer(r) {
        r.numer().to_usize()
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn days(n: &str) -> Num {
        Num::with_unit(num::parse_decimal(n).unwrap(), Unit::single("day"))
    }

    fn code(v: &Value) -> Option<&'static str> {
        match v {
            Value::Error(e) => Some(e.code),
            _ => None,
        }
    }

    #[test]
    fn moving_a_date_out_of_range_is_a_domain_error() {
        let reg = Registry::new();
        let d = crate::dates::days_from_civil(2026, 1, 1);
        for (n, sub) in [
            ("9223372036854775000", false),
            ("9223372036854775000", true),
            ("100000000000", false),
            ("1e400", false),
            ("3000000", false),
        ] {
            let v = date_shift(d, &days(n), &reg, false, sub);
            assert_eq!(code(&v), Some("domain"), "{n} {sub}: {v:?}");
        }
        let v = date_shift(d, &days("7"), &reg, false, true);
        assert_eq!(v, Value::Date(d - 7));
    }

    fn plain(n: &str) -> Num {
        Num::plain(num::parse_decimal(n).unwrap())
    }

    fn err_of(r: Result<Num, Value>) -> (&'static str, String) {
        match r {
            Err(Value::Error(e)) => (e.code, e.msg.clone()),
            Ok(_) => panic!("expected an error, got a number"),
            Err(_) => panic!("expected an error value"),
        }
    }

    #[test]
    fn powers_of_any_integer_size_are_range_checked() {
        let reg = Registry::new();
        let (code, msg) = err_of(pow(&plain("10"), &plain("4294967296"), &reg));
        assert_eq!(code, "limit");
        assert_eq!(msg, "result is out of range (beyond 10^10000)");
        let (code, msg) = err_of(pow(&plain("0.5"), &plain("1e33"), &reg));
        assert_eq!(code, "limit");
        assert_eq!(msg, "result is out of range (below 10^-10000)");
        let v = pow(
            &plain("1.000000000000000000000000000000001"),
            &plain("1e33"),
            &reg,
        )
        .unwrap();
        assert!(!v.exact);
        assert!(num::to_decimal_string(&v.v).starts_with("2.71828182845904523536028747"));
    }

    #[test]
    fn products_sums_and_conversions_are_range_checked() {
        let reg = Registry::new();
        let big = plain("9e9999");
        let tiny = plain("1e-9999");
        assert_eq!(err_of(mul(&big, &big, &reg, false)).0, "limit");
        assert_eq!(err_of(mul(&tiny, &big, &reg, true)).0, "limit");
        assert_eq!(err_of(add(&big, &big, &reg, false)).0, "limit");
        let km = Num::with_unit(num::parse_decimal("9e9999").unwrap(), Unit::single("km"));
        assert_eq!(
            err_of(convert(&km, &Unit::single("mm"), Hint::None, &reg)).0,
            "limit"
        );
        assert!(mul(&big, &tiny, &reg, false).is_ok());
    }

    #[test]
    fn inexact_results_have_34_significant_digits() {
        let reg = Registry::new();
        let mut q = plain("1e400");
        q.exact = false;
        let v = add(&q, &plain("1"), &reg, true).unwrap();
        assert_eq!(v.v, num::pow10r(400));
        assert!(!v.exact);
    }

    #[test]
    fn unit_exponents_in_results_are_within_100() {
        let reg = Registry::new();
        let m = |e: i32| Num::with_unit(int(1), Unit(vec![("m".into(), e)]));
        let limit = (
            "limit",
            "unit exponent is out of range (beyond ±100)".to_string(),
        );
        assert_eq!(err_of(pow(&m(1), &plain("100000"), &reg)), limit);
        assert_eq!(err_of(pow(&m(1), &plain("1e30"), &reg)), limit);
        assert_eq!(err_of(pow(&m(50), &plain("3"), &reg)), limit);
        assert_eq!(err_of(mul(&m(100), &m(1), &reg, false)), limit);
        assert_eq!(err_of(mul(&m(-100), &m(1), &reg, true)), limit);
        assert!(pow(&m(-50), &plain("2"), &reg).is_ok());
        assert!(mul(&m(100), &m(1), &reg, true).is_ok());
    }

    #[test]
    fn a_huge_rate_raised_to_a_power_is_refused_before_it_is_built() {
        let mut reg = Registry::new();
        reg.add_rate("EUR", num::parse_decimal("1e9000").unwrap(), "USD")
            .unwrap();
        let eur = Num::with_unit(int(1), Unit(vec![("EUR".into(), 100)]));
        let usd = Unit(vec![("USD".into(), 100)]);
        let t = std::time::Instant::now();
        assert_eq!(err_of(convert(&eur, &usd, Hint::None, &reg)).0, "limit");
        assert!(t.elapsed().as_millis() < 500);
    }

    #[test]
    fn a_chain_of_huge_rates_is_a_limit_error() {
        let codes = [
            "AED", "AFN", "ALL", "AMD", "AOA", "BAM", "ARS", "AUD", "AWG", "AZN",
        ];
        let mut reg = Registry::new();
        for w in codes.windows(2) {
            reg.add_rate(w[0], num::parse_decimal("1e9999").unwrap(), w[1])
                .unwrap();
        }
        let one = Num::with_unit(int(1), Unit::single("AED"));
        let t = std::time::Instant::now();
        let (code, _) = err_of(convert(&one, &Unit::single("AZN"), Hint::None, &reg));
        assert_eq!(code, "limit");
        assert!(t.elapsed().as_millis() < 500);
    }

    /// 40 large and 40 small units, each to the 100th power (review B1).
    fn many_units() -> (Registry, Num, Num) {
        let mut reg = Registry::new();
        let m = Unit::single("m");
        for i in 0..40 {
            let size = |s: &str| Some((num::parse_decimal(s).unwrap(), m.clone()));
            reg.define(&format!("u{i}"), size("3e99"), None).unwrap();
            reg.define(&format!("v{i}"), size("7e-100"), None).unwrap();
        }
        let power = |p: &str| {
            Num::with_unit(
                int(1),
                Unit((0..40).map(|i| (format!("{p}{i}"), 100)).collect()),
            )
        };
        (reg, power("u"), power("v"))
    }

    #[test]
    fn conversion_factors_beyond_the_range_are_refused_before_they_are_built() {
        let (reg, a, b) = many_units();
        let t = std::time::Instant::now();
        assert_eq!(err_of(add(&a, &b, &reg, false)).0, "limit");
        assert!(
            matches!(compare(&Value::from(a.clone()), &Value::from(b.clone()), &reg, false), Err(Value::Error(e)) if e.code == "limit")
        );
        assert_eq!(err_of(convert(&a, &b.unit, Hint::None, &reg)).0, "limit");
        assert_eq!(err_of(mul(&a, &b, &reg, true)).0, "limit");
        assert!(t.elapsed().as_millis() < 500, "{:?}", t.elapsed());
    }

    #[test]
    fn a_rounded_rate_chain_makes_the_conversion_inexact() {
        let mut reg = Registry::new();
        let long = |head: &str, tail: &str| {
            num::parse_decimal(&format!("{head}.{}{tail}", "3".repeat(996))).unwrap()
        };
        reg.add_rate("EUR", long("1", "37"), "USD").unwrap();
        reg.add_rate("USD", long("2", "91"), "GBP").unwrap();
        let eur = Num::with_unit(int(1), Unit::single("EUR"));
        // Each rate has 999 digits; their product has ~2,000: rounded.
        let v = convert(&eur, &Unit::single("GBP"), Hint::None, &reg).unwrap();
        assert!(!v.exact);
        // A short chain stays exact.
        let mut reg = Registry::new();
        reg.add_rate("EUR", num::parse_decimal("1.1").unwrap(), "USD")
            .unwrap();
        reg.add_rate("GBP", num::parse_decimal("1.3").unwrap(), "USD")
            .unwrap();
        assert!(
            convert(&eur, &Unit::single("GBP"), Hint::None, &reg)
                .unwrap()
                .exact
        );
    }

    #[test]
    fn a_missing_rate_says_how_to_declare_it() {
        let reg = Registry::new();
        let eur = Num::with_unit(int(1), Unit::single("EUR"));
        let Err(Value::Error(e)) = convert(&eur, &Unit::single("JPY"), Hint::None, &reg) else {
            panic!("expected an error");
        };
        assert_eq!(e.code, "unit-mismatch");
        assert_eq!(e.msg, "no rate converts EUR to JPY");
        assert_eq!(
            e.hint.as_deref(),
            Some("declare how many JPY one EUR is worth: `rate EUR = n JPY`")
        );
    }

    #[test]
    fn dates_move_by_any_fixed_length_time_that_is_whole_days() {
        let reg = Registry::new();
        let d = crate::dates::days_from_civil(2026, 1, 1);
        let q = |n: &str, u: &str| Num::with_unit(num::parse_decimal(n).unwrap(), Unit::single(u));
        assert_eq!(
            date_shift(d, &q("24", "h"), &reg, false, false),
            Value::Date(d + 1)
        );
        assert_eq!(
            date_shift(d, &q("86400", "s"), &reg, false, false),
            Value::Date(d + 1)
        );
        assert_eq!(
            date_shift(d, &q("2", "week"), &reg, false, true),
            Value::Date(d - 14)
        );
        let Value::Error(e) = date_shift(d, &q("36", "h"), &reg, false, false) else {
            panic!("expected an error");
        };
        assert_eq!(
            (e.code, e.msg.as_str()),
            ("type", "dates move by whole days; 36 h is 1.5 days")
        );
        let Value::Error(e) = date_shift(d, &q("1", "month"), &reg, false, false) else {
            panic!("expected an error");
        };
        assert_eq!(
            e.hint.as_deref(),
            Some("use `EDATE(date, n)` to move by months")
        );
    }
}
