//! What stays the same for a long time on a Linux computer: the processor, the memory and the connections whose
//! traffic is counted. Read from /proc and /sys, which every Linux system has.

use std::path::Path;

const LONGEST: usize = 120;

/// Takes out what would not show or would upset the line, and double spaces.
pub fn tidy(text: &str) -> String {
    let clean: String = text.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    let short: String = clean.split_whitespace().collect::<Vec<_>>().join(" ");
    short.chars().take(LONGEST).collect()
}

pub fn processor() -> Option<String> {
    processor_in(&std::fs::read_to_string("/proc/cpuinfo").ok()?)
}

/// The model name, or on processors that give none (many ARM boards) the hardware's or the model's line.
fn processor_in(cpuinfo: &str) -> Option<String> {
    let value = |key: &str| {
        cpuinfo.lines().find_map(|l| {
            let (k, v) = l.split_once(':')?;
            (k.trim() == key).then(|| tidy(v)).filter(|v| !v.is_empty())
        })
    };
    value("model name").or_else(|| value("Hardware")).or_else(|| value("Model"))
}

pub fn memory() -> Option<String> {
    let total = crate::linux::sample::memory()?.0;
    Some(format!("{:.1} GB", total as f64 / (1u64 << 30) as f64))
}

/// A network device that is hardware and is connected: not the loopback, a bridge, a container's or a VPN's.
pub struct Link {
    pub name: String,
    pub wireless: bool,
    driver: Option<String>,
    /// Neither a cable nor Wi-Fi by what the kernel says, as a VPN's.
    other: bool,
}

pub fn links() -> Vec<Link> {
    links_in(Path::new("/sys/class/net"))
}

pub fn links_in(root: &Path) -> Vec<Link> {
    let Ok(all) = std::fs::read_dir(root) else { return Vec::new() };
    let mut found = Vec::new();
    for entry in all.flatten() {
        let dir = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        // Only a device on a bus has a device link; software devices have none.
        if !dir.join("device").exists() {
            continue;
        }
        let state = std::fs::read_to_string(dir.join("operstate")).unwrap_or_default();
        if state.trim() != "up" {
            continue;
        }
        let driver = std::fs::read_link(dir.join("device/driver"))
            .ok()
            .and_then(|d| d.file_name().map(|n| tidy(&n.to_string_lossy())));
        found.push(Link { name: tidy(&name), wireless: dir.join("wireless").exists() || dir.join("phy80211").exists(), driver, other: false });
    }
    found.sort_by(|a, b| a.name.cmp(&b.name));
    found
}

/// The links whose traffic is counted: the connected hardware. Where none is connected, as in a container, whose link is not
/// hardware, those that lead out (`ways`); what a VPN there carries goes through its Ethernet too, so then only that counts.
/// None where nothing says which: there is no hardware at all and no way out.
pub fn counted_in(root: &Path, ways: impl FnOnce() -> Vec<String>) -> Option<Vec<Link>> {
    let hardware = links_in(root);
    if !hardware.is_empty() {
        return Some(hardware);
    }
    let read = |name: &str, file: &str| std::fs::read_to_string(root.join(name).join(file)).unwrap_or_default();
    let mut out: Vec<String> = ways().into_iter().filter(|w| root.join(w).exists() && read(w, "operstate").trim() != "down").collect();
    out.sort();
    out.dedup();
    const ETHERNET: &str = "1";
    let mut found: Vec<Link> = out.into_iter().map(|name| Link { other: read(&name, "type").trim() != ETHERNET, name, wireless: false, driver: None }).collect();
    if found.iter().any(|l| !l.other) {
        found.retain(|l| !l.other);
    }
    let has_hardware = || std::fs::read_dir(root).is_ok_and(|all| all.flatten().any(|e| e.path().join("device").exists()));
    (!found.is_empty() || has_hardware()).then_some(found)
}

/// A link's name as the connection line shows it. Debian and Ubuntu name a USB adapter enx (or wlx) and its hardware
/// address, which the web page would hand to every device that can reach it, so such a name is shown as a USB adapter.
fn shown_name(name: &str) -> &str {
    let hardware = |rest: &str| rest.len() == 12 && rest.chars().all(|c| c.is_ascii_hexdigit());
    match (name.strip_prefix("enx"), name.strip_prefix("wlx")) {
        (Some(rest), _) | (_, Some(rest)) if hardware(rest) => "USB adapter",
        _ => name,
    }
}

fn describe(links: &[Link]) -> String {
    if links.is_empty() {
        return "Not connected".into();
    }
    let each = links.iter().map(|l| {
        if l.other {
            return shown_name(&l.name).to_string();
        }
        let kind = if l.wireless { "Wi-Fi" } else { "Ethernet" };
        let driver = l.driver.as_ref().map(|d| format!(" ({d})")).unwrap_or_default();
        format!("{kind} \u{b7} {}{driver}", shown_name(&l.name))
    });
    each.collect::<Vec<_>>().join(" + ")
}

/// The connections whose traffic the Net meter counts. Linux gives a Wi-Fi network's name only through a wireless
/// tool, so it is not read here.
pub fn connection(_names: bool) -> Option<String> {
    counted_in(Path::new("/sys/class/net"), crate::linux::watched::ways_out).map(|l| describe(&l))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A USB adapter's name, which holds its hardware address, is not shown.
    #[test]
    fn a_usb_adapters_hardware_address_is_not_shown() {
        let root = std::env::temp_dir().join(format!("hud-mac-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        for name in ["enp7s0", "enx001122334455"] {
            let dir = root.join(name);
            std::fs::create_dir_all(dir.join("device")).unwrap();
            std::fs::write(dir.join("operstate"), "up\n").unwrap();
        }
        let line = describe(&links_in(&root));
        let _ = std::fs::remove_dir_all(&root);
        assert_eq!(line, "Ethernet \u{b7} enp7s0 + Ethernet \u{b7} USB adapter");
        assert_eq!(shown_name("wlx0a1b2c3d4e5f"), "USB adapter");
        assert_eq!(shown_name("enxyz"), "enxyz");
    }

    #[test]
    fn the_processor_is_found_on_pc_and_arm() {
        let pc = "processor\t: 0\nmodel name\t: Intel(R) Core(TM) i7-3770 CPU @ 3.40GHz\n";
        assert_eq!(processor_in(pc).unwrap(), "Intel(R) Core(TM) i7-3770 CPU @ 3.40GHz");
        let arm = "processor\t: 0\nBogoMIPS\t: 108.00\n\nModel\t\t: Raspberry Pi 4 Model B Rev 1.4\n";
        assert_eq!(processor_in(arm).unwrap(), "Raspberry Pi 4 Model B Rev 1.4");
        assert_eq!(processor_in("model name\t:   \n"), None);
    }

    #[test]
    fn only_connected_hardware_counts() {
        let root = std::env::temp_dir().join(format!("hud-net-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let make = |name: &str, state: &str, device: bool, wireless: bool| {
            let dir = root.join(name);
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join("operstate"), state).unwrap();
            if device {
                std::fs::create_dir_all(dir.join("device")).unwrap();
            }
            if wireless {
                std::fs::create_dir_all(dir.join("wireless")).unwrap();
            }
        };
        make("lo", "unknown\n", false, false);
        make("docker0", "up\n", false, false);
        make("tailscale0", "unknown\n", false, false);
        make("enp3s0", "up\n", true, false);
        make("enp7s0", "down\n", true, false);
        make("wlan0", "up\n", true, true);
        let found = links_in(&root);
        assert_eq!(describe(&found), "Ethernet \u{b7} enp3s0 + Wi-Fi \u{b7} wlan0");
        assert_eq!(describe(&[]), "Not connected");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn names_are_made_safe_to_show() {
        assert_eq!(tidy("  Intel(R)   Core\n\u{7} i7 "), "Intel(R) Core i7");
        assert_eq!(tidy(&"a".repeat(500)).len(), LONGEST);
    }
}
