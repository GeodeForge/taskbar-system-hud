//! Writes the log, packs each day once it is over, takes it to the archive, and ends the life of old ones.
//!
//! The day being written stays in the program's own folder, which goes when the program does. Finished days go to the
//! archive, a folder of the person's (see archive.rs), and wait in the own folder while that cannot be reached.

#![cfg_attr(unix, allow(dead_code))]

use crate::choices::{self, Choices};
use crate::dates::{self, day_of, DAY_SECONDS};
use crate::detail;
use crate::pack::*;
use crate::power::{Draw, From};
use std::fs::{self, File, OpenOptions};
use std::io::{Seek, SeekFrom, Write};
#[cfg(windows)]
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};
#[cfg(windows)]
use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
#[cfg(windows)]
use windows::Win32::UI::Shell::FOLDERID_LocalAppData;

const WRITING: &str = "hudnow";
const DONE: &str = "hudlog";
const PART: &str = "hudpart";
const UNREAD: &str = "unread";
/// A day of the diary (diary.rs), which is kept, moved, counted and deleted with the log.
const DIARY: &str = "diary";
/// A finished day whose copy in the archive is being checked, just before this one is deleted.
const LEAVING: &str = "hudleft";
/// Where versions before 1.2.0 put archived days, inside the log's own folder.
const OLD_ARCHIVE: &str = "Archive";
const LARGEST: u64 = 8 << 20;
/// More bytes than one entry of a day's list can have (pack.rs).
const TORN: usize = 300;
/// After sign-in the clock may still be wrong. Nothing is deleted until the system has had time to set it.
const SETTLE: Duration = Duration::from_secs(10 * 60);
/// See `Believed`. 1.1.0 kept a `LogEnding` of its own, which means something else.
const LOOKED: crate::Name = name!("LogLooked");
const SURE: crate::Name = name!("LogSure");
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
    /// What the computer drew, and how that is known.
    pub power: Option<Draw>,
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
    pub power: Option<Draw>,
}

pub enum Message {
    Second(Second),
    Gpu(Option<String>),
    /// Whether the Net meter is on, so that its connection belongs in the log.
    Net(bool),
    /// The name of other computer `k`, whose figures follow, or none when that place shows no computer.
    Other(usize, Option<String>),
    /// How each computer stood at a time, for the diary. This thread may come to it later, after moving days to a slow
    /// archive, and that is no time in which nobody looked.
    Diary(i64, Box<crate::book::Seen>),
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
        keep_log(&told);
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

/// Where the days of the log are.
#[derive(Clone, Debug, PartialEq)]
pub struct Places {
    /// The program's own folder: the day being written, and finished days on their way to the archive.
    pub own: PathBuf,
    /// Where finished days are kept; none where they stay in `own`, as on Linux.
    pub archive: Option<PathBuf>,
    /// Archives from before the place was changed, until all their days have moved.
    pub before: Vec<PathBuf>,
}

impl Places {
    /// The program's own folder and no archive.
    pub fn only(own: PathBuf) -> Places {
        Places { own, archive: None, before: Vec::new() }
    }

    /// Every folder that may hold finished days, the one that counts most last.
    fn all(&self) -> Vec<PathBuf> {
        let old = self.own.join(OLD_ARCHIVE);
        [old].into_iter().chain(self.before.iter().cloned()).chain(self.archive.clone()).chain([self.own.clone()]).collect()
    }

    /// Every file of the log, wherever it is. The archive is looked at last: a day on its way there meanwhile is seen
    /// twice then, and not missed.
    fn files(&self) -> Vec<(i64, &'static str, PathBuf)> {
        let all = self.all();
        let last = |f: &&PathBuf| self.archive.as_ref() == Some(*f);
        all.iter().filter(|f| !last(f)).chain(all.iter().filter(last)).flat_map(|f| files(f)).collect()
    }

    /// Whether an archive that has held days is out of reach. One that was only chosen has none to miss.
    #[cfg(windows)]
    fn some_away(&self) -> bool {
        self.away().next().is_some()
    }

    #[cfg(windows)]
    fn away(&self) -> impl Iterator<Item = &PathBuf> {
        let used = self.archive.iter().filter(|a| crate::archive::was_used(a));
        used.chain(&self.before).filter(|f| !can_be_there(f) || unlisted(f))
    }

    #[cfg(unix)]
    fn some_away(&self) -> bool {
        false
    }
}

#[cfg(unix)]
pub fn places() -> Option<Places> {
    folder().map(Places::only)
}

#[cfg(windows)]
pub fn places() -> Option<Places> {
    folder().map(crate::archive::places)
}

/// Held while a day is packed or moved, and while days are deleted, by the meters and the settings window alike: a day
/// read before it was deleted must not be written again after. Waits at most a minute.
#[cfg(windows)]
struct Alone(windows::Win32::Foundation::HANDLE);

#[cfg(windows)]
impl Alone {
    fn wait() -> Option<Alone> {
        use windows::Win32::Foundation::{CloseHandle, WAIT_ABANDONED, WAIT_OBJECT_0};
        use windows::Win32::System::Threading::{CreateMutexW, WaitForSingleObject};
        unsafe {
            let lock = CreateMutexW(None, false, windows::core::w!("Local\\TaskbarSystemHudLogFiles")).ok()?;
            if matches!(WaitForSingleObject(lock, 60_000), WAIT_OBJECT_0 | WAIT_ABANDONED) {
                return Some(Alone(lock));
            }
            let _ = CloseHandle(lock);
            None
        }
    }
}

#[cfg(windows)]
impl Drop for Alone {
    fn drop(&mut self) {
        unsafe {
            let _ = windows::Win32::System::Threading::ReleaseMutex(self.0);
            let _ = windows::Win32::Foundation::CloseHandle(self.0);
        }
    }
}

/// On Linux one thread alone does all of this.
#[cfg(unix)]
struct Alone;

#[cfg(unix)]
impl Alone {
    fn wait() -> Option<Alone> {
        Some(Alone)
    }
}

fn keep_log(told: &Receiver<Message>) {
    let Some(own) = folder() else { return };
    // Finding the archive takes a look at it, and nothing here waits for a place that gives no answer.
    let mut places = crate::aside::once(Duration::from_secs(5), self::places).flatten().unwrap_or(Places::only(own));
    let mut keeper = Keeper::new(Trust::new(dates::now()));
    // On Linux the days stay where they are written.
    if cfg!(windows) {
        keeper.mover = Some(Mover::start(put_in_order));
    }
    let kept = |name| crate::read_number(crate::OWN_KEY, name).filter(|d| *d > 0).map(i64::from);
    keeper.believed = Believed { looked: kept(LOOKED), sure: kept(SURE) };
    loop {
        let message = match told.recv_timeout(Duration::from_secs(60)) {
            Ok(message) => Some(message),
            Err(RecvTimeoutError::Timeout) => None,
            Err(RecvTimeoutError::Disconnected) => return,
        };
        let now = dates::now();
        let trusted = keeper.trust.look(now, Instant::now());
        let before = keeper.believed;
        keeper.take(&mut places, message, now, trusted, &choices::now());
        for (name, day, before) in [(SURE, keeper.believed.sure, before.sure), (LOOKED, keeper.believed.looked, before.looked)] {
            if day != before {
                let _ = crate::save_number(name, day.unwrap_or(0) as u32);
            }
        }
    }
}

/// What the mover is to do.
struct Job {
    /// The day for which the days are tidied, or none for a look at the places alone.
    today: Option<i64>,
    choices: Choices,
    believed: Believed,
    /// The day that is being written, which can be a later one before the job is done.
    written: Arc<AtomicI64>,
}

struct Moved {
    places: Option<Places>,
    /// The day for which all was tidied, and whether that is done.
    tidied: Option<(i64, bool)>,
    believed: Believed,
}

/// Takes care of the days that are over, on a thread of its own. Their place can be a stick or a share that gives no answer, or a
/// slow one, and today's log goes on beside it.
struct Mover {
    ask: Sender<Job>,
    told: Receiver<Moved>,
    busy: bool,
    /// The choices have changed since the last job began.
    changed: bool,
    written: Arc<AtomicI64>,
}

impl Mover {
    fn start(mut work: impl FnMut(Job) -> Moved + Send + 'static) -> Mover {
        let (ask, asked) = channel();
        let (tell, told) = channel();
        std::thread::spawn(move || {
            #[cfg(windows)]
            unsafe {
                let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            }
            for job in asked {
                if tell.send(work(job)).is_err() {
                    return;
                }
            }
        });
        Mover { ask, told, busy: false, changed: false, written: Arc::new(AtomicI64::new(i64::MIN)) }
    }

    fn send(&mut self, today: Option<i64>, choices: &Choices, believed: Believed) {
        self.busy = self.ask.send(Job { today, choices: *choices, believed, written: self.written.clone() }).is_ok();
        self.changed = false;
    }

    fn back(&mut self) -> Option<Moved> {
        let moved = self.told.try_recv().ok()?;
        self.busy = false;
        Some(moved)
    }
}

/// The mover's work. The archive's place may have changed: by Settings, with a new name for the computer, or with another
/// folder for Documents. So it is looked up afresh before the days are tidied.
fn put_in_order(job: Job) -> Moved {
    let (mut places, mut believed) = (places(), job.believed);
    let tidied = job.today.map(|today| {
        let Some(places) = &mut places else { return (today, false) };
        #[cfg(windows)]
        crate::archive::remember(places, job.choices.log);
        #[cfg(windows)]
        let moving = places.before.clone();
        // By the choices as they are once the days have moved: a longer time that was chosen meanwhile keeps its days.
        let done = tidy_beside(places, today, &|| job.written.load(Ordering::SeqCst), &choices::now, &mut believed);
        #[cfg(windows)]
        if places.before != moving {
            crate::archive::remember(places, job.choices.log);
        }
        (today, done)
    });
    #[cfg(windows)]
    if let (Some(places), None) = (&places, &tidied) {
        crate::archive::remember(places, job.choices.log);
    }
    Moved { places, tidied, believed }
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

/// The day by which old days are deleted. A clock that is some days or a year ahead looks the same as a computer that was
/// off for as long. So a day counts only if the day before it was seen too: it is finished in the log, or the days were
/// looked at then. If not, only what was due when they were last looked at goes, and the rest a day later. And of two days
/// that were seen the earlier one counts, since a clock that is one day ahead has seen the day before it as well.
#[derive(Clone, Copy, Default, PartialEq, Debug)]
struct Believed {
    /// The day on which the days were last looked at.
    looked: Option<i64>,
    /// The day that counts; none while there is none.
    sure: Option<i64>,
}

impl Believed {
    fn look(&mut self, today: i64, finished: impl Fn(i64) -> bool) -> Option<i64> {
        if finished(today - 1) || self.looked == Some(today - 1) {
            self.sure = Some(today - 1);
        } else if self.looked != Some(today) {
            self.sure = self.looked.filter(|day| *day < today);
        }
        self.looked = Some(today);
        self.sure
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
    believed: Believed,
    /// An other computer's new name, kept back until the row in hand is written: that row is the old computer's.
    named: [Option<Option<String>>; OTHERS],
    diary: crate::book::Keeper,
    /// Without one the days are tidied here.
    mover: Option<Mover>,
}

impl Keeper {
    fn new(trust: Trust) -> Keeper {
        Keeper { trust, log: Log::default(), gathered: Gathered::default(), tidied: None, again: 0, believed: Believed::default(), named: Default::default(), diary: Default::default(), mover: None }
    }

    /// Whether the days are to be tidied now.
    fn due(&self, now: i64, trusted: Duration) -> bool {
        let free = self.mover.as_ref().is_none_or(|m| !m.busy);
        free && self.tidied != Some(day_of(now)) && trusted >= SETTLE && (now - self.again).abs() >= TRY_AGAIN
    }

    /// Takes what the mover has done since. Whatever was chosen meanwhile is still to be done.
    fn moved(&mut self, places: &mut Places, now: i64) {
        let Some(mover) = &mut self.mover else { return };
        // Known to the mover before anything of a new day is written.
        mover.written.store(day_of(now), Ordering::SeqCst);
        let Some(moved) = mover.back() else { return };
        *places = moved.places.unwrap_or(places.clone());
        self.believed = moved.believed;
        if let Some((day, done)) = moved.tidied.filter(|_| !mover.changed) {
            (self.tidied, self.again) = (done.then_some(day), if done { 0 } else { now });
        }
    }

    fn take(&mut self, places: &mut Places, message: Option<Message>, now: i64, trusted: Duration, choices: &Choices) {
        self.moved(places, now);
        match message {
            Some(Message::Second(second)) if choices.log => {
                if let Some((at, row, power)) = self.gathered.add(&second) {
                    for (about, from) in power {
                        self.log.known[about.index()] = Some(from.word().to_string());
                    }
                    self.log.add(&places.own, at, &row, choices.names);
                }
                self.take_names();
            }
            Some(Message::Second(_)) => {
                self.gathered = Gathered::default();
                self.log.writer = None;
                self.diary.close();
                self.take_names();
            }
            Some(Message::Diary(at, seen)) if choices.log => {
                self.diary.look(places, &seen, at, trusted >= Duration::from_secs(60));
                return;
            }
            // On Windows nothing else comes while the log is off, and the days that are there still have their time.
            Some(Message::Diary(..)) => {}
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
                if let Some(mover) = &mut self.mover {
                    mover.changed = true;
                }
            }
            None => {}
        }
        let today = day_of(now);
        if self.due(now, trusted) {
            // Days that are over are packed and their lists deleted, so none may be open for writing.
            self.log.writer = None;
            if let Some(mover) = &mut self.mover {
                mover.send(Some(today), choices, self.believed);
                return;
            }
            let done = tidy(places, today, choices, &mut self.believed);
            self.tidied = done.then_some(today);
            self.again = if done { 0 } else { now };
        } else if let Some(mover) = self.mover.as_mut().filter(|m| m.changed && !m.busy) {
            // It is too early to tidy. The places are looked at all the same, so that none that holds days is forgotten.
            mover.send(None, choices, self.believed);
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

struct Log {
    writer: Option<Writer>,
    known: [Option<String>; About::COUNT],
    net: bool,
    net_next: i64,
    /// The connection that is known was read with the networks' names.
    net_named: bool,
    /// What gives the connection's words, or none while a driver does not answer.
    net_from: fn(bool) -> Option<Option<String>>,
}

/// A text for each thing that notes tell of, or none yet.
fn nothing_known() -> [Option<String>; About::COUNT] {
    std::array::from_fn(|_| None)
}

impl Default for Log {
    fn default() -> Log {
        Log { writer: None, known: nothing_known(), net: false, net_next: 0, net_named: false, net_from: crate::aside::connection }
    }
}

impl Log {
    fn add(&mut self, folder: &Path, at: i64, row: &Row, names: bool) {
        if self.known[About::Cpu.index()].is_none() {
            self.known[About::Cpu.index()] = detail::processor();
            self.known[About::Ram.index()] = detail::memory();
        }
        // A name that the person has just turned off is not written once more while Windows gives no answer without it.
        if !self.net || self.net_named && !names {
            self.known[About::Net.index()] = None;
            self.net_next = 0;
        }
        if self.net && (at >= self.net_next || at + LOOK_AT_NET < self.net_next) {
            // Without an answer the last known one stands, and it is asked for again with the next row.
            if let Some(now) = (self.net_from)(names) {
                self.known[About::Net.index()] = now;
                self.net_named = names;
                self.net_next = at + LOOK_AT_NET;
            }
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
    fn add(&mut self, second: &Second) -> Option<(i64, Row, Vec<(About, From)>)> {
        let slot = second.at.div_euclid(STEP);
        let full = match self.slot {
            Some(before) if before != slot => Some((before * STEP, row_of(&self.seconds), powers(&self.seconds))),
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

/// How the watts in a row were made, for each computer that has any: the least sure way of its seconds.
fn powers(seconds: &[Second]) -> Vec<(About, From)> {
    let least = |pick: &dyn Fn(&Second) -> Option<Draw>| seconds.iter().filter_map(pick).map(|d| d.from).max();
    let mine = least(&|s| s.power).map(|f| (About::Power, f));
    mine.into_iter().chain((0..OTHERS).filter_map(|k| Some((About::OtherPower(k as u8), least(&|s| s.other[k].power)?)))).collect()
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
    row[WATTS] = column(&|s| s.power.map(|p| p.watts), from_watts).0;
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
        row[at(O_WATTS)] = column(&|s| s.other[k].power.map(|p| p.watts), from_watts).0;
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
        let aside = readable_aside(folder, day);
        let path = path(folder, day, WRITING);
        let mut held = None;
        let mut older = false;
        let mut sound = 0;
        // A day begun by an older version is written out again in this version's form before rows are added.
        if path.exists() {
            let before = read_file(&path)?;
            match Day::read(&before) {
                Some((read, length)) if read.day == day => {
                    // What a stop in the middle of an entry leaves is cut off below. More than that is damage with rows behind
                    // it, and those are kept, though not shown.
                    if before[length..].iter().rposition(|b| *b != 0).is_some_and(|last| last >= TORN) {
                        copy_aside(&path)?;
                    }
                    sound = length as u64;
                    older = Day::is_older(&before);
                    held = Some(read);
                }
                // Not ours to read, perhaps from a newer version. It is set aside, not written over.
                _ if before.iter().any(|b| *b != 0) => set_aside(&path)?,
                _ => {}
            }
        }
        if older || !aside.is_empty() {
            let whole = joined(held.unwrap_or_else(|| Day::new(day)), &aside);
            let list = whole.list();
            // Written beside it and swapped in whole, so a kill, a power cut or a full disk leaves the older form in place
            // rather than half a day.
            let new = path.with_extension(format!("{WRITING}.new"));
            let written = File::create(&new).and_then(|mut f| f.write_all(&list).and_then(|_| f.sync_all()));
            if written.is_err() || fs::rename(&new, &path).is_err() {
                let _ = fs::remove_file(&new);
                return None;
            }
            sound = list.len() as u64;
            held = Some(whole);
            for (file, _) in aside {
                let _ = fs::remove_file(file);
            }
        }
        let mut said = nothing_known();
        for note in held.iter().flat_map(|d| &d.notes) {
            said[note.about.index()] = Some(note.text.clone());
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
    fs::rename(path, free_aside(path)?).ok()
}

/// The same for a copy of it.
fn copy_aside(path: &Path) -> Option<()> {
    let free = free_aside(path)?;
    let copied = fs::copy(path, &free).is_ok();
    if !copied {
        // A full disk leaves a part of it, and this is tried again with every row.
        let _ = fs::remove_file(free);
    }
    copied.then_some(())
}

fn free_aside(path: &Path) -> Option<PathBuf> {
    let names = (1..100).map(|i| if i == 1 { UNREAD.to_string() } else { format!("{UNREAD}{i}") });
    names.map(|n| path.with_extension(n)).find(|p| !p.exists())
}

/// The files of a day that were set aside and that this version can read to their end: an earlier version, gone back to for
/// a while, does that with a day of this one's.
fn readable_aside(folder: &Path, day: i64) -> Vec<(PathBuf, Day)> {
    let aside = files(folder).into_iter().filter(|f| f.0 == day && f.1 == UNREAD);
    aside
        .filter_map(|(_, _, file)| {
            let bytes = read_file(&file)?;
            let (read, sound) = Day::read(&bytes).filter(|d| d.0.day == day)?;
            // One that is damaged further on is kept for that part.
            bytes[sound..].iter().all(|b| *b == 0).then_some((file, read))
        })
        .collect()
}

/// A day with the rows of others that it does not have itself.
fn joined(day: Day, others: &[(PathBuf, Day)]) -> Day {
    others.iter().fold(day, |day, (_, other)| {
        let mut whole = other.clone();
        whole.add(day);
        whole
    })
}

/// Puts what was set aside of a finished day back into it. The files are deleted only after the day has been written and read
/// back.
fn take_back(folder: &Path, day: i64) -> Option<()> {
    let _alone = Alone::wait()?;
    let aside = readable_aside(folder, day);
    if aside.is_empty() {
        return Some(());
    }
    let done = path(folder, day, DONE);
    let held = if done.try_exists().ok()? { read_one(&done, day)? } else { Day::new(day) };
    store(folder, day, &joined(held, &aside))?;
    aside.into_iter().try_for_each(|(file, _)| fs::remove_file(file)).ok()
}

fn path(folder: &Path, day: i64, kind: &str) -> PathBuf {
    folder.join(dates::write(day)).with_extension(kind)
}

#[cfg(test)]
thread_local! {
    /// How many files of the log were read.
    static READS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

fn read_file(path: &Path) -> Option<Vec<u8>> {
    #[cfg(test)]
    READS.set(READS.get() + path.exists() as usize);
    let length = fs::metadata(path).ok()?.len();
    if length > LARGEST {
        return None;
    }
    fs::read(path).ok()
}

/// The files in a folder that belong to the log, by the day in their name.
fn files(folder: &Path) -> Vec<(i64, &'static str, PathBuf)> {
    fs::read_dir(folder).map(|entries| known_among(entries.flatten())).unwrap_or_default()
}

/// Those among a folder's entries that belong to the log.
fn known_among(entries: impl Iterator<Item = fs::DirEntry>) -> Vec<(i64, &'static str, PathBuf)> {
    let mut found: Vec<_> = entries
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .filter_map(|e| {
            let path = e.path();
            if let Some(day) = path.file_name().and_then(|n| n.to_str()).and_then(crate::diary::day_in) {
                return Some((day, DIARY, path));
            }
            let day = dates::read(path.file_stem()?.to_str()?)?;
            let kind = path.extension()?.to_str()?;
            let kind = if kind.starts_with(UNREAD) { UNREAD } else { kind };
            let kind = [WRITING, DONE, PART, LEAVING, UNREAD].into_iter().find(|k| *k == kind)?;
            Some((day, kind, path))
        })
        .collect();
    found.sort();
    found
}

/// Whether a file that `files` found is the log's own. No other program gives a file the endings of the days. A diary is a text
/// file with a date for its name, which a person can have too in a folder of theirs, so it is asked itself. None if it cannot be
/// read: then nobody knows.
fn is_ours(file: &(i64, &'static str, PathBuf)) -> Option<bool> {
    if file.1 == DIARY { crate::diary::is_ours(&file.2) } else { Some(true) }
}

/// Whether a folder may be there and does not say what is in it, as when its rights were changed. It is not an empty one.
fn unlisted(folder: &Path) -> bool {
    fs::read_dir(folder).is_err_and(|why| why.kind() != std::io::ErrorKind::NotFound)
}

/// Whether anything in a folder is the log's own, or may be.
fn holds(folder: &Path) -> bool {
    unlisted(folder) || files(folder).iter().any(|f| is_ours(f) != Some(false))
}

/// Deletes a file that `files` found, if it is the log's own. Says whether nothing of the log is left of it.
fn end(file: (i64, &'static str, PathBuf)) -> bool {
    match is_ours(&file) {
        Some(true) => fs::remove_file(file.2).is_ok(),
        ours => ours == Some(false),
    }
}

/// Packs the days that are over, takes them to the archive, and deletes those past their time. Says whether that is all
/// done; a day that could not be taken to the archive yet stays where it is.
fn tidy(places: &mut Places, today: i64, choices: &Choices, believed: &mut Believed) -> bool {
    tidy_beside(places, today, &|| today, &|| *choices, believed)
}

/// The same while another thread goes on writing. `written` gives the day that it writes: after midnight that is no longer
/// `today`. It is asked after each look at the files, and that thread says it before it makes one.
fn tidy_beside(places: &mut Places, today: i64, written: &dyn Fn() -> i64, chosen: &dyn Fn() -> Choices, believed: &mut Believed) -> bool {
    let stays = |day: i64| day == today || day == written();
    for (day, kind, _) in files(&places.own) {
        if kind == WRITING && !stays(day) {
            let _ = finish(&places.own, day);
        }
    }
    let aside: std::collections::BTreeSet<i64> = files(&places.own).into_iter().filter(|f| f.1 == UNREAD && !stays(f.0)).map(|f| f.0).collect();
    for day in aside {
        let _ = take_back(&places.own, day);
    }
    // With the log off, the days of an older version stay where they are. They go to Documents, where a service may copy them,
    // only once the person has switched the log on. Days that are in an archive already follow it to a new place all the same.
    #[cfg(windows)]
    let stay = !chosen().log && places.before.is_empty() && places.archive.as_ref().is_some_and(|a| !crate::archive::is_chosen() && !crate::archive::was_used(a));
    #[cfg(not(windows))]
    let stay = false;
    let done = stay || gather(places, &stays);
    let finished: std::collections::BTreeSet<i64> = places.files().into_iter().filter(|f| f.1 == DONE).map(|f| f.0).collect();
    let sure = believed.look(today, |day| finished.contains(&day));
    let choices = chosen();
    if !choices.decided {
        return done;
    }
    let Some(kept_from) = sure.map(|day| choices.kept_from(day)) else { return done };
    for file in places.files().into_iter().filter(|f| f.0 < kept_from && f.1 != WRITING) {
        end(file);
    }
    done
}

/// Takes every finished day to the archive, and forgets the places the archive had before once nothing is left there.
/// The diary of a day that `stays` is left where it is written. Says whether all of it is done.
fn gather(places: &mut Places, stays: &dyn Fn(i64) -> bool) -> bool {
    let to = places.archive.clone().unwrap_or_else(|| places.own.clone());
    // On a drive that is away, or in whose place another one is, no folder is made: the days wait.
    if !can_be_there(&to) {
        return false;
    }
    let sources = [places.own.join(OLD_ARCHIVE), places.own.clone()];
    #[cfg(windows)]
    if places.archive.is_some() {
        let finished = |f: &PathBuf| files(f).iter().any(|f| matches!(f.1, DONE | LEAVING) || f.1 == DIARY && !stays(f.0) && is_ours(f) != Some(false));
        if sources.iter().chain(&places.before).any(finished) && !crate::archive::about_to_use(&to) {
            return false;
        }
    }
    let mut done = true;
    for from in sources {
        done &= empty(&from, &to, &|day| from == places.own && stays(day));
        if from != places.own {
            let _ = fs::remove_dir(from);
        }
    }
    places.before.retain(|from| {
        // One on a drive that is not there now keeps its days until it is back.
        done &= can_be_there(from) && !unlisted(from) && empty(from, &to, &|_| false);
        // Its drive is there without it: whatever it held is gone, and nothing is to be waited for.
        #[cfg(windows)]
        if crate::archive::is_gone(from) {
            return false;
        }
        if !from.exists() || holds(from) {
            return true;
        }
        leave(from);
        false
    });
    done
}

/// Takes the finished days in a folder to another. Says whether none has to wait; one that is no day this version can
/// read stays where it is, and nothing waits for it. The diary of a day that `stays` is left there.
fn empty(from: &Path, to: &Path, stays: &dyn Fn(i64) -> bool) -> bool {
    let same = |a: &Path, b: &Path| a == b || fs::canonicalize(a).is_ok_and(|a| fs::canonicalize(b).is_ok_and(|b| a == b));
    if same(from, to) {
        return true;
    }
    let mut done = true;
    for (day, kind, path) in files(from).into_iter().filter(|f| matches!(f.1, DONE | LEAVING) || f.1 == DIARY && !stays(f.0)) {
        let Some(_alone) = Alone::wait() else { return false };
        // The drive can go, and another take its place, between two days.
        if !can_be_there(to) {
            return false;
        }
        if kind == DIARY {
            // A person's own file stays where it is, and nothing waits for it.
            if crate::diary::is_ours(&path) == Some(false) {
                continue;
            }
            done &= crate::diary::bring(&path, day, to).is_some();
            #[cfg(windows)]
            crate::archive::claim(to);
            continue;
        }
        done &= match read_file(&path) {
            Some(bytes) => match Day::read(&bytes).map(|d| d.0).filter(|d| d.day == day) {
                Some(mine) => bring(&path, mine, to).is_some(),
                None => true,
            },
            None => false,
        };
    }
    done
}

/// Takes one packed day to a folder, joined to what that folder has of the same day. The file here is deleted only
/// after the one there has been read back while this one was out of the way, so that nothing is lost even if both are
/// the same file by two names.
fn bring(file: &Path, mine: Day, to: &Path) -> Option<()> {
    let day = mine.day;
    fs::create_dir_all(to).ok()?;
    #[cfg(windows)]
    crate::archive::claim(to);
    let there = path(to, day, DONE);
    let held = if there.try_exists().ok()? { Some(read_one(&there, day)?) } else { None };
    let whole = match held.clone() {
        Some(mut held) => {
            held.add(mine);
            held
        }
        None => mine,
    };
    if held.as_ref() != Some(&whole) {
        store(to, day, &whole)?;
    }
    let left = file.with_extension(LEAVING);
    if left != file {
        if left.try_exists().ok()? {
            return None;
        }
        fs::rename(file, &left).ok()?;
    }
    if read_one(&there, day).as_ref() != Some(&whole) {
        if left != file {
            let _ = fs::rename(&left, file);
        }
        return None;
    }
    fs::remove_file(left).ok()?;
    // This folder was being emptied once, and a cut left its own copy of the day. It goes if all of it is in the day.
    let old = path(to, day, LEAVING);
    if let Some(rest) = read_one(&old, day) {
        let mut both = rest;
        both.add(whole.clone());
        if both == whole {
            let _ = fs::remove_file(old);
        }
    }
    Some(())
}

/// The list is deleted only after the packed file has been read back from the disk and found to be the same.
fn finish(folder: &Path, day: i64) -> Option<()> {
    let _alone = Alone::wait()?;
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
    store(folder, day, &whole)?;
    // What could not be read in the list is kept too.
    if blank(&bytes[sound..]) {
        fs::remove_file(list).ok()
    } else {
        set_aside(&list)
    }
}

/// Writes a packed day beside its place, reads it back from the disk, and only then puts it there.
fn store(folder: &Path, day: i64, whole: &Day) -> Option<()> {
    let part = path(folder, day, PART);
    let write = || {
        let mut file = File::create(&part).ok()?;
        file.write_all(&whole.pack()).ok()?;
        file.sync_all().ok()?;
        drop(file);
        (read_one(&part, day)? == *whole).then_some(())?;
        fs::rename(&part, path(folder, day, DONE)).ok()
    };
    let written = write();
    if written.is_none() {
        let _ = fs::remove_file(&part);
    }
    written
}

fn read_one(path: &Path, day: i64) -> Option<Day> {
    Day::read(&read_file(path)?).map(|d| d.0).filter(|d| d.day == day)
}

/// Every day there is something to show for, in order.
pub fn days(places: &Places) -> Vec<i64> {
    let mut days: Vec<i64> = places.files().into_iter().filter(|f| matches!(f.1, WRITING | DONE | LEAVING)).map(|f| f.0).collect();
    days.sort_unstable();
    days.dedup();
    days
}

/// What the disk holds of a day: the kind, the length and the last change of each of its files. A reader that keeps this with
/// what it read sees by it that the day is another one now: it grew, was packed, came together with a part from elsewhere, or
/// was moved. No clock is asked, so midnight, a sleep and a clock that is set change nothing.
#[cfg(windows)]
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Mark(Vec<(&'static str, u64, Option<std::time::SystemTime>)>);

/// Every day there is something to show for, in order, with its mark, and whether every folder could be looked through.
#[cfg(windows)]
pub fn marked_days(places: &Places) -> (Vec<(i64, Mark)>, bool) {
    let (mut days, mut whole) = (std::collections::BTreeMap::<i64, Mark>::new(), true);
    // The archive last, as in `files`.
    let archive = places.archive.iter();
    for folder in places.all().iter().filter(|f| places.archive.as_ref() != Some(*f)).chain(archive) {
        let entries = match fs::read_dir(folder) {
            Ok(entries) => entries,
            Err(e) => {
                whole &= e.kind() == std::io::ErrorKind::NotFound;
                continue;
            }
        };
        let mut known = std::collections::HashMap::new();
        let entries = entries.filter_map(|e| e.map_err(|_| whole = false).ok()).inspect(|e| {
            known.insert(e.path(), e.metadata().ok());
        });
        for (day, kind, path) in known_among(entries).into_iter().filter(|f| matches!(f.1, WRITING | DONE | LEAVING)) {
            // Windows' list of a folder can be behind for a file that is being written.
            let about = if kind == WRITING { fs::metadata(&path).ok() } else { known.remove(&path).flatten() };
            days.entry(day).or_default().0.push((kind, about.as_ref().map_or(0, |a| a.len()), about.and_then(|a| a.modified().ok())));
        }
    }
    days.values_mut().for_each(|m| m.0.sort());
    (days.into_iter().collect(), whole)
}

/// How many days a graph's reader has in hand at once, each on a thread of its own and with about 2 MB: half the
/// processor's threads at most, so that the computer stays quick while a year is read.
pub fn at_once() -> usize {
    std::thread::available_parallelism().map_or(1, |n| (n.get() / 2).clamp(1, 4))
}

/// What is known of a day, from every place that has some of it, and whether that is all: false when a file of the day
/// is there and cannot be read now, kept online only while the computer is offline, or held by another program. Such a
/// day is not one on which nothing was logged. Each file is read once for both.
///
/// The files are read in the order in which a day goes: from the list to the packed day, and from there to the archive. So a
/// day that moves meanwhile is seen twice and not missed.
pub fn read_whole(places: &Places, day: i64) -> (Option<Day>, bool) {
    let folders = places.all();
    let stage = |folder: &PathBuf| if places.archive.as_ref() == Some(folder) { 2 } else { 1 };
    let packed = folders.iter().flat_map(|f| [LEAVING, DONE].map(|kind| (stage(f), path(f, day, kind))));
    // In the order in which they are put together: what counts most comes last.
    let files: Vec<(i32, PathBuf)> = packed.chain([(0, path(&places.own, day, WRITING))]).collect();
    let mut parts: Vec<Option<Day>> = vec![None; files.len()];
    let mut all = true;
    for now in 0..=2 {
        for (part, (_, file)) in parts.iter_mut().zip(&files).filter(|(_, f)| f.0 == now) {
            *part = read_one(file, day);
            all &= part.is_some() || !file.exists();
        }
    }
    let whole = parts.into_iter().flatten().reduce(|mut whole, more| {
        whole.add(more);
        whole
    });
    (whole, all)
}

/// What is known of a day, whether that is all or not.
#[cfg(any(unix, test))]
pub fn read_day(places: &Places, day: i64) -> Option<Day> {
    read_whole(places, day).0
}

/// Whether a folder that holds days is away, so that nothing says which days those are.
pub fn some_away(places: &Places) -> bool {
    places.some_away()
}

/// Every file of the diary, with its day. A day on its way to the archive can be there twice.
pub fn diaries(places: &Places) -> Vec<(i64, PathBuf)> {
    places.files().into_iter().filter(|f| f.1 == DIARY).map(|f| (f.0, f.2)).collect()
}

/// When the last row of the log was written, as far as the days that are still being written say.
pub fn last_row(own: &Path) -> Option<i64> {
    let (day, _, file) = files(own).into_iter().filter(|f| f.1 == WRITING).next_back()?;
    let read = read_one(&file, day)?;
    let row = read.rows.iter().rposition(Option::is_some)? as i64;
    Some(day * DAY_SECONDS + (row + 1) * STEP)
}

/// How many days would be deleted as soon as these choices are saved.
pub fn would_delete(places: &Places, choices: &Choices) -> usize {
    let kept_from = choices.kept_from(day_of(dates::now()));
    days(places).into_iter().filter(|d| *d < kept_from).count()
}

fn bytes(files: impl Iterator<Item = (i64, &'static str, PathBuf)>) -> u64 {
    files.filter_map(|f| fs::metadata(f.2).ok()).map(|m| m.len()).sum()
}

/// Bytes in finished days, wherever they are.
pub fn archive_size(places: &Places) -> u64 {
    let today = day_of(dates::now());
    bytes(places.files().into_iter().filter(|f| f.1 != WRITING && !(f.1 == DIARY && f.0 >= today)))
}

/// Bytes in all of the log.
pub fn size(places: &Places) -> u64 {
    bytes(places.files().into_iter())
}

/// Deletes every finished day, also one that is not packed yet: all but `today`'s part. Says whether all of them are
/// gone; those on a drive that is not there now are not.
pub fn clear_archive(places: &Places, today: i64) -> bool {
    let Some(_alone) = Alone::wait() else { return false };
    let gone = places.files().into_iter().filter(|f| !matches!(f.1, WRITING | DIARY) || f.0 != today).fold(true, |gone, f| end(f) && gone);
    let others: Vec<PathBuf> = places.all().into_iter().filter(|f| *f != places.own).collect();
    let gone = others.iter().flat_map(|f| begun(f)).fold(gone, |gone, f| fs::remove_file(f).is_ok() && gone);
    others.iter().for_each(|folder| leave(folder));
    let gone = gone && !places.some_away();
    #[cfg(windows)]
    if gone {
        crate::archive::none_left();
    }
    gone
}

/// Deletes the log's own files, and the folders if nothing else is in them. Says whether all of them are gone.
pub fn delete_all(places: &Places) -> bool {
    let Some(_alone) = Alone::wait() else { return false };
    let gone = places.files().into_iter().fold(true, |gone, f| end(f) && gone);
    let gone = places.all().iter().flat_map(|f| begun(f)).fold(gone, |gone, f| fs::remove_file(f).is_ok() && gone);
    for folder in places.all() {
        leave(&folder);
    }
    gone && !places.some_away()
}

/// What a cut left of a day that was being written again in this version's form, or of a day's diary on its way here. The day
/// itself is beside it, and the diary where it came from.
fn begun(folder: &Path) -> Vec<PathBuf> {
    let new = format!(".{WRITING}.new");
    let is_one = |f: &PathBuf| f.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.strip_suffix(&new).is_some_and(|day| dates::read(day).is_some()) || crate::diary::is_begun(n));
    fs::read_dir(folder).into_iter().flatten().flatten().map(|e| e.path()).filter(|f| is_one(f) && f.is_file()).collect()
}

/// The folders that days are left in, also those that have held some and cannot be looked into now.
#[cfg(windows)]
pub fn left_in(places: &Places) -> Vec<PathBuf> {
    let holds = |f: &PathBuf| holds(f) || !begun(f).is_empty() || f.exists() && fs::read_dir(f).is_err();
    places.all().into_iter().filter(|f| holds(f) || places.away().any(|away| away == f)).collect()
}

/// Takes all of the log to the archive, today's part of it too, for when the program is about to go.
pub fn put_all_away(places: &mut Places) -> bool {
    let mut packed = true;
    for (day, kind, _) in files(&places.own) {
        packed &= kind != WRITING || finish(&places.own, day).is_some();
    }
    gather(places, &|_| false) && packed
}

/// Removes a folder of the log and the program's own one above it, if nothing is left in them.
fn leave(folder: &Path) {
    if !holds(folder) {
        begun(folder).into_iter().for_each(|f| drop(fs::remove_file(f)));
        #[cfg(windows)]
        crate::archive::give_up(folder);
    }
    let _ = fs::remove_dir(folder);
    // A folder above that is the person's own stays, empty or not. On Linux the log is in Logs, in a folder of the program's own.
    let ours = |above: &&Path| above.ends_with("Taskbar System HUD") || cfg!(unix) && folder.ends_with("Logs");
    if let Some(above) = folder.parent().filter(ours) {
        let _ = fs::remove_dir(above);
    }
}

/// Whether days of a version before 1.2.0 are in the program's own folder. One from 1.2.0 on leaves no more than the last day
/// there, since the others go to the archive.
#[cfg(windows)]
pub fn older_days(own: &Path, today: i64) -> bool {
    let of = |folder: &Path| files(folder).into_iter().filter(|f| matches!(f.1, WRITING | DONE | LEAVING) && f.0 != today).map(|f| f.0).collect::<std::collections::BTreeSet<_>>();
    of(own).len() > 1 || !of(&own.join(OLD_ARCHIVE)).is_empty()
}

/// Whether finished days wait in the program's own folder.
#[cfg(windows)]
pub fn waiting(places: &Places) -> bool {
    places.archive.is_some() && files(&places.own).iter().any(|f| matches!(f.1, DONE | LEAVING))
}

/// Whether a folder is known to hold any of a log.
#[cfg(windows)]
pub fn has_days(folder: &Path) -> bool {
    files(folder).iter().any(|f| is_ours(f) == Some(true))
}

/// Whether the drive or share a folder is on is there, so that a folder which is missing really is gone.
pub fn can_be_there(folder: &Path) -> bool {
    #[cfg(windows)]
    if crate::archive::on_another_drive(folder) {
        return false;
    }
    folder.exists() || folder.ancestors().last().is_some_and(Path::exists)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::choices::Term;

    const ROW_TAG: u8 = 1;
    /// The choices of a person who has the log on, for the tests about where its days go.
    const ON: Choices = Choices { log: true, ..Choices::FIRST };

    fn place(name: &str) -> PathBuf {
        let above = std::env::temp_dir().join(format!("hud-log-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&above);
        above.join("Logs")
    }

    fn at(folder: &Path) -> Places {
        Places::only(folder.into())
    }

    fn second(at: i64, cpu: f64) -> Second {
        Second { at, cpu: Some(cpu), ..Default::default() }
    }

    fn known(net: &str) -> [Option<String>; About::COUNT] {
        let mut known = nothing_known();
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
        let (at, row, _) = g.add(&Second { at: 1010, ..Default::default() }).unwrap();
        assert_eq!((at, row[CPU], row[CPU_MOST], row[GPU]), (1000, 90, 180, NONE));
        // After a sleep the row in hand is written for the time it belongs to.
        assert_eq!(g.add(&second(90_000, 1.0)).unwrap(), (1010, EMPTY, Vec::new()));
    }

    /// The watts of this computer and of others are in the row, each with a note on how they were made, written when it
    /// changes. A row made in two ways counts as the less sure one.
    #[test]
    fn the_watts_are_logged_with_how_they_were_made() {
        let folder = place("watts");
        let mut places = at(&folder);
        let mut keeper = Keeper::new(Trust::new(0));
        let choices = Choices { log: true, ..Choices::FIRST };
        let from = |i: i64| match i {
            0..=14 => From::Whole,
            15..=39 => From::Chips,
            _ => From::Load,
        };
        let day = 100;
        for i in 0..61 {
            let mut s = second(day * DAY_SECONDS + i, 20.0);
            s.power = Some(Draw { watts: 40.0 + (i % 10) as f64, from: from(i) }).filter(|_| i < 50);
            s.other[3].power = Some(Draw { watts: 900.0, from: From::Chips });
            keeper.take(&mut places, Some(Message::Second(s)), day * DAY_SECONDS + i, Duration::ZERO, &choices);
        }
        drop(keeper);
        let read = read_day(&places, day).unwrap();
        let watts = |r: usize| to_watts(read.rows[r].unwrap()[WATTS]);
        assert!((0..5).all(|r| (watts(r) / 44.5 - 1.0).abs() < 0.02), "{}", watts(0));
        assert_eq!(read.rows[5].unwrap()[WATTS], NONE);
        assert!((to_watts(read.rows[5].unwrap()[other_column(3, O_WATTS)]) / 900.0 - 1.0).abs() < 0.02);
        let notes = |about| read.notes.iter().filter(|n| n.about == about).map(|n| (n.row, n.text.as_str())).collect::<Vec<_>>();
        assert_eq!(notes(About::Power), [(0, "whole"), (1, "chips"), (4, "load")]);
        assert_eq!(notes(About::OtherPower(3)), [(0, "chips")]);
        delete_all(&places);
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
        let day = read_day(&at(&folder), 100).unwrap();
        let rows = [2, 3, 4, 9].map(|r| day.rows[r].map(|r: Row| r[0]));
        assert_eq!(rows, [Some(1), Some(2), Some(3), None]);
        let notes: Vec<_> = day.notes.iter().map(|n| (n.row, n.text.as_str())).collect();
        assert_eq!(notes, [(2, "A processor"), (2, "Wi-Fi"), (4, "Ethernet")]);
        drop(w);
        delete_all(&at(&folder));
        assert!(!folder.exists());
        let _ = fs::remove_dir(folder.parent().unwrap());
    }

    #[test]
    fn a_file_that_cannot_be_read_is_set_aside() {
        let folder = place("unread");
        fs::create_dir_all(&folder).unwrap();
        fs::write(path(&folder, 5, WRITING), b"HUDL\x09 from the future").unwrap();
        drop(Writer::open(&folder, 5).unwrap());
        assert!(fs::read(path(&folder, 5, UNREAD)).unwrap().ends_with(b"future"));
        assert!(read_day(&at(&folder), 5).is_some());
        delete_all(&at(&folder));
        assert!(!folder.exists());
    }

    /// Somebody goes back to an earlier version for a while: it sets the days of this one aside and logs on in files of its own.
    /// Once this version runs again, every row is in its day, each once, and nothing is left aside but what cannot be read.
    #[test]
    fn a_day_that_an_earlier_version_set_aside_comes_back() {
        let folder = place("comes-back");
        fs::create_dir_all(&folder).unwrap();
        let mut places = at(&folder);
        let part = |day: i64, rows: std::ops::Range<usize>, cpu: u8, net: &str| {
            let mut d = Day::new(day);
            d.notes.push(Note { row: rows.start as u16, about: About::Net, text: net.into() });
            for r in rows {
                let mut row = EMPTY;
                row[CPU] = cpu;
                d.rows[r] = Some(row);
            }
            d.list()
        };
        let write = |day: i64, kind: &str, bytes: &[u8]| fs::write(path(&folder, day, kind), bytes).unwrap();
        // A finished day: two parts set aside, one that this version cannot read, and what the earlier version logged.
        write(7, "unread", &part(7, 0..100, 1, "Wi-Fi"));
        write(7, "unread2", &part(7, 200..250, 3, "Cable"));
        write(7, "unread3", b"HUDL\x09 from the future");
        write(7, WRITING, &part(7, 99..150, 2, "Cable"));
        // One that has nothing but a part set aside, and one whose part is damaged further on.
        write(5, "unread", &part(5, 0..10, 4, "Cable"));
        let damaged = [part(6, 0..10, 4, "Cable"), b"damage".to_vec()].concat();
        write(6, "unread", &damaged);
        // Today's comes back when the day is opened to go on with it.
        write(9, "unread", &part(9, 0..30, 5, "Wi-Fi"));
        write(9, WRITING, &part(9, 40..50, 6, "Cable"));
        let mut row = EMPTY;
        row[CPU] = 6;
        Writer::open(&folder, 9).unwrap().write(9 * DAY_SECONDS + 50 * STEP, &row, &known("Cable")).unwrap();
        let today = read_day(&places, 9).unwrap();
        assert_eq!(today.rows.iter().flatten().count(), 41);
        assert_eq!(today.notes.iter().filter(|n| n.about == About::Net).map(|n| (n.row, n.text.as_str())).collect::<Vec<_>>(), [(0, "Wi-Fi"), (40, "Cable")]);
        assert!(!path(&folder, 9, UNREAD).exists());
        for _ in 0..2 {
            tidy(&mut places, 9, &Choices { decided: false, ..Choices::FIRST }, &mut Believed::default());
            let count = |day: i64, cpu: u8| read_day(&places, day).map_or(0, |d| d.rows.iter().flatten().filter(|r| r[CPU] == cpu).count());
            assert_eq!([count(7, 1), count(7, 2), count(7, 3), count(5, 4)], [99, 51, 50, 10]);
            let left: Vec<i64> = files(&folder).into_iter().filter(|f| f.1 == UNREAD).map(|f| f.0).collect();
            assert_eq!(left, [6, 7], "the damaged one and the one from the future");
        }
        assert_eq!((fs::read(path(&folder, 6, UNREAD)).unwrap(), path(&folder, 7, "unread3").exists()), (damaged, true));
        delete_all(&places);
    }

    /// A day that an earlier version began (version 1, 13 columns, with notes and a
    /// cut tail) is written out again whole in this build's version (3), and goes on. It also shows that the new form
    /// needs about 6 percent more room than the old file.
    #[test]
    fn a_first_version_day_is_written_again_whole() {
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
        println!("version-1 file {before_len} bytes, version-7 file {} bytes", bytes.len());
        assert_eq!(bytes[4], 7);
        let read = read_day(&at(&folder), day).unwrap();
        assert_eq!(read.rows.iter().flatten().count(), 4001);
        assert!((0..4000).all(|r| read.rows[r].unwrap()[..13] == [(r % 200) as u8; 13] && read.rows[r].unwrap()[PROCESSES] == NONE));
        assert_eq!(read.rows[4000].unwrap()[PROCESSES], from_count(300.0));
        // Notes are kept and not written twice.
        let notes: Vec<_> = read.notes.iter().map(|n| n.text.as_str()).collect();
        assert_eq!(notes, ["A processor", "Wi-Fi"]);
        assert!(!path(&folder, day, WRITING).with_extension("hudnow.new").exists());
        delete_all(&at(&folder));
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
        assert_eq!(fs::read(&file).unwrap()[4], 7);
        delete_all(&at(&folder));
    }

    /// Finished days are packed and old ones end, wherever they are: in the log's own folder alone, or in an archive.
    #[test]
    fn finished_days_are_packed_and_old_ones_end() {
        for apart in [false, true] {
            let folder = place(if apart { "end-apart" } else { "end-own" });
            let mut places = Places { archive: apart.then(|| archive(&folder)), ..at(&folder) };
            write_days(&folder, 90..=100);
            fs::write(folder.join("mine.txt"), b"x").unwrap();
            let choices = Choices { keep: 5, term: Term::Days, decided: true, ..ON };
            assert!(tidy(&mut places, 100, &Choices { decided: false, ..choices }, &mut Believed::default()));
            assert_eq!(days(&places).len(), 11, "nothing ends before somebody chose when");
            for _ in 0..2 {
                assert!(tidy(&mut places, 100, &choices, &mut Believed::default()));
                assert_eq!(days(&places), (94..=100).collect::<Vec<_>>());
            }
            assert_eq!(files(&folder).len(), if apart { 1 } else { 7 });
            assert_eq!(read_day(&places, 91), None);
            assert_eq!(read_day(&places, 95).unwrap().rows[0], Some([95; COLUMNS]));
            assert!(delete_all(&places));
            assert_eq!(days(&places), Vec::<i64>::new());
            assert!(folder.join("mine.txt").exists());
            fs::remove_dir_all(folder.parent().unwrap()).unwrap();
        }
    }

    /// An archive's folder beside a test's log.
    fn archive(folder: &Path) -> PathBuf {
        folder.parent().unwrap().join("Documents").join("Taskbar System HUD").join("PC")
    }

    /// Every day there and whole: each was written with its own number in every column.
    fn all_there(places: &Places, wanted: impl Iterator<Item = i64>) {
        let wanted: Vec<i64> = wanted.collect();
        assert_eq!(days(places), wanted);
        for day in wanted {
            assert_eq!(read_day(places, day).unwrap().rows[0], Some([day as u8; COLUMNS]), "day {day}");
        }
    }

    fn done_in(folder: &Path) -> Vec<i64> {
        files(folder).into_iter().filter(|f| f.1 == DONE).map(|f| f.0).collect()
    }

    fn clean(folder: &Path) {
        fs::remove_dir_all(folder.parent().unwrap()).unwrap();
    }

    /// While an adapter's driver gives no answer the log goes on, with the connection that was known last.
    #[test]
    fn a_connection_without_an_answer_stops_no_log() {
        let folder = place("no-connection");
        let mut keeper = Keeper::new(Trust::new(0));
        let start = 80 * DAY_SECONDS;
        let words: [fn(bool) -> Option<Option<String>>; 3] = [|_| Some(Some("Wi-Fi".into())), |_| None, |_| Some(Some("Ethernet".into()))];
        for (now, part) in (start..start + 301).map(|now| (now, (now - start) as usize / 101)) {
            keeper.log.net_from = words[part];
            keeper.take(&mut at(&folder), Some(Message::Net(true)), now, EVEN, &ON);
            keeper.take(&mut at(&folder), Some(Message::Second(second(now, 5.0))), now, EVEN, &ON);
        }
        drop(keeper);
        let day = read_day(&at(&folder), 80).unwrap();
        assert_eq!(day.rows.iter().flatten().count(), 30);
        let said: Vec<_> = day.notes.iter().filter(|n| n.about == About::Net).map(|n| (n.row, n.text.as_str())).collect();
        assert_eq!(said, [(0, "Wi-Fi"), (20, "Ethernet")]);
        clean(&folder);
    }

    /// The names of networks are switched off while Windows gives no answer without them: the name that is known goes at once, and
    /// a new day begins without it.
    #[test]
    fn a_networks_name_is_not_written_after_it_was_switched_off() {
        let folder = place("no-name");
        let mut keeper = Keeper::new(Trust::new(0));
        keeper.log.net_from = |names| names.then(|| Some("Wi-Fi \u{b7} Home".into()));
        for (day, names) in [(80, true), (81, false)] {
            for now in (0..100).map(|i| day * DAY_SECONDS + i) {
                keeper.take(&mut at(&folder), Some(Message::Net(true)), now, Duration::ZERO, &Choices { names, ..ON });
                keeper.take(&mut at(&folder), Some(Message::Second(second(now, 5.0))), now, Duration::ZERO, &Choices { names, ..ON });
            }
        }
        // Asked with every row, so that an answer without the name comes in as soon as there is one.
        keeper.log.net_from = |names| Some(Some(if names { "Home" } else { "Wi-Fi" }.into()));
        for now in (100..120).map(|i| 81 * DAY_SECONDS + i) {
            keeper.take(&mut at(&folder), Some(Message::Second(second(now, 5.0))), now, Duration::ZERO, &Choices { names: false, ..ON });
        }
        drop(keeper);
        let said = |day| read_day(&at(&folder), day).unwrap().notes.into_iter().filter(|n| n.about == About::Net).map(|n| n.text).collect::<Vec<_>>();
        assert_eq!((said(80), said(81)), (vec!["Wi-Fi \u{b7} Home".to_string()], vec!["Wi-Fi".to_string()]));
        clean(&folder);
    }

    /// The place that finished days go to gives no answer over midnight: both days are written on beside it. It is asked once,
    /// and for the new day once it is back.
    #[test]
    fn the_log_goes_on_while_the_archive_gives_no_answer() {
        let folder = place("mover");
        let gate = Arc::new(std::sync::Mutex::new(()));
        let held = gate.lock().unwrap();
        let (door, (tell, jobs)) = (gate.clone(), channel());
        let mut keeper = Keeper::new(Trust::new(0));
        keeper.mover = Some(Mover::start(move |job| {
            let _ = tell.send(job.today);
            drop(door.lock().unwrap());
            Moved { places: None, tidied: job.today.map(|day| (day, true)), believed: job.believed }
        }));
        let midnight = 90 * DAY_SECONDS;
        for now in midnight - 60..midnight + 60 {
            send(&mut keeper, &folder, now, EVEN, &ON);
        }
        let rows = |day| read_day(&at(&folder), day).unwrap().rows.iter().flatten().count();
        assert_eq!((rows(89), rows(90)), (6, 5));
        assert_eq!(jobs.recv_timeout(Duration::from_secs(20)), Ok(Some(89)));
        assert!(jobs.try_recv().is_err(), "it is asked once");
        drop(held);
        let began = Instant::now();
        while keeper.tidied != Some(90) {
            assert!(began.elapsed() < Duration::from_secs(20));
            send(&mut keeper, &folder, midnight + 60, EVEN, &ON);
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(jobs.try_iter().collect::<Vec<_>>(), [Some(90)]);
        // Choices that change while it works are looked at after it, too early or not.
        keeper.take(&mut at(&folder), Some(Message::Choices), midnight + 61, Duration::ZERO, &ON);
        assert_eq!((jobs.recv_timeout(Duration::from_secs(20)), keeper.tidied), (Ok(None), None));
        drop(keeper);
        clean(&folder);
    }

    /// The day that is being written stays, also where it began after the work on the finished ones did.
    #[test]
    fn a_day_that_begins_meanwhile_is_left_alone() {
        let folder = place("beside");
        let mut places = Places { archive: Some(archive(&folder)), ..at(&folder) };
        write_days(&folder, 5..=7);
        for day in 5..=7 {
            fs::write(folder.join(format!("{}.{DIARY}.txt", dates::write(day))), "").unwrap();
        }
        assert!(tidy_beside(&mut places, 6, &|| 7, &|| ON, &mut Believed::default()));
        assert!(path(&folder, 6, WRITING).exists() && path(&folder, 7, WRITING).exists() && !path(&folder, 5, WRITING).exists());
        assert_eq!(done_in(&archive(&folder)), [5]);
        let left: Vec<i64> = files(&folder).into_iter().filter(|f| f.1 == DIARY).map(|f| f.0).collect();
        assert_eq!(left, [6, 7]);
        clean(&folder);
    }

    /// A folder that is there, as the copy from the Store makes it, is not one that this copy's days went to. With the log off
    /// they stay.
    #[cfg(windows)]
    #[test]
    fn a_folder_that_is_there_takes_no_days_with_the_log_off() {
        let _own = crate::trial::Settings::new("log-off-folder");
        let folder = place("log-off-folder");
        let mut places = Places { archive: Some(archive(&folder)), ..at(&folder) };
        write_days(&folder, 1000..1003);
        fs::create_dir_all(archive(&folder)).unwrap();
        for (on, here) in [(false, 3), (true, 0)] {
            crate::archive::remember(&places, on);
            assert!(tidy(&mut places, 1003, &Choices { log: on, ..Choices::FIRST }, &mut Believed::default()));
            assert_eq!((done_in(&folder).len(), done_in(&archive(&folder)).len()), (here, 3 - here), "{on}");
        }
        clean(&folder);
    }

    /// The days that an older version left stay in the program's own folder while the log is off, and they are a sign of that
    /// version where its choices are gone. They move once the person has switched the log on.
    #[cfg(windows)]
    #[test]
    fn with_the_log_off_the_days_of_an_older_version_stay() {
        let _own = crate::trial::Settings::new("log-off-stays");
        let folder = place("log-off-stays");
        let mut places = Places { archive: Some(archive(&folder)), ..at(&folder) };
        assert!(!older_days(&folder, 1003), "a first installation");
        write_days(&folder, 1000..1003);
        assert!(older_days(&folder, 1003));
        assert!(tidy(&mut places, 1003, &Choices { log: false, ..Choices::FIRST }, &mut Believed::default()));
        assert_eq!((done_in(&folder), archive(&folder).exists()), (vec![1000, 1001, 1002], false));
        assert!(tidy(&mut places, 1003, &Choices { log: true, ..Choices::FIRST }, &mut Believed::default()));
        assert_eq!((done_in(&folder), done_in(&archive(&folder))), (vec![], vec![1000, 1001, 1002]));
        // This version leaves no more than its last day there.
        write_days(&folder, 1003..1004);
        assert!(!older_days(&folder, 1003) && !older_days(&folder, 1005));
        // Once days are there, the next ones go to them, whether the log goes on or not.
        assert!(tidy(&mut places, 1005, &Choices { log: false, ..Choices::FIRST }, &mut Believed::default()));
        assert_eq!((done_in(&folder), done_in(&archive(&folder))), (vec![], vec![1000, 1001, 1002, 1003]));
        clean(&folder);
    }

    /// Days that are in an archive already go to its new place with the log off too, and what waits here goes with them.
    #[cfg(windows)]
    #[test]
    fn with_the_log_off_a_new_place_still_gets_the_days() {
        let _own = crate::trial::Settings::new("log-off-new-place");
        let folder = place("log-off-new-place");
        let (stick, documents) = (folder.parent().unwrap().join("E").join("PC"), archive(&folder));
        write_days(&folder, 1..=3);
        assert!(tidy(&mut Places { archive: Some(stick.clone()), ..at(&folder) }, 4, &ON, &mut Believed::default()));
        write_days(&folder, 4..=4);
        let mut places = Places { archive: Some(documents.clone()), before: vec![stick.clone()], ..at(&folder) };
        assert!(tidy(&mut places, 5, &Choices { log: false, ..ON }, &mut Believed::default()));
        assert_eq!((done_in(&documents), done_in(&folder), stick.exists()), (vec![1, 2, 3, 4], vec![], false));
        clean(&folder);
    }

    /// A folder of a person's own stays, also where they put the days into one named Logs.
    #[cfg(windows)]
    #[test]
    fn the_folder_above_a_persons_own_logs_stays() {
        let base = place("own-logs");
        for (name, stays) in [("Backup", true), ("Taskbar System HUD", false)] {
            let logs = base.join(name).join("Logs");
            fs::create_dir_all(&logs).unwrap();
            leave(&logs);
            assert_eq!((logs.exists(), base.join(name).exists()), (false, stays), "{name}");
        }
        clean(&base);
    }

    /// A log as 1.1.0 left it, with its archive inside the log's own folder, opens with every day in view, and
    /// after the first tidying every finished day is in the new archive and none is lost, for each of the five choices.
    #[test]
    fn a_log_from_1_1_0_moves_over_with_every_day() {
        // What each comes to, by choices::joined: 60 days in the log, then deleted, archived for good, for 1, 2 or 5 years.
        for (keep, term) in [(60, Term::Days), (10, Term::Years), (426, Term::Days), (792, Term::Days), (1890, Term::Days)] {
            let folder = place(&format!("moving-{keep}"));
            let old = folder.join(OLD_ARCHIVE);
            write_days(&folder, 1000..=1100);
            for day in 1000..1100 {
                finish(&folder, day).unwrap();
            }
            fs::create_dir_all(&old).unwrap();
            // 1.1.0 had put all but the last 60 there; with "delete it" there was no archive and they were gone.
            for day in 1000..1040 {
                if (keep, term) == (60, Term::Days) {
                    fs::remove_file(path(&folder, day, DONE)).unwrap();
                } else {
                    fs::rename(path(&folder, day, DONE), path(&old, day, DONE)).unwrap();
                }
            }
            let first = if (keep, term) == (60, Term::Days) { 1040 } else { 1000 };
            let mut places = Places { archive: Some(archive(&folder)), ..at(&folder) };
            all_there(&places, first..=1100);
            let choices = Choices { keep, term, decided: true, ..ON };
            assert!(tidy(&mut places, 1100, &choices, &mut Believed::default()));
            all_there(&places, first..=1100);
            assert_eq!(done_in(&archive(&folder)), (first..1100).collect::<Vec<_>>());
            assert_eq!(files(&folder).iter().map(|f| (f.0, f.1)).collect::<Vec<_>>(), [(1100, WRITING)]);
            assert!(!old.exists());
            // The program and its folder go, and a new install finds the days.
            fs::remove_dir_all(&folder).unwrap();
            all_there(&places, first..1100);
            clean(&folder);
        }
    }

    /// What 1.1.0's own code wrote (made_by_1_1_0: a day in its archive, one packed, and the last one still a list) is taken to
    /// the new archive in this version's form, and every figure and every note is the one that was written.
    #[test]
    fn days_that_1_1_0_wrote_come_out_equal() {
        let files = [
            ("Archive/2024-10-04.hudlog", &include_bytes!("made_by_1_1_0/2024-10-04.hudlog")[..]),
            ("2024-10-05.hudlog", &include_bytes!("made_by_1_1_0/2024-10-05.hudlog")[..]),
            ("2024-10-06.hudnow", &include_bytes!("made_by_1_1_0/2024-10-06.hudnow")[..]),
        ];
        // The figures as they were made up there, by the places that its columns had: 14 of this computer, 9 of each of 16
        // others, and their counts of processes.
        let figure = |day: i64, row: usize, column: usize| {
            let used = column < 14 || matches!(column, 14..=31 | 149..=157) || matches!(column, 158 | 159 | 173);
            if !used || column == 2 && row % 50 < 5 { NONE } else { ((row / 7 + column * 13 + day as usize) % 254) as u8 }
        };
        let wanted = |day: i64, row: usize| -> Option<Row> {
            let last = if day == 20002 { 2030 } else { 2300 };
            if !(2000..last).contains(&row) || row % 11 == 3 {
                return None;
            }
            let mut all = EMPTY;
            for c in 0..14 {
                all[c] = figure(day, row, c);
            }
            for k in 0..OTHERS {
                for c in 0..9 {
                    all[other_column(k, c)] = figure(day, row, 14 + 9 * k + c);
                }
                all[other_column(k, O_PROCESSES)] = figure(day, row, 158 + k);
            }
            Some(all)
        };
        let folder = place("by-1-1-0");
        fs::create_dir_all(folder.join(OLD_ARCHIVE)).unwrap();
        for (name, bytes) in files {
            assert_eq!(bytes[4], 6, "{name} is in the form of 1.1.0");
            fs::write(folder.join(name), bytes).unwrap();
        }
        let mut places = Places { archive: Some(archive(&folder)), ..at(&folder) };
        let equal = |places: &Places, when: &str| {
            assert_eq!(days(places), [20000, 20001, 20002], "{when}");
            for day in 20000..=20002 {
                let read = read_day(places, day).unwrap();
                for row in 0..ROWS {
                    assert_eq!(read.rows[row], wanted(day, row), "{when}: day {day}, row {row}");
                }
                let first = [(About::Cpu, "A processor"), (About::Gpu, "An example graphics card"), (About::Ram, "16 GB"), (About::Net, "Wi-Fi: Example")];
                let others = [(About::Other(0), "nas"), (About::Other(1), "laptop"), (About::Other(15), "\u{30d1}\u{30bd}\u{30b3}\u{30f3}")];
                let mut notes: Vec<_> = first.into_iter().chain(others).map(|(about, text)| (2000, about, text)).collect();
                notes.extend((day < 20002).then_some((2150, About::Net, "Ethernet")));
                assert_eq!(read.notes.iter().map(|n| (n.row, n.about, n.text.as_str())).collect::<Vec<_>>(), notes, "{when}: day {day}");
            }
        };
        equal(&places, "before");
        assert!(tidy(&mut places, 20003, &Choices { decided: true, keep: 10, term: Term::Years, ..ON }, &mut Believed::default()));
        assert_eq!(done_in(&archive(&folder)), [20000, 20001, 20002]);
        assert!(done_in(&archive(&folder)).iter().all(|d| fs::read(path(&archive(&folder), *d, DONE)).unwrap()[4] == 7), "in this version's form");
        assert!(!folder.join(OLD_ARCHIVE).exists() && super::files(&folder).is_empty());
        equal(&places, "after");
        clean(&folder);
    }

    /// The archive's place is changed, and its drive goes away half way through the move: no day is lost at any point,
    /// and the move goes on when the drive is back.
    #[test]
    fn a_change_of_place_loses_no_day_when_the_drive_goes() {
        let folder = place("pulled");
        let (first, second) = (archive(&folder), folder.parent().unwrap().join("E").join("PC"));
        write_days(&folder, 1..=30);
        let choices = Choices { decided: true, ..ON };
        let mut places = Places { archive: Some(first.clone()), ..at(&folder) };
        assert!(tidy(&mut places, 30, &choices, &mut Believed::default()));
        places = Places { archive: Some(second.clone()), before: vec![first.clone()], ..at(&folder) };
        all_there(&places, 1..=30);
        // From day 12 on, nothing more can be written there.
        fs::create_dir_all(&second).unwrap();
        for day in 12..30 {
            fs::create_dir(path(&second, day, PART)).unwrap();
        }
        assert!(!tidy(&mut places, 30, &choices, &mut Believed::default()), "not done");
        assert_eq!((done_in(&second).len(), done_in(&first).len()), (11, 18));
        assert_eq!(places.before, [first.clone()]);
        all_there(&places, 1..=30);
        // The drive is away; a file in its place stops the program from making the folder anew.
        let drive = second.parent().unwrap();
        fs::rename(drive, drive.with_extension("away")).unwrap();
        fs::write(drive, b"").unwrap();
        write_days(&folder, 31..=31);
        assert!(!tidy(&mut places, 31, &choices, &mut Believed::default()));
        all_there(&places, 12..=31);
        // It is back, and can be written to.
        fs::remove_file(drive).unwrap();
        fs::rename(drive.with_extension("away"), drive).unwrap();
        for day in 12..30 {
            fs::remove_dir(path(&second, day, PART)).unwrap();
        }
        assert!(tidy(&mut places, 31, &choices, &mut Believed::default()));
        all_there(&places, 1..=31);
        assert_eq!((done_in(&second).len(), places.before.len(), first.exists()), (30, 0, false));
        clean(&folder);
    }

    /// A day in both places, as after a move between the Store copy and the download, becomes one with the rows of both.
    #[test]
    fn a_day_in_two_places_keeps_the_rows_of_both() {
        let folder = place("both");
        let there = archive(&folder);
        let mut places = Places { archive: Some(there.clone()), ..at(&folder) };
        write_days(&there, 7..=7);
        finish(&there, 7).unwrap();
        let mut w = Writer::open(&folder, 7).unwrap();
        w.write(7 * DAY_SECONDS + 50, &[9; COLUMNS], &known("Ethernet")).unwrap();
        drop(w);
        for _ in 0..2 {
            let day = read_day(&places, 7).unwrap();
            assert_eq!((day.rows[0], day.rows[5], day.notes.len()), (Some([7; COLUMNS]), Some([9; COLUMNS]), 4));
            assert!(tidy(&mut places, 8, &ON, &mut Believed::default()));
        }
        assert_eq!((done_in(&there), files(&folder).len()), (vec![7], 0));
        clean(&folder);
    }

    /// A day in the archive that cannot be read, such as one a cloud service has not fetched, is never written over.
    #[test]
    fn an_archived_day_that_cannot_be_read_is_not_written_over() {
        let folder = place("offline");
        let there = archive(&folder);
        fs::create_dir_all(&there).unwrap();
        fs::write(path(&there, 7, DONE), b"not here just now").unwrap();
        write_days(&folder, 7..=7);
        let mut places = Places { archive: Some(there.clone()), ..at(&folder) };
        assert!(!tidy(&mut places, 8, &ON, &mut Believed::default()));
        assert_eq!(fs::read(path(&there, 7, DONE)).unwrap(), b"not here just now");
        all_there(&places, 7..=7);
        clean(&folder);
    }

    /// The archive's folder can be the log's own by another name, which the program cannot tell from the path.
    #[cfg(windows)]
    #[test]
    fn an_archive_that_is_the_same_folder_by_another_name_loses_nothing() {
        let folder = place("same");
        write_days(&folder, 1..=5);
        let other = folder.parent().unwrap().join("Other");
        let made = crate::trial::hidden("cmd").args(["/c", "mklink", "/J"]).arg(&other).arg(&folder).output().unwrap();
        assert!(made.status.success(), "{made:?}");
        for name in [other.clone(), folder.clone()] {
            let mut places = Places { archive: Some(name), before: vec![other.clone()], ..at(&folder) };
            for _ in 0..2 {
                tidy(&mut places, 5, &ON, &mut Believed::default());
                all_there(&places, 1..=5);
            }
        }
        fs::remove_dir(&other).unwrap();
        all_there(&at(&folder), 1..=5);
        clean(&folder);
    }

    /// Stopped by a power cut between any two steps of moving a day, the day is still in view and arrives next time.
    #[test]
    fn a_move_cut_off_at_any_step_goes_on() {
        for step in 0..4 {
            let folder = place(&format!("cut-{step}"));
            let there = archive(&folder);
            write_days(&folder, 3..=3);
            finish(&folder, 3).unwrap();
            fs::create_dir_all(&there).unwrap();
            let (here, left) = (path(&folder, 3, DONE), path(&folder, 3, LEAVING));
            match step {
                0 => fs::write(path(&there, 3, PART), b"half").unwrap(),
                1 => drop(fs::copy(&here, path(&there, 3, DONE)).unwrap()),
                2 => {
                    fs::copy(&here, path(&there, 3, DONE)).unwrap();
                    fs::rename(&here, &left).unwrap();
                }
                // The copy in the archive went missing after that.
                _ => fs::rename(&here, &left).unwrap(),
            }
            let mut places = Places { archive: Some(there.clone()), ..at(&folder) };
            all_there(&places, 3..=3);
            assert!(tidy(&mut places, 4, &ON, &mut Believed::default()), "step {step}");
            all_there(&places, 3..=3);
            assert_eq!((files(&folder).len(), files(&there).len()), (0, 1), "step {step}");
            clean(&folder);
        }
    }

    /// Without an archive's folder, as on Linux, the old one inside the log's own is emptied into the log.
    #[test]
    fn an_old_archive_goes_back_beside_the_others_without_a_new_one() {
        let folder = place("back");
        let old = folder.join(OLD_ARCHIVE);
        write_days(&old, 1..=3);
        for day in 1..=3 {
            finish(&old, day).unwrap();
        }
        write_days(&folder, 4..=5);
        let mut places = at(&folder);
        all_there(&places, 1..=5);
        assert!(tidy(&mut places, 5, &Choices::FIRST, &mut Believed::default()));
        assert_eq!((done_in(&folder), old.exists()), (vec![1, 2, 3, 4], false));
        clean(&folder);
    }

    /// Uninstalled with "No" to deleting the log: today's part is in the archive as well, and a later install the same
    /// day adds to it.
    #[test]
    fn everything_goes_to_the_archive_before_the_program_does() {
        let folder = place("goodbye");
        let there = archive(&folder);
        let mut places = Places { archive: Some(there.clone()), ..at(&folder) };
        write_days(&folder, 1..=4);
        assert!(put_all_away(&mut places));
        assert_eq!((done_in(&there), files(&folder).len()), (vec![1, 2, 3, 4], 0));
        let mut w = Writer::open(&folder, 4).unwrap();
        w.write(4 * DAY_SECONDS + 50, &[9; COLUMNS], &known("Wi-Fi")).unwrap();
        drop(w);
        assert_eq!(read_day(&places, 4).map(|d| (d.rows[0], d.rows[5])), Some((Some([4; COLUMNS]), Some([9; COLUMNS]))));
        clean(&folder);
    }

    /// Clearing takes the finished days, wherever they are, and leaves today's and other people's files.
    #[test]
    fn clearing_the_archive_leaves_today() {
        let folder = place("clear");
        let there = archive(&folder);
        let mut places = Places { archive: Some(there.clone()), ..at(&folder) };
        write_days(&folder, 1..=4);
        tidy(&mut places, 4, &ON, &mut Believed::default());
        write_days(&folder, 3..=3);
        fs::write(there.join("notes.txt"), b"mine").unwrap();
        assert!(archive_size(&places) > 0 && size(&places) > archive_size(&places));
        // Yesterday's part, not packed yet, goes too.
        assert!(clear_archive(&places, 4));
        assert_eq!((days(&places), archive_size(&places)), (vec![4], 0));
        assert!(there.join("notes.txt").exists());
        clean(&folder);
    }

    /// The diary goes with the log: its finished days to the archive, away when their time is up, and with everything
    /// else when the archive is cleared, the log deleted or the program removed. Today's stays where it is written.
    #[test]
    fn the_diary_goes_where_the_log_goes() {
        let folder = place("diary");
        let there = archive(&folder);
        let mut places = Places { archive: Some(there.clone()), ..at(&folder) };
        write_days(&folder, 1..=6);
        let line = |day: i64| crate::diary::Line::new(day * DAY_SECONDS + 9, crate::diary::What::Began, crate::diary::Kind::Service, "", &day.to_string());
        let write = |day: i64| crate::diary::add(&folder, day, &[line(day)]).unwrap();
        (1..=6).for_each(|d| _ = write(d));
        let of = |folder: &Path| -> Vec<i64> { files(folder).into_iter().filter(|f| f.1 == DIARY).map(|f| f.0).collect() };
        let choices = Choices { keep: 3, term: Term::Days, decided: true, ..ON };
        for _ in 0..2 {
            assert!(tidy(&mut places, 6, &choices, &mut Believed::default()));
            assert_eq!((of(&there), of(&folder)), (vec![2, 3, 4, 5], vec![6]));
        }
        let read = crate::diary::read(&places, 0, 9);
        assert_eq!((read.0, read.1), ((2..=6).map(line).collect::<Vec<_>>(), true));
        assert_eq!(days(&places), [2, 3, 4, 5, 6], "a day of the diary is not a day of the log");
        // What is written for a day that is there already is joined to it.
        write(5);
        assert!(gather(&mut places, &|day| day == 6));
        assert_eq!((of(&there), of(&folder)), (vec![2, 3, 4, 5], vec![6]));
        assert!(clear_archive(&places, 6));
        assert_eq!((of(&there), of(&folder)), (vec![], vec![6]));
        assert!(put_all_away(&mut places));
        assert_eq!((of(&there), of(&folder)), (vec![6], vec![]));
        write(7);
        assert!(delete_all(&places) && !there.exists() && !folder.exists());
        clean(&folder);
    }

    /// The diary is written while the log is, and not while it is off.
    #[test]
    fn the_diary_is_off_when_the_log_is() {
        let folder = place("diary-off");
        let mut keeper = Keeper::new(Trust::new(0));
        let noon = 50 * DAY_SECONDS + 43_200;
        let mut send = |now: i64, log: bool, quiet: Option<u64>| {
            let one = |id, name: &str| crate::book::One { id, name: Some(name.into()), answers: id == 0 || quiet.is_none(), quiet: quiet.filter(|_| id != 0), uptime: Some(9000 + now as u64 - noon as u64), ..Default::default() };
            let seen = crate::book::Seen { all: vec![one(0, "me"), one(7, "nas")], top: None };
            let choices = Choices { log, ..Choices::FIRST };
            keeper.take(&mut at(&folder), Some(Message::Diary(now, Box::new(seen))), now, EVEN, &choices);
            keeper.take(&mut at(&folder), Some(Message::Second(second(now, 5.0))), now, EVEN, &choices);
            diaries(&at(&folder)).first().map_or(0, |f| fs::metadata(&f.1).unwrap().len())
        };
        for i in 0..30 {
            assert_eq!(send(noon + i * 10, false, (i > 9).then_some(i as u64 * 10)), 0);
        }
        let first = send(noon + 300, true, None);
        assert!(first > 0);
        let silent = (31..45).map(|i| send(noon + i * 10, true, Some((i as u64 - 30) * 10))).last().unwrap();
        assert!(silent > first);
        for i in 45..60 {
            assert_eq!(send(noon + i * 10, false, None), silent);
        }
        clean(&folder);
    }

    /// While this thread moves days to a slow archive, the looks wait for it. They were made all the same, so they leave no
    /// pause.
    #[test]
    fn looks_that_waited_are_no_pause() {
        let folder = place("diary-late");
        let mut keeper = Keeper::new(Trust::new(0));
        let noon = 50 * DAY_SECONDS + 43_200;
        for i in 0..40 {
            let seen = crate::book::Seen { all: vec![crate::book::One { answers: true, ..Default::default() }], top: None };
            // The thread was held for four minutes, and comes to all of them after that.
            let now = noon + if (10..34).contains(&i) { 340 } else { i * 10 };
            keeper.take(&mut at(&folder), Some(Message::Diary(noon + i * 10, Box::new(seen))), now, EVEN, &Choices { log: true, ..Choices::FIRST });
        }
        let lines = crate::diary::read(&at(&folder), 50, 50).0;
        assert!(!lines.is_empty() && lines.iter().all(|l| l.what != crate::diary::What::Paused), "{lines:?}");
        clean(&folder);
    }

    /// A day being moved when the archive is cleared does not come back after. Only the settings window on
    /// Windows clears it, beside the thread that moves the days.
    #[cfg(windows)]
    #[test]
    fn clearing_while_days_move_leaves_none() {
        let folder = place("clear-move");
        let there = archive(&folder);
        let places = Places { archive: Some(there.clone()), ..at(&folder) };
        for _ in 0..4 {
            write_days(&folder, 1..=40);
            (1..=40).for_each(|d| finish(&folder, d).unwrap());
            let mut moving = places.clone();
            let mover = std::thread::spawn(move || gather(&mut moving, &|_| false));
            while done_in(&there).len() < 5 && !mover.is_finished() {
                std::thread::yield_now();
            }
            assert!(clear_archive(&places, 41));
            let _ = mover.join();
            assert_eq!(days(&places), Vec::<i64>::new());
        }
        clean(&folder);
    }

    /// A day that cannot be read is told from one that is not there.
    #[test]
    fn a_day_that_cannot_be_read_is_known_as_such() {
        let folder = place("held");
        write_days(&folder, 1..=2);
        (1..=2).for_each(|d| finish(&folder, d).unwrap());
        fs::write(path(&folder, 1, DONE), b"not a day").unwrap();
        let places = at(&folder);
        assert_eq!([1, 2, 3].map(|d| read_whole(&places, d).1), [false, true, true]);
        assert!(!some_away(&places));
        clean(&folder);
    }

    /// "delete the log" named folders without days and not the one that was away. And what a cut
    /// left of a day that was being written again stayed.
    #[cfg(windows)]
    #[test]
    fn the_folders_that_days_are_left_in_are_known() {
        let folder = place("left-in");
        let archive = folder.parent().unwrap().join("Archive");
        let away = PathBuf::from("Q:\\no such drive\\PC");
        write_days(&folder, 1..=3);
        fs::create_dir_all(&archive).unwrap();
        fs::copy(path(&folder, 1, WRITING), path(&archive, 1, WRITING)).unwrap();
        fs::write(path(&folder, 9, WRITING).with_extension("hudnow.new"), b"half").unwrap();
        fs::write(folder.join("mine.hudnow.new"), b"x").unwrap();
        let here = Places { archive: Some(archive.clone()), ..at(&folder) };
        let places = Places { before: vec![away.clone()], ..here.clone() };
        assert_eq!(left_in(&here), [archive.clone(), folder.clone()]);
        assert_eq!(left_in(&places), [away.clone(), archive.clone(), folder.clone()]);
        // One day is held by another program.
        let held = OpenOptions::new().read(true).share_mode(1).open(path(&archive, 1, WRITING)).unwrap();
        assert!(!delete_all(&places));
        assert_eq!(left_in(&places), [away.clone(), archive.clone()]);
        drop(held);
        assert!(!delete_all(&places));
        assert_eq!(left_in(&places), [away]);
        assert!(delete_all(&here) && left_in(&here).is_empty());
        assert!(folder.join("mine.hudnow.new").exists() && fs::read_dir(&folder).unwrap().count() == 1);
        fs::remove_dir_all(folder.parent().unwrap()).unwrap();
    }

    /// What a cut left of a diary on its way to an archive goes with the log, with a cleared archive and with an archive that is
    /// given up, and until then it is known to be there.
    #[cfg(windows)]
    #[test]
    fn half_a_diary_goes_with_the_log() {
        for way in 0..3 {
            let folder = place(&format!("half-diary-{way}"));
            let there = archive(&folder);
            fs::create_dir_all(&there).unwrap();
            let half = there.join(dates::write(3) + ".diary.part");
            fs::write(&half, b"names").unwrap();
            fs::write(there.join("mine.diary.part"), b"x").unwrap();
            let mut places = Places { archive: Some(there.clone()), ..at(&folder) };
            assert_eq!(left_in(&places), [there.clone()]);
            match way {
                0 => assert!(delete_all(&places)),
                1 => assert!(clear_archive(&places, 9)),
                _ => {
                    places = Places { archive: Some(there.with_file_name("Next")), before: vec![there.clone()], ..places };
                    assert!(tidy(&mut places, 9, &ON, &mut Believed::default()) && places.before.is_empty());
                }
            }
            assert!(!half.exists() && there.join("mine.diary.part").exists() && left_in(&places).is_empty(), "way {way}");
            clean(&folder);
        }
    }

    /// A folder that was being emptied when the program ended has a copy of a day under another name. When it is the archive
    /// again, that copy goes once the day is there whole, and stays if it has a row of its own.
    #[test]
    fn a_copy_left_by_a_cut_goes_with_the_next_move() {
        for more in [false, true] {
            let folder = place(&format!("left-copy-{more}"));
            let there = archive(&folder);
            write_days(&folder, 3..=3);
            finish(&folder, 3).unwrap();
            fs::create_dir_all(&there).unwrap();
            let left = path(&there, 3, LEAVING);
            let mut copy = read_one(&path(&folder, 3, DONE), 3).unwrap();
            if more {
                let empty = copy.rows.iter().position(Option::is_none).unwrap();
                copy.rows[empty] = copy.rows.iter().flatten().next().copied();
            }
            fs::write(&left, copy.pack()).unwrap();
            let mut places = Places { archive: Some(there.clone()), ..at(&folder) };
            assert!(tidy(&mut places, 4, &ON, &mut Believed::default()));
            assert_eq!(left.exists(), more);
            all_there(&places, 3..=3);
            clean(&folder);
        }
    }

    /// A longer time that is chosen while the days move keeps the days that the older choice would have ended.
    #[test]
    fn a_time_chosen_meanwhile_counts() {
        let folder = place("chosen");
        write_days(&folder, 1..=100);
        (1..=99).for_each(|d| finish(&folder, d).unwrap());
        let short = Choices { decided: true, keep: 30, term: choices::Term::Days, ..ON };
        // On Linux it is asked once only, after the move.
        let asked = std::cell::Cell::new(cfg!(unix) as u32);
        let chosen = || {
            asked.set(asked.get() + 1);
            if asked.get() > 1 { Choices { keep: 200, ..short } } else { short }
        };
        let mut places = at(&folder);
        assert!(tidy_beside(&mut places, 100, &|| 100, &chosen, &mut Believed::default()));
        assert_eq!(done_in(&folder).len(), 99);
        clean(&folder);
    }

    /// Asking whether all of a day could be read does not read its files again.
    #[test]
    fn a_day_is_read_once() {
        let folder = place("once");
        write_days(&folder, 1..=2);
        finish(&folder, 1).unwrap();
        let before = READS.get();
        for day in 1..=2 {
            assert!(matches!(read_whole(&at(&folder), day), (Some(_), true)));
        }
        assert_eq!(READS.get() - before, 2);
        clean(&folder);
    }

    /// The days are tidied as `keep_log` does it at a change of the choices and once a day.
    #[cfg(windows)]
    fn once(places: &mut Places, today: i64) -> bool {
        crate::archive::remember(places, true);
        let moving = places.before.clone();
        let done = tidy(places, today, &Choices { decided: true, ..ON }, &mut Believed::default());
        if places.before != moving {
            crate::archive::remember(places, true);
        }
        done
    }

    /// A stick is chosen before any day was archived, or is there as the first day goes out. The number of
    /// its drive is kept before that day goes, so that when another stick has its letter the next day waits.
    #[cfg(windows)]
    #[test]
    fn the_first_archived_day_keeps_its_drives_number_before_the_second_goes_out() {
        let own = crate::trial::Settings::new("first number");
        for chosen in [false, true] {
            let folder = place(&format!("stick-{chosen}"));
            let letter = folder.parent().unwrap().join("E");
            let mine = letter.join("Taskbar System HUD").join("PC");
            fs::create_dir_all(&letter).unwrap();
            own.drive_at(&letter, 11);
            if chosen {
                assert!(crate::archive::accept_drive(&mine));
            }
            let mut places = Places { archive: Some(mine.clone()), ..at(&folder) };
            write_days(&folder, 1..=1);
            assert!(once(&mut places, 2));
            assert_eq!(done_in(&mine), [1]);
            // Another person's stick has the letter now.
            let away = letter.with_extension("mine");
            fs::rename(&letter, &away).unwrap();
            fs::create_dir(&letter).unwrap();
            own.drive_at(&letter, 22);
            write_days(&folder, 2..=2);
            assert!(crate::archive::on_another_drive(&mine) && !can_be_there(&mine) && some_away(&places));
            assert!(!once(&mut places, 3));
            assert_eq!((fs::read_dir(&letter).unwrap().count(), done_in(&folder)), (0, vec![2]), "nothing went to it");
            // The first is back.
            fs::remove_dir(&letter).unwrap();
            fs::rename(&away, &letter).unwrap();
            own.drive_at(&letter, 11);
            assert!(once(&mut places, 3));
            assert_eq!((done_in(&mine), done_in(&folder)), (vec![1, 2], vec![]));
            // Chosen by hand, the number is known before the first day too.
            if chosen {
                assert!(crate::archive::accept_drive(&mine));
                fs::remove_dir_all(letter.join("Taskbar System HUD")).unwrap();
                own.drive_at(&letter, 22);
                write_days(&folder, 3..=3);
                assert!(!once(&mut places, 4));
                assert_eq!((letter.join("Taskbar System HUD").exists(), done_in(&folder)), (false, vec![3]));
            }
            clean(&folder);
        }
    }

    /// While Windows refuses to keep the number, no day goes out.
    #[cfg(windows)]
    #[test]
    fn a_day_waits_until_its_drives_number_is_kept() {
        let own = crate::trial::Settings::new("no number");
        let folder = place("refused");
        let there = archive(&folder);
        let mut places = Places { archive: Some(there.clone()), ..at(&folder) };
        write_days(&folder, 1..=1);
        own.refuse(true);
        assert!(!once(&mut places, 2) && !there.exists());
        own.refuse(false);
        assert!(once(&mut places, 2));
        assert_eq!(done_in(&there), [1]);
        clean(&folder);
    }

    /// A folder on a stick is chosen and given up again before a day went there. With the stick out nothing
    /// is missing. A stick that does hold days is missed, until it is back without its folder.
    #[cfg(windows)]
    #[test]
    fn a_place_that_never_held_a_day_is_not_missed() {
        let own = crate::trial::Settings::new("never used");
        let folder = place("unused");
        let (letter, pulled) = (folder.parent().unwrap().join("E"), folder.parent().unwrap().join("E.out"));
        let (stick, documents) = (letter.join("PC"), archive(&folder));
        // The places as the settings have them now, with the archive at the one chosen.
        let places = |chosen: &Path| crate::archive::places_with(folder.clone(), Some(chosen.into()));
        // While the stick is out, another drive has its letter.
        let out = |out: bool| {
            let _ = fs::remove_dir(&letter);
            fs::rename(if out { &letter } else { &pulled }, if out { &pulled } else { &letter }).unwrap();
            if out {
                fs::create_dir(&letter).unwrap();
            }
            own.drive_at(&letter, if out { 22 } else { 11 });
        };
        fs::create_dir_all(&letter).unwrap();
        own.drive_at(&letter, 11);
        // Chosen on the first day, before one was over, and given up again.
        assert!(crate::archive::accept_drive(&stick));
        write_days(&folder, 1..=1);
        assert!(once(&mut places(&stick), 1));
        fs::write(letter.join("mine.txt"), b"x").unwrap();
        out(true);
        assert!(!some_away(&places(&stick)) && !some_away(&places(&documents)));
        assert!(once(&mut places(&documents), 2));
        assert_eq!((done_in(&documents), places(&documents).before), (vec![1], vec![]));
        assert!(clear_archive(&places(&documents), 2), "all of it is gone, whatever is on the stick");
        // Now days go to it, and it is taken out with them.
        out(false);
        assert!(crate::archive::accept_drive(&stick));
        write_days(&folder, 1..=3);
        assert!(once(&mut places(&stick), 4));
        assert_eq!(done_in(&stick), [1, 2, 3]);
        out(true);
        assert!(some_away(&places(&stick)) && some_away(&places(&documents)));
        assert!(!clear_archive(&places(&documents), 4) && !once(&mut places(&documents), 4));
        // It is back, and its folder was deleted meanwhile: there is nothing to wait for any more.
        out(false);
        fs::remove_dir_all(&stick).unwrap();
        assert!(once(&mut places(&documents), 4));
        out(true);
        assert_eq!((places(&documents).before, some_away(&places(&documents))), (vec![], false));
        clean(&folder);
    }

    const EVEN: Duration = Duration::from_secs(3600);

    fn send(keeper: &mut Keeper, folder: &Path, now: i64, trusted: Duration, choices: &Choices) {
        keeper.take(&mut at(folder), Some(Message::Net(false)), now, trusted, choices);
        keeper.take(&mut at(folder), Some(Message::Second(second(now, 5.0))), now, trusted, choices);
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
        let rows = |day| read_day(&at(&folder), day).unwrap().rows;
        assert!(rows(49)[ROWS - 6..].iter().all(Option::is_some));
        assert_eq!(rows(50).iter().flatten().count(), 5);
        assert!(path(&folder, 49, DONE).exists() && !path(&folder, 49, WRITING).exists());
        delete_all(&at(&folder));
    }

    /// When the computer in one of the places changes, its new name is written with the first row that holds its
    /// figures, not with the last row of the computer before it.
    #[test]
    fn a_new_name_comes_with_the_new_computers_first_row() {
        let folder = place("names");
        let choices = Choices { log: true, ..Choices::FIRST };
        let mut keeper = Keeper::new(Trust::new(0));
        let start = 60 * DAY_SECONDS;
        for now in start..start + 40 {
            let (name, cpu) = if now < start + 20 { ("nas", 10.0) } else { ("laptop", 90.0) };
            keeper.take(&mut at(&folder), Some(Message::Other(1, Some(name.into()))), now, EVEN, &choices);
            keeper.take(&mut at(&folder), Some(Message::Net(false)), now, EVEN, &choices);
            let mut s = second(now, 5.0);
            s.other[1].cpu = Some(cpu);
            keeper.take(&mut at(&folder), Some(Message::Second(s)), now, EVEN, &choices);
        }
        drop(keeper);
        let day = read_day(&at(&folder), 60).unwrap();
        let names: Vec<_> = day.notes.iter().filter(|n| n.about == About::Other(1)).map(|n| (n.row, n.text.as_str())).collect();
        assert_eq!(names, [(0, "nas"), (2, "laptop")]);
        let cpu = |r: usize| day.rows[r].unwrap()[other_column(1, O_CPU)];
        assert_eq!((cpu(1), cpu(2)), (from_whole_percent(10.0), from_whole_percent(90.0)));
        assert!(day.rows[2].unwrap()[other_column(0, O_CPU)] == NONE);
        delete_all(&at(&folder));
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
        let choices = Choices { keep: 3, term: Term::Months, decided: true, ..Choices::FIRST };
        let mut ending = Believed::default();
        tidy(&mut at(&folder), 100, &choices, &mut ending);
        assert_eq!(ending, Believed { looked: Some(100), sure: Some(99) });
        tidy(&mut at(&folder), 465, &choices, &mut ending);
        tidy(&mut at(&folder), 465, &choices, &mut ending);
        assert_eq!((days(&at(&folder)).len(), ending), (10, Believed { looked: Some(465), sure: Some(100) }));
        // The clock is put right, and the wrong year leaves no trace.
        tidy(&mut at(&folder), 100, &choices, &mut ending);
        assert_eq!((days(&at(&folder)).len(), ending.sure), (10, Some(99)));
        // It really is a year later: gone on the second day, however short the days are.
        tidy(&mut at(&folder), 465, &choices, &mut ending);
        tidy(&mut at(&folder), 466, &choices, &mut ending);
        assert!(days(&at(&folder)).is_empty());
        delete_all(&at(&folder));
    }

    #[test]
    fn one_wrong_day_does_not_take_the_newest() {
        let folder = place("newest");
        write_days(&folder, 1..=5);
        let choices = Choices { log: true, keep: 3, term: Term::Days, decided: true, ..Choices::FIRST };
        let mut ending = Believed::default();
        tidy(&mut at(&folder), 100, &choices, &mut ending);
        write_days(&folder, 100..=100);
        tidy(&mut at(&folder), 465, &choices, &mut ending);
        assert_eq!(days(&at(&folder)), [100]);
        tidy(&mut at(&folder), 101, &choices, &mut ending);
        assert_eq!((days(&at(&folder)), ending.sure), (vec![100], Some(100)));
        delete_all(&at(&folder));
    }

    /// A clock that is a few days ahead for a while deletes nothing that is not due, whatever is still in time beside it, and
    /// once it is right again the days end as before. Also with the log off, when no new day bears it out.
    #[test]
    fn a_clock_some_days_ahead_takes_no_day_early() {
        for log in [true, false] {
            let folder = place("ahead");
            let choices = Choices { log, keep: 7, term: Term::Days, decided: true, ..Choices::FIRST };
            let mut believed = Believed::default();
            write_days(&folder, 80..=if log { 98 } else { 95 });
            tidy(&mut at(&folder), 98, &choices, &mut believed);
            let on = |today: i64, believed: &mut Believed| {
                if log {
                    write_days(&folder, today - 1..=today - 1);
                }
                tidy(&mut at(&folder), today, &choices, believed);
                days(&at(&folder))[0]
            };
            assert_eq!([99, 100].map(|today| on(today, &mut believed)), [91, 92]);
            for clock in [103, 103, 100, 465, 465, 100, 100] {
                tidy(&mut at(&folder), clock, &choices, &mut believed);
                assert_eq!(days(&at(&folder))[0], 93, "log {log}, the clock on {clock}");
            }
            assert_eq!([101, 102].map(|today| on(today, &mut believed)), [93, 94]);
            assert!(delete_all(&at(&folder)));
        }
    }

    /// A clock that is one day ahead has a finished day before it like a right one. It takes no day early either, also not when
    /// it stays wrong for days.
    #[test]
    fn a_clock_one_day_ahead_takes_no_day_early() {
        let folder = place("one ahead");
        let choices = Choices { log: true, keep: 7, term: Term::Days, decided: true, ..Choices::FIRST };
        let mut believed = Believed::default();
        write_days(&folder, 80..=99);
        tidy(&mut at(&folder), 100, &choices, &mut believed);
        for right in 100..105 {
            write_days(&folder, right..=right);
            tidy(&mut at(&folder), right + 1, &choices, &mut believed);
            assert_eq!(days(&at(&folder))[0], right - 7, "the right day is {right}");
        }
        assert!(delete_all(&at(&folder)));
    }

    /// With the log off no second comes, only what the diary would take. The days that are there are packed and end all the
    /// same, on the day they are due.
    #[test]
    fn days_end_while_the_log_is_off() {
        let folder = place("off");
        write_days(&folder, 90..=99);
        let mut keeper = Keeper::new(Trust::new(0));
        let choices = Choices { log: false, keep: 3, term: Term::Days, decided: true, ..Choices::FIRST };
        for day in 100..=103 {
            for i in 0..40 {
                let now = day * DAY_SECONDS + 3600 + i * 10;
                let seen = Box::new(crate::book::Seen { all: vec![], top: None });
                keeper.take(&mut at(&folder), Some(Message::Diary(now, seen)), now, EVEN, &choices);
            }
            assert_eq!(done_in(&folder), (day - 4..=99).collect::<Vec<_>>(), "on {day}");
        }
        assert!(files(&folder).iter().all(|f| f.1 != WRITING && f.1 != DIARY));
        drop(keeper);
        clean(&folder);
    }

    #[test]
    fn days_end_on_a_computer_that_is_seldom_on() {
        let folder = place("seldom");
        let choices = Choices { log: true, keep: 3, term: Term::Days, decided: true, ..Choices::FIRST };
        let mut ending = Believed::default();
        for week in 1..20 {
            write_days(&folder, week * 7..=week * 7);
            tidy(&mut at(&folder), week * 7, &choices, &mut ending);
            assert!(days(&at(&folder)).len() <= 3, "{:?}", days(&at(&folder)));
        }
        delete_all(&at(&folder));
    }

    /// Damage in the middle of today's list ends what can be read of it. Before the list goes on from there, all of it is kept
    /// beside it, once. A row that a stop cut short is no damage.
    #[test]
    fn rows_behind_a_damaged_spot_are_kept() {
        let folder = place("spot");
        let list = path(&folder, 7, WRITING);
        let write = |rows: std::ops::Range<i64>| {
            let mut w = Writer::open(&folder, 7).unwrap();
            rows.for_each(|r| w.write(7 * DAY_SECONDS + r * STEP, &[9; COLUMNS], &known("Wi-Fi")).unwrap());
        };
        write(0..20);
        let whole = fs::read(&list).unwrap();
        for torn in [&whole[..whole.len() - 1], &[&whole[..], &[0; 5000]].concat(), &[&whole[..], &[1, 9], &[0; 900]].concat()] {
            fs::write(&list, torn).unwrap();
            write(20..21);
            assert!(files(&folder).iter().all(|f| f.1 == WRITING));
        }
        let mut damaged = whole.clone();
        let spot = whole.len() - 10 * Day::row_entry(0, &[9; COLUMNS]).len();
        damaged[spot] = 0x77;
        fs::write(&list, &damaged).unwrap();
        for row in [30, 31] {
            write(row..row + 1);
            assert_eq!(fs::read(path(&folder, 7, UNREAD)).unwrap(), damaged);
            assert_eq!(files(&folder).len(), 2);
        }
        assert_eq!(read_day(&at(&folder), 7).unwrap().rows.iter().flatten().count(), 12);
        assert!(delete_all(&at(&folder)));
    }

    /// A person keeps a diary of their own in a folder that they picked for the archive, under names like ours. None of its files
    /// is deleted, moved or written over, whatever happens to the log.
    #[test]
    fn a_persons_own_diary_is_left_alone() {
        #[cfg(windows)]
        let _own = crate::trial::Settings::new("own-diary");
        let folder = place("own-diary");
        let archive = folder.with_file_name("Mine");
        let places = Places { archive: Some(archive.clone()), ..at(&folder) };
        let line = |day: i64| [crate::diary::Line::new(day * DAY_SECONDS, crate::diary::What::Began, crate::diary::Kind::Drive, "", "C:")];
        fs::create_dir_all(&archive).unwrap();
        let own = [(50, "Dear diary,\n"), (98, "# Today\nRain.\n")].map(|(day, text)| (crate::diary::path(&archive, day), text));
        let stands = || own.iter().all(|(file, text)| fs::read_to_string(file).is_ok_and(|now| now == *text));
        own.iter().for_each(|(file, text)| fs::write(file, text).unwrap());
        #[cfg(windows)]
        assert!(!has_days(&archive), "no archive of ours yet");
        for day in [90, 97, 98] {
            crate::diary::add(&folder, day, &line(day)).unwrap();
            write_days(&folder, day..=day);
        }
        let choices = Choices { keep: 5, term: Term::Days, decided: true, ..ON };
        // The day whose name is taken there waits here, and nothing of it is lost.
        assert!(!tidy(&mut places.clone(), 99, &choices, &mut Believed::default()));
        assert!(stands());
        assert_eq!(diaries(&at(&folder)).iter().map(|d| d.0).collect::<Vec<_>>(), [98]);
        let there: Vec<_> = files(&archive).into_iter().map(|f| (f.0, f.1)).collect();
        assert_eq!(there, [(50, DIARY), (97, DIARY), (97, DONE), (98, DIARY), (98, DONE)]);
        assert!(clear_archive(&places, 99) && stands());
        assert_eq!(files(&archive).len(), 2);
        assert!(delete_all(&places) && stands() && !folder.exists());
        #[cfg(windows)]
        assert!(!has_days(&archive) && !left_in(&places).contains(&archive));
        fs::remove_dir_all(folder.parent().unwrap()).unwrap();
    }

    /// A folder that Windows refuses to list is not an empty one: its days are not said to be deleted, its mark stays, and a place
    /// from before is not forgotten.
    #[cfg(windows)]
    #[test]
    fn a_folder_that_cannot_be_listed_is_not_taken_for_empty() {
        let settings = crate::trial::Settings::new("unlisted");
        let folder = place("unlisted");
        let (first, second) = (archive(&folder), folder.parent().unwrap().join("E").join("PC"));
        let rights = |of: &Path, words: &[&str]| assert!(crate::trial::hidden("icacls").arg(of).args(words).output().unwrap().status.success());
        let (shut, open) = (["/deny", "*S-1-1-0:(RD)"], ["/remove:d", "*S-1-1-0"]);
        write_days(&folder, 1..=10);
        let mut places = Places { archive: Some(first.clone()), ..at(&folder) };
        assert!(tidy(&mut places, 10, &ON, &mut Believed::default()));
        assert!(!places.some_away());
        let held = fs::read_dir(&first).unwrap().count();
        rights(&first, &shut);
        let said = (clear_archive(&places, 10), delete_all(&Places { own: folder.join("none"), ..places.clone() }), places.some_away());
        // Then another place is chosen.
        places = Places { archive: Some(second), before: vec![first.clone()], ..at(&folder) };
        let moved = tidy(&mut places, 10, &ON, &mut Believed::default());
        rights(&first, &open);
        assert_eq!((said, moved, places.before.clone()), ((false, false, true), false, vec![first.clone()]));
        assert_eq!(fs::read_dir(&first).unwrap().count(), held, "its mark too");
        // The folder above it refuses, on the same drive.
        settings.drive_at(&first, 77);
        assert!(crate::archive::accept_drive(&first));
        let above = first.parent().unwrap();
        rights(above, &["/inheritance:r", "/deny", "*S-1-1-0:(OI)(CI)(RX)"]);
        let (there, gone) = (first.exists(), crate::archive::is_gone(&first));
        rights(above, &open);
        rights(above, &["/reset"]);
        assert_eq!((there, gone), (false, false));
        // It can be listed again, so its days come along.
        assert!(tidy(&mut places, 10, &ON, &mut Believed::default()) && places.before.is_empty());
        all_there(&places, 1..=10);
        clean(&folder);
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
        tidy(&mut at(&folder), 100, &Choices::FIRST, &mut Believed::default());
        assert_eq!(days(&at(&folder)), [5]);
        assert_eq!(fs::read(path(&folder, 5, UNREAD)).unwrap(), b"older");
        assert!(fs::read(path(&folder, 5, "unread2")).unwrap().ends_with(b"damage"));
        assert_eq!(fs::read(path(&folder, 7, UNREAD)).unwrap(), b"something else");
        assert!(files(&folder).iter().all(|f| f.0 != 6));
        assert!(delete_all(&at(&folder)) && !folder.exists());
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
        let day = read_day(&at(&folder), 7).unwrap();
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
                    power: Some(Draw { watts: 34.0 + load * 0.7 + dice() * 2.0, from: From::Chips }),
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
                            power: Some(Draw { watts: 46.0 + busy * 12.0 + dice(), from: From::Chips }),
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
                (About::Power, From::Chips.word().into()),
                (About::OtherPower(0), From::Chips.word().into()),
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
