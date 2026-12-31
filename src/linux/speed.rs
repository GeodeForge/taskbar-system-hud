//! The check of the top download speed on Linux: the same one as on Windows (speed.rs there), from
//! Cloudflare's speed test at each turn, until the speed is level (rate.rs), off until the person turns it on in the settings. The download goes through curl, which
//! most systems have and which checks the server's certificate.

use super::{read_number, save_number, tool};
use crate::rate::{due, may_bring, settles, Check, Learner, LEAST, LONGEST, MOST_BYTES, PIECE, RETRY};
use std::io::Read;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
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
/// The speed learned from the computer's own downloads, the minute, and the connection it was on.
static LEARNED: Mutex<Option<(f64, i64, String)>> = Mutex::new(None);
/// For how many minutes it still counts.
const LEARNED_FOR: i64 = 24 * 60;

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
            if LEARNED.lock().unwrap().is_some() && learned() == 0.0 {
                // Its day is over, or the connection is another: the last check counts again.
                *LEARNED.lock().unwrap() = None;
                *TOP.lock().unwrap() = last_check().and_then(|l| l.1);
            }
            let turn = last.is_none_or(|(minute, settled, ended)| due(minute, local_minute(), choices.every, settled, ended.elapsed()));
            if turn && tool::find("curl").is_none() {
                if !told {
                    eprintln!("The top speed cannot be checked, because the program curl is not installed. Please install curl.");
                    told = true;
                }
            } else if turn && !metered() {
                let minute = local_minute();
                STARTED.fetch_add(1, Ordering::SeqCst);
                RUNNING.store(true, Ordering::SeqCst);
                let mut spent = 0;
                let top = measure(&mut spent);
                RUNNING.store(false, Ordering::SeqCst);
                *TOP.lock().unwrap() = top.map(|top| top.max(learned()));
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

/// Takes what came in this second, and raises the top speed when a download of the computer's own was faster.
pub fn look(learner: &mut Learner, down: Option<f64>) {
    let near = || {
        let port = super::setting("WebAddress").and_then(|a| a.rsplit_once(':')?.1.parse().ok());
        connections().into_iter().any(|(remote, ports)| may_bring(remote, ports, port.as_slice()))
    };
    if let Some(faster) = learner.look(top(), down, near) {
        *TOP.lock().unwrap() = Some(faster);
        if let Some(on) = crate::aside::connection(false).flatten() {
            *LEARNED.lock().unwrap() = Some((faster, local_minute(), on));
        }
    }
}

/// The speed learned within a day on the connection there is now; 0 if there is none. While nothing says which connection that
/// is, it stands.
fn learned() -> f64 {
    let learned = LEARNED.lock().unwrap().clone();
    let holds = |(_, minute, on): &(f64, i64, String)| (0..LEARNED_FOR).contains(&(local_minute() - minute)) && crate::aside::connection(false).is_none_or(|now| now.as_ref() == Some(on));
    learned.filter(holds).map_or(0.0, |l| l.0)
}

/// The other end of every open connection, with both ports, this computer's first.
fn connections() -> Vec<(IpAddr, [u16; 2])> {
    ["/proc/net/tcp", "/proc/net/tcp6"].iter().filter_map(|f| std::fs::read_to_string(f).ok()).flat_map(|t| connections_in(&t)).collect()
}

/// The kernel writes each address as numbers of four bytes, each in the processor's own order. 01 is an open connection.
fn connections_in(table: &str) -> Vec<(IpAddr, [u16; 2])> {
    let end = |text: &str| -> Option<(IpAddr, u16)> {
        let (address, port) = text.split_once(':')?;
        let mut bytes = Vec::new();
        for at in (0..address.len()).step_by(8) {
            bytes.extend(u32::from_str_radix(address.get(at..at + 8)?, 16).ok()?.to_ne_bytes());
        }
        let address = match bytes.len() {
            4 => Ipv4Addr::from(<[u8; 4]>::try_from(bytes).ok()?).into(),
            _ => Ipv6Addr::from(<[u8; 16]>::try_from(bytes).ok()?).into(),
        };
        Some((address, u16::from_str_radix(port, 16).ok()?))
    };
    let row = |line: &str| {
        let parts: Vec<&str> = line.split_whitespace().collect();
        let (here, there) = (end(parts.get(1)?)?, end(parts.get(2)?)?);
        // One between two programs on this computer brings nothing in.
        (*parts.get(3)? == "01" && here.0 != there.0).then_some((crate::rate::seen_from(here.0, there.0), [here.1, there.1]))
    };
    table.lines().skip(1).filter_map(row).collect()
}

/// Whether the system marks the connection as one whose data costs money. NetworkManager is what keeps that mark; on
/// a computer without it, such as most servers, nothing says so.
fn metered() -> bool {
    let args = ["-t", "-f", "GENERAL.STATE,GENERAL.METERED", "device", "show"];
    // One that is there and gives no answer in time may have been about to say so: that check is left out, and the next one asks again.
    tool::find("nmcli").is_some() && may_cost(tool::ask("nmcli", &args, "", Duration::from_secs(10)))
}

fn may_cost(answer: Option<(i32, Vec<u8>)>) -> bool {
    answer.is_none_or(|(code, out)| code == 0 && costs_money(&String::from_utf8_lossy(&out)))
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

/// Downloads until the speed is level, and gives the top speed. curl fetches the pieces one after another over the same
/// connection. A download that breaks off keeps its figure if it had run for long enough to have one.
fn measure(spent: &mut u64) -> Option<f64> {
    let longest = (LONGEST + Duration::from_secs(6)).as_secs().to_string();
    let piece = format!("https://speed.cloudflare.com/__down?bytes={PIECE}");
    let mut child = Command::new(tool::find("curl")?)
        .args(["-q", "-s", "-f", "--proto", "=https", "--connect-timeout", "5", "--max-time", &longest])
        .args((0..MOST_BYTES / PIECE).map(|_| piece.as_str()))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let mut check = Check::new();
    let mut began: Option<Instant> = None;
    if let Some(mut out) = child.stdout.take() {
        let mut buffer = vec![0u8; 256 * 1024];
        while let Some(got) = out.read(&mut buffer).ok().filter(|n| *n > 0) {
            // The clock starts with the first data, so the time to connect does not count.
            let at = *began.get_or_insert_with(Instant::now);
            *spent += got as u64;
            if check.add(at.elapsed().as_secs_f64(), *spent) || at.elapsed() >= LONGEST {
                break;
            }
        }
    }
    let _ = child.kill();
    let _ = child.wait();
    let long = began.is_some_and(|b| b.elapsed().as_secs_f64() >= LEAST);
    check.top().filter(|_| long || *spent >= PIECE)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn open_connections_are_read_from_the_kernels_table() {
        let table = "  sl  local_address rem_address   st tx_queue\n   0: 0100007F:0277 00000000:0000 0A 0\n   1: 0501A8C0:D431 1401A8C0:01BD 01 0\n";
        assert_eq!(connections_in(table), [("192.168.1.20".parse().unwrap(), [54321, 445])]);
        let table = "h\n 0: 0000000000000000FFFF00000501A8C0:2242 0000000000000000FFFF00001401A8C0:C350 01 0\n 1: broken\n";
        assert_eq!(connections_in(table), [("::ffff:192.168.1.20".parse().unwrap(), [8770, 50000])]);
    }

    #[test]
    fn only_a_connection_that_costs_money_is_skipped() {
        assert!(!costs_money(""));
        // Without an answer in time it may cost. NetworkManager that does not run (8) keeps no such mark.
        assert!(may_cost(None) && !may_cost(Some((8, Vec::new()))));
        assert!(may_cost(Some((0, b"GENERAL.STATE:100 (connected)\nGENERAL.METERED:yes\n".to_vec()))));
        assert!(!costs_money("GENERAL.STATE:100 (connected)\nGENERAL.METERED:no (guessed)\n"));
        assert!(costs_money("GENERAL.STATE:100 (connected)\nGENERAL.METERED:yes (guessed)\n"));
        assert!(!costs_money("GENERAL.STATE:30 (disconnected)\nGENERAL.METERED:yes\n\nGENERAL.STATE:100 (connected)\nGENERAL.METERED:unknown\n"));
    }

    #[test]
    #[ignore = "downloads up to 150 MB; run with --ignored --nocapture"]
    fn live_speed() {
        let mut spent = 0;
        println!("top {:?} bytes a second, {spent} bytes", measure(&mut spent));
    }
}
