//! The graphics processor on Linux, if the computer has one the kernel or its maker's tool reports on:
//! - AMD: the card's own busy figure, memory and temperature in /sys/class/drm.
//! - Intel graphics: how busy it is, from the time it spends asleep (its idle residency) in /sys/class/drm.
//! Graphics built into the processor share its memory and temperature, so their temperature is left out. Whether they
//! are built in is read from where the device sits on the PCI bus, not from its maker.
//! - NVIDIA: NVIDIA's own nvidia-smi, run once and kept reading every second, if it is installed. With a driver that hangs it
//!   gives nothing, so it has a limit for its first answer, and never runs twice.
//! A computer with none of these shows no GPU meter.

use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{channel, RecvTimeoutError};
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct GpuNow {
    /// Percent busy.
    pub load: f64,
    /// Bytes of graphics memory in use and in all, if the card has its own.
    pub memory: Option<(u64, u64)>,
    pub heat: Option<f64>,
    /// Graphics built into the processor, whose heat is the processor's own.
    pub built_in: bool,
    /// What all the NVIDIA cards draw together, in watts, if each says so. AMD's are read by power.rs.
    pub watts: Option<f64>,
}

/// Whether the graphics in a card's device folder are built into the processor. Intel's built-in graphics are always
/// device 2 on the processor's own bus (0000:00:02.0); AMD's sit behind the processor's internal bridge, device 8 on
/// that bus (0000:00:08.x). A card in a slot, such as an Intel Arc or a Radeon, sits behind another bridge.
pub fn built_in(device: &Path) -> bool {
    let Ok(real) = std::fs::canonicalize(device) else { return false };
    let parts: Vec<String> = real.components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect();
    let pci = |p: &str| {
        let mut bits = p.split([':', '.']);
        let (_, bus, slot) = (bits.next()?, bits.next()?, bits.next()?);
        (bits.next().is_some() && p.len() == 12).then(|| (bus.to_string(), slot.to_string()))
    };
    let mut found = parts.iter().rev().filter_map(|p| pci(p));
    let Some(own) = found.next() else { return false };
    let above = found.next();
    own == ("00".into(), "02".into()) || above.is_some_and(|a| a == ("00".into(), "08".into()))
}

/// NVIDIA's tool, only at the places a package puts it, so that nothing else on the search path is run.
const NVIDIA_SMI: [&str; 2] = ["/usr/bin/nvidia-smi", "/usr/local/bin/nvidia-smi"];
const NVIDIA_STALE: Duration = Duration::from_secs(5);
/// How long it may take for its first answer, which on a computer with many cards is some seconds.
const NVIDIA_FIRST: Duration = Duration::from_secs(30);

type Shared = Arc<Mutex<Option<(GpuNow, Instant)>>>;

enum Source {
    Amd { device: PathBuf, heat: Option<PathBuf>, built_in: bool },
    Intel { idle: PathBuf, before: Option<(u64, Instant)>, built_in: bool },
    /// The tool runs for as long as its figures are wanted.
    Nvidia { now: Shared, _tool: Tool },
}

/// NVIDIA's tool while it runs. It is told to end when its figures are not wanted any more.
struct Tool(Arc<Mutex<Child>>);

impl Drop for Tool {
    fn drop(&mut self) {
        let _ = self.0.lock().unwrap().kill();
    }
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
        let built_in = built_in(&device);
        // Built-in graphics read the processor's own heat, which the CPU meter shows.
        let heat = if built_in { None } else { card_heat(&device) };
        return Some(Gpu { source: Source::Amd { device, heat, built_in }, name: "AMD graphics".into() });
    }
    for card in &cards {
        let places = match driver(card).as_deref() {
            Some("i915") => vec![card.join("gt/gt0/rc6_residency_ms"), card.join("power/rc6_residency_ms")],
            Some("xe") => vec![card.join("device/tile0/gt0/gtidle/idle_residency_ms")],
            _ => continue,
        };
        if let Some(idle) = places.into_iter().find(|p| number(p).is_some()) {
            let built_in = built_in(&card.join("device"));
            return Some(Gpu { source: Source::Intel { idle, before: None, built_in }, name: "Intel graphics".into() });
        }
    }
    None
}

/// One line of nvidia-smi's answer: index, load %, memory used and total in MiB, temperature in °C, watts, name. The
/// watts are that card's alone. An older card gives no load, and so no figures for the meter, but it is there.
fn nvidia_line(line: &str) -> Option<(u32, Option<GpuNow>, Option<f64>, String)> {
    let parts: Vec<&str> = line.split(',').map(str::trim).collect();
    if parts.len() < 7 {
        return None;
    }
    let figure = |s: &str| s.parse::<f64>().ok().filter(|v| v.is_finite() && *v >= 0.0);
    let index = parts[0].parse().ok()?;
    let load = figure(parts[1]).filter(|v| *v <= 100.0);
    let mib = |s: &str| figure(s).map(|v| (v * 1048576.0) as u64);
    let memory = mib(parts[2]).zip(mib(parts[3])).filter(|(_, total)| *total > 0);
    let heat = figure(parts[4]).filter(|v| *v < 150.0);
    let name = crate::detail::tidy(&parts[6..].join(","));
    let watts = figure(parts[5]);
    Some((index, load.map(|load| GpuNow { load, memory, heat, built_in: false, watts }), watts, name))
}

/// NVIDIA's tool gives no answer. Its card is there, so no other one is shown in its place.
#[derive(Debug, PartialEq)]
struct Hangs;

/// Starts nvidia-smi reading every second. None without such a card, or where the tool has nothing to say of it.
fn nvidia(last: &mut Weak<Mutex<Child>>) -> Result<Option<Gpu>, Hangs> {
    let program = NVIDIA_SMI.iter().find(|p| Path::new(p).exists());
    let Some(program) = program.filter(|_| Path::new("/proc/driver/nvidia").exists()) else { return Ok(None) };
    let mut ask = Command::new(program);
    ask.args(["--query-gpu=index,utilization.gpu,memory.used,memory.total,temperature.gpu,power.draw,name", "--format=csv,noheader,nounits", "-l", "1"]);
    follow(ask, NVIDIA_FIRST, last)
}

/// Runs the tool and reads it in a thread of its own. `last` is the one that ran before: a tool that waits for a driver that
/// hangs cannot even be ended, so until that one is gone no other is started.
fn follow(mut tool: Command, first: Duration, last: &mut Weak<Mutex<Child>>) -> Result<Option<Gpu>, Hangs> {
    // One that was only just told to end needs a moment for it.
    let began = Instant::now();
    while last.strong_count() > 0 {
        if began.elapsed() > Duration::from_secs(2) {
            return Err(Hangs);
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    let Ok(mut child) = tool.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn() else { return Ok(None) };
    let lines = child.stdout.take().into_iter().flat_map(|out| BufReader::new(out).lines());
    let child = Arc::new(Mutex::new(child));
    *last = Arc::downgrade(&child);
    let (running, shared) = (Tool(child.clone()), Shared::default());
    let (keep, (tell, told)) = (shared.clone(), channel());
    std::thread::spawn(move || {
        let mut each = Vec::new();
        for line in lines.map_while(Result::ok) {
            let line = nvidia_line(&line);
            let name = line.as_ref().filter(|l| l.0 == 0 && l.1.is_some()).map(|l| l.3.clone());
            // What the other cards draw is not known at the first line.
            if let Some(now) = line.and_then(|(card, now, watts, _)| together(&mut each, card, now, watts)) {
                *keep.lock().unwrap() = Some((now, Instant::now()));
            }
            // Only the first one is waited for.
            let _ = tell.send(name);
        }
        drop(tell);
        // The tool stopped: the figures go stale and the meter is looked for again later.
        while matches!(child.lock().unwrap().try_wait(), Ok(None)) {
            std::thread::sleep(Duration::from_millis(100));
        }
    });
    match told.recv_timeout(first) {
        Ok(name) => Ok(name.map(|name| Gpu { source: Source::Nvidia { now: shared, _tool: running }, name })),
        Err(RecvTimeoutError::Disconnected) => Ok(None),
        Err(RecvTimeoutError::Timeout) => Err(Hangs),
    }
}

/// The first card's figures with what all the cards draw, each as it last said; there is no sum while one of them gives no
/// figure, or before all were heard once. The others give nothing by themselves.
fn together(each: &mut Vec<(u32, Option<f64>)>, card: u32, now: Option<GpuNow>, watts: Option<f64>) -> Option<GpuNow> {
    let round = each.iter().any(|e| e.0 == card);
    each.retain(|e| e.0 != card);
    each.push((card, watts));
    now.filter(|_| card == 0).map(|now| GpuNow { watts: each.iter().map(|e| e.1).sum::<Option<f64>>().filter(|_| round), ..now })
}

/// Looks for the graphics processor, as often as it is asked.
#[derive(Default)]
pub struct Finder {
    /// NVIDIA's tool as it was started last, while it has not ended.
    tool: Weak<Mutex<Child>>,
    /// The tool gave no answer when it was asked last, or has fallen silent since.
    pub hangs: bool,
}

impl Finder {
    pub fn find(&mut self) -> Option<Gpu> {
        let found = nvidia(&mut self.tool);
        self.hangs = found.is_err();
        match found {
            Ok(None) => in_drm(Path::new("/sys/class/drm")),
            found => found.ok().flatten(),
        }
    }
}

impl Gpu {
    /// This second's figures. None for a reading that failed, or for the first second of Intel's, which needs two.
    pub fn read(&mut self) -> Option<GpuNow> {
        match &mut self.source {
            Source::Amd { device, heat, built_in } => {
                let load = number(&device.join("gpu_busy_percent")).filter(|v| *v <= 100)? as f64;
                let used = number(&device.join("mem_info_vram_used"));
                let total = number(&device.join("mem_info_vram_total")).filter(|t| *t > 0);
                let heat = heat.as_deref().and_then(number).map(|m| m as f64 / 1000.0).filter(|c| (0.0..150.0).contains(c));
                Some(GpuNow { load, memory: used.zip(total), heat, built_in: *built_in, watts: None })
            }
            Source::Intel { idle, before, built_in } => {
                let now = (number(idle)?, Instant::now());
                let last = before.replace(now)?;
                let elapsed = now.1.duration_since(last.1).as_secs_f64() * 1000.0;
                if elapsed < 200.0 || now.0 < last.0 {
                    return None;
                }
                let asleep = (now.0 - last.0) as f64 / elapsed;
                Some(GpuNow { load: ((1.0 - asleep) * 100.0).clamp(0.0, 100.0), memory: None, heat: None, built_in: *built_in, watts: None })
            }
            Source::Nvidia { now: shared, .. } => shared.lock().unwrap().filter(|(_, at)| at.elapsed() < NVIDIA_STALE).map(|r| r.0),
        }
    }

    /// Read through a tool, which can fall silent while its card is there.
    pub fn by_tool(&self) -> bool {
        matches!(self.source, Source::Nvidia { .. })
    }

    /// Whether the source has stopped for good, so that it is looked for again.
    pub fn gone(&self) -> bool {
        match &self.source {
            Source::Nvidia { now: shared, .. } => shared.lock().unwrap().is_none_or(|(_, at)| at.elapsed() > NVIDIA_STALE * 6),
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
        assert_eq!(gpu.read(), Some(GpuNow { load: 37.0, memory: Some((2 << 30, 8 << 30)), heat: Some(61.0), built_in: false, watts: None }));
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

    /// Built in or in a slot is read from the PCI bus: Intel's built-in graphics at 0000:00:02.0, AMD's behind the
    /// processor's internal bridge 0000:00:08.1; an Intel Arc and a Radeon in a slot are not built in.
    #[test]
    fn built_in_graphics_are_told_by_where_they_sit() {
        let root = tree("pci");
        let at = |path: &str| {
            let device = root.join("devices").join(path);
            std::fs::create_dir_all(&device).unwrap();
            let link = root.join(format!("link{}", path.len()));
            let _ = std::fs::remove_file(&link);
            std::os::unix::fs::symlink(&device, &link).unwrap();
            built_in(&link)
        };
        assert!(at("pci0000:00/0000:00:02.0"));
        assert!(at("pci0000:00/0000:00:08.1/0000:c4:00.0"));
        assert!(!at("pci0000:00/0000:00:01.0/0000:01:00.0/0000:02:01.0/0000:03:00.0"));
        assert!(!at("pci0000:00/0000:00:03.1/0000:0a:00.0"));
        assert!(!at("platform/soc"));
        // An AMD chip built in shows no temperature of its own.
        let card = root.join("drm/card0");
        let device = root.join("devices/pci0000:00/0000:00:08.1/0000:e5:00.0");
        write(&device.join("gpu_busy_percent"), "12\n");
        write(&device.join("hwmon/hwmon1/temp1_input"), "52000\n");
        std::fs::create_dir_all(&card).unwrap();
        std::os::unix::fs::symlink(&device, card.join("device")).unwrap();
        let now = in_drm(&root.join("drm")).unwrap().read().unwrap();
        assert_eq!((now.built_in, now.heat), (true, None));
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

    fn shell(script: &str) -> Command {
        let mut c = Command::new("/bin/sh");
        c.args(["-c", script]);
        c
    }

    /// A driver that hangs gives no line and no end. The look for the card ends all the same, and no second tool is started
    /// beside one that cannot be ended.
    #[test]
    fn a_tool_that_hangs_holds_nobody_up_and_is_started_once() {
        let began = Instant::now();
        let mut last = Weak::new();
        assert_eq!(follow(shell("exec sleep 600"), Duration::from_millis(300), &mut last).err(), Some(Hangs));
        assert!(began.elapsed() < Duration::from_secs(20));
        // That one could be ended, so another is tried.
        assert!(follow(shell("exit 3"), Duration::from_secs(20), &mut last).unwrap().is_none(), "no answer, but an end");
        let left = Arc::new(Mutex::new(shell("exec sleep 600").spawn().unwrap()));
        last = Arc::downgrade(&left);
        assert_eq!(follow(shell("echo '0, 1, 2, 3, 4, 5, x'"), Duration::from_secs(20), &mut last).err(), Some(Hangs));
        left.lock().unwrap().kill().unwrap();
        left.lock().unwrap().wait().unwrap();
        drop(left);
        // It is well again, and stops when nobody wants it any more.
        let mut gpu = follow(shell("while echo '0, 43, 1024, 8192, 58, 71.20, NVIDIA GeForce RTX 3060'; do sleep 0.1; done"), Duration::from_secs(20), &mut last).unwrap().unwrap();
        assert_eq!((gpu.read().map(|n| n.load), gpu.gone(), gpu.name.as_str()), (Some(43.0), false, "NVIDIA GeForce RTX 3060"));
        drop(gpu);
        let began = Instant::now();
        while last.strong_count() > 0 {
            assert!(began.elapsed() < Duration::from_secs(20), "it runs on");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    #[test]
    fn nvidia_smi_lines_are_read() {
        let (i, now, watts, name) = nvidia_line("0, 43, 1024, 8192, 58, 71.20, NVIDIA GeForce RTX 3060").unwrap();
        let now = now.unwrap();
        assert_eq!((i, watts, name.as_str()), (0, Some(71.2), "NVIDIA GeForce RTX 3060"));
        assert_eq!(now, GpuNow { load: 43.0, memory: Some((1 << 30, 8 << 30)), heat: Some(58.0), built_in: false, watts: Some(71.2) });
        let partial = nvidia_line("1, 5, [N/A], [N/A], [N/A], [N/A], Tesla T4").unwrap().1.unwrap();
        assert_eq!((partial.memory, partial.heat, partial.watts), (None, None, None));
        // Two cards draw what both say, and nothing is said while one does not.
        let mut each = Vec::new();
        let mut say = |card, watts| together(&mut each, card, Some(GpuNow { watts, ..now }), watts);
        assert_eq!(say(0, Some(71.0)).unwrap().watts, None, "the second one has not been heard yet");
        assert_eq!(say(1, Some(30.0)), None);
        assert_eq!(say(0, Some(70.0)).unwrap().watts, Some(100.0));
        say(1, None);
        assert_eq!(say(0, Some(70.0)).unwrap().watts, None);
        // A second card without a load is there all the same. The first one's figures stay.
        let mut each = Vec::new();
        let mut read = |line: &str| nvidia_line(line).and_then(|(card, now, watts, _)| together(&mut each, card, now, watts));
        let (first, old) = ("0, 12, 900, 24576, 45, 28.10, NVIDIA GeForce RTX 3090", "1, [N/A], 200, 2000, 41, [N/A], NVIDIA GeForce GT 710");
        read(first);
        assert_eq!(read(old), None);
        assert_eq!(read(first).map(|n| (n.load, n.watts)), Some((12.0, None)));
        read(&old.replace("41, [N/A]", "41, 19.0"));
        assert_eq!(read(first).unwrap().watts.map(f64::round), Some(47.0));
        assert!(nvidia_line("0, [N/A], 1, 2, 3, 4, x").unwrap().1.is_none());
        assert!(nvidia_line("garbage").is_none());
    }
}
