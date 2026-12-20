//! When a check of the top speed is due, and the speed its download came to: the same on Windows and on Linux.

use std::time::Duration;

pub const DOWNLOAD_BYTES: u64 = 50_000_000;
pub const LONGEST: Duration = Duration::from_secs(6);
pub const WINDOW: f64 = 0.4;
pub const RETRY: Duration = Duration::from_secs(10 * 60);

pub fn due(measured: i64, now: i64, every: u32, settled: bool, since: Duration) -> bool {
    let turn = |minute: i64| minute.div_euclid(every.max(1) as i64);
    // Windows sets the clock back by a moment now and then. That is not a new turn.
    let nudged = (1..10).contains(&(measured - now));
    (turn(now) != turn(measured) && !nudged) || (!settled && since >= RETRY)
}

/// A check that broke off after some data had arrived is not repeated until its next turn, so that the program
/// never fetches more by itself than one full download each time.
pub fn settles(top: Option<f64>, spent: u64) -> bool {
    top.is_some() || spent > 0
}

pub fn best_rate(samples: &[(f64, u64)], window: f64) -> Option<f64> {
    let rate = |a: (f64, u64), b: (f64, u64)| (b.1 - a.1) as f64 / (b.0 - a.0);
    let mut best: Option<f64> = None;
    let mut from = 0;
    for &now in samples {
        while from + 1 < samples.len() && now.0 - samples[from + 1].0 >= window {
            from += 1;
        }
        if now.0 - samples[from].0 >= window {
            let r = rate(samples[from], now);
            best = Some(best.map_or(r, |b| b.max(r)));
        }
    }
    let (first, last) = (*samples.first()?, *samples.last()?);
    best.or_else(|| (last.0 > first.0 && last.1 > first.1).then(|| rate(first, last)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_slow_start_does_not_drag_the_top_speed_down() {
        let samples = [(0.0, 0), (0.5, 10), (1.0, 110), (1.5, 210), (2.0, 220)];
        assert_eq!(best_rate(&samples, 0.5), Some(200.0));
    }

    #[test]
    fn a_download_shorter_than_the_window_still_counts() {
        assert_eq!(best_rate(&[(0.0, 0), (0.25, 100)], 0.5), Some(400.0));
    }

    #[test]
    fn a_check_is_due_when_its_turn_comes() {
        let minute = Duration::from_secs(60);
        let at = |day: i64, hour: i64, m: i64| day * 1440 + hour * 60 + m;
        assert!(!due(at(16, 11, 0), at(16, 11, 59), 60, true, minute * 59));
        assert!(due(at(16, 11, 59), at(16, 12, 0), 60, true, minute));
        assert!(due(at(16, 23, 10), at(17, 0, 0), 60, true, minute));
        assert!(!due(at(16, 11, 0), at(16, 11, 9), 60, false, minute * 9));
        assert!(due(at(16, 11, 0), at(16, 11, 10), 60, false, minute * 10));
        assert!(!due(at(16, 11, 10), at(16, 11, 14), 5, true, minute * 4));
        assert!(due(at(16, 11, 10), at(16, 11, 15), 5, true, minute * 5));
        assert!(!due(at(16, 1, 0), at(16, 23, 59), 1440, true, minute * 1379));
        assert!(due(at(16, 1, 0), at(17, 0, 0), 1440, true, minute * 1380));
        assert!(!due(at(16, 12, 0), at(16, 11, 59), 60, true, minute));
        assert!(due(at(16, 12, 0), at(16, 11, 0), 60, true, minute));
    }

    #[test]
    fn a_download_that_broke_off_waits_for_its_next_turn() {
        assert!(settles(Some(1.0), 50_000_000));
        assert!(settles(None, 1));
        assert!(!settles(None, 0));
    }

    #[test]
    fn nothing_downloaded_gives_no_figure() {
        assert_eq!(best_rate(&[(0.0, 0)], 0.5), None);
    }
}
