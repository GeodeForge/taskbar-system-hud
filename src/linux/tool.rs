//! Runs another program for a short while and takes what it writes, so that one that hangs does not hold anything up.

use std::io::{Read, Write};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::channel;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// The most that is kept of an answer.
const MOST: u64 = 8 * 1024 * 1024;

/// A program in one of the system's own folders, so that nothing is ever taken from elsewhere.
pub fn find(name: &str) -> Option<String> {
    ["/usr/sbin", "/usr/bin", "/sbin", "/bin"].iter().map(|d| format!("{d}/{name}")).find(|p| Path::new(p).is_file())
}

/// Programs that did not end when they were told to, each with what was asked. One that waits for a device that hangs ends when
/// the device does.
static LEFT: Mutex<Vec<(String, Child)>> = Mutex::new(Vec::new());

/// The program's exit code and output, or None if it is not there, took too long or ended by a signal. While one that was
/// asked the same has not ended, no other is started.
pub fn ask(name: &str, args: &[&str], input: &str, longest: Duration) -> Option<(i32, Vec<u8>)> {
    let asked = format!("{name} {}", args.join(" "));
    {
        let mut left = LEFT.lock().unwrap();
        left.retain_mut(|l| matches!(l.1.try_wait(), Ok(None)));
        if left.iter().any(|l| l.0 == asked) {
            return None;
        }
    }
    let mut child = Command::new(find(name)?)
        .args(args)
        .env("LC_ALL", "C")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    if let Some(mut into) = child.stdin.take() {
        let _ = into.write_all(input.as_bytes());
    }
    let out = child.stdout.take()?;
    let (tell, told) = channel();
    std::thread::spawn(move || {
        let mut all = Vec::new();
        let _ = out.take(MOST).read_to_end(&mut all);
        let _ = tell.send(all);
    });
    let began = Instant::now();
    let Some(code) = ended(&mut child, longest) else {
        let _ = child.kill();
        if ended(&mut child, Duration::from_secs(2)).is_none() {
            LEFT.lock().unwrap().push((asked, child));
        }
        return None;
    };
    // Another program that it started may hold the way of its answer open.
    let all = told.recv_timeout(longest.saturating_sub(began.elapsed()).max(Duration::from_secs(1))).ok()?;
    Some((code?, all))
}

/// The exit code once the program has ended, with none for one that a signal ended. None if it runs on.
fn ended(child: &mut Child, longest: Duration) -> Option<Option<i32>> {
    let began = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Some(status.code()),
            Ok(None) if began.elapsed() < longest => std::thread::sleep(Duration::from_millis(50)),
            _ => return None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_program_is_asked_and_one_that_hangs_is_stopped() {
        assert_eq!(ask("cat", &[], "hello", Duration::from_secs(5)), Some((0, b"hello".to_vec())));
        assert_eq!(ask("no-such-program-here", &[], "", Duration::from_secs(1)), None);
        let began = Instant::now();
        assert_eq!(ask("sleep", &["30"], "", Duration::from_millis(300)), None);
        assert!(began.elapsed() < Duration::from_secs(5));
    }

    /// One that ends and leaves another behind, which holds its answer open.
    #[test]
    fn what_a_program_leaves_behind_holds_nobody_up() {
        let began = Instant::now();
        assert_eq!(ask("sh", &["-c", "sleep 30 & echo done"], "", Duration::from_secs(1)), None);
        assert!(began.elapsed() < Duration::from_secs(10));
    }

    /// One that has not ended is not started a second time.
    #[test]
    fn what_has_not_ended_is_not_asked_again() {
        let still = Command::new("sleep").arg("30").stdout(Stdio::null()).spawn().unwrap();
        LEFT.lock().unwrap().push(("echo stuck".into(), still));
        assert_eq!(ask("echo", &["stuck"], "", Duration::from_secs(5)), None);
        assert!(ask("echo", &["well"], "", Duration::from_secs(5)).is_some());
        for l in LEFT.lock().unwrap().iter_mut().filter(|l| l.0 == "echo stuck") {
            l.1.kill().unwrap();
            l.1.wait().unwrap();
        }
        assert_eq!(ask("echo", &["stuck"], "", Duration::from_secs(5)), Some((0, b"stuck\n".to_vec())));
    }
}
