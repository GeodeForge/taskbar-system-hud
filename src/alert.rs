//! Windows notices when something needs a look: a listed
//! computer that has stopped answering, a drive that is nearly full or a disk that reports a problem, and a temperature
//! that stays red. The notice comes from the icon by the clock, without a sound, and Windows' do-not-disturb holds it
//! back as it does others.
//!
//! On by default: each cause is rare, and the reason to watch several computers is to hear when one is in trouble.
//! A cause is told at most once an hour, so a computer that comes and goes does not nag. A computer that never
//! answered since the meters started is not told about: its tile already shows its address, and it may simply be off.

use crate::lang::{fill, tr};
use crate::paint::Computer;
use crate::{read_number, save_number, Name, OWN_KEY};
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

pub const ON_NAME: Name = name!("Alerts");
/// How long a cause holds before it is told about, in seconds.
pub const SILENT_FOR: u64 = 300;
pub const HOT_FOR: u64 = 180;
pub const FULL_FOR: u64 = 60;
/// The least time between two notices of one cause.
pub const AGAIN_AFTER: u64 = 3600;

pub fn on() -> bool {
    read_number(OWN_KEY, ON_NAME).is_none_or(|v| v != 0)
}

pub fn save_on(on: bool) -> bool {
    save_number(ON_NAME, on as u32)
}

/// Something that needs a look, and whose: a computer by its place (0 for this one, k + 1 for listed computer k) and
/// the name it is shown by. Two computers that share a name are two causes (review034 F3).
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub enum Cause {
    Silent(usize, String),
    Full(usize, String, String),
    Ailing(usize, String, String),
    Hot(usize, String, &'static str),
}

/// When each cause began to hold, and when each was last told.
#[derive(Default)]
pub struct Watch {
    since: HashMap<Cause, u64>,
    told: HashMap<Cause, u64>,
}

impl Watch {
    /// Called once a second with the causes that hold now, each with how long it has to hold before it is told,
    /// and the time in seconds. Gives back those to tell about now.
    pub fn check(&mut self, now: u64, holding: &[(Cause, u64)]) -> Vec<Cause> {
        self.since.retain(|c, _| holding.iter().any(|(h, _)| h == c));
        let mut tell = Vec::new();
        for (cause, wait) in holding {
            let since = *self.since.entry(cause.clone()).or_insert(now);
            let quiet = self.told.get(cause).is_none_or(|t| now.saturating_sub(*t) >= AGAIN_AFTER);
            if now.saturating_sub(since) >= *wait && quiet {
                self.told.insert(cause.clone(), now);
                tell.push(cause.clone());
            }
        }
        tell
    }
}

/// The causes that hold now. `computers` is this computer, then each listed one; `silent` says, for each listed one,
/// that it has an address, answered since the meters started (or since its address changed), and gives no answer now.
/// A temperature counts as red at the top of its scale (heat::warmth 1, within 3 degrees of its limit).
pub fn holding(computers: &[Computer], silent: &[bool]) -> Vec<(Cause, u64)> {
    let mut found = Vec::new();
    for (i, c) in computers.iter().enumerate() {
        let name = if i == 0 { tr("This computer").to_string() } else { c.label() };
        if i > 0 && silent.get(i - 1).copied().unwrap_or(false) {
            found.push((Cause::Silent(i, name.clone()), SILENT_FOR));
            continue;
        }
        for d in c.drives.drives.iter().filter(|d| d.nearly_full()) {
            found.push((Cause::Full(i, name.clone(), d.name.clone()), FULL_FOR));
        }
        for d in c.drives.ailing() {
            found.push((Cause::Ailing(i, name.clone(), d.name.clone()), 0));
        }
        for (part, heat) in [("CPU", &c.cpu_heat), ("GPU", &c.gpu_heat)] {
            if heat.as_ref().is_some_and(|(_, warmth)| *warmth >= 1.0) {
                found.push((Cause::Hot(i, name.clone(), part), HOT_FOR));
            }
        }
    }
    found
}

/// What a notice says about a cause, in the window's language, with the figures it has now.
pub fn words(cause: &Cause, computers: &[Computer]) -> String {
    match cause {
        Cause::Silent(_, name) => fill("{0} has not answered for 5 minutes.", &[name]),
        Cause::Full(at, name, drive) => {
            let d = computers.get(*at).and_then(|c| c.drives.drives.iter().find(|d| &d.name == drive));
            let (free, part) = d.map_or((String::new(), 0.0), |d| (crate::sample::fmt_total(d.free), d.free_percent()));
            fill("{0}: drive {1} is nearly full, {2} free ({3}%).", &[name, drive, &free, &format!("{part:.0}")])
        }
        Cause::Ailing(_, name, disk) => fill("{0}: the disk {1} reports a problem with its health.", &[name, disk]),
        Cause::Hot(at, name, part) => {
            let c = computers.get(*at);
            let heat = c.and_then(|c| if *part == "CPU" { c.cpu_heat.as_ref() } else { c.gpu_heat.as_ref() }).map(|h| h.0.clone()).unwrap_or_default();
            fill("{0}: the {1} has been at {2} for 3 minutes.", &[name, part, &heat])
        }
    }
}

/// Notices waiting for the icon by the clock, which runs on another thread, and when the last one went out.
static WAITING: Mutex<(Vec<String>, Option<Instant>)> = Mutex::new((Vec::new(), None));
/// What a notice holds: Windows keeps 255 characters of its text (szInfo, 256 with the end).
pub const ROOM: usize = 255;
/// The least time between two notices, so that one is read before the next takes its place.
pub const NEXT_AFTER: Duration = Duration::from_secs(10);

pub fn tell(lines: Vec<String>) {
    if !lines.is_empty() {
        WAITING.lock().unwrap().0.extend(lines);
    }
}

/// The notices to show now, in one, since Windows shows one notice at a time: as many lines as fit in its room, the
/// rest in the next one ten seconds later, so none is cut off (review034 F5).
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
pub fn give_back(text: &str) {
    let mut waiting = WAITING.lock().unwrap();
    let mut lines: Vec<String> = text.split('\n').map(str::to_string).collect();
    lines.append(&mut waiting.0);
    waiting.0 = lines;
    waiting.1 = None;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::drives::{Disk, Drive, Drives, Health};

    #[test]
    fn a_cause_is_told_once_it_has_held_and_not_again_within_the_hour() {
        let mut w = Watch::default();
        let nas = Cause::Silent(1, "nas".into());
        let held = [(nas.clone(), SILENT_FOR)];
        assert!(w.check(1000, &held).is_empty());
        assert!(w.check(1000 + SILENT_FOR - 1, &held).is_empty());
        assert_eq!(w.check(1000 + SILENT_FOR, &held), [nas.clone()]);
        assert!(w.check(1000 + SILENT_FOR + 1, &held).is_empty(), "told once");
        // It answers again, then goes quiet again within the hour: not told again.
        assert!(w.check(2000, &[]).is_empty());
        assert!(w.check(2000 + SILENT_FOR + 10, &held).is_empty() && w.check(2400 + SILENT_FOR, &held).is_empty());
        // An hour after it was told, and held long enough again: told again.
        let later = 1000 + SILENT_FOR + AGAIN_AFTER;
        assert_eq!(w.check(later, &held), [nas.clone()]);
        // A cause that stops holding before its time is not told.
        let mut w = Watch::default();
        let hot = Cause::Hot(0, "This computer".into(), "CPU");
        assert!(w.check(0, &[(hot.clone(), HOT_FOR)]).is_empty());
        assert!(w.check(HOT_FOR - 1, &[]).is_empty());
        assert!(w.check(HOT_FOR, &[(hot.clone(), HOT_FOR)]).is_empty(), "its time began again");
        assert_eq!(w.check(2 * HOT_FOR, &[(hot.clone(), HOT_FOR)]), [hot]);
    }

    fn computers() -> Vec<Computer> {
        let mut all = vec![Computer::default(); 3];
        all[0].cpu.push(Some(5.0));
        all[0].cpu_heat = Some(("99\u{b0}C".into(), 1.0));
        all[0].gpu_heat = Some(("60\u{b0}C".into(), 0.5));
        all[0].drives = Drives { drives: vec![Drive { name: "C:".into(), total: 1000, free: 50 }, Drive { name: "D:".into(), total: 1000, free: 500 }], disks: vec![] };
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
        let causes: Vec<&Cause> = found.iter().map(|f| &f.0).collect();
        assert_eq!(causes, [
            &Cause::Full(0, "This computer".into(), "C:".into()),
            &Cause::Hot(0, "This computer".into(), "CPU"),
            &Cause::Silent(1, "nas".into()),
            &Cause::Ailing(2, "pi".into(), "WD Red".into()),
        ]);
        assert!(!holding(&all, &[false, false]).iter().any(|f| matches!(f.0, Cause::Silent(..))));
        let said = words(&Cause::Full(0, "This computer".into(), "C:".into()), &all);
        assert!(said.starts_with("This computer: drive C: is nearly full,") && said.ends_with("(5%)."), "{said}");
        assert_eq!(words(&Cause::Hot(0, "This computer".into(), "CPU"), &all), "This computer: the CPU has been at 99\u{b0}C for 3 minutes.");
        assert_eq!(words(&Cause::Silent(1, "nas".into()), &all), "nas has not answered for 5 minutes.");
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
        for (i, free) in [(1, 500), (2, 30)] {
            all[i].host = Some("raspberrypi".into());
            all[i].cpu.push(Some(1.0));
            all[i].drives = Drives { drives: vec![Drive { name: "/".into(), total: 1000, free }], disks: vec![] };
        }
        let found = holding(&all, &[false, false]);
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(words(&found[0].0, &all).ends_with("(3%)."), "{}", words(&found[0].0, &all));
        let silent = |found: Vec<(Cause, u64)>| -> Vec<(Cause, u64)> { found.into_iter().filter(|f| matches!(f.0, Cause::Silent(..))).collect() };
        let mut w = Watch::default();
        let first = silent(holding(&all, &[true, false]));
        assert_eq!(w.check(0, &first).len(), 0);
        assert_eq!(w.check(SILENT_FOR, &first).len(), 1);
        let second = silent(holding(&all, &[false, true]));
        w.check(SILENT_FOR + 10, &second);
        assert_eq!(w.check(2 * SILENT_FOR + 10, &second).len(), 1, "the other one is told too");
    }
}
