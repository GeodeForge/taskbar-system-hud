use crate::paint::Readings;
use crate::rate::{best_rate, due, settles, DOWNLOAD_BYTES, LONGEST, RETRY, WINDOW};
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Networking::NetworkListManager::*;
use windows::Win32::Networking::WinHttp::*;
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_MULTITHREADED};
use windows::Win32::System::SystemInformation::GetLocalTime;

const HOST: PCWSTR = w!("speed.cloudflare.com");
const LOOK: Duration = Duration::from_secs(5);
const LAST_MINUTE: PCWSTR = w!("LastSpeedCheck");
const LAST_SPEED: PCWSTR = w!("LastSpeed");

static ASK: OnceLock<Sender<()>> = OnceLock::new();
static ON: AtomicBool = AtomicBool::new(false);
static RUNNING: AtomicBool = AtomicBool::new(false);
static STARTED: AtomicU32 = AtomicU32::new(0);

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
                let top = measure(&mut spent);
                RUNNING.store(false, Ordering::SeqCst);
                shared.lock().unwrap().net_top = top;
                settled = settles(top, spent);
                if settled {
                    remember(measured, top);
                }
            }
            while asked.try_recv().is_ok() {}
            let ended = Instant::now();
            asked_for = loop {
                if asked.recv_timeout(LOOK).is_ok() {
                    break true;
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

/// An answer that a server has begun to give. The parts are closed in this order.
pub struct Answer {
    request: Handle,
    _connection: Handle,
    _session: Handle,
}

impl Answer {
    /// The next piece, by its length; 0 at the end.
    pub fn read(&self, into: &mut [u8]) -> Option<usize> {
        let mut got = 0u32;
        unsafe { WinHttpReadData(self.request.0, into.as_mut_ptr() as *mut _, into.len() as u32, &mut got) }.ok()?;
        Some(got as usize)
    }
}

/// Asks a server for a page over https. None unless it says that all is well.
pub fn get(host: PCWSTR, path: &HSTRING) -> Option<Answer> {
    unsafe {
        let session = Handle::new(WinHttpOpen(
            w!("taskbar-system-hud"),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            PCWSTR::null(),
            PCWSTR::null(),
            0,
        ))?;
        WinHttpSetTimeouts(session.0, 5000, 5000, 5000, 5000).ok()?;
        let connection = Handle::new(WinHttpConnect(session.0, host, 443, 0))?;
        let request = Handle::new(WinHttpOpenRequest(
            connection.0,
            w!("GET"),
            path,
            PCWSTR::null(),
            PCWSTR::null(),
            std::ptr::null(),
            WINHTTP_FLAG_SECURE,
        ))?;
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
        (status == 200).then_some(Answer { request, _connection: connection, _session: session })
    }
}

pub fn measure(spent: &mut u64) -> Option<f64> {
    let answer = get(HOST, &HSTRING::from(format!("/__down?bytes={DOWNLOAD_BYTES}")))?;
    let began = Instant::now();
    let mut buffer = vec![0u8; 256 * 1024];
    let mut total = 0u64;
    let mut samples = vec![(0.0, 0u64)];
    while began.elapsed() < LONGEST {
        let got = answer.read(&mut buffer)?;
        if got == 0 {
            break;
        }
        total += got as u64;
        *spent = total;
        samples.push((began.elapsed().as_secs_f64(), total));
    }
    best_rate(&samples, WINDOW)
}

#[cfg(test)]
mod tests {
    use super::*;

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

    #[test]
    #[ignore = "downloads 50 MB; run with --ignored --nocapture"]
    fn live_speed() {
        println!("top {:?} bytes a second", measure(&mut 0));
    }
}
