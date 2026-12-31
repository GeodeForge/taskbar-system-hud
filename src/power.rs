//! What a computer draws, in watts. No part of a computer measures all of it, but for a laptop on its battery, so this
//! is an estimate: what the chips say of themselves, and for the rest a figure that a laptop learns on its battery and
//! that any other computer gets by its kind. Where too little is measured there is no figure, since a false one is worse.
//! The kinds and the sum are here, for both systems; the readings are in power_read.rs (Windows) and linux/power.rs.

/// What the power supply loses while the mains feeds the computer, on top of what comes out of it. The usual ones lose 10 to
/// 18 % at a low load, and a small board's plug some more.
const SUPPLY: f64 = 1.15;
#[cfg_attr(windows, allow(dead_code))]
const BOARD_SUPPLY: f64 = 1.2;
/// What the rest of a laptop draws until it has been learned: screen, board, disk and radio.
const LAPTOP_REST: f64 = 8.0;
/// The rest of a computer without a battery: board, memory where that is not measured, fans and a disk. It is more in the
/// large case that a separate graphics card needs, and less in a mini PC. The makers' sheets for eight desktop computers
/// without such a card give 7 to 23 W for all of it while it idles. A screen with a plug of its own is not counted.
const CARD_REST: f64 = 25.0;
const PLAIN_REST: f64 = 15.0;
const MINI_REST: f64 = 8.0;
/// What the screen of an All-in-One PC draws, since it has no plug of its own.
const SCREEN: f64 = 20.0;
/// What each disk that spins adds.
const SPINNING_DISK: f64 = 5.0;
/// One that sleeps, its motor stopped.
const SLEEPING_DISK: f64 = 0.5;
/// Some drivers of AMD's tell what the chip of a card draws and not the card: 255 W for a card of 300 W.
pub const CARD_OVER_CHIP: f64 = 1.17;
/// More than any computer that this program is for. A reading beyond it is a fault.
const MOST: f64 = 4000.0;

/// How a figure was made, the surest first.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum From {
    /// Measured for the whole computer, by its battery while it runs on it, or by a server's own power meter.
    Whole,
    /// The chips say what they draw, and the rest is what this laptop drew besides on its battery.
    Learned,
    /// The chips say what they draw, and a typical amount is added for the rest.
    Chips,
    /// Worked out from the processor's load alone, for a small board whose maker says what it draws.
    Load,
}

impl From {
    pub const ALL: [From; 4] = [From::Whole, From::Learned, From::Chips, From::Load];

    /// As /now and the log have it.
    pub fn word(self) -> &'static str {
        match self {
            From::Whole => "whole",
            From::Learned => "learned",
            From::Chips => "chips",
            From::Load => "load",
        }
    }

    pub fn from_word(word: &str) -> Option<From> {
        From::ALL.into_iter().find(|f| f.word() == word)
    }

    /// The one sentence on how the figure was made.
    pub fn sentence(self) -> &'static str {
        match self {
            From::Whole => texts!("Measured for the whole computer, by its battery or its own power meter."),
            From::Learned => texts!("Estimated: the processor and graphics report the power they use. The rest was learned while on battery."),
            From::Chips => texts!("Estimated: the processor and graphics report the power they use. The rest is a typical amount."),
            From::Load => texts!("Rough estimate: it is worked out only from how busy the processor is. Nothing is measured."),
        }
    }
}

/// For readings made in more than one of the ways, and for several computers.
const MIXED: &str = texts!("Worked out in more than one way: measured, or estimated from the chips or the processor's load.");

/// The ways in which the watts in a stretch of time were made.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Ways(pub u8);

impl Ways {
    pub fn add(&mut self, from: Option<From>) {
        self.0 |= from.map_or(0, |f| 1 << f as u8);
    }

    fn only(self) -> Option<From> {
        From::ALL.into_iter().find(|f| self.0 == 1 << *f as u8)
    }

    /// What to say of them, or nothing where there are no watts.
    pub fn sentence(self) -> Option<&'static str> {
        (self.0 != 0).then(|| self.only().map_or(MIXED, From::sentence))
    }

    /// The same as a word, for the web page.
    #[cfg_attr(windows, allow(dead_code))]
    pub fn word(self) -> Option<&'static str> {
        (self.0 != 0).then(|| self.only().map_or("mixed", From::word))
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Draw {
    pub watts: f64,
    pub from: From,
}

impl Draw {
    /// What another computer says it draws, if it makes sense.
    pub fn read(watts: Option<f64>, from: Option<&str>) -> Option<Draw> {
        Some(Draw { watts: watts.filter(|w| believable(*w))?, from: from.and_then(From::from_word)? })
    }

    /// As /now gives it, after the other figures.
    pub fn json(draw: Option<Draw>) -> String {
        match draw {
            Some(d) => format!(r#""watts":{:.1},"wattsFrom":"{}""#, d.watts, d.from.word()),
            None => r#""watts":null,"wattsFrom":null"#.into(),
        }
    }
}

/// Whether the time that has watts is clearly less than the time logged, so that the energy is that of a part of it and has to
/// say so.
pub fn partly(with: f64, logged: f64) -> bool {
    with < logged * 0.9
}

/// The case of a computer without a battery, as far as it changes what the rest of it draws.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum Case {
    #[default]
    Usual,
    /// A mini PC or a stick PC.
    Mini,
    /// The screen is built in.
    AllInOne,
    /// Built for a rack, or with more than one processor. Its fans and its board can draw many times what is added for a PC,
    /// and differ too much from one to the next for a typical amount, so the chips alone give no figure.
    Server,
}

impl Case {
    /// By the number that its maker gave it (SMBIOS, structure 3), whose highest bit tells of a lock. Most makers who do not
    /// say leave another number, which is taken for the usual case. `processors` are those with a socket of their own.
    pub fn of(number: u8, processors: usize) -> Case {
        match number & 0x7f {
            _ if processors > 1 => Case::Server,
            // Main server chassis, rack mount, multi-system, blade and its enclosure.
            17 | 23 | 25 | 28 | 29 => Case::Server,
            35 | 36 => Case::Mini,
            13 => Case::AllInOne,
            _ => Case::Usual,
        }
    }
}

/// Whether the maker and the name that a computer gives itself are those of a virtual machine. They are looked for as words,
/// since real computers have names that hold them, such as the laptop XENIA.
pub fn virtual_name(maker: &str, name: &str) -> bool {
    /// Words by themselves, and words that something may follow, such as VMware20.
    const WORDS: [&str; 4] = ["xen", "kvm", "domu", "bhyve"];
    const BEGINNINGS: [&str; 5] = ["virtual", "vmware", "qemu", "bochs", "openstack"];
    let both = format!("{maker} {name}").to_lowercase();
    let mut words = both.split(|c: char| !c.is_alphanumeric());
    words.any(|w| WORDS.contains(&w) || BEGINNINGS.iter().any(|b| w.starts_with(b)))
        || both.contains("google compute engine")
        || both.starts_with("amazon ec2") && !both.contains("metal")
}

fn believable(watts: f64) -> bool {
    watts.is_finite() && watts > 0.0 && watts <= MOST
}

/// The graphics that have a chip of their own.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum Card {
    /// None, or built into the processor, whose figure holds them.
    #[default]
    None,
    Watts(f64),
    /// There is one, and it gives no figure, so what the computer draws cannot be told.
    Unread,
}

/// What could be read in a second.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Read {
    /// What the whole computer draws, by a power meter of its own.
    pub whole: Option<f64>,
    /// What the battery says, only while nothing else feeds the computer: never what it takes while it is charged.
    pub battery: Option<Given>,
    /// The processor, with the memory where that is measured.
    pub processor: Option<f64>,
    pub card: Card,
    /// How busy the processor is, in percent.
    pub load: Option<f64>,
    /// The disks that spin when they are awake, and how many of them are known to sleep now.
    pub spinning: usize,
    pub asleep: usize,
}

/// What the batteries of a laptop say, all of them together: the watts that leave them, and the watt-hours that are left.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Given {
    pub rate: Option<f64>,
    pub left: Option<f64>,
}

/// Checks a battery's rate against the fall of what is left in it. One tablet's battery gave 0.3 W with its screen on, by a
/// rate in another unit than it should have, while its charge fell by some 3 W. A battery renews its figures once a second
/// or once in a minute and more, so it takes some minutes to tell.
#[derive(Default)]
struct Drain {
    /// Seconds since it began, and the least that was left in it so far.
    clock: f64,
    left: f64,
    /// The seconds' rates and the chips' watts since the last fall, added up. Not a number once one is missing.
    rate: f64,
    chips: f64,
    falls: std::collections::VecDeque<Fall>,
}

/// A moment at which less was left than before, with the sums since the fall before it.
struct Fall {
    at: f64,
    left: f64,
    rate: f64,
    chips: f64,
}

impl Drain {
    /// It takes this many falls after the first, over so many seconds, to tell the watts, and looks back so far.
    const FALLS: usize = 3;
    const SECONDS: f64 = 180.0;
    const BACK: f64 = 600.0;
    /// More left than before by so many watt-hours, and something fed it.
    const RISE: f64 = 0.1;

    /// What the computer draws, and what the chips took meanwhile. The battery's own rate where it is near the fall, since that is
    /// of this moment, brought to the fall's size, since a rate can be a third off and the fall is what was really given; else
    /// the fall. None until there is enough of it.
    fn second(&mut self, now: Option<Given>, chips: Option<f64>, passed: f64) -> Option<(f64, Option<f64>)> {
        let Some((given, left)) = now.and_then(|g| Some((g, g.left.filter(|l| l.is_finite() && *l >= 0.0)?))) else {
            *self = Drain::default();
            return None;
        };
        // Between two readings far apart the computer slept.
        if self.clock == 0.0 || !(0.0..=5.0).contains(&passed) || left > self.left + Drain::RISE {
            *self = Drain { clock: f64::MIN_POSITIVE, left, ..Drain::default() };
            return None;
        }
        self.clock += passed;
        self.rate += given.rate.unwrap_or(f64::NAN) * passed;
        self.chips += chips.unwrap_or(f64::NAN) * passed;
        if left < self.left {
            self.left = left;
            let fall = Fall { at: self.clock, left, rate: std::mem::take(&mut self.rate), chips: std::mem::take(&mut self.chips) };
            self.falls.push_back(fall);
            while self.falls.len() > Drain::FALLS + 1 && self.clock - self.falls[1].at >= Drain::BACK {
                self.falls.pop_front();
            }
        }
        let (first, last) = (self.falls.front()?, self.falls.back()?);
        let (seconds, count) = (last.at - first.at, self.falls.len() - 1);
        // One that has not fallen for long is no longer telling.
        if count < Drain::FALLS || seconds < Drain::SECONDS || self.clock - last.at > (3.0 * seconds / count as f64).max(Drain::SECONDS) {
            return None;
        }
        let mean = |of: fn(&Fall) -> f64| self.falls.iter().skip(1).map(of).sum::<f64>() / seconds;
        let (fall, rate, beside) = ((first.left - last.left) * 3600.0 / seconds, mean(|f| f.rate), mean(|f| f.chips));
        // The chips cannot take more than the whole, so such a battery counts in a unit of its own.
        if fall < beside * 0.9 {
            return None;
        }
        match given.rate.filter(|r| believable(*r) && (0.7..=1.4).contains(&(rate / fall))) {
            Some(now) => Some((now * fall / rate, chips)),
            None => Some((fall, Some(beside).filter(|b| b.is_finite()))),
        }
    }
}

/// What kind of computer this is, for what cannot be measured.
#[derive(Clone, Copy, PartialEq, Debug)]
#[cfg_attr(windows, allow(dead_code))]
#[cfg_attr(unix, allow(dead_code))]
pub enum Kind {
    Laptop,
    /// Any other, with its case.
    Plugged { case: Case },
    /// A virtual machine. What it can read is of the computer it runs on, whose battery it may even be given, or of nothing.
    Guest,
    /// A small board, with what its maker says it draws idle and at full load.
    Board { idle: f64, full: f64 },
}

/// What the rest of a laptop draws, learned while it runs on its battery: what the battery gives less what the chips
/// take. A battery tells of its draw late, so both are averaged over a minute, and the first minute is left out.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Rest {
    pub watts: f64,
    /// How many minutes it was learned from, an hour at most, so that an older laptop's rest goes on being learned.
    pub minutes: u32,
}

impl Rest {
    /// It counts from here on.
    const ENOUGH: u32 = 5;
    const MEMORY: u32 = 60;
    /// The rest of no laptop draws more, so a minute that says so was measured wrongly.
    const HIGHEST: f64 = 60.0;

    fn learn(&mut self, watts: f64) -> bool {
        if !(0.5..=Rest::HIGHEST).contains(&watts) {
            return false;
        }
        self.minutes = (self.minutes + 1).min(Rest::MEMORY);
        self.watts += (watts - self.watts) / self.minutes as f64;
        true
    }

    fn known(&self) -> Option<f64> {
        (self.minutes >= Rest::ENOUGH).then_some(self.watts)
    }
}

/// A minute on the battery, being averaged.
#[derive(Clone, Copy, Default)]
struct Minute {
    seconds: f64,
    whole: f64,
    chips: f64,
    first: bool,
}

pub struct Estimate {
    kind: Kind,
    rest: Rest,
    drain: Drain,
    minute: Option<Minute>,
    /// The rest has been learned further since it was last saved.
    fresh: u32,
}

impl Estimate {
    pub fn new(kind: Kind, rest: Rest) -> Estimate {
        let sound = rest.watts.is_finite() && (0.0..=Rest::HIGHEST).contains(&rest.watts);
        let rest = if sound { Rest { minutes: rest.minutes.min(Rest::MEMORY), ..rest } } else { Rest::default() };
        Estimate { kind, rest, drain: Drain::default(), minute: None, fresh: 0 }
    }

    /// The draw in a second, `passed` seconds after the one before.
    pub fn second(&mut self, read: &Read, passed: f64) -> Option<Draw> {
        if self.kind == Kind::Guest {
            return None;
        }
        let card = match read.card {
            Card::None => Some(0.0),
            Card::Watts(w) if believable(w) || w == 0.0 => Some(w),
            _ => None,
        };
        let chips = read.processor.filter(|w| believable(*w)).zip(card).map(|(a, b)| a + b);
        let drained = self.drain.second(read.battery, chips, passed).filter(|d| believable(d.0));
        self.learn(drained.and_then(|(whole, beside)| Some((whole, beside?))), passed);
        if let Some(watts) = drained.map(|d| d.0).or(read.whole.filter(|w| believable(*w))) {
            return Some(Draw { watts, from: From::Whole });
        }
        if self.kind == (Kind::Plugged { case: Case::Server }) {
            return None;
        }
        if let Some(chips) = chips {
            // On the battery nothing goes through the power supply.
            let supply = if read.battery.is_some() { 1.0 } else { SUPPLY };
            let from = if self.kind == Kind::Laptop && self.rest.known().is_some() { From::Learned } else { From::Chips };
            return Some(Draw { watts: (chips + self.rest(read.card) + self.disks(read)) * supply, from });
        }
        let Kind::Board { idle, full } = self.kind else { return None };
        // A card on a small board draws more than its maker's figures say.
        let load = read.load.filter(|_| read.card == Card::None)?.clamp(0.0, 100.0) / 100.0;
        Some(Draw { watts: (idle + (full - idle) * load) * BOARD_SUPPLY, from: From::Load })
    }

    fn rest(&self, card: Card) -> f64 {
        match self.kind {
            Kind::Laptop => self.rest.known().unwrap_or(LAPTOP_REST),
            Kind::Plugged { case } => {
                let rest = match card {
                    Card::None if case == Case::Mini => MINI_REST,
                    Card::None => PLAIN_REST,
                    _ => CARD_REST,
                };
                rest + if case == Case::AllInOne { SCREEN } else { 0.0 }
            }
            Kind::Board { .. } | Kind::Guest => 0.0,
        }
    }

    /// What the disks that spin draw. A laptop's is in its rest.
    fn disks(&self, read: &Read) -> f64 {
        if !matches!(self.kind, Kind::Plugged { .. }) {
            return 0.0;
        }
        let asleep = read.asleep.min(read.spinning);
        SPINNING_DISK * (read.spinning - asleep) as f64 + SLEEPING_DISK * asleep as f64
    }

    fn learn(&mut self, now: Option<(f64, f64)>, passed: f64) {
        // Between two readings far apart the computer slept, or did not read.
        let Some((whole, chips)) = now.filter(|_| self.kind == Kind::Laptop && (0.0..=5.0).contains(&passed)) else {
            self.minute = None;
            return;
        };
        let m = self.minute.get_or_insert(Minute { first: true, ..Default::default() });
        (m.seconds, m.whole, m.chips) = (m.seconds + passed, m.whole + whole * passed, m.chips + chips * passed);
        if m.seconds >= 60.0 {
            if !m.first && self.rest.learn((m.whole - m.chips) / m.seconds) {
                self.fresh += 1;
            }
            self.minute = Some(Minute::default());
        }
    }

    /// What was learned, to be kept, once there are five new minutes of it.
    pub fn to_keep(&mut self) -> Option<Rest> {
        (self.fresh >= Rest::ENOUGH).then(|| {
            self.fresh = 0;
            self.rest
        })
    }
}

/// Where the learned rest is kept: in tenths of a watt, and the minutes it was learned from.
const REST: crate::Name = name!("PowerRestTenths");
const REST_MINUTES: crate::Name = name!("PowerRestMinutes");

/// The estimate of this computer, a second after the other.
pub struct Power {
    estimate: Estimate,
    meters: crate::power_read::Meters,
    /// When it was last read, by a clock that goes on while the computer sleeps, so that what a battery lost asleep is not
    /// taken for what the computer draws.
    before: f64,
}

impl Power {
    pub fn open() -> Power {
        let kept = |name| crate::read_number(crate::OWN_KEY, name).unwrap_or(0);
        let rest = Rest { watts: kept(REST) as f64 / 10.0, minutes: kept(REST_MINUTES) };
        let meters = crate::power_read::Meters::open();
        Power { estimate: Estimate::new(meters.kind(), rest), meters, before: crate::power_read::clock() }
    }

    /// The same, read aside: the battery, the energy meters and the graphics cards are devices.
    pub fn aside() -> crate::aside::Aside<(Option<f64>, Option<f64>), Option<Draw>> {
        crate::aside::Aside::each_second(|| {
            let mut power = Power::open();
            move |(card, load)| power.look(card, load)
        })
    }

    /// `card` is what the graphics chip that the GPU meter reads says it draws, and `load` the processor's.
    pub fn look(&mut self, card: Option<f64>, load: Option<f64>) -> Option<Draw> {
        let now = crate::power_read::clock();
        let passed = now - std::mem::replace(&mut self.before, now);
        let read = self.meters.read(card, load);
        let draw = self.estimate.second(&read, passed);
        if let Some(rest) = self.estimate.to_keep() {
            let _ = crate::save_number(REST, (rest.watts * 10.0).round() as u32) && crate::save_number(REST_MINUTES, rest.minutes);
        }
        draw
    }
}

/// Energy as it is written: watt-hours up to a thousand of them, then kilowatt-hours.
pub fn energy(watt_hours: f64) -> String {
    match watt_hours {
        w if w < 9.95 => format!("{w:.1} Wh"),
        w if w < 999.5 => format!("{w:.0} Wh"),
        w if w < 99_950.0 => format!("{:.1} kWh", w / 1000.0),
        w => format!("{:.0} kWh", w / 1000.0),
    }
}

/// Watts as they are written.
#[cfg_attr(unix, allow(dead_code))]
pub fn watts(v: f64) -> String {
    if v < 9.95 {
        format!("{v:.1} W")
    } else {
        format!("{v:.0} W")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn on_mains(processor: f64, card: Card) -> Read {
        Read { processor: Some(processor), card, load: Some(30.0), ..Default::default() }
    }

    fn close(a: Option<Draw>, watts: f64, from: From) {
        let a = a.unwrap();
        assert!((a.watts - watts).abs() < 0.05 && a.from == from, "{a:?}, not {watts} {from:?}");
    }

    /// The chips and an allowance by the kind of computer, the same on both systems, and what the power supply loses.
    #[test]
    fn each_kind_of_computer_gets_its_own_rest() {
        let second = |kind, card| Estimate::new(kind, Rest::default()).second(&on_mains(36.0, card), 1.0);
        let plugged = |mini| Kind::Plugged { case: if mini { Case::Mini } else { Case::Usual } };
        close(second(Kind::Laptop, Card::Watts(14.0)), (36.0 + 14.0 + 8.0) * 1.15, From::Chips);
        close(second(plugged(false), Card::Watts(120.0)), (36.0 + 120.0 + 25.0) * 1.15, From::Chips);
        close(second(plugged(false), Card::None), (36.0 + 15.0) * 1.15, From::Chips);
        close(second(plugged(true), Card::None), (36.0 + 8.0) * 1.15, From::Chips);
        close(second(plugged(true), Card::Watts(120.0)), (36.0 + 120.0 + 25.0) * 1.15, From::Chips);
        // Four disks that spin, then with three of them asleep, and never more asleep than there are.
        let disks = |kind, spinning, asleep| Estimate::new(kind, Rest::default()).second(&Read { spinning, asleep, ..on_mains(36.0, Card::None) }, 1.0);
        close(disks(plugged(false), 4, 0), (36.0 + 35.0) * 1.15, From::Chips);
        close(disks(plugged(false), 4, 3), (36.0 + 15.0 + 5.0 + 1.5) * 1.15, From::Chips);
        close(disks(plugged(false), 1, 3), (36.0 + 15.0 + 0.5) * 1.15, From::Chips);
        close(disks(Kind::Laptop, 1, 0), (36.0 + 8.0) * 1.15, From::Chips);
        // The screen of an All-in-One PC has no plug of its own.
        let one = Kind::Plugged { case: Case::AllInOne };
        close(second(one, Card::None), (36.0 + 15.0 + 20.0) * 1.15, From::Chips);
        close(second(one, Card::Watts(120.0)), (36.0 + 120.0 + 25.0 + 20.0) * 1.15, From::Chips);
    }

    /// A case that is not known, or that its maker did not fill in, is no mini PC.
    #[test]
    fn a_mini_pc_and_an_all_in_one_are_told_by_their_case() {
        let of = |case| (0..=255).filter(|c| Case::of(*c, 1) == case).collect::<Vec<u8>>();
        assert_eq!((of(Case::Mini), of(Case::AllInOne)), (vec![35, 36, 35 + 128, 36 + 128], vec![13, 13 + 128]));
        assert_eq!(of(Case::Server), [17, 23, 25, 28, 29].into_iter().chain([17, 23, 25, 28, 29].map(|c| c + 128)).collect::<Vec<u8>>());
        assert_eq!([Case::of(3, 2), Case::of(35, 2), Case::of(3, 0)], [Case::Server, Case::Server, Case::Usual]);
    }

    /// A server's fans and board are not guessed. It has a figure by a meter of its own alone.
    #[test]
    fn a_server_has_no_figure_but_its_own_meters() {
        let mut e = Estimate::new(Kind::Plugged { case: Case::Server }, Rest::default());
        assert_eq!(e.second(&on_mains(90.0, Card::None), 1.0), None);
        close(e.second(&Read { whole: Some(180.0), ..on_mains(90.0, Card::None) }, 1.0), 180.0, From::Whole);
    }

    /// A battery whose rate is a third too high or a quarter too low is near enough to be believed for the moment, and
    /// is brought to what really left the battery.
    #[test]
    fn a_rate_is_brought_to_the_size_of_the_fall() {
        for unit in [0.75, 1.0, 1.33] {
            let (mut e, mut cell) = (Estimate::new(Kind::Laptop, Rest::default()), Cell::new(5, unit));
            let mut last = None;
            for second in 0..900 {
                last = e.second(&Read { battery: cell.give(9.0), ..Default::default() }, 1.0);
                assert!(second < 400 || (last.unwrap().watts - 9.0).abs() < 0.2, "{unit}: {last:?}");
            }
            // It goes with the moment all the same.
            for _ in 0..5 {
                last = e.second(&Read { battery: cell.give(18.0), ..Default::default() }, 1.0);
            }
            assert!((last.unwrap().watts - 18.0).abs() < 0.6, "{unit}: {last:?}");
        }
    }

    /// A virtual machine can be given the battery of the computer it runs on, and its graphics card too.
    #[test]
    fn a_virtual_machine_has_no_figure() {
        let mut e = Estimate::new(Kind::Guest, Rest::default());
        let mut cell = Cell::new(5, 1.0);
        for _ in 0..600 {
            let all = Read { battery: cell.give(20.0), whole: Some(90.0), ..on_mains(12.0, Card::Watts(14.0)) };
            assert_eq!(e.second(&all, 1.0), None);
        }
        for (maker, name) in [
            ("Microsoft Corporation", "Virtual Machine"), ("VMware, Inc.", "VMware20,1"), ("innotek GmbH", "VirtualBox"), ("QEMU", "Standard PC (Q35 + ICH9, 2009)"),
            ("Parallels International GmbH.", "Parallels ARM Virtual Machine"), ("Xen", "HVM domU"), ("Amazon EC2", "c7g.large"), ("Apple Inc.", "Apple Virtualization Generic Platform"),
            ("Red Hat", "KVM"), ("oVirt", "RHEL-7-KVM"), ("Xen", "4.17"), ("Google", "Google Compute Engine"), ("OpenStack Foundation", "OpenStack Nova"), ("BHYVE", "BVM"), ("Bochs", "Bochs"),
        ] {
            assert!(virtual_name(maker, name), "{maker} {name}");
        }
        for (maker, name) in [
            ("Microsoft Corporation", "Surface Pro 9"), ("LENOVO", "20XW0026US"), ("Dell Inc.", "PowerEdge R740"), ("Razer", "Blade 15"), ("Synology", "DS923+"), ("Amazon EC2", "c7g.metal"),
            ("System manufacturer", "System Product Name"), ("", ""), ("XPG", "XENIA 15 KC"), ("ADATA", "XENIA 14"), ("AKVMotion", "HKVM-1"), ("Innotek", "Desk PC"),
        ] {
            assert!(!virtual_name(maker, name), "{maker} {name}");
        }
    }

    /// What a battery lost while the laptop slept is not what it draws, nor what its rest is learned from.
    #[test]
    fn the_charge_lost_in_a_sleep_is_no_draw() {
        let mut e = Estimate::new(Kind::Laptop, Rest::default());
        let mut cell = Cell::new(5, 1.0);
        let mut run = |cell: &mut Cell, seconds: usize, passed: f64| {
            let mut most = 0.0f64;
            for i in 0..seconds {
                let read = Read { battery: cell.give(8.0), processor: Some(4.0), ..Default::default() };
                let draw = e.second(&read, if i == 0 { passed } else { 1.0 });
                most = most.max(draw.filter(|d| d.from == From::Whole).map_or(0.0, |d| d.watts));
            }
            (most, e.rest)
        };
        let (before, _) = run(&mut cell, 900, 1.0);
        cell.left -= 5.0;
        let (after, rest) = run(&mut cell, 1800, 8.0 * 3600.0);
        assert!((before - 8.0).abs() < 0.8 && (after - 8.0).abs() < 0.8, "{before} and {after}");
        assert!(rest.minutes > 20 && (rest.watts - 4.0).abs() < 0.4, "{rest:?}");
    }

    /// The chips say what they draw, and not all of them measure it; the rest is added. Neither is to be called measured.
    #[test]
    fn a_sentence_claims_no_more_than_is_known() {
        for from in [From::Learned, From::Chips] {
            assert!(from.sentence().starts_with("Estimated:") && from.sentence().contains("report the power they use") && !from.sentence().contains("measured"), "{}", from.sentence());
        }
        assert!(From::Learned.sentence().contains("learned") && From::Chips.sentence().contains("typical amount"));
    }

    #[test]
    fn a_part_of_the_time_is_told_from_all_of_it() {
        assert_eq!([(0.0, 0.0), (95.0, 100.0), (90.0, 100.0), (89.0, 100.0), (1.0, 100.0)].map(|(a, b)| partly(a, b)), [false, false, false, true, true]);
    }

    /// No figure is better than a false one: a card that says nothing can draw more than all the rest.
    #[test]
    fn too_little_measured_gives_no_figure() {
        for kind in [Kind::Laptop, Kind::Plugged { case: Case::Usual }] {
            let mut e = Estimate::new(kind, Rest::default());
            assert_eq!(e.second(&on_mains(36.0, Card::Unread), 1.0), None);
            assert_eq!(e.second(&Read { load: Some(50.0), ..Default::default() }, 1.0), None, "{kind:?} by its load alone");
            assert_eq!(e.second(&Read { card: Card::Watts(20.0), load: Some(50.0), ..Default::default() }, 1.0), None);
            for wrong in [0.0, -3.0, 1e7, f64::NAN] {
                assert_eq!(e.second(&on_mains(wrong, Card::None), 1.0), None, "{wrong}");
            }
        }
    }

    #[test]
    fn a_small_board_is_worked_out_from_its_load() {
        let mut e = Estimate::new(Kind::Board { idle: 3.0, full: 6.0 }, Rest::default());
        let at = |load| Read { load: Some(load), ..Default::default() };
        close(e.second(&at(0.0), 1.0), 3.6, From::Load);
        close(e.second(&at(100.0), 1.0), 7.2, From::Load);
        assert_eq!(e.second(&Read { card: Card::Unread, ..at(50.0) }, 1.0), None);
        assert_eq!(e.second(&Read::default(), 1.0), None);
    }

    /// A battery that holds 50 Wh and gives what it is told to, and tells of it every so many seconds, its rate times `unit`.
    struct Cell {
        left: f64,
        every: usize,
        unit: f64,
        second: usize,
        said: Given,
    }

    impl Cell {
        fn new(every: usize, unit: f64) -> Cell {
            Cell { left: 50.0, every, unit, second: 0, said: Given::default() }
        }

        fn give(&mut self, watts: f64) -> Option<Given> {
            self.left -= watts / 3600.0;
            if self.second % self.every == 0 {
                self.said = Given { rate: Some(watts * self.unit), left: Some((self.left * 1000.0).round() / 1000.0) };
            }
            self.second += 1;
            Some(self.said)
        }
    }

    /// Five rows, half a minute apart, from a real tablet on its battery with its screen on. Its rate, taken for milliwatts,
    /// says 0.9 and 0.3 W, and by its charge it drew some 3 W.
    #[test]
    fn a_battery_whose_rate_does_not_fit_its_fall_is_not_believed() {
        let rows = [(0.923, 16.561), (0.923, 16.561), (0.314, 16.500), (0.314, 16.500), (0.314, 16.500)];
        let read = |rate, left| Read { battery: Some(Given { rate: Some(rate), left: Some(left) }), load: Some(8.0), ..Default::default() };
        let mut e = Estimate::new(Kind::Laptop, Rest::default());
        for second in 0..150 {
            let (rate, left) = rows[second / 30];
            assert_eq!(e.second(&read(rate, left), 1.0), None, "one fall is too little to go by");
        }
        // It goes on so, with a new figure every 75 seconds.
        let mut told = Vec::new();
        for second in 0..1200 {
            let renewed = second / 75;
            let rate = [0.923, 0.314, 0.341][renewed % 3];
            told.extend(e.second(&read(rate, 16.439 - 0.061 * renewed as f64), 1.0).map(|d| (second, d)));
        }
        assert!((100..400).contains(&told[0].0), "it takes some minutes: {}", told[0].0);
        assert!(told.iter().all(|(_, d)| d.from == From::Whole && (2.4..3.7).contains(&d.watts)), "{told:?}");
        assert_eq!(told.last().unwrap().0, 1199);
    }

    /// Both figures of a battery in a unit of their own agree with each other, but the chips take more than that.
    #[test]
    fn a_battery_that_gives_less_than_the_chips_take_is_not_believed() {
        let (mut e, mut cell) = (Estimate::new(Kind::Laptop, Rest::default()), Cell::new(5, 1.0));
        for _ in 0..900 {
            let read = Read { battery: cell.give(1.3), ..on_mains(6.0, Card::None) };
            close(e.second(&read, 1.0), 14.0, From::Chips);
        }
        assert_eq!(e.rest.minutes, 0);
    }

    /// Of a battery whose rate is wrong the rest is learned too, by its fall.
    #[test]
    fn a_rest_is_learned_from_the_fall_alone() {
        for unit in [0.13, f64::NAN] {
            let (mut e, mut cell) = (Estimate::new(Kind::Laptop, Rest::default()), Cell::new(60, unit));
            for second in 0..1800 {
                let chips = if second / 200 % 2 == 0 { 3.0 } else { 9.0 };
                e.second(&Read { battery: cell.give(chips + 4.0), ..on_mains(chips, Card::None) }, 1.0);
            }
            assert!((e.rest(Card::None) - 4.0).abs() < 0.2 && e.rest.minutes > 15, "{} by {} minutes", e.rest(Card::None), e.rest.minutes);
        }
    }

    /// A battery that stops telling, a sleep and a charger each make it begin anew.
    #[test]
    fn the_check_of_a_battery_begins_anew() {
        let steady = |e: &mut Estimate, cell: &mut Cell, seconds: usize| {
            let mut last = None;
            for _ in 0..seconds {
                last = e.second(&Read { battery: cell.give(9.0), load: Some(8.0), ..Default::default() }, 1.0);
            }
            last
        };
        let (mut e, mut cell) = (Estimate::new(Kind::Laptop, Rest::default()), Cell::new(5, 1.0));
        assert_eq!(steady(&mut e, &mut cell, 170), None);
        close(steady(&mut e, &mut cell, 40), 9.0, From::Whole);
        for how in 0..3 {
            let (battery, passed) = match how {
                0 => (None, 1.0),
                1 => (cell.give(9.0), 900.0),
                _ => {
                    cell.left += 2.0;
                    (cell.give(9.0), 1.0)
                }
            };
            e.second(&Read { battery, ..Default::default() }, passed);
            assert_eq!(steady(&mut e, &mut cell, 170), None, "{how}");
            close(steady(&mut e, &mut cell, 40), 9.0, From::Whole);
        }
        // The same figures again and again.
        let stuck = Read { battery: Some(cell.said), ..Default::default() };
        assert!((0..400).map(|_| e.second(&stuck, 1.0)).last().unwrap().is_none());
    }

    /// On the battery the figure is the battery's. The rest is learned from it, and used once the laptop is plugged in.
    #[test]
    fn a_laptop_learns_its_rest_on_the_battery() {
        let mut e = Estimate::new(Kind::Laptop, Rest::default());
        let mut dice = 7u64;
        let mut chips = 12.0;
        let mut cell = Cell::new(5, 1.0);
        let mut began = None;
        for second in 0..60 * 11 {
            dice = dice.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            chips = (chips + (dice >> 40) as f64 % 5.0 - 2.0).clamp(4.0, 30.0);
            let battery = cell.give(chips + 5.5);
            let draw = e.second(&Read { battery, ..on_mains(chips, Card::None) }, 1.0);
            match began {
                // Until the battery is known to say the truth: the chips and what is not yet learned, without a power supply.
                None if draw.unwrap().from == From::Chips => close(draw, chips + LAPTOP_REST, From::Chips),
                _ => {
                    let (draw, said) = (draw.unwrap(), cell.said.rate.unwrap());
                    assert!(draw.from == From::Whole && (draw.watts / said - 1.0).abs() < 0.08, "{draw:?}, not {said}");
                    let began = *began.get_or_insert(second);
                    if second < began + 60 * 6 - 2 {
                        assert!(e.rest(Card::None) == LAPTOP_REST && e.to_keep().is_none(), "at {second} s");
                    }
                }
            }
        }
        assert!((180..240).contains(&began.unwrap()), "{began:?}");
        assert!((e.rest(Card::None) - 5.5).abs() < 0.5, "{}", e.rest(Card::None));
        let learned = e.rest(Card::None);
        let kept = e.to_keep().unwrap();
        assert_eq!((kept.minutes, e.to_keep()), (6, None));
        close(e.second(&on_mains(20.0, Card::None), 1.0), (20.0 + learned) * 1.15, From::Learned);
        // It is there after a restart; one that makes no sense is not.
        close(Estimate::new(Kind::Laptop, kept).second(&on_mains(20.0, Card::None), 1.0), (20.0 + learned) * 1.15, From::Learned);
        close(Estimate::new(Kind::Laptop, Rest { watts: 900.0, minutes: 60 }).second(&on_mains(20.0, Card::None), 1.0), 28.0 * 1.15, From::Chips);
    }

    /// A sleep, a missing reading or a card that says nothing breaks the minute; a server's meter teaches nothing.
    #[test]
    fn only_whole_minutes_on_the_battery_are_learned_from() {
        let learned = |kind, watts: f64, change: &dyn Fn(usize, Read) -> (Read, f64)| {
            let (mut e, mut cell) = (Estimate::new(kind, Rest::default()), Cell::new(5, 1.0));
            for i in 0..800 {
                let (read, passed) = change(i, Read { battery: cell.give(watts), ..on_mains(12.0, Card::None) });
                e.second(&read, passed);
            }
            e.rest.minutes
        };
        assert_eq!(learned(Kind::Laptop, 20.0, &|_, r| (r, 1.0)), 9);
        assert_eq!(learned(Kind::Laptop, 20.0, &|i, r| (r, if i % 50 == 0 { 3600.0 } else { 1.0 })), 0);
        assert_eq!(learned(Kind::Laptop, 20.0, &|i, r| (Read { card: if i % 50 == 0 { Card::Unread } else { Card::None }, ..r }, 1.0)), 0);
        assert_eq!(learned(Kind::Laptop, 20.0, &|_, r| (Read { battery: None, whole: Some(20.0), ..r }, 1.0)), 0);
        assert_eq!(learned(Kind::Laptop, 11.0, &|_, r| (r, 1.0)), 0, "the chips cannot take more than the whole");
        assert_eq!(learned(Kind::Plugged { case: Case::Usual }, 20.0, &|_, r| (r, 1.0)), 0);
    }

    /// The hour's memory: a rest that changes, as with a brighter screen, is followed.
    #[test]
    fn a_rest_that_changes_is_learned_anew() {
        let mut rest = Rest { watts: 5.0, minutes: 60 };
        for _ in 0..180 {
            rest.learn(9.0);
        }
        assert!((8.7..9.0).contains(&rest.watts) && rest.minutes == 60, "{rest:?}");
    }

    #[test]
    fn what_another_computer_says_has_to_make_sense() {
        assert_eq!(Draw::read(Some(62.0), Some("chips")), Some(Draw { watts: 62.0, from: From::Chips }));
        for (watts, from) in [(None, Some("chips")), (Some(62.0), None), (Some(62.0), Some("guess")), (Some(-1.0), Some("load")), (Some(1e6), Some("whole"))] {
            assert_eq!(Draw::read(watts, from), None);
        }
        assert_eq!(Draw::json(Draw::read(Some(7.04), Some("load"))), r#""watts":7.0,"wattsFrom":"load""#);
        assert_eq!(Draw::json(None), r#""watts":null,"wattsFrom":null"#);
        assert!(From::ALL.iter().all(|f| From::from_word(f.word()) == Some(*f)));
    }

    #[test]
    fn several_ways_are_said_to_be_several() {
        let ways = |all: &[From]| {
            let mut w = Ways::default();
            all.iter().for_each(|f| w.add(Some(*f)));
            w.add(None);
            w
        };
        assert_eq!((ways(&[]).sentence(), ways(&[]).word()), (None, None));
        for f in From::ALL {
            assert_eq!((ways(&[f, f]).sentence(), ways(&[f]).word()), (Some(f.sentence()), Some(f.word())));
        }
        assert_eq!((ways(&[From::Load, From::Whole]).sentence(), ways(&From::ALL).word()), (Some(MIXED), Some("mixed")));
    }

    #[test]
    fn energy_and_watts_are_written_in_their_own_size() {
        assert_eq!([0.42, 9.96, 860.0, 1234.0, 432_100.0].map(energy), ["0.4 Wh", "10 Wh", "860 Wh", "1.2 kWh", "432 kWh"]);
        assert_eq!([2.74, 62.4].map(watts), ["2.7 W", "62 W"]);
    }
}
