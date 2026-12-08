//! Proleptic Gregorian dates as days since 1970-01-01.

pub fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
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
pub fn add_months(days: i64, months: i64) -> i64 {
    let (y, m, d) = civil_from_days(days);
    let total = y * 12 + (m - 1) + months;
    let ny = total.div_euclid(12);
    let nm = total.rem_euclid(12) + 1;
    days_from_civil(ny, nm, d.min(days_in_month(ny, nm)))
}

pub fn end_of_month(days: i64, months: i64) -> i64 {
    let (y, m, _) = civil_from_days(add_months(days, months));
    days_from_civil(y, m, days_in_month(y, m))
}

/// Excel WEEKDAY type 1: Sunday = 1 … Saturday = 7.
pub fn weekday(days: i64) -> i64 {
    // 1970-01-01 was a Thursday (5 in type 1).
    (days + 4).rem_euclid(7) + 1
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
            fmt_iso(add_months(parse_iso("2026-01-31").unwrap(), 1)),
            "2026-02-28"
        );
        assert_eq!(weekday(parse_iso("2026-12-07").unwrap()), 2); // Monday
    }
}
