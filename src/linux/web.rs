//! The meters on a web page, for the devices that can reach the address in the settings. It only reads: it answers
//! GET and HEAD for a fixed set of paths, serves nothing from the disk but the log's readings, and answers only
//! requests made to its own address, so that another web site cannot read it through a visitor's browser.

use super::sample::Now;
use crate::dates::{day_of, DAY_SECONDS};
use crate::log;
use crate::pack::*;
use std::collections::{HashMap, VecDeque};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{IpAddr, SocketAddr, TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const RECENT: usize = 3600;
const MOST_POINTS: usize = 1000;
const LONGEST_SPAN: i64 = 366 * DAY_SECONDS;
/// A little room over the longest span, for a page that rounds its ends outward.
const SPAN_ROOM: i64 = 60;
const MOST_HEADER: u64 = 16 * 1024;
const MOST_AT_ONCE: usize = 16;
/// How many of those places one device may hold, so that one slow or busy device cannot take them all.
const MOST_FROM_ONE: usize = 4;
/// The whole of a request must arrive within this, and the whole answer must leave within it.
const PATIENCE: Duration = Duration::from_secs(10);
/// Ten-minute summaries of finished days, which do not change, so a long span is drawn without reading every row.
const SUMMARY_STEP: i64 = 600;

const PAGE: &str = include_str!("page.html");
const SCRIPT: &str = include_str!("page.js");
const WORDMARK_LIGHT: &[u8] = include_bytes!("../../assets/band/wordmark-light-text.png");
const WORDMARK_DARK: &[u8] = include_bytes!("../../assets/band/wordmark-dark-text.png");
const STRAP_LIGHT: &[u8] = include_bytes!("../../assets/band/strapline-light-text.png");
const STRAP_DARK: &[u8] = include_bytes!("../../assets/band/strapline-dark-text.png");
const CLUSTER: &[u8] = include_bytes!("../../assets/band/cluster.png");

#[derive(Clone, Copy, Default)]
struct Point {
    cpu: Option<f64>,
    cpu_most: Option<f64>,
    ram: Option<f64>,
    heat: Option<f64>,
    gpu: Option<f64>,
    gpu_most: Option<f64>,
    gpu_heat: Option<f64>,
    down: Option<f64>,
    down_most: Option<f64>,
    up: Option<f64>,
    up_most: Option<f64>,
}

type Summaries = HashMap<i64, Vec<(i64, Point)>>;

struct State {
    recent: VecDeque<(i64, Now)>,
    processor: Option<String>,
    memory: Option<String>,
    connection: Option<String>,
    host: String,
}

/// The readings the sampler adds to, and apart from them the log's summaries, whose lock is held while a span is
/// read so that only one is read at a time and the sampler never waits for it.
#[derive(Clone)]
pub struct Shared(Arc<Mutex<State>>, Arc<Mutex<Summaries>>, Arc<PathBuf>);

impl Shared {
    pub fn new(logs: PathBuf) -> Shared {
        let host = std::fs::read_to_string("/proc/sys/kernel/hostname").map(|h| crate::detail::tidy(&h)).unwrap_or_default();
        let state = State {
            recent: VecDeque::with_capacity(RECENT),
            processor: crate::detail::processor(),
            memory: crate::detail::memory(),
            connection: crate::detail::connection(false),
            host,
        };
        Shared(Arc::new(Mutex::new(state)), Arc::new(Mutex::new(HashMap::new())), Arc::new(logs))
    }

    pub fn add(&self, at: i64, now: Now) {
        let mut state = self.0.lock().unwrap();
        if state.recent.len() == RECENT {
            state.recent.pop_front();
        }
        state.recent.push_back((at, now));
    }
}

/// The address from the settings, if one is given and makes sense. It may be written as a link, http://...:port/.
fn wanted(told: &mut Option<String>) -> Option<SocketAddr> {
    let written = super::setting("WebAddress")?;
    let text = written.trim();
    let text = text.strip_prefix("http://").unwrap_or(text);
    let text = text.strip_suffix('/').unwrap_or(text);
    let address = text.parse().ok();
    if address.is_none() && told.as_deref() != Some(&written) {
        eprintln!("WebAddress = {written} is not an address and a port, such as 100.64.0.5:8770, so the web page is off.");
        *told = Some(written);
    }
    address
}

pub fn reload(shared: &Shared) {
    let mut state = shared.0.lock().unwrap();
    state.connection = crate::detail::connection(false);
}

/// Keeps a listener on the address in the settings, moving it when the settings change, and trying again while the
/// address is not there yet, such as a VPN's before it has connected.
pub fn start(shared: Shared) {
    std::thread::spawn(move || {
        let busy = Arc::new(AtomicUsize::new(0));
        let from_each: Arc<Mutex<HashMap<IpAddr, usize>>> = Arc::default();
        let mut listening: Option<(SocketAddr, TcpListener)> = None;
        let mut told = None;
        let mut told_wrong = None;
        loop {
            let want = wanted(&mut told_wrong);
            if listening.as_ref().map(|l| l.0) != want {
                listening = None;
                if let Some(address) = want {
                    match TcpListener::bind(address).and_then(|l| l.set_nonblocking(true).map(|_| l)) {
                        Ok(listener) => {
                            if address.ip().is_unspecified() {
                                let name = shared.0.lock().unwrap().host.clone();
                                eprintln!(
                                    "The web page listens on every address of this computer, port {0}. Open it at http://{name}:{0}/ or at one of this computer's addresses with :{0}.",
                                    address.port()
                                );
                            } else {
                                eprintln!("The web page is at http://{address}/");
                            }
                            listening = Some((address, listener));
                            told = None;
                        }
                        Err(why) if told != Some(address) => {
                            eprintln!("The web page cannot use {address} yet ({why}); trying again every 30 seconds.");
                            told = Some(address);
                        }
                        Err(_) => {}
                    }
                }
            }
            let until = std::time::Instant::now() + Duration::from_secs(30);
            while std::time::Instant::now() < until {
                let Some((_, listener)) = listening.as_ref() else {
                    std::thread::sleep(Duration::from_millis(500));
                    continue;
                };
                match listener.accept() {
                    Ok((stream, peer)) => {
                        if stream.set_nonblocking(false).is_err() || busy.load(Ordering::SeqCst) >= MOST_AT_ONCE {
                            continue;
                        }
                        {
                            let mut each = from_each.lock().unwrap();
                            let held = each.entry(peer.ip()).or_insert(0);
                            if *held >= MOST_FROM_ONE {
                                continue;
                            }
                            *held += 1;
                        }
                        busy.fetch_add(1, Ordering::SeqCst);
                        let (shared, busy, from_each) = (shared.clone(), busy.clone(), from_each.clone());
                        std::thread::spawn(move || {
                            let _ = handle(stream, &shared);
                            busy.fetch_sub(1, Ordering::SeqCst);
                            let mut each = from_each.lock().unwrap();
                            if let Some(held) = each.get_mut(&peer.ip()) {
                                *held -= 1;
                                if *held == 0 {
                                    each.remove(&peer.ip());
                                }
                            }
                        });
                    }
                    Err(_) => std::thread::sleep(Duration::from_millis(100)),
                }
            }
        }
    });
}

/// The connection, with a time by which everything must have arrived or left, however slowly it trickles.
struct Timed<'a> {
    stream: &'a TcpStream,
    until: Instant,
}

impl Timed<'_> {
    fn left(&self) -> std::io::Result<Duration> {
        let left = self.until.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(std::io::ErrorKind::TimedOut.into());
        }
        Ok(left)
    }
}

impl Read for Timed<'_> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        self.stream.set_read_timeout(Some(self.left()?))?;
        (&*self.stream).read(buf)
    }
}

impl Write for Timed<'_> {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.stream.set_write_timeout(Some(self.left()?))?;
        (&*self.stream).write(buf)
    }
    fn flush(&mut self) -> std::io::Result<()> {
        (&*self.stream).flush()
    }
}

struct Request {
    method: String,
    path: String,
    query: String,
    host: Option<String>,
}

fn read_request(stream: &TcpStream) -> Option<Request> {
    let timed = Timed { stream, until: Instant::now() + PATIENCE };
    let mut reader = BufReader::new(timed.take(MOST_HEADER));
    let mut first = String::new();
    reader.read_line(&mut first).ok()?;
    let mut parts = first.split_whitespace();
    let (method, target) = (parts.next()?.to_string(), parts.next()?.to_string());
    let mut host = None;
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line).ok()? == 0 {
            return None;
        }
        let line = line.trim_end();
        if line.is_empty() {
            break;
        }
        if let Some((name, value)) = line.split_once(':') {
            if name.trim().eq_ignore_ascii_case("host") {
                host = Some(value.trim().to_ascii_lowercase());
            }
        }
    }
    let (path, query) = target.split_once('?').map_or((target.clone(), String::new()), |(p, q)| (p.into(), q.into()));
    Some(Request { method, path, query, host })
}

fn number(query: &str, name: &str) -> Option<i64> {
    query.split('&').filter_map(|p| p.split_once('=')).find(|(k, _)| *k == name)?.1.parse().ok()
}

fn respond(stream: &mut TcpStream, status: &str, kind: &str, body: &[u8], head_only: bool, cache: bool) -> std::io::Result<()> {
    let mut stream = Timed { stream, until: Instant::now() + PATIENCE };
    let cache = if cache { "public, max-age=86400" } else { "no-store" };
    let header = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nCache-Control: {cache}\r\n\
         X-Content-Type-Options: nosniff\r\nReferrer-Policy: no-referrer\r\nX-Frame-Options: DENY\r\n\
         Content-Security-Policy: default-src 'none'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self'; connect-src 'self'; frame-ancestors 'none'\r\n\
         Connection: close\r\n\r\n",
        body.len()
    );
    stream.write_all(header.as_bytes())?;
    if !head_only {
        stream.write_all(body)?;
    }
    stream.flush()
}

fn handle(mut stream: TcpStream, shared: &Shared) -> std::io::Result<()> {
    let Some(request) = read_request(&stream) else {
        return respond(&mut stream, "400 Bad Request", "text/plain", b"Bad request.", false, false);
    };
    let head_only = request.method == "HEAD";
    if request.method != "GET" && !head_only {
        return respond(&mut stream, "405 Method Not Allowed", "text/plain", b"This page only reads.", false, false);
    }
    // The address this connection reached, which is the one in the settings unless they name every address (0.0.0.0).
    let address = stream.local_addr().ok().map(|a| match a.ip() {
        IpAddr::V6(v6) => SocketAddr::new(v6.to_ipv4_mapped().map_or(IpAddr::V6(v6), IpAddr::V4), a.port()),
        _ => a,
    });
    let name = shared.0.lock().unwrap().host.to_ascii_lowercase();
    if !host_matches(request.host.as_deref(), address, &name) {
        return respond(&mut stream, "421 Misdirected Request", "text/plain", b"Use the address in the settings.", head_only, false);
    }
    let (kind, body, cache): (&str, Vec<u8>, bool) = match request.path.as_str() {
        "/" => ("text/html; charset=utf-8", PAGE.as_bytes().to_vec(), false),
        "/page.js" => ("text/javascript; charset=utf-8", SCRIPT.as_bytes().to_vec(), false),
        "/band/wordmark-light-text.png" => ("image/png", WORDMARK_LIGHT.to_vec(), true),
        "/band/wordmark-dark-text.png" => ("image/png", WORDMARK_DARK.to_vec(), true),
        "/band/strapline-light-text.png" => ("image/png", STRAP_LIGHT.to_vec(), true),
        "/band/strapline-dark-text.png" => ("image/png", STRAP_DARK.to_vec(), true),
        "/band/cluster.png" => ("image/png", CLUSTER.to_vec(), true),
        "/now" => ("application/json", now_json(shared).into_bytes(), false),
        "/recent" => {
            let seconds = number(&request.query, "seconds").unwrap_or(600).clamp(1, RECENT as i64) as usize;
            ("application/json", recent_json(shared, seconds).into_bytes(), false)
        }
        "/history" => match history_json(shared, number(&request.query, "from"), number(&request.query, "to")) {
            Some(json) => ("application/json", json.into_bytes(), false),
            None => return respond(&mut stream, "400 Bad Request", "text/plain", b"Give from and to, in seconds, at most 366 days apart.", head_only, false),
        },
        _ => return respond(&mut stream, "404 Not Found", "text/plain", b"Not here.", head_only, false),
    };
    respond(&mut stream, "200 OK", kind, &body, head_only, cache)
}

/// A request counts only if it names this page's own address or this computer's own name, so a site that points its
/// own name at this address (DNS rebinding) gets nothing. The names are the ones a home network or a private VPN
/// gives a computer: its name alone, name.local, and name.<network>.ts.net.
fn host_matches(host: Option<&str>, address: Option<SocketAddr>, name: &str) -> bool {
    let (Some(host), Some(address)) = (host, address) else { return false };
    let port = address.port();
    let bare = match host.strip_suffix(&format!(":{port}")) {
        Some(bare) => bare,
        None if port == 80 && !host.ends_with(']') && host.contains(':') => return false,
        None if port == 80 => host,
        None => return false,
    };
    let ip = match address.ip() {
        IpAddr::V6(v6) => format!("[{v6}]"),
        v4 => v4.to_string(),
    };
    if bare == ip {
        return true;
    }
    if address.ip().is_loopback() && bare == "localhost" {
        return true;
    }
    let fine = |c: char| c.is_ascii_alphanumeric() || c == '-';
    if name.is_empty() || !name.chars().all(fine) {
        return false;
    }
    if bare == name || bare == format!("{name}.local") {
        return true;
    }
    // name.<network>.ts.net, where the network part is one label of letters, digits and hyphens.
    bare.strip_prefix(name)
        .and_then(|rest| rest.strip_prefix('.'))
        .and_then(|rest| rest.strip_suffix(".ts.net"))
        .is_some_and(|network| !network.is_empty() && network.chars().all(fine))
}

fn value(v: Option<f64>) -> String {
    v.filter(|v| v.is_finite()).map_or("null".into(), |v| format!("{:.1}", v))
}

fn text(v: &Option<String>) -> String {
    match v {
        Some(t) => serde_json::to_string(t).unwrap_or_else(|_| "null".into()),
        None => "null".into(),
    }
}

fn now_json(shared: &Shared) -> String {
    let state = shared.0.lock().unwrap();
    let (at, now) = state.recent.back().copied().unwrap_or_default();
    let (total, used) = now.ram_bytes.map_or((None, None), |(t, u)| (Some(t as f64), Some(u as f64)));
    let (down, up) = now.net.map_or((None, None), |n| (Some(n.0), Some(n.1)));
    let gpu = now.gpu;
    let (gpu_used, gpu_total) = gpu.and_then(|g| g.memory).map_or((None, None), |(u, t)| (Some(u as f64), Some(t as f64)));
    format!(
        r#"{{"version":"{}","host":{},"at":{at},"cpu":{},"ram":{},"ramUsed":{},"ramTotal":{},"cpuHeat":{},"gpu":{},"gpuUsed":{},"gpuTotal":{},"gpuHeat":{},"down":{},"up":{},"processor":{},"memory":{},"connection":{}}}"#,
        env!("CARGO_PKG_VERSION"),
        text(&Some(state.host.clone())),
        value(now.cpu),
        value(now.ram),
        value(used),
        value(total),
        value(now.cpu_heat),
        value(gpu.map(|g| g.load)),
        value(gpu_used),
        value(gpu_total),
        value(gpu.and_then(|g| g.heat)),
        value(down),
        value(up),
        text(&state.processor),
        text(&state.memory),
        text(&state.connection),
    )
}

fn recent_json(shared: &Shared, seconds: usize) -> String {
    let state = shared.0.lock().unwrap();
    let skip = state.recent.len().saturating_sub(seconds);
    let rows: Vec<String> = state
        .recent
        .iter()
        .skip(skip)
        .map(|(at, n)| {
            let (d, u) = n.net.map_or((None, None), |n| (Some(n.0), Some(n.1)));
            let g = n.gpu;
            format!(
                "[{at},{},{},{},{},{},{},{}]",
                value(n.cpu),
                value(n.ram),
                value(n.cpu_heat),
                value(g.map(|g| g.load)),
                value(g.and_then(|g| g.heat)),
                value(d),
                value(u)
            )
        })
        .collect();
    format!(r#"{{"columns":["at","cpu","ram","cpuHeat","gpu","gpuHeat","down","up"],"rows":[{}]}}"#, rows.join(","))
}

fn point(row: &Row) -> Point {
    let get = |c: usize| (row[c] != NONE).then_some(row[c]);
    Point {
        cpu: get(CPU).map(to_percent),
        cpu_most: get(CPU_MOST).map(to_percent),
        ram: get(RAM).map(to_percent),
        heat: get(CPU_HEAT).map(f64::from),
        gpu: get(GPU).map(to_percent),
        gpu_most: get(GPU_MOST).map(to_percent),
        gpu_heat: get(GPU_HEAT).map(f64::from),
        down: get(DOWN).map(to_rate),
        down_most: get(DOWN_MOST).map(to_rate),
        up: get(UP).map(to_rate),
        up_most: get(UP_MOST).map(to_rate),
    }
}

/// Averages and highest values of the points in each step of time.
fn bucket(points: &[(i64, Point)], from: i64, step: i64) -> Vec<(i64, Point)> {
    let mut out: Vec<(i64, Point, [u32; 5])> = Vec::new();
    for (at, p) in points {
        let start = from + (at - from).div_euclid(step) * step;
        if out.last().map(|o| o.0) != Some(start) {
            out.push((start, Point::default(), [0; 5]));
        }
        let (_, sum, counts) = out.last_mut().unwrap();
        let add = |into: &mut Option<f64>, v: Option<f64>, count: &mut u32| {
            if let Some(v) = v {
                *into = Some(into.unwrap_or(0.0) + v);
                *count += 1;
            }
        };
        let most = |into: &mut Option<f64>, v: Option<f64>| {
            if let Some(v) = v {
                *into = Some(into.map_or(v, |m: f64| m.max(v)));
            }
        };
        add(&mut sum.cpu, p.cpu, &mut counts[0]);
        add(&mut sum.ram, p.ram, &mut counts[1]);
        add(&mut sum.down, p.down, &mut counts[2]);
        add(&mut sum.up, p.up, &mut counts[3]);
        add(&mut sum.gpu, p.gpu, &mut counts[4]);
        most(&mut sum.gpu_most, p.gpu_most.or(p.gpu));
        most(&mut sum.gpu_heat, p.gpu_heat);
        most(&mut sum.cpu_most, p.cpu_most.or(p.cpu));
        most(&mut sum.heat, p.heat);
        most(&mut sum.down_most, p.down_most.or(p.down));
        most(&mut sum.up_most, p.up_most.or(p.up));
    }
    out.into_iter()
        .map(|(at, mut p, c)| {
            for (v, n) in [(&mut p.cpu, c[0]), (&mut p.ram, c[1]), (&mut p.down, c[2]), (&mut p.up, c[3]), (&mut p.gpu, c[4])] {
                *v = v.map(|s| s / n.max(1) as f64);
            }
            (at, p)
        })
        .collect()
}

fn day_points(summaries: &mut Summaries, logs: &std::path::Path, day: i64, today: i64, detailed: bool) -> Vec<(i64, Point)> {
    if !detailed && day < today {
        if let Some(s) = summaries.get(&day) {
            return s.clone();
        }
    }
    let Some(read) = log::read_day(logs, day, true) else { return Vec::new() };
    let start = day * DAY_SECONDS;
    let points: Vec<(i64, Point)> =
        read.rows.iter().enumerate().filter_map(|(i, r)| r.map(|r| (start + i as i64 * STEP, point(&r)))).collect();
    if detailed {
        return points;
    }
    let summary = bucket(&points, start, SUMMARY_STEP);
    if day < today {
        if summaries.len() > 400 {
            summaries.clear();
        }
        summaries.insert(day, summary.clone());
    }
    summary
}

fn history_json(shared: &Shared, from: Option<i64>, to: Option<i64>) -> Option<String> {
    let (from, to) = (from?, to?);
    if from >= to || to.checked_sub(from).is_none_or(|span| span > LONGEST_SPAN + SPAN_ROOM) {
        return None;
    }
    let now = crate::dates::now();
    let mut summaries = shared.1.lock().unwrap();
    let detailed = to - from <= 2 * DAY_SECONDS;
    let mut points = Vec::new();
    for day in day_of(from)..=day_of(to.min(now)) {
        let read = day_points(&mut summaries, &shared.2, day, day_of(now), detailed);
        points.extend(read.into_iter().filter(|(at, _)| (from..to).contains(at)));
    }
    drop(summaries);
    let step = ((to - from) / MOST_POINTS as i64).max(STEP);
    let rows: Vec<String> = bucket(&points, from, step)
        .iter()
        .map(|(at, p)| {
            format!(
                "[{at},{},{},{},{},{},{},{},{},{},{},{}]",
                value(p.cpu),
                value(p.cpu_most),
                value(p.ram),
                value(p.heat),
                value(p.gpu),
                value(p.gpu_most),
                value(p.gpu_heat),
                value(p.down),
                value(p.down_most),
                value(p.up),
                value(p.up_most)
            )
        })
        .collect();
    Some(format!(
        r#"{{"step":{step},"columns":["at","cpu","cpuMost","ram","cpuHeat","gpu","gpuMost","gpuHeat","down","downMost","up","upMost"],"rows":[{}]}}"#,
        rows.join(",")
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_requests_to_its_own_address_are_answered() {
        let here: Option<SocketAddr> = "100.64.0.5:8770".parse().ok();
        let m = |h: &str| host_matches(Some(h), here, "home-server");
        assert!(m("100.64.0.5:8770"));
        assert!(m("home-server:8770") && m("home-server.local:8770") && m("home-server.tail1234.ts.net:8770"));
        for wrong in ["evil.example:8770", "100.64.0.5", "home-server", "home-server:8771", "localhost:8770", "home-server.evil.example:8770",
            "home-server.a.b.ts.net:8770", "home-server..ts.net:8770", "evil-home-server:8770", "home-server.local.evil:8770"] {
            assert!(!m(wrong), "{wrong}");
        }
        assert!(!host_matches(None, here, "home-server"));
        assert!(!host_matches(Some("100.64.0.5:8770"), None, "home-server"));
        assert!(!host_matches(Some(":8770"), here, ""));
        let six: Option<SocketAddr> = "[fd7a::1]:80".parse().ok();
        assert!(host_matches(Some("[fd7a::1]"), six, "") && host_matches(Some("[fd7a::1]:80"), six, ""));
        let home: Option<SocketAddr> = "127.0.0.1:8770".parse().ok();
        assert!(host_matches(Some("localhost:8770"), home, "") && !host_matches(Some("localhost:8771"), home, ""));
        let web: Option<SocketAddr> = "100.64.0.5:80".parse().ok();
        assert!(host_matches(Some("home-server"), web, "home-server") && !host_matches(Some("home-server:81"), web, "home-server"));
    }

    #[test]
    fn a_span_that_overflows_or_runs_too_long_is_refused() {
        let shared = Shared::new(std::env::temp_dir().join("hud-no-such-logs"));
        assert_eq!(history_json(&shared, Some(i64::MIN), Some(0)), None);
        assert_eq!(history_json(&shared, Some(0), Some(i64::MAX)), None);
        assert_eq!(history_json(&shared, Some(10), Some(10)), None);
        assert_eq!(history_json(&shared, Some(0), Some(LONGEST_SPAN + SPAN_ROOM + 1)), None);
        // What a page asks after rounding a 366-day span outward is answered.
        assert!(history_json(&shared, Some(0), Some(LONGEST_SPAN + 1)).is_some());
    }

    #[test]
    fn steps_hold_averages_and_highest_values() {
        let p = |cpu: f64, most: f64| Point { cpu: Some(cpu), cpu_most: Some(most), ..Default::default() };
        let points = [(0, p(10.0, 20.0)), (10, p(30.0, 90.0)), (20, p(50.0, 60.0)), (35, Point::default())];
        let b = bucket(&points, 0, 20);
        assert_eq!(b.len(), 2);
        assert_eq!((b[0].1.cpu, b[0].1.cpu_most), (Some(20.0), Some(90.0)));
        assert_eq!((b[1].0, b[1].1.cpu, b[1].1.ram), (20, Some(50.0), None));
    }

    #[test]
    fn query_numbers_are_read() {
        assert_eq!(number("from=10&to=-5", "to"), Some(-5));
        assert_eq!(number("from=x", "from"), None);
        assert_eq!(number("", "from"), None);
    }
}
