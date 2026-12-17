use crate::counters::Counters;
use std::collections::VecDeque;
use std::ffi::c_void;
use windows::core::{s, w};
use windows::Win32::Foundation::{FILETIME, HMODULE};
use windows::Win32::NetworkManagement::IpHelper::{FreeMibTable, GetIfTable2, MIB_IF_TABLE2};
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

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct NetBytes {
    pub rx: u64,
    pub tx: u64,
}

pub fn read_net() -> Option<NetBytes> {
    let mut table: *mut MIB_IF_TABLE2 = std::ptr::null_mut();
    unsafe {
        if GetIfTable2(&mut table).is_err() || table.is_null() {
            return None;
        }
        let rows = std::slice::from_raw_parts((*table).Table.as_ptr(), (*table).NumEntries as usize);
        let mut sum = NetBytes { rx: 0, tx: 0 };
        for r in rows {
            let flags = r.InterfaceAndOperStatusFlags._bitfield;
            let (hardware, filter) = (flags & 1 != 0, flags & 2 != 0);
            if hardware && !filter && r.OperStatus == IfOperStatusUp {
                sum.rx += r.InOctets;
                sum.tx += r.OutOctets;
            }
        }
        FreeMibTable(table as *const c_void);
        Some(sum)
    }
}

pub fn net_rate(prev: NetBytes, cur: NetBytes, seconds: f64) -> Option<(f64, f64)> {
    if seconds <= 0.0 {
        return None;
    }
    let rx = cur.rx.checked_sub(prev.rx)?;
    let tx = cur.tx.checked_sub(prev.tx)?;
    Some((rx as f64 / seconds, tx as f64 / seconds))
}

type Device = *mut c_void;
type RawFn = unsafe extern "system" fn() -> isize;
type InitFn = unsafe extern "C" fn() -> i32;
type ByIndexFn = unsafe extern "C" fn(u32, *mut Device) -> i32;
type UtilizationFn = unsafe extern "C" fn(Device, *mut Utilization) -> i32;
type TemperatureFn = unsafe extern "C" fn(Device, u32, *mut u32) -> i32;
type LimitFn = unsafe extern "C" fn(Device, u32, *mut u32) -> i32;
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
}

pub struct Nvidia {
    device: Device,
    utilization: UtilizationFn,
    memory: MemoryFn,
    temperature: Option<TemperatureFn>,
    limit: Option<f64>,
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
            Some(Nvidia { device, utilization, memory, temperature, limit })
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
        Some(Graphics { load: u.gpu as f64, memory: Memory { used: m.used, total: m.total }, celsius, limit: self.limit })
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

    #[test]
    fn cpu_is_busy_share_of_the_interval() {
        let a = CpuTimes { idle: 100, total: 200 };
        assert_eq!(cpu_percent(a, CpuTimes { idle: 150, total: 400 }), Some(75.0));
        assert_eq!(cpu_percent(a, a), None);
        assert_eq!(cpu_percent(a, CpuTimes { idle: 50, total: 300 }), None);
    }

    #[test]
    fn a_counter_that_went_backwards_gives_no_rate() {
        let a = NetBytes { rx: 1000, tx: 1000 };
        assert_eq!(net_rate(a, NetBytes { rx: 3000, tx: 1500 }, 2.0), Some((1000.0, 250.0)));
        assert_eq!(net_rate(a, NetBytes { rx: 10, tx: 1500 }, 1.0), None);
        assert_eq!(net_rate(a, a, 0.0), None);
    }

    #[test]
    #[ignore = "reads this machine; run with --ignored --nocapture"]
    fn live_readings() {
        let n = read_net().unwrap();
        println!("net rx {} tx {}", n.rx, n.tx);
        println!("ram {}", fmt_gb(read_ram().unwrap()));
        match Gpu::open().and_then(|g| g.read()) {
            Some(g) => println!("gpu {}% {} MiB used {:?} C limit {:?}", g.load, g.memory.used >> 20, g.celsius, g.limit),
            None => println!("gpu: no reading"),
        }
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
