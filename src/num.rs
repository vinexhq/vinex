//! Exact rational helpers: parsing, rounding and decimal formatting.

use num_bigint::BigInt;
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

pub fn pow10(n: u32) -> BigInt {
    num_traits::pow(BigInt::from(10u32), n as usize)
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

/// gcd(a, b), starting by reducing the larger modulo the smaller.
fn gcd_by_remainder(a: &BigInt, b: &BigInt) -> BigInt {
    use num_integer::Integer;
    let (big, small) = if a.bits() >= b.bits() { (a, b) } else { (b, a) };
    if small.is_zero() {
        return big.abs();
    }
    small.gcd(&(big % small))
}

/// `n × 10^k` for `n > 0`, built without a gcd over the whole value: only the
/// 2s and 5s `n` shares with `10^-k` are cancelled, so the fraction is already
/// reduced and the cost is bounded by `n`'s digits, not by `k`.
fn scale10(mut n: BigInt, k: i64) -> R {
    if k >= 0 {
        return R::from_integer(n * pow10(k as u32));
    }
    let k = k.unsigned_abs();
    let mut strip = |p: u32| {
        let p = BigInt::from(p);
        let mut left = k;
        while left > 0 && (&n % &p).is_zero() {
            n /= &p;
            left -= 1;
        }
        num_traits::pow(p, left as usize)
    };
    let twos = strip(2);
    let fives = strip(5);
    R::new_raw(n, twos * fives)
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

/// floor(x + 1/2) applied to |x|, sign restored: round half away from zero.
pub fn round_half_away_int(r: &R) -> BigInt {
    let two = BigInt::from(2);
    let num = r.numer();
    let den = r.denom();
    let q = (num.abs() * &two + den) / (den * &two);
    if num.is_negative() {
        -q
    } else {
        q
    }
}

/// Rounds to `dp` decimal places (negative `dp` rounds to tens, hundreds…).
pub fn round_dp(r: &R, dp: i64) -> R {
    let scale = pow10r(dp);
    R::from_integer(round_half_away_int(&(r * &scale))) / scale
}

pub fn round_dp_mode(r: &R, dp: i64, mode: RoundMode) -> R {
    let scale = pow10r(dp);
    let x = r * &scale;
    let n = match mode {
        RoundMode::HalfAway => round_half_away_int(&x),
        RoundMode::Up => {
            let t = x.trunc();
            if t == x {
                t.to_integer()
            } else if x.is_negative() {
                t.to_integer() - 1
            } else {
                t.to_integer() + 1
            }
        }
        RoundMode::Down => x.trunc().to_integer(),
        RoundMode::HalfEven => {
            let fl = x.floor();
            let diff = &x - &fl;
            let half = R::new(BigInt::one(), BigInt::from(2));
            let f = fl.to_integer();
            if diff > half || (diff == half && (&f % 2) != BigInt::zero()) {
                f + 1
            } else {
                f
            }
        }
    };
    R::from_integer(n) / scale
}

#[derive(Clone, Copy)]
pub enum RoundMode {
    HalfAway,
    Up,
    Down,
    HalfEven,
}

/// floor(log10(|r|)) for r != 0.
pub fn floor_log10(r: &R) -> i64 {
    let a = r.abs();
    let nd = a.numer().to_string().len() as i64;
    let dd = a.denom().to_string().len() as i64;
    let mut e = nd - dd;
    loop {
        if a >= pow10r(e) {
            if a < pow10r(e + 1) {
                return e;
            }
            e += 1;
        } else {
            e -= 1;
        }
    }
}

pub fn round_sig(r: &R, sig: i64) -> R {
    if r.is_zero() {
        return r.clone();
    }
    let e = floor_log10(r);
    round_dp(r, sig - 1 - e)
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

/// Fixed-point digits: (negative, integer part, fractional part).
pub fn fixed_parts(r: &R, dp: u32) -> (bool, String, String) {
    let n = round_half_away_int(&(r * R::from_integer(pow10(dp))));
    let neg = n.is_negative();
    let mut s = n.abs().to_string();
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

/// Plain decimal string with at most 34 significant digits, no grouping.
/// Used for JSON `value`.
pub fn to_decimal_string(r: &R) -> String {
    if r.is_zero() {
        return "0".into();
    }
    let e = floor_log10(r);
    let dp = (SIG_DIGITS - 1 - e).max(0);
    let rr = round_sig(r, SIG_DIGITS);
    let (neg, ip, fp) = fixed_parts(&rr, dp as u32);
    let fp = fp.trim_end_matches('0');
    let mut s = String::new();
    if neg {
        s.push('-');
    }
    s.push_str(&ip);
    if !fp.is_empty() {
        s.push('.');
        s.push_str(fp);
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
}
