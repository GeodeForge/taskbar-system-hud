//! Shares this computer's meters with another computer's Taskbar System HUD, in the form the Linux
//! web page uses for its /now address, so that either can show the other. It is off until the person types this
//! computer's own address in Settings, and it answers nothing but GET and HEAD of /now, made to that address.

use crate::serve::{self, host_matches, read_request, respond, Pace, Status};
use crate::turn::Turn;
use crate::Name;
use std::net::{IpAddr, SocketAddr, TcpStream};
use std::sync::Mutex;
use std::time::{Duration, Instant};

pub const ADDRESS: Name = name!("ShareAddress");
/// Figures older than this are not shared, so a computer that has stopped reading does not look busy.
const STALE: Duration = Duration::from_secs(5);

/// The meters look every second. While the service that answers before sign-in is giving them the port, the address is
/// tried at once and again, and nothing is said of it in the first five seconds.
pub const PACE: Pace = Pace { look: Duration::from_secs(1), quick: Duration::from_secs(5), again: Duration::from_secs(30) };

/// What the meters read in the last second.
#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct Now {
    pub cpu: Option<f64>,
    pub cpu_heat: Option<f64>,
    pub ram: Option<f64>,
    pub ram_used: Option<f64>,
    pub ram_total: Option<f64>,
    pub gpu: Option<f64>,
    pub gpu_used: Option<f64>,
    pub gpu_total: Option<f64>,
    pub gpu_heat: Option<f64>,
    pub gpu_built_in: bool,
    pub down: Option<f64>,
    pub up: Option<f64>,
    /// How many processes are running, from 0.3.0 on, while the CPU meter is on.
    pub processes: Option<f64>,
    /// The connection's top download speed, while its check is on.
    pub top: Option<f64>,
    /// The person shows no temperatures, so that nobody misses one.
    pub heat_off: bool,
}

/// The last readings, when that was by the steady clock, and when in seconds since 1970.
type Kept = (Now, Instant, i64);

static NOW: Mutex<Option<Kept>> = Mutex::new(None);
static STATUS: Mutex<Status> = Mutex::new(Status::Off);
/// Why sharing could not start, for the Settings window, which runs apart: empty while it works or is off.
const PROBLEM: Name = name!("ShareProblem");

pub fn set(now: Now) {
    *NOW.lock().unwrap() = Some((now, Instant::now(), crate::dates::now()));
}

/// Whether anything has been read, so that a port is not taken over before there is something to say at it.
pub fn known() -> bool {
    NOW.lock().unwrap().is_some()
}

/// Nothing is read here any more, or not yet.
pub fn forget() {
    *NOW.lock().unwrap() = None;
}

/// What may be given as current: the readings and when they were taken, or none of either once they are old.
fn current(kept: Option<Kept>) -> (Option<i64>, Now) {
    kept.filter(|k| k.1.elapsed() < STALE).map_or((None, Now::default()), |(now, _, at)| (Some(at), now))
}

pub fn saved() -> String {
    crate::remote::read_text(ADDRESS)
}

pub fn save(address: &str) -> bool {
    crate::remote::save_text(ADDRESS, address)
}

/// This computer's own address and port, such as 100.64.0.5:8770, written as in Settings. A name will not do here:
/// the listener needs the address itself. Nor will 0.0.0.0 or [::], which would answer on every network the computer
/// joins.
pub fn parse(text: &str) -> Option<SocketAddr> {
    let text = text.trim();
    let text = text.strip_prefix("http://").unwrap_or(text);
    let text = text.strip_suffix('/').unwrap_or(text);
    text.parse::<SocketAddr>().ok().filter(|a| a.port() != 0 && !a.ip().is_unspecified())
}

/// What sharing is doing now, for the meters' menu.
pub fn status() -> Status {
    STATUS.lock().unwrap().clone()
}

/// The address that could not be used and why, as the meters last found it, for Settings.
pub fn problem() -> Option<(String, String)> {
    let text = crate::remote::read_text(PROBLEM);
    let (address, why) = text.split_once('|')?;
    Some((address.to_string(), why.to_string()))
}

/// The line that tells the person sharing did not start.
pub fn problem_text(address: &str, why: &str) -> String {
    crate::lang::fill("Not sharing: this computer could not use {0} ({1}). It keeps trying. If this stays, please check the address in Settings.", &[&address, &why])
}

/// The computer's name, as the other computer shows it and as a request may name it.
fn host() -> String {
    let name = std::env::var("COMPUTERNAME").ok().filter(|n| !n.is_empty()).or_else(name_from_windows).unwrap_or_default();
    crate::detail::tidy(&name).to_ascii_lowercase()
}

/// The same name, for a program that was started without the usual surroundings, as a service may be.
fn name_from_windows() -> Option<String> {
    use windows::Win32::System::SystemInformation::{ComputerNameNetBIOS, GetComputerNameExW};
    let mut name = [0u16; 64];
    let mut length = name.len() as u32;
    unsafe { GetComputerNameExW(ComputerNameNetBIOS, Some(windows::core::PWSTR(name.as_mut_ptr())), &mut length).ok()? };
    Some(String::from_utf16_lossy(&name[..length as usize]))
}

/// The address the meters are to listen at now: the wanted one, once there is something to say, with the port taken over
/// from the service that has it (early.rs), if that one answers at the same address.
pub fn turn_at(turn: &mut Turn, wanted: Option<SocketAddr>, service: impl Fn() -> Option<SocketAddr>) -> Option<SocketAddr> {
    let wanted = wanted.filter(|_| known());
    turn.follow(|| wanted.is_some() && service() == wanted);
    wanted
}

pub fn start() {
    let _ = crate::remote::save_text(PROBLEM, "");
    let mut turn = Turn::new(crate::turn::NAME, crate::turn::MAKER);
    serve::keep(
        PACE,
        move |_told| turn_at(&mut turn, parse(&saved()), crate::early::address),
        |stream| {
            let _ = handle(stream);
        },
        |status| {
            *STATUS.lock().unwrap() = status.clone();
            let text = match status {
                Status::Cannot(address, why) => format!("{address}|{}", why.trim()),
                _ => String::new(),
            };
            let _ = crate::remote::save_text(PROBLEM, &text);
        },
    );
}

pub fn handle(stream: &TcpStream) -> std::io::Result<()> {
    let Some(request) = read_request(stream) else {
        return respond(stream, "400 Bad Request", "text/plain", b"This request could not be read.", false, false);
    };
    let head_only = request.method == "HEAD";
    if request.method != "GET" && !head_only {
        return respond(stream, "405 Method Not Allowed", "text/plain", b"This address only gives readings. It takes no other requests.", false, false);
    }
    let address = stream.local_addr().ok().map(|a| match a.ip() {
        IpAddr::V6(v6) => SocketAddr::new(v6.to_ipv4_mapped().map_or(IpAddr::V6(v6), IpAddr::V4), a.port()),
        _ => a,
    });
    if !host_matches(request.host.as_deref(), address, &host()) {
        return respond(stream, "421 Misdirected Request", "text/plain", b"Please use the address that is in the settings.", head_only, false);
    }
    if request.path != "/now" {
        return respond(stream, "404 Not Found", "text/plain", b"There is nothing at this address.", head_only, false);
    }
    let (at, now) = current(*NOW.lock().unwrap());
    // Turned off, it is gone from the next answer on.
    let mut more = crate::more::latest();
    more.mac = more.mac.filter(|_| crate::more::wake_shared());
    respond(stream, "200 OK", "application/json", json(&host(), at, &now, &crate::drives::latest(), more).as_bytes(), head_only, false)
}

/// The names in the table of docs/read-with-other-tools.md are promised for every 1.x version (see serve.rs, promised).
fn json(host: &str, at: Option<i64>, now: &Now, drives: &crate::drives::Drives, mut more: crate::more::More) -> String {
    let value = |v: Option<f64>| v.filter(|v| v.is_finite()).map_or("null".into(), |v| format!("{v:.1}"));
    // Bytes and counts have no part of one.
    let whole = |v: Option<f64>| v.filter(|v| v.is_finite()).map_or("null".into(), |v| format!("{v:.0}"));
    // The name holds only letters, digits and hyphens once tidied, but it is written as JSON text either way.
    let name: String = host.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-').collect();
    more.heat_off = now.heat_off;
    more.power = more.power.filter(|_| at.is_some());
    format!(
        r#"{{"version":"{}","host":"{name}","at":{},"cpu":{},"ram":{},"ramUsed":{},"ramTotal":{},"cpuHeat":{},"gpu":{},"gpuUsed":{},"gpuTotal":{},"gpuHeat":{},"gpuBuiltIn":{},"down":{},"up":{},"processes":{},"netTop":{},{},{}}}"#,
        env!("CARGO_PKG_VERSION"),
        at.map_or("null".into(), |at| at.to_string()),
        value(now.cpu),
        value(now.ram),
        whole(now.ram_used),
        whole(now.ram_total),
        value(now.cpu_heat),
        value(now.gpu),
        whole(now.gpu_used),
        whole(now.gpu_total),
        value(now.gpu_heat),
        now.gpu_built_in,
        whole(now.down),
        whole(now.up),
        whole(now.processes),
        value(now.top),
        crate::drives::json(drives),
        crate::more::json(&more, crate::warn::Rules::read().low_now()),
    )
}

/// What would be answered to these readings, for a test of who else reads (early.rs).
#[cfg(test)]
pub fn told(now: &Now) -> String {
    json(&host(), Some(crate::dates::now()), now, &crate::drives::latest(), crate::more::latest())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_an_address_and_a_port_will_do() {
        assert_eq!(parse("100.64.0.5:8770"), "100.64.0.5:8770".parse().ok());
        assert_eq!(parse(" http://100.64.0.5:8770/ "), "100.64.0.5:8770".parse().ok());
        assert_eq!(parse("[fd7a:115c::1]:8770"), "[fd7a:115c::1]:8770".parse().ok());
        for wrong in ["", "pc.local:8770", "100.64.0.5", "100.64.0.5:0", "100.64.0.5:99999", "0.0.0.0:8770", "[::]:8770"] {
            assert_eq!(parse(wrong), None, "{wrong}");
        }
    }

    /// As it is asked for: these readings, taken now.
    fn json(host: &str, now: &Now) -> String {
        super::json(host, Some(crate::dates::now()), now, &crate::drives::latest(), crate::more::latest())
    }

    /// What docs/read-with-other-tools.md promises of /now, on Windows (see serve.rs).
    #[test]
    fn the_promised_names_are_kept() {
        use crate::serve::promised::{drives, hold, more, AT};
        #[rustfmt::skip]
        let now = Now {
            cpu: Some(12.5), cpu_heat: Some(55.5), ram: Some(40.5), ram_used: Some(8_589_934_592.0), ram_total: Some(17_179_869_184.0),
            gpu: Some(3.5), gpu_used: Some(1_073_741_824.0), gpu_total: Some(4_294_967_296.0), gpu_heat: Some(44.5),
            down: Some(1024.3), up: Some(2047.8), processes: Some(312.0), ..Default::default()
        };
        hold(&super::json("nas", Some(AT), &now, &drives(), more()), &super::json("nas", None, &Now::default(), &Default::default(), Default::default()));
    }

    /// The readings go with the time they were taken at, and once they are old there is neither.
    #[test]
    fn old_readings_are_not_given_as_current() {
        let now = Now { cpu: Some(7.0), ..Default::default() };
        assert_eq!(current(Some((now, Instant::now(), 5))), (Some(5), now));
        assert_eq!(current(Some((now, Instant::now().checked_sub(STALE).unwrap(), 5))), (None, Now::default()));
        assert_eq!(current(None), (None, Now::default()));
        let drawing = crate::more::More { power: crate::power::Draw::read(Some(40.0), Some("chips")), ..Default::default() };
        let watts = |at| super::json("pc", at, &now, &Default::default(), drawing.clone()).contains(r#""watts":null"#);
        assert_eq!([watts(Some(5)), watts(None)], [false, true]);
    }

    /// The shared figures read back as the other computer's, through the same reader the meters use.
    #[test]
    fn what_is_shared_reads_as_another_computer() {
        let now = Now { cpu: Some(12.5), ram: Some(40.0), cpu_heat: Some(55.0), gpu: Some(3.0), gpu_built_in: true, down: Some(1024.0), ..Default::default() };
        let r = crate::other::read(json("laptop", &now).as_bytes()).unwrap();
        assert_eq!((r.host.as_str(), r.cpu, r.ram, r.cpu_heat, r.gpu, r.down, r.up), ("laptop", Some(12.5), Some(40.0), Some(55.0), Some(3.0), Some(1024.0), None));
        assert!(json("a\"b", &Now::default()).contains(r#""host":"ab""#));
        assert!(r.gpu_built_in && !crate::other::read(json("pc", &Now::default()).as_bytes()).unwrap().gpu_built_in);
        // The drives go along and read back, whatever this computer holds.
        assert_eq!(r.drives, crate::drives::latest());
    }

    /// A computer shares its count of processes, and the other reads it back; an older computer sends none.
    #[test]
    fn the_count_of_processes_is_shared() {
        let body = json("pc", &Now { cpu: Some(7.0), processes: Some(312.0), ..Default::default() });
        assert!(body.contains(r#""processes":312,"#), "{body}");
        assert_eq!(crate::other::read(body.as_bytes()).unwrap().processes, Some(312.0));
        assert_eq!(crate::other::read(br#"{"host":"old","cpu":3}"#).unwrap().processes, None);
        assert_eq!(crate::other::read(br#"{"host":"odd","processes":-4}"#).unwrap().processes, None);
    }

    /// Drives from another computer are taken only as far as they make sense.
    #[test]
    fn shared_drives_read_back_and_nonsense_is_dropped() {
        let body = r#"{"host":"nas","drives":[{"name":"/","total":1000,"free":50},{"name":"/x","total":10,"free":20},{"name":"","total":1,"free":0},{"total":5}],"disks":[{"name":"WD Red","health":"bad"},{"name":"b","health":"fine"}]}"#;
        let r = crate::other::read(body.as_bytes()).unwrap();
        assert_eq!(r.drives.drives.len(), 1);
        assert!(r.drives.drives[0].under_part(Default::default()));
        assert_eq!(r.drives.disks.len(), 1);
        assert_eq!(r.drives.disks[0].health, crate::drives::Health::Bad);
        // An older computer sends none.
        assert!(crate::other::read(br#"{"host":"old","cpu":3}"#).unwrap().drives.drives.is_empty());
    }

    /// A real request, over the network stack, to a listener on this computer.
    #[test]
    fn it_answers_now_and_nothing_else() {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        set(Now { cpu: Some(7.0), ..Default::default() });
        std::thread::spawn(move || {
            for stream in listener.incoming().take(3) {
                let _ = handle(&stream.unwrap());
            }
        });
        let ask = |text: String| {
            let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
            s.write_all(text.as_bytes()).unwrap();
            let mut answer = String::new();
            s.read_to_string(&mut answer).unwrap();
            answer
        };
        let now = ask(format!("GET /now HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n\r\n"));
        assert!(now.starts_with("HTTP/1.1 200") && now.contains(r#""cpu":7.0"#), "{now}");
        // Asked over the network, the time is there as well.
        let at: i64 = now.split_once(r#""at":"#).unwrap().1.split(',').next().unwrap().parse().unwrap();
        assert!((crate::dates::now() - at).abs() < 10, "{now}");
        assert!(ask(format!("GET /logs HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n\r\n")).starts_with("HTTP/1.1 404"));
        assert!(ask(format!("GET /now HTTP/1.1\r\nHost: evil.example:{port}\r\n\r\n")).starts_with("HTTP/1.1 421"));
    }
}
