use crate::aside::Aside;
use crate::counters::Counters;
use std::collections::VecDeque;
use std::ffi::c_void;
use std::time::Instant;
use windows::core::{s, w};
use windows::Win32::Foundation::{FILETIME, HMODULE};
use windows::Win32::NetworkManagement::IpHelper::{FreeMibTable, GetIfTable2, MIB_IF_ROW2, MIB_IF_TABLE2};
use windows::Win32::NetworkManagement::Ndis::IfOperStatusUp;
use windows::Win32::System::LibraryLoader::{
    GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32,
};
use windows::Win32::System::ProcessStatus::{GetPerformanceInfo, PERFORMANCE_INFORMATION};
use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows::Win32::System::Threading::GetSystemTimes;

const HISTORY: usize = 240;
const SLOWDOWN: u32 = 1;

#[derive(Clone, Default)]
pub struct Track {
    pub values: VecDeque<Option<f64>>,
    pub peak: Option<f64>,
}

impl Track {
    pub fn push(&mut self, v: Option<f64>) {
        if let Some(x) = v {
            self.peak = Some(self.peak.map_or(x, |p| p.max(x)));
        }
        self.push_without_peak(v);
    }
    pub fn push_without_peak(&mut self, v: Option<f64>) {
        self.values.push_back(v);
        while self.values.len() > HISTORY {
            self.values.pop_front();
        }
    }
    pub fn last(&self) -> Option<f64> {
        self.values.back().copied().flatten()
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct CpuTimes {
    pub idle: u64,
    pub total: u64,
}

pub fn cpu_percent(prev: CpuTimes, cur: CpuTimes) -> Option<f64> {
    let total = cur.total.checked_sub(prev.total)?;
    let idle = cur.idle.checked_sub(prev.idle)?;
    if total == 0 {
        return None;
    }
    Some((100.0 * (1.0 - idle as f64 / total as f64)).clamp(0.0, 100.0))
}

pub fn read_cpu() -> Option<CpuTimes> {
    let (mut i, mut k, mut u) = (FILETIME::default(), FILETIME::default(), FILETIME::default());
    unsafe { GetSystemTimes(Some(&mut i), Some(&mut k), Some(&mut u)).ok()? };
    let n = |f: FILETIME| ((f.dwHighDateTime as u64) << 32) | f.dwLowDateTime as u64;
    Some(CpuTimes { idle: n(i), total: n(k) + n(u) })
}

#[derive(Clone, Copy)]
pub struct Memory {
    pub used: u64,
    pub total: u64,
}

impl Memory {
    pub fn percent(&self) -> f64 {
        if self.total == 0 {
            0.0
        } else {
            100.0 * self.used as f64 / self.total as f64
        }
    }
}

pub fn read_ram() -> Option<Memory> {
    let mut m = MEMORYSTATUSEX {
        dwLength: size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    unsafe { GlobalMemoryStatusEx(&mut m).ok()? };
    Some(Memory { used: m.ullTotalPhys - m.ullAvailPhys, total: m.ullTotalPhys })
}

/// Each connected adapter's byte counters, down and up, by the adapter's lasting id.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct NetBytes(pub Vec<(u64, u64, u64)>);

/// Visits every network adapter that is real, not made by software, and connected.
pub fn each_adapter(mut visit: impl FnMut(&MIB_IF_ROW2)) -> Option<()> {
    each_connected(|r, real| {
        if real {
            visit(r);
        }
    })
}

/// Visits every connected network adapter, and says of each whether it is real or made by software, as a VPN's is.
pub fn each_connected(mut visit: impl FnMut(&MIB_IF_ROW2, bool)) -> Option<()> {
    let mut table: *mut MIB_IF_TABLE2 = std::ptr::null_mut();
    unsafe {
        if GetIfTable2(&mut table).is_err() || table.is_null() {
            return None;
        }
        let rows = std::slice::from_raw_parts((*table).Table.as_ptr(), (*table).NumEntries as usize);
        for r in rows {
            let flags = r.InterfaceAndOperStatusFlags._bitfield;
            let (hardware, filter) = (flags & 1 != 0, flags & 2 != 0);
            if !filter && r.OperStatus == IfOperStatusUp {
                visit(r, hardware);
            }
        }
        FreeMibTable(table as *const c_void);
    }
    Some(())
}

pub fn read_net() -> Option<NetBytes> {
    let mut each = NetBytes::default();
    each_adapter(|r| each.0.push((unsafe { r.InterfaceLuid.Value }, r.InOctets, r.OutOctets)))?;
    Some(each)
}

/// The same with the moment, read aside: the figures come from each adapter's driver.
pub fn net_aside() -> Aside<(), Option<(NetBytes, Instant)>> {
    Aside::each_second(|| |()| read_net().map(|n| (n, Instant::now())))
}

/// Bytes a second from two readings. Only adapters connected at both count: one that has just come back (a cable
/// pushed in, Wi-Fi after sleep) still holds the counts of its earlier life, so it starts from the second reading.
pub fn net_rate(prev: &NetBytes, cur: &NetBytes, seconds: f64) -> Option<(f64, f64)> {
    if seconds <= 0.0 {
        return None;
    }
    let (mut rx, mut tx) = (0u64, 0u64);
    for (id, r, t) in &cur.0 {
        if let Some((_, r0, t0)) = prev.0.iter().find(|p| p.0 == *id) {
            if r >= r0 && t >= t0 {
                rx += r - r0;
                tx += t - t0;
            }
        }
    }
    Some((rx as f64 / seconds, tx as f64 / seconds))
}

type Device = *mut c_void;
type RawFn = unsafe extern "system" fn() -> isize;
type InitFn = unsafe extern "C" fn() -> i32;
type ByIndexFn = unsafe extern "C" fn(u32, *mut Device) -> i32;
type UtilizationFn = unsafe extern "C" fn(Device, *mut Utilization) -> i32;
type TemperatureFn = unsafe extern "C" fn(Device, u32, *mut u32) -> i32;
type LimitFn = unsafe extern "C" fn(Device, u32, *mut u32) -> i32;
type CountFn = unsafe extern "C" fn(*mut u32) -> i32;
type PowerFn = unsafe extern "C" fn(Device, *mut u32) -> i32;
type NameFn = unsafe extern "C" fn(Device, *mut u8, u32) -> i32;
type MemoryFn = unsafe extern "C" fn(Device, *mut NvMemory) -> i32;

#[repr(C)]
#[derive(Default)]
struct Utilization {
    gpu: u32,
    memory: u32,
}

#[repr(C)]
#[derive(Default)]
struct NvMemory {
    version: u32,
    total: u64,
    reserved: u64,
    free: u64,
    used: u64,
}

#[derive(Clone, Copy)]
pub struct Graphics {
    pub load: f64,
    pub memory: Memory,
    pub celsius: Option<f64>,
    pub limit: Option<f64>,
    /// Graphics built into the processor, whose heat is the processor's own.
    pub built_in: bool,
    /// What all the NVIDIA chips here draw together, in watts, if each says so. Another maker's is asked for apart (see
    /// power_read.rs).
    pub watts: Option<f64>,
}

pub fn read_processes() -> Option<u32> {
    let size = size_of::<PERFORMANCE_INFORMATION>() as u32;
    let mut info = PERFORMANCE_INFORMATION { cb: size, ..Default::default() };
    unsafe { GetPerformanceInfo(&mut info, size).ok()? };
    Some(info.ProcessCount)
}

pub enum Gpu {
    Nvidia(Nvidia),
    Other(Counters),
}

impl Gpu {
    pub fn open() -> Option<Gpu> {
        Nvidia::open().map(Gpu::Nvidia).or_else(|| Counters::open().map(Gpu::Other))
    }

    pub fn read(&self) -> Option<Graphics> {
        match self {
            Gpu::Nvidia(n) => n.read(),
            Gpu::Other(c) => c.read(),
        }
    }

    pub fn name(&self) -> Option<String> {
        match self {
            Gpu::Nvidia(n) => n.name.clone(),
            Gpu::Other(c) => c.name(),
        }
    }
}

/// The figures of the graphics chip, and its name when that is asked for.
pub type Chip = (Option<Graphics>, Option<Option<String>>);

/// The graphics chip, read aside, because its driver can hang. Asked with whether its meter is on, and whether the name is wanted.
pub fn graphics_aside() -> Aside<(bool, bool), Chip> {
    /// Windows can need some seconds before it has figures, above all just after sign-in, so it is looked for each second at
    /// first and then each minute.
    const QUICK_TRIES: u32 = 60;
    const RETRY: u32 = 60;
    Aside::each_second(|| {
        let (mut gpu, mut tries, mut wait): (Option<Gpu>, u32, u32) = (None, QUICK_TRIES, 0);
        move |(on, name): (bool, bool)| {
            if !on {
                (gpu, wait) = (None, 0);
                return (None, None);
            }
            let read = gpu.as_ref().and_then(|g| g.read());
            let name = gpu.as_ref().filter(|_| name && read.is_some()).map(|g| g.name());
            if read.is_none() {
                gpu = None;
                // After the reading: the counters need a second between two of them.
                if wait == 0 {
                    gpu = Gpu::open();
                    wait = if tries > 0 { 1 } else { RETRY };
                    tries = tries.saturating_sub(1);
                }
            }
            wait = wait.saturating_sub(1);
            (read, name)
        }
    })
}

pub struct Nvidia {
    device: Device,
    utilization: UtilizationFn,
    memory: MemoryFn,
    temperature: Option<TemperatureFn>,
    limit: Option<f64>,
    name: Option<String>,
    /// How to ask what a chip draws, and all the chips to ask.
    power: Option<(PowerFn, Vec<Device>)>,
}

impl Nvidia {
    fn open() -> Option<Nvidia> {
        unsafe {
            let lib: HMODULE = LoadLibraryExW(w!("nvml.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok()?;
            let init = std::mem::transmute::<RawFn, InitFn>(GetProcAddress(lib, s!("nvmlInit_v2"))?);
            let by_index = std::mem::transmute::<RawFn, ByIndexFn>(GetProcAddress(
                lib,
                s!("nvmlDeviceGetHandleByIndex_v2"),
            )?);
            let utilization = std::mem::transmute::<RawFn, UtilizationFn>(GetProcAddress(
                lib,
                s!("nvmlDeviceGetUtilizationRates"),
            )?);
            let memory = std::mem::transmute::<RawFn, MemoryFn>(GetProcAddress(
                lib,
                s!("nvmlDeviceGetMemoryInfo_v2"),
            )?);
            let temperature = GetProcAddress(lib, s!("nvmlDeviceGetTemperature"))
                .map(|f| std::mem::transmute::<RawFn, TemperatureFn>(f));
            if init() != 0 {
                return None;
            }
            let mut device: Device = std::ptr::null_mut();
            if by_index(0, &mut device) != 0 {
                return None;
            }
            let limit = GetProcAddress(lib, s!("nvmlDeviceGetTemperatureThreshold")).and_then(|f| {
                let threshold = std::mem::transmute::<RawFn, LimitFn>(f);
                let mut t = 0u32;
                (threshold(device, SLOWDOWN, &mut t) == 0).then_some(t as f64)
            });
            let limit = limit.and_then(crate::heat::sane_limit);
            let name = GetProcAddress(lib, s!("nvmlDeviceGetName")).and_then(|f| {
                let read = std::mem::transmute::<RawFn, NameFn>(f);
                let mut text = [0u8; 96];
                let read = read(device, text.as_mut_ptr(), text.len() as u32) == 0;
                read.then(|| String::from_utf8_lossy(&text).trim_end_matches('\0').to_string())
            });
            let power = GetProcAddress(lib, s!("nvmlDeviceGetPowerUsage")).zip(GetProcAddress(lib, s!("nvmlDeviceGetCount_v2"))).and_then(|(power, count)| {
                let count = std::mem::transmute::<RawFn, CountFn>(count);
                let mut there = 0u32;
                let handle = |i| {
                    let mut device: Device = std::ptr::null_mut();
                    (by_index(i, &mut device) == 0).then_some(device)
                };
                (count(&mut there) == 0).then_some(())?;
                Some((std::mem::transmute::<RawFn, PowerFn>(power), (0..there).map(handle).collect::<Option<Vec<_>>>()?))
            });
            Some(Nvidia { device, utilization, memory, temperature, limit, name, power })
        }
    }

    fn read(&self) -> Option<Graphics> {
        let mut u = Utilization::default();
        let mut m = NvMemory { version: size_of::<NvMemory>() as u32 | (2 << 24), ..Default::default() };
        unsafe {
            if (self.utilization)(self.device, &mut u) != 0 || (self.memory)(self.device, &mut m) != 0 {
                return None;
            }
        }
        let celsius = self.temperature.and_then(|read| {
            let mut t = 0u32;
            (unsafe { read(self.device, 0, &mut t) } == 0).then_some(t as f64)
        });
        Some(Graphics { load: u.gpu as f64, memory: Memory { used: m.used, total: m.total }, celsius, limit: self.limit, built_in: false, watts: self.watts() })
    }

    /// The driver answers in milliwatts.
    fn watts(&self) -> Option<f64> {
        let (ask, chips) = self.power.as_ref()?;
        let each = chips.iter().map(|chip| {
            let mut mw = 0u32;
            (unsafe { ask(*chip, &mut mw) } == 0).then_some(mw as f64 / 1000.0)
        });
        each.sum()
    }
}

pub fn fmt_rate(bytes_per_second: f64) -> String {
    let mut v = bytes_per_second;
    for unit in ["B/s", "KB/s", "MB/s"] {
        if v < 999.5 {
            return if v < 9.95 && unit != "B/s" {
                format!("{v:.1} {unit}")
            } else {
                format!("{v:.0} {unit}")
            };
        }
        v /= 1024.0;
    }
    format!("{v:.1} GB/s")
}

pub fn fmt_total(bytes: u64) -> String {
    crate::drives::written(bytes)
}

#[cfg(test)]
pub fn fmt_gb(m: Memory) -> String {
    let gb = |b: u64| b as f64 / (1u64 << 30) as f64;
    if m.total == 0 {
        return format!("{:.1} GB", gb(m.used));
    }
    format!("{:.1}/{:.1} GB", gb(m.used), gb(m.total))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn cpu_is_busy_share_of_the_interval() {
        let a = CpuTimes { idle: 100, total: 200 };
        assert_eq!(cpu_percent(a, CpuTimes { idle: 150, total: 400 }), Some(75.0));
        assert_eq!(cpu_percent(a, a), None);
        assert_eq!(cpu_percent(a, CpuTimes { idle: 50, total: 300 }), None);
    }

    #[test]
    fn a_counter_that_went_backwards_gives_no_rate() {
        let a = NetBytes(vec![(1, 1000, 1000)]);
        assert_eq!(net_rate(&a, &NetBytes(vec![(1, 3000, 1500)]), 2.0), Some((1000.0, 250.0)));
        assert_eq!(net_rate(&a, &NetBytes(vec![(1, 10, 1500)]), 1.0), Some((0.0, 0.0)));
        assert_eq!(net_rate(&a, &a, 0.0), None);
    }

    /// The same fault as on Linux: an adapter that comes back keeps its counters; its earlier
    /// life must not be counted as one second's traffic.
    #[test]
    fn an_adapter_coming_back_is_not_counted_whole() {
        let before = NetBytes(vec![(1, 1_000_000, 500_000)]);
        let back = NetBytes(vec![(1, 1_100_000, 550_000), (2, 400_000_000_000, 90_000_000_000)]);
        assert_eq!(net_rate(&before, &back, 1.0), Some((100_000.0, 50_000.0)));
        let later = NetBytes(vec![(1, 1_200_000, 600_000), (2, 400_000_001_000, 90_000_000_500)]);
        assert_eq!(net_rate(&back, &later, 1.0), Some((101_000.0, 50_500.0)));
    }

    #[test]
    #[ignore = "reads this machine; run with --ignored --nocapture"]
    fn live_readings() {
        let n = read_net().unwrap();
        println!("net {:?}", n.0);
        println!("ram {}", fmt_gb(read_ram().unwrap()));
        match Gpu::open().and_then(|g| g.read()) {
            Some(g) => println!("gpu {}% {} MiB used {:?} C limit {:?}", g.load, g.memory.used >> 20, g.celsius, g.limit),
            None => println!("gpu: no reading"),
        }
    }

    /// The readings that go through a thread of their own beside the same ones asked straight: each second for a minute, both
    /// are there, they agree, and no question takes longer than its time.
    #[test]
    #[ignore = "reads this machine for a minute; run with --ignored --nocapture"]
    fn live_readings_aside_agree_with_straight_ones() {
        let (mut chip, mut nets, mut zones, mut rooms) = (graphics_aside(), net_aside(), crate::heat::zones_aside(60), crate::drives::rooms());
        let (own_chip, mut own_zones) = (Gpu::open(), crate::heat::Zones::open());
        // Asked for, by this thread and by theirs; and the farthest that two answers lay apart.
        let mut there = [[0u32; 2]; 4];
        let mut apart = [0f64; 4];
        let mut longest = Duration::ZERO;
        let mut count = |k: usize, aside: Option<f64>, own: Option<f64>| {
            there[k][0] += aside.is_some() as u32;
            there[k][1] += own.is_some() as u32;
            if let Some((a, b)) = aside.zip(own) {
                apart[k] = f64::max(apart[k], (a - b).abs());
            }
        };
        for _ in 0..60 {
            let began = Instant::now();
            let graphics = chip.ask((true, false)).and_then(|c| c.0);
            let net = nets.ask(()).flatten();
            let heat = zones.ask(()).flatten();
            let room = rooms.ask("C:\\").flatten();
            longest = longest.max(began.elapsed());
            count(0, graphics.map(|g| g.memory.total as f64), own_chip.as_ref().and_then(|g| g.read()).map(|g| g.memory.total as f64));
            let sum = |n: &NetBytes| n.0.iter().map(|e| (e.1 + e.2) as f64).sum::<f64>();
            count(1, net.map(|n| sum(&n.0)), read_net().as_ref().map(sum));
            count(2, heat, own_zones.as_mut().and_then(|z| z.read()));
            count(3, room.map(|r| r.0 as f64), crate::drives::room_now("C:\\").map(|r| r.0 as f64));
            std::thread::sleep(Duration::from_secs(1).saturating_sub(began.elapsed()));
        }
        for (k, name) in ["GPU memory", "Net bytes", "zone heat", "drive C:"].iter().enumerate() {
            println!("{name}: aside {} of 60, straight {} of 60, at most {} apart", there[k][0], there[k][1], apart[k]);
            assert!(there[k][0] + 3 >= there[k][1], "{name}");
        }
        println!("the longest second of questions took {longest:?}; stuck: {}", crate::aside::stuck());
        assert!(apart[0] == 0.0 && apart[3] == 0.0 && !crate::aside::stuck());
    }

    #[test]
    fn rates_stay_short() {
        assert_eq!(fmt_rate(0.0), "0 B/s");
        assert_eq!(fmt_rate(1536.0), "1.5 KB/s");
        assert_eq!(fmt_rate(1023.0 * 1024.0), "1.0 MB/s");
        assert_eq!(fmt_rate(250.0 * 1024.0 * 1024.0), "250 MB/s");
    }

    #[test]
    fn a_missing_reading_is_kept_as_a_gap_and_does_not_move_the_peak() {
        let mut t = Track::default();
        t.push(Some(5.0));
        t.push_without_peak(Some(90.0));
        t.push(None);
        assert_eq!((t.last(), t.peak, t.values.len()), (None, Some(5.0), 3));
    }
}
