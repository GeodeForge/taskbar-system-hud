//! What a person has dismissed in the panel, and the warnings that are left there.
//!
//! A dismissal is of a cause (alert.rs) and holds for as long as that trouble lasts, over a restart too: no notice, no
//! triangle, no line in the panel and none on the phone. It ends when the trouble gets worse, when it is over and begins
//! again, or when its kind is switched off (warn.rs), so that a kind that is switched on again shows all there is. The
//! readings ask `Board` once a second and mark the dismissed causes as `hushed`; everything else goes by that mark.
//! There is none on Linux: its web page changes nothing and asks for no sign-in.

use crate::alert::{causes, Cause, Facts, Held};
use crate::lang::fill;
use crate::more::Standing;
use crate::warn::{time_alone, Rules, Sort};
use crate::Name;
use std::collections::{HashMap, HashSet};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// How bad a cause is at a moment: its level, and how much is left of what runs out, or how hot it is.
pub type Bad = (u8, u64);

/// Whether a trouble that was dismissed has become worse since, so that it is shown again:
/// - a drive or a low battery: half of what was left is gone too;
/// - a worn battery: it holds 10 points less;
/// - a temperature: it is 5 degrees higher, where it is known in degrees;
/// - a disk, a RAID, a container and protection: the next step, such as from "has a problem" to "is failing";
/// - a computer, a service or the network that is silent, stopped or out of reach, and the power that is out: never,
///   since there is nothing worse than that, and that it lasts is not worse.
fn worse(sort: Sort, then: Bad, now: Bad) -> bool {
    match sort {
        Sort::Drive | Sort::Low => now.1 < then.1 && now.1 * 2 <= then.1,
        Sort::Worn => now.1 + 10 <= then.1,
        Sort::Hot => then.1 > 0 && now.1 >= then.1 + 50,
        Sort::Disk | Sort::Container | Sort::Unguarded => now.0 > then.0,
        Sort::Silent | Sort::Unplugged | Sort::PowerOut | Sort::Stopped | Sort::Out => false,
    }
}

/// How long a trouble has to be gone before its dismissal ends, in seconds: longer than a wobble lasts, and no longer,
/// since what was repaired and fails again has to be told. Readings take a while after a start, a
/// temperature goes up and down by turns, and a container that keeps restarting runs for up to a minute in between. The
/// docs/alerts.md gives these times.
fn lingers(sort: Sort) -> i64 {
    match sort {
        Sort::Silent | Sort::PowerOut => 60,
        // Disks are read every ten minutes, and one reading can miss a disk: gone is what two of them miss. One that is read
        // as well ends it at once (`well`).
        Sort::Disk => 700,
        _ => 300,
    }
}

/// A cause that a line stands for: its key, whose it is, its kind, and how bad it was when the line was written.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct About {
    pub key: u64,
    pub owner: u64,
    pub sort: Sort,
    pub bad: Bad,
}

/// A line in the panel: its words, with the name in them apart, and the causes it stands for. A drive under both of its
/// limits is one line.
#[derive(Clone, Debug, PartialEq)]
pub struct Warning {
    before: String,
    name: String,
    after: String,
    about: Vec<About>,
}

impl Warning {
    pub fn text(&self) -> String {
        [self.before.as_str(), &self.name, &self.after].concat()
    }

    /// The words in the room there is. A name can have hundreds of letters, so it is what is cut, and never what is
    /// said of it.
    pub fn fitted(&self, fits: &dyn Fn(&str) -> bool) -> String {
        let with = |letters: usize| [self.before.as_str(), &crate::paint::cut(&self.name, letters), &self.after].concat();
        let (mut most, mut over) = (1, self.name.chars().count());
        if over < 2 || fits(&self.text()) {
            return self.text();
        }
        while over - most > 1 {
            let middle = (most + over) / 2;
            if fits(&with(middle)) {
                most = middle;
            } else {
                over = middle;
            }
        }
        with(most)
    }

    /// Whether two lines are about the same troubles, whatever their figures are by now.
    pub fn is(&self, other: &Warning) -> bool {
        self.about.iter().map(|a| a.key).eq(other.about.iter().map(|a| a.key))
    }

    #[cfg(test)]
    pub fn for_test(before: &str, name: &str, after: &str, key: u64) -> Warning {
        let about = vec![About { key, owner: 0, sort: Sort::Stopped, bad: (0, 0) }];
        Warning { before: before.into(), name: name.into(), after: after.into(), about }
    }
}

/// Stands where the name goes, until it is put in.
const HOLE: char = '\u{1}';

/// A cause in as few words as the panel has room for, the name apart. None for a laptop that is unplugged: it is told
/// once and is no warning.
fn short(h: &Held, f: &Facts) -> Option<(String, String)> {
    let battery = |b: crate::more::Battery| (crate::paint::battery_line(&b), String::new());
    let of = |text: &'static str, name: &str| (fill(text, &[&HOLE]), name.to_string());
    Some(match &h.cause {
        Cause::Silent(..) => (fill("No answer for {0}", &[&time_alone(f.silent?.seconds)]), String::new()),
        Cause::Full(_, _, name) | Cause::Room(_, _, name) => {
            let drive = f.drives.drives.iter().find(|d| &d.name == name)?;
            (fill("{1} free on {0}", &[&HOLE, &crate::sample::fmt_total(drive.free)]), name.clone())
        }
        Cause::Ailing(_, _, name) => of(if h.level > 0 { texts!("Disk {0} is failing") } else { texts!("Disk {0} has a problem") }, name),
        Cause::Raid(_, _, name) => of(if h.level > 0 { texts!("RAID {0} is not running") } else { texts!("RAID {0} is missing a disk") }, name),
        Cause::Container(_, _, name) => {
            let text = match f.more.containers.iter().find(|c| &c.name == name).map(|c| c.standing) {
                Some(Standing::Restarting) => texts!("{0} keeps restarting"),
                Some(Standing::Unhealthy) => texts!("{0} is not healthy"),
                _ => texts!("{0} stopped with an error"),
            };
            of(text, name)
        }
        Cause::Hot(_, _, part) => {
            let heat = if *part == "CPU" { f.cpu_heat } else { f.gpu_heat };
            (fill("{0} too hot: {1}", &[part, &heat.map_or("", |h| h.0.as_str())]), String::new())
        }
        Cause::Unplugged(..) => battery(f.more.battery.filter(|b| b.ups)?),
        Cause::Low(..) => battery(f.more.battery?),
        Cause::Worn(..) => (fill("Battery worn ({0}%)", &[&f.more.battery?.health?]), String::new()),
        Cause::Stopped(_, _, name) => of("{0}: not running", name),
        Cause::Out(_, _, target, name) => {
            let reach = f.more.reach.iter().find(|r| r.target == *target && &r.name == name)?;
            of("{0}: no answer", &crate::watched::target_name(reach))
        }
        Cause::Unguarded(_, _, part) => {
            let p = f.more.protection?;
            (crate::watched::guard_text(part, if *part == crate::watched::ANTIVIRUS { p.antivirus } else { p.firewall }), String::new())
        }
    })
}

/// A cause as a line of its own.
fn line(h: &Held, facts: &[Facts]) -> Option<Warning> {
    let (text, name) = facts.get(h.cause.place()).and_then(|f| short(h, f))?;
    let (before, after) = text.split_once(HOLE).unwrap_or((&text, ""));
    Some(Warning { before: before.into(), name, after: after.into(), about: vec![h.about()] })
}

/// What each computer's disks, RAIDs, containers and battery have wrong with them that is not among its red lines,
/// because its kind is switched off or it was dismissed: the panel says it in gray. The rest of what can
/// be wrong has a plain reading of its own there.
pub fn unwarned(facts: &[Facts], red: &[Vec<Warning>]) -> Vec<Vec<Warning>> {
    let all: Vec<Facts> = facts.iter().map(|f| Facts { rules: Rules { off: 0, ..f.rules }, ..f.clone() }).collect();
    let mut plain = vec![Vec::new(); facts.len()];
    for h in causes(&all).iter().filter(|h| !h.nearly && matches!(h.sort, Sort::Disk | Sort::Container | Sort::Worn)) {
        let at = h.cause.place();
        plain[at].extend(line(h, &all).filter(|w| !red.get(at).is_some_and(|red| red.iter().any(|r| r.is(w)))));
    }
    plain
}

#[derive(Clone, Debug, PartialEq)]
struct Dismissed {
    owner: u64,
    sort: Sort,
    /// How bad it was then.
    then: Bad,
    /// When it last held, or could not be known.
    last: i64,
    /// When it last held, or its computer gave no readings at all (`alert::goes_on`).
    held: i64,
    /// When it was last about as bad as `then`, or could not be known.
    as_bad: i64,
}

/// What the person has dismissed, and since when each cause holds.
#[derive(Default)]
pub struct Board {
    dismissed: HashMap<u64, Dismissed>,
    began: HashMap<u64, i64>,
    /// What got worse after it was dismissed, while it holds.
    worse: HashSet<u64>,
    changed: bool,
    /// When it was last asked.
    before: Option<i64>,
}

/// The dismissals kept from one start to the next.
const KEPT: usize = 100;
/// Where this account keeps them.
const DISMISSED: Name = name!("AlertsDismissed");

/// What was dismissed in the panel, with how bad it was shown there, and when the readings took it up, which they do
/// once a second.
static ASKED: Mutex<Vec<(About, Option<Instant>)>> = Mutex::new(Vec::new());
/// By then the panel has the readings that go without it.
const SETTLED: Duration = Duration::from_secs(1);

/// The person dismisses a line.
pub fn dismiss(w: &Warning) {
    ASKED.lock().unwrap().extend(w.about.iter().map(|a| (*a, None)));
}

/// Whether a line was dismissed a moment ago, so that it goes from the panel at once.
pub fn going(w: &Warning) -> bool {
    let asked = ASKED.lock().unwrap();
    w.about.iter().all(|a| asked.iter().any(|(b, taken)| b.key == a.key && taken.is_none_or(|at| at.elapsed() < SETTLED)))
}

/// What was dismissed since the last time.
pub fn take_asked() -> Vec<About> {
    let mut asked = ASKED.lock().unwrap();
    asked.retain(|(_, taken)| taken.is_none_or(|at| at.elapsed() < SETTLED));
    let new = asked.iter_mut().filter(|(_, taken)| taken.is_none());
    new.map(|(about, taken)| { *taken = Some(Instant::now()); *about }).collect()
}

impl Board {
    pub fn open(now: u64) -> Board {
        Board::from_kept(&crate::remote::read_long_text(DISMISSED).unwrap_or_default(), now)
    }

    pub fn keep(&mut self) {
        if let Some(text) = self.to_keep() {
            let _ = crate::remote::save_text(DISMISSED, &text);
        }
    }

    /// Called once a second with what holds now, what was just dismissed, and what nothing is known of now
    /// (`alert::not_known`), whose trouble is neither there nor over. Marks what is dismissed.
    pub fn look(&mut self, now: u64, rules: &Rules, asked: &[About], holding: &mut [Held], away: &[u64]) {
        let now = now as i64;
        let slept = crate::alert::slept(&mut self.before, now);
        self.began.values_mut().for_each(|began| *began += slept);
        self.dismissed.values_mut().for_each(|d| (d.last, d.held, d.as_bad) = (d.last + slept, d.held + slept, d.as_bad + slept));
        // Also one that does not hold in this very second: its computer may have missed an answer, and then the dismissal
        // waits for it as any other does; or it wobbles. If it is over, the dismissal ends with it.
        for a in asked {
            self.dismissed.insert(a.key, Dismissed { owner: a.owner, sort: a.sort, then: a.bad, last: now, held: now, as_bad: now });
            self.changed = true;
        }
        for h in holding.iter().filter(|h| h.still_true()) {
            let Some(d) = self.dismissed.get_mut(&h.key) else { continue };
            if !h.nearly && worse(h.sort, d.then, h.bad()) {
                self.dismissed.remove(&h.key);
                self.worse.insert(h.key);
                self.changed = true;
            } else {
                (d.last, d.held) = (now, now);
                // One that got better goes by that from then on, or it could get as bad again without a word. A temperature
                // goes up and down by nature.
                if h.nearly || h.sort == Sort::Hot || !worse(h.sort, h.bad(), d.then) {
                    d.as_bad = now;
                } else if now - d.as_bad > lingers(h.sort) {
                    (d.then, d.as_bad) = (h.bad(), now);
                    self.changed = true;
                }
            }
        }
        let before = self.dismissed.len();
        self.dismissed.retain(|key, d| {
            if crate::alert::goes_on(away, d.owner, *key, now, &mut d.held) {
                (d.last, d.as_bad) = (now, now);
            }
            rules.wants(d.sort) && now - d.last <= lingers(d.sort)
        });
        self.changed |= self.dismissed.len() != before;
        self.began.retain(|key, _| holding.iter().any(|h| h.key == *key && !h.nearly));
        for h in holding.iter().filter(|h| !h.nearly) {
            self.began.entry(h.key).or_insert(now);
        }
        self.worse.retain(|key| self.began.contains_key(key) && !self.dismissed.contains_key(key));
        self.mark(holding);
    }

    /// Ends the dismissals of disks and RAIDs that are well again (`alert::well`).
    pub fn well(&mut self, keys: &[u64]) {
        let before = self.dismissed.len();
        self.dismissed.retain(|key, _| !keys.contains(key));
        self.changed |= self.dismissed.len() != before;
    }

    /// Marks what is dismissed, and changes nothing.
    pub fn mark(&self, holding: &mut [Held]) {
        for h in holding {
            h.hushed = self.dismissed.contains_key(&h.key);
            h.worse = self.worse.contains(&h.key);
        }
    }

    /// The lines for each computer in the panel, a disk or a RAID first. A silence and a temperature are only called
    /// trouble once they have lasted as long as their notices wait, or the panel would flicker; the others stand there
    /// at once.
    pub fn warnings(&self, now: u64, holding: &[Held], facts: &[Facts]) -> Vec<Vec<Warning>> {
        let mut all: Vec<Vec<(Sort, Warning)>> = vec![Vec::new(); facts.len()];
        for h in holding.iter().filter(|h| !h.hushed && !h.nearly) {
            let lasted = self.began.get(&h.key).map_or(0, |b| now as i64 - b);
            if matches!(h.sort, Sort::Silent | Sort::Hot) && lasted < h.wait as i64 {
                continue;
            }
            let Some(one) = line(h, facts) else { continue };
            let mine = &mut all[h.cause.place()];
            // Two disks of one model have the same words and are two lines.
            match mine.iter_mut().find(|(sort, w)| *sort != Sort::Disk && w.text() == one.text()) {
                Some((_, w)) => w.about.extend(one.about),
                None => mine.push((h.sort, one)),
            }
        }
        for mine in &mut all {
            mine.sort_by_key(|(sort, _)| *sort != Sort::Disk);
        }
        all.into_iter().map(|mine| mine.into_iter().map(|w| w.1).collect()).collect()
    }

    /// What has changed since the last time, a line for each dismissal: whose, of which kind, and how bad it was. No
    /// name is in it.
    fn to_keep(&mut self) -> Option<String> {
        if !std::mem::take(&mut self.changed) {
            return None;
        }
        let word = |sort: Sort| Sort::ALL.iter().find(|a| a.0 == sort).map_or("", |a| a.1);
        let lines = self.dismissed.iter().take(KEPT).map(|(key, d)| format!("{key:x} {:x} {} {} {}", d.owner, word(d.sort), d.then.0, d.then.1));
        Some(lines.collect::<Vec<_>>().join("\n"))
    }

    fn from_kept(text: &str, now: u64) -> Board {
        let read = |line: &str| -> Option<(u64, Dismissed)> {
            let p: Vec<&str> = line.split_whitespace().collect();
            let [key, owner, sort, level, amount] = p[..] else { return None };
            let sort = Sort::ALL.iter().find(|a| a.1 == sort)?.0;
            let then = (level.parse().ok()?, amount.parse().ok()?);
            Some((u64::from_str_radix(key, 16).ok()?, Dismissed { owner: u64::from_str_radix(owner, 16).ok()?, sort, then, last: now as i64, held: now as i64, as_bad: now as i64 }))
        };
        Board { dismissed: text.lines().filter_map(read).take(KEPT).collect(), ..Default::default() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::alert::{facts_by, owner, say, Watch, AGAIN_AFTER, FULL_FOR, LOW_FOR};
    use crate::drives::{Disk, Drive, Health};
    use crate::more::{Battery, Container};
    use crate::paint::Computer;
    use crate::watched::{Answer, Guard, Protection, Reach, Target, Watched};

    const GB: u64 = 1 << 30;

    /// The readings' part of the program: what is told, what the triangles stand for, and the lines in the panel.
    struct Desk {
        board: Board,
        watch: Watch,
        at: u64,
        rules: Rules,
        silent: Option<u64>,
        away: bool,
    }

    /// What a stretch of time gave: the notices, and then the triangles and the panel's lines at its end.
    #[derive(Debug, PartialEq)]
    struct Shown {
        told: usize,
        triangles: usize,
        lines: Vec<String>,
    }

    impl Desk {
        fn new() -> Desk {
            Desk { board: Board::default(), watch: Watch::default(), at: 0, rules: Rules::default(), silent: None, away: false }
        }

        /// The next seconds with this computer and one other, of which `dismissed` names lines to dismiss at their start.
        /// A long stretch goes by in larger steps.
        fn run(&mut self, all: &[Computer], seconds: u64, dismissed: &str) -> Shown {
            let mut shown = Shown { told: 0, triangles: 0, lines: vec![] };
            let mut asked = Vec::new();
            let step = if seconds > 5000 { 20 } else { 1 };
            for second in (0..seconds).step_by(step) {
                self.at += step as u64;
                let quiet = [self.silent.map(|since| crate::warn::Quiet { seconds: self.at - since, charge: None })];
                let facts = facts_by(all, &quiet, self.rules);
                let mut now = causes(&facts);
                if second == 0 && !dismissed.is_empty() {
                    self.board.mark(&mut now);
                    let lines = self.board.warnings(self.at, &now, &facts).concat();
                    asked = lines.iter().filter(|w| w.text().contains(dismissed)).flat_map(|w| w.about.clone()).collect();
                    assert!(!asked.is_empty(), "no line {dismissed} in {lines:?}");
                }
                let away: Vec<u64> = (self.away || self.silent.is_some()).then(|| owner("nas:1")).into_iter().collect();
                let away = crate::alert::not_known(away, &facts);
                self.board.well(&crate::alert::well(&facts));
                self.board.look(self.at, &self.rules, &std::mem::take(&mut asked), &mut now, &away);
                shown.told += self.watch.check(self.at, &now, &away).iter().filter(|h| !say(h, facts.get(h.cause.place())).is_empty()).count();
                shown.triangles = self.watch.standing(self.at, &now, 0).len();
                shown.lines = self.board.warnings(self.at, &now, &facts).concat().iter().map(Warning::text).collect();
            }
            shown
        }

        /// The program ends and starts again.
        fn restart(&mut self) {
            self.board.changed = true;
            self.watch.touch();
            let (board, watch) = (self.board.to_keep().unwrap(), self.watch.to_keep(self.at, 1_800_000_000, &[]).unwrap());
            assert!(!board.contains("nas") && self.board.to_keep().is_none(), "{board}");
            (self.at, self.board, self.watch) = (0, Board::from_kept(&board, 0), Watch::from_kept(&watch, 0, 1_800_000_100));
        }
    }

    fn quiet() -> Shown {
        Shown { told: 0, triangles: 0, lines: vec![] }
    }

    fn shown(told: usize, line: &str) -> Shown {
        Shown { told, triangles: 1, lines: vec![line.into()] }
    }

    fn two() -> Vec<Computer> {
        let mut all = vec![Computer::default(); 2];
        all[1].address = "nas:1".into();
        all[1].host = Some("nas".into());
        all
    }

    /// The troubles that only a person's own meters can tell of, or none of them.
    fn theirs(ill: bool) -> Vec<Computer> {
        let mut all = two();
        let gate = if ill { Guard::Off } else { Guard::On };
        all[1].drives.disks = vec![Disk { name: "WD Red".into(), health: if ill { Health::Bad } else { Health::Good }, tag: 7 }];
        all[1].more.battery = Some(Battery { charge: 90, plugged: true, health: Some(if ill { 60 } else { 95 }), ups: false, draining: false });
        all[1].more.watched = vec![Watched { name: "backup".into(), running: Some(!ill) }];
        all[1].more.reach = vec![Reach { target: Target::Device, name: "tv".into(), answer: if ill { Answer::Out } else { Answer::Yes }, ms: None, lost: None }];
        all[1].more.protection = Some(Protection { antivirus: gate, firewall: Guard::On, bitlocker: Guard::On });
        all
    }

    /// What the service of that computer tells while nobody is signed in there.
    fn before_sign_in() -> Vec<Computer> {
        let mut all = two();
        all[1].more.blind = vec![crate::more::NOT_SIGNED_IN.into()];
        all[1].more.battery = Some(Battery { charge: 90, plugged: true, health: None, ups: false, draining: false });
        all
    }

    /// A dismissed trouble that got better for a good while and is as bad again comes back, over a restart too. One that is better
    /// for a moment does not.
    #[test]
    fn what_was_dismissed_comes_back_when_it_is_as_bad_again() {
        let mut all = two();
        let raid = |health| vec![Disk { name: "vault".into(), health, tag: 0 }];
        let drive = |free| vec![Drive { name: "D:".into(), total: 4000 * GB, free }];
        for (bad, better) in [((Health::Bad, 900 * GB), (Health::Warning, 900 * GB)), ((Health::Good, 40 * GB), (Health::Good, 400 * GB))] {
            let mut set = |now: (Health, u64)| {
                (all[1].drives.arrays, all[1].drives.drives) = (raid(now.0), drive(now.1));
                all.clone()
            };
            let what = if bad.0 == Health::Bad { "vault" } else { "D:" };
            let mut desk = Desk::new();
            assert!(desk.run(&set(bad), 100, "").told > 0);
            assert_eq!(desk.run(&set(bad), 100, what), quiet());
            assert_eq!(desk.run(&set(better), 100, ""), quiet());
            assert_eq!(desk.run(&set(bad), 1000, ""), quiet(), "better for a moment only");
            assert_eq!(desk.run(&set(better), 1500, ""), quiet());
            desk.restart();
            let back = desk.run(&set(bad), 100, "");
            assert!(back.told == 1 && back.triangles > 0 && !back.lines.is_empty(), "{what}: {back:?}");
        }
    }

    /// What a computer cannot tell while nobody is signed in there is neither there nor over. What was
    /// dismissed stays so and what was told is not told again; after sign-in, what is well is over.
    #[test]
    fn what_was_dismissed_stays_so_until_somebody_signs_in() {
        for dismissed in [true, false] {
            let mut desk = Desk::new();
            assert_eq!(desk.run(&theirs(true), 1500, "").told, 5);
            let lines = if dismissed { ["WD Red", "worn", "backup", "tv", "ntivirus"].map(|line| desk.run(&theirs(true), 1, line)).last().unwrap().lines.len() } else { 5 };
            assert_eq!(lines, if dismissed { 0 } else { 5 });
            assert_eq!(desk.run(&before_sign_in(), 4 * 3600, ""), quiet());
            let back = desk.run(&theirs(true), 2000, "");
            assert_eq!((back.told, back.lines.len()), (0, lines), "dismissed: {dismissed}");
            // Repaired while nobody could see it, and in trouble again later: a new one.
            assert_eq!(desk.run(&before_sign_in(), 3600, ""), quiet());
            assert_eq!(desk.run(&theirs(false), 1000, ""), quiet());
            let again = desk.run(&theirs(true), 4000, "");
            assert_eq!((again.told, again.lines.len()), (5, 5), "dismissed: {dismissed}");
        }
    }

    /// The troubles are gone from the lines while only the service answers, so the first line says that
    /// something is missing; once the meters answer it is gone.
    #[test]
    fn a_computer_that_only_its_service_speaks_for_says_that_something_is_missing() {
        let said = |all: &[Computer]| crate::paint::more_lines(&all[1].more, &[], &[]);
        let there = "Some readings are missing now.";
        assert_eq!(said(&before_sign_in()), [there, "Battery 90%, plugged in"]);
        assert!(!said(&theirs(true)).iter().any(|l| l == there));
    }

    /// What the service does tell counts: a drive that has room again, a plug, and that the computer answers.
    #[test]
    fn what_can_be_seen_before_sign_in_counts() {
        let room = |mut all: Vec<Computer>, free: u64| {
            all[1].drives.drives = vec![Drive { name: "D:".into(), total: 1000 * GB, free: free * GB }];
            all
        };
        let mut desk = Desk::new();
        assert_eq!(desk.run(&room(two(), 80), 100, "").told, 1);
        assert_eq!(desk.run(&room(two(), 80), 1, "D:"), quiet());
        // A drive that is not there may only be locked until then.
        assert_eq!(desk.run(&before_sign_in(), 3600, ""), quiet());
        assert_eq!(desk.run(&room(before_sign_in(), 80), 100, ""), quiet());
        assert_eq!(desk.run(&room(before_sign_in(), 500), 310, ""), quiet());
        assert_eq!(desk.run(&room(before_sign_in(), 80), 100, "").lines.len(), 1, "it was over, and is there again");
        // It was silent, and its service answers.
        let mut desk = Desk::new();
        desk.silent = Some(0);
        assert_eq!(desk.run(&two(), 400, "").lines.len(), 1);
        assert_eq!(desk.run(&two(), 1, "No answer"), quiet());
        desk.silent = None;
        assert_eq!(desk.run(&before_sign_in(), 70, ""), quiet());
        desk.silent = Some(desk.at);
        assert_eq!(desk.run(&two(), 400, "").lines.len(), 1, "silent once more");
    }

    /// Nobody signs in for weeks: after a month a trouble is let go. A computer that gives no answer keeps it, as before,
    /// and so does one that somebody signs in on now and then.
    #[test]
    fn a_trouble_that_nobody_could_see_for_a_month_is_let_go() {
        const DAY: u64 = 86_400;
        let after = |days: u64, away: bool, between: bool| {
            let mut desk = Desk::new();
            desk.run(&theirs(true), 1500, "");
            desk.run(&theirs(true), 1, "backup");
            desk.away = away;
            for day in 0..days {
                desk.run(&if away { two() } else { before_sign_in() }, DAY, "");
                if between && day == 20 {
                    desk.run(&theirs(true), 60, "");
                }
            }
            desk.away = false;
            let back = desk.run(&theirs(true), 60, "");
            back.lines.iter().any(|l| l.contains("backup"))
        };
        assert!(!after(29, false, false));
        assert!(after(31, false, false));
        assert!(!after(31, false, true));
        assert!(!after(31, true, false));
    }

    /// A dismissed warning is quiet for as long as it lasts, over restarts and while its computer is away. It is
    /// back when it gets worse, and when it is over and begins again.
    #[test]
    fn a_dismissed_warning_is_quiet_until_it_is_worse_or_new() {
        let mut all = two();
        let drive = |free| vec![Drive { name: "D:".into(), total: 100 * GB, free: free * GB }];
        all[1].drives.drives = drive(14);
        all[1].drives.limits = crate::drives::Limits { percent: 15, gb: 0, both: false };
        let mut desk = Desk::new();
        assert_eq!(desk.run(&all, 100, ""), shown(1, "14.0 GB free on D:"));
        assert_eq!(desk.run(&all, 3 * AGAIN_AFTER, "D:"), quiet());
        desk.restart();
        assert_eq!(desk.run(&two(), 30, ""), quiet(), "nothing has answered yet");
        assert_eq!(desk.run(&all, 2 * AGAIN_AFTER, ""), quiet());
        desk.away = true;
        assert_eq!(desk.run(&two(), 9 * AGAIN_AFTER, ""), quiet());
        desk.away = false;
        // A little less room, a little more, and just over the limit and back.
        for free in [8, 14, 16, 14, 8] {
            all[1].drives.drives = drive(free);
            assert_eq!(desk.run(&all, 2000, ""), quiet(), "{free}");
        }
        all[1].drives.drives = drive(7);
        assert_eq!(desk.run(&all, 1, ""), shown(1, "7.0 GB free on D:"), "half of what was left, so at once");
        assert_eq!(desk.run(&all, 500, "D:"), quiet());
        // Room made for a moment is not over; for longer it is.
        all[1].drives.drives = drive(60);
        assert_eq!(desk.run(&all, 290, ""), quiet());
        all[1].drives.drives = drive(7);
        assert_eq!(desk.run(&all, 500, ""), quiet());
        all[1].drives.drives = drive(60);
        assert_eq!(desk.run(&all, 700, ""), quiet());
        desk.restart();
        all[1].drives.drives = drive(14);
        assert_eq!(desk.run(&all, FULL_FOR + 1, ""), shown(1, "14.0 GB free on D:"), "a new one, told after its time");
    }

    /// What was dismissed and got worse while the meters did not run is told at the first look, and once.
    #[test]
    fn what_got_worse_over_a_restart_is_told() {
        let mut all = two();
        let drive = |free| vec![Drive { name: "D:".into(), total: 100 * GB, free: free * GB }];
        all[1].drives.drives = drive(14);
        all[1].drives.limits = crate::drives::Limits { percent: 15, gb: 0, both: false };
        let mut desk = Desk::new();
        assert_eq!(desk.run(&all, 100, ""), shown(1, "14.0 GB free on D:"));
        assert_eq!(desk.run(&all, 500, "D:"), quiet());
        desk.restart();
        all[1].drives.drives = drive(6);
        assert_eq!(desk.run(&all, 1, ""), shown(1, "6.0 GB free on D:"));
        assert_eq!(desk.run(&all, 4000, "").told, 0);
        // One that was not dismissed was told before, and is not told again for a start.
        desk.restart();
        all[1].drives.drives = drive(2);
        assert_eq!(desk.run(&all, 4000, "").told, 0);
    }

    /// Two warnings are two lines, and dismissing one leaves the other; a drive under both limits is one line.
    #[test]
    fn only_what_was_dismissed_is_quiet() {
        let mut all = two();
        all[0].drives.drives = vec![Drive { name: "C:".into(), total: 100 * GB, free: 9 * GB }, Drive { name: "D:".into(), total: 100 * GB, free: 8 * GB }];
        all[1].drives.drives = vec![Drive { name: "D:".into(), total: 100 * GB, free: 7 * GB }];
        let mut desk = Desk::new();
        let first = desk.run(&all, 100, "");
        assert_eq!((first.told, first.lines), (6, ["9.0 GB free on C:", "8.0 GB free on D:", "7.0 GB free on D:"].map(String::from).to_vec()));
        let left = desk.run(&all, 100, "8.0 GB free on D:");
        assert_eq!((left.told, left.triangles, left.lines), (0, 4, ["9.0 GB free on C:", "7.0 GB free on D:"].map(String::from).to_vec()));
    }

    /// Each kind can be dismissed, comes back when it gets worse, where that can be, and when it begins again.
    #[test]
    fn every_kind_can_be_dismissed() {
        // The kind, its line, the trouble, a worse one with its line, and how long it has to be over.
        type Set = Box<dyn Fn(&mut Computer)>;
        let disk = |health| -> Set { Box::new(move |c| c.drives.disks = vec![Disk { name: "WD Red".into(), health, tag: 0 }]) };
        let raid = |health| -> Set { Box::new(move |c| c.drives.arrays = vec![Disk { name: "md0".into(), health, tag: 0 }]) };
        let container = |standing| -> Set { Box::new(move |c| c.more.containers = vec![Container { name: "web".into(), standing }]) };
        let battery = |charge: u8, health: Option<u8>, ups: bool| -> Set { Box::new(move |c| c.more.battery = Some(Battery { charge, plugged: !ups && charge > 90, health, ups, draining: charge < 90 })) };
        let hot = |celsius: f64| -> Set { Box::new(move |c| (c.cpu_heat, c.celsius) = (Some((format!("{celsius:.0} \u{b0}C"), 1.0)), [Some(celsius), None])) };
        let guard = |antivirus| -> Set { Box::new(move |c| c.more.protection = Some(Protection { antivirus, firewall: Guard::On, bitlocker: Guard::On })) };
        let stopped: Set = Box::new(|c| c.more.watched = vec![Watched { name: "nginx".into(), running: Some(false) }]);
        let out: Set = Box::new(|c| c.more.reach = vec![Reach { target: Target::Device, name: "Printer".into(), answer: Answer::Out, ms: None, lost: None }]);
        let kinds: Vec<(&str, Set, Option<(Set, &str)>)> = vec![
            ("Disk WD Red has a problem", disk(Health::Warning), Some((disk(Health::Bad), "Disk WD Red is failing"))),
            ("RAID md0 is missing a disk", raid(Health::Warning), Some((raid(Health::Bad), "RAID md0 is not running"))),
            ("web is not healthy", container(Standing::Unhealthy), Some((container(Standing::Failed), "web stopped with an error"))),
            ("web keeps restarting", container(Standing::Restarting), None),
            ("Battery 18%", battery(18, None, false), Some((battery(9, None, false), "Battery 9%"))),
            ("Battery worn (69%)", battery(100, Some(69), false), Some((battery(100, Some(59), false), "Battery worn (59%)"))),
            ("UPS 80%, power out", battery(80, None, true), None),
            ("CPU too hot: 96 \u{b0}C", hot(96.0), Some((hot(101.0), "CPU too hot: 101 \u{b0}C"))),
            ("Antivirus needs attention", guard(Guard::Weak), Some((guard(Guard::Off), "Antivirus off"))),
            ("nginx: not running", stopped, None),
            ("Printer: no answer", out, None),
        ];
        for (line, trouble, then) in kinds {
            let (fine, mut ill) = (two(), two());
            trouble(&mut ill[1]);
            let mut desk = Desk::new();
            // Plugged in and well at first, as a UPS is.
            let mut before = two();
            before[1].more.battery = ill[1].more.battery.map(|b| Battery { charge: 100, plugged: true, health: None, draining: false, ..b });
            assert_eq!(desk.run(&before, 20, ""), quiet(), "{line}");
            let first = desk.run(&ill, 700, "");
            assert!(first.told >= 1 && first.lines == [line], "{line}: {first:?}");
            assert_eq!(desk.run(&ill, 25 * AGAIN_AFTER, line), quiet(), "{line}");
            desk.restart();
            assert_eq!(desk.run(&ill, 2 * AGAIN_AFTER, ""), quiet(), "{line}");
            let mut again = ill.clone();
            if let Some((worse, now)) = then {
                worse(&mut again[1]);
                let back = desk.run(&again, 1, "");
                assert_eq!((back.told, back.lines), (1, vec![now.to_string()]), "{line}");
                assert_eq!(desk.run(&again, 700, now), quiet(), "{now}");
            }
            let over = if before[1].more.battery.is_some() { &before } else { &fine };
            assert_eq!(desk.run(over, 3700, ""), quiet(), "{line} is over");
            let new = desk.run(&ill, 700, "");
            assert!(new.told >= 1 && new.lines == [line], "{line} again: {new:?}");
        }
    }

    /// A silent computer: its line comes with its notice, with the time that has passed, and a dismissal holds over a
    /// restart of the meters until the computer has answered again.
    #[test]
    fn a_silent_computer_can_be_dismissed() {
        let all = two();
        let mut desk = Desk::new();
        desk.run(&all, 10, "");
        desk.silent = Some(10);
        assert_eq!(desk.run(&all, 299, ""), quiet());
        assert_eq!(desk.run(&all, 11_400 - 300, ""), shown(4, "No answer for 3 hours 9 minutes"));
        assert_eq!(desk.run(&all, 11_400, "No answer"), quiet());
        // After a restart it is not known to be silent, only that it gives no answer.
        desk.restart();
        (desk.silent, desk.away) = (None, true);
        assert_eq!(desk.run(&all, 5000, ""), quiet());
        desk.away = false;
        assert_eq!(desk.run(&all, 30, ""), quiet());
        desk.silent = Some(desk.at);
        assert_eq!(desk.run(&all, 2000, ""), quiet(), "it answered for half a minute");
        desk.silent = None;
        assert_eq!(desk.run(&all, 100, ""), quiet());
        desk.silent = Some(desk.at);
        assert_eq!(desk.run(&all, 301, ""), shown(1, "No answer for 5 minutes"));
    }

    /// A kind that is switched off takes its dismissals with it, so switching it on again shows all there is.
    #[test]
    fn a_kind_switched_off_and_on_shows_all_again() {
        let mut all = two();
        all[0].more.battery = Some(Battery { charge: 18, plugged: false, health: None, ups: false, draining: true });
        let mut desk = Desk::new();
        desk.run(&all, 100, "");
        assert_eq!(desk.run(&all, 100, "Battery"), quiet());
        desk.rules = Rules::default().without(Sort::Low);
        assert_eq!(desk.run(&all, 5, ""), quiet());
        desk.rules = Rules::default();
        assert_eq!(desk.run(&all, LOW_FOR + 1, ""), shown(0, "Battery 18%"));
    }

    /// A line that is dismissed before its notice was due gives no notice, and a temperature that wobbles round its limit
    /// stays dismissed.
    #[test]
    fn a_dismissal_comes_before_the_notice() {
        let mut all = two();
        all[1].more.watched = vec![Watched { name: "nginx".into(), running: Some(false) }];
        let mut desk = Desk::new();
        assert_eq!(desk.run(&all, 10, ""), Shown { triangles: 0, ..shown(0, "nginx: not running") });
        assert_eq!(desk.run(&all, 9000, "nginx"), quiet());
        let hot = |on: bool| { let mut c = two(); c[0].cpu_heat = Some(("96 \u{b0}C".into(), if on { 1.0 } else { 0.99 })); c };
        let mut desk = Desk::new();
        assert_eq!(desk.run(&hot(true), 89, ""), quiet(), "not before its time, or it would flicker");
        assert_eq!(desk.run(&hot(true), 10, ""), shown(1, "CPU too hot: 96 \u{b0}C"));
        assert_eq!(desk.run(&hot(true), 10, "CPU"), quiet());
        for turn in 0..30 {
            assert_eq!(desk.run(&hot(turn % 2 == 1), 300, ""), quiet(), "{turn}");
        }
    }

    /// A dismissal ends once the trouble has been gone for five minutes, whatever its kind. What was
    /// repaired and fails again later is told as a new one; a shorter gap is a wobble.
    #[test]
    fn a_repaired_thing_that_fails_again_is_told_again() {
        let container = |standing: Option<Standing>| {
            let mut all = two();
            all[1].more.containers = standing.map(|standing| Container { name: "web".into(), standing }).into_iter().collect();
            all
        };
        let service = |running| { let mut all = two(); all[1].more.watched = vec![Watched { name: "nginx".into(), running: Some(running) }]; all };
        let device = |answer| {
            let mut all = two();
            all[1].more.reach = vec![Reach { target: Target::Device, name: "Printer".into(), answer, ms: None, lost: None }];
            all
        };
        let cases = [
            ("web stopped with an error", container(Some(Standing::Failed)), container(None)),
            ("web keeps restarting", container(Some(Standing::Restarting)), container(None)),
            ("nginx: not running", service(false), service(true)),
            ("Printer: no answer", device(Answer::Out), device(Answer::Yes)),
        ];
        for (line, ill, well) in cases {
            let mut desk = Desk::new();
            assert_eq!(desk.run(&ill, 700, "").told, 1, "{line}");
            assert_eq!(desk.run(&ill, 60, line), quiet(), "{line}");
            assert_eq!(desk.run(&well, 290, ""), quiet());
            assert_eq!(desk.run(&ill, 4000, ""), quiet(), "{line}: a wobble");
            assert_eq!(desk.run(&well, 310, ""), quiet());
            let back = desk.run(&ill, 700, "");
            assert_eq!((back.triangles, back.lines), (1, vec![line.to_string()]), "{line}: there again");
            assert!(desk.run(&well, 3700, "").lines.is_empty());
            let again = desk.run(&ill, 700, "");
            assert_eq!((again.told, again.lines), (1, vec![line.to_string()]), "{line}: a new one");
        }
        assert!(Sort::ALL.iter().all(|(sort, _)| lingers(*sort) <= if *sort == Sort::Disk { 700 } else { 300 }), "the times that docs/alerts.md gives");
    }

    /// Of two disks of one model a dismissal stays with its own, whichever is worse and whichever is
    /// replaced. A computer that gives no tag, as 1.1.0 does, still has them by their rank.
    /// What comes and goes is not told more often to a person who dismisses it each time.
    #[test]
    fn dismissing_what_comes_and_goes_makes_it_no_louder() {
        use crate::more::Battery;
        type Set = Box<dyn Fn(&mut Computer)>;
        let container = |standing| -> Set { Box::new(move |c| c.more.containers = vec![Container { name: "web".into(), standing }]) };
        let kinds: [Set; 5] = [
            container(Standing::Unhealthy),
            container(Standing::Failed),
            Box::new(|c| c.cpu_heat = Some(("97 \u{b0}C".into(), 1.0))),
            Box::new(|c| c.more.reach = vec![Reach { target: Target::Device, name: "Printer".into(), answer: Answer::Out, ms: None, lost: None }]),
            Box::new(|c| c.more.battery = Some(Battery { charge: 20, plugged: true, health: None, ups: false, draining: true })),
        ];
        for (nth, set) in kinds.iter().enumerate() {
            let mut ill = two();
            set(&mut ill[0]);
            for gone in [200, 360, 660] {
                let told = |dismisses: bool| -> usize {
                    let mut desk = Desk::new();
                    let round = |desk: &mut Desk| {
                        let first = desk.run(&ill, 300, "");
                        let line = if dismisses && !first.lines.is_empty() { first.lines[0].clone() } else { String::new() };
                        first.told + desk.run(&ill, 300, &line).told + desk.run(&two(), gone, "").told
                    };
                    (0..5 * 3600 / (600 + gone)).map(|_| round(&mut desk)).sum()
                };
                let (dismissed, left) = (told(true), told(false));
                assert!(left > 0 && dismissed <= left, "kind {nth}, gone for {gone}: {dismissed} against {left}");
            }
        }
    }

    /// Disks are read every ten minutes, so one reading that says nothing of a disk ends no dismissal.
    #[test]
    fn a_disk_that_is_missed_once_stays_dismissed() {
        let with = |health: Option<Health>| { let mut all = two(); all[0].drives.disks = health.map(|health| Disk { name: "WD Red".into(), health, tag: 7 }).into_iter().collect(); all };
        let (ill, line) = (with(Some(Health::Bad)), "Disk WD Red is failing");
        for nothing in [with(None)] {
            let mut desk = Desk::new();
            assert_eq!(desk.run(&ill, 100, "").told, 1);
            assert_eq!(desk.run(&ill, 600, line), quiet());
            for _ in 0..2 {
                assert_eq!(desk.run(&nothing, 620, ""), quiet());
                assert_eq!(desk.run(&ill, 620, ""), quiet(), "missed once");
            }
            assert_eq!(desk.run(&nothing, 1240, ""), quiet());
            assert_eq!(desk.run(&ill, 100, "").lines, [line], "missed twice");
        }
        let mut desk = Desk::new();
        desk.run(&ill, 100, "");
        assert_eq!(desk.run(&ill, 100, line), quiet());
        assert_eq!(desk.run(&with(Some(Health::Good)), 2, ""), quiet());
        assert_eq!(desk.run(&ill, 2, "").lines, [line], "it was well");
    }

    #[test]
    fn a_dismissal_stays_with_its_disk() {
        let ill = Health::Warning;
        let with = |disks: &[(u16, Health)]| {
            let mut all = two();
            all[0].drives.disks = disks.iter().map(|(tag, health)| Disk { name: "SSD 990".into(), health: *health, tag: *tag }).collect();
            all
        };
        let mut desk = Desk::new();
        assert_eq!(desk.run(&with(&[(1, Health::Bad), (2, Health::Good)]), 100, "").told, 1);
        assert_eq!(desk.run(&with(&[(1, Health::Bad), (2, Health::Good)]), 1000, "SSD"), quiet());
        assert_eq!(desk.run(&with(&[(1, Health::Bad), (2, Health::Bad)]), 100, ""), shown(1, "Disk SSD 990 is failing"));
        // The dismissed one is replaced, and the other was never dismissed.
        assert_eq!(desk.run(&with(&[(3, Health::Good), (2, Health::Bad)]), 1000, ""), shown(0, "Disk SSD 990 is failing"));
        // Both have a problem and are dismissed; one fails, is dismissed as failing and replaced; then the other fails.
        let mut desk = Desk::new();
        desk.run(&with(&[(1, ill), (2, ill)]), 100, "");
        assert_eq!(desk.run(&with(&[(1, ill), (2, ill)]), 100, "SSD"), quiet());
        assert_eq!(desk.run(&with(&[(1, Health::Bad), (2, ill)]), 100, ""), shown(1, "Disk SSD 990 is failing"));
        assert_eq!(desk.run(&with(&[(1, Health::Bad), (2, ill)]), 100, "SSD"), quiet());
        assert_eq!(desk.run(&with(&[(3, Health::Good), (2, ill)]), 1000, ""), quiet());
        assert_eq!(desk.run(&with(&[(3, Health::Good), (2, Health::Bad)]), 100, ""), shown(1, "Disk SSD 990 is failing"));
        // Two without a tag, or with one alike, are still two.
        for tag in [0, 5] {
            let two = desk.run(&with(&[(tag, ill), (tag, Health::Bad)]), 100, "");
            assert_eq!(two.lines.len(), 2, "{two:?}");
        }
    }

    /// A click counts though its computer misses that very answer, and while it is away; and one on a
    /// temperature that is just under its limit in that second.
    #[test]
    fn a_click_in_a_missed_second_counts() {
        let mut all = two();
        all[1].more.watched = vec![Watched { name: "nginx".into(), running: Some(false) }];
        for away in [1, 9000] {
            let mut desk = Desk::new();
            desk.run(&all, 100, "");
            let asked: Vec<About> = causes(&facts_by(&all, &[None], desk.rules)).iter().map(Held::about).collect();
            desk.at += 1;
            desk.board.look(desk.at, &desk.rules, &asked, &mut [], &[owner("nas:1")]);
            desk.restart();
            desk.away = true;
            assert_eq!(desk.run(&two(), away, ""), quiet());
            desk.away = false;
            assert_eq!(desk.run(&all, 5000, ""), quiet(), "away for {away}");
        }
        let mut desk = Desk::new();
        desk.run(&all, 100, "");
        let asked: Vec<About> = causes(&facts_by(&all, &[None], desk.rules)).iter().map(Held::about).collect();
        desk.at += 1;
        desk.board.look(desk.at, &desk.rules, &asked, &mut [], &[]);
        assert_eq!(desk.run(&all, 5000, ""), quiet(), "a wobble");
    }

    /// The night that this computer slept is not part of the time a line waits for, nor of the time that a
    /// dismissed trouble has been gone.
    #[test]
    fn a_sleep_is_not_part_of_the_time() {
        let hot = { let mut all = two(); all[0].cpu_heat = Some(("96 \u{b0}C".into(), 1.0)); all };
        let line = "CPU too hot: 96 \u{b0}C";
        let mut desk = Desk::new();
        assert_eq!(desk.run(&hot, 60, ""), quiet());
        desk.at += 8 * 3600;
        assert_eq!(desk.run(&hot, 25, ""), quiet(), "85 seconds of it were awake");
        assert_eq!(desk.run(&hot, 20, "").lines, [line]);
        assert_eq!(desk.run(&hot, 60, line), quiet());
        assert_eq!(desk.run(&two(), 60, ""), quiet());
        desk.at += 8 * 3600;
        assert_eq!(desk.run(&two(), 60, ""), quiet());
        assert_eq!(desk.run(&hot, 600, ""), quiet(), "gone for two minutes");
    }

    /// What was clicked goes from the panel at once, is handed over once, and the second click on it does nothing more.
    #[test]
    fn a_click_is_handed_over_once() {
        let (a, b) = (Warning::for_test("", "one", "", 0xaaa1), Warning::for_test("", "two", "", 0xaaa2));
        assert!(!going(&a) && !going(&b));
        dismiss(&a);
        assert!(going(&a) && !going(&b));
        let mine = |all: Vec<About>| all.into_iter().map(|a| a.key).filter(|key| key >> 4 == 0xaaa).collect::<Vec<_>>();
        assert_eq!(mine(take_asked()), [0xaaa1]);
        assert!(going(&a), "until the panel has readings without it");
        assert_eq!(mine(take_asked()), []);
        assert!(a.is(&a) && !a.is(&b));
    }

    /// What is kept can be read again, and what is no dismissal is passed over.
    #[test]
    fn dismissals_are_kept_as_text() {
        let mut board = Board::from_kept("1f 2e drive 0 15032385536\nnonsense\n1 2 unknown 0 0\n3 4 hot 0 x\n5 6 disk 1 0", 7);
        assert_eq!(board.dismissed.len(), 2);
        assert_eq!(board.dismissed[&0x1f], Dismissed { owner: 0x2e, sort: Sort::Drive, then: (0, 15_032_385_536), last: 7, held: 7, as_bad: 7 });
        assert_eq!(board.to_keep(), None, "nothing changed");
        board.changed = true;
        let text = board.to_keep().unwrap();
        assert_eq!(Board::from_kept(&text, 7).dismissed, board.dismissed);
    }

    /// A name is what is cut where there is little room, and never what is said of it.
    #[test]
    fn a_long_name_gives_way_to_the_words() {
        let w = Warning::for_test("Disk ", &"x".repeat(256), " is failing", 1);
        let fits = |t: &str| t.chars().count() <= 30;
        assert_eq!(w.fitted(&fits), format!("Disk {}\u{2026} is failing", "x".repeat(13)));
        assert_eq!(Warning::for_test("", "", "Battery 18%", 1).fitted(&|_| false), "Battery 18%");
        assert_eq!(Warning::for_test("Disk ", "sda", " is failing", 1).fitted(&fits), "Disk sda is failing");
    }
}
