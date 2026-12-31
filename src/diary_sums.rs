//! What the diary says when it is added up: how long updates or a restart have waited, when a drive will be full, how
//! often and how long something did not answer, and from the log itself how busy a computer was. Figures, not advice:
//! where they do not carry an answer, none is given.

use crate::dates::{day_of, DAY_SECONDS};
use crate::diary::{of_target, Kind, Line, What};
use crate::pack::{to_percent, to_watts, CPU, GPU, NONE, RAM, STEP, WATTS};
use std::collections::{BTreeMap, HashMap, HashSet};

/// The names that computers had before a moment, each with the one it has at the end of these lines.
pub fn renamed(lines: &[Line], since: i64) -> HashMap<String, String> {
    let mut now: HashMap<String, String> = HashMap::new();
    for l in lines.iter().rev().filter(|l| l.what == What::Named && l.at >= since) {
        let last = now.get(&l.about).unwrap_or(&l.about).clone();
        now.insert(l.who.clone(), last);
    }
    now
}

/// For each line the name that its computer has at the end of them.
fn last_names(lines: &[Line]) -> Vec<String> {
    let mut now: HashMap<&str, String> = HashMap::new();
    let mut names = vec![String::new(); lines.len()];
    for (i, l) in lines.iter().enumerate().rev() {
        if l.what == What::Named {
            let last = now.get(l.about.as_str()).cloned().unwrap_or_else(|| l.about.clone());
            now.insert(&l.who, last);
        }
        names[i] = now.get(l.who.as_str()).cloned().unwrap_or_else(|| l.who.clone());
    }
    names
}

/// The lines with each computer under the name it has at their end, so that the sums go by the computer.
pub fn followed(lines: &[Line]) -> Vec<Line> {
    lines.iter().zip(last_names(lines)).map(|(l, who)| Line { who, ..l.clone() }).collect()
}

/// Which lines are of the computers that are wanted, by any name that they had in this time.
pub fn of(lines: &[Line], wanted: &dyn Fn(&str) -> bool) -> Vec<bool> {
    let names = last_names(lines);
    let theirs: HashSet<&String> = lines.iter().zip(&names).filter(|(l, last)| wanted(&l.who) || wanted(last)).map(|(_, last)| last).collect();
    names.iter().map(|n| theirs.contains(n)).collect()
}

/// What was so at a moment, by the lines before it: all that had begun and was not over, each with its newest figures.
pub fn standing(lines: &[Line], at: i64) -> Vec<Line> {
    let key = |l: &Line| (l.who.clone(), l.kind, l.about.clone());
    let lines = || lines.iter().filter(|l| l.at < at);
    // An end can have an earlier time than the line that says it goes on.
    let over: HashSet<(Key, i64)> = lines().filter(|l| matches!(l.what, What::Ended | What::Gone)).filter_map(|l| Some((key(l), l.figure("since")?))).collect();
    let mut all: BTreeMap<Key, Line> = BTreeMap::new();
    for l in lines() {
        match l.what {
            What::Began | What::Found | What::Still => {
                let since = l.figure("since").unwrap_or(l.at);
                if !over.contains(&(key(l), since)) {
                    let figures = l.figures.iter().filter(|f| f.0 != "since").cloned().collect();
                    all.insert(key(l), Line { what: What::Still, figures, ..l.clone() }.with("since", since));
                }
            }
            What::Changed | What::Space => {
                let Some(o) = all.get_mut(&key(l)) else { continue };
                // One that has no count says that it is not known any more.
                o.figures.retain(|f| l.figure(&f.0).is_none() && !(f.0 == "count" && l.what == What::Space) || f.0 == "since");
                o.figures.extend(l.figures.iter().filter(|f| f.0 != "since").cloned());
            }
            _ => {}
        }
    }
    all.into_values().collect()
}

/// One time in which something did not answer. `out` is for how long it was seen not to, in seconds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Outage {
    pub from: i64,
    /// None while it goes on.
    pub to: Option<i64>,
    pub out: i64,
}

/// All of them for one computer, router, device or the internet.
#[derive(Clone, Debug, PartialEq)]
pub struct Outages {
    /// Which computer looked, or which one was silent.
    pub who: String,
    pub kind: Kind,
    pub about: String,
    pub count: i64,
    pub out: i64,
    pub longest: i64,
    /// By the time; those that came too close together for a line each are only counted.
    pub each: Vec<Outage>,
    /// On how many days it answered, or was known not to.
    pub days: usize,
    /// For how long this computer was looking and could not know whether it answers, in seconds.
    pub unknown: i64,
}

fn can_be_out(kind: Kind) -> bool {
    matches!(kind, Kind::Silent | Kind::Router | Kind::Internet | Kind::Device)
}

/// How much of `from..to` lies in `a..b`.
fn within(from: i64, to: i64, a: i64, b: i64) -> i64 {
    (to.min(b) - from.max(a)).max(0)
}

/// A pause, from when to when; or the length of several that were too many for a line each, at the time they are told.
#[derive(Clone, Copy)]
enum Pause {
    One(i64, i64),
    Some(i64, i64),
}

fn pauses(lines: &[Line]) -> Vec<Pause> {
    let of = |l: &Line| match l.what {
        What::Paused => Some(Pause::One(l.at, l.at + l.figure("seconds")?)),
        What::More if l.kind == Kind::Computer => Some(Pause::Some(l.at, l.figure("out")?)),
        _ => None,
    };
    lines.iter().filter_map(of).collect()
}

/// For how long somebody looked between two times.
fn awake(pauses: &[Pause], a: i64, b: i64) -> i64 {
    let of = |p: &Pause| match *p {
        Pause::One(from, to) => within(from, to, a, b),
        Pause::Some(at, long) => if (a..b).contains(&at) { long } else { 0 },
    };
    (b - a - pauses.iter().map(of).sum::<i64>()).max(0)
}

/// Up to when the diary can speak for the time after its last line. It begins every day with lines, so one that has none
/// for a day has stopped: its log is off, or this computer.
fn still_kept(lines: &[Line], now: i64) -> i64 {
    lines.iter().map(|l| l.at).max().map_or(now, |last| now.min(last + DAY_SECONDS))
}

/// For how long this computer was looking in a stretch of time.
pub fn looked(lines: &[Line], from: i64, to: i64, now: i64) -> i64 {
    // What began just before the first look is not the first look.
    let Some(first) = lines.iter().filter(|l| matches!(l.what, What::Up | What::Started | What::Watches | What::Space)).map(|l| l.at).min() else { return 0 };
    let (a, b) = (from.max(first), to.min(still_kept(lines, now)));
    if a >= b { 0 } else { awake(&pauses(lines), a, b) }
}

/// Whose, which kind, and about what.
type Key = (String, Kind, String);

fn none_yet<'a>(all: &'a mut BTreeMap<Key, Outages>, key: &Key) -> &'a mut Outages {
    let new = || Outages { who: key.0.clone(), kind: key.1, about: key.2.clone(), count: 0, out: 0, longest: 0, each: Vec::new(), days: 0, unknown: 0 };
    all.entry(key.clone()).or_insert_with(new)
}

/// What did not answer from one time to another, what always did, and for how long that is not known. This computer's own
/// network first, then the rest.
pub fn outages(lines: &[Line], from: i64, to: i64, now: i64) -> Vec<Outages> {
    let mut all: BTreeMap<Key, Outages> = BTreeMap::new();
    let now = still_kept(lines, now);
    let pauses = pauses(lines);
    let mut days: BTreeMap<Key, Vec<i64>> = BTreeMap::new();
    // For each outage, and each time in which none could be known, by when it began, how long it had lasted at some times.
    let mut each: BTreeMap<(bool, Key, i64), (Vec<(i64, i64)>, Option<i64>)> = BTreeMap::new();
    let inside = |at: i64| (from..to).contains(&at);
    for l in lines {
        let unknown = l.kind == Kind::Unknown;
        let Some((kind, about)) = (if unknown { of_target(&l.about) } else { Some((l.kind, l.about.as_str())) }).filter(|t| can_be_out(t.0)) else { continue };
        let key: Key = (l.who.clone(), kind, about.into());
        match l.what {
            What::Watches if inside(l.at) => {
                none_yet(&mut all, &key);
                days.entry(key).or_default().push(crate::diary_text::local_day(l.at));
            }
            What::More if inside(l.at) && unknown => none_yet(&mut all, &key).unknown += l.figure("out").unwrap_or(0),
            What::More if inside(l.at) => {
                let e = none_yet(&mut all, &key);
                let figure = |name| l.figure(name).unwrap_or(0);
                e.count += figure("count");
                e.out += figure("out");
                e.longest = e.longest.max(figure("longest"));
            }
            What::Began | What::Found | What::Still | What::Ended | What::Gone => {
                let since = l.figure("since").unwrap_or(l.at);
                let over = matches!(l.what, What::Ended | What::Gone);
                let e = each.entry((unknown, key, since)).or_default();
                e.0.push((l.at, l.figure("out").unwrap_or(0)));
                if over {
                    e.1 = Some(l.at);
                }
            }
            _ => {}
        }
    }
    for ((unknown, key, since), (mut at, end)) in each {
        at.sort_unstable();
        if end.is_none() {
            let (last, out) = at[at.len() - 1];
            let until = now.min(to).max(last);
            at.push((until, out + awake(&pauses, last, until)));
        }
        // What of it lies in the span. Between two lines it is taken to be even, but for the time in which nobody looked.
        let part = |p: &[(i64, i64)]| {
            let ((a, was), (b, is)) = (p[0], p[1]);
            let (first, last) = (a.max(from), b.min(to));
            if a >= b {
                return (if inside(b) { is - was } else { 0 }) as f64;
            }
            if (first, last) == (a, b) {
                return (is - was) as f64;
            }
            let (part, all) = (if first < last { awake(&pauses, first, last) } else { 0 }, awake(&pauses, a, b));
            if all == 0 { 0.0 } else { (is - was) as f64 * part as f64 / all as f64 }
        };
        let out = at.windows(2).map(part).sum::<f64>().round() as i64;
        let last = at[at.len() - 1].0;
        // Less than a minute is not counted, so neither is that much of one that began before the span.
        if (out <= 0 && !inside(last)) || (out < 60 && since < from) {
            continue;
        }
        let e = none_yet(&mut all, &key);
        if unknown {
            e.unknown += out;
            continue;
        }
        e.count += 1;
        e.out += out;
        e.longest = e.longest.max(out);
        e.each.push(Outage { from: since, to: end, out });
    }
    for (key, mut on) in days {
        on.sort_unstable();
        on.dedup();
        if let Some(e) = all.get_mut(&key) {
            e.days = on.len();
        }
    }
    let mut all: Vec<Outages> = all.into_values().collect();
    for o in &mut all {
        o.each.sort_by_key(|e| e.from);
    }
    all.sort_by_key(|o| (!o.who.is_empty(), o.kind == Kind::Silent, o.kind));
    all
}

/// Updates or a restart that wait at the end of these lines: whose, which, since when, and how many if that is known now.
#[derive(Clone, Debug, PartialEq)]
pub struct Waits {
    pub who: String,
    pub kind: Kind,
    pub since: i64,
    pub count: Option<i64>,
}

/// None if the diary stopped more than two days ago, since nobody knows what waits now.
pub fn waiting(lines: &[Line], now: i64) -> Vec<Waits> {
    if lines.iter().map(|l| l.at).max().is_none_or(|last| now - last > 2 * DAY_SECONDS) {
        return Vec::new();
    }
    let all = standing(lines, now + 1);
    // Nobody knows how many wait on a computer that does not answer.
    let away = |who: &str| all.iter().any(|l| l.who == who && (l.kind == Kind::Silent || (l.kind == Kind::Unknown && of_target(&l.about).is_some_and(|t| t.0 == Kind::Silent))));
    let waits = all.iter().filter(|l| matches!(l.kind, Kind::Restart | Kind::Updates) && l.figure("count") != Some(0));
    waits.map(|l| Waits { who: l.who.clone(), kind: l.kind, since: l.figure("since").unwrap_or(l.at), count: l.figure("count").filter(|_| !away(&l.who)) }).collect()
}

/// A drive as it was last seen, and in how many days it is full if it goes on as it did.
#[derive(Clone, Debug, PartialEq)]
pub struct Room {
    pub who: String,
    pub drive: String,
    pub free: i64,
    pub total: i64,
    pub full_in: Option<i64>,
}

/// How much of its rated life each disk said last that is used, for those that said it in the last week: whose, which
/// disk, and the percent.
pub fn wear(lines: &[Line], now: i64) -> Vec<(String, String, i64)> {
    // By the disk, which may have had another name before.
    let mut all: BTreeMap<(&str, String), (i64, &str, i64)> = BTreeMap::new();
    for l in lines.iter().filter(|l| l.kind == Kind::Wear && (now - 7 * DAY_SECONDS..=now).contains(&l.at)) {
        if let Some(used) = l.figure("used") {
            let last = all.entry((&l.who, crate::book::disk(l.figure("tag").unwrap_or(0), &l.about))).or_insert((l.at, &l.about, used));
            if l.at >= last.0 {
                *last = (l.at, &l.about, used);
            }
        }
    }
    let mut all: Vec<_> = all.into_iter().map(|((who, _), (_, disk, used))| (who.to_string(), disk.to_string(), used)).collect();
    all.sort();
    all
}

/// How far back the daily room of a drive is looked at, in days: three times the furthest that is said ahead.
pub const BACK: i64 = 3 * AHEAD;
const AHEAD: i64 = 60;
const LEAST: i64 = 14;

/// The drives in the lines of the last `BACK` days, those that were seen in the last week.
pub fn rooms(lines: &[Line], now: i64) -> Vec<Room> {
    let mut all: BTreeMap<(String, String), Vec<(i64, i64, i64)>> = BTreeMap::new();
    for l in lines.iter().filter(|l| l.what == What::Space && l.at <= now) {
        if let (Some(free), Some(total)) = (l.figure("free"), l.figure("total")) {
            all.entry((l.who.clone(), l.about.clone())).or_default().push((l.at, free, total));
        }
    }
    let one = |((who, drive), mut points): ((String, String), Vec<(i64, i64, i64)>)| {
        points.sort_unstable();
        let (at, free, total) = *points.last()?;
        (now - at <= 7 * DAY_SECONDS).then(|| Room { who, drive, free, total, full_in: full_in(&points, now) })
    };
    all.into_iter().filter_map(one).collect()
}

/// In how many days a drive is full, from its room at some times (when, free, in all). None unless it has filled evenly
/// for two weeks, and no further ahead than a third of the days it was seen for, nor than sixty.
fn full_in(points: &[(i64, i64, i64)], now: i64) -> Option<i64> {
    let last = *points.last()?;
    if now - last.0 > 3 * DAY_SECONDS {
        return None;
    }
    // A drive that was emptied, or is another one now, starts anew.
    let anew = |p: &[(i64, i64, i64)]| p[1].1 - p[0].1 >= p[1].2 / 20 || (p[1].2 - p[0].2).abs() > p[0].2 / 100;
    let begin = points.windows(2).rposition(anew).map_or(0, |i| i + 1);
    let points: Vec<_> = points[begin..].iter().filter(|p| p.0 >= last.0 - BACK * DAY_SECONDS).copied().collect();
    let first = points[0];
    let days = day_of(last.0) - day_of(first.0);
    let fall = first.1 - last.1;
    if days < LEAST || points.len() < 10 || fall <= 0 {
        return None;
    }
    let long = (last.0 - first.0) as f64;
    // One big copy is no trend, though a week in which the computer was off may hold a week's share.
    let jump = |p: &[(i64, i64, i64)]| {
        let (drop, share) = (p[0].1 - p[1].1, fall as f64 * (p[1].0 - p[0].0) as f64 / long);
        drop * 4 > fall && drop as f64 > 2.0 * share
    };
    if points.windows(2).any(jump) {
        return None;
    }
    let free_at = |at: f64| {
        let i = points.iter().rposition(|p| p.0 as f64 <= at).unwrap_or(0).min(points.len() - 2);
        let (a, b) = (points[i], points[i + 1]);
        a.1 as f64 + (b.1 - a.1) as f64 * (at - a.0 as f64) / (b.0 - a.0).max(1) as f64
    };
    let marks = [0.0, 1.0, 2.0, 3.0].map(|third| free_at(first.0 as f64 + long * third / 3.0));
    let falls = [marks[0] - marks[1], marks[1] - marks[2], marks[2] - marks[3]];
    let (least, most) = (falls.iter().copied().fold(f64::MAX, f64::min), falls.iter().copied().fold(0.0, f64::max));
    if least <= 0.0 || most > 3.0 * least {
        return None;
    }
    let left = last.1 as f64 / (fall as f64 / long) / DAY_SECONDS as f64;
    (left <= AHEAD.min(days / 3) as f64).then_some(left.round() as i64)
}

/// The lowest and the highest top speed measured, in bytes a second.
pub fn top_speeds(lines: &[Line], from: i64, to: i64) -> Option<(i64, i64)> {
    let all = || lines.iter().filter(|l| l.what == What::Top && (from..to).contains(&l.at)).filter_map(|l| l.figure("speed"));
    Some((all().min()?, all().max()?))
}

/// At this load, in percent, a processor or a memory counts as full, and a processor and graphics as nearly idle.
const FULL: f64 = 90.0;
const IDLE: f64 = 5.0;

/// How busy a computer was, in rows of the log.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Busy {
    /// Those in which its processor's load is known, and among them those of a full and of an idle one.
    pub rows: i64,
    pub full: i64,
    pub idle: i64,
    /// Those in which its memory is known, and those of a full one.
    pub memory_rows: i64,
    pub memory_full: i64,
    /// Those of an idle one in which its watts are known, and the sum of these.
    pub idle_watt_rows: i64,
    pub idle_watts: f64,
}

impl Busy {
    /// Adds a row in this computer's columns, whoever's it is.
    pub fn add(&mut self, row: &[u8]) {
        let at = |c: usize| (row[c] != NONE).then(|| to_percent(row[c]));
        if let Some(cpu) = at(CPU) {
            self.rows += 1;
            self.full += (cpu >= FULL) as i64;
            let idle = cpu <= IDLE && at(GPU).is_none_or(|g| g <= IDLE);
            self.idle += idle as i64;
            if idle && row[WATTS] != NONE {
                self.idle_watts += to_watts(row[WATTS]);
                self.idle_watt_rows += 1;
            }
        }
        if let Some(ram) = at(RAM) {
            self.memory_rows += 1;
            self.memory_full += (ram >= FULL) as i64;
        }
    }

    pub fn join(&mut self, o: &Busy) {
        self.rows += o.rows;
        self.full += o.full;
        self.idle += o.idle;
        self.idle_watts += o.idle_watts;
        self.idle_watt_rows += o.idle_watt_rows;
        self.memory_rows += o.memory_rows;
        self.memory_full += o.memory_full;
    }

    /// How much of the time it was nearly idle, in percent.
    pub fn idle_part(&self) -> Option<i64> {
        (self.rows > 0).then(|| (self.idle as f64 * 100.0 / self.rows as f64).round() as i64)
    }

    /// The energy it used while nearly idle, in watt-hours, as far as the log has watts.
    pub fn idle_energy(&self) -> Option<f64> {
        (self.idle_watt_rows > 0).then(|| self.idle_watts * STEP as f64 / 3600.0)
    }

    pub fn seconds(rows: i64) -> i64 {
        rows * STEP
    }
}

/// How busy each computer in the log was from one time to another, this one first and without a name.
pub fn busy(places: &crate::log::Places, from: i64, to: i64) -> Vec<(String, Busy)> {
    let mut all: BTreeMap<String, Busy> = BTreeMap::new();
    let mut whole = Vec::new();
    for day in crate::log::days(places).into_iter().filter(|d| (day_of(from)..=day_of(to - 1)).contains(d)) {
        let begins = day * DAY_SECONDS;
        let rows = |at: i64| ((at - begins + STEP - 1) / STEP).clamp(0, crate::pack::ROWS as i64) as usize;
        if (rows(from), rows(to)) == (0, crate::pack::ROWS) {
            whole.push(day);
            continue;
        }
        for (name, b) in busy_rows(places, day, rows(from), rows(to)) {
            all.entry(name).or_default().join(&b);
        }
    }
    for (name, d) in crate::patterns::of_days(places, &whole).into_iter().flatten() {
        all.entry(name).or_default().join(&d.busy);
    }
    // The empty name, this computer's own, comes first.
    all.into_iter().collect()
}

/// The same of some rows of a day.
fn busy_rows(places: &crate::log::Places, day: i64, from: usize, to: usize) -> Vec<(String, Busy)> {
    let (Some(read), _) = crate::log::read_whole(places, day) else { return Vec::new() };
    let names = crate::pack::other_names(&read);
    let twice = crate::pack::doubled(&read, &names);
    let mut own = Busy::default();
    let mut others: BTreeMap<String, Busy> = BTreeMap::new();
    for (i, row) in read.rows.iter().enumerate().take(to).skip(from) {
        let Some(row) = row else { continue };
        own.add(row);
        for k in 0..crate::pack::OTHERS {
            let Some(theirs) = crate::pack::other_row(row, k) else { continue };
            if let Some(name) = crate::pack::shown_name(row, &names[i], k, &twice) {
                others.entry(name).or_default().add(&theirs);
            }
        }
    }
    std::iter::once((String::new(), own)).chain(others).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A log that was switched off during an outage does not count the weeks after as one.
    #[test]
    fn a_diary_that_stopped_counts_no_further() {
        let from = 20_000 * DAY_SECONDS;
        let lines = [
            Line::new(from, What::Up, Kind::Computer, "", ""),
            Line::new(from, What::Watches, Kind::Router, "", ""),
            Line::new(from + 3600, What::Began, Kind::Router, "", ""),
        ];
        let later = from + 20 * DAY_SECONDS;
        assert_eq!(looked(&lines, from, later, later), DAY_SECONDS + 3600);
        assert_eq!(outages(&lines, from, later, later)[0].out, DAY_SECONDS);
        assert_eq!(outages(&lines, from, later, from + 7200)[0].out, 3600);
    }

    const BEGIN: i64 = 20_793 * DAY_SECONDS;
    const HOUR: i64 = 3600;
    const GB: i64 = 1 << 30;

    fn up(at: i64, who: &str) -> Line {
        Line::new(at, What::Up, Kind::Computer, who, "")
    }

    fn out(what: What, at: i64, since: i64, out: i64) -> Line {
        let l = Line::new(at, what, Kind::Internet, "", "");
        if what == What::Began { l } else { l.with("since", since).with("out", out) }
    }

    /// Two whole outages, one that goes over the end of the month, and some that were too many for a line each.
    #[test]
    fn a_months_outages_are_added_up() {
        let end = BEGIN + 30 * DAY_SECONDS;
        let last = end - 2 * HOUR;
        let lines = [
            up(BEGIN - 5 * DAY_SECONDS, ""),
            up(BEGIN, ""),
            up(BEGIN, "nas"),
            Line::new(BEGIN, What::Watches, Kind::Silent, "nas", ""),
            Line::new(BEGIN, What::Watches, Kind::Internet, "", ""),
            Line::new(BEGIN + DAY_SECONDS, What::Watches, Kind::Internet, "", ""),
            Line::new(BEGIN, What::Watches, Kind::Router, "", ""),
            out(What::Began, BEGIN + HOUR, 0, 0),
            out(What::Ended, BEGIN + 2 * HOUR, BEGIN + HOUR, HOUR),
            // Three hours by the clock, two of which this computer slept.
            out(What::Began, BEGIN + 10 * HOUR, 0, 0),
            Line::new(BEGIN + 11 * HOUR, What::Paused, Kind::Computer, "", "").with("seconds", 2 * HOUR),
            out(What::Ended, BEGIN + 13 * HOUR, BEGIN + 10 * HOUR, HOUR),
            Line::new(BEGIN + 20 * HOUR, What::More, Kind::Internet, "", "").with("count", 5).with("out", 600).with("longest", 200),
            out(What::Began, last, 0, 0),
            out(What::Still, end, last, 2 * HOUR),
            out(What::Ended, end + HOUR, last, 3 * HOUR),
        ];
        let month = outages(&lines, BEGIN, end, end + DAY_SECONDS);
        assert_eq!(month.iter().map(|o| (o.kind, o.who.as_str(), o.count, o.out, o.days)).collect::<Vec<_>>(), [
            (Kind::Router, "", 0, 0, 1),
            (Kind::Internet, "", 8, 4 * HOUR + 600, 2),
            (Kind::Silent, "nas", 0, 0, 1),
        ]);
        assert_eq!((month[1].longest, month[1].each.len()), (2 * HOUR, 3));
        assert_eq!(month[1].each[1], Outage { from: BEGIN + 10 * HOUR, to: Some(BEGIN + 13 * HOUR), out: HOUR });
        // The month after has the rest of the last one, also when only its own days are read.
        for from in [0, 14] {
            let next = outages(&lines[from..], end, end + 30 * DAY_SECONDS, end + DAY_SECONDS);
            let internet = next.iter().find(|o| o.kind == Kind::Internet).unwrap();
            assert_eq!((internet.count, internet.out, internet.each[0].from), (1, HOUR, last));
        }
        assert_eq!(looked(&lines, BEGIN, end, end + DAY_SECONDS), 30 * DAY_SECONDS - 2 * HOUR);
        assert_eq!((looked(&lines, BEGIN, end, BEGIN + HOUR), looked(&[], BEGIN, end, end)), (HOUR, 0));
    }

    #[test]
    fn an_outage_that_goes_on_lasts_until_now_but_for_the_pauses() {
        let lines = [up(BEGIN, ""), out(What::Began, BEGIN, 0, 0), Line::new(BEGIN + HOUR, What::Paused, Kind::Computer, "", "").with("seconds", HOUR)];
        let all = outages(&lines, BEGIN, BEGIN + DAY_SECONDS, BEGIN + 5 * HOUR);
        assert_eq!(all[0].each, [Outage { from: BEGIN, to: None, out: 4 * HOUR }]);
    }

    #[test]
    fn what_waits_is_counted_from_when_it_was_first_seen() {
        let of = |what, at, kind, who: &str| Line::new(at, what, kind, who, "");
        let lines = [
            of(What::Began, BEGIN, Kind::Restart, ""),
            of(What::Ended, BEGIN + HOUR, Kind::Restart, "").with("since", BEGIN),
            of(What::Began, BEGIN + 2 * HOUR, Kind::Restart, ""),
            of(What::Still, BEGIN + DAY_SECONDS, Kind::Updates, "nas").with("since", BEGIN - 30 * DAY_SECONDS).with("count", 5),
            // Its end has an earlier time than the line that begins the day.
            of(What::Still, BEGIN + DAY_SECONDS, Kind::Restart, "desk").with("since", BEGIN),
            of(What::Ended, BEGIN + DAY_SECONDS - 60, Kind::Restart, "desk").with("since", BEGIN),
        ];
        let now = BEGIN + 2 * DAY_SECONDS;
        assert_eq!(waiting(&lines, now), [
            Waits { who: String::new(), kind: Kind::Restart, since: BEGIN + 2 * HOUR, count: None },
            Waits { who: "nas".into(), kind: Kind::Updates, since: BEGIN - 30 * DAY_SECONDS, count: Some(5) },
        ]);
        assert!(waiting(&lines, now + 3 * DAY_SECONDS).is_empty(), "the log was off since");
    }

    /// Days of a drive of 1000 GB, each with what is free in GB.
    fn days(free: impl Iterator<Item = i64>) -> Vec<(i64, i64, i64)> {
        free.enumerate().map(|(d, f)| (BEGIN + d as i64 * DAY_SECONDS + (d as i64 * 7919) % HOUR, f * GB, 1000 * GB)).collect()
    }

    fn left(points: &[(i64, i64, i64)]) -> Option<i64> {
        full_in(points, points.last().unwrap().0 + HOUR)
    }

    #[test]
    fn a_drive_that_fills_evenly_is_said_to_be_full_in_some_days() {
        // Ten GB a day, sixty days long, with 150 GB left.
        assert_eq!(left(&days((0..=60).map(|d| 750 - d * 10))), Some(15));
        // Sixteen weeks of a backup every Sunday, and of days that differ.
        assert_eq!(left(&days((0..=112).map(|d| 900 - d / 7 * 50))), Some(14));
        assert_eq!(left(&days((0..=90).map(|d| 960 - d * 10 - [0, 6, 3, 8, 1][d as usize % 5]))), Some(6));
        assert_eq!(left(&days((0..=14).map(|d| 150 - d * 10))), Some(1), "just two weeks");
        // Away for ten days, in which it went on.
        let mut gap = days((0..=60).map(|d| 750 - d * 10));
        gap.drain(20..30);
        assert_eq!(left(&gap), Some(15));
    }

    #[test]
    fn nothing_is_said_of_a_drive_that_gives_no_answer() {
        assert_eq!(left(&days((0..14).map(|d| 150 - d * 10))), None, "less than two weeks");
        assert_eq!(left(&days((0..=60).map(|d| 950 - d * 10))), None, "35 days ahead, more than a third of 60");
        assert_eq!(left(&days((0..=300).map(|d| 950 - d * 2))), None, "175 days ahead");
        assert_eq!(left(&days((0..=60).map(|d| if d < 30 { 500 } else { 100 }))), None, "one big copy");
        assert_eq!(left(&days((0..=60).map(|d| 200 - d * 2 - if d < 30 { 0 } else { 60 }))), None, "a big copy in the middle of an even growth");
        assert_eq!(left(&days((0..=60).map(|d| if d < 40 { 500 - d } else { 460 - (d - 40) * 20 }))), None, "it fills faster than it did");
        assert_eq!(left(&days((0..=60).map(|_| 100))), None);
        assert_eq!(left(&days((0..=60).map(|d| 100 + d % 3))), None);
        // Emptied a week ago: it starts anew, whatever was before.
        assert_eq!(left(&days((0..=60).map(|d| if d < 53 { 750 - d * 10 } else { 600 - (d - 53) * 50 }))), None);
        // Another, smaller drive under the same name.
        let mut other = days((0..=60).map(|d| 750 - d * 10));
        other[55..].iter_mut().for_each(|p| p.2 = 500 * GB);
        assert_eq!(left(&other), None);
        // Last seen four days ago.
        let old = days((0..=60).map(|d| 750 - d * 10));
        assert_eq!(full_in(&old, old[60].0 + 4 * DAY_SECONDS), None);
        assert_eq!(full_in(&old[..1], old[0].0), None);
    }

    #[test]
    fn a_row_is_busy_idle_or_neither() {
        use crate::pack::{from_percent, from_watts, from_whole_percent, OWN_EMPTY};
        let row = |cpu: Option<f64>, gpu: Option<f64>, ram: Option<f64>| {
            let mut r = OWN_EMPTY;
            r[CPU] = cpu.map_or(NONE, from_whole_percent);
            r[GPU] = gpu.map_or(NONE, from_whole_percent);
            r[RAM] = ram.map_or(NONE, from_percent);
            r
        };
        let mut b = Busy::default();
        let mut idle = row(Some(5.0), None, Some(90.0));
        idle[WATTS] = from_watts(30.0);
        let mut busy = row(Some(90.0), None, Some(89.0));
        busy[WATTS] = from_watts(100.0);
        for r in [busy, idle, row(Some(5.0), Some(40.0), None), row(Some(6.0), Some(1.0), None), row(None, Some(1.0), Some(95.0))] {
            b.add(&r);
        }
        assert_eq!(Busy { idle_watts: 0.0, ..b }, Busy { rows: 4, full: 1, idle: 1, memory_rows: 3, memory_full: 2, idle_watt_rows: 1, idle_watts: 0.0 });
        assert_eq!((b.idle_watts, b.idle_energy(), Busy::default().idle_energy()), (to_watts(from_watts(30.0)), Some(to_watts(from_watts(30.0)) / 360.0), None));
        let mut twice = b;
        twice.join(&b);
        assert_eq!((twice.idle_energy(), twice.idle), (b.idle_energy().map(|e| e * 2.0), 2));
        assert_eq!((b.idle_part(), Busy::default().idle_part()), (Some(25), None));
    }
}
