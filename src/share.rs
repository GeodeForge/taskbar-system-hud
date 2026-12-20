//! Shares this computer's meters with another computer's Taskbar System HUD, in the form the Linux
//! web page uses for its /now address, so that either can show the other. It is off until the person types this
//! computer's own address in Settings, and it answers nothing but GET and HEAD of /now, made to that address.

use crate::serve::{self, host_matches, read_request, respond, Status};
use crate::Name;
use std::net::{IpAddr, SocketAddr, TcpStream};
use std::sync::Mutex;
use std::time::{Duration, Instant};

pub const ADDRESS: Name = name!("ShareAddress");
/// Figures older than this are not shared, so a computer that has stopped reading does not look busy.
const STALE: Duration = Duration::from_secs(5);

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
}

static NOW: Mutex<Option<(Now, Instant)>> = Mutex::new(None);
static STATUS: Mutex<Status> = Mutex::new(Status::Off);
/// Why sharing could not start, for the Settings window, which runs apart: empty while it works or is off.
const PROBLEM: Name = name!("ShareProblem");

pub fn set(now: Now) {
    *NOW.lock().unwrap() = Some((now, Instant::now()));
}

pub fn saved() -> String {
    crate::remote::read_text(ADDRESS)
}

pub fn save(address: &str) -> bool {
    crate::remote::save_text(ADDRESS, address)
}

/// This computer's own address and port, such as 100.64.0.5:8770, written as in Settings. A name will not do here:
/// the listener needs the address itself. Nor will 0.0.0.0 or [::], which would answer on every network the computer
/// joins (review030 F5).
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

/// The line that tells the person sharing did not start (review030 F7).
pub fn problem_text(address: &str, why: &str) -> String {
    crate::lang::fill("Not sharing: {0} could not be used on this computer ({1}).", &[&address, &why])
}

/// The computer's name, as the other computer shows it and as a request may name it.
fn host() -> String {
    std::env::var("COMPUTERNAME").map(|n| crate::detail::tidy(&n).to_ascii_lowercase()).unwrap_or_default()
}

pub fn start() {
    let _ = crate::remote::save_text(PROBLEM, "");
    serve::keep(
        |_told| parse(&saved()),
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

fn handle(mut stream: TcpStream) -> std::io::Result<()> {
    let Some(request) = read_request(&stream) else {
        return respond(&mut stream, "400 Bad Request", "text/plain", b"Bad request.", false, false);
    };
    let head_only = request.method == "HEAD";
    if request.method != "GET" && !head_only {
        return respond(&mut stream, "405 Method Not Allowed", "text/plain", b"This only reads.", false, false);
    }
    let address = stream.local_addr().ok().map(|a| match a.ip() {
        IpAddr::V6(v6) => SocketAddr::new(v6.to_ipv4_mapped().map_or(IpAddr::V6(v6), IpAddr::V4), a.port()),
        _ => a,
    });
    if !host_matches(request.host.as_deref(), address, &host()) {
        return respond(&mut stream, "421 Misdirected Request", "text/plain", b"Use the address in the settings.", head_only, false);
    }
    if request.path != "/now" {
        return respond(&mut stream, "404 Not Found", "text/plain", b"Not here.", head_only, false);
    }
    let now = NOW.lock().unwrap().filter(|(_, at)| at.elapsed() < STALE).map(|n| n.0).unwrap_or_default();
    respond(&mut stream, "200 OK", "application/json", json(&host(), &now).as_bytes(), head_only, false)
}

fn json(host: &str, now: &Now) -> String {
    let value = |v: Option<f64>| v.filter(|v| v.is_finite()).map_or("null".into(), |v| format!("{v:.1}"));
    // The name holds only letters, digits and hyphens once tidied, but it is written as JSON text either way.
    let name: String = host.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-').collect();
    // Turned off, it is gone from the next answer on.
    let mut more = crate::more::latest();
    more.mac = more.mac.filter(|_| crate::more::wake_shared());
    format!(
        r#"{{"version":"{}","host":"{name}","cpu":{},"ram":{},"ramUsed":{},"ramTotal":{},"cpuHeat":{},"gpu":{},"gpuUsed":{},"gpuTotal":{},"gpuHeat":{},"gpuBuiltIn":{},"down":{},"up":{},"processes":{},"netTop":{},{},{}}}"#,
        env!("CARGO_PKG_VERSION"),
        value(now.cpu),
        value(now.ram),
        value(now.ram_used),
        value(now.ram_total),
        value(now.cpu_heat),
        value(now.gpu),
        value(now.gpu_used),
        value(now.gpu_total),
        value(now.gpu_heat),
        now.gpu_built_in,
        value(now.down),
        value(now.up),
        value(now.processes),
        value(now.top),
        crate::drives::json(&crate::drives::latest()),
        crate::more::json(&more),
    )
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

    /// The shared figures read back as the other computer's, through the same reader the meters use.
    #[test]
    fn what_is_shared_reads_as_another_computer() {
        let now = Now { cpu: Some(12.5), ram: Some(40.0), cpu_heat: Some(55.0), gpu: Some(3.0), gpu_built_in: true, down: Some(1024.0), ..Default::default() };
        let r = crate::remote::read(json("laptop", &now).as_bytes()).unwrap();
        assert_eq!((r.host.as_str(), r.cpu, r.ram, r.cpu_heat, r.gpu, r.down, r.up), ("laptop", Some(12.5), Some(40.0), Some(55.0), Some(3.0), Some(1024.0), None));
        assert!(json("a\"b", &Now::default()).contains(r#""host":"ab""#));
        assert!(r.gpu_built_in && !crate::remote::read(json("pc", &Now::default()).as_bytes()).unwrap().gpu_built_in);
        // The drives go along and read back, whatever this computer holds.
        assert_eq!(r.drives, crate::drives::latest());
    }

    /// A computer shares its count of processes, and the other reads it back; an older computer sends none.
    #[test]
    fn the_count_of_processes_is_shared() {
        let body = json("pc", &Now { cpu: Some(7.0), processes: Some(312.0), ..Default::default() });
        assert!(body.contains(r#""processes":312.0"#), "{body}");
        assert_eq!(crate::remote::read(body.as_bytes()).unwrap().processes, Some(312.0));
        assert_eq!(crate::remote::read(br#"{"host":"old","cpu":3}"#).unwrap().processes, None);
        assert_eq!(crate::remote::read(br#"{"host":"odd","processes":-4}"#).unwrap().processes, None);
    }

    /// Drives from another computer are taken only as far as they make sense.
    #[test]
    fn shared_drives_read_back_and_nonsense_is_dropped() {
        let body = r#"{"host":"nas","drives":[{"name":"/","total":1000,"free":50},{"name":"/x","total":10,"free":20},{"name":"","total":1,"free":0},{"total":5}],"disks":[{"name":"WD Red","health":"bad"},{"name":"b","health":"fine"}]}"#;
        let r = crate::remote::read(body.as_bytes()).unwrap();
        assert_eq!(r.drives.drives.len(), 1);
        assert!(r.drives.drives[0].under_part(Default::default()));
        assert_eq!(r.drives.disks.len(), 1);
        assert_eq!(r.drives.disks[0].health, crate::drives::Health::Bad);
        // An older computer sends none.
        assert!(crate::remote::read(br#"{"host":"old","cpu":3}"#).unwrap().drives.drives.is_empty());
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
                let _ = handle(stream.unwrap());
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
        assert!(ask(format!("GET /logs HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n\r\n")).starts_with("HTTP/1.1 404"));
        assert!(ask(format!("GET /now HTTP/1.1\r\nHost: evil.example:{port}\r\n\r\n")).starts_with("HTTP/1.1 421"));
    }
}
