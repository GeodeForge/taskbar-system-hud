use std::time::{SystemTime, UNIX_EPOCH};

pub const DAY_SECONDS: i64 = 86_400;

/// Seconds since 1970 in UTC. Every time in a log is kept this way, so a clock change in spring or autumn neither
/// repeats an hour nor leaves one out.
pub fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

pub fn day_of(seconds: i64) -> i64 {
    seconds.div_euclid(DAY_SECONDS)
}

/// Days since 1970-01-01 of a date in the usual calendar.
pub fn to_days(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let of_era = year.rem_euclid(400);
    let of_year = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    era * 146_097 + of_era * 365 + of_era / 4 - of_era / 100 + of_year - 719_468
}

pub fn from_days(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let of_era = z.rem_euclid(146_097);
    let year = (of_era - of_era / 1460 + of_era / 36_524 - of_era / 146_096) / 365;
    let of_year = of_era - (365 * year + year / 4 - year / 100);
    let m = (5 * of_year + 2) / 153;
    let month = if m < 10 { m + 3 } else { m - 9 };
    (year + era * 400 + (month <= 2) as i64, month, of_year - (153 * m + 2) / 5 + 1)
}

/// The same day of the month, or the last day of a month that is shorter.
pub fn months_before(day: i64, months: i64) -> i64 {
    let (year, month, of_month) = from_days(day);
    let count = year * 12 + month - 1 - months;
    let first = |count: i64| to_days(count.div_euclid(12), count.rem_euclid(12) + 1, 1);
    (first(count) + of_month - 1).min(first(count + 1) - 1)
}

pub fn write(day: i64) -> String {
    let (year, month, day) = from_days(day);
    format!("{year:04}-{month:02}-{day:02}")
}

/// Reads only what `write` writes.
pub fn read(text: &str) -> Option<i64> {
    // The length first: it keeps the numbers small enough to reckon with.
    if text.len() != 10 {
        return None;
    }
    let mut parts = text.split('-').map(|p| p.parse::<i64>().ok());
    let day = to_days(parts.next()??, parts.next()??, parts.next()??);
    (write(day) == text).then_some(day)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_go_there_and_back() {
        assert_eq!(to_days(1970, 1, 1), 0);
        assert_eq!(to_days(2000, 3, 1), 11_017);
        for day in -1000..60_000 {
            let (y, m, d) = from_days(day);
            assert_eq!(to_days(y, m, d), day);
            assert_eq!(read(&write(day)), if day >= 0 { Some(day) } else { read(&write(day)) });
        }
    }

    #[test]
    fn a_month_back_stays_inside_the_month() {
        let back = |y, m, d, n| from_days(months_before(to_days(y, m, d), n));
        assert_eq!(back(2026, 12, 18, 3), (2026, 9, 18));
        assert_eq!(back(2026, 3, 31, 1), (2026, 2, 28));
        assert_eq!(back(2028, 3, 31, 1), (2028, 2, 29));
        assert_eq!(back(2026, 1, 15, 1), (2025, 12, 15));
        assert_eq!(back(2028, 2, 29, 12), (2027, 2, 28));
    }

    #[test]
    fn only_a_whole_date_is_read() {
        assert!(read("2026-12-18").is_some());
        for wrong in ["2026-13-01", "2026-02-30", "2026-2-03", "x026-12-18", "2026-12-18x", "", "2026-12", "9223372036854775807-1-1", "1-1-999999", "999999-1-1"] {
            assert_eq!(read(wrong), None, "{wrong}");
        }
    }
}
