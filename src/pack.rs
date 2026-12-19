//! The log format. A day is a table: one row for every ten seconds, one byte in every column.
//!
//! A day that is still being written is a plain list, so that a power cut costs no more than the last entry.
//! A finished day is packed: each value is written as its difference from the one before it, and an arithmetic
//! coder that learns as it goes spends few bits on what it has come to expect.

pub const STEP: i64 = 10;
pub const ROWS: usize = (crate::dates::DAY_SECONDS / STEP) as usize;
/// The number of other computers whose figures a row can hold (see remote.rs). Sixteen since version 5.
pub const OTHERS: usize = 16;
/// Each other computer's columns. Its GPU's highest second came in version 4 and goes last, so that a version-3 row,
/// which held one other computer without it, is the first 22 columns of this version's row.
pub const PER_OTHER: usize = 9;
/// Since version 6 each other computer's count of processes, one column each, after all their other columns, so that
/// a version-5 row is the first 158 columns of this version's.
pub const COLUMNS: usize = COUNTS + OTHERS;
/// Where the other computers' counts of processes begin.
const COUNTS: usize = OWN_COLUMNS + OTHERS * PER_OTHER;
/// This computer's columns.
pub const OWN_COLUMNS: usize = 14;
/// The columns in a file of the first version, which had no count of processes.
const FIRST_COLUMNS: usize = 13;
/// The columns in a file of the second version, which had no other computer.
const SECOND_COLUMNS: usize = 14;
/// The columns in a file of the third version, which had one other computer.
const THIRD_COLUMNS: usize = 22;
/// The columns in a file of the fourth version, which had four other computers.
const FOURTH_COLUMNS: usize = OWN_COLUMNS + 4 * PER_OTHER;
/// The columns in a file of the fifth version, which had sixteen other computers and no count of their processes.
const FIFTH_COLUMNS: usize = COUNTS;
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

/// Other computer `k`'s column `c` (one of the O_ figures).
pub const fn other_column(k: usize, c: usize) -> usize {
    if c == O_PROCESSES {
        COUNTS + k
    } else {
        OWN_COLUMNS + k * PER_OTHER + c
    }
}

/// Which other computer a column belongs to, and which of its figures it holds.
pub fn other_part(column: usize) -> Option<(usize, usize)> {
    match column {
        c if (COUNTS..COLUMNS).contains(&c) => Some((c - COUNTS, O_PROCESSES)),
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

/// The names under which two places reported in the same row somewhere in the day: two computers left with one name,
/// or one computer listed at two addresses. A computer moved to another place never reports from both at once.
#[cfg_attr(unix, allow(dead_code))]
pub fn doubled<'a>(day: &Day, names: &[[Option<&'a str>; OTHERS]]) -> Vec<&'a str> {
    let mut found: Vec<&'a str> = Vec::new();
    for (row, names) in day.rows.iter().zip(names) {
        let Some(row) = row else { continue };
        let there: Vec<&str> = (0..OTHERS).filter(|k| other_row(row, *k).is_some()).map(|k| names[k].unwrap_or("")).collect();
        for (i, name) in there.iter().enumerate() {
            if there[i + 1..].contains(name) && !found.contains(name) {
                found.push(name);
            }
        }
    }
    found
}

/// The name a place's computer is known by in a row: its own name, or, for a name two places reported under at once
/// that day (see doubled), its name and its place's number, such as "raspberrypi (2)", in every row of the day, so the
/// two are never merged, also while one is silent (review033 F1, review034 F2). A computer moved to another place keeps
/// one name. None when the place holds nothing in the row.
#[cfg_attr(unix, allow(dead_code))]
pub fn shown_name(row: &Row, names: &[Option<&str>; OTHERS], k: usize, doubled: &[&str]) -> Option<String> {
    other_row(row, k)?;
    let name = names[k].unwrap_or("");
    Some(if doubled.contains(&name) { format!("{name} ({})", k + 1).trim_start().to_string() } else { name.to_string() })
}

/// Every name the other computers are known by in a day (see shown_name), in the order first seen. An unnamed computer
/// is the empty name.
#[cfg_attr(unix, allow(dead_code))]
pub fn shown_names(day: &Day) -> Vec<String> {
    let names = other_names(day);
    let twice = doubled(day, &names);
    let mut found: Vec<String> = Vec::new();
    for (i, row) in day.rows.iter().enumerate() {
        let Some(row) = row else { continue };
        for k in 0..OTHERS {
            if let Some(name) = shown_name(row, &names[i], k, &twice).filter(|n| !found.contains(n)) {
                found.push(name);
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
    let names = other_names(day);
    let twice = doubled(day, &names);
    let mut views: Vec<Vec<Option<Own>>> = who.iter().map(|_| vec![None; day.rows.len()]).collect();
    let mut known: Option<([Option<&str>; OTHERS], u16, Vec<Option<usize>>)> = None;
    for (i, row) in day.rows.iter().enumerate() {
        let Some(row) = row else { continue };
        let there = (0..OTHERS).fold(0u16, |m, k| m | ((other_row(row, k).is_some() as u16) << k));
        let fresh = known.as_ref().is_none_or(|(n, t, _)| *n != names[i] || *t != there);
        if fresh {
            let shown = shown_all(row, &names[i], &twice);
            // Every computer ticked, however many: the list holds every name a log ever had (review034 F6).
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
        }
    }
    views
        .into_iter()
        .zip(who)
        .map(|(rows, w)| {
            let notes = match w {
                None => day.notes.iter().filter(|n| !matches!(n.about, About::Other(_))).cloned().collect(),
                Some(name) if rows.iter().any(Option::is_some) => {
                    [About::Cpu, About::Ram, About::Gpu, About::Net].map(|about| Note { row: 0, about, text: name.clone() }).into()
                }
                Some(_) => Vec::new(),
            };
            (rows, notes)
        })
        .collect()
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

/// The column whose value in the same row says most about this one: the average, for a highest value. The first 22
/// are as version 3 had them, so its packed days read alike.
const BESIDE: [Option<usize>; COLUMNS] = {
    let mut beside = [None; COLUMNS];
    beside[CPU_MOST] = Some(CPU);
    beside[GPU_MOST] = Some(GPU);
    beside[DOWN_MOST] = Some(DOWN);
    beside[UP_MOST] = Some(UP);
    let mut k = 0;
    while k < OTHERS {
        beside[other_column(k, O_CPU_MOST)] = Some(other_column(k, O_CPU));
        beside[other_column(k, O_GPU_MOST)] = Some(other_column(k, O_GPU));
        k += 1;
    }
    beside
};

pub type Row = [u8; COLUMNS];
// A listed row gives its length in one byte.
const _: () = assert!(COLUMNS <= 255);
pub const EMPTY: Row = [NONE; COLUMNS];

const MAGIC: &[u8; 4] = b"HUDL";
/// Version 2 added the count of processes, version 3 one other computer's figures, version 4 up to four other
/// computers, version 5 up to sixteen, with each listed row cut after its last figure, so that a day being written
/// does not grow with the computers that are not there; version 6 the other computers' counts of processes. Older
/// files are still read.
const VERSION: u8 = 6;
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
}

impl About {
    /// How many there are, for the lists that keep one of each.
    pub const COUNT: usize = 4 + OTHERS;

    pub fn index(self) -> usize {
        match self {
            About::Cpu => 0,
            About::Gpu => 1,
            About::Ram => 2,
            About::Net => 3,
            About::Other(k) => 4 + k as usize,
        }
    }

    pub fn from_index(i: usize) -> Option<About> {
        Some(match i {
            0 => About::Cpu,
            1 => About::Gpu,
            2 => About::Ram,
            3 => About::Net,
            i if i < About::COUNT => About::Other((i - 4) as u8),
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
            VERSION => COLUMNS,
            _ => return None,
        };
        // Since version 5 a listed row says how many of its columns follow.
        let cut = header[4] >= 5;
        if &header[..4] != MAGIC {
            return None;
        }
        let mut day = Day::new(i32::from_le_bytes(header[6..10].try_into().ok()?) as i64);
        let mut rest = Reader { bytes: &file[HEADER..] };
        match header[5] {
            LIST => {
                let mut sound = HEADER;
                while day.read_entry(&mut rest, columns, cut).is_some() {
                    sound = file.len() - rest.bytes.len();
                }
                day.notes.sort_by_key(|n| n.row);
                Some((day, sound))
            }
            PACKED => {
                day.unpack(&mut rest, columns)?;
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

    fn read_entry(&mut self, from: &mut Reader, columns: usize, cut: bool) -> Option<()> {
        match from.take(1)?[0] {
            ROW => {
                let row = from.number()? as usize;
                let columns = if cut { from.take(1)?[0] as usize } else { columns };
                if columns > COLUMNS {
                    return None;
                }
                let mut values = EMPTY;
                values[..columns].copy_from_slice(from.take(columns)?);
                *self.rows.get_mut(row)? = Some(values);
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
        let mut coder = Encoder::new();
        let mut model = Model::new(COLUMNS);
        for row in &self.rows {
            model.row(row.unwrap_or(EMPTY), row.is_some(), &mut coder);
        }
        body.extend(coder.finish());
        let mut file = Day::header(self.day, PACKED);
        file.extend(checksum(&body).to_le_bytes());
        file.extend(body);
        file
    }

    fn unpack(&mut self, from: &mut Reader, columns: usize) -> Option<()> {
        let expected = u32::from_le_bytes(from.take(4)?.try_into().ok()?);
        if checksum(from.bytes) != expected {
            return None;
        }
        for _ in 0..from.number()? {
            self.notes.push(from.note()?);
        }
        let mut coder = Decoder::new(from.bytes);
        let mut model = Model::new(columns);
        for row in &mut self.rows {
            *row = model.row(EMPTY, false, &mut coder);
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

    fn learn(&mut self, bit: bool) {
        let target = if bit { u16::MAX as i32 } else { 0 };
        let step = (target - self.one as i32) * 2 / (2 * self.seen as i32 + 3);
        self.one = (self.one as i32 + step) as u16;
        self.seen = (self.seen + 1).min(Chance::MEMORY);
    }
}

/// Codes one bit by two chances at once. The one that has seen more counts for more, and `fine` counts extra.
fn guess(bit: bool, broad: &mut Chance, fine: &mut Chance, coder: &mut impl Coder) -> bool {
    let (a, b) = (broad.seen.min(30) as u64 + 1, fine.seen.min(60) as u64 * 4);
    let one = (broad.one as u64 * a + fine.one as u64 * b) / (a + b);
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
    /// How many columns the file has; the rest stay empty.
    columns: usize,
    there: [Chance; 2],
    was_there: bool,
    broad: Vec<Tree>,
    fine: Vec<Tree>,
    before: Row,
    mood: [usize; COLUMNS],
}

impl Model {
    fn new(columns: usize) -> Model {
        Model {
            columns,
            there: [Chance::EVEN; 2],
            was_there: false,
            broad: vec![young(); COLUMNS],
            fine: vec![[Chance::EVEN; 256]; COLUMNS * MOODS],
            before: EMPTY,
            mood: [0; COLUMNS],
        }
    }

    fn row(&mut self, mut row: Row, there: bool, coder: &mut impl Coder) -> Option<Row> {
        let chance = &mut self.there[self.was_there as usize];
        let there = coder.bit(there, (chance.one as u32).clamp(48, 65_536 - 48));
        chance.learn(there);
        self.was_there = there;
        if !there {
            return None;
        }
        for c in 0..self.columns {
            let guess = BESIDE[c].map_or(self.before[c], |b| row[b]);
            let step = fold(row[c].wrapping_sub(guess));
            let step = symbol(step, &mut self.broad[c], &mut self.fine[c * MOODS + self.mood[c]], coder);
            row[c] = guess.wrapping_add(unfold(step));
            // How far the last steps went says how far the next one may go.
            self.mood[c] = (self.mood[c] + size(step) + 1) / 2;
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
    ((v as f64 / 9.0).exp2() - 1.0) * 64.0
}
/// Sixteen steps to every doubling: right to about 2.2% from one process to more than 400,000.
/// Twenty-four steps to every doubling: right to about 1.5% from one process to more than ten thousand.
pub fn from_count(count: f64) -> u8 {
    ((1.0 + count.max(0.0) / 8.0).log2() * 16.0).round().min(254.0) as u8
}

pub fn to_count(v: u8) -> f64 {
    ((v as f64 / 16.0).exp2() - 1.0) * 8.0
}

#[cfg(test)]
mod tests {
    use super::*;

    /// review033 F1: the log window finds each of two computers that share a name, by the name and its place's number;
    /// a computer moved to another place on a later day keeps its plain name.
    #[test]
    fn f1_two_computers_with_one_name_are_each_shown() {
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

    /// review034 F2: two computers that share a name keep their numbers all day, also in the rows where one of them is
    /// silent, so neither's rows go under the plain name.
    #[test]
    fn f2_two_computers_with_one_name_keep_their_numbers_while_one_is_silent() {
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

    /// review034 F6: the log window's list holds every name a log ever had, so more than seventeen can be ticked; each
    /// still gets its rows.
    #[test]
    fn f6_more_than_seventeen_ticked_each_get_their_rows() {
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
        assert!(empty.pack().len() < 120, "{}", empty.pack().len());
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
        let mut model = Model::new(FIRST_COLUMNS);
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
        assert_eq!(&row[..THIRD_COLUMNS], &old[..]);
        assert_eq!((row[other_column(0, O_CPU)], row[other_column(0, O_UP)], row[other_column(0, O_GPU_MOST)]), (15, 22, NONE));
        assert!(row[other_column(1, 0)..].iter().all(|v| *v == NONE));
        assert_eq!(day.notes[0].about, About::Other(0));
        assert!(Day::is_older(&list));
        let again = day.list();
        assert!(!Day::is_older(&again) && again[4] == VERSION);
        assert_eq!(Day::read(&again).unwrap().0, day);

        // Packed by version 3's model: the same 22 columns, with version 3's guesses for them.
        let mut coder = Encoder::new();
        let mut model = Model::new(THIRD_COLUMNS);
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
        assert_eq!(&day.rows[8].unwrap()[..THIRD_COLUMNS], &old[..]);
        assert!(day.rows[8].unwrap()[THIRD_COLUMNS..].iter().all(|v| *v == NONE));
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
        assert_eq!(&day.rows[7].unwrap()[..FOURTH_COLUMNS], &old[..]);
        assert!(day.rows[7].unwrap()[FOURTH_COLUMNS..].iter().all(|v| *v == NONE));
        assert_eq!(day.notes[0].about, About::Other(3));
        let again = day.list();
        assert!(!Day::is_older(&again));
        assert_eq!(Day::read(&again).unwrap().0, day);
        // Packed by version 4's model: the same 50 columns, with the same guesses for them.
        let mut coder = Encoder::new();
        let mut model = Model::new(FOURTH_COLUMNS);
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
        assert_eq!(&day.rows[8].unwrap()[..FOURTH_COLUMNS], &old[..]);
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
        assert_eq!(&day.rows[7].unwrap()[..FIFTH_COLUMNS], &old[..]);
        assert!(day.rows[7].unwrap()[FIFTH_COLUMNS..].iter().all(|v| *v == NONE));
        let again = day.list();
        assert!(!Day::is_older(&again));
        assert_eq!(Day::read(&again).unwrap().0, day);
        let mut coder = Encoder::new();
        let mut model = Model::new(FIFTH_COLUMNS);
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
        assert_eq!(&day.rows[8].unwrap()[..FIFTH_COLUMNS], &old[..]);
        assert!(day.rows[8].unwrap()[FIFTH_COLUMNS..].iter().all(|v| *v == NONE));
    }

    /// A listed row is cut after its last figure, so this computer's row alone takes its own columns, not 174.
    #[test]
    fn a_listed_row_holds_only_what_it_says() {
        let mut row = EMPTY;
        row[CPU] = 40;
        assert_eq!(Day::row_entry(3, &row).len(), 1 + 2 + 1 + 1);
        row[other_column(15, O_GPU_MOST)] = 9;
        assert_eq!(Day::row_entry(3, &row).len(), 1 + 2 + 1 + FIFTH_COLUMNS);
        row[other_column(15, O_PROCESSES)] = 9;
        assert_eq!(Day::row_entry(3, &row).len(), 1 + 2 + 1 + COLUMNS);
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
        assert_eq!((other_column(0, O_PROCESSES), other_column(15, O_PROCESSES)), (FIFTH_COLUMNS, COLUMNS - 1));
        assert_eq!(other_part(other_column(7, O_PROCESSES)), Some((7, O_PROCESSES)));
        assert_eq!(other_part(other_column(15, O_GPU_MOST)), Some((15, O_GPU_MOST)));
        assert!(!is_rate(other_column(7, O_PROCESSES)) && !is_heat(other_column(7, O_PROCESSES)));
        assert_eq!(OTHERS, 16);
        // A note about a seventeenth computer is not one this version knows.
        assert_eq!(About::from_index(4 + OTHERS), None);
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

#[cfg(test)]
mod scale {
    use super::*;

    /// The count's scale reaches 40,000 processes and well beyond.
    #[test]
    fn r3_process_count_tops_out() {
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
