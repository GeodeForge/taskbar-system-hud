//! Runs another program for a short while and takes what it writes, so that one that hangs does not hold anything up.

use std::io::{Read, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// The most that is kept of an answer.
const MOST: u64 = 8 * 1024 * 1024;

/// A program in one of the system's own folders, so that nothing is ever taken from elsewhere.
pub fn find(name: &str) -> Option<String> {
    ["/usr/sbin", "/usr/bin", "/sbin", "/bin"].iter().map(|d| format!("{d}/{name}")).find(|p| Path::new(p).is_file())
}

/// The program's exit code and output, or None if it is not there, took too long or ended by a signal.
pub fn ask(name: &str, args: &[&str], input: &str, longest: Duration) -> Option<(i32, Vec<u8>)> {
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
    let reader = std::thread::spawn(move || {
        let mut all = Vec::new();
        let _ = out.take(MOST).read_to_end(&mut all);
        all
    });
    let began = Instant::now();
    let code = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status.code(),
            Ok(None) if began.elapsed() < longest => std::thread::sleep(Duration::from_millis(50)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    };
    Some((code?, reader.join().ok()?))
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
}
