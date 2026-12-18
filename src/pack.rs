//! The log format. A day is a table: one row for every ten seconds, one byte in every column.
//!
//! A day that is still being written is a plain list, so that a power cut costs no more than the last entry.
//! A finished day is packed: each value is written as its difference from the one before it, and an arithmetic
//! coder that learns as it goes spends few bits on what it has come to expect.

pub const STEP: i64 = 10;
pub const ROWS: usize = (crate::dates::DAY_SECONDS / STEP) as usize;
pub const COLUMNS: usize = 14;
/// The columns in a file of the first version, which had no count of processes.
const FIRST_COLUMNS: usize = 13;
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

/// The column whose value in the same row says most about this one: the average, for a highest value.
const BESIDE: [Option<usize>; COLUMNS] = [
    None, Some(CPU), None, None, None, Some(GPU), None, None, None, Some(DOWN), None, Some(UP), None, None,
];

pub type Row = [u8; COLUMNS];
pub const EMPTY: Row = [NONE; COLUMNS];

const MAGIC: &[u8; 4] = b"HUDL";
/// Version 2 added the count of processes. Version 1 files are still read.
const VERSION: u8 = 2;
const LIST: u8 = 0;
const PACKED: u8 = 1;
const HEADER: usize = 10;
const ROW: u8 = 1;
const NOTE: u8 = 2;
const MOST_NOTES: usize = 20_000;

/// Something that stays the same for a long time, written down only when it changes.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum About {
    Cpu,
    Gpu,
    Ram,
    Net,
}

impl About {
    pub const ALL: [About; 4] = [About::Cpu, About::Gpu, About::Ram, About::Net];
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
        let mut entry = vec![ROW];
        entry.extend(row.to_le_bytes());
        entry.extend(values);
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
            VERSION => COLUMNS,
            _ => return None,
        };
        if &header[..4] != MAGIC {
            return None;
        }
        let mut day = Day::new(i32::from_le_bytes(header[6..10].try_into().ok()?) as i64);
        let mut rest = Reader { bytes: &file[HEADER..] };
        match header[5] {
            LIST => {
                let mut sound = HEADER;
                while day.read_entry(&mut rest, columns).is_some() {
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

    fn read_entry(&mut self, from: &mut Reader, columns: usize) -> Option<()> {
        match from.take(1)?[0] {
            ROW => {
                let row = from.number()? as usize;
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
    into.extend([note.about as u8, length as u8]);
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
        let about = *About::ALL.get(self.take(1)?[0] as usize)?;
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
            let row: Row = [
                from_whole_percent(mean(part, 0)), from_whole_percent(most(part, 0)), NONE, from_percent(mean(part, 1)),
                from_whole_percent(mean(part, 2)), from_whole_percent(most(part, 2)), from_percent(mean(part, 3)),
                from_celsius(mean(part, 4)), from_rate(mean(part, 5)), from_rate(most(part, 5)),
                from_rate(mean(part, 6)), from_rate(most(part, 6)), from_rate(4e7), from_count(300.0),
            ];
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
