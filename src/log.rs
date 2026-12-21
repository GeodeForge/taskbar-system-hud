//! Writes the log, packs each day once it is over, and ends the life of old ones.

#![cfg_attr(unix, allow(dead_code))]

use crate::choices::{self, Choices};
use crate::dates::{self, day_of, DAY_SECONDS};
use crate::detail;
use crate::pack::*;
use std::fs::{self, File, OpenOptions};
use std::io::{Seek, SeekFrom, Write};
#[cfg(windows)]
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::OnceLock;
use std::time::{Duration, Instant};
#[cfg(windows)]
use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
#[cfg(windows)]
use windows::Win32::UI::Shell::FOLDERID_LocalAppData;

const WRITING: &str = "hudnow";
const DONE: &str = "hudlog";
const PART: &str = "hudpart";
const UNREAD: &str = "unread";
const ARCHIVE: &str = "Archive";
const LARGEST: u64 = 8 << 20;
/// After sign-in the clock may still be wrong. Nothing is deleted until the system has had time to set it.
const SETTLE: Duration = Duration::from_secs(10 * 60);
/// The day on which every finished day was found to be past its time.
const ENDING: crate::Name = name!("LogEnding");
const TRY_AGAIN: i64 = 3600;
const LOOK_AT_NET: i64 = 30;
#[cfg(windows)]
const READERS_ONLY: u32 = 1 | 4;

/// What the meters read in one second.
#[derive(Clone, Copy, Default)]
pub struct Second {
    pub at: i64,
    pub cpu: Option<f64>,
    pub cpu_heat: Option<f64>,
    pub ram: Option<f64>,
    pub gpu: Option<f64>,
    pub gpu_memory: Option<f64>,
    pub gpu_heat: Option<f64>,
    pub net: Option<(f64, f64)>,
    pub top: Option<f64>,
    /// How many processes were running.
    pub processes: Option<f64>,
    /// The other computers' figures, while their meters are shown (see remote.rs), in the order of Settings.
    pub other: [Other; OTHERS],
}

/// What another computer reported in the same second.
#[derive(Clone, Copy, Default)]
pub struct Other {
    pub cpu: Option<f64>,
    pub cpu_heat: Option<f64>,
    pub ram: Option<f64>,
    pub gpu: Option<f64>,
    pub gpu_heat: Option<f64>,
    pub down: Option<f64>,
    pub up: Option<f64>,
    pub processes: Option<f64>,
}

pub enum Message {
    Second(Second),
    Gpu(Option<String>),
    /// Whether the Net meter is on, so that its connection belongs in the log.
    Net(bool),
    /// The name of other computer `k`, whose figures follow, or none when that place shows no computer.
    Other(usize, Option<String>),
    Choices,
}

static TELL: OnceLock<Sender<Message>> = OnceLock::new();

pub fn tell(message: Message) {
    if let Some(tell) = TELL.get() {
        let _ = tell.send(message);
    }
}

pub fn start() {
    let (tell, told) = channel();
    let _ = TELL.set(tell);
    std::thread::spawn(move || {
        #[cfg(windows)]
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        if let Some(folder) = folder() {
            keep_log(&folder, &told);
        }
    });
}

#[cfg(unix)]
pub fn folder() -> Option<PathBuf> {
    crate::linux::log_folder()
}

#[cfg(windows)]
pub fn folder() -> Option<PathBuf> {
    let local = if crate::store::packaged() {
        crate::store::local_folder()
    } else {
        crate::setup::known_folder(&FOLDERID_LocalAppData)
    };
    Some(local?.join("Taskbar System HUD").join("Logs"))
}

fn keep_log(folder: &Path, told: &Receiver<Message>) {
    let mut keeper = Keeper::new(Trust::new(dates::now()));
    keeper.ending = crate::read_number(crate::OWN_KEY, ENDING).filter(|d| *d > 0).map(i64::from);
    loop {
        let message = match told.recv_timeout(Duration::from_secs(60)) {
            Ok(message) => Some(message),
            Err(RecvTimeoutError::Timeout) => None,
            Err(RecvTimeoutError::Disconnected) => return,
        };
        let now = dates::now();
        let trusted = keeper.trust.look(now, Instant::now());
        let before = keeper.ending;
        keeper.take(folder, message, now, trusted, &choices::now());
        if keeper.ending != before {
            let _ = crate::save_number(ENDING, keeper.ending.unwrap_or(0) as u32);
        }
    }
}

/// How long the clock has run evenly. One that has just been set, rightly or wrongly, has to prove itself again
/// before anything is deleted by it.
struct Trust {
    since: Instant,
    at: i64,
}

impl Trust {
    fn new(now: i64) -> Trust {
        Trust { since: Instant::now(), at: now }
    }

    fn look(&mut self, now: i64, moment: Instant) -> Duration {
        let even = moment.duration_since(self.since);
        if (now - self.at - even.as_secs() as i64).abs() > 60 {
            *self = Trust { since: moment, at: now };
            return Duration::ZERO;
        }
        even
    }
}

struct Keeper {
    trust: Trust,
    log: Log,
    gathered: Gathered,
    /// The day for which everything has been tidied.
    tidied: Option<i64>,
    /// When to look again at days that could not be ended yet.
    again: i64,
    /// See `tidy`.
    ending: Option<i64>,
    /// An other computer's new name, kept back until the row in hand is written: that row is the old computer's.
    named: [Option<Option<String>>; OTHERS],
}

impl Keeper {
    fn new(trust: Trust) -> Keeper {
        Keeper { trust, log: Log::default(), gathered: Gathered::default(), tidied: None, again: 0, ending: None, named: Default::default() }
    }

    fn take(&mut self, folder: &Path, message: Option<Message>, now: i64, trusted: Duration, choices: &Choices) {
        match message {
            Some(Message::Second(second)) if choices.log => {
                if let Some((at, row)) = self.gathered.add(&second) {
                    self.log.add(folder, at, &row);
                }
                self.take_names();
            }
            Some(Message::Second(_)) => {
                self.gathered = Gathered::default();
                self.log.writer = None;
                self.take_names();
            }
            Some(Message::Gpu(name)) => self.log.known[About::Gpu.index()] = name.map(|n| detail::tidy(&n)),
            Some(Message::Other(k, name)) => {
                if let Some(place) = self.named.get_mut(k) {
                    *place = Some(name);
                }
                return;
            }
            // The second that belongs to it follows at once, and may still complete a row of the day before.
            Some(Message::Net(on)) => {
                self.log.net = on;
                return;
            }
            Some(Message::Choices) => {
                self.tidied = None;
                self.again = 0;
                self.log.net_next = 0;
            }
            None => {}
        }
        let today = day_of(now);
        if self.tidied != Some(today) && trusted >= SETTLE && (now - self.again).abs() >= TRY_AGAIN {
            // Days that are over are packed and their lists deleted, so none may be open for writing.
            self.log.writer = None;
            let done = tidy(folder, today, choices, &mut self.ending);
            self.tidied = done.then_some(today);
            self.again = if done { 0 } else { now };
        }
    }
}

impl Keeper {
    /// The other computers' names from now on, once the row of the seconds before them is written.
    fn take_names(&mut self) {
        for (k, name) in self.named.iter_mut().enumerate() {
            if let Some(name) = name.take() {
                self.log.known[About::Other(k as u8).index()] = name;
            }
        }
    }
}

#[derive(Default)]
struct Log {
    writer: Option<Writer>,
    known: [Option<String>; About::COUNT],
    net: bool,
    net_next: i64,
}

impl Log {
    fn add(&mut self, folder: &Path, at: i64, row: &Row) {
        if self.known[About::Cpu.index()].is_none() {
            self.known[About::Cpu.index()] = detail::processor();
            self.known[About::Ram.index()] = detail::memory();
        }
        if !self.net {
            self.known[About::Net.index()] = None;
            self.net_next = 0;
        } else if at >= self.net_next || at + LOOK_AT_NET < self.net_next {
            self.known[About::Net.index()] = detail::connection(choices::now().names);
            self.net_next = at + LOOK_AT_NET;
        }
        let day = day_of(at);
        if self.writer.as_ref().is_none_or(|w| w.day != day) {
            self.writer = Writer::open(folder, day);
        }
        // A full disk or a file in use costs this row. The next one tries again from the start.
        if self.writer.as_mut().is_some_and(|w| w.write(at, row, &self.known).is_none()) {
            self.writer = None;
        }
    }
}

/// The seconds of one row, until the row is full.
#[derive(Default)]
struct Gathered {
    slot: Option<i64>,
    seconds: Vec<Second>,
}

impl Gathered {
    fn add(&mut self, second: &Second) -> Option<(i64, Row)> {
        let slot = second.at.div_euclid(STEP);
        let full = match self.slot {
            Some(before) if before != slot => Some((before * STEP, row_of(&self.seconds))),
            _ => None,
        };
        if self.slot != Some(slot) {
            self.slot = Some(slot);
            self.seconds.clear();
        }
        self.seconds.push(*second);
        full
    }
}

fn row_of(seconds: &[Second]) -> Row {
    let column = |pick: &dyn Fn(&Second) -> Option<f64>, write: fn(f64) -> u8| {
        let values: Vec<f64> = seconds.iter().filter_map(pick).filter(|v| v.is_finite()).collect();
        if values.is_empty() {
            return (NONE, NONE);
        }
        let mean = values.iter().sum::<f64>() / values.len() as f64;
        (write(mean), write(values.into_iter().fold(0.0, f64::max)))
    };
    let mut row = EMPTY;
    (row[CPU], row[CPU_MOST]) = column(&|s| s.cpu, from_whole_percent);
    row[CPU_HEAT] = column(&|s| s.cpu_heat, from_celsius).0;
    row[RAM] = column(&|s| s.ram, from_percent).0;
    (row[GPU], row[GPU_MOST]) = column(&|s| s.gpu, from_whole_percent);
    row[GPU_MEMORY] = column(&|s| s.gpu_memory, from_percent).0;
    row[GPU_HEAT] = column(&|s| s.gpu_heat, from_celsius).0;
    (row[DOWN], row[DOWN_MOST]) = column(&|s| s.net.map(|n| n.0), from_rate);
    (row[UP], row[UP_MOST]) = column(&|s| s.net.map(|n| n.1), from_rate);
    row[TOP] = column(&|s| s.top, from_rate).1;
    row[PROCESSES] = column(&|s| s.processes, from_count).0;
    for k in 0..OTHERS {
        let at = |c| other_column(k, c);
        (row[at(O_CPU)], row[at(O_CPU_MOST)]) = column(&|s| s.other[k].cpu, from_whole_percent);
        row[at(O_CPU_HEAT)] = column(&|s| s.other[k].cpu_heat, from_celsius).0;
        row[at(O_RAM)] = column(&|s| s.other[k].ram, from_percent).0;
        (row[at(O_GPU)], row[at(O_GPU_MOST)]) = column(&|s| s.other[k].gpu, from_whole_percent);
        row[at(O_GPU_HEAT)] = column(&|s| s.other[k].gpu_heat, from_celsius).0;
        row[at(O_DOWN)] = column(&|s| s.other[k].down, from_rate).0;
        row[at(O_UP)] = column(&|s| s.other[k].up, from_rate).0;
        row[at(O_PROCESSES)] = column(&|s| s.other[k].processes, from_count).0;
    }
    row
}

struct Writer {
    day: i64,
    file: File,
    said: [Option<String>; About::COUNT],
}

impl Writer {
    fn open(folder: &Path, day: i64) -> Option<Writer> {
        fs::create_dir_all(folder).ok()?;
        let path = path(folder, day, WRITING);
        let mut said: [Option<String>; About::COUNT] = Default::default();
        let mut sound = 0;
        // A day begun by an older version is written out again in this version's form before rows are added.
        if path.exists() {
            let before = read_file(&path)?;
            match Day::read(&before) {
                Some((read, length)) if read.day == day => {
                    sound = length as u64;
                    for note in &read.notes {
                        said[note.about.index()] = Some(note.text.clone());
                    }
                    if Day::is_older(&before) {
                        let list = read.list();
                        // Written beside it and swapped in whole, so a kill, a power cut or a full disk leaves the
                        // older form in place rather than half a day.
                        let new = path.with_extension(format!("{WRITING}.new"));
                        let written = File::create(&new).and_then(|mut f| f.write_all(&list).and_then(|_| f.sync_all()));
                        if written.is_err() || fs::rename(&new, &path).is_err() {
                            let _ = fs::remove_file(&new);
                            return None;
                        }
                        sound = list.len() as u64;
                    }
                }
                // Not ours to read, perhaps from a newer version. It is set aside, not written over.
                _ if before.iter().any(|b| *b != 0) => set_aside(&path)?,
                _ => {}
            }
        }
        let mut open = OpenOptions::new();
        open.write(true).create(true).truncate(false);
        #[cfg(windows)]
        open.share_mode(READERS_ONLY);
        let mut file = open.open(&path).ok()?;
        // Windows refuses a second writer by the share mode; on Linux a lock does it.
        #[cfg(unix)]
        {
            use std::os::unix::io::AsRawFd;
            if unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } != 0 {
                return None;
            }
        }
        file.set_len(sound).ok()?;
        file.seek(SeekFrom::End(0)).ok()?;
        if sound == 0 {
            file.write_all(&Day::begin(day)).ok()?;
        }
        Some(Writer { day, file, said })
    }

    fn write(&mut self, at: i64, row: &Row, known: &[Option<String>; About::COUNT]) -> Option<()> {
        let number = (at.rem_euclid(DAY_SECONDS) / STEP) as u16;
        let mut entry = Vec::new();
        for about in About::all() {
            let i = about.index();
            if known[i].is_some() && known[i] != self.said[i] {
                self.said[i] = known[i].clone();
                let text = known[i].clone().unwrap_or_default();
                entry.extend(Day::note_entry(&Note { row: number, about, text }));
            }
        }
        entry.extend(Day::row_entry(number, row));
        self.file.write_all(&entry).ok()
    }
}

/// Gives a file a name under which the log leaves it alone, without taking the place of one that is there.
fn set_aside(path: &Path) -> Option<()> {
    let names = (1..100).map(|i| if i == 1 { UNREAD.to_string() } else { format!("{UNREAD}{i}") });
    let free = names.map(|n| path.with_extension(n)).find(|p| !p.exists())?;
    fs::rename(path, free).ok()
}

fn path(folder: &Path, day: i64, kind: &str) -> PathBuf {
    folder.join(dates::write(day)).with_extension(kind)
}

fn read_file(path: &Path) -> Option<Vec<u8>> {
    let length = fs::metadata(path).ok()?.len();
    if length > LARGEST {
        return None;
    }
    fs::read(path).ok()
}

/// The files in a folder that belong to the log, by the day in their name.
fn files(folder: &Path) -> Vec<(i64, &'static str, PathBuf)> {
    let Ok(entries) = fs::read_dir(folder) else { return Vec::new() };
    let mut found: Vec<_> = entries
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .filter_map(|e| {
            let path = e.path();
            let day = dates::read(path.file_stem()?.to_str()?)?;
            let kind = path.extension()?.to_str()?;
            let kind = if kind.starts_with(UNREAD) { UNREAD } else { kind };
            let kind = [WRITING, DONE, PART, UNREAD].into_iter().find(|k| *k == kind)?;
            Some((day, kind, path))
        })
        .collect();
    found.sort();
    found
}

/// Packs the days that are over, and deletes or archives those past their time. Says whether that is all done.
///
/// If every finished day is past its time, the computer was away for long or its clock is wrong. `ending` holds the
/// day on which that was first seen. Only on a later day are they deleted, and only those from before it, so that one
/// wrong day cannot take the newest.
fn tidy(folder: &Path, today: i64, choices: &Choices, ending: &mut Option<i64>) -> bool {
    for (day, kind, _) in files(folder) {
        if kind == WRITING && day != today {
            let _ = finish(folder, day);
        }
    }
    if !choices.decided {
        return true;
    }
    let kept_from = choices.kept_from(today);
    let finished: Vec<i64> = files(folder).into_iter().filter(|f| f.1 == DONE).map(|f| f.0).collect();
    let all_past = !finished.is_empty() && finished.iter().all(|d| *d < kept_from);
    if all_past && !choices.archive && ending.is_none_or(|seen| today <= seen) {
        *ending = Some(today);
        return true;
    }
    let before = ending.take().filter(|_| all_past && !choices.archive).unwrap_or(kept_from);
    if finished.iter().any(|d| *d < kept_from && *d >= before) {
        *ending = Some(today);
    }
    for (_, _, path) in files(folder).into_iter().filter(|f| f.0 < kept_from.min(before) && f.1 != WRITING) {
        if choices.archive {
            let _ = put_away(folder, &path);
        } else {
            let _ = fs::remove_file(path);
        }
    }
    // Archived days past their time go too, but not while every finished day is past its time, when the clock may be
    // wrong: one wrong day cannot take the archive.
    if let Some(archive_from) = choices.archive_kept_from(today).filter(|_| !all_past) {
        for (_, _, path) in files(&folder.join(ARCHIVE)).into_iter().filter(|f| f.0 < archive_from) {
            let _ = fs::remove_file(path);
        }
    }
    true
}

/// The list is deleted only after the packed file has been read back from the disk and found to be the same.
fn finish(folder: &Path, day: i64) -> Option<()> {
    let list = path(folder, day, WRITING);
    let done = path(folder, day, DONE);
    let bytes = read_file(&list)?;
    let blank = |bytes: &[u8]| bytes.iter().all(|b| *b == 0);
    let Some((read, sound)) = Day::read(&bytes).filter(|d| d.0.day == day) else {
        // A power cut can leave nothing but zeros. Anything else is kept, though not shown.
        return if blank(&bytes) { fs::remove_file(list).ok() } else { set_aside(&list) };
    };
    let mut whole = Day::new(day);
    if done.exists() {
        whole = read_one(&done, day)?;
    }
    whole.add(read);
    let part = path(folder, day, PART);
    let mut file = File::create(&part).ok()?;
    file.write_all(&whole.pack()).ok()?;
    file.sync_all().ok()?;
    drop(file);
    if read_one(&part, day)? != whole {
        return None;
    }
    fs::rename(&part, &done).ok()?;
    // What could not be read in the list is kept too.
    if blank(&bytes[sound..]) {
        fs::remove_file(list).ok()
    } else {
        set_aside(&list)
    }
}

fn put_away(folder: &Path, file: &Path) -> Option<()> {
    let archive = folder.join(ARCHIVE);
    fs::create_dir_all(&archive).ok()?;
    let there = archive.join(file.file_name()?);
    if there.exists() {
        return None;
    }
    fs::rename(file, there).ok()
}

fn read_one(path: &Path, day: i64) -> Option<Day> {
    Day::read(&read_file(path)?).map(|d| d.0).filter(|d| d.day == day)
}

/// Every day there is something to show for, in order.
pub fn days(folder: &Path, with_archive: bool) -> Vec<i64> {
    let mut all = files(folder);
    if with_archive {
        all.extend(files(&folder.join(ARCHIVE)));
    }
    let mut days: Vec<i64> = all.into_iter().filter(|f| f.1 == WRITING || f.1 == DONE).map(|f| f.0).collect();
    days.sort_unstable();
    days.dedup();
    days
}

pub fn read_day(folder: &Path, day: i64, with_archive: bool) -> Option<Day> {
    let archived = with_archive.then(|| path(&folder.join(ARCHIVE), day, DONE));
    let places = archived.into_iter().chain([path(folder, day, DONE), path(folder, day, WRITING)]);
    places.filter_map(|p| read_one(&p, day)).reduce(|mut whole, more| {
        whole.add(more);
        whole
    })
}

/// How large the list of a day is now. It grows with every row.
pub fn written(folder: &Path, day: i64) -> u64 {
    fs::metadata(path(folder, day, WRITING)).map_or(0, |m| m.len())
}

/// How many days would be deleted as soon as these choices are saved.
pub fn would_delete(choices: &Choices) -> usize {
    if choices.archive {
        return 0;
    }
    let Some(folder) = folder() else { return 0 };
    let kept_from = choices.kept_from(day_of(dates::now()));
    days(&folder, false).into_iter().filter(|d| *d < kept_from).count()
}

/// How many archived days would be deleted as soon as these choices are saved.
pub fn would_delete_archived(choices: &Choices) -> usize {
    let (Some(folder), Some(from)) = (folder(), choices.archive_kept_from(day_of(dates::now()))) else { return 0 };
    let mut days: Vec<i64> = files(&folder.join(ARCHIVE)).into_iter().map(|f| f.0).filter(|d| *d < from).collect();
    days.dedup();
    days.len()
}

/// Bytes in the archive.
pub fn archive_size() -> u64 {
    let Some(folder) = folder() else { return 0 };
    files(&folder.join(ARCHIVE)).into_iter().filter_map(|f| fs::metadata(f.2).ok()).map(|m| m.len()).sum()
}

/// Deletes every archived day. Says whether all of them are gone.
pub fn clear_archive() -> bool {
    let Some(folder) = folder() else { return true };
    let archive = folder.join(ARCHIVE);
    let gone = files(&archive).into_iter().fold(true, |gone, f| fs::remove_file(f.2).is_ok() && gone);
    let _ = fs::remove_dir(archive);
    gone
}

/// Bytes in the log and its archive.
pub fn size() -> u64 {
    let Some(folder) = folder() else { return 0 };
    let all = files(&folder).into_iter().chain(files(&folder.join(ARCHIVE)));
    all.filter_map(|f| fs::metadata(f.2).ok()).map(|m| m.len()).sum()
}

/// Deletes the log's own files, and the folders if nothing else is in them. Says whether all of them are gone.
pub fn delete_all(folder: &Path) -> bool {
    let archive = folder.join(ARCHIVE);
    let mut gone = true;
    for (_, _, path) in files(&archive).into_iter().chain(files(folder)) {
        gone &= fs::remove_file(path).is_ok();
    }
    let _ = fs::remove_dir(archive);
    let _ = fs::remove_dir(folder);
    if let Some(above) = folder.parent() {
        let _ = fs::remove_dir(above);
    }
    gone
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::choices::Term;

    const ROW_TAG: u8 = 1;

    fn place(name: &str) -> PathBuf {
        let above = std::env::temp_dir().join(format!("hud-log-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&above);
        above.join("Logs")
    }

    fn second(at: i64, cpu: f64) -> Second {
        Second { at, cpu: Some(cpu), ..Default::default() }
    }

    fn known(net: &str) -> [Option<String>; About::COUNT] {
        let mut known: [Option<String>; About::COUNT] = Default::default();
        (known[About::Cpu.index()], known[About::Net.index()]) = (Some("A processor".into()), Some(net.into()));
        known
    }

    fn write_days(folder: &Path, days: impl Iterator<Item = i64>) {
        for day in days {
            let mut w = Writer::open(folder, day).unwrap();
            w.write(day * DAY_SECONDS, &[day as u8; COLUMNS], &known("Wi-Fi")).unwrap();
        }
    }

    #[test]
    fn ten_seconds_become_one_row() {
        let mut g = Gathered::default();
        for i in 0..10 {
            assert!(g.add(&second(1000 + i, i as f64 * 10.0)).is_none());
        }
        let (at, row) = g.add(&Second { at: 1010, ..Default::default() }).unwrap();
        assert_eq!((at, row[CPU], row[CPU_MOST], row[GPU]), (1000, 90, 180, NONE));
        // After a sleep the row in hand is written for the time it belongs to.
        assert_eq!(g.add(&second(90_000, 1.0)).unwrap(), (1010, EMPTY));
    }

    #[test]
    fn a_log_goes_on_after_a_restart_and_after_a_cut() {
        let folder = place("restart");
        let mut w = Writer::open(&folder, 100).unwrap();
        w.write(100 * DAY_SECONDS + 20, &[1; COLUMNS], &known("Wi-Fi")).unwrap();
        assert!(Writer::open(&folder, 100).is_none(), "only one program writes a day");
        drop(w);
        let file = path(&folder, 100, WRITING);
        let mut cut = fs::read(&file).unwrap();
        // A row of three figures, cut off after two.
        cut.extend([ROW_TAG, 9, 0, 3, 1, 2]);
        fs::write(&file, cut).unwrap();
        let mut w = Writer::open(&folder, 100).unwrap();
        w.write(100 * DAY_SECONDS + 30, &[2; COLUMNS], &known("Wi-Fi")).unwrap();
        w.write(100 * DAY_SECONDS + 40, &[3; COLUMNS], &known("Ethernet")).unwrap();
        let day = read_day(&folder, 100, false).unwrap();
        let rows = [2, 3, 4, 9].map(|r| day.rows[r].map(|r: Row| r[0]));
        assert_eq!(rows, [Some(1), Some(2), Some(3), None]);
        let notes: Vec<_> = day.notes.iter().map(|n| (n.row, n.text.as_str())).collect();
        assert_eq!(notes, [(2, "A processor"), (2, "Wi-Fi"), (4, "Ethernet")]);
        drop(w);
        delete_all(&folder);
        assert!(!folder.parent().unwrap().exists());
    }

    #[test]
    fn a_file_that_cannot_be_read_is_set_aside() {
        let folder = place("unread");
        fs::create_dir_all(&folder).unwrap();
        fs::write(path(&folder, 5, WRITING), b"HUDL\x09 from the future").unwrap();
        drop(Writer::open(&folder, 5).unwrap());
        assert!(fs::read(path(&folder, 5, UNREAD)).unwrap().ends_with(b"future"));
        assert!(read_day(&folder, 5, false).is_some());
        delete_all(&folder);
        assert!(!folder.exists());
    }

    /// A day that an earlier version began (version 1, 13 columns, with notes and a
    /// cut tail) is written out again whole in this build's version (3), and goes on. It also shows that the new form
    /// needs about 6 percent more room than the old file.
    #[test]
    fn r1_a_first_version_day_is_written_again_whole() {
        let folder = place("r1-first");
        fs::create_dir_all(&folder).unwrap();
        let day = 300;
        let mut old = b"HUDL".to_vec();
        old.extend([1, 0]);
        old.extend((day as i32).to_le_bytes());
        old.extend(Day::note_entry(&Note { row: 0, about: About::Cpu, text: "A processor".into() }));
        old.extend(Day::note_entry(&Note { row: 0, about: About::Net, text: "Wi-Fi".into() }));
        for r in 0..4000u16 {
            old.push(ROW_TAG);
            old.extend(r.to_le_bytes());
            old.extend([(r % 200) as u8; 13]);
        }
        old.extend([ROW_TAG, 1]);
        let before_len = old.len();
        fs::write(path(&folder, day, WRITING), &old).unwrap();
        let mut w = Writer::open(&folder, day).unwrap();
        let mut row = [7u8; COLUMNS];
        row[PROCESSES] = from_count(300.0);
        w.write(day * DAY_SECONDS + 4000 * STEP, &row, &known("Wi-Fi")).unwrap();
        drop(w);
        let bytes = fs::read(path(&folder, day, WRITING)).unwrap();
        println!("version-1 file {before_len} bytes, version-6 file {} bytes", bytes.len());
        assert_eq!(bytes[4], 6);
        let read = read_day(&folder, day, false).unwrap();
        assert_eq!(read.rows.iter().flatten().count(), 4001);
        assert!((0..4000).all(|r| read.rows[r].unwrap()[..13] == [(r % 200) as u8; 13] && read.rows[r].unwrap()[PROCESSES] == NONE));
        assert_eq!(read.rows[4000].unwrap()[PROCESSES], from_count(300.0));
        // Notes are kept and not written twice.
        let notes: Vec<_> = read.notes.iter().map(|n| n.text.as_str()).collect();
        assert_eq!(notes, ["A processor", "Wi-Fi"]);
        assert!(!path(&folder, day, WRITING).with_extension("hudnow.new").exists());
        delete_all(&folder);
    }

    /// When the new form cannot be written in full (here its file cannot be made), the
    /// day in the older form is left exactly as it was, and nothing is written to it.
    #[test]
    fn a_rewrite_that_fails_leaves_the_older_day_whole() {
        let folder = place("r1-fails");
        fs::create_dir_all(&folder).unwrap();
        let day = 301;
        let mut old = b"HUDL".to_vec();
        old.extend([1, 0]);
        old.extend((day as i32).to_le_bytes());
        for r in 0..50u16 {
            old.push(ROW_TAG);
            old.extend(r.to_le_bytes());
            old.extend([5u8; 13]);
        }
        let file = path(&folder, day, WRITING);
        fs::write(&file, &old).unwrap();
        // A folder where the new file would go stands in for a full disk.
        fs::create_dir_all(file.with_extension("hudnow.new")).unwrap();
        assert!(Writer::open(&folder, day).is_none());
        assert_eq!(fs::read(&file).unwrap(), old);
        fs::remove_dir(file.with_extension("hudnow.new")).unwrap();
        assert!(Writer::open(&folder, day).is_some());
        assert_eq!(fs::read(&file).unwrap()[4], 6);
        delete_all(&folder);
    }

    /// Archived days end after the years chosen, counted from when they were moved; kept for good when none is chosen,
    /// and kept while every finished day is past its time, when the clock may be wrong.
    #[test]
    fn archived_days_end_after_the_years_chosen() {
        for years in [0, 1] {
            let folder = place(&format!("archive-years-{years}"));
            write_days(&folder, (1..=3).chain(200..=202).chain(496..=500));
            let choices = Choices { keep: 5, term: Term::Days, archive: true, archive_years: years, decided: true, ..Choices::FIRST };
            assert!(tidy(&folder, 500, &choices, &mut None));
            assert_eq!(days(&folder, false), (496..=500).collect::<Vec<_>>());
            let archived: Vec<i64> = files(&folder.join(ARCHIVE)).into_iter().map(|f| f.0).collect();
            // A year before the first day kept (495) is day 130 or so: days 1 to 3 are older.
            assert_eq!(archived, if years == 0 { vec![1, 2, 3, 200, 201, 202] } else { vec![200, 201, 202] });
            delete_all(&folder);
            let _ = fs::remove_dir_all(folder.parent().unwrap());
        }
        // Every finished day past its time: the archive is left alone.
        let folder = place("archive-years-away");
        write_days(&folder, (1..=3).chain(200..=202));
        fs::create_dir_all(folder.join(ARCHIVE)).unwrap();
        for day in 1..=3 {
            fs::rename(path(&folder, day, WRITING), path(&folder.join(ARCHIVE), day, DONE)).unwrap();
        }
        let choices = Choices { keep: 5, term: Term::Days, archive: true, archive_years: 1, decided: true, ..Choices::FIRST };
        assert!(tidy(&folder, 900, &choices, &mut None));
        assert!(files(&folder.join(ARCHIVE)).iter().any(|f| f.0 == 1));
        delete_all(&folder);
        let _ = fs::remove_dir_all(folder.parent().unwrap());
    }

    #[test]
    fn finished_days_are_packed_and_old_ones_end() {
        for archive in [false, true] {
            let folder = place(if archive { "archive" } else { "delete" });
            write_days(&folder, 90..=100);
            fs::write(folder.join("mine.txt"), b"x").unwrap();
            let choices = Choices { keep: 5, term: Term::Days, archive, decided: true, ..Choices::FIRST };
            assert!(tidy(&folder, 100, &Choices { decided: false, ..choices }, &mut None));
            assert_eq!(days(&folder, false).len(), 11, "nothing ends before somebody chose when");
            for _ in 0..2 {
                assert!(tidy(&folder, 100, &choices, &mut None));
                assert_eq!(days(&folder, false), (95..=100).collect::<Vec<_>>());
                assert_eq!(days(&folder, true).len(), if archive { 11 } else { 6 });
            }
            assert_eq!(files(&folder).iter().filter(|f| f.1 == WRITING).count(), 1);
            let old = read_day(&folder, 91, true).map(|d| d.rows[0]);
            assert_eq!(old, archive.then_some(Some([91; COLUMNS])));
            delete_all(&folder);
            assert_eq!(days(&folder, true), Vec::<i64>::new());
            assert!(folder.join("mine.txt").exists());
            fs::remove_dir_all(folder.parent().unwrap()).unwrap();
        }
    }

    const EVEN: Duration = Duration::from_secs(3600);

    fn send(keeper: &mut Keeper, folder: &Path, now: i64, trusted: Duration, choices: &Choices) {
        keeper.take(folder, Some(Message::Net(false)), now, trusted, choices);
        keeper.take(folder, Some(Message::Second(second(now, 5.0))), now, trusted, choices);
    }

    #[test]
    fn the_last_row_of_a_day_is_kept_and_the_first_of_the_next() {
        let folder = place("midnight");
        let choices = Choices { log: true, ..Choices::FIRST };
        let mut keeper = Keeper::new(Trust::new(0));
        let midnight = 50 * DAY_SECONDS;
        for now in midnight - 60..midnight + 60 {
            send(&mut keeper, &folder, now, EVEN, &choices);
        }
        drop(keeper);
        let rows = |day| read_day(&folder, day, false).unwrap().rows;
        assert!(rows(49)[ROWS - 6..].iter().all(Option::is_some));
        assert_eq!(rows(50).iter().flatten().count(), 5);
        assert!(path(&folder, 49, DONE).exists() && !path(&folder, 49, WRITING).exists());
        delete_all(&folder);
    }

    /// When the computer in one of the places changes, its new name is written with the first row that holds its
    /// figures, not with the last row of the computer before it (review030 F10).
    #[test]
    fn a_new_name_comes_with_the_new_computers_first_row() {
        let folder = place("names");
        let choices = Choices { log: true, ..Choices::FIRST };
        let mut keeper = Keeper::new(Trust::new(0));
        let start = 60 * DAY_SECONDS;
        for now in start..start + 40 {
            let (name, cpu) = if now < start + 20 { ("nas", 10.0) } else { ("laptop", 90.0) };
            keeper.take(&folder, Some(Message::Other(1, Some(name.into()))), now, EVEN, &choices);
            keeper.take(&folder, Some(Message::Net(false)), now, EVEN, &choices);
            let mut s = second(now, 5.0);
            s.other[1].cpu = Some(cpu);
            keeper.take(&folder, Some(Message::Second(s)), now, EVEN, &choices);
        }
        drop(keeper);
        let day = read_day(&folder, 60, false).unwrap();
        let names: Vec<_> = day.notes.iter().filter(|n| n.about == About::Other(1)).map(|n| (n.row, n.text.as_str())).collect();
        assert_eq!(names, [(0, "nas"), (2, "laptop")]);
        let cpu = |r: usize| day.rows[r].unwrap()[other_column(1, O_CPU)];
        assert_eq!((cpu(1), cpu(2)), (from_whole_percent(10.0), from_whole_percent(90.0)));
        assert!(day.rows[2].unwrap()[other_column(0, O_CPU)] == NONE);
        delete_all(&folder);
    }

    #[test]
    fn a_clock_that_was_set_has_to_prove_itself() {
        let mut trust = Trust::new(1000);
        let began = trust.since;
        let after = |s: u64| began + Duration::from_secs(s);
        assert_eq!(trust.look(1700, after(700)), Duration::from_secs(700));
        assert_eq!(trust.look(1000 + 31_536_000, after(701)), Duration::ZERO);
        assert_eq!(trust.look(1000 + 31_536_100, after(801)), Duration::from_secs(100));
        assert_eq!(trust.look(1802, after(802)), Duration::ZERO);
    }

    #[test]
    fn a_wrong_year_does_not_end_the_whole_log() {
        let folder = place("year");
        write_days(&folder, 90..=99);
        let choices = Choices { keep: 3, decided: true, ..Choices::FIRST };
        let mut ending = None;
        tidy(&folder, 100, &choices, &mut ending);
        assert_eq!(ending, None);
        tidy(&folder, 465, &choices, &mut ending);
        tidy(&folder, 465, &choices, &mut ending);
        assert_eq!((days(&folder, false).len(), ending), (10, Some(465)));
        // The clock is put right, and the wrong year leaves no trace.
        tidy(&folder, 100, &choices, &mut ending);
        assert_eq!((days(&folder, false).len(), ending), (10, None));
        // It really is a year later: gone on the second day, however short the days are.
        tidy(&folder, 465, &choices, &mut ending);
        tidy(&folder, 466, &choices, &mut ending);
        assert!(days(&folder, false).is_empty());
        delete_all(&folder);
    }

    #[test]
    fn one_wrong_day_does_not_take_the_newest() {
        let folder = place("newest");
        write_days(&folder, 1..=5);
        let choices = Choices { log: true, keep: 3, term: Term::Days, decided: true, ..Choices::FIRST };
        let mut ending = None;
        tidy(&folder, 100, &choices, &mut ending);
        write_days(&folder, 100..=100);
        tidy(&folder, 465, &choices, &mut ending);
        assert_eq!(days(&folder, false), [100]);
        tidy(&folder, 101, &choices, &mut ending);
        assert_eq!((days(&folder, false), ending), (vec![100], None));
        delete_all(&folder);
    }

    #[test]
    fn days_end_on_a_computer_that_is_seldom_on() {
        let folder = place("seldom");
        let choices = Choices { log: true, keep: 3, term: Term::Days, decided: true, ..Choices::FIRST };
        let mut ending = None;
        for week in 1..20 {
            write_days(&folder, week * 7..=week * 7);
            tidy(&folder, week * 7, &choices, &mut ending);
            assert!(days(&folder, false).len() <= 3, "{:?}", days(&folder, false));
        }
        delete_all(&folder);
    }

    #[test]
    fn what_cannot_be_read_is_kept_and_zeros_are_not() {
        let folder = place("damage");
        write_days(&folder, 5..=7);
        let whole = fs::read(path(&folder, 5, WRITING)).unwrap();
        fs::write(path(&folder, 5, WRITING), [&whole[..], b"\x07damage"].concat()).unwrap();
        fs::write(path(&folder, 5, UNREAD), b"older").unwrap();
        fs::write(path(&folder, 6, WRITING), [0; 64]).unwrap();
        fs::write(path(&folder, 7, WRITING), b"something else").unwrap();
        tidy(&folder, 100, &Choices::FIRST, &mut None);
        assert_eq!(days(&folder, false), [5]);
        assert_eq!(fs::read(path(&folder, 5, UNREAD)).unwrap(), b"older");
        assert!(fs::read(path(&folder, 5, "unread2")).unwrap().ends_with(b"damage"));
        assert_eq!(fs::read(path(&folder, 7, UNREAD)).unwrap(), b"something else");
        assert!(files(&folder).iter().all(|f| f.0 != 6));
        assert!(delete_all(&folder) && !folder.exists());
    }

    #[test]
    fn a_day_taken_up_again_is_joined_to_its_packed_file() {
        let folder = place("again");
        write_days(&folder, 7..=7);
        finish(&folder, 7).unwrap();
        let mut w = Writer::open(&folder, 7).unwrap();
        w.write(7 * DAY_SECONDS + 50, &[9; COLUMNS], &known("Wi-Fi")).unwrap();
        drop(w);
        finish(&folder, 7).unwrap();
        let day = read_day(&folder, 7, false).unwrap();
        assert_eq!((day.rows[0], day.rows[5]), (Some([7; COLUMNS]), Some([9; COLUMNS])));
        // A packed file that cannot be read is not written over.
        write_days(&folder, 7..=7);
        fs::write(path(&folder, 7, DONE), b"damaged").unwrap();
        assert!(finish(&folder, 7).is_none());
        assert!(path(&folder, 7, WRITING).exists());
        fs::remove_dir_all(folder.parent().unwrap()).unwrap();
    }

    /// DEMO names the number of days to make up, up to now. For looking at the window, not for a real log.
    #[test]
    /// LOGS may name a folder to write them to in place of the real log folder.
    #[ignore = "writes made-up days to the log folder; run with --ignored"]
    fn demo_log() {
        let count: i64 = std::env::var("DEMO").unwrap().parse().unwrap();
        let folder = std::env::var("LOGS").map(PathBuf::from).unwrap_or_else(|_| folder().unwrap());
        fs::create_dir_all(&folder).unwrap();
        let end = dates::now();
        let mut seed = 5u64;
        let mut dice = || {
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            (seed >> 40) as f64 / (1u64 << 24) as f64
        };
        for number in day_of(end) - count + 1..=day_of(end) {
            let mut day = Day::new(number);
            let (mut busy, mut heat) = (0.1, 50.0);
            for i in 0..ROWS {
                let at = number * DAY_SECONDS + i as i64 * STEP;
                let hour = (at + crate::clock::offset(at)) / 3600 % 24;
                if at > end || !(7..24).contains(&hour) {
                    continue;
                }
                if dice() < 0.004 {
                    busy = dice().powi(2);
                }
                let load = busy * 80.0 + dice() * 8.0;
                heat += (45.0 + load * 0.45 - heat) * 0.02;
                let net = (if busy > 0.5 { 4e6 } else { 3e4 }) * (0.3 + dice());
                day.rows[i] = Some(row_of(&[Second {
                    at,
                    cpu: Some(load),
                    cpu_heat: Some(heat),
                    ram: Some(45.0 + hour as f64 + busy * 10.0),
                    gpu: Some(busy * 60.0 * dice()),
                    gpu_memory: Some(20.0 + busy * 30.0),
                    gpu_heat: Some(heat - 8.0),
                    net: Some((net, net / 12.0)),
                    top: Some(3.4e7 + (hour % 5) as f64 * 1e6),
                    processes: Some(240.0 + busy * 40.0 + (dice() * 6.0).floor()),
                    other: {
                        let mut other: [Other; OTHERS] = Default::default();
                        other[0] = Other {
                            cpu: Some(12.0 + busy * 20.0 + dice() * 5.0),
                            cpu_heat: Some(52.0 + busy * 10.0),
                            ram: Some(66.0 + dice()),
                            gpu: Some(3.0 + dice() * 4.0),
                            gpu_heat: None,
                            down: Some(3e5 * (0.5 + dice())),
                            up: Some(2e6 * (0.2 + busy)),
                            processes: Some(180.0 + busy * 20.0 + (dice() * 4.0).floor()),
                        };
                        other[1] = Other { cpu: Some(4.0 + dice() * 3.0), ram: Some(31.0), down: Some(2e4), up: Some(1e4), processes: Some(95.0), ..Default::default() };
                        other
                    },
                }]));
            }
            let first = day.rows.iter().position(Option::is_some).unwrap_or(0) as u16;
            for (about, text) in [
                (About::Cpu, detail::processor().unwrap()),
                (About::Ram, detail::memory().unwrap()),
                (About::Gpu, "An example graphics card".into()),
                (About::Other(0), "home-server".into()),
                (About::Other(1), "laptop".into()),
                (About::Net, "Ethernet \u{b7} Home \u{b7} Example adapter".into()),
            ] {
                day.notes.push(Note { row: first, about, text });
            }
            day.notes.push(Note { row: 2000, about: About::Net, text: "Wi-Fi \u{b7} Caf\u{e9} \u{b7} Example radio".into() });
            day.notes.sort_by_key(|n| n.row);
            fs::write(path(&folder, number, DONE), day.pack()).unwrap();
        }
    }
}
