//! Writes the readings as plain text, so that nobody needs this program to use their own log.

use crate::clock;
use crate::dates::{day_of, DAY_SECONDS};
use crate::diary::What;
use crate::lang::Lang;
use crate::log;
use crate::pack::*;
use crate::span::Span;
use std::io::{BufWriter, Write};
use std::path::Path;

/// This computer's columns but for the watts, which are the last in the log: a script may know the columns by their place, so
/// what came later stands after everything that was there before.
const OWN_BEFORE: usize = WATTS;
const _: () = assert!(WATTS + 1 == OWN_COLUMNS);
const OWN_HEAD: [&str; OWN_BEFORE] = [
    "CPU average %", "CPU highest %", "CPU C", "RAM %", "GPU average %", "GPU highest %", "GPU memory %", "GPU C",
    "Download average B/s", "Download highest B/s", "Upload average B/s", "Upload highest B/s", "Top speed B/s", "Processes",
];
const POWER_HEAD: &str = "Power W (estimate)";
/// An other computer's columns, in the log's order (pack::O_CPU and the rest), and where views_of puts each of them
/// among this computer's columns.
const OTHER_HEAD: [&str; PER_OTHER + 1] = [
    "CPU average %", "CPU highest %", "CPU C", "RAM %", "GPU average %", "GPU C", "download B/s", "upload B/s", "GPU highest %",
    "processes",
];
const OTHER_IN_OWN: [usize; PER_OTHER + 1] = [CPU, CPU_MOST, CPU_HEAT, RAM, GPU, GPU_HEAT, DOWN, UP, GPU_MOST, PROCESSES];
const OWN_NAMES: [(About, &str); 4] = [(About::Cpu, "Processor"), (About::Ram, "RAM total"), (About::Gpu, "Graphics"), (About::Net, "Connection")];

/// A field of words: in quotes, with quotes doubled, and with an apostrophe before a first sign that a spreadsheet
/// would take for a formula (= + - @, a tab or a return), since another computer's name is whatever that computer
/// calls itself.
fn words(text: &str) -> String {
    let guard = text.starts_with(['=', '+', '-', '@', '\t', '\r']);
    format!("\"{}{}\"", if guard { "'" } else { "" }, text.replace('"', "\"\""))
}

/// The first line: the time, then for each computer ticked, in the order of the choice, its figures: this computer's
/// as they have always been, with the names of its parts, and another's each headed with its name. Then the watts of each of
/// them, and the diary.
fn head(who: &[Option<String>]) -> String {
    let mut head = vec!["Local time".to_string(), "UTC offset (minutes)".into()];
    for w in who {
        match w {
            None => {
                head.extend(OWN_HEAD.iter().map(|h| h.to_string()));
                head.extend(OWN_NAMES.iter().map(|n| n.1.to_string()));
            }
            Some(name) => head.extend(OTHER_HEAD.iter().map(|h| words(&format!("{name} {h}")))),
        }
    }
    head.extend(who.iter().map(|w| w.as_ref().map_or(POWER_HEAD.into(), |name| words(&format!("{name} power W (estimate)")))));
    head.push("Diary".into());
    head.join(",")
}

fn figure(column: usize, v: u8) -> String {
    match v {
        NONE => String::new(),
        v if is_rate(column) => format!("{:.0}", to_rate(v)),
        v if column == PROCESSES => format!("{:.0}", to_count(v)),
        v if column == WATTS => format!("{:.1}", to_watts(v)),
        v if is_heat(column) => v.to_string(),
        v => to_percent(v).to_string(),
    }
}

/// What the diary has of the computers ticked in some days, in words, each at its time. English, as the first line is.
/// A pause that had begun before a stretch stands at its beginning.
fn events(places: &log::Places, who: &[Option<String>], spans: &[Span]) -> Vec<(i64, String)> {
    let (Some(first), Some(last)) = (spans.first(), spans.last()) else { return Vec::new() };
    let ticked = |name: &str| who.iter().any(|w| w.as_deref().unwrap_or("").to_lowercase() == name.to_lowercase());
    let (lines, _) = crate::diary::around(places, first.from as i64, last.to as i64);
    let theirs = crate::diary_sums::of(&lines, &ticked);
    let told = lines.iter().zip(theirs).filter(|(l, theirs)| l.what != What::Still && *theirs).map(|(l, _)| l);
    let at = |l: &crate::diary::Line| {
        let begins = spans.iter().map(|s| (s.from as i64 + STEP - 1).div_euclid(STEP) * STEP);
        std::iter::once(l.at).chain(begins.filter(|from| crate::diary_text::reaches(l, *from))).collect::<Vec<_>>()
    };
    let mut all: Vec<(i64, String)> = told.filter_map(|l| Some((at(l), crate::diary_text::say(Lang::En, l)?))).flat_map(|(at, text)| at.into_iter().map(move |a| (a, text.clone()))).collect();
    all.sort_by_key(|e| e.0);
    all
}

/// Writes the readings of the computers ticked (`who`, as in shelf::Wish) in the stretches given: those picked, or
/// else the whole view. A row is written where any of them has a figure. This computer's part names are written on
/// the first row and again when they change. What the
/// diary has of them stands in the last column, in a row of its own where nothing was read then. Gives whether every
/// day could be read.
pub fn write_csv(places: &log::Places, file: &Path, spans: &[Span], who: &[Option<String>]) -> std::io::Result<bool> {
    let spans = crate::summary::join(spans.to_vec());
    let mut out = BufWriter::new(std::fs::File::create(file)?);
    // The mark at the start tells spreadsheets that the text is UTF-8.
    writeln!(out, "\u{feff}{}", head(who))?;
    let (Some(first), Some(last)) = (spans.first(), spans.last()) else { return out.flush().map(|_| true) };
    let (from, to) = (first.from as i64, last.to as i64);
    let inside = |at: i64| spans.iter().any(|s| at as f64 >= s.from && (at as f64) < s.to);
    let mut said: [String; About::COUNT] = std::array::from_fn(|_| String::new());
    let mut all = !log::some_away(places);
    let events = events(places, who, &spans);
    let logged = log::days(places);
    let days: std::collections::BTreeSet<i64> = logged.iter().copied().chain(events.iter().map(|e| day_of(e.0))).collect();
    for number in days.into_iter().filter(|d| (day_of(from)..=day_of(to)).contains(d)) {
        let day = if logged.contains(&number) {
            let (day, whole) = log::read_whole(places, number);
            all &= whole && day.is_some();
            day
        } else {
            None
        };
        let day = day.unwrap_or_else(|| Day::new(number));
        let views = views_of(&day, who);
        for i in 0..day.rows.len() {
            let at = number * DAY_SECONDS + i as i64 * STEP;
            let first = events.partition_point(|e| e.0 < at);
            let told: Vec<&str> = events[first..].iter().take_while(|e| e.0 < at + STEP).map(|e| e.1.as_str()).collect();
            if !inside(at) || (told.is_empty() && views.iter().all(|(rows, _)| rows[i].is_none())) {
                continue;
            }
            let mut name = |about: About| -> String {
                let now = day.notes.iter().rfind(|n| n.about == about && n.row as usize <= i).map(|n| n.text.as_str());
                let before = &mut said[about.index()];
                match now.filter(|n| n != before) {
                    Some(text) => {
                        *before = text.to_string();
                        words(text)
                    }
                    None => String::new(),
                }
            };
            write!(out, "{},{}", clock::plain(at), clock::offset(at) / 60)?;
            for (w, (rows, _)) in who.iter().zip(&views) {
                let row = rows[i].unwrap_or([NONE; OWN_COLUMNS]);
                match w {
                    None => {
                        for (column, v) in row.iter().enumerate().take(OWN_BEFORE) {
                            write!(out, ",{}", figure(column, *v))?;
                        }
                        for (about, _) in OWN_NAMES {
                            // The names only beside a row of this computer's own.
                            let named = if rows[i].is_some() { name(about) } else { String::new() };
                            write!(out, ",{named}")?;
                        }
                    }
                    Some(_) => {
                        for column in OTHER_IN_OWN {
                            write!(out, ",{}", figure(column, row[column]))?;
                        }
                    }
                }
            }
            for (rows, _) in &views {
                write!(out, ",{}", figure(WATTS, rows[i].map_or(NONE, |r| r[WATTS])))?;
            }
            writeln!(out, ",{}", if told.is_empty() { String::new() } else { words(&told.join("; ")) })?;
        }
    }
    out.flush().map(|_| all)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> std::path::PathBuf {
        let folder = std::env::temp_dir().join(format!("hud-csv-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        folder
    }

    /// A day with this computer's readings in rows 10 to 19, "home-server" in the second place from row 10 and
    /// "=pi" in the first place from row 15.
    fn a_day(folder: &Path) {
        let mut day = Day::new(20_000);
        for r in 10..20 {
            let mut row = EMPTY;
            (row[CPU], row[DOWN], row[GPU_HEAT], row[PROCESSES], row[WATTS]) = (41, 0, 60, from_count(312.0), from_watts(88.0));
            (row[other_column(1, O_CPU_HEAT)], row[other_column(1, O_DOWN)], row[other_column(1, O_GPU_MOST)]) = (55, 0, 30);
            if r >= 15 {
                row[other_column(0, O_RAM)] = 100;
                row[other_column(0, O_WATTS)] = from_watts(4.0);
            }
            day.rows[r] = Some(row);
        }
        day.notes.push(Note { row: 10, about: About::Net, text: "Wi-Fi · \"Home, sweet\"".into() });
        day.notes.push(Note { row: 10, about: About::Other(1), text: "home-server".into() });
        day.notes.push(Note { row: 10, about: About::Other(0), text: "=pi".into() });
        std::fs::write(folder.join(crate::dates::write(20_000) + ".hudlog"), day.pack()).unwrap();
    }

    fn lines(file: &Path) -> Vec<String> {
        std::fs::read_to_string(file).unwrap().trim_start_matches('\u{feff}').lines().map(String::from).collect()
    }

    #[test]
    fn a_csv_holds_the_rows_in_view() {
        let folder = folder("view");
        a_day(&folder);
        let file = folder.join("out.csv");
        let from = (20_000 * DAY_SECONDS + 120) as f64;
        write_csv(&log::Places::only(folder.clone()), &file, &[Span { from, to: from + 50.0 }], &[None]).unwrap();
        let lines = lines(&file);
        assert_eq!(lines.len(), 6);
        assert_eq!(lines[0], head(&[None]));
        assert_eq!(lines[0].split(',').count(), 2 + 15 + 4 + 1);
        let count = format!("{:.0}", to_count(from_count(312.0)));
        let watts = figure(WATTS, from_watts(88.0));
        assert!((86.0..90.0).contains(&watts.parse::<f64>().unwrap()), "{watts}");
        // This computer alone: its figures, and its names on the first row only.
        assert!(lines[1].ends_with(&format!(",20.5,,,,,,,60,0,,,,,{count},,,,\"Wi-Fi · \"\"Home, sweet\"\"\",{watts},")), "{}", lines[1]);
        assert!(lines[2].ends_with(&format!(",0,,,,,{count},,,,,{watts},")), "{}", lines[2]);
        // With nothing in the stretch, the first line alone.
        write_csv(&log::Places::only(folder.clone()), &file, &[Span { from: from + 10_000.0, to: from + 10_050.0 }], &[None]).unwrap();
        assert_eq!(super::tests::lines(&file), [head(&[None])]);
        std::fs::remove_dir_all(folder).unwrap();
    }

    /// "the csv will report the selected devices with the segments selected (or all if no segments
    /// are slected)". Only the computers ticked, in the order ticked, each named in the first line; only the rows in
    /// the
    /// picked stretches; a row where none of them has a figure is left out.
    #[test]
    fn a_csv_holds_the_ticked_computers_in_the_picked_stretches() {
        let folder = folder("ticked");
        a_day(&folder);
        let file = folder.join("out.csv");
        let start = (20_000 * DAY_SECONDS) as f64;
        let who = [Some("home-server".to_string()), Some("=pi".to_string())];
        // Two stretches: rows 10 and 11, then rows 16 and 17.
        let picked = [Span { from: start + 100.0, to: start + 120.0 }, Span { from: start + 160.0, to: start + 180.0 }];
        write_csv(&log::Places::only(folder.clone()), &file, &picked, &who).unwrap();
        let lines = lines(&file);
        println!("{}", lines.join("\n"));
        assert_eq!(lines.len(), 5);
        let head = &lines[0];
        assert_eq!(head.split(',').count(), 2 + 11 + 11 + 1);
        assert!(head.contains(",\"home-server CPU average %\","), "{head}");
        // A name that begins as a formula cannot become one in a spreadsheet.
        assert!(head.contains(",\"'=pi CPU average %\","), "{head}");
        assert!(head.ends_with(",\"'=pi processes\",\"home-server power W (estimate)\",\"'=pi power W (estimate)\",Diary"), "{head}");
        // home-server: CPU C 55, download 0, GPU highest 15, no processes; =pi has nothing until row 15, then RAM 50.
        assert!(lines[1].ends_with(",,,55,,,,0,,15,,,,,,,,,,,,,,"), "{}", lines[1]);
        let watts = figure(WATTS, from_watts(4.0));
        assert!(lines[3].ends_with(&format!(",,,55,,,,0,,15,,,,,50,,,,,,,,{watts},")), "{}", lines[3]);
        assert!(lines[1].starts_with(&clock::plain(20_000 * DAY_SECONDS + 100)));
        assert!(lines[3].starts_with(&clock::plain(20_000 * DAY_SECONDS + 160)));
        // This computer and one other, the other first: in that order.
        write_csv(&log::Places::only(folder.clone()), &file, &picked, &[Some("=pi".into()), None]).unwrap();
        let both = super::tests::lines(&file);
        assert_eq!(both[0].split(',').count(), 2 + 11 + 15 + 4 + 1);
        assert_eq!(both.len(), 5, "this computer has rows 10, 11, 16 and 17");
        assert!(both[0].starts_with("Local time,UTC offset (minutes),\"'=pi CPU average %\""));
        assert!(both[0].ends_with(",Processes,Processor,RAM total,Graphics,Connection,\"'=pi power W (estimate)\",Power W (estimate),Diary"), "{}", both[0]);
        let own = figure(WATTS, from_watts(88.0));
        assert!(both[1].ends_with(&format!(",,{own},")) && both[3].ends_with(&format!(",{watts},{own},")), "{} and {}", both[1], both[3]);
        // A computer with nothing in the stretches: its columns, empty, and no rows of its own.
        write_csv(&log::Places::only(folder.clone()), &file, &picked[..1], &[Some("=pi".into())]).unwrap();
        assert_eq!(super::tests::lines(&file).len(), 1);
        std::fs::remove_dir_all(folder).unwrap();
    }

    /// Whoever reads the file by the place of a column finds each of 1.1.0's where it was, for this computer and for others.
    #[test]
    fn the_columns_of_1_1_0_keep_their_places() {
        let own = "CPU average %,CPU highest %,CPU C,RAM %,GPU average %,GPU highest %,GPU memory %,GPU C,Download average B/s,Download highest B/s,Upload average B/s,Upload highest B/s,Top speed B/s,Processes,Processor,RAM total,Graphics,Connection";
        let other = |name: &str| ["CPU average %", "CPU highest %", "CPU C", "RAM %", "GPU average %", "GPU C", "download B/s", "upload B/s", "GPU highest %", "processes"].map(|h| format!("\"{name} {h}\"")).join(",");
        let before = format!("Local time,UTC offset (minutes),{own},{},{}", other("nas"), other("pi"));
        assert_eq!(head(&[None, Some("nas".into()), Some("pi".into())]), before + ",Power W (estimate),\"nas power W (estimate)\",\"pi power W (estimate)\",Diary");
    }

    /// What the diary has of the computers ticked stands beside the readings of its time, or alone where there are none.
    #[test]
    fn a_csv_has_the_diary_in_its_last_column() {
        use crate::diary::{Kind, Line};
        let folder = folder("diary");
        a_day(&folder);
        let start = 20_000 * DAY_SECONDS;
        let line = |at: i64, who: &str, about: &str| Line::new(start + at, What::Began, Kind::Service, who, about);
        let ends = Line::new(start + 3 * DAY_SECONDS, What::Ended, Kind::Silent, "Home-Server", "").with("out", 120);
        crate::diary::add(&folder, 20_000, &[line(112, "home-server", "a"), line(119, "home-server", "\"b\""), line(115, "", "mine"), line(700, "home-server", "c")]).unwrap();
        crate::diary::add(&folder, 20_003, &[ends]).unwrap();
        let file = folder.join("out.csv");
        let span = |a: i64, b: i64| Span { from: (start + a) as f64, to: (start + b) as f64 };
        write_csv(&log::Places::only(folder.clone()), &file, &[span(100, 130), span(690, 4 * DAY_SECONDS)], &[Some("home-server".into())]).unwrap();
        let lines = lines(&file);
        assert_eq!(lines.len(), 1 + 3 + 2, "{lines:#?}");
        assert!(lines[1].ends_with(",15,,,"), "{}", lines[1]);
        assert!(lines[2].ends_with(",15,,,\"home-server: a is not running; home-server: \"\"b\"\" is not running\""), "{}", lines[2]);
        assert!(lines[4].ends_with(",,,,,,,,,,,\"home-server: c is not running\"") && lines[4].starts_with(&clock::plain(start + 700)), "{}", lines[4]);
        assert!(lines[5].ends_with(",\"Home-Server answers again, after 2 minutes\""), "{}", lines[5]);
        assert!(lines.iter().all(|l| !l.contains("mine")));
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn words_cannot_become_formulas() {
        assert_eq!(words("nas"), "\"nas\"");
        assert_eq!(words("say \"hi\""), "\"say \"\"hi\"\"\"");
        for bad in ["=1+1", "+1", "-1", "@SUM(A1)", "\tx", "\rx"] {
            assert!(words(bad).starts_with("\"'"), "{bad}");
        }
    }
}
