//! Writes the readings as plain text, so that nobody needs this program to use their own log.

use crate::clock;
use crate::dates::{day_of, DAY_SECONDS};
use crate::log;
use crate::pack::*;
use crate::span::Span;
use std::io::{BufWriter, Write};
use std::path::Path;

const HEAD: &str = "Local time,UTC offset (minutes),CPU average %,CPU highest %,CPU C,RAM %,GPU average %,\
    GPU highest %,GPU memory %,GPU C,Download average B/s,Download highest B/s,Upload average B/s,\
    Upload highest B/s,Top speed B/s,Processes,Processor,RAM total,Graphics,Connection";

/// Names are written on the first row and again when they change.
pub fn write_csv(folder: &Path, file: &Path, span: Span, archive: bool) -> std::io::Result<()> {
    let mut out = BufWriter::new(std::fs::File::create(file)?);
    // The mark at the start tells spreadsheets that the text is UTF-8.
    writeln!(out, "\u{feff}{HEAD}")?;
    let mut said: [String; 4] = Default::default();
    let (from, to) = (span.from as i64, span.to as i64);
    for number in log::days(folder, archive).into_iter().filter(|d| (day_of(from)..=day_of(to)).contains(d)) {
        let Some(day) = log::read_day(folder, number, archive) else { continue };
        for (i, row) in day.rows.iter().enumerate() {
            let at = number * DAY_SECONDS + i as i64 * STEP;
            let Some(row) = row.filter(|_| at >= from && at < to) else { continue };
            write!(out, "{},{}", clock::plain(at), clock::offset(at) / 60)?;
            for (column, v) in row.into_iter().enumerate() {
                match (column, v) {
                    (_, NONE) => write!(out, ",")?,
                    (DOWN..=TOP, v) => write!(out, ",{:.0}", to_rate(v))?,
                    (PROCESSES, v) => write!(out, ",{:.0}", to_count(v))?,
                    (CPU_HEAT | GPU_HEAT, v) => write!(out, ",{v}")?,
                    (_, v) => write!(out, ",{}", to_percent(v))?,
                }
            }
            for (about, before) in [About::Cpu, About::Ram, About::Gpu, About::Net].into_iter().zip(&mut said) {
                let now = day.notes.iter().rfind(|n| n.about == about && n.row as usize <= i).map(|n| n.text.as_str());
                match now.filter(|n| n != before) {
                    Some(text) => {
                        write!(out, ",\"{}\"", text.replace('"', "\"\""))?;
                        *before = text.to_string();
                    }
                    None => write!(out, ",")?,
                }
            }
            writeln!(out)?;
        }
    }
    out.flush()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_csv_holds_the_rows_in_view() {
        let folder = std::env::temp_dir().join(format!("hud-csv-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let mut day = Day::new(20_000);
        let mut row = EMPTY;
        (row[CPU], row[DOWN], row[GPU_HEAT], row[PROCESSES]) = (41, 0, 60, from_count(312.0));
        for r in 10..20 {
            day.rows[r] = Some(row);
        }
        day.notes.push(Note { row: 10, about: About::Net, text: "Wi-Fi · \"Home, sweet\"".into() });
        std::fs::write(folder.join(crate::dates::write(20_000) + ".hudlog"), day.pack()).unwrap();
        let file = folder.join("out.csv");
        let from = (20_000 * DAY_SECONDS + 120) as f64;
        write_csv(&folder, &file, Span { from, to: from + 50.0 }, false).unwrap();
        let text = std::fs::read_to_string(&file).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), 6);
        let count = format!("{:.0}", to_count(from_count(312.0)));
        let first = format!(",20.5,,,,,,,60,0,,,,,{count},,,,\"Wi-Fi · \"\"Home, sweet\"\"\"");
        assert!(lines[1].ends_with(&first), "{}", lines[1]);
        assert!(lines[2].ends_with(&format!(",0,,,,,{count},,,,")), "{}", lines[2]);
        assert_eq!((HEAD.split(',').count(), lines[2].split(',').count()), (20, 20));
        std::fs::remove_dir_all(folder).unwrap();
    }
}
