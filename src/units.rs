//! Units, dimensions, unit algebra and currency rates (§8.3, §8.5).

use crate::num::{int, parse_decimal, pow_product, NumError, R};
use num_traits::{One, Signed};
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
    /// Decimal places of the currency's minor unit.
    pub minor: u32,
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

const ISO_4217: &str = "AED AFN ALL AMD ANG AOA ARS AUD AWG AZN BAM BBD BDT BGN BHD BIF BMD BND BOB BRL BSD BTN BWP BYN BZD CAD CDF CHF CLP CNY COP CRC CUP CVE CZK DJF DKK DOP DZD EGP ERN ETB EUR FJD FKP GBP GEL GHS GIP GMD GNF GTQ GYD HKD HNL HTG HUF IDR ILS INR IQD IRR ISK JMD JOD JPY KES KGS KHR KMF KPW KRW KWD KYD KZT LAK LBP LKR LRD LSL LYD MAD MDL MGA MKD MMK MNT MOP MRU MUR MVR MWK MXN MYR MZN NAD NGN NIO NOK NPR NZD OMR PAB PEN PGK PHP PKR PLN PYG QAR RON RSD RUB RWF SAR SBD SCR SDG SEK SGD SHP SLE SOS SRD SSP STN SVC SYP SZL THB TJS TMT TND TOP TRY TTD TWD TZS UAH UGX USD UYU UZS VES VND VUV WST XAF XCD XOF XPF YER ZAR ZMW ZWL";
const ZERO_DECIMAL: &str = "BIF CLP DJF GNF ISK JPY KMF KRW PYG RWF UGX VND VUV XAF XOF XPF";
const THREE_DECIMAL: &str = "BHD IQD JOD KWD LYD OMR TND";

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
    pub rates: Vec<(String, R, String)>,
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

impl Registry {
    pub fn new() -> Registry {
        let mut r = Registry {
            defs: HashMap::new(),
            aliases: HashMap::new(),
            rates: Vec::new(),
        };
        let year = dec("31556952"); // 365.2425 days
        let b = |r: &mut Registry, name: &str, d: Dims, f: R, word: bool, aliases: &[&str]| {
            r.defs.insert(
                name.into(),
                UnitDef {
                    dims: d,
                    factor: f,
                    word,
                    currency: false,
                    minor: 0,
                },
            );
            r.aliases.insert(name.into(), name.into());
            for a in aliases {
                r.aliases.insert((*a).into(), name.into());
            }
        };
        let len = || dims(&[("length", 1)]);
        b(
            &mut r,
            "m",
            len(),
            int(1),
            false,
            &["meter", "meters", "metre", "metres"],
        );
        b(
            &mut r,
            "km",
            len(),
            int(1000),
            false,
            &["kilometer", "kilometers", "kilometre", "kilometres"],
        );
        b(
            &mut r,
            "cm",
            len(),
            dec("0.01"),
            false,
            &["centimeter", "centimeters"],
        );
        b(
            &mut r,
            "mm",
            len(),
            dec("0.001"),
            false,
            &["millimeter", "millimeters"],
        );
        b(
            &mut r,
            "um",
            len(),
            dec("1e-6"),
            false,
            &["micrometer", "micrometers"],
        );
        b(
            &mut r,
            "nm",
            len(),
            dec("1e-9"),
            false,
            &["nanometer", "nanometers"],
        );
        b(
            &mut r,
            "mi",
            len(),
            dec("1609.344"),
            false,
            &["mile", "miles"],
        );
        b(
            &mut r,
            "yd",
            len(),
            dec("0.9144"),
            false,
            &["yard", "yards"],
        );
        b(&mut r, "ft", len(), dec("0.3048"), false, &["foot", "feet"]);
        b(
            &mut r,
            "in",
            len(),
            dec("0.0254"),
            false,
            &["inch", "inches"],
        );
        let mass = || dims(&[("mass", 1)]);
        b(&mut r, "g", mass(), int(1), false, &["gram", "grams"]);
        b(
            &mut r,
            "kg",
            mass(),
            int(1000),
            false,
            &["kilogram", "kilograms"],
        );
        b(
            &mut r,
            "mg",
            mass(),
            dec("0.001"),
            false,
            &["milligram", "milligrams"],
        );
        b(&mut r, "t", mass(), dec("1e6"), false, &["tonne", "tonnes"]);
        b(
            &mut r,
            "lb",
            mass(),
            dec("453.59237"),
            false,
            &["lbs", "pound", "pounds"],
        );
        b(
            &mut r,
            "oz",
            mass(),
            dec("28.349523125"),
            false,
            &["ounce", "ounces"],
        );
        let time = || dims(&[("time", 1)]);
        b(
            &mut r,
            "s",
            time(),
            int(1),
            false,
            &["sec", "second", "seconds"],
        );
        b(
            &mut r,
            "ms",
            time(),
            dec("0.001"),
            false,
            &["millisecond", "milliseconds"],
        );
        b(
            &mut r,
            "min",
            time(),
            int(60),
            false,
            &["minute", "minutes"],
        );
        b(
            &mut r,
            "h",
            time(),
            int(3600),
            false,
            &["hr", "hour", "hours"],
        );
        b(&mut r, "day", time(), int(86400), true, &["days"]);
        b(&mut r, "week", time(), int(604800), true, &["weeks"]);
        b(&mut r, "month", time(), &year / int(12), true, &["months"]);
        b(&mut r, "year", time(), year.clone(), true, &["years", "yr"]);
        let data = || dims(&[("data", 1)]);
        b(&mut r, "bit", data(), int(1), false, &["bits"]);
        b(&mut r, "B", data(), int(8), false, &["byte", "bytes"]);
        for (i, n) in ["KB", "MB", "GB", "TB", "PB"].iter().enumerate() {
            b(
                &mut r,
                n,
                data(),
                int(8) * crate::num::pow10r(3 * (i as i64 + 1)),
                false,
                &[],
            );
        }
        for (i, n) in ["KiB", "MiB", "GiB", "TiB"].iter().enumerate() {
            b(
                &mut r,
                n,
                data(),
                int(8) * int(1024).pow(i as i32 + 1),
                false,
                &[],
            );
        }
        let vol = || dims(&[("length", 3)]);
        b(
            &mut r,
            "L",
            vol(),
            dec("0.001"),
            false,
            &["l", "liter", "liters", "litre", "litres"],
        );
        b(
            &mut r,
            "mL",
            vol(),
            dec("1e-6"),
            false,
            &["ml", "milliliter", "milliliters"],
        );
        b(
            &mut r,
            "gal",
            vol(),
            dec("0.003785411784"),
            false,
            &["gallon", "gallons"],
        );
        let energy = || dims(&[("mass", 1), ("length", 2), ("time", -2)]);
        let power = || dims(&[("mass", 1), ("length", 2), ("time", -3)]);
        // Base mass is the gram, so 1 J = 1000 g·m²/s².
        b(
            &mut r,
            "J",
            energy(),
            int(1000),
            false,
            &["joule", "joules"],
        );
        b(&mut r, "kJ", energy(), dec("1e6"), false, &[]);
        b(&mut r, "kWh", energy(), dec("3.6e9"), false, &[]);
        b(&mut r, "W", power(), int(1000), false, &["watt", "watts"]);
        b(&mut r, "kW", power(), dec("1e6"), false, &[]);
        b(&mut r, "MW", power(), dec("1e9"), false, &[]);
        b(&mut r, "bp", Dims::new(), dec("0.0001"), false, &[]);
        for code in ISO_4217.split(' ') {
            let minor = if ZERO_DECIMAL.contains(code) {
                0
            } else if THREE_DECIMAL.contains(code) {
                3
            } else {
                2
            };
            r.defs.insert(
                code.into(),
                UnitDef {
                    dims: dims(&[(&format!("currency:{code}"), 1)]),
                    factor: int(1),
                    word: false,
                    currency: true,
                    minor,
                },
            );
            r.aliases.insert(code.into(), code.into());
        }
        r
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

    pub fn is_currency(&self, canon: &str) -> bool {
        self.defs.get(canon).map(|d| d.currency).unwrap_or(false)
    }

    /// `unit seat`, `unit dozen = 12`, `unit sprint = 2 weeks`.
    /// Errors are `(code, message)`.
    pub fn define(
        &mut self,
        name: &str,
        value: Option<(R, Unit)>,
    ) -> Result<(), (&'static str, String)> {
        if value.as_ref().is_some_and(|(v, _)| !v.is_positive()) {
            return Err(("domain", "a unit's size must be positive".into()));
        }
        if let Some((_, u)) = &value {
            if self.dims(u).values().any(|e| e.abs() > MAX_UNIT_EXP) {
                return Err(("limit", UNIT_EXP_ERROR.into()));
            }
        }
        let def = match value {
            None => UnitDef {
                dims: dims(&[(&format!("unit:{name}"), 1)]),
                factor: int(1),
                word: true,
                currency: false,
                minor: 0,
            },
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
                UnitDef {
                    dims: self.dims(&u),
                    factor,
                    word: true,
                    currency: false,
                    minor: 0,
                }
            }
        };
        if let Some(existing) = self.defs.get(name) {
            if existing.dims == def.dims && existing.factor == def.factor {
                return Ok(());
            }
            return Err((
                "duplicate-name",
                format!("unit `{name}` is already declared differently"),
            ));
        }
        self.defs.insert(name.into(), def);
        self.aliases.insert(name.into(), name.into());
        self.aliases
            .entry(format!("{name}s"))
            .or_insert_with(|| name.into());
        Ok(())
    }

    /// Errors are `(code, message)`.
    pub fn add_rate(&mut self, from: &str, n: R, to: &str) -> Result<(), (&'static str, String)> {
        if !n.is_positive() {
            return Err(("domain", RATE_ERROR.into()));
        }
        for (f, v, t) in &self.rates {
            if f == from && t == to {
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
        }
        self.rates.push((from.into(), n, to.into()));
        Ok(())
    }

    pub fn set_rate(&mut self, from: &str, n: R, to: &str) {
        self.rates
            .retain(|(f, _, t)| !((f == from && t == to) || (f == to && t == from)));
        self.rates.push((from.into(), n, to.into()));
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
    pub fn mul(&self, a: &Unit, b: &Unit, sign: i32) -> Result<(R, bool, Unit), NumError> {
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
        let (scale, exact) = self.ratio(&Unit(from), &Unit(to))?;
        Ok((scale, exact, Unit(out)))
    }

    pub fn currencies(&self, u: &Unit) -> Vec<(String, i32)> {
        u.0.iter()
            .filter(|(n, _)| self.is_currency(n))
            .cloned()
            .collect()
    }

    /// Conversion factor from one currency to another through declared rates.
    /// A direct rate wins; otherwise the shortest path is used, and paths of
    /// equal length must agree (`rate-conflict`). Path products are rounded
    /// like any inexact result, and one beyond 10^±10000 is a `limit` error.
    /// Returns the factor and whether it is exact. Errors are `(code, message)`.
    pub fn find_rate(
        &self,
        from: &str,
        to: &str,
    ) -> Result<Option<(R, bool)>, (&'static str, String)> {
        let mut edges: HashMap<&str, Vec<(&str, R)>> = HashMap::new();
        for (f, n, t) in &self.rates {
            edges.entry(f).or_default().push((t, n.clone()));
            edges.entry(t).or_default().push((f, crate::num::recip(n)));
        }
        if let Some(list) = edges.get(from) {
            if let Some((_, n)) = list.iter().find(|(t, _)| *t == to) {
                return Ok(Some((n.clone(), true)));
            }
        }
        type Factor = Result<(R, bool), crate::num::NumError>;
        let mut seen: HashMap<&str, (usize, Factor)> = HashMap::new();
        seen.insert(from, (0, Ok((R::one(), true))));
        let mut q = VecDeque::from([from]);
        while let Some(cur) = q.pop_front() {
            let (depth, f) = seen[cur].clone();
            for (next, n) in edges.get(cur).cloned().unwrap_or_default() {
                // Exact while the product stays within the 1,000-digit
                // bound; rounded (and inexact) past it.
                let nf = f.clone().and_then(|(f, exact)| {
                    let v = crate::num::mul(&f, &n, exact)?;
                    Ok(if exact && crate::num::too_big(&v) {
                        (crate::num::round_sig(&v, crate::num::SIG_DIGITS), false)
                    } else {
                        (v, exact)
                    })
                });
                match seen.get(next) {
                    None => {
                        seen.insert(next, (depth + 1, nf));
                        q.push_back(next);
                    }
                    Some((d, Ok((existing, _)))) if *d == depth + 1 && next == to => {
                        let Ok((nf, _)) = nf else { continue };
                        // |existing - nf| > 1e-9 · existing, without gcds.
                        let diff = crate::num::add(existing, &-nf, false).unwrap_or_default();
                        let tolerance = crate::num::mul(existing, &crate::num::pow10r(-9), false)
                            .unwrap_or_default();
                        if diff.abs() > tolerance {
                            return Err((
                                "rate-conflict",
                                format!(
                                    "conversion paths from {from} to {to} disagree; declare a direct rate"
                                ),
                            ));
                        }
                    }
                    _ => {}
                }
            }
        }
        match seen.remove(to) {
            None => Ok(None),
            Some((_, Ok(f))) => Ok(Some(f)),
            Some((_, Err(crate::num::NumError::OutOfRange { above: false }))) => {
                Err(("limit", "result is out of range (below 10^-10000)".into()))
            }
            Some((_, Err(_))) => Err(("limit", "result is out of range (beyond 10^10000)".into())),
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
            return format!("{}s", u.0[0].0);
        }
        self.display(u)
    }

    /// Unit names similar to `name`, for `unknown-unit` hints.
    pub fn suggest(&self, name: &str) -> Vec<String> {
        let mut c: Vec<(usize, &String)> = self
            .aliases
            .keys()
            .map(|k| {
                (
                    crate::util::levenshtein(&k.to_lowercase(), &name.to_lowercase()),
                    k,
                )
            })
            .filter(|(d, _)| *d <= 2)
            .collect();
        c.sort();
        c.into_iter().take(3).map(|(_, k)| k.clone()).collect()
    }
}
