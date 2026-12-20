//! Another computer's meters, read once a second from the web page that Taskbar System HUD for Linux serves, or from
//! the figures another Windows computer shares (share.rs), and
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

/// The 0.2.0 setting: one address. It is read once as the first of the list, and still written with the first address,
/// so that going back to 0.2.0 keeps it.
pub const ADDRESS: Name = name!("RemoteAddress");
/// One line for each other computer: its address, then `|` and how it is shown, such as 100.64.0.5:8770|graphs.
pub const ADDRESSES: Name = name!("RemoteAddresses");
/// How this computer's own meters are shown, in the same words as another's: graphs, small or panel.
pub const OWN_SHOW: Name = name!("OwnShow");
/// Where on the taskbar the meters go (place::Spot).
pub const SPOT: Name = name!("MeterSpot");
/// How many other computers the meters can show.
pub const MOST: usize = crate::pack::OTHERS;
/// Each computer's four meters: CPU, RAM, GPU and Net, in place::Modules from 4 + 4k. Its GPU shows only once it has
/// reported one.
pub const fn first_meter(k: usize) -> usize {
    4 + 4 * k
}
pub const fn bits(k: usize) -> u128 {
    0b1011 << first_meter(k)
}
pub const fn gpu_bit(k: usize) -> u128 {
    1 << (first_meter(k) + 2)
}
const LONGEST: usize = 64 * 1024;
/// After this long without an answer the other computer's figures show as missing.
pub const STALE: Duration = Duration::from_secs(5);
const LONGEST_ADDRESS: usize = 100;

/// Where a computer's meters are shown.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Show {
    /// On the taskbar with graphs, which they keep longest when room runs out, and in the panel.
    #[default]
    Graphs,
    /// On the taskbar without graphs, and in the panel.
    Small,
    /// Only in the panel.
    Panel,
    /// On the taskbar as four small bars over the start of its name, and in the panel.
    Mini,
}

impl Show {
    pub const ALL: [(Show, &'static str); 4] = [
        (Show::Graphs, texts!("taskbar graphs")),
        (Show::Small, texts!("small taskbar")),
        (Show::Mini, texts!("mini bars")),
        (Show::Panel, texts!("panel only")),
    ];

    pub fn word(self) -> &'static str {
        match self {
            Show::Graphs => "graphs",
            Show::Small => "small",
            Show::Panel => "panel",
            Show::Mini => "mini",
        }
    }

    pub fn from_word(word: &str) -> Show {
        match word.trim() {
            "small" => Show::Small,
            "panel" => Show::Panel,
            "mini" => Show::Mini,
            _ => Show::Graphs,
        }
    }
}

/// One other computer, as listed in Settings.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Wanted {
    pub address: String,
    pub show: Show,
}

/// The list as saved: one line for each computer, empty places kept so each computer keeps its place in the log.
pub fn decode(text: &str) -> [Wanted; MOST] {
    let mut list: [Wanted; MOST] = Default::default();
    for (place, line) in list.iter_mut().zip(text.split('\n')) {
        let (address, show) = line.split_once('|').unwrap_or((line, ""));
        *place = Wanted { address: address.trim().to_string(), show: Show::from_word(show) };
    }
    list
}

pub fn encode(list: &[Wanted]) -> String {
    let lines: Vec<String> = list.iter().take(MOST).map(|w| format!("{}|{}", w.address.trim(), w.show.word())).collect();
    lines.join("\n")
}

/// How this computer's meters are shown; with graphs, until it is set.
pub fn own_show() -> Show {
    Show::from_word(&read_text(OWN_SHOW))
}

pub fn save_own_show(show: Show) -> bool {
    save_text(OWN_SHOW, show.word())
}

/// Where on the taskbar the meters go, as chosen in Settings.
pub fn spot() -> crate::place::Spot {
    crate::place::Spot::from_word(&read_text(SPOT))
}

/// The place Settings names: the chosen one or, until one is chosen, where the meters are then. With the taskbar's
/// icons on the left that is the right, so that saving another setting does not move them.
pub fn spot_shown() -> crate::place::Spot {
    use crate::place::Spot;
    match spot() {
        Spot::Unchosen if icons_on_the_left() => Spot::Right,
        Spot::Unchosen => Spot::Left,
        chosen => chosen,
    }
}

fn icons_on_the_left() -> bool {
    let (mut value, mut size) = (1u32, size_of::<u32>() as u32);
    let key = windows::core::w!("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\Advanced");
    let name = windows::core::w!("TaskbarAl");
    let read = unsafe { RegGetValueW(HKEY_CURRENT_USER, key, name, RRF_RT_REG_DWORD, None, Some(&mut value as *mut u32 as *mut _), Some(&mut size)) };
    read.is_ok() && value == 0
}

pub fn save_spot(spot: crate::place::Spot) -> bool {
    save_text(SPOT, spot.word())
}

/// The other computers listed in Settings, in their places.
pub fn saved() -> [Wanted; MOST] {
    match read_long_text(ADDRESSES) {
        Some(text) => decode(&text),
        None => decode(&read_text(ADDRESS)),
    }
}

pub fn save(list: &[Wanted]) -> bool {
    let first = list.iter().map(|w| w.address.trim()).find(|a| !a.is_empty()).unwrap_or("");
    save_text(ADDRESSES, &encode(list)) && save_text(ADDRESS, first)
}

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
    /// The other computer says its graphics are built into its processor.
    pub gpu_built_in: bool,
    pub down: Option<f64>,
    pub up: Option<f64>,
    /// Its connection's top download speed, while it checks that, from 0.4.0 on.
    pub top: Option<f64>,
    /// How many processes it runs, from 0.3.0 on; none from an older computer.
    pub processes: Option<f64>,
    /// Its drives' space and its disks' health, from 0.3.0 on; empty from an older computer.
    pub drives: crate::drives::Drives,
    /// Uptime, disk activity, updates and containers, from 0.4.0 on.
    pub more: crate::more::More,
}

/// Each place's last reading, when it came and the address it came from.
static LATEST: Mutex<[Option<(Reading, Instant, (String, u16))>; MOST]> = Mutex::new([const { None }; MOST]);

/// Other computer `k`'s latest figures, if they are fresh.
/// The last reading of place k, if it is recent and came from the address now in Settings. For the two seconds before
/// the place's thread sees a changed address, the old computer's reading is not taken for the new one's, so a notice
/// never names the old computer as silent at the new address (review034 F4).
pub fn latest(k: usize, address: &str) -> Option<Reading> {
    let wanted = parse(address)?;
    LATEST.lock().unwrap().get(k)?.as_ref().filter(|(_, at, from)| at.elapsed() < STALE && *from == wanted).map(|r| r.0.clone())
}

/// A longer piece of text, such as the list of addresses, or None if it has never been saved.
pub fn read_long_text(name: Name) -> Option<String> {
    let mut text = vec![0u16; 8192];
    let mut size = (text.len() * 2) as u32;
    let read = unsafe {
        RegGetValueW(HKEY_CURRENT_USER, OWN_KEY, name, RRF_RT_REG_SZ, None, Some(text.as_mut_ptr() as *mut _), Some(&mut size))
    };
    if read.is_err() {
        return None;
    }
    Some(String::from_utf16_lossy(&text[..(size as usize / 2).saturating_sub(1).min(text.len())]).to_string())
}

/// A piece of text saved under the program's own key, such as an address.
pub fn read_text(name: Name) -> String {
    let mut text = [0u16; 256];
    let mut size = size_of_val(&text) as u32;
    let read = unsafe {
        RegGetValueW(HKEY_CURRENT_USER, OWN_KEY, name, RRF_RT_REG_SZ, None, Some(text.as_mut_ptr() as *mut _), Some(&mut size))
    };
    if read.is_err() {
        return String::new();
    }
    String::from_utf16_lossy(&text[..(size as usize / 2).saturating_sub(1).min(text.len())]).trim().to_string()
}

pub fn save_text(name: Name, text: &str) -> bool {
    let wide: Vec<u16> = text.trim().encode_utf16().chain([0]).collect();
    unsafe {
        RegSetKeyValueW(HKEY_CURRENT_USER, OWN_KEY, name, REG_SZ.0, Some(wide.as_ptr() as *const _), (wide.len() * 2) as u32)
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
        gpu_built_in: object.GetNamedBoolean(&HSTRING::from("gpuBuiltIn")).unwrap_or(false),
        down: number("down", 1e12),
        up: number("up", 1e12),
        processes: number("processes", 1e7),
        top: number("netTop", 1e12),
        drives: drives_of(&object),
        more: more_of(&object, &number),
    })
}

/// The drives and disks another computer shares, as far as they make sense: a name, a size of at most an exabyte and
/// no more free than there is, and a health word it knows.
fn drives_of(object: &JsonObject) -> crate::drives::Drives {
    use crate::drives::{tidy, Disk, Drive, Drives, Health, MOST};
    let list = |name: &str| object.GetNamedArray(&HSTRING::from(name)).ok();
    let mut found = Drives::default();
    let field = |o: &JsonObject, name: &str| o.GetNamedString(&HSTRING::from(name)).ok().map(|t| tidy(&t.to_string()));
    let size = |o: &JsonObject, name: &str| o.GetNamedNumber(&HSTRING::from(name)).ok().filter(|v| v.is_finite() && (0.0..=1e18).contains(v));
    if let Some(drives) = list("drives") {
        for i in 0..drives.Size().unwrap_or(0).min(MOST as u32) {
            let Ok(o) = drives.GetObjectAt(i) else { continue };
            if let (Some(name), Some(total), Some(free)) = (field(&o, "name"), size(&o, "total"), size(&o, "free")) {
                if free <= total && !name.is_empty() {
                    found.drives.push(Drive { name, total: total as u64, free: free as u64 });
                }
            }
        }
    }
    let states = |name: &str| {
        let mut each = Vec::new();
        let Some(all) = list(name) else { return each };
        for i in 0..all.Size().unwrap_or(0).min(MOST as u32) {
            let Ok(o) = all.GetObjectAt(i) else { continue };
            let health = o.GetNamedString(&HSTRING::from("health")).ok().and_then(|h| Health::from_word(&h.to_string()));
            if let (Some(name), Some(health)) = (field(&o, "name"), health) {
                each.push(Disk { name, health });
            }
        }
        each
    };
    found.disks = states("disks");
    found.arrays = states("arrays");
    found
}

/// The rest of what another computer shares from 0.4.0 on, as far as it makes sense.
fn more_of(object: &JsonObject, number: &dyn Fn(&str, f64) -> Option<f64>) -> crate::more::More {
    use crate::more::{read_mac, Container, More, Standing, MOST};
    let mut containers = Vec::new();
    if let Ok(all) = object.GetNamedArray(&HSTRING::from("containers")) {
        for i in 0..all.Size().unwrap_or(0).min(MOST as u32) {
            let Ok(o) = all.GetObjectAt(i) else { continue };
            let text = |name: &str| o.GetNamedString(&HSTRING::from(name)).ok().map(|t| t.to_string());
            let name = text("name").map(|n| crate::drives::tidy(&n)).filter(|n| !n.is_empty());
            if let (Some(name), Some(standing)) = (name, text("state").and_then(|s| Standing::from_word(&s))) {
                containers.push(Container { name, standing });
            }
        }
    }
    More {
        uptime: number("uptime", 1e10).map(|v| v as u64),
        disk: number("diskRead", 1e12).zip(number("diskWrite", 1e12)),
        updates: number("updates", 1e5).map(|v| v as u32),
        restart: object.GetNamedBoolean(&HSTRING::from("restart")).unwrap_or(false),
        containers,
        mac: object.GetNamedString(&HSTRING::from("mac")).ok().and_then(|m| read_mac(&m.to_string())),
        blind: Vec::new(),
    }
}

/// Reads each other computer once a second while its address is saved, each on a thread of its own, so a computer
/// that does not answer does not hold up the others. A new address is taken up within seconds.
pub fn start() {
    for k in 0..MOST {
        std::thread::spawn(move || {
            let mut checked = Instant::now() - Duration::from_secs(60);
            let mut address = None;
            let mut written = String::new();
            let mut learned = None;
            loop {
                if checked.elapsed() >= Duration::from_secs(2) {
                    let text = saved()[k].address.clone();
                    let now = parse(&text);
                    if now != address {
                        LATEST.lock().unwrap()[k] = None;
                        address = now;
                        learned = None;
                    }
                    written = text;
                    checked = Instant::now();
                }
                let began = Instant::now();
                if let Some((host, port)) = &address {
                    if let Some(reading) = fetch(host, *port).as_deref().and_then(read) {
                        let mac = reading.more.mac;
                        LATEST.lock().unwrap()[k] = Some((reading, Instant::now(), (host.clone(), *port)));
                        // Once a minute is enough to keep the address that wakes it.
                        if learned.is_none_or(|at: Instant| at.elapsed() >= Duration::from_secs(60)) {
                            learned = Some(Instant::now());
                            // Under the address it was read from, also when the list has just changed.
                            crate::wake::learn(&written, mac);
                        }
                    }
                }
                std::thread::sleep(Duration::from_secs(1).saturating_sub(began.elapsed()));
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn f4_a_reading_from_the_old_address_is_not_taken_for_the_new_one() {
        let k = MOST - 1;
        LATEST.lock().unwrap()[k] = Some((Reading { host: "old".into(), ..Default::default() }, Instant::now(), ("100.64.0.5".into(), 8770)));
        assert_eq!(latest(k, "100.64.0.5:8770").map(|r| r.host), Some("old".into()));
        assert!(latest(k, "100.64.0.9:8770").is_none());
        assert!(latest(k, "").is_none());
        LATEST.lock().unwrap()[k] = None;
    }

    #[test]
    fn addresses_are_read_the_ways_people_write_them() {
        assert_eq!(parse("100.64.0.5:8770"), Some(("100.64.0.5".into(), 8770)));
        assert_eq!(parse(" http://nas.local:8770/ "), Some(("nas.local".into(), 8770)));
        assert_eq!(parse("[fd7a:115c::1]:80"), Some(("fd7a:115c::1".into(), 80)));
        for wrong in ["", "nas.local", "nas:0", "nas:99999", "a b:80", "nas:80/x", "https://nas:443", "user@nas:80"] {
            assert_eq!(parse(wrong), None, "{wrong}");
        }
    }

    /// The list keeps each computer's place and choice, reads what 0.2.0 saved, and is written back the same.
    #[test]
    fn the_list_of_computers_keeps_places_and_choices() {
        let list = decode("100.64.0.5:8770|graphs\n|small\nnas.local:8770|panel\nlaptop:8770|small");
        assert_eq!(list[0], Wanted { address: "100.64.0.5:8770".into(), show: Show::Graphs });
        assert_eq!(list[1], Wanted { address: "".into(), show: Show::Small });
        assert_eq!((list[2].show, list[3].show), (Show::Panel, Show::Small));
        assert_eq!(decode(&encode(&list)), list);
        // 0.2.0's one address, with no choice, is the first, with graphs.
        let old = decode("nas:8770");
        assert_eq!(old[0], Wanted { address: "nas:8770".into(), show: Show::Graphs });
        assert!(old[1..].iter().all(|w| w.address.is_empty()));
        // A fifth line is not kept, and a word it does not know means graphs.
        assert_eq!(decode("a:1\nb:1\nc:1\nd:1\ne:1").len(), MOST);
        assert_eq!(decode("a:1|bigger")[0].show, Show::Graphs);
        assert!(Show::ALL.iter().all(|(s, _)| Show::from_word(s.word()) == *s));
        assert_eq!((bits(0), gpu_bit(0), bits(3)), (0b1011 << 4, 1 << 6, 0b1011 << 16));
    }

    #[test]
    #[ignore = "reads a real computer's page; set REMOTE_ADDRESS"]
    fn live_fetch() {
        let (host, port) = parse(&std::env::var("REMOTE_ADDRESS").unwrap()).unwrap();
        let body = fetch(&host, port).expect("an answer");
        println!("{:?}", read(&body).expect("figures"));
    }

    /// What 0.4.0 adds reads back as it was shared, an older computer sends none of it, and nonsense is dropped.
    #[test]
    fn the_rest_of_the_figures_read_back() {
        use crate::more::{json, Container, More, Standing};
        let more = More {
            uptime: Some(1_234_567),
            disk: Some((1e6, 2e5)),
            updates: Some(12),
            restart: true,
            containers: vec![Container { name: "web".into(), standing: Standing::Failed }],
            mac: Some([0, 0x1b, 0x21, 1, 2, 3]), blind: vec![]
        };
        let body = format!(r#"{{"host":"nas",{}}}"#, json(&more));
        assert_eq!(read(body.as_bytes()).unwrap().more, more);
        assert_eq!(read(br#"{"host":"old","cpu":3}"#).unwrap().more, More::default());
        let odd = read(br#"{"uptime":-1,"diskRead":5,"updates":"many","restart":"yes","containers":[{"name":"","state":"failed"},{"name":"x","state":"fine"},7],"mac":"ff:ff:ff:ff:ff:ff"}"#).unwrap();
        assert_eq!(odd.more, More::default());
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
