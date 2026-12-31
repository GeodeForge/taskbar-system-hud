//! When a check of the top speed is due, when its download has gone on for long enough, and the speed it came to: the
//! same on Windows and on Linux.

use std::net::IpAddr;
use std::time::Duration;

/// The most that one check downloads. Only a line that is still getting faster after the first piece comes to it.
pub const MOST_BYTES: u64 = 150_000_000;
/// It is asked for in pieces: the server gives 75 MB at a time and refuses 100.
pub const PIECE: u64 = 75_000_000;
pub const LONGEST: Duration = Duration::from_secs(8);
/// The top speed is the best average over this many seconds.
const WINDOW: f64 = 0.4;
/// No check is over sooner than this, unless the download is.
pub const LEAST: f64 = 0.9;
/// A steady line is level once its best has not grown for this long; one that wavers is watched for longer, since its
/// best may be still to come.
const LEVEL: f64 = 0.4;
/// Some lines, above all mobile ones, get faster after a second or two. Until this much time or data is spent the
/// check goes on, since on such a line that costs little.
const SURE: f64 = 2.2;
const SURE_BYTES: u64 = 40_000_000;
const LEVEL_WAVERING: f64 = 2.0;
const GROWS: f64 = 1.03;
/// A tenth of a second below this part of the fastest one before it shows that the line wavers.
const DIPS: f64 = 0.75;
const TENTH: f64 = 0.1;
pub const RETRY: Duration = Duration::from_secs(10 * 60);

pub fn due(measured: i64, now: i64, every: u32, settled: bool, since: Duration) -> bool {
    let turn = |minute: i64| minute.div_euclid(every.max(1) as i64);
    // Windows sets the clock back by a moment now and then. That is not a new turn.
    let nudged = (1..10).contains(&(measured - now));
    (turn(now) != turn(measured) && !nudged) || (!settled && since >= RETRY)
}

/// A check that broke off after some data had arrived is not repeated until its next turn, so that the program
/// never fetches more by itself than one check each time.
pub fn settles(top: Option<f64>, spent: u64) -> bool {
    top.is_some() || spent > 0
}

/// One check while it runs. Tried on whole 75 MB downloads over a real line, from 230 to 375 Mbit/s and wavering, and
/// on made-up curves (see the tests).
pub struct Check {
    samples: Vec<(f64, u64)>,
    /// The first sample of the window that ends now.
    from: usize,
    best: f64,
    /// The best so far at each sample.
    bests: Vec<(f64, f64)>,
    tenth: (f64, u64),
    fastest_tenth: f64,
    wavers: bool,
}

impl Check {
    pub fn new() -> Check {
        Check { samples: vec![(0.0, 0)], from: 0, best: 0.0, bests: Vec::new(), tenth: (0.0, 0), fastest_tenth: 0.0, wavers: false }
    }

    /// Takes how many bytes had come after so many seconds. Says whether the speed is level, so that the check is over.
    pub fn add(&mut self, at: f64, total: u64) -> bool {
        self.samples.push((at, total));
        while at - self.samples[self.from + 1].0 >= WINDOW {
            self.from += 1;
        }
        let (since, before) = self.samples[self.from];
        if at - since >= WINDOW {
            self.best = self.best.max((total - before) as f64 / (at - since));
        }
        self.bests.push((at, self.best));
        if at - self.tenth.0 >= TENTH {
            let rate = (total - self.tenth.1) as f64 / (at - self.tenth.0);
            self.wavers |= rate < self.fastest_tenth * DIPS;
            self.fastest_tenth = self.fastest_tenth.max(rate);
            self.tenth = (at, total);
        }
        // Past the first piece, only a line that still gets faster is worth more data.
        let level = if self.wavers && total < PIECE { LEVEL_WAVERING } else { LEVEL };
        let then = self.bests.iter().rfind(|b| b.0 <= at - level).map_or(0.0, |b| b.1);
        at >= LEAST && (at >= SURE || total >= SURE_BYTES) && then > 0.0 && self.best <= then * GROWS
    }

    /// The top speed in bytes a second.
    pub fn top(&self) -> Option<f64> {
        best_rate(&self.samples, WINDOW)
    }
}

/// Raises the top speed by the person's own downloads, which cost no extra data.
#[derive(Default)]
pub struct Learner {
    seconds: u32,
    least: f64,
}

impl Learner {
    /// Takes what came in this second. Three seconds in a row above the top speed give a new one, the slowest of the
    /// three. `near` says whether anything may be coming from a device nearby, such as a file from a NAS, which says
    /// nothing about the line to the internet; it is asked only when it matters.
    pub fn look(&mut self, top: Option<f64>, down: Option<f64>, near: impl Fn() -> bool) -> Option<f64> {
        let fast = top.zip(down).filter(|(top, down)| *down > top * GROWS).map(|(_, down)| down);
        let Some(down) = fast.filter(|_| !near()) else {
            *self = Learner::default();
            return None;
        };
        self.least = if self.seconds == 0 { down } else { self.least.min(down) };
        self.seconds += 1;
        (self.seconds >= 3).then(|| std::mem::take(self).least)
    }
}

/// Whether an address is one in the home or the office, or on a private network such as Tailscale's, and not out on the
/// internet.
pub fn is_near(address: IpAddr) -> bool {
    match address {
        IpAddr::V4(a) => {
            let [one, two, ..] = a.octets();
            a.is_private() || a.is_link_local() || (one == 100 && (64..128).contains(&two))
        }
        IpAddr::V6(a) => match a.to_ipv4_mapped() {
            Some(a) => is_near(a.into()),
            None => matches!(a.segments()[0] & 0xffc0, 0xfe80) || a.segments()[0] & 0xfe00 == 0xfc00,
        },
    }
}

/// The other end as `is_near` should take it: one in the same IPv6 network as this end is in the same home, though its
/// address is one of the internet's.
pub fn seen_from(here: IpAddr, there: IpAddr) -> IpAddr {
    match (here, there) {
        (IpAddr::V6(a), IpAddr::V6(b)) if a.to_ipv4_mapped().is_none() && a.segments()[..4] == b.segments()[..4] => std::net::Ipv6Addr::new(0xfe80, 0, 0, 0, 0, 0, 0, 1).into(),
        _ => there,
    }
}

/// Whether an open connection may bring much from nearby: all but name lookups, the control of a Chromecast, and the
/// meters' own readings, whose ports are `ours`.
pub fn may_bring(remote: IpAddr, ports: [u16; 2], ours: &[u16]) -> bool {
    is_near(remote) && !ports.iter().any(|p| matches!(p, 53 | 8009) || ours.contains(p))
}

fn best_rate(samples: &[(f64, u64)], window: f64) -> Option<f64> {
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
    fn a_nas_by_its_global_address_is_near_and_a_late_climb_is_waited_for() {
        let ip = |t: &str| -> IpAddr { t.parse().unwrap() };
        assert!(is_near(seen_from(ip("2001:db8:1:2::5"), ip("2001:db8:1:2::9"))));
        assert!(!is_near(seen_from(ip("2001:db8:1:2::5"), ip("2001:db8:1:3::9"))));
        assert!(!is_near(seen_from(ip("::ffff:192.168.1.5"), ip("::ffff:8.8.8.8"))));
        for late in [1.0, 1.5, 2.0] {
            let (_, _, top) = run(|t| if t < late { 60.0 } else { 300.0 });
            assert!(top > 290.0, "{late}: {top}");
        }
    }

    #[test]
    fn the_slow_start_does_not_drag_the_top_speed_down() {
        let samples = [(0.0, 0), (0.5, 10), (1.0, 110), (1.5, 210), (2.0, 220)];
        assert_eq!(best_rate(&samples, 0.5), Some(200.0));
    }

    /// A made-up download: a sample every hundredth of a second at the speed `rate` gives for the time, until the check
    /// says that it is over. The time, the bytes and the top speed it came to.
    fn run(rate: impl Fn(f64) -> f64) -> (f64, f64, f64) {
        let (mut check, mut total) = (Check::new(), 0.0);
        for i in 1..=(LONGEST.as_millis() as usize / 10) {
            let at = i as f64 / 100.0;
            total += rate(at - 0.005) / 100.0;
            if check.add(at, total as u64) || total >= MOST_BYTES as f64 {
                return (at, total, check.top().unwrap());
            }
        }
        (LONGEST.as_secs_f64(), total, check.top().unwrap())
    }

    const MBIT: f64 = 125_000.0;

    /// A line that takes `climb` seconds to its full speed.
    fn climbs(full: f64, climb: f64) -> impl Fn(f64) -> f64 {
        move |t| full * (t / climb).min(1.0).powf(1.5)
    }

    #[test]
    fn a_steady_line_is_over_soon_and_a_fast_one_gets_what_it_needs() {
        // 120 Mbit/s in about 30 MB, where every check used to take 50.
        let (at, bytes, top) = run(climbs(120.0 * MBIT, 0.3));
        assert!(bytes < 31e6 && at < 2.3 && top > 119.0 * MBIT, "{at} s, {bytes} bytes, {top}");
        let (_, bytes, top) = run(climbs(8.0 * MBIT, 0.2));
        assert!(bytes < 2.4e6 && top > 7.9 * MBIT);
        // A real line on a quiet day: 590 Mbit/s after a climb of two seconds.
        let (_, bytes, top) = run(climbs(590.0 * MBIT, 2.0));
        assert!(bytes < 110e6 && top > 0.97 * 590.0 * MBIT, "{bytes} bytes, {top}");
        let (_, bytes, top) = run(climbs(940.0 * MBIT, 1.8));
        assert!(bytes <= 151.5e6 && top > 0.95 * 940.0 * MBIT, "{bytes} bytes, {top}");
    }

    #[test]
    fn a_line_that_wavers_or_stalls_is_watched_for_longer() {
        // A mobile line that swings between a third and all of 120 Mbit/s, and gives its best only after two seconds.
        let swings = |t: f64| 120.0 * MBIT * if (2.2..2.8).contains(&t) { 1.0 } else if (t * 4.0) as u32 % 2 == 0 { 0.65 } else { 0.35 };
        let (at, bytes, top) = run(swings);
        assert!(at > 2.8 && bytes < 60e6 && top > 119.0 * MBIT, "{at} s, {bytes} bytes, {top}");
        // One that stops for half a second on its way up is not taken at its speed before the stop.
        let climb = climbs(590.0 * MBIT, 2.0);
        let (_, _, top) = run(move |t| if t < 1.0 { climb(t) } else if t < 1.5 { 0.0 } else { climb(t - 0.5) });
        assert!(top > 0.95 * 590.0 * MBIT, "{top}");
    }

    /// Curves that speed.rs recorded from a real line: the check comes within 5% of what the whole 75 MB gives.
    #[test]
    #[ignore = "reads the curves in the folder TRACES"]
    fn recorded_curves_read_the_same() {
        for entry in std::fs::read_dir(std::env::var("TRACES").unwrap()).unwrap() {
            let text = std::fs::read_to_string(entry.unwrap().path()).unwrap();
            let all: Vec<(f64, u64)> = text.lines().filter_map(|l| l.split_once(' ')).map(|(t, b)| (t.parse().unwrap(), b.parse().unwrap())).collect();
            let mut check = Check::new();
            let end = all[1..].iter().find(|s| check.add(s.0, s.1)).unwrap_or(all.last().unwrap());
            let (top, whole) = (check.top().unwrap(), best_rate(&all, WINDOW).unwrap());
            println!("{:.2} s, {:.1} MB: {:.0} of {:.0} Mbit/s, {:.3}", end.0, end.1 as f64 / 1e6, top / MBIT, whole / MBIT, top / whole);
        }
    }

    #[test]
    fn the_persons_own_download_raises_the_top_speed() {
        let mut l = Learner::default();
        let far = || false;
        let looks: Vec<_> = [130.0, 125.0, 140.0, 90.0, 130.0, 130.0].map(|d| l.look(Some(100.0), Some(d), far)).into();
        assert_eq!(looks, [None, None, Some(125.0), None, None, None]);
        // Not a burst, not by a hair, not without a figure to raise, and not a file from the NAS.
        for (top, down, near) in [(Some(100.0), Some(102.0), false), (None, Some(500.0), false), (Some(100.0), None, false), (Some(100.0), Some(500.0), true)] {
            let mut l = Learner::default();
            assert!((0..5).all(|_| l.look(top, down, || near).is_none()), "{top:?} {down:?} {near}");
        }
    }

    #[test]
    fn a_device_nearby_is_told_from_the_internet() {
        let near = |a: &str| is_near(a.parse().unwrap());
        for a in ["192.168.1.20", "10.0.0.4", "172.20.1.1", "169.254.3.3", "100.64.0.5", "100.127.0.1", "fe80::1", "fd7a:115c:a1e0::1", "::ffff:192.168.1.20"] {
            assert!(near(a), "{a}");
        }
        for a in ["1.1.1.1", "100.128.0.1", "172.32.0.1", "127.0.0.1", "2606:4700::1111", "::1"] {
            assert!(!near(a), "{a}");
        }
        let brings = |ports| may_bring("192.168.1.20".parse().unwrap(), ports, &[8770]);
        assert!(brings([50000, 445]) && !brings([50000, 8009]) && !brings([50000, 8770]) && !brings([8770, 50000]));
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
        assert!(settles(Some(1.0), MOST_BYTES));
        assert!(settles(None, 1));
        assert!(!settles(None, 0));
    }

    #[test]
    fn nothing_downloaded_gives_no_figure() {
        assert_eq!(best_rate(&[(0.0, 0)], 0.5), None);
    }
}
