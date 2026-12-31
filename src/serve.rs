//! A small, read-only web server: the listener and the parts of a request and an answer that the Linux web page and
//! the Windows meters' shared figures (share.rs) both use. It answers only requests made to its own address, so that
//! another web site cannot read it through a visitor's browser.

use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{IpAddr, Shutdown, SocketAddr, TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const MOST_HEADER: u64 = 16 * 1024;
const MOST_AT_ONCE: usize = 32;
/// How many may be worked on at all, with those that had to give up their place and have not come to their end yet.
const MOST_AT_WORK: usize = 2 * MOST_AT_ONCE;
/// How many of the places one address may hold, so that one slow or busy device does not take them all. A browser opens up
/// to six at once.
const MOST_FROM_ONE: usize = 8;
/// The whole of a request must arrive within this, and the whole answer must leave within it.
const PATIENCE: Duration = Duration::from_secs(10);

/// How often the address in the settings is read again, so that a change or an emptied box takes effect within
/// seconds.
const LOOK_AGAIN: Duration = Duration::from_secs(2);
/// How often an address that could not be used is tried again, such as a VPN's before it has connected.
const TRY_AGAIN: Duration = Duration::from_secs(30);

/// How often `keep` looks and tries.
#[derive(Clone, Copy)]
pub struct Pace {
    /// How often the address is asked for again.
    pub look: Duration,
    /// For so long an address that cannot be used is tried again at once and nothing is said of it, since another program of
    /// ours is just giving it up (turn.rs). None on Linux, where there is no such other program.
    pub quick: Duration,
    /// How often it is tried again after that.
    pub again: Duration,
}

impl Pace {
    #[cfg_attr(windows, allow(dead_code))]
    pub const USUAL: Pace = Pace { look: LOOK_AGAIN, quick: Duration::ZERO, again: TRY_AGAIN };
}

const AT_ONCE: Duration = Duration::from_millis(100);

/// An address that could not be used: which, since when, and when it was last tried.
type Failed = (SocketAddr, Instant, Instant);

/// What the listener is doing, told to its owner each time it changes.
#[derive(Clone, PartialEq, Debug)]
pub enum Status {
    Off,
    Listening(SocketAddr),
    /// The address could not be used, and why, as the system put it.
    Cannot(SocketAddr, String),
}

/// The connections being answered, the oldest first.
#[derive(Default)]
struct Places {
    /// Each with a number of its own, the device, and the connection, by which it can be ended. No second handle is made for
    /// that: Windows does not let the service have one, with its few rights (early.rs).
    held: VecDeque<(u64, IpAddr, Arc<TcpStream>)>,
    next: u64,
    /// How many are still being worked on, also of those that had to give up their place.
    busy: usize,
}

impl Places {
    /// Takes a place for a device and gives its number, if there is one for it. When all are taken, the connection that has
    /// held one longest is ended and gives up its own: an answer takes a moment, so that is one that keeps still. Without that,
    /// one device with several addresses, as IPv6 gives them, could keep everybody else out.
    fn take(&mut self, from: IpAddr, stream: Arc<TcpStream>) -> Option<u64> {
        if self.busy >= MOST_AT_WORK || self.held.iter().filter(|h| h.1 == from).count() >= MOST_FROM_ONE {
            return None;
        }
        if self.held.len() >= MOST_AT_ONCE {
            let (_, _, oldest) = self.held.pop_front()?;
            let _ = oldest.shutdown(Shutdown::Both);
        }
        self.next += 1;
        self.busy += 1;
        self.held.push_back((self.next, from, stream));
        Some(self.next)
    }

    /// Its work is over, whether it still had its place or not.
    fn give_back(&mut self, number: u64) {
        self.busy -= 1;
        self.held.retain(|h| h.0 != number);
    }
}

/// Keeps a listener on the address in the settings, moving it when the settings change, and trying again while the
/// address is not there yet. `told` hears each change of what it is doing.
pub fn keep(
    pace: Pace,
    wanted: impl FnMut(&mut Option<String>) -> Option<SocketAddr> + Send + 'static,
    handle: impl Fn(&TcpStream) + Send + Sync + 'static,
    told: impl Fn(&Status) + Send + 'static,
) {
    keep_by(pace, |address| TcpListener::bind(address), |work| std::thread::Builder::new().spawn(work).map(|_| ()), wanted, handle, told);
}

type Work = Box<dyn FnOnce() + Send>;

/// `keep`, with its ways to a listener and to a thread, which a test puts its own in place of.
fn keep_by(
    pace: Pace,
    bind: impl Fn(SocketAddr) -> std::io::Result<TcpListener> + Send + 'static,
    spawn: impl Fn(Work) -> std::io::Result<()> + Send + 'static,
    mut wanted: impl FnMut(&mut Option<String>) -> Option<SocketAddr> + Send + 'static,
    handle: impl Fn(&TcpStream) + Send + Sync + 'static,
    told: impl Fn(&Status) + Send + 'static,
) {
    let handle = Arc::new(handle);
    std::thread::spawn(move || {
        let places: Arc<Mutex<Places>> = Arc::default();
        let mut listening: Option<(SocketAddr, TcpListener)> = None;
        let mut status = Status::Off;
        let mut failed: Option<Failed> = None;
        let mut told_wrong = None;
        loop {
            let want = wanted(&mut told_wrong);
            if want.is_none() && !pace.quick.is_zero() {
                failed = None;
            }
            if listening.as_ref().map(|l| l.0) != want {
                listening = None;
                // The address it had is given up now, whatever becomes of the new one.
                let still = if matches!(status, Status::Listening(_)) { Status::Off } else { status.clone() };
                let now = match want {
                    None => Status::Off,
                    Some(address) if failed.is_some_and(|f| f.0 == address && f.2.elapsed() < pause(&f, &pace)) => still,
                    Some(address) => match bind(address).and_then(|l| l.set_nonblocking(true).map(|_| l)) {
                        Ok(listener) => {
                            listening = Some((address, listener));
                            failed = None;
                            Status::Listening(address)
                        }
                        Err(why) => {
                            let now = Instant::now();
                            let since = failed.filter(|f| f.0 == address).map_or(now, |f| f.1);
                            failed = Some((address, since, now));
                            if now - since < pace.quick { still } else { Status::Cannot(address, why.to_string()) }
                        }
                    },
                };
                if now != status {
                    told(&now);
                    status = now;
                }
            }
            let hurry = listening.is_none() && failed.is_some_and(|f| pause(&f, &pace) < pace.look);
            let until = Instant::now() + if hurry { AT_ONCE } else { pace.look };
            while Instant::now() < until {
                let Some((_, listener)) = listening.as_ref() else {
                    std::thread::sleep(Duration::from_millis(250).min(until.saturating_duration_since(Instant::now())));
                    continue;
                };
                match listener.accept() {
                    Ok((stream, peer)) => {
                        if stream.set_nonblocking(false).is_err() {
                            continue;
                        }
                        let stream = Arc::new(stream);
                        let Some(number) = places.lock().unwrap().take(peer.ip(), stream.clone()) else { continue };
                        let (handle, back) = (handle.clone(), places.clone());
                        let answer = move || {
                            handle(&stream);
                            back.lock().unwrap().give_back(number);
                        };
                        // With no thread to be had this caller is dropped, and the next may find one.
                        if spawn(Box::new(answer)).is_err() {
                            places.lock().unwrap().give_back(number);
                        }
                    }
                    Err(_) => std::thread::sleep(Duration::from_millis(100)),
                }
            }
        }
    });
}

/// How long to wait before an address that could not be used is tried again.
fn pause(failed: &Failed, pace: &Pace) -> Duration {
    if failed.2 - failed.1 < pace.quick {
        AT_ONCE
    } else {
        pace.again
    }
}

/// The connection, with a time by which everything must have arrived or left, however slowly it trickles.
pub struct Timed<'a> {
    pub stream: &'a TcpStream,
    pub until: Instant,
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

/// A request on its way. It is looked for again and again, since on Windows a read that waits does not notice that the
/// connection was ended from here (`Places::take`).
struct Coming<'a>(Timed<'a>);

impl Read for Coming<'_> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let mut stream = self.0.stream;
        loop {
            stream.set_nonblocking(true)?;
            let got = stream.read(buf);
            stream.set_nonblocking(false)?;
            match got {
                Err(why) if why.kind() == std::io::ErrorKind::WouldBlock => std::thread::sleep(self.0.left()?.min(Duration::from_millis(10))),
                got => return got,
            }
        }
    }
}

pub struct Request {
    pub method: String,
    pub path: String,
    #[cfg_attr(windows, allow(dead_code))]
    pub query: String,
    pub host: Option<String>,
}

pub fn read_request(stream: &TcpStream) -> Option<Request> {
    let coming = Coming(Timed { stream, until: Instant::now() + PATIENCE });
    let mut reader = BufReader::new(coming.take(MOST_HEADER));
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

#[cfg_attr(windows, allow(dead_code))]
pub fn number(query: &str, name: &str) -> Option<i64> {
    query.split('&').filter_map(|p| p.split_once('=')).find(|(k, _)| *k == name)?.1.parse().ok()
}

pub fn respond(stream: &TcpStream, status: &str, kind: &str, body: &[u8], head_only: bool, cache: bool) -> std::io::Result<()> {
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

/// A request counts only if it names this page's own address or this computer's own name, so a site that points its
/// own name at this address (DNS rebinding) gets nothing. The names are the ones a home network or a private VPN
/// gives a computer: its name alone, name.local, and name.<network>.ts.net. A server's own name can be a whole one, such as
/// server.example.com: then that one and its first part count, and nothing else.
pub fn host_matches(host: Option<&str>, address: Option<SocketAddr>, name: &str) -> bool {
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
    if !name.split('.').all(|part| !part.is_empty() && part.chars().all(fine)) {
        return false;
    }
    if let Some((first, _)) = name.split_once('.') {
        return bare == name || bare == first;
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

/// The names at /now that docs/read-with-other-tools.md promises for every 1.x version, held on both systems: each writer is given the same
/// readings and has to say the same of them, in the same units, and nothing that is not so where it has no reading.
/// Do not change this list to make a test pass. A name in it may not be renamed, dropped or given another meaning before 2.0.
#[cfg(test)]
pub mod promised {
    use crate::drives::{Drive, Drives};
    use crate::more::More;

    /// A name, what stands there of the readings below, and what where nothing is known. Only the names of the program's
    /// version and of the computer are always there; a restart is then "false" and the drives an empty list.
    #[rustfmt::skip]
    const NAMES: [(&str, &str, &str); 21] = [
        ("version", concat!("\"", env!("CARGO_PKG_VERSION"), "\""), concat!("\"", env!("CARGO_PKG_VERSION"), "\"")),
        ("host", "\"nas\"", "\"nas\""),
        ("at", "1798131976", "null"),
        ("cpu", "12.5", "null"), ("ram", "40.5", "null"), ("gpu", "3.5", "null"),
        ("ramUsed", "8589934592", "null"), ("ramTotal", "17179869184", "null"),
        ("gpuUsed", "1073741824", "null"), ("gpuTotal", "4294967296", "null"),
        ("cpuHeat", "55.5", "null"), ("gpuHeat", "44.5", "null"),
        ("down", "1024", "null"), ("up", "2048", "null"), ("diskRead", "3000", "null"), ("diskWrite", "4000", "null"),
        ("processes", "312", "null"), ("updates", "12", "null"),
        ("restart", "true", "false"),
        ("uptime", "90061", "null"),
        ("drives", r#"[{"name":"data","total":1000000000000,"free":50000000000,"low":true}]"#, "[]"),
    ];

    #[cfg(windows)]
    pub fn names() -> impl Iterator<Item = &'static str> {
        NAMES.iter().map(|n| n.0)
    }

    pub const AT: i64 = 1_798_131_976;

    /// What the writers are given beside their own readings.
    pub fn drives() -> Drives {
        Drives { drives: vec![Drive { name: "data".into(), total: 1_000_000_000_000, free: 50_000_000_000 }], ..Default::default() }
    }

    pub fn more() -> More {
        More { uptime: Some(90_061), disk: Some((3000.0, 4000.0)), updates: Some(12), restart: true, ..Default::default() }
    }

    /// The names of an object and what stands at each, as it is written.
    pub fn fields(json: &str) -> Vec<(String, String)> {
        let inside = json.strip_prefix('{').and_then(|j| j.strip_suffix('}')).expect("an object");
        let (mut found, mut depth, mut quoted, mut escaped, mut from) = (Vec::new(), 0, false, false, 0);
        for (i, c) in inside.char_indices().chain([(inside.len(), ',')]) {
            match c {
                _ if escaped => escaped = false,
                '\\' if quoted => escaped = true,
                '"' => quoted = !quoted,
                _ if quoted => {}
                '{' | '[' => depth += 1,
                '}' | ']' => depth -= 1,
                ',' if depth == 0 => {
                    let (name, value) = inside[from..i].split_once(':').expect("a name and a value");
                    found.push((name.trim_matches('"').to_string(), value.to_string()));
                    from = i + 1;
                }
                _ => {}
            }
        }
        found
    }

    /// Holds the answer with the readings above, and the one with none, to the names.
    pub fn hold(known: &str, unknown: &str) {
        for (answer, which) in [(known, 1), (unknown, 2)] {
            let all = fields(answer);
            for name in NAMES {
                let expected = if which == 1 { name.1 } else { name.2 };
                let there: Vec<&str> = all.iter().filter(|f| f.0 == name.0).map(|f| f.1.as_str()).collect();
                assert_eq!(there, [expected], "{} in {answer}", name.0);
            }
        }
    }

    /// The guide's table names these and no others.
    #[test]
    fn the_readme_promises_these_names() {
        let table = include_str!("../docs/read-with-other-tools.md").split_once("| Name | What it is |").expect("the table of /now").1;
        let rows = table.lines().skip(2).take_while(|l| l.starts_with('|'));
        let mut told: Vec<&str> = rows.flat_map(|r| r.split('|').nth(1).unwrap().split('`').skip(1).step_by(2)).collect();
        let mut held: Vec<&str> = NAMES.iter().map(|n| n.0).collect();
        told.sort();
        held.sort();
        assert_eq!(told, held);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An address of this computer that no other test has: a port that was given back can be given out again at once.
    fn free_address() -> SocketAddr {
        use std::sync::atomic::{AtomicU8, Ordering};
        static GIVEN: AtomicU8 = AtomicU8::new(2);
        let own = std::net::IpAddr::from([127, 0, 0, GIVEN.fetch_add(1, Ordering::SeqCst)]);
        TcpListener::bind((own, 0)).unwrap().local_addr().unwrap()
    }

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

    /// A computer with a whole name answers to that and to its first part, and to no other name that holds them.
    #[test]
    fn a_whole_name_is_the_computers_own_too() {
        let here: Option<SocketAddr> = "100.64.0.5:8770".parse().ok();
        let m = |h: &str| host_matches(Some(h), here, "server.example.com");
        assert!(m("server.example.com:8770") && m("server:8770") && m("100.64.0.5:8770"));
        for wrong in ["example.com:8770", "com:8770", "server.example:8770", "server.example.com", "server.example.com:80", "server.example.com.evil.example:8770",
            "evil.server.example.com:8770", "server.evil.example:8770", "serverxexample.com:8770", "server.:8770", "server.example.com.:8770", ".example.com:8770"] {
            assert!(!m(wrong), "{wrong}");
        }
        for odd in [".", "server.", ".example.com", "server..com", "ser_ver.example.com", "server.example com"] {
            assert!(!host_matches(Some(&format!("{odd}:8770")), here, odd) && !host_matches(Some("server:8770"), here, odd), "{odd}");
        }
    }

    /// Emptying the address stops the listener within seconds, and each change is told.
    #[test]
    fn a_listener_stops_soon_after_its_address_is_taken_away() {
        use std::sync::atomic::{AtomicBool, Ordering};
        let address = free_address();
        let on = Arc::new(AtomicBool::new(true));
        let heard: Arc<Mutex<Vec<Status>>> = Arc::default();
        let (on2, heard2) = (on.clone(), heard.clone());
        keep(Pace::USUAL, move |_| on2.load(Ordering::SeqCst).then_some(address), |_| {}, move |s| heard2.lock().unwrap().push(s.clone()));
        let reach = || TcpStream::connect_timeout(&address, Duration::from_millis(300)).is_ok();
        let began = Instant::now();
        while !reach() && began.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_millis(50));
        }
        assert!(reach());
        on.store(false, Ordering::SeqCst);
        let gone = Instant::now();
        while reach() && gone.elapsed() < Duration::from_secs(10) {
            std::thread::sleep(Duration::from_millis(100));
        }
        let took = gone.elapsed();
        assert!(took < LOOK_AGAIN + Duration::from_secs(1), "still answered after {took:?}");
        assert_eq!(*heard.lock().unwrap(), [Status::Listening(address), Status::Off]);
    }

    /// A browser opens up to six connections to one address, and each of them gets its answer.
    #[test]
    fn six_at_once_from_one_device_are_all_answered() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        let address = free_address();
        let inside = AtomicUsize::new(0);
        // Each waits for the others, so that all six are held at the same time.
        let handle = move |stream: &TcpStream| {
            let _ = read_request(stream);
            inside.fetch_add(1, Ordering::SeqCst);
            let began = Instant::now();
            while inside.load(Ordering::SeqCst) < 6 && began.elapsed() < Duration::from_secs(3) {
                std::thread::sleep(Duration::from_millis(10));
            }
            let _ = respond(stream, "200 OK", "text/plain", b"here", false, false);
        };
        keep(Pace::USUAL, move |_| Some(address), handle, |_| {});
        let began = Instant::now();
        let connect = || loop {
            match TcpStream::connect(address) {
                Ok(stream) => return stream,
                Err(why) => assert!(began.elapsed() < Duration::from_secs(10), "{why}"),
            }
            std::thread::sleep(Duration::from_millis(50));
        };
        let mut all: Vec<TcpStream> = (0..6).map(|_| connect()).collect();
        for stream in &mut all {
            let _ = stream.write_all(b"GET / HTTP/1.1\r\nHost: x\r\n\r\n");
        }
        let answered = all.into_iter().filter_map(|mut s| {
            let mut text = String::new();
            s.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
            s.read_to_string(&mut text).ok().filter(|_| text.ends_with("here"))
        });
        assert_eq!(answered.count(), 6);
    }

    type Heard = Arc<Mutex<Vec<Status>>>;

    /// A listener that Windows has no thread for, or that cannot have its address until `there` has passed.
    fn stand_in(pace: Pace, there: Duration) -> (SocketAddr, Heard, Arc<Mutex<Vec<Duration>>>) {
        let address = free_address();
        let (heard, tries): (Heard, Arc<Mutex<Vec<Duration>>>) = Default::default();
        let (heard2, tries2, began) = (heard.clone(), tries.clone(), Instant::now());
        let bind = move |at| {
            tries2.lock().unwrap().push(began.elapsed());
            if began.elapsed() < there { Err(std::io::ErrorKind::AddrNotAvailable.into()) } else { TcpListener::bind(at) }
        };
        let spawn = |work: Work| std::thread::Builder::new().spawn(work).map(|_| ());
        keep_by(pace, bind, spawn, move |_| Some(address), |_| {}, move |s| heard2.lock().unwrap().push(s.clone()));
        (address, heard, tries)
    }

    /// An address that is there a moment later is tried again at once and nothing is said of it; one that stays away is told
    /// after that time, and then tried more seldom. An address that nobody is just giving up is told of at once.
    #[test]
    fn an_address_that_comes_late_is_tried_again() {
        let ms = Duration::from_millis;
        let pace = Pace { look: ms(400), quick: ms(1500), again: ms(700) };
        let soon = stand_in(pace, ms(800));
        let never = stand_in(pace, Duration::from_secs(60));
        let plain = stand_in(Pace { quick: Duration::ZERO, ..pace }, ms(1000));
        std::thread::sleep(ms(1300));
        assert_eq!(*soon.1.lock().unwrap(), [Status::Listening(soon.0)]);
        assert!(soon.2.lock().unwrap().len() >= 5, "{:?}", soon.2);
        assert!(never.1.lock().unwrap().is_empty(), "{:?}", never.1);
        assert!(matches!(plain.1.lock().unwrap()[0], Status::Cannot(..)));
        std::thread::sleep(ms(2200));
        assert!(matches!(never.1.lock().unwrap()[..], [Status::Cannot(..)]), "{:?}", never.1);
        let later: Vec<Duration> = never.2.lock().unwrap().iter().copied().filter(|t| *t > ms(1900)).collect();
        assert!(later.windows(2).all(|w| w[1] - w[0] >= ms(700)), "{later:?}");
        assert_eq!(plain.1.lock().unwrap().last(), Some(&Status::Listening(plain.0)));
        #[cfg(windows)]
        {
            let p = crate::share::PACE;
            assert_eq!([p.look, p.quick, p.again].map(|t| t.as_secs()), [1, 5, 30]);
        }
        assert_eq!([Pace::USUAL.look, Pace::USUAL.quick, Pace::USUAL.again].map(|t| t.as_secs()), [2, 0, 30]);
    }

    /// Once the address is changed the old one is closed, so it is not called shared any more, also while the
    /// new one is still being tried and nothing is said of that.
    #[test]
    fn an_address_that_was_given_up_is_not_told_of_any_longer() {
        let ms = Duration::from_millis;
        let (old, new): (SocketAddr, SocketAddr) = ("127.0.0.1:1".parse().unwrap(), "127.0.0.1:2".parse().unwrap());
        let began = Instant::now();
        let heard = Arc::new(Mutex::new(Vec::new()));
        let told = heard.clone();
        let bind = move |at| if at == old { TcpListener::bind("127.0.0.1:0") } else { Err(std::io::ErrorKind::AddrNotAvailable.into()) };
        let wanted = move |_: &mut _| Some(if began.elapsed() < ms(500) { old } else { new });
        let pace = Pace { look: ms(100), quick: ms(1500), again: ms(700) };
        keep_by(pace, bind, |work| std::thread::Builder::new().spawn(work).map(|_| ()), wanted, |_| {}, move |s: &Status| told.lock().unwrap().push(s.clone()));
        std::thread::sleep(ms(1300));
        assert_eq!(*heard.lock().unwrap(), [Status::Listening(old), Status::Off]);
        std::thread::sleep(ms(1700));
        assert!(matches!(heard.lock().unwrap()[..], [Status::Listening(..), Status::Off, Status::Cannot(at, _)] if at == new));
    }

    /// With no thread to be had the caller is dropped, its place is free again and the listener goes on. Before, that ended
    /// the whole program.
    #[test]
    fn a_caller_without_a_thread_is_dropped_and_the_next_is_answered() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        let address = free_address();
        let calls = AtomicUsize::new(0);
        // More than one device may hold at once are refused, so a place that was not given back would show.
        let spawn = move |work: Work| {
            if calls.fetch_add(1, Ordering::SeqCst) < 2 * MOST_FROM_ONE {
                return Err(std::io::ErrorKind::OutOfMemory.into());
            }
            std::thread::Builder::new().spawn(work).map(|_| ())
        };
        let handle = |stream: &TcpStream| {
            let _ = read_request(stream);
            let _ = respond(stream, "200 OK", "text/plain", b"here", false, false);
        };
        keep_by(Pace::USUAL, |at| TcpListener::bind(at), spawn, move |_| Some(address), handle, |_| {});
        let ask = || {
            let mut s = TcpStream::connect_timeout(&address, Duration::from_secs(3)).ok()?;
            s.set_read_timeout(Some(Duration::from_secs(5))).ok()?;
            let _ = s.write_all(b"GET / HTTP/1.1\r\nHost: x\r\n\r\n");
            let mut text = String::new();
            let _ = s.read_to_string(&mut text);
            Some(text.ends_with("here"))
        };
        while ask().is_none() {}
        let answers: Vec<bool> = (0..2 * MOST_FROM_ONE + 1).filter_map(|_| ask()).collect();
        assert_eq!((answers.first(), answers.last()), (Some(&false), Some(&true)), "{answers:?}");
    }

    /// However many one address opens, others still find a place. When every place is taken, a new one is let in and the oldest
    /// is ended, but there are never more at work than twice the places.
    #[test]
    fn nobody_can_take_all_places() {
        let device = |n: u8| IpAddr::from([192, 168, 1, n]);
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let mut far = Vec::new();
        let mut near = || {
            far.push(TcpStream::connect(listener.local_addr().unwrap()).unwrap());
            Arc::new(listener.accept().unwrap().0)
        };
        let ended = |s: &TcpStream| {
            let mut s = s;
            s.set_read_timeout(Some(Duration::from_millis(100))).unwrap();
            matches!(s.read(&mut [0]), Ok(0))
        };
        let mut places = Places::default();
        let first = near();
        let one: Vec<u64> = std::iter::once(first.clone()).chain((0..11).map(|_| near())).filter_map(|s| places.take(device(1), s)).collect();
        assert_eq!(one.len(), MOST_FROM_ONE);
        let others = (2..26).filter(|n| places.take(device(*n), near()).is_some()).count();
        assert_eq!((others, places.held.len(), places.busy), (24, 32, 32));
        assert!(!ended(&first));
        assert!(places.take(device(200), near()).is_some());
        assert_eq!((places.held.len(), places.busy, places.held[0].0), (32, 33, one[1]));
        assert!(ended(&first));
        // It ends its work a moment later, and nobody else's place goes with it.
        places.give_back(one[0]);
        assert_eq!((places.held.len(), places.busy), (32, 32));
        places.give_back(one[1]);
        assert_eq!((places.held.len(), places.busy), (31, 31));
        let more = (30..100).filter(|n| places.take(device(*n), near()).is_some()).count();
        assert_eq!((more, places.held.len(), places.busy), (33, 32, MOST_AT_WORK));
    }

    /// The same on a real connection: thirty-two that keep still, from what stand for four addresses, end one by one as others
    /// come, and each of those is answered at once.
    #[test]
    fn those_that_keep_still_make_room() {
        let address = free_address();
        let (still, places) = (Arc::new(Mutex::new(0)), Arc::new(Mutex::new(Places::default())));
        let listener = TcpListener::bind(address).unwrap();
        let (count, all) = (still.clone(), places.clone());
        std::thread::spawn(move || {
            for (n, stream) in listener.incoming().enumerate() {
                let stream = Arc::new(stream.unwrap());
                let from = IpAddr::from([10, 0, 0, (n / MOST_FROM_ONE) as u8]);
                let number = all.lock().unwrap().take(from, stream.clone()).unwrap();
                let (count, all) = (count.clone(), all.clone());
                std::thread::spawn(move || {
                    match read_request(&stream) {
                        Some(_) => _ = respond(&stream, "200 OK", "text/plain", b"here", false, false),
                        None => *count.lock().unwrap() += 1,
                    }
                    all.lock().unwrap().give_back(number);
                });
            }
        });
        let _quiet: Vec<TcpStream> = (0..MOST_AT_ONCE).map(|_| TcpStream::connect(address).unwrap()).collect();
        let began = Instant::now();
        for _ in 0..5 {
            let mut s = TcpStream::connect(address).unwrap();
            s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
            s.write_all(b"GET / HTTP/1.1\r\nHost: x\r\n\r\n").unwrap();
            let mut text = String::new();
            let _ = s.read_to_string(&mut text);
            assert!(text.ends_with("here"), "{text}");
        }
        assert!(began.elapsed() < Duration::from_secs(4), "{:?}", began.elapsed());
        std::thread::sleep(Duration::from_millis(300));
        // The first of the five took the place of one that kept still; the others found the place of the one before them.
        assert!((1..=5).contains(&*still.lock().unwrap()), "{}", still.lock().unwrap());
        assert!(places.lock().unwrap().busy < MOST_AT_ONCE);
    }

    /// The Linux page asks again by itself when an answer goes missing, and not once more when it has come.
    #[test]
    fn the_page_asks_again() {
        let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src").join("linux");
        let mut node = std::process::Command::new("node");
        // Without it Windows opens a console window for it.
        #[cfg(windows)]
        std::os::windows::process::CommandExt::creation_flags(&mut node, 0x0800_0000);
        let node = node.args(["page_again.js", "page.js", "again.js"].map(|name| folder.join(name))).output();
        let Ok(node) = node else {
            println!("There is no Node here, so the page was not tried.");
            return;
        };
        assert_eq!(String::from_utf8_lossy(&node.stdout).trim(), "script 3, past 3, diary 3", "{}", String::from_utf8_lossy(&node.stderr));
    }

    /// On the Red Hat family, sudo does not look in /usr/local/bin, where the program is. So no command in the guides or in the
    /// program's own words has the bare name after sudo, and none is left for the reader to put together.
    #[test]
    fn every_command_with_sudo_names_the_whole_path() {
        fn all(folder: &std::path::Path, found: &mut Vec<std::path::PathBuf>) {
            for file in std::fs::read_dir(folder).unwrap().map(|e| e.unwrap().path()) {
                if file.is_dir() {
                    all(&file, found);
                } else {
                    found.push(file);
                }
            }
        }
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        // The Linux tests are built on Windows and run elsewhere, without the source.
        if !root.join("docs").is_dir() {
            return;
        }
        let mut files = vec![root.join("README.md")];
        all(&root.join("docs"), &mut files);
        all(&root.join("src"), &mut files);
        let mut whole = 0;
        for file in files {
            let Ok(text) = std::fs::read_to_string(&file) else { continue };
            whole += text.matches(concat!("sudo ", "/usr/local/bin/taskbar-system-hud --")).count();
            for wrong in [concat!("sudo ", "taskbar-system-hud"), concat!("{sudo}", "taskbar-system-hud"), concat!("with sudo ", "in front")] {
                assert!(!text.contains(wrong), "{}: {wrong}", file.display());
            }
        }
        assert!(whole >= 12, "{whole}");
    }

    /// What the guides say of what is given and of what reaches out.
    #[test]
    fn the_readme_leaves_nothing_out() {
        let line_in = |text: &'static str, begins: &str| text.lines().find(|l| l.starts_with(begins)).unwrap_or_else(|| panic!("no line begins with {begins}"));
        let (power, watch) = (include_str!("../docs/power.md"), include_str!("../docs/linux-watch.md"));
        // 124a, L5: where a figure in watts says how it was made, and where it does not.
        assert!(line_in(power, "- In the panel,").contains(r#"the panel says "about""#) && line_in(power, "- In the CSV file,").contains("the heading says that it is an estimate"));
        // 124b, 16: both programs give an address that was typed without a name.
        let (windows, linux) = include_str!("../docs/privacy.md").split_once("\n## The Linux program\n").unwrap();
        for gives in [windows, linux] {
            assert!(gives.contains("The same is true of an address of your own for the internet"));
        }
        // 124c, 7: all that /now and the page have, up to the words that end the list, and an address from the list.
        let given = linux.split_once("**The page, and `/now` beside it, give:**").unwrap().1.split_once("**The page alone also gives**").unwrap().0;
        for word in ["battery or UPS", "plugged in", "how worn the battery is", "kinds of warning that you turned off", "a high temperature and wear"] {
            assert!(given.contains(word), "{word}");
        }
        assert!(linux.contains("They give nothing else") && linux.contains("has never given its name, the page gives its address from your list"));
        // 124c, 1: a name in the list and a name to ask by are two things.
        assert!(line_in(watch, "An address needs its port.").contains("looks up its address and asks the other computer by that"));
        assert!(line_in(include_str!("../docs/read-with-other-tools.md"), "- In the lists of the Windows meters and the Linux program,").contains("They look up the names in their lists and ask by the address"));
        // 125, 8, 11 and 12: the commands as they work, which servers have no figure, and that both programs ask the name server.
        assert!(watch.lines().any(|l| l == "sudo /usr/local/bin/taskbar-system-hud --test-alert"));
        for text in [watch, include_str!("../README.md"), include_str!("../docs/linux.md")] {
            assert!(!text.lines().any(|l| l == "taskbar-system-hud --test-alert"));
        }
        assert!(line_in(watch, "If you run the program yourself, without the service,").contains("Use your own copy of the program in both commands and leave out `sudo`"));
        assert!(line_in(power, "- a server, unless its board has a power meter of its own.").contains("built for a rack, a tower whose maker calls it a server, and any computer with more than one processor"));
        assert!(line_in(windows, "Some addresses that you type are names.").ends_with("through your usual name server:"));
        assert!(line_in(windows, "- A name in the list of computers").contains("looked up once a minute, or every half minute while that computer does not answer"));
        assert!(linux.contains("through your usual name server. It does so every five minutes, or every half minute while that computer does not answer"));
    }

    /// Two settings are described there one after the other, and only one of them is a number.
    #[test]
    fn the_readme_says_which_setting_to_leave_at_0() {
        let part = include_str!("../docs/linux-watch.md").lines().find(|l| l.starts_with("With `AlertOthers = 1`")).unwrap();
        assert!(part.contains(" Leave `AlertOthers` at 0 if they send alerts of their own"), "{part}");
        assert!(!part.contains("Leave it"), "{part}");
    }

    /// The guide says how the port is let through the firewall of Red Hat's family and openSUSE, and how it is closed again.
    #[test]
    fn the_readme_opens_and_closes_the_port() {
        let row = include_str!("../docs/problems.md").lines().find(|l| l.contains("Red Hat") && l.contains("openSUSE")).unwrap();
        let steps: Vec<&str> = row.split('`').filter(|part| part.starts_with("sudo ")).collect();
        let change = |what: &str| format!("sudo firewall-cmd --permanent --{what}-port=8770/tcp");
        assert_eq!(steps, [&change("add"), "sudo firewall-cmd --reload", &change("remove"), "sudo firewall-cmd --reload"]);
        assert!(row.contains("no password"));
    }

    /// 124c, 8: every source file that opens a connection to another computer is named where the guide says what reaches the network.
    #[cfg(windows)]
    #[test]
    fn the_readme_names_every_file_that_reaches_out() {
        let named = include_str!("../docs/build-and-check.md").split_once("\n### What reaches the network\n").unwrap().1.split("\n### ").next().unwrap();
        let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut found = 0;
        for (folder, before) in [(src.clone(), "src/"), (src.join("linux"), "src/linux/")] {
            for file in std::fs::read_dir(folder).unwrap().flatten() {
                let name = file.file_name().into_string().unwrap();
                let text = std::fs::read_to_string(file.path()).unwrap_or_default();
                let product = text.split("#[cfg(test)]\nmod tests").next().unwrap();
                let calls = ["TcpStream::connect", "to_socket_addrs()", "InternetOpenW", "WinHttpOpen", "send_to("].iter().any(|c| product.contains(c));
                // The one that asks this computer's own UPS program reaches no other.
                if name.ends_with(".rs") && calls && name != "ups.rs" {
                    found += 1;
                    assert!(named.contains(&format!("`{before}{name}`")), "{before}{name}");
                }
            }
        }
        assert!(found >= 5, "{found}");
    }

    /// The live graph waits for no older question and for no clock, the choice outlives a start of the
    /// program, and the log of a computer that is off is not asked every second.
    #[test]
    fn the_page_goes_on() {
        let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src").join("linux");
        let mut node = std::process::Command::new("node");
        // Without it Windows opens a console window for it.
        #[cfg(windows)]
        std::os::windows::process::CommandExt::creation_flags(&mut node, 0x0800_0000);
        let node = node.args(["page_live.js", "page.js"].map(|name| folder.join(name))).output();
        let Ok(node) = node else {
            println!("There is no Node here, so the page was not tried.");
            return;
        };
        assert_eq!(String::from_utf8_lossy(&node.stdout).trim(), "all of it holds", "{}", String::from_utf8_lossy(&node.stderr));
    }

    #[test]
    fn query_numbers_are_read() {
        assert_eq!(number("from=10&to=-5", "to"), Some(-5));
        assert_eq!(number("from=x", "from"), None);
        assert_eq!(number("", "from"), None);
    }
}
