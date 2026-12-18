//! Times in the log are UTC. These turn them into the local clock, by the time zone the system is set to. A headless
//! computer has no region's way of writing dates, so they are written one plain way.

#![allow(dead_code)]

use crate::dates::{from_days, DAY_SECONDS};

const DAYS: [&str; 7] = ["Thu", "Fri", "Sat", "Sun", "Mon", "Tue", "Wed"];
const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

/// How many seconds the local clock is ahead of UTC at a moment.
#[allow(deprecated)]
pub fn offset(utc: i64) -> i64 {
    let at = utc as libc::time_t;
    let mut t: libc::tm = unsafe { std::mem::zeroed() };
    if unsafe { libc::localtime_r(&at, &mut t) }.is_null() {
        return 0;
    }
    (t.tm_gmtoff as i64).clamp(-14 * 3600, 14 * 3600)
}

struct Local {
    year: i64,
    month: i64,
    day: i64,
    weekday: usize,
    left: i64,
}

fn local(utc: i64) -> Local {
    let seconds = utc + offset(utc);
    let days = seconds.div_euclid(DAY_SECONDS);
    let (year, month, day) = from_days(days);
    Local { year, month, day, weekday: days.rem_euclid(7) as usize, left: seconds.rem_euclid(DAY_SECONDS) }
}

pub fn time(utc: i64, with_seconds: bool) -> String {
    let t = local(utc);
    let (h, m, s) = (t.left / 3600, t.left / 60 % 60, t.left % 60);
    if with_seconds {
        format!("{h:02}:{m:02}:{s:02}")
    } else {
        format!("{h:02}:{m:02}")
    }
}

pub fn day(utc: i64) -> String {
    let t = local(utc);
    format!("{} {} {}", DAYS[t.weekday], t.day, MONTHS[(t.month - 1) as usize])
}

pub fn day_and_year(utc: i64) -> String {
    format!("{} {}", day(utc), local(utc).year)
}

pub fn month(utc: i64) -> String {
    let t = local(utc);
    format!("{} {}", MONTHS[(t.month - 1) as usize], t.year)
}

/// The form that every spreadsheet reads.
pub fn plain(utc: i64) -> String {
    let t = local(utc);
    format!("{:04}-{:02}-{:02} {}", t.year, t.month, t.day, time(utc, true))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dates::to_days;

    #[test]
    fn local_times_are_written() {
        let t = to_days(2026, 12, 18) * DAY_SECONDS + 3661;
        assert!(offset(t).abs() <= 14 * 3600);
        let here = t - offset(t);
        assert_eq!(plain(here), "2026-12-18 01:01:01");
        assert_eq!((day(here), day_and_year(here), month(here)), ("Fri 18 Dec".into(), "Fri 18 Dec 2026".into(), "Dec 2026".into()));
        assert_eq!((time(here, false), time(here, true)), ("01:01".into(), "01:01:01".into()));
    }
}
