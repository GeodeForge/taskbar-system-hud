use crate::paint::Readings;
use crate::rate::{due, settles, Check, LEAST, LONGEST, MOST_BYTES, PIECE, RETRY};
use std::ffi::c_void;
use std::net::IpAddr;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::NetworkManagement::IpHelper::{GetExtendedTcpTable, GetTcpTable, MIB_TCP6TABLE_OWNER_PID, MIB_TCPTABLE, MIB_TCP_STATE_ESTAB, TCP_TABLE_OWNER_PID_CONNECTIONS};
use windows::Win32::Networking::NetworkListManager::*;
use windows::Win32::Networking::WinHttp::*;
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_MULTITHREADED};
use windows::Win32::System::SystemInformation::GetLocalTime;

const HOST: PCWSTR = w!("speed.cloudflare.com");
const LOOK: Duration = Duration::from_secs(5);
const LAST_MINUTE: PCWSTR = w!("LastSpeedCheck");
const LAST_SPEED: PCWSTR = w!("LastSpeed");
/// What the last check downloaded, in KB.
const LAST_DATA: PCWSTR = w!("LastSpeedData");
/// For how many minutes a speed that a download of the person's own reached still counts.
const LEARNED_FOR: i64 = 24 * 60;

static ASK: OnceLock<Sender<()>> = OnceLock::new();
static ON: AtomicBool = AtomicBool::new(false);
static RUNNING: AtomicBool = AtomicBool::new(false);
static STARTED: AtomicU32 = AtomicU32::new(0);
/// The speed learned from the person's own downloads, the minute, and the connection it was on.
static LEARNED: Mutex<Option<(f64, i64, String)>> = Mutex::new(None);

pub fn state() -> (bool, u32) {
    (RUNNING.load(Ordering::SeqCst), STARTED.load(Ordering::SeqCst))
}

pub fn on() -> bool {
    ON.load(Ordering::SeqCst)
}

pub fn set_on(on: bool) {
    ON.store(on, Ordering::SeqCst);
    if on {
        measure_now();
    }
}

pub fn measure_now() {
    if let Some(ask) = ASK.get() {
        let _ = ask.send(());
    }
}

pub fn start(shared: Arc<Mutex<Readings>>) {
    let (ask, asked) = channel();
    let _ = ASK.set(ask);
    std::thread::spawn(move || {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        let mut asked_for = false;
        // A check from before a restart still counts until its next turn.
        let mut earlier = last_check().filter(|l| on() && !due(l.0, local_minute(), crate::choices::now().every, true, RETRY));
        loop {
            let mut measured = local_minute();
            let mut settled = true;
            if let Some((minute, top)) = earlier.take() {
                measured = minute;
                shared.lock().unwrap().net_top = top;
            } else if on() && crate::net_on() && (asked_for || !metered()) {
                STARTED.fetch_add(1, Ordering::SeqCst);
                RUNNING.store(true, Ordering::SeqCst);
                let mut spent = 0;
                if asked_for {
                    // A check that a person asked for says what the line does now, whatever was learned before.
                    *LEARNED.lock().unwrap() = None;
                }
                let top = measure(&mut spent);
                RUNNING.store(false, Ordering::SeqCst);
                shared.lock().unwrap().net_top = top.map(|top| top.max(learned()));
                settled = settles(top, spent);
                if settled {
                    remember(measured, top);
                    let _ = crate::save_number(LAST_DATA, (spent / 1000).max(1) as u32);
                }
            }
            while asked.try_recv().is_ok() {}
            let ended = Instant::now();
            asked_for = loop {
                if asked.recv_timeout(LOOK).is_ok() {
                    break true;
                }
                if LEARNED.lock().unwrap().is_some() && learned() == 0.0 {
                    // Its day is over, or the connection is another: the last check counts again.
                    *LEARNED.lock().unwrap() = None;
                    shared.lock().unwrap().net_top = last_check().and_then(|l| l.1);
                }
                if due(measured, local_minute(), crate::choices::now().every, settled, ended.elapsed()) {
                    break false;
                }
            };
        }
    });
}

fn metered() -> bool {
    let cost = unsafe {
        CoCreateInstance::<_, INetworkCostManager>(&NetworkListManager, None, CLSCTX_ALL).and_then(|m| {
            let mut cost = 0u32;
            m.GetCost(&mut cost, std::ptr::null()).map(|_| cost)
        })
    };
    cost.is_ok_and(costs_money)
}

fn costs_money(cost: u32) -> bool {
    cost != NLM_CONNECTION_COST_UNKNOWN.0 as u32 && cost & NLM_CONNECTION_COST_UNRESTRICTED.0 as u32 == 0
}

/// The minute of the last check, and its result if it had one.
fn last_check() -> Option<(i64, Option<f64>)> {
    let read = |name| crate::read_number(crate::OWN_KEY, name);
    Some((read(LAST_MINUTE)? as i64, read(LAST_SPEED).filter(|r| *r > 0).map(|r| r as f64 * 1024.0)))
}

fn remember(minute: i64, top: Option<f64>) {
    let _ = crate::save_number(LAST_SPEED, top.map_or(0, |t| (t / 1024.0).max(1.0) as u32));
    let _ = crate::save_number(LAST_MINUTE, minute as u32);
}

/// What the last check downloaded, in bytes.
pub fn last_data() -> Option<u64> {
    crate::read_number(crate::OWN_KEY, LAST_DATA).filter(|k| *k > 0).map(|k| k as u64 * 1000)
}

/// Takes a speed that a download of the person's own reached, for a day and on this connection.
pub fn learn(top: f64) {
    if let Some(on) = crate::aside::connection(true).flatten() {
        *LEARNED.lock().unwrap() = Some((top, local_minute(), on));
    }
}

/// The speed learned within a day on the connection there is now; 0 if there is none. While nothing says which connection that
/// is, it stands.
fn learned() -> f64 {
    let learned = LEARNED.lock().unwrap().clone();
    let holds = |(_, minute, on): &(f64, i64, String)| (0..LEARNED_FOR).contains(&(local_minute() - minute)) && crate::aside::connection(true).is_none_or(|now| now.as_ref() == Some(on));
    learned.filter(holds).map_or(0.0, |l| l.0)
}

/// Whether a connection is open to a device nearby that may bring what the Net meter sees.
pub fn near() -> bool {
    let mut ours: Vec<u16> = crate::remote::saved().iter().filter_map(|w| crate::remote::parse(&w.address)).map(|a| a.1).collect();
    ours.extend(crate::share::parse(&crate::share::saved()).map(|a| a.port()));
    connections().is_none_or(|all| all.into_iter().any(|(remote, ports)| crate::rate::may_bring(remote, ports, &ours)))
}

/// Windows' number for addresses of version 6.
const IPV6: u32 = 23;

/// The other end of every open connection, with both ports, this computer's first.
fn connections() -> Option<Vec<(IpAddr, [u16; 2])>> {
    let port = |p: u32| u16::from_be(p as u16);
    let mut all = Vec::new();
    unsafe {
        let mut size = 0u32;
        let _ = GetTcpTable(None, &mut size, false);
        // Some more room, for connections made between the two calls.
        size += 4096;
        let mut room = vec![0u32; size as usize / 4 + 1];
        let table = room.as_mut_ptr() as *mut MIB_TCPTABLE;
        if GetTcpTable(Some(table), &mut size, false) != 0 {
            return None;
        }
        for row in std::slice::from_raw_parts((*table).table.as_ptr(), (*table).dwNumEntries as usize) {
            // One between two programs on this computer brings nothing in.
            if row.Anonymous.dwState == MIB_TCP_STATE_ESTAB.0 as u32 && row.dwLocalAddr != row.dwRemoteAddr {
                all.push((IpAddr::V4(u32::from_be(row.dwRemoteAddr).into()), [port(row.dwLocalPort), port(row.dwRemotePort)]));
            }
        }
        let mut size = 0u32;
        let _ = GetExtendedTcpTable(None, &mut size, false, IPV6, TCP_TABLE_OWNER_PID_CONNECTIONS, 0);
        size += 4096;
        let mut room = vec![0u32; size as usize / 4 + 1];
        let table = room.as_mut_ptr() as *mut MIB_TCP6TABLE_OWNER_PID;
        if GetExtendedTcpTable(Some(table as *mut _), &mut size, false, IPV6, TCP_TABLE_OWNER_PID_CONNECTIONS, 0) != 0 {
            return None;
        }
        for row in std::slice::from_raw_parts((*table).table.as_ptr(), (*table).dwNumEntries as usize) {
            if row.dwState == MIB_TCP_STATE_ESTAB.0 as u32 && row.ucLocalAddr != row.ucRemoteAddr {
                all.push((crate::rate::seen_from(IpAddr::V6(row.ucLocalAddr.into()), IpAddr::V6(row.ucRemoteAddr.into())), [port(row.dwLocalPort), port(row.dwRemotePort)]));
            }
        }
    }
    Some(all)
}

/// Minutes since 1970 by the clock on the wall, so that an hourly check comes at the top of the hour.
fn local_minute() -> i64 {
    let t = unsafe { GetLocalTime() };
    crate::dates::to_days(t.wYear as i64, t.wMonth as i64, t.wDay as i64) * 1440 + t.wHour as i64 * 60 + t.wMinute as i64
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

/// A connection to a server over https. The parts are closed in this order.
struct Line {
    connection: Handle,
    _session: Handle,
}

/// An answer that a server has begun to give.
pub struct Answer {
    request: Handle,
    _line: Line,
}

/// The next piece of an answer, by its length; 0 at the end.
fn read(request: &Handle, into: &mut [u8]) -> Option<usize> {
    let mut got = 0u32;
    unsafe { WinHttpReadData(request.0, into.as_mut_ptr() as *mut _, into.len() as u32, &mut got) }.ok()?;
    Some(got as usize)
}

impl Answer {
    pub fn read(&self, into: &mut [u8]) -> Option<usize> {
        read(&self.request, into)
    }
}

impl Line {
    fn open(host: impl windows::core::Param<PCWSTR>, port: u16) -> Option<Line> {
        unsafe {
            let session = Handle::new(WinHttpOpen(
                w!("taskbar-system-hud"),
                WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
                PCWSTR::null(),
                PCWSTR::null(),
                0,
            ))?;
            WinHttpSetTimeouts(session.0, 5000, 5000, 5000, 5000).ok()?;
            let connection = Handle::new(WinHttpConnect(session.0, host, port, 0))?;
            Some(Line { connection, _session: session })
        }
    }

    /// Asks for a page. None unless the server says that all is well.
    fn ask(&self, path: &HSTRING) -> Option<Handle> {
        self.send(w!("GET"), path, None, &[]).filter(|(_, status)| *status == 200).map(|(request, _)| request)
    }

    /// Sends a request, and gives it with the number of the server's answer.
    fn send(&self, what: PCWSTR, path: &HSTRING, headers: Option<&[u16]>, body: &[u8]) -> Option<(Handle, u32)> {
        unsafe {
            let request = Handle::new(WinHttpOpenRequest(
                self.connection.0,
                what,
                path,
                PCWSTR::null(),
                PCWSTR::null(),
                std::ptr::null(),
                WINHTTP_FLAG_SECURE,
            ))?;
            // A redirect would take a phone's line, and the token with it, to a server the person did not name.
            let never = WINHTTP_OPTION_REDIRECT_POLICY_NEVER;
            WinHttpSetOption(Some(request.0), WINHTTP_OPTION_REDIRECT_POLICY, Some(&never.to_ne_bytes())).ok()?;
            let bytes = (!body.is_empty()).then_some(body.as_ptr() as *const c_void);
            WinHttpSendRequest(request.0, headers, bytes, body.len() as u32, body.len() as u32, 0).ok()?;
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
            Some((request, status))
        }
    }
}

/// Sends a line of text to a server over https, and gives the number it answers with. Windows checks the certificate.
pub fn post(host: &str, port: u16, path: &str, headers: &[(&str, String)], body: &str) -> Option<u16> {
    let line = Line::open(&HSTRING::from(host), port)?;
    let mut head: String = headers.iter().map(|(name, value)| format!("{name}: {value}\r\n")).collect();
    head += "Content-Type: text/plain; charset=utf-8\r\n";
    let head: Vec<u16> = head.encode_utf16().collect();
    line.send(w!("POST"), &HSTRING::from(path), Some(&head), body.as_bytes()).map(|(_, status)| status as u16)
}

/// Asks a server for one page over https.
pub fn get(host: PCWSTR, path: &HSTRING) -> Option<Answer> {
    let line = Line::open(host, 443)?;
    let request = line.ask(path)?;
    Some(Answer { request, _line: line })
}

/// Downloads until the speed is level (rate::Check), and gives the top speed in bytes a second. `spent` counts the bytes.
/// One that breaks off keeps its figure if it had run for long enough to have one.
pub fn measure(spent: &mut u64) -> Option<f64> {
    let line = Line::open(HOST, 443)?;
    let path = HSTRING::from(format!("/__down?bytes={PIECE}"));
    in_pieces(spent, &|| line.ask(&path), &read, &on)
}

/// `ask` begins a piece, `next` gives how much more of it has come, and `goes_on` says whether the check is still wanted: one that is
/// switched off downloads nothing more.
fn in_pieces<T>(spent: &mut u64, ask: &dyn Fn() -> Option<T>, next: &dyn Fn(&T, &mut [u8]) -> Option<usize>, goes_on: &dyn Fn() -> bool) -> Option<f64> {
    let mut buffer = vec![0u8; 256 * 1024];
    let mut check = Check::new();
    let mut began: Option<Instant> = None;
    let mut whole = true;
    'check: while *spent < MOST_BYTES {
        let Some(request) = goes_on().then(ask).flatten() else {
            whole = false;
            break;
        };
        // The clock starts with the first answer, so the time to connect does not count.
        let began = *began.get_or_insert_with(Instant::now);
        loop {
            match next(&request, &mut buffer).filter(|_| goes_on()) {
                Some(0) => break,
                Some(got) => {
                    *spent += got as u64;
                    if check.add(began.elapsed().as_secs_f64(), *spent) || began.elapsed() >= LONGEST {
                        break 'check;
                    }
                }
                None => {
                    whole = false;
                    break 'check;
                }
            }
        }
    }
    let long = began.is_some_and(|b| b.elapsed().as_secs_f64() >= LEAST);
    check.top().filter(|_| *spent > 0 && (whole || long || *spent >= PIECE))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A check that is switched off while it runs asks for no further piece and takes nothing more of the one in hand.
    #[test]
    fn a_check_that_is_switched_off_downloads_no_more() {
        use std::cell::Cell;
        let run = |off_after: usize| {
            let (asked, came, mut spent) = (Cell::new(0), Cell::new(0), 0);
            let ask = || {
                asked.set(asked.get() + 1);
                Some(Cell::new(0))
            };
            let next = |piece: &Cell<u64>, _: &mut [u8]| {
                came.set(came.get() + 1);
                piece.set(piece.get() + 1);
                Some(if piece.get() > 4 { 0 } else { PIECE as usize / 4 })
            };
            in_pieces(&mut spent, &ask, &next, &|| came.get() < off_after);
            (asked.get(), came.get(), spent)
        };
        assert_eq!(run(0), (0, 0, 0));
        assert_eq!(run(2), (1, 2, PIECE / 4), "in the middle of a piece");
        assert_eq!(run(5), (1, 5, PIECE), "between two");
        assert!(run(usize::MAX).0 > 1);
    }

    #[test]
    fn only_a_limited_connection_is_skipped() {
        assert!(!costs_money(0));
        assert!(!costs_money(1));
        assert!(costs_money(2));
        assert!(costs_money(4 | 0x40000));
    }

    #[test]
    #[ignore = "reads this machine; run with --ignored --nocapture"]
    fn live_cost() {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        println!("metered {}", metered());
    }

    /// The curves of whole downloads of 75 MB, for trying the rule of rate::Check on: one file each, a time and the
    /// bytes so far on every line.
    #[test]
    #[ignore = "downloads 75 MB for each of RUNS; writes to the folder TRACES"]
    fn record_curves() {
        let folder = std::path::PathBuf::from(std::env::var("TRACES").unwrap());
        for run in 0..std::env::var("RUNS").unwrap().parse::<u32>().unwrap() {
            let answer = get(HOST, &HSTRING::from("/__down?bytes=75000000")).unwrap();
            let (began, mut buffer, mut total) = (Instant::now(), vec![0u8; 256 * 1024], 0u64);
            let mut text = String::from("0 0\n");
            while let Some(got) = answer.read(&mut buffer).filter(|g| *g > 0) {
                total += got as u64;
                text += &format!("{:.4} {total}\n", began.elapsed().as_secs_f64());
            }
            println!("run {run}: {total} bytes in {:.2} s", began.elapsed().as_secs_f64());
            std::fs::write(folder.join(format!("curve-{run}.txt")), text).unwrap();
            std::thread::sleep(Duration::from_secs(4));
        }
    }

    #[test]
    #[ignore = "downloads up to 150 MB; run with --ignored --nocapture"]
    fn live_speed() {
        let (mut spent, began) = (0, Instant::now());
        let top = measure(&mut spent);
        println!("top {:.0} Mbit/s, {:.1} MB in {:.2} s", top.unwrap_or(0.0) / 125_000.0, spent as f64 / 1e6, began.elapsed().as_secs_f64());
    }

    #[test]
    #[ignore = "reads this machine; run with --ignored --nocapture"]
    fn live_connections() {
        for (remote, ports) in connections().unwrap().iter().filter(|c| crate::rate::is_near(c.0)) {
            println!("{remote} {ports:?} {}", crate::rate::may_bring(*remote, *ports, &[]));
        }
        println!("near {}", near());
    }
}
