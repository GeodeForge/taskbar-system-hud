//! What a person who looks after computers asks next: how long it has been running, how hard its disks are working,
//! whether updates or a restart are waiting, which containers are not running, the hardware address that wakes it, and
//! what the person asked to have watched (watched.rs).
//! Shared at /now with the other figures. Of all this only the watts are in the log's rows; the diary beside them (diary.rs)
//! keeps what changes.

// Some of this is only shown on Windows, and some only found on Linux.
#![allow(dead_code)]

use crate::aside::{Aside, MOMENT};
use std::sync::Mutex;
use std::time::Duration;

/// How a container stands that is not simply running. One that a person stopped, or that ended as it should, is only
/// listed; the others are trouble.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Standing {
    Stopped,
    Failed,
    Restarting,
    Unhealthy,
}

impl Standing {
    pub fn word(self) -> &'static str {
        match self {
            Standing::Stopped => "stopped",
            Standing::Failed => "failed",
            Standing::Restarting => "restarting",
            Standing::Unhealthy => "unhealthy",
        }
    }

    pub fn from_word(word: &str) -> Option<Standing> {
        [Standing::Stopped, Standing::Failed, Standing::Restarting, Standing::Unhealthy].into_iter().find(|s| s.word() == word)
    }

    pub fn trouble(self) -> bool {
        self != Standing::Stopped
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Container {
    pub name: String,
    pub standing: Standing,
}

/// A laptop's battery, or all of them together, or the uninterruptible power supply (UPS) of another computer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Battery {
    /// How full it is, in percent; `UNKNOWN` for a UPS that does not say.
    pub charge: u8,
    /// The computer runs on mains power.
    pub plugged: bool,
    /// How much it holds when full, in percent of what it held when new; none where the battery does not say.
    pub health: Option<u8>,
    /// A UPS: on the battery means that the power is out.
    pub ups: bool,
    /// The charge goes down: always so without mains power, and also beside a charger that gives less than is used.
    pub draining: bool,
}

impl Battery {
    pub const UNKNOWN: u8 = u8::MAX;

    /// How full it is, if it says so.
    pub fn percent(&self) -> Option<u8> {
        Some(self.charge).filter(|c| *c <= 100)
    }

    /// The same as it stands before the sign for percent.
    pub fn written(&self) -> String {
        self.percent().map_or("?".into(), |c| c.to_string())
    }

    /// From what is left, what it holds when full and what it held when new, all in one unit. A battery that gives
    /// senseless figures gives none.
    pub fn from_figures(left: f64, full: f64, new: Option<f64>, plugged: bool) -> Option<Battery> {
        let percent = |part: f64, whole: f64| (whole > 0.0 && part >= 0.0).then(|| (part / whole * 100.0).round().min(100.0) as u8);
        // A new battery can hold a little more than its maker says, and some makers say nonsense.
        let health = new.filter(|n| *n > 0.0 && full > 0.0 && (0.01..1.6).contains(&(full / n))).and_then(|n| percent(full, n));
        Some(Battery { charge: percent(left, full)?, plugged, health, ups: false, draining: !plugged })
    }

    /// No fuller than `low` percent, and going down, plugged in or not.
    pub fn is_low(&self, low: u32) -> bool {
        (self.draining || !self.plugged) && low > 0 && self.percent().is_some_and(|c| c as u32 <= low)
    }
}

/// A UPS by what Windows says of the power: 1 for mains and 0 for none, whether there is a battery, and its percent, each
/// with 255 for unknown.
#[cfg(windows)]
fn ups_from(mains: u8, battery: u8, percent: u8) -> Option<Battery> {
    const NO_BATTERY: u8 = 128;
    (mains <= 1 && battery & NO_BATTERY == 0 && (percent <= 100 || percent == Battery::UNKNOWN)).then_some(Battery { charge: percent, plugged: mains == 1, health: None, ups: true, draining: mains != 1 })
}

/// Whether a laptop has mains power, by what Windows says of the plug as in `ups_from`. Its battery is used beside a
/// charger that gives less than the laptop takes, so that it discharges counts only where Windows does not know.
#[cfg(windows)]
fn has_mains(mains: Option<u8>, discharging: bool) -> bool {
    match mains {
        Some(0) => false,
        Some(1) => true,
        _ => !discharging,
    }
}

/// How often the battery is read, in seconds. A notice waits for more than one reading (alert.rs, UNPLUGGED_FOR).
const BATTERY_EVERY: u32 = 5;

/// How much of its rated life a disk says is used, in percent. Its tag tells it from another of its name (drives.rs), 0
/// where it has none.
#[derive(Clone, Debug, PartialEq)]
pub struct Wear {
    pub name: String,
    pub tag: u16,
    pub used: u8,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct More {
    /// Seconds since the computer started.
    pub uptime: Option<u64>,
    /// Bytes a second, read and written, on all disks together.
    pub disk: Option<(f64, f64)>,
    /// How many updates are waiting to be installed; none where it cannot be told.
    pub updates: Option<u32>,
    /// A restart is waiting to finish an update.
    pub restart: bool,
    /// The containers that are not simply running, if the person has asked for them.
    pub containers: Vec<Container>,
    /// The hardware address of the network adapter in use, which a wake signal names, if the person shares it.
    pub mac: Option<[u8; 6]>,
    /// What the Linux helper was added for and cannot see: "disks", "containers". Said on the page, so that silence is
    /// not taken for health.
    pub blind: Vec<String>,
    /// The same of a listed computer, for the diary alone: "helper", "containers", "disks". The page of that computer shows it.
    pub unseen: Vec<String>,
    /// None for a computer without a battery, and for one with a version that does not tell.
    pub battery: Option<Battery>,
    /// What the computer draws (see power.rs), from 1.2.0 on. None where too little of it is measured.
    pub power: Option<crate::power::Draw>,
    /// The services and programs, and what is looked for on the network, that the person asked for. Empty also for a
    /// computer with a version that does not tell.
    pub watched: Vec<crate::watched::Watched>,
    pub reach: Vec<crate::watched::Reach>,
    /// None where it was not asked for, and for a version that does not tell.
    pub protection: Option<crate::watched::Protection>,
    /// How much of its rated life each disk says is used, in percent: more than 100 once that is over, which is no
    /// failure. Read by the Linux helper from the disks that say it for certain.
    pub wear: Vec<Wear>,
    /// The person switched the temperatures off there, so that none is missing.
    pub heat_off: bool,
    /// A device there has not answered for a while, so that its readings are missing (aside.rs).
    pub stuck: bool,
}

/// Among what a computer cannot see (`blind`): nobody is signed in there, so that only its service answers (early.rs), with
/// fewer readings. The word is a promise for every 1.x version, as the names at /now are.
pub const NOT_SIGNED_IN: &str = "sign-in";
/// Among the same: `More::stuck`.
pub const STUCK: &str = "stuck";

impl More {
    /// Whether only that computer's service answers, since nobody is signed in there.
    pub fn early(&self) -> bool {
        self.blind.iter().any(|b| b == NOT_SIGNED_IN)
    }

    /// The service knows how full a battery is and whether the plug is in, and not that it goes down beside a charger that
    /// gives too little. So of one that is plugged in and holds no more than `low` percent it is not known whether it is low.
    pub fn may_be_low(&self, low: u32) -> bool {
        self.early() && self.battery.is_some_and(|b| b.plugged && b.percent().is_some_and(|c| c as u32 <= low) && !b.is_low(low))
    }

    pub fn troubled(&self) -> impl Iterator<Item = &Container> {
        self.containers.iter().filter(|c| c.standing.trouble())
    }
}

/// The setting that lets the computers that read these meters see this one's hardware address, which is off at first:
/// the address tells one computer from every other, so it is not given away with the rest.
pub const SHARE_WAKE: crate::Name = name!("ShareWake");

pub fn wake_shared() -> bool {
    crate::read_number(crate::OWN_KEY, SHARE_WAKE) == Some(1)
}

#[cfg(windows)]
pub fn share_wake(on: bool) -> bool {
    crate::save_number(SHARE_WAKE, on as u32)
}

/// The most containers kept, read or shared.
pub const MOST: usize = 64;

pub fn write_mac(mac: &[u8; 6]) -> String {
    mac.map(|b| format!("{b:02x}")).join(":")
}

/// A hardware address written as aa:bb:cc:dd:ee:ff or with hyphens. One that names no single adapter is refused: all
/// zeros, or one for a group, such as all ones.
pub fn read_mac(text: &str) -> Option<[u8; 6]> {
    let mut mac = [0u8; 6];
    let mut parts = text.trim().split([':', '-']);
    for b in &mut mac {
        let part = parts.next().filter(|p| p.len() == 2 && p.bytes().all(|c| c.is_ascii_hexdigit()))?;
        *b = u8::from_str_radix(part, 16).ok()?;
    }
    (parts.next().is_none() && mac != [0; 6] && mac[0] & 1 == 0).then_some(mac)
}

/// The figures as /now gives them, after the others. Whether the battery is low is by this computer's own limit, `low`.
pub fn json(m: &More, low: u32) -> String {
    let number = |v: Option<f64>| v.filter(|v| v.is_finite()).map_or("null".into(), |v| format!("{v:.0}"));
    let containers: Vec<String> = m
        .containers
        .iter()
        .take(MOST)
        .map(|c| format!(r#"{{"name":"{}","state":"{}"}}"#, crate::drives::tidy(&c.name).replace('\\', "\\\\"), c.standing.word()))
        .collect();
    let tag = |w: &Wear| if w.tag == 0 { String::new() } else { format!(r#","tag":{}"#, w.tag) };
    let wear: Vec<String> = m.wear.iter().take(MOST).map(|w| format!(r#"{{"name":"{}"{},"used":{}}}"#, crate::drives::tidy(&w.name).replace('\\', "\\\\"), tag(w), w.used)).collect();
    let wear = if wear.is_empty() { String::new() } else { format!(r#","wear":[{}]"#, wear.join(",")) };
    let heat = if m.heat_off { r#","heatOff":true"# } else { "" };
    format!(
        r#""uptime":{},"diskRead":{},"diskWrite":{},"updates":{},"restart":{},"containers":[{}],"mac":{},"blind":[{}],"battery":{},{},{}{wear}{heat}"#,
        m.uptime.map_or("null".into(), |v| v.to_string()),
        number(m.disk.map(|d| d.0)),
        number(m.disk.map(|d| d.1)),
        m.updates.map_or("null".into(), |v| v.to_string()),
        m.restart,
        containers.join(","),
        m.mac.map_or("null".into(), |m| format!("\"{}\"", write_mac(&m))),
        m.blind.iter().map(String::as_str).chain(m.stuck.then_some(STUCK)).map(|b| format!("\"{}\"", crate::drives::tidy(b))).collect::<Vec<_>>().join(","),
        m.battery.map_or("null".into(), |b| {
            let health = b.health.map_or("null".to_string(), |h| h.to_string());
            format!(r#"{{"charge":{},"plugged":{},"health":{health},"low":{},"ups":{},"draining":{}}}"#, b.percent().map_or("null".into(), |c| c.to_string()), b.plugged, b.is_low(low), b.ups, b.draining)
        }),
        crate::power::Draw::json(m.power),
        crate::watched::json(m),
    )
}

static LATEST: Mutex<Option<More>> = Mutex::new(None);

pub fn latest() -> More {
    LATEST.lock().unwrap().clone().unwrap_or_default()
}

/// Puts in what another thread has read.
pub fn change(put: impl FnOnce(&mut More)) {
    put(LATEST.lock().unwrap().get_or_insert_default());
}

/// Reads the quick figures once a second and the updates on a thread of their own, since asking can take a minute.
pub fn start() {
    crate::watched::start();
    std::thread::spawn(|| {
        let mut speeds = Aside::each_second(|| {
            let mut disks = Disks::open();
            move |()| disks.as_mut().and_then(|d| d.read())
        });
        let mut charge = Aside::start(MOMENT, Duration::from_secs(15), || |()| battery());
        let mut card = Aside::start(MOMENT, Duration::from_secs(90), || |()| mac());
        for round in 0u32.. {
            let (uptime, disk) = (uptime(), speeds.ask(()).flatten());
            let slow = (round % 30 == 0).then(|| (containers(), card.ask(()).flatten().filter(|_| wake_shared()), blind(), wear()));
            let power = (round % BATTERY_EVERY == 0).then(|| charge.ask(()).flatten());
            {
                let mut latest = LATEST.lock().unwrap();
                let m = latest.get_or_insert_default();
                m.uptime = uptime;
                m.disk = disk;
                if let Some(power) = power {
                    m.battery = power;
                }
                if let Some((containers, mac, blind, wear)) = slow {
                    m.wear = wear;
                    m.blind = blind;
                    m.containers = containers;
                    m.mac = mac;
                }
            }
            std::thread::sleep(Duration::from_secs(1));
        }
    });
    std::thread::spawn(|| {
        // Not while the computer is still starting.
        std::thread::sleep(Duration::from_secs(60));
        // One that takes longer is looked for at the next turn, an hour and some minutes on, and has to count then.
        let mut asked = Aside::start(Duration::from_secs(300), Duration::from_secs(7200), || |()| updates_waiting());
        for round in 0u32.. {
            // A restart can become due at any time; the count of updates is asked for every hour, and again soon after
            // the restart mark changes.
            let restart = restart_waits();
            let changed = LATEST.lock().unwrap().get_or_insert_default().restart != restart;
            let updates = (round % 6 == 0 || changed).then(|| asked.ask(()).flatten());
            {
                let mut latest = LATEST.lock().unwrap();
                let m = latest.get_or_insert_default();
                m.restart = restart;
                if let Some(updates) = updates {
                    m.updates = updates;
                }
            }
            std::thread::sleep(Duration::from_secs(600));
        }
    });
}

#[cfg(windows)]
pub use self::windows_side::*;

#[cfg(windows)]
mod windows_side {
    use super::Container;
    use windows::core::{w, BSTR, PCWSTR};
    use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_MULTITHREADED};
    use windows::Win32::System::Performance::*;
    use windows::Win32::System::Registry::{RegCloseKey, RegOpenKeyExW, HKEY, HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_64KEY};
    use windows::Win32::System::SystemInformation::GetTickCount64;
    use windows::Win32::System::UpdateAgent::{IUpdateSession, UpdateSession};

    /// Since the last full start. Windows' fast startup makes a shut-down computer carry on counting, as Task Manager's
    /// own "Up time" does.
    pub fn uptime() -> Option<u64> {
        Some(unsafe { GetTickCount64() } / 1000)
    }

    pub struct Disks {
        query: PDH_HQUERY,
        read: PDH_HCOUNTER,
        write: PDH_HCOUNTER,
    }

    impl Disks {
        pub fn open() -> Option<Disks> {
            unsafe {
                let mut query = PDH_HQUERY::default();
                if PdhOpenQueryW(PCWSTR::null(), 0, &mut query) != 0 {
                    return None;
                }
                let mut d = Disks { query, read: PDH_HCOUNTER::default(), write: PDH_HCOUNTER::default() };
                let made = PdhAddEnglishCounterW(query, w!("\\PhysicalDisk(_Total)\\Disk Read Bytes/sec"), 0, &mut d.read) == 0
                    && PdhAddEnglishCounterW(query, w!("\\PhysicalDisk(_Total)\\Disk Write Bytes/sec"), 0, &mut d.write) == 0
                    && PdhCollectQueryData(query) == 0;
                made.then_some(d)
            }
        }

        pub fn read(&mut self) -> Option<(f64, f64)> {
            unsafe {
                if PdhCollectQueryData(self.query) != 0 {
                    return None;
                }
                let value = |counter| {
                    let mut v = PDH_FMT_COUNTERVALUE::default();
                    (PdhGetFormattedCounterValue(counter, PDH_FMT_DOUBLE, None, &mut v) == 0 && v.CStatus <= 1)
                        .then(|| v.Anonymous.doubleValue)
                        .filter(|v| v.is_finite() && *v >= 0.0)
                };
                Some((value(self.read)?, value(self.write)?))
            }
        }
    }

    impl Drop for Disks {
        fn drop(&mut self) {
            unsafe {
                PdhCloseQuery(self.query);
            }
        }
    }

    /// All batteries together, as Windows adds them up. In a desktop or a server that is a UPS on USB, of which Windows
    /// itself knows how full it is and whether the power is out.
    pub fn battery() -> Option<super::Battery> {
        use windows::Win32::System::Power::{PowerDeterminePlatformRoleEx, PlatformRoleMobile, PlatformRoleSlate, PlatformRoleUnspecified, GetSystemPowerStatus, POWER_PLATFORM_ROLE_V2, SYSTEM_POWER_STATUS};
        let role = unsafe { PowerDeterminePlatformRoleEx(POWER_PLATFORM_ROLE_V2) };
        let mut now = SYSTEM_POWER_STATUS::default();
        let known = unsafe { GetSystemPowerStatus(&mut now) }.is_ok();
        // Where the maker did not say what the computer is, a battery is taken for its own.
        if ![PlatformRoleMobile, PlatformRoleSlate, PlatformRoleUnspecified].contains(&role) {
            return known.then(|| super::ups_from(now.ACLineStatus, now.BatteryFlag, now.BatteryLifePercent)).flatten();
        }
        use windows::System::Power::BatteryStatus;
        let report = windows::Devices::Power::Battery::AggregateBattery().ok()?.GetReport().ok()?;
        let status = report.Status().ok()?;
        if status == BatteryStatus::NotPresent {
            return None;
        }
        let figure = |v: windows::core::Result<windows::Foundation::IReference<i32>>| v.and_then(|v| v.Value()).ok().map(f64::from);
        let (left, full) = (figure(report.RemainingCapacityInMilliwattHours())?, figure(report.FullChargeCapacityInMilliwattHours())?);
        let plugged = super::has_mains(known.then_some(now.ACLineStatus), status == BatteryStatus::Discharging);
        let draining = !plugged || status == BatteryStatus::Discharging;
        crate::power_read::battery_gives(figure(report.ChargeRateInMilliwatts()), left, full, plugged);
        super::Battery::from_figures(left, full, figure(report.DesignCapacityInMilliwattHours()), plugged).map(|b| super::Battery { draining, ..b })
    }

    /// The battery by the plainest way there is, for a program outside a person's session (early.rs): how full it is and
    /// whether the plug is in. How worn it is, that way does not say.
    pub fn plain_battery() -> Option<super::Battery> {
        use windows::Win32::System::Power::{GetSystemPowerStatus, PowerDeterminePlatformRoleEx, PlatformRoleMobile, PlatformRoleSlate, PlatformRoleUnspecified, POWER_PLATFORM_ROLE_V2, SYSTEM_POWER_STATUS};
        let role = unsafe { PowerDeterminePlatformRoleEx(POWER_PLATFORM_ROLE_V2) };
        let own = [PlatformRoleMobile, PlatformRoleSlate, PlatformRoleUnspecified].contains(&role);
        let mut now = SYSTEM_POWER_STATUS::default();
        unsafe { GetSystemPowerStatus(&mut now).ok()? };
        super::ups_from(now.ACLineStatus, now.BatteryFlag, now.BatteryLifePercent).map(|b| super::Battery { ups: !own, ..b }).filter(|b| b.ups || b.percent().is_some())
    }

    pub fn containers() -> Vec<Container> {
        Vec::new()
    }

    pub fn blind() -> Vec<String> {
        Vec::new()
    }

    /// Windows gives a disk's wear to administrators alone.
    pub fn wear() -> Vec<super::Wear> {
        Vec::new()
    }

    /// The address of the first physical adapter that is connected, a cable before Wi-Fi, since a cable is what most
    /// computers can be woken over. None unless the person lets others see it.
    pub fn mac() -> Option<[u8; 6]> {
        if !super::wake_shared() {
            return None;
        }
        let mut found: Option<(u32, [u8; 6])> = None;
        crate::sample::each_adapter(|row| {
            if row.PhysicalAddressLength == 6 {
                let mut mac = [0u8; 6];
                mac.copy_from_slice(&row.PhysicalAddress[..6]);
                // 6 is Ethernet, 71 Wi-Fi.
                let rank = if row.Type == 6 { 0 } else { 1 };
                if super::read_mac(&super::write_mac(&mac)).is_some() && found.is_none_or(|f| rank < f.0) {
                    found = Some((rank, mac));
                }
            }
        })?;
        found.map(|f| f.1)
    }

    /// Windows Update leaves this key while a restart is owed.
    pub fn restart_waits() -> bool {
        let at = w!("SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\WindowsUpdate\\Auto Update\\RebootRequired");
        let mut key = HKEY::default();
        unsafe {
            let there = RegOpenKeyExW(HKEY_LOCAL_MACHINE, at, None, KEY_READ | KEY_WOW64_64KEY, &mut key).is_ok();
            if there {
                let _ = RegCloseKey(key);
            }
            there
        }
    }

    /// What Windows Update already knows is waiting. It is asked not to go online, and optional updates do not count.
    pub fn updates_waiting() -> Option<u32> {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let session: IUpdateSession = CoCreateInstance(&UpdateSession, None, CLSCTX_ALL).ok()?;
            let searcher = session.CreateUpdateSearcher().ok()?;
            searcher.SetOnline(false.into()).ok()?;
            let found = searcher.Search(&BSTR::from("IsInstalled=0 and IsHidden=0 and BrowseOnly=0")).ok()?;
            u32::try_from(found.Updates().ok()?.Count().ok()?).ok()
        }
    }
}

#[cfg(unix)]
pub use crate::linux::upkeep::*;

/// How long a computer has been running, in its two largest units.
pub fn uptime_parts(seconds: u64) -> (u64, u64, u64) {
    (seconds / 86_400, seconds % 86_400 / 3600, seconds % 3600 / 60)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_hardware_address_is_read_and_written() {
        let mac = read_mac("00:1B-21:aa:Bb:cc").unwrap();
        assert_eq!(write_mac(&mac), "00:1b:21:aa:bb:cc");
        for wrong in ["", "00:00:00:00:00:00", "ff:ff:ff:ff:ff:ff", "01:00:5e:00:00:01", "00:1b:21:aa:bb", "00:1b:21:aa:bb:cc:dd", "+0:1b:21:aa:bb:cc", "001b21aabbcc"] {
            assert_eq!(read_mac(wrong), None, "{wrong}");
        }
    }

    #[cfg(windows)]
    #[test]
    fn a_ups_is_read_from_windows() {
        let ups = |charge, plugged| Some(Battery { charge, plugged, health: None, ups: true, draining: !plugged });
        assert_eq!([ups_from(1, 8, 100), ups_from(0, 1, 64)], [ups(100, true), ups(64, false)]);
        // One that does not say how full it is still tells of a power cut.
        assert_eq!(ups_from(0, 0, 255), ups(Battery::UNKNOWN, false));
        // A desktop without one, and two answers that say nothing.
        assert_eq!([ups_from(1, 128, 255), ups_from(1, 255, 255), ups_from(255, 1, 50)], [None; 3]);
    }

    /// A laptop whose battery helps a small charger out is not unplugged.
    #[cfg(windows)]
    #[test]
    fn a_laptop_is_unplugged_when_its_mains_power_is_gone() {
        for discharging in [true, false] {
            assert!(has_mains(Some(1), discharging) && !has_mains(Some(0), discharging), "{discharging}");
            // Windows does not know, or did not answer.
            assert_eq!([has_mains(Some(255), discharging), has_mains(None, discharging)], [!discharging; 2]);
        }
        const { assert!(crate::alert::UNPLUGGED_FOR > 2 * BATTERY_EVERY as u64) };
    }

    #[test]
    fn the_figures_are_written_as_json() {
        assert_eq!(json(&More::default(), 20), r#""uptime":null,"diskRead":null,"diskWrite":null,"updates":null,"restart":false,"containers":[],"mac":null,"blind":[],"battery":null,"watts":null,"wattsFrom":null,"watched":[],"reach":[],"protection":null"#);
        let m = More {
            uptime: Some(90_061),
            disk: Some((1024.4, 0.0)),
            updates: Some(7),
            restart: true,
            containers: vec![Container { name: "web\"<app>".into(), standing: Standing::Restarting }],
            mac: Some([0, 0x1b, 0x21, 1, 2, 3]), blind: vec!["disks".into()],
            battery: Some(Battery { charge: 18, plugged: false, health: Some(64), ups: false, draining: true }),
            power: Some(crate::power::Draw { watts: 41.26, from: crate::power::From::Chips }),
            ..Default::default()
        };
        assert_eq!(
            json(&m, 20),
            r#""uptime":90061,"diskRead":1024,"diskWrite":0,"updates":7,"restart":true,"containers":[{"name":"webapp","state":"restarting"}],"mac":"00:1b:21:01:02:03","blind":["disks"],"battery":{"charge":18,"plugged":false,"health":64,"low":true,"ups":false,"draining":true},"watts":41.3,"wattsFrom":"chips","watched":[],"reach":[],"protection":null"#
        );
        assert_eq!(uptime_parts(90_061), (1, 1, 1));
        let wear = |name: &str, tag| Wear { name: name.into(), tag, used: 7 };
        let m = More { wear: vec![wear("nvme0 SSD", 0), wear("sda SSD", 513)], heat_off: true, ..Default::default() };
        assert!(json(&m, 20).ends_with(r#""protection":null,"wear":[{"name":"nvme0 SSD","used":7},{"name":"sda SSD","tag":513,"used":7}],"heatOff":true"#), "{}", json(&m, 20));
        let read = crate::other::read(format!(r#"{{"host":"nas",{}}}"#, json(&m, 20)).as_bytes()).unwrap().more;
        assert_eq!((read.wear, read.heat_off), (m.wear, true));
        assert!(Standing::from_word("failed").unwrap().trouble() && !Standing::Stopped.trouble() && Standing::from_word("up").is_none());
    }

    #[test]
    fn a_battery_is_read_from_its_figures() {
        let of = Battery::from_figures;
        assert_eq!(of(30.0, 60.0, Some(80.0), false), Some(Battery { charge: 50, plugged: false, health: Some(75), ups: false, draining: true }));
        assert_eq!(of(61.0, 60.0, Some(58.0), true), Some(Battery { charge: 100, plugged: true, health: Some(100), ups: false, draining: false }), "fuller than full, better than new");
        assert_eq!(of(30.0, 60.0, None, true).unwrap().health, None);
        assert_eq!(of(30.0, 60.0, Some(0.0), true).unwrap().health, None);
        assert_eq!(of(30.0, 60.0, Some(1.0), true).unwrap().health, None, "sixty times what it held when new");
        assert_eq!((of(30.0, 0.0, Some(80.0), true), of(-1.0, 60.0, None, true)), (None, None));
        let at = |charge, plugged| Battery { charge, plugged, health: None, ups: false, draining: !plugged };
        assert!(at(20, false).is_low(20) && !at(21, false).is_low(20) && !at(5, true).is_low(20) && !at(0, false).is_low(0));
        // On a charger that gives less than the computer takes, the charge goes down all the same.
        let weak = |charge| Battery { draining: true, ..at(charge, true) };
        assert!(weak(20).is_low(20) && !weak(21).is_low(20) && !weak(5).is_low(0));
    }

    #[test]
    #[ignore = "reads this machine; run with --ignored --nocapture"]
    fn this_computer_more() {
        println!("battery {:?}", battery());
        let mut d = Disks::open();
        std::thread::sleep(Duration::from_secs(1));
        println!("disk {:?} uptime {:?} mac {:?}", d.as_mut().and_then(|d| d.read()), uptime(), mac().map(|_| "found"));
        println!("restart {} updates {:?}", restart_waits(), updates_waiting());
    }
}
