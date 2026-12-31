//! Which kinds of warning a person wants, and the figures those wait for.
//!
//! This is the one place that says of a cause (alert.rs) whether it is shown. The notices, the triangles, the red words
//! in the panel and the phone's lines all go by it: a kind that is not ticked is left out of all four, and what it is
//! about keeps its plain reading. On Linux the ticks and the figures stand in the settings file, and the web page goes
//! by them too. On Windows a window sets them (warn_box.rs).

use crate::Name;
use std::collections::HashMap;

/// The kinds of warning, a line each in the list. Their places in ALL are kept in the registry, so a new one goes at
/// the end.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Sort {
    Silent,
    Drive,
    /// A disk or a RAID.
    Disk,
    Container,
    Hot,
    Unplugged,
    /// A computer runs on its UPS.
    PowerOut,
    Low,
    Worn,
    Stopped,
    Out,
    Unguarded,
}

impl Sort {
    /// Each with its word in the Linux settings file.
    pub const ALL: [(Sort, &'static str); 12] = [
        (Sort::Silent, "silent"),
        (Sort::Drive, "drive"),
        (Sort::Disk, "disk"),
        (Sort::Container, "container"),
        (Sort::Hot, "hot"),
        (Sort::Unplugged, "unplugged"),
        (Sort::PowerOut, "power"),
        (Sort::Low, "battery"),
        (Sort::Worn, "worn"),
        (Sort::Stopped, "service"),
        (Sort::Out, "network"),
        (Sort::Unguarded, "protection"),
    ];

    fn bit(self) -> u32 {
        1 << Sort::ALL.iter().position(|a| a.0 == self).unwrap_or(0)
    }
}

/// The kinds that are not ticked: a bit for each on Windows, their words on Linux. So a kind that a later version adds
/// begins ticked.
pub const OFF: Name = name!("AlertsOff");

/// A figure that a kind waits for, as it is saved and as it is typed.
#[derive(Clone, Copy, Debug)]
pub struct Figure {
    #[cfg_attr(unix, allow(dead_code))]
    pub sort: Sort,
    pub name: Name,
    pub first: u32,
    pub least: u32,
    pub most: u32,
}

const fn figure(sort: Sort, name: Name, first: u32, least: u32, most: u32) -> Figure {
    Figure { sort, name, first, least, most }
}

/// Minutes without an answer, before a listed computer counts as silent.
pub const SILENT: Figure = figure(Sort::Silent, name!("AlertSilentMinutes"), 5, 1, 999);
/// A temperature in tenths of a degree Celsius, so that one typed in Fahrenheit is given back as it was typed; 0 for the
/// chip's own limit.
#[cfg(windows)]
pub const HOT: Figure = figure(Sort::Hot, name!("AlertHotTenths"), 0, 300, 1250);
/// The same in the settings file, where it is written in whole or broken degrees Celsius.
#[cfg(unix)]
pub const HOT: Figure = figure(Sort::Hot, name!("AlertHotCelsius"), 0, 300, 1250);
/// Seconds on the UPS.
pub const POWER_OUT: Figure = figure(Sort::PowerOut, name!("AlertPowerOutSeconds"), 30, 5, 999);
/// Percent of charge. 0 stands for never, as before there was a tick for it.
pub const LOW: Figure = figure(Sort::Low, name!("BatteryAlertPercent"), 20, 0, 99);
/// Percent of what the battery held when new.
pub const WORN: Figure = figure(Sort::Worn, name!("BatteryWornPercent"), 70, 1, 99);
/// Minutes.
pub const STOPPED: Figure = figure(Sort::Stopped, name!("AlertStoppedMinutes"), 1, 1, 999);
/// Minutes, the first of which watched.rs waits for itself.
pub const OUT: Figure = figure(Sort::Out, name!("AlertOutMinutes"), 3, 1, 999);
/// What watched.rs has waited by the time it says that something does not answer, in seconds.
pub const OUT_ALREADY: u64 = 60;

/// The ticks and the figures, as they are now.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rules {
    pub off: u32,
    /// Seconds.
    pub silent: u64,
    /// Degrees Celsius, or none for the chip's own limit.
    pub hot: Option<f64>,
    /// Seconds.
    pub power_out: u64,
    /// Percent; 0 for never.
    pub low: u32,
    pub worn: u32,
    /// Seconds.
    pub stopped: u64,
    pub out: u64,
    /// Whether the person is told when the computer that these are for is unplugged. It counts while the kind is ticked.
    pub told_unplugged: bool,
}

impl Default for Rules {
    fn default() -> Self {
        Rules::from(0, &|f| f.first)
    }
}

impl Rules {
    fn from(off: u32, of: &dyn Fn(Figure) -> u32) -> Rules {
        let hot = of(HOT);
        Rules {
            off,
            silent: of(SILENT) as u64 * 60,
            hot: (hot > 0).then_some(hot as f64 / 10.0),
            power_out: of(POWER_OUT) as u64,
            low: of(LOW),
            worn: of(WORN),
            stopped: of(STOPPED) as u64 * 60,
            out: of(OUT) as u64 * 60,
            told_unplugged: true,
        }
    }

    /// As they are saved.
    pub fn read() -> Rules {
        Rules::from(off_now(), &saved)
    }

    pub fn wants(&self, sort: Sort) -> bool {
        self.off & sort.bit() == 0
    }

    /// Whether the person is told of a kind for the computer that these rules are for.
    pub fn tells(&self, sort: Sort) -> bool {
        self.wants(sort) && (sort != Sort::Unplugged || self.told_unplugged)
    }

    #[cfg(test)]
    pub fn without(self, sort: Sort) -> Rules {
        Rules { off: self.off | sort.bit(), ..self }
    }

    /// The charge at which a battery is low, or 0 where nobody wants to hear of it.
    pub fn low_now(&self) -> u32 {
        if self.wants(Sort::Low) { self.low } else { 0 }
    }

    /// For the Linux page, which marks in red by the same rules: "warn":{"off":["drive"],"worn":70,"hot":92}.
    #[cfg(any(unix, test))]
    pub fn json(&self) -> String {
        let off: Vec<String> = Sort::ALL.iter().filter(|a| !self.tells(a.0)).map(|a| format!("\"{}\"", a.1)).collect();
        format!(r#""warn":{{"off":[{}],"worn":{},"hot":{}}}"#, off.join(","), self.worn, self.hot.unwrap_or(crate::phone::RED))
    }
}

/// A figure as it is saved, or its first value where there is none that can be used.
pub fn saved(f: Figure) -> u32 {
    number(f).filter(|v| (f.least..=f.most).contains(v)).unwrap_or(f.first)
}

#[cfg(windows)]
fn number(f: Figure) -> Option<u32> {
    crate::read_number(crate::OWN_KEY, f.name)
}

#[cfg(unix)]
fn number(f: Figure) -> Option<u32> {
    number_in(f, &crate::linux::setting(f.name)?)
}

#[cfg(unix)]
fn number_in(f: Figure, text: &str) -> Option<u32> {
    if f.name == HOT.name { tenths(text) } else { text.parse().ok() }
}

/// What the settings file has to have after the name of a figure about alerts, where what stands there cannot be used.
#[cfg(unix)]
pub fn needed(name: &str, text: &str) -> Option<String> {
    let f = [SILENT, HOT, POWER_OUT, LOW, WORN, STOPPED, OUT].into_iter().find(|f| f.name == name)?;
    let (parts, whole) = if f.name == HOT.name { (10, "") } else { (1, "whole ") };
    let fits = number_in(f, text).is_some_and(|v| (f.least..=f.most).contains(&v));
    (!fits).then(|| format!("a {whole}number from {} to {}", f.least / parts, f.most / parts))
}

/// The names of all kinds, where a line about those that are off has a word that names none.
#[cfg(unix)]
pub fn names_no_kind(name: &str, text: &str) -> Option<String> {
    let odd = name == OFF && text.split(',').any(|word| !word.trim().is_empty() && off_in(word) == 0);
    odd.then(|| Sort::ALL.map(|a| a.1).join(", "))
}

/// A temperature as a person writes it, in tenths of a degree.
#[cfg(any(unix, test))]
fn tenths(text: &str) -> Option<u32> {
    let degrees: f64 = text.trim().replace(',', ".").parse().ok()?;
    (degrees.is_finite() && (0.0..1000.0).contains(&degrees)).then(|| (degrees * 10.0).round() as u32)
}

#[cfg(windows)]
fn off_now() -> u32 {
    crate::read_number(crate::OWN_KEY, OFF).unwrap_or(0)
}

#[cfg(unix)]
fn off_now() -> u32 {
    off_in(&crate::linux::setting(OFF).unwrap_or_default())
}

/// The kinds named in the settings file, in any order and case. A word that names none is passed over.
#[cfg(any(unix, test))]
fn off_in(text: &str) -> u32 {
    let named = |word: &str| Sort::ALL.iter().find(|a| a.1.eq_ignore_ascii_case(word.trim())).map_or(0, |a| a.0.bit());
    text.split(',').map(named).fold(0, |all, one| all | one)
}

/// Ticks a kind or takes its tick away, and says whether Windows saved it.
#[cfg(windows)]
pub fn save_ticked(sort: Sort, on: bool) -> bool {
    let off = if on { off_now() & !sort.bit() } else { off_now() | sort.bit() };
    crate::save_number(OFF, off)
}

/// Where this account keeps the computers of which it is not told that they are unplugged: a line for each, its address in
/// Settings and "off". A listed one is on until the person switches it off. This one, which has no address, is off until the
/// person switches it on, and then what is saved here has no line for it.
#[cfg(windows)]
const UNPLUGGED: Name = name!("AlertsUnplugged");

/// This computer and those that are switched off there, each with whether it is told; nothing before anything is saved.
#[cfg(windows)]
pub fn saved_unplugged() -> Vec<(String, bool)> {
    crate::remote::read_long_text(UNPLUGGED).map_or(Vec::new(), |text| decode_unplugged(&text))
}

#[cfg(windows)]
pub fn save_unplugged(all: &[(String, bool)]) -> bool {
    crate::remote::save_text(UNPLUGGED, &encode_unplugged(all))
}

#[cfg(windows)]
pub fn unplugged_of(all: &[(String, bool)], address: &str) -> bool {
    all.iter().find(|a| a.0 == address.trim()).map_or(!address.trim().is_empty(), |a| a.1)
}

/// The list was saved. A computer that is at another address now keeps its choice, and that of one that is no longer listed
/// is let go, as with the drive limits.
#[cfg(windows)]
pub fn move_unplugged(moved: &[(String, String)], listed: &[String]) {
    let mut all = saved_unplugged();
    if crate::drives::carry(&mut all, moved, listed) {
        let _ = save_unplugged(&all);
    }
}

#[cfg(windows)]
fn encode_unplugged(all: &[(String, bool)]) -> String {
    all.iter().filter(|a| !a.1).map(|a| format!("{}|off", a.0.trim())).collect::<Vec<_>>().join("\n")
}

/// Something is saved, so without a line for this computer somebody left it on.
#[cfg(windows)]
fn decode_unplugged(text: &str) -> Vec<(String, bool)> {
    let mut all: Vec<_> = text.lines().filter_map(|l| l.trim().strip_suffix("|off")).map(|address| (address.to_string(), false)).collect();
    if !all.iter().any(|a| a.0.is_empty()) {
        all.push((String::new(), true));
    }
    all
}

/// How long something has lasted, in its two largest units and without what is not over yet: "3 hours 10 minutes".
pub fn time(seconds: u64) -> String {
    time_in(crate::lang::current(), seconds)
}

pub fn time_in(lang: crate::lang::Lang, seconds: u64) -> String {
    const DAY: [&str; 2] = [texts!("{0} day"), texts!("{0} days")];
    const HOUR: [&str; 2] = [texts!("{0} hour"), texts!("{0} hours")];
    const MINUTE: [&str; 2] = [texts!("{0} minute"), texts!("{0} minutes")];
    let minutes = (seconds / 60).max(1);
    let parts = [(minutes / 1440, DAY), (minutes % 1440 / 60, HOUR), (minutes % 60, MINUTE)];
    let first = parts.iter().position(|p| p.0 > 0).unwrap_or(2);
    let said: Vec<String> = parts[first..].iter().take(2).filter(|p| p.0 > 0).map(|(n, words)| lang.fill(words[(*n != 1) as usize], &[n])).collect();
    match &said[..] {
        [one, two] => lang.fill(texts!("{0} {1}"), &[one, two]),
        _ => said.concat(),
    }
}

/// The same where it stands by itself, as after a colon. German has "2 Tage" there, and "2 Tagen" after the "seit" of
/// the notices; every other unit, and every other language here, has one form for both.
#[cfg_attr(unix, allow(dead_code))]
pub fn time_alone(seconds: u64) -> String {
    time_alone_in(crate::lang::current(), seconds)
}

pub fn time_alone_in(lang: crate::lang::Lang, seconds: u64) -> String {
    let time = time_in(lang, seconds);
    if lang == crate::lang::Lang::De { time.replace("Tagen", "Tage") } else { time }
}

/// How long a listed computer has given no answer, and how full its battery was, if it ran on it, when it last did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Quiet {
    pub seconds: u64,
    pub charge: Option<u8>,
}

/// When each listed computer last answered. One that has not answered since the meters started, or since its address
/// was changed, is not called silent: it may simply be off.
#[derive(Default)]
pub struct Heard {
    /// By its address: when, and how full its battery was if it ran on it.
    last: HashMap<String, (u64, Option<u8>)>,
    before: Option<u64>,
}

/// A gap longer than this between two looks means that this computer was asleep, in seconds.
pub const SLEPT: u64 = 90;
/// A computer that answered so many seconds before the sleep was not silent then.
const LATELY: u64 = 600;

impl Heard {
    /// Called once a second with the address of each listed computer that has one, and what it answers now: nothing, or
    /// its battery if it has one.
    pub fn look(&mut self, now: u64, all: &[(Option<String>, Option<Option<crate::more::Battery>>)]) -> Vec<Option<Quiet>> {
        // The hours this computer slept are not the others' silence. One that was long silent before that still is; one
        // that had answered shortly before may only have lost the network first, as a laptop does that leaves its dock, so
        // for it the silence goes on where it was.
        if let Some(before) = self.before.filter(|b| now - b > SLEPT) {
            for (last, _) in self.last.values_mut().filter(|l| before - l.0 <= LATELY) {
                *last += now - before;
            }
        }
        self.before = Some(now);
        self.last.retain(|address, _| all.iter().any(|a| a.0.as_ref() == Some(address)));
        let one = |(address, answer): &(Option<String>, Option<Option<crate::more::Battery>>)| {
            let address = address.as_ref()?;
            if let Some(battery) = answer {
                let on_battery = battery.filter(|b| !b.plugged && !b.ups).map(|b| b.charge);
                self.last.insert(address.clone(), (now, on_battery));
                return None;
            }
            self.last.get(address).map(|(last, charge)| Quiet { seconds: now - last, charge: *charge })
        };
        all.iter().map(one).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lang::Lang;

    #[test]
    fn a_time_is_written_in_its_two_largest_units() {
        let en = |s| time_in(Lang::En, s);
        assert_eq!([0, 60, 119, 300].map(en), ["1 minute", "1 minute", "1 minute", "5 minutes"]);
        assert_eq!([3600, 3660, 11_400, 11_459].map(en), ["1 hour", "1 hour 1 minute", "3 hours 10 minutes", "3 hours 10 minutes"]);
        assert_eq!([86_400, 86_460, 2 * 86_400 + 3 * 3600 + 59].map(en), ["1 day", "1 day", "2 days 3 hours"]);
        let long = Lang::ALL.map(|l| time_in(l, 11_400));
        assert_eq!(long, ["3 hours 10 minutes", "3 \u{5c0f}\u{65f6} 10 \u{5206}\u{949f}", "3 horas y 10 minutos", "3 Stunden 10 Minuten", "3 heures 10 minutes", "3 \u{6642}\u{9593}10 \u{5206}"]);
    }

    /// German has "2 Tagen" after "seit" and "2 Tage" on its own, as in the panel; the other languages have
    /// one form for both.
    #[test]
    fn a_german_time_has_the_form_its_place_asks_for() {
        for (text, time) in [
            ("{0} has not answered for {1}.", 1),
            ("{0} has not answered for {1}. Its battery was at {2}% when it last answered.", 1),
            ("{0}: the router has not answered for {1}.", 1),
            ("{0}: the internet has not answered for {1}.", 1),
            ("{0}: {1} has not answered for {2}.", 2),
            ("{0}: the {1} has been too hot for {2}. It is at {3} now.", 2),
        ] {
            let german = Lang::De.tr(text);
            assert!(german.contains(&format!("seit {{{time}}}")), "{german}");
        }
        let long = 2 * 86_400 + 3 * 3600;
        assert_eq!(time_in(Lang::De, long), "2 Tagen 3 Stunden");
        assert_eq!(Lang::ALL.map(|l| l.fill("No answer for {0}", &[&time_alone_in(l, long)])), [
            "No answer for 2 days 3 hours",
            "\u{5df2}\u{6709} 2 \u{5929} 3 \u{5c0f}\u{65f6}\u{65e0}\u{54cd}\u{5e94}",
            "Sin respuesta: 2 d\u{ed}as y 3 horas",
            "Keine Antwort: 2 Tage 3 Stunden",
            "Sans r\u{e9}ponse : 2 jours 3 heures",
            "\u{5fdc}\u{7b54}\u{306a}\u{3057}: 2 \u{65e5}3 \u{6642}\u{9593}",
        ]);
        assert_eq!([60, 7260, 86_400].map(|s| time_alone_in(Lang::De, s)), ["1 Minute", "2 Stunden 1 Minute", "1 Tag"]);
        // The panel's line takes that form.
        let source = include_str!("dismiss.rs");
        assert!(source.contains("fill(\"No answer for {0}\", &[&time_alone("));
    }

    /// The hours that this computer slept are not the others' silence, and one that never answered is not silent.
    #[test]
    fn silence_counts_from_the_last_answer() {
        let (nas, pi) = (Some("nas:1".to_string()), Some("pi:1".to_string()));
        let mut heard = Heard::default();
        let mut at = |now, nas_answers: bool, pi_answers: bool| -> Vec<Option<u64>> {
            let all = [(nas.clone(), nas_answers.then_some(None)), (pi.clone(), pi_answers.then_some(None)), (None, None)];
            heard.look(now, &all).iter().map(|q| q.map(|q| q.seconds)).collect()
        };
        assert_eq!(at(0, false, true), [None; 3]);
        assert_eq!(at(1, true, false), [None, Some(1), None]);
        for second in 60..=1000 {
            assert_eq!(at(second, true, false), [None, Some(second), None]);
        }
        assert_eq!(at(9000, false, false), [Some(0), Some(9000), None], "asleep: one answered until then, one was long silent before");
        // The network that goes some seconds or minutes before the sleep, as when a laptop leaves its dock.
        // What was silent before counts, and the night does not.
        assert_eq!(at(9010, false, true), [Some(10), None, None]);
        assert_eq!(at(9060, false, true), [Some(60), None, None]);
        assert_eq!(at(40_000, false, false), [Some(60), Some(0), None]);
        assert_eq!(at(40_010, false, false), [Some(70), Some(10), None]);
        assert_eq!(at(80_000, false, false), [Some(70), Some(10), None], "a second sleep");
        // Another address in its place is another computer.
        assert_eq!(heard.look(80_001, &[(Some("new:1".into()), None)]), [None]);
        assert_eq!(heard.look(80_002, &[(nas.clone(), None)]), [None], "forgotten when it left the list");
    }

    /// The Linux page goes by the same ticks: with everything in trouble, a kind that is off is gone from its red line,
    /// and a service, the network and the protection keep their plain reading. The row of a listed computer says the same. The page itself runs here, in Node, on answers as the
    /// program writes them; where there is no Node this says so and tries nothing.
    #[test]
    fn the_page_leaves_out_a_kind_that_is_off() {
        use crate::drives::{Disk, Drive, Drives, Health};
        use crate::more::{Battery, Container, More, Standing};
        use crate::watched::{Answer, Guard, Protection, Reach, Target, Watched};
        use std::io::Write;
        use std::process::{Command, Stdio};
        let drives = Drives {
            drives: vec![Drive { name: "/srv".into(), total: 1000 << 30, free: 5 << 30 }],
            disks: vec![Disk { name: "WD Red".into(), health: Health::Warning, tag: 0 }],
            arrays: vec![Disk { name: "md0".into(), health: Health::Bad, tag: 0 }],
            ..Default::default()
        };
        let more = |charge| More {
            containers: vec![Container { name: "web".into(), standing: Standing::Failed }],
            battery: Some(Battery { charge, plugged: false, health: Some(50), ups: true, draining: true }),
            watched: vec![Watched { name: "nginx".into(), running: Some(false) }],
            reach: vec![Reach { target: Target::Device, name: "Printer".into(), answer: Answer::Out, ms: None, lost: None }],
            // Of a Windows computer in the list; Linux itself does not tell.
            protection: Some(Protection { antivirus: Guard::Weak, firewall: Guard::Off, bitlocker: Guard::Off }),
            ..Default::default()
        };
        let first = Rules::default();
        let answer = |rules: Rules, charge| format!(r#"{{"host":"nas",{},{},{}}}"#, crate::drives::json(&drives), crate::more::json(&more(charge), rules.low_now()), rules.json());
        // Everything on, each kind off alone, power out and battery low both off, a charge that is not low, all off.
        let mut asked = vec![answer(first, 9)];
        asked.extend(Sort::ALL.iter().map(|(sort, _)| answer(first.without(*sort), 9)));
        asked.extend([answer(first.without(Sort::PowerOut).without(Sort::Low), 9), answer(first.without(Sort::PowerOut), 90), answer(Rules { off: 0xfff, ..first }, 9)]);
        // A laptop that is unplugged, at 60% and at 9%, with a chip at the usual limit and the other above it.
        let laptop = |rules: Rules, charge, cpu: f64, gpu: f64| {
            let battery = Some(Battery { charge, plugged: false, health: None, ups: false, draining: true });
            format!(r#"{{"host":"laptop","cpuHeat":{cpu:.1},"gpuHeat":{gpu:.1},{},{}}}"#, crate::more::json(&More { battery, ..Default::default() }, rules.low_now()), rules.json())
        };
        let typed = Rules { hot: Some(80.5), ..first };
        let untold = Rules { told_unplugged: false, ..first };
        let laptops = [
            (laptop(first, 60, 92.0, 104.4), "Battery 60%, CPU 92 \u{b0}C, GPU 104 \u{b0}C"),
            (laptop(first, 9, 91.9, 60.0), "Battery 9%"),
            (laptop(typed, 60, 80.5, 80.4), "Battery 60%, CPU 81 \u{b0}C"),
            (laptop(first.without(Sort::Hot), 60, 99.0, 99.0), "Battery 60%"),
            (laptop(first.without(Sort::Unplugged), 60, 99.0, 50.0), "CPU 99 \u{b0}C"),
            (laptop(first.without(Sort::Unplugged).without(Sort::Hot), 60, 99.0, 99.0), ""),
            // One that is not told unplugged is not marked for it, and is for a low battery.
            (laptop(untold, 60, 50.0, 50.0), ""),
            (laptop(untold, 60, 99.0, 50.0), "CPU 99 \u{b0}C"),
            (laptop(untold, 9, 50.0, 50.0), "Battery 9%"),
        ];
        let from = asked.len() + 1;
        // And four computers of a list: one in trouble, one silent, one that may be, one that never answered.
        let one = |quiet: &str, alarm, now: &str| format!(r#"{{"id":"1","name":"desk","quiet":{quiet},"alarm":{alarm},"now":{now}}}"#);
        let figures = answer(first, 9).replacen(r#""host":"nas""#, r#""cpu":12.4,"ram":41.0,"gpu":null,"cpuHeat":61.0"#, 1);
        let fine = r#"{"cpu":1.0,"ram":2.0,"gpu":3.0,"cpuHeat":null}"#;
        asked.push(format!(r#"{{"computers":[{}]}}"#, [one("null", false, &figures), one("93784", true, "null"), one("61", false, "null"), one("null", false, "null"), one("null", false, fine)].join(",")));
        asked.extend(laptops.iter().map(|l| l.0.clone()));
        let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src").join("linux");
        let mut node = Command::new("node");
        // Without it Windows opens a console window for it.
        #[cfg(windows)]
        std::os::windows::process::CommandExt::creation_flags(&mut node, 0x0800_0000);
        let node = node.args([folder.join("page_run.js"), folder.join("page.js")]).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn();
        let Ok(mut node) = node else {
            println!("There is no Node here, so the page was not tried.");
            return;
        };
        node.stdin.take().unwrap().write_all((asked.join("\n") + "\n").as_bytes()).unwrap();
        let out = node.wait_with_output().unwrap();
        let text = String::from_utf8(out.stdout).unwrap();
        let said: Vec<(&str, &str)> = text.lines().filter_map(|l| l.split_once('\t')).collect();
        assert!(out.status.success() && said.len() == asked.len(), "{text}");
        let red = ["UPS 9%, power out", "battery worn (50%)", "/srv (5.0 GB)", "WD Red", "md0", "web", "nginx: not running", "Printer: no answer", "Antivirus needs attention", "Firewall off"];
        let left = |gone: &[&str]| format!("⚠ Needs attention: {}", red.iter().filter(|w| !gone.contains(w)).copied().collect::<Vec<_>>().join(", "));
        assert_eq!(said[0], (left(&[]).as_str(), "UPS 9%, power out"));
        for ((sort, _), (trouble, plain)) in Sort::ALL.iter().zip(&said[1..]) {
            let (gone, reading): (&[&str], &str) = match sort {
                Sort::Drive => (&["/srv (5.0 GB)"], ""),
                Sort::Disk => (&["WD Red", "md0"], ""),
                Sort::Container => (&["web"], ""),
                Sort::Worn => (&["battery worn (50%)"], ""),
                Sort::Stopped => (&["nginx: not running"], " \u{b7} nginx: not running"),
                Sort::Out => (&["Printer: no answer"], " \u{b7} Printer: no answer"),
                Sort::Unguarded => (&["Antivirus needs attention", "Firewall off"], " · Antivirus needs attention · Firewall off"),
                // The UPS is both, and one of the two is enough.
                _ => (&[], ""),
            };
            assert_eq!((*trouble, *plain), (left(gone).as_str(), format!("UPS 9%, power out{reading}").as_str()), "{sort:?}");
        }
        assert_eq!((said[13].0, said[14].0), (left(&red[..1]).as_str(), left(&red[..1]).as_str()));
        assert_eq!(said[15], ("", "UPS 9%, power out · nginx: not running · Printer: no answer · Antivirus needs attention · Firewall off"));
        for ((_, red), (trouble, plain)) in laptops.iter().zip(&said[from..]) {
            assert_eq!(trouble.strip_prefix("⚠ Needs attention: ").unwrap_or(trouble), *red);
            assert!(plain.contains("Battery 60%") || plain.contains("Battery 9%"), "the plain reading stays: {plain}");
        }
        let rows: Vec<&str> = std::iter::once(said[16].0).chain(said[16].1.split('\t')).collect();
        assert_eq!(rows, [
            "desk|CPU 12% \u{b7} RAM 41% \u{b7} 61 \u{b0}C|\u{26a0} UPS 9%, power out, battery worn (50%), /srv (5.0 GB) +7",
            "desk||\u{26a0} No answer for 1 d 2 h",
            "desk|No answer for 1 min|",
            "desk|No answer yet|",
            "desk|CPU 1% \u{b7} RAM 2% \u{b7} GPU 3%|",
        ]);
    }

    /// A listed one that nobody chose anything for is told, and this computer is not until somebody asks for it. Addresses
    /// that change keep their choices, as with the drive limits.
    #[cfg(windows)]
    #[test]
    fn the_unplugged_choice_is_kept_by_address() {
        let _own = crate::trial::Settings::new("unplugged kept");
        assert!(saved_unplugged().is_empty() && !unplugged_of(&saved_unplugged(), "") && unplugged_of(&saved_unplugged(), "nas:8770"));
        let all = [(String::new(), false), ("nas:8770".to_string(), true), ("tablet:8770".to_string(), false)];
        assert_eq!(encode_unplugged(&all), "|off\ntablet:8770|off");
        assert!(save_unplugged(&all));
        let now = || ["", "nas:8770", " tablet:8770 ", "new:1"].map(|a| unplugged_of(&saved_unplugged(), a));
        assert_eq!(now(), [false, true, false, true]);
        move_unplugged(&[("tablet:8770".into(), "new:1".into())], &["nas:8770".into(), "new:1".into()]);
        assert_eq!(now(), [false, true, true, false]);
        assert!(save_unplugged(&[(String::new(), true)]));
        assert_eq!(now(), [true; 4], "one that is not listed any more is let go with the next choice");
        // The list is saved, and the last of the others goes: this computer stays on.
        assert!(save_unplugged(&[(String::new(), true), ("tablet:8770".into(), false)]));
        move_unplugged(&[], &["nas:8770".into()]);
        assert_eq!(now(), [true; 4]);
        assert_eq!(decode_unplugged("nas\nnas|on\n\n"), [(String::new(), true)]);
    }

    /// A choice saved while this computer was still on at first had a line only for those that were off. It is kept.
    #[cfg(windows)]
    #[test]
    fn an_older_choice_for_this_computer_is_kept() {
        let _own = crate::trial::Settings::new("unplugged older");
        for (text, this, tablet) in [("", true, true), ("tablet:8770|off", true, false), ("|off", false, true), ("|off\ntablet:8770|off", false, false)] {
            assert!(crate::remote::save_text(UNPLUGGED, text));
            let now = || ["", "tablet:8770"].map(|a| unplugged_of(&saved_unplugged(), a));
            assert_eq!(now(), [this, tablet], "{text:?}");
            // Saved again as it stands, by the window or with the list, it is the same.
            assert!(save_unplugged(&saved_unplugged()));
            assert_eq!(now(), [this, tablet], "{text:?}, saved again");
        }
    }

    /// The settings file of Linux: words in any order and case, and what is no word or figure changes nothing.
    #[test]
    fn the_settings_file_is_read_as_people_write_it() {
        assert_eq!((off_in(""), off_in("nonsense, ,")), (0, 0));
        let rules = Rules { off: off_in(" Drive,hot , nonsense"), ..Default::default() };
        for (sort, word) in Sort::ALL {
            assert_eq!(rules.wants(sort), !["drive", "hot"].contains(&word), "{word}");
        }
        assert_eq!(rules.json(), r#""warn":{"off":["drive","hot"],"worn":70,"hot":92}"#);
        assert!(Rules { hot: Some(85.5), ..rules }.json().ends_with(r#""hot":85.5}"#));
        assert_eq!([tenths("90"), tenths("87,5"), tenths(" 87.5 "), tenths("hot"), tenths("-4")], [Some(900), Some(875), Some(875), None, None]);
        assert_eq!((Rules::default().low_now(), Rules::default().without(Sort::Low).low_now()), (20, 0));
        assert_eq!(Sort::ALL.iter().fold(0, |all, a| all | a.0.bit()), 0xfff, "a bit for each");
    }
}
