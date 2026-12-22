//! Notices when something needs a look: a listed computer that has stopped answering, a drive running out of room, a
//! disk or a RAID in trouble, a container that failed, and a temperature that stays red. On Windows the notice comes
//! from the icon by the clock, without a sound, and Windows' do-not-disturb holds it back as it does others. On Linux
//! it goes to the person's phone, if they have set that up (linux/phone.rs).
//!
//! On by default on Windows: each cause is rare, and the reason to watch several computers is to hear when one is in
//! trouble. A cause is not told again and again (see `again`), so a computer that comes and goes does not nag. A
//! computer that never answered since the meters started is not told about: its tile already shows its address, and it
//! may simply be off.

use crate::drives::{Disk, Drives, Health};
use crate::lang::fill;
use crate::more::{More, Standing};
use std::collections::HashMap;
#[cfg(windows)]
use {
    crate::lang::tr,
    crate::paint::Computer,
    crate::{read_number, save_number, Name, OWN_KEY},
    std::sync::atomic::{AtomicU32, Ordering},
    std::sync::Mutex,
    std::time::{Duration, Instant},
};

#[cfg(windows)]
pub const ON_NAME: Name = name!("Alerts");
/// How long a cause holds before it is told about, in seconds.
#[cfg(windows)]
pub const SILENT_FOR: u64 = 300;
pub const HOT_FOR: u64 = 90;
pub const FULL_FOR: u64 = 60;
pub const FAILED_FOR: u64 = 60;
const HOUR: u64 = 3600;
/// The least time between two notices of one cause that comes and goes.
pub const AGAIN_AFTER: u64 = HOUR;

#[cfg(windows)]
pub fn on() -> bool {
    read_number(OWN_KEY, ON_NAME).is_none_or(|v| v != 0)
}

#[cfg(windows)]
pub fn save_on(on: bool) -> bool {
    save_number(ON_NAME, on as u32)
}

/// Something that needs a look, and whose: a computer by its place (0 for this one, k + 1 for listed computer k) and
/// the name it is shown by.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Cause {
    #[cfg_attr(unix, allow(dead_code))]
    Silent(usize, String),
    /// Less than the part that was set is free on a drive, or less than both limits where both are asked for.
    Full(usize, String, String),
    /// Less than the amount that was set is free on a drive.
    Room(usize, String, String),
    Ailing(usize, String, String),
    Raid(usize, String, String),
    Container(usize, String, String),
    Hot(usize, String, &'static str),
}

impl Cause {
    /// Whose it is.
    #[cfg_attr(unix, allow(dead_code))]
    pub fn place(&self) -> usize {
        match self {
            Cause::Silent(at, ..)
            | Cause::Full(at, ..)
            | Cause::Room(at, ..)
            | Cause::Ailing(at, ..)
            | Cause::Raid(at, ..)
            | Cause::Container(at, ..)
            | Cause::Hot(at, ..) => *at,
        }
    }

    fn kind(&self) -> Kind {
        match self {
            Cause::Silent(..) | Cause::Hot(..) => Kind::Passing,
            Cause::Full(..) | Cause::Room(..) => Kind::Space,
            Cause::Ailing(..) | Cause::Raid(..) => Kind::Disk,
            Cause::Container(..) => Kind::Container,
        }
    }
}

/// How a cause behaves in time.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Kind {
    Passing,
    Space,
    Disk,
    Container,
}

impl Kind {
    const ALL: [(Kind, &'static str); 4] = [(Kind::Passing, "p"), (Kind::Space, "s"), (Kind::Disk, "d"), (Kind::Container, "c")];

    /// How long after a cause was told it may be told again while it still holds: a drive's room not at all, since it
    /// can stay low for months; a disk, a RAID or a container once a day; the rest once an hour.
    fn again(self) -> Option<i64> {
        match self {
            Kind::Space => None,
            Kind::Disk | Kind::Container => Some(24 * HOUR as i64),
            Kind::Passing => Some(AGAIN_AFTER as i64),
        }
    }

    /// How long a cause has to be gone before it is over. A container that keeps restarting is up and down by turns,
    /// and after a start of the meters the first reading takes a while, so a moment's absence ends neither.
    fn lingers(self, told: bool) -> i64 {
        match (self, told) {
            (Kind::Container, true) => HOUR as i64,
            (Kind::Container, false) | (Kind::Space | Kind::Disk, true) => 600,
            _ => 0,
        }
    }
}

/// A number for a name that is the same at each start of the program (FNV-1a), so that what was told can be kept
/// without keeping the names.
fn mark(parts: &[&str]) -> u64 {
    let bytes = parts.iter().flat_map(|p| p.bytes().chain([0]));
    bytes.fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3))
}

/// Whose causes are whose: the computer's address in Settings, so that a list in another order changes nothing.
pub fn owner(id: &str) -> u64 {
    mark(&["computer", id.trim()])
}

/// One cause as it is now.
#[derive(Clone, Debug)]
pub struct Held {
    pub cause: Cause,
    /// How long it has to hold before it is told, in seconds.
    pub wait: u64,
    /// How bad it is: a cause that gets worse is told again.
    pub level: u8,
    /// It no longer holds, but not by enough to call it over: a drive just above its limit.
    pub nearly: bool,
    pub key: u64,
    owner: u64,
}

#[derive(Clone, Debug)]
struct Known {
    kind: Kind,
    owner: u64,
    /// When it began, while it is not over.
    since: Option<i64>,
    /// When it last held.
    last: i64,
    /// When it was told, and how bad it was.
    told: Option<(i64, u8)>,
    /// How bad it was when the person saw it.
    seen: Option<u8>,
}

/// When each cause began to hold, when each was last told, and which the person has seen.
#[derive(Default)]
pub struct Watch {
    known: HashMap<u64, Known>,
    changed: bool,
}

/// The most causes kept from one start to the next.
const KEPT: usize = 100;

impl Watch {
    /// Called every second or few with the causes that hold now, the time in seconds, and the computers (`owner`) that
    /// give no readings now, whose causes are neither there nor over. Gives back those to tell about.
    pub fn check(&mut self, now: u64, holding: &[Held], away: &[u64]) -> Vec<Held> {
        let now = now as i64;
        let mut tell = Vec::new();
        for h in holding {
            let kind = h.cause.kind();
            if h.nearly {
                if let Some(k) = self.known.get_mut(&h.key).filter(|k| k.since.is_some() && k.told.is_some()) {
                    k.last = now;
                }
                continue;
            }
            let k = self.known.entry(h.key).or_insert(Known { kind, owner: h.owner, since: None, last: now, told: None, seen: None });
            k.last = now;
            let since = *k.since.get_or_insert(now);
            let due = k.told.is_none_or(|(told, level)| {
                // One that was over and came back after it was told is a new one, an hour later at the soonest.
                let back = since > told && now - told >= AGAIN_AFTER as i64;
                h.level > level || back || kind.again().is_some_and(|after| now - told >= after)
            });
            if now - since >= h.wait as i64 && due {
                // The worst it was told at, so that one that is better and worse by turns is not told at each turn.
                k.told = Some((now, k.told.filter(|_| since <= k.told.map_or(i64::MIN, |t| t.0)).map_or(h.level, |t| t.1.max(h.level))));
                self.changed = true;
                tell.push(h.clone());
            }
        }
        let mut changed = false;
        self.known.retain(|_, k| {
            if away.contains(&k.owner) && k.kind != Kind::Passing {
                if k.told.is_some() {
                    k.last = now;
                } else {
                    // Not yet told, so it begins again when the computer is back.
                    k.since = None;
                }
            }
            if k.since.is_some() && now - k.last > k.kind.lingers(k.told.is_some()) {
                k.since = None;
                k.seen = None;
                changed |= k.told.is_some();
            }
            k.since.is_some() || k.told.is_some_and(|(told, _)| now - told < AGAIN_AFTER as i64)
        });
        self.changed |= changed;
        tell
    }

    /// The causes that have held long enough to be told and that the person has not yet seen: those the triangle on
    /// the icon and on the mini bars stands for. `seen_now` has a bit for each computer, by its place, whose row in the
    /// panel a person has just looked at.
    #[cfg_attr(unix, allow(dead_code))]
    pub fn standing(&mut self, now: u64, holding: &[Held], seen_now: u32) -> Vec<Cause> {
        let mut left = Vec::new();
        for h in holding.iter().filter(|h| !h.nearly) {
            let Some(k) = self.known.get_mut(&h.key).filter(|k| k.since.is_some_and(|s| now as i64 - s >= h.wait as i64)) else { continue };
            if seen_now >> h.cause.place() & 1 != 0 && k.seen.is_none_or(|s| h.level > s) {
                k.seen = Some(h.level);
                self.changed = true;
            }
            if k.seen.is_none_or(|s| h.level > s) {
                left.push(h.cause.clone());
            }
        }
        left
    }

    /// Nothing is watched while the alerts are off, so that what stands when they are turned on is told then.
    #[cfg_attr(unix, allow(dead_code))]
    pub fn forget(&mut self) {
        self.changed |= !self.known.is_empty();
        self.known.clear();
    }

    /// Takes back that a cause was told, since nobody heard it: the line never reached the phone.
    #[cfg_attr(windows, allow(dead_code))]
    pub fn untold(&mut self, key: u64) {
        if let Some(k) = self.known.get_mut(&key) {
            k.told = None;
            self.changed = true;
        }
    }

    /// Something outside changed what is to be kept, such as a line that has now reached the phone.
    #[cfg_attr(windows, allow(dead_code))]
    pub fn touch(&mut self) {
        self.changed = true;
    }

    /// What has changed since the last time, to be kept for the next start: a line for each cause that was told and is
    /// not over, but for those that pass within the hour and those in `not` (not yet delivered). The times are the
    /// clock's, since this program's own begin again at each start.
    pub fn to_keep(&mut self, now: u64, clock: i64, not: &[u64]) -> Option<String> {
        if !std::mem::take(&mut self.changed) {
            return None;
        }
        let mut kept: Vec<(i64, String)> = self
            .known
            .iter()
            .filter(|(key, k)| k.since.is_some() && k.kind != Kind::Passing && !not.contains(key))
            .filter_map(|(key, k)| {
                let (told, level) = k.told?;
                let kind = Kind::ALL.iter().find(|a| a.0 == k.kind)?.1;
                let seen = k.seen.map_or("-".to_string(), |s| s.to_string());
                Some((told, format!("{key:x} {:x} {kind} {} {level} {seen}", k.owner, clock - (now as i64 - told))))
            })
            .collect();
        kept.sort_by_key(|k| std::cmp::Reverse(k.0));
        Some(kept.into_iter().take(KEPT).map(|k| k.1).collect::<Vec<_>>().join("\n"))
    }

    /// What an earlier start of the program kept.
    pub fn from_kept(text: &str, now: u64, clock: i64) -> Watch {
        let read = |line: &str| -> Option<(u64, Known)> {
            let p: Vec<&str> = line.split_whitespace().collect();
            let [key, owner, kind, told, level, seen] = p[..] else { return None };
            let kind = Kind::ALL.iter().find(|a| a.1 == kind)?.0;
            // A clock that was set back does not put it in the future.
            let told = now as i64 - clock.checked_sub(told.parse::<i64>().ok()?)?.max(0);
            let known = Known {
                kind,
                owner: u64::from_str_radix(owner, 16).ok()?,
                since: Some(told),
                last: now as i64,
                told: Some((told, level.parse().ok()?)),
                seen: seen.parse().ok(),
            };
            Some((u64::from_str_radix(key, 16).ok()?, known))
        };
        Watch { known: text.lines().filter_map(read).take(KEPT).collect(), changed: false }
    }
}

/// What is looked at for one computer.
pub struct Facts<'a> {
    /// What tells this computer from every other: its address in Settings, or nothing for this one.
    pub id: String,
    pub name: String,
    #[cfg_attr(unix, allow(dead_code))]
    pub silent: bool,
    pub drives: &'a Drives,
    pub more: &'a More,
    /// The temperatures as written, and how warm they are (1 is red, at the top of the scale).
    pub cpu_heat: Option<&'a (String, f64)>,
    pub gpu_heat: Option<&'a (String, f64)>,
}

/// The causes that hold now for the computers given, in their places. A temperature counts as red at the top of its
/// scale, within 3 degrees of its limit.
pub fn causes(all: &[Facts]) -> Vec<Held> {
    let mut found = Vec::new();
    for (i, f) in all.iter().enumerate() {
        let name = || f.name.clone();
        let owner = owner(&f.id);
        let mut put = |cause: Cause, what: [&str; 2], wait: u64, level: u8, nearly: bool| {
            found.push(Held { cause, wait, level, nearly, key: mark(&[&f.id, what[0], what[1]]), owner });
        };
        #[cfg(windows)]
        if f.silent {
            put(Cause::Silent(i, name()), ["silent", ""], SILENT_FOR, 0, false);
            continue;
        }
        for d in &f.drives.drives {
            let limits = f.drives.limits;
            let mut space = |cause: Cause, what: &str, under: fn(&crate::drives::Drive, crate::drives::Limits) -> bool| {
                let nearly = d.nearly(limits, under);
                if nearly || under(d, limits) {
                    put(cause, [what, &d.name], FULL_FOR, 0, nearly);
                }
            };
            space(Cause::Full(i, name(), d.name.clone()), "full", crate::drives::Drive::under_part);
            space(Cause::Room(i, name(), d.name.clone()), "room", crate::drives::Drive::under_room);
            space(Cause::Full(i, name(), d.name.clone()), "low", crate::drives::Drive::under_both);
        }
        let level = |d: &Disk| (d.health == Health::Bad) as u8;
        // Disks of one model have one name, so the second one in trouble is a cause of its own. The worst come first.
        let mut disks: Vec<&Disk> = f.drives.ailing().collect();
        disks.sort_by_key(|d| std::cmp::Reverse(level(d)));
        for (n, d) in disks.iter().enumerate() {
            let nth = disks[..n].iter().filter(|o| o.name == d.name).count();
            put(Cause::Ailing(i, name(), d.name.clone()), [&format!("disk{nth}"), &d.name], 0, level(d), false);
        }
        for d in f.drives.broken() {
            put(Cause::Raid(i, name(), d.name.clone()), ["raid", &d.name], FULL_FOR, level(d), false);
        }
        for c in f.more.troubled() {
            put(Cause::Container(i, name(), c.name.clone()), ["container", &c.name], FAILED_FOR, (c.standing != Standing::Unhealthy) as u8, false);
        }
        for (part, heat) in [("CPU", f.cpu_heat), ("GPU", f.gpu_heat)] {
            if heat.is_some_and(|(_, warmth)| *warmth >= 1.0) {
                put(Cause::Hot(i, name(), part), ["hot", part], HOT_FOR, 0, false);
            }
        }
    }
    found
}

/// What a notice says about a cause, in the window's language, with the figures its computer has now.
pub fn say(cause: &Cause, f: Option<&Facts>) -> String {
    let free = |drive: &str| f.and_then(|f| f.drives.drives.iter().find(|d| d.name == drive)).map_or(String::new(), |d| crate::drives::written(d.free));
    let limits = f.map(|f| f.drives.limits).unwrap_or_default();
    let (percent, gb) = (&limits.percent, &limits.gb);
    match cause {
        Cause::Silent(_, name) => fill("{0} has not answered for 5 minutes.", &[name]),
        Cause::Full(_, name, drive) if limits.both && limits.percent > 0 && limits.gb > 0 => {
            fill("{0}: drive {1} has less than {3}% and less than {4} GB free ({2} left).", &[name, drive, &free(drive), percent, gb])
        }
        Cause::Full(_, name, drive) => fill("{0}: less than {3}% of drive {1} is free ({2} left).", &[name, drive, &free(drive), percent]),
        Cause::Room(_, name, drive) => fill("{0}: drive {1} has less than {3} GB free ({2} left).", &[name, drive, &free(drive), gb]),
        Cause::Ailing(_, name, disk) if f.is_some_and(|f| f.drives.ailing().any(|d| &d.name == disk && d.health == Health::Bad)) => {
            fill("{0}: the disk {1} is failing.", &[name, disk])
        }
        Cause::Ailing(_, name, disk) => fill("{0}: the disk {1} reports a problem or no longer answers.", &[name, disk]),
        Cause::Raid(_, name, raid) if f.is_some_and(|f| f.drives.broken().any(|d| &d.name == raid && d.health == Health::Bad)) => {
            fill("{0}: the RAID {1} is not running.", &[name, raid])
        }
        Cause::Raid(_, name, raid) => fill("{0}: the RAID {1} is missing a disk.", &[name, raid]),
        Cause::Container(_, name, container) => {
            let standing = f.and_then(|f| f.more.containers.iter().find(|c| &c.name == container)).map(|c| c.standing);
            match standing {
                Some(Standing::Restarting) => fill("{0}: the container {1} keeps restarting.", &[name, container]),
                Some(Standing::Unhealthy) => fill("{0}: the container {1} says it is not healthy.", &[name, container]),
                _ => fill("{0}: the container {1} stopped with an error.", &[name, container]),
            }
        }
        Cause::Hot(_, name, part) => {
            let heat = f.and_then(|f| if *part == "CPU" { f.cpu_heat } else { f.gpu_heat }).map(|h| h.0.clone()).unwrap_or_default();
            fill("{0}: the {1} has been at {2} for a minute and a half.", &[name, part, &heat])
        }
    }
}

/// The computers as they are looked at. `computers` is this computer, then each listed one; `silent` says, for each
/// listed one, that it has an address, answered since the meters started (or since its address changed), and gives no
/// answer now.
#[cfg(windows)]
pub fn facts<'a>(computers: &'a [Computer], silent: &[bool]) -> Vec<Facts<'a>> {
    computers
        .iter()
        .enumerate()
        .map(|(i, c)| Facts {
            id: if i == 0 { String::new() } else { c.address.trim().to_string() },
            name: if i == 0 { tr("This computer").to_string() } else { c.label() },
            silent: i > 0 && silent.get(i - 1).copied().unwrap_or(false),
            drives: &c.drives,
            more: &c.more,
            cpu_heat: c.cpu_heat.as_ref(),
            gpu_heat: c.gpu_heat.as_ref(),
        })
        .collect()
}

#[cfg(all(test, windows))]
fn holding(computers: &[Computer], silent: &[bool]) -> Vec<Held> {
    causes(&facts(computers, silent))
}

#[cfg(all(test, windows))]
fn words(cause: &Cause, computers: &[Computer]) -> String {
    say(cause, facts(computers, &[]).get(cause.place()))
}

/// The computers, a bit for each by its place, whose rows in the panel a person has just looked at. The triangles stop
/// for the causes that stand there now.
#[cfg(windows)]
static SEEN: AtomicU32 = AtomicU32::new(0);

#[cfg(windows)]
pub fn seen(places: u32) {
    SEEN.fetch_or(places, Ordering::SeqCst);
}

#[cfg(windows)]
pub fn take_seen() -> u32 {
    SEEN.swap(0, Ordering::SeqCst)
}

/// Where this account keeps what was told, so that a start of the meters does not tell it all again.
#[cfg(windows)]
const TOLD: Name = name!("AlertsTold");

#[cfg(windows)]
impl Watch {
    pub fn open(now: u64) -> Watch {
        Watch::from_kept(&crate::remote::read_long_text(TOLD).unwrap_or_default(), now, crate::dates::now())
    }

    pub fn keep(&mut self, now: u64) {
        if let Some(text) = self.to_keep(now, crate::dates::now(), &[]) {
            let _ = crate::remote::save_text(TOLD, &text);
        }
    }
}

/// Notices waiting for the icon by the clock, which runs on another thread, and when the last one went out.
#[cfg(windows)]
static WAITING: Mutex<(Vec<String>, Option<Instant>)> = Mutex::new((Vec::new(), None));
/// What a notice holds: Windows keeps 255 characters of its text (szInfo, 256 with the end).
#[cfg(windows)]
pub const ROOM: usize = 255;
/// The least time between two notices, so that one is read before the next takes its place.
#[cfg(windows)]
pub const NEXT_AFTER: Duration = Duration::from_secs(10);

#[cfg(windows)]
pub fn tell(lines: Vec<String>) {
    if !lines.is_empty() {
        WAITING.lock().unwrap().0.extend(lines);
    }
}

/// Whether no alert waits and none went out in the last ten seconds, so that another notice may take the place.
#[cfg(windows)]
pub fn quiet(now: Instant) -> bool {
    let waiting = WAITING.lock().unwrap();
    is_quiet(!waiting.0.is_empty(), waiting.1, now)
}

#[cfg(windows)]
fn is_quiet(waiting: bool, last: Option<Instant>, now: Instant) -> bool {
    !waiting && last.is_none_or(|last| now.duration_since(last) >= NEXT_AFTER)
}

/// The notices to show now, in one, since Windows shows one notice at a time: as many lines as fit in its room, the
/// rest in the next one ten seconds later, so none is cut off (review034 F5).
#[cfg(windows)]
pub fn take(now: Instant) -> Option<String> {
    let mut waiting = WAITING.lock().unwrap();
    if waiting.0.is_empty() || waiting.1.is_some_and(|last| now.duration_since(last) < NEXT_AFTER) {
        return None;
    }
    let mut text = String::new();
    let mut used = 0;
    while let Some(line) = waiting.0.first() {
        let long = line.encode_utf16().count() + if text.is_empty() { 0 } else { 1 };
        if used + long > ROOM && !text.is_empty() {
            break;
        }
        let line = waiting.0.remove(0);
        if !text.is_empty() {
            text.push('\n');
        }
        text.push_str(&line);
        used += long;
    }
    waiting.1 = Some(now);
    Some(text)
}

/// A notice the icon could not show, while it was not by the clock (the meters starting, Explorer starting again),
/// waits to go out first when it is back (review034 F8).
#[cfg(windows)]
pub fn give_back(text: &str) {
    let mut waiting = WAITING.lock().unwrap();
    let mut lines: Vec<String> = text.split('\n').map(str::to_string).collect();
    lines.append(&mut waiting.0);
    waiting.0 = lines;
    waiting.1 = None;
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    /// Review 110 F1: a note about a new version waits while an alert waits or is on show.
    #[cfg(windows)]
    #[test]
    fn a_note_never_takes_an_alerts_place() {
        let now = Instant::now();
        assert!(is_quiet(false, None, now));
        assert!(!is_quiet(true, None, now), "an alert waits");
        assert!(!is_quiet(false, Some(now), now + Duration::from_millis(30)), "an alert just went out");
        assert!(!is_quiet(false, Some(now), now + NEXT_AFTER - Duration::from_millis(1)));
        assert!(is_quiet(false, Some(now), now + NEXT_AFTER));
    }
    use crate::drives::Drive;

    /// A cause as `causes` would give it.
    fn held(cause: Cause, wait: u64, level: u8) -> Held {
        let (key, owner) = (mark(&[&format!("{cause:?}")]), owner(&cause.place().to_string()));
        Held { cause, wait, level, nearly: false, key, owner }
    }

    fn told(all: Vec<Held>) -> Vec<Cause> {
        all.into_iter().map(|h| h.cause).collect()
    }

    const DAY: u64 = 24 * HOUR;

    #[test]
    fn a_cause_is_told_once_it_has_held_and_not_again_within_the_hour() {
        let mut w = Watch::default();
        let nas = Cause::Silent(1, "nas".into());
        let now_held = [held(nas.clone(), SILENT_FOR, 0)];
        assert!(w.check(1000, &now_held, &[]).is_empty());
        assert!(w.check(1000 + SILENT_FOR - 1, &now_held, &[]).is_empty());
        assert_eq!(told(w.check(1000 + SILENT_FOR, &now_held, &[])), [nas.clone()]);
        assert!(w.check(1000 + SILENT_FOR + 1, &now_held, &[]).is_empty(), "told once");
        // It answers again, then goes quiet again within the hour: not told again.
        assert!(w.check(2000, &[], &[]).is_empty());
        assert!(w.check(2000 + SILENT_FOR + 10, &now_held, &[]).is_empty() && w.check(2400 + SILENT_FOR, &now_held, &[]).is_empty());
        // An hour after it was told, and held long enough again: told again.
        let later = 1000 + SILENT_FOR + AGAIN_AFTER;
        assert_eq!(told(w.check(later, &now_held, &[])), [nas.clone()]);
        // A cause that stops holding before its time is not told.
        let mut w = Watch::default();
        let hot = [held(Cause::Hot(0, "This computer".into(), "CPU"), HOT_FOR, 0)];
        assert!(w.check(0, &hot, &[]).is_empty());
        assert!(w.check(HOT_FOR - 1, &[], &[]).is_empty());
        assert!(w.check(HOT_FOR, &hot, &[]).is_empty(), "its time began again");
        assert_eq!(w.check(2 * HOT_FOR, &hot, &[]).len(), 1);
    }

    /// review040w 1 and 20: a low drive is told once. Not again when its computer sleeps and wakes, when the meters
    /// start again, when the list is put in another order, or when its room goes a little over the limit and back.
    #[test]
    fn r040_a_low_drive_is_not_told_again() {
        let gb = 1u64 << 30;
        let mut all = vec![Computer::default(); 3];
        all[1].host = Some("nas".into());
        all[1].address = "100.64.0.5:8770".into();
        all[2].address = "100.64.0.6:8770".into();
        all[1].drives.drives = vec![Drive { name: "/".into(), total: 1000 * gb, free: 100 * gb }];
        let nas = [owner("100.64.0.5:8770")];
        let mut w = Watch::default();
        let (mut notices, mut triangles) = (0, 0);
        let mut at = 0;
        for day in 0..5u64 {
            for s in 0..200 {
                at = day * DAY + s;
                notices += w.check(at, &holding(&all, &[]), &[]).len();
                triangles += (!w.standing(at, &holding(&all, &[]), if s == 100 { 0b10 } else { 0 }).is_empty()) as u32;
            }
            // Asleep for the night: silent, and its drive not known.
            for s in (200..DAY).step_by(600) {
                at = day * DAY + s;
                notices += told(w.check(at, &holding(&all, &[true]), &nas)).iter().filter(|c| !matches!(c, Cause::Silent(..))).count();
            }
        }
        assert_eq!((notices, triangles), (1, 40), "one notice, and one triangle until it was seen");
        // The meters start again, with the clock an hour on and the list turned round.
        w.touch();
        let kept = w.to_keep(at, 1_800_000_000, &[]).unwrap();
        assert!(kept.lines().count() == 1 && !kept.contains("nas") && w.to_keep(at, 1_800_000_000, &[]).is_none(), "{kept}");
        all.swap(1, 2);
        let mut w = Watch::from_kept(&kept, 0, 1_800_003_600);
        for s in 0..2000 {
            // Nothing has answered yet, then everything does.
            let now = if s < 20 { vec![] } else { holding(&all, &[]) };
            assert!(w.check(s, &now, &[]).is_empty() && w.standing(s, &now, 0).is_empty(), "{s}");
        }
        // Up and down by a little around 15%.
        for s in 2000..40_000u64 {
            all[2].drives.drives[0].free = if s / 1800 % 2 == 0 { 149 * gb } else { 152 * gb };
            assert!(w.check(s, &holding(&all, &[]), &[]).is_empty() && w.standing(s, &holding(&all, &[]), 0).is_empty(), "{s}");
        }
        // Room made, and low again: a new one.
        all[2].drives.drives[0].free = 400 * gb;
        for s in 40_000..41_000 {
            assert!(w.check(s, &holding(&all, &[]), &[]).is_empty());
        }
        all[2].drives.drives[0].free = 100 * gb;
        assert_eq!((41_000..41_100).map(|s| w.check(s, &holding(&all, &[]), &[]).len()).sum::<usize>(), 1);
    }

    /// review040w 2, review040l F13 and F14: a container that keeps restarting, up and down by turns, is told once a
    /// day and is one triangle; one that is seen restarting once while its server starts is not told at all.
    #[test]
    fn r040_a_container_that_keeps_restarting_is_told_once_a_day() {
        use crate::more::Container;
        let mut all = vec![Computer::default(); 2];
        all[1].address = "nas:1".into();
        let web = vec![Container { name: "web".into(), standing: Standing::Restarting }];
        let mut w = Watch::default();
        let (mut notices, mut raised) = (0, 0);
        for s in (0..3 * DAY).step_by(30) {
            all[1].more.containers = if s / 30 % 3 == 0 { web.clone() } else { vec![] };
            let now = holding(&all, &[]);
            notices += w.check(s, &now, &[]).len();
            raised += (!w.standing(s, &now, if s == 900 { 0b10 } else { 0 }).is_empty()) as u32;
        }
        assert_eq!(notices, 3);
        assert!((1..=10).contains(&raised), "{raised}: none after it was seen");
        let mut w = Watch::default();
        for s in (0..7200).step_by(30) {
            all[1].more.containers = if s == 60 { web.clone() } else { vec![] };
            assert!(w.check(s, &holding(&all, &[]), &[]).is_empty(), "{s}");
        }
    }

    /// review040z 9: a container that was told as unhealthy and then ends with an error is told at once, and not at each
    /// turn after that.
    #[test]
    fn r040_a_container_that_gets_worse_is_told() {
        use crate::more::Container;
        let mut all = vec![Computer::default()];
        let mut w = Watch::default();
        let mut step = |at: u64, standing| {
            all[0].more.containers = vec![Container { name: "web".into(), standing }];
            let now = holding(&all, &[]);
            (w.check(at, &now, &[]).len(), w.standing(at, &now, (at == 120) as u32).len())
        };
        assert_eq!([0, 60, 120].map(|at| step(at, Standing::Unhealthy)), [(0, 0), (1, 1), (0, 0)]);
        assert_eq!(step(7200, Standing::Failed), (1, 1));
        for turn in 0..40 {
            let standing = if turn % 2 == 0 { Standing::Unhealthy } else { Standing::Restarting };
            assert_eq!(step(7260 + turn * 60, standing).0, 0, "{turn}");
        }
    }

    /// review040w 3: a RAID that gets worse, and a second disk of the same model, are told, and bring the triangle back.
    #[test]
    fn r040_trouble_that_gets_worse_is_told() {
        let mut all = vec![Computer::default()];
        let disk = |health| Disk { name: "WD Red".into(), health };
        all[0].drives.arrays = vec![Disk { name: "vault".into(), health: Health::Warning }];
        all[0].drives.disks = vec![disk(Health::Warning), disk(Health::Good)];
        let mut w = Watch::default();
        let step = |w: &mut Watch, all: &[Computer], s: u64, seen: u32| {
            let now = holding(all, &[]);
            let said: Vec<String> = told(w.check(s, &now, &[])).iter().map(|c| words(c, all)).collect();
            (said, w.standing(s, &now, seen).len())
        };
        assert_eq!(step(&mut w, &all, 0, 0).0, ["This computer: the disk WD Red reports a problem or no longer answers."]);
        assert_eq!(step(&mut w, &all, 60, 1), (vec!["This computer: the RAID vault is missing a disk.".to_string()], 0));
        all[0].drives.arrays[0].health = Health::Bad;
        assert_eq!(step(&mut w, &all, 7000, 0), (vec!["This computer: the RAID vault is not running.".to_string()], 1));
        all[0].drives.disks[1] = disk(Health::Warning);
        assert_eq!(step(&mut w, &all, 7001, 1).0.len(), 1);
        all[0].drives.disks[1] = disk(Health::Bad);
        assert_eq!(step(&mut w, &all, 7002, 0), (vec!["This computer: the disk WD Red is failing.".to_string()], 1));
        // Better again, by a rebuild: nothing new to tell.
        all[0].drives.arrays[0].health = Health::Warning;
        assert!(step(&mut w, &all, 7003, 0).0.is_empty());
    }

    fn computers() -> Vec<Computer> {
        let mut all = vec![Computer::default(); 3];
        all[0].cpu.push(Some(5.0));
        all[0].cpu_heat = Some(("99\u{b0}C".into(), 1.0));
        all[0].gpu_heat = Some(("60\u{b0}C".into(), 0.5));
        all[0].drives = Drives { drives: vec![Drive { name: "C:".into(), total: 1000, free: 50 }, Drive { name: "D:".into(), total: 1000, free: 500 }], ..Default::default() };
        all[1].host = Some("nas".into());
        all[1].address = "100.64.0.5:8770".into();
        all[1].cpu.push(None);
        all[2].host = Some("pi".into());
        all[2].cpu.push(Some(3.0));
        all[2].drives.disks = vec![Disk { name: "WD Red".into(), health: Health::Warning }];
        all
    }

    #[test]
    fn each_kind_of_trouble_is_found() {
        let all = computers();
        let found = holding(&all, &[true, false]);
        let causes: Vec<&Cause> = found.iter().map(|f| &f.cause).collect();
        assert_eq!(causes, [
            &Cause::Full(0, "This computer".into(), "C:".into()),
            &Cause::Hot(0, "This computer".into(), "CPU"),
            &Cause::Silent(1, "nas".into()),
            &Cause::Ailing(2, "pi".into(), "WD Red".into()),
        ]);
        assert!(!holding(&all, &[false, false]).iter().any(|f| matches!(f.cause, Cause::Silent(..))));
        let said = words(&Cause::Full(0, "This computer".into(), "C:".into()), &all);
        assert_eq!(said, "This computer: less than 15% of drive C: is free (0.0 GB left).");
        assert_eq!(words(&Cause::Hot(0, "This computer".into(), "CPU"), &all), "This computer: the CPU has been at 99\u{b0}C for a minute and a half.");
        assert_eq!(words(&Cause::Silent(1, "nas".into()), &all), "nas has not answered for 5 minutes.");
    }

    /// A drive's two warnings, 15% and 15 GB, are two causes, each told once for as long as it lasts, and again if it
    /// ended and came back; a broken RAID is told once a day.
    #[test]
    fn a_low_drive_is_told_twice_and_then_left_alone() {
        let gb = 1u64 << 30;
        let mut all = vec![Computer::default()];
        all[0].drives.drives = vec![Drive { name: "C:".into(), total: 1000 * gb, free: 149 * gb }];
        let name = || "This computer".to_string();
        let (full, room) = (Cause::Full(0, name(), "C:".into()), Cause::Room(0, name(), "C:".into()));
        let mut w = Watch::default();
        let look = |w: &mut Watch, all: &[Computer], at: u64| told(w.check(at, &holding(all, &[]), &[]));
        assert!(look(&mut w, &all, 0).is_empty());
        assert_eq!(look(&mut w, &all, FULL_FOR), [full.clone()]);
        all[0].drives.drives[0].free = 14 * gb;
        look(&mut w, &all, 5000);
        assert_eq!(look(&mut w, &all, 5000 + FULL_FOR), [room.clone()]);
        assert!(words(&room, &all).contains("less than 15 GB free (14.0 GB left)"), "{}", words(&room, &all));
        for day in 1..40 {
            assert!(look(&mut w, &all, 5000 + day * DAY).is_empty(), "day {day}");
        }
        // Made room, then low again.
        let later = 5000 + 41 * DAY;
        all[0].drives.drives[0].free = 500 * gb;
        look(&mut w, &all, later);
        all[0].drives.drives[0].free = 14 * gb;
        look(&mut w, &all, later + 10);
        assert_eq!(look(&mut w, &all, later + 10 + FULL_FOR), [full, room]);
        let raid = [held(Cause::Raid(1, "nas".into(), "md0".into()), 0, 0)];
        let mut w = Watch::default();
        assert_eq!([0, 23 * HOUR, 24 * HOUR].map(|at| w.check(at, &raid, &[]).len()), [1, 0, 1]);
    }

    /// Where both limits have to be true there is one warning, with both figures, and only then.
    #[test]
    fn limits_that_are_both_needed_give_one_warning() {
        let gb = 1u64 << 30;
        let mut all = vec![Computer::default()];
        all[0].drives.drives = vec![Drive { name: "C:".into(), total: 1000 * gb, free: 50 * gb }];
        all[0].drives.limits = crate::drives::Limits { percent: 10, gb: 40, both: true };
        assert!(holding(&all, &[]).iter().all(|h| h.nearly));
        all[0].drives.drives[0].free = 39 * gb;
        let found = holding(&all, &[]);
        assert_eq!(found.len(), 1);
        assert_eq!(words(&found[0].cause, &all), "This computer: drive C: has less than 10% and less than 40 GB free (39.0 GB left).");
        // Set so that it is no longer low: over, and nothing left to tell.
        all[0].drives.limits = crate::drives::Limits { percent: 1, gb: 5, both: false };
        assert!(holding(&all, &[]).is_empty());
    }

    /// Red for a minute and a half is told; a shorter peak is not.
    #[test]
    fn a_temperature_is_told_after_a_minute_and_a_half() {
        let hot = [held(Cause::Hot(0, "This computer".into(), "GPU"), HOT_FOR, 0)];
        let mut w = Watch::default();
        assert!(w.check(0, &hot, &[]).is_empty() && w.check(89, &hot, &[]).is_empty());
        assert_eq!(w.check(90, &hot, &[]).len(), 1);
    }

    /// The triangle stands from the moment a cause is told until it ends or the panel is opened; a new cause brings it
    /// back.
    #[test]
    fn the_triangle_stands_until_it_is_seen_or_over() {
        let (a, b) = (held(Cause::Full(1, "nas".into(), "/".into()), 60, 0), held(Cause::Silent(2, "pi".into()), 300, 0));
        let mut w = Watch::default();
        let one = [a.clone()];
        w.check(0, &one, &[]);
        assert!(w.standing(0, &one, 0).is_empty(), "not before its time");
        w.check(60, &one, &[]);
        assert_eq!(w.standing(60, &one, 0), [a.cause.clone()]);
        assert_eq!(w.standing(61, &one, 0b101), [a.cause.clone()], "another computer's row was looked at");
        assert!(w.standing(61, &one, 0b10).is_empty() && w.standing(62, &one, 0).is_empty(), "seen");
        let two = [a.clone(), b.clone()];
        w.check(100, &two, &[]);
        w.check(400, &two, &[]);
        let left = w.standing(400, &two, 0);
        assert_eq!(left, [b.cause.clone()]);
        assert_eq!(left[0].place(), 2);
        w.check(1500, &[], &[]);
        assert!(w.standing(1500, &[], 0).is_empty());
        // The first one over and back: a new one, not yet seen.
        w.check(1600, &one, &[]);
        w.check(1660, &one, &[]);
        assert_eq!(w.standing(1660, &one, 0), [a.cause]);
    }

    /// A container that a person stopped is no trouble; one that keeps restarting is.
    #[test]
    fn only_a_container_in_trouble_is_told() {
        use crate::more::Container;
        let mut all = vec![Computer::default(); 2];
        all[1].host = Some("nas".into());
        all[1].more.containers = vec![
            Container { name: "old".into(), standing: Standing::Stopped },
            Container { name: "web".into(), standing: Standing::Restarting },
            Container { name: "db".into(), standing: Standing::Failed },
        ];
        all[1].drives.arrays = vec![Disk { name: "md0".into(), health: Health::Warning }, Disk { name: "md1".into(), health: Health::Good }];
        let said: Vec<String> = holding(&all, &[false]).iter().map(|c| words(&c.cause, &all)).collect();
        assert_eq!(said, [
            "nas: the RAID md0 is missing a disk.",
            "nas: the container web keeps restarting.",
            "nas: the container db stopped with an error.",
        ]);
    }

    /// One test for the waiting notices, which are shared by the whole program.
    #[test]
    fn waiting_notices_go_out_as_one() {
        let start = Instant::now();
        tell(vec!["a".into(), "b".into()]);
        tell(vec![]);
        assert_eq!(take(start).as_deref(), Some("a\nb"));
        assert_eq!(take(start + NEXT_AFTER), None);
        // review034 F5: more than a notice holds goes out in several, ten seconds apart, and nothing is cut off.
        let names: Vec<String> = (0..8).map(|i| format!("computer-number-{i} has not answered for 5 minutes.")).collect();
        tell(names.clone());
        let mut seen = Vec::new();
        let mut at = start + NEXT_AFTER * 2;
        assert!(take(at).is_some_and(|t| { seen.extend(t.split('\n').map(str::to_string)); t.encode_utf16().count() <= ROOM }));
        assert_eq!(take(at + NEXT_AFTER / 2), None, "not before ten seconds");
        while let Some(t) = { at += NEXT_AFTER; take(at) } {
            assert!(t.encode_utf16().count() <= ROOM);
            seen.extend(t.split('\n').map(str::to_string));
        }
        assert_eq!(seen, names);
        // review034 F8: a notice the icon could not show goes out first when it can.
        tell(vec!["later".into()]);
        give_back("first\nsecond");
        assert_eq!(take(at).as_deref(), Some("first\nsecond\nlater"));
    }

    /// review034 F3: two computers with one name are two causes, each told with its own figures.
    #[test]
    fn f3_two_computers_with_one_name_are_told_apart() {
        let mut all = vec![Computer::default(); 3];
        for (i, free) in [(1, 500 << 30), (2, 140 << 30)] {
            all[i].host = Some("raspberrypi".into());
            all[i].cpu.push(Some(1.0));
            all[i].drives = Drives { drives: vec![Drive { name: "/".into(), total: 1000 << 30, free }], ..Default::default() };
        }
        let found = holding(&all, &[false, false]);
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(words(&found[0].cause, &all).contains("(140.0 GB left)"), "{}", words(&found[0].cause, &all));
        all[1].address = "100.64.0.1:1".into();
        all[2].address = "100.64.0.2:1".into();
        let silent = |found: Vec<Held>| -> Vec<Held> { found.into_iter().filter(|f| matches!(f.cause, Cause::Silent(..))).collect() };
        let mut w = Watch::default();
        let first = silent(holding(&all, &[true, false]));
        assert_eq!(w.check(0, &first, &[]).len(), 0);
        assert_eq!(w.check(SILENT_FOR, &first, &[]).len(), 1);
        let second = silent(holding(&all, &[false, true]));
        w.check(SILENT_FOR + 10, &second, &[]);
        assert_eq!(w.check(2 * SILENT_FOR + 10, &second, &[]).len(), 1, "the other one is told too");
    }
}
