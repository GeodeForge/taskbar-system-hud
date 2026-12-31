//! What the log says of the weeks behind: at which hours of the week a computer is quietest, and whether its processor or
//! graphics chip runs hotter than some months ago at the same load. Only where there is enough of the log to say so.

use crate::clock;
use crate::dates::{day_of, DAY_SECONDS};
use crate::diary_sums::Busy;
use crate::log::Places;
use crate::pack::{to_percent, About, Day, CPU, CPU_HEAT, GPU, GPU_HEAT, NONE, OWN_COLUMNS, STEP};
use std::collections::BTreeMap;
use std::sync::Mutex;

/// The stretch that is looked at, in days: four weeks.
pub const WEEKS: i64 = 28;
/// An hour of the week counts when it was logged in at least so many of the four weeks, for half of it or more.
const ENOUGH_WEEKS: usize = 3;
const HALF_AN_HOUR: u32 = (1800 / STEP) as u32;
/// Fewer hours of the week than this are no picture of one.
const ENOUGH_HOURS: usize = 24;
/// Hours beside the quietest belong to it while they are no more than so many percent busier, up to so many hours.
const ALIKE: f64 = 2.0;
const LONGEST: usize = 6;
/// How many stretches are named.
const NAMED: usize = 3;

/// The four weeks that these are compared with: those of a year ago, when the season was the same, or if there is not
/// enough of them, those of three months ago. In days before now, to their end.
const AGO: [(Ago, i64); 2] = [(Ago::Year, 351), (Ago::Months, 90)];
/// Each band of ten percent of load counts with an hour on both sides or more, and all of them need twenty together.
const BAND_ROWS: u32 = (3600 / STEP) as u32;
const ALL_ROWS: u32 = 20 * BAND_ROWS;
/// Less of a difference than this is none, in degrees Celsius.
pub const SAME: f64 = 3.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Ago {
    Year,
    Months,
}

/// Hours of the week: the weekday, from 0 for Sunday, the first hour and how many, and how busy it is in them, in percent.
#[derive(Clone, Debug, PartialEq)]
pub struct Quiet {
    pub weekday: usize,
    pub hour: usize,
    pub hours: usize,
    pub busy: f64,
}

/// A chip at the same load now and before: how much hotter it is, in degrees Celsius, below zero if it is cooler.
#[derive(Clone, Debug, PartialEq)]
pub struct Hotter {
    pub part: &'static str,
    pub by: f64,
    pub ago: Ago,
}

/// A sum and of how many.
type Mean = (f64, u32);

/// What is kept of one day of one computer.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Digest {
    /// By the local hour, counted from 1970: how busy the processor or the graphics were, whichever was busier.
    hours: BTreeMap<i64, Mean>,
    /// The temperature of the processor and of the graphics chip, by which one it was, as far as the log names it, and by
    /// the ten percent of load it was at.
    heat: [BTreeMap<String, [Mean; 10]>; 2],
    /// Which ones they were last.
    chips: [String; 2],
    /// The day's hours at the limit and nearly idle, taken along so that a day is read once.
    pub busy: Busy,
}

fn put(to: &mut Mean, v: f64) {
    *to = (to.0 + v, to.1 + 1);
}

fn join(to: &mut Mean, more: Mean) {
    *to = (to.0 + more.0, to.1 + more.1);
}

impl Digest {
    /// Takes a row in this computer's columns, and the one just before it, if there is one.
    /// `hour` is the local one, counted from 1970, and `chips` the names of the processor and the graphics chip.
    fn add(&mut self, hour: i64, row: &[u8], before: Option<&[u8]>, chips: [&str; 2]) {
        self.busy.add(row);
        let of = |row: &[u8], c: usize| (row[c] != NONE).then(|| to_percent(row[c]));
        if let Some(cpu) = of(row, CPU) {
            let busy = cpu.max(of(row, GPU).unwrap_or(0.0));
            put(self.hours.entry(hour).or_default(), busy);
        }
        for (part, (load, heat)) in [(CPU, CPU_HEAT), (GPU, GPU_HEAT)].into_iter().enumerate() {
            let band = |row: &[u8]| of(row, load).map(|l| (l as usize / 10).min(9));
            // A chip takes a while to warm up, so only a load that lasts is compared.
            if let Some(b) = band(row).filter(|b| row[heat] != NONE && before.and_then(band) == Some(*b)) {
                if !self.heat[part].contains_key(chips[part]) {
                    self.heat[part].insert(chips[part].into(), Default::default());
                }
                put(&mut self.heat[part].get_mut(chips[part]).unwrap()[b], row[heat] as f64);
                if self.chips[part] != chips[part] {
                    self.chips[part] = chips[part].into();
                }
            }
        }
    }

    fn join(&mut self, more: &Digest) {
        self.busy.join(&more.busy);
        for (hour, mean) in &more.hours {
            join(self.hours.entry(*hour).or_default(), *mean);
        }
        for part in 0..2 {
            for (chip, theirs) in &more.heat[part] {
                let mine = self.heat[part].entry(chip.clone()).or_default();
                mine.iter_mut().zip(theirs).for_each(|(m, t)| join(m, *t));
            }
            // The days are joined from the first to the last.
            if !more.heat[part].is_empty() {
                self.chips[part] = more.chips[part].clone();
            }
        }
    }

    /// The temperatures of the chip that it has now, or of the one with that name.
    fn heat_of(&self, part: usize, chip: &str) -> [Mean; 10] {
        self.heat[part].get(chip).copied().unwrap_or_default()
    }

    /// The quietest hours of the week. None without enough of the log; empty when no hour is much quieter than another.
    fn quiet(&self) -> Option<Vec<Quiet>> {
        const WEEK: usize = 7 * 24;
        let mut each: Vec<Vec<f64>> = vec![Vec::new(); WEEK];
        for (hour, (sum, count)) in self.hours.iter().filter(|h| h.1 .1 >= HALF_AN_HOUR) {
            // The first of January 1970 was a Thursday.
            each[(hour + 4 * 24).rem_euclid(WEEK as i64) as usize].push(sum / *count as f64);
        }
        let means: Vec<Option<f64>> = each.iter().map(|e| (e.len() >= ENOUGH_WEEKS).then(|| e.iter().sum::<f64>() / e.len() as f64)).collect();
        let known: Vec<f64> = means.iter().flatten().copied().collect();
        if known.len() < ENOUGH_HOURS {
            return None;
        }
        let (least, most) = (known.iter().copied().fold(f64::MAX, f64::min), known.iter().copied().fold(0.0, f64::max));
        let mut found: Vec<Quiet> = Vec::new();
        if most - least <= ALIKE {
            return Some(found);
        }
        let mut free = means;
        while found.len() < NAMED {
            let Some((at, low)) = free.iter().enumerate().filter_map(|(i, m)| Some((i, (*m)?))).min_by(|a, b| a.1.total_cmp(&b.1)) else { break };
            // Nor is a stretch named that is no quieter than most of the week.
            if !found.is_empty() && low > least + (most - least) / 4.0 {
                break;
            }
            let (mut first, mut last) = (at, at);
            loop {
                let near = |i: Option<usize>| i.and_then(|i| Some((i, free.get(i).copied()??))).filter(|n| n.1 <= low + ALIKE);
                // Within a day, so that it can be said with one weekday.
                let before = near(first.checked_sub(1).filter(|i| i / 24 == at / 24));
                let after = near(Some(last + 1).filter(|i| i / 24 == at / 24));
                if last - first + 1 >= LONGEST {
                    break;
                }
                match (before, after) {
                    (Some(b), Some(a)) if b.1 < a.1 => first = b.0,
                    (_, Some(a)) => last = a.0,
                    (Some(b), None) => first = b.0,
                    (None, None) => break,
                }
            }
            let part: Vec<f64> = free[first..=last].iter().flatten().copied().collect();
            found.push(Quiet { weekday: first / 24, hour: first % 24, hours: last - first + 1, busy: part.iter().sum::<f64>() / part.len() as f64 });
            for m in &mut free[first.saturating_sub(1)..(last + 2).min(WEEK)] {
                *m = None;
            }
        }
        Some(found)
    }

    /// How much hotter one part is than in `before`, at the same loads. None without enough hours of both, and of one chip:
    /// another card is no hotter fan.
    fn hotter(&self, before: &Digest, part: usize) -> Option<f64> {
        let (mut sum, mut rows) = (0.0, 0u32);
        let chip = &self.chips[part];
        for (now, then) in self.heat_of(part, chip).iter().zip(&before.heat_of(part, chip)).filter(|(a, b)| a.1.min(b.1) >= BAND_ROWS) {
            let weight = now.1.min(then.1);
            sum += weight as f64 * (now.0 / now.1 as f64 - then.0 / then.1 as f64);
            rows += weight;
        }
        (rows >= ALL_ROWS).then(|| sum / rows as f64)
    }
}

/// The quietest hours of each computer over the last four weeks, this one first and without a name.
pub type Hours = Vec<(String, Vec<Quiet>)>;
/// What there is to say of each computer's chips.
pub type Heats = Vec<(String, Vec<Hotter>)>;

/// Both, for every computer in the log or for one, empty for this one.
pub fn look(places: &Places, now: i64, of: Option<&str>) -> (Hours, Heats) {
    // Of the weeks long ago every second day is enough: each weekday twice.
    look_at(&|from, to| digests(places, crate::log::days(places).into_iter().filter(|d| (from..to).contains(d) && (to == day_of(now) || (to - d) % 2 == 0)).collect()), now, of)
}

fn look_at(digests: &dyn Fn(i64, i64) -> BTreeMap<String, Digest>, now: i64, of: Option<&str>) -> (Hours, Heats) {
    let wanted = |all: BTreeMap<String, Digest>| -> BTreeMap<String, Digest> { all.into_iter().filter(|(who, _)| of.is_none_or(|of| of.to_lowercase() == who.to_lowercase())).collect() };
    let weeks = |end: i64| wanted(digests(end - WEEKS, end));
    let today = day_of(now);
    let recent = weeks(today);
    let quiet = recent.iter().filter_map(|(who, d)| Some((who.clone(), d.quiet()?))).collect();
    let enough = |d: &Digest, part: usize| d.heat_of(part, &d.chips[part]).iter().map(|b| b.1).sum::<u32>() >= ALL_ROWS;
    let warm = |d: &Digest| (0..2).any(|part| enough(d, part));
    let mut heats: Heats = Vec::new();
    if recent.values().any(warm) {
        // The second is read only if the first does not answer for everybody.
        let earlier = AGO.map(|(ago, days)| (ago, days, std::cell::OnceCell::new()));
        for (who, d) in &recent {
            let one = |part: usize| {
                let warm = enough(d, part);
                earlier.iter().filter(|_| warm).find_map(|(ago, days, all)| Some(Hotter { part: ["CPU", "GPU"][part], by: d.hotter(all.get_or_init(|| weeks(today - days)).get(who)?, part)?, ago: *ago }))
            };
            let said: Vec<Hotter> = (0..2).filter_map(one).collect();
            if !said.is_empty() {
                heats.push((who.clone(), said));
            }
        }
    }
    (quiet, heats)
}

fn digests(places: &Places, days: Vec<i64>) -> BTreeMap<String, Digest> {
    let mut all: BTreeMap<String, Digest> = BTreeMap::new();
    for (who, d) in of_days(places, &days).into_iter().flatten() {
        all.entry(who).or_default().join(&d);
    }
    all
}

/// Finished days, each with its computers by their names, this one first and without one. To unpack a day with many
/// computers in it takes a while, so several are read at once, on half of the processor's threads and four at most.
pub fn of_days(places: &Places, days: &[i64]) -> Vec<Vec<(String, Digest)>> {
    let hands = std::thread::available_parallelism().map_or(1, |n| (n.get() / 2).clamp(1, 4)).min(days.len());
    if hands < 2 {
        return days.iter().map(|d| of_day(places, *d)).collect();
    }
    let each: Vec<Mutex<Vec<(String, Digest)>>> = days.iter().map(|_| Mutex::default()).collect();
    let next = std::sync::atomic::AtomicUsize::new(0);
    std::thread::scope(|s| {
        for _ in 0..hands {
            s.spawn(|| loop {
                let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                let Some(day) = days.get(i) else { break };
                *each[i].lock().unwrap() = of_day(places, *day);
            });
        }
    });
    each.into_iter().map(|e| e.into_inner().unwrap()).collect()
}

/// A finished day does not change any more, and is read once.
fn of_day(places: &Places, day: i64) -> Vec<(String, Digest)> {
    type Known = std::collections::HashMap<(std::path::PathBuf, i64), Vec<(String, Digest)>>;
    static KNOWN: Mutex<Option<Known>> = Mutex::new(None);
    let key = (places.own.clone(), day);
    if let Some(known) = KNOWN.lock().unwrap().as_ref().and_then(|k| k.get(&key)) {
        return known.clone();
    }
    let (Some(read), whole) = crate::log::read_whole(places, day) else { return Vec::new() };
    let all = digests_in(&read);
    if whole && day < day_of(crate::dates::now()) {
        let mut known = KNOWN.lock().unwrap();
        let known = known.get_or_insert_default();
        if known.len() > 400 {
            known.clear();
        }
        known.insert(key, all.clone());
    }
    all
}

fn digests_in(read: &Day) -> Vec<(String, Digest)> {
    let names = crate::pack::other_names(read);
    let twice = crate::pack::doubled(read, &names);
    // Each computer's last row beside it, and in which place of the day that was.
    let mut all: Vec<(String, Digest, usize, [u8; OWN_COLUMNS])> = vec![(String::new(), Digest::default(), usize::MAX, [NONE; OWN_COLUMNS])];
    let mut hour = 0;
    let mut take = |who: &str, i: usize, hour: i64, row: &[u8], chips: [&str; 2]| {
        let at = all.iter().position(|a| a.0 == who).unwrap_or_else(|| {
            all.push((who.into(), Digest::default(), usize::MAX, [NONE; OWN_COLUMNS]));
            all.len() - 1
        });
        let (_, digest, last, before) = &mut all[at];
        digest.add(hour, &row[..OWN_COLUMNS], (last.wrapping_add(1) == i && *last != usize::MAX).then_some(&before[..]), chips);
        *last = i;
        before.copy_from_slice(&row[..OWN_COLUMNS]);
    };
    let mut named: Vec<&crate::pack::Note> = read.notes.iter().filter(|n| matches!(n.about, About::Cpu | About::Gpu)).collect();
    named.sort_by_key(|n| n.row);
    let mut named = named.into_iter().peekable();
    let mut chips = [""; 2];
    for (i, row) in read.rows.iter().enumerate() {
        while let Some(note) = named.next_if(|n| n.row as usize <= i) {
            chips[(note.about == About::Gpu) as usize] = &note.text;
        }
        // The clock is changed on a quarter of an hour, if at all.
        if i % 90 == 0 {
            let at = read.day * DAY_SECONDS + i as i64 * STEP;
            hour = (at + clock::offset(at)).div_euclid(3600);
        }
        let Some(row) = row else { continue };
        take("", i, hour, row, chips);
        for k in 0..crate::pack::OTHERS {
            let Some(theirs) = crate::pack::other_row(row, k) else { continue };
            if let Some(name) = crate::pack::shown_name(row, &names[i], k, &twice) {
                // The log does not know what another computer has in it.
                take(&name, i, hour, &theirs, [""; 2]);
            }
        }
    }
    all.sort_by(|a, b| a.0.cmp(&b.0));
    all.into_iter().map(|a| (a.0, a.1)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pack::{from_percent, EMPTY, ROWS};

    type Rows<'a> = &'a dyn Fn(i64, i64) -> Option<(f64, u8)>;

    /// What there is to say of days of a made-up log: how busy it is by its local day and hour, and how hot at that.
    fn said(days: &[i64], row: Rows, of: Option<&str>) -> (Hours, Heats) {
        let digests = |from: i64, to: i64| {
            let mut all: BTreeMap<String, Digest> = BTreeMap::new();
            for d in days.iter().copied().filter(|d| (from..to).contains(d)) {
                let offset = clock::offset(d * DAY_SECONDS);
                let digest = all.entry(String::new()).or_default();
                let mut before: Option<[u8; OWN_COLUMNS]> = None;
                for i in 0..ROWS {
                    let local = d * DAY_SECONDS + i as i64 * STEP + offset;
                    let now = row(day_of(local), local.rem_euclid(DAY_SECONDS) / 3600).map(|(load, heat)| {
                        let mut row = [NONE; OWN_COLUMNS];
                        (row[CPU], row[CPU_HEAT]) = (from_percent(load), heat);
                        row
                    });
                    if let Some(row) = &now {
                        digest.add(local.div_euclid(3600), row, before.as_ref().map(|b| &b[..]), ["", "a card"]);
                    }
                    before = now;
                }
            }
            all
        };
        look_at(&digests, NOW * DAY_SECONDS + 3600, of)
    }

    const NOW: i64 = 20_811;

    /// 20 811, the 24th of December 2026, is a Thursday.
    #[test]
    fn the_quietest_hours_need_three_weeks() {
        let busy = |day: i64, hour: i64| {
            let sunday = (day + 4).rem_euclid(7) == 0;
            Some((if sunday && (2..5).contains(&hour) { 1.0 } else if (day + 4).rem_euclid(7) == 3 && hour == 13 { 4.0 } else { 30.0 }, 50))
        };
        let four: Vec<i64> = (NOW - 28..NOW).collect();
        let (hours, _) = said(&four, &busy, None);
        assert_eq!(hours.len(), 1);
        let told: Vec<_> = hours[0].1.iter().map(|q| (q.weekday, q.hour, q.hours, q.busy.round() as i64)).collect();
        assert_eq!(told, [(0, 2, 3, 1), (3, 13, 1, 4)]);
        assert!(said(&four, &busy, Some("nas")).0.is_empty());
        assert!(said(&four[14..], &busy, None).0.is_empty(), "two weeks are not enough");
        let even = |_, hour| Some((if hour < 12 { 2.0 } else { 3.0 }, 50));
        assert_eq!(said(&four, &even, None).0, [(String::new(), vec![])], "no hour is quieter");
    }

    /// A day as the log has it: each computer by its name, and a load that lasts for two rows or more.
    #[test]
    fn a_day_is_digested_for_each_computer() {
        use crate::pack::{other_column, About, Note, O_CPU, O_CPU_HEAT};
        let mut day = Day::new(20_000);
        for i in [0, 1, 2, 700, 701] {
            let mut row = EMPTY;
            (row[CPU], row[CPU_HEAT]) = (from_percent(if i == 1 { 52.0 } else { 45.0 }), 60);
            (row[other_column(1, O_CPU)], row[other_column(1, O_CPU_HEAT)]) = (from_percent(20.0), 40);
            day.rows[i] = Some(row);
        }
        day.notes.push(Note { row: 0, about: About::Other(1), text: "nas".into() });
        let all = digests_in(&day);
        assert_eq!(all.iter().map(|a| a.0.as_str()).collect::<Vec<_>>(), ["", "nas"]);
        let first = (20_000 * DAY_SECONDS + clock::offset(20_000 * DAY_SECONDS)).div_euclid(3600);
        assert_eq!(all[0].1.hours.iter().map(|h| (*h.0 - first, h.1 .1)).collect::<Vec<_>>(), [(0, 3), (1, 2)]);
        assert_eq!((all[0].1.heat_of(0, "")[4], all[0].1.heat_of(0, "")[5]), ((60.0, 1), (0.0, 0)), "the load of the first three changes, and a gap lies before the fourth");
        assert_eq!(all[1].1.heat_of(0, "")[2], (120.0, 3));
    }

    #[test]
    fn heat_is_compared_at_the_same_load() {
        let warm = |now: u8, before: u8, load_before: f64| {
            move |day: i64, hour: i64| {
                let busy = hour < 6;
                Some(if day > NOW - 60 { (if busy { 55.0 } else { 5.0 }, if busy { now } else { now - 20 }) } else { (if busy { load_before } else { 5.0 }, if busy { before } else { now - 20 }) })
            }
        };
        let days = || (NOW - 118..NOW - 90).chain(NOW - 28..NOW);
        let of = |days: Vec<i64>, row: Rows| said(&days, row, None).1;
        // Six hours of a day at one load are 8 degrees hotter, the other eighteen are as before.
        let hotter = of(days().collect(), &warm(78, 70, 55.0));
        assert_eq!((hotter[0].1[0].part, hotter[0].1[0].ago, (hotter[0].1[0].by * 10.0).round()), ("CPU", Ago::Months, 20.0));
        // A higher load that makes it hotter is no comparison: only the idle hours are alike.
        let harder = of(days().collect(), &warm(78, 60, 25.0));
        assert_eq!(harder[0].1[0].by.round(), 0.0);
        // Two days before are enough hours, half a day is not, and nothing at all is not either.
        assert!(of((NOW - 91..NOW - 90).chain(NOW - 28..NOW).collect(), &|d, h| (d > NOW - 60 || h < 12).then_some((40.0, 70))).is_empty());
        assert!(of((NOW - 28..NOW).collect(), &warm(78, 70, 55.0)).is_empty());
        // The same season a year ago is the better comparison.
        let year = of((NOW - 379..NOW - 351).chain(days()).collect(), &|d, _| Some((40.0, if d > NOW - 60 { 70 } else if d > NOW - 200 { 60 } else { 65 })));
        assert_eq!((year[0].1[0].ago, year[0].1[0].by.round()), (Ago::Year, 5.0));
    }
}
