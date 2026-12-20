//! Alerts on a phone. When something on this computer needs a look (alert.rs), a short line goes to the ntfy address
//! in the settings, and the ntfy app on the phone shows it. It is off until the person gives an address, and it sends
//! nothing but those lines. An http:// address, such as a server of one's own on the home network or Tailscale, is
//! spoken to directly; an https:// one goes through curl, which checks the server's certificate.

use super::tool;
use crate::alert::{causes, say, Facts, Watch};
use std::collections::VecDeque;
use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

pub const ADDRESS: &str = "AlertAddress";
pub const TOKEN: &str = "AlertToken";
/// Sends one line, to try the address: --test-alert.
pub const TEST: &str = "--test-alert";
const LONGEST: Duration = Duration::from_secs(10);
const RETRY: Duration = Duration::from_secs(60);
/// A line that could not be sent for this long is no longer news. It is dropped, and its cause is told afresh, with
/// the figures of then, if it still stands.
const OLD: Duration = Duration::from_secs(6 * 3600);
const MOST_WAITING: usize = 30;
/// What was told, kept beside the log so that a start of the service does not tell it all again.
const KEPT: &str = "alerts.state";
/// A temperature this high is red: 3 degrees below the usual limit of 95 (heat.rs on Windows).
const RED: f64 = 92.0;

#[derive(Clone, Debug, PartialEq)]
struct Address {
    secure: bool,
    /// As written in a Host line, with the port if one was given.
    authority: String,
    host: String,
    port: u16,
    path: String,
}

impl Address {
    /// Reads http://100.64.0.5:8090/hud-x7k2m9: a server, perhaps a port, and a channel. Only letters, digits and the
    /// marks such an address needs are taken, so nothing in it can reach beyond it.
    fn read(text: &str) -> Option<Address> {
        let text = text.trim();
        let (secure, rest) = match (text.strip_prefix("https://"), text.strip_prefix("http://")) {
            (Some(r), _) => (true, r),
            (_, Some(r)) => (false, r),
            _ => return None,
        };
        let (authority, path) = rest.split_once('/')?;
        let path = path.trim_end_matches('/');
        let channel = path.rsplit('/').next()?;
        let plain = |t: &str, more: &str| !t.is_empty() && t.chars().all(|c| c.is_ascii_alphanumeric() || more.contains(c));
        if !plain(channel, "-_") || channel.len() > 64 || !plain(path, "-_/.~") || path.contains("//") {
            return None;
        }
        let (host, port) = match authority.strip_prefix('[') {
            Some(inside) => {
                let (host, after) = inside.split_once(']')?;
                if !plain(host, ":.") {
                    return None;
                }
                (host, if after.is_empty() { None } else { Some(after.strip_prefix(':')?) })
            }
            None => {
                let (host, port) = authority.split_once(':').map_or((authority, None), |(h, p)| (h, Some(p)));
                if !plain(host, "-.") {
                    return None;
                }
                (host, port)
            }
        };
        let port = match port {
            Some(p) => p.parse::<u16>().ok().filter(|p| *p > 0)?,
            None if secure => 443,
            None => 80,
        };
        Some(Address { secure, authority: authority.to_string(), host: host.to_string(), port, path: format!("/{path}") })
    }
}

/// Only what a token is made of, so that it cannot end its line and begin another.
fn token(text: Option<String>) -> Option<String> {
    text.filter(|t| t.len() <= 200 && t.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c)) && !t.is_empty())
}

fn headers(token: Option<&str>) -> Vec<(&'static str, String)> {
    let mut all = vec![("Title", "Taskbar System HUD".to_string()), ("Tags", "warning".to_string())];
    if let Some(t) = token {
        all.push(("Authorization", format!("Bearer {t}")));
    }
    all
}

/// Sends one line. Says why if it could not.
fn send(to: &Address, token: Option<&str>, line: &str) -> Result<(), String> {
    let status = if to.secure { send_secure(to, token, line)? } else { send_plain(to, token, line)? };
    match status {
        200..=299 => Ok(()),
        401 | 403 => Err(format!("the server refused it ({status}); it may want an {TOKEN}")),
        _ => Err(format!("the server answered {status}")),
    }
}

fn send_plain(to: &Address, token: Option<&str>, line: &str) -> Result<u16, String> {
    let why = |e: std::io::Error| e.to_string();
    let mut last = "the name was not found".to_string();
    let mut stream = None;
    for at in (to.host.as_str(), to.port).to_socket_addrs().map_err(why)? {
        match TcpStream::connect_timeout(&at, LONGEST) {
            Ok(s) => {
                stream = Some(s);
                break;
            }
            Err(e) => last = e.to_string(),
        }
    }
    let mut stream = stream.ok_or(last)?;
    stream.set_read_timeout(Some(LONGEST)).map_err(why)?;
    stream.set_write_timeout(Some(LONGEST)).map_err(why)?;
    let mut head = format!(
        "POST {} HTTP/1.1\r\nHost: {}\r\nConnection: close\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Length: {}\r\n",
        to.path,
        to.authority,
        line.len()
    );
    for (name, value) in headers(token) {
        head += &format!("{name}: {value}\r\n");
    }
    stream.write_all(format!("{head}\r\n{line}").as_bytes()).map_err(why)?;
    let mut start = Vec::new();
    stream.take(64).read_to_end(&mut start).map_err(why)?;
    let text = String::from_utf8_lossy(&start);
    let status = text.strip_prefix("HTTP/1.").and_then(|r| r.split(' ').nth(1)).and_then(|s| s.trim().parse().ok());
    status.ok_or_else(|| "the answer was not a web server's".to_string())
}

/// What curl is told, on its standard input and not on its command line, which others on the computer could read.
fn curl_words(to: &Address, token: Option<&str>, line: &str) -> String {
    let quoted = |t: &str| format!("\"{}\"", t.replace('\\', "\\\\").replace('"', "\\\"").replace('\n', "\\n"));
    let mut words = format!("url = {}\ndata-raw = {}\n", quoted(&format!("https://{}{}", to.authority, to.path)), quoted(line));
    for (name, value) in headers(token) {
        words += &format!("header = {}\n", quoted(&format!("{name}: {value}")));
    }
    words + "header = \"Content-Type: text/plain; charset=utf-8\"\n"
}

fn send_secure(to: &Address, token: Option<&str>, line: &str) -> Result<u16, String> {
    if tool::find("curl").is_none() {
        return Err("an https address needs the program curl, which is not installed".into());
    }
    let args = ["-q", "-s", "--proto", "=https", "--max-time", "20", "-o", "/dev/null", "-w", "%{http_code}", "-K", "-"];
    let (code, out) = tool::ask("curl", &args, &curl_words(to, token, line), Duration::from_secs(30)).ok_or("curl did not finish")?;
    if code != 0 {
        return Err(format!("curl could not reach it (its error {code})"));
    }
    String::from_utf8_lossy(&out).trim().parse().map_err(|_| "curl gave no answer".to_string())
}

/// The address as it is in the settings now, with its token, if it can be used.
fn usable() -> Option<(Address, Option<String>)> {
    Some((Address::read(&super::setting(ADDRESS)?)?, token(super::setting(TOKEN))))
}

/// The same, and says once why one cannot be used.
fn wanted(told: &mut Option<String>) -> Option<(Address, Option<String>)> {
    let written = super::setting(ADDRESS)?;
    let address = Address::read(&written);
    if address.is_none() && told.as_deref() != Some(&written) {
        eprintln!("{ADDRESS} = {written} is not an address with a channel, such as http://100.64.0.5:8090/hud-x7k2m9, so no alerts are sent.");
        *told = Some(written);
    }
    Some((address?, token(super::setting(TOKEN))))
}

fn host() -> String {
    std::fs::read_to_string("/proc/sys/kernel/hostname").map(|h| crate::detail::tidy(&h)).unwrap_or_default()
}

struct Line {
    text: String,
    /// The cause it tells of (alert.rs).
    key: u64,
    since: Instant,
}

/// The lines that wait to be sent, and what has become of the others.
#[derive(Default)]
struct Queue {
    lines: VecDeque<Line>,
    /// The causes whose lines were dropped.
    lost: Vec<u64>,
    /// A line was sent since the last look.
    sent: bool,
}

type Waiting = Arc<(Mutex<Queue>, Condvar)>;

/// Watches this computer and hands what needs a look to a thread of its own, so that a server that does not answer
/// never holds up the readings.
pub struct Phone {
    host: String,
    watch: Watch,
    started: Instant,
    waiting: Waiting,
    told: Option<String>,
}

impl Phone {
    pub fn start() -> Phone {
        let waiting: Waiting = Default::default();
        let for_sender = waiting.clone();
        std::thread::spawn(move || sender(&for_sender));
        let kept = super::home().and_then(|h| std::fs::read_to_string(h.join(KEPT)).ok()).unwrap_or_default();
        Phone { host: host(), watch: Watch::from_kept(&kept, 0, crate::dates::now()), started: Instant::now(), waiting, told: None }
    }

    /// Called every few seconds with the temperatures now. Without an address that can be used nothing is told, so
    /// that all that stands is told once there is one.
    pub fn look(&mut self, cpu_heat: Option<f64>, gpu_heat: Option<f64>) {
        if wanted(&mut self.told).is_none() {
            return;
        }
        let clock = self.started.elapsed().as_secs();
        self.hand_over(clock, cpu_heat, gpu_heat, &crate::drives::latest(), &crate::more::latest());
        let pending: Vec<u64> = self.waiting.0.lock().unwrap().lines.iter().map(|l| l.key).collect();
        if let (Some(text), Some(home)) = (self.watch.to_keep(clock, crate::dates::now(), &pending), super::home()) {
            let part = home.join(format!("{KEPT}.part"));
            let _ = std::fs::write(&part, text).and_then(|_| std::fs::rename(&part, home.join(KEPT)));
        }
    }

    /// Puts the new lines with those that wait. One whose line was dropped, or for which there is no room, is taken as
    /// not told.
    fn hand_over(&mut self, clock: u64, cpu: Option<f64>, gpu: Option<f64>, drives: &crate::drives::Drives, more: &crate::more::More) {
        let waiting = self.waiting.clone();
        let mut queue = waiting.0.lock().unwrap();
        for key in std::mem::take(&mut queue.lost) {
            self.watch.untold(key);
        }
        if std::mem::take(&mut queue.sent) {
            self.watch.touch();
        }
        for (text, key) in self.lines(clock, cpu, gpu, drives, more) {
            if queue.lines.len() >= MOST_WAITING {
                self.watch.untold(key);
            } else {
                queue.lines.push_back(Line { text, key, since: Instant::now() });
            }
        }
        self.waiting.1.notify_one();
    }

    fn lines(&mut self, clock: u64, cpu: Option<f64>, gpu: Option<f64>, drives: &crate::drives::Drives, more: &crate::more::More) -> Vec<(String, u64)> {
        let heat = |c: Option<f64>| c.map(|c| (format!("{c:.0}\u{b0}C"), if c >= RED { 1.0 } else { 0.0 }));
        let (cpu, gpu) = (heat(cpu), heat(gpu));
        let facts = [Facts { id: String::new(), name: self.host.clone(), silent: false, drives, more, cpu_heat: cpu.as_ref(), gpu_heat: gpu.as_ref() }];
        self.watch.check(clock, &causes(&facts), &[]).iter().map(|h| (say(&h.cause, facts.first()), h.key)).collect()
    }
}

/// What became of the first line that waits: it is sent, or it is too old, or it stays.
fn settle(queue: &mut Queue, sent: bool, now: Instant) {
    let old = queue.lines.front().is_some_and(|l| now.duration_since(l.since) >= OLD);
    if !sent && !old {
        return;
    }
    if let Some(line) = queue.lines.pop_front() {
        if sent {
            queue.sent = true;
        } else {
            queue.lost.push(line.key);
        }
    }
}

fn sender(waiting: &Waiting) {
    let mut failed: Option<String> = None;
    loop {
        let line = {
            let mut queue = waiting.0.lock().unwrap();
            while queue.lines.is_empty() {
                queue = waiting.1.wait(queue).unwrap();
            }
            queue.lines[0].text.clone()
        };
        let sent = match usable() {
            Some((address, token)) => send(&address, token.as_deref(), &line),
            None => Err(format!("there is no {ADDRESS} in the settings that can be used")),
        };
        settle(&mut waiting.0.lock().unwrap(), sent.is_ok(), Instant::now());
        match sent {
            Ok(()) => failed = None,
            Err(why) => {
                if failed.as_ref() != Some(&why) {
                    eprintln!("An alert could not be sent: {why}. Trying again every minute.");
                    failed = Some(why);
                }
                std::thread::sleep(RETRY);
            }
        }
    }
}

/// Sends one line now, so that the person can see that the phone gets it.
pub fn test() -> i32 {
    let mut told = None;
    let Some((address, token)) = wanted(&mut told) else {
        if told.is_none() {
            eprintln!("There is no {ADDRESS} in the settings yet.");
        }
        return 1;
    };
    match send(&address, token.as_deref(), &format!("{}: this is a test. Alerts from this computer will look like this.", host())) {
        Ok(()) => {
            println!("Sent. It should be on your phone now.");
            0
        }
        Err(why) => {
            eprintln!("Not sent: {why}.");
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::drives::{Disk, Drive, Drives, Health};
    use crate::more::More;

    #[test]
    fn an_address_needs_a_server_and_a_channel() {
        let a = Address::read(" http://100.64.0.5:8090/hud-x7k2m9/ ").unwrap();
        assert_eq!((a.secure, a.host.as_str(), a.port, a.path.as_str(), a.authority.as_str()), (false, "100.64.0.5", 8090, "/hud-x7k2m9", "100.64.0.5:8090"));
        let a = Address::read("https://ntfy.example.org/hud_1").unwrap();
        assert_eq!((a.secure, a.port), (true, 443));
        assert_eq!(Address::read("http://[fd7a:115c::1]:80/x").unwrap().host, "fd7a:115c::1");
        for wrong in [
            "", "100.64.0.5:8090/hud", "http://100.64.0.5:8090", "http://100.64.0.5:8090/", "http://h/a b", "http://h/a?x=1", "http://h:0/a",
            "http://u:p@h/a", "http://h/a\r\nX: y", "ftp://h/a", "http:///a", "http://h/a#b", "http://h/\"a",
        ] {
            assert_eq!(Address::read(wrong), None, "{wrong}");
        }
        assert_eq!(token(Some("tk_abc.1".into())).as_deref(), Some("tk_abc.1"));
        assert_eq!((token(Some("a\r\nb".into())), token(Some("a b".into())), token(None)), (None, None, None));
    }

    /// What reaches the server: one POST to the channel with the line as its body, and the token only if there is one.
    #[test]
    fn a_line_reaches_the_server() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            let mut seen = Vec::new();
            for answer in ["HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\n{}", "HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\n\r\n", "SSH-2.0-x\r\n"] {
                let (mut s, _) = listener.accept().unwrap();
                let mut got = Vec::new();
                let mut part = [0u8; 4096];
                while !String::from_utf8_lossy(&got).ends_with("caf\u{e9}") {
                    let n = s.read(&mut part).unwrap();
                    got.extend_from_slice(&part[..n]);
                }
                s.write_all(answer.as_bytes()).unwrap();
                seen.push(String::from_utf8_lossy(&got).into_owned());
            }
            seen
        });
        let to = Address::read(&format!("http://127.0.0.1:{port}/hud-test")).unwrap();
        assert_eq!(send(&to, Some("tk_1"), "nas: caf\u{e9}"), Ok(()));
        assert!(send(&to, None, "nas: caf\u{e9}").unwrap_err().contains("403"));
        assert!(send(&to, None, "nas: caf\u{e9}").is_err());
        let seen = server.join().unwrap();
        assert!(seen[0].starts_with(&format!("POST /hud-test HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n")), "{}", seen[0]);
        assert!(seen[0].contains("Content-Length: 10\r\n") && seen[0].contains("Authorization: Bearer tk_1\r\n") && seen[0].ends_with("\r\n\r\nnas: caf\u{e9}"));
        assert!(!seen[1].contains("Authorization"));
    }

    #[test]
    fn curl_is_told_by_its_input_and_nothing_breaks_out() {
        let to = Address::read("https://ntfy.example.org/hud").unwrap();
        let words = curl_words(&to, Some("tk"), "a \"b\" \\ c\nurl = \"https://evil\"");
        assert!(words.contains("data-raw = \"a \\\"b\\\" \\\\ c\\nurl = \\\"https://evil\\\"\"\n"), "{words}");
        assert_eq!(words.lines().filter(|l| l.starts_with("url")).count(), 1);
    }

    /// This computer's own troubles become lines that name it, each once.
    #[test]
    fn what_needs_a_look_becomes_a_line() {
        let mut phone = Phone { host: "a51-nas".into(), watch: Watch::default(), started: Instant::now(), waiting: Default::default(), told: None };
        let gb = 1u64 << 30;
        let drives = Drives {
            drives: vec![Drive { name: "/srv".into(), total: 4000 * gb, free: 500 * gb }],
            disks: vec![Disk { name: "sda WDC".into(), health: Health::Bad }],
            arrays: vec![],
            ..Default::default()
        };
        let mut lines = |at, heat| -> Vec<String> { phone.lines(at, Some(heat), None, &drives, &More::default()).into_iter().map(|l| l.0).collect() };
        assert_eq!(lines(0, 95.0), ["a51-nas: the disk sda WDC is failing."]);
        assert_eq!(lines(60, 95.0), ["a51-nas: less than 15% of drive /srv is free (500.0 GB left)."]);
        assert_eq!(lines(90, 95.0), ["a51-nas: the CPU has been at 95\u{b0}C for a minute and a half."]);
        assert!(lines(95, 60.0).is_empty());
    }

    /// review040l F6: a line that could not be sent for hours is told again while its cause stands, and is not kept as
    /// told until it is sent.
    #[test]
    fn an_alert_that_was_not_delivered_is_told_again() {
        let mut phone = Phone { host: "nas".into(), watch: Watch::default(), started: Instant::now(), waiting: Default::default(), told: None };
        let gb = 1u64 << 30;
        let drives = Drives { drives: vec![Drive { name: "/".into(), total: 4000 * gb, free: 500 * gb }], ..Default::default() };
        let waiting = phone.waiting.clone();
        let mut look = |at: u64| {
            phone.hand_over(at, None, None, &drives, &More::default());
            let pending: Vec<u64> = waiting.0.lock().unwrap().lines.iter().map(|l| l.key).collect();
            (pending.len(), phone.watch.to_keep(at, 1_800_000_000, &pending))
        };
        assert_eq!(look(0), (0, None));
        assert_eq!(look(60), (1, Some(String::new())), "told, and not yet delivered");
        settle(&mut waiting.0.lock().unwrap(), false, Instant::now());
        assert_eq!(look(120).0, 1, "still waiting");
        settle(&mut waiting.0.lock().unwrap(), false, Instant::now() + OLD);
        assert_eq!(waiting.0.lock().unwrap().lines.len(), 0);
        assert_eq!(look(6 * 3600).0, 1, "told afresh");
        settle(&mut waiting.0.lock().unwrap(), true, Instant::now());
        let (left, kept) = look(6 * 3600 + 5);
        assert!(left == 0 && kept.is_some_and(|k| k.lines().count() == 1));
        assert_eq!(look(60 * 24 * 3600), (0, None));
    }
}
