//! Another computer's meters, read once a second from the web page that Taskbar System HUD for Linux serves, and
//! shown beside this computer's own. Only its /now address is read; nothing is sent but the request: no Windows
//! sign-in, no cookies, and no redirect is followed.

use crate::{Name, OWN_KEY};
use std::ffi::c_void;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use windows::core::{w, HSTRING, PCWSTR};
use windows::Data::Json::JsonObject;
use windows::Win32::Networking::WinHttp::*;
use windows::Win32::System::Registry::*;

pub const ADDRESS: Name = name!("RemoteAddress");
/// The meters' positions for the other computer: its CPU, RAM, GPU and Net. Its GPU shows only once it has
/// reported one.
pub const CPU: usize = 4;
pub const RAM: usize = 5;
pub const GPU: usize = 6;
pub const NET: usize = 7;
pub const BITS: u8 = 1 << CPU | 1 << RAM | 1 << NET;
const LONGEST: usize = 64 * 1024;
/// After this long without an answer the other computer's figures show as missing.
pub const STALE: Duration = Duration::from_secs(5);
const LONGEST_ADDRESS: usize = 100;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Reading {
    pub host: String,
    pub cpu: Option<f64>,
    pub ram: Option<f64>,
    pub ram_used: Option<f64>,
    pub ram_total: Option<f64>,
    pub cpu_heat: Option<f64>,
    pub gpu: Option<f64>,
    pub gpu_used: Option<f64>,
    pub gpu_total: Option<f64>,
    pub gpu_heat: Option<f64>,
    pub down: Option<f64>,
    pub up: Option<f64>,
}

static LATEST: Mutex<Option<(Reading, Instant)>> = Mutex::new(None);

/// The other computer's latest figures, if they are fresh.
pub fn latest() -> Option<Reading> {
    LATEST.lock().unwrap().as_ref().filter(|(_, at)| at.elapsed() < STALE).map(|r| r.0.clone())
}

/// The address saved in Settings, as written there.
pub fn saved() -> String {
    let mut text = [0u16; 256];
    let mut size = size_of_val(&text) as u32;
    let read = unsafe {
        RegGetValueW(HKEY_CURRENT_USER, OWN_KEY, ADDRESS, RRF_RT_REG_SZ, None, Some(text.as_mut_ptr() as *mut _), Some(&mut size))
    };
    if read.is_err() {
        return String::new();
    }
    String::from_utf16_lossy(&text[..(size as usize / 2).saturating_sub(1).min(text.len())]).trim().to_string()
}

pub fn save(address: &str) -> bool {
    let wide: Vec<u16> = address.trim().encode_utf16().chain([0]).collect();
    unsafe {
        RegSetKeyValueW(HKEY_CURRENT_USER, OWN_KEY, ADDRESS, REG_SZ.0, Some(wide.as_ptr() as *const _), (wide.len() * 2) as u32)
            .is_ok()
    }
}

/// The host and port in an address such as 100.64.0.5:8770 or http://nas.local:8770/. None if it is not one.
pub fn parse(text: &str) -> Option<(String, u16)> {
    let text = text.trim();
    if text.is_empty() || text.len() > LONGEST_ADDRESS {
        return None;
    }
    let text = text.strip_prefix("http://").unwrap_or(text);
    let text = text.strip_suffix('/').unwrap_or(text);
    let (host, port) = if let Some(rest) = text.strip_prefix('[') {
        let (inside, after) = rest.split_once(']')?;
        (inside, after.strip_prefix(':')?)
    } else {
        text.rsplit_once(':')?
    };
    let fine = |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | ':');
    if host.is_empty() || !host.chars().all(fine) {
        return None;
    }
    let port: u16 = port.parse().ok().filter(|p| *p > 0)?;
    Some((host.to_string(), port))
}

struct Handle(*mut c_void);

impl Handle {
    fn new(raw: *mut c_void) -> Option<Handle> {
        (!raw.is_null()).then_some(Handle(raw))
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            let _ = WinHttpCloseHandle(self.0);
        }
    }
}

fn fetch(host: &str, port: u16) -> Option<Vec<u8>> {
    unsafe {
        // Straight to the address: a computer on the home network or a private VPN is not reached through a proxy.
        let session = Handle::new(WinHttpOpen(w!("taskbar-system-hud"), WINHTTP_ACCESS_TYPE_NO_PROXY, PCWSTR::null(), PCWSTR::null(), 0))?;
        WinHttpSetTimeouts(session.0, 2000, 2000, 2000, 2000).ok()?;
        let connection = Handle::new(WinHttpConnect(session.0, &HSTRING::from(host), port, 0))?;
        let request = Handle::new(WinHttpOpenRequest(
            connection.0,
            w!("GET"),
            w!("/now"),
            PCWSTR::null(),
            PCWSTR::null(),
            std::ptr::null(),
            WINHTTP_OPEN_REQUEST_FLAGS(0),
        ))?;
        // A redirect would take the request somewhere the person did not name.
        let never = WINHTTP_OPTION_REDIRECT_POLICY_NEVER;
        WinHttpSetOption(Some(request.0), WINHTTP_OPTION_REDIRECT_POLICY, Some(&never.to_ne_bytes())).ok()?;
        // A page that asks for Windows sign-in gets no answer to it: WinHTTP would otherwise offer the person's
        // Windows account to whatever answers at the address. Cookies are not kept or sent either.
        let off = WINHTTP_DISABLE_AUTHENTICATION | WINHTTP_DISABLE_COOKIES;
        WinHttpSetOption(Some(request.0), WINHTTP_OPTION_DISABLE_FEATURE, Some(&off.to_ne_bytes())).ok()?;
        let high = WINHTTP_AUTOLOGON_SECURITY_LEVEL_HIGH;
        WinHttpSetOption(Some(request.0), WINHTTP_OPTION_AUTOLOGON_POLICY, Some(&high.to_ne_bytes())).ok()?;
        WinHttpSendRequest(request.0, None, None, 0, 0, 0).ok()?;
        WinHttpReceiveResponse(request.0, std::ptr::null_mut()).ok()?;
        let mut status = 0u32;
        let mut size = 4u32;
        WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some(&mut status as *mut u32 as *mut _),
            &mut size,
            std::ptr::null_mut(),
        )
        .ok()?;
        if status != 200 {
            return None;
        }
        let mut body = Vec::new();
        let mut buffer = [0u8; 8192];
        loop {
            let mut got = 0u32;
            WinHttpReadData(request.0, buffer.as_mut_ptr() as *mut _, buffer.len() as u32, &mut got).ok()?;
            if got == 0 {
                return Some(body);
            }
            body.extend_from_slice(&buffer[..got as usize]);
            if body.len() > LONGEST {
                return None;
            }
        }
    }
}

/// Reads the figures out of the page's answer, keeping only those that make sense.
pub fn read(body: &[u8]) -> Option<Reading> {
    let text = std::str::from_utf8(body).ok()?;
    let object = JsonObject::Parse(&HSTRING::from(text)).ok()?;
    let number = |name: &str, most: f64| {
        let name = HSTRING::from(name);
        object.GetNamedNumber(&name).ok().filter(|v| v.is_finite() && (0.0..=most).contains(v))
    };
    let host = object.GetNamedString(&HSTRING::from("host")).map(|h| crate::detail::tidy(&h.to_string())).unwrap_or_default();
    // Marks that turn text around (right-to-left overrides and isolates) could make the name read as something else.
    let turns = |c: &char| matches!(c, '\u{061c}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}');
    let mut host: String = host.chars().filter(|c| !turns(c)).take(24).collect();
    if host.is_empty() {
        host = crate::lang::tr("Other").into();
    }
    Some(Reading {
        host,
        cpu: number("cpu", 100.0),
        ram: number("ram", 100.0),
        ram_used: number("ramUsed", 1e15),
        ram_total: number("ramTotal", 1e15),
        cpu_heat: number("cpuHeat", 200.0),
        gpu: number("gpu", 100.0),
        gpu_used: number("gpuUsed", 1e15),
        gpu_total: number("gpuTotal", 1e15),
        gpu_heat: number("gpuHeat", 200.0),
        down: number("down", 1e12),
        up: number("up", 1e12),
    })
}

/// Reads the other computer once a second while an address is saved. A new address is taken up within seconds.
pub fn start() {
    std::thread::spawn(|| {
        let mut checked = Instant::now() - Duration::from_secs(60);
        let mut address = None;
        loop {
            if checked.elapsed() >= Duration::from_secs(5) {
                address = parse(&saved());
                checked = Instant::now();
            }
            let began = Instant::now();
            match &address {
                Some((host, port)) => {
                    if let Some(reading) = fetch(host, *port).as_deref().and_then(read) {
                        *LATEST.lock().unwrap() = Some((reading, Instant::now()));
                    }
                }
                None => *LATEST.lock().unwrap() = None,
            }
            std::thread::sleep(Duration::from_secs(1).saturating_sub(began.elapsed()));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_are_read_the_ways_people_write_them() {
        assert_eq!(parse("100.64.0.5:8770"), Some(("100.64.0.5".into(), 8770)));
        assert_eq!(parse(" http://nas.local:8770/ "), Some(("nas.local".into(), 8770)));
        assert_eq!(parse("[fd7a:115c::1]:80"), Some(("fd7a:115c::1".into(), 80)));
        for wrong in ["", "nas.local", "nas:0", "nas:99999", "a b:80", "nas:80/x", "https://nas:443", "user@nas:80"] {
            assert_eq!(parse(wrong), None, "{wrong}");
        }
    }

    #[test]
    #[ignore = "reads a real computer's page; set REMOTE_ADDRESS"]
    fn live_fetch() {
        let (host, port) = parse(&std::env::var("REMOTE_ADDRESS").unwrap()).unwrap();
        let body = fetch(&host, port).expect("an answer");
        println!("{:?}", read(&body).expect("figures"));
    }

    #[test]
    fn figures_that_make_no_sense_are_left_out() {
        let body = br#"{"host":"home-server\u0007","cpu":12.5,"ram":250,"ramUsed":1e9,"ramTotal":16e9,"cpuHeat":null,"down":-5,"up":1024}"#;
        let r = read(body).unwrap();
        assert_eq!(r.host, "home-server");
        assert_eq!((r.cpu, r.ram, r.cpu_heat, r.down, r.up), (Some(12.5), None, None, None, Some(1024.0)));
        assert_eq!(r.gpu, None);
        let with_gpu = read(br#"{"host":"pc","gpu":31,"gpuUsed":2e9,"gpuTotal":8e9,"gpuHeat":66,"cpu":5}"#).unwrap();
        assert_eq!((with_gpu.gpu, with_gpu.gpu_total, with_gpu.gpu_heat), (Some(31.0), Some(8e9), Some(66.0)));
        assert_eq!(read(br#"{"gpu":101}"#).unwrap().gpu, None);
        assert_eq!(read(b"not json"), None);
        assert_eq!(read(br#"{"cpu":"x"}"#).unwrap().host, "Other");
        // A right-to-left override is taken out of the name.
        assert_eq!(read("{\"host\":\"nas\u{202e}gnp.exe\u{2066}\"}".as_bytes()).unwrap().host, "nasgnp.exe");
        assert_eq!(read("{\"host\":\"\u{202e}\"}".as_bytes()).unwrap().host, "Other");
    }
}
