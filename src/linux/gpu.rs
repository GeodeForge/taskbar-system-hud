//! The graphics processor on Linux, if the computer has one the kernel or its maker's tool reports on:
//! - AMD: the card's own busy figure, memory and temperature in /sys/class/drm.
//! - Intel built-in graphics: how busy it is, from the time it spends asleep (its idle residency) in /sys/class/drm.
//!   Intel's built-in graphics share the processor's memory and temperature, so those are left out.
//! - NVIDIA: NVIDIA's own nvidia-smi, run once and kept reading every second, if it is installed.
//! A computer with none of these shows no GPU meter.

use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct GpuNow {
    /// Percent busy.
    pub load: f64,
    /// Bytes of graphics memory in use and in all, if the card has its own.
    pub memory: Option<(u64, u64)>,
    pub heat: Option<f64>,
}

/// NVIDIA's tool, only at the places a package puts it, so that nothing else on the search path is run.
const NVIDIA_SMI: [&str; 2] = ["/usr/bin/nvidia-smi", "/usr/local/bin/nvidia-smi"];
const NVIDIA_STALE: Duration = Duration::from_secs(5);

type Shared = Arc<Mutex<Option<(GpuNow, Instant)>>>;

enum Source {
    Amd { device: PathBuf, heat: Option<PathBuf> },
    Intel { idle: PathBuf, before: Option<(u64, Instant)> },
    Nvidia(Shared),
}

pub struct Gpu {
    source: Source,
    pub name: String,
}

fn number(path: &Path) -> Option<u64> {
    std::fs::read_to_string(path).ok()?.trim().parse().ok()
}

/// The temperature sensor of a card: the one labelled edge, else its first.
fn card_heat(device: &Path) -> Option<PathBuf> {
    let mut found: Vec<PathBuf> = Vec::new();
    for monitor in std::fs::read_dir(device.join("hwmon")).ok()?.flatten() {
        for entry in std::fs::read_dir(monitor.path()).ok()?.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if let Some(n) = name.strip_prefix("temp").and_then(|n| n.strip_suffix("_input")) {
                let label = std::fs::read_to_string(monitor.path().join(format!("temp{n}_label"))).unwrap_or_default();
                if label.trim() == "edge" {
                    return Some(entry.path());
                }
                found.push(entry.path());
            }
        }
    }
    found.sort();
    found.into_iter().next()
}

/// Looks for an AMD card first, the one with the most memory if there are several, then Intel's built-in graphics.
fn in_drm(drm: &Path) -> Option<Gpu> {
    let mut cards: Vec<PathBuf> = std::fs::read_dir(drm)
        .ok()?
        .flatten()
        .filter(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            name.strip_prefix("card").is_some_and(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()))
        })
        .map(|e| e.path())
        .collect();
    cards.sort();
    let driver = |card: &Path| {
        std::fs::read_link(card.join("device/driver")).ok().and_then(|d| d.file_name().map(|n| n.to_string_lossy().into_owned()))
    };
    let amd = cards
        .iter()
        .map(|c| c.join("device"))
        .filter(|d| number(&d.join("gpu_busy_percent")).is_some())
        .max_by_key(|d| number(&d.join("mem_info_vram_total")).unwrap_or(0));
    if let Some(device) = amd {
        let heat = card_heat(&device);
        return Some(Gpu { source: Source::Amd { device, heat }, name: "AMD graphics".into() });
    }
    for card in &cards {
        let places = match driver(card).as_deref() {
            Some("i915") => vec![card.join("gt/gt0/rc6_residency_ms"), card.join("power/rc6_residency_ms")],
            Some("xe") => vec![card.join("device/tile0/gt0/gtidle/idle_residency_ms")],
            _ => continue,
        };
        if let Some(idle) = places.into_iter().find(|p| number(p).is_some()) {
            return Some(Gpu { source: Source::Intel { idle, before: None }, name: "Intel graphics".into() });
        }
    }
    None
}

/// One line of nvidia-smi's answer: index, load %, memory used and total in MiB, temperature in °C, name.
fn nvidia_line(line: &str) -> Option<(u32, GpuNow, String)> {
    let parts: Vec<&str> = line.split(',').map(str::trim).collect();
    if parts.len() < 6 {
        return None;
    }
    let figure = |s: &str| s.parse::<f64>().ok().filter(|v| v.is_finite() && *v >= 0.0);
    let index = parts[0].parse().ok()?;
    let load = figure(parts[1]).filter(|v| *v <= 100.0)?;
    let mib = |s: &str| figure(s).map(|v| (v * 1048576.0) as u64);
    let memory = mib(parts[2]).zip(mib(parts[3])).filter(|(_, total)| *total > 0);
    let heat = figure(parts[4]).filter(|v| *v < 150.0);
    let name = crate::detail::tidy(&parts[5..].join(","));
    Some((index, GpuNow { load, memory, heat }, name))
}

/// Starts nvidia-smi reading every second, and gives its first answer's card name, or None if it gives none soon.
fn nvidia() -> Option<Gpu> {
    if !Path::new("/proc/driver/nvidia").exists() {
        return None;
    }
    let program = NVIDIA_SMI.iter().find(|p| Path::new(p).exists())?;
    let mut child = Command::new(program)
        .args(["--query-gpu=index,utilization.gpu,memory.used,memory.total,temperature.gpu,name", "--format=csv,noheader,nounits", "-l", "1"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let mut lines = BufReader::new(child.stdout.take()?).lines();
    let first = lines.next().and_then(Result::ok).and_then(|l| nvidia_line(&l)).filter(|(i, _, _)| *i == 0);
    let Some((_, now, name)) = first else {
        let _ = child.kill();
        let _ = child.wait();
        return None;
    };
    let shared: Shared = Arc::new(Mutex::new(Some((now, Instant::now()))));
    let keep = shared.clone();
    std::thread::spawn(move || {
        for line in lines.map_while(Result::ok) {
            if let Some((0, now, _)) = nvidia_line(&line) {
                *keep.lock().unwrap() = Some((now, Instant::now()));
            }
        }
        // The tool stopped: the figures go stale and the meter is looked for again later.
        let _ = child.wait();
    });
    Some(Gpu { source: Source::Nvidia(shared), name })
}

impl Gpu {
    pub fn find() -> Option<Gpu> {
        nvidia().or_else(|| in_drm(Path::new("/sys/class/drm")))
    }

    /// This second's figures. None for a reading that failed, or for the first second of Intel's, which needs two.
    pub fn read(&mut self) -> Option<GpuNow> {
        match &mut self.source {
            Source::Amd { device, heat } => {
                let load = number(&device.join("gpu_busy_percent")).filter(|v| *v <= 100)? as f64;
                let used = number(&device.join("mem_info_vram_used"));
                let total = number(&device.join("mem_info_vram_total")).filter(|t| *t > 0);
                let heat = heat.as_deref().and_then(number).map(|m| m as f64 / 1000.0).filter(|c| (0.0..150.0).contains(c));
                Some(GpuNow { load, memory: used.zip(total), heat })
            }
            Source::Intel { idle, before } => {
                let now = (number(idle)?, Instant::now());
                let last = before.replace(now)?;
                let elapsed = now.1.duration_since(last.1).as_secs_f64() * 1000.0;
                if elapsed < 200.0 || now.0 < last.0 {
                    return None;
                }
                let asleep = (now.0 - last.0) as f64 / elapsed;
                Some(GpuNow { load: ((1.0 - asleep) * 100.0).clamp(0.0, 100.0), memory: None, heat: None })
            }
            Source::Nvidia(shared) => shared.lock().unwrap().filter(|(_, at)| at.elapsed() < NVIDIA_STALE).map(|r| r.0),
        }
    }

    /// Whether the source has stopped for good, so that it is looked for again.
    pub fn gone(&self) -> bool {
        match &self.source {
            Source::Nvidia(shared) => shared.lock().unwrap().is_none_or(|(_, at)| at.elapsed() > NVIDIA_STALE * 6),
            Source::Amd { device, .. } => !device.exists(),
            Source::Intel { idle, .. } => !idle.exists(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tree(name: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!("hud-drm-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        root
    }

    fn write(path: &Path, text: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    #[test]
    fn an_amd_card_is_read_with_its_memory_and_temperature() {
        let root = tree("amd");
        let device = root.join("card1/device");
        write(&device.join("gpu_busy_percent"), "37\n");
        write(&device.join("mem_info_vram_used"), "2147483648\n");
        write(&device.join("mem_info_vram_total"), "8589934592\n");
        write(&device.join("hwmon/hwmon3/temp1_input"), "61000\n");
        write(&device.join("hwmon/hwmon3/temp1_label"), "edge\n");
        write(&device.join("hwmon/hwmon3/temp2_input"), "75000\n");
        write(&device.join("hwmon/hwmon3/temp2_label"), "junction\n");
        // A connector beside it is not a card.
        write(&root.join("card1-DP-1/status"), "connected\n");
        let mut gpu = in_drm(&root).unwrap();
        assert_eq!(gpu.name, "AMD graphics");
        assert_eq!(gpu.read(), Some(GpuNow { load: 37.0, memory: Some((2 << 30, 8 << 30)), heat: Some(61.0) }));
        write(&device.join("gpu_busy_percent"), "250\n");
        assert_eq!(gpu.read(), None);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn intel_graphics_are_read_from_their_sleep() {
        let root = tree("intel");
        let card = root.join("card0");
        std::fs::create_dir_all(card.join("device")).unwrap();
        // The driver is a link to its folder, as the kernel makes it.
        let drivers = root.join("drivers/i915");
        std::fs::create_dir_all(&drivers).unwrap();
        std::os::unix::fs::symlink(&drivers, card.join("device/driver")).unwrap();
        write(&card.join("gt/gt0/rc6_residency_ms"), "1000\n");
        let mut gpu = in_drm(&root).unwrap();
        assert_eq!(gpu.name, "Intel graphics");
        assert_eq!(gpu.read(), None);
        std::thread::sleep(Duration::from_millis(500));
        write(&card.join("gt/gt0/rc6_residency_ms"), "1375\n");
        let now = gpu.read().unwrap();
        assert!((15.0..35.0).contains(&now.load), "{now:?}");
        assert_eq!((now.memory, now.heat), (None, None));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn no_graphics_means_no_meter() {
        let root = tree("none");
        write(&root.join("card0-HDMI-A-1/status"), "disconnected\n");
        std::fs::create_dir_all(root.join("card0/device")).unwrap();
        assert!(in_drm(&root).is_none());
        assert!(in_drm(&root.join("missing")).is_none());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn nvidia_smi_lines_are_read() {
        let (i, now, name) = nvidia_line("0, 43, 1024, 8192, 58, NVIDIA GeForce RTX 3060").unwrap();
        assert_eq!((i, name.as_str()), (0, "NVIDIA GeForce RTX 3060"));
        assert_eq!(now, GpuNow { load: 43.0, memory: Some((1 << 30, 8 << 30)), heat: Some(58.0) });
        let (_, partial, _) = nvidia_line("1, 5, [N/A], [N/A], [N/A], Tesla T4").unwrap();
        assert_eq!((partial.memory, partial.heat), (None, None));
        assert!(nvidia_line("0, [N/A], 1, 2, 3, x").is_none());
        assert!(nvidia_line("garbage").is_none());
    }
}
