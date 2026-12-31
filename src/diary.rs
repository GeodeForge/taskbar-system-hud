//! The diary beside the log: a dated line when something changes on this computer or on a listed one, and once a day the
//! room on each drive. One text file for each day, which any editor opens. What gets a line is decided in book.rs, and
//! what is told from the lines is in diary_sums.rs and diary_text.rs.
//!
//! The files go where the log goes, are kept as long, and are deleted with it (log.rs). A line counts once its end is
//! written, so what a power cut leaves half done is passed over, and cut off before the next line.

use crate::dates::{self, day_of, DAY_SECONDS};
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

/// The end of the name of a day's file, and of one whose copy elsewhere is being checked, just before it is deleted.
const NAMED: &str = ".diary.txt";
const LEAVING: &str = ".diary.old";
const PART: &str = ".diary.part";
/// A day's file grows no further than this, whatever happens.
pub const LARGEST: usize = 256 << 10;
/// How a file begins. Lines with # in front are for a person who opens it.
const HEAD: &str = "\
# Taskbar System HUD: what changed on this day, for this computer (written as a dot) and those it reads.
# Time in UTC, what happened, the kind, whose, what it is about, and figures, with tabs between them.
";
/// How this computer is written, which is no name another can have.
const OWN: &str = ".";

/// What a line says of its thing.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum What {
    Began,
    /// It was so already when the computer was first looked at.
    Found,
    /// It is better or worse than it was, and not over.
    Changed,
    Ended,
    /// What it was about is no longer there, or no longer watched.
    Gone,
    /// At the start of a day: still so.
    Still,
    /// It came and went too often for a line each: how often, and how long in all.
    More,
    /// The computer was started.
    Started,
    /// Nothing was looked at for a while.
    Paused,
    /// A figure for the sums alone: the room on a drive and the wear of a disk once a day, and how many updates wait
    /// when that is another number.
    Space,
    /// The top speed measured.
    Top,
    /// At the start of a day: since when a computer has been running.
    Up,
    /// The first time in a day that the router, the internet or a device is known to be looked at, or a temperature read.
    Watches,
    /// A listed computer has another name from now on, which stands where others have what it is about.
    Named,
}

/// What a line is about.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash, PartialOrd, Ord)]
pub enum Kind {
    /// The computer itself.
    Computer,
    /// A listed computer that gives no answer.
    Silent,
    Router,
    Internet,
    Device,
    Service,
    Drive,
    Disk,
    Raid,
    Container,
    Hot,
    /// A temperature that was read before and is not any more.
    Heat,
    /// How much of its rated life a disk says is used.
    Wear,
    Unplugged,
    PowerOut,
    Low,
    Worn,
    Antivirus,
    Firewall,
    BitLocker,
    Restart,
    Updates,
    Speed,
    /// Whether something that is looked for answers cannot be known: what it is about is a `target`.
    Unknown,
}

const WHATS: [(What, &str); 14] = [
    (What::Began, "began"),
    (What::Found, "found"),
    (What::Changed, "changed"),
    (What::Ended, "ended"),
    (What::Gone, "gone"),
    (What::Still, "still"),
    (What::More, "more"),
    (What::Started, "started"),
    (What::Paused, "paused"),
    (What::Space, "space"),
    (What::Top, "top"),
    (What::Up, "up"),
    (What::Watches, "watches"),
    (What::Named, "named"),
];

const KINDS: [(Kind, &str); 24] = [
    (Kind::Computer, "computer"),
    (Kind::Silent, "silent"),
    (Kind::Router, "router"),
    (Kind::Internet, "internet"),
    (Kind::Device, "device"),
    (Kind::Service, "service"),
    (Kind::Drive, "drive"),
    (Kind::Disk, "disk"),
    (Kind::Raid, "raid"),
    (Kind::Container, "container"),
    (Kind::Hot, "hot"),
    (Kind::Heat, "temperature"),
    (Kind::Wear, "wear"),
    (Kind::Unplugged, "unplugged"),
    (Kind::PowerOut, "power"),
    (Kind::Low, "battery"),
    (Kind::Worn, "worn"),
    (Kind::Antivirus, "antivirus"),
    (Kind::Firewall, "firewall"),
    (Kind::BitLocker, "bitlocker"),
    (Kind::Restart, "restart"),
    (Kind::Updates, "updates"),
    (Kind::Speed, "speed"),
    (Kind::Unknown, "unknown"),
];

fn word_of<T: PartialEq + Copy>(all: &[(T, &'static str)], one: T) -> &'static str {
    all.iter().find(|a| a.0 == one).map_or("", |a| a.1)
}

fn of_word<T: Copy>(all: &[(T, &str)], word: &str) -> Option<T> {
    all.iter().find(|a| a.1 == word).map(|a| a.0)
}

/// What does not say whether it answers, as it stands in a line of the kind `Unknown`: "internet", "device Printer".
pub fn target(kind: Kind, about: &str) -> String {
    format!("{} {about}", word_of(&KINDS, kind)).trim_end().to_string()
}

pub fn of_target(text: &str) -> Option<(Kind, &str)> {
    let (word, about) = text.split_once(' ').unwrap_or((text, ""));
    Some((of_word(&KINDS, word)?, about))
}

#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    /// When, in seconds since 1970 in UTC.
    pub at: i64,
    pub what: What,
    pub kind: Kind,
    /// The computer's name; empty for this one.
    pub who: String,
    /// The drive, the disk, the service and so on; empty where the kind says it all.
    pub about: String,
    pub figures: Vec<(String, i64)>,
}

impl Line {
    pub fn new(at: i64, what: What, kind: Kind, who: &str, about: &str) -> Line {
        Line { at, what, kind, who: who.into(), about: about.into(), figures: Vec::new() }
    }

    pub fn with(mut self, name: &str, value: i64) -> Line {
        self.figures.push((name.into(), value));
        self
    }

    pub fn figure(&self, name: &str) -> Option<i64> {
        self.figures.iter().find(|f| f.0 == name).map(|f| f.1)
    }

    pub fn write(&self) -> String {
        let who = if self.who.is_empty() { OWN } else { &self.who };
        let figures: Vec<String> = self.figures.iter().map(|(n, v)| format!("{n}={v}")).collect();
        // A name holds no tab and no end of a line, whatever gave it.
        [&stamp(self.at), word_of(&WHATS, self.what), word_of(&KINDS, self.kind), &plain(who), &plain(&self.about), &figures.join(" ")].join("\t") + "\n"
    }

    /// Reads a line without its end. None for one that this version does not know.
    fn read(text: &str) -> Option<Line> {
        let parts: Vec<&str> = text.trim_end_matches('\r').split('\t').collect();
        let [at, what, kind, who, about, figures] = parts[..] else { return None };
        let figures = figures.split(' ').filter_map(|f| f.split_once('=')).filter_map(|(n, v)| Some((n.to_string(), v.parse().ok()?))).collect();
        let who = if who == OWN { "" } else { who };
        Some(Line { at: moment(at)?, what: of_word(&WHATS, what)?, kind: of_word(&KINDS, kind)?, who: who.into(), about: about.into(), figures })
    }
}

fn plain(name: &str) -> String {
    name.chars().map(|c| if c.is_control() { ' ' } else { c }).collect()
}

fn stamp(at: i64) -> String {
    let s = at.rem_euclid(DAY_SECONDS);
    format!("{} {:02}:{:02}:{:02}", dates::write(day_of(at)), s / 3600, s / 60 % 60, s % 60)
}

fn moment(text: &str) -> Option<i64> {
    let (day, time) = text.split_once(' ')?;
    let parts: Vec<i64> = time.split(':').map(|p| p.parse::<u8>().ok().map(i64::from)).collect::<Option<_>>()?;
    let [h, m, s] = parts[..] else { return None };
    (h < 24 && m < 60 && s < 60).then_some(dates::read(day)? * DAY_SECONDS + h * 3600 + m * 60 + s)
}

/// The part of a file that was written whole: up to the last end of a line.
fn sound(bytes: &[u8]) -> &[u8] {
    &bytes[..bytes.iter().rposition(|b| *b == b'\n').map_or(0, |at| at + 1)]
}

/// The lines in a file that this version knows, in their order.
pub fn parse(bytes: &[u8]) -> Vec<Line> {
    String::from_utf8_lossy(sound(bytes)).lines().filter_map(Line::read).collect()
}

pub fn path(folder: &Path, day: i64) -> PathBuf {
    named(folder, day, NAMED)
}

fn named(folder: &Path, day: i64, end: &str) -> PathBuf {
    folder.join(format!("{}{end}", dates::write(day)))
}

/// The day of a diary's file by its name, if it is one.
pub fn day_in(name: &str) -> Option<i64> {
    dates::read(name.strip_suffix(NAMED).or_else(|| name.strip_suffix(LEAVING))?)
}

/// Whether a file with a name like a day's diary is one, by its first words. A person can have a diary of their own under such a
/// name. None if it cannot be read.
pub fn is_ours(file: &Path) -> Option<bool> {
    let first = &HEAD.as_bytes()[..HEAD.find(':')?];
    let mut begins = Vec::new();
    File::open(file).ok()?.take(first.len() as u64 + 3).read_to_end(&mut begins).ok()?;
    // Some editors put a mark of their own before a text that is saved in them.
    let begins = begins.strip_prefix("\u{feff}".as_bytes()).unwrap_or(&begins);
    // A power cut leaves nothing, a part of the first words, or zeros in their place.
    Some(begins.starts_with(first) || first.starts_with(begins) || begins.iter().all(|b| *b == 0))
}

/// Whether a file is one that `bring` had begun to write.
pub fn is_begun(name: &str) -> bool {
    name.strip_suffix(PART).is_some_and(|day| dates::read(day).is_some())
}

/// Adds lines to a day's file and waits until they are on the disk. Gives how large it is then.
pub fn add(folder: &Path, day: i64, lines: &[Line]) -> std::io::Result<usize> {
    fs::create_dir_all(folder)?;
    let mut file = OpenOptions::new().read(true).write(true).create(true).truncate(false).open(path(folder, day))?;
    let mut before = Vec::new();
    file.read_to_end(&mut before)?;
    let whole = sound(&before).len();
    if whole < before.len() {
        file.set_len(whole as u64)?;
    }
    file.seek(SeekFrom::Start(whole as u64))?;
    let head = if whole == 0 { HEAD } else { "" };
    let text = head.to_string() + &lines.iter().map(Line::write).collect::<String>();
    file.write_all(text.as_bytes())?;
    file.sync_data()?;
    Ok(whole + text.len())
}

/// Two files of one day as one: every line once, by the time. Lines that this version does not know stay too.
fn join(a: &str, b: &str) -> String {
    let mut lines: Vec<&str> = Vec::new();
    for line in a.lines().chain(b.lines()).filter(|l| !l.starts_with('#') && !l.trim().is_empty()) {
        lines.push(line);
    }
    let mut seen = std::collections::HashSet::new();
    lines.retain(|l| seen.insert(*l));
    // The time stands first and always takes as much room. Of one time, those stay in their order.
    lines.sort_by_key(|l| l.get(..19).unwrap_or(l));
    HEAD.to_string() + &lines.iter().map(|l| format!("{l}\n")).collect::<String>()
}

/// Takes a day's file to a folder, joined to what that has of the day. As with the days of the log, the file here is
/// deleted only after the one there was read back while this one was out of the way.
pub fn bring(file: &Path, day: i64, to: &Path) -> Option<()> {
    let read = |p: &Path| fs::read(p).ok().map(|b| String::from_utf8_lossy(sound(&b)).into_owned());
    let mine = read(file)?;
    fs::create_dir_all(to).ok()?;
    let there = path(to, day);
    let held = if there.try_exists().ok()? {
        // A person's own file has the place. It is not written over, and the day waits where it is.
        is_ours(&there).filter(|ours| *ours)?;
        Some(read(&there)?)
    } else {
        None
    };
    let whole = join(held.as_deref().unwrap_or(""), &mine);
    if held.as_ref() != Some(&whole) {
        let part = named(to, day, PART);
        let written = File::create(&part).and_then(|mut f| f.write_all(whole.as_bytes()).and_then(|_| f.sync_all()));
        if written.is_err() || read(&part).as_ref() != Some(&whole) || fs::rename(&part, &there).is_err() {
            let _ = fs::remove_file(&part);
            return None;
        }
    }
    let left = named(file.parent()?, day, LEAVING);
    if left != file {
        fs::rename(file, &left).ok()?;
    }
    if read(&there).as_ref() != Some(&whole) {
        let _ = fs::rename(&left, file);
        return None;
    }
    fs::remove_file(left).ok()
}

/// The diary from one moment to another with the file before it and the one after it, however far away these are. A
/// person's day is no day in UTC; what was so when it began can stand in the file before; and a pause that reaches into
/// it stands in the file of the day on which it ended.
pub fn around(places: &crate::log::Places, from: i64, to: i64) -> (Vec<Line>, bool) {
    let (first, last) = (day_of(from), day_of(to));
    let days: Vec<i64> = crate::log::diaries(places).into_iter().map(|f| f.0).collect();
    let before = days.iter().copied().filter(|d| *d < first).max();
    let after = days.iter().copied().filter(|d| *d > last).min();
    read(places, before.unwrap_or(first), after.unwrap_or(last))
}

/// The diary of the days from one to another, by the time, and whether all of it could be read.
pub fn read(places: &crate::log::Places, from: i64, to: i64) -> (Vec<Line>, bool) {
    let mut all = !crate::log::some_away(places);
    let mut lines = Vec::new();
    let mut files: Vec<(i64, PathBuf)> = crate::log::diaries(places).into_iter().filter(|f| (from..=to).contains(&f.0)).collect();
    files.sort();
    for of_day in files.chunk_by(|a, b| a.0 == b.0) {
        let mut whole = String::new();
        for (_, file) in of_day {
            match fs::read(file) {
                Ok(bytes) => whole = join(&whole, &String::from_utf8_lossy(sound(&bytes))),
                // One that has just gone to the archive was there too, or is by now.
                Err(why) => all &= why.kind() == std::io::ErrorKind::NotFound,
            }
        }
        lines.extend(parse(whole.as_bytes()));
    }
    lines.sort_by_key(|l: &Line| l.at);
    (lines, all)
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub fn place(name: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("hud-diary-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        folder
    }

    const DAY: i64 = 20_811;

    fn line(second: i64, about: &str) -> Line {
        Line::new(DAY * DAY_SECONDS + second, What::Began, Kind::Drive, "nas", about).with("free", 12_000_000_000).with("total", 500_000_000_000)
    }

    #[test]
    fn a_line_reads_back_as_it_was_written() {
        let l = line(51_005, "/srv/my data");
        assert_eq!(l.write(), "2026-12-24 14:10:05\tbegan\tdrive\tnas\t/srv/my data\tfree=12000000000 total=500000000000\n");
        assert_eq!(parse(l.write().as_bytes()), [l]);
        for (what, _) in WHATS {
            for (kind, _) in KINDS {
                let l = Line::new(5, what, kind, "", "");
                assert_eq!(parse(l.write().as_bytes()), [l]);
            }
        }
        // A name with a tab or an end of a line in it makes no line of its own.
        let odd = Line::new(5, What::Began, Kind::Service, "a\tb", "c\n1970-01-01 00:00:09\tended");
        assert_eq!(parse(odd.write().as_bytes()).len(), 1);
        // Words of a later version, a remark and nonsense are passed over.
        assert!(parse(b"# x\n2026-12-24 14:10:05\tflew\tdrive\tnas\t\t\n2026-13-24 14:10:05\tbegan\tdrive\tnas\t\t\n\n").is_empty());
    }

    /// A power cut leaves a line without its end, or zeros in its place. The lines before it stand, and the next one is
    /// not lost to it.
    #[test]
    fn a_line_cut_short_is_passed_over() {
        let folder = place("cut");
        add(&folder, DAY, &[line(1, "a"), line(2, "b")]).unwrap();
        for torn in [&b"2026-12-24 14:10:05\tbegan\tdrive\tnas\tc\tfree=12"[..], &[0u8; 300], b"2026-12-24 14:10:05\tbegan\tdr\0\0\0\0"] {
            let file = path(&folder, DAY);
            let whole = fs::read(&file).unwrap();
            fs::write(&file, [&whole[..], torn].concat()).unwrap();
            assert_eq!(parse(&fs::read(&file).unwrap()).len(), parse(&whole).len());
            let size = add(&folder, DAY, &[line(3, "d")]).unwrap();
            let now = fs::read(&file).unwrap();
            assert_eq!((now.len(), parse(&now).len()), (size, parse(&whole).len() + 1));
            assert!(!now.contains(&0) && now.starts_with(HEAD.as_bytes()));
        }
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn two_files_of_a_day_are_joined_and_no_line_counts_twice() {
        let (a, b) = (place("from"), place("to"));
        add(&a, DAY, &[line(1, "a"), line(5, "e")]).unwrap();
        add(&b, DAY, &[line(1, "a"), line(3, "c")]).unwrap();
        // What a later version wrote is kept, though not known here.
        let later = "2026-12-24 00:00:04\tflew\tdrive\tnas\t\t\n";
        let file = path(&b, DAY);
        fs::write(&file, fs::read_to_string(&file).unwrap() + later).unwrap();
        bring(&path(&a, DAY), DAY, &b).unwrap();
        assert!(!path(&a, DAY).exists() && fs::read_dir(&a).unwrap().count() == 0);
        let text = fs::read_to_string(&file).unwrap();
        assert_eq!(parse(text.as_bytes()), [line(1, "a"), line(3, "c"), line(5, "e")]);
        assert!(text.contains(later) && text.matches('#').count() == HEAD.matches('#').count());
        // Once more is no change, and a folder by its own name is not emptied.
        add(&a, DAY, &[line(3, "c")]).unwrap();
        bring(&path(&a, DAY), DAY, &b).unwrap();
        assert_eq!(fs::read_to_string(&file).unwrap(), text);
        assert!(bring(&file, DAY, &b).is_none() && fs::read_to_string(&file).unwrap() == text);
        for f in [a, b] {
            fs::remove_dir_all(f).unwrap();
        }
    }

    /// A person can have files of these names. One of ours begins with our words, or with as much of them as a power cut left.
    #[test]
    fn a_diary_is_known_by_its_first_words() {
        let folder = place("whose");
        add(&folder, DAY, &[line(1, "a")]).unwrap();
        let file = path(&folder, DAY);
        assert_eq!(is_ours(&file), Some(true));
        for (text, ours) in [(&b""[..], true), (b"# Task", true), (&[0; 300], true), (b"\xef\xbb\xbf# Taskbar System HUD: x", true), (b"Dear diary", false), (b"# Taskbar notes", false), (b"\n", false)] {
            fs::write(&file, text).unwrap();
            assert_eq!(is_ours(&file), Some(ours), "{text:?}");
        }
        assert_eq!(is_ours(&folder.join("none")), None);
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn only_its_own_files_are_taken_for_a_diary() {
        assert_eq!(day_in("2026-12-24.diary.txt"), Some(DAY));
        assert_eq!(day_in("2026-12-24.diary.old"), Some(DAY));
        for other in ["2026-12-24.txt", "my.diary.txt", "2026-12-24 notes.diary.txt", "2026-12-24.diary.txt.bak", "2026-02-30.diary.txt"] {
            assert_eq!(day_in(other), None, "{other}");
        }
    }
}
