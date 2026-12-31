//! The optional helper: a second small service that runs as the administrator and does only three things, each of them
//! the person's choice when it is added. It asks each disk how healthy it is, through smartctl, it asks Docker or
//! Podman which containers are not running, and it reads the processor's energy counters. All need rights that the main program, which answers on the network,
//! should not have, so the two are kept apart: the helper has no network, takes no requests, and writes what it finds
//! to one small file that the main program reads.
//!
//! What it looks at is fixed in its service file, which only the administrator can write, and not in settings.conf,
//! whose folder belongs to the main program's account.

use super::tool;
use crate::drives::{tidy, Disk, Health};
use crate::more::{Container, Standing, Wear};
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::time::{Duration, Instant};

/// Adds, changes or removes the helper: --helper disks,containers,power or --helper none.
pub const CHOOSE: &str = "--helper";
/// What the helper's own service runs.
pub const RUN: &str = "--helper-run";
pub const UNIT: &str = "/etc/systemd/system/taskbar-system-hud-helper.service";
pub const SERVICE: &str = "taskbar-system-hud-helper.service";
const FOLDER: &str = "/run/taskbar-system-hud-helper";
const FOUND: &str = "/run/taskbar-system-hud-helper/found.json";
/// Findings older than this are not shown, so that a helper that has stopped is not taken for healthy disks.
const STALE: i64 = 600;
/// What the processor drew is an average over one round, so it is old much sooner.
const POWER_STALE: i64 = 95;
const ROUND: Duration = Duration::from_secs(30);
/// The disks are asked every half hour.
const DISK_ROUNDS: u32 = 60;

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Parts {
    pub disks: bool,
    pub containers: bool,
    /// What the processor draws, from its energy counters.
    pub power: bool,
}

impl Parts {
    /// Reads "disks", "containers", "power" or several, with a comma or a space between; "none" is none of them.
    pub fn read<'a>(words: impl Iterator<Item = &'a str>) -> Option<Parts> {
        let mut parts = Parts::default();
        let mut any = false;
        for word in words.flat_map(|w| w.split(',')).map(str::trim).filter(|w| !w.is_empty()) {
            match word {
                "disks" => parts.disks = true,
                "containers" => parts.containers = true,
                "power" => parts.power = true,
                "none" => {}
                _ => return None,
            }
            any = true;
        }
        any.then_some(parts)
    }

    fn words(self) -> String {
        let each = [(self.disks, "disks"), (self.containers, "containers"), (self.power, "power")];
        each.iter().filter(|e| e.0).map(|e| e.1).collect::<Vec<_>>().join(" ")
    }
}

/// The helper's service file. It runs as root, which the disks and Docker's socket ask for, with everything else that
/// root could do taken away: no network, nothing on the disk writable but its own folder in /run, and of root's rights
/// only those that asking a disk needs.
pub fn unit_text(parts: Parts) -> String {
    let rights = if parts.disks { "CAP_SYS_RAWIO CAP_SYS_ADMIN" } else { "" };
    // In systemd 249 (Ubuntu 22.04) ProtectClock closes every device but the clock, the disks too. The
    // rights above do not include setting the clock.
    let devices = if parts.disks { "PrivateDevices=no" } else { "PrivateDevices=yes\nProtectClock=yes" };
    format!(
        "\
[Unit]
Description=Taskbar System HUD helper (disk health, containers and power)
After=local-fs.target

[Service]
ExecStart=/usr/local/bin/taskbar-system-hud {RUN} {}
Restart=on-failure
RestartSec=60
RuntimeDirectory=taskbar-system-hud-helper
RuntimeDirectoryMode=0755
UMask=0022
NoNewPrivileges=yes
PrivateNetwork=yes
RestrictAddressFamilies=AF_UNIX
ProtectSystem=strict
ProtectHome=yes
PrivateTmp=yes
{devices}
ProtectKernelTunables=yes
ProtectKernelModules=yes
ProtectKernelLogs=yes
ProtectControlGroups=yes
ProtectHostname=yes
RestrictNamespaces=yes
RestrictRealtime=yes
RestrictSUIDSGID=yes
LockPersonality=yes
MemoryDenyWriteExecute=yes
SystemCallArchitectures=native
CapabilityBoundingSet={rights}
AmbientCapabilities=

[Install]
WantedBy=multi-user.target
",
        parts.words()
    )
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Found {
    pub disks: Vec<Disk>,
    pub containers: Vec<Container>,
    /// What it was added for and cannot see.
    pub blind: Vec<String>,
    /// How much of its rated life each disk says is used, for those that say it for certain.
    pub wear: Vec<Wear>,
    /// What the processor drew, in watts, since the round before.
    pub power: Option<f64>,
    /// How many of the disks that spin sleep now.
    pub asleep: usize,
}

/// What the processor draws and how many disks sleep, by the helper's last round.
pub fn power() -> (Option<f64>, usize) {
    power_in(&std::fs::read_to_string(FOUND).unwrap_or_default(), crate::dates::now())
}

fn power_in(text: &str, now: i64) -> (Option<f64>, usize) {
    let v: Value = serde_json::from_str(text).unwrap_or_default();
    if !v["at"].as_i64().is_some_and(|at| (now - at).abs() <= POWER_STALE) {
        return (None, 0);
    }
    (v["power"].as_f64(), v["asleep"].as_u64().unwrap_or(0) as usize)
}

/// The helper was added and should have written by now, and its findings are missing or old: it has stopped, or hangs. Just
/// after a sleep they are old too, until its next round, so it counts only once it has been so for a while awake.
pub fn fell_silent() -> bool {
    static SINCE: std::sync::Mutex<Option<Instant>> = std::sync::Mutex::new(None);
    let added = std::fs::metadata(UNIT).and_then(|m| m.modified()).ok().and_then(|at| at.elapsed().ok());
    let mut since = SINCE.lock().unwrap();
    if !silent(added, super::upkeep::uptime(), found().is_some()) {
        *since = None;
        return false;
    }
    // This clock stands still in a sleep.
    since.get_or_insert_with(Instant::now).elapsed() > ROUND + ROUND / 2
}

/// Not in its first minutes, after it was added or the computer started, since the first look at the disks takes a while.
fn silent(added: Option<Duration>, up: Option<u64>, writes: bool) -> bool {
    let long = STALE as u64;
    !writes && added.is_some_and(|a| a.as_secs() > long) && up.is_some_and(|u| u > long)
}

/// What the helper last found, if it is there and running.
pub fn found() -> Option<Found> {
    read_found(&std::fs::read_to_string(FOUND).ok()?, crate::dates::now())
}

fn read_found(text: &str, now: i64) -> Option<Found> {
    let v: Value = serde_json::from_str(text).ok()?;
    if (now - v["at"].as_i64()?).abs() > STALE {
        return None;
    }
    let each = |name: &str| v[name].as_array().cloned().unwrap_or_default();
    let name = |o: &Value| o["name"].as_str().map(tidy).filter(|n| !n.is_empty());
    Some(Found {
        disks: each("disks").iter().filter_map(|o| Some(Disk { name: name(o)?, health: Health::from_word(o["health"].as_str()?)?, tag: 0 })).collect(),
        containers: each("containers")
            .iter()
            .filter_map(|o| Some(Container { name: name(o)?, standing: Standing::from_word(o["state"].as_str()?)? }))
            .collect(),
        blind: each("blind").iter().filter_map(|b| b.as_str()).map(tidy).filter(|b| ["disks", "containers"].contains(&b.as_str()) || b.starts_with("disk ")).collect(),
        wear: each("wear").iter().filter_map(|o| Some(Wear { name: name(o)?, tag: u16::try_from(o["tag"].as_u64()?).ok()?, used: u8::try_from(o["used"].as_u64()?).ok()? })).collect(),
        power: v["power"].as_f64(),
        asleep: v["asleep"].as_u64().unwrap_or(0) as usize,
    })
}

fn write_found(f: &Found, now: i64) -> std::io::Result<()> {
    let disks: Vec<Value> = f.disks.iter().map(|d| json!({"name": d.name, "health": d.health.word()})).collect();
    let wear: Vec<Value> = f.wear.iter().map(|w| json!({"name": w.name, "tag": w.tag, "used": w.used})).collect();
    let containers: Vec<Value> = f.containers.iter().map(|c| json!({"name": c.name, "state": c.standing.word()})).collect();
    let text = json!({"at": now, "disks": disks, "wear": wear, "containers": containers, "blind": f.blind, "power": f.power, "asleep": f.asleep}).to_string();
    let part = format!("{FOUND}.part");
    std::fs::File::create(&part)?.write_all(text.as_bytes())?;
    std::fs::rename(&part, FOUND)
}

/// The helper itself, as its service runs it.
pub fn run(words: &[String]) -> i32 {
    let Some(parts) = Parts::read(words.iter().map(String::as_str)).filter(|p| *p != Parts::default()) else {
        eprintln!("Only the helper's own service uses {RUN}. To add the helper, use: sudo {} {CHOOSE} disks,containers", super::PROGRAM);
        return 2;
    };
    if !Path::new(FOLDER).is_dir() {
        eprintln!("The folder {FOLDER} is not there. The helper cannot be started by hand, because its service makes that folder.");
        return 1;
    }
    if parts.disks && tool::find("smartctl").is_none() {
        eprintln!("The health of the disks cannot be read, because smartctl is not installed. Please install the package smartmontools.");
    }
    let mut energy = if parts.power { super::power::Energy::open(Path::new(super::power::COUNTERS)) } else { None };
    if parts.power && energy.is_none() {
        eprintln!("The power that the processor uses cannot be read, because this computer's processor has no energy counters.");
    }
    let mut disks = Disks::default();
    let mut said = Vec::new();
    for round in 0u32.. {
        if parts.disks && round % DISK_ROUNDS == 0 {
            disks.ask();
        }
        let containers = if parts.containers { ask_containers() } else { Some(Vec::new()) };
        let mut blind = Vec::new();
        if parts.disks {
            blind.extend(disks.blind());
        }
        if containers.is_none() {
            blind.push("containers".to_string());
        }
        if blind != said {
            match blind.as_slice() {
                [] => eprintln!("The helper can read everything again that it was added for."),
                _ if containers.is_none() => eprintln!("The helper cannot read: {}. To read containers, it needs Docker or Podman to run, and its socket to be on.", blind.join(", ")),
                _ => eprintln!("The helper cannot read the health of: {}.", blind.join(", ")),
            }
            said = blind.clone();
        }
        let found = Found { disks: disks.found(), containers: containers.unwrap_or_default(), blind, wear: disks.wear.iter().map(|w| w.1.clone()).collect(), power: energy.as_mut().and_then(|e| e.watts()), asleep: disks.at_rest(Path::new(BLOCKS)) };
        if let Err(why) = write_found(&found, crate::dates::now()) {
            eprintln!("The helper could not save its readings in {FOUND} ({why}).");
        }
        std::thread::sleep(ROUND);
    }
    0
}

/// One disk: how smartctl is asked about it, which tells those behind one RAID card apart, its device, its last answer,
/// how many times in a row it has given none since, and whether it is built in, so that it should always be there.
struct Known {
    key: String,
    device: String,
    last: Option<Disk>,
    missed: u32,
    built_in: bool,
}

#[derive(Default)]
struct Disks {
    known: Vec<Known>,
    asleep: bool,
    /// The devices that slept at the last look.
    resting: Vec<String>,
    /// The last scan was answered, if only with no disk at all.
    scanned: bool,
    /// Disks that the system has and the scan leaves out, such as one in a USB box that smartctl does not know.
    left_out: Vec<String>,
    /// How much each disk has been read and written (/sys/block), to tell one that sleeps from one that only says so.
    moved: Vec<(String, u64)>,
    /// The last word of each disk on how much of its rated life is used, by how it was asked: several behind one RAID card
    /// have one name.
    wear: Vec<(String, Wear)>,
}

#[derive(Clone)]
enum Answer {
    Verdict(Disk),
    Asleep,
    Nothing,
}

const BLOCKS: &str = "/sys/block";

impl Disks {
    fn ask(&mut self) {
        let longest = Duration::from_secs(60);
        let Some(scan) = tool::ask("smartctl", &["--scan", "-j"], "", longest).and_then(|(code, out)| scan_in(code, &out)) else {
            return self.not_scanned();
        };
        let blocks = Path::new(BLOCKS);
        self.left_out = left_out(blocks, &scan);
        let ask = |device: &str, kind: &Option<String>, even_asleep: bool| {
            // A disk that sleeps is left asleep, and its last answer stands.
            let mut args = if even_asleep { vec![] } else { vec!["-n", "standby"] };
            args.extend(["-i", "-H", "-A", "-j"]);
            if let Some(kind) = kind {
                args.extend(["-d", kind]);
            }
            args.push(device);
            tool::ask("smartctl", &args, "", longest).map(|(_, out)| out).unwrap_or_default()
        };
        let mut answers = Vec::new();
        let key = |device: &str, kind: &Option<String>| format!("{device} {}", kind.as_deref().unwrap_or_default());
        self.wear.retain(|w| scan.iter().any(|(device, kind)| key(device, kind) == w.0));
        for (device, kind) in scan.into_iter().take(crate::drives::MOST) {
            let mut out = ask(&device, &kind, false);
            let mut answer = answer_in(&out, &device);
            let io = work_done(blocks, &device);
            let before = self.moved.iter().find(|m| m.0 == device).map(|m| m.1);
            // smartctl also says "SLEEP" of a disk that fails the question. One that was read or written since the last
            // look does not sleep, so asking it wakes nothing.
            if matches!(answer, Answer::Asleep) && String::from_utf8_lossy(&out).contains("SLEEP mode") && before.is_some() && io.is_some() && before != io {
                out = ask(&device, &kind, true);
                answer = match answer_in(&out, &device) {
                    Answer::Asleep => Answer::Nothing,
                    other => other,
                };
            }
            let key = key(&device, &kind);
            if let Answer::Verdict(d) = &answer {
                self.worn(&key, &d.name, &out);
            }
            if let Some(io) = io {
                self.moved.retain(|m| m.0 != device);
                self.moved.push((device.clone(), io));
            }
            let built_in = built_in(blocks, &device);
            answers.push((key, device, answer, built_in));
        }
        self.take(answers);
    }

    /// Keeps what a disk says of its wear, under its own tag.
    fn worn(&mut self, key: &str, name: &str, out: &[u8]) {
        self.wear.retain(|w| w.0 != key);
        let v: Value = serde_json::from_slice(out).unwrap_or_default();
        let tag = crate::drives::tag_of(v["serial_number"].as_str().unwrap_or(""), "");
        self.wear.extend(used_in(out).map(|used| (key.to_string(), Wear { name: name.into(), tag, used })));
    }

    /// Takes a round of answers: how each disk was asked, its device, what it said, and whether it is built in. A disk
    /// that gave a verdict before and gives none now, though it is there and awake, is a warning from the second time
    /// on: a disk often ends that way. So is a built-in one that the system no longer has, until the
    /// helper starts again, also when it was the only one; one on USB may simply be unplugged.
    fn take(&mut self, answers: Vec<(String, String, Answer, bool)>) {
        self.resting = answers.iter().filter(|a| matches!(a.2, Answer::Asleep)).map(|a| a.1.clone()).collect();
        self.asleep = !self.resting.is_empty();
        self.scanned = true;
        let warned = |d: Disk| if d.health == Health::Good { Disk { health: Health::Warning, ..d } } else { d };
        let mut before = std::mem::take(&mut self.known);
        for (key, device, answer, built_in) in answers {
            let old = before.iter().position(|k| k.key == key).map(|i| before.remove(i));
            let (last, missed) = old.map_or((None, 0), |k| (k.last, k.missed));
            let (last, missed) = match answer {
                Answer::Verdict(disk) => (Some(disk), 0),
                Answer::Asleep => (last, missed),
                Answer::Nothing => (last.map(|d| if missed >= 1 { warned(d) } else { d }), missed + 1),
            };
            self.known.push(Known { key, device, last, missed, built_in });
        }
        for gone in before.into_iter().filter(|k| k.built_in && k.last.is_some()) {
            self.known.push(Known { last: gone.last.map(warned), ..gone });
        }
        self.known.truncate(2 * crate::drives::MOST);
    }

    /// A scan without an answer says nothing of any disk, and least of all that one is gone.
    fn not_scanned(&mut self) {
        (self.resting, self.asleep, self.scanned) = (Vec::new(), false, false);
    }

    /// How many of the disks that spin still sleep: those that did at the last look and were not read or written since. Asking them
    /// is left to the next look.
    fn at_rest(&self, blocks: &Path) -> usize {
        let still = |d: &&String| {
            let before = self.moved.iter().find(|m| m.0 == **d).map(|m| m.1);
            before.is_some() && work_done(blocks, d) == before && super::power::spins(&blocks.join(d.trim_start_matches("/dev/")))
        };
        self.resting.iter().filter(still).count()
    }

    fn found(&self) -> Vec<Disk> {
        let mut all: Vec<Disk> = self.known.iter().filter(|_| self.scanned).filter_map(|k| k.last.clone()).collect();
        // The ones in trouble first, since only so many are shown.
        all.sort_by_key(|d| d.health == Health::Good);
        all
    }

    /// What cannot be seen: "disks" when none has said anything, and it is not because they sleep; else "disk sdb" for
    /// each that never gave a verdict.
    fn blind(&self) -> Vec<String> {
        if !self.scanned || (!self.asleep && self.known.iter().all(|k| k.last.is_none())) {
            return vec!["disks".into()];
        }
        let silent = self.known.iter().filter(|k| k.last.is_none() && k.missed > 0).map(|k| k.device.trim_start_matches("/dev/").to_string());
        let mut all: Vec<String> = silent.chain(self.left_out.iter().cloned()).map(|d| format!("disk {d}")).collect();
        all.sort();
        all.dedup();
        all.truncate(crate::drives::MOST);
        all
    }
}

/// How often a disk was read and written since the computer started. Only for a device of its own in /sys/block.
fn work_done(blocks: &Path, device: &str) -> Option<u64> {
    let stat = std::fs::read_to_string(blocks.join(device.strip_prefix("/dev/")?).join("stat")).ok()?;
    let figures: Vec<u64> = stat.split_whitespace().filter_map(|f| f.parse().ok()).collect();
    Some(figures.first()? + figures.get(4)?)
}

/// Whether a disk should always be there: not one on USB.
fn built_in(blocks: &Path, device: &str) -> bool {
    let name = device.trim_start_matches("/dev/");
    if !name.starts_with("sd") {
        return true;
    }
    std::fs::canonicalize(blocks.join(name)).is_ok_and(|p| !p.components().any(|c| c.as_os_str().to_string_lossy().starts_with("usb")))
}

/// The disks in /sys/block that the scan does not list. Sticks and card readers, which come and go, are not asked
/// after, and behind a RAID card the names do not match, so nothing is said there.
fn left_out(blocks: &Path, scan: &[(String, Option<String>)]) -> Vec<String> {
    if scan.is_empty() || scan.iter().any(|s| s.0.starts_with("/dev/bus/")) {
        return Vec::new();
    }
    let listed = |name: &str| {
        // smartctl names an NVMe disk nvme0, and the system calls its space nvme0n1.
        let controller = name.strip_prefix("nvme").and_then(|n| n.split('n').next()).map(|n| format!("nvme{n}"));
        scan.iter().map(|s| s.0.trim_start_matches("/dev/")).any(|s| s == name || controller.as_deref() == Some(s))
    };
    let Ok(all) = std::fs::read_dir(blocks) else { return Vec::new() };
    let names = all.flatten().map(|e| e.file_name().to_string_lossy().to_string());
    let path = |n: &str| n.strip_prefix("nvme").is_some_and(|n| n.contains('c'));
    names
        .filter(|n| (n.starts_with("sd") || n.starts_with("nvme")) && !path(n) && !listed(n))
        .filter(|n| std::fs::read_to_string(blocks.join(n).join("removable")).is_ok_and(|r| r.trim() == "0"))
        .collect()
}

/// What smartctl's answer about a disk comes to.
fn answer_in(out: &[u8], device: &str) -> Answer {
    if let Some(disk) = disk_in(out, device) {
        return Answer::Verdict(disk);
    }
    let v: Value = serde_json::from_slice(out).unwrap_or_default();
    let said: Vec<String> = v["smartctl"]["messages"].as_array().into_iter().flatten().filter_map(|m| Some(m["string"].as_str()?.to_uppercase())).collect();
    // "Device is in STANDBY mode, exit(2)", and SLEEP, IDLE_B and the like.
    if said.iter().any(|m| m.contains("DEVICE IS IN ") && m.contains("MODE")) { Answer::Asleep } else { Answer::Nothing }
}

/// What a scan found, which can be no disk at all, or None if it failed. smartctl leaves the list out where it is empty,
/// so only its own word that all went well tells the two apart.
fn scan_in(code: i32, out: &[u8]) -> Option<Vec<(String, Option<String>)>> {
    let v: Value = serde_json::from_slice(out).ok()?;
    (code == 0 && v["smartctl"]["exit_status"].as_i64() == Some(0)).then(|| devices_in(out))
}

/// The disks that `smartctl --scan -j` lists: the device, and how to speak to it where the scan knows. It does not open
/// the disks, and calls a SATA one "scsi"; told that, smartctl would no longer look for what is behind it and get no
/// verdict. So that word is left out, and smartctl finds out for itself.
fn devices_in(out: &[u8]) -> Vec<(String, Option<String>)> {
    let Ok(v) = serde_json::from_slice::<Value>(out) else { return Vec::new() };
    let each = v["devices"].as_array().cloned().unwrap_or_default();
    let kind = |d: &Value| d["type"].as_str().filter(|k| *k != "scsi").map(String::from);
    each.iter().filter_map(|d| Some((d["name"].as_str()?.to_string(), kind(d)))).filter(|(name, _)| name.starts_with("/dev/")).collect()
}

/// What one disk says: bad when it fails its own check, a warning when it has sectors it cannot read or, for an NVMe
/// disk, when it raises one of its own warnings. None when it gave no verdict, such as while it sleeps.
fn disk_in(out: &[u8], device: &str) -> Option<Disk> {
    let v: Value = serde_json::from_slice(out).ok()?;
    let passed = v["smart_status"]["passed"].as_bool()?;
    let unread = v["ata_smart_attributes"]["table"].as_array().is_some_and(|t| {
        // 197 is sectors waiting to be read again, 198 those that could not be. On some disks smartctl knows that the
        // figure means nothing, and has "Bogus" in its name.
        let real = |a: &&Value| !a["name"].as_str().unwrap_or("").contains("Bogus");
        t.iter().filter(real).any(|a| matches!(a["id"].as_u64(), Some(197 | 198)) && a["raw"]["value"].as_u64().is_some_and(|n| n > 0))
    });
    let warns = v["nvme_smart_health_information_log"]["critical_warning"].as_u64().is_some_and(|w| w != 0);
    let health = match (passed, unread || warns) {
        (false, _) => Health::Bad,
        (true, true) => Health::Warning,
        (true, false) => Health::Good,
    };
    let short = device.trim_start_matches("/dev/");
    let model = v["model_name"].as_str().or(v["scsi_model_name"].as_str()).unwrap_or("").trim();
    // Its name holds the device, by which two of one model are told apart.
    Some(Disk { name: tidy(&if model.is_empty() { short.to_string() } else { format!("{short} {model}") }), health, tag: 0 })
}

/// How much of its rated life a disk says is used, in percent. An NVMe disk has a figure for just that. A SATA one has it
/// among its attributes, where each maker has its own, and some give the same name another meaning. So only those are
/// taken of which it is certain, by the maker, and for models that smartctl knows. Their value counts down from 100: 202
/// of Crucial and Micron, whose raw figure says the same from the other side, 177 of Samsung, and 233 of Intel, which
/// writes that it "declines linearly from 100 to 1" up to the rated number of erase cycles. Not 231 and 169, where the
/// value of Kingston's and Transcend's disks does not go with their life.
fn used_in(out: &[u8]) -> Option<u8> {
    let v: Value = serde_json::from_slice(out).ok()?;
    if let Some(used) = v["nvme_smart_health_information_log"]["percentage_used"].as_u64() {
        return Some(used.min(255) as u8);
    }
    if v["in_smartctl_database"].as_bool() != Some(true) {
        return None;
    }
    let model = v["model_name"].as_str().unwrap_or("").to_uppercase();
    let by = |makers: &[&str]| makers.iter().any(|m| model.starts_with(m));
    let sure = |a: &&Value| match (a["id"].as_u64(), a["name"].as_str().unwrap_or("")) {
        (Some(202), "Percent_Lifetime_Remain") => by(&["CT", "CRUCIAL", "MICRON", "MTFD"]) && a["value"].as_u64().zip(a["raw"]["value"].as_u64()).is_some_and(|(left, used)| left + used == 100),
        (Some(177), "Wear_Leveling_Count") => by(&["SAMSUNG"]),
        (Some(233), "Media_Wearout_Indicator") => by(&["INTEL"]),
        _ => false,
    };
    let left = v["ata_smart_attributes"]["table"].as_array()?.iter().find(sure)?["value"].as_u64()?;
    (1..=100).contains(&left).then(|| 100 - left as u8)
}

/// Docker's socket, or Podman's, which answers the same question.
pub const SOCKETS: [&str; 2] = ["/run/docker.sock", "/run/podman/podman.sock"];

/// The answer to one question over a socket, or None if it is not there or refuses.
fn ask_socket(socket: &str, path: &str) -> Option<Vec<u8>> {
    let mut stream = UnixStream::connect(socket).ok()?;
    stream.set_read_timeout(Some(Duration::from_secs(10))).ok()?;
    stream.set_write_timeout(Some(Duration::from_secs(10))).ok()?;
    // HTTP/1.0, so that the answer comes whole and the connection then closes. Nothing but GET is ever sent.
    stream.write_all(format!("GET {path} HTTP/1.0\r\nHost: docker\r\n\r\n").as_bytes()).ok()?;
    let mut all = Vec::new();
    stream.take(8 * 1024 * 1024).read_to_end(&mut all).ok()?;
    let at = all.windows(4).position(|w| w == b"\r\n\r\n")?;
    let first = String::from_utf8_lossy(&all[..at]).lines().next().unwrap_or_default().to_string();
    (first.split(' ').nth(1) == Some("200")).then(|| all.split_off(at + 4))
}

/// Whether a question over Docker's socket would start Docker. After somebody stopped it, systemd keeps the socket
/// (docker.socket) and starts Docker again for whoever asks. Only a computer with that unit is meant, and only where the
/// processes of others can be seen: elsewhere, as with Podman under Docker's name, the socket is asked as ever.
fn would_start_docker(root: &Path) -> bool {
    let has_unit = ["etc/systemd/system", "run/systemd/system", "usr/lib/systemd/system", "lib/systemd/system"].iter().any(|f| root.join(f).join("docker.socket").exists());
    let name = |id: &str| std::fs::read_to_string(root.join("proc").join(id).join("comm")).ok();
    if !has_unit || name("1").is_none() {
        return false;
    }
    let all = std::fs::read_dir(root.join("proc")).into_iter().flatten().flatten();
    !all.filter_map(|e| name(e.file_name().to_str().filter(|n| n.bytes().all(|b| b.is_ascii_digit()))?)).any(|n| n.trim() == "dockerd")
}

/// None when neither Docker nor Podman answers, or Docker is stopped.
fn ask_containers() -> Option<Vec<Container>> {
    SOCKETS.iter().filter(|s| **s != SOCKETS[0] || !would_start_docker(Path::new("/"))).find_map(|socket| {
        let body = ask_socket(socket, "/containers/json?all=1")?;
        // One that was cut or is something else is no answer, and not one without trouble.
        serde_json::from_slice::<Vec<Value>>(&body).ok()?;
        let more = |id: &str| serde_json::from_slice(&ask_socket(socket, &format!("/containers/{id}/json"))?).ok();
        Some(containers_in(&body, &more))
    })
}

/// The containers that are not simply running, trouble first. One that ended with 0, or by a signal that stops one on
/// purpose (130 and 143), counts as stopped, and so does one that ended weeks ago. 137 is either a stop that took too
/// long or the system taking its memory back, and only the container's own page (`more`) says which. One that ended
/// with an error though it is to be started again whenever it ends was stopped by hand: else it would be running. But
/// one that Docker could not start at all, as when its port was taken, is left as it is, with the codes 125 to 128 or
/// the reason on its page.
fn containers_in(body: &[u8], more: &dyn Fn(&str) -> Option<Value>) -> Vec<Container> {
    let Ok(Value::Array(all)) = serde_json::from_slice::<Value>(body) else { return Vec::new() };
    let mut found: Vec<Container> = all
        .iter()
        .filter_map(|c| {
            let name = tidy(c["Names"][0].as_str()?.trim_start_matches('/'));
            let status = c["Status"].as_str().unwrap_or("");
            let page = || more(c["Id"].as_str().filter(|id| id.len() <= 64 && id.chars().all(|c| c.is_ascii_hexdigit()))?);
            let standing = match c["State"].as_str()? {
                "running" if status.contains("(unhealthy)") => Standing::Unhealthy,
                // One whose first start failed, for example because its port was taken, stays as it was made.
                "created" => {
                    let start = page().map(|p| p["State"].clone())?;
                    if start["Error"].as_str().unwrap_or("").is_empty() && start["ExitCode"].as_i64().unwrap_or(0) == 0 {
                        return None;
                    }
                    Standing::Failed
                }
                "running" | "paused" | "removing" => return None,
                "restarting" => Standing::Restarting,
                "exited" | "stopped" => {
                    let code = status.split_once('(').and_then(|(_, r)| r.split(')').next()?.parse::<i32>().ok());
                    let code = code.or_else(|| c["ExitCode"].as_i64().map(|c| c as i32));
                    let long_ago = ["weeks ago", "months ago", "years ago"].iter().any(|w| status.ends_with(w));
                    let failed = match code {
                        _ if long_ago => false,
                        None | Some(0 | 130 | 143) => false,
                        Some(137) => page().is_some_and(|p| p["State"]["OOMKilled"].as_bool() == Some(true)),
                        Some(125..=128) => true,
                        Some(_) => !page().is_some_and(|p| {
                            let kept_up = matches!(p["HostConfig"]["RestartPolicy"]["Name"].as_str(), Some("always" | "unless-stopped"));
                            kept_up && p["State"]["Error"].as_str().unwrap_or("").is_empty()
                        }),
                    };
                    if failed { Standing::Failed } else { Standing::Stopped }
                }
                _ => Standing::Failed,
            };
            (!name.is_empty()).then_some(Container { name, standing })
        })
        .collect();
    found.sort_by(|a, b| (!a.standing.trouble(), &a.name).cmp(&(!b.standing.trouble(), &b.name)));
    found.truncate(crate::more::MOST);
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_helpers_parts_are_read_as_people_write_them() {
        let read = |t: &str| Parts::read(t.split(' '));
        let both = Parts { disks: true, containers: true, power: false };
        assert_eq!(read("disks,containers"), Some(both));
        assert_eq!(read("containers disks"), Some(both));
        assert_eq!(read("disks"), Some(Parts { disks: true, ..Default::default() }));
        assert_eq!(read("none"), Some(Parts::default()));
        assert_eq!(read("power,disks"), Some(Parts { disks: true, containers: false, power: true }));
        assert_eq!((read(""), read("disk"), read("disks,all")), (None, None, None));
    }

    /// The helper has no network and can write nothing but its own folder; a helper for containers alone has none of
    /// root's rights over the disks.
    #[test]
    fn the_helper_is_held_to_its_tasks() {
        let both = unit_text(Parts { disks: true, containers: true, power: true });
        assert!(both.contains("--helper-run disks containers power\n") && both.contains("PrivateNetwork=yes") && both.contains("ProtectSystem=strict"));
        assert!(!both.contains("ReadWritePaths") && !both.contains("ProtectClock"), "the disks stay open to it");
        let only = unit_text(Parts { containers: true, ..Default::default() });
        assert!(only.contains("CapabilityBoundingSet=\n") && only.contains("PrivateDevices=yes") && !only.contains("CAP_SYS"));
    }

    #[test]
    fn a_disks_answer_is_read() {
        // As a plain scan writes it: a SATA disk is called scsi.
        let scan = br#"{"devices":[{"name":"/dev/sda","type":"scsi"},{"name":"/dev/nvme0","type":"nvme"},{"name":"--bad","type":"x"}]}"#;
        assert_eq!(devices_in(scan), [("/dev/sda".into(), None), ("/dev/nvme0".into(), Some("nvme".into()))]);
        let say = |text: &str| disk_in(text.as_bytes(), "/dev/sda").map(|d| (d.name, d.health));
        assert_eq!(say(r#"{"model_name":"WDC WD40EFRX","smart_status":{"passed":true},"ata_smart_attributes":{"table":[{"id":197,"raw":{"value":0}}]}}"#), Some(("sda WDC WD40EFRX".into(), Health::Good)));
        assert_eq!(say(r#"{"smart_status":{"passed":true},"ata_smart_attributes":{"table":[{"id":5,"raw":{"value":8}},{"id":197,"raw":{"value":3}}]}}"#), Some(("sda".into(), Health::Warning)));
        assert_eq!(say(r#"{"smart_status":{"passed":false}}"#).unwrap().1, Health::Bad);
        assert_eq!(say(r#"{"smart_status":{"passed":true},"nvme_smart_health_information_log":{"critical_warning":4}}"#).unwrap().1, Health::Warning);
        // Asleep, or not a disk that keeps such figures: no verdict.
        assert_eq!(say(r#"{"smartctl":{"exit_status":2,"messages":[{"string":"Device is in STANDBY mode, exit(2)"}]}}"#), None);
        assert_eq!(say("not json"), None);
        assert_eq!(say(r#"{"smart_status":{"passed":true},"ata_smart_attributes":{"table":[{"id":197,"name":"Bogus_Current_Pend_Sect","raw":{"value":1}}]}}"#).unwrap().1, Health::Good);
    }

    /// A disk that sleeps keeps its last answer; one that is awake and says nothing is a warning
    /// the second time; and disks that never say anything are not taken for healthy.
    #[test]
    fn a_disk_that_falls_silent_is_noticed() {
        let good = br#"{"smart_status":{"passed":true}}"#;
        let asleep = br#"{"smartctl":{"exit_status":2,"messages":[{"string":"Device is in STANDBY mode, exit(2)"}]}}"#;
        let broken = br#"{"smartctl":{"exit_status":2,"messages":[{"string":"Smartctl open device: /dev/sda failed: Input/output error"}]}}"#;
        let mut disks = Disks::default();
        let mut then = |out: &[u8]| {
            disks.take(vec![("/dev/sda".into(), "/dev/sda".into(), answer_in(out, "/dev/sda"), true)]);
            (disks.found().first().map(|d| d.health), !disks.blind().is_empty())
        };
        assert_eq!(then(broken), (None, true));
        assert_eq!(then(asleep), (None, true), "it was awake before and said nothing");
        assert_eq!(then(good), (Some(Health::Good), false));
        assert_eq!([then(asleep), then(asleep), then(asleep)], [(Some(Health::Good), false); 3]);
        assert_eq!(then(broken).0, Some(Health::Good));
        assert_eq!(then(b"").0, Some(Health::Warning));
        assert_eq!(then(good).0, Some(Health::Good));
        assert_eq!(Disks::default().blind(), ["disks"]);
    }

    /// The disks that never say anything are named beside one that does; a built-in disk that the
    /// system lets go of is a warning, and one on USB is not; and disks behind one RAID card are told apart.
    #[test]
    fn missing_and_silent_disks_are_noticed() {
        let good = |name: &str| Answer::Verdict(Disk { name: name.into(), health: Health::Good, tag: 0 });
        let of = |key: &str, answer: &Answer, built_in| (key.to_string(), key.split(' ').next().unwrap().to_string(), answer.clone(), built_in);
        let mut disks = Disks { left_out: vec!["sdz".into()], ..Default::default() };
        let health = |d: &Disks| d.found().into_iter().map(|d| (d.name, d.health)).collect::<Vec<_>>();
        disks.take(vec![of("/dev/nvme0 nvme", &good("nvme0"), true), of("/dev/sda ", &Answer::Nothing, true), of("/dev/sdb ", &good("sdb"), true), of("/dev/sdc ", &good("sdc"), false)]);
        assert_eq!(disks.blind(), ["disk sda", "disk sdz"]);
        for _ in 0..5 {
            disks.take(vec![of("/dev/nvme0 nvme", &good("nvme0"), true), of("/dev/sda ", &Answer::Nothing, true)]);
        }
        assert_eq!(health(&disks), [("sdb".to_string(), Health::Warning), ("nvme0".to_string(), Health::Good)]);
        let mut card = Disks::default();
        card.take(vec![of("/dev/bus/0 megaraid,0", &good("a"), true), of("/dev/bus/0 megaraid,1", &good("b"), true)]);
        for _ in 0..2 {
            card.take(vec![of("/dev/bus/0 megaraid,0", &good("a"), true), of("/dev/bus/0 megaraid,1", &Answer::Nothing, true)]);
        }
        assert_eq!(health(&card), [("b".to_string(), Health::Warning), ("a".to_string(), Health::Good)]);
        // The helper has stopped: said once it should have written, and not in its first minutes.
        let long = Some(Duration::from_secs(3600));
        assert!(silent(long, Some(3600), false) && !silent(long, Some(3600), true) && !silent(None, Some(3600), false));
        assert!(!silent(Some(Duration::from_secs(60)), Some(3600), false) && !silent(long, Some(60), false));
    }

    #[test]
    fn disks_that_the_scan_leaves_out_are_found() {
        let root = std::env::temp_dir().join(format!("hud-left-{}", std::process::id()));
        for (name, removable) in [("sda", "0"), ("sdb", "0"), ("sdc", "1"), ("nvme0n1", "0"), ("nvme10n1", "0"), ("nvme1c1n1", "0"), ("md0", "0"), ("loop0", "0")] {
            std::fs::create_dir_all(root.join(name)).unwrap();
            std::fs::write(root.join(name).join("removable"), format!("{removable}\n")).unwrap();
        }
        std::fs::write(root.join("sda").join("stat"), "  100 0 2000 10 50 0 1000 5 0 10 15\n").unwrap();
        let scan = [("/dev/sda".to_string(), None), ("/dev/nvme0".to_string(), None)];
        let mut found = left_out(&root, &scan);
        found.sort();
        assert_eq!(found, ["nvme10n1", "sdb"]);
        assert!(left_out(&root, &[("/dev/bus/0".to_string(), None)]).is_empty());
        assert_eq!((work_done(&root, "/dev/sda"), work_done(&root, "/dev/bus/0")), (Some(150), None));
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Docker that somebody stopped is not asked, since the question would start it again.
    #[test]
    fn a_stopped_docker_is_left_alone() {
        let root = std::env::temp_dir().join(format!("hud-docker-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let put = |path: &str, text: &str| {
            std::fs::create_dir_all(root.join(path).parent().unwrap()).unwrap();
            std::fs::write(root.join(path), text).unwrap();
        };
        put("proc/77/comm", "bash\n");
        put("proc/version", "Linux\n");
        assert!(!would_start_docker(&root), "no socket of systemd's");
        put("usr/lib/systemd/system/docker.socket", "[Socket]\n");
        assert!(!would_start_docker(&root), "the processes of others are hidden here");
        put("proc/1/comm", "systemd\n");
        assert!(would_start_docker(&root));
        put("proc/812/comm", "dockerd\n");
        assert!(!would_start_docker(&root));
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn how_a_container_ended_is_told_apart() {
        let body = br#"[{"Id":"aa","Names":["/killed"],"State":"exited","Status":"Exited (137) 2 hours ago"},
            {"Id":"bb","Names":["/stopped"],"State":"exited","Status":"Exited (137) 2 hours ago"},
            {"Id":"cc","Names":["/by-hand"],"State":"exited","Status":"Exited (1) 2 hours ago"},
            {"Id":"dd","Names":["/once"],"State":"exited","Status":"Exited (1) 2 hours ago"},
            {"Id":"dd","Names":["/long-ago"],"State":"exited","Status":"Exited (1) 3 months ago"},
            {"Id":"../x","Names":["/odd"],"State":"exited","Status":"Exited (1) 2 hours ago"},
            {"Id":"cc","Names":["/port-taken"],"State":"exited","Status":"Exited (128) 2 hours ago"},
            {"Id":"ee","Names":["/no-address"],"State":"exited","Status":"Exited (255) 2 hours ago"},
            {"Id":"dd","Names":["/ctrl-c"],"State":"exited","Status":"Exited (130) 2 hours ago"},
            {"Id":"ff","Names":["/never-started"],"State":"created","Status":"Created"},
            {"Id":"ee","Names":["/first-start-failed"],"State":"created","Status":"Created"},
            {"Names":["/not-told"],"State":"created","Status":"Created"}]"#;
        let more = |id: &str| -> Option<Value> {
            assert!(["aa", "bb", "cc", "dd", "ee", "ff"].contains(&id), "{id}");
            Some(json!({"State": {"OOMKilled": id == "aa", "Error": if id == "ee" { "cannot assign requested address" } else { "" }}, "HostConfig": {"RestartPolicy": {"Name": if ["cc", "ee"].contains(&id) { "unless-stopped" } else { "no" }}}}))
        };
        let failed: Vec<String> = containers_in(body, &more).into_iter().filter(|c| c.standing == Standing::Failed).map(|c| c.name).collect();
        assert_eq!(failed, ["first-start-failed", "killed", "no-address", "odd", "once", "port-taken"]);
    }

    #[test]
    fn containers_that_are_not_running_are_listed_trouble_first() {
        let body = br#"[{"Names":["/jellyfin"],"State":"running","Status":"Up 3 days"},
            {"Names":["/old"],"State":"exited","Status":"Exited (0) 2 weeks ago"},
            {"Names":["/stopped-by-hand"],"State":"exited","Status":"Exited (137) 2 hours ago"},
            {"Names":["/web"],"State":"restarting","Status":"Restarting (1) 4 seconds ago"},
            {"Names":["/db"],"State":"exited","Status":"Exited (1) 5 minutes ago"},
            {"Names":["/cache"],"State":"running","Status":"Up 2 hours (unhealthy)"},
            {"Names":[],"State":"dead"}]"#;
        let found: Vec<(String, Standing)> = containers_in(body, &|_| None).into_iter().map(|c| (c.name, c.standing)).collect();
        assert_eq!(found, [
            ("cache".into(), Standing::Unhealthy),
            ("db".into(), Standing::Failed),
            ("web".into(), Standing::Restarting),
            ("old".into(), Standing::Stopped),
            ("stopped-by-hand".into(), Standing::Stopped),
        ]);
        assert!(containers_in(b"{}", &|_| None).is_empty());
    }

    /// The wear is taken only where its meaning is sure, and stays while the disk sleeps.
    #[test]
    fn a_disks_wear_is_read_where_it_is_certain() {
        let sata = |known: bool, model: &str, id: u32, name: &str, value: u32| {
            let raw = 100u32.saturating_sub(value);
            used_in(json!({"in_smartctl_database": known, "model_name": model, "smart_status": {"passed": true}, "ata_smart_attributes": {"table": [{"id": 5, "name": "Reallocated_Sector_Ct", "value": 90}, {"id": id, "name": name, "value": value, "raw": {"value": raw}}]}}).to_string().as_bytes())
        };
        assert_eq!(used_in(br#"{"nvme_smart_health_information_log":{"percentage_used":7}}"#), Some(7));
        assert_eq!(used_in(br#"{"nvme_smart_health_information_log":{"percentage_used":104}}"#), Some(104), "past its rated life, and working");
        assert_eq!(sata(true, "Crucial_CT1050MX300SSD1", 202, "Percent_Lifetime_Remain", 35), Some(65));
        assert_eq!(sata(true, "Another SSD", 202, "Percent_Lifetime_Remain", 97), None);
        assert_eq!(sata(true, "CT1000MX500SSD1", 202, "Percent_Lifetime_Remain", 97), Some(3));
        assert_eq!(sata(true, "INTEL SSDSC2KB48", 233, "Media_Wearout_Indicator", 99), Some(1));
        assert_eq!(sata(true, "Samsung SSD 870 EVO", 177, "Wear_Leveling_Count", 95), Some(5));
        assert_eq!(sata(true, "Another SSD", 177, "Wear_Leveling_Count", 95), None, "who knows what it counts");
        let unknown = [("CT1000MX500SSD1", 202, "Percent_Lifetime_Remain"), ("Samsung SSD 870 EVO", 177, "Wear_Leveling_Count"), ("INTEL SSDSC2KB48", 233, "Media_Wearout_Indicator")];
        assert_eq!(unknown.map(|(model, id, name)| sata(false, model, id, name, 97)), [None; 3], "a model that smartctl does not know, of a maker whose others are taken");
        assert_eq!(unknown.map(|(model, id, name)| sata(true, model, id, name, 97)), [Some(3); 3]);
        assert_eq!(sata(true, "WDC WDS100T2B0A", 230, "Media_Wearout_Indicator", 1), None, "the same name with another meaning");
        assert_eq!([0, 200].map(|v| sata(true, "INTEL SSDSC2KB48", 233, "Media_Wearout_Indicator", v)), [None; 2]);
        assert_eq!(sata(true, "Another SSD", 233, "Media_Wearout_Indicator", 99), None);
        // Published answers of smartctl: the value of these two does not go with their life.
        let published = |model: &str, id: u32, name: &str, value: u32, raw: u32| {
            used_in(json!({"in_smartctl_database": true, "model_name": model, "ata_smart_attributes": {"table": [{"id": id, "name": name, "value": value, "raw": {"value": raw}}]}}).to_string().as_bytes())
        };
        assert_eq!([published("KINGSTON SA400S37240G", 231, "SSD_Life_Left", 1, 99), published("KINGSTON SA400S37120G", 231, "SSD_Life_Left", 22, 78), published("TS64GSSD370S", 169, "Remaining_Lifetime_Perc", 100, 74)], [None; 3]);
        assert_eq!(published("CT500BX500SSD1", 202, "Percent_Lifetime_Remain", 100, 40), None, "its two figures do not agree");
        assert_eq!(used_in(b"{}"), None);
        let f = read_found(r#"{"at":1000,"disks":[{"name":"sda","health":"good"},{"name":"sdb","health":"good"}],"wear":[{"name":"sda","tag":7,"used":12}]}"#, 1000).unwrap();
        assert_eq!((f.disks.len(), f.wear), (2, vec![Wear { name: "sda".into(), tag: 7, used: 12 }]));
    }

    /// Disks behind one RAID card have one device and, being of one model, one name.
    #[test]
    fn each_disk_behind_a_raid_card_keeps_its_own_wear() {
        let mut disks = Disks::default();
        for (n, serial, used) in [(0, "S1", 91), (1, "S2", 4), (2, "S3", 2), (0, "S1", 92)] {
            let out = json!({"in_smartctl_database": true, "model_name": "SAMSUNG MZ7LH960HAJR-00005", "serial_number": serial, "ata_smart_attributes": {"table": [{"id": 177, "name": "Wear_Leveling_Count", "value": 100 - used, "raw": {"value": 0}}]}});
            disks.worn(&format!("/dev/bus/0 megaraid,{n}"), "bus/0 SAMSUNG", out.to_string().as_bytes());
        }
        let mut used: Vec<u8> = disks.wear.iter().map(|w| w.1.used).collect();
        used.sort_unstable();
        let tags: std::collections::HashSet<u16> = disks.wear.iter().map(|w| w.1.tag).collect();
        assert_eq!((used, tags.len(), tags.contains(&0)), (vec![2, 4, 92], 3, false));
    }

    #[test]
    fn findings_read_back_until_they_are_old() {
        let text = r#"{"at":1000,"disks":[{"name":"sda","health":"warning"},{"name":"x","health":"?"}],"containers":[{"name":"web","state":"failed"}]}"#;
        let f = read_found(text, 1000 + STALE).unwrap();
        assert_eq!((f.disks.len(), f.containers.len()), (1, 1));
        assert_eq!(read_found(text, 1001 + STALE), None);
        assert_eq!(read_found("{}", 0), None);
        // What the processor drew is of a minute, so it is old much sooner.
        let text = r#"{"at":1000,"disks":[],"containers":[],"power":31.5}"#;
        assert_eq!((power_in(text, 1000 + POWER_STALE), power_in(text, 1001 + POWER_STALE)), ((Some(31.5), 0), (None, 0)));
        let text = r#"{"at":1000,"power":null,"asleep":3}"#;
        assert_eq!((power_in(text, 1000), power_in(text, 1001 + POWER_STALE), power_in("", 0)), ((None, 3), (None, 0), (None, 0)));
    }

    /// Only a disk with a motor counts as asleep, and only until something reads or writes it.
    #[test]
    fn the_disks_that_sleep_are_counted_until_they_are_used() {
        let blocks = std::env::temp_dir().join(format!("hud-asleep-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&blocks);
        let write = |disk: &str, file: &str, text: &str| {
            let path = blocks.join(disk).join(file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        };
        let work = |disk: &str, n: u32| write(disk, "stat", &format!("{n} 0 0 0 5 0 0 0 0 0 0"));
        let mut disks = Disks::default();
        for (disk, spins) in [("sda", "1"), ("sdb", "1"), ("sdc", "0"), ("sdd", "1")] {
            write(disk, "queue/rotational", spins);
            write(disk, "size", "7814037168");
            work(disk, 10);
            disks.moved.push((format!("/dev/{disk}"), 15));
        }
        let of = |disk: &str, answer: Answer| (format!("/dev/{disk} "), format!("/dev/{disk}"), answer, true);
        disks.take(vec![of("sda", Answer::Asleep), of("sdb", Answer::Asleep), of("sdc", Answer::Asleep), of("sdd", Answer::Nothing)]);
        assert_eq!(disks.at_rest(&blocks), 2, "the third has no motor, the fourth is awake");
        work("sdb", 11);
        assert_eq!(disks.at_rest(&blocks), 1);
        disks.take(vec![of("sda", Answer::Nothing)]);
        assert_eq!(disks.at_rest(&blocks), 0);
        std::fs::remove_dir_all(blocks).unwrap();
    }

    /// smartctl's own answers to a scan (7.5): with a disk, with none at all, and one that failed.
    #[test]
    fn a_scan_that_found_nothing_is_not_one_that_failed() {
        let none = br#"{"json_format_version":[1,0],"smartctl":{"version":[7,5],"argv":["smartctl","--scan","-j"],"exit_status":0}}"#;
        let one = br#"{"smartctl":{"exit_status":0},"devices":[{"name":"/dev/nvme0","info_name":"/dev/nvme0","type":"nvme","protocol":"NVMe"}]}"#;
        assert_eq!(scan_in(0, none), Some(Vec::new()));
        assert_eq!(scan_in(0, one).map(|s| s.len()), Some(1));
        let failed = br#"{"smartctl":{"exit_status":1,"messages":[{"string":"no rights","severity":"error"}]}}"#;
        assert_eq!([scan_in(1, failed), scan_in(1, none), scan_in(0, b""), scan_in(0, b"{}")], [None, None, None, None]);
    }

    /// A computer that starts from a card has one disk, and that one goes.
    #[test]
    fn the_only_disk_that_goes_is_told() {
        let one = |device: &str, built_in: bool| {
            let good = Answer::Verdict(Disk { name: format!("{device} X"), health: Health::Good, tag: 0 });
            vec![(format!("/dev/{device} "), format!("/dev/{device}"), good, built_in)]
        };
        let state = |d: &Disks| (d.found().iter().map(|d| d.health).collect::<Vec<_>>(), d.blind());
        let mut disks = Disks::default();
        disks.take(one("nvme0", true));
        assert_eq!(state(&disks), (vec![Health::Good], vec![]));
        // A scan that failed says nothing of it.
        disks.not_scanned();
        assert_eq!(state(&disks), (vec![], vec!["disks".to_string()]));
        for _ in 0..3 {
            disks.take(vec![]);
            assert_eq!(state(&disks), (vec![Health::Warning], vec![]), "gone");
        }
        disks.take(one("nvme0", true));
        assert_eq!(state(&disks), (vec![Health::Good], vec![]), "it is back");
        // One on USB may have been unplugged, and where there never was one there is nothing to miss.
        let mut stick = Disks::default();
        stick.take(one("sda", false));
        stick.take(vec![]);
        let mut never = Disks::default();
        never.take(vec![]);
        assert_eq!([state(&stick), state(&never)], [(); 2].map(|_| (vec![], vec!["disks".to_string()])));
    }
}
