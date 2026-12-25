//! Dates without a library: the server needs only today and the form of a day.

use std::time::{SystemTime, UNIX_EPOCH};

/// Seconds since 1970.
pub fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// The day of a number of days since 1970-01-01, as `YYYY-MM-DD`.
fn day_of(days: i64) -> String {
    // The year starts in March here, then the leap day is the last day of a year.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let (day, month) = (doy - (153 * mp + 2) / 5 + 1, if mp < 10 { mp + 3 } else { mp - 9 });
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}")
}

/// Today in Ukraine. In summer the day changes here one hour late.
pub fn today() -> String {
    day_of(((now() + 2 * 3_600) / 86_400) as i64)
}

/// `YYYY-MM-DD` with a month and a day that exist.
pub fn is_day(s: &str) -> bool {
    let b = s.as_bytes();
    if b.len() != 10 || b[4] != b'-' || b[7] != b'-' {
        return false;
    }
    let n = |from: usize, to: usize| s.get(from..to).filter(|p| p.bytes().all(|c| c.is_ascii_digit())).and_then(|p| p.parse::<u32>().ok());
    let (Some(year), Some(month), Some(day)) = (n(0, 4), n(5, 7), n(8, 10)) else { return false };
    let leap = year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400));
    let most = match month {
        2 => 28 + u32::from(leap),
        4 | 6 | 9 | 11 => 30,
        1..=12 => 31,
        _ => return false,
    };
    (1..=most).contains(&day)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_day_is_made_and_read() {
        for (days, day) in [(0, "1970-01-01"), (59, "1970-03-01"), (11_016, "2000-02-29"), (20_812, "2026-12-25"), (20_819, "2027-01-01")] {
            assert_eq!(day_of(days), day);
            assert!(is_day(day));
        }
        for bad in ["2026-02-29", "2026-13-01", "2026-1-1", "01.01.2026", "2026-04-31", "2026-00-10", "", "2026-12-2x"] {
            assert!(!is_day(bad), "{bad}");
        }
        assert!(is_day(&today()));
    }
}
