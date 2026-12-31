//! Notices when something needs a look: a listed computer that has stopped answering, a drive running out of room, a
//! disk or a RAID in trouble, a container that failed, a temperature that stays red, a battery that is low, and what the
//! person asked to have watched (watched.rs). On Windows the notice comes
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
use crate::warn::{time, Quiet, Rules, Sort, OUT_ALREADY, SLEPT};
use crate::watched::{Answer, Guard, Target, ANTIVIRUS, FIREWALL};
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
/// How long a cause holds before it is told about, in seconds. Those that a person can change are in warn.rs, and the
/// tests name some of them here by what they are at first.
#[cfg(all(test, windows))]
pub const SILENT_FOR: u64 = 300;
pub const HOT_FOR: u64 = 90;
pub const FULL_FOR: u64 = 60;
pub const FAILED_FOR: u64 = 60;
pub const LOW_FOR: u64 = 30;
/// A plug that wobbles, or a laptop set down in its dock, is not worth a notice. The battery is read every five seconds,
/// and every ten by an older version on another computer, so it was seen unplugged at two readings or more.
pub const UNPLUGGED_FOR: u64 = 12;
/// The battery's figures settle for a while after a start.
pub const WORN_FOR: u64 = 600;
/// A service that is started again, as after an update, is back within the minute.
#[cfg(any(unix, test))]
pub const STOPPED_FOR: u64 = 60;
/// What is out of reach has been silent for a minute by then (watched.rs), so this makes three.
#[cfg(all(test, windows))]
pub const OUT_FOR: u64 = 120;
/// One antivirus can take over from another.
pub const UNGUARDED_FOR: u64 = 120;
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
    Silent(usize, String),
    /// Less than the part that was set is free on a drive, or less than both limits where both are asked for.
    Full(usize, String, String),
    /// Less than the amount that was set is free on a drive.
    Room(usize, String, String),
    Ailing(usize, String, String),
    Raid(usize, String, String),
    Container(usize, String, String),
    Hot(usize, String, &'static str),
    /// A laptop or tablet runs on its battery, or a computer on its UPS. Told each time it is unplugged, whatever the charge.
    Unplugged(usize, String),
    /// Unplugged, with little charge left.
    Low(usize, String),
    /// The battery holds much less than it did when new.
    Worn(usize, String),
    /// A service or a program that should be running is not.
    Stopped(usize, String, String),
    /// The router, the internet or a device named by the person does not answer.
    Out(usize, String, Target, String),
    /// The antivirus or the firewall is off, or Windows says that it needs a look.
    Unguarded(usize, String, &'static str),
}

impl Cause {
    /// Whose it is.
    pub fn place(&self) -> usize {
        match self {
            Cause::Silent(at, ..)
            | Cause::Full(at, ..)
            | Cause::Room(at, ..)
            | Cause::Ailing(at, ..)
            | Cause::Raid(at, ..)
            | Cause::Container(at, ..)
            | Cause::Hot(at, ..)
            | Cause::Unplugged(at, ..)
            | Cause::Low(at, ..)
            | Cause::Worn(at, ..)
            | Cause::Stopped(at, ..)
            | Cause::Out(at, ..)
            | Cause::Unguarded(at, ..) => *at,
        }
    }

    fn kind(&self) -> Kind {
        match self {
            Cause::Silent(..) | Cause::Hot(..) => Kind::Passing,
            // Wear lasts as a full drive does, and a low battery empties until it is charged: each is told once, and
            // again only if it gets worse.
            Cause::Full(..) | Cause::Room(..) | Cause::Worn(..) | Cause::Low(..) => Kind::Space,
            // Told once until it is over, and one that comes and goes, such as a printer that sleeps, once an hour at most.
            Cause::Stopped(..) | Cause::Out(..) | Cause::Unguarded(..) => Kind::Space,
            Cause::Ailing(..) | Cause::Raid(..) => Kind::Disk,
            Cause::Container(..) => Kind::Container,
            Cause::Unplugged(..) => Kind::Event,
        }
    }

    /// As its kind says, but for a silent computer on Linux: a server is awake all night while the others are off, so its
    /// phone hears of each silence once and not every hour.
    fn again(&self) -> Option<i64> {
        if cfg!(unix) && matches!(self, Cause::Silent(..)) { None } else { self.kind().again() }
    }
}

/// How a cause behaves in time.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Kind {
    Passing,
    Space,
    Disk,
    Container,
    /// Something that happens, and is told each time it does. While it has not, it is held as `nearly`.
    Event,
}

impl Kind {
    const ALL: [(Kind, &'static str); 5] = [(Kind::Passing, "p"), (Kind::Space, "s"), (Kind::Disk, "d"), (Kind::Container, "c"), (Kind::Event, "e")];

    /// How long after a cause was told it may be told again while it still holds: a drive's room not at all, since it
    /// can stay low for months; a disk, a RAID or a container once a day; the rest once an hour.
    fn again(self) -> Option<i64> {
        match self {
            Kind::Space | Kind::Event => None,
            Kind::Disk | Kind::Container => Some(24 * HOUR as i64),
            Kind::Passing => Some(AGAIN_AFTER as i64),
        }
    }

    /// How long a cause has to be gone before it is over. A container that keeps restarting is up and down by turns,
    /// and after a start of the meters the first reading takes a while, so a moment's absence ends neither.
    fn lingers(self, told: bool) -> i64 {
        match (self, told) {
            (Kind::Container, true) => HOUR as i64,
            // Disks are read every ten minutes and a little, and one better reading does not end it.
            (Kind::Disk, true) => 700,
            (Kind::Container, false) | (Kind::Space, true) | (Kind::Event, _) => 600,
            _ => 0,
        }
    }
}

/// A number for a name that is the same at each start of the program (FNV-1a), so that what was told can be kept
/// without keeping the names.
pub fn mark(parts: &[&str]) -> u64 {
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
    #[cfg_attr(unix, allow(dead_code))]
    pub sort: Sort,
    /// How long it has to hold before it is told, in seconds.
    pub wait: u64,
    /// How bad it is: a cause that gets worse is told again.
    pub level: u8,
    /// How much is left of what runs out, or a temperature in tenths of a degree; 0 for the rest. By this and the level a
    /// dismissed cause is found to be worse (dismiss.rs).
    #[cfg_attr(unix, allow(dead_code))]
    pub amount: u64,
    /// The person dismissed it: nothing is told of it and nothing stands for it, for as long as this is so.
    pub hushed: bool,
    /// The person does not want to hear of it for this computer (warn.rs, told_unplugged): nothing is told of it. It is
    /// followed all the same, so that it is not told late once they do.
    pub muted: bool,
    /// It was dismissed, and got worse since.
    pub worse: bool,
    /// It no longer holds, but not by enough to call it over: a drive just above its limit.
    pub nearly: bool,
    pub key: u64,
    pub owner: u64,
    /// How long it has held without a break, in seconds: known of those that `check` and `standing` give back.
    pub lasted: u64,
}

impl Held {
    /// Whether a line about it that still waits is true: a laptop that is plugged in again is not unplugged.
    #[cfg_attr(test, allow(dead_code))]
    pub fn still_true(&self) -> bool {
        !(self.nearly && self.cause.kind() == Kind::Event)
    }

    #[cfg(windows)]
    pub fn bad(&self) -> crate::dismiss::Bad {
        (self.level, self.amount)
    }

    /// What a dismissal has to know of it.
    #[cfg(windows)]
    pub fn about(&self) -> crate::dismiss::About {
        crate::dismiss::About { key: self.key, owner: self.owner, sort: self.sort, bad: self.bad() }
    }
}

#[derive(Clone, Debug)]
struct Known {
    kind: Kind,
    owner: u64,
    /// When it began, while it is not over.
    since: Option<i64>,
    /// When it last held, or nothing was known of it.
    last: i64,
    /// When it last held, or its computer gave no readings at all (`goes_on`).
    held: i64,
    /// From when on it has held at every look, and the last such look. A pause too short to end the trouble ends this.
    run: (i64, i64),
    /// When it was told, and how bad it was.
    told: Option<(i64, u8)>,
    /// When it was last as bad as it was told, or nothing was known of it, and how much was left then.
    worst: (i64, u64),
    /// How bad it was when the person saw it.
    seen: Option<u8>,
    /// It is told once more after its wait, whenever it was told before (see `wait_again`).
    owed: bool,
    /// The person dismissed it after it was last told.
    hushed: bool,
}

/// When each cause began to hold, when each was last told, and which the person has seen.
#[derive(Default)]
pub struct Watch {
    known: HashMap<u64, Known>,
    changed: bool,
    /// When it was last asked.
    before: Option<i64>,
}

/// By how many points a low battery's charge has to rise before it counts as charged in between: more than a loose plug gives.
const CHARGED: u64 = 3;

/// How long after it was told a battery that was charged in between can be told of again at the soonest, in seconds: some UPSes
/// guess their charge, and it goes up and down by that much.
const CHARGED_AFTER: i64 = 300;

/// The most causes kept from one start to the next.
const KEPT: usize = 100;

/// The keys, as in `causes`, of the disks and RAIDs that a reading says are well: their trouble is over, where one that
/// is only missing or not known may still have it.
pub fn well(facts: &[Facts]) -> Vec<u64> {
    let good = |d: &&Disk| d.health == Health::Good;
    let mut all = Vec::new();
    for f in facts {
        for d in f.drives.disks.iter().filter(good) {
            let same = |o: &&Disk| o.name == d.name && o.tag == d.tag;
            // Without a tag they go by rank, the ailing ones first.
            for nth in f.drives.ailing().filter(same).count()..f.drives.disks.iter().filter(same).count() {
                let which = if d.tag == 0 { format!("disk{nth}") } else { format!("disk{nth} {:x}", d.tag) };
                all.push(mark(&[&f.id, &which, &d.name]));
            }
        }
        all.extend(f.drives.arrays.iter().filter(good).map(|d| mark(&[&f.id, "raid", &d.name])));
    }
    all
}

/// Stands for a computer (`owner`) of which only some things are known, since nobody is signed in there.
fn early(owner: u64) -> u64 {
    owner ^ 0x7369_676e_2d69_6e21
}

/// What nothing is known of now, for `Watch::check`, the dismissals and the phone, which ask `unknown`: the computers in
/// `away` (`owner`), which give no readings, and of one where nobody is signed in all but what its service tells.
pub fn not_known(mut away: Vec<u64>, facts: &[Facts]) -> Vec<u64> {
    for f in facts.iter().filter(|f| f.more.early()) {
        let owner = owner(&f.id);
        if !away.contains(&owner) {
            away.push(early(owner));
            away.extend(told_of(f));
        }
    }
    away
}

/// The keys, as in `causes`, of all that a reading tells of, in trouble or not.
fn told_of(f: &Facts) -> Vec<u64> {
    let key = |what: &str, name: &str| mark(&[&f.id, what, name]);
    let mut all = well(std::slice::from_ref(f));
    all.push(key("silent", ""));
    all.extend(f.drives.drives.iter().flat_map(|d| ["full", "room", "low"].map(|what| key(what, &d.name))));
    if let Some(b) = f.more.battery {
        all.push(key("battery", "unplugged"));
        all.extend((!f.more.may_be_low(f.rules.low)).then(|| key("battery", "low")));
        all.extend(b.health.map(|_| key("battery", "worn")));
    }
    all.extend(f.more.watched.iter().filter(|w| w.running.is_some()).map(|w| key("stopped", &w.name)));
    all.extend(f.more.reach.iter().filter(|r| r.answer != Answer::Unknown).map(|r| key(&format!("out {}", r.target.word()), &r.name)));
    if let Some(p) = f.more.protection {
        all.extend([(ANTIVIRUS, p.antivirus), (FIREWALL, p.firewall)].iter().filter(|g| g.1 != Guard::Unknown).map(|g| key("unguarded", g.0)));
    }
    for (part, heat, celsius) in [("CPU", f.cpu_heat, f.celsius[0]), ("GPU", f.gpu_heat, f.celsius[1])] {
        all.extend((heat.is_some() || celsius.is_some()).then(|| key("hot", part)));
    }
    all
}

/// Whether nothing is known now of the trouble with this key, by what `not_known` gave.
pub fn unknown(away: &[u64], owner: u64, key: u64) -> bool {
    away.contains(&owner) || away.contains(&early(owner)) && !away.contains(&key)
}

/// A trouble that nobody has seen for so long, because nobody signs in there, is let go as if it were over. If it is still
/// there after that, it is told once more.
const UNSEEN: i64 = 30 * 24 * HOUR as i64;

/// Whether a trouble that does not hold now is neither there nor over. `held` is when it last held; a computer that gives no
/// readings at all keeps it for as long as it is listed.
pub fn goes_on(away: &[u64], owner: u64, key: u64, now: i64, held: &mut i64) -> bool {
    if away.contains(&owner) {
        *held = now;
    }
    unknown(away, owner, key) && now - *held < UNSEEN
}

/// How long this computer slept since the look before this one, in seconds, or 0. Nothing was looked at in that time, so
/// it is not part of how long something has lasted.
pub fn slept(before: &mut Option<i64>, now: i64) -> i64 {
    let gap = now - before.replace(now).unwrap_or(now);
    if gap > SLEPT as i64 { gap } else { 0 }
}

impl Watch {
    /// Called every second or few with the causes that hold now, the time in seconds, and what nothing is known
    /// of now (`not_known`), whose causes are neither there nor over. Gives back those to tell about.
    pub fn check(&mut self, now: u64, holding: &[Held], away: &[u64]) -> Vec<Held> {
        let now = now as i64;
        let before = self.before;
        let slept = slept(&mut self.before, now);
        for k in self.known.values_mut() {
            k.run.0 += slept;
            k.worst.0 += slept;
        }
        // Nothing is due for the time asleep: the first look after it can still have the reading of before. Only one that was
        // told since it began, and is not one that passes, keeps its beginning, or it would count as a new one.
        for k in self.known.values_mut().filter(|k| k.kind == Kind::Passing || k.told.is_none_or(|t| k.since.is_some_and(|since| since > t.0))) {
            k.since = k.since.map(|since| since + slept);
        }
        let mut tell = Vec::new();
        for h in holding {
            let kind = h.cause.kind();
            if kind == Kind::Event {
                // One that was so when it was first looked at did not happen now, so it counts as told.
                let first = Known { kind, owner: h.owner, since: Some(now), last: now, held: now, run: (now, now), told: (!h.nearly).then_some((now, 0)), worst: (now, 0), seen: None, owed: false, hushed: false };
                let k = self.known.entry(h.key).or_insert(first);
                (k.last, k.held) = (now, now);
                if h.nearly {
                    (k.since, k.told) = (None, None);
                } else if now - *k.since.get_or_insert(now) >= h.wait as i64 && k.told.is_none() {
                    k.told = Some((now, 0));
                    if !h.hushed && !h.muted {
                        tell.push(h.clone());
                    }
                }
                continue;
            }
            // A dismissed one goes on as if nobody had seen it, so that the triangle comes back with it. When it was told
            // is kept, or what comes and goes would be told more often for being dismissed.
            if let Some(k) = self.known.get_mut(&h.key).filter(|_| h.hushed) {
                k.hushed = true;
                self.changed |= k.seen.take().is_some();
            }
            if h.nearly {
                if let Some(k) = self.known.get_mut(&h.key).filter(|k| k.since.is_some() && k.told.is_some()) {
                    (k.last, k.held, k.worst.0) = (now, now, now);
                }
                continue;
            }
            let k = self.known.entry(h.key).or_insert(Known { kind, owner: h.owner, since: None, last: now, held: now, run: (now, now), told: None, worst: (now, h.amount), seen: None, owed: false, hushed: false });
            (k.last, k.held) = (now, now);
            k.run = (if before == Some(k.run.1) { k.run.0 } else { now }, now);
            let since = *k.since.get_or_insert(now);
            let low = matches!(h.cause, Cause::Low(..));
            // What is better for as long as ends the trouble itself is over as far as that goes, and so is a low battery that
            // was charged in between: if it gets as bad again, that is told again.
            if let Some((told, level)) = &mut k.told {
                if h.level >= *level {
                    k.worst = (now, h.amount);
                } else if now - k.worst.0 > k.kind.lingers(true) || low && now - *told >= CHARGED_AFTER && h.amount >= k.worst.1 + CHARGED {
                    *level = h.level;
                    k.seen = k.seen.map(|seen| seen.min(h.level));
                    self.changed = true;
                }
            }
            if h.hushed {
                continue;
            }
            let due = k.told.is_none_or(|(told, level)| {
                // One that was over and came back after it was told is a new one, an hour later at the soonest. A low battery can be
                // empty by then, and it was over only after ten minutes, so it does not wait.
                let back = since > told && (low || now - told >= AGAIN_AFTER as i64);
                k.owed || h.level > level || h.worse && k.hushed || back || h.cause.again().is_some_and(|after| now - told >= after)
            });
            if now - since >= h.wait as i64 && due {
                // The worst it was told at, so that one that is better and worse by turns is not told at each turn.
                k.told = Some((now, k.told.filter(|_| since <= k.told.map_or(i64::MIN, |t| t.0)).map_or(h.level, |t| t.1.max(h.level))));
                k.owed = false;
                k.hushed = false;
                self.changed = true;
                tell.push(Held { lasted: (now - k.run.0) as u64, ..h.clone() });
            }
        }
        let mut changed = false;
        self.known.retain(|key, k| {
            let goes_on = goes_on(away, k.owner, *key, now, &mut k.held);
            if k.kind == Kind::Event {
                // Kept as it was while its computer is asleep or out of reach.
                return goes_on || now - k.last <= k.kind.lingers(true);
            }
            if goes_on && k.kind != Kind::Passing {
                k.worst.0 = now;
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
                k.owed = false;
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
    pub fn standing(&mut self, now: u64, holding: &[Held], seen_now: u32) -> Vec<Held> {
        let mut left = Vec::new();
        for h in holding.iter().filter(|h| !h.nearly && !h.hushed && h.cause.kind() != Kind::Event) {
            let lasted = self.lasted(now, h.key);
            let Some(k) = self.known.get_mut(&h.key).filter(|k| k.since.is_some() && lasted >= h.wait) else { continue };
            if seen_now >> h.cause.place() & 1 != 0 && k.seen.is_none_or(|s| h.level > s) {
                k.seen = Some(h.level);
                self.changed = true;
            }
            if k.seen.is_none_or(|s| h.level > s) {
                left.push(Held { lasted: self.unbroken(now, h.key), ..h.clone() });
            }
        }
        left
    }

    /// How long a cause has held at every look, in seconds, which is the time that is said of it.
    pub fn unbroken(&self, now: u64, key: u64) -> u64 {
        self.known.get(&key).map_or(0, |k| (now as i64 - k.run.0).max(0) as u64)
    }

    /// How long a cause has held, with the pauses that did not end it, in seconds; 0 for one that does not hold.
    pub fn lasted(&self, now: u64, key: u64) -> u64 {
        self.known.get(&key).and_then(|k| k.since).map_or(0, |since| (now as i64 - since).max(0) as u64)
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

    /// What was told of a cause no longer says enough, so it waits from now and is told once more if it still holds.
    #[cfg(any(unix, test))]
    pub fn wait_again(&mut self, now: u64, key: u64) {
        if let Some(k) = self.known.get_mut(&key).filter(|k| k.since.is_some()) {
            (k.since, k.owed) = (Some(now as i64), true);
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
            .filter(|(key, k)| k.since.is_some() && !matches!(k.kind, Kind::Passing | Kind::Event) && !not.contains(key))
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
                held: now as i64,
                run: (now as i64, now as i64),
                told: Some((told, level.parse().ok()?)),
                // How much was left is not kept, so a battery that is less low at a start was charged meanwhile.
                worst: (now as i64, 0),
                seen: seen.parse().ok(),
                owed: false,
                // Whether it was dismissed after that is not kept here. The dismissals are, and what got worse since says so
                // by itself (`Held::worse`), which only a dismissed one does.
                hushed: true,
            };
            Some((u64::from_str_radix(key, 16).ok()?, known))
        };
        Watch { known: text.lines().filter_map(read).take(KEPT).collect(), ..Default::default() }
    }
}

/// What is looked at for one computer.
#[derive(Clone)]
pub struct Facts<'a> {
    /// What tells this computer from every other: its address in Settings, or nothing for this one.
    pub id: String,
    pub name: String,
    /// Since when it gives no answer, if it did before.
    pub silent: Option<Quiet>,
    pub drives: &'a Drives,
    pub more: &'a More,
    /// The temperatures as written, and how warm they are (1 is red, at the top of the scale).
    pub cpu_heat: Option<&'a (String, f64)>,
    pub gpu_heat: Option<&'a (String, f64)>,
    /// The processor's and the graphics chip's temperature in degrees Celsius, where they are shown.
    pub celsius: [Option<f64>; 2],
    /// Which kinds the person wants to hear of, and from when on.
    pub rules: Rules,
}

/// The causes that hold now for the computers given, in their places, but for the kinds that are not ticked. A
/// temperature counts as too hot at the top of its scale, within 3 degrees of its limit, or from the one typed.
pub fn causes(all: &[Facts]) -> Vec<Held> {
    let mut found = Vec::new();
    for (i, f) in all.iter().enumerate() {
        let name = || f.name.clone();
        let owner = owner(&f.id);
        let rules = &f.rules;
        // How bad it is: its level, and how much is left or how hot it is.
        let mut put = |sort: Sort, cause: Cause, what: [&str; 2], wait: u64, (level, amount): (u8, u64), nearly: bool| {
            if !rules.wants(sort) {
                return;
            }
            found.push(Held { cause, sort, wait, level, amount, hushed: false, muted: !rules.tells(sort), worse: false, nearly, key: mark(&[&f.id, what[0], what[1]]), owner, lasted: 0 });
        };
        if f.silent.is_some() {
            put(Sort::Silent, Cause::Silent(i, name()), ["silent", ""], rules.silent, (0, 0), false);
            continue;
        }
        for d in &f.drives.drives {
            let limits = f.drives.limits;
            let mut space = |cause: Cause, what: &str, under: fn(&crate::drives::Drive, crate::drives::Limits) -> bool| {
                let nearly = d.nearly(limits, under);
                if nearly || under(d, limits) {
                    put(Sort::Drive, cause, [what, &d.name], FULL_FOR, (0, d.free), nearly);
                }
            };
            space(Cause::Full(i, name(), d.name.clone()), "full", crate::drives::Drive::under_part);
            space(Cause::Room(i, name(), d.name.clone()), "room", crate::drives::Drive::under_room);
            space(Cause::Full(i, name(), d.name.clone()), "low", crate::drives::Drive::under_both);
        }
        let level = |d: &Disk| (d.health == Health::Bad) as u8;
        // Disks of one model have one name, so the second one in trouble is a cause of its own. Their tags tell them apart,
        // so that what was told or dismissed of one stays with it; where there is none, their rank does, the worst first.
        let mut disks: Vec<&Disk> = f.drives.ailing().collect();
        disks.sort_by_key(|d| std::cmp::Reverse(level(d)));
        for (n, d) in disks.iter().enumerate() {
            let nth = disks[..n].iter().filter(|o| o.name == d.name && o.tag == d.tag).count();
            let which = if d.tag == 0 { format!("disk{nth}") } else { format!("disk{nth} {:x}", d.tag) };
            put(Sort::Disk, Cause::Ailing(i, name(), d.name.clone()), [&which, &d.name], 0, (level(d), 0), false);
        }
        for d in f.drives.broken() {
            put(Sort::Disk, Cause::Raid(i, name(), d.name.clone()), ["raid", &d.name], FULL_FOR, (level(d), 0), false);
        }
        for c in f.more.troubled() {
            put(Sort::Container, Cause::Container(i, name(), c.name.clone()), ["container", &c.name], FAILED_FOR, ((c.standing != Standing::Unhealthy) as u8, 0), false);
        }
        if let Some(b) = f.more.battery {
            // A UPS that tries itself runs on its battery for some seconds, and apcupsd says so as it does of a power cut.
            let (sort, wait) = if b.ups { (Sort::PowerOut, rules.power_out) } else { (Sort::Unplugged, UNPLUGGED_FOR) };
            put(sort, Cause::Unplugged(i, name()), ["battery", "unplugged"], wait, (0, 0), b.plugged);
            if b.is_low(rules.low) {
                // Told again when half of that is gone too.
                put(Sort::Low, Cause::Low(i, name()), ["battery", "low"], LOW_FOR, ((b.charge as u32 <= rules.low / 2) as u8, b.charge as u64), false);
            }
            if let Some(health) = b.health.map(u32::from).filter(|h| *h < rules.worn + 3) {
                put(Sort::Worn, Cause::Worn(i, name()), ["battery", "worn"], WORN_FOR, (0, health as u64), health >= rules.worn);
            }
        }
        // What is not known is neither there nor over, as while the router that leads to a device is silent.
        for w in f.more.watched.iter().filter(|w| w.running != Some(true)) {
            put(Sort::Stopped, Cause::Stopped(i, name(), w.name.clone()), ["stopped", &w.name], rules.stopped, (0, 0), w.running.is_none());
        }
        for r in f.more.reach.iter().filter(|r| r.answer != Answer::Yes) {
            put(Sort::Out, Cause::Out(i, name(), r.target, r.name.clone()), [&format!("out {}", r.target.word()), &r.name], rules.out.saturating_sub(OUT_ALREADY), (0, 0), r.answer == Answer::Unknown);
        }
        if let Some(p) = f.more.protection {
            for (part, guard) in [(ANTIVIRUS, p.antivirus), (FIREWALL, p.firewall)] {
                if guard != Guard::On {
                    // Told again when it only needed a look and is now off.
                    put(Sort::Unguarded, Cause::Unguarded(i, name(), part), ["unguarded", part], UNGUARDED_FOR, ((guard == Guard::Off) as u8, 0), guard == Guard::Unknown);
                }
            }
        }
        for (part, heat, celsius) in [("CPU", f.cpu_heat, f.celsius[0]), ("GPU", f.gpu_heat, f.celsius[1])] {
            let hot = match rules.hot {
                Some(limit) => celsius.is_some_and(|c| c >= limit),
                None => heat.is_some_and(|(_, warmth)| *warmth >= 1.0),
            };
            if hot {
                let tenths = celsius.map_or(0, |c| (c * 10.0).round() as u64);
                put(Sort::Hot, Cause::Hot(i, name(), part), ["hot", part], HOT_FOR, (0, tenths), false);
            }
        }
    }
    found
}

/// What a notice says about a cause, in the window's language, with the figures its computer has now.
pub fn say(h: &Held, f: Option<&Facts>) -> String {
    say_after(&h.cause, h.lasted, f)
}

/// The same for a cause that has held for `lasted` seconds.
fn say_after(cause: &Cause, lasted: u64, f: Option<&Facts>) -> String {
    let free = |drive: &str| f.and_then(|f| f.drives.drives.iter().find(|d| d.name == drive)).map_or(String::new(), |d| crate::drives::written(d.free));
    let limits = f.map(|f| f.drives.limits).unwrap_or_default();
    let (percent, gb) = (&limits.percent, &limits.gb);
    let rules = f.map(|f| f.rules).unwrap_or_default();
    // The time that has really passed, with what watched.rs had waited, since the triangle stands for as long as it lasts.
    let out = time(lasted + OUT_ALREADY);
    match cause {
        // The time that has really passed, which is another one at each notice.
        Cause::Silent(_, name) => {
            let quiet = f.and_then(|f| f.silent).unwrap_or(Quiet { seconds: rules.silent, charge: None });
            match quiet.charge {
                Some(charge) => fill("{0} has not answered for {1}. Its battery was at {2}% when it last answered.", &[name, &time(quiet.seconds), &charge]),
                None => fill("{0} has not answered for {1}.", &[name, &time(quiet.seconds)]),
            }
        }
        Cause::Full(_, name, drive) if limits.both && limits.percent > 0 && limits.gb > 0 => {
            fill("{0}: drive {1} has less than {3}% and less than {4} GB free ({2} left).", &[name, drive, &free(drive), percent, gb])
        }
        Cause::Full(_, name, drive) => fill("{0}: less than {3}% of drive {1} is free ({2} left).", &[name, drive, &free(drive), percent]),
        Cause::Room(_, name, drive) => fill("{0}: drive {1} has less than {3} GB free ({2} left).", &[name, drive, &free(drive), gb]),
        Cause::Ailing(_, name, disk) if f.is_some_and(|f| f.drives.ailing().any(|d| &d.name == disk && d.health == Health::Bad)) => {
            fill("{0}: the disk {1} is failing. Make sure that you have a copy of its files.", &[name, disk])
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
        Cause::Unplugged(_, name) | Cause::Low(_, name) => {
            let b = f.and_then(|f| f.more.battery);
            let text = match (matches!(cause, Cause::Low(..)), b.is_some_and(|b| b.ups)) {
                (false, false) => "{0} is unplugged. Its battery is at {1}%.",
                (false, true) => "{0}: the power is out. Its UPS is at {1}%.",
                (true, false) => "{0}: the battery is at {1}% and not charging.",
                (true, true) => "{0}: the power is out and its UPS is down to {1}%.",
            };
            fill(text, &[name, &b.map_or("?".into(), |b| b.written())])
        }
        Cause::Worn(_, name) => {
            let health = f.and_then(|f| f.more.battery).and_then(|b| b.health).unwrap_or(rules.worn as u8);
            fill("{0}: the battery is worn. It holds {1}% of the charge it held when new.", &[name, &health])
        }
        Cause::Stopped(_, name, what) => fill("{0}: {1} is not running.", &[name, what]),
        Cause::Out(_, name, Target::Router, _) => fill("{0}: the router has not answered for {1}.", &[name, &out]),
        Cause::Out(_, name, Target::Internet, at) if at.is_empty() => fill("{0}: the internet has not answered for {1}.", &[name, &out]),
        // One outside that the person typed is called by what they typed: whether the internet is there is not known.
        Cause::Out(_, name, Target::Device | Target::Internet, device) => fill("{0}: {1} has not answered for {2}.", &[name, device, &out]),
        Cause::Unguarded(_, name, part) => {
            let guard = f.and_then(|f| f.more.protection).map(|p| if *part == ANTIVIRUS { p.antivirus } else { p.firewall });
            let text = match (*part == ANTIVIRUS, guard) {
                (true, Some(Guard::Weak)) => texts!("{0}: Windows says that the antivirus needs attention. Open Windows Security there to see why."),
                (true, _) => texts!("{0}: the antivirus is off."),
                (false, _) => texts!("{0}: the firewall is off."),
            };
            fill(text, &[name])
        }
        Cause::Hot(_, name, part) => {
            let heat = f.and_then(|f| if *part == "CPU" { f.cpu_heat } else { f.gpu_heat }).map(|h| h.0.clone()).unwrap_or_default();
            // The time that has really passed, as for a silent computer, since this is told again each hour.
            fill("{0}: the {1} has been too hot for {2}. It is at {3} now.", &[name, part, &time(lasted), &heat])
        }
    }
}

/// The computers as they are looked at. `computers` is this computer, then each listed one; `silent` says, for each
/// listed one, since when it gives no answer (warn.rs, Heard).
#[cfg(windows)]
pub fn facts<'a>(computers: &'a [Computer], silent: &[Option<Quiet>]) -> Vec<Facts<'a>> {
    let told = crate::warn::saved_unplugged();
    let mut all = facts_by(computers, silent, Rules::read());
    for f in &mut all {
        f.rules.told_unplugged = crate::warn::unplugged_of(&told, &f.id);
    }
    all
}

/// As `facts`, by the rules given.
#[cfg(windows)]
pub fn facts_by<'a>(computers: &'a [Computer], silent: &[Option<Quiet>], rules: Rules) -> Vec<Facts<'a>> {
    computers
        .iter()
        .enumerate()
        .map(|(i, c)| Facts {
            id: if i == 0 { String::new() } else { c.address.trim().to_string() },
            name: if i == 0 { tr("This computer").to_string() } else { c.label() },
            silent: (i > 0).then(|| silent.get(i - 1).copied().flatten()).flatten(),
            drives: &c.drives,
            more: &c.more,
            cpu_heat: c.cpu_heat.as_ref(),
            gpu_heat: c.gpu_heat.as_ref(),
            celsius: c.celsius,
            rules,
        })
        .collect()
}

#[cfg(all(test, windows))]
fn holding(computers: &[Computer], silent: &[bool]) -> Vec<Held> {
    causes(&by_first(computers, silent, Rules::default()))
}

/// As `facts`, by rules of the test's own.
#[cfg(all(test, windows))]
fn by_first<'a>(computers: &'a [Computer], silent: &[bool], rules: Rules) -> Vec<Facts<'a>> {
    let silent: Vec<Option<Quiet>> = silent.iter().map(|s| s.then_some(Quiet { seconds: rules.silent, charge: None })).collect();
    facts_by(computers, &silent, rules)
}

#[cfg(all(test, windows))]
fn words(cause: &Cause, computers: &[Computer]) -> String {
    say_after(cause, 0, by_first(computers, &[], Rules::default()).get(cause.place()))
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
    let mut waiting = WAITING.lock().unwrap();
    waiting.0.extend(lines);
    keep_newest(&mut waiting.0);
}

/// While nothing can show a notice, as long as the meters' icon is not by the clock, no more wait than for the phone. The oldest go:
/// what still stands is in the panel, and the triangle points to it.
#[cfg(windows)]
fn keep_newest(waiting: &mut Vec<String>) {
    waiting.drain(..waiting.len().saturating_sub(crate::phone::MOST_WAITING));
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
/// rest in the next one ten seconds later, so none is cut off.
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
/// waits to go out first when it is back.
#[cfg(windows)]
pub fn give_back(text: &str) {
    let mut waiting = WAITING.lock().unwrap();
    let mut lines: Vec<String> = text.split('\n').map(str::to_string).collect();
    lines.append(&mut waiting.0);
    keep_newest(&mut lines);
    waiting.0 = lines;
    waiting.1 = None;
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    /// A note about a new version waits while an alert waits or is on show.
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
        Held { cause, sort: Sort::Drive, wait, level, amount: 0, hushed: false, muted: false, worse: false, nearly: false, key, owner, lasted: 0 }
    }

    fn told(all: Vec<Held>) -> Vec<Cause> {
        all.into_iter().map(|h| h.cause).collect()
    }

    const DAY: u64 = 24 * HOUR;

    /// Looks from one time to another, awake: a longer gap would be a sleep.
    fn awake(w: &mut Watch, from: u64, to: u64, now: &[Held]) -> Vec<Cause> {
        (from..to).step_by(60).chain([to]).flat_map(|t| told(w.check(t, now, &[]))).collect()
    }

    #[test]
    fn a_cause_is_told_once_it_has_held_and_not_again_within_the_hour() {
        let mut w = Watch::default();
        let nas = Cause::Silent(1, "nas".into());
        let now_held = [held(nas.clone(), SILENT_FOR, 0)];
        assert!(awake(&mut w, 1000, 1000 + SILENT_FOR - 1, &now_held).is_empty());
        assert_eq!(told(w.check(1000 + SILENT_FOR, &now_held, &[])), [nas.clone()]);
        assert!(w.check(1000 + SILENT_FOR + 1, &now_held, &[]).is_empty(), "told once");
        // It answers again, then goes quiet again within the hour: not told again.
        assert!(awake(&mut w, 1000 + SILENT_FOR + 2, 2000, &[]).is_empty());
        // An hour after it was told, and held long enough again: told again.
        let later = 1000 + SILENT_FOR + AGAIN_AFTER;
        assert!(awake(&mut w, 2010, later - 1, &now_held).is_empty());
        assert_eq!(told(w.check(later, &now_held, &[])), [nas.clone()]);
        // A cause that stops holding before its time is not told.
        let mut w = Watch::default();
        let hot = [held(Cause::Hot(0, "This computer".into(), "CPU"), HOT_FOR, 0)];
        assert!(w.check(0, &hot, &[]).is_empty());
        assert!(w.check(HOT_FOR - 1, &[], &[]).is_empty());
        assert!(w.check(HOT_FOR, &hot, &[]).is_empty(), "its time began again");
        assert_eq!(w.check(2 * HOT_FOR, &hot, &[]).len(), 1);
    }

    /// A low drive is told once. Not again when its computer sleeps and wakes, when the meters
    /// start again, when the list is put in another order, or when its room goes a little over the limit and back.
    #[test]
    fn a_low_drive_is_not_told_again() {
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

    /// A container that keeps restarting, up and down by turns, is told once a
    /// day and is one triangle; one that is seen restarting once while its server starts is not told at all.
    #[test]
    fn a_container_that_keeps_restarting_is_told_once_a_day() {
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

    /// A container that was told as unhealthy and then ends with an error is told at once, and not at each
    /// turn after that.
    #[test]
    fn a_container_that_gets_worse_is_told() {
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

    /// A RAID that gets worse, and a second disk of the same model, are told, and bring the triangle back.
    #[test]
    fn trouble_that_gets_worse_is_told() {
        let mut all = vec![Computer::default()];
        let disk = |health| Disk { name: "WD Red".into(), health, tag: 0 };
        all[0].drives.arrays = vec![Disk { name: "vault".into(), health: Health::Warning, tag: 0 }];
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
        assert_eq!(step(&mut w, &all, 7002, 0), (vec!["This computer: the disk WD Red is failing. Make sure that you have a copy of its files.".to_string()], 1));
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
        all[2].drives.disks = vec![Disk { name: "WD Red".into(), health: Health::Warning, tag: 0 }];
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
        assert_eq!(words(&Cause::Hot(0, "This computer".into(), "CPU"), &all), "This computer: the CPU has been too hot for 1 minute. It is at 99\u{b0}C now.");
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

    /// The hours this computer slept are not part of the time that a chip was too hot, or another computer
    /// silent, and do not make the wait before a notice shorter.
    #[test]
    fn a_sleep_is_not_part_of_the_time() {
        let night = 8 * HOUR;
        for (cause, wait) in [(Cause::Hot(0, "This computer".into(), "CPU"), HOT_FOR), (Cause::Silent(1, "nas".into()), SILENT_FOR)] {
            let hot = [held(cause.clone(), wait, 0)];
            // Told before the sleep: the time goes on where it was.
            let mut w = Watch::default();
            let said: Vec<u64> = (0..=600).flat_map(|t| w.check(t, &hot, &[])).map(|h| h.lasted).collect();
            assert_eq!(said, [wait], "{cause:?}");
            let after: Vec<u64> = (0..=3).flat_map(|t| w.check(600 + night + t, &hot, &[])).map(|h| h.lasted).collect();
            assert_eq!(after, [600], "{cause:?}: told again, since it was told hours ago");
            assert_eq!(w.lasted(600 + night + 3, hot[0].key), 603);
            // Not yet told: it waits for the rest of its time.
            let mut w = Watch::default();
            assert!((0..=30).all(|t| w.check(t, &hot, &[]).is_empty()));
            let after: Vec<u64> = (0..wait).filter(|t| !w.check(30 + night + t, &hot, &[]).is_empty()).collect();
            assert_eq!(after, [wait - 30], "{cause:?}");
        }
    }

    /// Red for a minute and a half is told; a shorter peak is not.
    #[test]
    fn a_temperature_is_told_after_a_minute_and_a_half() {
        let hot = [held(Cause::Hot(0, "This computer".into(), "GPU"), HOT_FOR, 0)];
        let mut w = Watch::default();
        assert!(w.check(0, &hot, &[]).is_empty() && w.check(89, &hot, &[]).is_empty());
        assert_eq!(w.check(90, &hot, &[]).len(), 1);
    }

    /// It is told again each hour while it lasts, each time with the time that has passed since it became too hot, as the
    /// triangle's words are at any moment. One that cooled down in between begins again.
    #[test]
    fn a_temperature_is_told_with_the_real_time() {
        let mut all = computers();
        let mut w = Watch::default();
        let mut said = Vec::new();
        for t in 0..4 * HOUR {
            all[0].cpu_heat = Some(("99\u{b0}C".into(), if t == 3 * HOUR { 0.9 } else { 1.0 }));
            let facts = by_first(&all, &[], Rules::default());
            let now: Vec<Held> = causes(&facts).into_iter().filter(|h| matches!(h.cause, Cause::Hot(..))).collect();
            said.extend(w.check(t, &now, &[]).iter().map(|h| say(h, facts.first())));
            if t == 2 * HOUR + 1800 {
                said.extend(w.standing(t, &now, 0).iter().map(|h| say(h, facts.first())));
            }
        }
        let line = |time: &str| format!("{}: the CPU has been too hot for {time}. It is at 99\u{b0}C now.", tr("This computer"));
        assert_eq!(said, ["1 minute", "1 hour 1 minute", "2 hours 1 minute", "2 hours 30 minutes", "1 minute"].map(line));
        for language in crate::lang::Lang::ALL {
            let time = crate::warn::time_in(language, 23 * HOUR + 59 * 60);
            let said = language.fill("{0}: the {1} has been too hot for {2}. It is at {3} now.", &[&"h".repeat(63), &"CPU", &time, &"210\u{b0}F"]);
            assert!(said.contains(&time) && said.contains("210") && said.encode_utf16().count() <= ROOM, "{said}");
        }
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
        assert_eq!(told(w.standing(60, &one, 0)), [a.cause.clone()]);
        assert_eq!(told(w.standing(61, &one, 0b101)), [a.cause.clone()], "another computer's row was looked at");
        assert!(w.standing(61, &one, 0b10).is_empty() && w.standing(62, &one, 0).is_empty(), "seen");
        let two = [a.clone(), b.clone()];
        awake(&mut w, 100, 400, &two);
        let left = told(w.standing(400, &two, 0));
        assert_eq!(left, [b.cause.clone()]);
        assert_eq!(left[0].place(), 2);
        w.check(1500, &[], &[]);
        assert!(w.standing(1500, &[], 0).is_empty());
        // The first one over and back: a new one, not yet seen.
        w.check(1600, &one, &[]);
        w.check(1660, &one, &[]);
        assert_eq!(told(w.standing(1660, &one, 0)), [a.cause]);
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
        all[1].drives.arrays = vec![Disk { name: "md0".into(), health: Health::Warning, tag: 0 }, Disk { name: "md1".into(), health: Health::Good, tag: 0 }];
        let said: Vec<String> = holding(&all, &[false]).iter().map(|c| words(&c.cause, &all)).collect();
        assert_eq!(said, [
            "nas: the RAID md0 is missing a disk.",
            "nas: the container web keeps restarting.",
            "nas: the container db stopped with an error.",
        ]);
    }

    /// An unplugged laptop with little charge is told once, again at half of that, and not once it is plugged in; a
    /// computer without a battery is never told about.
    #[test]
    fn a_low_battery_is_told_until_it_is_plugged_in() {
        use crate::more::Battery;
        let mut more = More::default();
        let drives = Drives::default();
        let look = |more: &More| {
            let f = [Facts { id: "laptop".into(), name: "laptop".into(), silent: None, drives: &drives, more, cpu_heat: None, gpu_heat: None, celsius: [None; 2], rules: Rules::default() }];
            let held: Vec<Held> = causes(&f).into_iter().filter(|h| !matches!(h.cause, Cause::Unplugged(..))).collect();
            let said: Vec<String> = held.iter().map(|h| say(h, f.first())).collect();
            (held, said)
        };
        let mut w = Watch::default();
        assert!(look(&more).0.is_empty(), "no battery");
        let at = |charge, plugged| Some(Battery { charge, plugged, health: Some(95), ups: false, draining: !plugged });
        for (charge, plugged) in [(21, false), (5, true)] {
            more.battery = at(charge, plugged);
            assert!(look(&more).0.is_empty(), "{charge} {plugged}");
        }
        more.battery = at(20, false);
        let (held, said) = look(&more);
        assert_eq!(said, ["laptop: the battery is at 20% and not charging."]);
        assert_eq!([0, LOW_FOR - 1, LOW_FOR, LOW_FOR + 60].map(|t| w.check(t, &held, &[]).len()), [0, 0, 1, 0]);
        more.battery = at(10, false);
        assert_eq!([1000, 1001].map(|t| w.check(t, &look(&more).0, &[]).len()), [1, 0], "worse");
        more.battery = at(10, true);
        assert!(w.check(1002, &look(&more).0, &[]).is_empty() && w.standing(1002, &look(&more).0, 0).is_empty(), "plugged in");
        // Unplugged again at once: not told again within the hour.
        more.battery = at(9, false);
        assert_eq!([1010, 1100].map(|t| w.check(t, &look(&more).0, &[]).len()), [0, 0]);
    }

    /// The charge of a laptop at which each notice of a low battery comes. Each stretch is its minutes, the points that it gains or
    /// loses in each, and whether the program is started again after it.
    fn low_told(first: f64, stretches: &[(u64, f64, bool)]) -> Vec<u8> {
        use crate::more::Battery;
        let drives = Drives::default();
        let (mut w, mut more, mut charge, mut at, mut found) = (Watch::default(), More::default(), first, 0, vec![]);
        for &(minutes, gain, again) in stretches {
            for _ in 0..minutes * 12 {
                at += 5;
                charge = (charge + gain / 12.0).max(0.0);
                more.battery = Some(Battery { charge: charge.ceil() as u8, plugged: gain > 0.0, health: None, ups: false, draining: gain <= 0.0 });
                let f = [Facts { id: "laptop".into(), name: "laptop".into(), silent: None, drives: &drives, more: &more, cpu_heat: None, gpu_heat: None, celsius: [None; 2], rules: Rules::default() }];
                let told = w.check(at, &causes(&f), &[]);
                found.extend(told.iter().filter(|h| matches!(h.cause, Cause::Low(..))).map(|h| h.amount as u8));
            }
            if again {
                w.touch();
                w = Watch::from_kept(&w.to_keep(at, 1_800_000_000, &[]).unwrap(), at, 1_800_000_000);
            }
        }
        found
    }

    /// A battery that was charged for a while and runs down again is told again, however soon: it can be empty within the hour.
    #[test]
    fn a_battery_that_is_low_again_is_told_again() {
        assert_eq!(low_told(25.0, &[(25, -1.0, false)]), [20, 10]);
        for (loses, minutes) in [(1.0, 24), (0.7, 34), (0.5, 48)] {
            let told = low_told(25.0, &[(16, -1.0, false), (15, 1.0, false), (minutes, -loses, false)]);
            assert_eq!(told, [20, 10, 20, 10], "{loses} a minute");
        }
    }

    /// One that was charged for too short a time to be over, or while the program did not run, is told at half again.
    #[test]
    fn a_battery_that_was_charged_in_between_is_told_at_half_again() {
        assert_eq!(low_told(25.0, &[(16, -1.0, false), (5, 1.0, false), (14, -1.0, false)]), [20, 10, 10]);
        assert_eq!(low_told(25.0, &[(16, -1.0, true), (1, 8.0, false), (17, -1.0, false)]), [20, 10, 10]);
    }

    /// A UPS that guesses its charge goes up and down by some points while the power is out. Around half the limit that is told
    /// every few minutes at most, not at each turn.
    #[test]
    fn a_charge_that_swings_is_not_told_at_each_turn() {
        use crate::more::Battery;
        for (low, high, each) in [(10, 13, 30), (9, 12, 60), (7, 14, 90)] {
            let mut all = vec![Computer::default()];
            let mut w = Watch::default();
            let mut told = Vec::new();
            for t in (0..3600).step_by(5) {
                let charge = if t / each % 2 == 0 { high } else { low };
                all[0].more.battery = Some(Battery { charge, plugged: false, health: None, ups: true, draining: true });
                told.extend(w.check(t, &holding(&all, &[]), &[]).iter().filter(|h| matches!(h.cause, Cause::Low(..))).map(|_| t));
            }
            assert!((3..=12).contains(&told.len()) && told[1..].windows(2).all(|t| t[1] - t[0] >= CHARGED_AFTER as u64), "{low} and {high}: {told:?}");
        }
    }

    /// A disk that is failing and has a problem by turns, at each reading, is told once a day. The readings are ten minutes apart
    /// and as long as they take.
    #[test]
    fn a_disk_that_is_worse_by_turns_is_told_once_a_day() {
        for apart in [600, 601, 620, 650] {
            let mut all = vec![Computer::default()];
            let mut w = Watch::default();
            let mut told = 0;
            for t in (0..24 * HOUR).step_by(5) {
                all[0].drives.disks = vec![Disk { name: "WD Red".into(), health: if t / apart % 2 == 0 { Health::Bad } else { Health::Warning }, tag: 0 }];
                told += w.check(t, &holding(&all, &[]), &[]).len();
            }
            assert_eq!(told, 1, "{apart} seconds apart");
        }
    }

    /// A loose plug makes no flood of notices, nor does a charge that goes up and down by a point.
    #[test]
    fn a_loose_plug_does_not_tell_of_the_battery_each_time() {
        for (first, wanted) in [(20.3, 20), (10.3, 10), (6.0, 6)] {
            let wobbles: Vec<_> = (0..120).map(|i| (1, if i % 2 == 0 { -1.0 } else { 1.0 }, false)).collect();
            let told = low_told(first, &wobbles);
            assert!(told.len() <= 2 && told.last() == Some(&wanted), "{first}: {told:?}");
        }
    }

    /// What was told at its worst, was better for a good while and is as bad again is told again, and brings the triangle back,
    /// though it was never over. By turns it is not.
    #[test]
    fn trouble_that_is_as_bad_again_is_told() {
        use crate::watched::Protection;
        let mut all = vec![Computer::default()];
        let mut looks = |w: &mut Watch, from: u64, to: u64, bad: bool| {
            all[0].drives.arrays = vec![Disk { name: "vault".into(), health: if bad { Health::Bad } else { Health::Warning }, tag: 0 }];
            all[0].more.protection = Some(Protection { antivirus: if bad { Guard::Off } else { Guard::Weak }, firewall: Guard::On, bitlocker: Guard::On });
            let now = holding(&all, &[]);
            let told = awake(w, from, to, &now).len();
            let stand = w.standing(to, &now, 0).len();
            assert!(w.standing(to, &now, 1).is_empty());
            (told, stand)
        };
        let mut w = Watch::default();
        assert_eq!(looks(&mut w, 0, 300, true), (2, 2));
        assert_eq!(looks(&mut w, 360, 1800, false), (0, 0), "better");
        assert_eq!(looks(&mut w, 1860, 2100, true), (2, 2), "as bad again");
        for turn in 0..10 {
            let from = 2160 + turn * 360;
            assert_eq!(looks(&mut w, from, from + 300, turn % 2 == 1), (0, 0), "{turn}");
        }
    }

    /// A laptop that is unplugged is told about each time, whatever its charge, and lights no
    /// triangle. One that was unplugged before the meters looked, or that wobbles, is not.
    #[test]
    fn each_unplugging_is_told() {
        use crate::more::Battery;
        let mut all = vec![Computer::default()];
        let mut set = |plugged| {
            all[0].more.battery = Some(Battery { charge: 97, plugged, health: None, ups: false, draining: !plugged });
            holding(&all, &[])
        };
        let (on, off) = (set(true), set(false));
        let me = [off[0].owner];
        let mut w = Watch::default();
        let mut run = |span: std::ops::Range<u64>, now: &[Held], away: &[u64]| -> usize {
            span.map(|t| {
                let told = w.check(t, now, away).len();
                assert!(w.standing(t, now, 0).is_empty());
                told
            }).sum()
        };
        assert_eq!(run(0..100, &off, &[]), 0, "unplugged from the start");
        assert_eq!(run(100..110, &on, &[]), 0);
        assert_eq!(run(110..9000, &off, &[]), 1, "once, and not again while it lasts");
        assert_eq!(run(9000..9010, &on, &[]), 0);
        assert_eq!(run(9010..9023, &off, &[]), 1, "again, minutes later or not");
        // Seen without mains power at one reading, which stands until the next one ten seconds later.
        assert_eq!(run(9023..9030, &on, &[]) + run(9030..9040, &off, &[]) + run(9040..9050, &on, &[]), 0, "a wobble");
        assert_eq!(run(9050..20_000, &[], &me), 0, "asleep");
        assert_eq!(run(20_000..20_013, &off, &[]), 1, "unplugged while it was asleep");
        all[0].more.battery = Some(Battery { charge: 12, plugged: false, health: None, ups: true, draining: true });
        let said: Vec<String> = holding(&all, &[]).iter().map(|h| words(&h.cause, &all)).collect();
        assert!(said[0].ends_with(": the power is out. Its UPS is at 12%.") && said[1].ends_with(": the power is out and its UPS is down to 12%."), "{said:?}");
        w.touch();
        assert_eq!(w.to_keep(20_010, 1_800_000_000, &[]).as_deref(), Some(""));
        assert_eq!(on.iter().chain(&off).map(Held::still_true).collect::<Vec<_>>(), [false, true]);
    }

    /// What is told of three laptops, by the choice for each. `off` says from when to when the
    /// choice of the first listed one is off, and `unplugged` when all three run on their batteries.
    fn told_of_three(off: std::ops::Range<u64>, unplugged: std::ops::Range<u64>, until: u64) -> Vec<(u64, String)> {
        use crate::more::Battery;
        let _own = crate::trial::Settings::new("unplugged told");
        let laptop = |address: &str| Computer { address: address.into(), host: Some(address.trim_end_matches(":1").into()), ..Default::default() };
        let mut all = vec![Computer::default(), laptop("tablet:1"), laptop("laptop:1")];
        let mut w = Watch::default();
        let mut told = Vec::new();
        for t in 0..until {
            assert!(crate::warn::save_unplugged(&[(String::new(), true), ("tablet:1".to_string(), !off.contains(&t))]));
            for c in &mut all {
                c.more.battery = Some(Battery { charge: 60, plugged: !unplugged.contains(&t), health: None, ups: false, draining: unplugged.contains(&t) });
            }
            let facts = facts(&all, &[]);
            let now = causes(&facts);
            told.extend(w.check(t, &now, &[]).iter().map(|h| (t, say(h, facts.get(h.cause.place())))));
            assert!(w.standing(t, &now, 0).is_empty());
        }
        told
    }

    /// A computer that is switched off there is left out of the notice that the others are in,
    /// and switching it on or off while it is unplugged tells nothing late.
    #[test]
    fn a_laptop_that_is_switched_off_is_not_told_unplugged() {
        let line = |at, name: &str| (at, format!("{name} is unplugged. Its battery is at 60%."));
        let own = tr("This computer");
        let (never, always) = (0..0, 0..99_999);
        let all = [line(112, own), line(112, "tablet"), line(112, "laptop")];
        let without = [line(112, own), line(112, "laptop")];
        assert_eq!(told_of_three(never, 100..500, 700), all);
        assert_eq!(told_of_three(always, 100..500, 700), without);
        for (off, what) in [(0..300, "on again soon"), (0..2000, "on again half an hour later"), (90..200, "off just before"), (105..113, "off as it was due"), (105..2000, "off while it waited")] {
            assert_eq!(told_of_three(off, 100..3000, 3100), without, "{what}");
        }
        assert_eq!(told_of_three(200..400, 100..3000, 3100), all, "off after it was told, and on again");
        // The next time it is told again.
        assert_eq!(told_of_three(0..300, 100..500, 520).len() + told_of_three(0..300, 400..600, 700).len(), 2 + 3);
    }

    /// With nothing saved, a listed laptop is told unplugged and this computer is not, whose low battery
    /// is told all the same. The kind itself is on.
    #[test]
    fn this_computer_is_not_told_unplugged_before_somebody_asks() {
        use crate::more::Battery;
        let _own = crate::trial::Settings::new("unplugged at first");
        let mut all = vec![Computer::default(), Computer { address: "laptop:1".into(), host: Some("laptop".into()), ..Default::default() }];
        let mut told = |charge| {
            let mut w = Watch::default();
            let mut told = Vec::new();
            for t in 0..200 {
                for c in &mut all {
                    c.more.battery = Some(Battery { charge, plugged: t < 100, health: None, ups: false, draining: t >= 100 });
                }
                let facts = facts(&all, &[]);
                told.extend(w.check(t, &causes(&facts), &[]).iter().map(|h| (h.sort, h.cause.place())));
            }
            told
        };
        assert!(crate::warn::Rules::read().wants(Sort::Unplugged));
        assert_eq!(told(60), [(Sort::Unplugged, 1)]);
        assert_eq!(told(15), [(Sort::Unplugged, 1), (Sort::Low, 0), (Sort::Low, 1)]);
        assert!(crate::warn::save_unplugged(&[(String::new(), true)]));
        assert_eq!(told(60), [(Sort::Unplugged, 0), (Sort::Unplugged, 1)], "once it is asked for");
    }

    /// Only that one kind goes. The low battery, the worn one, the silence and the power cut of
    /// a UPS are told as before, and what the panel shows is the same.
    #[test]
    fn the_unplugged_choice_leaves_the_rest_alone() {
        use crate::more::Battery;
        let _own = crate::trial::Settings::new("unplugged rest");
        let battery = |charge, ups| Some(Battery { charge, plugged: false, health: Some(50), ups, draining: true });
        let mut all = vec![Computer::default(); 4];
        for (c, (address, b)) in all[1..].iter_mut().zip([("tablet:1", battery(9, false)), ("nas:1", battery(90, true)), ("gone:1", None)]) {
            (c.address, c.more.battery) = (address.into(), b);
        }
        let silent = [None, None, Some(Quiet { seconds: 400, charge: None })];
        let now = |told: bool| {
            let rows = ["", "tablet:1", "nas:1", "gone:1"].map(|a| (a.to_string(), told));
            assert!(crate::warn::save_unplugged(&rows));
            let facts = facts(&all, &silent);
            let mut held = causes(&facts);
            let mut board = crate::dismiss::Board::default();
            for t in 0..400 {
                board.look(t, &Rules::default(), &[], &mut held, &[]);
            }
            let panel = (board.warnings(400, &held, &facts), crate::dismiss::unwarned(&facts, &[]));
            (held.iter().filter(|h| !h.muted).map(|h| (h.sort, h.cause.place())).collect::<Vec<_>>(), panel)
        };
        let (on, off) = (now(true), now(false));
        assert_eq!(on.0, [(Sort::Unplugged, 1), (Sort::Low, 1), (Sort::Worn, 1), (Sort::PowerOut, 2), (Sort::Worn, 2), (Sort::Silent, 3)]);
        assert_eq!(off.0, on.0[1..]);
        assert_eq!(off.1, on.1);
        // The switch for the whole kind goes first.
        let rules = Rules::default().without(Sort::Unplugged);
        assert!(rules.told_unplugged && !rules.tells(Sort::Unplugged) && rules.tells(Sort::Low));
    }

    /// A UPS tries itself for some seconds now and then, and apcupsd says that it runs on its battery meanwhile, as it
    /// does when the power is out. A laptop is told about sooner.
    #[test]
    fn a_ups_that_tries_itself_is_no_power_cut() {
        use crate::more::Battery;
        let run = |ups, seconds: u64| -> usize {
            let mut all = vec![Computer::default()];
            let mut set = |plugged| {
                all[0].more.battery = Some(Battery { charge: 97, plugged, health: None, ups, draining: !plugged });
                holding(&all, &[])
            };
            let (on, off) = (set(true), set(false));
            let mut w = Watch::default();
            (0..400).map(|t| w.check(t, if (100..100 + seconds).contains(&t) { &off } else { &on }, &[]).len()).sum()
        };
        assert_eq!([10, 13, 60].map(|s| run(false, s)), [0, 1, 1], "a laptop");
        assert_eq!([6, 15, 29, 31, 90].map(|s| run(true, s)), [0, 0, 0, 1, 1], "a UPS");
    }

    /// A worn battery is told once, and not again after a start of the meters or a wobble round the limit.
    #[test]
    fn a_worn_battery_is_told_once() {
        use crate::more::Battery;
        let mut all = vec![Computer::default()];
        let mut set = |health| {
            all[0].more.battery = Some(Battery { charge: 90, plugged: true, health, ups: false, draining: false });
            holding(&all, &[]).into_iter().filter(|h| !matches!(h.cause, Cause::Unplugged(..))).collect::<Vec<_>>()
        };
        assert!(set(None).is_empty() && set(Some(73)).is_empty() && set(Some(70)).iter().all(|h| h.nearly));
        let mut w = Watch::default();
        let worn = set(Some(69));
        assert_eq!([(0, WORN_FOR - 1), (WORN_FOR, WORN_FOR), (WORN_FOR + 1, WORN_FOR + 9 * DAY)].map(|(from, to)| awake(&mut w, from, to, &worn).len()), [0, 1, 0]);
        let kept = { w.touch(); w.to_keep(WORN_FOR + 9 * DAY, 1_800_000_000, &[]).unwrap() };
        let mut w = Watch::from_kept(&kept, 0, 1_800_003_600);
        for t in 0..5000 {
            assert!(w.check(t, &set(Some(if t / 700 % 2 == 0 { 70 } else { 69 })), &[]).is_empty(), "{t}");
        }
    }

    /// A service that stopped is told after a minute and once until it has run again; one that is started again
    /// within the minute, or whose state cannot be read, is not.
    #[test]
    fn a_stopped_service_is_told_once_until_it_runs_again() {
        use crate::watched::Watched;
        let mut all = vec![Computer::default(); 2];
        all[1].address = "nas:1".into();
        all[1].host = Some("nas".into());
        let mut set = |running| {
            all[1].more.watched = vec![Watched { name: "nginx".into(), running }, Watched { name: "backup.exe".into(), running: Some(true) }];
            (holding(&all, &[]), all.clone())
        };
        let ((up, _), (down, then), (hidden, _)) = (set(Some(true)), set(Some(false)), set(None));
        assert!(up.is_empty() && hidden.iter().all(|h| h.nearly));
        assert_eq!(down.iter().map(|h| words(&h.cause, &then)).collect::<Vec<_>>(), ["nas: nginx is not running."]);
        let mut w = Watch::default();
        let mut run = |span: std::ops::Range<u64>, now: &[Held]| span.map(|t| w.check(t, now, &[]).len()).sum::<usize>();
        assert_eq!(run(0..STOPPED_FOR - 1, &down) + run(59..70, &up) + run(70..500, &hidden), 0, "back within the minute, then not known");
        assert_eq!(run(500..559, &down), 0);
        assert_eq!(run(559..200_000, &down), 1);
        assert_eq!(run(200_000..210_000, &hidden) + run(210_000..220_000, &down), 0, "unknown is not over");
        assert_eq!(run(220_000..221_000, &up), 0);
        assert_eq!(run(221_000..230_000, &down), 1, "it ran again in between");
    }

    /// The first look after a sleep can still have the reading of before it. What had only begun then is not due for the time
    /// asleep, and what was told is not told again for it.
    #[test]
    fn a_sleep_makes_nothing_due() {
        use crate::watched::Target;
        let (night, wait) = (8 * HOUR, 120);
        let causes = [
            Cause::Out(0, "pc".into(), Target::Internet, String::new()),
            Cause::Stopped(0, "pc".into(), "Backup".into()),
            Cause::Unguarded(0, "pc".into(), FIREWALL),
            Cause::Full(0, "pc".into(), "C:".into()),
            Cause::Raid(0, "pc".into(), "md0".into()),
        ];
        for cause in causes {
            let now = [held(cause.clone(), wait, 0)];
            let mut w = Watch::default();
            assert!(awake(&mut w, 0, 20, &now).is_empty(), "{cause:?}");
            // Still so after the night: told once the rest of its time has passed, with the time awake.
            let said: Vec<(u64, u64)> = (0..300).flat_map(|t| w.check(20 + night + t, &now, &[]).into_iter().map(move |h| (t, h.lasted))).collect();
            assert_eq!(said, [(wait - 20, wait)], "{cause:?}");
            // A second night, once it was told.
            let day = 20 + 2 * night + 300;
            if cause.again().is_none() {
                assert!((0..300).all(|t| w.check(day + t, &now, &[]).is_empty()), "{cause:?}");
            }
            // Over with the first look after it: nothing was ever told.
            let mut w = Watch::default();
            assert!(awake(&mut w, 0, 20, &now).is_empty());
            assert!(w.check(20 + night, &now, &[]).is_empty() && w.standing(20 + night, &now, 0).is_empty() && (1..2000).all(|t| w.check(20 + night + t, &[], &[]).is_empty()), "{cause:?}");
        }
    }

    /// A printer that sleeps and wakes by turns is told once an hour at most.
    #[test]
    fn a_device_that_comes_and_goes_is_told_once_an_hour_at_most() {
        use crate::watched::{Reach, Target};
        let reach = |answer| vec![Reach { target: Target::Device, name: "Printer".into(), answer, ms: None, lost: None }];
        let mut all = vec![Computer::default()];
        for turn in [180, 700, 1500, 3000] {
            let mut w = Watch::default();
            let mut told = Vec::new();
            for t in 0..DAY {
                all[0].more.reach = reach(if t / turn % 2 == 0 { Answer::Yes } else { Answer::Out });
                if !w.check(t, &holding(&all, &[]), &[]).is_empty() {
                    told.push(t);
                }
            }
            assert!(!told.is_empty() && told.windows(2).all(|p| p[1] - p[0] >= HOUR), "{turn}: {told:?}");
        }
        all[0].more.reach = reach(Answer::Out);
        let now = holding(&all, &[]);
        let mut w = Watch::default();
        assert_eq!([(0, OUT_FOR - 1), (OUT_FOR, OUT_FOR), (OUT_FOR + 1, 30 * DAY)].map(|(from, to)| awake(&mut w, from, to, &now).len()), [0, 1, 0]);
        assert!(say(&Held { lasted: OUT_FOR, ..now[0].clone() }, None).ends_with(": Printer has not answered for 3 minutes."));
    }

    /// What gives no answer is told once, and the triangle's words go on with the time. An answer in between begins it again, and
    /// the time asleep does not count.
    #[test]
    fn what_does_not_answer_stands_with_the_real_time() {
        use crate::watched::{Reach, Target};
        let mut all = vec![Computer::default()];
        let mut w = Watch::default();
        let mut at = 0;
        let mut look = |answer, seconds: u64, pause: u64| -> Vec<String> {
            all[0].more.reach = [(Target::Router, ""), (Target::Device, "Printer")].map(|(target, name)| Reach { target, name: name.into(), answer, ms: None, lost: None }).into();
            let facts = by_first(&all, &[], Rules::default());
            let now = causes(&facts);
            at += pause;
            let told: Vec<Held> = (0..seconds).flat_map(|s| w.check(at + s, &now, &[])).collect();
            at += seconds;
            told.iter().chain(&w.standing(at - 1, &now, 0)).map(|h| say(h, facts.first()).split_once(": ").unwrap().1.to_string()).collect()
        };
        let both = |time: &str| ["the router", "Printer"].map(|what| format!("{what} has not answered for {time}."));
        assert_eq!(look(Answer::Out, OUT_FOR + 1, 0), [both("3 minutes"), both("3 minutes")].concat());
        assert_eq!(look(Answer::Out, 8 * HOUR, 0), both("8 hours 3 minutes"));
        assert!(look(Answer::Yes, 300, 0).is_empty());
        assert_eq!(look(Answer::Out, 30, 0), both("1 minute"), "back after a short pause, which is the same trouble: the time is the real one");
        assert_eq!(look(Answer::Out, 211, 0), both("5 minutes"));
        assert_eq!(look(Answer::Out, 61, 8 * HOUR), both("6 minutes"), "asleep in between");
    }

    /// Antivirus and firewall off are told, BitLocker never, and what is unknown is neither told nor fine.
    #[test]
    fn protection_that_is_off_is_told() {
        use crate::watched::Protection;
        let mut all = vec![Computer::default()];
        let mut set = |antivirus, firewall| {
            all[0].more.protection = Some(Protection { antivirus, firewall, bitlocker: Guard::Off });
            let now = holding(&all, &[]);
            let said: Vec<String> = now.iter().filter(|h| !h.nearly).map(|h| words(&h.cause, &all)).collect();
            (now, said)
        };
        assert!(set(Guard::On, Guard::On).0.is_empty());
        assert!(set(Guard::Unknown, Guard::Unknown).1.is_empty());
        let me = |t: &str| format!("{}: {t}", tr("This computer"));
        let (off, said) = set(Guard::Off, Guard::Off);
        assert_eq!(said, [me("the antivirus is off."), me("the firewall is off.")]);
        let (weak, said) = set(Guard::Weak, Guard::On);
        assert_eq!(said, [me("Windows says that the antivirus needs attention. Open Windows Security there to see why.")]);
        let mut w = Watch::default();
        let mut looks = |stretches: [(u64, u64); 3], now: &[Held]| stretches.map(|(from, to)| awake(&mut w, from, to, now).len());
        assert_eq!(looks([(0, UNGUARDED_FOR - 1), (UNGUARDED_FOR, UNGUARDED_FOR), (UNGUARDED_FOR + 1, 9 * DAY)], &weak), [0, 1, 0]);
        let then = 9 * DAY + 1;
        assert_eq!(looks([(then, then), (then + 1, then + UNGUARDED_FOR), (then + UNGUARDED_FOR + 1, 20 * DAY)], &off), [1, 1, 0], "worse at once, then the firewall");
    }

    /// Every kind of trouble there is, on one computer, and one that is silent.
    fn all_in_trouble() -> Vec<Computer> {
        use crate::more::{Battery, Container};
        use crate::watched::{Protection, Reach, Watched};
        let mut all = vec![Computer::default(); 3];
        let c = &mut all[0];
        c.cpu_heat = Some(("99\u{b0}C".into(), 1.0));
        c.celsius = [Some(99.0), Some(60.0)];
        c.drives.drives = vec![Drive { name: "C:".into(), total: 1000 << 30, free: 5 << 30 }];
        c.drives.disks = vec![Disk { name: "WD Red".into(), health: Health::Warning, tag: 0 }];
        c.drives.arrays = vec![Disk { name: "md0".into(), health: Health::Bad, tag: 0 }];
        c.more.containers = vec![Container { name: "web".into(), standing: Standing::Failed }];
        c.more.battery = Some(Battery { charge: 9, plugged: false, health: Some(50), ups: false, draining: true });
        c.more.watched = vec![Watched { name: "nginx".into(), running: Some(false) }];
        c.more.reach = vec![Reach { target: Target::Router, name: String::new(), answer: Answer::Out, ms: None, lost: None }];
        c.more.protection = Some(Protection { antivirus: Guard::Off, firewall: Guard::Off, bitlocker: Guard::Off });
        all[1].address = "nas:1".into();
        all[2].address = "server:1".into();
        all[2].more.battery = Some(Battery { charge: 90, plugged: false, health: None, ups: true, draining: true });
        all
    }

    /// Each kind is told while it is ticked, and gives nothing without its tick: no notice, no triangle, and no
    /// line on the phone, which goes by the same causes.
    #[test]
    fn a_kind_without_its_tick_is_not_told() {
        let all = all_in_trouble();
        let kinds = |rules: Rules| -> Vec<(u64, bool)> {
            let now = causes(&by_first(&all, &[true, false], rules));
            // Unplugged is told at the change, so it was plugged in before.
            let before: Vec<Held> = now.iter().map(|h| Held { nearly: h.cause.kind() == Kind::Event, ..h.clone() }).filter(|h| h.nearly).collect();
            let mut w = Watch::default();
            assert!(w.check(0, &before, &[]).is_empty());
            let told: Vec<Held> = (1..1000).flat_map(|t| w.check(t, &now, &[])).collect();
            let stands: Vec<u64> = w.standing(1000, &now, 0).iter().map(|h| h.key).collect();
            told.iter().map(|h| (h.key, stands.contains(&h.key))).collect()
        };
        let every = kinds(Rules::default());
        assert_eq!(every.len(), 15, "a drive by both limits, a disk, a RAID, two parts of the protection, and the rest: {every:?}");
        assert_eq!(every.iter().filter(|k| !k.1).count(), 2, "the triangle stands for all but the two that were unplugged");
        let gone: Vec<usize> = Sort::ALL.iter().map(|(sort, _)| every.len() - kinds(Rules::default().without(*sort)).len()).collect();
        assert_eq!(gone, [1, 2, 2, 1, 1, 1, 1, 1, 1, 1, 1, 2]);
        assert!(kinds(Rules { off: 0xfff, ..Default::default() }).is_empty());
    }

    /// Each figure is obeyed, and the words name it.
    #[test]
    fn each_figure_is_obeyed() {
        let all = all_in_trouble();
        let at = |rules: Rules, find: &dyn Fn(&Cause) -> bool| -> Option<(u64, String)> {
            let facts = by_first(&all, &[true, false], rules);
            causes(&facts).into_iter().find(|h| find(&h.cause) && !h.nearly).map(|h| (h.wait, say(&h, facts.get(h.cause.place()))))
        };
        let first = Rules::default();
        let silent = |c: &Cause| matches!(c, Cause::Silent(..));
        assert_eq!(at(first, &silent), Some((300, "nas:1 has not answered for 5 minutes.".into())));
        assert_eq!(at(Rules { silent: 5400, ..first }, &silent), Some((5400, "nas:1 has not answered for 1 hour 30 minutes.".into())));
        let out = |c: &Cause| matches!(c, Cause::Out(..));
        assert_eq!(at(first, &out).unwrap().0, OUT_FOR);
        let sooner = at(Rules { out: 60, ..first }, &out).unwrap();
        assert!(sooner.0 == 0 && sooner.1.ends_with(": the router has not answered for 1 minute."), "{sooner:?}");
        let outside = |at: &str| say_after(&Cause::Out(0, "pc".into(), Target::Internet, at.into()), OUT_FOR, None);
        assert_eq!([outside(""), outside("192.0.2.53")], ["pc: the internet has not answered for 3 minutes.", "pc: 192.0.2.53 has not answered for 3 minutes."]);
        let stopped = |c: &Cause| matches!(c, Cause::Stopped(..));
        assert_eq!([first, Rules { stopped: 600, ..first }].map(|r| at(r, &stopped).unwrap().0), [STOPPED_FOR, 600]);
        let power = |c: &Cause| matches!(c, Cause::Unplugged(2, _));
        assert_eq!([first, Rules { power_out: 90, ..first }].map(|r| at(r, &power).unwrap().0), [30, 90]);
        let low = |c: &Cause| matches!(c, Cause::Low(..));
        assert_eq!([20, 9, 8, 0].map(|low_at| at(Rules { low: low_at, ..first }, &low).is_some()), [true, true, false, false]);
        let worn = |c: &Cause| matches!(c, Cause::Worn(..));
        assert_eq!([70, 51, 50].map(|worn_at| at(Rules { worn: worn_at, ..first }, &worn).is_some()), [true, true, false]);
        let hot = |part: &'static str| move |c: &Cause| matches!(c, Cause::Hot(_, _, p) if *p == part);
        assert!(at(first, &hot("CPU")).is_some() && at(first, &hot("GPU")).is_none(), "by the chips' own limits");
        let typed = |hot| Rules { hot: Some(hot), ..first };
        assert!(at(typed(60.0), &hot("GPU")).is_some() && at(typed(60.5), &hot("GPU")).is_none() && at(typed(100.0), &hot("CPU")).is_none());
    }

    /// The words give the time that has really passed, and so they do not say "at least". The first
    /// notice and each repeat give the time without an answer, whatever the waiting time is, and the triangle's words
    /// do so at any moment. A laptop that was on its battery has its last charge there too.
    #[test]
    fn a_silent_computer_is_told_with_the_real_time() {
        use crate::warn::Heard;
        let computers = [Computer::default(), Computer { host: Some("laptop".into()), address: "laptop:1".into(), ..Default::default() }];
        let battery = |plugged| Some(crate::more::Battery { charge: 34, plugged, health: None, ups: false, draining: !plugged });
        let run = |minutes: u64, last| -> Vec<String> {
            let rules = Rules { silent: minutes * 60, ..Default::default() };
            let (mut heard, mut w) = (Heard::default(), Watch::default());
            let mut said = Vec::new();
            for t in 0..5 * HOUR {
                let silent = heard.look(t, &[(Some("laptop:1".into()), (t <= 10).then_some(last))]);
                let facts = facts_by(&computers, &silent, rules);
                let now = causes(&facts);
                said.extend(w.check(t, &now, &[]).iter().map(|h| say(h, facts.get(1))));
                if t == 4 * HOUR + 600 {
                    said.push(format!("triangle: {}", w.standing(t, &now, 0).iter().map(|h| say(h, facts.get(1))).collect::<String>()));
                }
            }
            said
        };
        let line = |time: &str| format!("laptop has not answered for {time}. Its battery was at 34% when it last answered.");
        let times = ["5 minutes", "1 hour 5 minutes", "2 hours 5 minutes", "3 hours 5 minutes", "4 hours 5 minutes"].map(line);
        assert_eq!(run(5, battery(false)), [&times[..], &[format!("triangle: {}", line("4 hours 9 minutes"))]].concat());
        let plain = |time: &str| format!("laptop has not answered for {time}.");
        assert_eq!(run(45, battery(true)), ["45 minutes", "1 hour 45 minutes", "2 hours 45 minutes", "3 hours 45 minutes"].map(plain).into_iter().chain([format!("triangle: {}", plain("4 hours 9 minutes")), plain("4 hours 45 minutes")]).collect::<Vec<_>>());
        for language in crate::lang::Lang::ALL {
            let time = crate::warn::time_in(language, 3 * HOUR + 600);
            let said = language.fill("{0} has not answered for {1}. Its battery was at {2}% when it last answered.", &[&"h".repeat(63), &time, &34]);
            assert!(said.contains(&time) && said.contains("34") && said.encode_utf16().count() <= ROOM, "{said}");
        }
    }

    /// A laptop on a charger that gives too little is told that its battery is
    /// low, and is not unplugged.
    #[test]
    fn a_battery_that_runs_down_beside_its_charger_is_told_when_low() {
        use crate::more::Battery;
        let mut all = vec![Computer::default()];
        let mut said = |charge, draining| -> Vec<String> {
            all[0].more.battery = Some(Battery { charge, plugged: true, health: None, ups: false, draining });
            holding(&all, &[]).iter().filter(|h| !h.nearly).map(|h| words(&h.cause, &all)).collect()
        };
        assert_eq!(said(20, true), [format!("{}: the battery is at 20% and not charging.", tr("This computer"))]);
        assert!(said(21, true).is_empty() && said(5, false).is_empty());
    }

    /// Every new notice fits what Windows shows of one, in every language, with the longest names there can be.
    #[test]
    fn the_new_notices_are_short_enough() {
        let (host, name) = ("h".repeat(63), "n".repeat(64));
        for text in [
            "{0}: {1} is not running.",
            "{0}: the router has not answered for {1}.",
            "{0}: the internet has not answered for {1}.",
            "{0}: {1} has not answered for {2}.",
            "{0}: the antivirus is off.",
            "{0}: the firewall is off.",
            "{0}: Windows says that the antivirus needs attention. Open Windows Security there to see why.",
        ] {
            for language in crate::lang::Lang::ALL {
                let said = language.fill(text, &[&host, &name, &crate::warn::time_in(language, 999 * 60)]);
                assert!(said.encode_utf16().count() <= ROOM && (language == crate::lang::Lang::En || said != crate::lang::Lang::En.fill(text, &[&host, &name, &crate::warn::time_in(crate::lang::Lang::En, 999 * 60)])), "{said}");
            }
        }
    }

    /// One test for the waiting notices, which are shared by the whole program.
    #[test]
    fn waiting_notices_go_out_as_one() {
        let start = Instant::now();
        tell(vec!["a".into(), "b".into()]);
        tell(vec![]);
        assert_eq!(take(start).as_deref(), Some("a\nb"));
        assert_eq!(take(start + NEXT_AFTER), None);
        // More than a notice holds goes out in several, ten seconds apart, and nothing is cut off.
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
        // A notice the icon could not show goes out first when it can.
        tell(vec!["later".into()]);
        give_back("first\nsecond");
        assert_eq!(take(at).as_deref(), Some("first\nsecond\nlater"));
        // With no icon for months nothing piles up, and the newest are there when it is back.
        for i in 0..500 {
            tell(vec![format!("line {i}")]);
            give_back("given back");
        }
        let waits = std::mem::take(&mut WAITING.lock().unwrap().0);
        assert_eq!((waits.len(), waits.last().map(String::as_str)), (crate::phone::MOST_WAITING, Some("line 499")));
    }

    /// Two computers with one name are two causes, each told with its own figures.
    #[test]
    fn two_computers_with_one_name_are_told_apart() {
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
        assert_eq!(awake(&mut w, 0, SILENT_FOR, &first).len(), 1);
        let second = silent(holding(&all, &[false, true]));
        assert_eq!(awake(&mut w, SILENT_FOR + 10, 2 * SILENT_FOR + 10, &second).len(), 1, "the other one is told too");
    }
}
