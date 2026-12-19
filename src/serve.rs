//! A small, read-only web server: the listener and the parts of a request and an answer that the Linux web page and
//! the Windows meters' shared figures (share.rs) both use. It answers only requests made to its own address, so that
//! another web site cannot read it through a visitor's browser.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{IpAddr, SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const MOST_HEADER: u64 = 16 * 1024;
const MOST_AT_ONCE: usize = 16;
/// How many of those places one device may hold, so that one slow or busy device cannot take them all.
const MOST_FROM_ONE: usize = 4;
/// The whole of a request must arrive within this, and the whole answer must leave within it.
const PATIENCE: Duration = Duration::from_secs(10);

/// How often the address in the settings is read again, so that a change or an emptied box takes effect within
/// seconds (review030 F6).
const LOOK_AGAIN: Duration = Duration::from_secs(2);
/// How often an address that could not be used is tried again, such as a VPN's before it has connected.
const TRY_AGAIN: Duration = Duration::from_secs(30);

/// What the listener is doing, told to its owner each time it changes.
#[derive(Clone, PartialEq, Debug)]
pub enum Status {
    Off,
    Listening(SocketAddr),
    /// The address could not be used, and why, as the system put it.
    Cannot(SocketAddr, String),
}

/// Keeps a listener on the address in the settings, moving it when the settings change, and trying again while the
/// address is not there yet. `told` hears each change of what it is doing.
pub fn keep(
    mut wanted: impl FnMut(&mut Option<String>) -> Option<SocketAddr> + Send + 'static,
    handle: impl Fn(TcpStream) + Send + Sync + 'static,
    told: impl Fn(&Status) + Send + 'static,
) {
    let handle = Arc::new(handle);
    std::thread::spawn(move || {
        let busy = Arc::new(AtomicUsize::new(0));
        let from_each: Arc<Mutex<HashMap<IpAddr, usize>>> = Arc::default();
        let mut listening: Option<(SocketAddr, TcpListener)> = None;
        let mut status = Status::Off;
        let mut failed: Option<(SocketAddr, Instant)> = None;
        let mut told_wrong = None;
        loop {
            let want = wanted(&mut told_wrong);
            if listening.as_ref().map(|l| l.0) != want {
                listening = None;
                let now = match want {
                    None => Status::Off,
                    Some(address) if failed.is_some_and(|(a, at)| a == address && at.elapsed() < TRY_AGAIN) => status.clone(),
                    Some(address) => match TcpListener::bind(address).and_then(|l| l.set_nonblocking(true).map(|_| l)) {
                        Ok(listener) => {
                            listening = Some((address, listener));
                            failed = None;
                            Status::Listening(address)
                        }
                        Err(why) => {
                            failed = Some((address, Instant::now()));
                            Status::Cannot(address, why.to_string())
                        }
                    },
                };
                if now != status {
                    told(&now);
                    status = now;
                }
            }
            let until = Instant::now() + LOOK_AGAIN;
            while Instant::now() < until {
                let Some((_, listener)) = listening.as_ref() else {
                    std::thread::sleep(Duration::from_millis(250));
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
                        let (handle, busy, from_each) = (handle.clone(), busy.clone(), from_each.clone());
                        std::thread::spawn(move || {
                            handle(stream);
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

pub struct Request {
    pub method: String,
    pub path: String,
    #[cfg_attr(windows, allow(dead_code))]
    pub query: String,
    pub host: Option<String>,
}

pub fn read_request(stream: &TcpStream) -> Option<Request> {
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

#[cfg_attr(windows, allow(dead_code))]
pub fn number(query: &str, name: &str) -> Option<i64> {
    query.split('&').filter_map(|p| p.split_once('=')).find(|(k, _)| *k == name)?.1.parse().ok()
}

pub fn respond(stream: &mut TcpStream, status: &str, kind: &str, body: &[u8], head_only: bool, cache: bool) -> std::io::Result<()> {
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
/// gives a computer: its name alone, name.local, and name.<network>.ts.net.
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

    /// Emptying the address stops the listener within seconds, and each change is told (review030 F6).
    #[test]
    fn a_listener_stops_soon_after_its_address_is_taken_away() {
        use std::sync::atomic::AtomicBool;
        let port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        let address: SocketAddr = format!("127.0.0.1:{port}").parse().unwrap();
        let on = Arc::new(AtomicBool::new(true));
        let heard: Arc<Mutex<Vec<Status>>> = Arc::default();
        let (on2, heard2) = (on.clone(), heard.clone());
        keep(move |_| on2.load(Ordering::SeqCst).then_some(address), |_| {}, move |s| heard2.lock().unwrap().push(s.clone()));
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

    #[test]
    fn query_numbers_are_read() {
        assert_eq!(number("from=10&to=-5", "to"), Some(-5));
        assert_eq!(number("from=x", "from"), None);
        assert_eq!(number("", "from"), None);
    }
}
