//! What a person asks to have watched: services and programs that should be running, how the network is reached (the
//! router, the internet, and devices such as a printer), and on Windows whether the antivirus, the firewall and
//! BitLocker are on. All of it is off until it is asked for. It is only looked at and never changed, and none of it
//! needs administrator rights. What cannot be read is said to be unknown, never to be fine.
//!
//! Shared at /now with the other figures (more.rs). What changes is written to the diary (book.rs), if the log is on.

// Some of this is only shown on Windows, and the protection is only read there.
#![cfg_attr(unix, allow(dead_code))]

use crate::aside::Aside;
use crate::lang::{fill, tr};
use crate::Name;
use std::collections::{HashMap, VecDeque};
use std::net::{IpAddr, SocketAddr, TcpStream, ToSocketAddrs};
use std::sync::Mutex;
use std::time::{Duration, Instant};

pub const NAMES: Name = name!("WatchNames");
pub const ROUTER: Name = name!("WatchRouter");
pub const INTERNET: Name = name!("WatchInternet");
pub const INTERNET_AT: Name = name!("WatchInternetAddress");
pub const DEVICES: Name = name!("WatchDevices");
#[cfg(windows)]
pub const PROTECTION: Name = name!("WatchProtection");

/// Asked whether the internet answers, unless the person gives another address. Cloudflare's public name server.
pub const OUTSIDE: &str = "1.1.1.1";
/// Asked as well in a look in which that one is silent, and never beside an address that a person typed, so that one silent address is not taken for a silent internet:
/// the public name server of Quad9, a Swiss foundation that has nothing to do with the first. In ordinary hours it is
/// not asked at all.
pub const OUTSIDE_TOO: &str = "9.9.9.9";
/// The most names, and the most devices, that are watched, read or shared.
pub const MOST: usize = 8;
/// From one look at the network to the next, and at the services and programs.
const ROUND: Duration = Duration::from_secs(10);
const NAMES_EVERY: Duration = Duration::from_secs(15);
const PROTECTION_EVERY: u32 = 4;
/// How long an answer may take.
pub const PATIENCE: Duration = Duration::from_secs(2);
/// After so many looks in a row without an answer, about a minute, something is out of reach.
const LOST_ENOUGH: u32 = 6;
/// How many looks the share of lost answers is taken from: five minutes.
const KEPT: usize = 30;
/// A longer pause than this between two looks means that the computer slept, and what was before says nothing of now.
const SLEPT: Duration = Duration::from_secs(90);
/// Until the computer has been running for this long, in seconds, much is still starting, so nothing counts as stopped.
const SETTLED: u64 = 300;

/// A service or a program that should be running. None where it cannot be told.
#[derive(Clone, Debug, PartialEq)]
pub struct Watched {
    pub name: String,
    pub running: Option<bool>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    Router,
    Internet,
    Device,
}

impl Target {
    pub fn word(self) -> &'static str {
        match self {
            Target::Router => "router",
            Target::Internet => "internet",
            Target::Device => "device",
        }
    }

    pub fn from_word(word: &str) -> Option<Target> {
        [Target::Router, Target::Internet, Target::Device].into_iter().find(|t| t.word() == word)
    }
}

/// How something on the network answers. Unknown while this computer has no network, while the router that leads there
/// is itself out of reach, and until there is enough to go by.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    Yes,
    Out,
    Unknown,
}

impl Answer {
    pub fn word(self) -> &'static str {
        match self {
            Answer::Yes => "yes",
            Answer::Out => "out",
            Answer::Unknown => "unknown",
        }
    }

    pub fn from_word(word: &str) -> Option<Answer> {
        [Answer::Yes, Answer::Out, Answer::Unknown].into_iter().find(|a| a.word() == word)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Reach {
    pub target: Target,
    /// A device's name; empty for the others.
    pub name: String,
    pub answer: Answer,
    /// How long the last answers took, in thousandths of a second.
    pub ms: Option<u32>,
    /// The share of the last five minutes' questions that got no answer, in percent.
    pub lost: Option<u8>,
}

/// How one part of the protection stands. `Weak`: Windows says that it needs a look, though it is on. `Paused`: the
/// drive is being encrypted or decrypted, or BitLocker is suspended or not yet active.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Guard {
    On,
    Off,
    Weak,
    Paused,
    Unknown,
}

impl Guard {
    pub fn word(self) -> &'static str {
        match self {
            Guard::On => "on",
            Guard::Off => "off",
            Guard::Weak => "weak",
            Guard::Paused => "paused",
            Guard::Unknown => "unknown",
        }
    }

    /// A word this version does not know is unknown, not fine.
    pub fn from_word(word: &str) -> Guard {
        [Guard::On, Guard::Off, Guard::Weak, Guard::Paused].into_iter().find(|g| g.word() == word).unwrap_or(Guard::Unknown)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Protection {
    pub antivirus: Guard,
    pub firewall: Guard,
    pub bitlocker: Guard,
}

/// A device to look for: the name it is shown by, and where it is. Without a host the text could not be used.
#[derive(Clone, Debug, PartialEq)]
pub struct Device {
    pub name: String,
    pub host: String,
    pub port: Option<u16>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Choices {
    pub names: Vec<String>,
    pub router: bool,
    /// Where the internet is asked, if it is to be.
    pub internet: Option<Device>,
    pub devices: Vec<Device>,
    pub protection: bool,
}

impl Choices {
    fn network(&self) -> bool {
        self.router || self.internet.is_some() || !self.devices.is_empty()
    }
}

/// A name as it was typed, and as Windows or systemd gives it: $, ', / and the like belong to it, and without them another
/// name is looked for. Only what cannot be seen is taken out: control characters, and the marks that turn
/// the direction of a text round and can make one name look like another. Its other marks are made safe where the name
/// goes: quoted in JSON (`in_json`), plain text on the page and in what is sent to the phone, and after "--" for systemctl.
pub fn tidy(name: &str) -> String {
    /// The longest name that Windows and systemd let a service have.
    const LONGEST: usize = 256;
    let unseen = |c: char| c.is_control() || matches!(c, '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}' | '\u{feff}');
    name.chars().filter(|c| !unseen(*c)).take(LONGEST).collect::<String>().trim().to_string()
}

/// A name between the quotation marks of JSON.
fn in_json(name: &str) -> String {
    tidy(name).replace('\\', "\\\\").replace('"', "\\\"")
}

/// The names in a text with commas between, each once.
pub fn each(text: &str) -> impl Iterator<Item = &str> {
    text.split([',', ';', '\n', '\r', '\u{3001}', '\u{ff0c}']).map(str::trim).filter(|t| !t.is_empty())
}

fn every_name(text: &str) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    for name in each(text).map(tidy).filter(|n| !n.is_empty()) {
        if !found.iter().any(|f| f.eq_ignore_ascii_case(&name)) {
            found.push(name);
        }
    }
    found
}

pub fn read_names(text: &str) -> Vec<String> {
    let mut found = every_name(text);
    found.truncate(MOST);
    found
}

/// Whether it is an IPv6 address with the adapter it is on, as in fe80::1%7 or fe80::1%eth0.
fn is_on_a_link(host: &str) -> bool {
    host.split_once('%').is_some_and(|(ip, link)| {
        ip.parse::<std::net::Ipv6Addr>().is_ok() && !link.is_empty() && link.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c))
    })
}

/// A host, with a port or without: 192.168.1.50, nas.local:445, fd00::7 or [fd00::7]:445.
fn read_host(text: &str) -> Option<(String, Option<u16>)> {
    let text = text.trim();
    let is_address = |host: &str| host.parse::<IpAddr>().is_ok() || is_on_a_link(host);
    if is_address(text) {
        return Some((text.to_string(), None));
    }
    let (host, port) = match text.strip_prefix('[') {
        Some(inside) => {
            let (host, after) = inside.split_once(']')?;
            is_address(host).then_some(())?;
            (host, if after.is_empty() { None } else { Some(after.strip_prefix(':')?) })
        }
        None => text.split_once(':').map_or((text, None), |(h, p)| (h, Some(p))),
    };
    let port = match port {
        Some(p) => Some(p.parse::<u16>().ok().filter(|p| *p > 0)?),
        None => None,
    };
    let plain = |c: char| c.is_ascii_alphanumeric() || "-_.".contains(c);
    let fits = !host.is_empty() && host.len() <= 200 && (is_address(host) || host.chars().all(plain) && !host.starts_with('-'));
    fits.then(|| (host.to_string(), port))
}

/// A device as a person writes it: an address or a name, with a name of its own in front if they like, as in
/// Printer=192.168.1.50.
pub fn read_device(text: &str) -> Device {
    let (name, at) = text.split_once('=').map_or((text, text), |(n, a)| (n, a));
    let name = Some(tidy(name)).filter(|n| !n.is_empty()).unwrap_or_else(|| tidy(at));
    let (host, port) = read_host(at).unwrap_or_default();
    Device { name, host, port }
}

/// Every device in a text, and after it the first one that bears the name of another, which could not be told apart in a
/// notice.
fn every_device(text: &str) -> (Vec<Device>, Option<Device>) {
    let (mut found, mut twin): (Vec<Device>, _) = (Vec::new(), None);
    for device in each(text).map(read_device).filter(|d| !d.name.is_empty()) {
        match found.iter().find(|f| f.name == device.name) {
            None => found.push(device),
            Some(same) if *same != device => twin = twin.or(Some(device)),
            Some(_) => {}
        }
    }
    (found, twin)
}

pub fn read_devices(text: &str) -> Vec<Device> {
    let mut found = every_device(text).0;
    found.truncate(MOST);
    found
}

/// What stands in the texts for the names and for the devices and would not be watched, said in words.
pub fn left_out(names: &str, devices: &str) -> (Option<String>, Option<String>) {
    let past = |all: Vec<String>| {
        let left = all.get(MOST..).filter(|l| !l.is_empty())?.join(", ");
        Some(fill("At most 8 can be watched, so this would be left out: {0}. Please remove the ones you need least.", &[&left]))
    };
    let (all, twin) = every_device(devices);
    let twin = twin.map(|d| fill("Two devices are called {0}, and only the first would be watched. Please give each a name of its own, such as Printer 2=192.168.1.51.", &[&d.name]));
    (past(every_name(names)), twin.or_else(|| past(all.into_iter().map(|d| d.name).collect())))
}

/// Where the internet is asked: what the person gave, or the address the program comes with.
pub fn read_outside(text: &str) -> Device {
    read_device(Some(text.trim()).filter(|t| !t.is_empty()).unwrap_or(OUTSIDE))
}

/// Whether that is the program's own address. Only then is a second one asked, and only then is it the internet that
/// answers or not; otherwise it is the address that the person chose, and is called by that.
fn is_ours(d: &Device) -> bool {
    *d == read_device(OUTSIDE)
}

fn name_outside(d: &Device) -> &str {
    if is_ours(d) { "" } else { &d.name }
}

#[cfg(windows)]
pub fn text(name: Name) -> String {
    crate::remote::read_long_text(name).unwrap_or_default().trim().to_string()
}

#[cfg(unix)]
pub fn text(name: Name) -> String {
    crate::linux::setting(name).unwrap_or_default()
}

pub fn ticked(name: Name) -> bool {
    crate::read_number(crate::OWN_KEY, name) == Some(1)
}

pub fn choices() -> Choices {
    Choices {
        names: read_names(&text(NAMES)),
        router: ticked(ROUTER),
        internet: ticked(INTERNET).then(|| read_outside(&text(INTERNET_AT))),
        devices: read_devices(&text(DEVICES)),
        #[cfg(windows)]
        protection: ticked(PROTECTION),
        #[cfg(unix)]
        protection: false,
    }
}

/// What one question to the network got: an answer after so many thousandths of a second, none, or it could not be
/// asked at all.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Got {
    Answer(u32),
    Lost,
    Cannot,
}

/// The way out of this computer: whether it has a network at all, whether that leads anywhere beyond itself, and the
/// router's address.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Route {
    pub up: bool,
    pub out: bool,
    pub router: Option<SocketAddr>,
    /// The router's hardware address, where it is known: many networks give their router the same address.
    pub card: Option<[u8; 6]>,
    /// The connections made by software that are up, such as a VPN's, by a number for each.
    pub tunnels: Vec<u64>,
}

/// One look at the network.
#[derive(Clone, Debug, Default)]
struct Look {
    route: Route,
    router: Option<Got>,
    internet: Option<Got>,
    devices: Vec<(String, Got)>,
}

/// The last answers of one target.
#[derive(Clone, Debug, Default)]
struct Track {
    last: VecDeque<Option<u32>>,
    lost_in_a_row: u32,
}

impl Track {
    fn push(&mut self, got: Option<u32>) {
        if self.last.len() == KEPT {
            self.last.pop_front();
        }
        self.last.push_back(got);
        self.lost_in_a_row = if got.is_some() { 0 } else { self.lost_in_a_row + 1 };
    }

    fn answer(&self) -> Answer {
        if self.lost_in_a_row >= LOST_ENOUGH {
            Answer::Out
        } else if self.last.iter().any(Option::is_some) {
            Answer::Yes
        } else {
            Answer::Unknown
        }
    }

    /// The mean of the last few answers.
    fn ms(&self) -> Option<u32> {
        let few: Vec<u32> = self.last.iter().rev().flatten().take(5).copied().collect();
        (!few.is_empty()).then(|| (few.iter().sum::<u32>() as f64 / few.len() as f64).round() as u32)
    }

    fn lost(&self) -> Option<u8> {
        let lost = self.last.iter().filter(|a| a.is_none()).count();
        (!self.last.is_empty()).then(|| (lost * 100 / self.last.len()) as u8)
    }

    fn reach(&self, target: Target, name: &str) -> Reach {
        let answer = self.answer();
        let known = answer != Answer::Unknown;
        Reach { target, name: name.into(), answer, ms: self.ms().filter(|_| answer == Answer::Yes), lost: self.lost().filter(|_| known) }
    }
}

fn unknown(target: Target, name: &str) -> Reach {
    Reach { target, name: name.into(), answer: Answer::Unknown, ms: None, lost: None }
}

/// The router beside a connection made by software, such as a VPN's.
#[derive(Default)]
struct Beside {
    /// How many times it has answered since the connection is there.
    answers: u32,
    /// It was silent already as the connection came up, so that cannot be why.
    silent_before: bool,
}

/// The looks so far, and what they say together.
#[derive(Default)]
struct Net {
    before: Option<Duration>,
    /// The router they were made through.
    through: Option<SocketAddr>,
    card: Option<[u8; 6]>,
    router: Track,
    /// The router has answered at least once. One that never does may not answer such questions at all.
    router_speaks: bool,
    /// How it has answered beside each connection made by software.
    beside: HashMap<u64, Beside>,
    /// Its silence was a VPN's doing, and that one has been gone for so many looks.
    vpn_gone: Option<u32>,
    internet: Track,
    devices: HashMap<String, Track>,
}

impl Net {
    fn forget(&mut self) {
        let beside = std::mem::take(&mut self.beside);
        *self = Net { before: self.before, through: self.through, card: self.card, router_speaks: self.router_speaks, beside, vpn_gone: self.vpn_gone, ..Net::default() };
    }

    /// Whether the router, which used to answer, fell silent as a VPN came up. Many shut off the network at hand while
    /// they are on, so its silence, and that of what stands beside it, says nothing.
    fn is_hidden(&self, tunnels: &[u64]) -> bool {
        // A VPN is up some seconds before it takes over.
        const BESIDE_ENOUGH: u32 = 3;
        self.router_speaks && self.router.lost_in_a_row > 0 && tunnels.iter().any(|t| self.beside.get(t).is_none_or(|b| b.answers < BESIDE_ENOUGH && !b.silent_before))
    }

    /// Takes one look, at a time since the start, and says how each target that was asked for stands. When the router is
    /// out of reach only that is said, and what lies behind it is unknown; without a network everything is.
    fn take(&mut self, now: Duration, asked: &Choices, look: &Look) -> Vec<Reach> {
        if self.before.is_some_and(|b| now.saturating_sub(b) > SLEPT) {
            self.forget();
        }
        self.before = Some(now);
        let outside = asked.internet.as_ref().map(name_outside);
        if !look.route.up {
            self.forget();
            let router = asked.router.then_some(Target::Router);
            let mut all: Vec<Reach> = router.into_iter().map(|t| unknown(t, "")).collect();
            all.extend(outside.map(|name| unknown(Target::Internet, name)));
            all.extend(asked.devices.iter().map(|d| unknown(Target::Device, &d.name)));
            return all;
        }
        let another = matches!((self.card, look.route.card), (Some(was), Some(is)) if was != is);
        if self.through != look.route.router || another {
            // Another network: what was reached from the last one says nothing here.
            self.through = look.route.router;
            self.card = None;
            self.router_speaks = false;
            self.beside.clear();
            self.vpn_gone = None;
            self.forget();
        }
        self.card = look.route.card.or(self.card);
        self.devices.retain(|name, _| asked.devices.iter().any(|d| &d.name == name));
        let push = |track: &mut Track, got: Option<Got>| match got {
            Some(Got::Answer(ms)) => track.push(Some(ms)),
            Some(Got::Lost) => track.push(None),
            // Not asked, or it cannot be.
            _ => *track = Track::default(),
        };
        // One ping can be lost by chance, just as a VPN comes up; two in a row are a silence.
        // A silence that a VPN has explained is no reason against the next one.
        let silent_before = self.router.lost_in_a_row > 1 && self.vpn_gone.is_none();
        for t in &look.route.tunnels {
            self.beside.entry(*t).or_insert(Beside { answers: 0, silent_before });
        }
        push(&mut self.router, look.router);
        if matches!(look.router, Some(Got::Answer(_))) {
            self.router_speaks = true;
            self.vpn_gone = None;
            self.beside.retain(|t, _| look.route.tunnels.contains(t));
            self.beside.values_mut().for_each(|b| *b = Beside { answers: b.answers + 1, silent_before: false });
        }
        // A VPN that connects again can keep the network at hand shut meanwhile, so its silence is the router's own only
        // after as long as any other takes to be told.
        self.vpn_gone = if self.is_hidden(&look.route.tunnels) { Some(0) } else { self.vpn_gone.map(|n| n + 1).filter(|n| *n < LOST_ENOUGH) };
        let hidden = self.vpn_gone.is_some();
        push(&mut self.internet, look.internet);
        let mut router = self.router.reach(Target::Router, "");
        if router.answer == Answer::Out {
            if matches!(look.internet, Some(Got::Answer(_))) {
                // It passes on what goes through it, and only keeps silent itself.
                router = Reach { answer: Answer::Yes, lost: None, ..router };
            } else if !self.router_speaks || hidden {
                router = unknown(Target::Router, "");
            }
        }
        let cut = router.answer == Answer::Out;
        let mut all = Vec::new();
        // Said without being asked for, since it stands for all that lies behind it.
        if asked.router || cut {
            all.push(router);
        }
        if let Some(name) = outside {
            if cut || !look.route.out {
                self.internet = Track::default();
            }
            all.push(self.internet.reach(Target::Internet, name));
        }
        for d in &asked.devices {
            let track = self.devices.entry(d.name.clone()).or_default();
            push(track, look.devices.iter().find(|(name, _)| name == &d.name).map(|(_, got)| *got));
            // One that still answers, on a network without its router, is there.
            if (cut || hidden) && track.lost_in_a_row > 0 {
                *track = Track::default();
            }
            all.push(track.reach(Target::Device, &d.name));
        }
        all
    }
}

/// The address last found for a name, so that a device is still looked for while no name server answers.
static FOUND: Mutex<Option<HashMap<String, SocketAddr>>> = Mutex::new(None);

/// Where a host is, with the adapter where the address is one of a link alone, which says nothing without it.
fn address_of(host: &str, port: u16) -> Option<SocketAddr> {
    if let Ok(ip) = host.parse() {
        return Some(SocketAddr::new(ip, port));
    }
    last_found(host, port, (host, port).to_socket_addrs().ok().and_then(|mut a| a.next()))
}

/// Where a host was found now, or else where it was last.
fn last_found(host: &str, port: u16, now: Option<SocketAddr>) -> Option<SocketAddr> {
    let mut found = FOUND.lock().unwrap();
    let found = found.get_or_insert_default();
    if let Some(at) = now {
        found.insert(host.to_string(), at);
    }
    let mut at = now.or_else(|| found.get(host).copied())?;
    at.set_port(port);
    Some(at)
}

/// Whether something takes a connection at a port. One that is refused is an answer too: the device is there. Nothing
/// is sent, and the connection is closed at once.
fn knock(to: SocketAddr) -> Got {
    let began = Instant::now();
    match TcpStream::connect_timeout(&to, PATIENCE) {
        Ok(_) => Got::Answer(began.elapsed().as_millis() as u32),
        Err(why) if why.kind() == std::io::ErrorKind::ConnectionRefused => Got::Answer(began.elapsed().as_millis() as u32),
        Err(_) => Got::Lost,
    }
}

fn ask(d: &Device) -> Got {
    if d.host.is_empty() {
        return Got::Cannot;
    }
    let Some(at) = address_of(&d.host, d.port.unwrap_or(0)) else { return Got::Lost };
    if d.port.is_some() {
        knock(at)
    } else {
        ping(at)
    }
}

/// Some networks let no ping out, so a silent address outside is asked for a connection as well.
fn ask_twice(d: &Device) -> Got {
    match (ask(d), d.port, address_of(&d.host, 443)) {
        (Got::Lost | Got::Cannot, None, Some(at)) => knock(at),
        (got, ..) => got,
    }
}

/// The internet answers if either of the program's two addresses does. The second is asked only if the first is silent.
fn ask_outside(d: &Device) -> Got {
    outside_by(d, &ask_twice)
}

fn outside_by(d: &Device, ask: &dyn Fn(&Device) -> Got) -> Got {
    match ask(d) {
        Got::Lost if is_ours(d) => ask(&read_device(OUTSIDE_TOO)),
        got => got,
    }
}

/// Asks everything at once, each on a thread of its own, since one that is silent takes its time.
fn look(asked: &Choices) -> Look {
    let route = route();
    if !route.up {
        return Look { route, ..Default::default() };
    }
    std::thread::scope(|s| {
        let router = route.router.map(|at| s.spawn(move || ping(at)));
        let internet = asked.internet.as_ref().filter(|_| route.out).map(|d| s.spawn(move || ask_outside(d)));
        let devices: Vec<_> = asked.devices.iter().map(|d| (d.name.clone(), s.spawn(move || ask(d)))).collect();
        let got = |t: std::thread::ScopedJoinHandle<Got>| t.join().unwrap_or(Got::Cannot);
        Look { route, router: router.map(got), internet: internet.map(got), devices: devices.into_iter().map(|(n, t)| (n, got(t))).collect() }
    })
}

/// How long this computer has been running, in seconds, as far as what starts with it goes. After an ordinary shutdown
/// Windows goes on counting from the last full start (fast startup), so the time that these meters have run counts too:
/// they start when the person signs in.
fn running_for(uptime: Option<u64>, own: u64) -> Option<u64> {
    if cfg!(windows) {
        Some(uptime.map_or(own, |u| u.min(own)))
    } else {
        uptime
    }
}

/// What was found of each name that is watched now. Without an answer, or with one from before a name was added, it is not known
/// whether that one runs.
fn of_each(names: &[String], found: Option<Vec<Watched>>) -> Vec<Watched> {
    let found = found.unwrap_or_default();
    names.iter().map(|n| found.iter().find(|w| &w.name == n).cloned().unwrap_or(Watched { name: n.clone(), running: None })).collect()
}

/// While much is still starting, what is not there yet is not said to be stopped.
fn settled(all: Vec<Watched>, uptime: Option<u64>) -> Vec<Watched> {
    let early = uptime.is_some_and(|u| u < SETTLED);
    all.into_iter().map(|w| Watched { running: w.running.filter(|r| *r || !early), ..w }).collect()
}

fn settled_guard(p: Protection, uptime: Option<u64>) -> Protection {
    let early = uptime.is_some_and(|u| u < SETTLED);
    let calm = |g: Guard| if early && matches!(g, Guard::Off | Guard::Weak) { Guard::Unknown } else { g };
    Protection { antivirus: calm(p.antivirus), firewall: calm(p.firewall), ..p }
}

/// The router that has answered since the network was last changed, if it has.
static ANSWERS: Mutex<Option<SocketAddr>> = Mutex::new(None);

/// How the router stands by one look. Some never answer a ping, so its silence counts only if it is known to answer, and
/// not while something beyond it does.
fn router_now(look: &Look, answers: Option<SocketAddr>) -> (Answer, Option<u32>) {
    match look.router {
        Some(Got::Answer(ms)) => (Answer::Yes, Some(ms)),
        Some(Got::Lost) if matches!(look.internet, Some(Got::Answer(_))) => (Answer::Yes, None),
        Some(Got::Lost) if look.route.router.is_some() && look.route.router == answers => (Answer::Out, None),
        _ => (Answer::Unknown, None),
    }
}

/// Looks for as long as the program runs. The choices are read each time, so a change is taken up within seconds, and
/// while nothing is asked for nothing is looked at.
pub fn start() {
    std::thread::spawn(|| {
        let started = Instant::now();
        let mut net = Net::default();
        let mut looks: Option<Aside<Choices, Look>> = None;
        loop {
            let began = Instant::now();
            let asked = choices();
            // While no name server answers, a look takes half a minute. One that takes longer still waits for a driver, and until
            // it is back nothing is known. A look that nobody wants any more is forgotten.
            looks = looks.filter(|_| asked.network());
            let reach = if asked.network() {
                let looks = looks.get_or_insert_with(|| Aside::start(Duration::from_secs(55), Duration::from_secs(90), || |asked: Choices| look(&asked)));
                net.take(started.elapsed(), &asked, &looks.ask(asked.clone()).unwrap_or_default())
            } else {
                Vec::new()
            };
            *ANSWERS.lock().unwrap() = net.through.filter(|_| net.router_speaks && asked.network());
            crate::more::change(|m| m.reach = reach);
            std::thread::sleep(ROUND.saturating_sub(began.elapsed()).max(Duration::from_secs(1)));
        }
    });
    std::thread::spawn(|| {
        ready();
        let started = Instant::now();
        let mut protection = None;
        let mut guards: Option<Aside<(), Option<Protection>>> = None;
        let mut runs: Option<Aside<Vec<String>, Vec<Watched>>> = None;
        #[cfg(unix)]
        let mut said = (None, None);
        for round in 0u32.. {
            let asked = choices();
            // There is no window here to say it in.
            #[cfg(unix)]
            {
                let now = left_out(&text(NAMES), &text(DEVICES));
                for (name, left) in [(NAMES, now.0.as_ref().filter(|_| now.0 != said.0)), (DEVICES, now.1.as_ref().filter(|_| now.1 != said.1))] {
                    if let Some(left) = left {
                        eprintln!("{name}: {left}");
                    }
                }
                said = now;
            }
            let uptime = running_for(crate::more::uptime(), started.elapsed().as_secs());
            runs = runs.filter(|_| !asked.names.is_empty());
            let watched = if asked.names.is_empty() {
                Vec::new()
            } else {
                let runs = runs.get_or_insert_with(|| Aside::start(Duration::from_secs(20), Duration::from_secs(60), || |names: Vec<String>| running(&names)));
                settled(of_each(&asked.names, runs.ask(asked.names.clone())), uptime)
            };
            if !asked.protection {
                (protection, guards) = (None, None);
            } else if protection.is_none() || round % PROTECTION_EVERY == 0 {
                let guards = guards.get_or_insert_with(|| Aside::start(Duration::from_secs(20), Duration::from_secs(300), || |()| read_protection()));
                protection = guards.ask(()).flatten();
            }
            let shown = protection.map(|p| settled_guard(p, uptime));
            crate::more::change(|m| {
                m.watched = watched;
                m.protection = shown;
            });
            std::thread::sleep(NAMES_EVERY);
        }
    });
}

/// Everything asked for, looked at once, for the window where it is set up: what needs a look first.
pub fn try_now(asked: &Choices) -> String {
    ready();
    let mut lines = Vec::new();
    let all = running(&asked.names);
    lines.extend(all.iter().filter(|w| w.running == Some(false)).map(stopped_text));
    lines.extend(watched_lines(&all));
    if asked.network() {
        let look = look(asked);
        let said = |target: Target, name: &str, got: Option<Got>| {
            let (answer, ms) = match got {
                Some(Got::Answer(ms)) => (Answer::Yes, Some(ms)),
                Some(Got::Lost) => (Answer::Out, None),
                _ => (Answer::Unknown, None),
            };
            reach_text(&Reach { target, name: name.into(), answer, ms, lost: None })
        };
        let mut all = Vec::new();
        if asked.router {
            let (answer, ms) = router_now(&look, *ANSWERS.lock().unwrap());
            all.push(reach_text(&Reach { target: Target::Router, name: String::new(), answer, ms, lost: None }));
        }
        if let Some(d) = &asked.internet {
            all.push(said(Target::Internet, name_outside(d), look.internet));
        }
        all.extend(asked.devices.iter().map(|d| said(Target::Device, &d.name, look.devices.iter().find(|x| x.0 == d.name).map(|x| x.1))));
        lines.push(all.join(" \u{b7} "));
    }
    if let Some(p) = asked.protection.then(read_protection).flatten() {
        lines.push(protection_line(&p));
    }
    if lines.is_empty() {
        return tr("There is nothing to check yet. Please choose something to watch first.").to_string();
    }
    lines.join("\n")
}

/// What stands for a target, in the window's language.
pub fn target_name(r: &Reach) -> String {
    match r.target {
        Target::Router => tr("Router").to_string(),
        Target::Internet if r.name.is_empty() => tr("Internet").to_string(),
        Target::Internet | Target::Device => r.name.clone(),
    }
}

/// How a target answers, in a few words.
pub fn reach_text(r: &Reach) -> String {
    let name = target_name(r);
    // Less than a thousandth of a second is given as 0.
    let ms = r.ms.map(|ms| if ms == 0 { "<1".to_string() } else { ms.to_string() });
    match (r.answer, ms, r.lost.filter(|l| *l > 0)) {
        (Answer::Out, ..) => fill("{0}: no answer", &[&name]),
        (Answer::Unknown, ..) => fill("{0}: not known", &[&name]),
        (Answer::Yes, Some(ms), Some(lost)) => fill("{0} {1} ms ({2}% lost)", &[&name, &ms, &lost]),
        (Answer::Yes, Some(ms), None) => fill("{0} {1} ms", &[&name, &ms]),
        (Answer::Yes, None, _) => fill("{0}: works", &[&name]),
    }
}

pub fn stopped_text(w: &Watched) -> String {
    fill("{0}: not running", &[&w.name])
}

/// The services and programs that run, and those that cannot be told, a line each; the stopped ones are warnings.
pub fn watched_lines(all: &[Watched]) -> Vec<String> {
    let of = |state: Option<bool>| all.iter().filter(|w| w.running == state).map(|w| w.name.as_str()).collect::<Vec<_>>().join(", ");
    let mut lines = Vec::new();
    for (names, text) in [(of(Some(true)), texts!("Running: {0}")), (of(None), texts!("{0}: not known"))] {
        if !names.is_empty() {
            lines.push(fill(text, &[&names]));
        }
    }
    lines
}

/// The router and the internet in one line, then the devices two to a line. What does not answer is a warning instead.
pub fn reach_lines(all: &[Reach]) -> (Option<String>, Vec<String>) {
    let calm = |r: &&Reach| r.answer != Answer::Out;
    let near: Vec<String> = all.iter().filter(calm).filter(|r| r.target != Target::Device).map(reach_text).collect();
    let devices: Vec<String> = all.iter().filter(calm).filter(|r| r.target == Target::Device).map(reach_text).collect();
    ((!near.is_empty()).then(|| near.join(" \u{b7} ")), devices.chunks(2).map(|two| two.join(" \u{b7} ")).collect())
}

/// The names of the three parts; Windows writes BitLocker the same in every language.
pub const ANTIVIRUS: &str = texts!("Antivirus");
pub const FIREWALL: &str = texts!("Firewall");

pub fn guard_text(part: &'static str, g: Guard) -> String {
    let name = tr(part);
    match g {
        Guard::On => fill("{0} on", &[&name]),
        Guard::Off => fill("{0} off", &[&name]),
        Guard::Weak => fill("{0} needs attention", &[&name]),
        Guard::Paused => fill("{0} paused or not finished", &[&name]),
        Guard::Unknown => fill("{0}: not known", &[&name]),
    }
}

pub fn protection_line(p: &Protection) -> String {
    [guard_text(ANTIVIRUS, p.antivirus), guard_text(FIREWALL, p.firewall), guard_text("BitLocker", p.bitlocker)].join(" \u{b7} ")
}

/// As /now gives them: "watched":[...],"reach":[...],"protection":{...}. A version that does not give them has not said.
pub fn json(m: &crate::more::More) -> String {
    let number = |v: Option<u32>| v.map_or("null".to_string(), |v| v.to_string());
    let watched: Vec<String> = m
        .watched
        .iter()
        .take(MOST)
        .map(|w| format!(r#"{{"name":"{}","running":{}}}"#, in_json(&w.name), w.running.map_or("null".into(), |r| r.to_string())))
        .collect();
    let reach: Vec<String> = m
        .reach
        .iter()
        .take(MOST + 2)
        .map(|r| {
            let (ms, lost) = (number(r.ms), number(r.lost.map(u32::from)));
            format!(r#"{{"kind":"{}","name":"{}","answer":"{}","ms":{ms},"lost":{lost}}}"#, r.target.word(), in_json(&r.name), r.answer.word())
        })
        .collect();
    let protection = m.protection.map_or("null".to_string(), |p| {
        format!(r#"{{"antivirus":"{}","firewall":"{}","bitlocker":"{}"}}"#, p.antivirus.word(), p.firewall.word(), p.bitlocker.word())
    });
    format!(r#""watched":[{}],"reach":[{}],"protection":{protection}"#, watched.join(","), reach.join(","))
}

#[cfg(unix)]
use crate::linux::watched::{ping, read_protection, ready, route, running};
#[cfg(windows)]
use crate::ask::{ping, read_protection, ready, route, running};

#[cfg(test)]
mod tests {
    use super::*;

    /// One silent address is not a silent internet, and the second is asked only when the first is silent.
    #[test]
    fn the_internet_is_silent_only_when_two_addresses_are() {
        use std::cell::RefCell;
        let asked = RefCell::new(Vec::new());
        let look = |given: &str, silent: &[&str]| {
            asked.borrow_mut().clear();
            let ask = |d: &Device| {
                asked.borrow_mut().push(d.host.clone());
                if silent.contains(&d.host.as_str()) { Got::Lost } else { Got::Answer(9) }
            };
            (outside_by(&read_outside(given), &ask), asked.borrow().join(" "))
        };
        assert_eq!(look("", &[]), (Got::Answer(9), "1.1.1.1".into()));
        assert_eq!(look("", &["1.1.1.1"]), (Got::Answer(9), "1.1.1.1 9.9.9.9".into()));
        assert_eq!(look("", &["1.1.1.1", "9.9.9.9"]), (Got::Lost, "1.1.1.1 9.9.9.9".into()));
        // Whoever types an address chooses whom the program talks to. That one alone is asked, and named.
        for given in ["9.9.9.9", "192.0.2.7:443", "1.1.1.1:53", "Provider=192.0.2.8", "not an address"] {
            let d = read_outside(given);
            assert_eq!(look(given, &[&d.host]), (Got::Lost, d.host.clone()));
            let asked = Choices { internet: Some(d.clone()), ..Default::default() };
            let said = Net::default().take(Duration::ZERO, &asked, &Look { route: HOME, internet: Some(Got::Answer(3)), ..Default::default() });
            assert_eq!(said.iter().map(target_name).collect::<Vec<_>>(), [d.name.clone()], "{given}");
        }
        assert_eq!(read_outside("Provider=192.0.2.8").name, "Provider");
        let usual = Net::default().take(Duration::ZERO, &asked_for_internet(), &Look { route: HOME, internet: Some(Got::Answer(3)), ..Default::default() });
        assert_eq!((usual[0].name.as_str(), target_name(&usual[0])), ("", tr("Internet").to_string()));
        let cannot = |_: &Device| Got::Cannot;
        assert_eq!(outside_by(&read_outside(""), &cannot), Got::Cannot, "what cannot be asked is not known");
    }

    fn asked_for_internet() -> Choices {
        asked(false, true, "")
    }

    fn asked(router: bool, internet: bool, devices: &str) -> Choices {
        Choices { router, internet: internet.then(|| read_outside("")), devices: read_devices(devices), ..Default::default() }
    }

    const HOME: Route = Route { up: true, out: true, router: Some(SocketAddr::new(IpAddr::V4(std::net::Ipv4Addr::new(192, 168, 1, 1)), 0)), card: None, tunnels: Vec::new() };

    fn seen(router: Got, internet: Got, printer: Got) -> Look {
        Look { route: HOME, router: Some(router), internet: Some(internet), devices: vec![("Printer".into(), printer)] }
    }

    /// Looks every ten seconds, and gives the last answers.
    fn run(net: &mut Net, at: &mut u64, rounds: u32, asked: &Choices, look: &Look) -> Vec<Reach> {
        let mut last = Vec::new();
        for _ in 0..rounds {
            *at += 10;
            last = net.take(Duration::from_secs(*at), asked, look);
        }
        last
    }

    fn answers(all: &[Reach]) -> Vec<(Target, Answer)> {
        all.iter().map(|r| (r.target, r.answer)).collect()
    }

    use Answer::{Out, Unknown, Yes};
    use Target::{Device as Dev, Internet as Web, Router as Gate};
    const FINE: Got = Got::Answer(3);
    const LOST: Got = Got::Lost;

    #[test]
    fn names_and_devices_are_read_as_people_write_them() {
        assert_eq!(read_names(" Spooler, backup.exe ;spooler,,\u{3001}notepad++.exe"), ["Spooler", "backup.exe", "notepad++.exe"]);
        assert_eq!(read_names("--now, a\"b<c>, postgresql@15-main.service, *"), ["--now", "a\"b<c>", "postgresql@15-main.service", "*"]);
        assert_eq!(read_names(&(0..20).map(|n| format!("p{n}")).collect::<Vec<_>>().join(",")).len(), MOST);
        let device = |name: &str, host: &str, port| Device { name: name.into(), host: host.into(), port };
        assert_eq!(
            read_devices("Printer=192.168.1.50, nas.local:445, [fd00::7]:80, fd00::8, Printer=10.0.0.1"),
            [device("Printer", "192.168.1.50", None), device("nas.local:445", "nas.local", Some(445)), device("[fd00::7]:80", "fd00::7", Some(80)), device("fd00::8", "fd00::8", None)]
        );
        // An address of a link alone, with the link.
        assert_eq!([read_host("fe80::1%7"), read_host("[fe80::1%eth0]:80")], [Some(("fe80::1%7".into(), None)), Some(("fe80::1%eth0".into(), Some(80)))]);
        assert_eq!([read_host("fe80::1%"), read_host("nas%7"), read_host("fe80::1%a b")], [None, None, None]);
        for wrong in ["a b", "nas:0", "nas:99999", "http://nas", "Printer=", "-nas", "[nas]:80"] {
            let d = read_device(wrong);
            assert!(d.host.is_empty() && !d.name.is_empty(), "{wrong}: {d:?}");
            assert_eq!(ask(&d), Got::Cannot);
        }
        assert_eq!((read_outside(" ").host.as_str(), read_outside("9.9.9.9:53").port), (OUTSIDE, Some(53)));
    }

    /// Names that Windows and systemd give their services, looked for as they are. What cannot be seen is
    /// taken out, and nothing in a name breaks out of the JSON.
    #[test]
    fn a_name_keeps_its_marks() {
        let long = format!("{} Service", "x".repeat(200));
        for name in ["MSSQL$SQLEXPRESS", "Spouleur d'impression", "TCP/IP NetBIOS Helper", "Intel(R) Audio \u{ae} [x64]", "dev-disk-by\\x2duuid.mount", "100% \"quoted\" #1!", &long] {
            assert_eq!(read_names(name), [name]);
        }
        assert_eq!(tidy(" a\u{7}b\u{202e}c\u{2066}d\u{2028} "), "abcd");
        assert_eq!(tidy(&"y".repeat(5000)).len(), 256);
        let m = crate::more::More {
            watched: vec![Watched { name: "a\"b\\c\u{7}$'</script>".into(), running: Some(true) }],
            reach: vec![unknown(Dev, "x\\\",\"answer\":\"yes")],
            ..Default::default()
        };
        let text = json(&m);
        assert!(text.starts_with(r#""watched":[{"name":"a\"b\\c$'</script>","running":true}]"#), "{text}");
        assert!(text.contains(r#""name":"x\\\",\"answer\":\"yes","answer":"unknown""#), "{text}");
        #[cfg(windows)]
        {
            let back = crate::other::read(format!("{{{text}}}").as_bytes()).unwrap().more;
            assert_eq!((back.watched[0].name.as_str(), back.reach[0].name.as_str(), back.reach[0].answer), ("a\"b\\c$'</script>", "x\\\",\"answer\":\"yes", Unknown));
        }
    }

    /// Nothing typed is dropped without a word.
    #[test]
    fn what_would_not_be_watched_is_said() {
        let many = |n: usize| (1..=n).map(|i| format!("p{i}")).collect::<Vec<_>>().join(", ");
        assert_eq!(left_out(&many(8), &many(8)), (None, None));
        let (names, devices) = left_out(&many(10), &many(9));
        assert!(names.as_ref().is_some_and(|t| t.contains("p9, p10")) && devices.as_ref().is_some_and(|t| t.contains("p9")), "{names:?} {devices:?}");
        // The same one twice is one, and another of the same name is not.
        assert_eq!(left_out("Spooler, spooler", "Printer=192.0.2.1, Printer=192.0.2.1"), (None, None));
        let twin = left_out("", "Printer=192.0.2.1, NAS=192.0.2.2, Printer=192.0.2.3").1;
        assert!(twin.as_ref().is_some_and(|t| t.contains("Printer")), "{twin:?}");
        assert_eq!(read_devices("Printer=192.0.2.1, Printer=192.0.2.3").len(), 1);
    }

    /// Without the adapter an address of a link alone cannot be reached.
    #[test]
    fn an_address_of_a_link_keeps_its_adapter() {
        // The adapter that this computer talks to itself over is 1 on both systems.
        let Some(SocketAddr::V6(at)) = address_of("fe80::1%1", 80) else { panic!("{:?}", address_of("fe80::1%1", 80)) };
        assert_eq!((at.ip().to_string().as_str(), at.scope_id(), at.port()), ("fe80::1", 1, 80));
        assert_eq!(address_of("192.0.2.5", 0), Some("192.0.2.5:0".parse().unwrap()));
        // Kept for when no name server answers, with the port that is asked for then.
        let here = "[fe80::2%4]:9".parse().unwrap();
        assert_eq!([last_found("a printer", 9, None), last_found("a printer", 9, Some(here))], [None, Some(here)]);
        assert_eq!(last_found("a printer", 443, None).unwrap().to_string(), "[fe80::2%4]:443");
    }

    #[test]
    fn what_stops_answering_is_out_after_a_minute() {
        let (mut net, mut at, all) = (Net::default(), 0, asked(true, true, "Printer=192.168.1.50"));
        let fine = seen(Got::Answer(0), Got::Answer(14), FINE);
        assert_eq!(answers(&run(&mut net, &mut at, 1, &all, &fine)), [(Gate, Yes), (Web, Yes), (Dev, Yes)]);
        run(&mut net, &mut at, 9, &all, &fine);
        let silent = seen(FINE, Got::Answer(14), LOST);
        let last = run(&mut net, &mut at, LOST_ENOUGH - 1, &all, &silent);
        assert_eq!((last[2].answer, last[2].lost, last[2].ms), (Yes, Some(33), Some(3)), "a few are lost, and it is not yet out");
        assert_eq!(answers(&run(&mut net, &mut at, 1, &all, &silent)), [(Gate, Yes), (Web, Yes), (Dev, Out)]);
        let back = run(&mut net, &mut at, 1, &all, &fine);
        assert_eq!((back[2].answer, back[2].name.as_str(), back[1].ms), (Yes, "Printer", Some(14)));
        // One that has not answered yet is unknown at first, and out after a minute like the others.
        let mut net = Net::default();
        assert_eq!(run(&mut net, &mut at, 1, &all, &silent)[2].answer, Unknown);
        assert_eq!(run(&mut net, &mut at, LOST_ENOUGH, &all, &silent)[2].answer, Out);
    }

    /// A silent router is told alone, whether or not it was asked for.
    #[test]
    fn a_silent_router_stands_for_all_behind_it() {
        let (mut net, mut at) = (Net::default(), 0);
        let all = asked(false, true, "Printer=192.168.1.50");
        run(&mut net, &mut at, 5, &all, &seen(FINE, FINE, FINE));
        let dead = seen(LOST, LOST, LOST);
        for _ in 0..40 {
            let now = run(&mut net, &mut at, 1, &all, &dead);
            assert!(now.iter().all(|r| r.answer != Out || r.target == Gate), "{now:?}");
        }
        assert_eq!(answers(&run(&mut net, &mut at, 1, &all, &dead)), [(Gate, Out), (Web, Unknown), (Dev, Unknown)]);
        // A device on the same switch still answers.
        assert_eq!(answers(&run(&mut net, &mut at, 1, &all, &seen(LOST, LOST, FINE))), [(Gate, Out), (Web, Unknown), (Dev, Yes)]);
        // The router is back and the internet not yet: that begins to count now.
        assert_eq!(answers(&run(&mut net, &mut at, LOST_ENOUGH - 1, &all, &seen(FINE, LOST, FINE))), [(Web, Unknown), (Dev, Yes)]);
        assert_eq!(answers(&run(&mut net, &mut at, 1, &all, &seen(FINE, LOST, FINE))), [(Web, Out), (Dev, Yes)]);
    }

    /// Some routers answer no ping. One that never did is not said to be out of reach, nor one that passes the rest on.
    #[test]
    fn a_router_that_keeps_silent_is_not_taken_for_a_dead_one() {
        let (mut net, mut at) = (Net::default(), 0);
        let quiet = run(&mut net, &mut at, 20, &asked(true, false, "Printer=192.168.1.50"), &Look { internet: None, ..seen(LOST, LOST, LOST) });
        assert_eq!(answers(&quiet), [(Gate, Unknown), (Dev, Out)]);
        let passing = run(&mut net, &mut at, 1, &asked(true, true, ""), &seen(LOST, FINE, FINE));
        assert_eq!((passing[0].answer, passing[0].ms, passing[0].lost), (Yes, None, None));
    }

    /// Many a VPN shuts off the network at hand while it is on. The internet is not watched here, so
    /// nothing else says that all is well.
    #[test]
    fn a_router_that_a_vpn_hides_is_not_out_of_reach() {
        let all = asked(true, false, "Printer=192.168.1.50");
        let look = |router, printer, tunnels: &[u64]| Look { internet: None, route: Route { tunnels: tunnels.to_vec(), ..HOME }, ..seen(router, LOST, printer) };
        let (mut net, mut at) = (Net::default(), 0);
        // One that has been on from the start hides nothing.
        run(&mut net, &mut at, 30, &all, &look(FINE, FINE, &[7]));
        // A new one is there for one look before it takes over.
        run(&mut net, &mut at, 1, &all, &look(FINE, FINE, &[7, 9]));
        assert_eq!(answers(&run(&mut net, &mut at, 60, &all, &look(LOST, LOST, &[7, 9]))), [(Gate, Unknown), (Dev, Unknown)]);
        // The VPN is off again and all is as it was, then the router fails.
        assert_eq!(answers(&run(&mut net, &mut at, 1, &all, &look(FINE, FINE, &[7]))), [(Gate, Yes), (Dev, Yes)]);
        assert_eq!(answers(&run(&mut net, &mut at, LOST_ENOUGH, &all, &look(LOST, LOST, &[7]))), [(Gate, Out), (Dev, Unknown)]);
        // It fails while a VPN is on that leaves the network at hand alone.
        run(&mut net, &mut at, 30, &all, &look(FINE, FINE, &[7, 9]));
        assert_eq!(answers(&run(&mut net, &mut at, LOST_ENOUGH, &all, &look(LOST, LOST, &[7, 9]))), [(Gate, Out), (Dev, Unknown)]);
    }

    /// A router that was silent before a new connection came up (a VPN, a virtual machine) has failed, and
    /// is told, or stays told. One lost ping is no silence yet.
    #[test]
    fn a_router_that_was_silent_before_the_vpn_is_out_of_reach() {
        let all = asked(true, false, "Printer=192.168.1.50");
        let look = |router, printer, tunnels: &[u64]| Look { internet: None, route: Route { tunnels: tunnels.to_vec(), ..HOME }, ..seen(router, LOST, printer) };
        for before in [2, 5, LOST_ENOUGH, 60] {
            let (mut net, mut at) = (Net::default(), 0);
            run(&mut net, &mut at, 30, &all, &look(FINE, FINE, &[]));
            run(&mut net, &mut at, before, &all, &look(LOST, LOST, &[]));
            for rounds in [LOST_ENOUGH, 360] {
                assert_eq!(answers(&run(&mut net, &mut at, rounds, &all, &look(LOST, LOST, &[9]))), [(Gate, Out), (Dev, Unknown)], "silent for {before} looks before");
            }
            // It is back, and then the VPN takes over: that is no failure.
            run(&mut net, &mut at, 1, &all, &look(FINE, FINE, &[9]));
            assert_eq!(answers(&run(&mut net, &mut at, 60, &all, &look(LOST, LOST, &[9]))), [(Gate, Unknown), (Dev, Unknown)]);
        }
        let (mut net, mut at) = (Net::default(), 0);
        run(&mut net, &mut at, 30, &all, &look(FINE, FINE, &[]));
        run(&mut net, &mut at, 1, &all, &look(LOST, LOST, &[]));
        assert_eq!(answers(&run(&mut net, &mut at, 60, &all, &look(LOST, LOST, &[9]))), [(Gate, Unknown), (Dev, Unknown)]);
    }

    /// A VPN that hides the router connects again, to another server or by itself, and is another
    /// connection then. The router's silence was its doing all along. Without a VPN for a minute the silence is the
    /// router's own, and the next VPN does not change that.
    #[test]
    fn a_vpn_that_connects_again_still_hides_the_router() {
        let all = asked(true, false, "Printer=192.168.1.50");
        let look = |router, printer, tunnels: &[u64]| Look { internet: None, route: Route { tunnels: tunnels.to_vec(), ..HOME }, ..seen(router, LOST, printer) };
        let hidden = [(Gate, Unknown), (Dev, Unknown)];
        for between in [0, 1, 2, LOST_ENOUGH - 1] {
            let (mut net, mut at) = (Net::default(), 0);
            run(&mut net, &mut at, 30, &all, &look(FINE, FINE, &[]));
            run(&mut net, &mut at, 1, &all, &look(FINE, FINE, &[9]));
            run(&mut net, &mut at, 60, &all, &look(LOST, LOST, &[9]));
            for again in 10..13 {
                // The VPN keeps the network at hand shut until it is connected again.
                for _ in 0..between {
                    assert_eq!(answers(&run(&mut net, &mut at, 1, &all, &look(LOST, LOST, &[]))), hidden, "{between} looks between");
                }
                for rounds in [1, 360] {
                    assert_eq!(answers(&run(&mut net, &mut at, rounds, &all, &look(LOST, LOST, &[again]))), hidden, "{between} looks between, connection {again}");
                }
            }
            // The VPN is off for good, and the router has failed meanwhile.
            assert_eq!(answers(&run(&mut net, &mut at, LOST_ENOUGH, &all, &look(LOST, LOST, &[]))), [(Gate, Out), (Dev, Unknown)]);
            assert_eq!(answers(&run(&mut net, &mut at, 60, &all, &look(LOST, LOST, &[13]))), [(Gate, Out), (Dev, Unknown)]);
        }
    }

    /// Many networks give their router the same address, and the next one's may answer no ping.
    #[test]
    fn another_router_with_the_same_address_is_another_router() {
        let all = asked(true, false, "");
        let look = |router, card: Option<u8>| Look { internet: None, route: Route { card: card.map(|c| [2, 0, 0, 0, 0, c]), ..HOME }, ..seen(router, LOST, LOST) };
        let (mut net, mut at) = (Net::default(), 0);
        for pause in [0, 7200] {
            run(&mut net, &mut at, 30, &all, &look(FINE, Some(1)));
            at += pause;
            // Its hardware address is known from the second look on.
            run(&mut net, &mut at, 1, &all, &look(LOST, None));
            assert_eq!(answers(&run(&mut net, &mut at, 60, &all, &look(LOST, Some(2)))), [(Gate, Unknown)], "after {pause} s");
        }
        // The same one that fails is told: Windows forgets its hardware address after a while.
        run(&mut net, &mut at, 30, &all, &look(FINE, Some(1)));
        run(&mut net, &mut at, 2, &all, &look(LOST, Some(1)));
        assert_eq!(answers(&run(&mut net, &mut at, LOST_ENOUGH, &all, &look(LOST, None))), [(Gate, Out)]);
    }

    /// "Check now" looks once, and many a router never answers.
    #[test]
    fn one_look_does_not_call_a_silent_router_out_of_reach() {
        let now = |router, internet, answers| router_now(&Look { router, internet, ..seen(LOST, LOST, LOST) }, answers);
        assert_eq!(now(Some(LOST), None, None), (Unknown, None));
        assert_eq!(now(Some(LOST), Some(LOST), Some("10.0.0.1:0".parse().unwrap())), (Unknown, None), "another one answered");
        assert_eq!(now(Some(LOST), Some(LOST), HOME.router), (Out, None), "it has answered before");
        assert_eq!(now(Some(LOST), Some(FINE), HOME.router), (Yes, None), "it passes the rest on");
        assert_eq!([now(Some(FINE), None, None), now(None, None, None)], [(Yes, Some(3)), (Unknown, None)]);
    }

    #[test]
    fn without_a_network_nothing_is_said_to_be_out() {
        let (mut net, mut at, all) = (Net::default(), 0, asked(true, true, "Printer=192.168.1.50"));
        run(&mut net, &mut at, 5, &all, &seen(FINE, FINE, FINE));
        run(&mut net, &mut at, 20, &all, &seen(FINE, LOST, LOST));
        let none = run(&mut net, &mut at, 30, &all, &Look::default());
        assert!(none.len() == 3 && none.iter().all(|r| r.answer == Unknown && r.ms.is_none() && r.lost.is_none()), "{none:?}");
        // Back from it, and from a sleep, everything begins again.
        assert_eq!(answers(&run(&mut net, &mut at, 1, &all, &seen(LOST, LOST, LOST))), [(Gate, Unknown), (Web, Unknown), (Dev, Unknown)]);
        run(&mut net, &mut at, LOST_ENOUGH - 2, &all, &seen(FINE, LOST, LOST));
        at += 3600;
        assert_eq!(answers(&run(&mut net, &mut at, 1, &all, &seen(FINE, LOST, LOST))), [(Gate, Yes), (Web, Unknown), (Dev, Unknown)]);
        // On another network, through another router.
        run(&mut net, &mut at, 20, &all, &seen(FINE, FINE, LOST));
        let away = Route { router: Some("10.0.0.1:0".parse().unwrap()), ..HOME };
        assert_eq!(run(&mut net, &mut at, 1, &all, &Look { route: away, ..seen(FINE, FINE, LOST) })[2].answer, Unknown);
        // A network that leads nowhere, such as a cable between two computers: the internet is not looked for there.
        let alone = Look { route: Route { up: true, ..Route::default() }, router: None, internet: None, devices: vec![("Printer".into(), FINE)] };
        assert_eq!(answers(&run(&mut net, &mut at, 20, &all, &alone)), [(Gate, Unknown), (Web, Unknown), (Dev, Yes)]);
    }

    #[test]
    fn nothing_counts_as_stopped_while_the_computer_starts() {
        let of = |running| vec![Watched { name: "Spooler".into(), running }];
        assert_eq!(settled(of(Some(false)), Some(60)), of(None));
        assert_eq!(settled(of(Some(true)), Some(60)), of(Some(true)));
        assert_eq!(settled(of(Some(false)), Some(SETTLED)), of(Some(false)));
        let p = Protection { antivirus: Guard::Off, firewall: Guard::On, bitlocker: Guard::Off };
        assert_eq!(settled_guard(p, Some(60)), Protection { antivirus: Guard::Unknown, ..p });
        assert_eq!(settled_guard(p, Some(9000)), p);
        // After an ordinary shutdown Windows goes on counting, so there the time since the sign-in counts.
        let days = Some(400_000);
        assert_eq!(running_for(days, 60), if cfg!(windows) { Some(60) } else { days });
        assert_eq!([running_for(Some(70), 5), running_for(days, 9000)], if cfg!(windows) { [Some(5), Some(9000)] } else { [Some(70), days] });
    }

    #[test]
    fn a_closed_port_is_an_answer_too() {
        let door = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let at = door.local_addr().unwrap();
        assert!(matches!(knock(at), Got::Answer(_)));
        drop(door);
        // Windows tries a refused port again for two seconds, so there it may run out of time instead.
        assert!(cfg!(windows) || matches!(knock(at), Got::Answer(_)));
        assert!(matches!(ping("127.0.0.1:0".parse().unwrap()), Got::Answer(_) | Got::Cannot));
    }

    /// Without an answer, and for a name that was added after the question, it is not known whether it runs.
    #[test]
    fn a_name_without_an_answer_is_not_known() {
        let names = ["b".to_string(), "a".to_string()];
        let of = |found: Option<Vec<Watched>>| of_each(&names, found).into_iter().map(|w| (w.name, w.running)).collect::<Vec<_>>();
        assert_eq!(of(None), [("b".into(), None), ("a".into(), None)]);
        let found = vec![Watched { name: "a".into(), running: Some(true) }, Watched { name: "gone".into(), running: Some(false) }];
        assert_eq!(of(Some(found)), [("b".into(), None), ("a".into(), Some(true))]);
    }

    /// What the names say on this computer: itself, and one that is surely not there.
    #[test]
    fn a_running_program_is_found_and_a_missing_one_is_not() {
        let own = std::env::current_exe().unwrap().file_name().unwrap().to_string_lossy().to_string();
        let all = running(&[own.clone(), "no-such-program-here".into()]);
        assert_eq!(all[0], Watched { name: own, running: Some(true) });
        // Without systemd it cannot be told, since a service's program can have another name.
        assert!(all[1].running == Some(false) || cfg!(unix) && all[1].running.is_none(), "{all:?}");
    }

    #[test]
    fn it_is_written_as_json() {
        let mut m = crate::more::More::default();
        assert_eq!(json(&m), r#""watched":[],"reach":[],"protection":null"#);
        m.watched = vec![Watched { name: "a\"b\\c.exe".into(), running: Some(false) }, Watched { name: "Spooler".into(), running: None }];
        m.reach = vec![unknown(Gate, ""), Reach { target: Dev, name: "Printer".into(), answer: Yes, ms: Some(4), lost: Some(10) }];
        m.protection = Some(Protection { antivirus: Guard::On, firewall: Guard::Off, bitlocker: Guard::Unknown });
        assert_eq!(
            json(&m),
            r#""watched":[{"name":"a\"b\\c.exe","running":false},{"name":"Spooler","running":null}],"reach":[{"kind":"router","name":"","answer":"unknown","ms":null,"lost":null},{"kind":"device","name":"Printer","answer":"yes","ms":4,"lost":10}],"protection":{"antivirus":"on","firewall":"off","bitlocker":"unknown"}"#
        );
        for g in [Guard::On, Guard::Off, Guard::Weak, Guard::Paused, Guard::Unknown] {
            assert_eq!(Guard::from_word(g.word()), g);
        }
        assert_eq!(Guard::from_word("something newer"), Guard::Unknown);
    }

    #[test]
    #[ignore = "reads this machine and asks 1.1.1.1; run with --ignored --nocapture"]
    fn this_computer_watched() {
        println!("{:?}\n{}", route().up, try_now(&Choices { names: read_names("Spooler, explorer.exe, sshd, nothing-here"), protection: true, ..asked(true, true, "one=127.0.0.1") }));
    }
}
