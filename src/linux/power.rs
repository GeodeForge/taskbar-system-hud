//! What Linux lets the service read of a computer's power: a laptop's battery and a server board's own meter, the
//! processor's energy counters, and the graphics chips. The energy counters are for the administrator alone, since they
//! can tell a program about another's secrets, so the service has them from the helper, if the person added it for that
//! (see helper.rs). AMD's graphics built into a processor tell of the whole processor, and to anybody.
//! power.rs makes the sum.

use super::gpu::built_in;
use crate::power::{virtual_name, Card, Case, Given, Kind, Read, CARD_OVER_CHIP};
use std::path::{Path, PathBuf};
use std::time::Instant;

/// Where the kernel has the processor's energy counters.
pub const COUNTERS: &str = "/sys/class/powercap";
/// How often what is there is looked for again, in readings.
const LOOK: u32 = 60;
/// How often the helper's file is read, which it writes every half minute.
const ASK_HELPER: u32 = 10;

/// Small boards whose maker says what they draw, idle and at full load, in watts: the amperes of the maker's table of
/// current by workload, at 5 volts. The table has some older boards too, which this program does not run on or was never
/// tried on, and none of the newer ones.
const BOARDS: [(&str, f64, f64); 2] = [("Raspberry Pi 3 Model B Rev", 1.5, 4.3), ("Raspberry Pi 4 Model B", 3.0, 6.0)];

pub struct Meters {
    root: PathBuf,
    energy: Option<Energy>,
    helper: Option<f64>,
    /// The disks that spin, and those of them that the helper knows to sleep.
    spinning: usize,
    asleep: usize,
    /// The files that say what the processor's own AMD graphics draw, and each separate AMD card.
    own: Option<PathBuf>,
    cards: Vec<Option<PathBuf>>,
    nvidia: bool,
    meter: Option<PathBuf>,
    round: u32,
}

fn text(path: &Path) -> Option<String> {
    std::fs::read_to_string(path).ok().map(|t| t.trim_end_matches(['\0', '\n']).trim().to_string())
}

fn number(path: &Path) -> Option<f64> {
    text(path)?.parse().ok().filter(|v: &f64| v.is_finite())
}

fn folders(path: &Path) -> Vec<PathBuf> {
    let mut all: Vec<PathBuf> = std::fs::read_dir(path).into_iter().flatten().flatten().map(|e| e.path()).collect();
    all.sort();
    all
}

/// Millionths of a watt, as the kernel's hardware monitors give them.
fn micro(path: &Path) -> Option<f64> {
    number(path).map(|v| v / 1e6)
}

/// The power file of a monitor's folder: its average where there is one, else the figure of the moment.
fn power_file(monitor: &Path) -> Option<PathBuf> {
    ["power1_average", "power1_input"].map(|n| monitor.join(n)).into_iter().find(|p| number(p).is_some())
}

/// Seconds by a clock that nobody sets and that goes on while the computer sleeps. The usual steady one stands still then.
pub fn clock() -> f64 {
    let mut now = libc::timespec { tv_sec: 0, tv_nsec: 0 };
    unsafe { libc::clock_gettime(libc::CLOCK_BOOTTIME, &mut now) };
    now.tv_sec as f64 + now.tv_nsec as f64 / 1e9
}

impl Meters {
    pub fn open() -> Meters {
        Meters::at(Path::new("/"))
    }

    fn at(root: &Path) -> Meters {
        Meters { root: root.into(), energy: None, helper: None, spinning: 0, asleep: 0, own: None, cards: Vec::new(), nvidia: false, meter: None, round: 0 }
    }

    pub fn kind(&self) -> Kind {
        if self.guest() {
            return Kind::Guest;
        }
        if !batteries(&self.root.join("sys/class/power_supply")).is_empty() {
            return Kind::Laptop;
        }
        let model = text(&self.root.join("proc/device-tree/model")).unwrap_or_default();
        if let Some((_, idle, full)) = BOARDS.into_iter().find(|b| model.starts_with(b.0)) {
            return Kind::Board { idle, full };
        }
        let case = text(&self.root.join("sys/class/dmi/id/chassis_type")).and_then(|c| c.parse().ok()).unwrap_or(0);
        Kind::Plugged { case: Case::of(case, self.processors()) }
    }

    /// How many processors with a socket of their own there are.
    fn processors(&self) -> usize {
        let all = folders(&self.root.join("sys/devices/system/cpu")).into_iter().filter_map(|c| number(&c.join("topology/physical_package_id")));
        all.filter(|n| *n >= 0.0).map(|n| n as u64).collect::<std::collections::HashSet<_>>().len()
    }

    /// Whether this is a virtual machine, WSL among them: by the processor's word, by the kernel's, or by the computer's name.
    /// A real computer that runs virtual machines says none of these of itself.
    fn guest(&self) -> bool {
        let read = |path: &str| text(&self.root.join(path)).unwrap_or_default();
        let flags = read("proc/cpuinfo").lines().any(|l| l.starts_with("flags") && l.split_whitespace().any(|f| f == "hypervisor"));
        flags
            || read("proc/sys/kernel/osrelease").to_lowercase().contains("microsoft")
            || self.root.join("proc/device-tree/hypervisor").exists()
            || virtual_name(&read("sys/class/dmi/id/sys_vendor"), &read("sys/class/dmi/id/product_name"))
    }

    fn look(&mut self) {
        let class = self.root.join("sys/class");
        if self.energy.is_none() {
            self.energy = Energy::open(&class.join("powercap"));
        }
        self.spinning = folders(&self.root.join("sys/block")).iter().filter(|d| spins(d)).count();
        self.meter = folders(&class.join("hwmon")).into_iter().filter(|m| text(&m.join("name")).as_deref() == Some("power_meter")).find_map(|m| power_file(&m));
        (self.own, self.cards, self.nvidia) = (None, Vec::new(), false);
        for card in folders(&class.join("drm")) {
            let name = card.file_name().unwrap_or_default().to_string_lossy().into_owned();
            if !name.strip_prefix("card").is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit())) {
                continue;
            }
            let device = card.join("device");
            let inside = built_in(&device);
            let power = || folders(&device.join("hwmon")).iter().find_map(|m| power_file(m));
            match text(&device.join("vendor")).as_deref() {
                Some("0x1002") if inside => self.own = self.own.take().or_else(power),
                Some("0x1002") => self.cards.push(power()),
                Some("0x10de") => self.nvidia = true,
                Some("0x8086") if !inside => self.cards.push(None),
                // Another maker's is a server board's own, which draws little and is in the allowance.
                _ => {}
            }
        }
        // NVIDIA's own driver need not show its chip among the rest.
        self.nvidia |= self.root.join("proc/driver/nvidia/gpus").exists();
    }

    /// `nvidia` is what NVIDIA's own tool says that all its cards draw (gpu.rs).
    pub fn read(&mut self, nvidia: Option<f64>, load: Option<f64>) -> Read {
        if self.round % LOOK == 0 {
            self.look();
        }
        let own = self.energy.as_mut().map(Energy::watts);
        if self.round % ASK_HELPER == 0 {
            (self.helper, self.asleep) = super::helper::power();
        }
        self.round = self.round.wrapping_add(1);
        let processor = match own {
            Some(watts) => watts,
            None => self.helper.or_else(|| micro(self.own.as_ref()?)),
        };
        let mut card = Card::None;
        let nvidia = self.nvidia.then_some(nvidia);
        for watts in self.cards.iter().map(|c| c.as_deref().and_then(micro).map(|w| w * CARD_OVER_CHIP)).chain(nvidia) {
            card = match (card, watts) {
                (Card::Unread, _) | (_, None) => Card::Unread,
                (Card::Watts(sum), Some(w)) => Card::Watts(sum + w),
                (Card::None, Some(w)) => Card::Watts(w),
            };
        }
        let battery = discharge(&self.root.join("sys/class/power_supply"));
        let whole = self.meter.as_ref().filter(|_| battery.is_none()).and_then(|m| micro(m));
        Read { whole, battery, processor, card, load, spinning: self.spinning, asleep: self.asleep }
    }
}

/// Whether a disk in /sys/block has a motor. A USB stick and the empty slots of a card reader say that they spin too.
pub fn spins(disk: &Path) -> bool {
    let name = disk.file_name().unwrap_or_default().to_string_lossy();
    let is = |file: &str, what: &str| text(&disk.join(file)).as_deref() == Some(what);
    name.starts_with("sd") && is("queue/rotational", "1") && !is("removable", "1") && number(&disk.join("size")).is_some_and(|s| s > 0.0)
}

/// A laptop's own batteries, not those of a mouse or a UPS.
fn batteries(folder: &Path) -> Vec<PathBuf> {
    let own = |b: &PathBuf| {
        text(&b.join("type")).as_deref() == Some("Battery") && text(&b.join("scope")).as_deref() != Some("Device") && text(&b.join("present")).as_deref() != Some("0")
    };
    folders(folder).into_iter().filter(own).collect()
}

/// What the batteries say together while nothing else feeds the laptop: what those that are used give, and what is left in
/// all of them. A figure that one of them does not have is missing from the sum too, so there is none.
fn discharge(folder: &Path) -> Option<Given> {
    if super::upkeep::plugged_in(folder)? {
        return None;
    }
    let all = batteries(folder);
    let used = all.iter().filter(|b| text(&b.join("status")).as_deref() == Some("Discharging"));
    let watts = |b: &PathBuf| {
        let power = micro(&b.join("power_now")).or_else(|| Some(micro(&b.join("current_now"))? * micro(&b.join("voltage_now"))?));
        // Some give what leaves the battery as less than nothing.
        power.map(f64::abs)
    };
    // Counted in ampere-hours, it is the maker's voltage that makes watt-hours of them, since the real one falls with the load.
    let left = |b: &PathBuf| micro(&b.join("energy_now")).or_else(|| Some(micro(&b.join("charge_now"))? * micro(&b.join("voltage_min_design"))?));
    let rate = used.map(watts).sum::<Option<f64>>().filter(|sum| *sum > 0.0);
    Some(Given { rate, left: all.iter().map(left).sum() })
}

/// The processor's energy counters: each package, and the memory where that is counted apart. The cores and the graphics
/// built in are inside the package, and the whole platform's counter ("psys") is wired on few boards.
pub struct Energy {
    parts: Vec<(PathBuf, f64)>,
    /// The counters before, when that was by the steady clock, and by the one that goes on in a sleep.
    before: Option<(Vec<f64>, Instant, f64)>,
}

impl Energy {
    /// None where there are none, or where this account may not read them.
    pub fn open(folder: &Path) -> Option<Energy> {
        let mut parts = Vec::new();
        let mut package = false;
        for zone in folders(folder) {
            // The same package a second time, by another way to it.
            if zone.file_name().unwrap_or_default().to_string_lossy().contains("mmio") {
                continue;
            }
            let name = text(&zone.join("name")).unwrap_or_default();
            if name.starts_with("package-") || name == "dram" {
                let counter = zone.join("energy_uj");
                number(&counter)?;
                package |= name != "dram";
                parts.push((counter, number(&zone.join("max_energy_range_uj")).unwrap_or(0.0)));
            }
        }
        package.then_some(Energy { parts, before: None })
    }

    /// The watts since the reading before.
    pub fn watts(&mut self) -> Option<f64> {
        let now: Vec<f64> = self.parts.iter().map(|p| number(&p.0)).collect::<Option<_>>()?;
        let ranges: Vec<f64> = self.parts.iter().map(|p| p.1).collect();
        let (before, at, by_clock) = self.before.replace((now.clone(), Instant::now(), clock()))?;
        let seconds = at.elapsed().as_secs_f64();
        used(&before, &now, &ranges, seconds, clock() - by_clock - seconds)
    }
}

/// The watts between two readings of the counters, each of which begins again from nothing past its range. `asleep` is how
/// many of the seconds between them the computer slept: the counters may have begun again in it, so nothing is told then.
fn used(before: &[f64], now: &[f64], ranges: &[f64], seconds: f64, asleep: f64) -> Option<f64> {
    /// No processor draws more, in watts. A counter that seems to have was begun again.
    const MOST: f64 = 1000.0;
    if seconds < 0.2 || asleep > 1.0 {
        return None;
    }
    let each = before.iter().zip(now).zip(ranges).map(|((b, n), range)| match n - b {
        d if d >= 0.0 => Some(d),
        d if d + range >= 0.0 => Some(d + range),
        _ => None,
    });
    let each = each.map(|d| d.map(|d| d / 1e6 / seconds).filter(|w| *w <= MOST));
    each.sum()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::power::{Estimate, From};

    fn tree(name: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!("hud-power-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        root
    }

    fn write(path: PathBuf, text: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    #[test]
    fn the_energy_counters_give_watts_and_begin_again() {
        // 65 J in two seconds, and a counter that began again past its range.
        assert_eq!(used(&[1e6, 5e6], &[61e6, 10e6], &[262e9, 65e9], 2.0, 0.0), Some(32.5));
        assert_eq!(used(&[261_990e6], &[20e6], &[262_000e6], 1.0, 0.0), Some(30.0));
        assert_eq!(used(&[5e6], &[1e6], &[0.0], 1.0, 0.0), None);
        assert_eq!(used(&[5e6], &[5e6], &[0.0], 0.1, 0.0), None);
        // One that began again in a sleep has not passed its range, wherever it stood, and tells nothing of that time.
        for before in [1e6, 6_553e6, 60_000e6, 65_000e6] {
            assert_eq!(used(&[before], &[300e6], &[65_532e6], 30.0, 3600.0), None, "{before}");
        }
        // Nor does one that began again for another reason, where a processor could not have used so much.
        assert_eq!(used(&[6_553e6], &[300e6], &[65_532e6], 30.0, 0.0), None);
        assert_eq!(used(&[65_000e6], &[300e6], &[65_532e6], 30.0, 0.0).map(f64::round), Some(28.0));
        let root = tree("rapl");
        let zone = |name: &str, is: &str, energy: &str| {
            write(root.join(name).join("name"), is);
            write(root.join(name).join("energy_uj"), energy);
            write(root.join(name).join("max_energy_range_uj"), "262143328850\n");
        };
        zone("intel-rapl:0", "package-0\n", "1000000\n");
        zone("intel-rapl:0:0", "core\n", "1000000\n");
        zone("intel-rapl:0:2", "dram\n", "1000000\n");
        zone("intel-rapl:1", "psys\n", "1000000\n");
        zone("intel-rapl-mmio:0", "package-0\n", "1000000\n");
        let mut e = Energy::open(&root).unwrap();
        assert_eq!(e.parts.len(), 2);
        assert_eq!(e.watts(), None);
        std::thread::sleep(std::time::Duration::from_millis(500));
        for (name, energy) in [("intel-rapl:0", "11000000"), ("intel-rapl:0:2", "2000000"), ("intel-rapl:0:0", "9000000")] {
            write(root.join(name).join("energy_uj"), energy);
        }
        let watts = e.watts().unwrap();
        assert!((5.0..=22.0).contains(&watts), "{watts}");
        // One without a reading, such as for an account that may not have it, gives none at all.
        std::fs::remove_file(root.join("intel-rapl:0:2/energy_uj")).unwrap();
        assert!(Energy::open(&root).is_none());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_laptops_battery_gives_the_whole_draw_while_nothing_else_feeds_it() {
        let root = tree("battery");
        let battery = root.join("sys/class/power_supply/BAT0");
        write(battery.join("type"), "Battery\n");
        write(battery.join("status"), "Discharging\n");
        write(battery.join("capacity"), "70\n");
        write(battery.join("power_now"), "11300000\n");
        write(battery.join("energy_now"), "31000000\n");
        write(root.join("sys/class/power_supply/AC/type"), "Mains\n");
        write(root.join("sys/class/power_supply/AC/online"), "0\n");
        // A mouse's battery is not the computer's.
        write(root.join("sys/class/power_supply/hid/type"), "Battery\n");
        write(root.join("sys/class/power_supply/hid/scope"), "Device\n");
        write(root.join("sys/class/power_supply/hid/status"), "Discharging\n");
        let mut meters = Meters::at(&root);
        assert_eq!(meters.kind(), Kind::Laptop);
        let read = meters.read(None, Some(10.0));
        assert_eq!((read.whole, read.battery, read.processor), (None, Some(Given { rate: Some(11.3), left: Some(31.0) }), None));
        // Current and voltage in place of power.
        std::fs::remove_file(battery.join("power_now")).unwrap();
        std::fs::remove_file(battery.join("energy_now")).unwrap();
        write(battery.join("current_now"), "-1000000\n");
        write(battery.join("voltage_now"), "12000000\n");
        assert_eq!(meters.read(None, None).battery, Some(Given { rate: Some(12.0), left: None }));
        write(battery.join("charge_now"), "2000000\n");
        write(battery.join("voltage_min_design"), "11400000\n");
        assert_eq!(meters.read(None, None).battery, Some(Given { rate: Some(12.0), left: Some(22.8) }));
        // Charging is not the computer's own draw, and neither is what a weak charger leaves to the battery.
        write(battery.join("status"), "Charging\n");
        write(root.join("sys/class/power_supply/AC/online"), "1\n");
        assert_eq!(meters.read(None, None).battery, None);
        write(battery.join("status"), "Discharging\n");
        assert_eq!(meters.read(None, None).battery, None);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn cards_and_built_in_graphics_are_told_apart() {
        let root = tree("cards");
        let card = |name: &str, bus: &str, vendor: &str, power: Option<&str>| {
            let device = root.join("sys/devices").join(bus);
            write(device.join("vendor"), vendor);
            if let Some(power) = power {
                write(device.join("hwmon/hwmon4/power1_average"), power);
            }
            std::fs::create_dir_all(root.join("sys/class/drm").join(name)).unwrap();
            std::os::unix::fs::symlink(&device, root.join("sys/class/drm").join(name).join("device")).unwrap();
        };
        // AMD's own graphics speak for the whole processor. Of a card they tell the chip alone.
        card("card0", "pci0000:00/0000:00:08.1/0000:e5:00.0", "0x1002\n", Some("18000000\n"));
        let read = |root: &Path, nvidia| Meters::at(root).read(nvidia, None);
        assert_eq!((read(&root, None).processor, read(&root, None).card), (Some(18.0), Card::None));
        card("card1", "pci0000:00/0000:00:01.1/0000:03:00.0", "0x1002\n", Some("90000000\n"));
        assert_eq!((read(&root, None).processor, read(&root, None).card), (Some(18.0), Card::Watts(90.0 * CARD_OVER_CHIP)));
        // A server board's own graphics are no card.
        card("card2", "pci0000:00/0000:00:1c.5/0000:05:00.0", "0x1a03\n", None);
        assert_eq!(read(&root, None).card, Card::Watts(90.0 * CARD_OVER_CHIP));
        card("card3", "pci0000:00/0000:00:1d.0/0000:06:00.0", "0x10de\n", None);
        assert_eq!(read(&root, None).card, Card::Unread);
        assert_eq!(read(&root, Some(30.0)).card, Card::Watts(90.0 * CARD_OVER_CHIP + 30.0));
        card("card4", "pci0000:00/0000:00:1d.1/0000:07:00.0", "0x8086\n", None);
        assert_eq!(read(&root, Some(30.0)).card, Card::Unread);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_servers_disks_its_meter_and_a_small_board() {
        let root = tree("server");
        // Two disks that spin and one that does not; then a USB stick, a card reader's empty slot, and one that is not told of.
        let disks = [("sda", "1", "0", "7814037168"), ("sdb", "1", "0", "7814037168"), ("sdc", "0", "0", "500118192"), ("md0", "1", "0", "7814037168"), ("nvme0n1", "0", "0", "500118192")];
        for (disk, spins, removable, size) in disks.into_iter().chain([("sdd", "1", "1", "60437492"), ("sde", "1", "0", "0"), ("sdf", "1", "1", "0")]) {
            let of = root.join("sys/block").join(disk);
            write(of.join("queue/rotational"), spins);
            write(of.join("removable"), removable);
            write(of.join("size"), size);
        }
        assert_eq!(Meters::at(&root).kind(), Kind::Plugged { case: Case::Usual });
        assert_eq!(Meters::at(&root).read(None, Some(40.0)), Read { load: Some(40.0), spinning: 2, ..Default::default() });
        // Two cores of one processor, then a second processor beside it.
        for (core, package) in [("cpu0", "0"), ("cpu1", "0")] {
            write(root.join("sys/devices/system/cpu").join(core).join("topology/physical_package_id"), package);
        }
        assert_eq!(Meters::at(&root).kind(), Kind::Plugged { case: Case::Usual });
        write(root.join("sys/devices/system/cpu/cpu2/topology/physical_package_id"), "1\n");
        assert_eq!(Meters::at(&root).kind(), Kind::Plugged { case: Case::Server });
        std::fs::remove_dir_all(root.join("sys/devices/system/cpu")).unwrap();
        write(root.join("sys/class/hwmon/hwmon2/name"), "power_meter\n");
        write(root.join("sys/class/hwmon/hwmon2/power1_average"), "143000000\n");
        let read = Meters::at(&root).read(None, None);
        assert_eq!((read.whole, read.battery), (Some(143.0), None));
        let kind = |model: &str| {
            write(root.join("proc/device-tree/model"), model);
            Meters::at(&root).kind()
        };
        assert_eq!(kind("Raspberry Pi 4 Model B Rev 1.4\0"), Kind::Board { idle: 3.0, full: 6.0 });
        assert_eq!(kind("Raspberry Pi 3 Model B Rev 1.2\0"), Kind::Board { idle: 1.5, full: 4.3 });
        for other in ["Raspberry Pi 3 Model B Plus Rev 1.3\0", "Raspberry Pi 5 Model B Rev 1.0\0", "Pine64 RockPro64"] {
            assert_eq!(kind(other), Kind::Plugged { case: Case::Usual });
        }
        let _ = std::fs::remove_dir_all(&root);
    }

    /// A real computer with the same battery and disks has its figure, a virtual machine has none.
    #[test]
    fn a_virtual_machine_is_known_by_what_the_system_says() {
        let says = [
            ("proc/cpuinfo", "processor\t: 0\nflags\t\t: fpu vme hypervisor lahf_lm\n"),
            ("proc/sys/kernel/osrelease", "6.6.87.2-microsoft-standard-WSL2\n"),
            ("proc/device-tree/hypervisor/compatible", "linux,kvm\0"),
            ("sys/class/dmi/id/product_name", "Virtual Machine\n"),
            ("sys/class/dmi/id/sys_vendor", "QEMU\n"),
        ];
        for (path, what) in says {
            let root = tree("guest");
            write(root.join("sys/class/power_supply/BAT0/type"), "Battery\n");
            write(root.join("proc/cpuinfo"), "processor\t: 0\nmodel name\t: a hypervisor\nflags\t\t: fpu vme vmx lahf_lm\n");
            write(root.join("proc/sys/kernel/osrelease"), "6.12.41+deb13-amd64\n");
            write(root.join("sys/class/dmi/id/sys_vendor"), "Microsoft Corporation\n");
            write(root.join("sys/class/dmi/id/product_name"), "Surface Pro 9\n");
            assert_eq!(Meters::at(&root).kind(), Kind::Laptop);
            write(root.join(path), what);
            assert_eq!(Meters::at(&root).kind(), Kind::Guest, "{path}");
            let _ = std::fs::remove_dir_all(&root);
        }
    }

    #[test]
    fn a_mini_pc_and_an_all_in_one_are_known_by_their_case() {
        let root = tree("mini");
        for (case, is) in [("35\n", Case::Mini), ("13\n", Case::AllInOne), ("3\n", Case::Usual), ("2\n", Case::Usual), ("\n", Case::Usual)] {
            write(root.join("sys/class/dmi/id/chassis_type"), case);
            assert_eq!(Meters::at(&root).kind(), Kind::Plugged { case: is });
        }
        let _ = std::fs::remove_dir_all(&root);
    }

    /// The clock goes on in a sleep, as the one does by which the system says how long it has been up.
    #[test]
    fn the_clock_goes_on_in_a_sleep() {
        let up: f64 = std::fs::read_to_string("/proc/uptime").unwrap().split(' ').next().unwrap().parse().unwrap();
        assert!((clock() - up).abs() < 5.0, "{} and {up}", clock());
    }

    /// Where nothing says anything there is no figure.
    #[test]
    fn nothing_to_read_is_no_figure() {
        let root = tree("nothing");
        let mut meters = Meters::at(&root);
        let read = meters.read(None, Some(50.0));
        assert_eq!(Estimate::new(meters.kind(), Default::default()).second(&read, 1.0), None);
        assert_eq!(From::ALL.len(), 4);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    #[ignore = "reads this machine; run with --ignored --nocapture"]
    fn live_power() {
        let mut meters = Meters::open();
        for _ in 0..3 {
            println!("{:?} {:?}", meters.kind(), meters.read(None, Some(10.0)));
            std::thread::sleep(std::time::Duration::from_secs(1));
        }
    }
}
