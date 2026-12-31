//! What another computer tells of itself at its /now address, and the address it is asked at: the part that both systems
//! read others by. On Windows remote.rs asks for it, on Linux linux/fleet.rs.

#[cfg(unix)]
use crate::json::{JsonObject, HSTRING};
use std::time::Duration;
#[cfg(windows)]
use windows::{core::HSTRING, Data::Json::JsonObject};

/// The longest answer that is read.
pub const LONGEST: usize = 64 * 1024;
/// After this long without an answer the other computer's figures show as missing.
pub const STALE: Duration = Duration::from_secs(5);
const LONGEST_ADDRESS: usize = 100;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Reading {
    pub host: String,
    pub cpu: Option<f64>,
    pub ram: Option<f64>,
    pub ram_used: Option<f64>,
    pub ram_total: Option<f64>,
    pub cpu_heat: Option<f64>,
    pub gpu: Option<f64>,
    pub gpu_used: Option<f64>,
    pub gpu_total: Option<f64>,
    pub gpu_heat: Option<f64>,
    /// The other computer says its graphics are built into its processor.
    pub gpu_built_in: bool,
    pub down: Option<f64>,
    pub up: Option<f64>,
    /// Its connection's top download speed, while it checks that, from 0.4.0 on.
    pub top: Option<f64>,
    /// How many processes it runs, from 0.3.0 on; none from an older computer.
    pub processes: Option<f64>,
    /// Its drives' space and its disks' health, from 0.3.0 on; empty from an older computer.
    pub drives: crate::drives::Drives,
    /// Uptime, disk activity, updates and containers, from 0.4.0 on.
    pub more: crate::more::More,
}

/// A listed computer as it is now, for the Linux web page and the phone (linux/fleet.rs). The Windows meters have more of
/// each (paint.rs, Computer).
#[cfg(any(unix, test))]
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Seen {
    /// As it is asked for, which tells it from every other.
    pub address: String,
    /// The name it gives or, until it has answered, its address.
    pub name: String,
    /// The name it gave last, as the log has it.
    pub host: Option<String>,
    /// None while it does not answer.
    pub reading: Option<Reading>,
    /// Since when it gives no answer, if it did before.
    pub quiet: Option<crate::warn::Quiet>,
    /// The person said that it is often asleep or off, so its silence is no news.
    pub may_be_off: bool,
    /// The person does not want to be told when it is unplugged.
    pub unplugged_off: bool,
}

/// The host and port in an address such as 100.64.0.5:8770 or http://nas.local:8770/. None if it is not one.
pub fn parse(text: &str) -> Option<(String, u16)> {
    let text = text.trim();
    if text.is_empty() || text.len() > LONGEST_ADDRESS {
        return None;
    }
    let text = text.strip_prefix("http://").unwrap_or(text);
    let text = text.strip_suffix('/').unwrap_or(text);
    let (host, port) = if let Some(rest) = text.strip_prefix('[') {
        let (inside, after) = rest.split_once(']')?;
        (inside, after.strip_prefix(':')?)
    } else {
        text.rsplit_once(':')?
    };
    let fine = |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | ':');
    if host.is_empty() || !host.chars().all(fine) {
        return None;
    }
    let port: u16 = port.parse().ok().filter(|p| *p > 0)?;
    Some((host.to_string(), port))
}

/// Reads the figures out of the page's answer, keeping only those that make sense.
pub fn read(body: &[u8]) -> Option<Reading> {
    let text = std::str::from_utf8(body).ok()?;
    let object = JsonObject::Parse(&HSTRING::from(text)).ok()?;
    let number = |name: &str, most: f64| {
        let name = HSTRING::from(name);
        object.GetNamedNumber(&name).ok().filter(|v| v.is_finite() && (0.0..=most).contains(v))
    };
    let host = object.GetNamedString(&HSTRING::from("host")).map(|h| crate::detail::tidy(&h.to_string())).unwrap_or_default();
    // Marks that turn text around (right-to-left overrides and isolates) could make the name read as something else.
    let turns = |c: &char| matches!(c, '\u{061c}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}');
    let mut host: String = host.chars().filter(|c| !turns(c)).take(24).collect();
    if host.is_empty() {
        host = crate::lang::tr("Other").into();
    }
    Some(Reading {
        host,
        cpu: number("cpu", 100.0),
        ram: number("ram", 100.0),
        ram_used: number("ramUsed", 1e15),
        ram_total: number("ramTotal", 1e15),
        cpu_heat: number("cpuHeat", 200.0),
        gpu: number("gpu", 100.0),
        gpu_used: number("gpuUsed", 1e15),
        gpu_total: number("gpuTotal", 1e15),
        gpu_heat: number("gpuHeat", 200.0),
        gpu_built_in: object.GetNamedBoolean(&HSTRING::from("gpuBuiltIn")).unwrap_or(false),
        down: number("down", 1e12),
        up: number("up", 1e12),
        processes: number("processes", 1e7),
        top: number("netTop", 1e12),
        drives: drives_of(&object),
        more: more_of(&object, &number),
    })
}

/// The drives and disks another computer shares, as far as they make sense: a name, a size of at most an exabyte and
/// no more free than there is, and a health word it knows.
fn drives_of(object: &JsonObject) -> crate::drives::Drives {
    use crate::drives::{tidy, Disk, Drive, Drives, Health, MOST};
    let list = |name: &str| object.GetNamedArray(&HSTRING::from(name)).ok();
    let mut found = Drives::default();
    let field = |o: &JsonObject, name: &str| o.GetNamedString(&HSTRING::from(name)).ok().map(|t| tidy(&t.to_string()));
    let size = |o: &JsonObject, name: &str| o.GetNamedNumber(&HSTRING::from(name)).ok().filter(|v| v.is_finite() && (0.0..=1e18).contains(v));
    if let Some(drives) = list("drives") {
        for i in 0..drives.Size().unwrap_or(0).min(MOST as u32) {
            let Ok(o) = drives.GetObjectAt(i) else { continue };
            if let (Some(name), Some(total), Some(free)) = (field(&o, "name"), size(&o, "total"), size(&o, "free")) {
                if free <= total && !name.is_empty() {
                    found.drives.push(Drive { name, total: total as u64, free: free as u64 });
                }
            }
        }
    }
    let states = |name: &str| {
        let mut each = Vec::new();
        let Some(all) = list(name) else { return each };
        for i in 0..all.Size().unwrap_or(0).min(MOST as u32) {
            let Ok(o) = all.GetObjectAt(i) else { continue };
            let health = o.GetNamedString(&HSTRING::from("health")).ok().and_then(|h| Health::from_word(&h.to_string()));
            if let (Some(name), Some(health)) = (field(&o, "name"), health) {
                let tag = size(&o, "tag").map_or(0, |t| t.clamp(0.0, u16::MAX as f64) as u16);
                each.push(Disk { name, health, tag });
            }
        }
        each
    };
    found.disks = states("disks");
    found.arrays = states("arrays");
    found
}

/// The rest of what another computer shares from 0.4.0 on, as far as it makes sense.
fn more_of(object: &JsonObject, number: &dyn Fn(&str, f64) -> Option<f64>) -> crate::more::More {
    use crate::more::{read_mac, Container, More, Standing, MOST};
    let mut containers = Vec::new();
    if let Ok(all) = object.GetNamedArray(&HSTRING::from("containers")) {
        for i in 0..all.Size().unwrap_or(0).min(MOST as u32) {
            let Ok(o) = all.GetObjectAt(i) else { continue };
            let text = |name: &str| o.GetNamedString(&HSTRING::from(name)).ok().map(|t| t.to_string());
            let name = text("name").map(|n| crate::drives::tidy(&n)).filter(|n| !n.is_empty());
            if let (Some(name), Some(standing)) = (name, text("state").and_then(|s| Standing::from_word(&s))) {
                containers.push(Container { name, standing });
            }
        }
    }
    let blind: Vec<String> = object.GetNamedArray(&HSTRING::from("blind")).map_or(Vec::new(), |all| (0..all.Size().unwrap_or(0).min(80)).filter_map(|i| Some(all.GetStringAt(i).ok()?.to_string())).collect());
    More {
        uptime: number("uptime", 1e10).map(|v| v as u64),
        disk: number("diskRead", 1e12).zip(number("diskWrite", 1e12)),
        updates: number("updates", 1e5).map(|v| v as u32),
        restart: object.GetNamedBoolean(&HSTRING::from("restart")).unwrap_or(false),
        containers,
        mac: object.GetNamedString(&HSTRING::from("mac")).ok().and_then(|m| read_mac(&m.to_string())),
        // Only that nobody is signed in there; the rest is for the Linux page of that computer itself, and for the diary, which
        // must not take silence for the end of a trouble.
        blind: blind.iter().filter(|w| *w == crate::more::NOT_SIGNED_IN).take(1).cloned().collect(),
        unseen: ["helper", "containers", "disks"].into_iter().filter(|w| blind.iter().any(|b| b == w)).map(String::from).collect(),
        stuck: blind.iter().any(|w| w == crate::more::STUCK),
        battery: object.GetNamedObject(&HSTRING::from("battery")).ok().and_then(|b| {
            let part = |name: &str| b.GetNamedNumber(&HSTRING::from(name)).ok().filter(|v| (0.0..=100.0).contains(v)).map(|v| v as u8);
            let plugged = b.GetNamedBoolean(&HSTRING::from("plugged")).ok()?;
            let ups = b.GetNamedBoolean(&HSTRING::from("ups")).unwrap_or(false);
            // A version before 1.2.0 does not say, and there an unplugged one goes down.
            let draining = b.GetNamedBoolean(&HSTRING::from("draining")).unwrap_or(false) || !plugged;
            // A UPS may not say how full it is.
            let charge = part("charge").or(ups.then_some(crate::more::Battery::UNKNOWN))?;
            Some(crate::more::Battery { charge, plugged, health: part("health"), ups, draining })
        }),
        power: crate::power::Draw::read(
            number("watts", 1e5),
            object.GetNamedString(&HSTRING::from("wattsFrom")).ok().map(|f| f.to_string()).as_deref(),
        ),
        watched: watched_of(object),
        reach: reach_of(object),
        protection: object.GetNamedObject(&HSTRING::from("protection")).ok().map(|p| {
            let part = |name: &str| p.GetNamedString(&HSTRING::from(name)).map_or(crate::watched::Guard::Unknown, |w| crate::watched::Guard::from_word(&w.to_string()));
            // A firewall is on, off or not known.
            let firewall = Some(part("firewall")).filter(|f| *f != crate::watched::Guard::Weak).unwrap_or(crate::watched::Guard::Unknown);
            crate::watched::Protection { antivirus: part("antivirus"), firewall, bitlocker: part("bitlocker") }
        }),
        wear: wear_of(object),
        heat_off: object.GetNamedBoolean(&HSTRING::from("heatOff")).unwrap_or(false),
    }
}

fn wear_of(object: &JsonObject) -> Vec<crate::more::Wear> {
    let Ok(all) = object.GetNamedArray(&HSTRING::from("wear")) else { return Vec::new() };
    let one = |o: JsonObject| {
        let name = crate::drives::tidy(&o.GetNamedString(&HSTRING::from("name")).ok()?.to_string());
        let used = o.GetNamedNumber(&HSTRING::from("used")).ok().filter(|v| (0.0..=255.0).contains(v))?;
        let tag = o.GetNamedNumber(&HSTRING::from("tag")).map_or(0.0, |t| t.clamp(0.0, u16::MAX as f64)) as u16;
        (!name.is_empty()).then_some(crate::more::Wear { name, tag, used: used as u8 })
    };
    (0..all.Size().unwrap_or(0).min(crate::drives::MOST as u32)).filter_map(|i| one(all.GetObjectAt(i).ok()?)).collect()
}

/// What another computer watches for itself, from 1.2.0 on. An older one gives none, and then nothing is said of it.
fn watched_of(object: &JsonObject) -> Vec<crate::watched::Watched> {
    let Ok(all) = object.GetNamedArray(&HSTRING::from("watched")) else { return Vec::new() };
    let one = |o: JsonObject| {
        let name = crate::watched::tidy(&o.GetNamedString(&HSTRING::from("name")).ok()?.to_string());
        let running = o.GetNamedBoolean(&HSTRING::from("running")).ok();
        (!name.is_empty()).then_some(crate::watched::Watched { name, running })
    };
    (0..all.Size().unwrap_or(0).min(crate::watched::MOST as u32)).filter_map(|i| one(all.GetObjectAt(i).ok()?)).collect()
}

fn reach_of(object: &JsonObject) -> Vec<crate::watched::Reach> {
    use crate::watched::{Answer, Reach, Target};
    let Ok(all) = object.GetNamedArray(&HSTRING::from("reach")) else { return Vec::new() };
    let one = |o: JsonObject| {
        let text = |name: &str| o.GetNamedString(&HSTRING::from(name)).ok().map(|t| t.to_string());
        let number = |name: &str, most: f64| o.GetNamedNumber(&HSTRING::from(name)).ok().filter(|v| (0.0..=most).contains(v));
        let target = Target::from_word(&text("kind")?)?;
        let name = crate::watched::tidy(&text("name").unwrap_or_default());
        let answer = text("answer").and_then(|a| Answer::from_word(&a)).unwrap_or(Answer::Unknown);
        (target != Target::Device || !name.is_empty())
            .then(|| Reach { target, name, answer, ms: number("ms", 60_000.0).map(|v| v as u32), lost: number("lost", 100.0).map(|v| v as u8) })
    };
    (0..all.Size().unwrap_or(0).min(crate::watched::MOST as u32 + 2)).filter_map(|i| one(all.GetObjectAt(i).ok()?)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_are_read_the_ways_people_write_them() {
        assert_eq!(parse("100.64.0.5:8770"), Some(("100.64.0.5".into(), 8770)));
        assert_eq!(parse(" http://nas.local:8770/ "), Some(("nas.local".into(), 8770)));
        assert_eq!(parse("[fd7a:115c::1]:80"), Some(("fd7a:115c::1".into(), 80)));
        for wrong in ["", "nas.local", "nas:0", "nas:99999", "a b:80", "nas:80/x", "https://nas:443", "user@nas:80"] {
            assert_eq!(parse(wrong), None, "{wrong}");
        }
    }

    /// What 0.4.0 adds reads back as it was shared, an older computer sends none of it, and nonsense is dropped.
    #[test]
    fn the_rest_of_the_figures_read_back() {
        use crate::more::{json, Container, More, Standing};
        use crate::watched::{Answer, Guard, Protection, Reach, Target, Watched};
        let more = More {
            uptime: Some(1_234_567),
            disk: Some((1e6, 2e5)),
            updates: Some(12),
            restart: true,
            containers: vec![Container { name: "web".into(), standing: Standing::Failed }],
            mac: Some([0, 0x1b, 0x21, 1, 2, 3]), blind: vec![],
            battery: Some(crate::more::Battery { charge: 18, plugged: false, health: Some(64), ups: false, draining: true }),
            power: crate::power::Draw::read(Some(61.5), Some("chips")),
            watched: vec![Watched { name: "backup.exe".into(), running: Some(false) }, Watched { name: "Spooler".into(), running: None }],
            reach: vec![
                Reach { target: Target::Router, name: String::new(), answer: Answer::Yes, ms: Some(2), lost: Some(0) },
                Reach { target: Target::Device, name: "Printer".into(), answer: Answer::Out, ms: None, lost: Some(100) },
            ],
            protection: Some(Protection { antivirus: Guard::On, firewall: Guard::Off, bitlocker: Guard::Paused }),
            ..Default::default()
        };
        let body = format!(r#"{{"host":"nas",{}}}"#, json(&more, 20));
        assert_eq!(read(body.as_bytes()).unwrap().more, more);
        assert_eq!(read(br#"{"host":"old","cpu":3}"#).unwrap().more, More::default());
        let odd = read(br#"{"uptime":-1,"diskRead":5,"updates":"many","restart":"yes","watts":-4,"wattsFrom":"chips","containers":[{"name":"","state":"failed"},{"name":"x","state":"fine"},7],"mac":"ff:ff:ff:ff:ff:ff"}"#).unwrap();
        assert_eq!(odd.more, More::default());
    }

    /// An answer as 1.1.0 gives it, whole. What it does not tell is not told, and not taken for fine: no line in the panel
    /// or the note says anything of it.
    #[test]
    fn a_computer_with_1_1_0_says_nothing_of_what_it_does_not_know() {
        let body = br#"{"version":"1.1.0","host":"old","cpu":3.0,"ram":41.0,"ramUsed":1e9,"ramTotal":16e9,"cpuHeat":null,"gpu":null,"gpuUsed":null,"gpuTotal":null,"gpuHeat":null,"gpuBuiltIn":false,"down":0.0,"up":0.0,"processes":212.0,"netTop":null,"drives":[{"name":"C:","total":1000000000000,"free":500000000000,"low":false}],"disks":[],"arrays":[],"uptime":7200,"diskRead":0,"diskWrite":0,"updates":0,"restart":false,"containers":[],"mac":null,"blind":[]}"#;
        let r = read(body).unwrap();
        assert_eq!((r.cpu, r.more.uptime), (Some(3.0), Some(7200)));
        assert!(r.more.watched.is_empty() && r.more.reach.is_empty() && r.more.protection.is_none());
        #[cfg(windows)]
        assert_eq!(crate::paint::more_lines(&r.more, &[], &[]).len(), 2, "its disks and its uptime");
        // Words of a later version are not known, and nonsense is dropped.
        let odd = read(br#"{"protection":{"antivirus":"splendid","firewall":"weak"},"watched":[{"name":""},{"name":"x","running":"yes"},7],"reach":[{"kind":"moon","answer":"yes"},{"kind":"device","answer":"yes"},{"kind":"router","answer":"perhaps","ms":-4,"lost":900}]}"#).unwrap().more;
        use crate::watched::{Answer, Guard, Protection, Reach, Target, Watched};
        assert_eq!(odd.protection, Some(Protection { antivirus: Guard::Unknown, firewall: Guard::Unknown, bitlocker: Guard::Unknown }));
        assert_eq!(odd.watched, [Watched { name: "x".into(), running: None }]);
        assert_eq!(odd.reach, [Reach { target: Target::Router, name: String::new(), answer: Answer::Unknown, ms: None, lost: None }]);
    }

    #[test]
    fn figures_that_make_no_sense_are_left_out() {
        let body = br#"{"host":"home-server\u0007","cpu":12.5,"ram":250,"ramUsed":1e9,"ramTotal":16e9,"cpuHeat":null,"down":-5,"up":1024}"#;
        let r = read(body).unwrap();
        assert_eq!(r.host, "home-server");
        assert_eq!((r.cpu, r.ram, r.cpu_heat, r.down, r.up), (Some(12.5), None, None, None, Some(1024.0)));
        assert_eq!(r.gpu, None);
        let with_gpu = read(br#"{"host":"pc","gpu":31,"gpuUsed":2e9,"gpuTotal":8e9,"gpuHeat":66,"cpu":5}"#).unwrap();
        assert_eq!((with_gpu.gpu, with_gpu.gpu_total, with_gpu.gpu_heat), (Some(31.0), Some(8e9), Some(66.0)));
        assert_eq!(read(br#"{"gpu":101}"#).unwrap().gpu, None);
        assert_eq!(read(b"not json"), None);
        assert_eq!(read(br#"{"cpu":"x"}"#).unwrap().host, "Other");
        // A right-to-left override is taken out of the name.
        assert_eq!(read("{\"host\":\"nas\u{202e}gnp.exe\u{2066}\"}".as_bytes()).unwrap().host, "nasgnp.exe");
        assert_eq!(read("{\"host\":\"\u{202e}\"}".as_bytes()).unwrap().host, "Other");
    }
}
