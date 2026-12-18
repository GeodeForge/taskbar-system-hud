use crate::sample::{each_adapter, fmt_total, read_ram};
use windows::core::{w, GUID};
use windows::Win32::Networking::NetworkListManager::*;
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_ALL};
use windows::Win32::System::Registry::*;

const WIRED: u32 = 6;
const WIRELESS: u32 = 71;
const MOBILE: [u32; 2] = [243, 244];
const LONGEST: usize = 120;

/// Takes out what would not show or would upset the line, and double spaces.
pub fn tidy(text: &str) -> String {
    let clean: String = text.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    let short: String = clean.split_whitespace().collect::<Vec<_>>().join(" ");
    short.chars().take(LONGEST).collect()
}

pub fn processor() -> Option<String> {
    let mut text = [0u16; 256];
    let mut size = size_of_val(&text) as u32;
    let key = w!("HARDWARE\\DESCRIPTION\\System\\CentralProcessor\\0");
    let into = text.as_mut_ptr() as *mut _;
    unsafe {
        RegGetValueW(HKEY_LOCAL_MACHINE, key, w!("ProcessorNameString"), RRF_RT_REG_SZ, None, Some(into), Some(&mut size))
    }
    .is_ok()
    .then(|| tidy(String::from_utf16_lossy(&text).trim_end_matches('\0')))
    .filter(|name| !name.is_empty())
}

pub fn memory() -> Option<String> {
    read_ram().map(|m| fmt_total(m.total))
}

struct Link {
    kind: &'static str,
    network: Option<String>,
    device: String,
}

fn kind(number: u32) -> &'static str {
    match number {
        WIRED => "Ethernet",
        WIRELESS => "Wi-Fi",
        n if MOBILE.contains(&n) => "Mobile",
        _ => "Other",
    }
}

fn describe(links: &[Link]) -> String {
    if links.is_empty() {
        return "Not connected".into();
    }
    let each = links.iter().map(|l| {
        let network = l.network.as_ref().map(|n| format!(" \u{b7} {n}")).unwrap_or_default();
        format!("{}{network} \u{b7} {}", l.kind, l.device)
    });
    each.collect::<Vec<_>>().join(" + ")
}

/// The connections whose traffic the Net meter counts. The network's name is the one that Windows lists, which for
/// Wi-Fi is normally the name the router gives out.
pub fn connection(names: bool) -> Option<String> {
    let names = if names { network_names().unwrap_or_default() } else { Vec::new() };
    let mut links = Vec::new();
    each_adapter(|row| {
        let end = row.Description.iter().position(|c| *c == 0).unwrap_or(row.Description.len());
        let name = names.iter().find(|n| n.0 == row.InterfaceGuid).map(|n| tidy(&n.1));
        links.push(Link {
            kind: kind(row.Type),
            network: name.filter(|n| !n.is_empty()),
            device: tidy(&String::from_utf16_lossy(&row.Description[..end])),
        });
    })?;
    links.sort_by(|a, b| a.device.cmp(&b.device));
    Some(describe(&links))
}

fn network_names() -> Option<Vec<(GUID, String)>> {
    unsafe {
        let manager: INetworkListManager = CoCreateInstance(&NetworkListManager, None, CLSCTX_ALL).ok()?;
        let all = manager.GetNetworkConnections().ok()?;
        let mut found = Vec::new();
        loop {
            let mut one = [None];
            let mut count = 0;
            if all.Next(&mut one, Some(&mut count)).is_err() || count == 0 {
                return Some(found);
            }
            let Some(connection) = one[0].take() else { return Some(found) };
            let name = connection.GetNetwork().and_then(|n| n.GetName());
            if let (Ok(adapter), Ok(name)) = (connection.GetAdapterId(), name) {
                found.push((adapter, name.to_string()));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_connection_reads_kind_name_device() {
        let link = |kind, network: Option<&str>, device: &str| Link {
            kind,
            network: network.map(str::to_string),
            device: device.into(),
        };
        assert_eq!(describe(&[]), "Not connected");
        let both = [link("Ethernet", None, "Realtek"), link("Wi-Fi", Some("Home"), "Intel AX201")];
        assert_eq!(describe(&both), "Ethernet · Realtek + Wi-Fi · Home · Intel AX201");
        assert_eq!((kind(6), kind(71), kind(244), kind(23)), ("Ethernet", "Wi-Fi", "Mobile", "Other"));
    }

    #[test]
    fn names_are_made_safe_to_show() {
        assert_eq!(tidy("  Intel(R)   Core\n\u{7} i7 "), "Intel(R) Core i7");
        assert_eq!(tidy(&"a".repeat(500)).len(), LONGEST);
    }

    #[test]
    #[ignore = "reads this machine; run with --ignored --nocapture"]
    fn live_detail() {
        unsafe {
            let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
        }
        println!("{:?}\n{:?}\n{:?}", processor(), memory(), crate::sample::Gpu::open().and_then(|g| g.name()));
        println!("by Windows' own route: {:?}", crate::counters::Counters::open().and_then(|c| c.name()));
        let began = std::time::Instant::now();
        println!("{:?} in {:?}\n{:?}", connection(true), began.elapsed(), connection(false));
    }
}
