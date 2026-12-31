//! The totals for the stretches of time a person picks on the log window's graphs: Shift and drag picks one, Ctrl
//! as well adds more. Averages are weighted by the readings each row stands for, so a five-minute average far out
//! counts for the rows it holds and no more.

use crate::dates::{day_of, DAY_SECONDS};
use crate::heat::Unit;
use crate::lang::{fill, tr};
use crate::pack::*;
use crate::shelf::{Shelf, View};
use crate::span::Span;

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Percent,
    Heat,
    Count,
    Watts,
}

/// The log window's graphs (chart::METERS), as bits of its `shown`: a total is listed only while its graph is shown.
const CPU_GRAPH: u8 = 1;
const RAM_GRAPH: u8 = 2;
const GPU_GRAPH: u8 = 4;
const NET_GRAPH: u8 = 8;
const HEAT_GRAPH: u8 = 16;
const POWER_GRAPH: u8 = 32;

/// What is summed: its name, its column, the column of its highest values, how it is written, and its graph.
const MEASURES: [(&str, usize, usize, Kind, u8); 8] = [
    ("CPU", CPU, CPU_MOST, Kind::Percent, CPU_GRAPH),
    ("RAM", RAM, RAM, Kind::Percent, RAM_GRAPH),
    ("GPU", GPU, GPU_MOST, Kind::Percent, GPU_GRAPH),
    (texts!("GPU memory"), GPU_MEMORY, GPU_MEMORY, Kind::Percent, GPU_GRAPH),
    (texts!("CPU temperature"), CPU_HEAT, CPU_HEAT, Kind::Heat, HEAT_GRAPH),
    (texts!("GPU temperature"), GPU_HEAT, GPU_HEAT, Kind::Heat, HEAT_GRAPH),
    (texts!("Processes"), PROCESSES, PROCESSES, Kind::Count, CPU_GRAPH),
    (texts!("Power"), WATTS, WATTS, Kind::Watts, POWER_GRAPH),
];

#[derive(Clone, Copy, Default, Debug)]
struct Sum {
    total: f64,
    rows: f64,
    most: f64,
}

#[derive(Default, Debug)]
pub struct Totals {
    /// The seconds of the picked stretches, and the seconds of them that the log has readings for.
    pub picked: f64,
    pub covered: i64,
    pub stretches: usize,
    sums: [Sum; MEASURES.len()],
    pub down: f64,
    pub up: f64,
}

/// Puts the stretches in order and joins those that overlap, so that no time is counted twice.
pub fn join(mut spans: Vec<Span>) -> Vec<Span> {
    spans.retain(|s| s.long() > 0.0);
    spans.sort_by(|a, b| a.from.total_cmp(&b.from));
    let mut joined: Vec<Span> = Vec::new();
    for s in spans {
        match joined.last_mut() {
            Some(last) if s.from <= last.to => last.to = last.to.max(s.to),
            _ => joined.push(s),
        }
    }
    joined
}

fn decode(kind: Kind, v: u8) -> f64 {
    match kind {
        Kind::Percent => to_percent(v),
        Kind::Heat => v as f64,
        Kind::Count => to_count(v),
        Kind::Watts => to_watts(v),
    }
}

/// The totals of the computers ticked, in lines. With one, as they have always been; with several, the length picked
/// first, then each computer's lines, each line beginning with the computer's name. Only the graphs in `shown` get lines.
pub fn summary(shelf: &Shelf, spans: &[Span], close: bool, unit: Unit, shown: u8) -> Vec<String> {
    let views = &shelf.views[..];
    if let [one] = views {
        return totals(one, spans, close).lines(unit, shown);
    }
    let joined = join(spans.to_vec());
    let picked = long(joined.iter().map(|s| s.long()).sum::<f64>() as i64);
    let mut lines = vec![if joined.len() > 1 {
        fill("{0} periods selected, {1} in total.", &[&joined.len(), &picked])
    } else {
        fill("Selected: {0}.", &[&picked])
    }];
    for view in views {
        let t = totals(view, spans, close);
        let name = view.who.as_deref().unwrap_or(tr("This computer"));
        let of = |line: &str| format!("{name} · {line}");
        if t.covered == 0 {
            lines.push(of(tr("There are no readings in the period you selected.")));
            continue;
        }
        lines.push(of(&fill("There are readings for {0}.", &[&long(t.covered)])));
        lines.extend(t.measures(unit, shown).iter().map(|l| of(l)));
    }
    lines
}

/// Adds up what one computer's view holds for the stretches: row by row where it has them, else from its five-minute
/// averages.
pub fn totals(shelf: &View, spans: &[Span], close: bool) -> Totals {
    let spans = join(spans.to_vec());
    let mut t = Totals { stretches: spans.len(), ..Default::default() };
    for span in &spans {
        t.picked += span.long();
        let (from, to) = (span.from as i64, span.to as i64);
        for day in day_of(from)..=day_of(to - 1) {
            let Some(sheet) = shelf.sheet(day, close) else { continue };
            for (i, row) in sheet.rows.iter().enumerate() {
                let start = day * DAY_SECONDS + i as i64 * sheet.step;
                let Some(row) = row.filter(|_| start >= from && start < to) else { continue };
                let rows = sheet.counts.get(i).copied().unwrap_or(1).max(1) as f64;
                t.add(&row, rows, sheet.filled.get(i), sheet.highs.get(i));
            }
        }
    }
    t
}

impl Totals {
    /// The energy used, in watt-hours, as far as the log has watts.
    pub fn energy(&self) -> Option<f64> {
        let power = self.sums.last().filter(|s| s.rows > 0.0)?;
        Some(power.total * STEP as f64 / 3600.0)
    }

    /// For how many seconds there are watts, where that is clearly less than the readings cover.
    pub fn energy_time(&self) -> Option<i64> {
        self.energy_of(self.covered as f64)
    }

    /// The same, where it is clearly less than a time.
    pub fn energy_of(&self, seconds: f64) -> Option<i64> {
        let with = self.sums.last()?.rows * STEP as f64;
        crate::power::partly(with, seconds).then_some(with as i64)
    }

    /// Adds one row, which stands for `rows` rows of the log; far out, `filled` says how many of them had each column
    /// and `highs` the highest that each had.
    fn add(&mut self, row: &Own, rows: f64, filled: Option<&[u8; OWN_COLUMNS]>, highs: Option<&[u8; OWN_COLUMNS]>) {
        self.covered += rows as i64 * STEP;
        let had = |column: usize| filled.map_or(rows, |f| f[column] as f64);
        for (sum, (_, column, most, kind, _)) in self.sums.iter_mut().zip(MEASURES) {
            if row[column] == NONE {
                continue;
            }
            sum.total += decode(kind, row[column]) * had(column);
            sum.rows += had(column);
            let own = highs.map_or(row[column], |h| h[column]);
            let high = if most == column || row[most] == NONE { own } else { row[most] };
            sum.most = sum.most.max(decode(kind, high));
        }
        if row[DOWN] != NONE {
            self.down += to_rate(row[DOWN]) * had(DOWN) * STEP as f64;
        }
        if row[UP] != NONE {
            self.up += to_rate(row[UP]) * had(UP) * STEP as f64;
        }
    }

    /// The summary in lines, in the window's language.
    pub fn lines(&self, unit: Unit, shown: u8) -> Vec<String> {
        let unit = if unit == Unit::Off { Unit::Celsius } else { unit };
        let mut lines = vec![if self.stretches > 1 {
            fill("{0} periods selected, {1} in total. There are readings for {2}.", &[&self.stretches, &long(self.picked as i64), &long(self.covered)])
        } else {
            fill("Selected: {0}. There are readings for {1}.", &[&long(self.picked as i64), &long(self.covered)])
        }];
        if self.covered == 0 {
            lines.push(tr("There are no readings in the period you selected.").into());
            return lines;
        }
        lines.extend(self.measures(unit, shown));
        lines
    }

    /// Each shown measure's average and highest, and with Net the amounts downloaded and uploaded.
    fn measures(&self, unit: Unit, shown: u8) -> Vec<String> {
        let unit = if unit == Unit::Off { Unit::Celsius } else { unit };
        let mut lines = Vec::new();
        for (sum, (name, _, _, kind, graph)) in self.sums.iter().zip(MEASURES) {
            if sum.rows == 0.0 || shown & graph == 0 {
                continue;
            }
            let write = |v: f64| match kind {
                Kind::Percent => format!("{v:.0}%"),
                Kind::Heat => unit.write(v).unwrap_or_default(),
                Kind::Count => format!("{v:.0}"),
                Kind::Watts => crate::power::watts(v),
            };
            lines.push(fill("{0}: average {1}, highest {2}", &[&tr(name), &write(sum.total / sum.rows), &write(sum.most)]));
        }
        if shown & NET_GRAPH != 0 && (self.down > 0.0 || self.up > 0.0) {
            lines.push(fill("Downloaded about {0}, uploaded about {1}", &[&amount(self.down), &amount(self.up)]));
        }
        if let Some(energy) = self.energy().filter(|_| shown & POWER_GRAPH != 0) {
            let energy = crate::power::energy(energy);
            lines.push(match self.energy_time() {
                Some(with) => fill("Energy used in the {1} with a power reading: about {0}", &[&energy, &long(with)]),
                None => fill("Energy used: about {0}", &[&energy]),
            });
        }
        lines
    }
}

fn amount(bytes: f64) -> String {
    let units = ["B", "KB", "MB", "GB", "TB"];
    let mut v = bytes;
    let mut i = 0;
    while v >= 1024.0 && i < units.len() - 1 {
        v /= 1024.0;
        i += 1;
    }
    if v >= 100.0 || i == 0 {
        format!("{v:.0} {}", units[i])
    } else {
        format!("{v:.1} {}", units[i])
    }
}

pub fn long(seconds: i64) -> String {
    match (seconds / 3600, seconds % 3600 / 60) {
        (0, m) => fill("{0} min", &[&m]),
        (h, 0) => fill("{0} h", &[&h]),
        (h, m) => fill("{0} h {1} min", &[&h, &m]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shelf::Sheet;

    const ALL: u8 = 63;
    use std::sync::Arc;

    /// Far out, one short peak in five minutes is still the highest of the period, for a temperature as for the load.
    #[test]
    fn a_short_peak_is_the_highest_far_out_too() {
        let cool: Own = std::array::from_fn(|c| if c == CPU_HEAT { 58 } else { NONE });
        let hot: Own = std::array::from_fn(|c| if c == CPU_HEAT { 95 } else { NONE });
        let rows: Vec<Option<Own>> = (0..30).map(|i| Some(if i < 6 { hot } else { cool })).collect();
        let sheet = crate::shelf::widen_for_tests(&rows);
        let mut t = Totals::default();
        t.add(&sheet.rows[0].unwrap(), 30.0, sheet.filled.first(), sheet.highs.first());
        let heat = MEASURES.iter().position(|m| m.1 == CPU_HEAT).unwrap();
        let (most, mean) = (t.sums[heat].most, t.sums[heat].total / t.sums[heat].rows);
        assert_eq!(most, decode(Kind::Heat, 95));
        assert!(mean < decode(Kind::Heat, 70), "the average stays one: {mean}");
    }

    /// The energy of a computer that was logged for a part of the time in view says so.
    #[test]
    fn energy_of_a_part_of_the_time_says_so() {
        let mut row = OWN_EMPTY;
        row[WATTS] = from_watts(50.0);
        let mut t = Totals::default();
        for _ in 0..360 {
            t.add(&row, 1.0, None, None);
        }
        assert_eq!((t.energy_time(), t.energy_of(3700.0), t.energy_of(86_400.0)), (None, None, Some(3600)));
    }

    #[test]
    fn overlapping_stretches_are_counted_once() {
        let s = |from: f64, to: f64| Span { from, to };
        assert_eq!(join(vec![s(50.0, 80.0), s(0.0, 60.0), s(100.0, 110.0), s(5.0, 5.0)]), vec![s(0.0, 80.0), s(100.0, 110.0)]);
    }

    #[test]
    fn the_totals_weigh_each_row_by_the_readings_it_holds() {
        let day = 20_000;
        let mut rows = vec![None; ROWS];
        let mut row = OWN_EMPTY;
        (row[CPU], row[CPU_MOST], row[DOWN], row[PROCESSES]) = (from_percent(20.0), from_percent(90.0), from_rate(1e6), from_count(300.0));
        for r in rows.iter_mut().take(12) {
            *r = Some(row);
        }
        let mut busy = OWN_EMPTY;
        (busy[CPU], busy[CPU_MOST]) = (from_percent(80.0), from_percent(80.0));
        rows[12] = Some(busy);
        let mut shelf = View::default();
        shelf.close.insert(day, Arc::new(Sheet::close(rows)));
        let start = (day * DAY_SECONDS) as f64;
        // Two stretches that overlap: the first 130 seconds hold all thirteen rows.
        let t = totals(&shelf, &[Span { from: start, to: start + 100.0 }, Span { from: start + 50.0, to: start + 130.0 }], true);
        assert_eq!((t.stretches, t.covered, t.picked), (1, 130, 130.0));
        let cpu = t.sums[0];
        assert!((cpu.total / cpu.rows - (20.0 * 12.0 + 80.0) / 13.0).abs() < 0.01, "{cpu:?}");
        assert_eq!(cpu.most, 90.0);
        // Twelve rows of ten seconds at about 1 MB/s.
        assert!((t.down / 120e6 - 1.0).abs() < 0.05, "{}", t.down);
        assert!((t.sums[6].total / t.sums[6].rows - 300.0).abs() < 6.0);
        assert!(t.lines(Unit::Celsius, ALL).len() >= 4);
        // Only the graphs that are shown get their totals.
        let net = t.lines(Unit::Celsius, NET_GRAPH);
        assert!(net.len() == 2 && net[1].starts_with("Downloaded about"), "{net:?}");
        let cpu_only = t.lines(Unit::Celsius, CPU_GRAPH);
        assert!(cpu_only[1..].iter().all(|l| l.starts_with("CPU:") || l.starts_with("Processes:")) && cpu_only.len() == 3, "{cpu_only:?}");
        let none = totals(&shelf, &[Span { from: start + 5000.0, to: start + 6000.0 }], true);
        assert_eq!((none.covered, none.lines(Unit::Celsius, ALL).len()), (0, 2));
        assert_eq!((none.energy(), t.energy()), (None, None), "no watts logged, so none are said to be used");
    }

    /// Hours and minutes inside a sentence leave no doubled full stop, in German as elsewhere.
    #[test]
    fn no_doubled_full_stop_in_german() {
        use crate::lang::Lang;
        let l = Lang::De;
        let picked = l.fill("{0} h {1} min", &[&25, &30]);
        let covered = l.fill("{0} h {1} min", &[&18, &30]);
        let one = l.fill("Selected: {0}. There are readings for {1}.", &[&picked, &covered]);
        let many = l.fill("{0} periods selected, {1} in total. There are readings for {2}.", &[&3, &picked, &covered]);
        println!("{one}\n{many}");
        assert!(!one.contains("..") && !many.contains(".."), "{one} / {many}");
    }

    /// The strip's first line, in bold, has the width to itself and fits three rows of a narrow window; the other
    /// lines fit their columns. Measured with GDI's Segoe UI at the log window's sizes, as an approximation of
    /// DirectWrite.
    #[test]
    fn the_first_line_fits_its_column() {
        use crate::lang::Lang;
        let mut wrong = Vec::new();
        for l in [Lang::En, Lang::De, Lang::Fr, Lang::Es] {
            let look = crate::look::Look::new_in(96, l);
            let t = |h: i64, m: i64| l.fill("{0} h {1} min", &[&h, &m]);
            let first = l.fill("{0} periods selected, {1} in total. There are readings for {2}.", &[&3, &t(25, 30), &t(18, 30)]);
            let rest = [
                l.fill("{0}: average {1}, highest {2}", &[&l.tr("GPU temperature"), &"47\u{b0}C", &"73\u{b0}C"]),
                l.fill("{0}: average {1}, highest {2}", &[&l.tr("CPU temperature"), &"55\u{b0}C", &"81\u{b0}C"]),
                l.fill("Downloaded about {0}, uploaded about {1}", &[&"34.3 GB", &"2.9 GB"]),
            ];
            // The first line has the width to itself and wraps to at most three rows; in a narrow
            // window (360 wide) it must fit those, and every other line must fit its own column.
            let column = rest.iter().map(|r| unsafe { look.measure(false, r, None).0 }).max().unwrap() + 28;
            let bold = unsafe { look.measure(true, &first, None).0 };
            println!("{l:?}: first line {bold} across 360, column {column}: {first}");
            if bold > 3 * 360 || rest.iter().any(|r| unsafe { look.measure(false, r, None).0 } > column) {
                wrong.push(format!("{l:?}: {bold} > {}", 3 * 360));
            }
        }
        assert!(wrong.is_empty(), "{wrong:?}");
    }

    /// Far out, the network's amounts count only the readings that had the network, which may be missing from part
    /// of a five-minute row (during a speed check, or with Net turned off).
    #[test]
    fn five_minute_rows_count_network_seconds_they_did_not_have() {
        let day = 20_000;
        let mut rows = vec![None; ROWS];
        for (i, r) in rows.iter_mut().take(30).enumerate() {
            let mut row = OWN_EMPTY;
            row[CPU] = from_percent(10.0);
            if i < 15 {
                row[DOWN] = from_rate(1e6);
                row[WATTS] = from_watts(100.0);
            }
            *r = Some(row);
        }
        let mut shelf = View::default();
        shelf.wide.insert(day, Arc::new(crate::shelf::widen_for_tests(&rows)));
        shelf.close.insert(day, Arc::new(Sheet::close(rows)));
        let start = (day * DAY_SECONDS) as f64;
        let stretch = [Span { from: start, to: start + 3600.0 }];
        let (close, far) = (totals(&shelf, &stretch, true), totals(&shelf, &stretch, false));
        // The energy, too, is of the time that has watts.
        for t in [&close, &far] {
            let energy = t.energy().unwrap();
            assert!((energy / (100.0 * 150.0 / 3600.0) - 1.0).abs() < 0.03, "{energy}");
            let lines = t.lines(Unit::Celsius, POWER_GRAPH);
            assert!(lines.iter().any(|l| l.starts_with("Power: average 1") && l.contains(" W")) && lines.contains(&"Energy used in the 2 min with a power reading: about 4.2 Wh".to_string()), "{lines:?}");
            assert!(!t.lines(Unit::Celsius, CPU_GRAPH).iter().any(|l| l.contains("Energy")));
        }
        println!("downloaded, row by row: {:.0} MB; from five-minute rows: {:.0} MB", close.down / 1e6, far.down / 1e6);
        assert!((far.down / close.down - 1.0).abs() < 0.1, "{} against {}", far.down, close.down);
    }

    /// With several computers ticked, the strip gives each computer's totals, named, for the same stretches.
    #[test]
    fn each_ticked_computer_has_its_own_totals() {
        let day = 20_000;
        let rows_at = |cpu: f64, from: usize| {
            let mut rows = vec![None; ROWS];
            for r in rows.iter_mut().skip(from).take(6) {
                let mut row = OWN_EMPTY;
                row[CPU] = from_percent(cpu);
                *r = Some(row);
            }
            rows
        };
        let mut shelf = Shelf::default();
        for (who, cpu, from) in [(None, 20.0, 0), (Some("nas"), 60.0, 0), (Some("pi"), 10.0, 1000)] {
            let mut view = View::of(who.map(String::from));
            view.close.insert(day, Arc::new(Sheet::close(rows_at(cpu, from))));
            shelf.views.push(view);
        }
        let start = (day * DAY_SECONDS) as f64;
        let lines = summary(&shelf, &[Span { from: start, to: start + 60.0 }], true, Unit::Celsius, ALL);
        println!("{lines:#?}");
        assert_eq!(lines[0], "Selected: 1 min.");
        assert!(lines.contains(&"This computer · There are readings for 1 min.".to_string()));
        assert!(lines.contains(&"This computer · CPU: average 20%, highest 20%".to_string()));
        assert!(lines.contains(&"nas · CPU: average 60%, highest 60%".to_string()));
        assert!(lines.contains(&"pi · There are no readings in the period you selected.".to_string()));
        let two = summary(&shelf, &[Span { from: start, to: start + 20.0 }, Span { from: start + 30.0, to: start + 50.0 }], true, Unit::Celsius, ALL);
        assert_eq!(two[0], "2 periods selected, 0 min in total.");
        // One computer alone reads as before.
        shelf.views.truncate(1);
        let one = summary(&shelf, &[Span { from: start, to: start + 60.0 }], true, Unit::Celsius, ALL);
        assert_eq!(one[0], "Selected: 1 min. There are readings for 1 min.");
    }

    #[test]
    fn amounts_are_written_plainly() {
        assert_eq!(amount(512.0), "512 B");
        assert_eq!(amount(1.5 * 1024.0 * 1024.0), "1.5 MB");
        assert_eq!(amount(300.0 * 1024.0 * 1024.0 * 1024.0), "300 GB");
    }
}
