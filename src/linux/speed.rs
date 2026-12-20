//! The check of the top download speed on Linux: the same one as on Windows (speed.rs there), 50 MB from Cloudflare's
//! speed test at each turn, off until the person turns it on in the settings. The download goes through curl, which
//! most systems have and which checks the server's certificate.

use super::{read_number, save_number, tool};
use crate::rate::{best_rate, due, settles, DOWNLOAD_BYTES, LONGEST, RETRY, WINDOW};
use std::io::Read;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

const LAST_MINUTE: &str = "LastSpeedCheck";
const LAST_SPEED: &str = "LastSpeed";
const LOOK: Duration = Duration::from_secs(20);

static TOP: Mutex<Option<f64>> = Mutex::new(None);
static RUNNING: AtomicBool = AtomicBool::new(false);
static STARTED: AtomicU32 = AtomicU32::new(0);

/// The top speed in bytes a second, while the check is on.
pub fn top() -> Option<f64> {
    *TOP.lock().unwrap()
}

/// Whether a check is running, and how many have begun: its traffic is the program's own and not the person's.
pub fn state() -> (bool, u32) {
    (RUNNING.load(Ordering::SeqCst), STARTED.load(Ordering::SeqCst))
}

fn local_minute() -> i64 {
    let now = crate::dates::now();
    (now + crate::clock::offset(now)).div_euclid(60)
}

/// The minute of the last check, and its result if it had one.
fn last_check() -> Option<(i64, Option<f64>)> {
    let speed = read_number((), LAST_SPEED).filter(|s| *s > 0).map(|s| s as f64 * 1024.0);
    Some((read_number((), LAST_MINUTE)? as i64, speed))
}

pub fn start() {
    std::thread::spawn(|| {
        let mut last: Option<(i64, bool, Instant)> = None;
        let mut told = false;
        loop {
            let choices = crate::choices::now();
            if !choices.top_speed {
                *TOP.lock().unwrap() = None;
                last = None;
                std::thread::sleep(LOOK);
                continue;
            }
            if last.is_none() {
                // A check from before a restart still counts until its next turn.
                if let Some((minute, top)) = last_check().filter(|l| !due(l.0, local_minute(), choices.every, true, RETRY)) {
                    *TOP.lock().unwrap() = top;
                    last = Some((minute, true, Instant::now()));
                }
            }
            let turn = last.is_none_or(|(minute, settled, ended)| due(minute, local_minute(), choices.every, settled, ended.elapsed()));
            if turn && tool::find("curl").is_none() {
                if !told {
                    eprintln!("The top speed check needs the program curl, which is not installed.");
                    told = true;
                }
            } else if turn && !metered() {
                let minute = local_minute();
                STARTED.fetch_add(1, Ordering::SeqCst);
                RUNNING.store(true, Ordering::SeqCst);
                let mut spent = 0;
                let top = measure(&mut spent);
                RUNNING.store(false, Ordering::SeqCst);
                *TOP.lock().unwrap() = top;
                let settled = settles(top, spent);
                if settled {
                    let _ = save_number(LAST_SPEED, top.map_or(0, |t| (t / 1024.0).max(1.0) as u32));
                    let _ = save_number(LAST_MINUTE, minute as u32);
                }
                last = Some((minute, settled, Instant::now()));
            }
            std::thread::sleep(LOOK);
        }
    });
}

/// Whether the system marks the connection as one whose data costs money. NetworkManager is what keeps that mark; on
/// a computer without it, such as most servers, nothing says so.
fn metered() -> bool {
    let args = ["-t", "-f", "GENERAL.STATE,GENERAL.METERED", "device", "show"];
    tool::ask("nmcli", &args, "", Duration::from_secs(10)).is_some_and(|(code, out)| code == 0 && costs_money(&String::from_utf8_lossy(&out)))
}

/// A connected device (state 100) marked "yes", or "yes (guessed)" as for a phone's hotspot.
fn costs_money(nmcli: &str) -> bool {
    let mut connected = false;
    nmcli.lines().any(|l| match l.split_once(':') {
        Some(("GENERAL.STATE", s)) => {
            connected = s.starts_with("100");
            false
        }
        Some(("GENERAL.METERED", m)) => connected && m.starts_with("yes"),
        _ => false,
    })
}

fn measure(spent: &mut u64) -> Option<f64> {
    let longest = (LONGEST + Duration::from_secs(6)).as_secs().to_string();
    let mut child = Command::new(tool::find("curl")?)
        .args(["-q", "-s", "-f", "--proto", "=https", "--connect-timeout", "5", "--max-time", &longest])
        .arg(format!("https://speed.cloudflare.com/__down?bytes={DOWNLOAD_BYTES}"))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let mut samples: Vec<(f64, u64)> = Vec::new();
    if let Some(mut out) = child.stdout.take() {
        let mut buffer = vec![0u8; 256 * 1024];
        let mut began: Option<Instant> = None;
        while began.is_none_or(|b| b.elapsed() < LONGEST) {
            match out.read(&mut buffer) {
                Ok(n) if n > 0 => {
                    // The clock starts with the first data, so the time to connect does not count.
                    let at = *began.get_or_insert_with(Instant::now);
                    *spent += n as u64;
                    samples.push((at.elapsed().as_secs_f64(), *spent));
                }
                _ => break,
            }
        }
    }
    let _ = child.kill();
    let _ = child.wait();
    best_rate(&samples, WINDOW)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_connection_that_costs_money_is_skipped() {
        assert!(!costs_money(""));
        assert!(!costs_money("GENERAL.STATE:100 (connected)\nGENERAL.METERED:no (guessed)\n"));
        assert!(costs_money("GENERAL.STATE:100 (connected)\nGENERAL.METERED:yes (guessed)\n"));
        assert!(!costs_money("GENERAL.STATE:30 (disconnected)\nGENERAL.METERED:yes\n\nGENERAL.STATE:100 (connected)\nGENERAL.METERED:unknown\n"));
    }

    #[test]
    #[ignore = "downloads 50 MB; run with --ignored --nocapture"]
    fn live_speed() {
        let mut spent = 0;
        println!("top {:?} bytes a second, {spent} bytes", measure(&mut spent));
    }
}
