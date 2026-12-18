//! Reads the log for the graphs, on a thread of its own, and keeps what is needed in memory.
//!
//! Far out, a year is shown from averages over five minutes. Close in, the days in view are kept row by row.

use crate::dates::{day_of, now, DAY_SECONDS};
use crate::log;
use crate::pack::*;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

pub const WIDE_STEP: i64 = 300;
const ROWS_IN_WIDE: usize = (WIDE_STEP / STEP) as usize;
const MOST_CLOSE: usize = 70;
const TELL_EVERY: Duration = Duration::from_millis(120);

/// One day at one of the two steps.
pub struct Sheet {
    pub step: i64,
    pub rows: Vec<Option<Row>>,
    /// How many ten-second rows of the log each row stands for: one close in, up to thirty far out.
    pub counts: Vec<u8>,
    /// Far out, how many of those rows had each column, since one can be missing from part of a row (the network
    /// during a speed check, or a meter turned off). Empty close in, where each row stands for itself.
    pub filled: Vec<[u8; COLUMNS]>,
}

impl Sheet {
    /// A day row by row, as the log keeps it.
    pub fn close(rows: Vec<Option<Row>>) -> Sheet {
        let counts = rows.iter().map(|r| r.is_some() as u8).collect();
        Sheet { step: STEP, rows, counts, filled: Vec::new() }
    }
}

#[derive(Default)]
pub struct Shelf {
    pub days: Vec<i64>,
    pub wide: HashMap<i64, Arc<Sheet>>,
    pub close: HashMap<i64, Arc<Sheet>>,
    pub notes: HashMap<i64, Vec<Note>>,
    /// The days have been looked up, so an empty list means that there is no log.
    pub known: bool,
}

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Wish {
    pub archive: bool,
    pub from: i64,
    pub to: i64,
    /// The view is so near that single rows can be told apart.
    pub close: bool,
}

impl Shelf {
    /// The best that is loaded for a day.
    pub fn sheet(&self, day: i64, close: bool) -> Option<&Arc<Sheet>> {
        if close {
            self.close.get(&day).or_else(|| self.wide.get(&day))
        } else {
            self.wide.get(&day)
        }
    }

    /// What was true at a moment, such as the name of the processor. Every day begins with all of it.
    pub fn note(&self, at: i64, about: About) -> Option<&str> {
        let row = (at.rem_euclid(DAY_SECONDS) / STEP) as u16;
        let mut of_day = self.notes.get(&day_of(at))?.iter().filter(|n| n.about == about);
        let first = of_day.next()?;
        Some(&of_day.take_while(|n| n.row <= row).last().unwrap_or(first).text)
    }
}

pub struct Loader {
    shelf: Arc<Mutex<Shelf>>,
    ask: Sender<Wish>,
}

impl Loader {
    /// `tell` is called from the loading thread when there is something new to show.
    pub fn start(folder: PathBuf, tell: impl Fn() + Send + 'static) -> Loader {
        let shelf = Arc::new(Mutex::new(Shelf::default()));
        let (ask, asked) = channel();
        let on = shelf.clone();
        std::thread::spawn(move || load(&folder, &on, &asked, &tell));
        Loader { shelf, ask }
    }

    pub fn shelf(&self) -> MutexGuard<'_, Shelf> {
        self.shelf.lock().unwrap()
    }

    pub fn wish(&self, wish: Wish) {
        let _ = self.ask.send(wish);
    }
}

fn load(folder: &std::path::Path, shelf: &Mutex<Shelf>, asked: &Receiver<Wish>, tell: &dyn Fn()) {
    let Ok(mut wish) = asked.recv() else { return };
    let mut archive = wish.archive;
    let mut written = (0, 0);
    let mut told = Instant::now();
    loop {
        // Only the last wish counts.
        while let Ok(newer) = asked.try_recv() {
            wish = newer;
        }
        let days = log::days(folder, wish.archive);
        let today = day_of(now());
        let seen = std::mem::replace(&mut written, (today, log::written(folder, today)));
        // The sheets of a day that has grown stay on the shelf until the new ones are there, so nothing blinks.
        let mut grown: Vec<i64> = if seen == written { Vec::new() } else { vec![today] };
        if seen.0 != today {
            grown.push(seen.0);
        }
        grown.retain(|d| days.contains(d));
        let mut untold = {
            let mut s = shelf.lock().unwrap();
            if wish.archive != archive {
                *s = Shelf::default();
                archive = wish.archive;
            }
            let news = s.days != days || !s.known;
            s.days = days.clone();
            s.known = true;
            news
        };
        while wish.archive == archive {
            let missing = next_day(&shelf.lock().unwrap(), &days, &wish);
            let Some(day) = missing.or(grown.last().copied()) else { break };
            grown.retain(|d| *d != day);
            let read = log::read_day(folder, day, wish.archive).unwrap_or_else(|| Day::new(day));
            put(&mut shelf.lock().unwrap(), read, &wish);
            untold = true;
            if told.elapsed() >= TELL_EVERY {
                tell();
                told = Instant::now();
                untold = false;
            }
            while let Ok(newer) = asked.try_recv() {
                wish = newer;
            }
        }
        if untold {
            tell();
            told = Instant::now();
        }
        if wish.archive == archive {
            match asked.recv() {
                Ok(newer) => wish = newer,
                Err(_) => return,
            }
        }
    }
}

/// The day to read next: first those in view, near the middle of it, then the rest from new to old.
fn next_day(shelf: &Shelf, days: &[i64], wish: &Wish) -> Option<i64> {
    let in_view = |d: &&i64| (wish.from..=wish.to).contains(*d);
    let middle = (wish.from + wish.to) / 2;
    let missing = |d: &&i64| !shelf.wide.contains_key(*d) || (wish.close && !shelf.close.contains_key(*d));
    let near = days.iter().filter(in_view).filter(missing).min_by_key(|d| (**d - middle).abs());
    near.or_else(|| days.iter().rev().find(|d| !shelf.wide.contains_key(*d))).copied()
}

fn put(shelf: &mut Shelf, day: Day, wish: &Wish) {
    shelf.wide.insert(day.day, Arc::new(widen(&day.rows)));
    shelf.notes.insert(day.day, day.notes);
    if wish.close && (wish.from..=wish.to).contains(&day.day) {
        shelf.close.insert(day.day, Arc::new(Sheet::close(day.rows)));
    }
    if shelf.close.len() > MOST_CLOSE {
        shelf.close.retain(|d, _| (wish.from - 1..=wish.to + 1).contains(d));
    }
}

/// For tests only.
#[cfg(test)]
pub fn widen_for_tests(rows: &[Option<Row>]) -> Sheet {
    widen(rows)
}

/// Averages become averages, and highest values stay the highest.
fn widen(rows: &[Option<Row>]) -> Sheet {
    let counts = rows.chunks(ROWS_IN_WIDE).map(|part| part.iter().flatten().count() as u8).collect();
    let filled = rows
        .chunks(ROWS_IN_WIDE)
        .map(|part| std::array::from_fn(|c| part.iter().flatten().filter(|r| r[c] != NONE).count() as u8))
        .collect();
    let rows = rows
        .chunks(ROWS_IN_WIDE)
        .map(|part| {
            let there: Vec<&Row> = part.iter().flatten().collect();
            (!there.is_empty()).then(|| std::array::from_fn(|c| join(c, there.iter().map(|r| r[c]))))
        })
        .collect();
    Sheet { step: WIDE_STEP, rows, counts, filled }
}

fn join(column: usize, values: impl Iterator<Item = u8>) -> u8 {
    let values = values.filter(|v| *v != NONE);
    if matches!(column, CPU_MOST | GPU_MOST | DOWN_MOST | UP_MOST | TOP) {
        return values.max().unwrap_or(NONE);
    }
    // Rates and counts are kept on scales that double; their averages are taken as plain figures.
    let (rate, count_of) = (matches!(column, DOWN | UP), column == PROCESSES);
    let (mut sum, mut count) = (0.0, 0);
    for v in values {
        sum += if rate { to_rate(v) } else if count_of { to_count(v) } else { v as f64 };
        count += 1;
    }
    match (count, sum / count as f64) {
        (0, _) => NONE,
        (_, mean) if rate => from_rate(mean),
        (_, mean) if count_of => from_count(mean),
        (_, mean) => mean.round() as u8,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn five_minutes_keep_their_average_and_their_highest() {
        let mut rows = vec![None; ROWS];
        for (i, row) in rows.iter_mut().enumerate().take(30) {
            let mut r = EMPTY;
            r[CPU] = if i < 15 { 20 } else { 40 };
            r[CPU_MOST] = i as u8;
            r[DOWN] = if i == 0 { from_rate(3e7) } else { from_rate(0.0) };
            *row = Some(r);
        }
        let wide = widen(&rows);
        assert_eq!(wide.rows.len() as i64 * WIDE_STEP, DAY_SECONDS);
        let r = wide.rows[0].unwrap();
        assert_eq!((r[CPU], r[CPU_MOST], r[GPU]), (30, 29, NONE));
        assert!((to_rate(r[DOWN]) / 1e6 - 1.0).abs() < 0.1);
        assert!(wide.rows[1].is_none());
    }

    #[test]
    fn days_in_view_are_read_first() {
        let days: Vec<i64> = (1..=100).collect();
        let mut shelf = Shelf::default();
        let wish = Wish { from: 10, to: 14, close: true, archive: false };
        let mut order = Vec::new();
        while let Some(day) = next_day(&shelf, &days, &wish) {
            put(&mut shelf, Day::new(day), &wish);
            order.push(day);
        }
        assert_eq!(&order[..1], [12]);
        assert!(order[..5].iter().all(|d| (10..=14).contains(d)));
        assert_eq!((order[5], order.len(), shelf.close.len()), (100, 100, 5));
    }

    #[test]
    fn a_note_holds_until_the_next_one() {
        let note = |row, text: &str| Note { row, about: About::Net, text: text.into() };
        let mut shelf = Shelf::default();
        shelf.notes.insert(2, vec![note(10, "a"), note(20, "b")]);
        let at = |row: i64| shelf.note(2 * DAY_SECONDS + row * STEP, About::Net);
        assert_eq!((at(0), at(10), at(19), at(20), at(8000)), (Some("a"), Some("a"), Some("a"), Some("b"), Some("b")));
        assert_eq!(shelf.note(0, About::Net), None);
        assert_eq!(shelf.note(2 * DAY_SECONDS, About::Cpu), None);
    }
}
