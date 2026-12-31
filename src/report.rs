//! Writes a short report of the log as plain text, for a person's own scripts and assistants. It only reads.
//! The name of the network is left out, because it can show where a computer stands.

use crate::clock;
use crate::dates::{self, day_of, DAY_SECONDS};
use crate::lang::Lang;
use crate::log;
use crate::pack::*;
use crate::power::{From, Ways};
use std::collections::BTreeMap;
use std::io::Write;
#[cfg(test)]
use std::path::Path;

pub const ASK: &str = "--report";
const HOUR: i64 = 3600;
const LONGEST: i64 = 366 * DAY_SECONDS;
/// Up to this length the report has a line for every hour, beyond it one for every day.
const HOURLY: i64 = 48 * HOUR;
const GAP: i64 = 60;
const MOST_GAPS: usize = 20;
const FULL: f64 = 95.0;
/// Said by the report and by the log window.
pub const LEFT_OUT: &str = texts!("Some days of the log could not be read just now, so they are left out here. Their folder may be out of reach or in use by another program. Please try again later.");
pub const USAGE: &str = texts!("Use --report, --report --hours N, or --report --from \"2026-12-17 09:00\" --to \"2026-12-17 18:00\". The times \
    are local time. Without --to, the report goes up to now. With --report alone, it covers the last 24 hours. The \
    longest period is 366 days.");

/// The heading in English, the column of the average, the column of the highest value, and the unit.
const MEASURES: [(&str, usize, usize, &str); 8] = [
    ("CPU", CPU, CPU_MOST, "%"),
    (texts!("CPU temperature"), CPU_HEAT, CPU_HEAT, "C"),
    ("RAM", RAM, RAM, "%"),
    ("GPU", GPU, GPU_MOST, "%"),
    (texts!("GPU memory"), GPU_MEMORY, GPU_MEMORY, "%"),
    (texts!("GPU temperature"), GPU_HEAT, GPU_HEAT, "C"),
    // A count has no unit.
    (texts!("Processes"), PROCESSES, PROCESSES, ""),
    POWER,
];

/// What the computer drew, which is an estimate but on a battery (see power.rs). It is the last measure of each list.
const POWER: (&str, usize, usize, &str) = (texts!("Power"), WATTS, WATTS, "W");

/// An other computer's measures, while its meters were shown beside this one's, read from its figures put in this
/// computer's columns (pack::other_row). Its GPU's highest is the highest second, as this computer's is.
const OTHER_MEASURES: [(&str, usize, usize, &str); 7] = [
    ("CPU", CPU, CPU_MOST, "%"),
    (texts!("CPU temperature"), CPU_HEAT, CPU_HEAT, "C"),
    ("RAM", RAM, RAM, "%"),
    ("GPU", GPU, GPU_MOST, "%"),
    (texts!("GPU temperature"), GPU_HEAT, GPU_HEAT, "C"),
    // Logged from 0.3.0 on, when the other computer shares it.
    (texts!("Processes"), PROCESSES, PROCESSES, ""),
    // Logged from 1.2.0 on, when the other computer shares it.
    POWER,
];

/// One other computer's part of the report, under its name.
struct Other {
    name: String,
    whole: Sums,
    parts: BTreeMap<i64, Sums>,
}

type Measures = &'static [(&'static str, usize, usize, &'static str)];

/// The report for a person at the command line, in the language of the windows (lang.rs).
pub fn run(words: &[String]) -> i32 {
    let answer = |l: Lang| match make_in(words, l) {
        Ok(text) => (text + "\n", 0),
        Err(why) => (why + "\n", 1),
    };
    let (text, code) = answer(crate::lang::current());
    let bytes = match console_page() {
        // A console reads the report in its own code page, as PowerShell does when it is piped on. A language the page
        // cannot write is given in English instead, so the report is never garbled.
        Some(page) => in_page(&text, page).or_else(|| in_page(&answer(Lang::En).0, page)).unwrap_or_else(|| text.into_bytes()),
        None => text.into_bytes(),
    };
    let mut out = std::io::stdout();
    let _ = out.write_all(&bytes).and_then(|_| out.flush());
    code
}

/// The code page of the console that started the program, if one did and it is not UTF-8. The program has no console
/// of its own, so it borrows its parent's for a moment to ask.
#[cfg(windows)]
fn console_page() -> Option<u32> {
    use windows::Win32::System::Console::{AttachConsole, FreeConsole, GetConsoleOutputCP, ATTACH_PARENT_PROCESS};
    unsafe {
        AttachConsole(ATTACH_PARENT_PROCESS).ok()?;
        let page = GetConsoleOutputCP();
        let _ = FreeConsole();
        (page != 0 && page != 65001).then_some(page)
    }
}

#[cfg(unix)]
fn console_page() -> Option<u32> {
    None
}

/// The text in a Windows code page, or None if any of it has no place there.
#[cfg(windows)]
pub fn in_page(text: &str, page: u32) -> Option<Vec<u8>> {
    use windows::core::BOOL;
    use windows::Win32::Globalization::{WideCharToMultiByte, WC_NO_BEST_FIT_CHARS};
    let wide: Vec<u16> = text.encode_utf16().collect();
    if wide.is_empty() {
        return Some(Vec::new());
    }
    let mut missing = BOOL(0);
    unsafe {
        let size = WideCharToMultiByte(page, WC_NO_BEST_FIT_CHARS, &wide, None, None, Some(&mut missing));
        if size <= 0 || missing.as_bool() {
            return None;
        }
        let mut out = vec![0u8; size as usize];
        let size = WideCharToMultiByte(page, WC_NO_BEST_FIT_CHARS, &wide, Some(&mut out), None, None);
        (size > 0).then(|| out[..size as usize].to_vec())
    }
}

#[cfg(unix)]
fn in_page(_text: &str, _page: u32) -> Option<Vec<u8>> {
    None
}

/// The report in English, for the connector: the assistant that reads it answers in the person's own language.
pub fn make(words: &[String]) -> Result<String, String> {
    make_in(words, Lang::En)
}

pub fn make_in(words: &[String], l: Lang) -> Result<String, String> {
    let (words, computer) = computer(words).map_err(|_| l.tr(USAGE).to_string())?;
    let (from, to) = span(&words, dates::now()).map_err(|_| l.tr(USAGE).to_string())?;
    let places = log::places().ok_or(l.tr("The program could not find out where the log is."))?;
    if log::days(&places).is_empty() {
        #[cfg(windows)]
        return Err(l.tr("There is no log yet. To start one:\n\n1. Right-click the meters.\n2. Choose \"Settings\".\n3. Tick \"Keep a log of the readings\".").into());
        #[cfg(unix)]
        return Err("There is no log yet. The service writes it soon after it starts. To see whether the service is running, use: systemctl status taskbar-system-hud".into());
    }
    write_for(&places, from, to, l, computer.as_deref())
}

/// Takes "--computer NAME" out of the words, once at most: the report is then of that computer alone.
fn computer(words: &[String]) -> Result<(Vec<String>, Option<String>), String> {
    let mut rest = Vec::new();
    let mut found = None;
    for pair in words.chunks(2) {
        match pair {
            [name, value] if name == "--computer" => {
                let value = value.trim();
                if value.is_empty() || found.replace(value.to_string()).is_some() {
                    return Err(USAGE.into());
                }
            }
            _ => rest.extend(pair.iter().cloned()),
        }
    }
    Ok((rest, found))
}

/// This computer's own name, as Windows or Linux gives it.
fn own_name() -> Option<String> {
    #[cfg(windows)]
    return std::env::var("COMPUTERNAME").ok();
    #[cfg(unix)]
    return std::fs::read_to_string("/proc/sys/kernel/hostname").ok().map(|n| n.trim().to_string());
}

fn span(words: &[String], now: i64) -> Result<(i64, i64), String> {
    let (mut hours, mut from, mut to) = (None, None, None);
    for pair in words.chunks(2) {
        let [name, value] = pair else { return Err(USAGE.into()) };
        let place = match name.as_str() {
            "--hours" => &mut hours,
            "--from" => &mut from,
            "--to" => &mut to,
            _ => return Err(USAGE.into()),
        };
        let read = if name == "--hours" { value.parse().ok().filter(|h| *h > 0) } else { moment(value) };
        if place.replace(read.ok_or(USAGE)?).is_some() {
            return Err(USAGE.into());
        }
    }
    let span = match (hours, from, to) {
        (None, None, None) => (now - DAY_SECONDS, now),
        (Some(h), None, None) if h <= LONGEST / HOUR => (now - h * HOUR, now),
        (None, Some(from), to) => (from, to.unwrap_or(now).min(now)),
        _ => return Err(USAGE.into()),
    };
    if span.0 >= span.1 || span.1 - span.0 > LONGEST {
        return Err(USAGE.into());
    }
    Ok(span)
}

/// Reads "2026-12-17 09:00" or "2026-12-17" by the local clock.
fn moment(text: &str) -> Option<i64> {
    let (day, time) = text.trim().split_once([' ', 'T']).unwrap_or((text.trim(), "00:00"));
    // Seconds are read and left out.
    let parts = time.split(':').map(|p| p.parse::<u8>().ok().map(i64::from)).collect::<Option<Vec<i64>>>()?;
    let (hour, minute) = match parts[..] {
        [hour, minute] => (hour, minute),
        [hour, minute, second] if second < 60 => (hour, minute),
        _ => return None,
    };
    let local = dates::read(day).filter(|_| hour < 24 && minute < 60)? * DAY_SECONDS + hour * HOUR + minute * 60;
    Some(local - clock::offset(local - clock::offset(local)))
}

/// Average and highest of each measure, over the rows that have it.
#[derive(Clone)]
struct Sums {
    measures: Measures,
    rows: i64,
    of: Vec<(f64, f64, f64)>,
    busy: crate::diary_sums::Busy,
    ways: Ways,
}

impl Sums {
    fn new(measures: Measures) -> Sums {
        Sums { measures, rows: 0, of: vec![(0.0, 0.0, 0.0); measures.len()], ways: Ways::default(), busy: Default::default() }
    }

    /// Adds a row. This computer's rows all count, even one without its measures; the other computer's count only
    /// where it reported.
    fn add(&mut self, row: &Row, way: Option<From>) {
        self.rows += 1;
        self.busy.add(row);
        self.ways.add(way.filter(|_| row[WATTS] != NONE));
        for ((sum, count, most), (_, mean, highest, unit)) in self.of.iter_mut().zip(self.measures) {
            let value = |c: usize| match *unit {
                "C" => row[c] as f64,
                "" => to_count(row[c]),
                "W" => to_watts(row[c]),
                _ => to_percent(row[c]),
            };
            if row[*mean] != NONE {
                *sum += value(*mean);
                *count += 1.0;
                *most = most.max(value(if row[*highest] == NONE { *mean } else { *highest }));
            }
        }
    }

    fn pair(&self, i: usize) -> Option<(f64, f64)> {
        let (sum, count, most) = self.of[i];
        (count > 0.0).then(|| (sum / count, most))
    }

    /// The energy used, in watt-hours, while the log has watts: a row is ten seconds of them.
    fn energy(&self) -> Option<f64> {
        let (sum, count, _) = *self.of.last()?;
        (count > 0.0).then(|| sum * STEP as f64 / HOUR as f64)
    }
}

#[cfg(test)]
fn write(folder: &Path, from: i64, to: i64, l: Lang) -> Result<String, String> {
    write_for(&log::Places::only(folder.into()), from, to, l, None)
}

/// The report of every computer in the log, or of one: this computer by its own name or as "this computer", or
/// another by the name the report gives it, such as "raspberrypi (2)". Names are matched without regard to case.
fn write_for(places: &log::Places, from: i64, to: i64, l: Lang, computer: Option<&str>) -> Result<String, String> {
    let long = |seconds: i64| long(seconds, l);
    let hourly = to - from <= HOURLY;
    let step = if hourly { HOUR } else { DAY_SECONDS };
    let mut whole = Sums::new(&MEASURES);
    let mut parts: BTreeMap<i64, Sums> = BTreeMap::new();
    // Each other computer by its name, in the order first seen, whichever place in Settings it was shown in: a place
    // may show another computer later, and a computer may move to another place.
    let mut others: Vec<Other> = Vec::new();
    let mut full = 0;
    let mut gaps = Vec::new();
    let mut last = from;
    let mut left_out = log::some_away(places);
    for number in log::days(places).into_iter().filter(|d| (day_of(from)..=day_of(to)).contains(d)) {
        let (day, whole_day) = log::read_whole(places, number);
        if !whole_day {
            // Not a gap: what it holds is not known.
            left_out = true;
            let begins = (number * DAY_SECONDS).max(from);
            if begins - last >= GAP {
                gaps.push((last, begins));
            }
            last = ((number + 1) * DAY_SECONDS).min(to);
            continue;
        }
        let Some(day) = day else { continue };
        let names = other_names(&day);
        let twice = crate::pack::doubled(&day, &names);
        let places = places_in(&day);
        let mut kinds = Kinds::of(&day);
        for (i, row) in day.rows.iter().enumerate() {
            kinds.reach(i);
            let at = number * DAY_SECONDS + i as i64 * STEP;
            let Some(row) = row.filter(|_| at >= from && at < to) else { continue };
            let local = at + clock::offset(at);
            for k in places.iter().copied() {
                let Some(theirs) = other_row(&row, k) else { continue };
                // Two places under one name in the same row are two computers, or one counted twice.
                let Some(name) = shown_name(&row, &names[i], k, &twice) else { continue };
                let name = if name.is_empty() { l.tr("Other").to_string() } else { name };
                let at = match others.iter().position(|o| o.name == name) {
                    Some(at) => at,
                    None => {
                        others.push(Other { name, whole: Sums::new(&OTHER_MEASURES), parts: BTreeMap::new() });
                        others.len() - 1
                    }
                };
                let other = &mut others[at];
                other.whole.add(&theirs, kinds.of_place(Some(k)));
                other.parts.entry(local.div_euclid(step) * step).or_insert_with(|| Sums::new(&OTHER_MEASURES)).add(&theirs, None);
            }
            if at - last >= GAP {
                gaps.push((last, at));
            }
            last = at + STEP;
            whole.add(&row, kinds.of_place(None));
            parts.entry(local.div_euclid(step) * step).or_insert_with(|| Sums::new(&MEASURES)).add(&row, None);
            full += (row[RAM] != NONE && to_percent(row[RAM]) >= FULL) as i64;
        }
    }
    if whole.rows == 0 {
        let none = l.fill("The log has no readings from {0} to {1}.", &[&short(from), &short(to)]);
        return Err(if left_out { format!("{none} {}", l.tr(LEFT_OUT)) } else { none });
    }
    if to - last >= GAP {
        gaps.push((last, to));
    }
    let mut alone = None;
    if let Some(want) = computer.map(str::trim) {
        // Another computer that has this computer's own name is found by it; "this computer" always means this one.
        let other = others.iter().position(|o| o.name.to_lowercase() == want.to_lowercase());
        let mine = want.eq_ignore_ascii_case("this computer") || (other.is_none() && own_name().is_some_and(|n| n.eq_ignore_ascii_case(want)));
        if !mine {
            let Some(i) = other else {
                let (a, b) = (short(from), short(to));
                return Err(if others.is_empty() {
                    l.fill("There are no readings of another computer from {0} to {1}.", &[&a, &b])
                } else {
                    let names: Vec<&str> = others.iter().map(|o| o.name.as_str()).collect();
                    l.fill("There are no readings of a computer called {0} from {1} to {2}. There are readings of: {3}.", &[&want, &a, &b, &names.join(", ")])
                });
            };
            alone = Some(i);
        }
        // This computer alone, or another alone: the others are left out.
        others = match alone {
            Some(i) => vec![others.swap_remove(i)],
            None => Vec::new(),
        };
    }

    // What the diary has of this time, of all of them or of the one asked for.
    let mut busy: Vec<(String, _)> = if alone.is_none() { vec![(String::new(), whole.busy.clone())] } else { Vec::new() };
    busy.extend(others.iter().map(|o| (o.name.clone(), o.whole.busy.clone())));
    let of = computer.map(|_| busy[0].0.clone());
    let (diary, all_read) = crate::diary_text::report(l, places, from, to, of.as_deref(), &busy);
    left_out |= !all_read;

    let mut lines = vec![l.fill("Taskbar System HUD, from {0} to {1}, local time.", &[&short(from), &short(to)])];
    if left_out {
        lines.push(l.tr(LEFT_OUT).into());
    }
    let span_lines = |sums: &Sums, lines: &mut Vec<String>| {
        for (i, (name, _, _, unit)) in sums.measures.iter().enumerate() {
            let name = l.tr(name);
            lines.push(match sums.pair(i) {
                Some((mean, most)) => {
                    if unit.is_empty() {
                        l.fill("{0}: average {1}, highest {2}", &[&name, &format!("{mean:.0}"), &format!("{most:.0}")])
                    } else {
                        l.fill("{0}: {1} {2}, highest {3} {2}", &[&name, &format!("{mean:.0}"), unit, &format!("{most:.0}")])
                    }
                }
                None => l.fill("{0}: not in the log", &[&name]),
            });
        }
        if let (Some(energy), Some(how)) = (sums.energy(), sums.ways.sentence()) {
            let (energy, with) = (crate::power::energy(energy), sums.of.last().map_or(0.0, |o| o.1));
            let used = if crate::power::partly(with, sums.rows as f64) {
                l.fill("Energy used in the {1} with a power reading: about {0}.", &[&energy, &long(with as i64 * STEP)])
            } else {
                l.fill("Energy used in the time that was logged: about {0}.", &[&energy])
            };
            lines.push(format!("{used} {}", l.tr(how)));
        }
    };
    let part_lines = |parts: &BTreeMap<i64, Sums>, lines: &mut Vec<String>| {
        for (local, sums) in parts {
            let mut cells = vec![part_name(*local, hourly), (sums.rows * STEP / 60).to_string()];
            cells.extend((0..sums.measures.len()).map(|i| match sums.pair(i) {
                Some((mean, most)) => format!("{mean:.0}/{most:.0}"),
                None => "-".into(),
            }));
            lines.push(cells.join(" | "));
        }
    };
    if alone.is_none() {
        lines.push(l.fill("There are readings for {0} of {1}.", &[&long(whole.rows * STEP), &long(to - from)]));
        lines.push(String::new());
        lines.push(l.tr("The whole period, average and highest:").into());
    } else {
        lines.push(String::new());
    }
    let own = alone.is_none();
    if own {
        span_lines(&whole, &mut lines);
    }
    if own && whole.pair(2).is_some() {
        lines.push(l.fill("RAM at {0}% or more: {1}", &[&format!("{FULL:.0}"), &long(full * STEP)]));
    }
    if own {
        lines.push(String::new());
        lines.push(
            if hourly {
                l.tr("By the hour, average/highest (- means no reading):")
            } else {
                l.tr("By the day, average/highest (- means no reading):")
            }
            .into(),
        );
        lines.push(l.tr("start | minutes read | CPU % | CPU C | RAM % | GPU % | GPU memory % | GPU C | processes | W").into());
        part_lines(&parts, &mut lines);
        lines.push(String::new());
    }
    // The other computers' figures, logged while their meters were shown beside this one's.
    for other in &others {
        let name = &other.name;
        lines.push(l.fill("{0}, another computer whose meters were shown. There are readings for {1}. Average and highest:", &[name, &long(other.whole.rows * STEP)]));
        span_lines(&other.whole, &mut lines);
        lines.push(String::new());
        lines.push(if hourly {
            l.fill("{0} by the hour, average/highest (- means no reading):", &[name])
        } else {
            l.fill("{0} by the day, average/highest (- means no reading):", &[name])
        });
        lines.push(l.tr("start | minutes read | CPU % | CPU C | RAM % | GPU % | GPU C | processes | W").into());
        part_lines(&other.parts, &mut lines);
        lines.push(String::new());
    }
    if !own {
        lines.extend(diary);
        // Another computer's gaps are not this log's: it may have been off, or out of reach, or not shown.
        return Ok(lines.join("\n").trim_end().to_string());
    }
    if gaps.is_empty() {
        lines.push(l.tr("No gaps of a minute or more.").into());
    } else {
        let count = gaps.len();
        gaps.sort_by_key(|g| g.0 - g.1);
        gaps.truncate(MOST_GAPS);
        gaps.sort_unstable();
        let some = if count > MOST_GAPS { l.fill(" (the {0} longest of {1})", &[&MOST_GAPS, &count]) } else { String::new() };
        lines.push(l.fill(
            "Gaps of a minute or more{0}. If a gap has no reason beside it, the reason is not known. The computer may have been off or\nasleep, the account signed out, or only the meters or their log turned off.",
            &[&some],
        ));
        let starts = crate::diary::around(places, from, to).0;
        lines.extend(gaps.iter().map(|(a, b)| {
            let gap = l.fill("{0} to {1} ({2})", &[&short(*a), &short(*b), &long(b - a)]);
            match why(&starts, *a, *b) {
                Some(why) => format!("{gap}: {}", l.tr(why)),
                None => gap,
            }
        }));
    }
    if !diary.is_empty() {
        lines.push(String::new());
        lines.extend(diary);
    }
    lines.push(String::new());
    #[cfg(windows)]
    lines.push(l.tr("The network's name and speed are in the log, but not in this report. The meters' log window shows them.").into());
    #[cfg(unix)]
    lines.push("The network's speed is in the log, but not in this report. The meters' web page shows it, if it is turned on.".into());
    Ok(lines.join("\n"))
}

/// How the computer stopped at the beginning of a gap, if the diary has a start in it that says so.
fn why(lines: &[crate::diary::Line], from: i64, to: i64) -> Option<&'static str> {
    use crate::stopped::Stop;
    let start = lines.iter().filter(|l| l.what == crate::diary::What::Started && l.who.is_empty()).find(|l| (from..to + GAP).contains(&l.at))?;
    Some(match Stop::read(start.figure("stop")?)? {
        Stop::InOrder => texts!("the computer was shut down normally"),
        Stop::WithoutWarning => texts!("the computer stopped without warning (a crash or a power cut)"),
    })
}

fn short(utc: i64) -> String {
    clock::plain(utc)[..16].to_string()
}

fn part_name(local: i64, hourly: bool) -> String {
    let day = dates::write(day_of(local));
    if hourly {
        format!("{day} {:02}:00", local.rem_euclid(DAY_SECONDS) / HOUR)
    } else {
        day
    }
}

fn long(seconds: i64, l: Lang) -> String {
    match (seconds / HOUR, seconds % HOUR / 60) {
        (0, m) => l.fill("{0} min", &[&m]),
        (h, 0) => l.fill("{0} h", &[&h]),
        (h, m) => l.fill("{0} h {1} min", &[&h, &m]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Sixteen other computers at once each get their part of the report, for the assistant as for a script.
    #[test]
    fn sixteen_computers_each_get_their_part() {
        let folder = std::env::temp_dir().join(format!("hud-sixteen-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let mut day = Day::new(20_000);
        for i in 0..360 {
            let mut row = EMPTY;
            row[CPU] = 40;
            for k in 0..OTHERS {
                (row[other_column(k, O_CPU)], row[other_column(k, O_CPU_MOST)]) = (10 + k as u8, 10 + k as u8);
            }
            day.rows[i] = Some(row);
        }
        for k in 0..OTHERS as u8 {
            day.notes.push(Note { row: 0, about: About::Other(k), text: format!("pc{k}") });
        }
        std::fs::write(folder.join(dates::write(20_000) + ".hudlog"), day.pack()).unwrap();
        let from = 20_000 * DAY_SECONDS;
        let text = write(&folder, from, from + HOUR, Lang::En).unwrap();
        std::fs::remove_dir_all(&folder).unwrap();
        for k in 0..OTHERS {
            assert!(text.contains(&format!("pc{k}, another computer whose meters were shown. There are readings for 1 h.")), "pc{k}: {text}");
        }
        assert_eq!(OTHERS, 16);
    }

    /// Two computers shown at once under one name are reported apart, each for the time it was read,
    /// and one computer listed at two addresses is not counted twice under one name.
    #[test]
    fn two_computers_with_one_name_are_reported_apart() {
        let folder = std::env::temp_dir().join(format!("hud-f1-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let mut day = Day::new(20_000);
        for i in 0..360 {
            let mut row = EMPTY;
            row[CPU] = 40;
            (row[other_column(0, O_CPU)], row[other_column(0, O_CPU_MOST)]) = (20, 20);
            (row[other_column(1, O_CPU)], row[other_column(1, O_CPU_MOST)]) = (180, 180);
            day.rows[i] = Some(row);
        }
        for k in 0..2 {
            day.notes.push(Note { row: 0, about: About::Other(k), text: "raspberrypi".into() });
        }
        std::fs::write(folder.join(dates::write(20_000) + ".hudlog"), day.pack()).unwrap();
        let from = 20_000 * DAY_SECONDS;
        let text = write(&folder, from, from + HOUR, Lang::En).unwrap();
        std::fs::remove_dir_all(&folder).unwrap();
        println!("{text}");
        assert!(text.contains("raspberrypi (1), another computer whose meters were shown. There are readings for 1 h."), "{text}");
        assert!(text.contains("raspberrypi (2), another computer whose meters were shown. There are readings for 1 h."), "{text}");
        assert!(!text.contains("There are readings for 2 h"));
    }

    /// Another computer with this computer's own name is reported alone by that name; "this computer"
    /// still means this one.
    #[test]
    fn another_computer_with_this_ones_name_can_be_asked_for() {
        let Some(own) = own_name() else { return };
        let folder = std::env::temp_dir().join(format!("hud-f15-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let mut day = Day::new(20_000);
        for i in 0..360 {
            let mut row = EMPTY;
            row[CPU] = 40;
            (row[other_column(0, O_CPU)], row[other_column(0, O_CPU_MOST)]) = (180, 180);
            day.rows[i] = Some(row);
        }
        day.notes.push(Note { row: 0, about: About::Other(0), text: own.to_lowercase() });
        std::fs::write(folder.join(dates::write(20_000) + ".hudlog"), day.pack()).unwrap();
        let from = 20_000 * DAY_SECONDS;
        let asked = write_for(&log::Places::only(folder.clone()), from, from + HOUR, Lang::En, Some(&own.to_lowercase())).unwrap();
        let this = write_for(&log::Places::only(folder.clone()), from, from + HOUR, Lang::En, Some("this computer")).unwrap();
        std::fs::remove_dir_all(&folder).unwrap();
        assert!(asked.contains("another computer whose meters were shown"), "{asked}");
        assert!(!this.contains("another computer whose meters were shown"), "{this}");
    }

    /// The connector's computer argument: one other computer alone, by its name in any case; this computer alone as
    /// "this computer"; a name not in the span names those that are.
    #[test]
    fn one_computer_is_reported_alone_by_its_name() {
        let folder = std::env::temp_dir().join(format!("hud-one-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        // The diary of that hour: each computer's own lines come with it alone.
        use crate::diary::{Kind, Line, What};
        let line = |who: &str, about: &str| Line::new(20_000 * DAY_SECONDS + 600, What::Began, Kind::Service, who, about);
        crate::diary::add(&folder, 20_000, &[line("", "own-web"), line("Pi", "pi-web"), line("nas", "nas-web")]).unwrap();
        let mut day = Day::new(20_000);
        for i in 0..360 {
            let mut row = EMPTY;
            row[CPU] = 40;
            (row[other_column(0, O_CPU)], row[other_column(0, O_CPU_MOST)]) = (20, 20);
            (row[other_column(1, O_CPU)], row[other_column(1, O_CPU_MOST)]) = (180, 180);
            day.rows[i] = Some(row);
        }
        day.notes.push(Note { row: 0, about: About::Other(0), text: "nas".into() });
        day.notes.push(Note { row: 0, about: About::Other(1), text: "Pi".into() });
        std::fs::write(folder.join(dates::write(20_000) + ".hudlog"), day.pack()).unwrap();
        let from = 20_000 * DAY_SECONDS;
        let only = |who: &str| write_for(&log::Places::only(folder.clone()), from, from + HOUR, Lang::En, Some(who));
        let pi = only("pi").unwrap();
        println!("{pi}");
        assert!(pi.contains("Pi, another computer whose meters were shown. There are readings for 1 h.") && pi.contains("CPU: 90 %, highest 90 %"), "{pi}");
        assert!(pi.contains("What changed\n") && pi.contains("  Pi: pi-web is not running") && !pi.contains("own-web"), "{pi}");
        assert!(pi.contains("How busy each computer was\n") && pi.contains("\nPi, 1 hour in the log: processor at 90% or more: 1 hour \u{b7} nearly idle: 0% of the time"), "{pi}");
        assert!(!pi.contains("nas") && !pi.contains("The whole period") && !pi.contains("gaps") && !pi.contains("CPU: 20 %"), "{pi}");
        let mine = only("This Computer").unwrap();
        assert!(mine.contains("The whole period, average and highest:") && mine.contains("CPU: 20 %"), "{mine}");
        assert!(!mine.contains("another computer"), "{mine}");
        assert!(mine.contains("  This computer: own-web is not running") && !mine.contains("pi-web") && !mine.contains("Pi,"), "{mine}");
        if let Some(name) = own_name() {
            assert_eq!(only(&name.to_uppercase()).unwrap(), mine);
        }
        let missing = only("printer").unwrap_err();
        assert!(missing.contains("There are no readings of a computer called printer") && missing.contains("There are readings of: nas, Pi."), "{missing}");
        // Every computer, without the argument.
        let all = write_for(&log::Places::only(folder.clone()), from, from + HOUR, Lang::En, None).unwrap();
        assert_eq!(all.matches("another computer whose meters were shown").count(), 2);
        assert!(["own-web", "pi-web", "nas-web", "\nnas, 1 hour in", "\nThis computer, 1 hour in"].iter().all(|t| all.contains(t)), "{all}");
        std::fs::remove_dir_all(folder).unwrap();
        // The argument is taken from the words once, and not empty.
        let w = |t: &str| t.split('|').filter(|x| !x.is_empty()).map(String::from).collect::<Vec<_>>();
        assert_eq!(computer(&w("--hours|3|--computer|nas")).unwrap(), (w("--hours|3"), Some("nas".into())));
        assert_eq!(computer(&w("--computer|raspberrypi (2)")).unwrap().1, Some("raspberrypi (2)".into()));
        assert!(computer(&w("--computer|a|--computer|b")).is_err());
        assert!(computer(&["--computer".to_string(), " ".to_string()]).is_err());
    }

    /// The report goes to a console in its own code page, or in English when the page
    /// has no place for the language's letters.
    #[cfg(windows)]
    #[test]
    fn the_report_is_written_in_the_console_code_page() {
        assert_eq!(in_page("längste", 437).unwrap(), b"l\x84ngste");
        assert_eq!(in_page("längste", 850).unwrap(), b"l\x84ngste");
        assert!(in_page("用法：--report", 437).is_none());
        assert!(in_page("用法：--report", 936).is_some());
        assert!(in_page("使い方", 932).is_some());
        assert_eq!(in_page(Lang::En.tr(USAGE), 437).unwrap(), Lang::En.tr(USAGE).as_bytes());
    }

    fn words(text: &str) -> Vec<String> {
        text.split('|').filter(|w| !w.is_empty()).map(str::to_string).collect()
    }

    #[test]
    fn the_span_is_read_as_it_was_typed() {
        let now = 1_800_000_000;
        let of = |text| span(&words(text), now).ok();
        assert_eq!(of(""), Some((now - DAY_SECONDS, now)));
        assert_eq!(of("--hours|3"), Some((now - 3 * HOUR, now)));
        let (from, to) = of("--from|2026-12-17 09:00|--to|2026-12-17 18:30").unwrap();
        assert_eq!((clock::plain(from), to - from), ("2026-12-17 09:00:00".into(), 9 * HOUR + 1800));
        assert_eq!(of("--from|2026-12-17T09:00:59").map(|s| clock::plain(s.0)), Some("2026-12-17 09:00:00".into()));
        assert_eq!(of("--from|2026-12-17").map(|s| clock::plain(s.0)), Some("2026-12-17 00:00:00".into()));
        for wrong in [
            "--hours", "--hours|0", "--hours|-3", "--hours|x", "--hours|99999999999999999", "--to|2026-12-17", "--other|1",
            "--from|2026-12-17 24:00", "--from|2026-12-17|--to|2026-12-16", "--from|2020-01-01", "--hours|1|--hours|2",
            "--hours|1|--from|2026-12-17", "--from|é", "--from|2026-12-17 9", "--from|2026-12-17 09:00:61", "--from|2026-12-17 09:00:00Z", "--from|2026-12-17 é:1",
        ] {
            assert_eq!(of(wrong), None, "{wrong}");
        }
    }

    #[test]
    fn a_report_has_figures_gaps_and_no_network() {
        let folder = std::env::temp_dir().join(format!("hud-report-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let mut day = Day::new(20_000);
        for i in (0..360).chain(720..1080) {
            let mut row = EMPTY;
            (row[CPU], row[CPU_MOST], row[RAM]) = (40, if i == 5 { 200 } else { 60 }, if i < 30 { 192 } else { 100 });
            day.rows[i] = Some(row);
        }
        day.notes.push(Note { row: 0, about: About::Net, text: "Wi-Fi \u{b7} Secret place".into() });
        std::fs::write(folder.join(dates::write(20_000) + ".hudlog"), day.pack()).unwrap();
        let from = 20_000 * DAY_SECONDS;
        // The gap has its reason where the diary knows it, and says so where not.
        let gap = |stop: Option<i64>| {
            let _ = std::fs::remove_file(crate::diary::path(&folder, 20_000));
            let start = crate::diary::Line::new(from + 2 * HOUR - 40, crate::diary::What::Started, crate::diary::Kind::Computer, "", "");
            crate::diary::add(&folder, 20_000, &[stop.map_or(start.clone(), |s| start.with("stop", s))]).unwrap();
            let text = write(&folder, from, from + 3 * HOUR, Lang::En).unwrap();
            assert!(text.contains("the reason is not known. The computer may have been off or"));
            text.lines().find(|l| l.contains(" (1 h)")).unwrap().split_once(" (1 h)").unwrap().1.to_string()
        };
        assert_eq!([gap(Some(1)), gap(Some(2)), gap(Some(0)), gap(None)], [": the computer was shut down normally", ": the computer stopped without warning (a crash or a power cut)", "", ""]);
        std::fs::remove_file(crate::diary::path(&folder, 20_000)).unwrap();
        let text = write(&folder, from, from + 3 * HOUR, Lang::En).unwrap();
        for part in [
            "There are readings for 2 h of 3 h.", "CPU: 20 %, highest 100 %", "CPU temperature: not in the log",
            "RAM at 95% or more: 5 min", "(1 h)", "By the hour", "Power: not in the log",
        ] {
            assert!(text.contains(part), "{part}\n{text}");
        }
        assert!(!text.contains("Secret") && !text.contains("Wi-Fi"));
        assert!(write(&folder, from, from + 3 * DAY_SECONDS, Lang::En).unwrap().contains("By the day"));
        assert!(write(&folder, from + 4 * HOUR, from + 5 * HOUR, Lang::En).is_err());
        assert!(!text.contains("another computer") && !text.contains("Energy used"));
        std::fs::remove_dir_all(folder).unwrap();
    }

    /// The other computer's figures, logged while its meters were shown, get their own part of the report, under its
    /// name, counting only the time it reported.
    #[test]
    fn a_report_holds_the_other_computer_too() {
        let folder = std::env::temp_dir().join(format!("hud-report-other-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let mut day = Day::new(20_000);
        for i in 0..360 {
            let mut row = EMPTY;
            row[CPU] = 40;
            if i >= 90 {
                row[WATTS] = from_watts(100.0);
            }
            if i >= 180 {
                let at = |c| other_column(0, c);
                (row[at(O_CPU)], row[at(O_CPU_MOST)], row[at(O_CPU_HEAT)], row[at(O_RAM)]) = (20, 100, 61, 132);
                row[at(O_WATTS)] = from_watts(6.0);
            }
            day.rows[i] = Some(row);
        }
        day.notes.push(Note { row: 180, about: About::Other(0), text: "home-server".into() });
        day.notes.push(Note { row: 90, about: About::Power, text: "chips".into() });
        day.notes.push(Note { row: 180, about: About::OtherPower(0), text: "load".into() });
        std::fs::write(folder.join(dates::write(20_000) + ".hudlog"), day.pack()).unwrap();
        let from = 20_000 * DAY_SECONDS;
        let text = write(&folder, from, from + HOUR, Lang::En).unwrap();
        for part in [
            // Three quarters of an hour at 100 W, and half an hour at 6 W, each with how it was made.
            "Energy used in the 45 min with a power reading: about 75 Wh. Estimated: the processor and graphics report the power they use",
            "Energy used in the time that was logged: about 3.0 Wh. Rough estimate: it is worked out only from how busy the processor is",
            "home-server, another computer whose meters were shown. There are readings for 30 min. Average and highest:",
            "CPU temperature: 61 C, highest 61 C", "GPU: not in the log", "home-server by the hour",
            "start | minutes read | CPU % | CPU C | RAM % | GPU % | GPU C", "| 30 | 10/50 | 61/61 |",
        ] {
            assert!(text.contains(part), "{part}\n{text}");
        }
        std::fs::remove_dir_all(folder).unwrap();
    }

    /// Two computers shown one after the other in the same place, and a third in another place, each get their own
    /// part under their own name, with their own figures. The GPU's highest is its highest second.
    #[test]
    fn each_other_computer_has_its_own_part() {
        let folder = std::env::temp_dir().join(format!("hud-report-many-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let mut day = Day::new(20_000);
        for i in 0..360 {
            let mut row = EMPTY;
            row[CPU] = 40;
            let first = |c| other_column(0, c);
            (row[first(O_CPU)], row[first(O_CPU_MOST)]) = if i < 180 { (20, 20) } else { (180, 180) };
            let third = |c| other_column(2, c);
            (row[third(O_GPU)], row[third(O_GPU_MOST)]) = (10, 160);
            day.rows[i] = Some(row);
        }
        day.notes.push(Note { row: 0, about: About::Other(0), text: "nas".into() });
        day.notes.push(Note { row: 180, about: About::Other(0), text: "tablet".into() });
        day.notes.push(Note { row: 0, about: About::Other(2), text: "laptop".into() });
        std::fs::write(folder.join(dates::write(20_000) + ".hudlog"), day.pack()).unwrap();
        let from = 20_000 * DAY_SECONDS;
        let text = write(&folder, from, from + HOUR, Lang::En).unwrap();
        let part = |name: &str| text.split(&format!("{name}, another computer")).nth(1).unwrap().split("by the hour").next().unwrap().to_string();
        assert!(part("nas").contains("There are readings for 30 min") && part("nas").contains("CPU: 10 %, highest 10 %"), "{text}");
        assert!(part("tablet").contains("There are readings for 30 min") && part("tablet").contains("CPU: 90 %, highest 90 %"), "{text}");
        assert!(part("laptop").contains("There are readings for 1 h") && part("laptop").contains("GPU: 5 %, highest 80 %"), "{text}");
        assert_eq!(text.matches("another computer whose meters were shown").count(), 3);
        std::fs::remove_dir_all(folder).unwrap();
    }
}
