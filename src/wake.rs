//! Wakes a listed computer from sleep. While a computer answers, its hardware address is kept, either because it
//! shares it (more.rs) or because it is on the same local network, where Windows can ask for it. When it has gone
//! quiet, the panel offers a Wake button, and a press sends the usual wake signal onto every local network this
//! computer is on. That is all the meters ever send to another computer besides the request for its figures. The
//! signal does not pass beyond the local network, so not over Tailscale alone, and the other computer has to have
//! waking over the network turned on.

use crate::more::{read_mac, write_mac};
use crate::Name;
use std::net::{Ipv4Addr, ToSocketAddrs, UdpSocket};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use windows::Win32::NetworkManagement::IpHelper::{GetIpAddrTable, SendARP, MIB_IPADDRROW_XP, MIB_IPADDRTABLE};

/// One line for each computer, its address in Settings, `|` and its hardware addresses with a comma between: the one the
/// local network gives and the one it shares, which differ on a computer with two network cards.
const SAVED: Name = name!("WakeAddresses");
/// How long the panel says that the signal was sent.
const SAID_FOR: Duration = Duration::from_secs(60);

type Known = Vec<(String, Vec<[u8; 6]>)>;
static KNOWN: Mutex<Option<Known>> = Mutex::new(None);
static SENT: Mutex<Vec<(String, Instant)>> = Mutex::new(Vec::new());

fn decode(text: &str) -> Known {
    let lines = text.split('\n').filter_map(|l| l.split_once('|'));
    let read = |(address, macs): (&str, &str)| (address.trim().to_string(), macs.split(',').filter_map(read_mac).take(2).collect::<Vec<_>>());
    lines.map(read).filter(|k| !k.0.is_empty() && !k.1.is_empty()).take(crate::remote::MOST).collect()
}

fn encode(known: &Known) -> String {
    let macs = |all: &[[u8; 6]]| all.iter().map(write_mac).collect::<Vec<_>>().join(",");
    known.iter().map(|(address, all)| format!("{address}|{}", macs(all))).collect::<Vec<_>>().join("\n")
}

/// The hardware addresses kept for the computer listed at an address.
pub fn known(address: &str) -> Option<Vec<[u8; 6]>> {
    let mut known = KNOWN.lock().unwrap();
    let known = known.get_or_insert_with(|| decode(&crate::remote::read_long_text(SAVED).unwrap_or_default()));
    known.iter().find(|k| k.0 == address.trim()).map(|k| k.1.clone())
}

/// Keeps what the local network says and what a computer that answers gives, in place of what was kept before, since
/// another computer may have come to its address. Lets go of computers no longer listed. `early` where only
/// that computer's service answers, which never shares one.
pub fn learn(address: &str, shared: Option<[u8; 6]>, early: bool) {
    let address = address.trim();
    let before = known(address);
    let now = from_now_on(before.clone(), together(ask_network(address), shared), early);
    let listed: Vec<String> = crate::remote::saved().iter().map(|w| w.address.trim().to_string()).collect();
    let mut all = KNOWN.lock().unwrap();
    let all = all.get_or_insert_default();
    let long = all.len();
    all.retain(|k| listed.contains(&k.0));
    let gone = all.len() != long;
    if now != before && listed.iter().any(|l| l == address) && !address.is_empty() {
        all.retain(|k| k.0 != address);
        all.extend(now.map(|n| (address.to_string(), n)));
    } else if !gone {
        return;
    }
    let _ = crate::remote::save_text(SAVED, &encode(all));
}

/// What is kept after what is known now: that, or what was kept before where nothing is. While only the service answers, what
/// was kept stays as long as nothing speaks against it, so that the one the meters shared is not lost.
fn from_now_on(before: Option<Vec<[u8; 6]>>, now: Option<Vec<[u8; 6]>>, early: bool) -> Option<Vec<[u8; 6]>> {
    let same = |kept: &Vec<[u8; 6]>| now.iter().flatten().all(|mac| kept.contains(mac));
    if early && before.as_ref().is_some_and(same) {
        return before;
    }
    now.or(before)
}

/// The two ways to know a computer's hardware address, each once.
fn together(network: Option<[u8; 6]>, shared: Option<[u8; 6]>) -> Option<Vec<[u8; 6]>> {
    let mut all: Vec<[u8; 6]> = network.into_iter().chain(shared).collect();
    all.dedup();
    (!all.is_empty()).then_some(all)
}

/// The hardware address behind an address on this computer's own local network, given as a number or by name. Windows
/// answers for no other, and only for IPv4.
fn ask_network(address: &str) -> Option<[u8; 6]> {
    let (host, port) = crate::remote::parse(address)?;
    let found = (host.as_str(), port).to_socket_addrs().ok()?;
    let networks = networks();
    let local = |a: std::net::SocketAddr| match a.ip() {
        std::net::IpAddr::V4(to) if networks.iter().any(|(ip, mask)| on_one(to, *ip, *mask) && to != *ip) => Some(to),
        _ => None,
    };
    let to = found.filter_map(local).next()?;
    let mut mac = [0u8; 8];
    let mut size = 6u32;
    let asked = unsafe { SendARP(u32::from_ne_bytes(to.octets()), 0, mac.as_mut_ptr() as *mut _, &mut size) };
    (asked == 0 && size == 6).then(|| mac[..6].try_into().ok()).flatten().filter(|m| read_mac(&write_mac(m)).is_some())
}

/// Whether two addresses are on one network. A network of a single address, as Tailscale's are, holds no other.
fn on_one(a: Ipv4Addr, b: Ipv4Addr, mask: Ipv4Addr) -> bool {
    let mask = u32::from(mask);
    mask != 0 && mask != u32::MAX && u32::from(a) & mask == u32::from(b) & mask
}

/// This computer's own IPv4 addresses, each with its network's mask, but for the one that is always itself.
fn networks() -> Vec<(Ipv4Addr, Ipv4Addr)> {
    let mut size = 0u32;
    unsafe {
        let _ = GetIpAddrTable(None, &mut size, false);
        if size == 0 {
            return Vec::new();
        }
        // Whole numbers, so that the table is aligned as Windows writes it.
        let mut room = vec![0u32; size as usize / 4 + 1];
        let table = room.as_mut_ptr() as *mut MIB_IPADDRTABLE;
        if GetIpAddrTable(Some(table), &mut size, false) != 0 {
            return Vec::new();
        }
        let rows: &[MIB_IPADDRROW_XP] = std::slice::from_raw_parts((*table).table.as_ptr(), (*table).dwNumEntries as usize);
        rows.iter()
            .map(|r| (Ipv4Addr::from(r.dwAddr.to_ne_bytes()), Ipv4Addr::from(r.dwMask.to_ne_bytes())))
            .filter(|(ip, _)| !ip.is_loopback() && !ip.is_unspecified())
            .collect()
    }
}

/// The wake signal: six bytes of ones, then the hardware address sixteen times.
fn signal(mac: &[u8; 6]) -> Vec<u8> {
    let mut all = vec![0xff; 6];
    for _ in 0..16 {
        all.extend_from_slice(mac);
    }
    all
}

/// Sends the signal for the computer listed at an address onto each local network. False when there is no address to
/// wake or it could be sent nowhere.
pub fn send(address: &str) -> bool {
    let signals: Vec<Vec<u8>> = known(address).unwrap_or_default().iter().map(signal).collect();
    // A test sends nothing onto the network it runs on.
    let mut sent = cfg!(test);
    for (ip, mask) in if sent { Vec::new() } else { networks() } {
        let Ok(socket) = UdpSocket::bind((ip, 0)) else { continue };
        if socket.set_broadcast(true).is_err() {
            continue;
        }
        // To everyone on this network, by its own address and by the general one; some adapters pass on only one.
        let everyone = Ipv4Addr::from(u32::from(ip) | !u32::from(mask));
        for to in [everyone, Ipv4Addr::BROADCAST] {
            for signal in &signals {
                sent |= socket.send_to(signal, (to, 9)).is_ok();
            }
        }
    }
    if sent {
        let mut said = SENT.lock().unwrap();
        said.retain(|s| s.0 != address.trim() && s.1.elapsed() < SAID_FOR);
        said.push((address.trim().to_string(), Instant::now()));
    }
    sent
}

/// Whether the signal went out within the last minute, for the words beside the button.
pub fn just_sent(address: &str) -> bool {
    SENT.lock().unwrap().iter().any(|s| s.0 == address.trim() && s.1.elapsed() < SAID_FOR)
}

/// For the panel's picture.
#[cfg(test)]
pub fn keep_for_test(address: &str, mac: [u8; 6]) {
    KNOWN.lock().unwrap().get_or_insert_default().push((address.to_string(), vec![mac]));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_signal_names_the_computer_sixteen_times() {
        let s = signal(&[1, 2, 3, 4, 5, 6]);
        assert_eq!(s.len(), 102);
        assert!(s[..6].iter().all(|b| *b == 0xff) && s[6..].chunks(6).all(|c| c == [1, 2, 3, 4, 5, 6]));
    }

    #[test]
    fn kept_addresses_read_back_and_only_the_local_network_is_asked() {
        let known = vec![("192.0.2.9:8770".to_string(), vec![[0, 1, 2, 3, 4, 5]]), ("nas:8770".to_string(), vec![[2, 0, 0, 0, 0, 1], [0, 1, 2, 3, 4, 6]])];
        assert_eq!(decode(&encode(&known)), known);
        let (a, b) = ([0, 1, 2, 3, 4, 5], [0, 1, 2, 3, 4, 6]);
        assert_eq!(together(Some(a), Some(a)), Some(vec![a]));
        assert_eq!(together(Some(a), Some(b)), Some(vec![a, b]));
        assert_eq!((together(None, Some(b)), together(None, None)), (Some(vec![b]), None));
        // The Wi-Fi's address by the network, and the cable's from the meters, which the service does not give.
        let (both, one, other) = (Some(vec![a, b]), Some(vec![a]), Some(vec![[2, 0, 0, 0, 0, 9]]));
        assert_eq!(from_now_on(both.clone(), one.clone(), true), both);
        assert_eq!(from_now_on(both.clone(), None, true), both);
        assert_eq!(from_now_on(both.clone(), one.clone(), false), one, "the meters no longer share it");
        assert_eq!(from_now_on(both.clone(), other.clone(), true), other, "another computer is there now");
        assert_eq!((from_now_on(None, one.clone(), true), from_now_on(both.clone(), None, false)), (one, both));
        assert!(decode("nas:1|not an address\n|00:01:02:03:04:05\nplain").is_empty());
        let ip = |t: &str| t.parse::<Ipv4Addr>().unwrap();
        assert!(on_one(ip("192.0.2.9"), ip("192.0.2.20"), ip("255.255.255.0")));
        assert!(!on_one(ip("198.51.100.9"), ip("192.0.2.20"), ip("255.255.255.0")));
        assert!(!on_one(ip("100.64.0.5"), ip("100.64.0.9"), ip("255.255.255.255")), "Tailscale");
        assert!(networks().iter().all(|n| !n.0.is_loopback()));
    }
}
