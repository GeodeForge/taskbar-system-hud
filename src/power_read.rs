//! What Windows lets any account read of a computer's power: the processor's own energy meters by the performance
//! counters (Energy Meter), the graphics chips by their makers' drivers, and the battery. power.rs makes the sum.

use crate::amd::Graphics as AmdGraphics;
use crate::heat::Capacity;
use crate::power::{virtual_name, Card, Case, Given, Kind, Read};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use windows::core::{w, PCWSTR};
use windows::Win32::System::Performance::*;

/// How often the graphics chips are counted again, in readings: a box with one can be plugged in or out.
const COUNT_CARDS: u32 = 60;
/// Less memory of its own than this and a chip is no graphics card.
const CARD_MEMORY: u64 = 256 << 20;
/// A battery that has not told of its draw for this long says nothing.
const STALE: Duration = Duration::from_secs(12);

/// What the battery says while nothing else feeds the laptop, as more.rs last read it.
static BATTERY: Mutex<Option<(Given, Instant)>> = Mutex::new(None);

/// Taken in with each reading of the battery: its rate in milliwatts, which is below nothing while it is used, what is left
/// in it and what it holds when full, in milliwatt-hours, and whether the laptop is plugged in.
pub fn battery_gives(rate: Option<f64>, left: f64, full: f64, plugged: bool) {
    *BATTERY.lock().unwrap() = given(rate, left, full, plugged).map(|g| (g, Instant::now()));
}

/// While it is plugged in a battery's rate is what charges it, or what a weak charger leaves to it: neither is what the
/// computer draws. A battery may count in another unit, such as milliampere-hours, and no computer with Windows has one
/// that holds less than ten watt-hours, so a lower figure is in one.
fn given(rate: Option<f64>, left: f64, full: f64, plugged: bool) -> Option<Given> {
    (!plugged && full >= 10_000.0).then(|| Given { rate: rate.filter(|r| *r < 0.0).map(|r| -r / 1000.0), left: Some(left / 1000.0) })
}

pub struct Meters {
    energy: Option<Energy>,
    amd: Option<AmdGraphics>,
    cards: Vec<Maker>,
    round: u32,
}

/// Whose driver tells what a chip draws.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Maker {
    Nvidia,
    Amd,
    Other,
}

/// Seconds by a clock that nobody sets and that goes on while the computer sleeps, as Windows' own steady one does.
pub fn clock() -> f64 {
    static START: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_secs_f64()
}

impl Meters {
    pub fn open() -> Meters {
        Meters { energy: Energy::open(), amd: None, cards: Vec::new(), round: 0 }
    }

    pub fn kind(&self) -> Kind {
        use windows::Win32::System::Power::{PlatformRoleMobile, PlatformRoleSlate, PowerDeterminePlatformRoleEx, POWER_PLATFORM_ROLE_V2};
        let about = Firmware::read().unwrap_or_default();
        if hypervisor_above() || virtual_name(&about.maker, &about.name) {
            return Kind::Guest;
        }
        let role = unsafe { PowerDeterminePlatformRoleEx(POWER_PLATFORM_ROLE_V2) };
        if role == PlatformRoleMobile || role == PlatformRoleSlate {
            Kind::Laptop
        } else {
            Kind::Plugged { case: Case::of(about.case, about.processors) }
        }
    }

    /// Takes in which separate graphics cards there are. False if Windows gave no adapter at all, as it may for a moment while a
    /// remote session begins or ends: its software one is always there. The cards then stay, and are counted again at once.
    fn count(&mut self, all: &[Capacity]) -> bool {
        if all.is_empty() && !self.cards.is_empty() {
            return false;
        }
        self.cards = all.iter().filter(|c| c.chip && !c.built_in && c.own >= CARD_MEMORY).map(|c| maker(c.name.as_deref())).collect();
        true
    }

    pub fn read(&mut self, nvidia: Option<f64>, load: Option<f64>) -> Read {
        if self.round % COUNT_CARDS == 0 {
            if !self.count(&crate::heat::capacities()) {
                self.round = self.round.wrapping_sub(1);
            }
            self.amd = if self.cards.contains(&Maker::Amd) { self.amd.take().or_else(AmdGraphics::open) } else { None };
        }
        self.round = self.round.wrapping_add(1);
        let amd = self.amd.as_ref().and_then(|a| a.watts());
        let battery = BATTERY.lock().unwrap().filter(|(_, at)| at.elapsed() < STALE).map(|b| b.0);
        Read { whole: None, battery, processor: self.energy.as_ref().and_then(Energy::watts), card: sum(&self.cards, nvidia, amd), load, spinning: crate::drives::spinning(), asleep: 0 }
    }
}

/// Whether Windows runs in a virtual machine, as the processor says. With Hyper-V or memory integrity on, a hypervisor is
/// there on the real computer too, under Windows itself. Windows then has the right to make virtual machines, which one that
/// runs in a virtual machine has only if Hyper-V is on in there as well; that one is known by its name (virtual_name).
#[cfg(target_arch = "x86_64")]
fn hypervisor_above() -> bool {
    use std::arch::x86_64::__cpuid;
    let present = __cpuid(1).ecx >> 31 == 1;
    present && {
        let who = __cpuid(0x4000_0000);
        let named: Vec<u8> = [who.ebx, who.ecx, who.edx].iter().flat_map(|r| r.to_le_bytes()).collect();
        let rights = if who.eax >= 0x4000_0003 { __cpuid(0x4000_0003).ebx } else { 0 };
        above(&named, rights)
    }
}

/// On ARM no program may ask the processor, so the name alone tells.
#[cfg(not(target_arch = "x86_64"))]
fn hypervisor_above() -> bool {
    false
}

/// By the name of the hypervisor that is there, and what it lets this Windows do: the lowest bit is "create partitions".
#[cfg_attr(not(target_arch = "x86_64"), allow(dead_code))]
fn above(named: &[u8], rights: u32) -> bool {
    named != b"Microsoft Hv" || rights & 1 == 0
}

/// What the maker wrote into the computer about it (SMBIOS), which any account may read.
#[derive(Default, PartialEq, Debug)]
struct Firmware {
    maker: String,
    name: String,
    case: u8,
    /// The sockets with a processor in them.
    processors: usize,
}

impl Firmware {
    fn read() -> Option<Firmware> {
        use windows::Win32::System::SystemInformation::{GetSystemFirmwareTable, FIRMWARE_TABLE_PROVIDER};
        let kind = FIRMWARE_TABLE_PROVIDER(u32::from_be_bytes(*b"RSMB"));
        let mut table = vec![0; unsafe { GetSystemFirmwareTable(kind, 0, None) } as usize];
        let length = unsafe { GetSystemFirmwareTable(kind, 0, Some(&mut table)) } as usize;
        // Eight bytes of Windows' own come first.
        Some(Firmware::of(table.get(8..length)?))
    }

    /// Goes through the structures: a type, its length and its figures, then its texts, each ended by a zero and all of them
    /// by one more.
    fn of(mut table: &[u8]) -> Firmware {
        let mut found = Firmware::default();
        while let Some(figures) = table.get(1).and_then(|length| table.get(..*length as usize)).filter(|f| f.len() >= 4) {
            let texts = &table[figures.len()..];
            let Some(end) = texts.windows(2).position(|w| w == [0, 0]) else { break };
            let text = |at: usize| {
                let number = figures.get(at).copied().unwrap_or(0) as usize;
                let text = number.checked_sub(1).and_then(|n| texts[..end].split(|b| *b == 0).nth(n));
                String::from_utf8_lossy(text.unwrap_or_default()).trim().to_string()
            };
            match figures[0] {
                1 if found.name.is_empty() => (found.maker, found.name) = (text(4), text(5)),
                // A central processor, and the bit that says its socket is not empty.
                4 if figures.get(5) == Some(&3) && figures.get(0x18).is_some_and(|s| s & 0x40 != 0) => found.processors += 1,
                3 if found.case == 0 => found.case = figures.get(5).copied().unwrap_or(0),
                _ => {}
            }
            table = &texts[end + 2..];
        }
        found
    }
}

fn maker(name: Option<&str>) -> Maker {
    let name = name.unwrap_or_default().to_uppercase();
    match () {
        _ if name.contains("NVIDIA") => Maker::Nvidia,
        _ if name.contains("AMD") || name.contains("RADEON") => Maker::Amd,
        _ => Maker::Other,
    }
}

/// What the separate graphics chips draw together, if each of them says so. NVIDIA's driver tells of all of its own; of
/// AMD's only one is known, since it names one card several times and does not say which are the same.
fn sum(cards: &[Maker], nvidia: Option<f64>, amd: Option<f64>) -> Card {
    if cards.is_empty() {
        return Card::None;
    }
    let amd = amd.filter(|_| cards.iter().filter(|c| **c == Maker::Amd).count() == 1);
    let mut total = 0.0;
    for (maker, watts) in [(Maker::Nvidia, nvidia), (Maker::Amd, amd), (Maker::Other, None)] {
        if cards.contains(&maker) {
            let Some(watts) = watts else { return Card::Unread };
            total += watts;
        }
    }
    Card::Watts(total)
}

/// The processor's own meters, as Windows passes them on, in milliwatts since the reading before.
struct Energy {
    query: PDH_HQUERY,
    power: PDH_HCOUNTER,
}

impl Energy {
    fn open() -> Option<Energy> {
        unsafe {
            let mut query = PDH_HQUERY::default();
            if PdhOpenQueryW(PCWSTR::null(), 0, &mut query) != 0 {
                return None;
            }
            // Where a computer has none, the counter is there all the same and has nothing in it.
            let mut e = Energy { query, power: PDH_HCOUNTER::default() };
            (PdhAddEnglishCounterW(query, w!("\\Energy Meter(*)\\Power"), 0, &mut e.power) == 0).then_some(())?;
            PdhCollectQueryData(query);
            Some(e)
        }
    }

    fn watts(&self) -> Option<f64> {
        if unsafe { PdhCollectQueryData(self.query) } != 0 {
            return None;
        }
        processor(&crate::counters::values(self.power)?)
    }
}

impl Drop for Energy {
    fn drop(&mut self) {
        unsafe {
            PdhCloseQuery(self.query);
        }
    }
}

/// The packages and the memory, in watts. The cores (pp0) and the graphics built in (pp1) are inside the package, and
/// the total adds them once more, so neither is counted. None without a package.
fn processor(readings: &[(String, f64)]) -> Option<f64> {
    let of = |end: &str| {
        let all: Vec<f64> = readings.iter().filter(|(n, v)| n.to_lowercase().ends_with(end) && v.is_finite() && *v > 0.0).map(|r| r.1).collect();
        (!all.is_empty()).then(|| all.iter().sum::<f64>() / 1000.0)
    };
    Some(of("_pkg")? + of("_dram").unwrap_or(0.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// As one laptop gave them.
    #[test]
    fn the_package_and_the_memory_are_counted_and_what_is_inside_them_is_not() {
        let r = |n: &str, v: f64| (n.to_string(), v);
        let mut all = vec![
            r("RAPL_Package0_DRAM", 3401.4),
            r("RAPL_Package0_PKG", 33031.4),
            r("RAPL_Package0_PP0", 25119.5),
            r("RAPL_Package0_PP1", 0.0),
            r("_Total", 61552.3),
        ];
        assert!((processor(&all).unwrap() - 36.4328).abs() < 1e-6);
        // Two processors in one computer.
        all.push(r("RAPL_Package1_PKG", 20000.0));
        assert!((processor(&all).unwrap() - 56.4328).abs() < 1e-6);
        assert_eq!(processor(&all[2..5]), None);
        assert_eq!(processor(&[r("RAPL_Package0_PKG", 0.0)]), None);
        assert_eq!(processor(&[]), None);
    }

    #[test]
    fn a_card_that_says_nothing_is_not_left_out_unsaid() {
        use Maker::*;
        assert_eq!(sum(&[], None, None), Card::None);
        assert_eq!(sum(&[Nvidia], Some(14.0), None), Card::Watts(14.0));
        assert_eq!(sum(&[Nvidia], None, None), Card::Unread);
        assert_eq!(sum(&[Amd, Nvidia], Some(14.0), Some(30.0)), Card::Watts(44.0));
        assert_eq!(sum(&[Amd, Nvidia], Some(14.0), None), Card::Unread);
        assert_eq!((sum(&[Nvidia, Nvidia], Some(28.0), None), sum(&[Amd, Amd], None, Some(30.0))), (Card::Watts(28.0), Card::Unread));
        assert_eq!(sum(&[Nvidia, Other], Some(14.0), Some(30.0)), Card::Unread);
        assert_eq!([Some("NVIDIA GeForce RTX 3060"), Some("AMD Radeon RX 6600"), Some("Intel(R) Arc(TM) A770 Graphics"), None].map(maker), [Nvidia, Amd, Other, Other]);
    }

    /// A remote desktop, a screen that is shared and one on a USB cable come with an adapter that has no chip. It gives the
    /// memory of the real one as its own, so a laptop on remote desktop lost its figure. The first three are as that laptop gave
    /// them. A real card of a maker that nobody here knows is a card all the same, and so is one of which
    /// Windows does not say what it is.
    #[test]
    fn a_screen_without_a_chip_is_no_graphics_card() {
        let adapter = |name: Option<&str>, kind, own: u64| Capacity { luid: String::new(), own: own << 20, borrowed: 0, name: name.map(String::from), built_in: false, chip: crate::heat::is_chip(kind) };
        let remote = || adapter(None, Some(0b11_0100_0010), 7989);
        let software = || adapter(None, Some(0b1_0000_0101), 0);
        let nvidia = || adapter(Some("NVIDIA GeForce RTX 2070 Super with Max-Q Design"), Some(0b10_0011_0001_1011), 7989);
        let mut meters = Meters { energy: None, amd: None, cards: Vec::new(), round: 0 };
        let mut counted = |all: &[Capacity]| {
            meters.count(all);
            meters.cards.clone()
        };
        assert_eq!(counted(&[remote(), software(), nvidia()]), [Maker::Nvidia]);
        assert_eq!(counted(&[remote(), software()]), []);
        assert_eq!(counted(&[adapter(Some("A software one"), Some(0b101), 4096)]), []);
        assert_eq!(counted(&[adapter(Some("Example 9000"), Some(0b1011), 8192), software()]), [Maker::Other]);
        assert_eq!(counted(&[adapter(None, None, 8192)]), [Maker::Other]);
    }

    /// While a remote session begins or ends the adapters change, and Windows may give none of them for a moment. The cards
    /// that were there are not gone then, and they are counted again with the next reading.
    #[test]
    fn a_count_that_fails_takes_no_card_away() {
        let card = || Capacity { luid: String::new(), own: 8 << 30, borrowed: 0, name: Some("NVIDIA".into()), built_in: false, chip: true };
        let mut meters = Meters { energy: None, amd: None, cards: Vec::new(), round: 0 };
        assert!(meters.count(&[]), "a computer that never gave one is not asked again each second");
        assert!(meters.count(&[card()]) && !meters.count(&[]));
        assert_eq!(meters.cards, [Maker::Nvidia]);
        // The software one is always there, so a list with it alone is whole, and the card was pulled out.
        meters.count(&[Capacity { own: 0, name: None, ..card() }]);
        assert_eq!(meters.cards, []);
    }

    /// The real computer with Hyper-V or memory integrity on has a hypervisor under it, and keeps its figure.
    #[test]
    fn a_hypervisor_under_windows_is_not_one_above_it() {
        assert!(!above(b"Microsoft Hv", 0x2bb9ff) && above(b"Microsoft Hv", 0x2e7e));
        assert!([&b"VMwareVMware"[..], b"KVMKVMKVM\0\0\0", b"VBoxVBoxVBox"].iter().all(|n| above(n, 1)));
    }

    #[test]
    fn the_case_and_the_name_are_found_among_the_makers_figures() {
        let table = |case: u8| {
            let mut t = vec![0, 24, 0, 0];
            t.extend([1; 20]);
            t.extend(b"BIOS maker\0\0");
            t.extend([1, 8, 1, 0, 1, 2, 0, 0]);
            t.extend(b"Example Inc. \0Example 5\0\0");
            // One without texts has two zeros all the same.
            t.extend([32, 4, 9, 0, 0, 0]);
            t.extend([3, 9, 2, 0, 1, case, 0, 0, 0]);
            t.extend(b"Example Inc.\0\0");
            // A processor, an empty socket, and a processor that is not the central one.
            for (kind, status) in [(3, 0x41), (3, 0x00), (4, 0x41)] {
                let mut socket = [0; 0x1a];
                (socket[0], socket[1], socket[5], socket[0x18]) = (4, 0x1a, kind, status);
                t.extend(socket);
                t.extend([0, 0]);
            }
            t.extend([127, 4, 3, 0, 0, 0]);
            t
        };
        assert_eq!(Firmware::of(&table(35)), Firmware { maker: "Example Inc.".into(), name: "Example 5".into(), case: 35, processors: 1 });
        assert_eq!([35, 13, 3, 23].map(|c| Firmware::of(&table(c))).map(|f| Case::of(f.case, f.processors)), [Case::Mini, Case::AllInOne, Case::Usual, Case::Server]);
        let two = [table(3), table(3)].concat();
        assert_eq!(Firmware::of(&two).processors, 2);
        // Cut off anywhere, or made of nonsense, it gives what came before and never fails.
        for end in 0..table(35).len() {
            Firmware::of(&table(35)[..end]);
        }
        assert_eq!((Firmware::of(&[1, 0, 0, 0, 0]), Firmware::of(&[255; 40])), (Firmware::default(), Firmware::default()));
    }

    /// Charging a battery is not the computer's own draw.
    #[test]
    fn a_battery_counts_only_while_nothing_else_feeds_the_laptop() {
        let of = |rate, plugged| given(rate, 30_000.0, 48_000.0, plugged);
        assert_eq!(of(Some(-14_500.0), false), Some(Given { rate: Some(14.5), left: Some(30.0) }));
        assert_eq!((of(Some(-14_500.0), true), of(Some(45_000.0), true)), (None, None));
        for rate in [Some(45_000.0), Some(0.0), None] {
            assert_eq!(of(rate, false), Some(Given { rate: None, left: Some(30.0) }));
        }
        assert_eq!(given(Some(-900.0), 2_200.0, 3_100.0, false), None, "in milliampere-hours");
    }

    #[test]
    #[ignore = "reads this machine; run with --ignored --nocapture"]
    fn live_power() {
        let mut meters = Meters::open();
        let gpu = crate::sample::Gpu::open();
        let mut estimate = crate::power::Estimate::new(meters.kind(), Default::default());
        println!("{:?}, {:?}, in a virtual machine: {}", meters.kind(), Firmware::read().map(|f| (f.case, f.processors)), hypervisor_above());
        for _ in 0..5 {
            std::thread::sleep(Duration::from_secs(1));
            let at = Instant::now();
            let read = meters.read(gpu.as_ref().and_then(|g| g.read()).and_then(|g| g.watts), None);
            println!("{read:?} in {:.1} ms, {:?}: {:?}", at.elapsed().as_secs_f64() * 1000.0, meters.cards, estimate.second(&read, 1.0));
        }
    }
}
