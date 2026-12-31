//! The log format. A day is a table: one row for every ten seconds, one byte in every column.
//!
//! A day that is still being written is a plain list, so that a power cut costs no more than the last entry.
//! A finished day is packed: each value is written as its difference from the one before it, and an arithmetic
//! coder that learns as it goes spends few bits on what it has come to expect. Since version 7 a packed day says first
//! which of its columns hold anything, and only those are written: most logs are of one computer, and the room for the
//! sixteen others took ten times as long to read as its own columns.

use crate::power::From;
use std::sync::LazyLock;

pub const STEP: i64 = 10;
pub const ROWS: usize = (crate::dates::DAY_SECONDS / STEP) as usize;
/// The number of other computers whose figures a row can hold (see remote.rs). Sixteen since version 5.
pub const OTHERS: usize = 16;
/// Each other computer's columns. Its GPU's highest second came in version 4 and goes last, so that a version-3 row,
/// which held one other computer without it, is the first 22 columns of this version's row.
pub const PER_OTHER: usize = 9;
/// Since version 6 each other computer's count of processes, one column each, after all their other columns, and since
/// version 7 the watts each of them draws, after those.
pub const COLUMNS: usize = OTHER_WATTS + OTHERS;
/// Where the other computers' counts of processes begin.
const COUNTS: usize = OWN_COLUMNS + OTHERS * PER_OTHER;
/// Where the watts that the other computers draw begin.
const OTHER_WATTS: usize = COUNTS + OTHERS;
/// This computer's columns.
pub const OWN_COLUMNS: usize = 15;
/// This computer's columns in files before version 7, which had no watts. The other computers' columns came right after
/// them, so a row of such a file is moved apart there (see `moved`).
const OWN_BEFORE: usize = 14;
/// The columns in a file of the first version, which had no count of processes.
const FIRST_COLUMNS: usize = 13;
/// The columns in a file of the second version, which had no other computer.
const SECOND_COLUMNS: usize = 14;
/// The columns in a file of the third version, which had one other computer.
const THIRD_COLUMNS: usize = 22;
/// The columns in a file of the fourth version, which had four other computers.
const FOURTH_COLUMNS: usize = OWN_BEFORE + 4 * PER_OTHER;
/// The columns in a file of the fifth version, which had sixteen other computers and no count of their processes.
const FIFTH_COLUMNS: usize = OWN_BEFORE + OTHERS * PER_OTHER;
/// The columns in a file of the sixth version, which had no watts.
const SIXTH_COLUMNS: usize = FIFTH_COLUMNS + OTHERS;
pub const NONE: u8 = 255;

pub const CPU: usize = 0;
pub const CPU_MOST: usize = 1;
pub const CPU_HEAT: usize = 2;
pub const RAM: usize = 3;
pub const GPU: usize = 4;
pub const GPU_MOST: usize = 5;
pub const GPU_MEMORY: usize = 6;
pub const GPU_HEAT: usize = 7;
pub const DOWN: usize = 8;
pub const DOWN_MOST: usize = 9;
pub const UP: usize = 10;
pub const UP_MOST: usize = 11;
pub const TOP: usize = 12;
/// How many programs were running, on the scale of `from_count`.
pub const PROCESSES: usize = 13;
/// The watts this computer drew, on the scale of `from_watts`. How the figure was made is a note (see power.rs).
pub const WATTS: usize = 14;
/// An other computer's figures, while its meters are shown beside this one's (see remote.rs), in the order of its
/// columns. Its name is a note.
pub const O_CPU: usize = 0;
pub const O_CPU_MOST: usize = 1;
pub const O_CPU_HEAT: usize = 2;
pub const O_RAM: usize = 3;
pub const O_GPU: usize = 4;
pub const O_GPU_HEAT: usize = 5;
pub const O_DOWN: usize = 6;
pub const O_UP: usize = 7;
pub const O_GPU_MOST: usize = 8;
/// Its count of processes, kept apart from its other figures (see COLUMNS).
pub const O_PROCESSES: usize = 9;
/// The watts it drew, kept apart too.
pub const O_WATTS: usize = 10;

/// Other computer `k`'s column `c` (one of the O_ figures).
pub const fn other_column(k: usize, c: usize) -> usize {
    match c {
        O_PROCESSES => COUNTS + k,
        O_WATTS => OTHER_WATTS + k,
        _ => OWN_COLUMNS + k * PER_OTHER + c,
    }
}

/// Which other computer a column belongs to, and which of its figures it holds.
pub fn other_part(column: usize) -> Option<(usize, usize)> {
    match column {
        c if (OTHER_WATTS..COLUMNS).contains(&c) => Some((c - OTHER_WATTS, O_WATTS)),
        c if (COUNTS..OTHER_WATTS).contains(&c) => Some((c - COUNTS, O_PROCESSES)),
        c if (OWN_COLUMNS..COUNTS).contains(&c) => Some(((c - OWN_COLUMNS) / PER_OTHER, (c - OWN_COLUMNS) % PER_OTHER)),
        _ => None,
    }
}

/// The other computer's figure for one of this computer's columns, where it has one.
#[cfg_attr(unix, allow(dead_code))]
pub fn other_of(column: usize) -> Option<usize> {
    match column {
        CPU => Some(O_CPU),
        CPU_MOST => Some(O_CPU_MOST),
        CPU_HEAT => Some(O_CPU_HEAT),
        RAM => Some(O_RAM),
        GPU => Some(O_GPU),
        GPU_MOST => Some(O_GPU_MOST),
        GPU_HEAT => Some(O_GPU_HEAT),
        DOWN => Some(O_DOWN),
        UP => Some(O_UP),
        PROCESSES => Some(O_PROCESSES),
        WATTS => Some(O_WATTS),
        _ => None,
    }
}

/// Other computer `k`'s figures in this computer's columns, so the same graphs and sums read them. None if it reported
/// nothing in the row.
#[cfg_attr(unix, allow(dead_code))]
pub fn other_row(row: &Row, k: usize) -> Option<Row> {
    let mut view = EMPTY;
    for c in 0..OWN_COLUMNS {
        if let Some(o) = other_of(c) {
            view[c] = row[other_column(k, o)];
        }
    }
    view.iter().any(|v| *v != NONE).then_some(view)
}

/// The name each place for another computer showed in each row, from the notes: a place may show another computer
/// later in the day.
#[cfg_attr(unix, allow(dead_code))]
pub fn other_names(day: &Day) -> Vec<[Option<&str>; OTHERS]> {
    let mut now: [Option<&str>; OTHERS] = [None; OTHERS];
    let mut sorted: Vec<&Note> = day.notes.iter().filter(|n| matches!(n.about, About::Other(k) if (k as usize) < OTHERS)).collect();
    sorted.sort_by_key(|n| n.row);
    let mut notes = sorted.into_iter().peekable();
    let mut found = Vec::with_capacity(ROWS);
    for i in 0..ROWS {
        while let Some(note) = notes.next_if(|n| n.row as usize <= i) {
            if let About::Other(k) = note.about {
                now[k as usize] = Some(&note.text);
            }
        }
        found.push(now);
    }
    found
}

/// Which columns hold a figure in any of the rows.
fn in_use(rows: &[Option<Row>]) -> [bool; COLUMNS] {
    // NONE has every bit set, so a column stays NONE only where every row has nothing.
    let mut all = EMPTY;
    for row in rows.iter().flatten() {
        for (a, v) in all.iter_mut().zip(row) {
            *a &= v;
        }
    }
    all.map(|a| a != NONE)
}

/// The places for other computers that reported anything in a day. Most logs have none, and need no look at each row.
pub fn places_in(day: &Day) -> Vec<usize> {
    let used = in_use(&day.rows);
    (0..OTHERS).filter(|k| (0..=O_WATTS).any(|c| used[other_column(*k, c)])).collect()
}

/// The names under which two places reported in the same row somewhere in the day: two computers left with one name,
/// or one computer listed at two addresses. A computer moved to another place never reports from both at once.
#[cfg_attr(unix, allow(dead_code))]
pub fn doubled<'a>(day: &Day, names: &[[Option<&'a str>; OTHERS]]) -> Vec<&'a str> {
    let mut found: Vec<&'a str> = Vec::new();
    let places = places_in(day);
    if places.len() < 2 {
        return found;
    }
    // The pairs of places with one name change only when a name does.
    let mut pairs: Vec<(usize, usize)> = Vec::new();
    let mut before: Option<&[Option<&str>; OTHERS]> = None;
    for (row, names) in day.rows.iter().zip(names) {
        let Some(row) = row else { continue };
        if before != Some(names) {
            let same = |a: usize, b: usize| names[a].unwrap_or("") == names[b].unwrap_or("");
            pairs = places.iter().enumerate().flat_map(|(i, a)| places[i + 1..].iter().map(|b| (*a, *b))).filter(|(a, b)| same(*a, *b)).collect();
            before = Some(names);
        }
        for (a, b) in &pairs {
            let name = names[*a].unwrap_or("");
            if reported(row, *a) && reported(row, *b) && !found.contains(&name) {
                found.push(name);
            }
        }
    }
    found
}

/// Whether the computer in a place reported anything in a row.
fn reported(row: &Row, k: usize) -> bool {
    let first = other_column(k, 0);
    row[first..first + PER_OTHER].iter().any(|v| *v != NONE) || row[COUNTS + k] != NONE || row[OTHER_WATTS + k] != NONE
}

/// The name a place's computer is known by in a row: its own name, or, for a name two places reported under at once
/// that day (see doubled), its name and its place's number, such as "raspberrypi (2)", in every row of the day, so the
/// two are never merged, also while one is silent. A computer moved to another place keeps
/// one name. None when the place holds nothing in the row.
#[cfg_attr(unix, allow(dead_code))]
pub fn shown_name(row: &Row, names: &[Option<&str>; OTHERS], k: usize, doubled: &[&str]) -> Option<String> {
    if !reported(row, k) {
        return None;
    }
    let name = names[k].unwrap_or("");
    Some(if doubled.contains(&name) { format!("{name} ({})", k + 1).trim_start().to_string() } else { name.to_string() })
}

/// Every name the other computers are known by in a day (see shown_name), in the order first seen. An unnamed computer
/// is the empty name.
#[cfg_attr(unix, allow(dead_code))]
pub fn shown_names(day: &Day) -> Vec<String> {
    let places = places_in(day);
    if places.is_empty() {
        return Vec::new();
    }
    let names = other_names(day);
    let twice = doubled(day, &names);
    let mut found: Vec<String> = Vec::new();
    // A place's name changes seldom, so it is looked at once and not in each of a day's rows.
    let mut said: [Option<Option<&str>>; OTHERS] = [None; OTHERS];
    for (i, row) in day.rows.iter().enumerate() {
        let Some(row) = row else { continue };
        for k in places.iter().copied().filter(|k| reported(row, *k)) {
            if said[k] != Some(names[i][k]) {
                said[k] = Some(names[i][k]);
                if let Some(name) = shown_name(row, &names[i], k, &twice).filter(|n| !found.contains(n)) {
                    found.push(name);
                }
            }
        }
    }
    found
}

/// The day as another computer saw it, found by its name in whichever place it was shown, for the log window: its
/// figures in this computer's columns, and its name in place of the processor's, the memory's, the graphics' and the
/// connection's. Rows in which it reported nothing are left out, so its gaps show as gaps.
#[cfg(test)]
pub fn other_view(day: Day, name: &str) -> Day {
    let mut seen = Day::new(day.day);
    let names = other_names(&day);
    let twice = doubled(&day, &names);
    for (i, (mine, theirs)) in day.rows.iter().zip(seen.rows.iter_mut()).enumerate() {
        let Some(row) = mine else { continue };
        *theirs = (0..OTHERS).find(|k| shown_name(row, &names[i], *k, &twice).as_deref() == Some(name)).and_then(|k| other_row(row, k));
    }
    if seen.rows.iter().any(Option::is_some) {
        for about in [About::Cpu, About::Ram, About::Gpu, About::Net] {
            seen.notes.push(Note { row: 0, about, text: name.to_string() });
        }
    }
    seen
}

/// One computer's figures in a row, in this computer's columns: this one's own, or another's (see other_row). The log
/// window keeps its days this way, a tenth of a whole row.
pub type Own = [u8; OWN_COLUMNS];
// views_of keeps which places reported in a u16.
const _: () = assert!(OTHERS <= 16);
#[cfg(test)]
#[cfg_attr(unix, allow(dead_code))]
pub const OWN_EMPTY: Own = [NONE; OWN_COLUMNS];

#[cfg_attr(unix, allow(dead_code))]
pub fn own_part(row: &Row) -> Own {
    std::array::from_fn(|c| row[c])
}

/// The name each place's computer is known by in a row (see shown_name), all at once.
#[cfg_attr(unix, allow(dead_code))]
fn shown_all(row: &Row, names: &[Option<&str>; OTHERS], doubled: &[&str]) -> [Option<String>; OTHERS] {
    std::array::from_fn(|k| shown_name(row, names, k, doubled))
}

/// Several computers' days at once, for the log window and the CSV file: for each of `who`, this computer when None,
/// else the other computer of that name in whichever place showed it, its rows in this computer's columns and its
/// notes (its name in place of the processor's, the memory's, the graphics' and the connection's). The names change
/// seldom within a day, so they are worked out again only when the names or the places that reported change.
#[cfg_attr(unix, allow(dead_code))]
pub fn views_of(day: &Day, who: &[Option<String>]) -> Vec<(Vec<Option<Own>>, Vec<Note>)> {
    if who.iter().all(Option::is_none) {
        return who.iter().map(|_| (day.rows.iter().map(|r| r.as_ref().map(own_part)).collect(), own_notes(day))).collect();
    }
    let names = other_names(day);
    let twice = doubled(day, &names);
    // The notes on a place's watts are put with its computer, also when that is found in another place later.
    let mut kinds = Kinds::of(day);
    let mut power: Vec<Vec<Note>> = vec![Vec::new(); who.len()];
    let mut views: Vec<Vec<Option<Own>>> = who.iter().map(|_| vec![None; day.rows.len()]).collect();
    let mut known: Option<([Option<&str>; OTHERS], u16, Vec<Option<usize>>)> = None;
    for (i, row) in day.rows.iter().enumerate() {
        kinds.reach(i);
        let Some(row) = row else { continue };
        let there = (0..OTHERS).fold(0u16, |m, k| m | ((reported(row, k) as u16) << k));
        let fresh = known.as_ref().is_none_or(|(n, t, _)| *n != names[i] || *t != there);
        if fresh {
            let shown = shown_all(row, &names[i], &twice);
            // Every computer ticked, however many: the list holds every name a log ever had.
            let mut places = vec![None; who.len()];
            for (j, w) in who.iter().enumerate() {
                if let Some(name) = w {
                    places[j] = shown.iter().position(|s| s.as_deref() == Some(name.as_str()));
                }
            }
            known = Some((names[i], there, places));
        }
        let places = &known.as_ref().unwrap().2;
        for (j, w) in who.iter().enumerate() {
            views[j][i] = match w {
                None => Some(own_part(row)),
                Some(_) => places[j].and_then(|k| other_row(row, k)).map(|r| own_part(&r)),
            };
            if let (Some(_), Some(text)) = (w, places[j].filter(|k| row[other_column(*k, O_WATTS)] != NONE).and_then(|k| kinds.of_place(Some(k)))) {
                let text = text.word();
                if power[j].last().is_none_or(|n| n.text != text) {
                    power[j].push(Note { row: i as u16, about: About::Power, text: text.to_string() });
                }
            }
        }
    }
    views
        .into_iter()
        .zip(who)
        .zip(power)
        .map(|((rows, w), power)| {
            let notes = match w {
                None => own_notes(day),
                Some(name) if rows.iter().any(Option::is_some) => {
                    [About::Cpu, About::Ram, About::Gpu, About::Net].map(|about| Note { row: 0, about, text: name.clone() }).into_iter().chain(power).collect()
                }
                Some(_) => Vec::new(),
            };
            (rows, notes)
        })
        .collect()
}

/// How each computer's watts were made, row by row, from a day's notes.
pub struct Kinds<'a> {
    notes: Vec<&'a Note>,
    next: usize,
    /// This computer's first, then those of the others' places.
    now: [Option<From>; OTHERS + 1],
}

impl<'a> Kinds<'a> {
    pub fn of(day: &'a Day) -> Kinds<'a> {
        let mut notes: Vec<&Note> = day.notes.iter().filter(|n| matches!(n.about, About::Power | About::OtherPower(_))).collect();
        notes.sort_by_key(|n| n.row);
        Kinds { notes, next: 0, now: [None; OTHERS + 1] }
    }

    /// Goes on to a row. The rows are asked for in order.
    pub fn reach(&mut self, row: usize) {
        while let Some(note) = self.notes.get(self.next).filter(|n| n.row as usize <= row) {
            let place = if let About::OtherPower(k) = note.about { k as usize + 1 } else { 0 };
            self.now[place] = From::from_word(&note.text);
            self.next += 1;
        }
    }

    /// The way in which the watts in the row were made: this computer's for None, else those of a place.
    pub fn of_place(&self, place: Option<usize>) -> Option<From> {
        self.now[place.map_or(0, |k| k + 1)]
    }
}

/// The notes about this computer.
#[cfg_attr(unix, allow(dead_code))]
fn own_notes(day: &Day) -> Vec<Note> {
    day.notes.iter().filter(|n| !matches!(n.about, About::Other(_) | About::OtherPower(_))).cloned().collect()
}

/// Whether a column holds a temperature, a speed, a count or a share, whichever computer it is for.
#[cfg_attr(unix, allow(dead_code))]
pub fn is_heat(column: usize) -> bool {
    matches!(column, CPU_HEAT | GPU_HEAT) || matches!(other_part(column), Some((_, O_CPU_HEAT | O_GPU_HEAT)))
}
#[cfg_attr(unix, allow(dead_code))]
pub fn is_rate(column: usize) -> bool {
    matches!(column, DOWN..=TOP) || matches!(other_part(column), Some((_, O_DOWN | O_UP)))
}

/// The column whose value in the same row says most about this one: the average, for a highest value. `own` is how many
/// columns of this computer's come before the others': fewer in files before version 7, whose packed days read by the
/// same guesses as they were written.
const fn beside(own: usize) -> [Option<usize>; COLUMNS] {
    let mut beside = [None; COLUMNS];
    beside[CPU_MOST] = Some(CPU);
    beside[GPU_MOST] = Some(GPU);
    beside[DOWN_MOST] = Some(DOWN);
    beside[UP_MOST] = Some(UP);
    let mut k = 0;
    while k < OTHERS {
        let first = own + k * PER_OTHER;
        beside[first + O_CPU_MOST] = Some(first + O_CPU);
        beside[first + O_GPU_MOST] = Some(first + O_GPU);
        k += 1;
    }
    beside
}
const BESIDE: [Option<usize>; COLUMNS] = beside(OWN_COLUMNS);
const BESIDE_BEFORE: [Option<usize>; COLUMNS] = beside(OWN_BEFORE);

/// A row of a file before version 7, its columns put where this version has them.
fn moved(old: &Row) -> Row {
    let mut row = EMPTY;
    row[..OWN_BEFORE].copy_from_slice(&old[..OWN_BEFORE]);
    row[OWN_COLUMNS..OTHER_WATTS].copy_from_slice(&old[OWN_BEFORE..SIXTH_COLUMNS]);
    row
}

pub type Row = [u8; COLUMNS];
// A listed row gives its length in one byte.
const _: () = assert!(COLUMNS <= 255);
pub const EMPTY: Row = [NONE; COLUMNS];

const MAGIC: &[u8; 4] = b"HUDL";
/// Version 2 added the count of processes, version 3 one other computer's figures, version 4 up to four other
/// computers, version 5 up to sixteen, with each listed row cut after its last figure, so that a day being written
/// does not grow with the computers that are not there; version 6 the other computers' counts of processes; version
/// 7 the watts each computer draws, and a packed day that holds only the columns in use. Older files are still read.
const VERSION: u8 = 7;
/// The bytes in which a packed day says which of its columns are in use, a bit for each.
const MASK: usize = COLUMNS.div_ceil(8);
const LIST: u8 = 0;
const PACKED: u8 = 1;
const HEADER: usize = 10;
const ROW: u8 = 1;
const NOTE: u8 = 2;
const MOST_NOTES: usize = 20_000;

/// Something that stays the same for a long time, written down only when it changes.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum About {
    Cpu,
    Gpu,
    Ram,
    Net,
    /// The name of other computer `k`, whose figures are in the row. Written as byte 4 + k, so version 3's one other
    /// computer is the first.
    Other(u8),
    /// How this computer's watts were made (see power::From), since version 7.
    Power,
    /// How other computer `k`'s were.
    OtherPower(u8),
}

impl About {
    /// How many there are, for the lists that keep one of each.
    pub const COUNT: usize = 5 + 2 * OTHERS;

    pub fn index(self) -> usize {
        match self {
            About::Cpu => 0,
            About::Gpu => 1,
            About::Ram => 2,
            About::Net => 3,
            About::Other(k) => 4 + k as usize,
            About::Power => 4 + OTHERS,
            About::OtherPower(k) => 5 + OTHERS + k as usize,
        }
    }

    pub fn from_index(i: usize) -> Option<About> {
        Some(match i {
            0 => About::Cpu,
            1 => About::Gpu,
            2 => About::Ram,
            3 => About::Net,
            i if i < 4 + OTHERS => About::Other((i - 4) as u8),
            i if i == 4 + OTHERS => About::Power,
            i if i < About::COUNT => About::OtherPower((i - 5 - OTHERS) as u8),
            _ => return None,
        })
    }

    pub fn all() -> impl Iterator<Item = About> {
        (0..About::COUNT).filter_map(About::from_index)
    }
}

#[derive(Clone, PartialEq, Debug)]
pub struct Note {
    pub row: u16,
    pub about: About,
    pub text: String,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Day {
    pub day: i64,
    pub rows: Vec<Option<Row>>,
    pub notes: Vec<Note>,
}

impl Day {
    pub fn new(day: i64) -> Day {
        Day { day, rows: vec![None; ROWS], notes: Vec::new() }
    }

    /// Adds what another file knows about the same day.
    pub fn add(&mut self, other: Day) {
        for (mine, theirs) in self.rows.iter_mut().zip(other.rows) {
            *mine = theirs.or(*mine);
        }
        for note in other.notes {
            if !self.notes.contains(&note) {
                self.notes.push(note);
            }
        }
        self.notes.sort_by_key(|n| n.row);
    }

    fn header(day: i64, kind: u8) -> Vec<u8> {
        let mut file = MAGIC.to_vec();
        file.extend([VERSION, kind]);
        file.extend((day as i32).to_le_bytes());
        file
    }

    /// The beginning of a day that is still being written.
    pub fn begin(day: i64) -> Vec<u8> {
        Day::header(day, LIST)
    }

    pub fn row_entry(row: u16, values: &Row) -> Vec<u8> {
        let used = values.iter().rposition(|v| *v != NONE).map_or(0, |i| i + 1);
        let mut entry = vec![ROW];
        entry.extend(row.to_le_bytes());
        entry.push(used as u8);
        entry.extend(&values[..used]);
        entry
    }

    pub fn note_entry(note: &Note) -> Vec<u8> {
        let mut entry = vec![NOTE];
        push_note(&mut entry, note);
        entry
    }

    /// Reads a file of either kind. The second figure is how many bytes of it were sound; a list that was cut off
    /// in the middle of an entry gives everything before that entry.
    pub fn read(file: &[u8]) -> Option<(Day, usize)> {
        let header = file.get(..HEADER)?;
        let columns = match header[4] {
            1 => FIRST_COLUMNS,
            2 => SECOND_COLUMNS,
            3 => THIRD_COLUMNS,
            4 => FOURTH_COLUMNS,
            5 => FIFTH_COLUMNS,
            6 => SIXTH_COLUMNS,
            VERSION => COLUMNS,
            _ => return None,
        };
        // Since version 5 a listed row says how many of its columns follow.
        let cut = header[4] >= 5;
        let before = header[4] < 7;
        if &header[..4] != MAGIC {
            return None;
        }
        let mut day = Day::new(i32::from_le_bytes(header[6..10].try_into().ok()?) as i64);
        let mut rest = Reader { bytes: &file[HEADER..] };
        match header[5] {
            LIST => {
                let mut sound = HEADER;
                while day.read_entry(&mut rest, columns, cut, before).is_some() {
                    sound = file.len() - rest.bytes.len();
                }
                day.notes.sort_by_key(|n| n.row);
                Some((day, sound))
            }
            PACKED => {
                day.unpack(&mut rest, before.then_some(columns))?;
                Some((day, file.len()))
            }
            _ => None,
        }
    }

    /// Whether a file was written by an older version, whose day has to be written out again before more is added.
    pub fn is_older(file: &[u8]) -> bool {
        file.get(4).is_some_and(|v| *v < VERSION)
    }

    /// The whole day as a list, as if it had been written entry by entry.
    pub fn list(&self) -> Vec<u8> {
        let mut file = Day::begin(self.day);
        for note in &self.notes {
            file.extend(Day::note_entry(note));
        }
        for (i, row) in self.rows.iter().enumerate() {
            if let Some(row) = row {
                file.extend(Day::row_entry(i as u16, row));
            }
        }
        file
    }

    fn read_entry(&mut self, from: &mut Reader, columns: usize, cut: bool, before: bool) -> Option<()> {
        match from.take(1)?[0] {
            ROW => {
                let row = from.number()? as usize;
                let most = columns;
                let columns = if cut { from.take(1)?[0] as usize } else { columns };
                if columns > most {
                    return None;
                }
                let mut values = EMPTY;
                values[..columns].copy_from_slice(from.take(columns)?);
                *self.rows.get_mut(row)? = Some(if before { moved(&values) } else { values });
            }
            NOTE if self.notes.len() < MOST_NOTES => self.notes.push(from.note()?),
            _ => return None,
        }
        Some(())
    }

    pub fn pack(&self) -> Vec<u8> {
        let mut body = Vec::new();
        let notes = &self.notes[..self.notes.len().min(MOST_NOTES)];
        body.extend((notes.len() as u16).to_le_bytes());
        for note in notes {
            push_note(&mut body, note);
        }
        let used = in_use(&self.rows);
        let mut mask = [0u8; MASK];
        for c in (0..COLUMNS).filter(|c| used[*c]) {
            mask[c / 8] |= 1 << (c % 8);
        }
        body.extend(mask);
        let mut coder = Encoder::new();
        let mut model = Model::new((0..COLUMNS).filter(|c| used[*c]));
        for row in &self.rows {
            model.row(row.unwrap_or(EMPTY), row.is_some(), &mut coder);
        }
        body.extend(coder.finish());
        let mut file = Day::header(self.day, PACKED);
        file.extend(checksum(&body).to_le_bytes());
        file.extend(body);
        file
    }

    /// `before` is how many columns a file before version 7 has, all of them packed.
    fn unpack(&mut self, from: &mut Reader, before: Option<usize>) -> Option<()> {
        let expected = u32::from_le_bytes(from.take(4)?.try_into().ok()?);
        if checksum(from.bytes) != expected {
            return None;
        }
        for _ in 0..from.number()? {
            self.notes.push(from.note()?);
        }
        let mut model = match before {
            Some(columns) => Model::before(columns),
            None => {
                let mask = from.take(MASK)?;
                let used = |c: usize| mask[c / 8] >> (c % 8) & 1 == 1;
                if (COLUMNS..MASK * 8).any(used) {
                    return None;
                }
                Model::new((0..COLUMNS).filter(|c| used(*c)))
            }
        };
        let mut coder = Decoder::new(from.bytes);
        for row in &mut self.rows {
            *row = model.row(EMPTY, false, &mut coder);
        }
        if before.is_some() {
            self.rows.iter_mut().flatten().for_each(|row| *row = moved(row));
        }
        Some(())
    }
}

fn push_note(into: &mut Vec<u8>, note: &Note) {
    let mut length = note.text.len().min(255);
    while !note.text.is_char_boundary(length) {
        length -= 1;
    }
    into.extend(note.row.to_le_bytes());
    into.extend([note.about.index() as u8, length as u8]);
    into.extend(&note.text.as_bytes()[..length]);
}

struct Reader<'a> {
    bytes: &'a [u8],
}

impl<'a> Reader<'a> {
    fn take(&mut self, count: usize) -> Option<&'a [u8]> {
        let (taken, rest) = self.bytes.split_at_checked(count)?;
        self.bytes = rest;
        Some(taken)
    }

    fn number(&mut self) -> Option<u16> {
        Some(u16::from_le_bytes(self.take(2)?.try_into().ok()?))
    }

    fn note(&mut self) -> Option<Note> {
        let row = self.number().filter(|r| (*r as usize) < ROWS)?;
        let about = About::from_index(self.take(1)?[0] as usize)?;
        let length = self.take(1)?[0] as usize;
        let text = std::str::from_utf8(self.take(length)?).ok()?.to_string();
        Some(Note { row, about, text })
    }
}

/// FNV-1a. It finds damage, not tampering; the file belongs to the person who reads it.
fn checksum(bytes: &[u8]) -> u32 {
    bytes.iter().fold(0x811c_9dc5, |sum, b| (sum ^ *b as u32).wrapping_mul(0x0100_0193))
}

/// Writes a bit or reads one, so that packing and unpacking are the same walk through the table.
trait Coder {
    /// `share` is the part of the range, of 65536, that a one gets.
    fn bit(&mut self, bit: bool, share: u32) -> bool;
}

/// How likely a one is, from what came before. It learns fast at first and then holds on to what it knows.
#[derive(Clone, Copy)]
struct Chance {
    one: u16,
    seen: u16,
}

impl Chance {
    const EVEN: Chance = Chance { one: 1 << 15, seen: 0 };
    const MEMORY: u16 = 250;

    /// Moves towards what was seen, by 2 / (2 seen + 3) of the way.
    fn learn(&mut self, bit: bool) {
        let part = LEARN[self.seen as usize & 0xff];
        let step = |way: u16| ((way as u64 * 2 * part) >> 32) as u16;
        if bit {
            self.one += step(u16::MAX - self.one);
        } else {
            self.one -= step(self.one);
        }
        self.seen = (self.seen + 1).min(Chance::MEMORY);
    }
}

/// Dividing takes most of the time that a day needs, so the divisors, of which there are few, are kept as factors, large
/// enough that each result is the same to the last bit as the division's (test the_factors_divide_exactly): a file reads
/// only if every one of them is.
const LEARN: [u64; 256] = {
    let mut parts = [0; 256];
    let mut seen = 0;
    while seen < 256 {
        parts[seen] = (1u64 << 32).div_ceil(2 * seen as u64 + 3);
        seen += 1;
    }
    parts
};
/// By how much two chances have seen together (see `guess`), 271 at most.
const SHARE: [u64; 272] = {
    let mut parts = [0; 272];
    let mut seen = 1;
    while seen < 272 {
        parts[seen] = (1u64 << 40).div_ceil(seen as u64);
        seen += 1;
    }
    parts
};

/// Codes one bit by two chances at once. The one that has seen more counts for more, and `fine` counts extra.
fn guess(bit: bool, broad: &mut Chance, fine: &mut Chance, coder: &mut impl Coder) -> bool {
    let (a, b) = (broad.seen.min(30) as u64 + 1, fine.seen.min(60) as u64 * 4);
    let one = ((broad.one as u64 * a + fine.one as u64 * b) * SHARE[(a + b) as usize]) >> 40;
    let bit = coder.bit(bit, (one as u32).clamp(48, 65_536 - 48));
    broad.learn(bit);
    fine.learn(bit);
    bit
}

struct Encoder {
    low: u64,
    range: u32,
    held: u8,
    waiting: u64,
    out: Vec<u8>,
}

impl Encoder {
    fn new() -> Encoder {
        Encoder { low: 0, range: u32::MAX, held: 0, waiting: 1, out: Vec::new() }
    }

    fn shift(&mut self) {
        if self.low < 0xff00_0000 || self.low > u32::MAX as u64 {
            let carry = (self.low >> 32) as u8;
            for i in 0..self.waiting {
                self.out.push(if i == 0 { self.held } else { 0xff }.wrapping_add(carry));
            }
            self.waiting = 0;
            self.held = (self.low >> 24) as u8;
        }
        self.waiting += 1;
        self.low = (self.low & 0x00ff_ffff) << 8;
    }

    fn finish(mut self) -> Vec<u8> {
        for _ in 0..5 {
            self.shift();
        }
        // The reader takes a missing byte as zero.
        while self.out.last() == Some(&0) {
            self.out.pop();
        }
        self.out
    }
}

impl Coder for Encoder {
    fn bit(&mut self, bit: bool, share: u32) -> bool {
        let share = (self.range >> 16) * share;
        if bit {
            self.range = share;
        } else {
            self.low += share as u64;
            self.range -= share;
        }
        while self.range < 1 << 24 {
            self.range <<= 8;
            self.shift();
        }
        bit
    }
}

struct Decoder<'a> {
    code: u32,
    range: u32,
    bytes: std::slice::Iter<'a, u8>,
}

impl<'a> Decoder<'a> {
    fn new(bytes: &'a [u8]) -> Decoder<'a> {
        let mut d = Decoder { code: 0, range: u32::MAX, bytes: bytes.iter() };
        for _ in 0..5 {
            d.next();
        }
        d
    }

    fn next(&mut self) {
        self.code = self.code << 8 | self.bytes.next().copied().unwrap_or(0) as u32;
    }
}

impl Coder for Decoder<'_> {
    fn bit(&mut self, _: bool, share: u32) -> bool {
        let share = (self.range >> 16) * share;
        let bit = self.code < share;
        if bit {
            self.range = share;
        } else {
            self.code -= share;
            self.range -= share;
        }
        while self.range < 1 << 24 {
            self.range <<= 8;
            self.next();
        }
        bit
    }
}

const MOODS: usize = 6;

type Tree = [Chance; 256];

/// Most steps are small, so the leading bits start out as likely zeros.
const fn young() -> Tree {
    let mut tree = [Chance::EVEN; 256];
    let mut node = 1;
    while node < 64 {
        tree[node] = Chance { one: 4000, seen: 2 };
        node *= 2;
    }
    tree
}

/// What has been learned about each column, and the row before.
struct Model {
    /// A file from before version 7, whose steps are written bit by bit (see `symbol` and `short`).
    old: bool,
    there: [Chance; 2],
    was_there: bool,
    /// The columns that the file holds; the rest stay empty.
    parts: Vec<Part>,
    before: Row,
}

struct Part {
    column: usize,
    beside: Option<usize>,
    mood: usize,
    broad: Tree,
    fine: [Tree; MOODS],
}

impl Model {
    fn new(columns: impl Iterator<Item = usize>) -> Model {
        Model::by(columns, &BESIDE, false)
    }

    /// The model of a file from before version 7, whose first `columns` are all packed.
    fn before(columns: usize) -> Model {
        Model::by(0..columns, &BESIDE_BEFORE, true)
    }

    fn by(columns: impl Iterator<Item = usize>, beside: &[Option<usize>; COLUMNS], old: bool) -> Model {
        let broad = if old { young() } else { [Chance::EVEN; 256] };
        let part = |column| Part { column, beside: beside[column], mood: 0, broad, fine: [[Chance::EVEN; 256]; MOODS] };
        Model { old, there: [Chance::EVEN; 2], was_there: false, parts: columns.map(part).collect(), before: EMPTY }
    }

    fn row(&mut self, mut row: Row, there: bool, coder: &mut impl Coder) -> Option<Row> {
        let chance = &mut self.there[self.was_there as usize];
        let there = coder.bit(there, (chance.one as u32).clamp(48, 65_536 - 48));
        chance.learn(there);
        self.was_there = there;
        if !there {
            return None;
        }
        for part in &mut self.parts {
            let guess = part.beside.map_or(self.before[part.column], |b| row[b]);
            let step = fold(row[part.column].wrapping_sub(guess));
            let (broad, fine) = (&mut part.broad, &mut part.fine[part.mood]);
            let step = if self.old { symbol(step, broad, fine, coder) } else { short(step, broad, fine, coder) };
            row[part.column] = guess.wrapping_add(unfold(step));
            // How far the last steps went says how far the next one may go.
            part.mood = (part.mood + size(step) + 1) / 2;
        }
        self.before = row;
        Some(row)
    }
}

/// 0, -1, 1, -2, 2 and so on become 0, 1, 2, 3, 4.
fn fold(step: u8) -> u8 {
    (step << 1) ^ ((step as i8 >> 7) as u8)
}

fn unfold(folded: u8) -> u8 {
    (folded >> 1) ^ (folded & 1).wrapping_neg()
}

fn size(step: u8) -> usize {
    ((8 - step.leading_zeros()) as usize).min(MOODS - 1)
}

fn symbol(value: u8, broad: &mut Tree, fine: &mut Tree, coder: &mut impl Coder) -> u8 {
    let mut node = 1usize;
    for i in (0..8).rev() {
        let bit = guess(value >> i & 1 == 1, &mut broad[node], &mut fine[node], coder);
        node = node * 2 + bit as usize;
    }
    node as u8
}

/// The same since version 7: first how many bits the step has, counted up from none, and then those under its highest.
/// Most steps are none or small, so most take one bit or two in place of eight, which is most of the time a day needs.
fn short(value: u8, broad: &mut Tree, fine: &mut Tree, coder: &mut impl Coder) -> u8 {
    const SIZES: usize = 128;
    let long = 8 - value.leading_zeros() as usize;
    let mut bits = 0;
    while bits < 8 && guess(long > bits, &mut broad[SIZES + bits], &mut fine[SIZES + bits], coder) {
        bits += 1;
    }
    if bits == 0 {
        return 0;
    }
    let mut node = 1usize;
    for i in (0..bits - 1).rev() {
        let bit = guess(value >> i & 1 == 1, &mut broad[node], &mut fine[node], coder);
        node = node * 2 + bit as usize;
    }
    node as u8
}

/// Percent in halves, so a whole hundred is 200.
pub fn from_percent(v: f64) -> u8 {
    (v.clamp(0.0, 100.0) * 2.0).round() as u8
}

pub fn to_percent(v: u8) -> f64 {
    v as f64 / 2.0
}

/// Whole percent, kept on the same scale of halves.
pub fn from_whole_percent(v: f64) -> u8 {
    v.clamp(0.0, 100.0).round() as u8 * 2
}

pub fn from_celsius(v: f64) -> u8 {
    v.clamp(0.0, 200.0).round() as u8
}

/// Nine steps to every doubling, so that a figure is right to about 4% from a trickle to 8 GB a second.
pub fn from_rate(bytes_per_second: f64) -> u8 {
    ((1.0 + bytes_per_second.max(0.0) / 64.0).log2() * 9.0).round().min(254.0) as u8
}

pub fn to_rate(v: u8) -> f64 {
    static RATES: LazyLock<[f64; 256]> = LazyLock::new(|| std::array::from_fn(|v| ((v as f64 / 9.0).exp2() - 1.0) * 64.0));
    RATES[v as usize]
}

/// Sixteen steps to every doubling: right to about 2.2% from one process to more than 400,000.
pub fn from_count(count: f64) -> u8 {
    ((1.0 + count.max(0.0) / 8.0).log2() * 16.0).round().min(254.0) as u8
}

pub fn to_count(v: u8) -> f64 {
    static COUNTS: LazyLock<[f64; 256]> = LazyLock::new(|| std::array::from_fn(|v| ((v as f64 / 16.0).exp2() - 1.0) * 8.0));
    COUNTS[v as usize]
}

/// Twenty-one steps to every doubling: right to 1.7% from 10 W up to more than 4,000 W, and to a tenth of a watt near 1 W.
pub fn from_watts(watts: f64) -> u8 {
    ((1.0 + watts.max(0.0)).log2() * 21.0).round().min(254.0) as u8
}

pub fn to_watts(v: u8) -> f64 {
    static WATTS: LazyLock<[f64; 256]> = LazyLock::new(|| std::array::from_fn(|v| (v as f64 / 21.0).exp2() - 1.0));
    WATTS[v as usize]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The log window finds each of two computers that share a name, by the name and its place's number;
    /// a computer moved to another place on a later day keeps its plain name.
    #[test]
    fn two_computers_with_one_name_are_each_shown() {
        let mut day = Day::new(20_000);
        let mut row = EMPTY;
        (row[other_column(0, O_CPU)], row[other_column(1, O_CPU)]) = (20, 180);
        day.rows[5] = Some(row);
        for k in 0..2 {
            day.notes.push(Note { row: 0, about: About::Other(k), text: "raspberrypi".into() });
        }
        assert_eq!(shown_names(&day), ["raspberrypi (1)", "raspberrypi (2)"]);
        assert_eq!(other_view(day.clone(), "raspberrypi (1)").rows[5].unwrap()[CPU], 20);
        assert_eq!(other_view(day.clone(), "raspberrypi (2)").rows[5].unwrap()[CPU], 180);
        let mut moved = Day::new(20_001);
        let mut row = EMPTY;
        row[other_column(1, O_CPU)] = 50;
        moved.rows[5] = Some(row);
        moved.notes.push(Note { row: 0, about: About::Other(0), text: "nas".into() });
        moved.notes.push(Note { row: 0, about: About::Other(1), text: "nas".into() });
        assert_eq!(shown_names(&moved), ["nas"]);
        assert_eq!(other_view(moved, "nas").rows[5].unwrap()[CPU], 50);
    }

    /// Two computers that share a name keep their numbers all day, also in the rows where one of them is
    /// silent, so neither's rows go under the plain name.
    #[test]
    fn two_computers_with_one_name_keep_their_numbers_while_one_is_silent() {
        let mut day = Day::new(20_000);
        for i in 0..200 {
            let mut row = EMPTY;
            row[other_column(0, O_CPU)] = 20;
            if i < 100 {
                row[other_column(1, O_CPU)] = 180;
            }
            day.rows[i] = Some(row);
        }
        for k in 0..2 {
            day.notes.push(Note { row: 0, about: About::Other(k), text: "raspberrypi".into() });
        }
        assert_eq!(shown_names(&day), ["raspberrypi (1)", "raspberrypi (2)"]);
        let views = views_of(&day, &[Some("raspberrypi (1)".into()), Some("raspberrypi (2)".into()), Some("raspberrypi".into())]);
        let count = |v: &Vec<Option<Own>>| v.iter().filter(|r| r.is_some()).count();
        assert_eq!((count(&views[0].0), count(&views[1].0), count(&views[2].0)), (200, 100, 0));
    }

    /// The log window's list holds every name a log ever had, so more than seventeen can be ticked; each
    /// still gets its rows.
    #[test]
    fn more_than_seventeen_ticked_each_get_their_rows() {
        let mut day = Day::new(20_000);
        let mut row = EMPTY;
        row[other_column(0, O_CPU)] = 20;
        day.rows[3] = Some(row);
        day.notes.push(Note { row: 0, about: About::Other(0), text: "nas".into() });
        let mut who: Vec<Option<String>> = (0..17).map(|i| Some(format!("old{i}"))).collect();
        who.push(Some("nas".into()));
        let views = views_of(&day, &who);
        assert_eq!(views.len(), 18);
        assert!(views[17].0[3].is_some());
    }

    /// A row's figures in the order that files before version 7 had.
    fn as_before(row: &Row) -> [u8; SIXTH_COLUMNS] {
        std::array::from_fn(|c| if c < OWN_BEFORE { row[c] } else { row[c - OWN_BEFORE + OWN_COLUMNS] })
    }

    struct Dice(u64);

    impl Dice {
        fn roll(&mut self, sides: u64) -> u64 {
            self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            (self.0 >> 33) % sides
        }
    }

    fn some_day(dice: &mut Dice, calm: bool) -> Day {
        let mut day = Day::new(20_805);
        let mut row = EMPTY;
        for i in 0..ROWS {
            if dice.roll(50) == 0 {
                continue;
            }
            for v in &mut row {
                *v = if calm { v.wrapping_add(dice.roll(3) as u8) } else { dice.roll(256) as u8 };
            }
            day.rows[i] = Some(row);
        }
        day.notes = vec![
            Note { row: 0, about: About::Cpu, text: "A processor".into() },
            Note { row: 8639, about: About::Net, text: "Wi-Fi · Zu Hause 家".into() },
        ];
        day
    }

    #[test]
    fn a_packed_day_comes_back_the_same() {
        let mut dice = Dice(7);
        for calm in [true, false, true, false] {
            let day = some_day(&mut dice, calm);
            let file = day.pack();
            assert_eq!(Day::read(&file).unwrap(), (day, file.len()));
        }
        let empty = Day::new(-5);
        assert_eq!(Day::read(&empty.pack()).unwrap().0, empty);
        assert!(empty.pack().len() < 150, "{}", empty.pack().len());
    }

    #[test]
    fn a_day_being_written_can_be_cut_off_anywhere() {
        let day = some_day(&mut Dice(3), true);
        let mut file = Day::begin(day.day);
        let mut ends = vec![file.len()];
        for (i, row) in day.rows.iter().enumerate().take(20) {
            if let Some(row) = row {
                file.extend(Day::row_entry(i as u16, row));
                ends.push(file.len());
            }
        }
        file.extend(Day::note_entry(&day.notes[1]));
        ends.push(file.len());
        for cut in HEADER..=file.len() {
            let (read, sound) = Day::read(&file[..cut]).unwrap();
            assert_eq!(sound, *ends.iter().rfind(|e| **e <= cut).unwrap());
            assert_eq!(read.rows.iter().flatten().count() + read.notes.len(), ends.iter().position(|e| *e == sound).unwrap());
        }
        // A disk may leave zeros at the end after a power cut.
        file.extend([0; 40]);
        assert_eq!(Day::read(&file).unwrap().1, *ends.last().unwrap());
    }

    #[test]
    fn damage_is_noticed_and_never_breaks_the_reader() {
        let file = some_day(&mut Dice(9), true).pack();
        let mut dice = Dice(11);
        for _ in 0..300 {
            let mut bad = file.clone();
            let at = dice.roll(bad.len() as u64) as usize;
            bad[at] ^= 1 + dice.roll(255) as u8;
            if at >= HEADER {
                assert_eq!(Day::read(&bad), None);
            } else {
                let _ = Day::read(&bad);
            }
            bad.truncate(dice.roll(file.len() as u64) as usize);
            let _ = Day::read(&bad);
        }
        for length in 0..200 {
            let mut noise: Vec<u8> = (0..length).map(|_| dice.roll(256) as u8).collect();
            let _ = Day::read(&noise);
            noise.splice(0..0, Day::begin(1));
            let _ = Day::read(&noise);
            noise[5] = PACKED;
            let sum = checksum(noise.get(14..).unwrap_or(&[])).to_le_bytes();
            if noise.len() >= 14 {
                noise[10..14].copy_from_slice(&sum);
            }
            let _ = Day::read(&noise);
        }
    }

    #[test]
    fn two_files_of_one_day_are_joined() {
        let note = |text: &str| Note { row: 4, about: About::Net, text: text.into() };
        let (mut a, mut b) = (Day::new(1), Day::new(1));
        a.rows[1] = Some([1; COLUMNS]);
        a.notes.push(note("one"));
        b.rows[2] = Some([2; COLUMNS]);
        b.notes.extend([note("one"), note("two")]);
        a.add(b);
        assert_eq!((a.rows[1], a.rows[2], a.notes.len()), (Some([1; COLUMNS]), Some([2; COLUMNS]), 2));
    }

    #[test]
    fn rates_are_right_to_a_few_percent() {
        assert_eq!(to_rate(from_rate(0.0)), 0.0);
        for v in [1e3, 4.2e4, 1e6, 3.3e7, 1e9] {
            assert!((to_rate(from_rate(v)) / v - 1.0).abs() < 0.06, "{v}");
        }
        assert!(from_rate(1e15) < NONE);
        for v in 0..=200 {
            assert_eq!(from_percent(to_percent(v)), v);
        }
        for v in 0..=255u8 {
            assert_eq!(unfold(fold(v)), v);
        }
    }

    /// COLLECT names a file with a line of readings for every second.
    /// The first version's files, written before the count of processes, still read: as a
    /// list and packed, with no count.
    #[test]
    fn first_version_files_still_read() {
        let old: Vec<u8> = (0..FIRST_COLUMNS as u8).collect();
        let mut list = MAGIC.to_vec();
        list.extend([1, LIST]);
        list.extend(20_000i32.to_le_bytes());
        list.push(ROW);
        list.extend(5u16.to_le_bytes());
        list.extend(&old);
        let (day, sound) = Day::read(&list).unwrap();
        assert_eq!(sound, list.len());
        let row = day.rows[5].unwrap();
        assert_eq!((&row[..FIRST_COLUMNS], row[PROCESSES]), (&old[..], NONE));
        assert!(Day::is_older(&list));
        // Written out again in this version's form, it reads the same and is no longer older.
        let again = day.list();
        assert!(!Day::is_older(&again));
        assert_eq!(Day::read(&again).unwrap().0, day);

        let mut coder = Encoder::new();
        let mut model = Model::before(FIRST_COLUMNS);
        for i in 0..ROWS {
            let mut row = EMPTY;
            row[..FIRST_COLUMNS].copy_from_slice(&old);
            model.row(row, i == 7, &mut coder);
        }
        let mut body = 0u16.to_le_bytes().to_vec();
        body.extend(coder.finish());
        let mut packed = MAGIC.to_vec();
        packed.extend([1, PACKED]);
        packed.extend(20_000i32.to_le_bytes());
        packed.extend(checksum(&body).to_le_bytes());
        packed.extend(body);
        let day = Day::read(&packed).unwrap().0;
        assert_eq!(day.rows.iter().flatten().count(), 1);
        assert_eq!(day.rows[7].unwrap()[PROCESSES], NONE);
        assert_eq!(&day.rows[7].unwrap()[..FIRST_COLUMNS], &old[..]);
    }

    /// A second-version file, from before the other computer's columns, reads with those columns empty, and is
    /// written out again in this version's form before more is added.
    #[test]
    fn second_version_files_still_read() {
        let old: Vec<u8> = (0..SECOND_COLUMNS as u8).collect();
        let mut list = MAGIC.to_vec();
        list.extend([2, LIST]);
        list.extend(20_000i32.to_le_bytes());
        list.push(ROW);
        list.extend(5u16.to_le_bytes());
        list.extend(&old);
        let (day, sound) = Day::read(&list).unwrap();
        assert_eq!(sound, list.len());
        let row = day.rows[5].unwrap();
        assert_eq!(&row[..SECOND_COLUMNS], &old[..]);
        assert!(row[OWN_COLUMNS..].iter().all(|v| *v == NONE));
        assert!(Day::is_older(&list));
        let again = day.list();
        assert!(!Day::is_older(&again));
        assert_eq!(Day::read(&again).unwrap().0, day);
    }

    /// A version-3 file, as the 0.3.0 test build wrote it with one other computer in 22 columns, reads with that
    /// computer as the first of four, listed and packed, and is written out again in this version's form.
    #[test]
    fn third_version_files_read_as_the_first_other_computer() {
        let old: Vec<u8> = (0..THIRD_COLUMNS as u8).map(|v| v + 1).collect();
        let mut list = MAGIC.to_vec();
        list.extend([3, LIST]);
        list.extend(20_000i32.to_le_bytes());
        list.extend(Day::note_entry(&Note { row: 5, about: About::Other(0), text: "nas".into() }));
        list.push(ROW);
        list.extend(5u16.to_le_bytes());
        list.extend(&old);
        let (day, sound) = Day::read(&list).unwrap();
        assert_eq!(sound, list.len());
        let row = day.rows[5].unwrap();
        assert_eq!((&as_before(&row)[..THIRD_COLUMNS], row[WATTS]), (&old[..], NONE));
        assert_eq!((row[other_column(0, O_CPU)], row[other_column(0, O_UP)], row[other_column(0, O_GPU_MOST)]), (15, 22, NONE));
        assert!(row[other_column(1, 0)..].iter().all(|v| *v == NONE));
        assert_eq!(day.notes[0].about, About::Other(0));
        assert!(Day::is_older(&list));
        let again = day.list();
        assert!(!Day::is_older(&again) && again[4] == VERSION);
        assert_eq!(Day::read(&again).unwrap().0, day);

        // Packed by version 3's model: the same 22 columns, with version 3's guesses for them.
        let mut coder = Encoder::new();
        let mut model = Model::before(THIRD_COLUMNS);
        for i in 0..ROWS {
            let mut row = EMPTY;
            row[..THIRD_COLUMNS].copy_from_slice(&old);
            model.row(row, i == 7 || i == 8, &mut coder);
        }
        let mut body = 0u16.to_le_bytes().to_vec();
        body.extend(coder.finish());
        let mut packed = MAGIC.to_vec();
        packed.extend([3, PACKED]);
        packed.extend(20_000i32.to_le_bytes());
        packed.extend(checksum(&body).to_le_bytes());
        packed.extend(body);
        let day = Day::read(&packed).unwrap().0;
        assert_eq!(day.rows.iter().flatten().count(), 2);
        assert_eq!(&as_before(&day.rows[8].unwrap())[..THIRD_COLUMNS], &old[..]);
        assert!(as_before(&day.rows[8].unwrap())[THIRD_COLUMNS..].iter().all(|v| *v == NONE));
    }

    /// A version-4 file, as 0.3.0's test builds wrote it with four other computers in 50 columns, reads with them as
    /// the first four of sixteen, listed and packed, and is written out again in this version's form.
    #[test]
    fn fourth_version_files_read_as_the_first_four_computers() {
        let old: Vec<u8> = (0..FOURTH_COLUMNS as u8).map(|v| v + 2).collect();
        let mut listed = MAGIC.to_vec();
        listed.extend([4, LIST]);
        listed.extend(20_000i32.to_le_bytes());
        listed.push(ROW);
        listed.extend(7u16.to_le_bytes());
        listed.extend(&old);
        listed.push(NOTE);
        push_note(&mut listed, &Note { row: 7, about: About::Other(3), text: "nas".into() });
        let (day, sound) = Day::read(&listed).unwrap();
        assert_eq!(sound, listed.len());
        assert!(Day::is_older(&listed));
        assert_eq!(&as_before(&day.rows[7].unwrap())[..FOURTH_COLUMNS], &old[..]);
        assert!(as_before(&day.rows[7].unwrap())[FOURTH_COLUMNS..].iter().all(|v| *v == NONE));
        assert_eq!(day.notes[0].about, About::Other(3));
        let again = day.list();
        assert!(!Day::is_older(&again));
        assert_eq!(Day::read(&again).unwrap().0, day);
        // Packed by version 4's model: the same 50 columns, with the same guesses for them.
        let mut coder = Encoder::new();
        let mut model = Model::before(FOURTH_COLUMNS);
        for i in 0..ROWS {
            let mut row = EMPTY;
            row[..FOURTH_COLUMNS].copy_from_slice(&old);
            model.row(row, i == 7 || i == 8, &mut coder);
        }
        let mut body = 0u16.to_le_bytes().to_vec();
        body.extend(coder.finish());
        let mut packed = MAGIC.to_vec();
        packed.extend([4, PACKED]);
        packed.extend(20_000i32.to_le_bytes());
        packed.extend(checksum(&body).to_le_bytes());
        packed.extend(body);
        let day = Day::read(&packed).unwrap().0;
        assert_eq!(day.rows.iter().flatten().count(), 2);
        assert_eq!(&as_before(&day.rows[8].unwrap())[..FOURTH_COLUMNS], &old[..]);
    }

    /// A version-5 file, as 0.3.0's test builds wrote it with sixteen other computers in 158 columns and no counts of
    /// their processes, reads with those counts empty, listed and packed, and is written out again in this version's
    /// form.
    #[test]
    fn fifth_version_files_read_without_the_counts() {
        let old: Vec<u8> = (0..FIFTH_COLUMNS).map(|v| (v % 250) as u8 + 1).collect();
        let mut listed = MAGIC.to_vec();
        listed.extend([5, LIST]);
        listed.extend(20_000i32.to_le_bytes());
        listed.push(ROW);
        listed.extend(7u16.to_le_bytes());
        listed.push(FIFTH_COLUMNS as u8);
        listed.extend(&old);
        let (day, sound) = Day::read(&listed).unwrap();
        assert_eq!(sound, listed.len());
        assert!(Day::is_older(&listed));
        assert_eq!(&as_before(&day.rows[7].unwrap())[..FIFTH_COLUMNS], &old[..]);
        assert!(as_before(&day.rows[7].unwrap())[FIFTH_COLUMNS..].iter().all(|v| *v == NONE));
        let again = day.list();
        assert!(!Day::is_older(&again));
        assert_eq!(Day::read(&again).unwrap().0, day);
        let mut coder = Encoder::new();
        let mut model = Model::before(FIFTH_COLUMNS);
        for i in 0..ROWS {
            let mut row = EMPTY;
            row[..FIFTH_COLUMNS].copy_from_slice(&old);
            model.row(row, i == 7 || i == 8, &mut coder);
        }
        let mut body = 0u16.to_le_bytes().to_vec();
        body.extend(coder.finish());
        let mut packed = MAGIC.to_vec();
        packed.extend([5, PACKED]);
        packed.extend(20_000i32.to_le_bytes());
        packed.extend(checksum(&body).to_le_bytes());
        packed.extend(body);
        let day = Day::read(&packed).unwrap().0;
        assert_eq!(day.rows.iter().flatten().count(), 2);
        assert_eq!(&as_before(&day.rows[8].unwrap())[..FIFTH_COLUMNS], &old[..]);
        assert!(as_before(&day.rows[8].unwrap())[FIFTH_COLUMNS..].iter().all(|v| *v == NONE));
    }

    /// A listed row is cut after its last figure, so this computer's row alone takes its own columns, not 191.
    #[test]
    fn a_listed_row_holds_only_what_it_says() {
        let mut row = EMPTY;
        row[CPU] = 40;
        assert_eq!(Day::row_entry(3, &row).len(), 1 + 2 + 1 + 1);
        row[other_column(15, O_GPU_MOST)] = 9;
        assert_eq!(Day::row_entry(3, &row).len(), 1 + 2 + 1 + COUNTS);
        row[other_column(15, O_PROCESSES)] = 9;
        assert_eq!(Day::row_entry(3, &row).len(), 1 + 2 + 1 + OTHER_WATTS);
        row[other_column(15, O_WATTS)] = 9;
        assert_eq!(Day::row_entry(3, &row).len(), 1 + 2 + 1 + COLUMNS);
        let mut own = EMPTY;
        own[WATTS] = 9;
        assert_eq!(Day::row_entry(3, &own).len(), 1 + 2 + 1 + OWN_COLUMNS);
        assert_eq!(Day::row_entry(3, &EMPTY).len(), 1 + 2 + 1);
        // A length beyond the row is damage, and the list ends there.
        let mut file = Day::begin(20_000);
        file.extend([ROW, 1, 0, COLUMNS as u8 + 1]);
        file.extend(vec![0; COLUMNS + 1]);
        assert_eq!(Day::read(&file).unwrap().1, HEADER);
    }

    /// Sixteen other computers, each with its name, come back whole, listed and packed; each is seen alone in this
    /// computer's columns, with no row where it said nothing.
    #[test]
    fn sixteen_other_computers_pack_list_and_are_seen_alone() {
        let mut day = Day::new(20_000);
        let full: Row = core::array::from_fn(|i| ((i * 3) % 250) as u8);
        day.rows[9] = Some(full);
        for k in 0..OTHERS as u8 {
            day.notes.push(Note { row: 9, about: About::Other(k), text: format!("pc{k}") });
        }
        assert_eq!(Day::read(&day.list()).unwrap().0, day);
        assert_eq!(Day::read(&day.pack()).unwrap().0, day);
        let mut mine = EMPTY;
        mine[CPU] = 50;
        mine[other_column(2, O_RAM)] = 80;
        day.rows[10] = Some(mine);
        for k in 0..OTHERS {
            let seen = other_view(day.clone(), &format!("pc{k}"));
            let row = seen.rows[9].unwrap();
            let theirs = |c| full[other_column(k, c)];
            assert_eq!(
                (row[CPU], row[CPU_MOST], row[CPU_HEAT], row[RAM], row[GPU], row[GPU_MOST], row[GPU_HEAT], row[DOWN], row[UP]),
                (theirs(O_CPU), theirs(O_CPU_MOST), theirs(O_CPU_HEAT), theirs(O_RAM), theirs(O_GPU), theirs(O_GPU_MOST), theirs(O_GPU_HEAT), theirs(O_DOWN), theirs(O_UP))
            );
            assert_eq!((row[PROCESSES], row[GPU_MEMORY], row[TOP]), (theirs(O_PROCESSES), NONE, NONE));
            assert_eq!(row[WATTS], theirs(O_WATTS));
            assert!(row[OWN_COLUMNS..].iter().all(|v| *v == NONE));
            assert_eq!(seen.rows[10].is_some(), k == 2);
            let name = format!("pc{k}");
            assert_eq!(seen.notes.iter().filter(|n| n.text == name).count(), 4);
            assert!(seen.notes.iter().all(|n| n.text == name && !matches!(n.about, About::Other(_))));
        }
        assert_eq!(other_of(PROCESSES), Some(O_PROCESSES));
        // A computer is found by its name, in whichever place it was shown: pc1 moves to the fourth place at row 10,
        // and the second place shows another computer from then on.
        day.notes.push(Note { row: 10, about: About::Other(3), text: "pc1".into() });
        day.notes.push(Note { row: 10, about: About::Other(1), text: "new".into() });
        let mut moved = EMPTY;
        moved[other_column(3, O_CPU)] = 77;
        moved[other_column(1, O_CPU)] = 11;
        day.rows[11] = Some(moved);
        let seen = other_view(day.clone(), "pc1");
        assert_eq!((seen.rows[9].unwrap()[CPU], seen.rows[11].unwrap()[CPU]), (full[other_column(1, O_CPU)], 77));
        assert_eq!(other_view(day.clone(), "new").rows[11].unwrap()[CPU], 11);
        assert!(other_view(day.clone(), "nobody").notes.is_empty());
        assert!(is_heat(other_column(3, O_GPU_HEAT)) && !is_heat(other_column(3, O_GPU)));
        assert!(is_rate(other_column(1, O_UP)) && !is_rate(other_column(1, O_RAM)) && is_rate(TOP));
        assert_eq!(other_part(other_column(3, O_GPU_MOST)), Some((3, O_GPU_MOST)));
        assert_eq!(other_part(PROCESSES), None);
        // The counts of processes come after every other computer's other columns, one each.
        assert_eq!((other_column(0, O_PROCESSES), other_column(15, O_PROCESSES)), (COUNTS, OTHER_WATTS - 1));
        assert_eq!((other_column(0, O_WATTS), other_column(15, O_WATTS)), (OTHER_WATTS, COLUMNS - 1));
        assert_eq!((other_part(other_column(7, O_WATTS)), other_of(WATTS)), (Some((7, O_WATTS)), Some(O_WATTS)));
        assert_eq!(other_part(other_column(7, O_PROCESSES)), Some((7, O_PROCESSES)));
        assert_eq!(other_part(other_column(15, O_GPU_MOST)), Some((15, O_GPU_MOST)));
        assert!(!is_rate(other_column(7, O_PROCESSES)) && !is_heat(other_column(7, O_PROCESSES)));
        assert_eq!(OTHERS, 16);
        // The notes on how the watts were made follow those with the computers' names.
        assert_eq!(About::from_index(4 + OTHERS), Some(About::Power));
        assert_eq!(About::from_index(About::COUNT), None);
        assert!((0..About::COUNT).all(|i| About::from_index(i).unwrap().index() == i));
        assert_eq!(About::all().count(), About::COUNT);
    }

    #[test]
    fn process_counts_keep_their_size() {
        for count in [1.0, 40.0, 312.0, 1500.0, 9000.0, 40000.0, 400000.0] {
            let back = to_count(from_count(count));
            assert!((back - count).abs() <= count * 0.023 + 0.5, "{count} came back {back}");
        }
        assert!(from_count(1e9) < NONE);
    }

    #[test]
    #[ignore = "reads a file of collected readings; run with --ignored --nocapture"]
    fn live_size() {
        let text = std::fs::read_to_string(std::env::var("COLLECT").unwrap()).unwrap();
        let seconds: Vec<Vec<f64>> =
            text.lines().map(|l| l.split(',').filter_map(|v| v.parse().ok()).collect()).filter(|v: &Vec<f64>| v.len() == 7).collect();
        let mut day = Day::new(1);
        let mean = |part: &[Vec<f64>], c: usize| part.iter().map(|s| s[c]).sum::<f64>() / part.len() as f64;
        let most = |part: &[Vec<f64>], c: usize| part.iter().map(|s| s[c]).fold(0.0, f64::max);
        let mut plain = Vec::new();
        for (i, part) in seconds.chunks_exact(STEP as usize).enumerate() {
            let mut row = EMPTY;
            row[..SECOND_COLUMNS].copy_from_slice(&[
                from_whole_percent(mean(part, 0)), from_whole_percent(most(part, 0)), NONE, from_percent(mean(part, 1)),
                from_whole_percent(mean(part, 2)), from_whole_percent(most(part, 2)), from_percent(mean(part, 3)),
                from_celsius(mean(part, 4)), from_rate(mean(part, 5)), from_rate(most(part, 5)),
                from_rate(mean(part, 6)), from_rate(most(part, 6)), from_rate(4e7), from_count(300.0),
            ]);
            day.rows[i] = Some(row);
            plain.extend(row);
        }
        let rows = plain.len() / COLUMNS;
        let size = day.pack().len();
        println!("{rows} rows, {size} bytes packed, {:.2} a row, {:.1} KB a full day", size as f64 / rows as f64, size as f64 / rows as f64 * 8.64);
        std::fs::write(std::env::var("COLLECT").unwrap() + ".rows", plain).unwrap();
    }
}

/// The log file's version 7.
/// A made-up day of this computer and so many others, restless, with every figure there is. The slowest kind to read.
#[cfg(test)]
pub fn busy_day(listed: usize) -> Day {
    let mut seed = 5u64;
    let mut dice = || {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        (seed >> 40) as f64 / (1u64 << 24) as f64
    };
    let mut day = Day::new(0);
    let mut busy = [0.1; OTHERS + 1];
    for i in 0..ROWS {
        for b in &mut busy {
            if dice() < 0.004 {
                *b = dice().powi(2);
            }
        }
        let mut row = EMPTY;
        for k in 0..=listed {
            let load = busy[k] * 80.0 + dice() * 8.0;
            let (most, heat, net) = (load + dice() * 10.0, 45.0 + load * 0.4, (if busy[k] > 0.5 { 4e6 } else { 3e4 }) * (0.3 + dice()));
            let mut put = |own: usize, other: usize, v: u8| row[if k == 0 { own } else { other_column(k - 1, other) }] = v;
            put(CPU, O_CPU, from_whole_percent(load));
            put(CPU_MOST, O_CPU_MOST, from_whole_percent(most));
            put(CPU_HEAT, O_CPU_HEAT, from_celsius(heat));
            put(RAM, O_RAM, from_percent(45.0 + busy[k] * 10.0));
            put(GPU, O_GPU, from_whole_percent(load * 0.7));
            put(GPU_MOST, O_GPU_MOST, from_whole_percent(most * 0.8));
            put(GPU_HEAT, O_GPU_HEAT, from_celsius(heat - 8.0));
            put(DOWN, O_DOWN, from_rate(net));
            put(UP, O_UP, from_rate(net / 12.0));
            put(PROCESSES, O_PROCESSES, from_count(240.0 + busy[k] * 40.0 + (dice() * 6.0).floor()));
            put(WATTS, O_WATTS, from_watts(35.0 + load * 0.9 + dice() * 3.0));
        }
        day.rows[i] = Some(row);
    }
    day.notes.extend((0..listed as u8).map(|k| Note { row: 0, about: About::Other(k), text: format!("pc{k}") }));
    day.notes.push(Note { row: 0, about: About::Power, text: "chips".into() });
    day.notes.extend((0..listed as u8).map(|k| Note { row: 0, about: About::OtherPower(k), text: "chips".into() }));
    day
}

#[cfg(test)]
mod seventh {
    use super::*;

    /// A day of this computer and `others` others, as version 6 had them, on made-up readings.
    fn made(others: usize) -> Vec<Option<Row>> {
        let mut dice = 7u64;
        let mut roll = |sides: u64| {
            dice = dice.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            (dice >> 33) % sides
        };
        let mut now = EMPTY;
        let row = |_| {
            for c in (0..14).chain((0..others).flat_map(|k| (14 + k * 9..23 + k * 9).chain([158 + k]))) {
                let old = if now[c] == NONE { 60 } else { now[c] };
                now[c] = match roll(8) {
                    0..=3 => old,
                    4 => old.saturating_sub(1),
                    5 => (old + 1).min(250),
                    6 => old.saturating_sub(roll(12) as u8),
                    _ => old.saturating_add(roll(12) as u8).min(250),
                };
            }
            (roll(50) != 0).then_some(now)
        };
        (0..ROWS).map(row).collect()
    }

    /// A packed file as version 6 wrote it: all of its 174 columns, by its guesses.
    fn sixth(rows: &[Option<Row>]) -> Vec<u8> {
        let mut coder = Encoder::new();
        let mut model = Model::before(SIXTH_COLUMNS);
        for row in rows {
            model.row(row.unwrap_or(EMPTY), row.is_some(), &mut coder);
        }
        let mut body = 0u16.to_le_bytes().to_vec();
        body.extend(coder.finish());
        let mut packed = MAGIC.to_vec();
        packed.extend([6, PACKED]);
        packed.extend(20_805i32.to_le_bytes());
        packed.extend(checksum(&body).to_le_bytes());
        packed.extend(body);
        packed
    }

    /// The lengths and sums are those of the files that version 6's own program packed from the same rows, so the files
    /// read here are its files to the last byte. One bit coded otherwise would lose the rest of such a day.
    #[test]
    fn a_day_packed_by_version_6_reads_the_same() {
        for (others, length, sum) in [(0, 64_717, 0x2a24_6594u32), (3, 179_648, 0x434d_2a1b), (16, 676_130, 0x1b14_8762)] {
            let rows = made(others);
            let file = sixth(&rows);
            assert_eq!((file.len(), checksum(&file)), (length, sum), "{others} others");
            let (day, _) = Day::read(&file).unwrap();
            assert!(day.rows.iter().zip(&rows).all(|(new, old)| *new == old.as_ref().map(moved)));
            assert_eq!(places_in(&day), (0..others).collect::<Vec<_>>());
            assert!(Day::is_older(&file));
            let again = day.pack();
            assert_eq!((again[4], Day::read(&again).unwrap().0 == day), (7, true));
        }
    }

    #[test]
    fn a_list_of_version_6_reads_and_is_written_out_again() {
        let mut file = MAGIC.to_vec();
        file.extend([6, LIST]);
        file.extend(20_000i32.to_le_bytes());
        let old: Vec<u8> = (0..SIXTH_COLUMNS).map(|v| (v % 250) as u8 + 1).collect();
        file.push(ROW);
        file.extend(7u16.to_le_bytes());
        file.push(SIXTH_COLUMNS as u8);
        file.extend(&old);
        // A row of one computer is cut after its own columns.
        file.extend([ROW, 8, 0, OWN_BEFORE as u8]);
        file.extend(&old[..OWN_BEFORE]);
        let (day, sound) = Day::read(&file).unwrap();
        assert_eq!(sound, file.len());
        let row = day.rows[7].unwrap();
        assert_eq!((row[PROCESSES], row[WATTS]), (old[13], NONE));
        assert_eq!((row[other_column(0, O_CPU)], row[other_column(15, O_GPU_MOST)]), (old[14], old[157]));
        assert_eq!((row[other_column(0, O_PROCESSES)], row[other_column(15, O_PROCESSES)], row[other_column(0, O_WATTS)]), (old[158], old[173], NONE));
        assert!(day.rows[8].unwrap()[WATTS..].iter().all(|v| *v == NONE));
        let again = day.list();
        assert!(Day::is_older(&file) && !Day::is_older(&again));
        assert_eq!(Day::read(&again).unwrap().0, day);
    }

    /// Only the columns that hold something are packed: the others cost neither time nor room, whichever they are.
    #[test]
    fn a_packed_day_holds_only_the_columns_in_use() {
        let mut day = Day::new(20_000);
        for (i, row) in day.rows.iter_mut().enumerate() {
            let mut r = EMPTY;
            (r[CPU], r[WATTS], r[other_column(15, O_WATTS)]) = ((i % 90) as u8, (i % 7) as u8 + 120, 100);
            *row = Some(r);
        }
        // One figure in one row is enough for a column.
        day.rows[4000].as_mut().unwrap()[other_column(3, O_RAM)] = 0;
        let file = day.pack();
        let mask = &file[HEADER + 4 + 2..][..MASK];
        let used: Vec<usize> = (0..MASK * 8).filter(|c| mask[c / 8] >> (c % 8) & 1 == 1).collect();
        assert_eq!(used, [CPU, WATTS, other_column(3, O_RAM), other_column(15, O_WATTS)]);
        assert_eq!(Day::read(&file).unwrap().0, day);
        // A column that this version does not have is not one it can leave out unsaid.
        let mut later = file.clone();
        later[HEADER + 4 + 2 + MASK - 1] |= 0x80;
        let sum = checksum(&later[HEADER + 4..]).to_le_bytes();
        later[HEADER..HEADER + 4].copy_from_slice(&sum);
        assert_eq!(Day::read(&later), None);
    }

    #[test]
    fn the_factors_divide_exactly() {
        for seen in 0..=Chance::MEMORY as u64 {
            for way in 0..=u16::MAX as u64 {
                assert_eq!(way * 2 * LEARN[seen as usize] >> 32, way * 2 / (2 * seen + 3), "{way} by {seen}");
            }
        }
        // The sum of two chances weighed by what they have seen is never more than the greatest chance by all of it.
        for d in 1..=271u64 {
            // The first and the last of each run with one result: those between them have it too.
            for result in 0..u16::MAX as u64 {
                for n in [result * d, result * d + d - 1] {
                    assert_eq!(n * SHARE[d as usize] >> 40, result, "{n} by {d}");
                }
            }
        }
    }

    #[test]
    fn a_watt_and_a_thousand_both_read_well() {
        assert_eq!(to_watts(from_watts(0.0)), 0.0);
        for w in [1.0, 2.5, 6.0, 15.0, 62.0, 240.0, 1500.0, 4000.0] {
            let back = to_watts(from_watts(w));
            assert!((back - w).abs() <= 0.017 * (w + 1.0), "{w} W came back {back:.2}");
        }
        assert!(from_watts(1e9) < NONE && from_watts(-5.0) == 0);
    }

    /// How a computer's watts were made goes with the computer, whichever place it was in, and with no other.
    #[test]
    fn the_notes_on_the_watts_follow_the_computer() {
        let mut day = Day::new(20_000);
        let note = |row, about, text: &str| Note { row, about, text: text.into() };
        for i in 0..40 {
            let mut row = EMPTY;
            row[WATTS] = 90;
            // The computer moves from the first place to the third at row 20; another takes the first.
            row[other_column(if i < 20 { 0 } else { 2 }, O_WATTS)] = 100;
            if i >= 20 {
                row[other_column(0, O_WATTS)] = 50;
            }
            day.rows[i] = Some(row);
        }
        day.notes = vec![
            note(0, About::Power, "chips"),
            note(0, About::Other(0), "nas"),
            note(0, About::OtherPower(0), "whole"),
            note(10, About::OtherPower(0), "chips"),
            note(20, About::Other(0), "pi"),
            note(20, About::OtherPower(0), "load"),
            note(20, About::Other(2), "nas"),
            note(20, About::OtherPower(2), "whole"),
        ];
        let views = views_of(&day, &[None, Some("nas".into()), Some("pi".into())]);
        let power = |i: usize| -> Vec<(u16, &str)> { views[i].1.iter().filter(|n| n.about == About::Power).map(|n| (n.row, n.text.as_str())).collect() };
        assert_eq!(power(0), [(0, "chips")]);
        assert_eq!(power(1), [(0, "whole"), (10, "chips"), (20, "whole")]);
        assert_eq!(power(2), [(20, "load")]);
        assert!(views[0].1.iter().all(|n| !matches!(n.about, About::Other(_) | About::OtherPower(_))));
        assert_eq!((views[1].0[5].unwrap()[WATTS], views[1].0[25].unwrap()[WATTS], views[2].0[25].unwrap()[WATTS]), (100, 100, 50));
        assert_eq!(Day::read(&day.pack()).unwrap().0, day);
    }

    #[test]
    #[ignore = "measures; run with --release --ignored --nocapture"]
    fn live_speed() {
        // DAYS names packed files of version 6 to read in place of made-up ones, with semicolons between.
        let real = std::env::var("DAYS").unwrap_or_default();
        let real: Vec<Vec<u8>> = real.split(';').filter(|f| !f.is_empty()).map(|f| std::fs::read(f).unwrap()).collect();
        let files = if real.is_empty() { [0, 3, 16].map(|others| sixth(&made(others))).into() } else { real };
        for old in files {
            let day = Day::read(&old).unwrap().0;
            let new = day.pack();
            let time = |file: &[u8]| {
                let mut best = f64::MAX;
                for _ in 0..9 {
                    let at = std::time::Instant::now();
                    assert!(Day::read(file).is_some());
                    best = best.min(at.elapsed().as_secs_f64() * 1000.0);
                }
                best
            };
            let views = |who: &[Option<String>]| {
                let at = std::time::Instant::now();
                std::hint::black_box((shown_names(&day), views_of(&day, who)));
                at.elapsed().as_secs_f64() * 1000.0
            };
            println!("{} others: version {} {} bytes, {:.1} ms; version 7 {} bytes, {:.1} ms; views {:.1} ms, of two {:.1} ms",
                places_in(&day).len(), old[4], old.len(), time(&old), new.len(), time(&new), views(&[None]), views(&[None, Some(String::new())]));
        }
    }
}

#[cfg(test)]
mod scale {
    use super::*;

    /// The count's scale reaches 40,000 processes and well beyond.
    #[test]
    fn process_count_tops_out() {
        let top = to_count(254);
        println!("the highest count the log can hold: {top:.0}");
        for count in [12_000.0, 20_000.0, 40_000.0] {
            let back = to_count(from_count(count));
            println!("{count} processes are logged as {back:.0}");
        }
        let back = to_count(from_count(40_000.0));
        assert!((back - 40_000.0).abs() <= 40_000.0 * 0.05, "40000 processes are logged as {back:.0}");
    }
}
