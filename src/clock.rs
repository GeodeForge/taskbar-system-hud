//! Times in the log are UTC. These turn them into the local clock and write them the way the region does.

use crate::dates::{from_days, to_days, DAY_SECONDS};
use windows::core::PCWSTR;
use windows::Win32::Foundation::SYSTEMTIME;
use windows::Win32::Globalization::*;
use windows::Win32::System::Time::SystemTimeToTzSpecificLocalTime;

fn system_time(seconds: i64) -> SYSTEMTIME {
    let (year, month, day) = from_days(seconds.div_euclid(DAY_SECONDS));
    let left = seconds.rem_euclid(DAY_SECONDS);
    SYSTEMTIME {
        wYear: year as u16,
        wMonth: month as u16,
        wDay: day as u16,
        wHour: (left / 3600) as u16,
        wMinute: (left / 60 % 60) as u16,
        wSecond: (left % 60) as u16,
        ..Default::default()
    }
}

fn seconds(t: &SYSTEMTIME) -> i64 {
    to_days(t.wYear as i64, t.wMonth as i64, t.wDay as i64) * DAY_SECONDS
        + t.wHour as i64 * 3600
        + t.wMinute as i64 * 60
        + t.wSecond as i64
}

/// How many seconds the local clock is ahead of UTC at a moment.
pub fn offset(utc: i64) -> i64 {
    let mut local = SYSTEMTIME::default();
    match unsafe { SystemTimeToTzSpecificLocalTime(None, &system_time(utc), &mut local) } {
        Ok(()) => seconds(&local) - utc,
        Err(_) => 0,
    }
}

fn date(utc: i64, pattern: PCWSTR) -> String {
    let t = system_time(utc + offset(utc));
    let mut text = [0u16; 80];
    let length = unsafe { GetDateFormatEx(PCWSTR::null(), Default::default(), Some(&t), pattern, Some(&mut text), None) };
    String::from_utf16_lossy(&text[..(length as usize).saturating_sub(1)])
}

pub fn time(utc: i64, with_seconds: bool) -> String {
    let t = system_time(utc + offset(utc));
    let mut text = [0u16; 80];
    let flags = if with_seconds { TIME_FORMAT_FLAGS(0) } else { TIME_NOSECONDS };
    let length = unsafe { GetTimeFormatEx(PCWSTR::null(), flags, Some(&t), PCWSTR::null(), Some(&mut text)) };
    String::from_utf16_lossy(&text[..(length as usize).saturating_sub(1)])
}

/// The order of the parts follows the window's language: Chinese and Japanese put the month first.
fn date_in(utc: i64, pattern: &'static str) -> String {
    let pattern = windows::core::HSTRING::from(crate::lang::tr(pattern));
    date(utc, PCWSTR(pattern.as_ptr()))
}

pub fn day(utc: i64) -> String {
    date_in(utc, "ddd d MMM")
}

pub fn day_and_year(utc: i64) -> String {
    date_in(utc, "ddd d MMM yyyy")
}

pub fn month(utc: i64) -> String {
    date_in(utc, "MMM yyyy")
}

/// The form that every spreadsheet reads.
pub fn plain(utc: i64) -> String {
    let t = system_time(utc + offset(utc));
    format!("{:04}-{:02}-{:02} {:02}:{:02}:{:02}", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_times_are_written() {
        let t = to_days(2026, 12, 18) * DAY_SECONDS + 3661;
        assert_eq!(seconds(&system_time(t)), t);
        assert!(offset(t).abs() <= 14 * 3600);
        assert_eq!(plain(t - offset(t)), "2026-12-18 01:01:01");
        for text in [time(t, true), time(t, false), day(t), day_and_year(t), month(t)] {
            assert!(text.len() > 3, "{text}");
        }
    }
}
