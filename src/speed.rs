use crate::paint::Readings;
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
const DOWNLOAD_BYTES: u64 = 50_000_000;
const LONGEST: Duration = Duration::from_secs(6);
const WINDOW: f64 = 0.4;
const LOOK: Duration = Duration::from_secs(5);
const RETRY: Duration = Duration::from_secs(10 * 60);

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

fn due(measured: i64, now: i64, every: u32, settled: bool, since: Duration) -> bool {
    let turn = |minute: i64| minute.div_euclid(every.max(1) as i64);
    // Windows sets the clock back by a moment now and then. That is not a new turn.
    let nudged = (1..10).contains(&(measured - now));
    (turn(now) != turn(measured) && !nudged) || (!settled && since >= RETRY)
}

/// A check that broke off after some data had arrived is not repeated until its next turn, so that the program
/// never fetches more by itself than one full download each time.
fn settles(top: Option<f64>, spent: u64) -> bool {
    top.is_some() || spent > 0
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

pub fn measure(spent: &mut u64) -> Option<f64> {
    let path = HSTRING::from(format!("/__down?bytes={DOWNLOAD_BYTES}"));
    unsafe {
        let session = Handle::new(WinHttpOpen(
            w!("taskbar-system-hud"),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            PCWSTR::null(),
            PCWSTR::null(),
            0,
        ))?;
        WinHttpSetTimeouts(session.0, 5000, 5000, 5000, 5000).ok()?;
        let connection = Handle::new(WinHttpConnect(session.0, HOST, 443, 0))?;
        let request = Handle::new(WinHttpOpenRequest(
            connection.0,
            w!("GET"),
            &path,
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
        if status != 200 {
            return None;
        }
        let began = Instant::now();
        let mut buffer = vec![0u8; 256 * 1024];
        let mut total = 0u64;
        let mut samples = vec![(0.0, 0u64)];
        while began.elapsed() < LONGEST {
            let mut got = 0u32;
            WinHttpReadData(request.0, buffer.as_mut_ptr() as *mut _, buffer.len() as u32, &mut got).ok()?;
            if got == 0 {
                break;
            }
            total += got as u64;
            *spent = total;
            samples.push((began.elapsed().as_secs_f64(), total));
        }
        best_rate(&samples, WINDOW)
    }
}

pub fn best_rate(samples: &[(f64, u64)], window: f64) -> Option<f64> {
    let rate = |a: (f64, u64), b: (f64, u64)| (b.1 - a.1) as f64 / (b.0 - a.0);
    let mut best: Option<f64> = None;
    let mut from = 0;
    for &now in samples {
        while from + 1 < samples.len() && now.0 - samples[from + 1].0 >= window {
            from += 1;
        }
        if now.0 - samples[from].0 >= window {
            let r = rate(samples[from], now);
            best = Some(best.map_or(r, |b| b.max(r)));
        }
    }
    let (first, last) = (*samples.first()?, *samples.last()?);
    best.or_else(|| (last.0 > first.0 && last.1 > first.1).then(|| rate(first, last)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_slow_start_does_not_drag_the_top_speed_down() {
        let samples = [(0.0, 0), (0.5, 10), (1.0, 110), (1.5, 210), (2.0, 220)];
        assert_eq!(best_rate(&samples, 0.5), Some(200.0));
    }

    #[test]
    fn a_download_shorter_than_the_window_still_counts() {
        assert_eq!(best_rate(&[(0.0, 0), (0.25, 100)], 0.5), Some(400.0));
    }

    #[test]
    fn a_check_is_due_when_its_turn_comes() {
        let minute = Duration::from_secs(60);
        let at = |day: i64, hour: i64, m: i64| day * 1440 + hour * 60 + m;
        assert!(!due(at(16, 11, 0), at(16, 11, 59), 60, true, minute * 59));
        assert!(due(at(16, 11, 59), at(16, 12, 0), 60, true, minute));
        assert!(due(at(16, 23, 10), at(17, 0, 0), 60, true, minute));
        assert!(!due(at(16, 11, 0), at(16, 11, 9), 60, false, minute * 9));
        assert!(due(at(16, 11, 0), at(16, 11, 10), 60, false, minute * 10));
        assert!(!due(at(16, 11, 10), at(16, 11, 14), 5, true, minute * 4));
        assert!(due(at(16, 11, 10), at(16, 11, 15), 5, true, minute * 5));
        assert!(!due(at(16, 1, 0), at(16, 23, 59), 1440, true, minute * 1379));
        assert!(due(at(16, 1, 0), at(17, 0, 0), 1440, true, minute * 1380));
        assert!(!due(at(16, 12, 0), at(16, 11, 59), 60, true, minute));
        assert!(due(at(16, 12, 0), at(16, 11, 0), 60, true, minute));
    }

    #[test]
    fn a_download_that_broke_off_waits_for_its_next_turn() {
        assert!(settles(Some(1.0), 50_000_000));
        assert!(settles(None, 1));
        assert!(!settles(None, 0));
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

    #[test]
    fn nothing_downloaded_gives_no_figure() {
        assert_eq!(best_rate(&[(0.0, 0)], 0.5), None);
    }

    #[test]
    #[ignore = "downloads 50 MB; run with --ignored --nocapture"]
    fn live_speed() {
        println!("top {:?} bytes a second", measure(&mut 0));
    }
}
