// Linux reads and shares the drives but shows and watches them nowhere, so the parts for that are Windows only in use.
#![cfg_attr(unix, allow(dead_code))]

//! The space left on each of this computer's drives, and on Windows whether each disk says it is healthy. Read on a
//! thread of its own, every half minute for the space and
//! every ten minutes for the health, since asking Windows' storage service can take a second. Shared at /now with
//! the other figures, so another computer can show and watch them too. Not written to the log: the log's format 5
//! is unchanged, and space changes slowly enough to be read live.

use std::sync::Mutex;
use std::time::Duration;

/// A drive and its space, in bytes: on Windows a fixed drive such as C:, on Linux a real file system's mount, such as
/// /.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Drive {
    pub name: String,
    pub total: u64,
    pub free: u64,
}

impl Drive {
    /// A drive with less than a tenth of its space left. The tenth is Windows' own mark for a drive running low.
    pub fn nearly_full(&self) -> bool {
        self.total > 0 && self.free.saturating_mul(10) < self.total
    }

    /// The part of it that is free, from 0 to 100.
    pub fn free_percent(&self) -> f64 {
        if self.total == 0 {
            0.0
        } else {
            self.free as f64 * 100.0 / self.total as f64
        }
    }
}

/// What a disk says of its own health. Only Windows asks; on Linux this needs smartctl and a root account, which the
/// program does not have, so it is left out there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Health {
    Good,
    Warning,
    Bad,
}

impl Health {
    pub fn word(self) -> &'static str {
        match self {
            Health::Good => "good",
            Health::Warning => "warning",
            Health::Bad => "bad",
        }
    }

    pub fn from_word(word: &str) -> Option<Health> {
        Some(match word {
            "good" => Health::Good,
            "warning" => Health::Warning,
            "bad" => Health::Bad,
            _ => return None,
        })
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Disk {
    pub name: String,
    pub health: Health,
}

/// This computer's drives and disks, as last read.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Drives {
    pub drives: Vec<Drive>,
    pub disks: Vec<Disk>,
}

impl Drives {
    /// The drive with the least space left for its size, which is the one to show when there is room for one.
    pub fn fullest(&self) -> Option<&Drive> {
        self.drives.iter().filter(|d| d.total > 0).min_by(|a, b| a.free_percent().total_cmp(&b.free_percent()))
    }

    /// The disks that say they are not healthy.
    pub fn ailing(&self) -> impl Iterator<Item = &Disk> {
        self.disks.iter().filter(|d| d.health != Health::Good)
    }
}

static LATEST: Mutex<Option<Drives>> = Mutex::new(None);
const SPACE_EVERY: Duration = Duration::from_secs(30);
const HEALTH_EVERY: u32 = 20;
/// The most drives and disks kept, read or shared.
pub const MOST: usize = 26;

pub fn latest() -> Drives {
    LATEST.lock().unwrap().clone().unwrap_or_default()
}

pub fn start() {
    std::thread::spawn(|| {
        #[cfg(windows)]
        unsafe {
            use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        let mut disks = Vec::new();
        for round in 0u32.. {
            if round % HEALTH_EVERY == 0 {
                disks = health();
            }
            *LATEST.lock().unwrap() = Some(Drives { drives: space(), disks: disks.clone() });
            std::thread::sleep(SPACE_EVERY);
        }
    });
}

/// A name fit to show and to write in JSON: letters, digits, spaces and the marks a drive's name or path holds, and
/// no more than 40 of them.
pub fn tidy(name: &str) -> String {
    let fits = |c: &char| c.is_alphanumeric() || matches!(c, ' ' | ':' | '/' | '\\' | '-' | '_' | '.' | '(' | ')');
    name.chars().filter(fits).take(40).collect::<String>().trim().to_string()
}

/// The drives and disks as /now gives them, after the other figures: "drives":[...],"disks":[...].
pub fn json(d: &Drives) -> String {
    let name = |n: &str| tidy(n).replace('\\', "\\\\");
    let drives: Vec<String> =
        d.drives.iter().take(MOST).map(|x| format!(r#"{{"name":"{}","total":{},"free":{}}}"#, name(&x.name), x.total, x.free)).collect();
    let disks: Vec<String> =
        d.disks.iter().take(MOST).map(|x| format!(r#"{{"name":"{}","health":"{}"}}"#, name(&x.name), x.health.word())).collect();
    format!(r#""drives":[{}],"disks":[{}]"#, drives.join(","), disks.join(","))
}

#[cfg(windows)]
fn space() -> Vec<Drive> {
    use windows::core::PCWSTR;
    use windows::Win32::Storage::FileSystem::{GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDriveStringsW};
    const DRIVE_FIXED: u32 = 3;
    let mut roots = [0u16; 256];
    let length = unsafe { GetLogicalDriveStringsW(Some(&mut roots)) } as usize;
    let mut found = Vec::new();
    for root in roots[..length.min(roots.len())].split(|c| *c == 0).filter(|r| !r.is_empty()) {
        let mut root = root.to_vec();
        root.push(0);
        let at = PCWSTR(root.as_ptr());
        if unsafe { GetDriveTypeW(at) } != DRIVE_FIXED {
            continue;
        }
        let (mut free, mut total) = (0u64, 0u64);
        if unsafe { GetDiskFreeSpaceExW(at, Some(&mut free), Some(&mut total), None) }.is_ok() && total > 0 {
            let name = String::from_utf16_lossy(&root[..root.len() - 1]).trim_end_matches('\\').to_string();
            found.push(Drive { name, total, free });
        }
        if found.len() >= MOST {
            break;
        }
    }
    found
}

/// Each physical disk's own word on its health, from Windows' storage service (MSFT_PhysicalDisk, which needs no
/// administrator). A disk that gives no answer, or says it does not know, is left out.
#[cfg(windows)]
fn health() -> Vec<Disk> {
    use windows::core::{w, BSTR};
    use windows::Win32::System::Com::*;
    use windows::Win32::System::Rpc::{RPC_C_AUTHN_WINNT, RPC_C_AUTHZ_NONE};
    use windows::Win32::System::Variant::{VariantToStringAlloc, VARIANT};
    use windows::Win32::System::Wmi::*;
    let read = || unsafe {
        let locator: IWbemLocator = CoCreateInstance(&WbemLocator, None, CLSCTX_INPROC_SERVER).ok()?;
        let nothing = BSTR::new();
        let services = locator
            .ConnectServer(&BSTR::from("root\\Microsoft\\Windows\\Storage"), &nothing, &nothing, &nothing, 0, &nothing, None)
            .ok()?;
        CoSetProxyBlanket(&services, RPC_C_AUTHN_WINNT, RPC_C_AUTHZ_NONE, None, RPC_C_AUTHN_LEVEL_CALL, RPC_C_IMP_LEVEL_IMPERSONATE, None, EOAC_NONE)
            .ok()?;
        let question = BSTR::from("SELECT FriendlyName, HealthStatus FROM MSFT_PhysicalDisk");
        let flags = WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY;
        let answer = services.ExecQuery(&BSTR::from("WQL"), &question, flags, None).ok()?;
        let mut disks = Vec::new();
        loop {
            let mut row = [None];
            let mut count = 0;
            if answer.Next(10_000, &mut row, &mut count).is_err() {
                break;
            }
            let Some(row) = row[0].take().filter(|_| count == 1) else { break };
            let get = |name| {
                let mut value = VARIANT::default();
                row.Get(name, 0, &mut value, None, None).ok().map(|_| value)
            };
            let text = |v: &VARIANT| {
                let copied = VariantToStringAlloc(v).ok()?;
                let text = copied.to_string().ok();
                CoTaskMemFree(Some(copied.0 as *const _));
                text
            };
            let name = get(w!("FriendlyName")).and_then(|v| text(&v)).unwrap_or_default();
            // 0 healthy, 1 warning, 2 unhealthy, 5 unknown.
            let health = match get(w!("HealthStatus")).and_then(|v| text(&v)).as_deref() {
                Some("0") => Health::Good,
                Some("1") => Health::Warning,
                Some("2") => Health::Bad,
                _ => continue,
            };
            disks.push(Disk { name: tidy(&name), health });
            if disks.len() >= MOST {
                break;
            }
        }
        Some(disks)
    };
    read().unwrap_or_default()
}

/// The file systems a person keeps files on; the rest of /proc/mounts is the system's own.
#[cfg(unix)]
const REAL: [&str; 14] = ["ext2", "ext3", "ext4", "xfs", "btrfs", "zfs", "f2fs", "vfat", "exfat", "ntfs", "ntfs3", "fuseblk", "jfs", "bcachefs"];

#[cfg(unix)]
fn space() -> Vec<Drive> {
    let Ok(mounts) = std::fs::read_to_string("/proc/self/mounts") else { return Vec::new() };
    let mut found: Vec<Drive> = Vec::new();
    let mut devices = Vec::new();
    for (device, path) in real_mounts(&mounts) {
        // A device mounted twice, such as one btrfs volume in two places, counts once.
        if devices.contains(&device) {
            continue;
        }
        let Ok(c_path) = std::ffi::CString::new(path.clone()) else { continue };
        let mut stat: libc::statvfs = unsafe { std::mem::zeroed() };
        if unsafe { libc::statvfs(c_path.as_ptr(), &mut stat) } != 0 {
            continue;
        }
        let block = stat.f_frsize as u64;
        let total = stat.f_blocks as u64 * block;
        if total == 0 {
            continue;
        }
        devices.push(device);
        found.push(Drive { name: path, total, free: stat.f_bavail as u64 * block });
        if found.len() >= MOST {
            break;
        }
    }
    found
}

/// The device and the place of each real file system in /proc/mounts, with the snaps' read-only images left out.
#[cfg(unix)]
fn real_mounts(mounts: &str) -> Vec<(String, String)> {
    mounts
        .lines()
        .filter_map(|line| {
            let mut parts = line.split(' ');
            let (device, path, kind) = (parts.next()?, parts.next()?, parts.next()?);
            let path = path.replace("\\040", " ");
            (REAL.contains(&kind) && !path.starts_with("/snap/")).then(|| (device.to_string(), path))
        })
        .collect()
}

#[cfg(unix)]
fn health() -> Vec<Disk> {
    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_drive_is_nearly_full_below_a_tenth() {
        let d = |total, free| Drive { name: "C:".into(), total, free };
        assert!(d(1000, 99).nearly_full() && !d(1000, 100).nearly_full() && !d(0, 0).nearly_full());
        let all = Drives { drives: vec![d(1000, 500), d(100, 20), d(0, 0)], disks: Vec::new() };
        assert_eq!(all.fullest().unwrap().total, 100);
        assert_eq!(d(200, 50).free_percent(), 25.0);
    }

    #[test]
    fn drives_are_written_as_json_that_reads_back() {
        let d = Drives {
            drives: vec![Drive { name: "C:".into(), total: 512, free: 64 }, Drive { name: "/mnt/my \"data\"".into(), total: 9, free: 1 }],
            disks: vec![Disk { name: "Samsung SSD 990".into(), health: Health::Warning }],
        };
        let text = json(&d);
        assert_eq!(
            text,
            r#""drives":[{"name":"C:","total":512,"free":64},{"name":"/mnt/my data","total":9,"free":1}],"disks":[{"name":"Samsung SSD 990","health":"warning"}]"#
        );
        assert_eq!(tidy("\u{202e}evil<script>"), "evilscript");
        assert_eq!(Health::from_word("bad"), Some(Health::Bad));
    }

    #[cfg(unix)]
    #[test]
    fn only_real_file_systems_are_counted() {
        let mounts = "sysfs /sys sysfs rw 0 0\n/dev/sda2 / ext4 rw 0 0\n/dev/loop3 /snap/core/1 squashfs ro 0 0\n\
            /dev/sdb1 /mnt/my\\040disk btrfs rw 0 0\ntmpfs /run tmpfs rw 0 0\n/dev/sdb1 /home btrfs rw 0 0\n";
        let found = real_mounts(mounts);
        assert_eq!(found.iter().map(|m| m.1.as_str()).collect::<Vec<_>>(), ["/", "/mnt/my disk", "/home"]);
    }

    /// Reads this computer's drives, to look at by eye.
    #[test]
    #[ignore = "reads this machine; run with --ignored --nocapture"]
    fn this_computer() {
        #[cfg(windows)]
        unsafe {
            let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
        }
        println!("{:#?}", space());
        println!("{:#?}", health());
    }
}
