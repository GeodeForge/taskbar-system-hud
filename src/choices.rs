#![cfg_attr(unix, allow(dead_code))]

use crate::dates::months_before;
use crate::{read_number, save_number, Name, OWN_KEY};
use std::sync::Mutex;

pub const TOP_SPEED: Name = name!("ShowTopSpeed");
const EVERY: Name = name!("SpeedCheckMinutes");
pub const LOG: Name = name!("Logs");
const KEEP: Name = name!("LogArchiveFor");
const KEEP_UNIT: Name = name!("LogArchiveForUnit");
pub const NAMES: Name = name!("LogNetworkNames");
/// How versions before 1.2.0 saved it: a time in the log, then perhaps an archive for some years, or 0 for good. They
/// are read while the two above are missing, and never written, so an older version still finds them.
const OLD_KEEP: Name = name!("LogKeep");
const OLD_UNIT: Name = name!("LogKeepUnit");
const OLD_ARCHIVE: Name = name!("LogArchive");
const OLD_YEARS: Name = name!("LogArchiveYears");
const OLD_OFFERED: [u32; 3] = [1, 2, 5];

/// The longest a day is kept, in years.
pub const LONGEST: u32 = 10;

/// The most that a number box for a time between checks takes.
pub const MOST: u32 = 999;
const HOUR: u32 = 60;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Term {
    Days,
    Months,
    Years,
}

impl Term {
    pub const ALL: [Term; 3] = [Term::Days, Term::Months, Term::Years];

    /// The longest a day is kept, in this unit.
    pub fn most(self) -> u32 {
        LONGEST * [365, 12, 1][self as usize]
    }

    fn of(unit: u32) -> Option<Term> {
        Term::ALL.get(unit as usize).copied()
    }
}

/// The one time that an older version's two come to, and whether it had to be cut to the longest there is now.
/// `archive` holds the years after the first time, 0 for good; none if days were deleted then. Never shorter than it
/// was, but for that cut.
fn joined(keep: u32, term: Term, archive: Option<u32>) -> (u32, Term, bool) {
    match archive {
        Some(0) => (LONGEST, Term::Years, true),
        years => {
            let whole = keep + years.unwrap_or(0) * [366, 12, 1][term as usize];
            (whole.min(term.most()), term, whole > term.most())
        }
    }
}

fn saved_before(saved: &impl Fn(Name) -> Option<u32>) -> Option<(u32, Term, bool)> {
    let keep = saved(OLD_KEEP).filter(|k| (1..=MOST).contains(k))?;
    let term = Term::of(saved(OLD_UNIT)?)?;
    let years = saved(OLD_YEARS).filter(|y| OLD_OFFERED.contains(y)).unwrap_or(0);
    Some(joined(keep, term, (saved(OLD_ARCHIVE) == Some(1)).then_some(years)))
}

fn saved_now(saved: &impl Fn(Name) -> Option<u32>) -> Option<(u32, Term)> {
    time_of(saved(KEEP), saved(KEEP_UNIT))
}

/// The time that a saved number and its unit come to.
fn time_of(keep: Option<u32>, unit: Option<u32>) -> Option<(u32, Term)> {
    // On Linux a person may write the number alone; it counts years then, as the settings file says.
    let keep = keep.filter(|k| *k > 0)?;
    let term = unit.map_or(Some(Choices::FIRST.term), Term::of)?;
    Some((keep.min(term.most()), term))
}

/// Whether days that an older version was to keep for longer are now kept for the longest there is.
#[cfg(windows)]
pub fn was_cut() -> bool {
    let saved = |name| read_number(OWN_KEY, name);
    saved_now(&saved).is_none() && saved_before(&saved).is_some_and(|b| b.2)
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Choices {
    pub top_speed: bool,
    /// Minutes from one check of the top speed to the next.
    pub every: u32,
    pub log: bool,
    /// Days are deleted after this time.
    pub keep: u32,
    pub term: Term,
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
        keep: 1,
        term: Term::Years,
        names: true,
        decided: false,
    };

    /// `saved` gives the number under a name, if there is one. One that makes no sense counts as missing.
    fn from_saved(saved: impl Fn(Name) -> Option<u32>) -> Choices {
        let first = Choices::FIRST;
        let yes = |name, otherwise| saved(name).map_or(otherwise, |v| v == 1);
        let kept = saved_now(&saved).or_else(|| saved_before(&saved).map(|(keep, term, _)| (keep, term)));
        Choices {
            top_speed: yes(TOP_SPEED, first.top_speed),
            every: saved(EVERY).filter(|m| (1..=MOST * HOUR).contains(m)).unwrap_or(first.every),
            log: yes(LOG, first.log),
            keep: kept.map_or(first.keep, |k| k.0),
            term: kept.map_or(first.term, |k| k.1),
            names: yes(NAMES, first.names),
            decided: kept.is_some(),
        }
    }

    #[cfg(windows)]
    pub fn read() -> Choices {
        Choices::from_saved(|name| read_number(OWN_KEY, name))
    }

    #[cfg(unix)]
    pub fn read() -> Choices {
        Choices::from_saved(crate::linux::numbers())
    }

    pub fn save(&self) -> bool {
        self.save_by(crate::dates::day_of(crate::dates::now()), &|name| read_number(OWN_KEY, name), &mut save_number)
    }

    /// Two numbers say how long days are kept, and a write that fails or a stop between them leaves the one from before beside
    /// the new one: "1 year" on its way to "30 days" would be "1 day". So the one is written first that leaves the longer time
    /// in between, and that is never shorter than both the time before and the new one.
    fn save_by(&self, today: i64, saved: &impl Fn(Name) -> Option<u32>, write: &mut impl FnMut(Name, u32) -> bool) -> bool {
        let (number, unit) = ((KEEP, self.keep), (KEEP_UNIT, self.term as u32));
        // Where the two make no time, what was so before stands, and with nothing before no day is deleted.
        let between = |keep, unit| time_of(keep, unit).map_or(i64::MIN, |(keep, term)| Choices { keep, term, ..*self }.kept_from(today));
        let number_first = between(Some(number.1), saved(KEEP_UNIT)) < between(saved(KEEP), Some(unit.1));
        let (first, second) = if number_first { (number, unit) } else { (unit, number) };
        let values = [(TOP_SPEED, self.top_speed as u32), (EVERY, self.every), (LOG, self.log as u32), first, second, (NAMES, self.names as u32)];
        values.into_iter().all(|(name, value)| write(name, value))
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

/// What checks of so many bytes download in a day, if the device is on all day.
#[cfg(any(windows, test))]
pub fn daily_data(minutes: u32, bytes: u64) -> String {
    let mb = bytes as f64 / 1e6 * crate::dates::DAY_SECONDS as f64 / 60.0 / minutes.max(1) as f64;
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
        assert_eq!((wild.every, wild.keep, wild.term), (60, 1, Term::Years));
        assert!(!wild.decided);
        assert_eq!((wild.log, wild.top_speed), (false, false));
        let zero = Choices::from_saved(|_| Some(0));
        assert_eq!((zero.every, zero.keep, zero.term, zero.decided), (60, 1, Term::Years, false));
    }

    /// What is saved under the names given.
    fn from(saved: &[(&str, u32)]) -> Choices {
        Choices::from_saved(|name| {
            #[cfg(windows)]
            let name = unsafe { name.to_string().unwrap() };
            saved.iter().find(|(n, _)| **n == *name).map(|s| s.1)
        })
    }

    /// Whatever time is chosen after whatever other, a stop after any of the writes leaves a time that is no shorter than both.
    #[test]
    fn a_choice_that_is_saved_by_half_keeps_no_day_shorter() {
        let today = to_days(2026, 12, 30);
        let times: Vec<Choices> = [(1, Term::Days), (30, Term::Days), (3650, Term::Days), (1, Term::Months), (18, Term::Months), (1, Term::Years), (10, Term::Years)]
            .map(|(keep, term)| Choices { keep, term, decided: true, ..Choices::FIRST })
            .into();
        let said = |name: Name| {
            #[cfg(windows)]
            let name = unsafe { name.to_string().unwrap() };
            name.to_string()
        };
        let read = |held: &std::collections::HashMap<String, u32>| Choices::from_saved(|name| held.get(&said(name)).copied());
        for before in times.iter().map(Some).chain([None]) {
            for new in &times {
                for stop in 0..=6 {
                    let mut held = std::collections::HashMap::new();
                    if let Some(before) = before {
                        assert!(before.save_by(today, &|_| None, &mut |name, value| held.insert(said(name), value).is_none()));
                    }
                    let old = held.clone();
                    let mut left = stop;
                    let whole = new.save_by(today, &|name| old.get(&said(name)).copied(), &mut |name, value| {
                        left -= 1;
                        left >= 0 && { held.insert(said(name), value); true }
                    });
                    let now = read(&held);
                    assert_eq!(whole, stop == 6);
                    let limit = before.map_or(i64::MIN, |b| b.kept_from(today)).max(new.kept_from(today));
                    assert!(!now.decided || now.kept_from(today) <= limit, "{before:?} to {new:?}, stopped after {stop}: {now:?}");
                    assert!(stop < 5 || (now.keep, now.term, now.decided) == (new.keep, new.term, true));
                }
            }
        }
    }

    /// Each of the five choices of 1.1.0 becomes one time that is no shorter, up to ten years.
    #[test]
    fn the_five_old_choices_become_one_time() {
        let old = |keep, unit, archive, years| {
            let c = from(&[("LogKeep", keep), ("LogKeepUnit", unit), ("LogArchive", archive), ("LogArchiveYears", years)]);
            assert!(c.decided);
            (c.keep, c.term)
        };
        assert_eq!(old(3, 1, 0, 0), (3, Term::Months), "delete it");
        assert_eq!(old(3, 1, 1, 0), (10, Term::Years), "for good");
        assert_eq!(old(3, 1, 1, 1), (15, Term::Months));
        assert_eq!(old(10, 0, 1, 2), (742, Term::Days));
        assert_eq!(old(1, 2, 1, 5), (6, Term::Years));
        // Longer than ten years is ten years.
        assert_eq!((old(999, 2, 0, 0), old(8, 2, 1, 5), old(999, 1, 0, 0)), ((10, Term::Years), (10, Term::Years), (120, Term::Months)));
        assert_eq!(old(999, 0, 1, 5), (2829, Term::Days));
        // The years of an archive that was turned off do not count.
        assert_eq!(old(10, 0, 0, 5), (10, Term::Days));
        // For every one of them, no day that 1.1.0 still kept is past its time now, but for the ten years.
        let today = to_days(2026, 12, 24);
        for (unit, term) in Term::ALL.into_iter().enumerate() {
            for keep in [1, 2, 7, 30, 100] {
                for years in [1, 2, 5] {
                    let first = Choices { keep, term, ..Choices::FIRST }.kept_from(today);
                    let then = months_before(first, years as i64 * 12).max(today - 3650);
                    let c = from(&[("LogKeep", keep), ("LogKeepUnit", unit as u32), ("LogArchive", 1), ("LogArchiveYears", years)]);
                    assert!(c.kept_from(today) <= then, "{keep} {term:?} and {years} years");
                }
            }
        }
    }

    #[test]
    fn a_new_choice_counts_before_an_old_one_and_is_ten_years_at_most() {
        let c = from(&[("LogKeep", 3), ("LogKeepUnit", 0), ("LogArchive", 1), ("LogArchiveFor", 2), ("LogArchiveForUnit", 1)]);
        assert_eq!((c.keep, c.term, c.decided), (2, Term::Months, true));
        for (unit, term, most) in [(0, Term::Days, 3650), (1, Term::Months, 120), (2, Term::Years, 10)] {
            let c = from(&[("LogArchiveFor", 999_999), ("LogArchiveForUnit", unit)]);
            assert_eq!((c.keep, c.term), (most, term));
        }
        assert!(joined(1, Term::Days, Some(0)).2 && joined(11, Term::Years, None).2 && !joined(10, Term::Years, None).2);
    }

    #[test]
    fn minutes_and_hours_read_back_as_typed() {
        assert_eq!(in_hours(in_minutes(10, false)), (10, false));
        assert_eq!(in_hours(in_minutes(3, true)), (3, true));
        assert_eq!(in_hours(90), (90, false));
        assert_eq!([60, 1, 180, 15].map(every_text), ["every hour", "every minute", "every 3 hours", "every 15 minutes"]);
        assert_eq!([60, 10, 1, 1440].map(|m| daily_data(m, 50_000_000)), ["1.2 GB", "7.2 GB", "72 GB", "50 MB"]);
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
