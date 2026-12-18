//! Writes a short report of the log as plain text, for a person's own scripts and assistants. It only reads.
//! The name of the network is left out, because it can show where a computer stands.

use crate::clock;
use crate::dates::{self, day_of, DAY_SECONDS};
use crate::lang::Lang;
use crate::log;
use crate::pack::*;
use std::collections::BTreeMap;
use std::io::Write;
use std::path::Path;

pub const ASK: &str = "--report";
const HOUR: i64 = 3600;
const LONGEST: i64 = 366 * DAY_SECONDS;
/// Up to this length the report has a line for every hour, beyond it one for every day.
const HOURLY: i64 = 48 * HOUR;
const GAP: i64 = 60;
const MOST_GAPS: usize = 20;
const FULL: f64 = 95.0;
pub const USAGE: &str = texts!("Use: --report, --report --hours N, or --report --from \"2026-12-17 09:00\" --to \"2026-12-17 18:00\" \
    in local time. --to may be left out. The longest span is 366 days.");

/// The heading in English, the column of the average, the column of the highest value, and the unit.
const MEASURES: [(&str, usize, usize, &str); 7] = [
    ("CPU", CPU, CPU_MOST, "%"),
    (texts!("CPU temperature"), CPU_HEAT, CPU_HEAT, "C"),
    ("RAM", RAM, RAM, "%"),
    ("GPU", GPU, GPU_MOST, "%"),
    (texts!("GPU memory"), GPU_MEMORY, GPU_MEMORY, "%"),
    (texts!("GPU temperature"), GPU_HEAT, GPU_HEAT, "C"),
    // A count has no unit.
    (texts!("Processes"), PROCESSES, PROCESSES, ""),
];

/// The report for a person at the command line, in Windows' display language.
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
    let (from, to) = span(words, dates::now()).map_err(|_| l.tr(USAGE).to_string())?;
    let folder = log::folder().ok_or(l.tr("The system did not say where the log is."))?;
    if log::days(&folder, true).is_empty() {
        #[cfg(windows)]
        return Err(l.tr("There is no log yet. Right-click the meters, choose Settings and tick \"Keep a log of the readings\".").into());
        #[cfg(unix)]
        return Err("There is no log yet. The service writes it soon after it starts; systemctl status taskbar-system-hud shows whether it is running.".into());
    }
    write(&folder, from, to, l)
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
#[derive(Default, Clone, Copy)]
struct Sums {
    rows: i64,
    of: [(f64, f64, f64); MEASURES.len()],
}

impl Sums {
    fn add(&mut self, row: &Row) {
        self.rows += 1;
        for ((sum, count, most), (_, mean, highest, unit)) in self.of.iter_mut().zip(MEASURES) {
            let value = |c: usize| match unit {
                "C" => row[c] as f64,
                "" => to_count(row[c]),
                _ => to_percent(row[c]),
            };
            if row[mean] != NONE {
                *sum += value(mean);
                *count += 1.0;
                *most = most.max(value(if row[highest] == NONE { mean } else { highest }));
            }
        }
    }

    fn pair(&self, i: usize) -> Option<(f64, f64)> {
        let (sum, count, most) = self.of[i];
        (count > 0.0).then(|| (sum / count, most))
    }
}

fn write(folder: &Path, from: i64, to: i64, l: Lang) -> Result<String, String> {
    let long = |seconds: i64| long(seconds, l);
    let hourly = to - from <= HOURLY;
    let step = if hourly { HOUR } else { DAY_SECONDS };
    let mut whole = Sums::default();
    let mut parts: BTreeMap<i64, Sums> = BTreeMap::new();
    let mut full = 0;
    let mut gaps = Vec::new();
    let mut last = from;
    for number in log::days(folder, true).into_iter().filter(|d| (day_of(from)..=day_of(to)).contains(d)) {
        let Some(day) = log::read_day(folder, number, true) else { continue };
        for (i, row) in day.rows.iter().enumerate() {
            let at = number * DAY_SECONDS + i as i64 * STEP;
            let Some(row) = row.filter(|_| at >= from && at < to) else { continue };
            if at - last >= GAP {
                gaps.push((last, at));
            }
            last = at + STEP;
            whole.add(&row);
            let local = at + clock::offset(at);
            parts.entry(local.div_euclid(step) * step).or_default().add(&row);
            full += (row[RAM] != NONE && to_percent(row[RAM]) >= FULL) as i64;
        }
    }
    if whole.rows == 0 {
        return Err(l.fill("The log has no readings from {0} to {1}.", &[&short(from), &short(to)]));
    }
    if to - last >= GAP {
        gaps.push((last, to));
    }

    let mut lines = vec![
        l.fill("Taskbar System HUD, from {0} to {1}, local time.", &[&short(from), &short(to)]),
        l.fill("Readings cover {0} of {1}.", &[&long(whole.rows * STEP), &long(to - from)]),
        String::new(),
        l.tr("Whole span, average and highest:").into(),
    ];
    for (i, (name, _, _, unit)) in MEASURES.iter().enumerate() {
        let name = l.tr(name);
        lines.push(match whole.pair(i) {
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
    if whole.pair(2).is_some() {
        lines.push(l.fill("RAM at {0}% or more: {1}", &[&format!("{FULL:.0}"), &long(full * STEP)]));
    }
    lines.push(String::new());
    lines.push(
        if hourly {
            l.tr("By the hour, average/highest (- is no reading):")
        } else {
            l.tr("By the day, average/highest (- is no reading):")
        }
        .into(),
    );
    lines.push(l.tr("start | minutes read | CPU % | CPU C | RAM % | GPU % | GPU memory % | GPU C | processes").into());
    for (local, sums) in &parts {
        let mut cells = vec![part_name(*local, hourly), (sums.rows * STEP / 60).to_string()];
        cells.extend((0..MEASURES.len()).map(|i| match sums.pair(i) {
            Some((mean, most)) => format!("{mean:.0}/{most:.0}"),
            None => "-".into(),
        }));
        lines.push(cells.join(" | "));
    }
    lines.push(String::new());
    if gaps.is_empty() {
        lines.push(l.tr("No gaps of a minute or more.").into());
    } else {
        let count = gaps.len();
        gaps.sort_by_key(|g| g.0 - g.1);
        gaps.truncate(MOST_GAPS);
        gaps.sort_unstable();
        let some = if count > MOST_GAPS { l.fill(" (the {0} longest of {1})", &[&MOST_GAPS, &count]) } else { String::new() };
        lines.push(l.fill(
            "Gaps of a minute or more{0}. The log does not know why: the computer may have been off or\nasleep, the account signed out, or only the meters or their log switched off.",
            &[&some],
        ));
        lines.extend(gaps.iter().map(|(a, b)| l.fill("{0} to {1} ({2})", &[&short(*a), &short(*b), &long(b - a)])));
    }
    lines.push(String::new());
    #[cfg(windows)]
    lines.push(l.tr("The network's name and speed are in the log, but not in this report. The meters' log window shows them.").into());
    #[cfg(unix)]
    lines.push("The network's speed is in the log, but not in this report. The meters' web page shows it, if it is turned on.".into());
    Ok(lines.join("\n"))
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
        let text = write(&folder, from, from + 3 * HOUR, Lang::En).unwrap();
        for part in [
            "Readings cover 2 h of 3 h.", "CPU: 20 %, highest 100 %", "CPU temperature: not in the log",
            "RAM at 95% or more: 5 min", "(1 h)", "By the hour",
        ] {
            assert!(text.contains(part), "{part}\n{text}");
        }
        assert!(!text.contains("Secret") && !text.contains("Wi-Fi"));
        assert!(write(&folder, from, from + 3 * DAY_SECONDS, Lang::En).unwrap().contains("By the day"));
        assert!(write(&folder, from + 4 * HOUR, from + 5 * HOUR, Lang::En).is_err());
        std::fs::remove_dir_all(folder).unwrap();
    }
}
