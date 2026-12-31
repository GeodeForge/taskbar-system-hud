// Some of this is only shown on Windows.
#![cfg_attr(unix, allow(dead_code))]

//! The space left on each of this computer's drives, whether each disk says it is healthy, and on Linux whether each
//! RAID has all its disks. Read on a thread of its own, every half minute for the space and the RAIDs and every ten
//! minutes for the health, since asking Windows' storage service can take a second. On Linux the health comes from the
//! helper, if the person has added it (linux/helper.rs). Shared at /now with
//! the other figures, so another computer can show and watch them too. Not in the log's rows, whose
//! format 5 is unchanged; the diary beside them (diary.rs) keeps what changes, and once a day the space.

use crate::aside::{Aside, Each};
use std::sync::Mutex;
use std::time::Duration;

/// A drive and its space, in bytes: on Windows a fixed drive such as C:, on Linux a real file system's mount, such as
/// /.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Drive {
    pub name: String,
    pub total: u64,
    pub free: u64,
}

/// How little space left on a drive is worth a warning, which a person can set for each computer: a part of the drive
/// in percent, an amount in GB, and whether both have to be true or one is enough. A figure of 0 is left out.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Limits {
    pub percent: u32,
    pub gb: u32,
    pub both: bool,
}

impl Default for Limits {
    fn default() -> Limits {
        Limits { percent: 15, gb: 15, both: false }
    }
}

impl Limits {
    /// Whether the two make one warning together.
    fn joint(self) -> bool {
        self.both && self.percent > 0 && self.gb > 0
    }
}

impl Drive {
    fn below_part(&self, l: Limits) -> bool {
        self.total > 0 && (self.free as u128) * 100 < (self.total as u128) * l.percent as u128
    }

    fn below_room(&self, l: Limits) -> bool {
        self.total > 0 && self.free < l.gb as u64 * GB
    }

    /// Less than the part is free, as a warning of its own.
    pub fn under_part(&self, l: Limits) -> bool {
        !l.joint() && self.below_part(l)
    }

    /// Less than the amount is free, as a warning of its own; a large Windows update can need 15 GB. A drive smaller than
    /// the amount itself is spared it, and by the preset one smaller than 50 GB, such as a boot partition or a memory
    /// card, which might never have as much. An amount that a person chose holds for small drives too.
    pub fn under_room(&self, l: Limits) -> bool {
        let spared = l.gb == Limits::default().gb && self.total < ROOM_FROM;
        !l.joint() && !spared && self.total > l.gb as u64 * GB && self.below_room(l)
    }

    /// Not under a limit, but within 2% or 2 GB of it: a drive that goes up and down around one is not over it.
    pub fn nearly(&self, l: Limits, under: fn(&Drive, Limits) -> bool) -> bool {
        let wider = Limits { percent: if l.percent > 0 { l.percent + 2 } else { 0 }, gb: if l.gb > 0 { l.gb + 2 } else { 0 }, ..l };
        !under(self, l) && under(self, wider)
    }

    /// Less than both, where the person asked for both.
    pub fn under_both(&self, l: Limits) -> bool {
        l.joint() && self.below_part(l) && self.below_room(l)
    }

    /// Any of them, which the panel writes in red.
    pub fn low(&self, l: Limits) -> bool {
        self.under_part(l) || self.under_room(l) || self.under_both(l)
    }

    /// The part of it that is free, from 0 to 100.
    pub fn free_percent(&self) -> f64 {
        if self.total == 0 {
            0.0
        } else {
            self.free as f64 * 100.0 / self.total as f64
        }
    }
}

const GB: u64 = 1 << 30;
const ROOM_FROM: u64 = 50 * GB;

/// An amount of space as it is written everywhere: in GB, with one decimal.
pub fn written(bytes: u64) -> String {
    format!("{:.1} GB", bytes as f64 / GB as f64)
}

/// What a disk says of its own health, or the state of a RAID: good, a warning (a RAID that runs without all its
/// disks), or bad.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Health {
    Good,
    Warning,
    Bad,
}

impl Health {
    pub fn word(self) -> &'static str {
        match self {
            Health::Good => "good",
            Health::Warning => "warning",
            Health::Bad => "bad",
        }
    }

    pub fn from_word(word: &str) -> Option<Health> {
        Some(match word {
            "good" => Health::Good,
            "warning" => Health::Warning,
            "bad" => Health::Bad,
            _ => return None,
        })
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Disk {
    pub name: String,
    pub health: Health,
    /// A short hash of the disk's own serial number, by which two of one model are told apart; 0 where it is not known.
    /// It is too short to find the number from, or to know the disk by anywhere else.
    pub tag: u16,
}

/// This computer's drives and disks, as last read.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Drives {
    pub drives: Vec<Drive>,
    pub disks: Vec<Disk>,
    /// The RAIDs, by name, such as md0; on Linux only.
    pub arrays: Vec<Disk>,
    /// When its drives are low. Set here, for each computer, and not shared.
    pub limits: Limits,
}

impl Drives {
    /// The drive to show when there is room for one: one that is low before any other, and of those the one with the
    /// least space left for its size.
    pub fn fullest(&self) -> Option<&Drive> {
        self.drives.iter().filter(|d| d.total > 0).min_by(|a, b| b.low(self.limits).cmp(&a.low(self.limits)).then(a.free_percent().total_cmp(&b.free_percent())))
    }

    /// The disks that say they are not healthy.
    pub fn ailing(&self) -> impl Iterator<Item = &Disk> {
        self.disks.iter().filter(|d| d.health != Health::Good)
    }

    /// The RAIDs that run without all their disks, or do not run.
    pub fn broken(&self) -> impl Iterator<Item = &Disk> {
        self.arrays.iter().filter(|d| d.health != Health::Good)
    }
}

static LATEST: Mutex<Option<Drives>> = Mutex::new(None);
pub const SPACE_EVERY: Duration = Duration::from_secs(30);
const HEALTH_EVERY: u32 = 20;
/// The most drives and disks kept, read or shared.
pub const MOST: usize = 26;

pub fn latest() -> Drives {
    let mut now = LATEST.lock().unwrap().clone().unwrap_or_default();
    now.limits = own_limits();
    now
}

/// This computer's own limits, from the settings file.
#[cfg(unix)]
fn own_limits() -> Limits {
    let figure = |name: &str, most: u32, preset: u32| crate::linux::setting(name).and_then(|v| figure_in(&v)).filter(|n| *n <= most).unwrap_or(preset);
    let preset = Limits::default();
    Limits {
        percent: figure("DriveAlertPercent", 99, preset.percent),
        gb: figure("DriveAlertGB", 9999, preset.gb),
        both: figure("DriveAlertBoth", 1, 0) == 1,
    }
}

/// A figure as a person may write it: 15, 15%, 15 GB or 15.5.
#[cfg(unix)]
fn figure_in(text: &str) -> Option<u32> {
    let number: f64 = text.trim().trim_end_matches(|c: char| c == '%' || c == ' ' || c.is_ascii_alphabetic()).parse().ok()?;
    (0.0..=1e6).contains(&number).then_some(number.round() as u32)
}

#[cfg(windows)]
fn own_limits() -> Limits {
    limits_of(&saved_limits(), "")
}

/// Where this account keeps the limits that differ from the preset: a line for each computer, its address in Settings
/// (nothing for this one), the percent, the GB, and "and" or "or".
#[cfg(windows)]
const LIMITS: crate::Name = name!("DriveLimits");

#[cfg(windows)]
pub fn saved_limits() -> Vec<(String, Limits)> {
    decode_limits(&crate::remote::read_long_text(LIMITS).unwrap_or_default())
}

#[cfg(windows)]
pub fn save_limits(all: &[(String, Limits)]) -> bool {
    crate::remote::save_text(LIMITS, &encode_limits(all))
}

#[cfg(windows)]
pub fn limits_of(all: &[(String, Limits)], address: &str) -> Limits {
    all.iter().find(|l| l.0 == address.trim()).map(|l| l.1).unwrap_or_default()
}

/// The list was saved. A computer that is at another address now keeps the limits set for it, and those of one that is no
/// longer listed are let go.
#[cfg(windows)]
pub fn move_limits(moved: &[(String, String)], listed: &[String]) {
    let mut all = saved_limits();
    if carry(&mut all, moved, listed) {
        let _ = save_limits(&all);
    }
}

/// The same for whatever is kept by address (warn.rs has a choice that is). What was kept at the new address was another
/// computer's, so it goes, also when the one that comes there has nothing kept; and so does what is kept for a computer that
/// is not in the list any more, or the next one at its address would find it. What this computer has, which
/// is kept without an address, stays. Says whether anything changed.
#[cfg(windows)]
pub fn carry<T: Copy + PartialEq>(all: &mut Vec<(String, T)>, moved: &[(String, String)], listed: &[String]) -> bool {
    let before = all.clone();
    let stays = |address: &String| address.is_empty() || listed.iter().any(|l| l.trim() == address);
    all.retain(|l| stays(&l.0) && !moved.iter().any(|(from, to)| l.0 == from.trim() || l.0 == to.trim()));
    for (from, to) in moved {
        if let Some(kept) = before.iter().find(|l| l.0 == from.trim()).map(|l| l.1) {
            all.push((to.trim().to_string(), kept));
        }
    }
    *all != before
}

#[cfg(windows)]
fn encode_limits(all: &[(String, Limits)]) -> String {
    let line = |(address, l): &(String, Limits)| format!("{}|{}|{}|{}", address.trim(), l.percent, l.gb, if l.both { "and" } else { "or" });
    all.iter().filter(|a| a.1 != Limits::default()).map(line).collect::<Vec<_>>().join("\n")
}

#[cfg(windows)]
fn decode_limits(text: &str) -> Vec<(String, Limits)> {
    let read = |line: &str| {
        let p: Vec<&str> = line.trim().split('|').collect();
        let [address, percent, gb, way] = p[..] else { return None };
        let limits = Limits { percent: percent.parse().ok().filter(|n| *n <= 99)?, gb: gb.parse().ok().filter(|n| *n <= 9999)?, both: way == "and" };
        Some((address.to_string(), limits))
    };
    text.lines().filter_map(read).collect()
}

/// Asks each drive for its size and its free space.
pub type Rooms = Each<Option<(u64, u64)>>;

pub fn rooms() -> Rooms {
    Each::new(Duration::from_secs(2), Duration::from_secs(60), room)
}

/// The same of one drive, asked straight.
#[cfg(all(windows, test))]
pub fn room_now(root: &str) -> Option<(u64, u64)> {
    room(root)
}

pub fn start() {
    std::thread::spawn(|| {
        #[cfg(windows)]
        unsafe {
            use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        let mut asked = Asked::default();
        // A disk that hangs can hold up whoever asks for it, and then the others need a look the most.
        let mut rooms = rooms();
        let mut healths = Aside::start(Duration::from_secs(20), Duration::from_secs(300), || |()| health());
        let mut raids = Aside::start(Duration::from_secs(5), Duration::from_secs(60), || |()| arrays());
        loop {
            // On Linux the helper's findings are a small file to read, so they are taken each time.
            if cfg!(unix) || asked.due() {
                asked.take(healths.ask(()).flatten());
            }
            let now = Drives { drives: space(&mut rooms), disks: asked.disks.clone(), arrays: raids.ask(()).unwrap_or_default(), ..Default::default() };
            *LATEST.lock().unwrap() = Some(now);
            std::thread::sleep(SPACE_EVERY);
        }
    });
}

/// One round without asking the disks how they are, for the service before sign-in (early.rs): Windows does not let it ask.
#[cfg(windows)]
pub fn look_for_room(rooms: &mut Rooms) {
    *LATEST.lock().unwrap() = Some(Drives { drives: space(rooms), ..Default::default() });
}

/// What the disks last said. When Windows' storage service gives no answer they are asked again at the next round, and
/// what they said stands until then: a disk in trouble that is gone for a moment would be told as a new one after it.
#[derive(Default)]
struct Asked {
    disks: Vec<Disk>,
    missed: u32,
    /// The rounds left until they are asked again.
    wait: u32,
}

impl Asked {
    const MISSED: u32 = 5;

    /// Called at each round.
    fn due(&mut self) -> bool {
        self.wait = self.wait.saturating_sub(1);
        self.wait == 0
    }

    fn take(&mut self, said: Option<Vec<Disk>>) {
        self.missed = if said.is_some() { 0 } else { self.missed + 1 };
        match said {
            Some(disks) => (self.disks, self.wait) = (disks, HEALTH_EVERY),
            None if self.missed < Self::MISSED => self.wait = 1,
            None => (self.disks, self.wait) = (Vec::new(), HEALTH_EVERY),
        }
    }
}

/// A name fit to show and to write in JSON: letters, digits, spaces and the marks a drive's name or path holds, and
/// no more than 40 of them.
pub fn tidy(name: &str) -> String {
    let fits = |c: &char| c.is_alphanumeric() || matches!(c, ' ' | ':' | '/' | '\\' | '-' | '_' | '.' | '(' | ')');
    name.chars().filter(fits).take(40).collect::<String>().trim().to_string()
}

/// The drives and disks as /now gives them, after the other figures: "drives":[...],"disks":[...]. "low" is by this
/// computer's own limits, for its own page; a computer that shows these meters goes by the limits set there.
pub fn json(d: &Drives) -> String {
    let name = |n: &str| tidy(n).replace('\\', "\\\\");
    let drives: Vec<String> =
        d.drives.iter().take(MOST).map(|x| format!(r#"{{"name":"{}","total":{},"free":{},"low":{}}}"#, name(&x.name), x.total, x.free, x.low(d.limits))).collect();
    let states = |list: &[Disk]| -> String {
        let tag = |x: &Disk| if x.tag == 0 { String::new() } else { format!(r#","tag":{}"#, x.tag) };
        let each: Vec<String> =
            list.iter().take(MOST).map(|x| format!(r#"{{"name":"{}","health":"{}"{}}}"#, name(&x.name), x.health.word(), tag(x))).collect();
        each.join(",")
    };
    format!(r#""drives":[{}],"disks":[{}],"arrays":[{}]"#, drives.join(","), states(&d.disks), states(&d.arrays))
}

/// The size and the free space of a fixed drive.
#[cfg(windows)]
fn room(root: &str) -> Option<(u64, u64)> {
    use windows::core::HSTRING;
    use windows::Win32::Storage::FileSystem::{GetDiskFreeSpaceExW, GetDriveTypeW};
    const DRIVE_FIXED: u32 = 3;
    let at = HSTRING::from(root);
    if unsafe { GetDriveTypeW(&at) } != DRIVE_FIXED {
        return None;
    }
    let (mut free, mut total) = (0u64, 0u64);
    unsafe { GetDiskFreeSpaceExW(&at, Some(&mut free), Some(&mut total), None).ok()? };
    Some((total, free))
}

#[cfg(windows)]
fn space(rooms: &mut Rooms) -> Vec<Drive> {
    use windows::Win32::Storage::FileSystem::GetLogicalDriveStringsW;
    let mut roots = [0u16; 256];
    let length = unsafe { GetLogicalDriveStringsW(Some(&mut roots)) } as usize;
    let mut found = Vec::new();
    let there: Vec<String> = roots[..length.min(roots.len())].split(|c| *c == 0).filter(|r| !r.is_empty()).map(String::from_utf16_lossy).collect();
    rooms.keep(|place| there.iter().any(|t| t == place));
    for root in there {
        if let Some((total, free)) = rooms.ask(&root).flatten().filter(|s| s.0 > 0) {
            found.push(Drive { name: root.trim_end_matches('\\').to_string(), total, free });
        }
        if found.len() >= MOST {
            break;
        }
    }
    found
}

/// The tag of a disk: by its serial number, or by what else Windows knows it by where it gives none.
pub fn tag_of(serial: &str, unique: &str) -> u16 {
    let given = |s: &&str| s.chars().any(|c| c.is_alphanumeric() && c != '0');
    let Some(own) = [serial.trim(), unique.trim()].into_iter().find(given) else { return 0 };
    let hash = crate::alert::mark(&["disk", own]);
    // 0 stands for not known.
    ((hash >> 48 ^ hash >> 32 ^ hash >> 16 ^ hash) as u16).max(1)
}

#[cfg(windows)]
static SPINNING: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// How many disks with a motor Windows' storage service lists, for the watts (power_read.rs).
#[cfg(windows)]
pub fn spinning() -> usize {
    SPINNING.load(std::sync::atomic::Ordering::Relaxed)
}

/// Whether a disk has a motor, by the service's MediaType and BusType: 3 is a hard disk. A disk that is only a file, or on another
/// computer (iSCSI 9, virtual 14, file-backed virtual 15), draws nothing here.
#[cfg(windows)]
fn has_motor(media: &str, bus: &str) -> bool {
    media == "3" && !["9", "14", "15"].contains(&bus)
}

/// Each physical disk's own word on its health, from Windows' storage service (MSFT_PhysicalDisk, which needs no
/// administrator). A disk that gives no answer, or says it does not know, is left out. None if the service itself did not
/// answer to the end.
#[cfg(windows)]
fn health() -> Option<Vec<Disk>> {
    use windows::core::{w, BSTR};
    use windows::Win32::System::Com::*;
    use windows::Win32::System::Rpc::{RPC_C_AUTHN_WINNT, RPC_C_AUTHZ_NONE};
    use windows::Win32::System::Variant::{VariantToStringAlloc, VARIANT};
    use windows::Win32::System::Wmi::*;
    let read = || unsafe {
        let locator: IWbemLocator = CoCreateInstance(&WbemLocator, None, CLSCTX_INPROC_SERVER).ok()?;
        let nothing = BSTR::new();
        let services = locator
            .ConnectServer(&BSTR::from("root\\Microsoft\\Windows\\Storage"), &nothing, &nothing, &nothing, 0, &nothing, None)
            .ok()?;
        CoSetProxyBlanket(&services, RPC_C_AUTHN_WINNT, RPC_C_AUTHZ_NONE, None, RPC_C_AUTHN_LEVEL_CALL, RPC_C_IMP_LEVEL_IMPERSONATE, None, EOAC_NONE)
            .ok()?;
        let question = BSTR::from("SELECT FriendlyName, HealthStatus, SerialNumber, UniqueId, MediaType, BusType FROM MSFT_PhysicalDisk");
        let flags = WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY;
        let answer = services.ExecQuery(&BSTR::from("WQL"), &question, flags, None).ok()?;
        let (mut disks, mut motors) = (Vec::new(), 0);
        loop {
            let mut row = [None];
            let mut count = 0;
            let said = answer.Next(10_000, &mut row, &mut count);
            if said.is_err() || said.0 == WBEM_S_TIMEDOUT.0 {
                return None;
            }
            let Some(row) = row[0].take().filter(|_| count == 1) else { break };
            let get = |name| {
                let mut value = VARIANT::default();
                row.Get(name, 0, &mut value, None, None).ok().map(|_| value)
            };
            let text = |v: &VARIANT| {
                let copied = VariantToStringAlloc(v).ok()?;
                let text = copied.to_string().ok();
                CoTaskMemFree(Some(copied.0 as *const _));
                text
            };
            let own = |name| get(name).and_then(|v| text(&v)).unwrap_or_default();
            motors += has_motor(&own(w!("MediaType")), &own(w!("BusType"))) as usize;
            let name = own(w!("FriendlyName"));
            // 0 healthy, 1 warning, 2 unhealthy, 5 unknown.
            let health = match get(w!("HealthStatus")).and_then(|v| text(&v)).as_deref() {
                Some("0") => Health::Good,
                Some("1") => Health::Warning,
                Some("2") => Health::Bad,
                _ => continue,
            };
            disks.push(Disk { name: tidy(&name), health, tag: tag_of(&own(w!("SerialNumber")), &own(w!("UniqueId"))) });
            if disks.len() >= MOST {
                break;
            }
        }
        SPINNING.store(motors, std::sync::atomic::Ordering::Relaxed);
        Some(disks)
    };
    read()
}

#[cfg(windows)]
fn arrays() -> Vec<Disk> {
    Vec::new()
}

/// The RAIDs the kernel keeps: its own (/proc/mdstat) and the ZFS pools. Both can be read without any rights.
#[cfg(unix)]
fn arrays() -> Vec<Disk> {
    static SEEN: Mutex<Vec<(String, usize)>> = Mutex::new(Vec::new());
    let mut found = raids_in(&std::fs::read_to_string("/proc/mdstat").unwrap_or_default(), &mut SEEN.lock().unwrap());
    found.extend(pools_in(std::path::Path::new("/proc/spl/kstat/zfs")));
    found.truncate(MOST);
    found
}

/// Each RAID in /proc/mdstat. The line after its name holds how many disks it is made for and how many it has, [3/2],
/// and a map such as [UU_], with _ for one that is not there. A disk that failed is marked (F) until it is taken out.
/// Nothing is wrong with:
/// - the entry that only holds the settings of a RAID made by the computer's firmware, which never runs;
/// - one new disk that is being filled or waits its turn to be, with no failed one beside it;
/// - a mirror over four bays or more with at least two disks in it, where the gaps are at its end or are half of it or
///   more, since some NAS makers keep their system on one made for every bay, and the empty bays are no loss. Such a
///   mirror of four that lost its last disk looks the same, so `seen` keeps the most disks each RAID has had.
#[cfg(unix)]
fn raids_in(mdstat: &str, seen: &mut Vec<(String, usize)>) -> Vec<Disk> {
    let mut found: Vec<Disk> = Vec::new();
    let (mut failed, mut mirror, mut gaps) = (false, false, 0);
    for line in mdstat.lines() {
        if let Some((name, rest)) = line.split_once(" : ").filter(|(n, _)| n.starts_with("md")) {
            let runs = rest.split(' ').next() == Some("active");
            (failed, mirror, gaps) = (rest.contains("(F)"), rest.contains(" raid1 "), 0);
            found.push(Disk { name: tidy(name), health: if runs { Health::Good } else { Health::Bad }, tag: 0 });
            continue;
        }
        let Some(last) = found.last_mut().filter(|_| line.starts_with([' ', '\t'])) else { continue };
        if last.health == Health::Bad {
            if line.contains("super external:") && !line.contains("super external:/") {
                found.pop();
            }
            continue;
        }
        let maps = line.split_whitespace().filter_map(|w| w.strip_prefix('[')?.strip_suffix(']'));
        if let Some(map) = maps.into_iter().find(|m| !m.is_empty() && m.chars().all(|c| c == 'U' || c == '_')) {
            let there = map.matches('U').count();
            gaps = map.len() - there;
            let most = match seen.iter_mut().find(|s| s.0 == last.name) {
                Some(s) => {
                    s.1 = s.1.max(there);
                    s.1
                }
                None => {
                    seen.push((last.name.clone(), there));
                    there
                }
            };
            let empty_bays = mirror && map.len() >= 4 && there >= 2 && there >= most && (!map.trim_end_matches('_').contains('_') || gaps * 2 >= map.len());
            if gaps > 0 && (failed || !empty_bays) {
                last.health = Health::Warning;
            }
        }
        let filling = ["recovery =", "reshape =", "=DELAYED", "=PENDING"].iter().any(|w| line.contains(w));
        if filling && !failed && gaps == 1 {
            last.health = Health::Good;
        }
    }
    found
}

/// Each ZFS pool and the state its kernel module gives.
#[cfg(unix)]
fn pools_in(root: &std::path::Path) -> Vec<Disk> {
    let Ok(all) = std::fs::read_dir(root) else { return Vec::new() };
    let mut found: Vec<Disk> = all
        .flatten()
        .filter_map(|e| {
            let state = std::fs::read_to_string(e.path().join("state")).ok()?;
            let health = match state.trim() {
                "ONLINE" => Health::Good,
                "DEGRADED" => Health::Warning,
                _ => Health::Bad,
            };
            Some(Disk { name: tidy(&e.file_name().to_string_lossy()), health, tag: 0 })
        })
        .collect();
    found.sort_by(|a, b| a.name.cmp(&b.name));
    found
}

/// The file systems a person keeps files on; the rest of /proc/mounts is the system's own.
#[cfg(unix)]
const REAL: [&str; 14] = ["ext2", "ext3", "ext4", "xfs", "btrfs", "zfs", "f2fs", "vfat", "exfat", "ntfs", "ntfs3", "fuseblk", "jfs", "bcachefs"];

#[cfg(unix)]
fn space(rooms: &mut Rooms) -> Vec<Drive> {
    let Some(mounts) = mounts_in("/proc/self/mountinfo") else { return Vec::new() };
    let there = real_mounts(&mounts);
    rooms.keep(|place| there.iter().any(|t| t.1 == place));
    space_in(&mounts, &mut |path| rooms.ask(path).flatten())
}

/// The list of mounts. The name of a folder can be any bytes, and one that is no text hides that drive alone.
#[cfg(unix)]
fn mounts_in(file: &str) -> Option<String> {
    Some(String::from_utf8_lossy(&std::fs::read(file).ok()?).into_owned())
}

/// The size and the free space of the file system at a place.
#[cfg(unix)]
fn room(path: &str) -> Option<(u64, u64)> {
    let path = std::ffi::CString::new(path).ok()?;
    let mut stat: libc::statvfs = unsafe { std::mem::zeroed() };
    if unsafe { libc::statvfs(path.as_ptr(), &mut stat) } != 0 {
        return None;
    }
    let block = stat.f_frsize as u64;
    Some((stat.f_blocks as u64 * block, stat.f_bavail as u64 * block))
}

/// The drives among the mounts, with the size and the free space that `ask` gives for a place. A device mounted twice,
/// such as one btrfs volume in two places, counts once. So does a ZFS pool, whose datasets all share its room: each
/// gives its own files and the pool's free space as its size, so the pool is all their files and the free space
/// (an empty dataset alone always looks free).
#[cfg(unix)]
fn space_in(mounts: &str, ask: &mut dyn FnMut(&str) -> Option<(u64, u64)>) -> Vec<Drive> {
    let mut found: Vec<Drive> = Vec::new();
    let mut devices = Vec::new();
    let mut pools: Vec<(String, usize)> = Vec::new();
    for (device, path, pool) in real_mounts(mounts) {
        if devices.contains(&device) {
            continue;
        }
        let Some((total, free)) = ask(&path).filter(|s| s.0 > 0) else { continue };
        devices.push(device);
        if let Some(drive) = pool.as_ref().and_then(|p| pools.iter().find(|k| k.0 == *p)).and_then(|k| found.get_mut(k.1)) {
            let used = drive.total.saturating_sub(drive.free) + total.saturating_sub(free);
            drive.free = drive.free.max(free);
            drive.total = used + drive.free;
            continue;
        }
        if found.len() >= MOST {
            continue;
        }
        pools.extend(pool.map(|p| (p, found.len())));
        found.push(Drive { name: path, total, free });
    }
    found
}

/// The device, the place and, for ZFS, the pool of each real file system in /proc/self/mountinfo, with the snaps' read-only images left
/// out. A line has the place and how it is mounted there, then " - ", the kind, the device and the options of the file
/// system itself. Only those last ones tell a medium that cannot be written to: the service runs where systemd has
/// mounted every place read-only for it.
#[cfg(unix)]
fn real_mounts(mounts: &str) -> Vec<(String, String, Option<String>)> {
    mounts
        .lines()
        .filter_map(|line| {
            let (here, system) = line.split_once(" - ")?;
            let path = here.split(' ').nth(4)?.replace("\\040", " ");
            let mut parts = system.split(' ');
            let (kind, device) = (parts.next()?, parts.next()?);
            // The image of an installer, for one, is full by design.
            let fixed = parts.next().is_some_and(|o| o.split(',').next() == Some("ro"));
            let pool = (kind == "zfs").then(|| device.split('/').next().unwrap_or(device).to_string());
            (!fixed && REAL.contains(&kind) && !path.starts_with("/snap/")).then(|| (device.to_string(), path, pool))
        })
        .collect()
}

#[cfg(unix)]
fn health() -> Option<Vec<Disk>> {
    Some(crate::linux::helper::found().map(|f| f.disks).unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A folder's name can be any bytes. One that is no text hides its own drive and no other.
    #[cfg(unix)]
    #[test]
    fn an_odd_name_hides_one_drive_alone() {
        let file = std::env::temp_dir().join(format!("hud-mounts-{}", std::process::id()));
        std::fs::write(&file, b"1 0 8:1 / / rw - ext4 /dev/sda1 rw\n2 1 8:2 / /mnt/K\xfcche rw - ext4 /dev/sdb1 rw\n3 1 8:3 / /data rw - ext4 /dev/sdc1 rw\n").unwrap();
        let mounts = mounts_in(file.to_str().unwrap()).unwrap();
        let found = space_in(&mounts, &mut |place| ["/", "/data"].contains(&place).then_some((10, 5)));
        assert_eq!(found.iter().map(|d| d.name.as_str()).collect::<Vec<_>>(), ["/", "/data"]);
        std::fs::remove_file(file).unwrap();
    }

    /// A drive that gave no answer and is then unplugged is not waited for any more, so nothing is said of it.
    #[test]
    fn a_drive_that_is_gone_is_forgotten() {
        fn room(place: &str) -> Option<(u64, u64)> {
            if place == "not there" {
                std::thread::sleep(Duration::from_secs(600));
            }
            Some((10, 5))
        }
        let mut rooms: Rooms = Each::new(Duration::from_millis(100), Duration::from_secs(60), room);
        assert_eq!((rooms.ask("not there"), rooms.waiting()), (None, 1));
        let _ = space(&mut rooms);
        assert_eq!(rooms.waiting(), 0);
    }

    #[test]
    fn a_drive_is_low_below_15_percent_and_below_15_gb() {
        let d = |total, free| Drive { name: "C:".into(), total, free };
        let l = Limits::default();
        assert!(d(1000, 149).under_part(l) && !d(1000, 150).under_part(l) && !d(0, 0).under_part(l));
        // A large drive has the one warning well before the other; a small one the other way round.
        assert!(d(1000 * GB, 100 * GB).under_part(l) && !d(1000 * GB, 100 * GB).under_room(l));
        assert!(d(60 * GB, 14 * GB).under_room(l) && !d(60 * GB, 14 * GB).under_part(l) && !d(60 * GB, 15 * GB).under_room(l));
        // A memory card or a boot partition never has 15 GB free.
        assert!(!d(32 * GB, 12 * GB).low(l) && !d(GB, GB / 2).low(l));
        assert!(d(u64::MAX, u64::MAX / 10).under_part(l));
        let all = Drives { drives: vec![d(1000, 500), d(100, 20), d(0, 0)], ..Default::default() };
        assert_eq!(all.fullest().unwrap().total, 100);
        assert_eq!(d(200, 50).free_percent(), 25.0);
    }

    /// The limits a person set: other figures, both together, and a figure left out.
    #[test]
    fn the_limits_can_be_set() {
        let d = |total, free| Drive { name: "C:".into(), total: total * GB, free: free * GB };
        let l = |percent, gb, both| Limits { percent, gb, both };
        assert!(d(4000, 190).low(l(5, 15, false)) && !d(4000, 210).low(l(5, 15, false)));
        assert!(d(4000, 210).under_room(l(5, 250, false)));
        assert!(!d(120, 100).low(l(5, 200, false)), "a drive smaller than the amount");
        // Both: 10% of a large drive is plenty, and 14 GB of a small one is not yet 15%.
        let both = l(15, 15, true);
        assert!(!d(4000, 400).low(both) && !d(60, 14).low(both) && d(60, 8).low(both) && d(4000, 14).low(both));
        assert!(d(60, 8).under_both(both) && !d(60, 8).under_part(both) && !d(60, 8).under_room(both), "one warning");
        assert!(d(32, 3).low(both));
        for way in [false, true] {
            assert!(d(1000, 100).low(l(15, 0, way)) && !d(1000, 200).low(l(15, 0, way)), "the GB left out");
            assert!(!d(1000, 100).low(l(0, 15, way)) && d(1000, 10).low(l(0, 15, way)), "the percent left out");
            assert!(!d(1000, 0).low(l(0, 0, way)));
        }
        // An amount that a person chose holds for a small drive too, and the preset one does not.
        assert!(d(32, 4).under_room(l(0, 5, false)) && d(32, 4).under_room(l(0, 5, true)) && !d(32, 12).low(l(0, 15, false)));
        // Near a limit, also for a drive hardly larger than it.
        let near = |drive: Drive, l| (drive.under_room(l), drive.nearly(l, Drive::under_room));
        assert_eq!([d(51, 49), d(200, 49), d(200, 51), d(200, 52)].map(|x| near(x, l(0, 50, false))), [(true, false), (true, false), (false, true), (false, false)]);
    }

    #[cfg(windows)]
    #[test]
    fn the_limits_are_kept_by_address() {
        let l = |percent, gb, both| Limits { percent, gb, both };
        let all = [(String::new(), l(10, 15, false)), ("nas:8770".to_string(), l(5, 2000, true)), ("pi:8770".to_string(), Limits::default())];
        let text = encode_limits(&all);
        assert_eq!(text, "|10|15|or\nnas:8770|5|2000|and");
        let read = decode_limits(&text);
        assert_eq!([" nas:8770 ", "pi:8770", "new:1", ""].map(|a| limits_of(&read, a)), [all[1].1, Limits::default(), Limits::default(), all[0].1]);
        // A computer listed at another address keeps its limits; two that change places each keep their own.
        let (mut kept, go) = (read.clone(), |a: &str, b: &str| (a.to_string(), b.to_string()));
        // A full list has no empty row, and what this computer has stays all the same.
        let listed = ["100.64.0.9:8770", " pi:8770"].map(String::from);
        assert!(carry(&mut kept, &[go("nas:8770", "100.64.0.9:8770")], &listed));
        assert_eq!(["100.64.0.9:8770", "nas:8770", ""].map(|a| limits_of(&kept, a)), [all[1].1, Limits::default(), all[0].1]);
        assert!(!carry(&mut kept, &[go("other:1", "another:1")], &listed));
        let two = [("a:1".to_string(), l(1, 1, false)), ("b:1".to_string(), l(2, 2, false))];
        let mut swapped = two.to_vec();
        assert!(carry(&mut swapped, &[go("a:1", "b:1"), go("b:1", "a:1")], &two.clone().map(|t| t.0)));
        assert_eq!(["a:1", "b:1"].map(|a| limits_of(&swapped, a)), [two[1].1, two[0].1]);
        assert!(decode_limits("nas|5\nnas|5|x|or\n|500|1|or\n\n").is_empty());
    }

    #[test]
    fn drives_are_written_as_json_that_reads_back() {
        let d = Drives {
            drives: vec![Drive { name: "C:".into(), total: 512, free: 64 }, Drive { name: "/mnt/my \"data\"".into(), total: 9, free: 1 }],
            disks: vec![Disk { name: "Samsung SSD 990".into(), health: Health::Warning, tag: 0 }],
            arrays: vec![Disk { name: "md0".into(), health: Health::Good, tag: 0 }],
            ..Default::default()
        };
        let text = json(&d);
        assert_eq!(
            text,
            r#""drives":[{"name":"C:","total":512,"free":64,"low":true},{"name":"/mnt/my data","total":9,"free":1,"low":true}],"disks":[{"name":"Samsung SSD 990","health":"warning"}],"arrays":[{"name":"md0","health":"good"}]"#
        );
        assert_eq!(tidy("\u{202e}evil<script>"), "evilscript");
        assert_eq!(Health::from_word("bad"), Some(Health::Bad));
    }

    /// A disk's tag stays with it and goes to the computers that show it, and is never the number itself.
    #[test]
    fn a_disk_has_a_tag_of_its_own() {
        assert_eq!(tag_of(" S4XBNF0M123456 ", "eui.1"), tag_of("S4XBNF0M123456", "eui.2"));
        assert_ne!(tag_of("S4XBNF0M123456", ""), tag_of("S4XBNF0M123457", ""));
        assert!(tag_of("", "eui.1") > 0 && tag_of("0000 0000", "eui.1") == tag_of("", "eui.1"));
        assert_eq!([tag_of("", " "), tag_of("....", "0")], [0; 2], "not known");
        let mut d = Drives { disks: vec![Disk { name: "a".into(), health: Health::Bad, tag: 513 }], ..Default::default() };
        d.disks.push(Disk { name: "a".into(), health: Health::Good, tag: 0 });
        let text = json(&d);
        assert!(text.contains(r#""disks":[{"name":"a","health":"bad","tag":513},{"name":"a","health":"good"}]"#), "{text}");
        #[cfg(windows)]
        assert_eq!(crate::other::read(format!(r#"{{"host":"pc",{text}}}"#).as_bytes()).unwrap().drives.disks, d.disks);
        #[cfg(windows)]
        assert_eq!(crate::other::read(br#"{"host":"pc","disks":[{"name":"a","health":"bad","tag":"x"}]}"#).unwrap().drives.disks[0].tag, 0);
    }

    /// What the disks said stands over a moment without an answer, and not for good.
    #[test]
    fn a_missed_answer_takes_no_disk_away() {
        let one = vec![Disk { name: "a".into(), health: Health::Bad, tag: 1 }];
        let mut asked = Asked::default();
        assert!(asked.due());
        asked.take(Some(one.clone()));
        assert_eq!((1..=HEALTH_EVERY).filter(|_| asked.due()).count(), 1, "ten minutes later");
        for _ in 1..Asked::MISSED {
            asked.take(None);
            assert!(asked.disks == one && asked.due(), "asked again at the next round");
        }
        asked.take(None);
        assert!(asked.disks.is_empty() && !asked.due());
        asked.take(Some(one.clone()));
        asked.take(None);
        assert_eq!(asked.disks, one);
    }

    #[cfg(unix)]
    #[test]
    fn only_real_file_systems_are_counted() {
        let mounts = "113 82 0:24 / /sys rw shared:15 - sysfs sysfs rw\n\
            82 67 8:2 / / rw,relatime shared:1 - ext4 /dev/sda2 rw,errors=remount-ro\n\
            84 82 7:3 / /snap/core/1 ro - squashfs /dev/loop3 ro\n\
            85 82 8:17 / /mnt/my\\040disk rw - btrfs /dev/sdb1 rw\n86 82 0:5 / /run rw - tmpfs tmpfs rw\n\
            87 82 8:17 /home /home rw - btrfs /dev/sdb1 rw\n";
        let found = real_mounts(mounts);
        assert_eq!(found.iter().map(|m| m.1.as_str()).collect::<Vec<_>>(), ["/", "/mnt/my disk", "/home"]);
        // As the service sees them, under ProtectSystem=strict: each place read-only, the file systems not.
        let kept = real_mounts("381 255 8:48 / / ro,relatime shared:261 - ext4 /dev/sdd rw,discard\n\
            560 381 8:48 /var/lib/taskbar-system-hud /var/lib/taskbar-system-hud rw - ext4 /dev/sdd rw,discard\n\
            561 381 8:64 / /srv/data ro,relatime - ext4 /dev/sde rw\n");
        assert_eq!(kept.iter().map(|m| m.1.as_str()).collect::<Vec<_>>(), ["/", "/var/lib/taskbar-system-hud", "/srv/data"]);
        // The datasets of one pool are one, and a medium that cannot be written to is left out.
        let found = real_mounts("1 0 0:1 / /vault rw - zfs vault rw\n2 0 0:2 / /srv/b rw - zfs vault/a/b rw\n3 0 11:0 / /media rw - vfat /dev/sr0 ro\n");
        let vault = || Some("vault".to_string());
        assert_eq!(found, [("vault".into(), "/vault".into(), vault()), ("vault/a/b".into(), "/srv/b".into(), vault())]);
    }

    /// A pool of 10 TB with its files in a dataset below it is as full as the pool is.
    #[cfg(unix)]
    #[test]
    fn a_zfs_pool_is_one_drive_as_full_as_the_pool() {
        let mounts = "1 0 0:1 / /vault rw - zfs vault rw\n2 0 0:2 / /vault/media rw - zfs vault/media rw\n3 0 0:3 / /vault/docs rw - zfs vault/docs rw\n\
            4 0 0:2 / /srv/media rw - zfs vault/media rw\n5 0 8:1 / / rw - ext4 /dev/sda1 rw\n";
        let pool = |free: u64| {
            let found = space_in(mounts, &mut |path| match path {
                "/vault" => Some((free, free)),
                "/vault/media" => Some((9000 * GB + free, free)),
                "/vault/docs" => Some((700 * GB + free, free)),
                "/" => Some((100 * GB, 50 * GB)),
                _ => panic!("{path} is asked twice"),
            });
            assert_eq!(found.len(), 2);
            found[0].clone()
        };
        let l = Limits::default();
        assert_eq!(pool(512 * GB), Drive { name: "/vault".into(), total: 10212 * GB, free: 512 * GB });
        assert!(pool(512 * GB).under_part(l) && pool(14 * GB).under_room(l) && pool(0).under_room(l) && !pool(3000 * GB).low(l));
    }

    #[cfg(unix)]
    #[test]
    fn limits_are_read_as_people_write_them() {
        assert_eq!(["15", " 10% ", "15 GB", "15.5", "0"].map(figure_in), [Some(15), Some(10), Some(15), Some(16), Some(0)]);
        assert_eq!(["", "ten", "-3", "%"].map(figure_in), [None; 4]);
    }

    /// Whole, without a disk, rebuilding, and not running; and ZFS pools.
    #[cfg(unix)]
    #[test]
    fn a_raid_without_all_its_disks_is_seen() {
        let mdstat = "Personalities : [raid1] [raid6] [raid5] [raid4]\n\
            md0 : active raid1 sdb1[1] sda1[0]\n      976630464 blocks super 1.2 [2/2] [UU]\n      bitmap: 0/8 pages [0KB], 65536KB chunk\n\n\
            md1 : active raid5 sdc1[0] sde1[3](F) sdd1[1]\n      1953260544 blocks level 5, 512k chunk, algorithm 2 [3/2] [UU_]\n\
            \x20     [>....................]  recovery =  0.5% (5000/976630272) finish=90.1min speed=180000K/sec\n\n\
            md2 : inactive sdf1[0](S)\n      976630464 blocks\n\nunused devices: <none>\n";
        let found: Vec<(String, Health)> = raids_in(mdstat, &mut Vec::new()).into_iter().map(|d| (d.name, d.health)).collect();
        assert_eq!(found, [("md0".into(), Health::Good), ("md1".into(), Health::Warning), ("md2".into(), Health::Bad)]);
        assert!(raids_in("Personalities : \nunused devices: <none>\n", &mut Vec::new()).is_empty());
        // The settings of a firmware RAID, a new disk being filled, and a NAS maker's system
        // mirror with empty bays are no trouble; a mirror that lost a disk is.
        let healthy = "md126 : active raid1 sda[1] sdb[0]\n      1953511424 blocks super external:/md127/0 [2/2] [UU]\n\n\
            md127 : inactive sdb[1](S) sda[0](S)\n      6306 blocks super external:imsm\n\n\
            md5 : active raid5 sdc1[0] sde1[3] sdd1[1]\n      100 blocks level 5, 512k chunk, algorithm 2 [3/2] [UU_]\n\
            \x20     [>....................]  recovery =  0.5% (5000/976630272) finish=90.1min speed=180000K/sec\n\n\
            md6 : active raid1 sda1[0] sdb1[1]\n      2490176 blocks [12/2] [UU__________]\n";
        let found = raids_in(healthy, &mut Vec::new());
        assert!(found.iter().all(|d| d.health == Health::Good) && found.len() == 3, "{found:?}");
        let lost = raids_in("md1 : active raid1 sda1[0]\n      100 blocks super 1.2 [2/1] [U_]\n\nmd2 : active raid1 sda1[0] sdb1[1] sdc1[2](F) sdd1[3]\n      100 blocks [4/3] [UU_U]\n", &mut Vec::new());
        assert!(lost.iter().all(|d| d.health == Health::Warning) && lost.len() == 2);
        // The failed disk taken out; a mirror of four that loses its last ones while it is watched;
        // a RAID6 without two disks while the first new one fills; and one that waits its turn.
        let state = |kind: &str, map: &str, more: &str, seen: &mut Vec<(String, usize)>| {
            raids_in(&format!("md7 : active {kind} sda1[0] sdb1[1]\n      100 blocks [4/3] [{map}]\n{more}"), seen)[0].health
        };
        let mut fresh = Vec::new();
        assert_eq!(state("raid1", "UU_U", "", &mut Vec::new()), Health::Warning);
        assert_eq!(["UU__", "U_U_", "UUU_"].map(|m| state("raid1", m, "", &mut Vec::new())), [Health::Good; 3], "empty bays");
        assert_eq!(["UUUU", "UUU_", "UU__"].map(|m| state("raid1", m, "", &mut fresh)), [Health::Good, Health::Warning, Health::Warning]);
        let filling = "      [=>....]  recovery =  5.0% (1/20) finish=9.1min speed=1K/sec\n";
        assert_eq!(state("raid6", "UUUU__", filling, &mut Vec::new()), Health::Warning);
        assert_eq!(state("raid6", "UUUUU_", filling, &mut Vec::new()), Health::Good);
        assert_eq!(state("raid5", "UU_", "      \tresync=DELAYED\n", &mut Vec::new()), Health::Good);
        let root = std::env::temp_dir().join(format!("hud-zfs-{}", std::process::id()));
        for (pool, state) in [("vault", "ONLINE\n"), ("cold", "DEGRADED\n"), ("lost", "SUSPENDED\n")] {
            std::fs::create_dir_all(root.join(pool)).unwrap();
            std::fs::write(root.join(pool).join("state"), state).unwrap();
        }
        std::fs::write(root.join("dbgmsg"), "").unwrap();
        let found: Vec<(String, Health)> = pools_in(&root).into_iter().map(|d| (d.name, d.health)).collect();
        let _ = std::fs::remove_dir_all(&root);
        assert_eq!(found, [("cold".into(), Health::Warning), ("lost".into(), Health::Bad), ("vault".into(), Health::Good)]);
    }

    /// Only a hard disk that is really here spins.
    #[cfg(windows)]
    #[test]
    fn a_disk_with_a_motor_is_told_from_the_others() {
        let spins = [("3", "11"), ("3", "7"), ("4", "17"), ("0", "7"), ("", ""), ("3", "15"), ("3", "9")].map(|(m, b)| has_motor(m, b));
        assert_eq!(spins, [true, true, false, false, false, false, false]);
    }

    /// Reads this computer's drives, to look at by eye.
    #[test]
    #[ignore = "reads this machine; run with --ignored --nocapture"]
    fn this_computer() {
        #[cfg(windows)]
        unsafe {
            let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
        }
        println!("{:#?}", space(&mut rooms()));
        println!("{:#?}", health());
        #[cfg(windows)]
        println!("{} with a motor", spinning());
    }
}
