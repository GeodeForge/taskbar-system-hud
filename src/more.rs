//! What a person who looks after computers asks next: how long it has been running, how hard its disks are working,
//! whether updates or a restart are waiting, which containers are not running, and the hardware address that wakes it.
//! Shared at /now with the other figures. Nothing here is written to the log.

// Some of this is only shown on Windows, and some only found on Linux.
#![allow(dead_code)]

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
}

impl More {
    pub fn troubled(&self) -> impl Iterator<Item = &Container> {
        self.containers.iter().filter(|c| c.standing.trouble())
    }
}

/// The setting that lets the computers that read these meters see this one's hardware address, which is off at first:
/// the address tells one computer from every other, so it is not given away with the rest.
pub const SHARE_WAKE: crate::Name = name!("ShareWake");

#[cfg(windows)]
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

/// The figures as /now gives them, after the others.
pub fn json(m: &More) -> String {
    let number = |v: Option<f64>| v.filter(|v| v.is_finite()).map_or("null".into(), |v| format!("{v:.0}"));
    let containers: Vec<String> = m
        .containers
        .iter()
        .take(MOST)
        .map(|c| format!(r#"{{"name":"{}","state":"{}"}}"#, crate::drives::tidy(&c.name).replace('\\', "\\\\"), c.standing.word()))
        .collect();
    format!(
        r#""uptime":{},"diskRead":{},"diskWrite":{},"updates":{},"restart":{},"containers":[{}],"mac":{},"blind":[{}]"#,
        m.uptime.map_or("null".into(), |v| v.to_string()),
        number(m.disk.map(|d| d.0)),
        number(m.disk.map(|d| d.1)),
        m.updates.map_or("null".into(), |v| v.to_string()),
        m.restart,
        containers.join(","),
        m.mac.map_or("null".into(), |m| format!("\"{}\"", write_mac(&m))),
        m.blind.iter().map(|b| format!("\"{}\"", crate::drives::tidy(b))).collect::<Vec<_>>().join(","),
    )
}

static LATEST: Mutex<Option<More>> = Mutex::new(None);

pub fn latest() -> More {
    LATEST.lock().unwrap().clone().unwrap_or_default()
}

/// Reads the quick figures once a second and the updates on a thread of their own, since asking can take a minute.
pub fn start() {
    std::thread::spawn(|| {
        let mut disks = Disks::open();
        for round in 0u32.. {
            let (uptime, disk) = (uptime(), disks.as_mut().and_then(|d| d.read()));
            let slow = (round % 30 == 0).then(|| (containers(), mac(), blind()));
            {
                let mut latest = LATEST.lock().unwrap();
                let m = latest.get_or_insert_default();
                m.uptime = uptime;
                m.disk = disk;
                if let Some((containers, mac, blind)) = slow {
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
        for round in 0u32.. {
            // A restart can become due at any time; the count of updates is asked for every hour, and again soon after
            // the restart mark changes.
            let restart = restart_waits();
            let changed = LATEST.lock().unwrap().get_or_insert_default().restart != restart;
            let updates = (round % 6 == 0 || changed).then(updates_waiting);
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

    pub fn containers() -> Vec<Container> {
        Vec::new()
    }

    pub fn blind() -> Vec<String> {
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

    #[test]
    fn the_figures_are_written_as_json() {
        assert_eq!(json(&More::default()), r#""uptime":null,"diskRead":null,"diskWrite":null,"updates":null,"restart":false,"containers":[],"mac":null,"blind":[]"#);
        let m = More {
            uptime: Some(90_061),
            disk: Some((1024.4, 0.0)),
            updates: Some(7),
            restart: true,
            containers: vec![Container { name: "web\"<app>".into(), standing: Standing::Restarting }],
            mac: Some([0, 0x1b, 0x21, 1, 2, 3]), blind: vec!["disks".into()]
        };
        assert_eq!(
            json(&m),
            r#""uptime":90061,"diskRead":1024,"diskWrite":0,"updates":7,"restart":true,"containers":[{"name":"webapp","state":"restarting"}],"mac":"00:1b:21:01:02:03","blind":["disks"]"#
        );
        assert_eq!(uptime_parts(90_061), (1, 1, 1));
        assert!(Standing::from_word("failed").unwrap().trouble() && !Standing::Stopped.trouble() && Standing::from_word("up").is_none());
    }

    #[test]
    #[ignore = "reads this machine; run with --ignored --nocapture"]
    fn this_computer_more() {
        let mut d = Disks::open();
        std::thread::sleep(Duration::from_secs(1));
        println!("disk {:?} uptime {:?} mac {:?}", d.as_mut().and_then(|d| d.read()), uptime(), mac().map(|_| "found"));
        println!("restart {} updates {:?}", restart_waits(), updates_waiting());
    }
}
