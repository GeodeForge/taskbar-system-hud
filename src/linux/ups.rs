//! An uninterruptible power supply, as the program that already looks after it on this computer tells it: NUT, which most
//! NAS systems use too, or apcupsd. Both answer such questions on this computer without a password. Only asked, never set.
//! Checked on 2026-12-24 against NUT's protocol page (2.8.5; also RFC 9271) and apcupsd 3.14.14 as Debian has it. NUT's
//! page says that a later version may ask for a name and password first; then there is no reading. Tried the same day
//! with the programs themselves, NUT 2.8.4 with its made-up UPS and apcupsd 3.14.14 with a stand-in for one.

use crate::more::Battery;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::time::Duration;

const NUT: u16 = 3493;
const APCUPSD: u16 = 3551;
/// The most that is read of one answer.
const MOST: u64 = 256 * 1024;
const PATIENCE: Duration = Duration::from_secs(1);

pub fn read() -> Option<Battery> {
    nut(NUT).or_else(|| apcupsd(APCUPSD))
}

fn call(port: u16) -> Option<TcpStream> {
    let line = TcpStream::connect_timeout(&SocketAddr::from((Ipv4Addr::LOCALHOST, port)), PATIENCE).ok()?;
    line.set_read_timeout(Some(PATIENCE)).ok()?;
    line.set_write_timeout(Some(PATIENCE)).ok()?;
    Some(line)
}

fn nut(port: u16) -> Option<Battery> {
    let mut ask = call(port)?;
    let mut answers = BufReader::new(ask.try_clone().ok()?.take(MOST));
    let mut list = |what: &str| -> Option<Vec<String>> {
        ask.write_all(format!("LIST {what}\n").as_bytes()).ok()?;
        let mut lines = Vec::new();
        loop {
            let mut line = Vec::new();
            // An answer that breaks off is no answer.
            if answers.read_until(b'\n', &mut line).ok()? == 0 || line.starts_with(b"ERR") {
                return None;
            }
            // A name can hold a letter that is not UTF-8, which must not hide a power cut.
            let line = String::from_utf8_lossy(&line);
            if line.starts_with("END LIST") {
                return Some(lines);
            }
            lines.push(line.trim_end().to_string());
        }
    };
    let names: Vec<String> = list("UPS")?.iter().filter_map(|l| Some(l.strip_prefix("UPS ")?.split(' ').next()?.to_string())).collect();
    let all: Vec<Battery> = names.iter().take(8).filter_map(|name| nut_state(name, &list(&format!("VAR {name}"))?)).collect();
    together(&all)
}

/// One of them by its variables, such as `VAR rack ups.status "OL CHRG"`.
fn nut_state(name: &str, lines: &[String]) -> Option<Battery> {
    let value = |what: &str| lines.iter().find_map(|l| l.strip_prefix(&format!("VAR {name} {what} \""))?.strip_suffix('"'));
    let status = value("ups.status")?;
    let is = |word: &str| status.split_whitespace().any(|w| w == word);
    // Neither, as when its cable is out: what it said last is not known to be so. A UPS that measures its battery (CAL)
    // runs on it by its own choice, with the power there.
    let plugged = if is("CAL") { true } else if is("OB") { false } else { is("OL").then_some(true)? };
    Some(with_percent(value("battery.charge"), plugged))
}

/// Two in one computer count as one: with the least charge that one of them gives, and on the battery if either is.
fn together(all: &[Battery]) -> Option<Battery> {
    let charge = all.iter().map(|b| b.charge).min()?;
    let plugged = all.iter().all(|b| b.plugged);
    Some(Battery { charge, plugged, health: None, ups: true, draining: !plugged })
}

fn apcupsd(port: u16) -> Option<Battery> {
    let mut line = call(port)?;
    // Each part has its length in front, and one of no length ends the answer.
    line.write_all(b"\x00\x06status").ok()?;
    let mut answer = line.take(MOST);
    let mut lines = Vec::new();
    loop {
        let mut long = [0u8; 2];
        answer.read_exact(&mut long).ok()?;
        let mut part = vec![0u8; u16::from_be_bytes(long) as usize];
        if part.is_empty() {
            return apcupsd_state(&lines);
        }
        answer.read_exact(&mut part).ok()?;
        lines.push(String::from_utf8_lossy(&part).trim().to_string());
    }
}

fn apcupsd_state(lines: &[String]) -> Option<Battery> {
    let value = |what: &str| lines.iter().find_map(|l| l.split_once(':').filter(|(name, _)| name.trim() == what).map(|(_, v)| v.trim()));
    let status = value("STATUS")?;
    let is = |word: &str| status.split_whitespace().any(|w| w == word);
    // While it shuts the computer down, which it does only on the battery, it says SHUTTING DOWN and nothing else.
    let plugged = if is("COMMLOST") { return None } else if is("CAL") { true } else if is("ONBATT") || is("SHUTTING") { false } else { is("ONLINE").then_some(true)? };
    Some(with_percent(value("BCHARGE").and_then(|v| v.split_whitespace().next()), plugged))
}

/// Some models do not say how full they are, and their power cut counts all the same.
fn with_percent(charge: Option<&str>, plugged: bool) -> Battery {
    let full = charge.and_then(|c| c.parse().ok()).filter(|c: &f64| c.is_finite() && *c >= 0.0);
    Battery { charge: full.map_or(Battery::UNKNOWN, |c| c.round().min(100.0) as u8), plugged, health: None, ups: true, draining: !plugged }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    fn ups(charge: u8, plugged: bool) -> Option<Battery> {
        Some(Battery { charge, plugged, health: None, ups: true, draining: !plugged })
    }

    /// Answers as NUT's server does, to one caller.
    fn nut_with(units: &'static [(&'static str, &'static str, &'static str)]) -> u16 {
        let door = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = door.local_addr().unwrap().port();
        std::thread::spawn(move || {
            let (mut to, _) = door.accept().unwrap();
            for line in BufReader::new(to.try_clone().unwrap()).lines().map_while(Result::ok) {
                let said = if line == "LIST UPS" {
                    let all: String = units.iter().map(|u| format!("UPS {} \"A UPS in the rack\"\n", u.0)).collect();
                    format!("BEGIN LIST UPS\n{all}END LIST UPS\n")
                } else {
                    let (name, status, charge) = units.iter().find(|u| line == format!("LIST VAR {}", u.0)).unwrap();
                    match *status {
                        "" => "ERR DATA-STALE\n".to_string(),
                        _ if charge.is_empty() => format!("BEGIN LIST VAR {name}\nVAR {name} ups.status \"{status}\"\nEND LIST VAR {name}\n"),
                        _ => format!("BEGIN LIST VAR {name}\nVAR {name} battery.charge \"{charge}\"\nVAR {name} battery.charge.low \"10\"\nVAR {name} ups.status \"{status}\"\nEND LIST VAR {name}\n"),
                    }
                };
                to.write_all(said.as_bytes()).unwrap();
            }
        });
        port
    }

    #[test]
    fn nut_tells_the_charge_and_whether_the_power_is_out() {
        assert_eq!(nut(nut_with(&[("rack", "OL CHRG", "98")])), ups(98, true));
        assert_eq!(nut(nut_with(&[("rack", "OB DISCHRG LB", "9.6")])), ups(10, false));
        assert_eq!(nut(nut_with(&[("a", "OL", "100"), ("lost", "", ""), ("b", "OB", "55")])), ups(55, false), "two, and one whose cable is out");
        assert_eq!(nut(nut_with(&[("rack", "OB CAL DISCHRG", "80")])), ups(80, true), "it measures its battery");
        for none in [nut(nut_with(&[])), nut(nut_with(&[("rack", "", "")])), nut(nut_with(&[("rack", "OFF", "50")]))] {
            assert_eq!(none, None);
        }
        // Without a charge, or with a senseless one, the power cut still counts.
        assert_eq!(nut(nut_with(&[("rack", "OB", "")])), ups(Battery::UNKNOWN, false));
        assert_eq!(nut(nut_with(&[("rack", "OL", "nan")])), ups(Battery::UNKNOWN, true));
        assert_eq!(nut(nut_with(&[("a", "OB", ""), ("b", "OL", "70")])), ups(70, false));
    }

    /// A letter that is not UTF-8, in a UPS's description or in what its maker wrote, takes nothing else away.
    #[test]
    fn one_odd_letter_hides_no_power_cut() {
        let door = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = door.local_addr().unwrap().port();
        std::thread::spawn(move || {
            let (mut to, _) = door.accept().unwrap();
            for line in BufReader::new(to.try_clone().unwrap()).lines().map_while(Result::ok) {
                let said: &[u8] = if line == "LIST UPS" {
                    b"BEGIN LIST UPS\nUPS rack \"B\xfcro\"\nEND LIST UPS\n"
                } else {
                    b"BEGIN LIST VAR rack\nVAR rack battery.charge \"55\"\nVAR rack ups.mfr \"\xff\xfe\"\nVAR rack ups.status \"OB\"\nEND LIST VAR rack\n"
                };
                to.write_all(said).unwrap();
            }
        });
        assert_eq!(nut(port), ups(55, false));
    }

    #[test]
    fn apcupsd_tells_the_same() {
        let with = |status: &str| -> Option<Battery> {
            let door = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
            let port = door.local_addr().unwrap().port();
            let lines = [format!("STATUS   : {status} \n"), "BCHARGE  : 87.0 Percent\n".into(), "END APC  : now\n".into()];
            std::thread::spawn(move || {
                let (mut to, _) = door.accept().unwrap();
                let mut asked = [0u8; 8];
                to.read_exact(&mut asked).unwrap();
                assert_eq!(&asked, b"\x00\x06status");
                for l in lines {
                    to.write_all(&(l.len() as u16).to_be_bytes()).unwrap();
                    to.write_all(l.as_bytes()).unwrap();
                }
                to.write_all(&[0, 0]).unwrap();
            });
            apcupsd(port)
        };
        assert_eq!(with("ONLINE"), ups(87, true));
        assert_eq!(with("ONBATT LOWBATT"), ups(87, false));
        assert_eq!(with("CAL ONBATT"), ups(87, true));
        assert_eq!(with("SHUTTING DOWN"), ups(87, false), "nearly empty, and the computer is being shut down");
        assert_eq!([with("COMMLOST"), with("OVERLOAD")], [None; 2]);
    }

    #[test]
    fn nobody_there_is_none() {
        let door = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = door.local_addr().unwrap().port();
        // Taken, and never answered: given up after a second.
        let start = std::time::Instant::now();
        assert_eq!(nut(port), None);
        assert!(start.elapsed() < Duration::from_secs(4));
        drop(door);
        assert_eq!((nut(port), apcupsd(port)), (None, None));
    }
}
