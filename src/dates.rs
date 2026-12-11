//! Proleptic Gregorian dates as days since 1970-01-01.

use num_bigint::BigInt;
use num_integer::Integer;
use num_traits::ToPrimitive;

/// 0001-01-01 and 9999-12-31 in days since 1970-01-01: the date range (§8.4).
pub const MIN_DAYS: i64 = -719_162;
pub const MAX_DAYS: i64 = 2_932_896;

/// 1899-12-31, in days since 1970-01-01: Excel mode's date of serial 0,
/// which Excel shows as 1900-01-00 (§10.2).
pub const SERIAL_0: i64 = -25_568;
/// 1900-03-01, Excel's serial 61. Before it Excel counts a 29 February
/// 1900 that never was (serial 60), so from it a serial is one day more
/// than the days since [`SERIAL_0`].
const SERIAL_61: i64 = -25_508;

/// Date `d`'s Excel serial (§10.2): its days since 1899-12-31, plus Excel's
/// 29 February 1900 from 1900-03-01 (1900-01-01 is 1, 1900-03-01 is 61).
pub fn excel_serial(d: i64) -> i64 {
    d - SERIAL_0 + i64::from(d >= SERIAL_61)
}

/// The day whose weekday is Excel's for date `d`: `d` itself from
/// 1900-03-01, the day before for an earlier date, whose serial counts
/// Excel's 29 February 1900 ("The WEEKDAY function returns incorrect values
/// for dates before March 1, 1900", Microsoft).
pub fn excel_weekday_date(d: i64) -> i64 {
    SERIAL_0 - 1 + excel_serial(d)
}

/// The date of Excel serial `n` (0 or more), in days since 1970-01-01: the
/// inverse of [`excel_serial`], with serial 60, Excel's 29 February 1900,
/// read as 1900-02-28.
pub fn excel_serial_date(n: i128) -> i128 {
    match n {
        ..=59 => n + i128::from(SERIAL_0),
        60 => 59 + i128::from(SERIAL_0),
        _ => n - 1 + i128::from(SERIAL_0),
    }
}

/// The `domain` message for a computed date outside the range.
pub const RANGE_ERROR: &str = "date is out of range (0001-01-01 to 9999-12-31)";

/// Days since 1970-01-01 of a valid date with a year within 0001…9999.
pub fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    wide_days(y.into(), m.into(), d.into()) as i64
}

/// `days_from_civil` without overflow for any `i64` inputs.
fn wide_days(y: i128, m: i128, d: i128) -> i128 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

/// A day count if it is within 0001-01-01 … 9999-12-31.
pub fn in_range(days: i128) -> Option<i64> {
    if (MIN_DAYS as i128..=MAX_DAYS as i128).contains(&days) {
        Some(days as i64)
    } else {
        None
    }
}

/// Excel's `DATE(y, m, d)`: months and days past the end roll over, and
/// parts of any size may cancel (§8.4). `None` when the result is outside
/// the date range.
pub fn date(y: &BigInt, m: &BigInt, d: &BigInt) -> Option<i64> {
    let total: BigInt = y * 12 + m - 1;
    let (ny, nm) = total.div_mod_floor(&BigInt::from(12));
    // Whole 400-year cycles are 146,097 days each.
    let (cycles, year) = ny.div_mod_floor(&BigInt::from(400));
    let (year, month) = (year.to_i128()?, nm.to_i128()? + 1);
    let days: BigInt = BigInt::from(wide_days(year, month, 1)) + cycles * 146_097 + d - 1;
    in_range(days.to_i128()?)
}

pub fn civil_from_days(z: i64) -> (i64, i64, i64) {
    let z = z + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (if m <= 2 { y + 1 } else { y }, m, d)
}

pub fn days_in_month(y: i64, m: i64) -> i64 {
    match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        _ => {
            if (y % 4 == 0 && y % 100 != 0) || y % 400 == 0 {
                29
            } else {
                28
            }
        }
    }
}

pub fn valid(y: i64, m: i64, d: i64) -> bool {
    (1..=12).contains(&m) && d >= 1 && d <= days_in_month(y, m)
}

/// Parses exactly `YYYY-MM-DD`.
pub fn parse_iso(s: &str) -> Option<i64> {
    let b = s.as_bytes();
    if b.len() != 10 || b[4] != b'-' || b[7] != b'-' {
        return None;
    }
    let y: i64 = s[0..4].parse().ok()?;
    let m: i64 = s[5..7].parse().ok()?;
    let d: i64 = s[8..10].parse().ok()?;
    if !valid(y, m, d) {
        return None;
    }
    Some(days_from_civil(y, m, d))
}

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

/// Reads a date token (`\d{4,}-\d+-\d+`, §4.4): only a valid `YYYY-MM-DD`
/// date from 0001-01-01 to 9999-12-31 is accepted; anything else says why.
pub fn parse_token(s: &str) -> Result<i64, String> {
    let parts: Vec<&str> = s.split('-').collect();
    let [y, m, d] = parts[..] else {
        return Err("dates are written YYYY-MM-DD".into());
    };
    if (y.len(), m.len(), d.len()) != (4, 2, 2) {
        let padded = format!("{y}-{m:0>2}-{d:0>2}");
        let fixable = y.len() == 4 && m.len() <= 2 && d.len() <= 2 && parse_iso(&padded).is_some();
        return Err(if fixable && !y.starts_with("0000") {
            format!("dates are written YYYY-MM-DD: {padded}")
        } else {
            "dates are written YYYY-MM-DD".into()
        });
    }
    let num = |t: &str| t.parse::<i64>().unwrap_or(0);
    let (y, m, d) = (num(y), num(m), num(d));
    if y == 0 {
        return Err("dates start at 0001-01-01".into());
    }
    if !(1..=12).contains(&m) {
        return Err(format!("{s} is not a valid date (months go from 01 to 12)"));
    }
    if !valid(y, m, d) {
        return Err(format!(
            "{s} is not a valid date ({} {y} has {} days)",
            MONTHS[(m - 1) as usize],
            days_in_month(y, m)
        ));
    }
    Ok(days_from_civil(y, m, d))
}

pub fn fmt_iso(days: i64) -> String {
    let (y, m, d) = civil_from_days(days);
    format!("{y:04}-{m:02}-{d:02}")
}

/// Adds calendar months, clamping the day to the end of the month (EDATE).
/// `None` when the result is outside the date range.
pub fn add_months(days: i64, months: i64) -> Option<i64> {
    let (y, m, d) = civil_from_days(days);
    let total = i128::from(y) * 12 + i128::from(m - 1) + i128::from(months);
    let ny = i64::try_from(total.div_euclid(12)).ok()?;
    if !(1..=9999).contains(&ny) {
        return None;
    }
    let nm = (total.rem_euclid(12) + 1) as i64;
    Some(days_from_civil(ny, nm, d.min(days_in_month(ny, nm))))
}

pub fn end_of_month(days: i64, months: i64) -> Option<i64> {
    let (y, m, _) = civil_from_days(add_months(days, months)?);
    Some(days_from_civil(y, m, days_in_month(y, m)))
}

/// Excel WEEKDAY type 1: Sunday = 1 … Saturday = 7.
/// Days since the last `start` (0 Monday … 6 Sunday): 0 to 6.
pub fn weekday_from(days: i64, start: i64) -> i64 {
    // 1970-01-01 was a Thursday, 3 days after a Monday.
    (days + 3 - start).rem_euclid(7)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip() {
        for z in [-800_000, -1, 0, 1, 20_000, 20_794] {
            let (y, m, d) = civil_from_days(z);
            assert_eq!(days_from_civil(y, m, d), z);
        }
        assert_eq!(fmt_iso(parse_iso("2026-12-07").unwrap()), "2026-12-07");
        assert_eq!(
            parse_iso("2026-12-07").unwrap() - parse_iso("2026-01-15").unwrap(),
            326
        );
        assert_eq!(
            fmt_iso(add_months(parse_iso("2026-01-31").unwrap(), 1).unwrap()),
            "2026-02-28"
        );
        assert_eq!(weekday_from(parse_iso("2026-12-07").unwrap(), 6), 1); // Monday
        assert_eq!(days_from_civil(1, 1, 1), MIN_DAYS);
        assert_eq!(days_from_civil(9999, 12, 31), MAX_DAYS);
    }

    #[test]
    fn date_outside_the_range_is_none() {
        let date = |y: i64, m: i64, d: i64| date(&y.into(), &m.into(), &d.into());
        assert_eq!(date(1_000_000_000_000_000_000, 1, 1), None);
        assert_eq!(date(i64::MAX, i64::MAX, i64::MAX), None);
        assert_eq!(date(2026, 1, i64::MIN), None);
        assert_eq!(date(0, 12, 31), None);
        assert_eq!(date(10_000, 1, 1), None);
        assert_eq!(
            date(2026, 14, 1).map(fmt_iso).as_deref(),
            Some("2027-02-01")
        );
        assert_eq!(
            date(10_000, 1, -5).map(fmt_iso).as_deref(),
            Some("9999-12-26")
        );
        assert_eq!(date(1, 1, 0), None);
    }

    #[test]
    fn months_past_the_range_are_none() {
        let d = parse_iso("2026-01-31").unwrap();
        assert_eq!(add_months(d, 9_223_372_036_854_775_000), None);
        assert_eq!(add_months(d, i64::MIN), None);
        assert_eq!(end_of_month(d, i64::MAX), None);
        assert_eq!(add_months(d, 1).map(fmt_iso).as_deref(), Some("2026-02-28"));
        assert_eq!(
            end_of_month(d, 95_687).map(fmt_iso).as_deref(),
            Some("9999-12-31")
        );
        assert_eq!(end_of_month(d, 95_688), None);
    }
}
