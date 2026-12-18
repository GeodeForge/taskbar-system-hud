//! The stretch of time that the graphs show: zooming, moving, and where the marks under it go.

use crate::dates::{from_days, to_days, DAY_SECONDS};

pub const SHORTEST: f64 = 120.0;
const HOUR: i64 = 3600;
const STEPS: [i64; 17] = [
    10, 30, 60, 120, 300, 600, 900, 1800, HOUR, 2 * HOUR, 3 * HOUR, 6 * HOUR, 12 * HOUR,
    DAY_SECONDS, 2 * DAY_SECONDS, 7 * DAY_SECONDS, 14 * DAY_SECONDS,
];
const MONTH_STEPS: [i64; 5] = [1, 3, 6, 12, 60];
const MONTH: f64 = 30.4 * DAY_SECONDS as f64;

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Span {
    pub from: f64,
    pub to: f64,
}

impl Span {
    pub fn long(&self) -> f64 {
        self.to - self.from
    }

    /// Keeps the span inside what there is to show. A span longer than that is set to all of it.
    pub fn inside(self, all: Span) -> Span {
        let long = self.long().clamp(SHORTEST, all.long().max(SHORTEST));
        let from = if all.long() <= long { all.to - long } else { self.from.clamp(all.from, all.to - long) };
        Span { from, to: from + long }
    }

    /// Makes the span `factor` times as long and leaves the moment `at` where it is on the screen.
    pub fn zoom(self, at: f64, factor: f64, all: Span) -> Span {
        let long = (self.long() * factor).clamp(SHORTEST, all.long().max(SHORTEST));
        let share = ((at - self.from) / self.long()).clamp(0.0, 1.0);
        let from = at - share * long;
        Span { from, to: from + long }.inside(all)
    }

    pub fn slide(self, seconds: f64, all: Span) -> Span {
        Span { from: self.from + seconds, to: self.to + seconds }.inside(all)
    }

    pub fn last(long: f64, all: Span) -> Span {
        Span { from: all.to - long, to: all.to }.inside(all)
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Marks {
    Seconds,
    Times,
    Days,
    Months,
}

/// The moments to mark, at most `most` of them, at round times of the local clock. `offset` gives the seconds that
/// the local clock is ahead of UTC at a moment.
pub fn marks(span: Span, most: usize, offset: impl Fn(i64) -> i64) -> (Marks, Vec<i64>) {
    let most = most.max(1);
    let (from, to) = (span.from as i64, span.to as i64);
    let local = |utc: i64| utc + offset(utc);
    // The clock may be put forward or back in between, so the second look uses the offset near the mark itself.
    let utc = |time: i64| time - offset(time - offset(time));
    let inside = |t: &i64| (from..=to).contains(t);
    if let Some(step) = STEPS.into_iter().find(|s| span.long() / *s as f64 <= most as f64) {
        // Weeks begin on a Monday; 1970-01-05 was one.
        let shift = if step >= 7 * DAY_SECONDS { 4 * DAY_SECONDS } else { 0 };
        let first = (local(from) - shift).div_euclid(step) * step + shift;
        let last = local(to) + step;
        let found = (0..).map(|i| first + i * step).take_while(|t| *t <= last).map(utc).filter(inside).collect();
        let kind = match step {
            s if s < 60 => Marks::Seconds,
            s if s < DAY_SECONDS => Marks::Times,
            _ => Marks::Days,
        };
        return (kind, found);
    }
    let step = MONTH_STEPS.into_iter().find(|s| span.long() / (*s as f64 * MONTH) <= most as f64).unwrap_or(120);
    let (year, month, _) = from_days(local(from).div_euclid(DAY_SECONDS));
    let first = (year * 12 + month - 1).div_euclid(step) * step;
    let found = (0..)
        .map(|i| first + i * step)
        .map(|count| utc(to_days(count.div_euclid(12), count.rem_euclid(12) + 1, 1) * DAY_SECONDS))
        .take_while(|t| *t <= to)
        .filter(inside)
        .collect();
    (Marks::Months, found)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: Span = Span { from: 1000.0, to: 101_000.0 };

    #[test]
    fn zooming_leaves_the_moment_under_the_pointer_in_place() {
        let s = Span { from: 20_000.0, to: 40_000.0 };
        let near = s.zoom(25_000.0, 0.5, ALL);
        assert_eq!(near, Span { from: 22_500.0, to: 32_500.0 });
        let back = near.zoom(25_000.0, 2.0, ALL);
        assert!((back.from - s.from).abs() < 1e-6 && (back.to - s.to).abs() < 1e-6);
    }

    #[test]
    fn the_span_stays_inside_the_log() {
        let s = Span { from: 20_000.0, to: 40_000.0 };
        assert_eq!(s.zoom(30_000.0, 100.0, ALL), ALL);
        assert_eq!(s.zoom(30_000.0, 0.0, ALL).long(), SHORTEST);
        assert_eq!(s.slide(1e9, ALL), Span { from: 81_000.0, to: 101_000.0 });
        assert_eq!(s.slide(-1e9, ALL), Span { from: 1000.0, to: 21_000.0 });
        let short = Span { from: 50.0, to: 60.0 };
        assert_eq!(s.inside(short).to, 60.0);
        assert_eq!(s.inside(short).long(), SHORTEST);
        assert_eq!(Span::last(500.0, ALL), Span { from: 100_500.0, to: 101_000.0 });
    }

    #[test]
    fn marks_fall_on_round_local_times() {
        let east = |_| 8 * HOUR;
        let noon = to_days(2026, 12, 18) as f64 * DAY_SECONDS as f64 + 12.0 * HOUR as f64;
        let (kind, found) = marks(Span { from: noon, to: noon + 6.2 * HOUR as f64 }, 8, east);
        assert_eq!((kind, found.len()), (Marks::Times, 7));
        assert!(found.iter().all(|t| t % HOUR == 0));
        let (kind, found) = marks(Span { from: noon, to: noon + 6.0 * 86_400.0 }, 8, east);
        assert_eq!((kind, found.len()), (Marks::Days, 6));
        assert!(found.iter().all(|t| (t + 8 * HOUR) % DAY_SECONDS == 0));
        let (_, found) = marks(Span { from: noon, to: noon + 50.0 * 86_400.0 }, 8, east);
        assert!(found.iter().all(|t| ((t + 8 * HOUR) / DAY_SECONDS) % 7 == 4), "Mondays");
        let (kind, found) = marks(Span { from: noon, to: noon + 360.0 * 86_400.0 }, 12, east);
        assert_eq!((kind, found.len()), (Marks::Months, 12));
        assert!(found.iter().all(|t| from_days((t + 8 * HOUR) / DAY_SECONDS).2 == 1));
        for days in [0.01, 0.3, 2.0, 20.0, 100.0, 1000.0, 9000.0] {
            let count = marks(Span { from: noon, to: noon + days * 86_400.0 }, 6, east).1.len();
            assert!((1..=8).contains(&count), "{days}: {count}");
        }
    }

    #[test]
    fn a_day_with_a_clock_change_still_begins_at_midnight() {
        // Put forward an hour at 01:00 UTC on 2026-03-29, as in Berlin.
        let change = to_days(2026, 3, 29) * DAY_SECONDS + HOUR;
        let berlin = |t| if t < change { HOUR } else { 2 * HOUR };
        let from = (to_days(2026, 3, 27) * DAY_SECONDS) as f64;
        let (_, found) = marks(Span { from, to: from + 5.0 * 86_400.0 }, 6, berlin);
        assert!(found.iter().all(|t| (t + berlin(*t)) % DAY_SECONDS == 0), "{found:?}");
    }
}
