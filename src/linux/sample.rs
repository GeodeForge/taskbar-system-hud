//! The readings on Linux, once a second: processor use from /proc/stat, memory from /proc/meminfo, network traffic
//! from the counters of the connected hardware in /sys/class/net, and the processor's temperature from the kernel's
//! hardware monitors in /sys/class/hwmon. The graphics processor, if there is one, is read by gpu.rs.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Instant;

/// Total and in-use bytes of memory.
/// How many processes are running: the numbered folders in /proc.
pub fn processes() -> Option<f64> {
    let entries = std::fs::read_dir("/proc").ok()?;
    let count = entries.flatten().filter(|e| e.file_name().to_str().is_some_and(|n| n.bytes().all(|b| b.is_ascii_digit()))).count();
    (count > 0).then_some(count as f64)
}

pub fn memory() -> Option<(u64, u64)> {
    memory_in(&std::fs::read_to_string("/proc/meminfo").ok()?)
}

fn memory_in(meminfo: &str) -> Option<(u64, u64)> {
    let kib = |key: &str| {
        meminfo.lines().find_map(|l| {
            let rest = l.strip_prefix(key)?.strip_prefix(':')?;
            rest.split_whitespace().next()?.parse::<u64>().ok()
        })
    };
    let total = kib("MemTotal")?;
    let available = kib("MemAvailable")?;
    (total > 0).then(|| (total * 1024, total.saturating_sub(available) * 1024))
}

/// Busy and all time of the processor, in the kernel's ticks, since start-up.
fn cpu_times(stat: &str) -> Option<(u64, u64)> {
    let line = stat.lines().find(|l| l.starts_with("cpu "))?;
    let n: Vec<u64> = line.split_whitespace().skip(1).filter_map(|v| v.parse().ok()).collect();
    if n.len() < 4 {
        return None;
    }
    // user nice system idle iowait irq softirq steal; guest time is already inside user and nice.
    let all: u64 = n.iter().take(8).sum();
    let idle = n[3] + n.get(4).copied().unwrap_or(0);
    Some((all - idle, all))
}

fn share(before: (u64, u64), after: (u64, u64)) -> Option<f64> {
    let busy = after.0.checked_sub(before.0)?;
    let all = after.1.checked_sub(before.1)?;
    (all > 0).then(|| (busy as f64 * 100.0 / all as f64).clamp(0.0, 100.0))
}

fn read_number(path: &Path) -> Option<u64> {
    std::fs::read_to_string(path).ok()?.trim().parse().ok()
}

/// Where the processor's temperature is, if the kernel shows it: Intel's package sensor, AMD's control temperature,
/// or a board's own thermal sensor.
fn cpu_sensor(root: &Path) -> Option<PathBuf> {
    let mut found: Vec<(u8, PathBuf)> = Vec::new();
    for entry in std::fs::read_dir(root).ok()?.flatten() {
        let dir = entry.path();
        let name = std::fs::read_to_string(dir.join("name")).unwrap_or_default();
        let rank = match name.trim() {
            "coretemp" => 0,
            "k10temp" | "zenpower" => 0,
            "cpu_thermal" | "cpu-thermal" | "soc_thermal" => 1,
            _ => continue,
        };
        // The labelled package or control sensor if there is one, otherwise the first.
        let mut best = None;
        for i in 1..=64 {
            let input = dir.join(format!("temp{i}_input"));
            if !input.exists() {
                continue;
            }
            let label = std::fs::read_to_string(dir.join(format!("temp{i}_label"))).unwrap_or_default();
            let label = label.trim();
            if label.starts_with("Package") || label == "Tctl" || label == "Tdie" {
                best = Some(input);
                break;
            }
            best.get_or_insert(input);
        }
        if let Some(best) = best {
            found.push((rank, best));
        }
    }
    found.sort();
    found.into_iter().next().map(|f| f.1)
}

pub struct Sampler {
    cpu: Option<(u64, u64)>,
    /// Each link's byte counters, down and up, at the last reading.
    net: Option<(HashMap<String, (u64, u64)>, Instant)>,
    sensor: Option<PathBuf>,
    pub net_root: PathBuf,
    gpu: Option<super::gpu::Gpu>,
    gpu_looked: Option<Instant>,
}

#[derive(Clone, Copy, Default, Debug)]
pub struct Now {
    pub cpu: Option<f64>,
    pub ram: Option<f64>,
    pub ram_bytes: Option<(u64, u64)>,
    pub cpu_heat: Option<f64>,
    /// Bytes a second, down and up.
    pub net: Option<(f64, f64)>,
    pub gpu: Option<super::gpu::GpuNow>,
    /// How many processes are running: the numbered folders in /proc.
    pub processes: Option<u32>,
    /// The connection's top download speed, while its check is on.
    pub top: Option<f64>,
}

/// The processes in a /proc folder: the folders named only with digits.
pub fn processes_in(proc: &Path) -> Option<u32> {
    let entries = std::fs::read_dir(proc).ok()?;
    let count = entries.flatten().filter(|e| e.file_name().to_str().is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))).count();
    (count > 0).then_some(count as u32)
}

impl Sampler {
    pub fn new() -> Sampler {
        Sampler {
            cpu: None,
            net: None,
            sensor: cpu_sensor(Path::new("/sys/class/hwmon")),
            net_root: "/sys/class/net".into(),
            gpu: None,
            gpu_looked: None,
        }
    }

    /// The graphics processor's name, if one is read.
    pub fn gpu_name(&self) -> Option<String> {
        self.gpu.as_ref().map(|g| g.name.clone())
    }

    fn net_bytes(&self) -> HashMap<String, (u64, u64)> {
        let mut each = HashMap::new();
        for l in crate::detail::links_in(&self.net_root) {
            let at = self.net_root.join(&l.name).join("statistics");
            if let (Some(down), Some(up)) = (read_number(&at.join("rx_bytes")), read_number(&at.join("tx_bytes"))) {
                each.insert(l.name, (down, up));
            }
        }
        each
    }

    pub fn read(&mut self) -> Now {
        let mut now = Now::default();
        if let Some(times) = std::fs::read_to_string("/proc/stat").ok().as_deref().and_then(cpu_times) {
            now.cpu = self.cpu.and_then(|before| share(before, times));
            self.cpu = Some(times);
        }
        if let Some((total, used)) = memory() {
            now.ram = Some(used as f64 * 100.0 / total as f64);
            now.ram_bytes = Some((total, used));
        }
        now.processes = processes_in(Path::new("/proc"));
        now.cpu_heat = self.sensor.as_deref().and_then(read_number).map(|m| m as f64 / 1000.0).filter(|c| (-40.0..150.0).contains(c));
        let moment = Instant::now();
        // The graphics processor is looked for at the start and once a minute while none is found or it has stopped.
        if self.gpu.as_ref().is_some_and(|g| g.gone()) {
            self.gpu = None;
        }
        if self.gpu.is_none() && self.gpu_looked.is_none_or(|at| at.elapsed().as_secs() >= 60) {
            self.gpu = super::gpu::Gpu::find();
            self.gpu_looked = Some(Instant::now());
        }
        now.gpu = self.gpu.as_mut().and_then(|g| g.read());
        let each = self.net_bytes();
        if let Some((before, then)) = &self.net {
            let seconds = moment.duration_since(*then).as_secs_f64();
            if seconds > 0.2 {
                // Only links counted at both readings add to the sum. A link that has just come up (a cable pushed back
                // in, Wi-Fi after sleep) still holds the counts of its earlier life, so it starts from this reading.
                let mut sum = (0u64, 0u64);
                for (name, (down, up)) in &each {
                    if let Some((d0, u0)) = before.get(name) {
                        if down >= d0 && up >= u0 {
                            sum = (sum.0 + (down - d0), sum.1 + (up - u0));
                        }
                    }
                }
                now.net = Some((sum.0 as f64 / seconds, sum.1 as f64 / seconds));
            }
        }
        self.net = Some((each, moment));
        now
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A process is a folder in /proc named only with digits; the others there are not.
    #[test]
    fn processes_are_the_numbered_folders() {
        let root = std::env::temp_dir().join(format!("hud-proc-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        for name in ["1", "4021", "self", "sys", "12a"] {
            std::fs::create_dir_all(root.join(name)).unwrap();
        }
        assert_eq!(processes_in(&root), Some(2));
        let _ = std::fs::remove_dir_all(&root);
        assert_eq!(processes_in(&root), None);
        assert!(processes_in(Path::new("/proc")).is_some_and(|n| n > 0));
    }

    #[test]
    fn memory_in_use_is_what_is_not_available() {
        let m = "MemTotal:       16314552 kB\nMemFree:         1000000 kB\nMemAvailable:    8157276 kB\n";
        assert_eq!(memory_in(m), Some((16314552 * 1024, 8157276 * 1024)));
        assert_eq!(memory_in("MemTotal: 0 kB\nMemAvailable: 0 kB\n"), None);
        assert_eq!(memory_in("MemTotal: 5 kB\n"), None);
    }

    #[test]
    fn processor_use_comes_from_two_readings() {
        let a = cpu_times("cpu  100 0 100 700 100 0 0 0 0 0\ncpu0 1 2 3 4\n").unwrap();
        let b = cpu_times("cpu  150 0 150 750 150 0 0 0 0 0\n").unwrap();
        assert_eq!(a, (200, 1000));
        assert_eq!(share(a, b), Some(50.0));
        assert_eq!(share(b, a), None);
        assert_eq!(share(a, a), None);
        assert_eq!(cpu_times("cpu 1 2\n"), None);
    }

    /// A link that goes down and comes back keeps its counters; its earlier life must not be
    /// counted as one second's traffic.
    #[test]
    fn a_link_coming_back_is_not_counted_whole() {
        let root = std::env::temp_dir().join(format!("hud-net-back-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let set = |name: &str, state: &str, rx: u64, tx: u64| {
            let dir = root.join(name);
            std::fs::create_dir_all(dir.join("device")).unwrap();
            std::fs::create_dir_all(dir.join("statistics")).unwrap();
            std::fs::write(dir.join("operstate"), format!("{state}\n")).unwrap();
            std::fs::write(dir.join("statistics/rx_bytes"), format!("{rx}\n")).unwrap();
            std::fs::write(dir.join("statistics/tx_bytes"), format!("{tx}\n")).unwrap();
        };
        let mut s = Sampler::new();
        s.net_root = root.clone();
        let pause = || std::thread::sleep(std::time::Duration::from_millis(500));
        set("enp7s0", "up", 1_000_000, 500_000);
        set("enx001122334455", "up", 400_000_000_000, 90_000_000_000);
        assert_eq!(s.read().net, None);
        pause();
        set("enp7s0", "up", 1_100_000, 550_000);
        set("enx001122334455", "down", 400_000_000_000, 90_000_000_000);
        assert!(s.read().net.unwrap().0 < 1e6);
        pause();
        set("enp7s0", "up", 1_200_000, 600_000);
        set("enx001122334455", "up", 400_000_001_000, 90_000_000_500);
        let back = s.read().net.unwrap();
        assert!(back.0 < 1e6 && back.1 < 1e6, "{back:?}");
        pause();
        set("enp7s0", "up", 1_300_000, 650_000);
        set("enx001122334455", "up", 400_000_002_000, 90_000_001_000);
        let after = s.read().net.unwrap();
        assert!(after.0 > 1e5 && after.0 < 1e6, "{after:?}");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn the_package_temperature_is_chosen() {
        let root = std::env::temp_dir().join(format!("hud-hwmon-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let add = |dir: &str, name: &str, sensors: &[(u32, &str)]| {
            let d = root.join(dir);
            std::fs::create_dir_all(&d).unwrap();
            std::fs::write(d.join("name"), format!("{name}\n")).unwrap();
            for (i, label) in sensors {
                std::fs::write(d.join(format!("temp{i}_input")), "45000\n").unwrap();
                std::fs::write(d.join(format!("temp{i}_label")), format!("{label}\n")).unwrap();
            }
        };
        add("hwmon0", "nvme", &[(1, "Composite")]);
        add("hwmon1", "coretemp", &[(2, "Core 0"), (1, "Package id 0")]);
        assert_eq!(cpu_sensor(&root).unwrap(), root.join("hwmon1/temp1_input"));
        let _ = std::fs::remove_dir_all(&root);
    }
}
