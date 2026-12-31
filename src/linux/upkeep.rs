//! The Linux side of more.rs: uptime, disk activity, waiting updates and restarts, and the network card's address.
//! None of it needs any rights. The containers come from the helper, if the person has added it.

use super::tool;
use crate::more::Container;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

/// The computer's own batteries together, from the kernel. A mouse or a headset has a battery there too, marked as a
/// device's.
/// Without one of its own, the UPS that keeps it going when the power is out.
pub fn battery() -> Option<crate::more::Battery> {
    battery_in(Path::new("/sys/class/power_supply")).or_else(super::ups::read)
}

/// Whether something else than its battery feeds a laptop. None without a battery.
pub fn plugged_in(folder: &Path) -> Option<bool> {
    battery_in(folder).map(|b| b.plugged)
}

fn battery_in(folder: &Path) -> Option<crate::more::Battery> {
    let (mut left, mut full, mut new, mut all_new, mut found) = (0.0, 0.0, 0.0, true, false);
    // Whether the mains supply gives power, whether another one does, and what the batteries say of themselves.
    let (mut mains, mut other, mut charging, mut discharging, mut resting) = (None, false, false, false, false);
    for entry in std::fs::read_dir(folder).ok()?.flatten() {
        let text = |name: &str| std::fs::read_to_string(entry.path().join(name)).ok().map(|t| t.trim().to_string());
        let kind = text("type").unwrap_or_default();
        if text("scope").as_deref() == Some("Device") {
            continue;
        }
        if !["Battery", "UPS"].contains(&kind.as_str()) {
            // 1 is on, and 2 is on with a voltage of the computer's choice.
            let on = text("online").and_then(|t| t.parse::<u32>().ok()).map(|n| n > 0);
            if kind == "Mains" {
                mains = mains.max(on);
            } else {
                other |= on == Some(true);
            }
            continue;
        }
        if kind != "Battery" || text("present").as_deref() == Some("0") {
            continue;
        }
        // In energy where the battery gives it, else in charge; two batteries in one laptop use the same one.
        let figure = |what: &str| ["energy", "charge"].iter().find_map(|unit| text(&format!("{unit}_{what}"))?.parse::<f64>().ok());
        let (l, f) = match (figure("now"), figure("full")) {
            (Some(l), Some(f)) => (l, f),
            _ => (text("capacity")?.parse().ok()?, 100.0),
        };
        match figure("full_design") {
            Some(n) => new += n,
            None => all_new = false,
        }
        (left, full, found) = (left + l, full + f, true);
        let status = text("status");
        charging |= status.as_deref() == Some("Charging");
        discharging |= status.as_deref() == Some("Discharging");
        resting |= matches!(status.as_deref(), Some("Full" | "Not charging"));
    }
    if !found {
        return None;
    }
    // Unplugged means that the mains power is gone. A battery is used beside a charger that gives less than the
    // computer takes, so that it discharges says little. A laptop that names no mains supply, as some
    // that charge by USB alone, counts as unplugged only while nothing at all feeds it and its battery discharges. One
    // with an empty mains socket is plugged in while another supply is there and its battery rests, being full or held
    // at a limit.
    let plugged = match mains {
        _ if charging => true,
        Some(on) => on || other && resting && !discharging,
        None => other || !discharging,
    };
    let draining = !plugged || discharging && !charging;
    crate::more::Battery::from_figures(left, full, all_new.then_some(new), plugged).map(|b| crate::more::Battery { draining, ..b })
}

#[cfg(test)]
mod battery_tests {
    use super::*;

    #[test]
    fn the_laptops_battery_is_found_and_the_mouses_is_not() {
        let folder = std::env::temp_dir().join(format!("hud-power-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        let put = |device: &str, files: &[(&str, &str)]| {
            std::fs::create_dir_all(folder.join(device)).unwrap();
            for (name, text) in files {
                std::fs::write(folder.join(device).join(name), format!("{text}\n")).unwrap();
            }
        };
        put("AC", &[("type", "Mains"), ("online", "0")]);
        put("hidpp_battery_0", &[("type", "Battery"), ("scope", "Device"), ("capacity", "5"), ("status", "Discharging")]);
        assert_eq!(battery_in(&folder), None);
        put("BAT0", &[("type", "Battery"), ("status", "Discharging"), ("energy_now", "9000000"), ("energy_full", "30000000"), ("energy_full_design", "50000000")]);
        assert_eq!(battery_in(&folder), Some(crate::more::Battery { charge: 30, plugged: false, health: Some(60), ups: false, draining: true }));
        std::fs::remove_dir_all(folder.join("BAT0")).unwrap();
        put("BAT1", &[("type", "Battery"), ("status", "Charging"), ("capacity", "77")]);
        assert_eq!(battery_in(&folder), Some(crate::more::Battery { charge: 77, plugged: true, health: None, ups: false, draining: false }));
        let _ = std::fs::remove_dir_all(&folder);
        assert_eq!(battery_in(&folder), None);
    }

    /// A game on a small charger uses the battery too, and the laptop is plugged in all the same.
    #[test]
    fn unplugged_means_that_the_mains_power_is_gone() {
        let folder = std::env::temp_dir().join(format!("hud-mains-{}", std::process::id()));
        // The supplies, each with its type and `online`, and the battery's status.
        let plugged = |supplies: &[(&str, &str)], status: &str| {
            let _ = std::fs::remove_dir_all(&folder);
            let put = |device: &str, name: &str, text: &str| {
                std::fs::create_dir_all(folder.join(device)).unwrap();
                std::fs::write(folder.join(device).join(name), format!("{text}\n")).unwrap();
            };
            for (i, (kind, online)) in supplies.iter().enumerate() {
                put(&format!("S{i}"), "type", kind);
                put(&format!("S{i}"), "online", online);
            }
            [("type", "Battery"), ("capacity", "88"), ("status", status)].iter().for_each(|(name, text)| put("BAT0", name, text));
            battery_in(&folder).unwrap().plugged
        };
        for status in ["Discharging", "Not charging", "Full", "Unknown"] {
            assert!(plugged(&[("Mains", "1")], status), "{status} with the charger in");
            assert!(!plugged(&[("Mains", "0")], status), "{status} without it");
            assert!(plugged(&[("Mains", "0"), ("Mains", "1")], status), "{status}, one of two chargers");
            // No mains supply is named.
            assert!(plugged(&[("USB", "1")], status) && plugged(&[("USB", "0"), ("Wireless", "2")], status), "{status} by USB");
            assert_eq!(plugged(&[("USB", "0")], status), status != "Discharging", "{status}, USB empty");
            assert_eq!(plugged(&[], status), status != "Discharging", "{status}, nothing named");
        }
        assert!(plugged(&[("Mains", "0")], "Charging"), "fed by something the mains supply does not know of");
        // Full on USB-C, beside a mains socket with nothing in it.
        for status in ["Charging", "Full", "Not charging"] {
            assert!(plugged(&[("Mains", "0"), ("USB", "1")], status), "{status} by USB");
            assert!(!battery_in(&folder).unwrap().draining, "{status} by USB");
        }
        for (supplies, status) in [([("Mains", "0"), ("USB", "0")], "Full"), ([("Mains", "0"), ("USB", "1")], "Discharging")] {
            assert!(!plugged(&supplies, status), "{status} with {supplies:?}");
        }
        let _ = std::fs::remove_dir_all(&folder);
    }
}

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
            // several controllers is there once more for each, as nvme0c0n1 beside nvme0n1.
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
        // Without one that was there before too, nothing was measured, and that is not a speed of 0.
        if !now.keys().any(|name| before.contains_key(name)) {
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

pub fn wear() -> Vec<crate::more::Wear> {
    super::helper::found().map(|f| f.wear).unwrap_or_default()
}

pub fn blind() -> Vec<String> {
    if super::helper::fell_silent() {
        return vec!["helper".into()];
    }
    super::helper::found().map(|f| f.blind).unwrap_or_default()
}

/// The address of the first connected hardware link, a cable before Wi-Fi, if the person lets others see it.
pub fn mac() -> Option<[u8; 6]> {
    if !crate::more::wake_shared() {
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
/// way: Debian 12's 6.1.0-44-amd64 becomes 6.12.41+deb13-amd64 in Debian 13.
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
        // It ends with 1 when there are none, and also when it fails. Whether it finds itself in both of its lists, of what is
        // installed and of what there is, tells the two apart.
        let (code, out) = tool::ask("pacman", &["-Qu"], "", longest)?;
        let works = || ["-Q", "-Si"].iter().all(|list| tool::ask("pacman", &[list, "pacman"], "", longest).is_some_and(|a| a.0 == 0));
        return pacman_count(code, &String::from_utf8_lossy(&out), works);
    }
    None
}

/// Only what is already installed and would change: a line "Inst name [old version] (new ...".
fn apt_count(out: &str) -> u32 {
    out.lines().filter(|l| l.starts_with("Inst ") && l.split(' ').nth(2).is_some_and(|w| w.starts_with('['))).count() as u32
}

/// One line for each package, "name old -> new". One that the person holds back is marked as ignored.
fn pacman_count(code: i32, out: &str, works: impl Fn() -> bool) -> Option<u32> {
    let waiting = out.lines().filter(|l| l.contains(" -> ") && !l.contains("[ignored]")).count() as u32;
    (code == 0 || code == 1 && works()).then_some(waiting)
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
        // One that was already there when the computer started is not waiting for a restart.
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

    /// Disks that were not there at the look before have no speed yet, and that is not a speed of 0.
    #[test]
    fn a_speed_needs_the_same_disk_twice() {
        let before = |names: &[&str]| Some((names.iter().map(|n| (n.to_string(), (5, 5))).collect(), Instant::now() - Duration::from_secs(5)));
        for names in [&[][..], &["no-such-disk"]] {
            let mut disks = Disks { before: before(names), ..Disks::open().unwrap() };
            assert_eq!(disks.read(), None, "{names:?}");
        }
    }

    /// pacman ends with 1 when nothing waits, and when it cannot tell.
    #[test]
    fn a_pacman_that_fails_does_not_say_that_nothing_waits() {
        let some = "linux 6.1-1 -> 6.2-1\nglibc 2.40-1 -> 2.41-1 [ignored]\n";
        assert_eq!(pacman_count(0, some, || panic!("not asked")), Some(1));
        assert_eq!([pacman_count(1, "", || true), pacman_count(1, "", || false), pacman_count(127, "", || true)], [Some(0), None, None]);
    }
}
