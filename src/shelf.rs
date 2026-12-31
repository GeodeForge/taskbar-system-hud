//! Reads the log for the graphs, on a thread of its own, and keeps what is needed in memory.
//!
//! Far out, a year is shown from averages over five minutes. Close in, the days in view are kept row by row.
//!
//! What is kept of a day comes from one reading of it, the averages and the rows alike, with a mark of what the disk held
//! then (log.rs, `Mark`). A day whose mark is another one now is read again, and one that is gone from the disk goes. So the
//! window shows what the log holds, however long it is open.

use crate::dates::{day_of, DAY_SECONDS};
use crate::log;
use crate::pack::*;
use std::collections::HashMap;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

pub const WIDE_STEP: i64 = 300;
const ROWS_IN_WIDE: usize = (WIDE_STEP / STEP) as usize;
const MOST_CLOSE: usize = 70;
const TELL_EVERY: Duration = Duration::from_millis(120);
const LOOK_AGAIN: Duration = Duration::from_secs(5);

/// One day at one of the two steps, for one computer.
pub struct Sheet {
    pub step: i64,
    pub rows: Vec<Option<Own>>,
    /// How many ten-second rows of the log each row stands for: one close in, up to thirty far out.
    pub counts: Vec<u8>,
    /// Far out, how many of those rows had each column, since one can be missing from part of a row (the network
    /// during a speed check, or a meter turned off). Empty close in, where each row stands for itself.
    pub filled: Vec<[u8; OWN_COLUMNS]>,
    /// Far out, the highest value of each column in those rows, for the columns that have none of their own for it.
    pub highs: Vec<[u8; OWN_COLUMNS]>,
}

impl Sheet {
    /// A day row by row, as the log keeps it.
    pub fn close(rows: Vec<Option<Own>>) -> Sheet {
        let counts = rows.iter().map(|r| r.is_some() as u8).collect();
        Sheet { step: STEP, rows, counts, filled: Vec::new(), highs: Vec::new() }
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
    /// What the disk held of each day on the shelf when it was read.
    pub marks: HashMap<i64, log::Mark>,
    /// Days on the shelf that the last look did not find.
    pub missed: Vec<i64>,
    /// Days that are there and could not be read at the last try, so that the window says so.
    pub unread: Vec<i64>,
    /// A folder that holds days is out of reach, and nothing says which days those are.
    pub away: bool,
}

#[derive(Clone, PartialEq, Debug, Default)]
pub struct Wish {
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

    /// Whether a day on the shelf was read from what the disk holds now.
    fn is_as(&self, day: i64, mark: &log::Mark) -> bool {
        self.marks.get(&day) == Some(mark)
    }

    /// Takes away the days that are not among those `there`, and that the look before did not find either, so that a drive that
    /// was slow to answer once takes none away. Says whether there were any.
    fn let_go(&mut self, there: &[i64]) -> bool {
        let missing: Vec<i64> = self.marks.keys().copied().filter(|d| there.binary_search(d).is_err()).collect();
        let gone: Vec<i64> = missing.iter().copied().filter(|d| self.missed.contains(d)).collect();
        for day in &gone {
            self.marks.remove(day);
            for view in &mut self.views {
                view.wide.remove(day);
                view.close.remove(day);
                view.notes.remove(day);
            }
        }
        self.missed = missing;
        !gone.is_empty()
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

    /// Whether days from one to another may be left out, because they could not be read.
    pub fn left_out(&self, from: i64, to: i64) -> bool {
        self.away || self.unread.iter().any(|d| (from..=to).contains(d))
    }
}

pub struct Loader {
    shelf: Arc<Mutex<Shelf>>,
    ask: Sender<Wish>,
}

impl Loader {
    /// `places` says where the log is, each time it is looked up, since the archive's place can change meanwhile. `tell` is called from the loading thread when there is something new to show.
    pub fn start(places: impl Fn() -> log::Places + Send + 'static, tell: impl Fn() + Send + 'static) -> Loader {
        let shelf = Arc::new(Mutex::new(Shelf::default()));
        let (ask, asked) = channel();
        let on = shelf.clone();
        std::thread::spawn(move || load(&places, &on, &asked, &tell));
        Loader { shelf, ask }
    }

    pub fn shelf(&self) -> MutexGuard<'_, Shelf> {
        self.shelf.lock().unwrap()
    }

    pub fn wish(&self, wish: Wish) {
        let _ = self.ask.send(wish);
    }
}

fn load(look: &dyn Fn() -> log::Places, shelf: &Mutex<Shelf>, asked: &Receiver<Wish>, tell: &dyn Fn()) {
    let Ok(mut wish) = asked.recv() else { return };
    let mut shown = wish.who.clone();
    shelf.lock().unwrap().regroup(&wish.who);
    let mut told = Instant::now();
    // Days that are there and cannot be read now. They stay off the shelf, and each new wish tries them again.
    let mut unread: Vec<i64> = Vec::new();
    loop {
        // Only the last wish counts.
        while let Ok(newer) = asked.try_recv() {
            wish = newer;
        }
        let mut places = look();
        let (days, whole) = log::marked_days(&places);
        let away = log::some_away(&places) || !whole;
        let looked = Instant::now();
        let mut untold = {
            let mut s = shelf.lock().unwrap();
            let other = wish.who != shown;
            if other {
                // Computers still ticked keep what is loaded for them; those newly ticked begin empty.
                s.regroup(&wish.who);
                shown = wish.who.clone();
            }
            let now: Vec<i64> = days.iter().map(|d| d.0).collect();
            let news = other || s.days != now || !s.known || s.away != away;
            // With a folder out of reach, a day that is not found is not gone.
            let gone = !away && s.let_go(&now);
            s.days = now;
            (s.known, s.away) = (true, away);
            news || gone
        };
        // The days are looked up again now and then while many are read, so that today does not wait for a whole year.
        let mut all = false;
        while wish.who == shown {
            let next = next_days(&shelf.lock().unwrap(), &days, &unread, &wish, log::at_once());
            if next.is_empty() {
                all = true;
                break;
            }
            let read = |places: &log::Places, day: i64| {
                let (read, whole) = log::read_whole(places, day);
                (read.is_some(), whole.then(|| Loaded::of(read.unwrap_or_else(|| Day::new(day)), &wish)))
            };
            let found: Vec<(bool, Option<Loaded>)> = std::thread::scope(|threads| {
                let (first, rest) = next.split_first().unwrap();
                let rest: Vec<_> = rest.iter().map(|(day, _)| threads.spawn(|| read(&places, *day))).collect();
                let first = read(&places, first.0);
                // One that broke off counts as a day that could not be read.
                std::iter::once(first).chain(rest.into_iter().map(|t| t.join().unwrap_or((true, None)))).collect()
            });
            for ((day, mark), (mut there, mut loaded)) in next.into_iter().zip(found) {
                if !there {
                    // It may have moved to the archive, or the archive to another folder, since the places were looked up.
                    places = look();
                    (there, loaded) = read(&places, day);
                }
                let mut s = shelf.lock().unwrap();
                // A day that was in the list and is nowhere now is not one without readings: its folder may have gone.
                let Some(loaded) = loaded.filter(|_| there) else {
                    unread.push(day);
                    if !s.unread.contains(&day) {
                        s.unread.push(day);
                        untold = true;
                    }
                    continue;
                };
                loaded.put(&mut s, day, mark, &wish);
                untold = true;
            }
            if told.elapsed() >= TELL_EVERY {
                tell();
                told = Instant::now();
                untold = false;
            }
            while let Ok(newer) = asked.try_recv() {
                wish = newer;
            }
            if looked.elapsed() >= LOOK_AGAIN {
                break;
            }
        }
        if all {
            let mut s = shelf.lock().unwrap();
            if s.unread.len() != unread.len() || s.unread.iter().any(|d| !unread.contains(d)) {
                s.unread = unread.clone();
                untold = true;
            }
            unread.clear();
        }
        if untold {
            tell();
            told = Instant::now();
        }
        if all {
            match asked.recv() {
                Ok(newer) => wish = newer,
                Err(_) => return,
            }
        }
    }
}

/// The days to read next, `most` at once, with their marks: first those in view, near the middle of it, then the rest from new
/// to old. In each part, those that are not there at all come before those that are not on the shelf as they are now.
fn next_days(shelf: &Shelf, days: &[(i64, log::Mark)], unread: &[i64], wish: &Wish, most: usize) -> Vec<(i64, log::Mark)> {
    let in_view = |d: i64| (wish.from..=wish.to).contains(&d);
    let middle = (wish.from + wish.to) / 2;
    let wanted = |(d, mark): &&(i64, log::Mark)| !unread.contains(d) && !(shelf.has(*d, in_view(*d) && wish.close) && shelf.is_as(*d, mark));
    let mut next: Vec<&(i64, log::Mark)> = days.iter().filter(wanted).collect();
    next.sort_by_key(|(d, _)| match in_view(*d) {
        true => (0, shelf.has(*d, wish.close), (d - middle).abs(), *d),
        false => (1, shelf.has(*d, false), 0, -d),
    });
    next.into_iter().take(most).cloned().collect()
}

/// A day as the shelf keeps it, made by the thread that read it.
struct Loaded {
    names: Vec<String>,
    /// One for each computer, in the order of `wish.who`.
    views: Vec<(Sheet, Option<Sheet>, Vec<Note>)>,
}

impl Loaded {
    fn of(day: Day, wish: &Wish) -> Loaded {
        let close = wish.close && (wish.from..=wish.to).contains(&day.day);
        let names = shown_names(&day);
        let views = views_of(&day, &wish.who);
        drop(day);
        Loaded { names, views: views.into_iter().map(|(rows, notes)| (widen(&rows), close.then(|| Sheet::close(rows)), notes)).collect() }
    }

    fn put(self, shelf: &mut Shelf, day: i64, mark: log::Mark, wish: &Wish) {
        shelf.marks.insert(day, mark);
        for name in self.names.into_iter().filter(|n| !n.is_empty()) {
            if !shelf.names.contains(&name) {
                shelf.names.push(name);
            }
        }
        for (view, (wide, close, notes)) in shelf.views.iter_mut().zip(self.views) {
            view.wide.insert(day, Arc::new(wide));
            view.notes.insert(day, notes);
            // Rows of an earlier reading would hide what this one has.
            match close {
                Some(close) => view.close.insert(day, Arc::new(close)),
                None => view.close.remove(&day),
            };
            if view.close.len() > MOST_CLOSE {
                view.close.retain(|d, _| (wish.from - 1..=wish.to + 1).contains(d));
            }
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
    let highs = rows
        .chunks(ROWS_IN_WIDE)
        .map(|part| std::array::from_fn(|c| part.iter().flatten().map(|r| r[c]).filter(|v| *v != NONE).max().unwrap_or(NONE)))
        .collect();
    let rows = rows
        .chunks(ROWS_IN_WIDE)
        .map(|part| {
            let there: Vec<&Own> = part.iter().flatten().collect();
            (!there.is_empty()).then(|| std::array::from_fn(|c| join(c, there.iter().map(|r| r[c]))))
        })
        .collect();
    Sheet { step: WIDE_STEP, rows, counts, filled, highs }
}

fn join(column: usize, values: impl Iterator<Item = u8>) -> u8 {
    let values = values.filter(|v| *v != NONE);
    if matches!(column, CPU_MOST | GPU_MOST | DOWN_MOST | UP_MOST | TOP) {
        return values.max().unwrap_or(NONE);
    }
    // Rates, counts and watts are kept on scales that double; their averages are taken as plain figures.
    let (read, write): (fn(u8) -> f64, fn(f64) -> u8) = match column {
        DOWN | UP => (to_rate, from_rate),
        PROCESSES => (to_count, from_count),
        WATTS => (to_watts, from_watts),
        _ => (f64::from, |mean| mean.round() as u8),
    };
    let (mut sum, mut count) = (0.0, 0);
    for v in values {
        sum += read(v);
        count += 1;
    }
    if count == 0 { NONE } else { write(sum / count as f64) }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// How long the first opening of a year takes in the log window: a made-up, restless year of this computer and LISTED
    /// others (none unless given), or the finished days in LOGS. LOAD says how many threads to keep busy meanwhile.
    #[test]
    #[ignore = "makes up a year of log in a folder of its own; run with --release --ignored --nocapture"]
    fn live_year() {
        let number = |name: &str| std::env::var(name).ok().and_then(|v| v.parse::<usize>().ok()).unwrap_or(0);
        let listed = number("LISTED");
        let today = day_of(crate::dates::now());
        let made = std::env::temp_dir().join(format!("hud-window-year-{listed}"));
        let folder = std::env::var("LOGS").map_or(made.clone(), std::path::PathBuf::from);
        if folder == made {
            std::fs::create_dir_all(&folder).unwrap();
            let mut day = busy_day(listed);
            for d in today - 365..today {
                day.day = d;
                std::fs::write(folder.join(format!("{}.hudlog", crate::dates::write(d))), day.pack()).unwrap();
            }
        }
        for _ in 0..number("LOAD") {
            std::thread::spawn(|| loop {
                std::hint::spin_loop();
            });
        }
        let place = folder.clone();
        let who = if listed > 0 { vec![None, Some("pc0".to_string())] } else { vec![None] };
        let started = Instant::now();
        let loader = Loader::start(move || log::Places::only(place.clone()), || {});
        loader.wish(Wish { from: today - 365, to: today, close: false, who });
        let mut first = None;
        loop {
            {
                let shelf = loader.shelf();
                let read = shelf.views.first().map_or(0, |v| v.wide.len());
                if read > 0 && first.is_none() {
                    first = Some(started.elapsed());
                }
                if shelf.known && read == shelf.days.len() {
                    println!("{listed} others, {read} days, {} at once: the first after {:?}, all after {:?}", log::at_once(), first.unwrap_or_default(), started.elapsed());
                    break;
                }
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        if folder == made {
            std::fs::remove_dir_all(folder).unwrap();
        }
    }

    #[test]
    fn five_minutes_keep_their_average_and_their_highest() {
        let mut rows = vec![None; ROWS];
        for (i, row) in rows.iter_mut().enumerate().take(30) {
            let mut r = OWN_EMPTY;
            r[CPU] = if i < 15 { 20 } else { 40 };
            r[CPU_MOST] = i as u8;
            r[DOWN] = if i == 0 { from_rate(3e7) } else { from_rate(0.0) };
            r[WATTS] = from_watts(if i < 15 { 10.0 } else { 100.0 });
            *row = Some(r);
        }
        let wide = widen(&rows);
        assert_eq!(wide.rows.len() as i64 * WIDE_STEP, DAY_SECONDS);
        let r = wide.rows[0].unwrap();
        assert_eq!((r[CPU], r[CPU_MOST], r[GPU]), (30, 29, NONE));
        assert!((to_rate(r[DOWN]) / 1e6 - 1.0).abs() < 0.1);
        assert!((to_watts(r[WATTS]) / 55.0 - 1.0).abs() < 0.03, "the average of the watts and not of their bytes");
        assert!(wide.rows[1].is_none());
    }

    #[test]
    fn days_in_view_are_read_first() {
        let days: Vec<(i64, log::Mark)> = (1..=100).map(|d| (d, log::Mark::default())).collect();
        let next_days = |shelf: &Shelf, wish: &Wish, most| next_days(shelf, &days, &[], wish, most).into_iter().map(|d| d.0).collect::<Vec<_>>();
        let mut shelf = Shelf::default();
        let wish = Wish { from: 10, to: 14, close: true, who: vec![None, Some("nas".into())] };
        shelf.regroup(&wish.who);
        let mut order = Vec::new();
        assert_eq!(next_days(&shelf, &wish, 7), [12, 11, 13, 10, 14, 100, 99]);
        while let [day] = next_days(&shelf, &wish, 1)[..] {
            Loaded::of(Day::new(day), &wish).put(&mut shelf, day, log::Mark::default(), &wish);
            order.push(day);
        }
        assert_eq!(&order[..1], [12]);
        assert!(order[..5].iter().all(|d| (10..=14).contains(d)));
        assert_eq!((order[5], order.len()), (100, 100));
        assert!(shelf.views.iter().all(|v| v.close.len() == 5 && v.wide.len() == 100));
        // A computer ticked later begins empty, so its days are read again; one still ticked keeps its own.
        shelf.regroup(&[Some("nas".into()), Some("pi".into())]);
        assert_eq!((shelf.views[0].wide.len(), shelf.views[1].wide.len()), (100, 0));
        assert_eq!(next_days(&shelf, &wish, 1), [12]);
    }

    /// A folder with days of its own for a test, each with readings in its first `rows` rows.
    struct Kept(std::path::PathBuf);

    impl Kept {
        fn new(name: &str) -> Kept {
            let folder = std::env::temp_dir().join(format!("hud-shelf-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&folder);
            std::fs::create_dir_all(&folder).unwrap();
            Kept(folder)
        }

        fn file(&self, day: i64) -> std::path::PathBuf {
            self.0.join(crate::dates::write(day) + ".hudlog")
        }

        fn write(&self, day: i64, rows: usize) {
            let mut whole = Day::new(day);
            whole.rows[..rows].fill(Some([40; COLUMNS]));
            std::fs::write(self.file(day), whole.pack()).unwrap();
        }

        fn loader(&self) -> Loader {
            let places = log::Places::only(self.0.clone());
            Loader::start(move || places.clone(), || {})
        }
    }

    impl Drop for Kept {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// Asks for the wish as the window's timer does, until the shelf is as wanted.
    fn until(loader: &Loader, wish: &Wish, what: &str, wanted: impl Fn(&Shelf) -> bool) {
        for _ in 0..200 {
            loader.wish(wish.clone());
            std::thread::sleep(Duration::from_millis(25));
            if wanted(&loader.shelf()) {
                return;
            }
        }
        panic!("{what}");
    }

    /// How many seconds a day has readings for, as the graphs and the totals take them.
    fn covered(shelf: &Shelf, day: i64, close: bool) -> i64 {
        let span = crate::span::Span { from: (day * DAY_SECONDS) as f64, to: ((day + 1) * DAY_SECONDS) as f64 };
        shelf.views.first().map_or(0, |v| crate::summary::totals(v, &[span], close).covered)
    }

    /// The window is open close in, then far out or at another day, and the day goes on and ends meanwhile. Close in again, it
    /// has every reading, and the totals too.
    #[test]
    fn a_day_seen_close_in_earlier_has_its_later_readings() {
        let kept = Kept::new("later");
        kept.write(4, 10);
        kept.write(5, 1000);
        let loader = kept.loader();
        let wish = |from, to, close| Wish { from, to, close, who: vec![None] };
        until(&loader, &wish(5, 5, true), "close in", |s| covered(s, 5, true) == 10_000);
        for (away, rows) in [(wish(1, 7, false), 4000), (wish(4, 4, true), 8640)] {
            kept.write(5, rows);
            let all = rows as i64 * STEP;
            until(&loader, &away, "far out", |s| covered(s, 5, false) == all);
            // Never the older rows, also not until the day is read again.
            assert_eq!(covered(&loader.shelf(), 5, true), all);
            until(&loader, &wish(5, 5, true), "close in again", |s| covered(s, 5, true) == all && s.views[0].close.contains_key(&5));
        }
    }

    /// Whatever day changes on the disk, today's or an older one, the shelf has it as it is there; one that is deleted goes.
    #[test]
    fn the_shelf_follows_the_disk_for_every_day() {
        let kept = Kept::new("follows");
        (1..=4).for_each(|day| kept.write(day, 100));
        let loader = kept.loader();
        let wish = Wish { from: 3, to: 4, close: true, who: vec![None] };
        until(&loader, &wish, "all four", |s| (1..=4).all(|d| covered(s, d, true) == 1000));
        kept.write(1, 300);
        kept.write(3, 200);
        until(&loader, &wish, "two that changed", |s| [1, 2, 3, 4].map(|d| covered(s, d, true)) == [3000, 1000, 2000, 1000]);
        std::fs::remove_file(kept.file(2)).unwrap();
        std::fs::remove_file(kept.file(4)).unwrap();
        until(&loader, &wish, "two that are gone", |s| s.days == [1, 3] && [1, 2, 3, 4].map(|d| covered(s, d, true)) == [3000, 0, 2000, 0]);
        assert!(loader.shelf().unread.is_empty() && !loader.shelf().away);
    }

    /// Days whose folder goes while they are read are said to be left out. They are not days without readings.
    #[test]
    fn a_day_that_goes_while_it_is_read_is_not_an_empty_one() {
        let kept = Kept::new("goes");
        let days = 1..=12;
        days.clone().for_each(|day| kept.write(day, 100));
        let (folder, places) = (kept.0.clone(), log::Places::only(kept.0.clone()));
        // The look takes so long that the first news comes after the first few days. The folder goes with it.
        let look = move || {
            std::thread::sleep(TELL_EVERY + Duration::from_millis(30));
            places.clone()
        };
        let loader = Loader::start(look, move || {
            let _ = std::fs::remove_dir_all(&folder);
        });
        loader.wish(Wish { from: 1, to: 12, close: true, who: vec![None] });
        for _ in 0..600 {
            std::thread::sleep(Duration::from_millis(10));
            let s = loader.shelf();
            if s.views.first().is_some_and(|v| v.wide.len() + s.unread.len() == 12) {
                break;
            }
        }
        let s = loader.shelf();
        assert!((1..=4).contains(&s.views[0].wide.len()), "{} days read", s.views[0].wide.len());
        for day in days {
            assert_eq!((covered(&s, day, true) == 1000, s.left_out(day, day)), (s.views[0].wide.contains_key(&day), !s.views[0].wide.contains_key(&day)), "day {day}");
        }
    }

    /// A day that is there and cannot be read is known as such, so that the window says so, until it can be
    /// read again.
    #[test]
    fn a_day_that_cannot_be_read_is_said_to_be_left_out() {
        use std::os::windows::fs::OpenOptionsExt;
        let own = std::env::temp_dir().join(format!("hud-shelf-unread-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&own);
        std::fs::create_dir_all(&own).unwrap();
        let file = |day| own.join(crate::dates::write(day) + ".hudlog");
        for number in 1..=5 {
            let mut day = Day::new(number);
            day.rows[7] = Some([40; COLUMNS]);
            std::fs::write(file(number), day.pack()).unwrap();
        }
        let held = std::fs::OpenOptions::new().read(true).share_mode(0).open(file(3)).unwrap();
        let places = log::Places::only(own.clone());
        let loader = Loader::start(move || places.clone(), || {});
        let wish = Wish { from: 1, to: 5, close: false, who: vec![None] };
        let wait_for = |days: usize, unread: &[i64]| {
            for _ in 0..400 {
                let s = loader.shelf();
                if s.views.first().is_some_and(|v| v.wide.len() == days) && s.unread == unread {
                    return;
                }
                drop(s);
                std::thread::sleep(Duration::from_millis(25));
            }
            panic!("not {days} days with {unread:?} unread");
        };
        loader.wish(wish.clone());
        wait_for(4, &[3]);
        assert!([(1, 5), (3, 3), (1, 2), (4, 5)].map(|(a, b)| loader.shelf().left_out(a, b)) == [true, true, false, false]);
        drop(held);
        loader.wish(wish);
        wait_for(5, &[]);
        assert!(!loader.shelf().left_out(1, 5));
        std::fs::remove_dir_all(&own).unwrap();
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
