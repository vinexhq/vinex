//! Exact rational helpers: parsing, rounding and decimal formatting.

use num_bigint::BigInt;
use num_integer::Integer;
use num_rational::BigRational;
use num_traits::{One, Signed, ToPrimitive, Zero};

pub type R = BigRational;

/// Values whose numerator or denominator grow past this many bits
/// (~1,000 decimal digits) are rounded to 34 significant digits (§8.1).
const MAX_BITS: u64 = 3322;
pub const SIG_DIGITS: i64 = 34;

pub fn int(n: i64) -> R {
    R::from_integer(BigInt::from(n))
}

/// 10^n, cached: small powers all, large ones a few dozen at a time
/// (cleared when full), since values near the range bounds need the same
/// ~10,000-digit powers repeatedly.
pub fn pow10(n: u32) -> BigInt {
    use std::cell::RefCell;
    use std::collections::HashMap;
    thread_local! {
        static SMALL: RefCell<Vec<BigInt>> = RefCell::new(vec![BigInt::one()]);
        static CACHE: RefCell<HashMap<u32, BigInt>> = RefCell::new(HashMap::new());
    }
    // Every power up to 10^1200 (working digits of powers): ~300 KB.
    if n <= 1200 {
        return SMALL.with(|c| {
            let mut c = c.borrow_mut();
            while c.len() <= n as usize {
                let next = c.last().unwrap() * 10u32;
                c.push(next);
            }
            c[n as usize].clone()
        });
    }
    CACHE.with(|c| {
        if let Some(v) = c.borrow().get(&n) {
            return v.clone();
        }
        let v = num_traits::pow(BigInt::from(10u32), n as usize);
        let mut c = c.borrow_mut();
        if c.len() >= 64 {
            c.clear();
        }
        c.insert(n, v.clone());
        v
    })
}

pub fn pow10r(e: i64) -> R {
    if e >= 0 {
        R::from_integer(pow10(e as u32))
    } else {
        R::new(BigInt::one(), pow10((-e) as u32))
    }
}

/// Largest decimal exponent of a non-zero number: magnitudes stay within
/// 10^-MAX_EXP10 … 10^MAX_EXP10 (§4.4).
pub const MAX_EXP10: i64 = 10_000;
/// Most digits a number literal may have, exponent digits not counted (§4.4).
pub const MAX_LITERAL_DIGITS: usize = 1_000;

/// Why a number literal can't be read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NumError {
    /// Not a number literal at all.
    Invalid,
    /// More than `MAX_LITERAL_DIGITS` digits before the exponent.
    TooManyDigits,
    /// Magnitude beyond 10^10000 (`above`) or below 10^-10000.
    OutOfRange { above: bool },
}

impl NumError {
    /// The `limit` message for a range or digit error.
    pub fn message(self) -> &'static str {
        match self {
            NumError::Invalid => "invalid number",
            NumError::TooManyDigits => "number has more than 1,000 digits",
            NumError::OutOfRange { above: true } => "number is out of range (beyond 10^10000)",
            NumError::OutOfRange { above: false } => "number is out of range (below 10^-10000)",
        }
    }
}

/// A number literal's digits, `n × 10^k` with `n ≥ 0`, read but not yet built.
pub struct Decimal {
    n: BigInt,
    k: i64,
    /// Decimal exponent of the leading non-zero digit (saturating); unused when `n = 0`.
    lead: i64,
}

/// Reads `1_000.5`, `1.5e6`, `.5`, `1,204` (commas are stripped by callers that
/// allow them) without building the value: only the digit limit is checked.
pub fn parse_decimal_parts(s: &str) -> Result<Decimal, NumError> {
    // `_` only between two digits (§4.4): `1_`, `1__2`, `1_.5` are invalid.
    let b = s.as_bytes();
    let digit = |i: Option<usize>| i.and_then(|i| b.get(i)).is_some_and(u8::is_ascii_digit);
    if b.iter()
        .enumerate()
        .any(|(i, &c)| c == b'_' && !(digit(i.checked_sub(1)) && digit(Some(i + 1))))
    {
        return Err(NumError::Invalid);
    }
    let s: String = s.chars().filter(|c| *c != '_' && *c != ',').collect();
    let (mant, exp) = match s.find(['e', 'E']) {
        Some(i) => (&s[..i], parse_exponent(&s[i + 1..])?),
        None => (&s[..], 0),
    };
    let (ip, fp) = match mant.find('.') {
        Some(i) => (&mant[..i], &mant[i + 1..]),
        None => (mant, ""),
    };
    if ip.is_empty() && fp.is_empty() {
        return Err(NumError::Invalid);
    }
    if !ip.chars().chain(fp.chars()).all(|c| c.is_ascii_digit()) {
        return Err(NumError::Invalid);
    }
    if ip.len() + fp.len() > MAX_LITERAL_DIGITS {
        return Err(NumError::TooManyDigits);
    }
    let digits = format!("{ip}{fp}");
    let significant = digits.trim_start_matches('0').len() as i64;
    let n: BigInt = digits.parse().map_err(|_| NumError::Invalid)?;
    let k = exp.saturating_sub(fp.len() as i64);
    Ok(Decimal {
        n,
        k,
        lead: k.saturating_add(significant - 1),
    })
}

impl Decimal {
    /// Builds `n × 10^(k + shift) × factor` (`%` is a shift of -2, a
    /// dimensionless unit a small factor). Only the final value has to be within
    /// 10^-10000 … 10^10000; a value far outside is refused before it is built,
    /// and nothing is reduced with a gcd over the whole value.
    pub fn build(&self, shift: i64, factor: &R) -> Result<R, NumError> {
        if self.n.is_zero() || factor.is_zero() {
            return Ok(R::zero());
        }
        // The value is in [10^lo, 10^(lo + 2)).
        let lo = self
            .lead
            .saturating_add(shift)
            .saturating_add(if factor.is_one() {
                0
            } else {
                floor_log10(factor)
            });
        if lo > MAX_EXP10 {
            return Err(NumError::OutOfRange { above: true });
        }
        if lo.saturating_add(2) <= -MAX_EXP10 {
            return Err(NumError::OutOfRange { above: false });
        }
        let v = scale10(self.n.clone(), self.k.saturating_add(shift));
        let v = if factor.is_one() {
            v
        } else {
            mul_reduced(&v, factor)
        };
        check_range(&v)?;
        Ok(v)
    }
}

/// Parses a number literal (see `parse_decimal_parts`) into an exact value.
pub fn parse_decimal(s: &str) -> Result<R, NumError> {
    parse_decimal_parts(s)?.build(0, &R::one())
}

/// `x × y` for reduced fractions, cancelling across (`gcd(a, d)`, `gcd(b, c)`)
/// with a first Euclid step, so multiplying a huge value by a small factor
/// costs a division, not a binary gcd over the huge value.
pub fn mul_reduced(x: &R, y: &R) -> R {
    let g1 = gcd_by_remainder(x.numer(), y.denom());
    let g2 = gcd_by_remainder(x.denom(), y.numer());
    let n = (x.numer() / &g1) * (y.numer() / &g2);
    let d = (x.denom() / &g2) * (y.denom() / &g1);
    R::new_raw(n, d)
}

/// x × y (§8.1). Exact (reduced, possibly past the 1,000-digit bound for
/// the caller to round) when `exact` or when the parts stay small; otherwise
/// the unreduced product rounded to 34 significant digits, so no gcd runs
/// over large inexact values. Results beyond 10^±10000 are errors.
pub fn mul(x: &R, y: &R, exact: bool) -> Result<R, NumError> {
    if x.is_zero() || y.is_zero() {
        return Ok(R::zero());
    }
    // |x·y| is within a factor of 4 of 2^log2: refuse far-out products
    // before building them.
    let log2 = x.numer().bits() as i64 + y.numer().bits() as i64
        - x.denom().bits() as i64
        - y.denom().bits() as i64;
    if log2.abs() > 33_230 {
        return Err(NumError::OutOfRange { above: log2 > 0 });
    }
    let small = x.numer().bits() + y.numer().bits() <= MAX_BITS
        && x.denom().bits() + y.denom().bits() <= MAX_BITS;
    if exact || small {
        let v = mul_reduced(x, y);
        check_range(&v)?;
        return Ok(v);
    }
    rounded(x.numer() * y.numer(), x.denom() * y.denom())
}

/// x + y, on the same terms as `mul`.
pub fn add(x: &R, y: &R, exact: bool) -> Result<R, NumError> {
    let (xn, xd, yn, yd) = (x.numer(), x.denom(), y.numer(), y.denom());
    let small = (xn.bits() + yd.bits()).max(yn.bits() + xd.bits()) < MAX_BITS
        && xd.bits() + yd.bits() <= MAX_BITS;
    if exact || small {
        let v = add_reduced(x, y);
        check_range(&v)?;
        return Ok(v);
    }
    rounded(xn * yd + yn * xd, xd * yd)
}

/// n / d (d > 0, not necessarily reduced) range-checked, then rounded to 34
/// significant digits.
fn rounded(n: BigInt, d: BigInt) -> Result<R, NumError> {
    if n.is_zero() {
        return Ok(R::zero());
    }
    let raw = R::new_raw(n, d);
    check_range(&raw)?;
    Ok(round_sig(&raw, SIG_DIGITS))
}

/// 1 / x for x ≠ 0, without a gcd (the parts are already coprime).
pub fn recip(x: &R) -> R {
    if x.numer().is_negative() {
        R::new_raw(-x.denom(), -x.numer())
    } else {
        R::new_raw(x.denom().clone(), x.numer().clone())
    }
}

/// x + y for reduced fractions, with gcds by remainder (Knuth 4.5.1).
fn add_reduced(x: &R, y: &R) -> R {
    let g = gcd_by_remainder(x.denom(), y.denom());
    let n = x.numer() * (y.denom() / &g) + y.numer() * (x.denom() / &g);
    if n.is_zero() {
        return R::zero();
    }
    let d = (x.denom() / &g) * y.denom();
    let g2 = gcd_by_remainder(&n, &g);
    R::new_raw(n / &g2, d / g2)
}

/// gcd(a, b) ≥ 0, starting by reducing the larger modulo the smaller.
fn gcd_by_remainder(a: &BigInt, b: &BigInt) -> BigInt {
    let (big, small) = if a.bits() >= b.bits() { (a, b) } else { (b, a) };
    let (mut a, mut b) = (big.abs(), small.abs());
    // Euclid by remainder while the numbers are large: values shaped like
    // literals (n × 10^k) finish in a few steps; then Stein's algorithm.
    while b.bits() > 4096 {
        let r = &a % &b;
        a = b;
        b = r;
    }
    if b.is_zero() {
        return a;
    }
    b.gcd(&(a % &b))
}

/// `n × 10^k` for `n > 0`, built without a gcd over the whole value: only the
/// 2s and 5s `n` shares with `10^-k` are cancelled, so the fraction is already
/// reduced and the cost is bounded by `n`'s digits, not by `k`.
fn scale10(n: BigInt, k: i64) -> R {
    if k >= 0 {
        return R::from_integer(n * pow10(k as u32));
    }
    if n.is_zero() {
        return R::zero();
    }
    let k = k.unsigned_abs();
    // Cancel the 2s (a shift) and the 5s (a few small divisions: n has
    // few digits wherever this is hot) that n shares with 10^k.
    let twos = n.trailing_zeros().unwrap_or(0).min(k);
    let mut n = n >> twos;
    let five = BigInt::from(5u32);
    let mut fives = 0;
    while fives < k && (&n % &five).is_zero() {
        n /= &five;
        fives += 1;
    }
    let d = (pow10(k as u32) >> twos) / num_traits::pow(five, fives as usize);
    R::new_raw(n, d)
}

/// Checks that a non-zero value's magnitude is within 10^-10000 … 10^10000.
/// Bit lengths decide quickly; only values near a bound are compared exactly.
pub fn check_range(r: &R) -> Result<(), NumError> {
    if r.is_zero() {
        return Ok(());
    }
    // |r| is within a factor of 2 of 2^(bits(n) - bits(d)).
    let log2 = r.numer().bits() as i64 - r.denom().bits() as i64;
    // log2(10^10000) ≈ 33219.28
    if log2.abs() < 33_218 {
        return Ok(());
    }
    let (n, d) = (r.numer().abs(), r.denom().clone());
    static BOUND: std::sync::OnceLock<BigInt> = std::sync::OnceLock::new();
    let bound = BOUND.get_or_init(|| pow10(MAX_EXP10 as u32));
    // Only one bound is near; compare against it alone.
    if log2 > 0 && n > &d * bound {
        Err(NumError::OutOfRange { above: true })
    } else if log2 < 0 && &n * bound < d {
        Err(NumError::OutOfRange { above: false })
    } else {
        Ok(())
    }
}

/// An exponent like `+12` or `-9223372036854775808`; beyond `i64` it
/// saturates (such literals are out of range unless the mantissa is zero).
fn parse_exponent(s: &str) -> Result<i64, NumError> {
    let (neg, digits) = match s.as_bytes().first() {
        Some(b'-') => (true, &s[1..]),
        Some(b'+') => (false, &s[1..]),
        _ => (false, s),
    };
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return Err(NumError::Invalid);
    }
    let mut e: i64 = 0;
    for b in digits.bytes() {
        let d = i64::from(b - b'0');
        e = e
            .saturating_mul(10)
            .saturating_add(if neg { -d } else { d });
    }
    Ok(e)
}

/// Why `x^n` has no value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PowError {
    /// Zero raised to a negative power.
    DivZero,
    /// The magnitude is beyond 10^10000 (`above`) or below 10^-10000.
    OutOfRange { above: bool },
}

/// log2|n| for n != 0, to f64 precision.
fn log2_int(n: &BigInt) -> f64 {
    let b = n.bits();
    let top = if b <= 64 {
        n.magnitude().to_u64().unwrap_or(u64::MAX)
    } else {
        (n.magnitude() >> (b - 64)).to_u64().unwrap_or(u64::MAX)
    };
    (top as f64).log2() + b.saturating_sub(64) as f64
}

/// log10|r| for r != 0, from bit lengths (absolute error ~1e-15 × bits).
pub fn log10_abs(r: &R) -> f64 {
    (log2_int(r.numer()) - log2_int(r.denom())) * std::f64::consts::LOG10_2
}

/// The sign and log10 of |log10 |x^n||, for |x| ∉ {0, 1} and n ≠ 0: an
/// estimate of the result's decimal exponent that can't overflow.
fn pow_log10(ax: &R, n: &BigInt) -> (bool, f64) {
    let lx = log10_abs(ax);
    let (small, lg) = if lx.abs() > 1e-3 {
        (lx < 0.0, lx.abs().log10())
    } else {
        // Near 1, log10 x = ln(1 + t) / ln 10 with t = x - 1, computed
        // without the cancellation of the bit-length estimate.
        let t = R::new_raw(ax.numer() - ax.denom(), ax.denom().clone());
        let lt = log10_abs(&t);
        let lg = if lt < -10.0 {
            lt - std::f64::consts::LN_10.log10()
        } else {
            (to_f64(&t).ln_1p() / std::f64::consts::LN_10).abs().log10()
        };
        (t.is_negative(), lg)
    };
    (
        small != n.is_negative(),
        log2_int(n) * std::f64::consts::LOG10_2 + lg,
    )
}

/// `x^n` for an integer `n` of any size (§8.1). Exact while the result's
/// parts stay within 1,000 digits; otherwise computed by repeated squaring
/// with 34 + ⌈log10 n⌉ + 10 working digits and rounded to 34 significant
/// digits. A result beyond 10^±10000 is refused before it is built.
/// Returns the value and whether it is exact.
pub fn pow_int(x: &R, n: &BigInt) -> Result<(R, bool), PowError> {
    if n.is_zero() {
        return Ok((R::one(), true));
    }
    if x.is_zero() {
        return if n.is_negative() {
            Err(PowError::DivZero)
        } else {
            Ok((R::zero(), true))
        };
    }
    let negative = x.is_negative() && n.is_odd();
    let ax = x.abs();
    let sign = |v: R| if negative { -v } else { v };
    if ax.is_one() {
        return Ok((sign(R::one()), true));
    }
    let (below, lg) = pow_log10(&ax, n);
    // |log10 result| > 10002: out of range whatever the estimate's error.
    if lg > 10_002f64.log10() {
        return Err(PowError::OutOfRange { above: !below });
    }
    let un = n.magnitude();
    if let Some(k) = un.to_u64() {
        let fits = |b: &BigInt| (b.bits() - 1).saturating_mul(k) < MAX_BITS;
        if fits(ax.numer()) && fits(ax.denom()) {
            let k = k as usize;
            let (pn, pd) = (
                num_traits::pow(ax.numer().clone(), k),
                num_traits::pow(ax.denom().clone(), k),
            );
            let v = if n.is_negative() {
                R::new_raw(pd, pn)
            } else {
                R::new_raw(pn, pd)
            };
            check_range(&v).map_err(range_to_pow)?;
            // Past the bound it would be rounded anyway: round it now, so
            // callers (finance) don't compute with 1,000-digit values.
            if too_big(&v) {
                return Ok((sign(round_sig(&v, SIG_DIGITS)), false));
            }
            return Ok((sign(v), true));
        }
    }
    // Working digits: enough that the error amplified by n stays below
    // the 34th digit. Capped: a base this close to 1 can't be a vinex value.
    let p = (SIG_DIGITS as u64 + (log2_int(n) * std::f64::consts::LOG10_2).ceil() as u64 + 10)
        .min(1_100) as u32;
    let base = Dec::of(&ax, p);
    let mut acc = Dec::one();
    for i in (0..un.bits()).rev() {
        acc = acc.mul(&acc, p);
        if un.bit(i) {
            acc = acc.mul(&base, p);
        }
    }
    if n.is_negative() {
        acc = acc.recip(p);
    }
    let v = acc.round(SIG_DIGITS as u32).to_r()?;
    Ok((sign(v), false))
}

/// Π fᵢ^eᵢ for positive fᵢ (unit and rate factors). The magnitude is
/// estimated from bit lengths first: beyond 10^±10000 it is an error and
/// nothing is built. While the terms are small (Σ |eᵢ·log10 fᵢ| ≤ 20000)
/// the product is exact; otherwise it is computed with 50 working digits
/// and rounded to 34 (inexact), so cancelling huge terms never build huge
/// integers. Returns the value and whether it is exact.
pub fn pow_product(terms: &[(&R, i64)]) -> Result<(R, bool), NumError> {
    let logs: Vec<f64> = terms
        .iter()
        .map(|(f, e)| {
            if *e == 0 {
                0.0
            } else {
                *e as f64 * log10_abs(f)
            }
        })
        .collect();
    let total: f64 = logs.iter().sum();
    if total.abs() > MAX_EXP10 as f64 + 2.0 {
        return Err(NumError::OutOfRange { above: total > 0.0 });
    }
    if logs.iter().map(|l| l.abs()).sum::<f64>() <= 2.0 * MAX_EXP10 as f64 {
        let mut v = R::one();
        for (f, e) in terms {
            let k = e.unsigned_abs() as usize;
            let (n, d) = (
                num_traits::pow(f.numer().clone(), k),
                num_traits::pow(f.denom().clone(), k),
            );
            let term = if *e < 0 {
                R::new_raw(d, n)
            } else {
                R::new_raw(n, d)
            };
            v = mul_reduced(&v, &term);
        }
        check_range(&v)?;
        return Ok((v, true));
    }
    const P: u32 = 50;
    let mut acc = Dec::one();
    for (f, e) in terms {
        let mut t = Dec::one();
        let base = Dec::of(f, P);
        let k = e.unsigned_abs();
        for i in (0..u64::BITS - k.leading_zeros()).rev() {
            t = t.mul(&t, P);
            if k >> i & 1 == 1 {
                t = t.mul(&base, P);
            }
        }
        acc = acc.mul(&if *e < 0 { t.recip(P) } else { t }, P);
    }
    let v = acc.round(SIG_DIGITS as u32).to_r().map_err(|e| match e {
        PowError::OutOfRange { above } => NumError::OutOfRange { above },
        PowError::DivZero => NumError::Invalid,
    })?;
    Ok((v, false))
}

fn range_to_pow(e: NumError) -> PowError {
    match e {
        NumError::OutOfRange { above } => PowError::OutOfRange { above },
        _ => PowError::OutOfRange { above: true },
    }
}

/// Σ vᵢ / base^i, i = 1…n: Excel's `NPV` of `values` (each with whether it
/// is exact) for `base` = 1 + rate ≠ 0 (§8.1). By Horner's rule from the
/// last value: each step adds a value and divides by `base`, so a long series
/// costs a few small operations per value, never a power per value (one
/// `pow_int(base, n)` decides whether the exact path can fit). Computed
/// exactly while `base^n` and the sum stay within the 1,000-digit bound,
/// whatever the values' exactness (the result is exact when every value
/// is, else rounded to 34 digits); otherwise carried with
/// 34 + ⌈log10 n⌉ + 10 digits and rounded to 34, so the error is below
/// 10^-30 of the largest partial sum (not of the result, which
/// cancellation can make much smaller). Terms too small to count are never
/// built: a long series at a positive rate is never out of range for its
/// tiny tail.
pub fn discounted_sum(values: &[(R, bool)], base: &R) -> Result<(R, bool), NumError> {
    let inv = recip(base);
    let n = BigInt::from(values.len());
    if matches!(pow_int(base, &n), Ok((_, true))) {
        let mut s = R::zero();
        let mut fits = true;
        for (v, _) in values.iter().rev() {
            s = mul(&add(&s, v, true)?, &inv, true)?;
            if too_big(&s) {
                fits = false;
                break;
            }
        }
        if fits {
            return Ok(if values.iter().all(|(_, e)| *e) {
                (s, true)
            } else {
                (round_sig(&s, SIG_DIGITS), false)
            });
        }
    }
    let p = (SIG_DIGITS as u64 + (log2_int(&n) * std::f64::consts::LOG10_2).ceil() as u64 + 10)
        .min(1_100) as u32;
    let inv = SDec::of(&inv, p);
    let mut s = SDec::zero();
    for (v, _) in values.iter().rev() {
        s = s.add(&SDec::of(v, p), p).mul(&inv, p);
    }
    let v = s.to_r().map_err(|e| match e {
        PowError::OutOfRange { above } => NumError::OutOfRange { above },
        PowError::DivZero => NumError::OutOfRange { above: true },
    })?;
    Ok((round_sig(&v, SIG_DIGITS), false))
}

/// A signed decimal `m × 10^k` for the working digits of
/// [`discounted_sum`].
struct SDec {
    m: BigInt,
    k: i64,
}

impl SDec {
    fn zero() -> SDec {
        SDec {
            m: BigInt::zero(),
            k: 0,
        }
    }

    /// `r` to `p` significant digits.
    fn of(r: &R, p: u32) -> SDec {
        if r.is_zero() {
            return SDec::zero();
        }
        if r.denom().is_one() && digits_at_most(r.numer(), p as u64) {
            return SDec {
                m: r.numer().clone(),
                k: 0,
            };
        }
        let (m, k) = sig_digits(r, p);
        SDec { m, k }
    }

    /// Rounded half to even to `p` digits.
    fn round(self, p: u32) -> SDec {
        let negative = self.m.is_negative();
        let d = Dec {
            m: self.m.abs(),
            k: self.k,
        }
        .round(p);
        SDec {
            m: if negative { -d.m } else { d.m },
            k: d.k,
        }
    }

    /// Exponent of the leading digit.
    fn lead(&self) -> i64 {
        self.k + decimal_digits(&self.m) as i64 - 1
    }

    /// `self + o`; `o` is dropped when it doesn't reach the `p`th digit.
    fn add(self, o: &SDec, p: u32) -> SDec {
        if o.m.is_zero() {
            return self;
        }
        if self.m.is_zero() {
            return SDec {
                m: o.m.clone(),
                k: o.k,
            };
        }
        // A term more than p + 2 digits below the other doesn't reach
        // its rounding digit.
        let (la, lb) = (self.lead(), o.lead());
        if la - lb > p as i64 + 2 {
            return self;
        }
        if lb - la > p as i64 + 2 {
            return SDec {
                m: o.m.clone(),
                k: o.k,
            };
        }
        // Not rounded: the product that follows rounds once.
        let k = self.k.min(o.k);
        let m = self.m * pow10((self.k - k) as u32) + &o.m * pow10((o.k - k) as u32);
        SDec { m, k }
    }

    fn mul(self, o: &SDec, p: u32) -> SDec {
        SDec {
            m: self.m * &o.m,
            k: self.k + o.k,
        }
        .round(p)
    }

    /// The value, refused (before it is built) when beyond 10^±10000.
    fn to_r(&self) -> Result<R, PowError> {
        if self.m.is_zero() {
            return Ok(R::zero());
        }
        let v = Dec {
            m: self.m.abs(),
            k: self.k,
        }
        .to_r()?;
        Ok(if self.m.is_negative() { -v } else { v })
    }
}

/// A positive decimal `m × 10^k` for inexact work.
#[derive(Clone, Debug)]
struct Dec {
    m: BigInt,
    k: i64,
}

impl Dec {
    fn one() -> Dec {
        Dec {
            m: BigInt::one(),
            k: 0,
        }
    }

    /// |r| rounded to `p` significant digits.
    fn of(r: &R, p: u32) -> Dec {
        let (m, k) = sig_digits(r, p);
        Dec { m: m.abs(), k }
    }

    /// Rounds the mantissa half to even to at most `p` digits.
    fn round(self, p: u32) -> Dec {
        let digits = decimal_digits(&self.m);
        if digits <= p as u64 {
            return self;
        }
        let drop = digits - p as u64;
        let unit = pow10(drop as u32);
        let (mut q, r) = self.m.div_rem(&unit);
        if half_even_up(&q, &(r * 2), &unit) {
            q += 1;
        }
        Dec {
            m: q,
            k: self.k + drop as i64,
        }
    }

    fn mul(&self, o: &Dec, p: u32) -> Dec {
        Dec {
            m: &self.m * &o.m,
            k: self.k + o.k,
        }
        .round(p)
    }

    /// 1 / self to `p` digits.
    fn recip(&self, p: u32) -> Dec {
        let shift = decimal_digits(&self.m) + p as u64 + 1;
        Dec {
            m: pow10(shift as u32) / &self.m,
            k: -self.k - shift as i64,
        }
        .round(p)
    }

    /// The value, refused (before it is built) when beyond 10^±10000.
    fn to_r(&self) -> Result<R, PowError> {
        let lead = self.k + decimal_digits(&self.m) as i64 - 1;
        if lead > MAX_EXP10 {
            return Err(PowError::OutOfRange { above: true });
        }
        if lead < -MAX_EXP10 - 1 {
            return Err(PowError::OutOfRange { above: false });
        }
        let v = scale10(self.m.clone(), self.k);
        check_range(&v).map_err(range_to_pow)?;
        Ok(v)
    }
}

/// Number of decimal digits of |n| (1 for zero).
fn decimal_digits(n: &BigInt) -> u64 {
    if n.is_zero() {
        return 1;
    }
    // bits·log10(2) is within one of the digit count; settle it exactly.
    let est = ((n.bits() - 1) as f64 * std::f64::consts::LOG10_2).floor() as u64 + 1;
    if n.magnitude() >= pow10(est as u32).magnitude() {
        est + 1
    } else {
        est
    }
}

/// Whether `|n|` has at most `max` decimal digits, without counting the
/// digits of a much larger number.
pub fn digits_at_most(n: &BigInt, max: u64) -> bool {
    // 2^bits > |n| ≥ 2^(bits-1): fewer than ~0.302·bits + 1 digits.
    let bits = n.bits();
    if (bits as f64) * std::f64::consts::LOG10_2 < max as f64 {
        return true;
    }
    if ((bits - 1) as f64) * std::f64::consts::LOG10_2 > max as f64 + 1.0 {
        return false;
    }
    decimal_digits(n) <= max
}

/// Whether a quotient `q` with remainder `twice / 2` of `d` rounds up,
/// half to even (IEEE 754 decimal128's default, §8.1).
fn half_even_up(q: &BigInt, twice: &BigInt, d: &BigInt) -> bool {
    twice > d || (twice == d && q.is_odd())
}

/// r ≠ 0 rounded half to even to `p` significant digits, as
/// `(m, k)` with r ≈ m × 10^k and 10^(p-1) ≤ |m| < 10^p. Integer
/// arithmetic only: no gcd over the value.
fn sig_digits(r: &R, p: u32) -> (BigInt, i64) {
    let e = floor_log10(r);
    let shift = p as i64 - 1 - e;
    let (n, d) = (r.numer().abs(), r.denom().clone());
    let (n, d) = if shift >= 0 {
        (n * pow10(shift as u32), d)
    } else {
        (n, d * pow10((-shift) as u32))
    };
    let (mut q, rem) = n.div_rem(&d);
    if half_even_up(&q, &(rem * 2), &d) {
        q += 1;
    }
    let mut k = -shift;
    if q == pow10(p) {
        q = pow10(p - 1);
        k += 1;
    }
    (if r.is_negative() { -q } else { q }, k)
}

/// Rounds to `dp` decimal places (negative `dp` rounds to tens, hundreds…).
pub fn round_dp(r: &R, dp: i64) -> R {
    round_dp_mode(r, dp, RoundMode::HalfAway)
}

/// Rounds to `dp` decimal places with integer division (no gcd over the
/// value). `|dp|` must be within the range's digits (callers bound it).
pub fn round_dp_mode(r: &R, dp: i64, mode: RoundMode) -> R {
    let scale = pow10(dp.unsigned_abs() as u32);
    let (num, den) = if dp >= 0 {
        (r.numer() * &scale, r.denom().clone())
    } else {
        (r.numer().clone(), r.denom() * &scale)
    };
    // Truncated toward zero; `rem` has the sign of `num`.
    let (q, rem) = num.div_rem(&den);
    let away = if num.is_negative() { -1 } else { 1 };
    let twice = rem.abs() * 2;
    let bump = match mode {
        RoundMode::Down => false,
        RoundMode::Up => !rem.is_zero(),
        RoundMode::HalfAway => twice >= den,
        RoundMode::HalfEven => twice > den || (twice == den && q.is_odd()),
    };
    let q = if bump { q + away } else { q };
    if dp >= 0 {
        scale10(q, -dp)
    } else {
        R::from_integer(q * scale)
    }
}

/// Decimal places of `r`'s exact expansion, or `None` when it doesn't end
/// (the denominator has a prime factor other than 2 and 5).
pub fn decimal_places(r: &R) -> Option<u64> {
    let d = r.denom();
    let twos = d.trailing_zeros().unwrap_or(0);
    let rest = d >> twos;
    if rest.is_one() {
        return Some(twos);
    }
    if !(&rest % 5u32).is_zero() {
        return None;
    }
    // rest = 5^j has j·log2(5) < bits ≤ j·log2(5) + 1.
    let j = ((rest.bits() - 1) as f64 / 5f64.log2()).floor() as u64;
    (j.saturating_sub(1)..=j + 1)
        .find(|&j| num_traits::pow(BigInt::from(5u32), j as usize) == rest)
        .map(|fives| twos.max(fives))
}

/// `ROUND`-family rounding to `n` decimal places, for any `n` (§8.1):
/// `n` at or past the value's exact decimals leaves it unchanged; a value
/// without a finite expansion and `n > 1000` is rounded to 34 significant
/// digits (inexact); `n < -10000` gives 0 (`ROUNDUP` of a non-zero value is
/// out of range). Returns the value and whether it stays exact.
pub fn round_digits(r: &R, n: i64, mode: RoundMode) -> Result<(R, bool), NumError> {
    if r.is_zero() {
        return Ok((R::zero(), true));
    }
    let places = decimal_places(r);
    match places {
        Some(dp) if n >= 0 && n as u64 >= dp => return Ok((r.clone(), true)),
        None if n > MAX_LITERAL_DIGITS as i64 => return Ok((round_sig(r, SIG_DIGITS), false)),
        _ => {}
    }
    if n < -MAX_EXP10 {
        return match mode {
            RoundMode::Up => Err(NumError::OutOfRange { above: true }),
            _ => Ok((R::zero(), true)),
        };
    }
    Ok((round_dp_mode(r, n, mode), true))
}

#[derive(Clone, Copy)]
pub enum RoundMode {
    HalfAway,
    Up,
    Down,
    HalfEven,
}

/// floor(log10(|r|)) for r != 0, from bit lengths, settled exactly with
/// integer comparisons.
pub fn floor_log10(r: &R) -> i64 {
    let (n, d) = (r.numer().abs(), r.denom().clone());
    // n/d ≥ 10^e
    let at_least = |e: i64| {
        if e >= 0 {
            n >= &d * pow10(e as u32)
        } else {
            &n * pow10((-e) as u32) >= d
        }
    };
    let est = log10_abs(r);
    // The estimate is far more accurate than this margin; only values next
    // to a power of ten need the exact comparison.
    if (est - est.round()).abs() > 1e-6 {
        return est.floor() as i64;
    }
    let mut e = est.floor() as i64;
    loop {
        if !at_least(e) {
            e -= 1;
        } else if at_least(e + 1) {
            e += 1;
        } else {
            return e;
        }
    }
}

pub fn round_sig(r: &R, sig: i64) -> R {
    if r.is_zero() {
        return r.clone();
    }
    let (m, k) = sig_digits(r, sig as u32);
    scale10(m, k)
}

/// True when the value is too large to keep exact (§8.1).
pub fn too_big(r: &R) -> bool {
    r.numer().bits() > MAX_BITS || r.denom().bits() > MAX_BITS
}

pub fn from_f64(f: f64) -> Option<R> {
    if !f.is_finite() {
        return None;
    }
    R::from_float(f).map(|r| round_sig(&r, 16))
}

pub fn to_f64(r: &R) -> f64 {
    r.to_f64().unwrap_or(f64::NAN)
}

/// round(|r| × 10^dp), half away from zero, by one integer division (no
/// gcd, so `r` may be unreduced).
pub fn round_scaled(r: &R, dp: u32) -> BigInt {
    let (mut q, rem) = (r.numer().abs() * pow10(dp)).div_rem(r.denom());
    if rem * 2 >= *r.denom() {
        q += 1;
    }
    q
}

/// Fixed-point digits: (negative, integer part, fractional part).
pub fn fixed_parts(r: &R, dp: u32) -> (bool, String, String) {
    let q = round_scaled(r, dp);
    let neg = r.is_negative() && !q.is_zero();
    let mut s = q.to_string();
    if s.len() <= dp as usize {
        s = format!("{}{}", "0".repeat(dp as usize + 1 - s.len()), s);
    }
    let (ip, fp) = s.split_at(s.len() - dp as usize);
    (neg, ip.to_string(), fp.to_string())
}

pub fn group_thousands(ip: &str) -> String {
    let bytes: Vec<char> = ip.chars().collect();
    let mut out = String::new();
    for (i, c) in bytes.iter().enumerate() {
        if i > 0 && (bytes.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(*c);
    }
    out
}

/// The canonical decimal string of JSON `value` (§14.3): at most 34
/// significant digits, no trailing fractional zeros, no `-0`, no grouping;
/// plain for decimal exponents −6 to 33, otherwise scientific with a
/// mantissa in [1, 10) (`1e-7`, `1.5e60`).
pub fn to_decimal_string(r: &R) -> String {
    if r.is_zero() {
        return "0".into();
    }
    // r ≈ q × 10^k, q with SIG_DIGITS digits.
    let (q, k) = sig_digits(r, SIG_DIGITS as u32);
    let all = q.magnitude().to_string();
    let e = k + all.len() as i64 - 1;
    let digits = all.trim_end_matches('0');
    let mut s = String::new();
    if q.is_negative() {
        s.push('-');
    }
    match e {
        0..=33 => {
            let int_len = e as usize + 1;
            if digits.len() <= int_len {
                s.push_str(digits);
                s.push_str(&"0".repeat(int_len - digits.len()));
            } else {
                s.push_str(&digits[..int_len]);
                s.push('.');
                s.push_str(&digits[int_len..]);
            }
        }
        -6..=-1 => {
            s.push_str("0.");
            s.push_str(&"0".repeat((-e - 1) as usize));
            s.push_str(digits);
        }
        _ => {
            s.push_str(&digits[..1]);
            if digits.len() > 1 {
                s.push('.');
                s.push_str(&digits[1..]);
            }
            s.push_str(&format!("e{e}"));
        }
    }
    s
}

/// `r` ≠ 0 in scientific form with up to `p` significant digits, rounded
/// half away from zero, trailing zeros trimmed, no grouping: `1e30`,
/// `1.60694e60`, `-2.5e-8` (§11.2). Integer arithmetic on `r`'s own size:
/// never all the digits of a value near 10^±10000.
pub fn scientific(r: &R, p: u32) -> String {
    let (q, e) = sig_half_away(r, p);
    let all = q.to_string();
    let digits = all.trim_end_matches('0');
    let mut s = String::new();
    if r.is_negative() {
        s.push('-');
    }
    s.push_str(&digits[..1]);
    if digits.len() > 1 {
        s.push('.');
        s.push_str(&digits[1..]);
    }
    s.push_str(&format!("e{e}"));
    s
}

/// |r| ≠ 0 rounded half away from zero to `p` significant digits: those
/// digits, and the decimal exponent of the first.
fn sig_half_away(r: &R, p: u32) -> (BigInt, i64) {
    let mut e = floor_log10(r);
    let shift = p as i64 - 1 - e;
    let (n, d) = (r.numer().abs(), r.denom().clone());
    let (n, d) = if shift >= 0 {
        (n * pow10(shift as u32), d)
    } else {
        (n, d * pow10((-shift) as u32))
    };
    let (mut q, rem) = n.div_rem(&d);
    if rem * 2u32 >= d {
        q += 1u32;
    }
    if q == pow10(p) {
        q = pow10(p - 1);
        e += 1;
    }
    (q, e)
}

/// Excel's General format, as Excel mode writes a number as text (§10.2):
/// at most 15 significant digits, rounded half away from zero, no trailing
/// zeros or point, no grouping; scientific (`1.23456789012346E+17`,
/// `1E-10`) when the rounded magnitude is at least 10^15 or below 10^-9.
pub fn general(r: &R) -> String {
    if r.is_zero() {
        return "0".into();
    }
    let (q, e) = sig_half_away(r, 15);
    let all = q.to_string();
    let digits = all.trim_end_matches('0');
    let mut s = String::new();
    if r.is_negative() {
        s.push('-');
    }
    if !(-9..15).contains(&e) {
        s.push_str(&digits[..1]);
        if digits.len() > 1 {
            s.push('.');
            s.push_str(&digits[1..]);
        }
        let sign = if e < 0 { '-' } else { '+' };
        s.push_str(&format!("E{sign}{:02}", e.unsigned_abs()));
    } else if e >= 0 {
        let int_len = e as usize + 1;
        if digits.len() <= int_len {
            s.push_str(digits);
            s.push_str(&"0".repeat(int_len - digits.len()));
        } else {
            s.push_str(&digits[..int_len]);
            s.push('.');
            s.push_str(&digits[int_len..]);
        }
    } else {
        s.push_str("0.");
        s.push_str(&"0".repeat((-e - 1) as usize));
        s.push_str(digits);
    }
    s
}

pub fn is_integer(r: &R) -> bool {
    r.denom().is_one()
}

pub fn to_i64(r: &R) -> Option<i64> {
    if is_integer(r) {
        r.numer().to_i64()
    } else {
        None
    }
}

/// √r for r > 0 to 34 significant digits, by an integer square root of a
/// scaled value: for values f64 can't hold (beyond ~10^±308).
pub fn sqrt_inexact(r: &R) -> R {
    // Scale by an even power of ten so the integer part has ~70 digits.
    let j = (70 - floor_log10(r)).div_euclid(2);
    let scaled = if j >= 0 {
        (r.numer() * pow10(2 * j as u32)) / r.denom()
    } else {
        r.numer() / (r.denom() * pow10((-2 * j) as u32))
    };
    round_sig(&scale10(scaled.sqrt(), -j), SIG_DIGITS)
}

/// ln 10, ln 2 and e to 50 digits, for functions computed around f64 (§8.1).
const LN_10: &str = "2.3025850929940456840179914546843642076011014886288";
const LN_2: &str = "0.69314718055994530941723212145817656807550013436026";
const E: &str = "2.7182818284590452353602874713526624977572470937000";

/// The digits a result computed through f64 is rounded to.
const F64_DIGITS: i64 = 16;

fn constant(digits: &str) -> R {
    parse_decimal(digits).unwrap_or_default()
}

/// A finite f64 as an exact rational (0 for non-finite input).
fn exact_f64(f: f64) -> R {
    R::from_float(f).unwrap_or_default()
}

/// ln x for x > 0, to 16 significant digits, across the whole range: f64
/// directly where it holds x, otherwise ln m + e·ln 10 for x = m·10^e.
pub fn ln(x: &R) -> R {
    let v = match in_f64(x) {
        Some(f) => exact_f64(f.ln()),
        None => {
            let (m, e) = split10(x);
            exact_f64(m.ln()) + int(e) * constant(LN_10)
        }
    };
    round_sig(&v, F64_DIGITS)
}

/// e^f for |f| ≤ 1/2 to ~45 digits, by its Taylor series.
fn exp_small(f: &R) -> R {
    const P: i64 = 45;
    let f = round_sig(f, P);
    let (mut term, mut sum) = (R::one(), R::one());
    for k in 1.. {
        term = round_sig(&(&term * &f / int(k)), P);
        if term.is_zero() || floor_log10(&term) < -P - 2 {
            break;
        }
        sum += &term;
    }
    sum
}

/// ln x to ~45 digits, for `x^y` (which multiplies it by y first): with
/// x = m·2^j·10^e and m' within [0.7, 1.42], ln m' = 2·atanh((m'-1)/(m'+1))
/// by its series, whose ratio is below 0.03.
fn ln_precise(x: &R) -> R {
    const P: i64 = 45;
    let (q, k) = sig_digits(x, P as u32);
    let e = k + P - 1;
    let m = R::new(q, pow10((P - 1) as u32));
    let j = to_f64(&m).log2().round() as i32;
    let m = m / R::from_integer(BigInt::from(2u32).pow(j as u32));
    let z = (&m - R::one()) / (&m + R::one());
    let z2 = round_sig(&(&z * &z), P);
    let (mut term, mut sum) = (z.clone(), z);
    for k in 1.. {
        term = round_sig(&(&term * &z2), P);
        if term.is_zero() || floor_log10(&term) < -P - 2 {
            break;
        }
        sum = round_sig(&(sum + &term / int(2 * k + 1)), P);
    }
    sum * int(2) + int(j as i64) * constant(LN_2) + int(e) * constant(LN_10)
}

/// log10 x for x > 0, to 16 significant digits, across the whole range.
pub fn log10(x: &R) -> R {
    let v = match in_f64(x) {
        Some(f) => exact_f64(f.log10()),
        None => {
            let (m, e) = split10(x);
            exact_f64(m.log10()) + int(e)
        }
    };
    round_sig(&v, F64_DIGITS)
}

/// x as an f64 when f64 holds it with full precision.
fn in_f64(x: &R) -> Option<f64> {
    let f = to_f64(x);
    (f.is_normal() && (1e-300..1e300).contains(&f.abs())).then_some(f)
}

/// x > 0 as m·10^e with 1 ≤ m < 10 (m to 17 digits).
fn split10(x: &R) -> (f64, i64) {
    let (m, k) = sig_digits(x, 17);
    (m.to_u64().unwrap_or(0) as f64 / 1e16, k + 16)
}

/// x^y for x > 0 and a non-integer y, to 16 significant digits: f64 where
/// it holds the operands and the result, otherwise e^(y·ln x); y = 1/2
/// beyond f64 is a square root. Beyond 10^±10000 an error.
pub fn pow_frac(x: &R, y: &R) -> Result<R, NumError> {
    if let (Some(a), Some(b)) = (in_f64(x), in_f64(y)) {
        let f = a.powf(b);
        if f.is_normal() {
            return Ok(round_sig(&exact_f64(f), F64_DIGITS));
        }
    }
    if *y == R::new(1.into(), 2.into()) {
        return Ok(round_sig(&sqrt_inexact(x), F64_DIGITS));
    }
    exp(&round_sig(&(y * ln_precise(x)), 45))
}

/// e^y to 16 significant digits, across the whole range: f64 directly
/// while it holds the result, otherwise e^n · e^f with n = round(y) taken
/// from a 50-digit e by the power of §8.1. Beyond 10^±10000 an error.
pub fn exp(y: &R) -> Result<R, NumError> {
    let f = to_f64(y);
    if f.abs() <= 700.0 {
        return Ok(round_sig(&exact_f64(f.exp()), F64_DIGITS));
    }
    let t = f * std::f64::consts::LOG10_E;
    if !t.is_finite() || t.abs() > MAX_EXP10 as f64 + 2.0 {
        return Err(NumError::OutOfRange {
            above: y.is_positive(),
        });
    }
    let n = y.round();
    let frac = exp_small(&(y - &n));
    let (en, _) = pow_int(&constant(E), n.numer()).map_err(|e| match e {
        PowError::OutOfRange { above } => NumError::OutOfRange { above },
        PowError::DivZero => NumError::Invalid,
    })?;
    let v = round_sig(&mul(&en, &frac, false)?, F64_DIGITS);
    check_range(&v)?;
    Ok(v)
}

/// Exact square root when numerator and denominator are perfect squares.
pub fn exact_sqrt(r: &R) -> Option<R> {
    if r.is_negative() {
        return None;
    }
    let n = r.numer().sqrt();
    let d = r.denom().sqrt();
    if &(&n * &n) == r.numer() && &(&d * &d) == r.denom() {
        Some(R::new(n, d))
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn excels_general_format_keeps_15_significant_digits() {
        let general_of = |s: &str| match s.strip_prefix('-') {
            Some(m) => general(&-parse_decimal(m).unwrap()),
            None => general(&parse_decimal(s).unwrap()),
        };
        for (n, shown) in [
            ("0", "0"),
            ("1234567", "1234567"),
            ("-2.5", "-2.5"),
            ("0.1", "0.1"),
            ("123456789012345", "123456789012345"),
            ("0.000000001", "0.000000001"),
            ("123456789012345678", "1.23456789012346E+17"),
            ("1000000000000000", "1E+15"),
            ("999999999999999.5", "1E+15"),
            ("0.0000000001", "1E-10"),
            ("-0.00000000012345", "-1.2345E-10"),
            ("2.0000000000000004", "2"),
            ("0.12345678901234567", "0.123456789012346"),
        ] {
            assert_eq!(general_of(n), shown, "{n}");
        }
        assert_eq!(general(&pow10r(100)), "1E+100");
        assert_eq!(general(&(int(15) * pow10r(-301))), "1.5E-300");
        assert_eq!(general(&(int(1) / int(3))), "0.333333333333333");
        assert_eq!(general(&(int(-2) / int(3))), "-0.666666666666667");
    }

    #[test]
    fn literal_beyond_the_range_is_out_of_range() {
        assert_eq!(
            parse_decimal("1e999999"),
            Err(NumError::OutOfRange { above: true })
        );
    }

    #[test]
    fn literal_below_the_range_is_out_of_range() {
        assert_eq!(
            parse_decimal("1e-999999"),
            Err(NumError::OutOfRange { above: false })
        );
    }

    #[test]
    fn exponent_beyond_i64_saturates_to_out_of_range() {
        assert_eq!(
            parse_decimal("1e99999999999999999999"),
            Err(NumError::OutOfRange { above: true })
        );
        assert_eq!(
            parse_decimal("1.5e-99999999999999999999"),
            Err(NumError::OutOfRange { above: false })
        );
    }

    #[test]
    fn zero_with_any_exponent_is_zero() {
        assert_eq!(parse_decimal("0.0e-9223372036854775808"), Ok(R::zero()));
        assert_eq!(parse_decimal("0e99999999999999999999"), Ok(R::zero()));
    }

    #[test]
    fn the_range_includes_its_bounds() {
        assert_eq!(parse_decimal("1e10000"), Ok(pow10r(10_000)));
        assert_eq!(parse_decimal("0.1e10001"), Ok(pow10r(10_000)));
        assert_eq!(parse_decimal("1e-10000"), Ok(pow10r(-10_000)));
        assert_eq!(
            parse_decimal("1.0000000001e10000"),
            Err(NumError::OutOfRange { above: true })
        );
        assert_eq!(
            parse_decimal("9.99e-10001"),
            Err(NumError::OutOfRange { above: false })
        );
    }

    #[test]
    fn a_literal_has_at_most_1000_digits() {
        let ok = "9".repeat(1000);
        assert!(parse_decimal(&ok).is_ok());
        assert!(parse_decimal(&format!("{}.{}e5", &ok[..500], &ok[500..])).is_ok());
        assert_eq!(
            parse_decimal(&format!("{ok}9")),
            Err(NumError::TooManyDigits)
        );
        assert_eq!(
            parse_decimal(&format!("0.{ok}")),
            Err(NumError::TooManyDigits)
        );
    }

    #[test]
    fn scaled_literals_are_reduced_fractions() {
        let r = parse_decimal("25e-3").unwrap();
        assert_eq!(
            (r.numer().clone(), r.denom().clone()),
            (1.into(), 40.into())
        );
        let r = parse_decimal("1.5e-9999").unwrap();
        assert_eq!(r.numer(), &BigInt::from(3));
        assert_eq!(r.denom(), &(pow10(9999) * 2));
        assert_eq!(parse_decimal("120e-1"), Ok(int(12)));
        assert_eq!(parse_decimal("0.0007"), Ok(R::new(7.into(), 10_000.into())));
    }

    #[test]
    fn check_range_decides_values_near_the_bounds_exactly() {
        let top = pow10r(10_000);
        assert_eq!(check_range(&top), Ok(()));
        assert_eq!(check_range(&-top.clone()), Ok(()));
        assert_eq!(
            check_range(&(&top + int(1))),
            Err(NumError::OutOfRange { above: true })
        );
        let bottom = pow10r(-10_000);
        assert_eq!(check_range(&bottom), Ok(()));
        assert_eq!(
            check_range(&-(&bottom / int(2))),
            Err(NumError::OutOfRange { above: false })
        );
        assert_eq!(check_range(&R::zero()), Ok(()));
    }

    #[test]
    fn mul_reduced_matches_ratio_multiplication() {
        let r = |n: i64, d: i64| R::new(n.into(), d.into());
        let values = [
            r(0, 1),
            r(1, 1),
            r(-3, 4),
            r(6, 35),
            r(-1, 10_000),
            r(25, 2),
            pow10r(40),
            pow10r(-40) * r(3, 7),
        ];
        for x in &values {
            for y in &values {
                let got = mul_reduced(x, y);
                assert_eq!(got, x * y, "{x} × {y}");
                // Reduced: equal parts, not just an equal value.
                let want = x * y;
                assert_eq!((got.numer(), got.denom()), (want.numer(), want.denom()));
            }
        }
    }

    fn big(s: &str) -> BigInt {
        s.parse().unwrap()
    }

    #[test]
    fn a_power_beyond_the_range_is_refused_before_it_is_built() {
        let t = std::time::Instant::now();
        assert_eq!(
            pow_int(&int(10), &big("4294967296")),
            Err(PowError::OutOfRange { above: true })
        );
        assert_eq!(
            pow_int(
                &R::new(1.into(), 2.into()),
                &big("1000000000000000000000000000000000")
            ),
            Err(PowError::OutOfRange { above: false })
        );
        assert_eq!(
            pow_int(&int(10), &big("-10001")),
            Err(PowError::OutOfRange { above: false })
        );
        assert!(t.elapsed().as_millis() < 100);
    }

    #[test]
    fn an_underscore_only_separates_digits() {
        for s in ["1_000", "1_000.000_5", "1_0e10"] {
            assert!(parse_decimal(s).is_ok(), "{s}");
        }
        for s in ["1_", "1__2", "1_.5", "1._5", "_1", "1_e5", "1e_5"] {
            assert_eq!(parse_decimal(s), Err(NumError::Invalid), "{s}");
        }
    }

    #[test]
    fn decimal_strings_are_canonical() {
        let d = |s: &str| {
            let v = parse_decimal(s.trim_start_matches('-')).unwrap();
            to_decimal_string(&if s.starts_with('-') { -v } else { v })
        };
        assert_eq!(d("12.50"), "12.5");
        assert_eq!(d("-0"), "0");
        assert_eq!(d("725"), "725");
        assert_eq!(d("0.04"), "0.04");
        assert_eq!(d("0.000001"), "0.000001");
        assert_eq!(d("0.0000001"), "1e-7");
        assert_eq!(d("1e-30"), "1e-30");
        assert_eq!(d("-2.5e-30"), "-2.5e-30");
        assert_eq!(d("1e33"), "1000000000000000000000000000000000");
        assert_eq!(d("1e34"), "1e34");
        assert_eq!(d("1e5000"), "1e5000");
        assert_eq!(
            d("123456789012345678901234567890123456789"),
            "1.234567890123456789012345678901235e38"
        );
        let two_200 = pow_int(&int(2), &big("200")).unwrap().0;
        assert_eq!(
            to_decimal_string(&two_200),
            "1.606938044258990275541962092341163e60"
        );
        assert_eq!(
            to_decimal_string(&(R::one() / int(3))),
            "0.3333333333333333333333333333333333"
        );
        assert_eq!(
            to_decimal_string(&(int(2) / int(3))),
            "0.6666666666666666666666666666666667"
        );
        // Rounding up to the next power of ten.
        assert_eq!(d("9.99999999999999999999999999999999999"), "10");
        assert_eq!(d("99999999999999999999999999999999999e-1000"), "1e-965");
    }

    #[test]
    fn large_powers_are_rounded_while_they_are_computed() {
        let (v, exact) = pow_int(&int(2), &big("5000")).unwrap();
        assert!(!exact);
        assert!(to_decimal_string(&v).starts_with("1.412467032139426036835209667016147e1505"));
        assert_eq!(floor_log10(&v), 1505);
        let (v, exact) = pow_int(&int(2), &big("3000")).unwrap();
        assert!(exact);
        assert_eq!(v, R::from_integer(num_traits::pow(BigInt::from(2), 3000)));
        let (v, _) = pow_int(&int(-2), &big("-5001")).unwrap();
        assert!(to_decimal_string(&v).ends_with("e-1506"));
        assert_eq!(floor_log10(&v), -1506);
        assert_eq!(pow_int(&R::zero(), &big("-3")), Err(PowError::DivZero));
        assert_eq!(
            pow_int(&int(-1), &big("10000000000000000000001")),
            Ok((int(-1), true))
        );
    }

    #[test]
    fn compounding_close_to_one_keeps_30_digits() {
        let x = R::one() + pow10r(-33);
        let n = pow10(33);
        let t = std::time::Instant::now();
        let (v, exact) = pow_int(&x, &n).unwrap();
        assert!(!exact);
        assert!(
            to_decimal_string(&v).starts_with("2.718281828459045235360287471352"),
            "{}",
            to_decimal_string(&v)
        );
        assert!(t.elapsed().as_millis() < 1000);
    }

    #[test]
    fn arithmetic_on_values_near_the_range_bounds_is_cheap() {
        // Inexact values with ~10,000-digit parts: no gcd over them.
        let a = round_sig(&(parse_decimal("7e9999").unwrap() / int(3)), 34);
        let b = round_sig(&(parse_decimal("1e-9999").unwrap() / int(7)), 34);
        let lit = parse_decimal("3e-9998").unwrap();
        let (want_p, want_s) = (round_sig(&(&a * &b), 34), round_sig(&(&b + &lit), 34));
        let t = std::time::Instant::now();
        for _ in 0..20 {
            assert_eq!(mul(&a, &b, false).unwrap(), want_p);
            assert_eq!(add(&b, &lit, false).unwrap(), want_s);
            assert_eq!(add(&lit, &-lit.clone(), true), Ok(R::zero()));
            assert_eq!(
                mul(&lit, &lit, false),
                Err(NumError::OutOfRange { above: false })
            );
        }
        assert!(t.elapsed().as_millis() < 1500, "{:?}", t.elapsed());
    }

    fn q(n: i64, d: i64) -> R {
        R::new(n.into(), d.into())
    }

    #[test]
    fn rounding_past_the_exact_decimals_leaves_the_value_unchanged() {
        let t = std::time::Instant::now();
        for n in [1, 2, 100_000_000, 4_294_967_296, i64::MAX] {
            assert_eq!(
                round_digits(&q(3, 2), n, RoundMode::HalfAway),
                Ok((q(3, 2), true))
            );
        }
        assert_eq!(
            round_digits(&q(3, 2), 0, RoundMode::HalfAway),
            Ok((int(2), true))
        );
        assert!(t.elapsed().as_millis() < 100);
    }

    #[test]
    fn round_digit_counts_far_from_the_value() {
        let third = q(1, 3);
        let (v, exact) = round_digits(&third, 100_000_000, RoundMode::HalfAway).unwrap();
        assert!(!exact);
        assert_eq!(v, round_sig(&third, 34));
        let (v, exact) = round_digits(&third, 1000, RoundMode::Down).unwrap();
        assert!(exact);
        assert_eq!(v, R::new(pow10(1000) / 3, pow10(1000)));
        for mode in [RoundMode::HalfAway, RoundMode::Down, RoundMode::HalfEven] {
            assert_eq!(
                round_digits(&int(1234), i64::MIN, mode),
                Ok((R::zero(), true))
            );
            assert_eq!(round_digits(&third, -10_001, mode), Ok((R::zero(), true)));
        }
        assert_eq!(
            round_digits(&int(1234), i64::MIN, RoundMode::Up),
            Err(NumError::OutOfRange { above: true })
        );
        assert_eq!(
            round_digits(&int(1234), -2, RoundMode::HalfAway),
            Ok((int(1200), true))
        );
        assert_eq!(
            round_digits(&int(-1250), -2, RoundMode::HalfEven),
            Ok((int(-1200), true))
        );
        assert_eq!(
            round_digits(&q(-5, 2), 0, RoundMode::Up),
            Ok((int(-3), true))
        );
        assert_eq!(
            round_digits(&q(-5, 2), 0, RoundMode::Down),
            Ok((int(-2), true))
        );
        let (v, _) = round_digits(&int(1), -10_000, RoundMode::Up).unwrap();
        assert_eq!(v, pow10r(10_000));
    }

    #[test]
    fn square_roots_beyond_f64_use_integers() {
        let two = int(2);
        for (x, lead, e) in [
            (
                &two * pow10r(400),
                "1414213562373095048801688724209698",
                200,
            ),
            (
                &two * pow10r(-400),
                "1414213562373095048801688724209698",
                -200,
            ),
            (
                &two * pow10r(9999),
                "4472135954999579392818347337462552",
                4999,
            ),
        ] {
            let v = sqrt_inexact(&x);
            let (m, k) = sig_digits(&v, 34);
            assert_eq!(m.to_string(), lead);
            assert_eq!(k + 33, e);
        }
    }

    #[test]
    fn products_of_unit_factors_are_estimated_before_they_are_built() {
        let big = parse_decimal("3e99").unwrap();
        let small = parse_decimal("7e-100").unwrap();
        let t = std::time::Instant::now();
        let many: Vec<(&R, i64)> = (0..40).map(|_| (&big, 100)).collect();
        assert_eq!(
            pow_product(&many),
            Err(NumError::OutOfRange { above: true })
        );
        // Huge terms that cancel: computed inexactly, never built in full.
        let mut cancel: Vec<(&R, i64)> = (0..40).map(|_| (&big, 100)).collect();
        cancel.extend((0..40).map(|_| (&big, -100)));
        let (v, exact) = pow_product(&cancel).unwrap();
        assert_eq!((v, exact), (R::one(), false));
        assert!(t.elapsed().as_millis() < 300, "{:?}", t.elapsed());
        let km = int(1000);
        assert_eq!(
            pow_product(&[(&km, 2), (&small, 0)]),
            Ok((int(1_000_000), true))
        );
        assert_eq!(
            pow_product(&[(&km, 3), (&int(10), -9)]),
            Ok((R::one(), true))
        );
    }

    /// The first `n` significant digits of `v` and its decimal exponent.
    fn digits(v: &R, n: u32) -> (String, i64) {
        let (m, k) = sig_digits(v, n);
        (m.to_string(), k + n as i64 - 1)
    }

    #[test]
    fn exp_and_ln_work_across_the_whole_range() {
        let d = |s: &str| parse_decimal(s).unwrap();
        assert_eq!(
            digits(&exp(&-int(1000)).unwrap(), 16),
            ("5075958897549457".into(), -435)
        );
        assert_eq!(
            digits(&exp(&int(5000)).unwrap(), 16),
            ("2967628384023667".into(), 2171)
        );
        assert_eq!(exp(&int(30000)), Err(NumError::OutOfRange { above: true }));
        assert_eq!(
            exp(&-int(30000)),
            Err(NumError::OutOfRange { above: false })
        );
        assert_eq!(
            digits(&-ln(&d("1e-400")), 16),
            ("9210340371976183".into(), 2)
        );
        assert_eq!(digits(&ln(&d("1e400")), 16), ("9210340371976183".into(), 2));
        assert_eq!(
            digits(&ln(&d("2e9999")), 16),
            ("2302424149202802".into(), 4)
        );
        assert_eq!(digits(&ln(&d("2")), 16), ("6931471805599453".into(), -1));
    }

    #[test]
    fn fractional_powers_beyond_f64_keep_16_digits() {
        let d = |s: &str| parse_decimal(s).unwrap();
        assert_eq!(
            digits(&pow_frac(&int(10), &d("4000.5")).unwrap(), 16),
            ("3162277660168379".into(), 4000)
        );
        assert_eq!(
            digits(&pow_frac(&d("7.5"), &d("5000.25")).unwrap(), 16),
            ("3350289022569948".into(), 4375)
        );
        assert_eq!(pow_frac(&d("1e-400"), &d("0.5")), Ok(pow10r(-200)));
    }

    #[test]
    fn inexact_results_round_half_to_even() {
        let at = |d: &str| {
            digits(
                &round_sig(&(parse_decimal(d).unwrap() * pow10r(1000)), 34),
                34,
            )
            .0
        };
        assert_eq!(
            at("12345678901234567890123456789012345"),
            "1234567890123456789012345678901234"
        );
        assert_eq!(
            at("12345678901234567890123456789012365"),
            "1234567890123456789012345678901236"
        );
        assert_eq!(
            at("12345678901234567890123456789012345.1"),
            "1234567890123456789012345678901235"
        );
        let neg = -parse_decimal("12345678901234567890123456789012345").unwrap();
        assert_eq!(
            digits(&round_sig(&neg, 34), 34).0,
            "-1234567890123456789012345678901234"
        );
        let r = |m: i64| Dec { m: m.into(), k: 0 }.round(2).m;
        assert_eq!(
            (r(125), r(135), r(126), r(124)),
            (12.into(), 14.into(), 13.into(), 12.into())
        );
    }

    #[test]
    fn a_short_discounted_sum_is_exact() {
        let vals = [(q(110, 1), true), (q(121, 1), true)];
        assert_eq!(discounted_sum(&vals, &q(11, 10)), Ok((q(200, 1), true)));
        let vals = [
            (q(-10000, 1), true),
            (q(3000, 1), true),
            (q(4200, 1), true),
            (q(6800, 1), true),
        ];
        assert_eq!(
            discounted_sum(&vals, &q(11, 10)),
            Ok((q(17400000, 14641), true))
        );
    }

    #[test]
    fn a_short_discounted_sum_with_an_inexact_value_is_computed_exactly() {
        // -1e60 and 1.21e60 cancel: the decimal path would drop the small
        // value beside them and give 0.
        // √2 to 34 digits.
        let s = R::new(
            "14142135623730950488016887242097"
                .parse::<BigInt>()
                .unwrap(),
            BigInt::from(10).pow(31),
        );
        let big = R::from_integer(BigInt::from(10).pow(60));
        let vals = [
            (-big.clone(), true),
            (s.clone(), false),
            (&big * q(121, 100), true),
        ];
        assert_eq!(
            discounted_sum(&vals, &q(11, 10)),
            Ok((round_sig(&(s / q(121, 100)), SIG_DIGITS), false))
        );
    }

    #[test]
    fn a_long_discounted_sum_keeps_30_digits_of_its_largest_partial_sum() {
        let ones = |n: usize| vec![(R::one(), true); n];
        // 1.05^100000 is beyond 10^2000: the tail is far below the 34th digit.
        assert_eq!(
            discounted_sum(&ones(100_000), &q(21, 20)),
            Ok((q(20, 1), false))
        );
        assert_eq!(
            discounted_sum(&ones(100_000), &q(106, 100)),
            Ok((round_sig(&q(50, 3), SIG_DIGITS), false))
        );
        // Past the 1,000-digit bound: at least 30 digits of the exact sum,
        // (1 - 1.001^-5000) / 0.001.
        let n = 5000;
        let base = q(1001, 1000);
        let exact = (R::one() - recip(&(num_traits::pow(base.clone(), n)))) / q(1, 1000);
        let (v, is_exact) = discounted_sum(&ones(n), &base).unwrap();
        assert!(!is_exact);
        assert_eq!(round_sig(&v, 30), round_sig(&exact, 30));
        // Growing values pass the range: an error, never a huge number.
        assert_eq!(
            discounted_sum(&ones(40_000), &q(1, 2)),
            Err(NumError::OutOfRange { above: true })
        );
    }
}
