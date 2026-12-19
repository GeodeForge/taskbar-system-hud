#![cfg_attr(unix, allow(dead_code))]

use crate::dates::{months_before, DAY_SECONDS};
use crate::{read_number, save_number, Name, OWN_KEY};
use std::sync::Mutex;

pub const TOP_SPEED: Name = name!("ShowTopSpeed");
const EVERY: Name = name!("SpeedCheckMinutes");
const LOG: Name = name!("Logs");
const KEEP: Name = name!("LogKeep");
const KEEP_UNIT: Name = name!("LogKeepUnit");
const ARCHIVE: Name = name!("LogArchive");
const NAMES: Name = name!("LogNetworkNames");
const ARCHIVE_YEARS: Name = name!("LogArchiveYears");

/// How many years an archived day is kept, as Settings offers them; none means for good.
pub const ARCHIVE_YEARS_OFFERED: [u32; 3] = [1, 2, 5];

/// The most that a number box takes.
pub const MOST: u32 = 999;
const HOUR: u32 = 60;
const CHECK_MB: f64 = 50.0;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Term {
    Days,
    Months,
    Years,
}

impl Term {
    pub const ALL: [Term; 3] = [Term::Days, Term::Months, Term::Years];
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Choices {
    pub top_speed: bool,
    /// Minutes from one check of the top speed to the next.
    pub every: u32,
    pub log: bool,
    pub keep: u32,
    pub term: Term,
    pub archive: bool,
    /// Archived days are deleted this many years after they were moved there; 0 keeps them for good.
    pub archive_years: u32,
    pub names: bool,
    /// Somebody has saved how long logs are kept. Until then none is deleted, so that logs which outlived an
    /// uninstall are still there after the next install.
    pub decided: bool,
}

impl Choices {
    pub const FIRST: Choices = Choices {
        top_speed: false,
        every: HOUR,
        log: false,
        keep: 3,
        term: Term::Months,
        archive: false,
        archive_years: 0,
        names: true,
        decided: false,
    };

    /// `saved` gives the number under a name, if there is one. One that makes no sense counts as missing.
    fn from_saved(saved: impl Fn(Name) -> Option<u32>) -> Choices {
        let first = Choices::FIRST;
        let yes = |name, otherwise| saved(name).map_or(otherwise, |v| v == 1);
        Choices {
            top_speed: yes(TOP_SPEED, first.top_speed),
            every: saved(EVERY).filter(|m| (1..=MOST * HOUR).contains(m)).unwrap_or(first.every),
            log: yes(LOG, first.log),
            keep: saved(KEEP).filter(|k| (1..=MOST).contains(k)).unwrap_or(first.keep),
            term: saved(KEEP_UNIT).and_then(|u| Term::ALL.get(u as usize).copied()).unwrap_or(first.term),
            archive: yes(ARCHIVE, first.archive),
            archive_years: saved(ARCHIVE_YEARS).filter(|y| ARCHIVE_YEARS_OFFERED.contains(y)).unwrap_or(first.archive_years),
            names: yes(NAMES, first.names),
            decided: saved(KEEP).is_some_and(|k| (1..=MOST).contains(&k)) && saved(KEEP_UNIT).is_some_and(|u| u < 3),
        }
    }

    pub fn read() -> Choices {
        Choices::from_saved(|name| read_number(OWN_KEY, name))
    }

    pub fn save(&self) -> bool {
        let values = [
            (TOP_SPEED, self.top_speed as u32),
            (EVERY, self.every),
            (LOG, self.log as u32),
            (KEEP, self.keep),
            (KEEP_UNIT, self.term as u32),
            (ARCHIVE, self.archive as u32),
            (ARCHIVE_YEARS, self.archive_years),
            (NAMES, self.names as u32),
        ];
        values.into_iter().all(|(name, value)| save_number(name, value))
    }

    /// The first day whose archived log is still kept, when archived days are deleted after a time.
    pub fn archive_kept_from(&self, today: i64) -> Option<i64> {
        (self.archive && self.archive_years > 0).then(|| months_before(self.kept_from(today), self.archive_years as i64 * 12))
    }

    /// The first day whose log is still kept.
    pub fn kept_from(&self, today: i64) -> i64 {
        match self.term {
            Term::Days => today - self.keep as i64,
            Term::Months => months_before(today, self.keep as i64),
            Term::Years => months_before(today, self.keep as i64 * 12),
        }
    }
}

static NOW: Mutex<Choices> = Mutex::new(Choices::FIRST);

pub fn now() -> Choices {
    *NOW.lock().unwrap()
}

pub fn reload() {
    let fresh = Choices::read();
    *NOW.lock().unwrap() = fresh;
}

/// The number and whether it counts hours, as the person would have typed them.
pub fn in_hours(minutes: u32) -> (u32, bool) {
    if minutes % HOUR == 0 {
        (minutes / HOUR, true)
    } else {
        (minutes, false)
    }
}

pub fn in_minutes(number: u32, hours: bool) -> u32 {
    if hours {
        number * HOUR
    } else {
        number
    }
}

pub fn every_text(minutes: u32) -> String {
    match in_hours(minutes) {
        (1, true) => crate::lang::tr("every hour").into(),
        (1, false) => crate::lang::tr("every minute").into(),
        (n, true) => crate::lang::fill("every {0} hours", &[&n]),
        (n, false) => crate::lang::fill("every {0} minutes", &[&n]),
    }
}

/// What the checks can download in a day, if the device is on all day.
pub fn daily_data(minutes: u32) -> String {
    let mb = CHECK_MB * DAY_SECONDS as f64 / 60.0 / minutes.max(1) as f64;
    match mb {
        _ if mb >= 10_000.0 => format!("{:.0} GB", mb / 1000.0),
        _ if mb >= 1000.0 => format!("{:.1} GB", mb / 1000.0),
        _ => format!("{:.0} MB", mb.max(1.0)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dates::to_days;

    #[test]
    fn senseless_saved_numbers_fall_back() {
        assert_eq!(Choices::from_saved(|_| None), Choices::FIRST);
        let wild = Choices::from_saved(|_| Some(u32::MAX));
        assert_eq!((wild.every, wild.keep, wild.term), (60, 3, Term::Months));
        assert!(!wild.decided);
        assert_eq!((wild.log, wild.archive, wild.top_speed), (false, false, false));
        let chosen = |keep| Choices::from_saved(move |_| Some(keep)).decided;
        assert_eq!((chosen(1), chosen(0), chosen(1500)), (true, false, false));
        let zero = Choices::from_saved(|_| Some(0));
        assert_eq!((zero.every, zero.keep, zero.term), (60, 3, Term::Days));
    }

    #[test]
    fn minutes_and_hours_read_back_as_typed() {
        assert_eq!(in_hours(in_minutes(10, false)), (10, false));
        assert_eq!(in_hours(in_minutes(3, true)), (3, true));
        assert_eq!(in_hours(90), (90, false));
        assert_eq!([60, 1, 180, 15].map(every_text), ["every hour", "every minute", "every 3 hours", "every 15 minutes"]);
        assert_eq!([60, 10, 1, 1440].map(daily_data), ["1.2 GB", "7.2 GB", "72 GB", "50 MB"]);
    }

    #[test]
    fn logs_are_kept_for_the_chosen_time() {
        let today = to_days(2026, 12, 18);
        let from = |keep, term| Choices { keep, term, ..Choices::FIRST }.kept_from(today);
        assert_eq!(from(1, Term::Days), today - 1);
        assert_eq!(from(3, Term::Months), to_days(2026, 9, 18));
        assert_eq!(from(2, Term::Years), to_days(2024, 12, 18));
    }
}
