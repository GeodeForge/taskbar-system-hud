//! What gets a line in the diary (diary.rs). Every ten seconds the meters hand over how each computer stands, and a line
//! is written when something of it has changed and stayed so for a moment.
//!
//! It is a record, so it asks nobody's leave: what a person dismissed or does not want to be warned of is written all
//! the same. The limits a person set do count, since they say when a drive is low. What is not known, such as the drives
//! of a computer that is away, neither begins nor ends anything.

use crate::dates::day_of;
use crate::diary::{target, Kind, Line, What};
use crate::diary_text::local_day;
use crate::drives::{Drive, Drives, Health};
use crate::more::{More, Wear};
use crate::warn::Rules;
use crate::watched::{Answer, Guard, Target};
use std::collections::{BTreeMap, HashMap, HashSet};

/// From one look to the next, in seconds.
pub const EVERY: u64 = 10;
/// A longer time without a look is one in which this computer slept or was off, or the meters were closed.
const GAP: i64 = 90;
/// The most lines that one thing gets in a day. What comes and goes more often is told by the hour.
const LINES: u32 = 12;
/// A computer that gives no answer for this long counts as one that does not answer, whatever the notice waits for.
const SILENT: u64 = 60;
/// What is no longer there at all is over after this long: the first readings after a start take a while.
const GONE: i64 = 900;
/// Two starts of a computer lie further apart than this, in seconds, and no reading is off by more.
const APART: i64 = 30;
/// The most lines kept while the disk does not take them.
const WAITING: usize = 500;

/// How a thing stands. `ago` is for how many seconds it has been so already.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum State {
    Fine,
    Bad { level: u8, ago: u64 },
    /// Neither: a drive just above its limit. What has begun goes on.
    Same,
    Unknown,
}

const BAD: State = State::Bad { level: 0, ago: 0 };

#[derive(Clone, Debug, PartialEq)]
pub struct Thing {
    pub kind: Kind,
    pub about: String,
    pub state: State,
    pub figures: Vec<(&'static str, i64)>,
}

/// A computer as it is now.
#[derive(Clone, Debug, Default)]
pub struct One {
    /// What tells it from every other, 0 for this computer.
    pub id: u64,
    /// The name it gives, if it is known.
    pub name: Option<String>,
    pub answers: bool,
    /// For how long it has not answered, if it did before.
    pub quiet: Option<u64>,
    pub uptime: Option<u64>,
    pub things: Vec<Thing>,
    pub drives: Vec<Drive>,
    /// How much of its rated life each disk says is used.
    pub wear: Vec<Wear>,
    /// Of what it cannot tell anything now, so that what is missing among these is not over.
    pub blind: Vec<Kind>,
}

/// All of them, this computer first, and its top speed while that is checked.
#[derive(Clone, Debug, Default)]
pub struct Seen {
    pub all: Vec<One>,
    pub top: Option<f64>,
}

/// What one computer reads, for `one`.
pub struct Facts<'a> {
    pub drives: &'a Drives,
    pub more: &'a More,
    /// Whether the processor and the graphics chip are too hot, and their degrees Celsius.
    pub hot: [Option<bool>; 2],
    pub celsius: [Option<f64>; 2],
    /// Whether the load of either is read, by which a temperature is missed when it does not come; none where the person
    /// shows no temperature.
    pub wanted: [Option<bool>; 2],
}

/// The same, by the loads as they are read, while temperatures are shown at all.
pub fn wanted(loads: [Option<f64>; 2], shown: bool) -> [Option<bool>; 2] {
    loads.map(|l| shown.then_some(l.is_some()))
}

/// This computer, or a listed one (`id` and `name`) that answers.
pub fn one(id: u64, name: Option<String>, f: &Facts, rules: &Rules) -> One {
    // The first two are seen by the helper alone, on Linux. While nobody is signed in on a Windows computer, all that a
    // person's own meters read is not known, which is no sign that any of it is over.
    let blind = |b: &String| match b.as_str() {
        "helper" => vec![Kind::Container, Kind::Disk],
        "containers" => vec![Kind::Container],
        "disks" => vec![Kind::Disk],
        crate::more::NOT_SIGNED_IN => vec![
            Kind::Router, Kind::Internet, Kind::Device, Kind::Service, Kind::Drive, Kind::Disk, Kind::Raid, Kind::Hot, Kind::Heat, Kind::Worn, Kind::Antivirus,
            Kind::Firewall, Kind::BitLocker, Kind::Updates,
        ],
        _ => vec![],
    };
    let blind = f.more.blind.iter().chain(&f.more.unseen).flat_map(blind).collect();
    One { id, name, answers: true, quiet: None, uptime: f.more.uptime, things: things(f, rules), drives: f.drives.drives.clone(), wear: f.more.wear.clone(), blind }
}

/// A listed computer that gives no answer now.
pub fn silent(id: u64, name: Option<String>, quiet: Option<u64>) -> One {
    One { id, name, quiet, ..Default::default() }
}

/// The computers as the Windows meters have them, this one first. `silent` says, for each listed one, since when it gives
/// no answer, `listed` whether it is listed at all and answers now, and `heat` whether this computer shows its own
/// processor's and graphics chip's temperatures; none while it shows no temperatures.
#[cfg(windows)]
pub fn seen(computers: &[crate::paint::Computer], silent: &[Option<crate::warn::Quiet>], listed: &dyn Fn(usize) -> Option<bool>, heat: Option<[bool; 2]>, top: Option<f64>) -> Seen {
    let rules = Rules::read();
    let one = |(i, c): (usize, &crate::paint::Computer)| {
        let id = if i == 0 { 0 } else { crate::alert::owner(&c.address) };
        let name = c.host.clone().filter(|_| i > 0);
        if i > 0 && !listed(i - 1)? {
            return Some(silent_one(id, name, silent.get(i - 1).copied().flatten()));
        }
        let hot = |at: usize, heat: &Option<(String, f64)>| match rules.hot {
            Some(limit) => c.celsius[at].map(|c| c >= limit),
            None => heat.as_ref().map(|h| h.1 >= 1.0),
        };
        let mut wanted = wanted([c.cpu.last(), c.gpu.last()], heat.is_some() && !c.more.heat_off);
        if let Some(own) = heat.filter(|_| i == 0) {
            wanted = std::array::from_fn(|part| wanted[part].filter(|_| own[part]));
        }
        let facts = Facts { drives: &c.drives, more: &c.more, hot: [hot(0, &c.cpu_heat), hot(1, &c.gpu_heat)], celsius: c.celsius, wanted };
        Some(self::one(id, name, &facts, &rules))
    };
    Seen { all: computers.iter().enumerate().filter_map(one).collect(), top }
}

#[cfg(windows)]
fn silent_one(id: u64, name: Option<String>, quiet: Option<crate::warn::Quiet>) -> One {
    silent(id, name, quiet.map(|q| q.seconds))
}

fn when(bad: bool) -> State {
    if bad { BAD } else { State::Fine }
}

fn things(f: &Facts, rules: &Rules) -> Vec<Thing> {
    let mut all = Vec::new();
    let mut put = |kind: Kind, about: &str, state: State, figures: Vec<(&'static str, i64)>| all.push(Thing { kind, about: about.into(), state, figures });
    let limits = f.drives.limits;
    for d in &f.drives.drives {
        let nearly = [Drive::under_part, Drive::under_room, Drive::under_both].into_iter().any(|under| d.nearly(limits, under));
        let state = if d.low(limits) { BAD } else if nearly { State::Same } else { State::Fine };
        put(Kind::Drive, &d.name, state, vec![("free", d.free as i64), ("total", d.total as i64)]);
    }
    for (kind, all) in [(Kind::Disk, &f.drives.disks), (Kind::Raid, &f.drives.arrays)] {
        // Two of one name are told apart by their tags, which stay as they are, and by their places where there is none.
        let mut sorted: Vec<_> = all.iter().collect();
        sorted.sort_by_key(|d| d.tag);
        for (i, d) in sorted.iter().enumerate() {
            let nth = 1 + sorted[..i].iter().filter(|o| o.name == d.name).count();
            let name = if nth > 1 { format!("{} ({nth})", d.name) } else { d.name.clone() };
            let state = if d.health == Health::Good { State::Fine } else { State::Bad { level: (d.health == Health::Bad) as u8, ago: 0 } };
            put(kind, &name, state, vec![]);
        }
    }
    // Only those that do not simply run are known, so one that is not among them runs or is gone.
    for c in &f.more.containers {
        put(Kind::Container, &c.name, when(c.standing.trouble()), vec![]);
    }
    for (part, hot, heat) in [("CPU", f.hot[0], f.celsius[0]), ("GPU", f.hot[1], f.celsius[1])] {
        // One that is not read now may be hot all the same.
        let missed = f.wanted[(part == "GPU") as usize].is_some();
        if hot.is_some() || missed {
            put(Kind::Hot, part, hot.map_or(State::Unknown, when), heat.map(|h| ("celsius", h.round() as i64)).into_iter().collect());
        }
    }
    // One that was never read is not missed, which the book knows, nor one that only the meters may be able to read.
    for (part, wanted, heat) in [("CPU", f.wanted[0], f.celsius[0]), ("GPU", f.wanted[1], f.celsius[1])] {
        if let Some(read) = wanted {
            put(Kind::Heat, part, if heat.is_some() { State::Fine } else if read && !f.more.early() { BAD } else { State::Unknown }, vec![]);
        }
    }
    if let Some(b) = f.more.battery {
        let charge: Vec<_> = b.percent().map(|c| ("charge", c as i64)).into_iter().collect();
        put(if b.ups { Kind::PowerOut } else { Kind::Unplugged }, "", when(!b.plugged), charge.clone());
        put(Kind::Low, "", if f.more.may_be_low(rules.low) { State::Same } else { when(b.is_low(rules.low)) }, charge);
        if let Some(health) = b.health.map(u32::from) {
            let state = if health < rules.worn { BAD } else if health < rules.worn + 3 { State::Same } else { State::Fine };
            put(Kind::Worn, "", state, vec![("holds", health as i64)]);
        }
    }
    for w in &f.more.watched {
        put(Kind::Service, &w.name, w.running.map_or(State::Unknown, |r| when(!r)), vec![]);
    }
    for r in &f.more.reach {
        let state = match r.answer {
            Answer::Yes => State::Fine,
            // It has been silent for a minute by then.
            Answer::Out => State::Bad { level: 0, ago: crate::warn::OUT_ALREADY },
            Answer::Unknown => State::Unknown,
        };
        put(kind_of(r.target), &r.name, state, vec![]);
    }
    if let Some(p) = f.more.protection {
        for (kind, guard) in [(Kind::Antivirus, p.antivirus), (Kind::Firewall, p.firewall), (Kind::BitLocker, p.bitlocker)] {
            let state = match guard {
                Guard::On => State::Fine,
                Guard::Off => State::Bad { level: 1, ago: 0 },
                Guard::Weak | Guard::Paused => BAD,
                Guard::Unknown => State::Unknown,
            };
            put(kind, "", state, vec![]);
        }
    }
    put(Kind::Restart, "", when(f.more.restart), vec![]);
    put(Kind::Updates, "", f.more.updates.map_or(State::Unknown, |n| when(n > 0)), f.more.updates.map(|n| ("count", n as i64)).into_iter().collect());
    all
}

pub fn kind_of(target: Target) -> Kind {
    match target {
        Target::Router => Kind::Router,
        Target::Internet => Kind::Internet,
        Target::Device => Kind::Device,
    }
}

/// How long a kind has to hold before it has begun, and to be fine before it is over, in seconds. The line has the time
/// at which it really changed.
fn holds(kind: Kind) -> (i64, i64) {
    match kind {
        Kind::Silent => (0, 20),
        Kind::Router | Kind::Internet | Kind::Device => (0, 0),
        // One that is started again, as after an update, is back within the minute.
        Kind::Service => (60, 0),
        Kind::Antivirus | Kind::Firewall | Kind::BitLocker => (120, 60),
        Kind::Drive => (60, 60),
        Kind::Disk | Kind::Raid => (0, 60),
        // One that keeps restarting is up and down by turns.
        Kind::Container => (60, 600),
        Kind::Hot => (90, 300),
        // A driver that is updated, or a program that is started again, is back within minutes.
        Kind::Heat => (600, 60),
        // A UPS that tries itself runs on its battery for some seconds.
        Kind::Unplugged | Kind::PowerOut => (20, 10),
        Kind::Low => (30, 60),
        Kind::Worn => (600, 600),
        // A computer that has just started does not know of them yet, and says that none waits.
        Kind::Restart | Kind::Updates => (0, GONE),
        // As with a silence, less than a minute is not counted.
        Kind::Unknown => (60, 0),
        Kind::Computer | Kind::Speed | Kind::Wear => (0, 0),
    }
}

/// Whose, the kind, and what it is about.
type Key = (String, Kind, String);

/// Something that has begun and is not over.
#[derive(Clone, Debug, PartialEq)]
struct Open {
    since: i64,
    /// For how long of that it was seen to be so, in seconds: without the time in which nobody looked.
    out: i64,
    level: u8,
    /// Its beginning stands in the diary; otherwise it is one of too many.
    told: bool,
    figures: Vec<(&'static str, i64)>,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Towards {
    Beginning(i64),
    Over(i64),
    Gone(i64),
    Level(u8, i64),
}

/// What came and went too often in this hour.
#[derive(Clone, Copy, Default)]
struct Rest {
    count: i64,
    out: i64,
    longest: i64,
}

#[derive(Clone, Default)]
struct Known {
    name: String,
    /// When it was started, by this computer's clock, and when it was last seen running.
    boot: Option<i64>,
    seen: Option<i64>,
    /// Both are of this run of the program.
    measured: bool,
    /// When it was first looked at; none for one that the diary knew before.
    first: Option<i64>,
    /// The day for which its `up` line is written.
    day: Option<i64>,
}

#[derive(Default)]
pub struct Book {
    /// The day whose file is written to, and the person's own day.
    day: Option<i64>,
    local: Option<i64>,
    /// The last look.
    before: Option<i64>,
    /// When it last looked again after a sleep or a stop.
    awake: i64,
    open: BTreeMap<Key, Open>,
    towards: HashMap<Key, Towards>,
    known: HashMap<u64, Known>,
    lines: HashMap<Key, u32>,
    rest: BTreeMap<Key, Rest>,
    /// The hour in which `rest` was begun.
    hour: i64,
    /// What has had its line for the day, in UTC and in the person's own.
    once: HashSet<Key>,
    /// What was looked for an answer, by whom, so that it is known what is not known while that one is away.
    targets: HashSet<Key>,
    /// How many updates the diary says are waiting, if it does, and when that was last known.
    counts: HashMap<Key, (Option<i64>, i64)>,
    /// When this computer was started, by its clock at the last look.
    start: Option<i64>,
    /// The temperatures that were read since yesterday, so that they are missed.
    warm: HashSet<Key>,
    /// The wear last written of each disk, and the name it had.
    wear: HashMap<Key, (i64, String)>,
    /// The top speed last written.
    top: Option<i64>,
    out: Vec<Line>,
}

fn key_of(l: &Line) -> Key {
    let about = if l.kind == Kind::Wear { disk(l.figure("tag").unwrap_or(0), &l.about) } else { l.about.clone() };
    (l.who.clone(), l.kind, about)
}

/// What a disk is known by: its tag, which goes with it wherever it is plugged in, or its name where it has none.
pub fn disk(tag: i64, name: &str) -> String {
    if tag == 0 { name.into() } else { format!("#{tag}") }
}

/// The disks that say how worn they are, each with a name of its own. Of several with one name those without a tag are
/// left out, since nobody could tell whose figure it is.
fn apart(all: &[Wear]) -> Vec<Wear> {
    let mut sorted: Vec<&Wear> = all.iter().filter(|w| w.tag != 0 || all.iter().filter(|o| o.name == w.name).count() == 1).collect();
    sorted.sort_by_key(|w| w.tag);
    let nth = |i: usize| 1 + sorted[..i].iter().filter(|o| o.name == sorted[i].name).count();
    (0..sorted.len()).map(|i| Wear { name: if nth(i) > 1 { format!("{} ({})", sorted[i].name, nth(i)) } else { sorted[i].name.clone() }, ..*sorted[i] }).collect()
}

/// The figures of a line that say how the thing stands.
fn standing(l: &Line) -> Vec<(&'static str, i64)> {
    ["free", "total", "charge", "holds", "celsius", "count"].into_iter().filter_map(|n| Some((n, l.figure(n)?))).collect()
}

fn whole(l: Line, figures: &[(&'static str, i64)]) -> Line {
    figures.iter().fold(l, |l, (n, v)| l.with(n, *v))
}

impl Book {
    /// Goes on where the diary stopped: `lines` are those of its newest day, `day`. `alive` is when the log last had a row.
    pub fn open(lines: &[Line], day: Option<i64>, alive: Option<i64>, now: i64) -> Book {
        let mut book = Book { hour: now.div_euclid(3600), local: Some(local_day(now)), ..Default::default() };
        // By the names that the computers have at its end.
        let lines = &crate::diary_sums::followed(lines);
        let today = day.filter(|d| *d == day_of(now));
        book.day = today;
        // How each open thing stood at its last line, and the pauses since.
        let mut at: HashMap<Key, i64> = HashMap::new();
        let mut pauses: Vec<(i64, i64)> = Vec::new();
        // What is over, by when it began: its end can have an earlier time than the line that says it goes on.
        let over: HashSet<(Key, i64)> = lines.iter().filter(|l| matches!(l.what, What::Ended | What::Gone)).filter_map(|l| Some((key_of(l), l.figure("since")?))).collect();
        for l in lines {
            let key = key_of(l);
            if today.is_some() && matches!(l.what, What::Began | What::Found | What::Changed | What::Ended | What::Gone | What::Paused | What::Top) {
                *book.lines.entry(key.clone()).or_default() += 1;
            }
            match l.what {
                What::Began | What::Found | What::Still => {
                    let since = l.figure("since").unwrap_or(l.at);
                    if over.contains(&(key.clone(), since)) {
                        continue;
                    }
                    at.insert(key.clone(), l.at);
                    if l.kind == Kind::Updates {
                        book.counts.insert(key.clone(), (l.figure("count"), now));
                    }
                    if let Some((kind, about)) = crate::diary::of_target(&l.about).filter(|t| l.kind == Kind::Unknown && t.0 != Kind::Silent) {
                        book.targets.insert((l.who.clone(), kind, about.into()));
                    }
                    book.open.insert(key, Open { since, out: l.figure("out").unwrap_or(0), level: l.figure("level").unwrap_or(0) as u8, told: true, figures: standing(l) });
                }
                What::Changed => {
                    if let Some(used) = l.figure("used") {
                        book.wear.insert(key.clone(), (used, l.about.clone()));
                    }
                    if let Some(o) = book.open.get_mut(&key) {
                        o.level = l.figure("level").unwrap_or(0) as u8;
                    }
                }
                What::Paused => pauses.push((l.at, l.figure("seconds").unwrap_or(0))),
                What::More if l.kind == Kind::Computer => pauses.push((l.at, l.figure("out").unwrap_or(0))),
                What::Up | What::Started | What::Named => {
                    if let Some(id) = l.figure("id") {
                        let known = book.known.entry(id as u64).or_default();
                        // The line that a day begins with can have an older start than the one told after it.
                        (known.name, known.boot, known.day) = (l.who.clone(), known.boot.max(l.figure("boot")), today);
                    }
                }
                What::Space | What::Watches => {
                    if l.kind == Kind::Heat {
                        book.warm.insert(key.clone());
                    }
                    if let Some(used) = l.figure("used") {
                        book.wear.insert(key.clone(), (used, l.about.clone()));
                    }
                    if l.kind == Kind::Updates {
                        book.counts.insert(key.clone(), (l.figure("count"), now));
                        if let Some(o) = book.open.get_mut(&key) {
                            o.figures = standing(l);
                        }
                    }
                    if l.what == What::Watches && matches!(l.kind, Kind::Router | Kind::Internet | Kind::Device) {
                        book.targets.insert(key.clone());
                    }
                    if today.is_some() && Some(local_day(l.at)) == book.local {
                        book.once.insert(key);
                    }
                }
                What::Top => book.top = l.figure("speed").filter(|_| today.is_some() && Some(local_day(l.at)) == book.local),
                What::More | What::Ended | What::Gone => {}
            }
        }
        // The time from a thing's last line until the program stopped, but for the pauses in it.
        let last = alive.into_iter().chain(lines.iter().map(|l| l.at)).filter(|a| *a <= now).max();
        for (key, o) in &mut book.open {
            let from = at.get(key).copied().unwrap_or(o.since);
            let paused: i64 = pauses.iter().filter(|p| p.0 >= from).map(|p| p.1).sum();
            o.out += (last.unwrap_or(from) - from - paused).max(0);
        }
        book.before = last;
        // Each was last seen running when the program stopped, or when it answered last.
        for known in book.known.values_mut() {
            let away = [(Kind::Silent, String::new()), (Kind::Unknown, target(Kind::Silent, ""))].into_iter().filter_map(|(kind, about)| book.open.get(&(known.name.clone(), kind, about)));
            known.seen = away.map(|o| o.since).min().or(last);
        }
        book
    }

    /// Takes a look, and gives the lines to write. `settled` says that the clock has run evenly for a while.
    pub fn look(&mut self, now: i64, seen: &Seen, settled: bool) -> Vec<Line> {
        let gap = self.before.map_or(0, |b| now - b);
        // Seconds since the last look in which what was so still was.
        let passed = if (0..=GAP).contains(&gap) { gap } else { 0 };
        if self.day != Some(day_of(now)) {
            self.flush(now);
            self.new_day(now);
        } else if now.div_euclid(3600) != self.hour {
            self.flush(now);
        }
        self.hour = now.div_euclid(3600);
        if self.local.replace(local_day(now)) != Some(local_day(now)) {
            self.once.clear();
            self.top = None;
        }
        self.set_clock(now, seen);
        if gap > GAP {
            self.awake = now;
            self.towards.clear();
            self.pause(now - gap, gap);
        }
        self.before = Some(now);
        // Nobody has been silent for longer than somebody was asking.
        let heard = |ago: u64| ago.min((now - self.awake).max(0) as u64);
        let mut all = seen.all.clone();
        for one in &mut all {
            one.quiet = one.quiet.map(heard);
            for t in &mut one.things {
                if let State::Bad { ago, .. } = t.state {
                    if heard(ago) < ago {
                        t.state = State::Same;
                    }
                }
            }
        }
        let mut looked: HashSet<Key> = HashSet::new();
        let listed: HashSet<u64> = seen.all.iter().map(|o| o.id).collect();
        // The names of those that are away now, of which nothing is known.
        let mut away: HashSet<String> = HashSet::new();
        let mut worn: Vec<(String, Wear)> = Vec::new();
        // Of those that answer: what they cannot tell, and whether something behind the router answers them.
        let mut told: HashMap<String, (Vec<Kind>, Option<bool>)> = HashMap::new();
        for (place, one) in all.iter().enumerate() {
            let Some(who) = self.name(one, place, now, &listed) else { continue };
            self.started(one, &who, now, settled);
            if one.id != 0 {
                let state = match one.quiet {
                    _ if one.answers => State::Fine,
                    Some(quiet) if quiet >= SILENT => State::Bad { level: 0, ago: quiet },
                    _ => State::Same,
                };
                let key = (who.clone(), Kind::Silent, String::new());
                looked.insert(key.clone());
                self.stand(key.clone(), state, &[], now, passed, one.id);
                if one.answers && self.once.insert(key.clone()) {
                    self.out.push(Line::new(now, What::Watches, Kind::Silent, &who, ""));
                }
                // One that has not answered since the program was started may have been off for long.
                let known = one.answers || one.quiet.is_some() || self.open.contains_key(&key);
                looked.insert(self.known(&key, known, now, passed, one.id));
            }
            let mine: Vec<Key> = self.targets.iter().filter(|k| k.0 == who).cloned().collect();
            if !one.answers {
                for key in mine {
                    looked.insert(self.known(&key, false, now, passed, one.id));
                }
                away.insert(who);
                continue;
            }
            for key in mine {
                if one.things.iter().any(|t| (t.kind, &t.about) == (key.1, &key.2)) {
                    continue;
                }
                // Not listed now since nobody can look, or not asked for any longer.
                if one.blind.contains(&key.1) {
                    looked.insert(self.known(&key, false, now, passed, one.id));
                } else {
                    self.targets.remove(&key);
                }
            }
            let behind = one.things.iter().filter(|t| matches!(t.kind, Kind::Internet | Kind::Device)).map(|t| t.state == State::Fine).reduce(|a, b| a | b);
            told.insert(who.clone(), (one.blind.clone(), behind));
            for t in &one.things {
                let key = (who.clone(), t.kind, t.about.clone());
                let target = matches!(t.kind, Kind::Router | Kind::Internet | Kind::Device);
                let asked = target && t.state != State::Unknown;
                let read = t.kind == Kind::Heat && t.state == State::Fine;
                if read {
                    self.warm.insert(key.clone());
                }
                if (asked || read) && self.once.insert(key.clone()) {
                    self.out.push(Line::new(now, What::Watches, t.kind, &who, &t.about));
                }
                looked.insert(key.clone());
                let state = if t.kind == Kind::Heat && !self.warm.contains(&key) { State::Unknown } else { t.state };
                self.stand(key.clone(), state, &t.figures, now, passed, one.id);
                if target {
                    looked.insert(self.known(&key, asked, now, passed, one.id));
                    self.targets.insert(key);
                } else if t.kind == Kind::Updates {
                    self.count(key, t.figures.first().map(|f| f.1), now);
                }
            }
            worn.extend(apart(&one.wear).into_iter().map(|w| (who.clone(), w)));
            for d in &one.drives {
                if self.once.insert((who.clone(), Kind::Drive, d.name.clone())) {
                    self.out.push(Line::new(now, What::Space, Kind::Drive, &who, &d.name).with("free", d.free as i64).with("total", d.total as i64));
                }
            }
        }
        for (who, w) in worn {
            self.worn(who, w, now);
        }
        self.targets.retain(|k| away.contains(&k.0) || told.contains_key(&k.0));
        for key in self.open.keys().filter(|k| !looked.contains(*k)).cloned().collect::<Vec<_>>() {
            match told.get(&key.0) {
                _ if away.contains(&key.0) => _ = self.towards.remove(&key),
                // Not asked for, it is listed only while it is silent (watched.rs).
                Some((_, Some(behind))) if key.1 == Kind::Router => self.stand(key, if *behind { State::Fine } else { State::Unknown }, &[], now, passed, 0),
                Some((blind, _)) if blind.contains(&key.1) => _ = self.towards.remove(&key),
                _ => self.missing(key, now),
            }
        }
        self.towards.retain(|k, _| looked.contains(k) || self.open.contains_key(k));
        self.speed(seen.top, now);
        std::mem::take(&mut self.out)
    }

    /// The name that a computer has in the diary. One that has not said its name yet has none, unless the diary knows it.
    fn name(&mut self, one: &One, place: usize, now: i64, listed: &HashSet<u64>) -> Option<String> {
        let before = self.known.get(&one.id).map(|k| k.name.clone());
        let given = one.name.as_deref().map(str::trim).filter(|n| !n.is_empty() && one.id != 0);
        let name = match given {
            None if one.id == 0 => String::new(),
            None => return before,
            Some(given) => {
                if let Some(before) = before.clone().filter(|b| b == given || b.starts_with(&format!("{given} ("))) {
                    return Some(before);
                }
                let has = self.known.iter().find(|(id, k)| **id != one.id && k.name == given).map(|(id, _)| *id);
                match has {
                    // Two of one name are told apart by their places in the list, as elsewhere.
                    Some(other) if listed.contains(&other) => format!("{given} ({place})"),
                    // It is listed at another address than before.
                    Some(other) if before.is_none() => {
                        let known = self.known.remove(&other)?;
                        self.known.insert(one.id, Known { day: None, ..known });
                        return Some(given.to_string());
                    }
                    _ => given.to_string(),
                }
            }
        };
        if before.as_ref() == Some(&name) {
            return before;
        }
        // A new name takes along all that is known by the old one, of which nothing more is heard.
        if let Some(before) = before {
            self.rename(&before, &name);
            self.out.push(Line::new(now, What::Named, Kind::Computer, &before, &name).with("id", one.id as i64));
        }
        let new = Known { first: Some(now), ..Default::default() };
        let known = self.known.entry(one.id).or_insert(new);
        known.name = name.clone();
        known.day = None;
        Some(name)
    }

    fn rename(&mut self, before: &str, name: &str) {
        let to = |k: Key| if k.0 == before { (name.to_string(), k.1, k.2) } else { k };
        self.open = std::mem::take(&mut self.open).into_iter().map(|(k, v)| (to(k), v)).collect();
        self.rest = std::mem::take(&mut self.rest).into_iter().map(|(k, v)| (to(k), v)).collect();
        self.towards = self.towards.drain().map(|(k, v)| (to(k), v)).collect();
        self.lines = self.lines.drain().map(|(k, v)| (to(k), v)).collect();
        self.wear = self.wear.drain().map(|(k, v)| (to(k), v)).collect();
        self.counts = self.counts.drain().map(|(k, v)| (to(k), v)).collect();
        for set in [&mut self.once, &mut self.warm, &mut self.targets] {
            *set = set.drain().map(to).collect();
        }
    }

    /// This computer does not start anew while the program runs. So when its start seems to lie elsewhere than before, its
    /// clock was set, and the other computers' starts lie elsewhere by as much.
    fn set_clock(&mut self, now: i64, seen: &Seen) {
        let Some(uptime) = seen.all.iter().find(|o| o.id == 0).and_then(|o| o.uptime) else { return };
        let start = now - uptime as i64;
        let by = self.start.replace(start).map_or(0, |before| start - before);
        if by.abs() > 2 {
            for known in self.known.values_mut().filter(|k| k.measured) {
                (known.boot, known.seen) = (known.boot.map(|b| b + by), known.seen.map(|s| s + by));
            }
        }
    }

    /// Whether it is known now if something answers. Gives the key of the thing that says it is not.
    fn known(&mut self, of: &Key, known: bool, now: i64, passed: i64, id: u64) -> Key {
        let key = (of.0.clone(), Kind::Unknown, target(of.1, &of.2));
        self.stand(key.clone(), when(!known), &[], now, passed, id);
        key
    }

    /// Notes how many updates wait when that is another number, so that the diary has the one of now.
    fn count(&mut self, key: Key, count: Option<i64>, now: i64) {
        let Some(open) = self.open.get_mut(&key) else {
            self.counts.remove(&key);
            return;
        };
        // The line that they wait has the first one.
        let (written, known) = self.counts.entry(key.clone()).or_insert((count, now));
        if count.is_some() {
            *known = now;
        }
        // One time that they could not be counted says nothing.
        if *written == count || (count.is_none() && now - *known < GONE) {
            return;
        }
        *written = count;
        open.figures = count.map(|n| ("count", n)).into_iter().collect();
        self.out.push(whole(Line::new(now, What::Space, key.1, &key.0, &key.2).with("since", open.since), &open.figures));
    }

    /// Notes a start of a computer, and once a day since when it has been running.
    fn started(&mut self, one: &One, who: &str, now: i64, settled: bool) {
        let today = day_of(now);
        let Some(known) = self.known.get_mut(&one.id) else { return };
        if let Some(uptime) = one.uptime.filter(|_| one.answers) {
            // This computer's own clock may still be wrong just after its start.
            if !settled {
                return;
            }
            // Another start than the one known, and after it was last seen running: clocks drift apart in the weeks between.
            let boot = now - uptime as i64;
            let later = |than: Option<i64>, by: i64| than.is_some_and(|t| boot > t + by);
            let again = later(known.boot, APART) && later(known.seen, -APART) && !(one.id == 0 && known.measured);
            (known.boot, known.seen, known.measured) = (Some(boot), Some(now), true);
            if again {
                known.day = Some(today);
                self.out.push(Line::new(boot, What::Started, Kind::Computer, who, "").with("boot", boot).with("id", one.id as i64));
                return;
            }
        }
        if known.day != Some(today) {
            known.day = Some(today);
            let line = Line::new(now, What::Up, Kind::Computer, who, "");
            let line = known.boot.map_or(line.clone(), |b| line.with("boot", b));
            self.out.push(line.with("id", one.id as i64));
        }
    }

    /// Takes how one thing stands now.
    fn stand(&mut self, key: Key, state: State, figures: &[(&'static str, i64)], now: i64, passed: i64, id: u64) {
        let (begins, ends) = holds(key.1);
        let towards = self.towards.get(&key).copied();
        let Some(open) = self.open.get_mut(&key) else {
            let State::Bad { level, ago } = state else {
                self.towards.remove(&key);
                return;
            };
            let since = if let Some(Towards::Beginning(since)) = towards { since } else { now - ago as i64 };
            if now - since < begins {
                self.towards.insert(key, Towards::Beginning(since));
                return;
            }
            self.towards.remove(&key);
            // What a computer has when it is first looked at did not begin then.
            let found = self.known.get(&id).and_then(|k| k.first).is_some_and(|first| now - first < GONE) && key.1 != Kind::Silent;
            let lines = self.lines.entry(key.clone()).or_default();
            // Room for its end too.
            let told = *lines + 2 <= LINES;
            if told {
                *lines += 1;
                let line = Line::new(since, if found { What::Found } else { What::Began }, key.1, &key.0, &key.2);
                let line = if level > 0 { line.with("level", level as i64) } else { line };
                self.out.push(whole(line, figures));
            }
            self.open.insert(key, Open { since, out: now - since, level, told, figures: figures.to_vec() });
            return;
        };
        match state {
            State::Unknown => {
                self.towards.remove(&key);
            }
            State::Same => {
                open.out += passed;
                self.towards.remove(&key);
            }
            State::Bad { level, .. } => {
                open.out += passed;
                open.figures = figures.to_vec();
                if level == open.level {
                    self.towards.remove(&key);
                    return;
                }
                let since = match towards {
                    Some(Towards::Level(to, since)) if to == level => since,
                    _ => now,
                };
                if now - since < 60 {
                    self.towards.insert(key, Towards::Level(level, since));
                    return;
                }
                open.level = level;
                self.towards.remove(&key);
                let lines = self.lines.entry(key.clone()).or_default();
                if open.told && *lines + 2 <= LINES {
                    *lines += 1;
                    self.out.push(whole(Line::new(since, What::Changed, key.1, &key.0, &key.2).with("level", level as i64), figures));
                }
            }
            State::Fine => {
                let since = if let Some(Towards::Over(since)) = towards { since } else { now };
                if now - since < ends {
                    self.towards.insert(key, Towards::Over(since));
                    return;
                }
                open.figures = figures.to_vec();
                self.over(key, What::Ended, since);
            }
        }
    }

    /// Something open of which nothing is heard any more, though its computer answers or is no longer listed.
    fn missing(&mut self, key: Key, now: i64) {
        let since = if let Some(Towards::Gone(since)) = self.towards.get(&key).copied() { since } else { now };
        if now - since < GONE {
            self.towards.insert(key, Towards::Gone(since));
        } else {
            if let Some(o) = self.open.get_mut(&key) {
                o.figures.clear();
            }
            self.over(key, What::Gone, since);
        }
    }

    fn over(&mut self, key: Key, what: What, at: i64) {
        self.towards.remove(&key);
        let Some(o) = self.open.remove(&key) else { return };
        if o.told {
            *self.lines.entry(key.clone()).or_default() += 1;
            let line = Line::new(at, what, key.1, &key.0, &key.2).with("since", o.since).with("out", o.out);
            self.out.push(whole(line, &o.figures));
        } else {
            self.add_rest(key, o.out);
        }
    }

    fn add_rest(&mut self, key: Key, out: i64) {
        let r = self.rest.entry(key).or_default();
        *r = Rest { count: r.count + 1, out: r.out + out, longest: r.longest.max(out) };
    }

    /// Nothing was looked at from `from` on, for so many seconds.
    fn pause(&mut self, from: i64, seconds: i64) {
        let key: Key = (String::new(), Kind::Computer, String::new());
        let lines = self.lines.entry(key.clone()).or_default();
        if *lines < LINES {
            *lines += 1;
            self.out.push(Line::new(from, What::Paused, Kind::Computer, "", "").with("seconds", seconds));
        } else {
            self.add_rest(key, seconds);
        }
    }

    /// Writes what came and went too often for a line each.
    fn flush(&mut self, now: i64) {
        for (key, r) in std::mem::take(&mut self.rest) {
            self.out.push(Line::new(self.before.unwrap_or(now), What::More, key.1, &key.0, &key.2).with("count", r.count).with("out", r.out).with("longest", r.longest));
        }
    }

    /// Begins a day with what is still so, so that nobody has to look in the days before it.
    fn new_day(&mut self, now: i64) {
        self.day = Some(day_of(now));
        self.lines.clear();
        self.once.clear();
        self.top = None;
        for (key, o) in &mut self.open {
            o.told = true;
            let line = Line::new(now, What::Still, key.1, &key.0, &key.2).with("since", o.since).with("out", o.out);
            let line = if o.level > 0 { line.with("level", o.level as i64) } else { line };
            self.out.push(whole(line, &o.figures));
        }
        // A computer that does not answer now is known by its name all the same.
        for known in self.known.values_mut() {
            known.day = None;
        }
    }

    /// Writes the wear of a disk once a day, for the next one to go by, and when it is another than before.
    fn worn(&mut self, who: String, w: Wear, now: i64) {
        let (key, used) = ((who, Kind::Wear, disk(w.tag as i64, &w.name)), w.used as i64);
        let before = self.wear.insert(key.clone(), (used, w.name.clone()));
        let first = self.once.insert(key.clone());
        // Plugged in elsewhere, it has another name and is as worn as before.
        if first || before != Some((used, w.name.clone())) {
            let what = if before.is_some_and(|b| b.0 != used) { What::Changed } else { What::Space };
            let line = Line::new(now, what, key.1, &key.0, &w.name).with("used", used);
            self.out.push(if w.tag == 0 { line } else { line.with("tag", w.tag as i64) });
        }
    }

    /// Writes the top speed once a day, and when a check finds another by a fifth or more.
    fn speed(&mut self, top: Option<f64>, now: i64) {
        let Some(top) = top.filter(|t| t.is_finite() && *t > 0.0).map(|t| t as i64) else { return };
        if self.top.is_some_and(|before| (top - before).abs() * 5 < before) {
            return;
        }
        let lines = self.lines.entry((String::new(), Kind::Speed, String::new())).or_default();
        if *lines < LINES {
            *lines += 1;
            self.top = Some(top);
            self.out.push(Line::new(now, What::Top, Kind::Speed, "", "").with("speed", top));
        }
    }
}

/// The book and its file. Only the thread that writes the log has one.
#[derive(Default)]
pub struct Keeper {
    book: Option<Book>,
    /// Lines that the disk has not taken yet.
    waiting: Vec<Line>,
    /// How large the day's file is, as far as it was written here.
    size: usize,
}

impl Keeper {
    pub fn look(&mut self, places: &crate::log::Places, seen: &Seen, now: i64, settled: bool) {
        let book = self.book.get_or_insert_with(|| {
            let last = move |places: &crate::log::Places| {
                let newest = crate::log::diaries(places).into_iter().map(|d| d.0).filter(|d| *d <= day_of(now)).max();
                (newest, newest.map_or(Vec::new(), |d| crate::diary::read(places, d, d).0))
            };
            // The newest is in the program's own folder, but for the first moments after the log was off for long. So the log does
            // not wait for a place that gives no answer.
            let all = places.clone();
            let answer = crate::aside::once(std::time::Duration::from_secs(5), move || last(&all));
            let (newest, lines) = answer.unwrap_or_else(|| last(&crate::log::Places::only(places.own.clone())));
            Book::open(&in_order(lines), newest, crate::log::last_row(&places.own), now)
        });
        let day = day_of(now);
        if book.day != Some(day) {
            self.size = 0;
        }
        let mut lines = book.look(now, seen, settled);
        for l in lines.iter_mut().filter(|l| l.what == What::Started && l.who.is_empty()) {
            // Windows' list of events gives it, through a service of its own.
            let before = |boot| crate::aside::once(std::time::Duration::from_secs(10), move || crate::stopped::before(boot)).flatten();
            let stop = l.figure("boot").and_then(before).map_or(0, |s| s as i64);
            l.figures.push(("stop".into(), stop));
        }
        self.waiting.extend(lines);
        if self.waiting.is_empty() {
            return;
        }
        if self.size < crate::diary::LARGEST {
            match crate::diary::add(&places.own, day, &self.waiting) {
                Ok(size) => self.size = size,
                Err(_) => {
                    let past = self.waiting.len().saturating_sub(WAITING);
                    self.waiting.drain(..past);
                    return;
                }
            }
        }
        self.waiting.clear();
    }

    /// The log is off: what happens now is not written, and the book is read again when it is on.
    pub fn close(&mut self) {
        *self = Keeper::default();
    }
}

/// By the time, a thing's end before another beginning of it at the same second.
fn in_order(mut lines: Vec<Line>) -> Vec<Line> {
    lines.sort_by_key(|l| (l.at, matches!(l.what, What::Began | What::Found)));
    lines
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dates::DAY_SECONDS;
    use crate::more::{Battery, Container, Standing};
    use crate::watched::{Protection, Reach, Watched};

    const NOON: i64 = 20_811 * DAY_SECONDS + 43_200;
    const GB: u64 = 1 << 30;

    /// This computer as a test sets it, and a listed one.
    #[derive(Clone, Default)]
    struct Set {
        drives: Drives,
        more: More,
        hot: [Option<bool>; 2],
        nas: Option<One>,
        top: Option<f64>,
        /// The processor's temperature does not come, or is not shown.
        cold: bool,
        hidden: bool,
    }

    impl Set {
        fn seen(&self) -> Seen {
            let f = Facts { drives: &self.drives, more: &self.more, hot: self.hot, celsius: [Some(96.4).filter(|_| !self.cold), None], wanted: wanted([Some(4.0); 2], !self.hidden) };
            Seen { all: std::iter::once(one(0, None, &f, &Rules::default())).chain(self.nas.clone()).collect(), top: self.top }
        }
    }

    /// Looks every ten seconds from one time to another, and gives the lines but for those of each day.
    fn run(b: &mut Book, from: i64, to: i64, set: &Set) -> Vec<Line> {
        let every: Vec<Line> = (from..to).step_by(EVERY as usize).flat_map(|at| b.look(at, &set.seen(), true)).collect();
        every.into_iter().filter(|l| !matches!(l.what, What::Up | What::Space | What::Watches | What::Still) && l.kind != Kind::Unknown).collect()
    }

    fn said(lines: &[Line]) -> Vec<(What, Kind, &str, i64)> {
        lines.iter().map(|l| (l.what, l.kind, l.about.as_str(), l.at)).collect()
    }

    fn drive(free: u64) -> Drives {
        Drives { drives: vec![Drive { name: "C:".into(), total: 1000 * GB, free: free * GB }], ..Default::default() }
    }

    fn reach(answer: Answer) -> More {
        More { reach: vec![Reach { target: Target::Internet, name: String::new(), answer, ms: None, lost: None }], ..Default::default() }
    }

    fn after_a_quarter(set: &Set) -> (Book, i64) {
        let mut b = Book::default();
        assert!(run(&mut b, NOON, NOON + 1000, set).is_empty());
        (b, NOON + 1000)
    }

    /// After a sleep every other computer has been silent for as long as this one slept, until it is asked again. That is
    /// no silence of theirs, and one that is really gone has been so since this computer woke, as far as it can tell.
    #[test]
    fn the_time_this_computer_slept_is_nobodys_silence() {
        let nas = |quiet| Some(One { id: 7, name: Some("nas".into()), answers: quiet == 0, quiet: Some(quiet).filter(|q| *q > 0), ..Default::default() });
        let mut set = Set { nas: nas(0), more: reach(Answer::Yes), ..Default::default() };
        let (mut b, t) = after_a_quarter(&set);
        let woke = t + 8 * 3600;
        set = Set { nas: nas(8 * 3600), more: reach(Answer::Out), ..Default::default() };
        let mut lines = run(&mut b, woke, woke + 30, &set);
        set = Set { nas: nas(0), more: reach(Answer::Yes), ..Default::default() };
        lines.extend(run(&mut b, woke + 30, woke + 600, &set));
        assert_eq!(said(&lines), [(What::Paused, Kind::Computer, "", t - 10)]);
        // The same once more, and this time neither comes back.
        let again = woke + 600 + 8 * 3600;
        set = Set { nas: nas(8 * 3600), more: reach(Answer::Out), ..Default::default() };
        let lines = run(&mut b, again, again + 600, &set);
        let begun: Vec<_> = lines.iter().filter(|l| l.what == What::Began).map(|l| (l.kind, l.at)).collect();
        assert_eq!(begun, [(Kind::Internet, again), (Kind::Silent, again)]);
    }

    /// A temperature that was read and does not come any more is noted after ten minutes, also when the program was
    /// started again meanwhile; one that never was, and one that the person hid, is not missed.
    #[test]
    fn a_temperature_that_stops_coming_is_noted() {
        let on = Set::default();
        let cold = Set { cold: true, ..Default::default() };
        let (mut b, t) = after_a_quarter(&on);
        assert!(run(&mut b, t, t + 590, &cold).is_empty() && run(&mut b, t + 590, t + 700, &on).is_empty());
        assert_eq!(said(&run(&mut b, t + 700, t + 1400, &cold)), [(What::Began, Kind::Heat, "CPU", t + 700)]);
        let back = run(&mut b, t + 1400, t + 1500, &on);
        assert_eq!((said(&back), back[0].figure("out")), (vec![(What::Ended, Kind::Heat, "CPU", t + 1400)], Some(690)));
        assert!(run(&mut b, t + 1500, t + 4000, &Set { cold: true, hidden: true, ..Default::default() }).is_empty());
        // Never read, so not missed.
        assert!(run(&mut Book::default(), NOON, NOON + 3000, &cold).is_empty());
        // The day's line tells the next start that it was there.
        let mut before = Book::default();
        let day: Vec<Line> = (NOON..NOON + 100).step_by(10).flat_map(|at| before.look(at, &on.seen(), true)).collect();
        let mut after = Book::open(&day, Some(day_of(NOON)), Some(NOON + 100), NOON + 110);
        assert_eq!(said(&run(&mut after, NOON + 110, NOON + 1000, &cold)), [(What::Began, Kind::Heat, "CPU", NOON + 110)]);
    }

    /// A disk's wear has a line each day for the next to go by, and one when it is another percent.
    #[test]
    fn a_disks_wear_is_noted_when_it_changes() {
        let worn = |used| Set { more: More { wear: vec![Wear { name: "nvme0 SSD".into(), tag: 0, used }], ..Default::default() }, ..Default::default() };
        let of = |lines: Vec<Line>| lines.into_iter().filter(|l| l.kind == Kind::Wear).map(|l| (l.what, l.figure("used").unwrap())).collect::<Vec<_>>();
        let mut b = Book::default();
        let mut every: Vec<Line> = Vec::new();
        for (at, used) in [(0, 7), (10, 7), (20, 8), (30, 8)] {
            every.extend(b.look(NOON + at, &worn(used).seen(), true));
        }
        assert_eq!(of(every.clone()), [(What::Space, 7), (What::Changed, 8)]);
        let mut next = Book::open(&every, Some(day_of(NOON)), Some(NOON + 40), NOON + 50);
        assert!(of(next.look(NOON + 50, &worn(8).seen(), true)).is_empty());
        assert_eq!(of(next.look(NOON + DAY_SECONDS, &worn(8).seen(), true)), [(What::Space, 8)]);
        assert_eq!(of(next.look(NOON + DAY_SECONDS + 10, &worn(9).seen(), true)), [(What::Changed, 9)]);
    }

    #[test]
    fn a_change_gets_a_line_when_it_has_held_and_the_line_has_its_true_time() {
        let mut set = Set { drives: drive(500), ..Default::default() };
        let (mut b, t) = after_a_quarter(&set);
        set.drives = drive(100);
        assert!(run(&mut b, t, t + 60, &set).is_empty());
        assert_eq!(said(&run(&mut b, t + 60, t + 600, &set)), [(What::Began, Kind::Drive, "C:", t)]);
        // Just above its limit it is not over, and a moment above it is not either.
        set.drives = drive(155);
        assert!(run(&mut b, t + 600, t + 1200, &set).is_empty());
        set.drives = drive(400);
        assert!(run(&mut b, t + 1200, t + 1230, &set).is_empty());
        set.drives = drive(100);
        assert!(run(&mut b, t + 1230, t + 1800, &set).is_empty());
        set.drives = drive(400);
        let lines = run(&mut b, t + 1800, t + 2400, &set);
        assert_eq!(said(&lines), [(What::Ended, Kind::Drive, "C:", t + 1800)]);
        assert_eq!((lines[0].figure("since"), lines[0].figure("free")), (Some(t), Some(400 * GB as i64)));
    }

    /// Every kind that is watched has its line at both ends.
    #[test]
    fn each_kind_of_trouble_begins_and_ends() {
        use crate::drives::Disk;
        let disk = |health| vec![Disk { name: "WD Red".into(), health, tag: 7 }];
        let battery = |charge, plugged, health| Some(Battery { charge, plugged, health: Some(health), ups: false, draining: !plugged });
        let guards = |g| Some(Protection { antivirus: g, firewall: g, bitlocker: g });
        let well = Set {
            drives: Drives { disks: disk(Health::Good), arrays: disk(Health::Good), ..drive(500) },
            more: More {
                uptime: None,
                updates: Some(0),
                battery: battery(90, true, 95),
                watched: vec![Watched { name: "backup".into(), running: Some(true) }],
                protection: guards(Guard::On),
                ..reach(Answer::Yes)
            },
            hot: [Some(false), Some(false)],
            ..Default::default()
        };
        let ill = Set {
            drives: Drives { disks: disk(Health::Warning), arrays: disk(Health::Bad), ..drive(50) },
            more: More {
                updates: Some(3),
                restart: true,
                battery: battery(9, false, 60),
                watched: vec![Watched { name: "backup".into(), running: Some(false) }],
                protection: guards(Guard::Off),
                containers: vec![Container { name: "web".into(), standing: Standing::Failed }],
                ..reach(Answer::Out)
            },
            hot: [Some(true), Some(true)],
            ..Default::default()
        };
        let (mut b, t) = after_a_quarter(&well);
        let kinds = |lines: &[Line], what| {
            let mut all: Vec<Kind> = lines.iter().filter(|l| l.what == what).map(|l| l.kind).collect();
            all.sort();
            all
        };
        let all = [
            Kind::Internet, Kind::Service, Kind::Drive, Kind::Disk, Kind::Raid, Kind::Container, Kind::Hot, Kind::Hot, Kind::Unplugged, Kind::Low, Kind::Worn, Kind::Antivirus,
            Kind::Firewall, Kind::BitLocker, Kind::Restart, Kind::Updates,
        ];
        let begun = run(&mut b, t, t + 1000, &ill);
        assert_eq!((begun.len(), kinds(&begun, What::Began)), (all.len(), all.to_vec()));
        // The container is not among those that are not running any more, which takes longest to be sure of.
        let over = run(&mut b, t + 1000, t + 3000, &well);
        let but_one: Vec<Kind> = all.into_iter().filter(|k| *k != Kind::Container).collect();
        assert_eq!((kinds(&over, What::Ended), kinds(&over, What::Gone)), (but_one, vec![Kind::Container]));
    }

    /// Two disks of one model, whose order changes and of which one gets worse.
    #[test]
    fn a_disk_that_gets_worse_is_told_apart_from_its_twin() {
        use crate::drives::Disk;
        let disk = |health, tag| Disk { name: "WD Red".into(), health, tag };
        let mut set = Set::default();
        set.drives.disks = vec![disk(Health::Good, 4), disk(Health::Warning, 9)];
        let mut b = Book::default();
        assert_eq!(said(&run(&mut b, NOON, NOON + 100, &set)), [(What::Found, Kind::Disk, "WD Red (2)", NOON)]);
        set.drives.disks = vec![disk(Health::Bad, 9), disk(Health::Good, 4)];
        let lines = run(&mut b, NOON + 100, NOON + 400, &set);
        assert_eq!(said(&lines), [(What::Changed, Kind::Disk, "WD Red (2)", NOON + 100)]);
        assert_eq!(lines[0].figure("level"), Some(1));
    }

    fn nas(quiet: Option<u64>) -> Option<One> {
        Some(if quiet.is_some() { silent(7, None, quiet) } else { One { id: 7, name: Some("nas".into()), answers: true, uptime: Some(90_000), ..Default::default() } })
    }

    #[test]
    fn a_silent_computer_has_a_line_from_its_last_answer_to_the_next() {
        let mut set = Set { nas: nas(None), ..Default::default() };
        let (mut b, t) = after_a_quarter(&set);
        let mut lines = Vec::new();
        for s in (0..600).step_by(10) {
            set.nas = nas(Some(s + 5));
            lines.extend(b.look(t + s as i64, &set.seen(), true));
        }
        assert_eq!(said(&lines), [(What::Began, Kind::Silent, "", t - 5)]);
        assert_eq!(lines[0].who, "nas");
        set.nas = nas(None);
        let over = run(&mut b, t + 600, t + 700, &set);
        assert_eq!((said(&over), over[0].figure("out")), (vec![(What::Ended, Kind::Silent, "", t + 600)], Some(595)));
        // One that has not answered since the start says nothing by its silence.
        let mut b = Book::default();
        set.nas = Some(silent(9, None, None));
        assert!(run(&mut b, NOON, NOON + 4000, &set).is_empty());
    }

    /// What a computer that is away had is neither over nor gone, and what was not known of this one is not either.
    #[test]
    fn what_is_not_known_neither_begins_nor_ends() {
        let mut set = Set { more: reach(Answer::Out), nas: nas(None), ..Default::default() };
        set.nas.as_mut().unwrap().things = vec![Thing { kind: Kind::Restart, about: String::new(), state: BAD, figures: vec![] }];
        let mut b = Book::default();
        assert_eq!(run(&mut b, NOON, NOON + 100, &set).len(), 2);
        set.nas = Some(silent(7, None, None));
        set.more = reach(Answer::Unknown);
        assert!(run(&mut b, NOON + 100, NOON + 9000, &set).is_empty());
        set.more = reach(Answer::Yes);
        let lines = run(&mut b, NOON + 9000, NOON + 9100, &set);
        assert_eq!((said(&lines), lines[0].figure("out")), (vec![(What::Ended, Kind::Internet, "", NOON + 9000)], Some(150)), "the time not known does not count");
    }

    /// While nobody is signed in on a computer, its service tells less. None of the troubles that it had is called over or
    /// gone for that, however long it lasts; what goes on after sign-in is not told anew, and what is well then is over.
    #[cfg(windows)]
    #[test]
    fn a_shorter_list_before_sign_in_ends_no_trouble() {
        use crate::drives::Disk;
        let gate = |g| Some(Protection { antivirus: g, firewall: g, bitlocker: g });
        let reach_all = |answer| [Target::Internet, Target::Device].map(|target| Reach { target, name: if target == Target::Device { "tv".into() } else { String::new() }, answer, ms: None, lost: None }).to_vec();
        let theirs = |health, holds, runs, guard, answer, updates| {
            let drives = Drives { disks: vec![Disk { name: "WD Red".into(), health, tag: 7 }], ..drive(500) };
            let battery = Some(Battery { charge: 90, plugged: true, health: Some(holds), ups: false, draining: false });
            let watched = vec![Watched { name: "backup".into(), running: Some(runs) }];
            (drives, More { battery, watched, reach: reach_all(answer), protection: gate(guard), updates: Some(updates), uptime: Some(90_000), ..Default::default() })
        };
        // As it goes over the network, so that what is missing there is missing here.
        let told = |(drives, more): &(Drives, More)| {
            let body = format!(r#"{{"version":"1.2.0","host":"nas","at":1,"cpu":1.0,{},{}}}"#, crate::drives::json(drives), crate::more::json(more, 20));
            let read = crate::other::read(body.as_bytes()).unwrap();
            let f = Facts { drives: &read.drives, more: &read.more, hot: [None; 2], celsius: [None; 2], wanted: [None; 2] };
            one(7, Some("nas".into()), &f, &Rules::default())
        };
        let ill = theirs(Health::Bad, 60, false, Guard::Off, Answer::Out, 3);
        let well = theirs(Health::Good, 95, true, Guard::On, Answer::Yes, 0);
        let plain = Battery { charge: 90, plugged: true, health: None, ups: false, draining: false };
        let early = (drive(500), More { battery: Some(plain), uptime: Some(200), blind: vec![crate::more::NOT_SIGNED_IN.into()], ..Default::default() });
        let mut b = Book::default();
        let mut set = Set { nas: Some(told(&well)), ..Default::default() };
        run(&mut b, NOON, NOON + 1000, &set);
        set.nas = Some(told(&ill));
        let begun = run(&mut b, NOON + 1000, NOON + 3000, &set);
        assert_eq!(begun.iter().filter(|l| l.what == What::Began).count(), 9, "{:?}", said(&begun));
        set.nas = Some(told(&early));
        let quiet = |lines: Vec<Line>| lines.into_iter().filter(|l| [What::Began, What::Ended, What::Gone].contains(&l.what)).collect::<Vec<_>>();
        let lines = quiet(run(&mut b, NOON + 3000, NOON + 12_000, &set));
        assert!(lines.is_empty(), "{:?}", said(&lines));
        set.nas = Some(told(&ill));
        let lines = quiet(run(&mut b, NOON + 12_000, NOON + 14_000, &set));
        assert!(lines.is_empty(), "{:?}", said(&lines));
        set.nas = Some(told(&well));
        let lines = quiet(run(&mut b, NOON + 14_000, NOON + 17_000, &set));
        assert_eq!(lines.iter().filter(|l| l.what == What::Ended).count(), 9, "{:?}", said(&lines));
        // Not known is not good: what a person dismissed is kept only by a disk that says it is well.
        assert!(crate::other::read(format!(r#"{{"host":"nas","cpu":1.0,{}}}"#, crate::drives::json(&early.0)).as_bytes()).unwrap().drives.disks.is_empty());
    }

    /// The service gives the graphics' load and not its temperature, which the meters gave. That is only missing.
    #[test]
    fn a_temperature_that_only_the_meters_read_is_not_lost() {
        let of = |heat: Option<f64>, blind: Vec<String>| {
            let (none, more) = (Drives::default(), More { uptime: Some(9000), blind, ..Default::default() });
            let f = Facts { drives: &none, more: &more, hot: [None; 2], celsius: [Some(50.0), heat], wanted: [Some(true); 2] };
            one(7, Some("pc".into()), &f, &Rules::default())
        };
        let lost = |lines: Vec<Line>| lines.into_iter().filter(|l| l.kind == Kind::Heat && l.what == What::Began).map(|l| l.about).collect::<Vec<_>>();
        let at = |pc: One| Set { nas: Some(pc), ..Default::default() };
        let mut b = Book::default();
        assert!(lost(run(&mut b, NOON, NOON + 1000, &at(of(Some(45.0), vec![])))).is_empty());
        assert!(lost(run(&mut b, NOON + 1000, NOON + 5000, &at(of(None, vec![crate::more::NOT_SIGNED_IN.into()])))).is_empty());
        assert_eq!(lost(run(&mut b, NOON + 5000, NOON + 7000, &at(of(None, vec![])))), ["GPU"]);
    }

    /// A battery that goes down beside a weak charger is low all the while, also while only the service answers,
    /// which cannot tell. Once it is fuller it is over.
    #[test]
    fn a_battery_that_may_be_low_before_sign_in_goes_on() {
        let of = |charge, draining, early: bool| {
            let blind = if early { vec![crate::more::NOT_SIGNED_IN.to_string()] } else { vec![] };
            let more = More { battery: Some(Battery { charge, plugged: true, health: None, ups: false, draining }), uptime: Some(5000), blind, ..Default::default() };
            let none = Drives::default();
            let f = Facts { drives: &none, more: &more, hot: [None; 2], celsius: [None; 2], wanted: [None; 2] };
            one(7, Some("pc".into()), &f, &Rules::default())
        };
        let low = |lines: Vec<Line>| lines.into_iter().filter(|l| l.kind == Kind::Low).map(|l| l.what).collect::<Vec<_>>();
        let mut b = Book::default();
        let at = |charge, draining, early| Set { nas: Some(of(charge, draining, early)), ..Default::default() };
        assert_eq!(low(run(&mut b, NOON, NOON + 3000, &at(12, true, false))), [What::Found]);
        assert_eq!(low(run(&mut b, NOON + 3000, NOON + 6000, &at(12, false, true))), []);
        assert_eq!(low(run(&mut b, NOON + 6000, NOON + 9000, &at(12, true, false))), []);
        assert_eq!(low(run(&mut b, NOON + 9000, NOON + 9200, &at(30, false, true))), [What::Ended]);
        // One that is only being charged is not called low by it.
        assert_eq!(low(run(&mut b, NOON + 9200, NOON + 9900, &at(12, false, true))), []);
    }

    /// The hours in which this computer slept are a line of their own, and no part of an outage.
    #[test]
    fn a_sleep_is_not_an_outage() {
        let mut set = Set { more: reach(Answer::Yes), ..Default::default() };
        let (mut b, t) = after_a_quarter(&set);
        set.more = reach(Answer::Out);
        assert_eq!(run(&mut b, t, t + 600, &set).len(), 1);
        let woke = t + 590 + 7200;
        let lines = run(&mut b, woke, woke + 300, &set);
        assert_eq!((said(&lines), lines[0].figure("seconds")), (vec![(What::Paused, Kind::Computer, "", t + 590)], Some(7200)));
        set.more = reach(Answer::Yes);
        let lines = run(&mut b, woke + 300, woke + 400, &set);
        assert_eq!((lines[0].what, lines[0].figure("since"), lines[0].figure("out")), (What::Ended, Some(t - 60), Some(60 + 590 + 300 - 10 + 0)));
    }

    /// The program stops in an outage, with a restart waiting, and starts again: as if it had not, but for the pause.
    #[test]
    fn a_new_start_goes_on_where_the_diary_stopped() {
        let mut set = Set { more: More { restart: true, uptime: Some(5000), ..reach(Answer::Out) }, nas: nas(None), drives: drive(80), top: Some(1e7), ..Default::default() };
        let mut b = Book::default();
        let mut all = Vec::new();
        for at in (NOON..NOON + 1000).step_by(10) {
            all.extend(b.look(at, &set.seen(), true));
        }
        set.nas = nas(Some(70));
        all.extend(b.look(NOON + 1000, &set.seen(), true));
        let text: String = all.iter().map(Line::write).collect();
        let kept = crate::diary::parse(text.as_bytes());
        assert_eq!(kept, all);
        // Ten minutes later; the listed computer has not answered this run of the program yet.
        set.nas = Some(silent(7, None, None));
        set.more.uptime = Some(6600);
        let mut c = Book::open(&kept, Some(day_of(NOON)), Some(NOON + 1000), NOON + 1600);
        let lines: Vec<Line> = (NOON + 1600..NOON + 2000).step_by(10).flat_map(|at| c.look(at, &set.seen(), true)).collect();
        assert_eq!(said(&lines), [(What::Paused, Kind::Computer, "", NOON + 1000)]);
        set.more = More { uptime: Some(7000), ..reach(Answer::Yes) };
        set.nas = nas(None);
        set.nas.as_mut().unwrap().uptime = Some(92_000);
        let lines = run(&mut c, NOON + 2000, NOON + 4000, &set);
        assert_eq!(said(&lines), [(What::Ended, Kind::Internet, "", NOON + 2000), (What::Ended, Kind::Silent, "", NOON + 2000), (What::Ended, Kind::Restart, "", NOON + 2000)]);
        assert_eq!(lines.iter().map(|l| l.figure("out").unwrap()).collect::<Vec<_>>(), [60 + 1000 + 390, 70 + 390, 1390]);
        assert_eq!(lines[2].figure("since"), Some(NOON));
    }

    /// Each day's file says what still is so, so a start needs only the newest one, however long ago it began.
    #[test]
    fn a_day_begins_with_what_is_still_so() {
        let set = Set { more: More { restart: true, ..reach(Answer::Out) }, nas: nas(None), drives: drive(80), top: Some(1e7), ..Default::default() };
        let mut b = Book::default();
        run(&mut b, NOON, NOON + 43_200, &set);
        let midnight = NOON + 43_200;
        let lines = b.look(midnight, &set.seen(), true);
        let count = |what| lines.iter().filter(|l| l.what == what).count();
        // Updates of which nobody knows whether they wait are not among them.
        let own_day = local_day(midnight) != local_day(midnight - 10);
        if own_day {
            assert_eq!([What::Still, What::Up, What::Space, What::Watches, What::Top].map(count), [3, 2, 1, 3, 1]);
            assert_eq!(lines.len(), 10);
        }
        assert_eq!([What::Still, What::Up].map(count), [3, 2]);
        let c = Book::open(&lines, Some(day_of(midnight)), Some(midnight), midnight + 10);
        assert_eq!(c.open.keys().collect::<Vec<_>>(), b.open.keys().collect::<Vec<_>>());
        assert!(c.open.values().zip(b.open.values()).all(|(c, b)| c.since == b.since && (0..=10).contains(&(b.out - c.out))));
        // Ended before midnight and told after it: over all the same.
        let ended = Line::new(midnight - 30, What::Ended, Kind::Restart, "", "").with("since", NOON).with("out", 43_170);
        let c = Book::open(&in_order([lines, vec![ended]].concat()), Some(day_of(midnight)), Some(midnight), midnight + 10);
        assert!(!c.open.keys().any(|k| k.1 == Kind::Restart) && c.open.len() == 2);
    }

    #[test]
    fn a_start_of_a_computer_is_noted_once() {
        let up = |uptime| Set { more: More { uptime: Some(uptime), ..Default::default() }, ..Default::default() };
        let mut b = Book::default();
        assert!(b.look(NOON, &up(3000).seen(), true).iter().all(|l| l.what != What::Started), "the first look says nothing of a start");
        b.look(NOON + 10, &up(3010).seen(), true);
        let kept = [Line::new(NOON, What::Up, Kind::Computer, "", "").with("boot", NOON - 3000).with("id", 0), Line::new(NOON, What::Watches, Kind::Heat, "", "CPU")];
        // The same start, seen by clocks that have drifted apart by minutes.
        let mut c = Book::open(&kept, Some(day_of(NOON)), Some(NOON), NOON + 80);
        assert!(c.look(NOON + 80, &up(2780).seen(), true).is_empty());
        // Another start. The clock may still be wrong at first.
        let mut c = Book::open(&kept, Some(day_of(NOON)), Some(NOON), NOON + 1000);
        assert!(c.look(NOON + 1000, &up(100).seen(), false).iter().all(|l| l.what == What::Paused));
        assert_eq!(said(&c.look(NOON + 1010, &up(110).seen(), true)), [(What::Started, Kind::Computer, "", NOON + 900)]);
        assert!(c.look(NOON + 1020, &up(120).seen(), true).is_empty());
        // A listed computer that was away for a moment and has started meanwhile.
        let mut set = Set { nas: nas(None), ..Default::default() };
        let mut b = Book::default();
        b.look(NOON, &set.seen(), true);
        set.nas.as_mut().unwrap().uptime = Some(30);
        let lines = b.look(NOON + 60, &set.seen(), true);
        assert_eq!((said(&lines), lines[0].who.as_str()), (vec![(What::Started, Kind::Computer, "", NOON + 30)], "nas"));
    }

    /// While another computer is away, nobody knows whether what it looks for answers, also after a new start of the program.
    #[test]
    fn what_another_computer_saw_is_not_known_while_it_is_away() {
        let printer = || vec![Thing { kind: Kind::Device, about: "Printer".into(), state: State::Fine, figures: vec![] }];
        let on = Set { nas: Some(One { things: printer(), ..nas(None).unwrap() }), ..Default::default() };
        let off = |quiet| Set { nas: nas(quiet), ..Default::default() };
        let away = Set { nas: Some(silent(7, None, None)), ..Default::default() };
        let mut b = Book::default();
        let look = |b: &mut Book, from: i64, to: i64, set: &Set| (from..to).step_by(10).flat_map(|at| b.look(at, &set.seen(), true)).collect::<Vec<Line>>();
        let mut all = look(&mut b, NOON, NOON + 600, &on);
        all.extend(look(&mut b, NOON + 600, NOON + 900, &off(Some(90))));
        let unknown = |lines: &[Line]| lines.iter().filter(|l| l.kind == Kind::Unknown).map(|l| (l.what, l.about.clone(), l.at)).collect::<Vec<_>>();
        assert_eq!(unknown(&all), [(What::Found, "device Printer".to_string(), NOON + 600)]);
        let mut c = Book::open(&all, Some(day_of(NOON)), Some(NOON + 890), NOON + 900);
        assert!(unknown(&look(&mut c, NOON + 900, NOON + 1500, &away)).is_empty(), "it goes on");
        let back = look(&mut c, NOON + 1500, NOON + 1600, &on);
        assert_eq!(unknown(&back), [(What::Ended, "device Printer".to_string(), NOON + 1500)]);
        // Not looked for any more, and so not missed.
        let mut b = Book::default();
        look(&mut b, NOON, NOON + 600, &on);
        look(&mut b, NOON + 600, NOON + 700, &off(None));
        assert!(unknown(&look(&mut b, NOON + 700, NOON + 1500, &off(Some(90)))).is_empty());
    }

    /// This computer's clock is set forward by a day: no other computer was started by that.
    #[test]
    fn a_clock_that_is_set_starts_nobody() {
        let set = |uptime: u64| Set { more: More { uptime: Some(9000 + uptime), ..Default::default() }, nas: Some(One { uptime: Some(600 + uptime), ..nas(None).unwrap() }), ..Default::default() };
        let mut b = Book::default();
        let mut lines = Vec::new();
        for s in (0..2000).step_by(10) {
            let ahead = if s >= 1000 { DAY_SECONDS } else { 0 };
            lines.extend(b.look(NOON + s as i64 + ahead, &set(s).seen(), true));
        }
        assert!(lines.iter().all(|l| l.what != What::Started), "{lines:?}");
        // One that really is started after that is told.
        let mut again = set(2000);
        again.nas.as_mut().unwrap().uptime = Some(5);
        assert_eq!(b.look(NOON + 2000 + DAY_SECONDS, &again.seen(), true).iter().filter(|l| l.what == What::Started).count(), 1);
    }

    /// A line that drops all day long gets twelve lines, then one an hour, and the sums are right.
    #[test]
    fn what_flaps_does_not_flood_the_diary() {
        let mut b = Book::default();
        let midnight = NOON - 43_200;
        let (yes, no) = (Set { more: reach(Answer::Yes), ..Default::default() }, Set { more: reach(Answer::Out), ..Default::default() });
        let mut lines = Vec::new();
        for (i, at) in (midnight..midnight + DAY_SECONDS).step_by(10).enumerate() {
            // Two minutes out in every four.
            lines.extend(b.look(at, &if i / 12 % 2 == 0 { yes.clone() } else { no.clone() }.seen(), true));
        }
        // The last one goes on at midnight, and has its lines in the new day.
        lines.extend(run(&mut b, midnight + DAY_SECONDS, midnight + DAY_SECONDS + 20, &yes));
        let of = |what| lines.iter().filter(|l| l.kind == Kind::Internet && l.what == what).collect::<Vec<_>>();
        assert_eq!((of(What::Began).len() + of(What::Found).len(), of(What::Ended).len(), of(What::More).len()), (6, 7, 24));
        let sum = |all: &[&Line], name| all.iter().map(|l| l.figure(name).unwrap()).sum::<i64>();
        assert_eq!(7 + sum(&of(What::More), "count"), 360);
        assert_eq!(sum(&of(What::Ended), "out") + sum(&of(What::More), "out"), 360 * 170);
        assert_eq!(of(What::More)[3].figure("longest"), Some(170));
        assert!(lines.len() < 60, "{}", lines.len());
    }

    #[test]
    fn a_computer_keeps_its_name_at_a_new_address_and_two_of_one_name_are_told_apart() {
        let named = |id, name: &str| One { id, name: Some(name.into()), answers: true, ..Default::default() };
        let seen = |all: Vec<One>| Seen { all: std::iter::once(One { answers: true, ..Default::default() }).chain(all).collect(), top: None };
        let names = |lines: Vec<Line>| lines.into_iter().filter(|l| l.what == What::Up && !l.who.is_empty()).map(|l| l.who).collect::<Vec<_>>();
        let mut b = Book::default();
        assert_eq!(names(b.look(NOON, &seen(vec![named(7, "nas"), named(8, "nas")]), true)), ["nas", "nas (2)"]);
        assert!(names(b.look(NOON + 10, &seen(vec![named(8, "nas"), named(7, "nas")]), true)).is_empty(), "in another order");
        assert_eq!(names(b.look(NOON + 20, &seen(vec![named(8, "nas"), named(9, "nas")]), true)), ["nas"], "at another address");
        assert_eq!(b.known.len(), 3);
    }

    /// Most of a year with one computer and with sixteen others, each with its everyday changes. Says how large that is.
    #[test]
    fn a_year_stays_small() {
        let folder = crate::diary::tests::place("year");
        let places = crate::log::Places::only(folder.clone());
        let mut size = [0u64; 2];
        for (i, others) in [0u64, 16].into_iter().enumerate() {
            let mut k = Keeper::default();
            for at in (NOON..NOON + 7 * DAY_SECONDS).step_by(60) {
                let hour = at / 3600;
                let one = |id: u64| {
                    let f = drive(400 + (hour as u64 + id) % 90);
                    let more = More {
                        uptime: Some((at % (3 * DAY_SECONDS)) as u64),
                        restart: hour % 72 > 60,
                        updates: Some((hour % 48 > 30) as u32),
                        battery: Some(Battery { charge: 80, plugged: hour % 6 > 1, health: Some(90), ups: false, draining: false }),
                        ..reach(if at % 100_000 < 300 { Answer::Out } else { Answer::Yes })
                    };
                    let facts = Facts { drives: &f, more: &more, hot: [Some(hour % 24 == 5), None], celsius: [Some(50.0), None], wanted: [Some(true); 2] };
                    let mut one = one(id, Some(format!("computer-{id}")).filter(|_| id > 0), &facts, &Rules::default());
                    one.drives.push(Drive { name: "/srv/more".into(), total: 4000 * GB, free: 900 * GB });
                    one
                };
                k.look(&places, &Seen { all: (0..=others).map(one).collect(), top: None }, at, true);
            }
            size[i] = std::fs::read_dir(&folder).unwrap().map(|f| f.unwrap().metadata().unwrap().len()).sum::<u64>() * 365 / 7;
            std::fs::remove_dir_all(&folder).unwrap();
        }
        println!("a year of one computer {} KB, of seventeen {} KB", size[0] >> 10, size[1] >> 10);
        assert!(size[0] < 2 << 20 && size[1] < 20 << 20, "{size:?}");
    }
}
