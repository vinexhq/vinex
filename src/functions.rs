//! Built-in functions (§13).

use crate::ast::{Expr, Node, NodeId, Span};
use crate::dates;
use crate::eval::{Ctx, Evaluator};
use crate::num::{self, int, RoundMode, R};
use crate::ops::{self, as_bool, as_int};
use crate::units::Unit;
use crate::value::{to_text, Num, RowVal, Value};
use num_bigint::BigInt;
use num_traits::{One, Signed, ToPrimitive, Zero};
use std::cmp::Ordering;
use std::rc::Rc;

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
fn minus_100(name: &str) -> Value {
    Value::err(
        "div-zero",
        format!("{name} with a rate of -100% divides by zero"),
    )
}

fn arg_err(msg: impl Into<String>) -> Value {
    Value::err("arg", msg)
}

fn num_arg(v: &Value, what: &str) -> Result<Num, Value> {
    match v {
        Value::Num(n) => Ok(n.clone()),
        Value::Error(_) => Err(v.clone()),
        Value::Blank => Err(Value::err_hint(
            "blank",
            format!("{what} is blank"),
            "give it a default with `?? 0`",
        )),
        other => Err(arg_err(format!(
            "{what} must be a number, found {}",
            other.type_name()
        ))),
    }
}

fn plain_arg(v: &Value, what: &str, ev: &Evaluator) -> Result<R, Value> {
    let n = num_arg(v, what)?;
    if !ev.reg.dims(&n.unit).is_empty() {
        return Err(Value::err(
            "unit-mismatch",
            format!(
                "{what} must be a plain number, found {}",
                ev.reg.display(&n.unit)
            ),
        ));
    }
    Ok(ops::value_in(&n, &Unit::none(), &ev.reg)?.0)
}

fn text_arg(v: &Value, ev: &Evaluator) -> Result<String, Value> {
    match v {
        Value::Error(_) => Err(v.clone()),
        other => Ok(to_text(other, &ev.reg)),
    }
}

fn date_range_error() -> Value {
    Value::err("domain", dates::RANGE_ERROR)
}

fn date_arg(v: &Value, what: &str) -> Result<i64, Value> {
    match v {
        Value::Date(d) => Ok(*d),
        Value::Error(_) => Err(v.clone()),
        other => Err(arg_err(format!(
            "{what} must be a date, found {}",
            other.type_name()
        ))),
    }
}

/// Flattens lists and tables; the flag marks values that came from a
/// collection (Excel skips text and booleans inside ranges).
fn flatten(vals: Vec<Value>) -> Vec<(Value, bool)> {
    let mut out = Vec::new();
    for v in vals {
        match v {
            Value::List(items) => out.extend(items.iter().cloned().map(|x| (x, true))),
            Value::Table(t) => {
                for r in &t.rows {
                    out.extend(r.iter().cloned().map(|x| (x, true)));
                }
            }
            other => out.push((other, false)),
        }
    }
    out
}

/// A whole-number argument of any size: beyond `i64` it saturates, so a
/// huge digit count or month count gives the same result as any count that
/// large (unchanged value, or a date out of range) instead of an `arg` error.
fn whole(v: &Value, what: &str) -> Result<i64, Value> {
    match v {
        Value::Num(n) if n.unit.is_none() && num::is_integer(&n.v) => {
            Ok(n.v.numer().to_i64().unwrap_or(if n.v.is_negative() {
                i64::MIN
            } else {
                i64::MAX
            }))
        }
        _ => as_int(v, what),
    }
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
        Some(v) => Value::Num(Num {
            v,
            unit: Unit::none(),
            pct: false,
            exact: false,
        }),
        None => Value::err("domain", "result is not a finite number"),
    }
}

impl<'d> Evaluator<'d> {
    fn evals(&self, ast: &Expr, args: &[NodeId], ctx: Ctx) -> Vec<Value> {
        args.iter().map(|a| self.eval_at(ast, *a, ctx)).collect()
    }

    /// Numbers from aggregate arguments, skipping blanks.
    fn numbers(
        &self,
        ast: &Expr,
        args: &[NodeId],
        ctx: Ctx,
        fname: &str,
    ) -> Result<Vec<Num>, Value> {
        let mut out = Vec::new();
        for (v, coll) in flatten(self.evals(ast, args, ctx)) {
            match v {
                Value::Error(_) => return Err(v),
                Value::Blank => {}
                Value::Num(n) => out.push(n),
                Value::Text(_) | Value::Bool(_) if ctx.excel && coll => {}
                Value::Text(_) | Value::Bool(_) if ctx.excel => match ops::excel_num(&v, &self.reg)
                {
                    Value::Num(n) => out.push(n),
                    e => return Err(e),
                },
                other => {
                    return Err(Value::err(
                        "type",
                        format!("{fname} needs numbers, found {}", other.type_name()),
                    ));
                }
            }
        }
        Ok(out)
    }

    fn sum(&self, nums: &[Num]) -> Result<Num, Value> {
        let mut acc: Option<Num> = None;
        for n in nums {
            acc = Some(match acc {
                None => n.clone(),
                Some(a) => ops::add(&a, n, &self.reg, false)?,
            });
        }
        Ok(acc.unwrap_or_else(|| Num::plain(int(0))))
    }

    fn arity(&self, name: &str, args: &[NodeId], min: usize, max: usize) -> Option<Value> {
        if args.len() < min || args.len() > max {
            let want = if min == max {
                format!("{min}")
            } else if max == usize::MAX {
                format!("at least {min}")
            } else {
                format!("{min} to {max}")
            };
            return Some(arg_err(format!(
                "{name} takes {want} argument(s), got {}",
                args.len()
            )));
        }
        None
    }

    pub fn builtin(&self, name: &str, ast: &Expr, args: &[NodeId], ctx: Ctx, _span: Span) -> Value {
        match self.builtin_inner(name, ast, args, ctx) {
            Ok(v) => v,
            Err(e) => e,
        }
    }

    fn builtin_inner(
        &self,
        name: &str,
        ast: &Expr,
        args: &[NodeId],
        ctx: Ctx,
    ) -> Result<Value, Value> {
        let reg = &self.reg;
        let ar = |min: usize, max: usize| -> Result<(), Value> {
            match self.arity(name, args, min, max) {
                Some(e) => Err(e),
                None => Ok(()),
            }
        };
        let ev = |i: usize| self.eval_at(ast, args[i], ctx);
        Ok(match name {
            // ---- logic -------------------------------------------------
            "IF" => {
                ar(2, 3)?;
                if as_bool(&ev(0), ctx.excel, "the IF condition")? {
                    ev(1)
                } else if args.len() == 3 {
                    ev(2)
                } else {
                    Value::Bool(false)
                }
            }
            "IFS" => {
                if args.len() < 2 || !args.len().is_multiple_of(2) {
                    return Err(arg_err("IFS takes condition, value pairs"));
                }
                for k in (0..args.len()).step_by(2) {
                    if as_bool(&ev(k), ctx.excel, "an IFS condition")? {
                        return Ok(ev(k + 1));
                    }
                }
                Value::err_hint(
                    "not-found",
                    "no IFS condition is true",
                    "add `true, default` as the last pair",
                )
            }
            "SWITCH" => {
                ar(3, usize::MAX)?;
                let v = ev(0);
                if v.is_error() {
                    return Err(v);
                }
                let mut k = 1;
                while k + 1 < args.len() {
                    if ops::equal(&v, &ev(k), reg, ctx.excel).unwrap_or(false) {
                        return Ok(ev(k + 1));
                    }
                    k += 2;
                }
                if k < args.len() {
                    ev(k)
                } else {
                    Value::err("not-found", "no SWITCH case matches")
                }
            }
            "IFERROR" => {
                ar(2, 2)?;
                match ev(0) {
                    Value::Error(_) => ev(1),
                    v => v,
                }
            }
            "IFNA" => {
                ar(2, 2)?;
                match ev(0) {
                    Value::Error(e) if e.code == "not-found" => ev(1),
                    v => v,
                }
            }
            "ISERROR" | "ISBLANK" | "ISNUMBER" | "ISTEXT" => {
                ar(1, 1)?;
                let v = ev(0);
                Value::Bool(match name {
                    "ISERROR" => v.is_error(),
                    "ISBLANK" => matches!(v, Value::Blank),
                    "ISNUMBER" => matches!(v, Value::Num(_)),
                    _ => matches!(v, Value::Text(_)),
                })
            }
            "NOT" => {
                ar(1, 1)?;
                Value::Bool(!as_bool(&ev(0), ctx.excel, "the NOT argument")?)
            }
            "AND" | "OR" | "XOR" => {
                ar(1, usize::MAX)?;
                let mut bools = Vec::new();
                for (v, _) in flatten(self.evals(ast, args, ctx)) {
                    if matches!(v, Value::Blank) && ctx.excel {
                        continue;
                    }
                    bools.push(as_bool(&v, ctx.excel, &format!("an {name} argument"))?);
                }
                Value::Bool(match name {
                    "AND" => bools.iter().all(|b| *b),
                    "OR" => bools.iter().any(|b| *b),
                    _ => bools.iter().filter(|b| **b).count() % 2 == 1,
                })
            }
            // ---- rows ----------------------------------------------------
            "PREV" => {
                ar(1, 2)?;
                let Some((t, r)) = ctx.row else {
                    return Err(arg_err(
                        "prev() only works inside a table's computed column",
                    ));
                };
                let Node::Name(col, _) = &ast[args[0]] else {
                    return Err(arg_err("prev() takes a column name, e.g. prev(balance)"));
                };
                let Some(c) = self.doc.tables[t].col(col) else {
                    return Err(Value::err(
                        "ref",
                        format!("no column `{col}` in `{}`", self.doc.tables[t].name),
                    ));
                };
                let k = if args.len() == 2 {
                    as_int(&ev(1), "the prev() lag")?
                } else {
                    1
                };
                if k < 1 {
                    return Err(arg_err("the prev() lag must be at least 1"));
                }
                if (r as i64) - k < 0 {
                    Value::Blank
                } else {
                    self.cell(t, r - k as usize, c)
                }
            }
            "ROW" => {
                ar(0, 0)?;
                match ctx.row {
                    Some((_, r)) => Value::num(int(r as i64 + 1)),
                    None => {
                        return Err(arg_err("row() only works inside a table's computed column"))
                    }
                }
            }
            // ---- aggregates ---------------------------------------------
            "SUM" => {
                ar(1, usize::MAX)?;
                Value::Num(self.sum(&self.numbers(ast, args, ctx, name)?)?)
            }
            "PRODUCT" => {
                ar(1, usize::MAX)?;
                let mut acc = Num::plain(R::one());
                for n in self.numbers(ast, args, ctx, name)? {
                    acc = ops::mul(&acc, &n, reg, false)?;
                }
                Value::Num(acc)
            }
            "AVERAGE" => {
                ar(1, usize::MAX)?;
                let nums = self.numbers(ast, args, ctx, name)?;
                if nums.is_empty() {
                    return Err(Value::err("div-zero", "AVERAGE of no values"));
                }
                let s = self.sum(&nums)?;
                Value::Num(ops::mul(
                    &s,
                    &Num::plain(int(nums.len() as i64)),
                    reg,
                    true,
                )?)
            }
            "MEDIAN" => {
                ar(1, usize::MAX)?;
                let nums = self.numbers(ast, args, ctx, name)?;
                if nums.is_empty() {
                    return Err(Value::err("arg", "MEDIAN of no values"));
                }
                // Keys are checked up front: mixed units are an error, never
                // an inconsistent sort.
                let values: Vec<Value> = nums.iter().cloned().map(Value::Num).collect();
                let keys = ops::sort_keys(&values.iter().collect::<Vec<_>>(), reg, false)?;
                let mut order: Vec<usize> = (0..nums.len()).collect();
                order.sort_by(|&a, &b| keys[a].cmp(&keys[b]));
                let nums: Vec<Num> = order.into_iter().map(|i| nums[i].clone()).collect();
                let m = nums.len() / 2;
                if nums.len() % 2 == 1 {
                    Value::Num(nums[m].clone())
                } else {
                    let s = ops::add(&nums[m - 1], &nums[m], reg, false)?;
                    Value::Num(ops::mul(&s, &Num::plain(int(2)), reg, true)?)
                }
            }
            "MIN" | "MAX" => {
                ar(1, usize::MAX)?;
                let mut best: Option<Value> = None;
                for (v, coll) in flatten(self.evals(ast, args, ctx)) {
                    match &v {
                        Value::Error(_) => return Err(v),
                        Value::Blank => continue,
                        Value::Text(_) | Value::Bool(_) if ctx.excel && coll => continue,
                        Value::Num(_) | Value::Date(_) => {}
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
                    best = Some(match best {
                        None => v,
                        Some(b) => {
                            let o = ops::compare(&v, &b, reg, ctx.excel)?;
                            if (name == "MIN") == (o == Ordering::Less) && o != Ordering::Equal {
                                v
                            } else {
                                b
                            }
                        }
                    });
                }
                best.unwrap_or_else(|| Value::num(int(0)))
            }
            "COUNT" | "COUNTA" | "COUNTBLANK" => {
                ar(1, usize::MAX)?;
                let vals = flatten(self.evals(ast, args, ctx));
                let n = vals
                    .iter()
                    .filter(|(v, _)| match name {
                        "COUNT" => matches!(v, Value::Num(_)),
                        "COUNTA" => !matches!(v, Value::Blank),
                        _ => matches!(v, Value::Blank),
                    })
                    .count();
                Value::num(int(n as i64))
            }
            // ---- maths -------------------------------------------------
            "ROUND" | "ROUNDUP" | "ROUNDDOWN" | "ROUNDBANK" => {
                ar(1, 2)?;
                let mut n = num_arg(&ev(0), "the value")?;
                let dp = if args.len() == 2 {
                    whole(&ev(1), "the number of digits")?
                } else {
                    0
                };
                let (v, exact) = num::round_digits(&n.v, dp, round_mode(name))
                    .map_err(|_| ops::range_error(true))?;
                n.v = v;
                n.exact &= exact;
                Value::Num(n)
            }
            "ABS" => {
                ar(1, 1)?;
                let mut n = num_arg(&ev(0), "the value")?;
                n.v = n.v.abs();
                Value::Num(n)
            }
            "SIGN" => {
                ar(1, 1)?;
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
                ar(1, 1)?;
                let mut n = num_arg(&ev(0), "the value")?;
                n.v = n.v.floor();
                Value::Num(n)
            }
            "MOD" => {
                ar(2, 2)?;
                let a = num_arg(&ev(0), "the dividend")?;
                let b = num_arg(&ev(1), "the divisor")?;
                let q = ops::mul(&a, &b, reg, true)?;
                let fl = Num {
                    v: ops::value_in(&q, &Unit::none(), reg)?.0.floor(),
                    unit: Unit::none(),
                    pct: false,
                    exact: q.exact,
                };
                let prod = ops::mul(&b, &fl, reg, false)?;
                Value::Num(ops::add(&a, &prod, reg, true)?)
            }
            "POWER" => {
                ar(2, 2)?;
                Value::Num(ops::pow(
                    &num_arg(&ev(0), "the base")?,
                    &num_arg(&ev(1), "the exponent")?,
                    reg,
                )?)
            }
            "SQRT" => {
                ar(1, 1)?;
                let n = num_arg(&ev(0), "the value")?;
                if n.v.is_negative() {
                    return Err(Value::err("domain", "square root of a negative number"));
                }
                if n.unit.0.iter().any(|(_, e)| e % 2 != 0) {
                    return Err(Value::err(
                        "unit-mismatch",
                        format!("cannot take the square root of {}", reg.display(&n.unit)),
                    ));
                }
                let unit = Unit(n.unit.0.iter().map(|(u, e)| (u.clone(), e / 2)).collect());
                match num::exact_sqrt(&n.v) {
                    Some(v) => Value::Num(Num {
                        v,
                        unit,
                        pct: false,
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
                        Value::Num(Num {
                            v,
                            unit,
                            pct: false,
                            exact: false,
                        })
                    }
                }
            }
            "EXP" | "LN" | "LOG10" | "LOG" => {
                ar(1, if name == "LOG" { 2 } else { 1 })?;
                let x = plain_arg(&ev(0), "the value", self)?;
                if name != "EXP" && !x.is_positive() {
                    return Err(Value::err(
                        "domain",
                        format!("{name} needs a positive number"),
                    ));
                }
                // Across the whole number range, 16 digits (§8.1).
                let v = match name {
                    "EXP" => num::exp(&x).map_err(ops::range_of)?,
                    "LN" => num::ln(&x),
                    "LOG10" => num::log10(&x),
                    _ => {
                        let base = if args.len() == 2 {
                            plain_arg(&ev(1), "the base", self)?
                        } else {
                            int(10)
                        };
                        if !base.is_positive() || base.is_one() {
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
                Value::Num(Num {
                    v,
                    unit: Unit::none(),
                    pct: false,
                    exact: false,
                })
            }
            "PI" => {
                ar(0, 0)?;
                float_result(std::f64::consts::PI)
            }
            // ---- text --------------------------------------------------
            "CONCAT" => {
                let mut s = String::new();
                for (v, _) in flatten(self.evals(ast, args, ctx)) {
                    s.push_str(&text_arg(&v, self)?);
                }
                Value::Text(s)
            }
            "TEXTJOIN" => {
                ar(3, usize::MAX)?;
                let sep = text_arg(&ev(0), self)?;
                let skip = as_bool(&ev(1), ctx.excel, "ignore_empty")?;
                let mut parts = Vec::new();
                for (v, _) in flatten(self.evals(ast, &args[2..], ctx)) {
                    let t = text_arg(&v, self)?;
                    if !(skip && t.is_empty()) {
                        parts.push(t);
                    }
                }
                Value::Text(parts.join(&sep))
            }
            "LEN" => {
                ar(1, 1)?;
                Value::num(int(text_arg(&ev(0), self)?.chars().count() as i64))
            }
            "UPPER" | "LOWER" | "TRIM" | "PROPER" => {
                ar(1, 1)?;
                let t = text_arg(&ev(0), self)?;
                Value::Text(match name {
                    "UPPER" => t.to_uppercase(),
                    "LOWER" => t.to_lowercase(),
                    "TRIM" => t.split_whitespace().collect::<Vec<_>>().join(" "),
                    _ => t
                        .split(' ')
                        .map(|w| {
                            let mut c = w.chars();
                            match c.next() {
                                Some(f) => {
                                    f.to_uppercase().collect::<String>()
                                        + &c.as_str().to_lowercase()
                                }
                                None => String::new(),
                            }
                        })
                        .collect::<Vec<_>>()
                        .join(" "),
                })
            }
            "LEFT" | "RIGHT" => {
                ar(1, 2)?;
                let t: Vec<char> = text_arg(&ev(0), self)?.chars().collect();
                let n = if args.len() == 2 {
                    as_int(&ev(1), "the length")?.max(0) as usize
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
                ar(3, 3)?;
                let t: Vec<char> = text_arg(&ev(0), self)?.chars().collect();
                let start = (as_int(&ev(1), "the start")?.max(1) - 1) as usize;
                let n = as_int(&ev(2), "the length")?.max(0) as usize;
                Value::Text(t.iter().skip(start).take(n).collect())
            }
            "SUBSTITUTE" => {
                ar(3, 3)?;
                let t = text_arg(&ev(0), self)?;
                Value::Text(t.replace(&text_arg(&ev(1), self)?, &text_arg(&ev(2), self)?))
            }
            "FIND" => {
                ar(2, 2)?;
                let needle = text_arg(&ev(0), self)?;
                let hay = text_arg(&ev(1), self)?;
                match hay.find(&needle) {
                    Some(i) => Value::num(int(hay[..i].chars().count() as i64 + 1)),
                    None => Value::err(
                        "not-found",
                        format!("{} not found", crate::value::quote(&needle)),
                    ),
                }
            }
            "VALUE" => {
                ar(1, 1)?;
                let t = text_arg(&ev(0), self)?;
                match crate::doc::parse_data_literal(&t, reg) {
                    Some(v @ (Value::Num(_) | Value::Date(_) | Value::Error(_))) => v,
                    _ => Value::err(
                        "type",
                        format!("{} is not a number", crate::value::quote(&t)),
                    ),
                }
            }
            "TEXT" => {
                ar(2, 2)?;
                let v = ev(0);
                let fmt = text_arg(&ev(1), self)?;
                Value::Text(
                    text_format(&v, &fmt)
                        .ok_or_else(|| arg_err(format!("unsupported TEXT format \"{fmt}\"")))?,
                )
            }
            // ---- dates -------------------------------------------------
            "DATE" => {
                ar(3, 3)?;
                let y = whole(&ev(0), "the year")?;
                let m = whole(&ev(1), "the month")?;
                let d = whole(&ev(2), "the day")?;
                Value::Date(dates::date(y, m, d).ok_or_else(date_range_error)?)
            }
            "YEAR" | "MONTH" | "DAY" | "WEEKDAY" => {
                ar(1, 1)?;
                let d = date_arg(&ev(0), "the argument")?;
                let (y, m, dd) = dates::civil_from_days(d);
                Value::num(int(match name {
                    "YEAR" => y,
                    "MONTH" => m,
                    "DAY" => dd,
                    _ => dates::weekday(d),
                }))
            }
            "EDATE" | "EOMONTH" => {
                ar(2, 2)?;
                let d = date_arg(&ev(0), "the start date")?;
                let n = whole(&ev(1), "the number of months")?;
                let moved = if name == "EDATE" {
                    dates::add_months(d, n)
                } else {
                    dates::end_of_month(d, n)
                };
                Value::Date(moved.ok_or_else(date_range_error)?)
            }
            "DAYS" => {
                ar(2, 2)?;
                let days =
                    int(date_arg(&ev(0), "the end date")? - date_arg(&ev(1), "the start date")?);
                if ctx.excel {
                    Value::num(days)
                } else {
                    Value::Num(Num::with_unit(days, Unit::single("day")))
                }
            }
            // ---- finance -----------------------------------------------
            "PMT" | "PV" | "FV" => {
                ar(3, 5)?;
                self.finance(name, ast, args, ctx)?
            }
            "NPV" => {
                ar(2, usize::MAX)?;
                let (r, _) = self.rate_arg(&ev(0))?;
                let base = R::one() + &r;
                if base.is_zero() {
                    return Err(minus_100(name));
                }
                // Each value is discounted by (1 + r)^k with the power of
                // §8.1, so long series never build huge exact values.
                let one = Num::plain(R::one());
                let mut terms = Vec::new();
                for (k, v) in self
                    .numbers(ast, &args[1..], ctx, name)?
                    .into_iter()
                    .enumerate()
                {
                    let (q, exact) = num::pow_int(&base, &BigInt::from(k + 1))
                        .map_err(|_| ops::range_error(base > R::one()))?;
                    let q = Num {
                        v: q,
                        exact,
                        ..one.clone()
                    };
                    terms.push(ops::mul(&v, &q, reg, true)?);
                }
                Value::Num(self.sum(&terms)?)
            }
            // ---- tables, lists, units ------------------------------------
            "ROWS" => {
                ar(1, 1)?;
                match ev(0) {
                    Value::Table(t) => Value::num(int(t.rows.len() as i64)),
                    Value::List(l) => Value::num(int(l.len() as i64)),
                    Value::Error(e) => Value::Error(e),
                    other => {
                        return Err(arg_err(format!(
                            "ROWS needs a table or list, found {}",
                            other.type_name()
                        )))
                    }
                }
            }
            "FIRST" | "LAST" => {
                ar(1, 1)?;
                match ev(0) {
                    Value::Table(t) => {
                        let row = if name == "FIRST" {
                            t.rows.first()
                        } else {
                            t.rows.last()
                        };
                        match row {
                            Some(r) => Value::Row(Rc::new(RowVal {
                                cols: t.cols.clone(),
                                vals: r.clone(),
                            })),
                            None => Value::err("not-found", "the table is empty"),
                        }
                    }
                    Value::List(l) => {
                        let x = if name == "FIRST" { l.first() } else { l.last() };
                        x.cloned()
                            .unwrap_or_else(|| Value::err("not-found", "the list is empty"))
                    }
                    Value::Error(e) => Value::Error(e),
                    other => {
                        return Err(arg_err(format!(
                            "{name} needs a table or list, found {}",
                            other.type_name()
                        )))
                    }
                }
            }
            "XLOOKUP" => {
                ar(3, 4)?;
                let key = ev(0);
                let (Value::List(keys), Value::List(vals)) = (ev(1), ev(2)) else {
                    return Err(arg_err(
                        "XLOOKUP needs two lists, e.g. XLOOKUP(\"pro\", t.plan, t.seats)",
                    ));
                };
                for (k, v) in keys.iter().zip(vals.iter()) {
                    if ops::equal(&key, k, reg, ctx.excel).unwrap_or(false) {
                        return Ok(v.clone());
                    }
                }
                if args.len() == 4 {
                    ev(3)
                } else {
                    Value::err(
                        "not-found",
                        format!("{} not found", crate::value::display(&key, reg)),
                    )
                }
            }
            "NUMBER" => {
                ar(2, 2)?;
                let n = num_arg(&ev(0), "the value")?;
                let u = text_arg(&ev(1), self)?;
                let (unit, pct) = crate::parser::parse_unit_text(&u, reg)
                    .map_err(|e| Value::err(e.code, e.msg))?;
                let c = ops::convert(&n, &unit, false, reg)?;
                Value::num(if pct { c.v * int(100) } else { c.v })
            }
            "UNITOF" => {
                ar(1, 1)?;
                let n = num_arg(&ev(0), "the value")?;
                Value::Text(if n.pct && n.unit.is_none() {
                    "%".into()
                } else {
                    reg.display(&n.unit)
                })
            }
            "TODAY" | "NOW" | "RAND" | "RANDBETWEEN" => {
                return Err(Value::err_hint(
                    "unknown-name",
                    format!("{name}() is not available: vinex files are deterministic"),
                    if name == "TODAY" || name == "NOW" {
                        "declare an input such as `as_of = 2026-12-07`"
                    } else {
                        "declare the value as an input"
                    },
                ))
            }
            _ => {
                let mut names: Vec<String> = BUILTINS.iter().map(|s| s.to_string()).collect();
                names.extend(self.doc.fns.keys().cloned());
                let sugg = crate::util::closest(name, names.iter());
                let msg = format!("unknown function `{name}`");
                return Err(if sugg.is_empty() {
                    Value::err("unknown-name", msg)
                } else {
                    Value::err_hint("unknown-name", msg, format!("did you mean `{}`?", sugg[0]))
                });
            }
        })
    }

    /// A rate: plain per-period number, or percent per time (§13.2).
    fn rate_arg(&self, v: &Value) -> Result<(R, Option<Unit>), Value> {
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
                self.reg.display(&n.unit)
            ))),
        }
    }

    fn periods(&self, v: &Value, period: &Option<Unit>) -> Result<R, Value> {
        let n = num_arg(v, "the number of periods")?;
        if n.unit.is_none() {
            return Ok(n.v);
        }
        let time = self.reg.dims(&Unit::single("s"));
        if self.reg.dims(&n.unit) != time {
            return Err(arg_err(format!(
                "the number of periods must be a count or a time, found {}",
                self.reg.display(&n.unit)
            )));
        }
        match period {
            Some(p) => Ok(ops::value_in(&n, p, &self.reg)?.0),
            None => Err(Value::err_hint(
                "arg",
                "a time period count needs a rate with a period",
                "give the rate a period: `0.5%/month`",
            )),
        }
    }

    fn finance(&self, name: &str, ast: &Expr, args: &[NodeId], ctx: Ctx) -> Result<Value, Value> {
        let reg = &self.reg;
        let ev = |i: usize| self.eval_at(ast, args[i], ctx);
        let (r, period) = self.rate_arg(&ev(0))?;
        let n = self.periods(&ev(1), &period)?;
        let money_arg = |i: usize| -> Result<Option<Num>, Value> {
            if i >= args.len() {
                return Ok(None);
            }
            Ok(Some(num_arg(&ev(i), "an amount")?))
        };
        let typ = if args.len() >= 5 {
            plain_arg(&ev(4), "the payment timing", self)?
        } else {
            R::zero()
        };
        // (1 + r)^n: the power of §8.1 for whole n, f64 otherwise.
        let (q, exact) = if num::is_integer(&n) {
            num::pow_int(&(R::one() + &r), n.numer()).map_err(|e| match e {
                num::PowError::DivZero => minus_100(name),
                num::PowError::OutOfRange { above } => ops::range_error(above),
            })?
        } else {
            (
                num::from_f64(num::to_f64(&(R::one() + &r)).powf(num::to_f64(&n)))
                    .ok_or_else(|| Value::err("domain", "result is not finite"))?,
                false,
            )
        };
        // Arithmetic that rounds instead of building huge exact values.
        let mul = |x: &R, y: &R| num::mul(x, y, exact).map_err(ops::range_of);
        let add = |x: &R, y: &R| num::add(x, y, exact).map_err(ops::range_of);
        // Divisors are checked to be non-zero before they are used.
        let div = |x: &R, y: &R| mul(x, &num::recip(y));
        let per = |u: &Unit, sign: i32| -> Result<Unit, Value> {
            match &period {
                Some(p) => Ok(reg.mul(u, p, sign).map_err(ops::range_of)?.2),
                None => Ok(u.clone()),
            }
        };
        let finish = |v: R, unit: Unit| -> Result<Value, Value> {
            Ok(Value::Num(ops::fit(Num {
                v,
                unit,
                pct: false,
                exact,
            })?))
        };
        // Bring an amount to a reference unit.
        let to_unit =
            |m: &Num, u: &Unit| -> Result<R, Value> { Ok(ops::convert(m, u, false, reg)?.v) };
        let one = R::one();
        let timing = add(&one, &mul(&r, &typ)?)?;
        match name {
            "PMT" => {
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
                let pv = money_arg(2)?.unwrap();
                let fv = match money_arg(3)? {
                    Some(f) => to_unit(&f, &pv.unit)?,
                    None => R::zero(),
                };
                let v = if r.is_zero() {
                    -div(&add(&pv.v, &fv)?, &n)?
                } else if q.is_one() {
                    return Err(Value::err(
                        "div-zero",
                        "PMT divides by zero ((1 + rate)^periods = 1)",
                    ));
                } else {
                    let owed = mul(&r, &add(&mul(&pv.v, &q)?, &fv)?)?;
                    -div(&owed, &mul(&timing, &add(&q, &-one.clone())?)?)?
                };
                finish(v, per(&pv.unit, -1)?)
            }
            "FV" | "PV" => {
                let pmt = money_arg(2)?.unwrap();
                let money = per(&pmt.unit, 1)?;
                let other = match money_arg(3)? {
                    Some(x) => to_unit(&x, &money)?,
                    None => R::zero(),
                };
                let growth = if r.is_zero() {
                    n.clone()
                } else {
                    div(&add(&q, &-one.clone())?, &r)?
                };
                let annuity = mul(&mul(&pmt.v, &timing)?, &growth)?;
                let v = if name == "FV" {
                    -add(&mul(&other, &q)?, &annuity)?
                } else if q.is_zero() {
                    return Err(minus_100(name));
                } else {
                    -div(&add(&other, &annuity)?, &q)?
                };
                finish(v, money)
            }
            _ => unreachable!(),
        }
    }
}

/// `TEXT(x, format)` for a subset of Excel format codes (§13.1).
fn text_format(v: &Value, fmt: &str) -> Option<String> {
    use crate::value::fmt_decimal;
    match v {
        Value::Date(d) => {
            let (y, m, dd) = dates::civil_from_days(*d);
            const MON: [&str; 12] = [
                "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
            ];
            match fmt {
                "yyyy-mm-dd" => Some(format!("{y:04}-{m:02}-{dd:02}")),
                "dd/mm/yyyy" => Some(format!("{dd:02}/{m:02}/{y:04}")),
                "mm/dd/yyyy" => Some(format!("{m:02}/{dd:02}/{y:04}")),
                "mmm yyyy" => Some(format!("{} {y:04}", MON[(m - 1) as usize])),
                _ => None,
            }
        }
        Value::Num(n) => {
            let pct = fmt.ends_with('%');
            let core = fmt.trim_end_matches('%');
            let grouped = core.contains(',');
            let dp = core.split('.').nth(1).map(|d| d.len() as u32).unwrap_or(0);
            if !core.chars().all(|c| "#0,.".contains(c)) || core.is_empty() {
                return None;
            }
            let v = if pct { &n.v * int(100) } else { n.v.clone() };
            let mut s = fmt_decimal(&v, dp, false);
            if !grouped {
                s = s.replace(',', "");
            }
            Some(if pct { format!("{s}%") } else { s })
        }
        _ => None,
    }
}
