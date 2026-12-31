//! The meters on a web page, for the devices that can reach the address in the settings. It only reads: it answers
//! GET and HEAD for a fixed set of paths, serves nothing from the disk but the log's readings, and answers only
//! requests made to its own address, so that another web site cannot read it through a visitor's browser.

use super::sample::Now;
use crate::dates::{day_of, DAY_SECONDS};
use crate::log;
use crate::other::{Reading, Seen};
use crate::pack::*;
use crate::power::{From, Ways};
use crate::serve::{self, host_matches, number, read_request, respond};
use std::collections::{HashMap, VecDeque};
use std::net::{IpAddr, SocketAddr, TcpStream};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const RECENT: usize = 3600;
const MOST_POINTS: usize = 1000;
const LONGEST_SPAN: i64 = 366 * DAY_SECONDS;
/// A little room over the longest span, for a page that rounds its ends outward.
const SPAN_ROOM: i64 = 60;
/// Ten-minute summaries of finished days, which do not change, so a long span is drawn without reading every row.
const SUMMARY_STEP: i64 = 600;

const PAGE: &str = include_str!("page.html");
const SCRIPT: &str = include_str!("page.js");
/// Asks for the script again if it did not arrive.
const AGAIN: &str = include_str!("again.js");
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
    /// The average watts of the rows that had any, how many those were, and the ways in which they were made.
    watts: Option<f64>,
    watts_rows: u32,
    ways: Ways,
    /// How many rows of the log it stands for.
    rows: u32,
}

/// One computer's summaries of a day. All that a day's file holds are made as it is read, and kept in the log's own bytes,
/// so that a year of seventeen computers fits in some 15 MB and the second one's graph reads no file again.
struct Part {
    /// Which place of the list it had, or none for this computer, and the name it gave.
    place: Option<usize>,
    name: String,
    /// Two computers had this name that day.
    twice: bool,
    /// The number of the step in the day, and its figures (see tight).
    points: Vec<(u8, Tight)>,
}

type Tight = [u8; 15];
type Summaries = HashMap<i64, Arc<Vec<Part>>>;

/// A listed computer whose log is asked for: its place now, its name, and whether no other in the list has that name.
struct Who {
    place: usize,
    name: String,
    alone: bool,
}

/// What the live graphs show of a listed computer: CPU, RAM and the CPU's temperature, the GPU and its, down, up and watts.
type Few = [f32; 8];

struct Listed {
    seen: Seen,
    recent: VecDeque<(i64, Few)>,
}

struct State {
    recent: VecDeque<(i64, Now)>,
    /// When the last of them was taken, by the steady clock.
    read: Option<Instant>,
    listed: Vec<Listed>,
    /// Whether the list was read since the start, so that the page can tell no list from none yet.
    list_read: bool,
    processor: Option<String>,
    memory: Option<String>,
    connection: Option<String>,
    host: String,
}

/// The log as the graphs read it. A day is read by one at a time, and what was read before waits for nobody: a year of
/// seventeen computers takes minutes to read.
struct Past {
    logs: log::Places,
    summaries: Mutex<Summaries>,
    reading: Mutex<()>,
}

impl Past {
    fn keep(&self, day: i64, parts: Arc<Vec<Part>>) {
        let mut summaries = self.summaries.lock().unwrap();
        if summaries.len() > 400 {
            summaries.clear();
        }
        summaries.insert(day, parts);
    }

    /// The days that the log holds now. A summary of any other goes: its day was deleted, by its age or by the person, and is
    /// not to be seen here any longer. So does one of a day that is not over, made while the clock was ahead.
    fn there(&self, today: i64) -> Vec<i64> {
        let there = log::days(&self.logs);
        self.summaries.lock().unwrap().retain(|day, _| *day < today && there.binary_search(day).is_ok());
        there
    }
}

/// The readings the sampler adds to, and apart from them the log, so that the sampler never waits for it.
#[derive(Clone)]
pub struct Shared(Arc<Mutex<State>>, Arc<Past>);

impl Shared {
    pub fn new(logs: PathBuf) -> Shared {
        let host = std::fs::read_to_string("/proc/sys/kernel/hostname").map(|h| crate::detail::tidy(&h)).unwrap_or_default();
        let state = State {
            recent: VecDeque::with_capacity(RECENT),
            read: None,
            listed: Vec::new(),
            list_read: false,
            processor: crate::detail::processor(),
            memory: crate::detail::memory(),
            connection: crate::aside::connection(false).flatten(),
            host,
        };
        let past = Past { logs: log::Places::only(logs), summaries: Default::default(), reading: Default::default() };
        Shared(Arc::new(Mutex::new(state)), Arc::new(past))
    }

    pub fn add(&self, at: i64, now: Now) {
        let mut state = self.0.lock().unwrap();
        if state.recent.len() == RECENT {
            state.recent.pop_front();
        }
        state.recent.push_back((at, now));
        state.read = Some(Instant::now());
    }

    /// The computers in the list as they are now, in its order. One that is gone from it is forgotten here.
    pub fn add_listed(&self, at: i64, all: Vec<Seen>) {
        let mut state = self.0.lock().unwrap();
        state.list_read = true;
        let mut before = std::mem::take(&mut state.listed);
        for seen in all {
            let known = before.iter().position(|b| b.seen.address == seen.address);
            let mut recent = known.map(|i| before.swap_remove(i).recent).unwrap_or_default();
            if let Some(r) = &seen.reading {
                recent.push_back((at, [r.cpu, r.ram, r.cpu_heat, r.gpu, r.gpu_heat, r.down, r.up, r.more.power.map(|p| p.watts)].map(|v| v.map_or(f32::NAN, |v| v as f32))));
            }
            // By the time and not by their number, since a silent second leaves none. After the clock was set back, too.
            while recent.len() > RECENT || recent.front().is_some_and(|f| (at - f.0).abs() >= RECENT as i64) {
                recent.pop_front();
            }
            state.listed.push(Listed { seen, recent });
        }
    }
}

/// The number by which the page asks for a computer in the list. It is the same wherever that one stands in it. Something that
/// only this computer knows is in it, so that nobody finds the address by trying: the page does not give that away.
fn id(address: &str) -> String {
    static OWN: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| {
        std::fs::read_to_string("/etc/machine-id").ok().filter(|t| t.trim().len() >= 32).unwrap_or_else(|| {
            let mut any = [0u8; 16];
            let _ = std::fs::File::open("/dev/urandom").and_then(|mut f| std::io::Read::read_exact(&mut f, &mut any));
            format!("{any:?}")
        })
    });
    format!("{:x}", crate::alert::owner(&format!("{} {address}", OWN.trim())))
}

/// The address from the settings, if one is given and makes sense. It may be written as a link, http://...:port/.
pub fn address() -> Option<SocketAddr> {
    address_in(&super::setting("WebAddress")?)
}

fn address_in(written: &str) -> Option<SocketAddr> {
    let text = written.trim();
    let text = text.strip_prefix("http://").unwrap_or(text);
    text.strip_suffix('/').unwrap_or(text).parse().ok()
}

/// The same, and says once why one cannot be used.
fn wanted(told: &mut Option<String>) -> Option<SocketAddr> {
    let written = super::setting("WebAddress")?;
    let address = address_in(&written);
    if address.is_none() && told.as_deref() != Some(&written) {
        eprintln!("WebAddress = {written} is not an address and a port, such as 100.64.0.5:8770, so there is no web page. Please correct it in the settings.");
        *told = Some(written);
    }
    address
}

pub fn reload(shared: &Shared) {
    // Asked before the page is held up, and the last known one stands while there is no answer.
    if let Some(now) = crate::aside::connection(false) {
        shared.0.lock().unwrap().connection = now;
    }
}

/// Keeps a listener on the address in the settings, moving it when the settings change (see serve::keep).
pub fn start(shared: Shared) {
    let name = shared.clone();
    serve::keep(
        serve::Pace::USUAL,
        wanted,
        move |stream| {
            let _ = handle(stream, &shared);
        },
        move |status| match status {
            serve::Status::Listening(address) if address.ip().is_unspecified() => {
                let host = name.0.lock().unwrap().host.clone();
                eprintln!(
                    "The web page is on every address of this computer, at port {0}. Open it at http://{host}:{0}/ or at one of this computer's addresses with :{0}.",
                    address.port()
                );
            }
            serve::Status::Listening(address) => eprintln!("The web page is at http://{address}/"),
            serve::Status::Cannot(address, why) => eprintln!("The web page cannot use {address} yet ({why}). The program tries again every 30 seconds."),
            serve::Status::Off => {}
        },
    );
}

fn handle(stream: &TcpStream, shared: &Shared) -> std::io::Result<()> {
    let Some(request) = read_request(stream) else {
        return respond(stream, "400 Bad Request", "text/plain", b"This request could not be read.", false, false);
    };
    let head_only = request.method == "HEAD";
    if request.method != "GET" && !head_only {
        return respond(stream, "405 Method Not Allowed", "text/plain", b"This page only gives readings. It takes no other requests.", false, false);
    }
    // The address this connection reached, which is the one in the settings unless they name every address (0.0.0.0).
    let address = stream.local_addr().ok().map(|a| match a.ip() {
        IpAddr::V6(v6) => SocketAddr::new(v6.to_ipv4_mapped().map_or(IpAddr::V6(v6), IpAddr::V4), a.port()),
        _ => a,
    });
    let name = shared.0.lock().unwrap().host.to_ascii_lowercase();
    if !host_matches(request.host.as_deref(), address, &name) {
        return respond(stream, "421 Misdirected Request", "text/plain", b"Please use the address that is in the settings.", head_only, false);
    }
    // Which computer's readings are asked for: one of the list, or this one.
    let of = request.query.split('&').find_map(|p| p.strip_prefix("computer="));
    if of.is_some_and(|of| !shared.0.lock().unwrap().listed.iter().any(|l| id(&l.seen.address) == of)) {
        return respond(stream, "404 Not Found", "text/plain", b"That computer is not in the list.", head_only, false);
    }
    let (kind, body, cache): (&str, Vec<u8>, bool) = match request.path.as_str() {
        "/" => ("text/html; charset=utf-8", PAGE.as_bytes().to_vec(), false),
        "/page.js" => ("text/javascript; charset=utf-8", SCRIPT.as_bytes().to_vec(), false),
        "/again.js" => ("text/javascript; charset=utf-8", AGAIN.as_bytes().to_vec(), false),
        "/band/wordmark-light-text.png" => ("image/png", WORDMARK_LIGHT.to_vec(), true),
        "/band/wordmark-dark-text.png" => ("image/png", WORDMARK_DARK.to_vec(), true),
        "/band/strapline-light-text.png" => ("image/png", STRAP_LIGHT.to_vec(), true),
        "/band/strapline-dark-text.png" => ("image/png", STRAP_DARK.to_vec(), true),
        "/band/cluster.png" => ("image/png", CLUSTER.to_vec(), true),
        // This computer alone, also when it has a list: another computer reads it here, and would have the rest twice.
        "/now" => ("application/json", now_json(shared).into_bytes(), false),
        "/others" => ("application/json", others_json(shared, of).into_bytes(), false),
        "/recent" => {
            let seconds = number(&request.query, "seconds").unwrap_or(600).clamp(1, RECENT as i64) as usize;
            ("application/json", recent_json(shared, seconds, of).into_bytes(), false)
        }
        "/history" => match history_json(shared, number(&request.query, "from"), number(&request.query, "to"), of) {
            Some(json) => ("application/json", json.into_bytes(), false),
            None => return respond(stream, "400 Bad Request", "text/plain", b"Give from and to, in seconds, at most 366 days apart.", head_only, false),
        },
        "/diary" => match diary_json(&shared.1.logs, &request.query, crate::dates::now()) {
            Some(json) => ("application/json", json.into_bytes(), false),
            None => return respond(stream, "400 Bad Request", "text/plain", b"Give a date such as 2026-12-24, and part=day, month or busy.", head_only, false),
        },
        _ => return respond(stream, "404 Not Found", "text/plain", b"There is nothing at this address.", head_only, false),
    };
    respond(stream, "200 OK", kind, &body, head_only, cache)
}

/// The diary in words, in the page's language: a day, the month it is in, or how busy that month was, which is read from
/// the log and so asked for by itself. No date is today, and none is after it.
fn diary_json(places: &log::Places, query: &str, now: i64) -> Option<String> {
    use crate::diary_text::{day, local_day, month, month_busy};
    static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());
    let of = |name: &str| query.split('&').find_map(|p| p.strip_prefix(name));
    let today = local_day(now);
    let asked = match of("date=") {
        Some(date) => crate::dates::read(date)?.min(today),
        None => today,
    };
    let l = of("lang=").and_then(crate::lang::Lang::from_tag).unwrap_or(crate::lang::Lang::En);
    let text = match of("part=") {
        None | Some("day") => day(l, places, asked),
        Some("month") => month(l, places, asked, now),
        Some("busy") => {
            let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
            month_busy(l, places, asked, now)
        }
        _ => return None,
    };
    let write = crate::dates::write;
    Some(format!("{{\"date\":\"{}\",\"today\":\"{}\",\"text\":{}}}", write(asked), write(today), serde_json::to_string(&text).ok()?))
}

/// Readings older than this are not given as current, so a computer that has stopped reading does not look busy.
const STALE: Duration = Duration::from_secs(5);

impl State {
    /// When the last readings were taken. None before the first, and once they are old.
    fn current(&self) -> Option<i64> {
        self.read.filter(|r| r.elapsed() < STALE)?;
        self.recent.back().map(|r| r.0)
    }
}

/// Bytes and counts, which have no part of one.
fn whole(v: Option<f64>) -> String {
    v.filter(|v| v.is_finite()).map_or("null".into(), |v| format!("{v:.0}"))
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
    let rules = crate::warn::Rules::read();
    let state = shared.0.lock().unwrap();
    let at = state.current();
    let now = state.recent.back().map(|r| r.1).unwrap_or_default();
    let reading = own_reading(&state.host, &now, crate::drives::latest(), crate::more::latest());
    let version = Some(env!("CARGO_PKG_VERSION").to_string());
    figures(&version, at, &reading, [&state.processor, &state.memory, &state.connection], &rules)
}

fn own_reading(host: &str, now: &Now, drives: crate::drives::Drives, more: crate::more::More) -> Reading {
    let (total, used) = now.ram_bytes.map_or((None, None), |(t, u)| (Some(t as f64), Some(u as f64)));
    let gpu = now.gpu;
    Reading {
        host: host.into(),
        cpu: now.cpu,
        ram: now.ram,
        ram_used: used,
        ram_total: total,
        cpu_heat: now.cpu_heat,
        gpu: gpu.map(|g| g.load),
        gpu_used: gpu.and_then(|g| g.memory).map(|m| m.0 as f64),
        gpu_total: gpu.and_then(|g| g.memory).map(|m| m.1 as f64),
        gpu_heat: gpu.and_then(|g| g.heat),
        gpu_built_in: gpu.is_some_and(|g| g.built_in),
        down: now.net.map(|n| n.0),
        up: now.net.map(|n| n.1),
        top: now.top,
        processes: now.processes.map(f64::from),
        drives,
        more,
    }
}

/// The listed computers as they are now, or the one asked for. Each has its readings in the form of /now, but for what
/// tells one computer from every other: its hardware address stays here, since only that computer's owner gives it away.
/// "alarm" says that its silence needs a look, by the settings. Until the list was read there is null in its place.
fn others_json(shared: &Shared, of: Option<&str>) -> String {
    let rules = crate::warn::Rules::read();
    let limits = crate::drives::latest().limits;
    let state = shared.0.lock().unwrap();
    if !state.list_read {
        return r#"{"computers":null}"#.into();
    }
    let at = state.current();
    let all: Vec<String> = state
        .listed
        .iter()
        .filter(|l| of.is_none_or(|of| of == id(&l.seen.address)))
        .map(|Listed { seen, .. }| {
            let now = seen.reading.clone().map_or("null".into(), |mut r| {
                r.more.mac = None;
                r.drives.limits = limits;
                // What is not told of this one alone is among the kinds that are off for it, so the page does not mark it.
                let rules = crate::warn::Rules { told_unplugged: !seen.unplugged_off, ..rules };
                figures(&None, at, &r, [&None; 3], &rules)
            });
            let quiet = seen.quiet.map(|q| q.seconds);
            let alarm = !seen.may_be_off && rules.wants(crate::warn::Sort::Silent) && quiet.is_some_and(|q| q >= rules.silent);
            let (name, quiet) = (text(&Some(seen.name.clone())), quiet.map_or("null".into(), |q| q.to_string()));
            format!(r#"{{"id":"{}","name":{name},"quiet":{quiet},"alarm":{alarm},"now":{now}}}"#, id(&seen.address))
        })
        .collect();
    format!(r#"{{"computers":[{}]}}"#, all.join(","))
}

/// The readings of one computer as /now gives them. The names in the table of docs/read-with-other-tools.md are promised for every 1.x version
/// (see serve.rs, promised). Without a time they are old, and none of what changes by the second is given.
fn figures(version: &Option<String>, at: Option<i64>, r: &Reading, about: [&Option<String>; 3], rules: &crate::warn::Rules) -> String {
    let old = || Reading { host: r.host.clone(), drives: r.drives.clone(), more: crate::more::More { power: None, ..r.more.clone() }, ..Default::default() };
    let r = &if at.is_some() { r.clone() } else { old() };
    format!(
        r#"{{"version":{},"host":{},"at":{},"cpu":{},"ram":{},"ramUsed":{},"ramTotal":{},"cpuHeat":{},"gpu":{},"gpuUsed":{},"gpuTotal":{},"gpuHeat":{},"gpuBuiltIn":{},"down":{},"up":{},"processes":{},"netTop":{},"processor":{},"memory":{},"connection":{},{},{},{}}}"#,
        text(version),
        text(&Some(r.host.clone())),
        at.map_or("null".into(), |at| at.to_string()),
        value(r.cpu),
        value(r.ram),
        whole(r.ram_used),
        whole(r.ram_total),
        value(r.cpu_heat),
        value(r.gpu),
        whole(r.gpu_used),
        whole(r.gpu_total),
        value(r.gpu_heat),
        r.gpu_built_in,
        whole(r.down),
        whole(r.up),
        whole(r.processes),
        value(r.top),
        text(about[0]),
        text(about[1]),
        text(about[2]),
        crate::drives::json(&r.drives),
        crate::more::json(&r.more, rules.low_now()),
        rules.json(),
    )
}

fn recent_json(shared: &Shared, seconds: usize, of: Option<&str>) -> String {
    let state = shared.0.lock().unwrap();
    if let Some(of) = of {
        let from = state.recent.back().map_or(0, |r| r.0) - seconds as i64;
        let recent = state.listed.iter().find(|l| id(&l.seen.address) == of).map(|l| &l.recent);
        let rows = recent.into_iter().flatten().filter(|r| r.0 > from);
        return recent_rows(rows.map(|(at, few)| format!("[{at},{}]", few.map(|v| value(Some(v as f64))).join(","))).collect());
    }
    let skip = state.recent.len().saturating_sub(seconds);
    let rows: Vec<String> = state
        .recent
        .iter()
        .skip(skip)
        .map(|(at, n)| {
            let (d, u) = n.net.map_or((None, None), |n| (Some(n.0), Some(n.1)));
            let g = n.gpu;
            format!(
                "[{at},{},{},{},{},{},{},{},{}]",
                value(n.cpu),
                value(n.ram),
                value(n.cpu_heat),
                value(g.map(|g| g.load)),
                value(g.and_then(|g| g.heat)),
                value(d),
                value(u),
                value(n.power.map(|p| p.watts))
            )
        })
        .collect();
    recent_rows(rows)
}

fn recent_rows(rows: Vec<String>) -> String {
    format!(r#"{{"columns":["at","cpu","ram","cpuHeat","gpu","gpuHeat","down","up","watts"],"rows":[{}]}}"#, rows.join(","))
}

/// `way` is how the row's watts were made.
fn point(row: &Row, way: Option<From>) -> Point {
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
        watts: get(WATTS).map(to_watts),
        watts_rows: (row[WATTS] != NONE) as u32,
        ways: Ways(get(WATTS).and(way).map_or(0, |w| 1 << w as u8)),
        rows: 1,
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
        sum.rows += p.rows;
        // Weighed by the rows behind it, so that a step that is half empty does not count as a whole one.
        if let Some(watts) = p.watts {
            sum.watts = Some(sum.watts.unwrap_or(0.0) + watts * p.watts_rows as f64);
            sum.watts_rows += p.watts_rows;
            sum.ways.0 |= p.ways.0;
        }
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
            p.watts = p.watts.map(|s| s / p.watts_rows.max(1) as f64);
            (at, p)
        })
        .collect()
}

/// A point in the log's own bytes: percents to a half, temperatures to a degree, speeds to about 4%, watts to 1.7%.
fn tight(p: &Point) -> Tight {
    let byte = |v: Option<f64>, write: fn(f64) -> u8| v.map_or(NONE, write);
    let (percent, rate) = (|v| byte(v, from_percent), |v| byte(v, from_rate));
    [
        percent(p.cpu),
        percent(p.cpu_most),
        percent(p.ram),
        byte(p.heat, from_celsius),
        percent(p.gpu),
        percent(p.gpu_most),
        byte(p.gpu_heat, from_celsius),
        rate(p.down),
        rate(p.down_most),
        rate(p.up),
        rate(p.up_most),
        byte(p.watts, from_watts),
        p.watts_rows.min(255) as u8,
        p.ways.0,
        p.rows.min(255) as u8,
    ]
}

fn loose(b: &Tight) -> Point {
    let get = |i: usize, read: fn(u8) -> f64| (b[i] != NONE).then(|| read(b[i]));
    let (percent, heat, rate) = (|i| get(i, to_percent), |i| get(i, f64::from), |i| get(i, to_rate));
    Point {
        cpu: percent(0),
        cpu_most: percent(1),
        ram: percent(2),
        heat: heat(3),
        gpu: percent(4),
        gpu_most: percent(5),
        gpu_heat: heat(6),
        down: rate(7),
        down_most: rate(8),
        up: rate(9),
        up_most: rate(10),
        watts: get(11, to_watts),
        watts_rows: b[12] as u32,
        ways: Ways(b[13]),
        rows: b[14] as u32,
    }
}

/// The summaries of every computer in a day.
fn parts_of(day: &Day) -> Vec<Part> {
    let places = places_in(day);
    // Most logs are of one computer, and need no names for each row.
    let names = if places.is_empty() { Vec::new() } else { other_names(day) };
    let twice = if places.len() < 2 { Vec::new() } else { doubled(day, &names) };
    let mut parts: Vec<Part> = Vec::new();
    for place in std::iter::once(None).chain(places.into_iter().map(Some)) {
        let mut kinds = Kinds::of(day);
        let mut close = |step: usize, name: &str, points: &mut Vec<(i64, Point)>| {
            let Some((_, whole)) = bucket(points, 0, DAY_SECONDS).pop() else { return };
            points.clear();
            let at = parts.iter().position(|p| p.place == place && p.name == name).unwrap_or_else(|| {
                parts.push(Part { place, name: name.to_string(), twice: twice.contains(&name), points: Vec::new() });
                parts.len() - 1
            });
            parts[at].points.push((step as u8, tight(&whole)));
        };
        let mut now = (0, "");
        let mut points = Vec::new();
        for (i, row) in day.rows.iter().enumerate() {
            let step = i / (SUMMARY_STEP / STEP) as usize;
            let row = row.as_ref().and_then(|row| place.map_or(Some(*row), |k| other_row(row, k)));
            let Some(row) = row else { continue };
            let is = (step, place.and_then(|k| names[i][k]).unwrap_or(""));
            if is != now {
                close(now.0, now.1, &mut points);
                now = is;
            }
            kinds.reach(i);
            points.push((0, point(&row, kinds.of_place(place))));
        }
        close(now.0, now.1, &mut points);
    }
    parts
}

/// The summaries of one computer. A listed one is found in the place it has now, and, unless two had or have its name,
/// under that name in any other: it may have been moved in the list since.
fn part_of(parts: &[Part], who: Option<&Who>) -> Vec<(i64, Point)> {
    let mut found: Vec<(u8, Point)> = Vec::new();
    let mut add = |part: &Part| {
        for (step, bytes) in &part.points {
            if !found.iter().any(|f| f.0 == *step) {
                found.push((*step, loose(bytes)));
            }
        }
    };
    match who {
        None => parts.iter().filter(|p| p.place.is_none()).for_each(&mut add),
        Some(who) => {
            parts.iter().filter(|p| p.place == Some(who.place) && p.name == who.name).for_each(&mut add);
            parts.iter().filter(|p| p.place.is_some() && p.name == who.name && who.alone && !p.twice).for_each(&mut add);
        }
    }
    found.sort_by_key(|f| f.0);
    found.into_iter().map(|(step, p)| (step as i64 * SUMMARY_STEP, p)).collect()
}

/// Every row of one computer in a day, found as in `part_of`.
fn rows_of(day: &Day, who: Option<&Who>) -> Vec<(i64, Point)> {
    let rows = day.rows.iter().enumerate().filter_map(|(i, r)| Some((i, r.as_ref()?)));
    let at = |i: usize| i as i64 * STEP;
    let mut kinds = Kinds::of(day);
    let mut way = move |i: usize, place: Option<usize>| {
        kinds.reach(i);
        kinds.of_place(place)
    };
    let Some(who) = who else { return rows.map(|(i, r)| (at(i), point(r, way(i, None)))).collect() };
    let names = other_names(day);
    let elsewhere = who.alone && !doubled(day, &names).contains(&who.name.as_str());
    rows.filter_map(|(i, row)| {
        let theirs = |k: usize| if names[i][k] == Some(who.name.as_str()) { other_row(row, k).map(|r| (k, r)) } else { None };
        let (k, row) = theirs(who.place).or_else(|| if elsewhere { (0..OTHERS).find_map(theirs) } else { None })?;
        Some((at(i), point(&row, way(i, Some(k)))))
    })
    .collect()
}

/// Makes the summaries of all these days that have none yet, several at once. One batch is read at a time, so that few
/// are in hand and another graph need not wait for a whole year.
fn read_days(past: &Past, days: impl Iterator<Item = i64>) {
    let mut days = days.peekable();
    while days.peek().is_some() {
        let _one_batch_at_a_time = past.reading.lock().unwrap();
        let missing: Vec<i64> = {
            let known = past.summaries.lock().unwrap();
            days.by_ref().filter(|d| !known.contains_key(d)).take(log::at_once()).collect()
        };
        std::thread::scope(|threads| {
            for day in missing {
                threads.spawn(move || {
                    // One that cannot be read now, or not all of it, is tried again by the next graph.
                    if let (Some(read), true) = log::read_whole(&past.logs, day) {
                        past.keep(day, Arc::new(parts_of(&read)));
                    }
                });
            }
        });
    }
}

fn day_points(past: &Past, day: i64, today: i64, detailed: bool, who: Option<&Who>) -> Vec<(i64, Point)> {
    let start = day * DAY_SECONDS;
    let whole = |points: Vec<(i64, Point)>| points.into_iter().map(|(at, p)| (start + at, p)).collect();
    let known = || past.summaries.lock().unwrap().get(&day).filter(|_| !detailed && day < today).cloned();
    if let Some(parts) = known() {
        return whole(part_of(&parts, who));
    }
    let _one_at_a_time = past.reading.lock().unwrap();
    // Another may have read it in the meantime.
    if let Some(parts) = known() {
        return whole(part_of(&parts, who));
    }
    let (Some(read), all) = log::read_whole(&past.logs, day) else { return Vec::new() };
    if detailed {
        return whole(rows_of(&read, who));
    }
    if day >= today {
        // It still grows, so nothing of it is kept.
        return whole(bucket(&rows_of(&read, who), 0, SUMMARY_STEP));
    }
    let parts = Arc::new(parts_of(&read));
    if all {
        past.keep(day, parts.clone());
    }
    whole(part_of(&parts, who))
}

/// With a list of three a year of the log takes some 14 seconds to read on a fast computer, and with sixteen a minute, so its
/// days are read before anybody asks: the newest first, a quarter of the time on it and the rest of the time not, as long
/// as there is a page. Called each second while there is a list.
pub fn read_ahead(shared: &Shared) {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let past = shared.1.clone();
        let _ = std::thread::Builder::new().spawn(move || loop {
            let page = address().is_some();
            if page {
                read_all(&past, crate::dates::now(), |took| std::thread::sleep(took * 3));
            }
            std::thread::sleep(std::time::Duration::from_secs(if page { 3600 } else { 60 }));
        });
    });
}

fn read_all(past: &Past, now: i64, rest: impl Fn(std::time::Duration)) {
    let today = day_of(now);
    // Just after midnight the last readings of the day before may still be on their way to the file.
    let newest = if now - today * DAY_SECONDS < 600 { today - 1 } else { today };
    past.there(today);
    for day in (today - LONGEST_SPAN / DAY_SECONDS..newest).rev() {
        let began = std::time::Instant::now();
        day_points(past, day, today, false, None);
        rest(began.elapsed());
    }
}

/// Whose log is asked for. None for a computer that has never given its name.
fn who(shared: &Shared, of: &str) -> Option<Who> {
    let state = shared.0.lock().unwrap();
    let place = state.listed.iter().position(|l| id(&l.seen.address) == of)?;
    let name = state.listed[place].seen.host.clone()?;
    let alone = state.listed.iter().filter(|l| l.seen.host.as_ref() == Some(&name)).count() == 1;
    Some(Who { place, name, alone })
}

fn history_json(shared: &Shared, from: Option<i64>, to: Option<i64>, of: Option<&str>) -> Option<String> {
    let (from, to) = (from?, to?);
    if from >= to || to.checked_sub(from).is_none_or(|span| span > LONGEST_SPAN + SPAN_ROOM) {
        return None;
    }
    let now = crate::dates::now();
    let who = of.map(|of| who(shared, of));
    let detailed = to - from <= 2 * DAY_SECONDS;
    let mut points = Vec::new();
    let days = day_of(from)..=day_of(to.min(now));
    if !detailed && !matches!(who, Some(None)) {
        let there = shared.1.there(day_of(now));
        read_days(&shared.1, there.into_iter().filter(|d| days.contains(d) && *d < day_of(now)));
    }
    for day in days {
        let read = match &who {
            None => day_points(&shared.1, day, day_of(now), detailed, None),
            Some(Some(who)) => day_points(&shared.1, day, day_of(now), detailed, Some(who)),
            Some(None) => break,
        };
        points.extend(read.into_iter().filter(|(at, _)| (from..to).contains(at)));
    }
    // What was used in all of it, as far as there are watts, and in which ways they were made.
    let energy: f64 = points.iter().filter_map(|(_, p)| Some(p.watts? * p.watts_rows as f64 * STEP as f64 / 3600.0)).sum();
    let ways = Ways(points.iter().fold(0, |all, (_, p)| all | p.ways.0));
    // Where only a part of the logged time has watts, the page says of how much of it the energy is.
    let (with, logged) = points.iter().fold((0, 0), |(w, l), (_, p)| (w + p.watts_rows as i64, l + p.rows as i64));
    let part = crate::power::partly(with as f64, logged as f64).then_some(with * STEP);
    // Never finer than the readings it is made of, or the page takes the time between two of them for a gap in the log.
    let step = ((to - from) / MOST_POINTS as i64).max(if detailed { STEP } else { SUMMARY_STEP });
    let rows: Vec<String> = bucket(&points, from, step)
        .iter()
        .map(|(at, p)| {
            format!(
                "[{at},{},{},{},{},{},{},{},{},{},{},{},{}]",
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
                value(p.up_most),
                value(p.watts)
            )
        })
        .collect();
    Some(format!(
        r#"{{"step":{step},"energy":{},"energySeconds":{},"wattsFrom":{},"columns":["at","cpu","cpuMost","ram","cpuHeat","gpu","gpuMost","gpuHeat","down","downMost","up","upMost","watts"],"rows":[{}]}}"#,
        value(ways.word().map(|_| energy)),
        part.filter(|_| ways != Ways::default()).map_or("null".into(), |s| s.to_string()),
        text(&ways.word().map(String::from)),
        rows.join(",")
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_span_that_overflows_or_runs_too_long_is_refused() {
        let shared = Shared::new(std::env::temp_dir().join("hud-no-such-logs"));
        assert_eq!(history_json(&shared, Some(i64::MIN), Some(0), None), None);
        assert_eq!(history_json(&shared, Some(0), Some(i64::MAX), None), None);
        assert_eq!(history_json(&shared, Some(10), Some(10), None), None);
        assert_eq!(history_json(&shared, Some(0), Some(LONGEST_SPAN + SPAN_ROOM + 1), None), None);
        // What a page asks after rounding a 366-day span outward is answered.
        assert!(history_json(&shared, Some(0), Some(LONGEST_SPAN + 1), None).is_some());
    }

    fn seen(host: &str, address: &str, cpu: Option<f64>) -> Seen {
        let reading = cpu.map(|cpu| Reading { host: host.into(), cpu: Some(cpu), ..Default::default() });
        Seen { address: address.into(), name: host.into(), host: Some(host.into()), reading, ..Default::default() }
    }

    /// /now is this computer alone, in the form it has without a list, so a computer that lists this one and also those of
    /// its list has none of them twice.
    #[test]
    fn now_holds_this_computer_alone() {
        let shared = Shared::new(std::env::temp_dir().join("hud-no-such-logs"));
        shared.add(5, Now { cpu: Some(3.0), ..Default::default() });
        shared.add_listed(5, vec![seen("desk", "100.64.0.7:8770", Some(77.0))]);
        let now: serde_json::Value = serde_json::from_str(&now_json(&shared)).unwrap();
        let mut keys: Vec<&str> = now.as_object().unwrap().keys().map(String::as_str).collect();
        let mut first = [
            "version", "host", "at", "cpu", "ram", "ramUsed", "ramTotal", "cpuHeat", "gpu", "gpuUsed", "gpuTotal", "gpuHeat", "gpuBuiltIn", "down", "up",
            "processes", "netTop", "processor", "memory", "connection", "drives", "disks", "arrays", "uptime", "diskRead", "diskWrite", "updates", "restart",
            "containers", "mac", "blind", "battery", "watts", "wattsFrom", "watched", "reach", "protection", "warn",
        ];
        keys.sort();
        first.sort();
        assert_eq!(keys, first);
        assert_eq!((now["cpu"].as_f64(), now["version"].as_str()), (Some(3.0), Some(env!("CARGO_PKG_VERSION"))));
        assert!(!now_json(&shared).contains("desk"));
    }

    /// What docs/read-with-other-tools.md promises of /now, on Linux (see serve.rs).
    #[test]
    fn the_promised_names_are_kept() {
        use crate::serve::promised::{drives, hold, more, AT};
        #[rustfmt::skip]
        let now = Now {
            cpu: Some(12.5), ram: Some(40.5), ram_bytes: Some((17_179_869_184, 8_589_934_592)), cpu_heat: Some(55.5), net: Some((1024.3, 2047.8)),
            gpu: Some(crate::linux::gpu::GpuNow { load: 3.5, memory: Some((1_073_741_824, 4_294_967_296)), heat: Some(44.5), ..Default::default() }),
            processes: Some(312), ..Default::default()
        };
        let version = Some(env!("CARGO_PKG_VERSION").to_string());
        let write = |at, r: Reading| figures(&version, at, &r, [&None; 3], &crate::warn::Rules::read());
        hold(&write(Some(AT), own_reading("nas", &now, drives(), more())), &write(None, own_reading("nas", &Now::default(), Default::default(), Default::default())));
    }

    /// Before the first readings, and once they are old, /now and /others give no time and no figures as current.
    #[test]
    fn old_readings_are_not_given_as_current() {
        let shared = Shared::new(std::env::temp_dir().join("hud-no-such-logs"));
        let read = |text: String| serde_json::from_str::<serde_json::Value>(&text).unwrap();
        let first = read(now_json(&shared));
        assert!(first["at"].is_null() && first["cpu"].is_null() && first["drives"].is_array(), "{first}");
        shared.add(5, Now { cpu: Some(3.0), processes: Some(9), ..Default::default() });
        shared.add_listed(5, vec![seen("desk", "100.64.0.7:8770", Some(77.0))]);
        let both = || (read(now_json(&shared)), read(others_json(&shared, None))["computers"][0]["now"].clone());
        let (own, desk) = both();
        assert_eq!((own["at"].as_i64(), own["cpu"].as_f64(), desk["at"].as_i64(), desk["cpu"].as_f64()), (Some(5), Some(3.0), Some(5), Some(77.0)));
        shared.0.lock().unwrap().read = Instant::now().checked_sub(STALE);
        let (own, desk) = both();
        for old in [&own, &desk] {
            assert!(old["at"].is_null() && old["cpu"].is_null() && old["processes"].is_null() && old["restart"] == false, "{old}");
        }
        assert_eq!(desk["host"], "desk");
    }

    /// What the page gets of the listed ones: figures, silence, and nothing that only its owner may give away.
    #[test]
    fn the_listed_computers_are_given_apart() {
        use crate::warn::Quiet;
        let shared = Shared::new(std::env::temp_dir().join("hud-no-such-logs"));
        // No list yet is not the same as no list.
        assert_eq!(others_json(&shared, None), r#"{"computers":null}"#);
        shared.add_listed(4, vec![]);
        assert_eq!(others_json(&shared, None), r#"{"computers":[]}"#);
        let mut desk = seen("de\"sk", "100.64.0.7:8770", Some(77.0));
        let r = desk.reading.as_mut().unwrap();
        r.more.mac = Some([0, 0x1b, 0x21, 1, 2, 3]);
        r.drives.drives = vec![crate::drives::Drive { name: "C:".into(), total: 1000 << 30, free: 5 << 30 }];
        let gone = |address: &str, seconds, may_be_off| Seen { quiet: Some(Quiet { seconds, charge: None }), may_be_off, ..seen("x", address, None) };
        let all = vec![desk, gone("a:1", 299, false), gone("b:1", 300, false), gone("c:1", 9000, true), seen("d:1", "d:1", None)];
        shared.add(5, Now::default());
        shared.add_listed(5, all.clone());
        let text = others_json(&shared, None);
        assert!(!text.contains("00:1b") && !text.contains("100.64.0.7"), "{text}");
        let read: serde_json::Value = serde_json::from_str(&text).unwrap();
        let of = |i: usize, name: &str| read["computers"][i][name].clone();
        assert_eq!((of(0, "name").as_str(), of(0, "now")["cpu"].as_f64(), of(0, "now")["drives"][0]["low"].as_bool()), (Some("de\"sk"), Some(77.0), Some(true)));
        assert_eq!((1..5).map(|i| (of(i, "quiet").as_u64(), of(i, "alarm").as_bool().unwrap())).collect::<Vec<_>>(), [(Some(299), false), (Some(300), true), (Some(9000), false), (None, false)]);
        assert!(of(1, "now").is_null());
        // One alone, by a number that does not change with its place.
        let desk = of(0, "id");
        shared.add_listed(6, all.into_iter().rev().collect());
        let one: serde_json::Value = serde_json::from_str(&others_json(&shared, desk.as_str())).unwrap();
        assert_eq!((one["computers"].as_array().unwrap().len(), one["computers"][0]["name"].as_str()), (1, Some("de\"sk")));
    }

    /// One that is named after ComputersUnpluggedOff has that kind among those that are off for it,
    /// so that the page does not mark it, and no other has. /now, which is about this computer, says nothing of it.
    #[test]
    fn the_page_learns_whose_unplugging_is_not_told() {
        let shared = Shared::new(std::env::temp_dir().join("hud-no-such-logs"));
        let one = |name: &str, unplugged_off| Seen { unplugged_off, ..seen(name, &format!("{name}:1"), Some(5.0)) };
        shared.add(5, Now::default());
        shared.add_listed(5, vec![one("laptop", false), one("tablet", true)]);
        let read: serde_json::Value = serde_json::from_str(&others_json(&shared, None)).unwrap();
        let off = |i: usize| read["computers"][i]["now"]["warn"]["off"].clone();
        assert_eq!([off(0), off(1)], [serde_json::json!([]), serde_json::json!(["unplugged"])]);
        let own: serde_json::Value = serde_json::from_str(&now_json(&shared)).unwrap();
        assert_eq!(own["warn"]["off"], serde_json::json!([]));
        // Off for all is said once.
        let rules = crate::warn::Rules { told_unplugged: false, ..Default::default() }.without(crate::warn::Sort::Unplugged);
        assert!(rules.json().contains(r#""off":["unplugged"]"#), "{}", rules.json());
    }

    /// The live seconds of a listed computer: a gap where it was silent, an hour at most, kept while the list is reordered.
    /// The diary is given in words, in the page's language, for a day up to today.
    #[test]
    fn the_diary_is_given_in_words() {
        use crate::diary::{Kind, Line, What};
        let folder = crate::diary::tests::place("web");
        let at = 20_811 * DAY_SECONDS + 12 * 3600;
        crate::diary::add(&folder, 20_811, &[Line::new(at, What::Began, Kind::Service, "", "a \"b\"")]).unwrap();
        let places = log::Places::only(folder);
        let ask = |query: &str| diary_json(&places, query, at + 60).map(|j| serde_json::from_str::<serde_json::Value>(&j).unwrap());
        let day = ask("").unwrap();
        assert_eq!((day["date"].clone(), day["today"].clone()), ("2026-12-24".into(), "2026-12-24".into()));
        assert!(day["text"].as_str().unwrap().contains("  This computer: a \"b\" is not running"), "{day}");
        assert!(ask("part=day&lang=de&date=2027-01-05").unwrap()["text"].as_str().unwrap().contains("Dieser Computer"));
        assert_eq!(ask("date=2026-12-23&lang=xx").unwrap()["text"], "The diary has nothing for this day. It is written only while the log is kept.");
        assert!(ask("part=month").unwrap()["text"].is_string());
        assert_eq!(ask("part=busy").unwrap()["text"], "");
        assert!(ask("date=2026-13-01").is_none() && ask("part=year").is_none());
    }

    #[test]
    fn a_listed_computers_last_hour_is_kept() {
        let shared = Shared::new(std::env::temp_dir().join("hud-no-such-logs"));
        let of = id("a:1");
        for at in 0..RECENT as i64 + 100 {
            let a = seen("a", "a:1", (!(3600..3650).contains(&at)).then_some(9.0));
            let b = seen("b", "b:1", Some(1.0));
            shared.add(at, Now::default());
            shared.add_listed(at, if at % 2 == 0 { vec![a, b] } else { vec![b, a] });
        }
        let times = |seconds| -> Vec<i64> {
            let read: serde_json::Value = serde_json::from_str(&recent_json(&shared, seconds, Some(&of))).unwrap();
            assert!(read["rows"].as_array().unwrap().iter().all(|r| r[1].as_f64() == Some(9.0) && r[2].is_null() && r.as_array().unwrap().len() == 9));
            read["rows"].as_array().unwrap().iter().map(|r| r[0].as_i64().unwrap()).collect()
        };
        assert_eq!(times(60), (3650..3700).collect::<Vec<_>>());
        let hour = times(RECENT);
        assert_eq!((hour[0], hour.len()), (100, RECENT - 50));
    }

    /// The log of a listed computer: from the place it has now, from the place it had before, and never that of another
    /// computer with the same name.
    #[test]
    fn a_listed_computers_log_is_found_by_its_name() {
        let mut day = Day::new(20_000);
        let mut set = |rows: std::ops::Range<usize>, k: usize, percent: f64| {
            for i in rows {
                let row = day.rows[i].get_or_insert(EMPTY);
                row[CPU] = 20;
                (row[other_column(k, O_CPU)], row[other_column(k, O_CPU_MOST)]) = (from_percent(percent), from_percent(percent + 1.0));
            }
        };
        // desk moves from the second place to the first at row 600. pi is there twice.
        set(0..600, 1, 30.0);
        set(600..1200, 0, 50.0);
        set(0..1200, 2, 70.0);
        set(0..1200, 3, 90.0);
        for (row, k, name) in [(0, 1, "desk"), (0, 2, "pi"), (0, 3, "pi"), (600, 0, "desk")] {
            day.notes.push(Note { row, about: About::Other(k), text: name.into() });
        }
        let parts = parts_of(&day);
        let who = |place, name: &str, alone| Who { place, name: name.into(), alone };
        let both = |who: Option<Who>| -> Vec<Option<f64>> {
            let mut said: Vec<Option<f64>> = rows_of(&day, who.as_ref()).into_iter().map(|p| p.1.cpu).collect();
            let steps: Vec<Option<f64>> = part_of(&parts, who.as_ref()).into_iter().map(|p| p.1.cpu).collect();
            assert_eq!((said.len(), said.iter().step_by(60).collect::<Vec<_>>()), (steps.len() * 60, steps.iter().collect::<Vec<_>>()));
            said.dedup();
            said
        };
        assert_eq!(both(None), [Some(10.0)]);
        assert_eq!(both(Some(who(0, "desk", true))), [Some(30.0), Some(50.0)]);
        assert_eq!(both(Some(who(0, "desk", false))), [Some(50.0)], "another in the list has that name now");
        assert_eq!((both(Some(who(2, "pi", true))), both(Some(who(3, "pi", false)))), (vec![Some(70.0)], vec![Some(90.0)]));
        assert_eq!((both(Some(who(5, "pi", true))), both(Some(who(1, "nobody", true)))), (vec![], vec![]));
    }

    /// Seventeen computers for a year: what their summaries take, and that a point comes back as it was, to half a percent.
    #[test]
    fn the_summaries_of_many_computers_are_small() {
        let mut day = Day::new(20_000);
        for i in 0..ROWS {
            let mut row = [100; COLUMNS];
            row[CPU] = (i % 180) as u8;
            day.rows[i] = Some(row);
        }
        day.notes.extend((0..OTHERS as u8).map(|k| Note { row: 0, about: About::Other(k), text: format!("pc{k}") }));
        let parts = parts_of(&day);
        let bytes: usize = parts.iter().map(|p| p.points.len() * size_of::<(u8, Tight)>()).sum();
        assert_eq!((parts.len(), parts[3].points.len()), (17, 144));
        assert!(bytes * 366 < 14_500_000, "{bytes}");
        let p = Point { cpu: Some(12.3), cpu_most: Some(99.8), heat: Some(61.4), down: Some(1_000_000.0), watts: Some(88.0), watts_rows: 60, ways: Ways(2), rows: 60, ..Default::default() };
        let back = loose(&tight(&p));
        assert_eq!((back.cpu, back.cpu_most, back.heat, back.ram, back.up), (Some(12.5), Some(100.0), Some(61.0), None, None));
        assert!((back.down.unwrap() / 1e6 - 1.0).abs() < 0.05);
        assert!((back.watts.unwrap() / 88.0 - 1.0).abs() < 0.02 && (back.watts_rows, back.ways, back.rows) == (60, Ways(2), 60));
    }

    /// The days are read ahead, but for today's, which still grows, and yesterday's just after midnight. What is known is
    /// given at once, also while another day is being read.
    #[test]
    fn the_past_days_are_read_ahead_and_wait_for_nobody() {
        let folder = std::env::temp_dir().join(format!("hud-ahead-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        for number in 20_000..=20_003 {
            let mut day = Day::new(number);
            day.rows[5] = Some([20; COLUMNS]);
            std::fs::write(folder.join(format!("{}.hudlog", crate::dates::write(number))), day.pack()).unwrap();
        }
        let shared = Shared::new(folder.clone());
        let known = || {
            let mut days: Vec<i64> = shared.1.summaries.lock().unwrap().keys().copied().collect();
            days.sort_unstable();
            days
        };
        read_all(&shared.1, 20_003 * DAY_SECONDS + 60, |_| ());
        assert_eq!(known(), [20_000, 20_001]);
        read_all(&shared.1, 20_003 * DAY_SECONDS + 700, |_| ());
        assert_eq!(known(), [20_000, 20_001, 20_002]);
        let _another = shared.1.reading.lock().unwrap();
        let there = shared.clone();
        let (tell, told) = std::sync::mpsc::channel();
        std::thread::spawn(move || tell.send(day_points(&there.1, 20_001, 20_003, false, None).len()));
        assert_eq!(told.recv_timeout(std::time::Duration::from_secs(20)), Ok(1));
        std::fs::remove_dir_all(folder).unwrap();
    }

    /// What a year of this computer and LISTED others (16) takes: on the disk, in memory, and in time for the first page
    /// that asks for it. The readings are made up, and restless ones, so a real log is smaller.
    #[test]
    #[ignore = "makes up a year of log in a folder of its own; run with --release --ignored --nocapture"]
    fn live_year() {
        let listed: usize = std::env::var("LISTED").ok().and_then(|v| v.parse().ok()).unwrap_or(OTHERS);
        let folder = std::env::temp_dir().join(format!("hud-year-{listed}"));
        std::fs::create_dir_all(&folder).unwrap();
        let mut day = busy_day(listed);
        let now = crate::dates::now();
        let mut size = 0;
        for number in day_of(now) - 365..day_of(now) {
            day.day = number;
            let packed = day.pack();
            size = packed.len();
            std::fs::write(folder.join(format!("{}.hudlog", crate::dates::write(number))), packed).unwrap();
        }
        let shared = Shared::new(folder.clone());
        shared.add_listed(now, (0..listed).map(|k| seen(&format!("pc{k}"), &format!("100.64.0.{k}:8770"), Some(5.0))).collect());
        let held = || std::fs::read_to_string("/proc/self/status").unwrap().lines().find(|l| l.starts_with("VmRSS")).unwrap().to_string();
        let ask = |of: Option<&str>| {
            let begun = std::time::Instant::now();
            let said = history_json(&shared, Some(now - 365 * DAY_SECONDS), Some(now), of).unwrap();
            (begun.elapsed().as_millis(), said.matches("],[").count() + 1)
        };
        println!("{listed} listed: {size} bytes a day, {:.1} MB a year; {}", size as f64 * 365.0 / 1e6, held());
        println!("this computer's year, first time: {:?} ms and rows; {}", ask(None), held());
        println!("this computer's year, again: {:?}", ask(None));
        if listed > 0 {
            println!("another computer's year: {:?}; {}", ask(Some(&id("100.64.0.1:8770"))), held());
        }
        std::fs::remove_dir_all(folder).unwrap();
    }

    /// A graph of several days, which are read several at once: the watts, the energy of the time that has them, close up
    /// as far out, and in which ways they were made, for this computer and for a listed one.
    #[test]
    fn the_history_has_the_watts_and_the_energy() {
        let folder = std::env::temp_dir().join(format!("hud-web-watts-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let first = day_of(crate::dates::now()) - 9;
        for number in first..first + 9 {
            let mut day = Day::new(number);
            // Two hours, the second of them with watts: 100 W here, and 5 W in the listed one.
            for i in 0..720 {
                let mut row = EMPTY;
                row[CPU] = 20;
                row[other_column(0, O_CPU)] = 20;
                if i >= 360 {
                    row[WATTS] = from_watts(100.0);
                    row[other_column(0, O_WATTS)] = from_watts(5.0);
                }
                day.rows[i] = Some(row);
            }
            day.notes.push(Note { row: 0, about: About::Other(0), text: "pi".into() });
            day.notes.push(Note { row: 360, about: About::Power, text: (if number == first { "whole" } else { "chips" }).into() });
            day.notes.push(Note { row: 360, about: About::OtherPower(0), text: "load".into() });
            std::fs::write(folder.join(format!("{}.hudlog", crate::dates::write(number))), day.pack()).unwrap();
        }
        let shared = Shared::new(folder.clone());
        shared.add_listed(5, vec![seen("pi", "a:1", Some(1.0))]);
        let ask = |from: i64, days: i64, of: Option<&str>| -> (f64, String, f64, usize) {
            let start = from * DAY_SECONDS;
            let read: serde_json::Value = serde_json::from_str(&history_json(&shared, Some(start), Some(start + days * DAY_SECONDS), of).unwrap()).unwrap();
            let place = read["columns"].as_array().unwrap().iter().position(|c| c == "watts").unwrap();
            let rows = read["rows"].as_array().unwrap();
            let watts: Vec<f64> = rows.iter().filter_map(|r| r[place].as_f64()).collect();
            assert!(watts.len() < rows.len(), "the first hour has none");
            assert_eq!(read["energySeconds"].as_i64(), Some(days * 3600), "an hour of the two that were logged, each day");
            (read["energy"].as_f64().unwrap(), read["wattsFrom"].as_str().unwrap().into(), watts[0], rows.len())
        };
        let near = |a: f64, b: f64| (a / b - 1.0).abs() < 0.02;
        let (energy, from, watts, _) = ask(first, 9, None);
        assert!(near(energy, 900.0) && near(watts, 100.0) && from == "mixed", "{energy} {watts} {from}");
        let (energy, from, ..) = ask(first + 1, 1, None);
        assert!(near(energy, 100.0) && from == "chips", "{energy} {from}");
        let pi = id("a:1");
        for days in [1, 5] {
            let (energy, from, watts, _) = ask(first, days, Some(&pi));
            assert!(near(energy, 5.0 * days as f64) && near(watts, 5.0) && from == "load", "{days}: {energy} {watts} {from}");
        }
        // The second hour alone has them all through.
        let start = first * DAY_SECONDS + 3600;
        let whole = history_json(&shared, Some(start), Some(start + 3600), None).unwrap();
        assert!(whole.contains(r#""energySeconds":null,"wattsFrom":"whole""#), "{whole}");
        // A stretch without any: no energy, which is not the same as none used.
        let start = first * DAY_SECONDS;
        let none = history_json(&shared, Some(start), Some(start + 3000), None).unwrap();
        assert!(none.contains(r#""energy":null,"energySeconds":null,"wattsFrom":null"#), "{none}");
        std::fs::remove_dir_all(folder).unwrap();
    }

    /// Just past the time for which every row is given, the readings are ten minutes apart, and the page is told so. It
    /// leaves a gap in a line where two of them are more than three steps apart.
    #[test]
    fn a_log_without_a_gap_has_none_on_the_page() {
        let folder = std::env::temp_dir().join(format!("hud-web-steps-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let first = day_of(crate::dates::now()) - 9;
        for number in first..first + 4 {
            let mut day = Day::new(number);
            let mut row = EMPTY;
            row[CPU] = 20;
            day.rows.fill(Some(row));
            std::fs::write(folder.join(format!("{}.hudlog", crate::dates::write(number))), day.pack()).unwrap();
        }
        let shared = Shared::new(folder.clone());
        let start = first * DAY_SECONDS + 300;
        for span in [3600, 2 * DAY_SECONDS, 2 * DAY_SECONDS + 1, 2 * DAY_SECONDS + 40_000, 3 * DAY_SECONDS] {
            let read: serde_json::Value = serde_json::from_str(&history_json(&shared, Some(start), Some(start + span), None).unwrap()).unwrap();
            let at: Vec<i64> = read["rows"].as_array().unwrap().iter().map(|r| r[0].as_i64().unwrap()).collect();
            let widest = at.windows(2).map(|w| w[1] - w[0]).max().unwrap();
            assert!(at.len() > 100 && widest <= read["step"].as_i64().unwrap() * 2, "{span}: {widest} s apart with a step of {}", read["step"]);
        }
        std::fs::remove_dir_all(folder).unwrap();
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


    /// A folder with a log of these days, for the graphs of a week.
    fn logged(name: &str, days: impl Iterator<Item = i64>) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("hud-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        for number in days {
            let mut day = Day::new(number);
            day.rows[..720].fill(Some([20; COLUMNS]));
            std::fs::write(folder.join(format!("{}.hudlog", crate::dates::write(number))), day.pack()).unwrap();
        }
        folder
    }

    /// Whoever keeps the log for less time, or deletes a day, does not find it on the page any longer.
    #[test]
    fn a_day_that_was_deleted_leaves_the_page() {
        let today = day_of(crate::dates::now());
        let folder = logged("deleted", today - 9..today);
        let shared = Shared::new(folder.clone());
        let days = || {
            let json: serde_json::Value = serde_json::from_str(&history_json(&shared, Some((today - 9) * DAY_SECONDS), Some(today * DAY_SECONDS), None).unwrap()).unwrap();
            // A row can begin some minutes before the day whose readings it holds.
            let mut days: Vec<i64> = json["rows"].as_array().unwrap().iter().map(|r| day_of(r[0].as_i64().unwrap() + 1800) - today).collect();
            days.dedup();
            days
        };
        assert_eq!(days(), (-9..0).collect::<Vec<_>>());
        for gone in [-9, -4] {
            std::fs::remove_file(folder.join(format!("{}.hudlog", crate::dates::write(today + gone)))).unwrap();
        }
        assert_eq!(days(), [-8, -7, -6, -5, -3, -2, -1]);
        // Also in what is read ahead, where nobody has the page open.
        std::fs::remove_dir_all(&folder).unwrap();
        read_all(&shared.1, crate::dates::now(), |_| ());
        assert!(shared.1.summaries.lock().unwrap().is_empty() && days().is_empty());
    }

    /// Nothing is kept of a day that could be read only in part, or that is not over: the clock was a day ahead when it was read.
    #[test]
    fn only_a_whole_day_is_kept() {
        let folder = logged("whole", 20_000..20_003);
        // A second part of the day, which cannot be read now.
        std::fs::write(folder.join(format!("{}.hudleft", crate::dates::write(20_001))), "damaged").unwrap();
        let past = Shared::new(folder.clone()).1;
        let known = || {
            let mut days: Vec<i64> = past.summaries.lock().unwrap().keys().copied().collect();
            days.sort_unstable();
            days
        };
        read_days(&past, 20_000..20_003);
        assert_eq!(known(), [20_000, 20_002]);
        assert_eq!(day_points(&past, 20_001, 20_003, false, None).len(), 12, "what there is of it is shown");
        assert_eq!(known(), [20_000, 20_002]);
        assert_eq!(past.there(20_002), [20_000, 20_001, 20_002]);
        assert_eq!(known(), [20_000]);
        std::fs::remove_dir_all(folder).unwrap();
    }
}
