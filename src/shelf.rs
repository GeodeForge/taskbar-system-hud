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

/// One day at one of the two steps, for one computer.
pub struct Sheet {
    pub step: i64,
    pub rows: Vec<Option<Own>>,
    /// How many ten-second rows of the log each row stands for: one close in, up to thirty far out.
    pub counts: Vec<u8>,
    /// Far out, how many of those rows had each column, since one can be missing from part of a row (the network
    /// during a speed check, or a meter turned off). Empty close in, where each row stands for itself.
    pub filled: Vec<[u8; OWN_COLUMNS]>,
}

impl Sheet {
    /// A day row by row, as the log keeps it.
    pub fn close(rows: Vec<Option<Own>>) -> Sheet {
        let counts = rows.iter().map(|r| r.is_some() as u8).collect();
        Sheet { step: STEP, rows, counts, filled: Vec::new() }
    }
}

/// What is loaded for one of the computers ticked in the log window: this one (`who` None) or another by its name.
#[derive(Default)]
pub struct View {
    pub who: Option<String>,
    pub wide: HashMap<i64, Arc<Sheet>>,
    pub close: HashMap<i64, Arc<Sheet>>,
    pub notes: HashMap<i64, Vec<Note>>,
}

impl View {
    pub fn of(who: Option<String>) -> View {
        View { who, ..View::default() }
    }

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

#[derive(Default)]
pub struct Shelf {
    pub days: Vec<i64>,
    /// One for each computer ticked, in the order of the choice: this computer first when it is ticked.
    pub views: Vec<View>,
    /// The days have been looked up, so an empty list means that there is no log.
    pub known: bool,
    /// The names of the other computers found in the days read so far, newest first, for the log window's choice of
    /// computer. They stay when the choice changes.
    pub names: Vec<String>,
}

#[derive(Clone, PartialEq, Debug, Default)]
pub struct Wish {
    pub archive: bool,
    pub from: i64,
    pub to: i64,
    /// The view is so near that single rows can be told apart.
    pub close: bool,
    /// The computers ticked: None for this one, else another by its name (see pack::views_of), whose figures were
    /// logged while its meters were shown.
    pub who: Vec<Option<String>>,
}

impl Shelf {
    /// A shelf for these computers, keeping what is loaded for those still on it.
    fn regroup(&mut self, who: &[Option<String>]) {
        let mut old = std::mem::take(&mut self.views);
        self.views = who
            .iter()
            .map(|w| match old.iter().position(|v| &v.who == w) {
                Some(i) => old.swap_remove(i),
                None => View::of(w.clone()),
            })
            .collect();
    }

    /// Whether a day is loaded for every computer, and row by row if `close`.
    fn has(&self, day: i64, close: bool) -> bool {
        self.views.iter().all(|v| v.wide.contains_key(&day) && (!close || v.close.contains_key(&day)))
    }

    /// The first moment any of the computers has a reading for, from the first day.
    pub fn first_reading(&self) -> Option<i64> {
        let day = *self.days.first()?;
        let at = self.views.iter().filter_map(|v| {
            let sheet = v.wide.get(&day)?;
            sheet.rows.iter().position(Option::is_some).map(|i| i as i64 * sheet.step)
        });
        Some(day * DAY_SECONDS + at.min().unwrap_or(0))
    }

    /// Whether the first day has been read, for any computer.
    pub fn first_read(&self) -> bool {
        self.days.first().is_some_and(|d| self.views.iter().any(|v| v.wide.contains_key(d)))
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
    let mut archive = (wish.archive, wish.who.clone());
    shelf.lock().unwrap().regroup(&wish.who);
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
            if (wish.archive, wish.who.clone()) != archive {
                if wish.archive != archive.0 {
                    let names = std::mem::take(&mut s.names);
                    *s = Shelf { names, ..Shelf::default() };
                }
                // Computers still ticked keep what is loaded for them; those newly ticked begin empty.
                s.regroup(&wish.who);
                archive = (wish.archive, wish.who.clone());
            }
            let news = s.days != days || !s.known;
            s.days = days.clone();
            s.known = true;
            news
        };
        while (wish.archive, wish.who.clone()) == archive {
            let missing = next_day(&shelf.lock().unwrap(), &days, &wish);
            let Some(day) = missing.or(grown.last().copied()) else { break };
            grown.retain(|d| *d != day);
            let read = log::read_day(folder, day, wish.archive).unwrap_or_else(|| Day::new(day));
            let names = shown_names(&read);
            let views = views_of(&read, &wish.who);
            drop(read);
            let mut s = shelf.lock().unwrap();
            for name in names.into_iter().filter(|n| !n.is_empty()) {
                if !s.names.contains(&name) {
                    s.names.push(name);
                }
            }
            put(&mut s, day, views, &wish);
            drop(s);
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
        if (wish.archive, wish.who.clone()) == archive {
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
    let missing = |d: &&i64| !shelf.has(**d, wish.close);
    let near = days.iter().filter(in_view).filter(missing).min_by_key(|d| (**d - middle).abs());
    near.or_else(|| days.iter().rev().find(|d| !shelf.has(**d, false))).copied()
}

/// Puts a day on the shelf, one view for each computer, in the order of `wish.who`.
fn put(shelf: &mut Shelf, day: i64, views: Vec<(Vec<Option<Own>>, Vec<Note>)>, wish: &Wish) {
    let close = wish.close && (wish.from..=wish.to).contains(&day);
    for (view, (rows, notes)) in shelf.views.iter_mut().zip(views) {
        view.wide.insert(day, Arc::new(widen(&rows)));
        view.notes.insert(day, notes);
        if close {
            view.close.insert(day, Arc::new(Sheet::close(rows)));
        }
        if view.close.len() > MOST_CLOSE {
            view.close.retain(|d, _| (wish.from - 1..=wish.to + 1).contains(d));
        }
    }
}

/// For tests only.
#[cfg(test)]
pub fn widen_for_tests(rows: &[Option<Own>]) -> Sheet {
    widen(rows)
}

/// Averages become averages, and highest values stay the highest.
fn widen(rows: &[Option<Own>]) -> Sheet {
    let counts = rows.chunks(ROWS_IN_WIDE).map(|part| part.iter().flatten().count() as u8).collect();
    let filled = rows
        .chunks(ROWS_IN_WIDE)
        .map(|part| std::array::from_fn(|c| part.iter().flatten().filter(|r| r[c] != NONE).count() as u8))
        .collect();
    let rows = rows
        .chunks(ROWS_IN_WIDE)
        .map(|part| {
            let there: Vec<&Own> = part.iter().flatten().collect();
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
            let mut r = OWN_EMPTY;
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
        let wish = Wish { from: 10, to: 14, close: true, archive: false, who: vec![None, Some("nas".into())] };
        shelf.regroup(&wish.who);
        let mut order = Vec::new();
        while let Some(day) = next_day(&shelf, &days, &wish) {
            put(&mut shelf, day, views_of(&Day::new(day), &wish.who), &wish);
            order.push(day);
        }
        assert_eq!(&order[..1], [12]);
        assert!(order[..5].iter().all(|d| (10..=14).contains(d)));
        assert_eq!((order[5], order.len()), (100, 100));
        assert!(shelf.views.iter().all(|v| v.close.len() == 5 && v.wide.len() == 100));
        // A computer ticked later begins empty, so its days are read again; one still ticked keeps its own.
        shelf.regroup(&[Some("nas".into()), Some("pi".into())]);
        assert_eq!((shelf.views[0].wide.len(), shelf.views[1].wide.len()), (100, 0));
        assert_eq!(next_day(&shelf, &days, &wish), Some(12));
    }

    #[test]
    fn a_note_holds_until_the_next_one() {
        let note = |row, text: &str| Note { row, about: About::Net, text: text.into() };
        let mut shelf = View::default();
        shelf.notes.insert(2, vec![note(10, "a"), note(20, "b")]);
        let at = |row: i64| shelf.note(2 * DAY_SECONDS + row * STEP, About::Net);
        assert_eq!((at(0), at(10), at(19), at(20), at(8000)), (Some("a"), Some("a"), Some("a"), Some("b"), Some("b")));
        assert_eq!(shelf.note(0, About::Net), None);
        assert_eq!(shelf.note(2 * DAY_SECONDS, About::Cpu), None);
    }
}
