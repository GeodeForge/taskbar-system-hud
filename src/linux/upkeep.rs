//! The Linux side of more.rs: uptime, disk activity, waiting updates and restarts, and the network card's address.
//! None of it needs any rights. The containers come from the helper, if the person has added it.

use super::tool;
use crate::more::Container;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

pub fn uptime() -> Option<u64> {
    let text = std::fs::read_to_string("/proc/uptime").ok()?;
    text.split_whitespace().next()?.parse::<f64>().ok().map(|s| s as u64)
}

/// The bytes each real disk has read and written, from /proc/diskstats. A partition, a RAID or an encrypted volume
/// is left out, since its traffic is counted on the disks under it.
pub struct Disks {
    before: Option<(HashMap<String, (u64, u64)>, Instant)>,
    blocks: PathBuf,
}

/// /proc/diskstats counts in sectors of 512 bytes whatever the disk's own are.
const SECTOR: u64 = 512;

fn disk_bytes(stats: &str, blocks: &Path) -> HashMap<String, (u64, u64)> {
    stats
        .lines()
        .filter_map(|l| {
            let f: Vec<&str> = l.split_whitespace().collect();
            let name = *f.get(2)?;
            // A real disk has a device of its own; a partition is not listed at the top of /sys/block. An NVMe disk with
            // several controllers is there once more for each, as nvme0c0n1 beside nvme0n1 (review040l F17).
            let path = name.strip_prefix("nvme").is_some_and(|n| n.contains('c'));
            if path || !blocks.join(name).join("device").exists() {
                return None;
            }
            Some((name.to_string(), (f.get(5)?.parse::<u64>().ok()? * SECTOR, f.get(9)?.parse::<u64>().ok()? * SECTOR)))
        })
        .collect()
}

impl Disks {
    pub fn open() -> Option<Disks> {
        Some(Disks { before: None, blocks: "/sys/block".into() })
    }

    pub fn read(&mut self) -> Option<(f64, f64)> {
        let now = disk_bytes(&std::fs::read_to_string("/proc/diskstats").ok()?, &self.blocks);
        let at = Instant::now();
        let before = self.before.replace((now.clone(), at));
        let (before, then) = before?;
        let seconds = at.duration_since(then).as_secs_f64();
        if now.is_empty() || seconds < 0.2 {
            return None;
        }
        let mut sum = (0u64, 0u64);
        for (name, (r, w)) in &now {
            if let Some((r0, w0)) = before.get(name) {
                sum = (sum.0 + r.saturating_sub(*r0), sum.1 + w.saturating_sub(*w0));
            }
        }
        Some((sum.0 as f64 / seconds, sum.1 as f64 / seconds))
    }
}

pub fn containers() -> Vec<Container> {
    super::helper::found().map(|f| f.containers).unwrap_or_default()
}

pub fn blind() -> Vec<String> {
    if super::helper::fell_silent() {
        return vec!["helper".into()];
    }
    super::helper::found().map(|f| f.blind).unwrap_or_default()
}

/// The address of the first connected hardware link, a cable before Wi-Fi, if the person lets others see it.
pub fn mac() -> Option<[u8; 6]> {
    if super::read_number((), crate::more::SHARE_WAKE) != Some(1) {
        return None;
    }
    let root = Path::new("/sys/class/net");
    let mut links: Vec<(bool, String)> =
        crate::detail::links_in(root).into_iter().map(|l| (root.join(&l.name).join("wireless").exists(), l.name)).collect();
    links.sort();
    links.iter().find_map(|(_, name)| crate::more::read_mac(&std::fs::read_to_string(root.join(name).join("address")).ok()?))
}

/// A restart is owed: the mark that Debian and Ubuntu leave, or a newer kernel installed than the one running.
pub fn restart_waits() -> bool {
    if Path::new("/run/reboot-required").exists() {
        return true;
    }
    let running = std::fs::read_to_string("/proc/sys/kernel/osrelease").unwrap_or_default();
    let started = SystemTime::now() - Duration::from_secs(uptime().unwrap_or(0));
    newer_kernel(running.trim(), Path::new("/lib/modules"), started)
}

/// The numbers in a kernel's name, and its kind, which is the words between the dashes: 6.1.0-18-cloud-amd64 is 6, 1, 0,
/// 18, 64 of the kind "cloud amd". A part that begins with a number is no word, since each release writes it in its own
/// way: Debian 12's 6.1.0-44-amd64 becomes 6.12.41+deb13-amd64 in Debian 13 (review040z 13).
fn kernel(name: &str) -> (Vec<u64>, String) {
    let numbers = name.split(|c: char| !c.is_ascii_digit()).filter(|n| !n.is_empty()).map(|n| n.parse().unwrap_or(u64::MAX)).collect();
    let letters = |w: &str| w.chars().filter(|c| !c.is_ascii_digit()).collect::<String>();
    let words: Vec<String> = name.split('-').filter(|w| !w.starts_with(|c: char| c.is_ascii_digit())).map(letters).collect();
    (numbers, words.join(" "))
}

/// Whether a later kernel of the same kind as the running one was installed since the computer started. One that was
/// there before is not waiting for a restart: the person starts the older one on purpose. Kernels of other kinds are
/// not compared, for the same reason. A computer that keeps no kernels, such as a container, says no.
fn newer_kernel(running: &str, modules: &Path, started: SystemTime) -> bool {
    let (now, kind) = kernel(running);
    let Ok(all) = std::fs::read_dir(modules) else { return false };
    // This list is written when a kernel is put in, and is missing from one half removed.
    let since = |e: &std::fs::DirEntry| e.path().join("modules.dep").metadata().and_then(|m| m.modified()).is_ok_and(|at| at > started);
    all.flatten().filter(since).any(|e| {
        let (numbers, other) = kernel(&e.file_name().to_string_lossy());
        other == kind && numbers > now
    })
}

/// How many updates the system's own package manager already knows of. It is asked to change nothing and to fetch
/// nothing, so the count is as fresh as the system's own last look. None where there is no manager it knows.
pub fn updates_waiting() -> Option<u32> {
    let longest = Duration::from_secs(120);
    if tool::find("apt-get").is_some() {
        // A rehearsal: it needs no rights and no lock, and writes nothing.
        let args = ["-s", "-q", "-o", "Debug::NoLocking=true", "-o", "Dir::Cache::pkgcache=", "-o", "Dir::Cache::srcpkgcache=", "dist-upgrade"];
        let (code, out) = tool::ask("apt-get", &args, "", longest)?;
        return (code == 0).then(|| apt_count(&String::from_utf8_lossy(&out)));
    }
    if tool::find("dnf").is_some() {
        // 100 says that there are some, 0 that there are none. The newer dnf5 keeps a store for each account, and this
        // one's is empty, so it is pointed at the system's own.
        let system = "--setopt=cachedir=/var/cache/libdnf5";
        let ways: [&[&str]; 2] = [&["-q", "-C", "check-update"], &["-q", "-C", system, "check-update"]];
        let ways = if tool::find("dnf5").is_some() { &ways[1..] } else { &ways[..1] };
        let (_, out) = ways.iter().find_map(|w| tool::ask("dnf", w, "", longest).filter(|a| matches!(a.0, 0 | 100)))?;
        return Some(dnf_count(&String::from_utf8_lossy(&out)));
    }
    if tool::find("pacman").is_some() {
        let (_, out) = tool::ask("pacman", &["-Qu"], "", longest)?;
        return u32::try_from(String::from_utf8_lossy(&out).lines().filter(|l| l.contains(" -> ") && !l.contains("[ignored]")).count()).ok();
    }
    None
}

/// Only what is already installed and would change: a line "Inst name [old version] (new ...".
fn apt_count(out: &str) -> u32 {
    out.lines().filter(|l| l.starts_with("Inst ") && l.split(' ').nth(2).is_some_and(|w| w.starts_with('['))).count() as u32
}

/// One line for each package, "name.arch version repository", up to the list of obsolete ones.
fn dnf_count(out: &str) -> u32 {
    out.lines().take_while(|l| !l.starts_with("Obsoleting")).filter(|l| !l.starts_with(' ') && l.split_whitespace().count() == 3).count() as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!("hud-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        root
    }

    #[test]
    fn only_real_disks_are_counted_and_once() {
        let root = folder("blocks");
        for (name, real) in [("sda", true), ("nvme0n1", true), ("nvme0c0n1", true), ("md0", false), ("loop0", false)] {
            std::fs::create_dir_all(if real { root.join(name).join("device") } else { root.join(name) }).unwrap();
        }
        let stats = "   8       0 sda 100 0 2000 10 50 0 1000 5 0 10 15\n   8       1 sda1 100 0 2000 10 50 0 1000 5 0 10 15\n\
             \x20 9       0 md0 100 0 2000 10 50 0 1000 5 0 10 15\n 259       0 nvme0n1 1 0 8 0 1 0 16 0 0 0 0\n 259       1 nvme0c0n1 1 0 8 0 1 0 16 0 0 0 0\n   7 0 loop0 1 0 8 0 0 0 0 0 0 0 0\n";
        let found = disk_bytes(stats, &root);
        let _ = std::fs::remove_dir_all(&root);
        assert_eq!(found, HashMap::from([("sda".into(), (2000 * 512, 1000 * 512)), ("nvme0n1".into(), (8 * 512, 16 * 512))]));
    }

    #[test]
    fn a_newer_kernel_of_the_same_kind_owes_a_restart() {
        let root = folder("modules");
        let before = SystemTime::now() - Duration::from_secs(60);
        let put = |name: &str, whole: bool| {
            std::fs::create_dir_all(root.join(name)).unwrap();
            if whole {
                std::fs::write(root.join(name).join("modules.dep"), "").unwrap();
            }
        };
        put("6.1.0-18-amd64", true);
        put("6.1.0-9-amd64", true);
        put("6.6.1-cloud-amd64", true);
        put("6.1.0-30-amd64", false);
        assert!(!newer_kernel("6.1.0-18-amd64", &root, before), "an older one, another kind, and one half removed");
        assert!(newer_kernel("6.1.0-9-amd64", &root, before), "18 is later than 9");
        // review040l F18: one that was already there when the computer started is not waiting for a restart.
        assert!(!newer_kernel("6.1.0-9-amd64", &root, SystemTime::now() + Duration::from_secs(60)));
        put("6.12.41+deb13-amd64", true);
        assert!(newer_kernel("6.1.0-44-amd64", &root, before), "from Debian 12 to 13");
        assert!(!newer_kernel("6.12.48+deb13-amd64", &root, before) && !newer_kernel("6.1.0-18-rt-amd64", &root, before));
        assert_eq!(kernel("6.11.4-301.fc41.x86_64").1, kernel("6.12.1-200.fc42.x86_64").1);
        assert!(!newer_kernel("5.15.167.4-microsoft-standard-WSL2", &root, before));
        let _ = std::fs::remove_dir_all(&root);
        assert!(!newer_kernel("6.1.0-9-amd64", &root, before));
    }

    #[test]
    fn updates_are_counted_as_each_manager_writes_them() {
        let apt = "NOTE: This is only a simulation!\nReading package lists...\nInst libc6 [2.36-9] (2.36-10 Debian:12.5/stable [amd64])\n\
            Inst linux-image-6.1.0-30-amd64 (6.1.124-1 Debian:12.9/stable [amd64])\nInst curl [7.88.1-10] (7.88.1-11 Debian:12.5/stable [amd64])\nConf curl (7.88.1-11)\n";
        assert_eq!(apt_count(apt), 2);
        let dnf = "\nkernel.x86_64   6.8.5-301.fc40   updates\nvim-common.x86_64  2:9.1.1-1.fc40  updates\nObsoleting Packages\nold.noarch 1 updates\n";
        assert_eq!(dnf_count(dnf), 2);
        assert_eq!((apt_count(""), dnf_count("")), (0, 0));
    }
}
