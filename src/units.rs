//! Units, dimensions, unit algebra and currency rates (§8.3, §8.5).

use crate::num::{int, parse_decimal, pow_product, NumError, R};
use num_traits::{One, Signed};
use std::cell::OnceCell;
use std::collections::{BTreeMap, HashMap, VecDeque};

/// Base dimensions with exponents, e.g. {length: 1, time: -1}.
pub type Dims = BTreeMap<String, i32>;

#[derive(Clone, Debug)]
pub struct UnitDef {
    pub dims: Dims,
    /// Size of one of this unit in base units (m, g, s, bit, 1 currency unit).
    pub factor: R,
    /// Full-word units are pluralised when displayed (`6.2 months`).
    pub word: bool,
    pub currency: bool,
    /// Decimal places of the currency's minor unit (`None` for a code
    /// without one, such as `XAU`: shown like a plain number).
    pub minor: Option<u32>,
    /// Built into vinex, not declared by a file.
    pub builtin: bool,
    /// How a full-word unit is written for any amount but 1 (`boxes`).
    pub plural: String,
    /// The calendar time it holds, as an exponent: 1 for `month`, `year`
    /// and units declared from them, -1 for `USD/month`, 0 for fixed-length
    /// time and the rest (§8.3, the `convention` warning).
    pub cal: i32,
}

/// Largest unit exponent in any literal or result (§8.1).
pub const MAX_UNIT_EXP: i32 = 100;
/// The `limit` message for a unit exponent beyond ±100.
pub const UNIT_EXP_ERROR: &str = "unit exponent is out of range (beyond ±100)";

/// The `domain` message for a rate that isn't positive (§6.3).
pub const RATE_ERROR: &str = "a rate must be positive";

/// A unit expression as canonical unit names with non-zero exponents,
/// in the order they were introduced.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Unit(pub Vec<(String, i32)>);

impl Unit {
    pub fn none() -> Unit {
        Unit(Vec::new())
    }
    pub fn single(name: &str) -> Unit {
        Unit(vec![(name.to_string(), 1)])
    }
    pub fn is_none(&self) -> bool {
        self.0.is_empty()
    }
    /// The unit raised to `n`; `None` when an exponent would pass ±100.
    pub fn pow(&self, n: i64) -> Option<Unit> {
        let mut out = Vec::new();
        for (u, e) in &self.0 {
            let e = i64::from(*e).checked_mul(n)?;
            if e.abs() > i64::from(MAX_UNIT_EXP) {
                return None;
            }
            if e != 0 {
                out.push((u.clone(), e as i32));
            }
        }
        Some(Unit(out))
    }

    /// Every exponent is within ±100 (§8.1).
    pub fn in_bounds(&self) -> bool {
        self.0.iter().all(|(_, e)| e.abs() <= MAX_UNIT_EXP)
    }
}

/// Words that can never be unit names (§4.3).
pub const KEYWORDS: &[&str] = &[
    "and", "or", "not", "true", "false", "blank", "to", "where", "sort", "by", "asc", "desc",
    "select", "limit",
];

#[derive(Clone, Debug)]
pub struct Registry {
    defs: HashMap<String, UnitDef>,
    aliases: HashMap<String, String>,
    /// `rate X = n Y`: (X, n, Y).
    rates: Vec<(String, R, String)>,
    /// Each pair of currencies with a rate, either way: its rate.
    pairs: HashMap<(String, String), usize>,
    /// The rates as a graph, once a conversion needs it.
    graph: OnceCell<RateGraph>,
    /// Conversions between calendar and fixed-length time made since the
    /// evaluator last looked (the `convention` warning, §8.3): the calendar
    /// unit and the fixed one.
    notes: std::cell::RefCell<Vec<(String, String)>>,
    noted: std::cell::Cell<bool>,
    /// Where each conflicting component's `rate-conflict` is reported, by
    /// currency.
    conflict_at: HashMap<String, (usize, (usize, usize))>,
}

fn dims(pairs: &[(&str, i32)]) -> Dims {
    pairs.iter().map(|(k, v)| (k.to_string(), *v)).collect()
}

fn dec(s: &str) -> R {
    parse_decimal(s).expect("valid built-in factor")
}

impl Default for Registry {
    fn default() -> Self {
        Self::new()
    }
}

/// A product of units: the scale for the right operand, whether it is
/// exact, the unit, and the calendar and fixed units it converted between.
pub type MulOut = (R, bool, Unit, Option<(String, String)>);

impl Registry {
    pub fn new() -> Registry {
        let mut r = Registry {
            defs: HashMap::new(),
            aliases: HashMap::new(),
            rates: Vec::new(),
            pairs: HashMap::new(),
            graph: OnceCell::new(),
            notes: Default::default(),
            noted: Default::default(),
            conflict_at: HashMap::new(),
        };
        let year = dec("31556952"); // 365.2425 days
        let len = dims(&[("length", 1)]);
        let mass = dims(&[("mass", 1)]);
        let time = dims(&[("time", 1)]);
        let data = dims(&[("data", 1)]);
        let vol = dims(&[("length", 3)]);
        let none = Dims::new();
        let energy = dims(&[("mass", 1), ("length", 2), ("time", -2)]);
        let power = dims(&[("mass", 1), ("length", 2), ("time", -3)]);
        let byte = |k: i64| int(8) * crate::num::pow10r(3 * k);
        let kibi = |k: i32| int(8) * int(1024).pow(k);
        // Name, dimensions, size in base units, aliases (§8.3). Base mass is
        // the gram, so 1 J = 1000 g·m²/s².
        let table: Vec<(&str, &Dims, R, &[&str])> = vec![
            ("m", &len, int(1), &["meter", "meters", "metre", "metres"]),
            (
                "km",
                &len,
                int(1000),
                &["kilometer", "kilometers", "kilometre", "kilometres"],
            ),
            (
                "cm",
                &len,
                dec("0.01"),
                &["centimeter", "centimeters", "centimetre", "centimetres"],
            ),
            (
                "mm",
                &len,
                dec("0.001"),
                &["millimeter", "millimeters", "millimetre", "millimetres"],
            ),
            (
                "um",
                &len,
                dec("1e-6"),
                &["micrometer", "micrometers", "micrometre", "micrometres"],
            ),
            (
                "nm",
                &len,
                dec("1e-9"),
                &["nanometer", "nanometers", "nanometre", "nanometres"],
            ),
            ("mi", &len, dec("1609.344"), &["mile", "miles"]),
            ("yd", &len, dec("0.9144"), &["yard", "yards"]),
            ("ft", &len, dec("0.3048"), &["foot", "feet"]),
            ("in", &len, dec("0.0254"), &["inch", "inches"]),
            ("g", &mass, int(1), &["gram", "grams", "gramme", "grammes"]),
            (
                "kg",
                &mass,
                int(1000),
                &["kilogram", "kilograms", "kilogramme", "kilogrammes"],
            ),
            (
                "mg",
                &mass,
                dec("0.001"),
                &["milligram", "milligrams", "milligramme", "milligrammes"],
            ),
            ("t", &mass, dec("1e6"), &["tonne", "tonnes"]),
            ("lb", &mass, dec("453.59237"), &["lbs", "pound", "pounds"]),
            ("oz", &mass, dec("28.349523125"), &["ounce", "ounces"]),
            ("s", &time, int(1), &["sec", "secs", "second", "seconds"]),
            ("ms", &time, dec("0.001"), &["millisecond", "milliseconds"]),
            ("min", &time, int(60), &["mins", "minute", "minutes"]),
            ("h", &time, int(3600), &["hr", "hrs", "hour", "hours"]),
            ("day", &time, int(86400), &["days"]),
            ("week", &time, int(604800), &["weeks"]),
            ("month", &time, &year / int(12), &["months"]),
            ("year", &time, year.clone(), &["years", "yr", "yrs"]),
            ("bit", &data, int(1), &["bits"]),
            ("B", &data, int(8), &["byte", "bytes"]),
            ("KB", &data, byte(1), &["kilobyte", "kilobytes"]),
            ("MB", &data, byte(2), &["megabyte", "megabytes"]),
            ("GB", &data, byte(3), &["gigabyte", "gigabytes"]),
            ("TB", &data, byte(4), &["terabyte", "terabytes"]),
            ("PB", &data, byte(5), &["petabyte", "petabytes"]),
            ("KiB", &data, kibi(1), &[]),
            ("MiB", &data, kibi(2), &[]),
            ("GiB", &data, kibi(3), &[]),
            ("TiB", &data, kibi(4), &[]),
            (
                "L",
                &vol,
                dec("0.001"),
                &["l", "liter", "liters", "litre", "litres"],
            ),
            (
                "mL",
                &vol,
                dec("1e-6"),
                &[
                    "ml",
                    "milliliter",
                    "milliliters",
                    "millilitre",
                    "millilitres",
                ],
            ),
            ("gal", &vol, dec("0.003785411784"), &["gallon", "gallons"]),
            ("J", &energy, int(1000), &["joule", "joules"]),
            ("kJ", &energy, dec("1e6"), &["kilojoule", "kilojoules"]),
            ("kWh", &energy, dec("3.6e9"), &[]),
            ("W", &power, int(1000), &["watt", "watts"]),
            ("kW", &power, dec("1e6"), &["kilowatt", "kilowatts"]),
            ("MW", &power, dec("1e9"), &["megawatt", "megawatts"]),
            ("bp", &none, dec("0.0001"), &[]),
        ];
        for (name, d, factor, aliases) in table {
            // Full-word units are pluralised when displayed (`6.2 months`).
            let word = ["day", "week", "month", "year"].contains(&name);
            r.defs.insert(
                name.into(),
                UnitDef {
                    dims: d.clone(),
                    factor,
                    word,
                    currency: false,
                    minor: None,
                    builtin: true,
                    plural: format!("{name}s"),
                    cal: i32::from(name == "month" || name == "year"),
                },
            );
            r.aliases.insert(name.into(), name.into());
            for a in aliases {
                r.aliases.insert((*a).into(), name.into());
            }
        }
        for &(code, minor) in crate::iso4217::CURRENCIES {
            r.defs.insert(
                code.into(),
                UnitDef {
                    dims: dims(&[(&format!("currency:{code}"), 1)]),
                    factor: int(1),
                    word: false,
                    currency: true,
                    minor,
                    builtin: true,
                    plural: code.into(),
                    cal: 0,
                },
            );
            r.aliases.insert(code.into(), code.into());
        }
        r
    }

    /// The calendar time `u` holds (see [`UnitDef::cal`]).
    pub fn calendar(&self, u: &Unit) -> i32 {
        u.0.iter()
            .map(|(n, e)| self.def(n).cal.saturating_mul(*e))
            .fold(0, i32::saturating_add)
    }

    /// Whether converting `from` to `to` turns calendar time into fixed
    /// time or back (§8.3): the calendar unit and the fixed one it uses.
    pub fn convention(&self, from: &Unit, to: &Unit) -> Option<(String, String)> {
        if self.calendar(from) == self.calendar(to) {
            return None;
        }
        let time = dims(&[("time", 1)]);
        let calendar = |u: &Unit| {
            u.0.iter()
                .find(|(n, _)| self.def(n).cal != 0)
                .map(|(n, _)| match self.def(n).dims == time {
                    true => n.clone(),
                    false => "month".to_string(),
                })
        };
        let fixed = |u: &Unit| {
            u.0.iter()
                .find(|(n, _)| self.def(n).cal == 0 && self.def(n).dims == time)
                .map(|(n, _)| n.clone())
        };
        let (c, f) = match calendar(from) {
            Some(c) => (c, fixed(to).or_else(|| fixed(from))),
            None => (calendar(to)?, fixed(from).or_else(|| fixed(to))),
        };
        Some((c, f.unwrap_or_else(|| "day".into())))
    }

    /// Notes that a conversion turned calendar time into fixed time.
    pub fn note(&self, pair: (String, String)) {
        self.notes.borrow_mut().push(pair);
        self.noted.set(true);
    }

    /// Whether a conversion was noted since [`Registry::take_notes`].
    pub fn noted(&self) -> bool {
        self.noted.get()
    }

    /// The conversions noted, forgotten here.
    pub fn take_notes(&self) -> Vec<(String, String)> {
        self.noted.set(false);
        std::mem::take(&mut *self.notes.borrow_mut())
    }

    /// The `convention` warning's message and hint for converting between
    /// calendar unit `cal` and fixed unit `fixed` (§8.3).
    pub fn convention_text(&self, cal: &str, fixed: &str) -> (String, String) {
        let (size, _) = self
            .ratio(&Unit::single(cal), &Unit::single(fixed))
            .unwrap_or((R::one(), false));
        let size = crate::value::fmt_decimal(&size, 6, true);
        // What the size rests on, unless the size says it (a year in days).
        let why = match (cal, fixed) {
            ("year", "day") => "",
            ("month", _) => " (1/12 of a 365.2425-day year)",
            ("year", _) => " (a 365.2425-day year)",
            _ => " (a month is 1/12 of a 365.2425-day year)",
        };
        let hint = match cal {
            "year" => "for calendar years, use EDATE(date, 12 * n)",
            _ => "for calendar months, use EDATE(date, n)",
        };
        let many = |n: &str| self.display_plural(&Unit::single(n), false);
        (
            format!(
                "{} to {} uses 1 {cal} = {size} {}{why}",
                many(cal),
                many(fixed),
                many(fixed)
            ),
            hint.into(),
        )
    }

    /// Every unit name and alias known (`m`, `meter`, `USD`, …).
    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.aliases.keys().map(String::as_str)
    }

    pub fn resolve(&self, name: &str) -> Option<&str> {
        self.aliases.get(name).map(|s| s.as_str())
    }

    pub fn def(&self, canon: &str) -> &UnitDef {
        &self.defs[canon]
    }

    /// The hint for a currency code withdrawn from ISO 4217 (§8.3), naming
    /// what replaced it, or for one of ISO's codes vinex leaves out.
    pub fn withdrawn(&self, code: &str) -> Option<String> {
        // ISO's codes that name no currency are left out (§8.3).
        match code {
            "XTS" => {
                return Some(format!(
                    "`{code}` is ISO 4217's code for testing, which vinex leaves out"
                ))
            }
            "XXX" => {
                return Some(format!(
                    "`{code}` is ISO 4217's code for no currency, which vinex leaves out"
                ))
            }
            _ => {}
        }
        let &(_, when, then) = crate::iso4217::WITHDRAWN.iter().find(|w| w.0 == code)?;
        let mut hint = format!("`{code}` was withdrawn from ISO 4217 in {when}");
        if !then.is_empty() {
            let then: Vec<String> = then.iter().map(|c| format!("`{c}`")).collect();
            hint.push_str(&format!("; use {}", then.join(" or ")));
        }
        Some(hint)
    }

    pub fn is_currency(&self, canon: &str) -> bool {
        self.defs.get(canon).map(|d| d.currency).unwrap_or(false)
    }

    /// Why `name` can't name a new unit: it is a built-in unit or alias,
    /// or another unit's plural (§6.3). `None` when it is free or names
    /// a declared unit (compared by its definition).
    fn taken(&self, name: &str) -> Option<String> {
        let canon = self.aliases.get(name)?;
        let def = &self.defs[canon];
        Some(if def.currency {
            format!("`{name}` is an ISO 4217 currency code")
        } else if def.builtin && canon == name {
            format!("`{name}` is a built-in unit")
        } else if def.builtin {
            format!("`{name}` is a built-in unit (`{canon}`)")
        } else if canon != name {
            format!("`{name}` is the plural of unit `{canon}`")
        } else {
            return None;
        })
    }

    /// `unit seat`, `unit dozen = 12`, `unit sprint = 2 weeks`; `plural`
    /// as declared (`unit person (people)`), or the regular one (§6.3).
    /// Errors are `(code, message)`.
    pub fn define(
        &mut self,
        name: &str,
        value: Option<(R, Unit)>,
        plural: Option<&str>,
    ) -> Result<(), (&'static str, String)> {
        if let Some(why) = self.taken(name) {
            return Err(("duplicate-name", why));
        }
        if value.as_ref().is_some_and(|(v, _)| !v.is_positive()) {
            return Err(("domain", "a unit's size must be positive".into()));
        }
        if let Some((_, u)) = &value {
            if self.dims(u).values().any(|e| e.abs() > MAX_UNIT_EXP) {
                return Err(("limit", UNIT_EXP_ERROR.into()));
            }
        }
        let plural = plural.map_or_else(|| regular_plural(name), str::to_string);
        let (dims, factor, cal) = match value {
            None => (dims(&[(&format!("unit:{name}"), 1)]), int(1), 0),
            Some((v, u)) => {
                // A unit's size is a number: within 10^±10000 (§6.3).
                let size_error = |e: NumError| {
                    let side = match e {
                        NumError::OutOfRange { above: false } => "below 10^-10000",
                        _ => "beyond 10^10000",
                    };
                    ("limit", format!("a unit's size is out of range ({side})"))
                };
                let (size, _) = self.ratio(&u, &Unit::none()).map_err(size_error)?;
                let factor = crate::num::mul(&v, &size, true).map_err(size_error)?;
                (self.dims(&u), factor, self.calendar(&u))
            }
        };
        let def = UnitDef {
            dims,
            factor,
            word: true,
            currency: false,
            minor: None,
            builtin: false,
            plural,
            cal,
        };
        if let Some(existing) = self.defs.get(name) {
            if existing.dims == def.dims
                && existing.factor == def.factor
                && existing.plural == def.plural
            {
                return Ok(());
            }
            return Err((
                "duplicate-name",
                format!("unit `{name}` is already declared differently"),
            ));
        }
        if def.plural != name {
            if let Some(why) = self.taken(&def.plural).or_else(|| {
                self.defs
                    .contains_key(&def.plural)
                    .then(|| format!("`{}` is already a unit", def.plural))
            }) {
                return Err(("duplicate-name", format!("the plural of `{name}`: {why}")));
            }
            self.aliases.insert(def.plural.clone(), name.into());
        }
        self.defs.insert(name.into(), def);
        self.aliases.insert(name.into(), name.into());
        Ok(())
    }

    /// Errors are `(code, message)`.
    pub fn add_rate(&mut self, from: &str, n: R, to: &str) -> Result<(), (&'static str, String)> {
        if !n.is_positive() {
            return Err(("domain", RATE_ERROR.into()));
        }
        if let Some(&i) = self.pairs.get(&pair(from, to)) {
            let (f, v, _) = &self.rates[i];
            if f == from {
                if *v == n {
                    return Ok(());
                }
                let shown = crate::value::fmt_num(
                    &crate::value::Num::with_unit(v.clone(), Unit::single(to)),
                    self,
                );
                return Err((
                    "duplicate-name",
                    format!("rate {from} is already declared as {shown}"),
                ));
            }
            // One rate converts both ways (§6.3).
            let shown = crate::value::fmt_num(
                &crate::value::Num::with_unit(v.clone(), Unit::single(from)),
                self,
            );
            return Err((
                "duplicate-name",
                format!(
                    "the rate between {from} and {to} is already declared as rate {to} = {shown}"
                ),
            ));
        }
        self.pairs.insert(pair(from, to), self.rates.len());
        self.rates.push((from.into(), n, to.into()));
        self.graph = OnceCell::new();
        Ok(())
    }

    /// `vinex set --rate`: replaces the rate between the two currencies,
    /// whichever way it was declared.
    pub fn set_rate(&mut self, from: &str, n: R, to: &str) {
        self.rates
            .retain(|(f, _, t)| !((f == from && t == to) || (f == to && t == from)));
        self.rates.push((from.into(), n, to.into()));
        self.pairs = self
            .rates
            .iter()
            .enumerate()
            .map(|(i, (f, _, t))| (pair(f, t), i))
            .collect();
        self.graph = OnceCell::new();
    }

    pub fn dims(&self, u: &Unit) -> Dims {
        let mut out = Dims::new();
        for (name, e) in &u.0 {
            for (d, de) in &self.def(name).dims {
                // Saturating: declared units keep these within ±100 (§8.3),
                // so only absurd unit expressions could get near i32::MAX.
                let x = out.entry(d.clone()).or_insert(0);
                *x = x.saturating_add(de.saturating_mul(*e));
            }
        }
        out.retain(|_, v| *v != 0);
        out
    }

    /// The factor converting a value in `from` to `to` (same dimensions):
    /// size(from) / size(to). Estimated before it is built, so a factor
    /// beyond 10^±10000 is an error, never a huge integer (§8.1). Returns
    /// the factor and whether it is exact.
    pub fn ratio(&self, from: &Unit, to: &Unit) -> Result<(R, bool), NumError> {
        let terms: Vec<(&R, i64)> = from
            .0
            .iter()
            .map(|(n, e)| (&self.def(n).factor, i64::from(*e)))
            .chain(
                to.0.iter()
                    .map(|(n, e)| (&self.def(n).factor, -i64::from(*e))),
            )
            .collect();
        pow_product(&terms)
    }

    /// Merges repeated names, folds dimensionless scale units (bp, dozen)
    /// into the value, and drops the unit when all dimensions cancel.
    /// Returns the value, the unit and whether the folding was exact.
    pub fn normalize(&self, v: R, u: Unit) -> Result<(R, Unit, bool), NumError> {
        let mut merged: Vec<(String, i32)> = Vec::new();
        for (name, e) in u.0 {
            if let Some(x) = merged.iter_mut().find(|(n, _)| *n == name) {
                x.1 += e;
            } else {
                merged.push((name, e));
            }
        }
        let mut folded = Vec::new();
        let mut out = Vec::new();
        for (name, e) in merged {
            if e == 0 {
                continue;
            }
            if self.def(&name).dims.is_empty() {
                folded.push((name, e));
            } else {
                out.push((name, e));
            }
        }
        let mut unit = Unit(out);
        if !unit.is_none() && self.dims(&unit).is_empty() {
            folded.append(&mut unit.0);
        }
        if folded.is_empty() {
            return Ok((v, unit, true));
        }
        let (f, exact) = self.ratio(&Unit(folded), &Unit::none())?;
        Ok((crate::num::mul(&v, &f, exact)?, unit, exact))
    }

    /// Multiplies (sign = 1) or divides (sign = -1) units. For each dimension
    /// the first unit that introduced it wins (§8.3); returns the scale to
    /// apply to the right operand's value, whether it is exact, and the unit.
    /// A conversion between calendar and fixed-length time it makes is
    /// noted (the `convention` warning).
    pub fn mul(&self, a: &Unit, b: &Unit, sign: i32) -> Result<(R, bool, Unit), NumError> {
        let (scale, exact, unit, pair) = self.mul_in(a, b, sign)?;
        if let Some(pair) = pair {
            self.note(pair);
        }
        Ok((scale, exact, unit))
    }

    /// [`Registry::mul`], with the calendar and fixed units of the
    /// conversion it makes between them, if it makes one.
    fn mul_in(&self, a: &Unit, b: &Unit, sign: i32) -> Result<MulOut, NumError> {
        let mut out = a.0.clone();
        let (mut from, mut to) = (Vec::new(), Vec::new());
        for (name, e) in &b.0 {
            let e = e * sign;
            let sig = &self.def(name).dims;
            if let Some(slot) = out.iter_mut().find(|(n, _)| &self.def(n).dims == sig) {
                if slot.0 != *name {
                    from.push((name.clone(), e));
                    to.push((slot.0.clone(), e));
                }
                slot.1 += e;
            } else {
                out.push((name.clone(), e));
            }
        }
        out.retain(|(_, e)| *e != 0);
        let (from, to) = (Unit(from), Unit(to));
        let pair = if from.is_none() {
            None
        } else {
            self.convention(&from, &to)
        };
        let (scale, exact) = self.ratio(&from, &to)?;
        Ok((scale, exact, Unit(out), pair))
    }

    /// A literal's unit with repeated dimensions combined left to right,
    /// the first unit of each dimension winning (§8.3): `km*m` is `km^2`
    /// scaled by 0.001. Returns the scale, whether it is exact, the unit, and
    /// the first conversion between calendar and fixed time it makes
    /// (`days/month`), which warns `convention` where the literal is read.
    pub fn combine(&self, u: Unit) -> Result<MulOut, NumError> {
        if u.0.len() < 2 {
            return Ok((R::one(), true, u, None));
        }
        let (mut scale, mut exact, mut acc, mut first) = (R::one(), true, Unit::none(), None);
        for f in u.0 {
            let (s, e, out, pair) = self.mul_in(&acc, &Unit(vec![f]), 1)?;
            exact = exact && e;
            scale = crate::num::mul(&scale, &s, exact)?;
            acc = out;
            first = first.or(pair);
        }
        Ok((scale, exact, acc, first))
    }

    pub fn currencies(&self, u: &Unit) -> Vec<(String, i32)> {
        u.0.iter()
            .filter(|(n, _)| self.is_currency(n))
            .cloned()
            .collect()
    }

    /// The declared rates as a graph, built once per set of rates.
    fn graph(&self) -> &RateGraph {
        self.graph.get_or_init(|| RateGraph::build(&self.rates))
    }

    /// Conversion factor from one currency to another through declared
    /// rates (§8.5). Currencies connected by rates form a component; when a
    /// loop in it doesn't multiply to exactly 1, every
    /// conversion between two of its currencies is a `rate-conflict`.
    /// Otherwise a declared rate converts directly and any other pair
    /// through the component's spanning tree, so results don't depend on
    /// declaration order. Path products are rounded like any inexact result,
    /// and one beyond 10^±10000 is a `limit` error. Returns the factor and
    /// whether it is exact.
    pub fn find_rate(&self, from: &str, to: &str) -> Result<Option<(R, bool)>, RateError> {
        let g = self.graph();
        let (Some(&a), Some(&b)) = (g.idx.get(from), g.idx.get(to)) else {
            return Ok(None);
        };
        if g.comp[a] != g.comp[b] {
            return Ok(None);
        }
        if g.conflict[g.comp[a]] {
            return Err(RateError {
                code: "rate-conflict",
                msg: format!(
                    "cannot convert {from} to {to}: the rates between them disagree around a loop"
                ),
                hint: Some(CONFLICT_HINT.into()),
                origin: self.conflict_at.get(from).copied(),
            });
        }
        if let Some(n) = g.direct.get(&(a, b)) {
            return Ok(Some((n.clone(), true)));
        }
        let range = |e: NumError| RateError {
            code: "limit",
            msg: match e {
                NumError::OutOfRange { above: false } => "result is out of range (below 10^-10000)",
                _ => "result is out of range (beyond 10^10000)",
            }
            .into(),
            hint: None,
            origin: None,
        };
        g.path(a, b).map(Some).map_err(range)
    }

    /// Each component whose rates disagree around a loop: its currencies
    /// and the rates on its loops (`from`, `to`), in declaration order.
    pub fn rate_conflicts(&self) -> Vec<RateConflict> {
        let g = self.graph();
        let mut out: Vec<RateConflict> = Vec::new();
        let mut at: HashMap<usize, usize> = HashMap::new();
        for (k, name) in g.names.iter().enumerate() {
            let c = g.comp[k];
            if !g.conflict[c] {
                continue;
            }
            let i = *at.entry(c).or_insert_with(|| {
                out.push(RateConflict::default());
                out.len() - 1
            });
            out[i].currencies.push(name.clone());
        }
        for (r, (f, _, t)) in self.rates.iter().enumerate() {
            if g.on_loop[r] && g.conflict[g.comp[g.idx[f]]] {
                out[at[&g.comp[g.idx[f]]]]
                    .rates
                    .push((f.clone(), t.clone()));
            }
        }
        out
    }

    /// Where the conflict of the component holding `currencies` is
    /// reported: conversions in it are errors located there.
    pub fn locate_conflict(&mut self, currencies: &[String], at: (usize, (usize, usize))) {
        for c in currencies {
            self.conflict_at.insert(c.clone(), at);
        }
    }

    pub fn display(&self, u: &Unit) -> String {
        let fmt = |n: &str, e: i32| {
            if e == 1 {
                n.to_string()
            } else {
                format!("{n}^{e}")
            }
        };
        let pos: Vec<String> =
            u.0.iter()
                .filter(|(_, e)| *e > 0)
                .map(|(n, e)| fmt(n, *e))
                .collect();
        let neg: Vec<String> =
            u.0.iter()
                .filter(|(_, e)| *e < 0)
                .map(|(n, e)| fmt(n, -e))
                .collect();
        // Only negative exponents: `s^-1`, which reads back as a unit
        // (`/s` wouldn't).
        if pos.is_empty() {
            return u
                .0
                .iter()
                .map(|(n, e)| format!("{n}^{e}"))
                .collect::<Vec<_>>()
                .join("*");
        }
        let mut s = pos.join("*");
        for n in neg {
            s.push('/');
            s.push_str(&n);
        }
        s
    }

    /// What a percent is per, after `%`: `/month` for `4%/month`; empty
    /// for a unit with a positive exponent (written after a space).
    pub fn display_per(&self, u: &Unit) -> Option<String> {
        if u.is_none() || u.0.iter().any(|(_, e)| *e > 0) {
            return None;
        }
        let per = |(n, e): &(String, i32)| match -e {
            1 => format!("/{n}"),
            e => format!("/{n}^{e}"),
        };
        Some(u.0.iter().map(per).collect())
    }

    /// `6.2 months`: plural only for a single full-word unit to the first power.
    pub fn display_plural(&self, u: &Unit, is_one: bool) -> String {
        if !is_one && u.0.len() == 1 && u.0[0].1 == 1 && self.def(&u.0[0].0).word {
            return self.def(&u.0[0].0).plural.clone();
        }
        self.display(u)
    }

    /// Unit names similar to `name`, for `unknown-unit` hints (§8.3): those
    /// nearest ignoring case (within two edits), nearer in case first, one
    /// per unit, at most 3. Currency codes only for upper-case input or a
    /// difference of case alone (`usd` → `USD`).
    pub fn suggest(&self, name: &str) -> Vec<String> {
        let lower = name.to_lowercase();
        let upper = name.chars().any(char::is_uppercase) && !name.chars().any(char::is_lowercase);
        let mut c: Vec<(usize, usize, &String)> = self
            .aliases
            .keys()
            .filter_map(|k| {
                let d = crate::util::levenshtein(&k.to_lowercase(), &lower);
                let canon = &self.aliases[k];
                if d > 2 || (self.is_currency(canon) && !upper && d > 0) {
                    return None;
                }
                Some((d, crate::util::levenshtein(k, name), k))
            })
            .collect();
        c.sort();
        let best = c.first().map_or(0, |x| x.0);
        let mut seen = std::collections::HashSet::new();
        c.into_iter()
            .take_while(|x| x.0 == best)
            .filter(|x| seen.insert(&self.aliases[x.2]))
            .take(3)
            .map(|x| x.2.clone())
            .collect()
    }
}

/// The regular English plural of a unit name (§6.3): `+es` after `s`,
/// `x`, `z`, `ch`, `sh`; a consonant and `y` become `ies`; otherwise `+s`.
pub fn regular_plural(name: &str) -> String {
    if ["s", "x", "z", "ch", "sh"]
        .iter()
        .any(|e| name.ends_with(e))
    {
        return format!("{name}es");
    }
    let mut rev = name.chars().rev();
    if let (Some('y'), Some(c)) = (rev.next(), rev.next()) {
        if c.is_alphabetic() && !"aeiouAEIOU".contains(c) {
            return format!("{}ies", &name[..name.len() - 1]);
        }
    }
    format!("{name}s")
}

/// Two currencies in code order: the key of the rate between them.
fn pair(a: &str, b: &str) -> (String, String) {
    if a <= b {
        (a.into(), b.into())
    } else {
        (b.into(), a.into())
    }
}

/// The hint of a `rate-conflict` (§8.5).
pub const CONFLICT_HINT: &str =
    "vinex converts through a tree of rates; keep one path between two currencies by deleting one of the rates on the loop";

/// Why a conversion between currencies failed.
#[derive(Clone, Debug, PartialEq)]
pub struct RateError {
    pub code: &'static str,
    pub msg: String,
    pub hint: Option<String>,
    /// The conflict's declaration, for a `rate-conflict`.
    pub origin: Option<(usize, (usize, usize))>,
}

/// A component of rates that disagree around a loop.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RateConflict {
    pub currencies: Vec<String>,
    /// The rates on its loops, `(from, to)`.
    pub rates: Vec<(String, String)>,
}

/// `f` times `n`: exact while the product stays within the 1,000-digit
/// bound, rounded (and inexact) past it.
fn chain(f: (R, bool), n: &R) -> Result<(R, bool), NumError> {
    let v = crate::num::mul(&f.0, n, f.1)?;
    Ok(if f.1 && crate::num::too_big(&v) {
        (crate::num::round_sig(&v, crate::num::SIG_DIGITS), false)
    } else {
        (v, f.1)
    })
}

/// Declared rates as a graph of currencies (§8.5). Each component gets a
/// spanning tree, found breadth first from its first currency in code
/// order with neighbours in code order, so the tree doesn't depend on
/// declaration order; every other rate closes a loop and is checked
/// against the tree once.
#[derive(Clone, Debug, Default)]
struct RateGraph {
    names: Vec<String>,
    idx: HashMap<String, usize>,
    comp: Vec<usize>,
    /// The tree edge to the parent: (parent, n) with 1 node = n parent.
    parent: Vec<Option<(usize, R)>>,
    depth: Vec<usize>,
    /// Per component: a loop disagrees.
    conflict: Vec<bool>,
    /// Declared rates in both directions: 1 a = n b.
    direct: HashMap<(usize, usize), R>,
    /// Per rate: it lies on a loop (isn't a bridge).
    on_loop: Vec<bool>,
}

impl RateGraph {
    /// How many `b` one `a` is worth through the tree (same component), and
    /// whether that is exact.
    fn path(&self, a: usize, b: usize) -> Result<(R, bool), NumError> {
        // 1 a = up(a) lca and 1 b = up(b) lca, so 1 a = up(a) / up(b) b.
        let (mut x, mut y) = (a, b);
        let (mut fx, mut fy) = ((R::one(), true), (R::one(), true));
        while x != y {
            if self.depth[x] >= self.depth[y] {
                let (p, n) = self.parent[x].as_ref().expect("not the root");
                fx = chain(fx, n)?;
                x = *p;
            } else {
                let (p, n) = self.parent[y].as_ref().expect("not the root");
                fy = chain(fy, n)?;
                y = *p;
            }
        }
        chain(fx, &crate::num::recip(&fy.0)).map(|(v, exact)| (v, exact && fy.1))
    }

    fn build(rates: &[(String, R, String)]) -> RateGraph {
        let mut g = RateGraph::default();
        let node = |g: &mut RateGraph, c: &str| -> usize {
            if let Some(&i) = g.idx.get(c) {
                return i;
            }
            g.names.push(c.to_string());
            g.idx.insert(c.to_string(), g.names.len() - 1);
            g.names.len() - 1
        };
        // Neighbours: (node, rate).
        let mut adj: Vec<Vec<(usize, usize)>> = Vec::new();
        for (r, (f, n, t)) in rates.iter().enumerate() {
            let (a, b) = (node(&mut g, f), node(&mut g, t));
            adj.resize(g.names.len(), Vec::new());
            adj[a].push((b, r));
            adj[b].push((a, r));
            g.direct.insert((a, b), n.clone());
            g.direct.insert((b, a), crate::num::recip(n));
        }
        let n = g.names.len();
        for list in adj.iter_mut() {
            list.sort_by(|x, y| g.names[x.0].cmp(&g.names[y.0]));
        }
        let mut order: Vec<usize> = (0..n).collect();
        order.sort_by(|x, y| g.names[*x].cmp(&g.names[*y]));
        g.comp = vec![usize::MAX; n];
        g.parent = vec![None; n];
        g.depth = vec![0; n];
        let mut tree = vec![false; rates.len()];
        // Each currency's size in its component's first currency.
        let mut size: Vec<Result<(R, bool), NumError>> = vec![Ok((R::one(), true)); n];
        for &root in &order {
            if g.comp[root] != usize::MAX {
                continue;
            }
            let c = g.conflict.len();
            g.conflict.push(false);
            g.comp[root] = c;
            let mut q = VecDeque::from([root]);
            while let Some(x) = q.pop_front() {
                for &(y, r) in &adj[x] {
                    if g.comp[y] != usize::MAX {
                        continue;
                    }
                    g.comp[y] = c;
                    tree[r] = true;
                    let (f, k, _) = &rates[r];
                    // 1 y = k x.
                    let k = if *f == g.names[y] {
                        k.clone()
                    } else {
                        crate::num::recip(k)
                    };
                    size[y] = size[x].clone().and_then(|s| chain(s, &k));
                    g.parent[y] = Some((x, k));
                    g.depth[y] = g.depth[x] + 1;
                    q.push_back(y);
                }
            }
        }
        // Every other rate closes a loop: 1 f = k t must hold exactly. Exact
        // agreement composes, so whichever tree is used, every loop then
        // multiplies to exactly 1. Sizes past the number bounds fall back to
        // the tree path between the two currencies; a product vinex can't
        // hold exactly even there counts as disagreeing.
        for (r, (f, k, t)) in rates.iter().enumerate() {
            let (a, b) = (g.idx[f], g.idx[t]);
            if tree[r] || g.conflict[g.comp[a]] {
                continue;
            }
            let agree = match (&size[a], &size[b]) {
                (Ok((sa, true)), Ok((sb, true))) => {
                    crate::num::mul(k, sb, true).is_ok_and(|rhs| *sa == rhs)
                }
                _ => g.path(a, b).is_ok_and(|(p, exact)| exact && p == *k),
            };
            if !agree {
                g.conflict[g.comp[a]] = true;
            }
        }
        g.on_loop = on_loops(n, &adj, rates.len());
        g
    }
}

/// Which edges lie on a loop: those that aren't bridges (Tarjan's
/// low-link, with an explicit stack).
fn on_loops(n: usize, adj: &[Vec<(usize, usize)>], edges: usize) -> Vec<bool> {
    let mut on = vec![true; edges];
    let mut disc = vec![usize::MAX; n];
    let mut low = vec![0; n];
    let mut time = 0;
    for s in 0..n {
        if disc[s] != usize::MAX {
            continue;
        }
        // (node, edge it was reached by, next neighbour to look at)
        let mut stack: Vec<(usize, usize, usize)> = vec![(s, usize::MAX, 0)];
        disc[s] = time;
        low[s] = time;
        time += 1;
        while let Some(top) = stack.last_mut() {
            let (x, via, i) = *top;
            if let Some(&(y, r)) = adj[x].get(i) {
                top.2 += 1;
                if r == via {
                    continue;
                }
                if disc[y] == usize::MAX {
                    disc[y] = time;
                    low[y] = time;
                    time += 1;
                    stack.push((y, r, 0));
                } else {
                    low[x] = low[x].min(disc[y]);
                }
            } else {
                stack.pop();
                if let Some(&(p, _, _)) = stack.last() {
                    low[p] = low[p].min(low[x]);
                    if low[x] > disc[p] {
                        on[via] = false;
                    }
                }
            }
        }
    }
    on
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rates(list: &[(&str, &str, &str)]) -> Registry {
        let mut reg = Registry::new();
        for (from, n, to) in list {
            reg.add_rate(from, parse_decimal(n).unwrap(), to).unwrap();
        }
        reg
    }

    const R4: [(&str, &str, &str); 5] = [
        ("EUR", "1.08", "USD"),
        ("USD", "5", "BRL"),
        ("EUR", "0.85", "GBP"),
        ("GBP", "150", "JPY"),
        ("JPY", "0.1", "BRL"),
    ];

    #[test]
    fn a_loop_of_rates_that_disagree_refuses_every_conversion_in_its_component() {
        let mut list = R4.to_vec();
        list.push(("CHF", "11", "SEK"));
        let reg = rates(&list);
        for (from, to) in [("EUR", "BRL"), ("EUR", "USD"), ("JPY", "GBP")] {
            let e = reg.find_rate(from, to).unwrap_err();
            assert_eq!(e.code, "rate-conflict", "{from} {to}");
        }
        let (n, exact) = reg.find_rate("CHF", "SEK").unwrap().unwrap();
        assert_eq!((n, exact), (int(11), true));
    }

    #[test]
    fn a_conflict_lists_the_rates_on_its_loops_and_not_its_bridges() {
        let mut list = R4.to_vec();
        list.push(("BRL", "0.2", "CHF"));
        list.push(("SEK", "11", "NOK"));
        let reg = rates(&list);
        let c = reg.rate_conflicts();
        assert_eq!(c.len(), 1);
        let pairs: Vec<String> = c[0].rates.iter().map(|(f, t)| format!("{f}{t}")).collect();
        assert_eq!(pairs, ["EURUSD", "USDBRL", "EURGBP", "GBPJPY", "JPYBRL"]);
        assert_eq!(c[0].currencies.len(), 6);
        assert_eq!(
            reg.find_rate("BRL", "CHF").unwrap_err().code,
            "rate-conflict"
        );
        assert!(reg.find_rate("SEK", "NOK").unwrap().is_some());
    }

    #[test]
    fn loops_that_agree_exactly_convert_in_any_order() {
        let list = [
            ("EUR", "1.08", "USD"),
            ("USD", "5", "BRL"),
            ("EUR", "5.4", "BRL"),
            ("BRL", "30", "JPY"),
        ];
        let mut back = list.to_vec();
        back.reverse();
        for reg in [rates(&list), rates(&back)] {
            assert!(reg.rate_conflicts().is_empty());
            assert_eq!(reg.find_rate("EUR", "USD").unwrap().unwrap().0, dec("1.08"));
            assert_eq!(reg.find_rate("USD", "JPY").unwrap().unwrap().0, int(150));
        }
        let reg = rates(&[
            ("EUR", "1.08", "USD"),
            ("USD", "5", "BRL"),
            ("EUR", "5.4000000001", "BRL"),
        ]);
        assert_eq!(reg.rate_conflicts().len(), 1);
    }

    #[test]
    fn a_pair_declared_both_ways_is_a_duplicate() {
        let mut reg = rates(&[("EUR", "1.08", "USD")]);
        let e = reg.add_rate("USD", dec("0.5"), "EUR").unwrap_err();
        assert_eq!(e.0, "duplicate-name");
        assert_eq!(
            e.1,
            "the rate between USD and EUR is already declared as rate EUR = 1.08 USD"
        );
        assert_eq!(
            reg.find_rate("USD", "EUR").unwrap().unwrap().0,
            dec("1.08").recip()
        );
    }

    #[test]
    fn a_unit_named_like_a_built_in_unit_or_alias_is_a_duplicate() {
        let mut reg = Registry::new();
        for (name, msg) in [
            ("hour", "`hour` is a built-in unit (`h`)"),
            ("h", "`h` is a built-in unit"),
            ("USD", "`USD` is an ISO 4217 currency code"),
        ] {
            assert_eq!(
                reg.define(name, None, None),
                Err(("duplicate-name", msg.to_string())),
                "{name}"
            );
        }
        assert_eq!(reg.define("Hour", None, None), Ok(()));
    }

    #[test]
    fn custom_units_take_the_regular_english_plural_or_their_own() {
        for (name, plural) in [
            ("box", "boxes"),
            ("bus", "buses"),
            ("church", "churches"),
            ("dish", "dishes"),
            ("city", "cities"),
            ("key", "keys"),
            ("seat", "seats"),
            ("y", "ys"),
        ] {
            assert_eq!(regular_plural(name), plural);
        }
        let mut reg = Registry::new();
        reg.define("box", None, None).unwrap();
        reg.define("person", None, Some("people")).unwrap();
        reg.define("dozen", Some((int(12), Unit::none())), Some("dozen"))
            .unwrap();
        assert_eq!(reg.resolve("boxes"), Some("box"));
        assert_eq!(reg.resolve("people"), Some("person"));
        assert_eq!(reg.display_plural(&Unit::single("box"), false), "boxes");
        assert_eq!(reg.display_plural(&Unit::single("person"), false), "people");
        assert_eq!(reg.display_plural(&Unit::single("dozen"), false), "dozen");
        for (name, msg) in [
            ("boxes", "`boxes` is the plural of unit `box`"),
            ("people", "`people` is the plural of unit `person`"),
        ] {
            assert_eq!(
                reg.define(name, None, None),
                Err(("duplicate-name", msg.to_string()))
            );
        }
        let mut reg = Registry::new();
        reg.define("seats", None, None).unwrap();
        assert_eq!(
            reg.define("seat", None, None),
            Err((
                "duplicate-name",
                "the plural of `seat`: `seats` is already a unit".to_string()
            ))
        );
    }

    #[test]
    fn currencies_are_iso_4217_list_one_with_its_minor_units() {
        let reg = Registry::new();
        let minor = |c: &str| reg.def(reg.resolve(c).unwrap()).minor;
        assert_eq!(minor("VED"), Some(2));
        assert_eq!(minor("CLF"), Some(4));
        assert_eq!(minor("UYW"), Some(4));
        assert_eq!(minor("JPY"), Some(0));
        assert_eq!(minor("KWD"), Some(3));
        assert_eq!(minor("XAU"), None);
        assert_eq!(minor("XDR"), None);
        for gone in ["ZWL", "ANG", "XTS", "XXX"] {
            assert_eq!(reg.resolve(gone), None, "{gone}");
        }
        assert_eq!(
            reg.withdrawn("ZWL").as_deref(),
            Some("`ZWL` was withdrawn from ISO 4217 in 2024-09; use `ZWG`")
        );
        assert_eq!(
            reg.withdrawn("VEF").as_deref(),
            Some("`VEF` was withdrawn from ISO 4217 in 2018-08; use `VES` or `VED`")
        );
        assert_eq!(
            reg.withdrawn("USS").as_deref(),
            Some("`USS` was withdrawn from ISO 4217 in 2014-03")
        );
        assert_eq!(reg.withdrawn("USD"), None);
    }

    #[test]
    fn suggestions_rank_by_case_and_offer_currencies_only_for_upper_case() {
        let reg = Registry::new();
        assert_eq!(reg.suggest("foo"), ["foot"]);
        assert_eq!(reg.suggest("usd"), ["USD"]);
        assert_eq!(reg.suggest("Kg"), ["kg"]);
        assert_eq!(reg.suggest("meterz"), ["meter"]);
        assert_eq!(reg.suggest("EUX"), ["EUR"]);
        assert!(reg.suggest("qqqqqq").is_empty());
        assert!(reg.suggest("UAX").len() <= 3);
    }

    #[test]
    fn the_convention_text_for_years_says_what_a_year_is_once() {
        let reg = Registry::new();
        assert_eq!(
            reg.convention_text("year", "day"),
            (
                "years to days uses 1 year = 365.2425 days".to_string(),
                "for calendar years, use EDATE(date, 12 * n)".to_string()
            )
        );
        assert_eq!(
            reg.convention_text("year", "h").0,
            "years to h uses 1 year = 8,765.82 h (a 365.2425-day year)"
        );
    }
}
