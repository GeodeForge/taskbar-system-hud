//! Asks another computer for its /now, straight from its address, for both programs: the Windows meters (remote.rs) and
//! the list of the Linux one (linux/fleet.rs). No proxy is asked, no sign-in and no cookie is sent, no redirect is followed,
//! and nothing goes out but the question.

use crate::other::{read, Reading, LONGEST, STALE};
use crate::serve::Timed;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream, ToSocketAddrs};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

/// How long a computer may take to take the call, and for its whole answer, however slowly that trickles in.
const CALL: Duration = Duration::from_secs(2);
const ANSWER: Duration = Duration::from_secs(4);
/// The longest head of an answer.
const LONGEST_HEAD: usize = 16 * 1024;
/// Each computer is asked once a second.
pub const EVERY: Duration = Duration::from_secs(1);
/// A name is looked up again after this long, or, while its computer does not answer, after the second. Many a server
/// keeps no answers of its name server, which would otherwise be asked every second.
const LOOK_UP: Duration = Duration::from_secs(300);
const LOOK_UP_SILENT: Duration = Duration::from_secs(30);
/// One that gives no readings is asked by its other name no more often than this.
const OTHER_NAME: Duration = Duration::from_secs(30);

/// What a computer has to say.
pub enum Got {
    /// No answer, or none that a web server gives.
    Nothing,
    /// An answer without readings, and its status. 200 is another program that answers everything.
    Refused(u16),
    Readings(Reading),
}

/// Where a computer is by its name. The name server is asked on a thread of its own, since it can take many seconds not to
/// answer, and the readings go on meanwhile: until it answers, the address it gave before still holds.
#[derive(Default)]
pub struct Where {
    at: Vec<SocketAddr>,
    looked_up: Option<Instant>,
    coming: Option<Receiver<Vec<SocketAddr>>>,
    /// The place in `at` that is tried first: the address that gave readings last, or the one after the last that did not.
    next: usize,
    /// It gives its readings by the name in the list, and not by its address.
    by_name: bool,
    /// The addresses that gave none by either, and when that was tried.
    neither: Vec<(SocketAddr, Instant)>,
}

fn look_up(host: &str, port: u16) -> Vec<SocketAddr> {
    (host, port).to_socket_addrs().map(Vec::from_iter).unwrap_or_default()
}

impl Where {
    /// The addresses as far as they are known. `quiet` is how long the computer has given no answer.
    pub fn now(&mut self, host: &str, port: u16, quiet: Duration) -> &[SocketAddr] {
        self.after(host, port, if quiet >= STALE { LOOK_UP_SILENT } else { LOOK_UP }, look_up)
    }

    /// Looked up again after `every`.
    fn after(&mut self, host: &str, port: u16, every: Duration, look_up: fn(&str, u16) -> Vec<SocketAddr>) -> &[SocketAddr] {
        if self.coming.is_none() && self.looked_up.is_none_or(|l| l.elapsed() >= every) {
            self.looked_up = Some(Instant::now());
            let (send, coming) = channel();
            let host = host.to_string();
            let beside = move || {
                let _ = send.send(look_up(&host, port));
            };
            self.coming = std::thread::Builder::new().stack_size(512 * 1024).spawn(beside).ok().map(|_| coming);
        }
        // Without any address there is nothing else to do than wait for it.
        let wait = if self.at.is_empty() { EVERY } else { Duration::ZERO };
        match self.coming.as_ref().map(|c| c.recv_timeout(wait)) {
            None | Some(Err(RecvTimeoutError::Timeout)) => {}
            Some(Ok(found)) => {
                self.coming = None;
                if !found.is_empty() {
                    let good = self.at.get(self.next).and_then(|a| found.iter().position(|f| f == a));
                    (self.at, self.next) = (found, good.unwrap_or(0));
                }
            }
            Some(Err(RecvTimeoutError::Disconnected)) => self.coming = None,
        }
        &self.at
    }

    /// Asks the computer for its readings, once. `quiet` is how long it has given none.
    pub fn ask(&mut self, host: &str, port: u16, quiet: Duration) -> Got {
        self.now(host, port, quiet);
        self.ask_there(host, port)
    }

    fn ask_there(&mut self, host: &str, port: u16) -> Got {
        let until = Instant::now() + ANSWER;
        let Some((at, stream)) = self.reach(until, |a, left| TcpStream::connect_timeout(a, left).ok()) else { return Got::Nothing };
        // By the address, or, behind a relay or a forwarded port, where the page is at another address than this, by the name in
        // the list, which that page may know for its own.
        let typed = if host.contains(':') { format!("[{host}]:{port}") } else { format!("{host}:{port}") };
        let mut names = [host_line(&at), typed];
        if self.by_name {
            names.reverse();
        }
        let got = one(&stream, &names[0], until);
        if matches!(got, Got::Readings(_)) {
            return got;
        }
        self.neither.retain(|n| n.1.elapsed() < OTHER_NAME);
        if names[0] != names[1] && !self.neither.iter().any(|n| n.0 == at) {
            let left = until.saturating_duration_since(Instant::now()).min(CALL);
            let again = if left.is_zero() { None } else { TcpStream::connect_timeout(&at, left).ok() };
            if let Some(other @ Got::Readings(_)) = again.map(|s| one(&s, &names[1], until)) {
                self.by_name = !self.by_name;
                return other;
            }
            self.neither.push((at, Instant::now()));
        }
        self.next += 1;
        got
    }

    /// The first address that takes the call, from the one that is next. Each that does not is behind it at the next reading too, so
    /// that every address of a name has its turn, however many of them are dead.
    fn reach<T>(&mut self, until: Instant, call: impl Fn(&SocketAddr, Duration) -> Option<T>) -> Option<(SocketAddr, T)> {
        for _ in 0..self.at.len() {
            let left = until.saturating_duration_since(Instant::now()).min(CALL);
            if left.is_zero() {
                break;
            }
            self.next %= self.at.len();
            let at = self.at[self.next];
            if let Some(taken) = call(&at, left) {
                return Some((at, taken));
            }
            self.next += 1;
        }
        None
    }
}

/// What a computer is asked by: the address that it is reached at, as its own page writes it. The name in the list may be one
/// that only the name server here knows, and a page refuses every name but its own (serve.rs, host_matches).
fn host_line(at: &SocketAddr) -> String {
    SocketAddr::new(at.ip().to_canonical(), at.port()).to_string()
}

/// One answer, and the readings in it.
fn one(stream: &TcpStream, name: &str, until: Instant) -> Got {
    match fetch(stream, name, until) {
        None => Got::Nothing,
        Some((200, body)) => read(&body).map_or(Got::Refused(200), Got::Readings),
        Some((status, _)) => Got::Refused(status),
    }
}

/// One answer to GET /now, straight from the address: no proxy is asked, whatever the environment names, and an answer
/// that points elsewhere has nothing in it. HTTP/1.0 has the whole answer come in one piece, and the end of the connection
/// end it. Gives the status, and what came with it if that is 200 and can be readings.
fn fetch(stream: &TcpStream, name: &str, until: Instant) -> Option<(u16, Vec<u8>)> {
    let mut timed = Timed { stream, until };
    timed.write_all(format!("GET /now HTTP/1.0\r\nHost: {name}\r\nUser-Agent: taskbar-system-hud\r\nConnection: close\r\n\r\n").as_bytes()).ok()?;
    let mut got = Vec::new();
    let mut part = [0u8; 4096];
    let (head, body_at) = loop {
        if let Some(end) = got.windows(4).position(|w| w == b"\r\n\r\n") {
            break (String::from_utf8_lossy(&got[..end]).into_owned(), end + 4);
        }
        let n = timed.read(&mut part).ok()?;
        if n == 0 || got.len() > LONGEST_HEAD {
            return None;
        }
        got.extend_from_slice(&part[..n]);
    };
    let (status, long) = length_in(&head)?;
    if status != 200 {
        return Some((status, Vec::new()));
    }
    // In pieces, or longer than any readings: the page of another program.
    if long.is_some_and(|l| l > LONGEST) {
        return Some((status, Vec::new()));
    }
    let mut body = got.split_off(body_at);
    while long.is_none_or(|l| body.len() < l) {
        let n = timed.read(&mut part).ok()?;
        if n == 0 {
            break;
        }
        body.extend_from_slice(&part[..n]);
        if body.len() > LONGEST {
            return Some((status, Vec::new()));
        }
    }
    // One that broke off is not whole.
    long.is_none_or(|l| body.len() == l).then_some((status, body))
}

/// The status of the answer with this head, and how long the answer is, if it says so: longer than any readings if it comes in
/// pieces. None if it is no web server's.
fn length_in(head: &str) -> Option<(u16, Option<usize>)> {
    let mut lines = head.split("\r\n");
    let mut first = lines.next()?.split(' ');
    if !first.next()?.starts_with("HTTP/1.") {
        return None;
    }
    let status = first.next()?.parse().ok()?;
    if status != 200 {
        return Some((status, None));
    }
    let mut long = None;
    for (name, value) in lines.filter_map(|l| l.split_once(':')) {
        if name.eq_ignore_ascii_case("transfer-encoding") {
            return Some((status, Some(usize::MAX)));
        }
        if name.eq_ignore_ascii_case("content-length") {
            long = Some(value.trim().parse().unwrap_or(usize::MAX));
        }
    }
    Some((status, long))
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use std::net::TcpListener;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};

    /// A stand-in computer: answers each call with `answer`, and counts them.
    pub fn stand_in(answer: impl Fn(usize, &mut TcpStream) + Send + 'static) -> (SocketAddr, Arc<AtomicUsize>, Arc<Mutex<String>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let (at, calls, asked) = (listener.local_addr().unwrap(), Arc::new(AtomicUsize::new(0)), Arc::<Mutex<String>>::default());
        let (count, heard) = (calls.clone(), asked.clone());
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let mut stream = stream.unwrap();
                let mut part = [0u8; 2048];
                let n = stream.read(&mut part).unwrap_or(0);
                *heard.lock().unwrap() = String::from_utf8_lossy(&part[..n]).into_owned();
                answer(count.fetch_add(1, Ordering::SeqCst), &mut stream);
            }
        });
        (at, calls, asked)
    }

    pub fn whole(body: &str) -> String {
        format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}", body.len())
    }

    /// Asks the first address, by itself.
    fn fetch(at: &[SocketAddr]) -> Option<(u16, Vec<u8>)> {
        let at = at.first()?;
        super::fetch(&TcpStream::connect(at).ok()?, &host_line(at), Instant::now() + ANSWER)
    }

    #[test]
    fn one_answer_is_read_whole_and_nothing_else_is() {
        let get = |text: String| {
            let (at, _, asked) = stand_in(move |_, s| {
                let _ = s.write_all(text.as_bytes());
            });
            let got = fetch(&[at]);
            let asked = asked.lock().unwrap().replace(&at.to_string(), "(its address)");
            (got.map(|(status, b)| if status == 200 { String::from_utf8(b).unwrap() } else { format!("refused with {status}") }), asked)
        };
        let (got, asked) = get(whole(r#"{"cpu":3}"#));
        assert_eq!(got.as_deref(), Some(r#"{"cpu":3}"#));
        assert!(asked.starts_with("GET /now HTTP/1.0\r\nHost: (its address)\r\n") && asked.ends_with("\r\n\r\n"), "{asked}");
        assert_eq!(get("HTTP/1.0 200 OK\r\n\r\n{}".into()).0.as_deref(), Some("{}"), "the end of the connection ends it");
        // A redirect and a refusal have no readings, whatever comes with them.
        assert_eq!(get("HTTP/1.1 302 Found\r\nLocation: http://127.0.0.1:1/now\r\nContent-Length: 2\r\n\r\n{}".into()).0.as_deref(), Some("refused with 302"));
        assert_eq!(get("HTTP/1.1 421 Misdirected Request\r\nContent-Length: 2\r\n\r\n{}".into()).0.as_deref(), Some("refused with 421"));
        let long = "x".repeat(LONGEST + 1);
        // An answer in pieces and ones that are too long are another program's, and nothing of them is taken.
        for other in [
            "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n2\r\n{}\r\n0\r\n\r\n".into(),
            format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{long}", long.len()),
            format!("HTTP/1.1 200 OK\r\n\r\n{long}"),
        ] {
            let short: String = other.chars().take(60).collect();
            assert_eq!(get(other).0.as_deref(), Some(""), "{short}");
        }
        for wrong in [
            // One that broke off, a head without an end, and no web server.
            "HTTP/1.1 200 OK\r\nContent-Length: 9\r\n\r\n{}".into(),
            format!("HTTP/1.1 200 OK\r\nX: {long}\r\n\r\n{{}}"),
            "SSH-2.0-x\r\n".into(),
            String::new(),
        ] {
            let short: String = wrong.chars().take(60).collect();
            assert_eq!(get(wrong).0, None, "{short}");
        }
        assert_eq!(fetch(&[]), None);
    }

    /// An answer that trickles in is given up in time, though each part of it comes soon after the one before.
    #[test]
    fn an_answer_that_trickles_is_given_up() {
        let (at, ..) = stand_in(|_, s| {
            let _ = s.write_all(b"HTTP/1.1 200 OK\r\n\r\n");
            while s.write_all(b" ").is_ok() {
                std::thread::sleep(Duration::from_millis(200));
            }
        });
        let began = Instant::now();
        assert_eq!(fetch(&[at]), None);
        let took = began.elapsed();
        assert!(took >= Duration::from_secs(3) && took < Duration::from_secs(6), "{took:?}");
    }

    /// A computer is listed by a name that only the name server here knows, or by an IPv6 address in its long
    /// form. Its real page refuses both, and takes the address that they lead to.
    #[test]
    fn a_name_that_only_the_name_server_knows_is_read() {
        // As both programs answer: for the page's own address or its own name, and for no other.
        let page = |at: &str| {
            let listener = TcpListener::bind(at).ok()?;
            let address = listener.local_addr().unwrap();
            std::thread::spawn(move || {
                for mut stream in listener.incoming().flatten() {
                    let asked = crate::serve::read_request(&stream).unwrap();
                    let own = crate::serve::host_matches(asked.host.as_deref(), Some(address), "desk");
                    let (status, body) = if own { ("200 OK", &br#"{"host":"desk"}"#[..]) } else { ("421 Misdirected Request", &b"no"[..]) };
                    let _ = crate::serve::respond(&mut stream, status, "application/json", body, false, false);
                }
            });
            Some(address)
        };
        let read_from = |at: SocketAddr| fetch(&[at]).filter(|g| g.0 == 200).and_then(|g| read(&g.1)).map(|r| r.host);
        assert_eq!(read_from(page("127.0.0.1:0").unwrap()).as_deref(), Some("desk"));
        // The address in the form of the other kind, as some name servers give it.
        let at = page("127.0.0.1:0").unwrap();
        let mapped: SocketAddr = format!("[::ffff:127.0.0.1]:{}", at.port()).parse().unwrap();
        assert_eq!([host_line(&at), host_line(&mapped)], [at.to_string(), at.to_string()]);
        let long: SocketAddr = "[fd7a:0:0:0:0:0:0:0001]:8770".parse().unwrap();
        assert_eq!(host_line(&long), "[fd7a::1]:8770");
        // One on the cable alone has the number of the cable behind it, which its page does not know.
        assert_eq!(host_line(&std::net::SocketAddrV6::new("fe80::1".parse().unwrap(), 80, 0, 3).into()), "[fe80::1]:80");
        match page("[::1]:0") {
            Some(at) => assert_eq!(read_from(at).as_deref(), Some("desk")),
            None => println!("There is no IPv6 here, so that was not tried."),
        }
    }

    fn at(all: &[SocketAddr]) -> Where {
        Where { at: all.to_vec(), looked_up: Some(Instant::now()), ..Default::default() }
    }

    /// Behind a relay the page is at another address than the one that is reached, and takes the name in the list
    /// alone. Once that is known it is asked by that at once.
    #[test]
    fn behind_a_relay_the_name_in_the_list_is_tried_too() {
        for name in ["nas", "NOBODY"] {
            let heard = Arc::<Mutex<Vec<String>>>::default();
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let relay = listener.local_addr().unwrap();
            let hears = heard.clone();
            std::thread::spawn(move || {
                for mut stream in listener.incoming().flatten() {
                    let host = crate::serve::read_request(&stream).unwrap().host.unwrap();
                    // The page itself is at 100.64.0.5, and the name of its computer is nas.
                    let own = crate::serve::host_matches(Some(&host), Some(SocketAddr::from(([100, 64, 0, 5], relay.port()))), "nas");
                    hears.lock().unwrap().push(host);
                    let (status, body) = if own { ("200 OK", &br#"{"host":"nas"}"#[..]) } else { ("421 Misdirected Request", &b"no"[..]) };
                    let _ = crate::serve::respond(&mut stream, status, "application/json", body, false, false);
                }
            });
            let mut place = at(&[relay]);
            let got: Vec<bool> = (0..3).map(|_| matches!(place.ask_there(name, relay.port()), Got::Readings(_))).collect();
            let (address, typed) = (relay.to_string(), format!("{}:{}", name.to_lowercase(), relay.port()));
            let heard = heard.lock().unwrap().clone();
            if name == "nas" {
                assert_eq!((got, heard), (vec![true; 3], vec![address, typed.clone(), typed.clone(), typed]));
            } else {
                assert_eq!((got, heard), (vec![false; 3], vec![address.clone(), typed, address.clone(), address]), "not twice each second");
            }
        }
    }

    /// A name has addresses that lead nowhere, each of which takes all the time it is given.
    #[test]
    fn a_name_with_dead_addresses_is_read_and_the_good_one_kept() {
        let address = |n: u8| SocketAddr::from(([127, 0, 0, n], 8770));
        let all: Vec<SocketAddr> = (1..=4).map(address).collect();
        let mut place = at(&all);
        let mut ask = |good: u8| {
            let tried = std::cell::RefCell::new(Vec::new());
            let got = place.reach(Instant::now() + ANSWER, |a, left| {
                tried.borrow_mut().push(*a);
                if *a == address(good) {
                    return Some(());
                }
                std::thread::sleep(left);
                None
            });
            (got.map(|g| g.0), tried.into_inner())
        };
        assert_eq!(ask(4), (None, all[..2].to_vec()));
        assert_eq!(ask(4), (Some(all[3]), all[2..].to_vec()));
        assert_eq!(ask(4), (Some(all[3]), vec![all[3]]), "at once from then on");
        assert_eq!(ask(1), (Some(all[0]), vec![all[3], all[0]]), "and round again");
        // After a look-up that gives them in another order the good one is still the first.
        let turned: fn(&str, u16) -> Vec<SocketAddr> = |_, port| [3, 1, 2].map(|n| SocketAddr::from(([127, 0, 0, n], port))).to_vec();
        until("the new order", || place.after("desk", 8770, Duration::ZERO, turned)[0] == address(3));
        assert_eq!(place.at[place.next], address(1));
    }

    /// A page that says 200 to everything has no readings, and one that breaks off says nothing.
    #[test]
    fn a_page_without_readings_is_a_refusal() {
        let ask = |text: String| {
            let (there, ..) = stand_in(move |_, s| {
                let _ = s.write_all(text.as_bytes());
            });
            match at(&[there]).ask_there(&there.ip().to_string(), there.port()) {
                Got::Nothing => 0,
                Got::Refused(status) => status,
                Got::Readings(_) => 1,
            }
        };
        assert_eq!(ask(whole(r#"{"host":"nas","cpu":3}"#)), 1);
        assert_eq!([ask(whole("<html>It works!</html>")), ask("HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n".into()), ask("HTTP/1.1 404 No\r\n\r\n".into())], [200, 200, 404]);
        assert_eq!(ask("HTTP/1.1 200 OK\r\nContent-Length: 99\r\n\r\n{".into()), 0);
    }

    /// While the name server does not answer, the address of before is asked on, and at once.
    #[test]
    fn a_name_server_that_is_away_holds_up_nobody() {
        fn quick(_: &str, port: u16) -> Vec<SocketAddr> {
            vec![SocketAddr::from(([127, 0, 0, 1], port))]
        }
        fn slow(_: &str, port: u16) -> Vec<SocketAddr> {
            std::thread::sleep(Duration::from_millis(1500));
            vec![SocketAddr::from(([127, 0, 0, 2], port))]
        }
        fn away(_: &str, _: u16) -> Vec<SocketAddr> {
            Vec::new()
        }
        let mut place = Where::default();
        assert_eq!(place.after("desk.lan", 8770, LOOK_UP, quick), quick("", 8770), "the first one is waited for");
        assert_eq!(place.after("desk.lan", 8770, LOOK_UP, slow), quick("", 8770), "not looked up again yet");
        assert!(place.coming.is_none());
        let began = Instant::now();
        assert_eq!(place.after("desk.lan", 8770, Duration::ZERO, slow), quick("", 8770));
        assert!(began.elapsed() < Duration::from_millis(700), "{:?}", began.elapsed());
        let new = [SocketAddr::from(([127, 0, 0, 2], 8770))];
        until("the new address", || place.after("desk.lan", 8770, LOOK_UP, away) == new);
        until("no address, so that one stays", || place.after("desk.lan", 8770, Duration::ZERO, away) == new && place.coming.is_none());
    }

    pub fn until(what: &str, mut so: impl FnMut() -> bool) {
        let began = Instant::now();
        while !so() {
            assert!(began.elapsed() < Duration::from_secs(12), "{what}");
            std::thread::sleep(Duration::from_millis(50));
        }
    }
}
