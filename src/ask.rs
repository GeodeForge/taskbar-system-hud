//! The Windows side of watched.rs: it asks Windows which services and programs run, which way leads out of this
//! computer, whether an address answers a ping, and what the Security Center and the system drive say. It only reads,
//! with the rights any account has. Checked on 2026-12-24 against Microsoft's pages for each call; the values of the
//! drive's BitLocker property have no page there, and are those that Windows' own list of the property names.

use crate::watched::{Got, Guard, Protection, Route, Watched, PATIENCE};
use std::collections::HashSet;
use std::ffi::c_void;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, SocketAddrV6};
use windows::core::{s, w, HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::NetworkManagement::IpHelper::*;
use windows::Win32::Networking::WinSock::{AF_INET, AF_INET6, AF_UNSPEC, SOCKADDR_IN6, SOCKADDR_INET};
use windows::Win32::System::Com::{CoCreateInstance, CoIncrementMTAUsage, IBindCtx, CLSCTX_ALL};
use windows::Win32::System::Diagnostics::ToolHelp::*;
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32};
use windows::Win32::System::SecurityCenter::*;
use windows::Win32::System::Services::*;
use windows::Win32::UI::Shell::PropertiesSystem::PSGetPropertyKeyFromName;
use windows::Win32::UI::Shell::{IShellItem2, SHCreateItemFromParsingName};

/// Keeps COM up for as long as the program runs, for the calls that go through it, from whichever thread. A thread that
/// started it for itself and then ended would take it from the others.
pub fn ready() {
    static UP: std::sync::Once = std::sync::Once::new();
    UP.call_once(|| {
        let _ = unsafe { CoIncrementMTAUsage() };
    });
}

/// The file names of the programs that run, in small letters.
fn programs() -> Option<HashSet<String>> {
    let mut found = HashSet::new();
    unsafe {
        let all = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0).ok()?;
        let mut one = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut more = Process32FirstW(all, &mut one).is_ok();
        while more {
            let long = one.szExeFile.iter().position(|c| *c == 0).unwrap_or(one.szExeFile.len());
            found.insert(String::from_utf16_lossy(&one.szExeFile[..long]).to_lowercase());
            more = Process32NextW(all, &mut one).is_ok();
        }
        let _ = CloseHandle(all);
    }
    (!found.is_empty()).then_some(found)
}

/// Whether a service runs, by its own name or by the one Windows shows for it. The outer None: there is no such service.
unsafe fn service(manager: SC_HANDLE, name: &str) -> Option<Option<bool>> {
    let open = |name: PCWSTR| OpenServiceW(manager, name, SERVICE_QUERY_STATUS);
    let missing = |why: &windows::core::Error| why.code() == ERROR_SERVICE_DOES_NOT_EXIST.to_hresult() || why.code() == ERROR_INVALID_NAME.to_hresult();
    let mut opened = open(PCWSTR(HSTRING::from(name).as_ptr()));
    if opened.as_ref().is_err_and(missing) {
        let mut own = [0u16; 257];
        let mut size = own.len() as u32;
        if GetServiceKeyNameW(manager, &HSTRING::from(name), Some(PWSTR(own.as_mut_ptr())), &mut size).is_ok() {
            opened = open(PCWSTR(own.as_ptr()));
        }
    }
    let one = match opened {
        Ok(one) => one,
        Err(why) if missing(&why) => return None,
        Err(_) => return Some(None),
    };
    let mut now = SERVICE_STATUS::default();
    let read = QueryServiceStatus(one, &mut now).is_ok();
    let _ = CloseServiceHandle(one);
    // One that starts, or goes on after a pause, is on its way. One that is paused does not do its work.
    let runs = [SERVICE_RUNNING, SERVICE_START_PENDING, SERVICE_CONTINUE_PENDING].contains(&now.dwCurrentState);
    Some(read.then_some(runs))
}

/// Whether each runs: a service where there is one of that name, else a program by its file name.
pub fn running(names: &[String]) -> Vec<Watched> {
    if names.is_empty() {
        return Vec::new();
    }
    let programs = programs();
    let is_program = |name: &str| {
        let name = name.to_lowercase();
        programs.as_ref().map(|p| p.contains(&name) || p.contains(&format!("{name}.exe")))
    };
    unsafe {
        let manager = OpenSCManagerW(None, None, SC_MANAGER_CONNECT).ok();
        let all = names
            .iter()
            .map(|name| {
                let running = match manager {
                    _ if name.to_lowercase().ends_with(".exe") => is_program(name),
                    Some(manager) => service(manager, name).unwrap_or_else(|| is_program(name)),
                    // Without the services only a program that runs can be told.
                    None => is_program(name).filter(|r| *r),
                };
                Watched { name: name.clone(), running }
            })
            .collect();
        if let Some(manager) = manager {
            let _ = CloseServiceHandle(manager);
        }
        all
    }
}

fn address(from: &SOCKADDR_INET, interface: u32) -> Option<SocketAddr> {
    unsafe {
        let ip: IpAddr = match from.si_family {
            AF_INET => Ipv4Addr::from(from.Ipv4.sin_addr.S_un.S_addr.to_ne_bytes()).into(),
            AF_INET6 => {
                let ip = Ipv6Addr::from(from.Ipv6.sin6_addr.u.Byte);
                // An address of the link alone says nothing without the adapter it is on.
                return (!ip.is_unspecified()).then(|| SocketAddrV6::new(ip, 0, 0, interface).into());
            }
            _ => return None,
        };
        (!ip.is_unspecified()).then(|| SocketAddr::new(ip, 0))
    }
}

/// The hardware address of a router, if Windows has it from an answer. Nothing is sent for it.
fn card(way: &MIB_IPFORWARD_ROW2) -> Option<[u8; 6]> {
    let mut row = MIB_IPNET_ROW2 { Address: way.NextHop, InterfaceIndex: way.InterfaceIndex, InterfaceLuid: way.InterfaceLuid, ..Default::default() };
    unsafe { GetIpNetEntry2(&mut row) }.ok().ok()?;
    let card = <[u8; 6]>::try_from(&row.PhysicalAddress[..6]).ok()?;
    (row.PhysicalAddressLength == 6 && card != [0; 6]).then_some(card)
}

/// The routes that lead everywhere, the best first: over a real adapter before a VPN's, IPv4 before IPv6, then by the
/// cost that Windows goes by.
pub fn route() -> Route {
    let (mut real, mut tunnels) = (Vec::new(), Vec::new());
    crate::sample::each_connected(|a, is_real| {
        let number = unsafe { a.InterfaceLuid.Value };
        if is_real {
            real.push(number);
        } else if a.Type != IF_TYPE_SOFTWARE_LOOPBACK {
            tunnels.push(number);
        }
    });
    let mut found: Vec<((bool, bool, u32), Option<SocketAddr>, Option<[u8; 6]>)> = Vec::new();
    unsafe {
        let mut table: *mut MIB_IPFORWARD_TABLE2 = std::ptr::null_mut();
        if GetIpForwardTable2(AF_UNSPEC, &mut table).is_ok() && !table.is_null() {
            let rows = std::slice::from_raw_parts((*table).Table.as_ptr(), (*table).NumEntries as usize);
            for r in rows.iter().filter(|r| r.DestinationPrefix.PrefixLength == 0 && !r.Loopback) {
                let family = r.DestinationPrefix.Prefix.si_family;
                let mut over = MIB_IPINTERFACE_ROW { Family: family, InterfaceLuid: r.InterfaceLuid, ..Default::default() };
                if GetIpInterfaceEntry(&mut over).is_err() || !over.Connected {
                    continue;
                }
                let router = address(&r.NextHop, r.InterfaceIndex);
                let rank = (router.is_none() || !real.contains(&r.InterfaceLuid.Value), family != AF_INET, r.Metric.saturating_add(over.Metric));
                found.push((rank, router, router.and_then(|_| card(r))));
            }
            FreeMibTable(table as *const c_void);
        }
    }
    found.sort_by_key(|f| f.0);
    let best = found.first();
    Route { up: !real.is_empty() || !found.is_empty(), out: !found.is_empty(), router: best.and_then(|f| f.1), card: best.and_then(|f| f.2), tunnels }
}

/// One ping, with 32 bytes that say nothing.
pub fn ping(to: SocketAddr) -> Got {
    const SENT: [u8; 32] = [b'.'; 32];
    const SUCCESS: u32 = 0;
    // Whole numbers, so that the answer is aligned; with room for the bytes sent, an error message and a status block.
    let mut room = [0u64; 64];
    let size = size_of_val(&room) as u32;
    let (sent, long, wait) = (SENT.as_ptr() as *const c_void, SENT.len() as u16, PATIENCE.as_millis() as u32);
    let into = room.as_mut_ptr() as *mut c_void;
    let answer = unsafe {
        match to {
            SocketAddr::V4(to) => {
                let Ok(line) = IcmpCreateFile() else { return Got::Cannot };
                let count = IcmpSendEcho(line, u32::from_ne_bytes(to.ip().octets()), sent, long, None, into, size, wait);
                let _ = IcmpCloseHandle(line);
                let reply = *(into as *const ICMP_ECHO_REPLY);
                (count > 0).then_some((reply.Status, reply.RoundTripTime))
            }
            SocketAddr::V6(to) => {
                let Ok(line) = Icmp6CreateFile() else { return Got::Cannot };
                let mut target = SOCKADDR_IN6 { sin6_family: AF_INET6, ..Default::default() };
                target.sin6_addr.u.Byte = to.ip().octets();
                target.Anonymous.sin6_scope_id = to.scope_id();
                let from = SOCKADDR_IN6 { sin6_family: AF_INET6, ..Default::default() };
                let count = Icmp6SendEcho2(line, None, None, None, &from, &target, sent, long, None, into, size, wait);
                let _ = IcmpCloseHandle(line);
                let reply = (into as *const ICMPV6_ECHO_REPLY_LH).read_unaligned();
                (count > 0).then_some((reply.Status, reply.RoundTripTime))
            }
        }
    };
    // An answer can also be another device's word that there is no way there.
    answer.filter(|a| a.0 == SUCCESS).map_or(Got::Lost, |a| Got::Answer(a.1))
}

/// What the Security Center says of one part. Windows Server has none, and then this call may be missing, so it is
/// looked up and not linked.
fn health(part: WSC_SECURITY_PROVIDER) -> Option<WSC_SECURITY_PROVIDER_HEALTH> {
    type Ask = unsafe extern "system" fn(u32, *mut WSC_SECURITY_PROVIDER_HEALTH) -> i32;
    unsafe {
        let library = LoadLibraryExW(w!("wscapi.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok()?;
        let ask = std::mem::transmute::<unsafe extern "system" fn() -> isize, Ask>(GetProcAddress(library, s!("WscGetSecurityProviderHealth"))?);
        let mut health = WSC_SECURITY_PROVIDER_HEALTH::default();
        let code = ask(part.0 as u32, &mut health);
        said(code, health)
    }
}

/// Only S_OK is an answer. While the Security Center's service does not run, the call gives S_FALSE and "poor", which
/// says nothing of the antivirus itself.
fn said(code: i32, health: WSC_SECURITY_PROVIDER_HEALTH) -> Option<WSC_SECURITY_PROVIDER_HEALTH> {
    (code == S_OK.0).then_some(health)
}

/// Whether one of the antivirus programs that Windows knows of is on.
fn any_antivirus_on() -> Option<bool> {
    unsafe {
        let all: IWSCProductList = CoCreateInstance(&WSCProductList, None, CLSCTX_ALL).ok()?;
        all.Initialize(WSC_SECURITY_PROVIDER_ANTIVIRUS).ok()?;
        let count = all.Count().ok()?;
        let states: Option<Vec<_>> = (0..count as u32).map(|i| all.get_Item(i).and_then(|p| p.ProductState()).ok()).collect();
        Some(states?.contains(&WSC_SECURITY_PRODUCT_STATE_ON))
    }
}

/// "Poor" can mean that the antivirus is off or that it is on and its lists are old, so its own state decides. Where
/// that cannot be read, it is not said to be off.
fn antivirus_from(health: Option<WSC_SECURITY_PROVIDER_HEALTH>, on: impl FnOnce() -> Option<bool>) -> Guard {
    match health {
        Some(WSC_SECURITY_PROVIDER_HEALTH_GOOD) => Guard::On,
        Some(WSC_SECURITY_PROVIDER_HEALTH_POOR | WSC_SECURITY_PROVIDER_HEALTH_SNOOZE) => {
            if on() == Some(false) {
                Guard::Off
            } else {
                Guard::Weak
            }
        }
        _ => Guard::Unknown,
    }
}

/// For the firewall "poor" is that it is off, whether it is Windows' own or another's.
fn firewall_from(health: Option<WSC_SECURITY_PROVIDER_HEALTH>) -> Guard {
    match health {
        Some(WSC_SECURITY_PROVIDER_HEALTH_GOOD) => Guard::On,
        Some(WSC_SECURITY_PROVIDER_HEALTH_POOR | WSC_SECURITY_PROVIDER_HEALTH_SNOOZE) => Guard::Off,
        _ => Guard::Unknown,
    }
}

/// What File Explorer knows of the system drive's BitLocker. Asking BitLocker itself takes an administrator.
fn bitlocker() -> Option<i32> {
    unsafe {
        let drive = std::env::var("SystemDrive").ok()?;
        let mut key = PROPERTYKEY::default();
        PSGetPropertyKeyFromName(w!("System.Volume.BitLockerProtection"), &mut key).ok()?;
        let item: IShellItem2 = SHCreateItemFromParsingName(&HSTRING::from(format!("{drive}\\")), None::<&IBindCtx>).ok()?;
        item.GetInt32(&key).ok()
    }
}

/// Windows' own names for the values: 1 on, 2 off, 3 encrypting, 4 decrypting, 5 suspended, 6 locked, 7 not encryptable,
/// 8 waiting for activation. A locked drive is protected, though a running system's own drive never is locked.
fn bitlocker_from(value: Option<i32>) -> Guard {
    match value {
        Some(1 | 6) => Guard::On,
        Some(2 | 7) => Guard::Off,
        Some(3 | 4 | 5 | 8) => Guard::Paused,
        _ => Guard::Unknown,
    }
}

pub fn read_protection() -> Option<Protection> {
    Some(Protection {
        antivirus: antivirus_from(health(WSC_SECURITY_PROVIDER_ANTIVIRUS), any_antivirus_on),
        firewall: firewall_from(health(WSC_SECURITY_PROVIDER_FIREWALL)),
        bitlocker: bitlocker_from(bitlocker()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_windows_cannot_say_is_unknown() {
        assert_eq!(said(S_OK.0, WSC_SECURITY_PROVIDER_HEALTH_GOOD), Some(WSC_SECURITY_PROVIDER_HEALTH_GOOD));
        // The Security Center does not run: "poor" comes with S_FALSE.
        assert_eq!(said(S_FALSE.0, WSC_SECURITY_PROVIDER_HEALTH_POOR), None);
        let poor = Some(WSC_SECURITY_PROVIDER_HEALTH_POOR);
        let av = |health, on| antivirus_from(health, || on);
        assert_eq!([av(poor, Some(false)), av(poor, Some(true)), av(poor, None)], [Guard::Off, Guard::Weak, Guard::Weak]);
        assert_eq!(av(Some(WSC_SECURITY_PROVIDER_HEALTH_GOOD), None), Guard::On);
        assert_eq!([av(None, Some(true)), av(Some(WSC_SECURITY_PROVIDER_HEALTH_NOTMONITORED), Some(true))], [Guard::Unknown; 2]);
        assert_eq!([firewall_from(poor), firewall_from(None), firewall_from(Some(WSC_SECURITY_PROVIDER_HEALTH_NOTMONITORED))], [Guard::Off, Guard::Unknown, Guard::Unknown]);
        let b = [1, 2, 3, 4, 5, 6, 7, 8, 9].map(|v| bitlocker_from(Some(v)));
        use Guard::{Off, On, Paused, Unknown};
        assert_eq!(b, [On, Off, Paused, Paused, Paused, On, Off, Paused, Unknown]);
        assert_eq!(bitlocker_from(None), Unknown);
    }

    /// The print service and the service manager's own event log are on every Windows; the second always runs.
    #[test]
    fn a_service_is_found_by_either_name() {
        let state = |name: &str| running(&[name.to_string()])[0].running;
        assert_eq!(state("EventLog"), Some(true));
        assert_eq!(state("eventlog"), Some(true));
        unsafe {
            let manager = OpenSCManagerW(None, None, SC_MANAGER_CONNECT).unwrap();
            assert_eq!(service(manager, "no such service here"), None);
            let mut shown = [0u16; 257];
            let mut size = shown.len() as u32;
            GetServiceDisplayNameW(manager, w!("EventLog"), Some(PWSTR(shown.as_mut_ptr())), &mut size).unwrap();
            assert_eq!(state(&String::from_utf16_lossy(&shown[..size as usize])), Some(true));
            let _ = CloseServiceHandle(manager);
        }
    }

    #[test]
    fn this_computer_answers_itself() {
        assert!(matches!(ping("127.0.0.1:0".parse().unwrap()), Got::Answer(_)));
        assert!(matches!(ping("[::1]:0".parse().unwrap()), Got::Answer(_) | Got::Lost));
        // Reserved for documents, so nothing answers there (RFC 5737).
        assert_eq!(ping("192.0.2.1:0".parse().unwrap()), Got::Lost);
    }

    /// From threads that end at once, as "Check now" asks. Were COM started on each, its end would take COM from every
    /// other thread, and the program would fall over.
    #[test]
    fn the_protection_is_read_from_threads_that_end() {
        for _ in 0..3 {
            let read = std::thread::spawn(|| {
                ready();
                read_protection()
            });
            let p = read.join().unwrap().unwrap();
            println!("{p:?}");
            assert_ne!(p.bitlocker, Guard::Weak);
        }
    }
}
