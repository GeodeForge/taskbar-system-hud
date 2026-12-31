//! The Linux side of watched.rs: which systemd units and programs run, which way leads out of this computer, and whether
//! an address answers a ping. None of it needs any rights. The state of a firewall or of an encrypted disk does, so
//! those are not read here.

use super::tool;
use crate::watched::{Got, Protection, Route, Watched, PATIENCE};
use std::collections::HashSet;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, SocketAddrV6};
use std::path::Path;
use std::sync::Mutex;
use std::time::{Duration, Instant};

pub fn ready() {}

pub fn read_protection() -> Option<Protection> {
    None
}

/// The programs that run, by what the system says of them.
#[derive(Default)]
struct Programs {
    /// Their files' names, and the short ones that the kernel keeps.
    names: HashSet<String>,
    /// The short names that may be the beginning of a longer one that nothing else tells.
    cut: HashSet<Vec<u8>>,
    /// The programs of other accounts cannot be seen here, so that one that is not found may run all the same.
    hidden: bool,
}

/// As much of a name as the kernel keeps, in bytes: the last letter can be cut in two.
const KEPT: usize = 15;

impl Programs {
    /// The short name alone would also be that of another program that begins alike. So it counts for a longer one only
    /// where the program's own line does not say which it is.
    fn runs(&self, name: &str) -> bool {
        self.names.contains(name) || name.len() > KEPT && self.cut.contains(&name.as_bytes()[..KEPT])
    }
}

/// Looks through /proc. The first program there is the system's own, of another account: where nothing can be read of it, as
/// with the option hidepid, the others are hidden too.
fn programs(proc: &Path) -> Programs {
    let mut found = Programs { hidden: std::fs::read(proc.join("1/comm")).is_err(), ..Default::default() };
    let Ok(all) = std::fs::read_dir(proc) else { return found };
    for entry in all.flatten().filter(|e| e.file_name().to_string_lossy().bytes().all(|b| b.is_ascii_digit())) {
        let read = |file: &str| std::fs::read(entry.path().join(file)).unwrap_or_default();
        let (short, line) = (read("comm"), read("cmdline"));
        if line.is_empty() && has_ended(&read("stat")) {
            continue;
        }
        let words = named_in(&line);
        let short = short.strip_suffix(b"\n").unwrap_or(&short);
        // A program can also write its own line, as "name: what it does now".
        let longer: Vec<&String> = words.iter().filter(|w| w.as_bytes().starts_with(short)).collect();
        if short.len() == KEPT && !longer.is_empty() {
            found.names.extend(longer.iter().filter_map(|w| Some(w.split([':', ' ']).next()?.to_string())));
        } else if !short.is_empty() {
            found.names.insert(String::from_utf8_lossy(short).into_owned());
            if short.len() == KEPT {
                found.cut.insert(short.to_vec());
            }
        }
        found.names.extend(words);
    }
    found
}

/// Whether a program has ended and only its place in the list is left, until the one that started it takes note. The state is
/// the first word after the name, which stands in brackets and can hold brackets itself. One whose first thread alone has
/// ended goes on: the number of its threads is the 18th word.
fn has_ended(stat: &[u8]) -> bool {
    let text = String::from_utf8_lossy(stat);
    let words: Vec<&str> = text.rsplit_once(')').map_or("", |s| s.1).split_whitespace().collect();
    matches!(words.first(), Some(&("Z" | "X"))) && words.get(17).and_then(|n| n.parse::<i64>().ok()).is_none_or(|n| n <= 1)
}

/// The programs that run a script or a class named on their own line. "nice", "env" and "nohup" are not among them: each
/// becomes the program that it starts, whose own line is the one that stays.
const RUNNERS: [&str; 34] = [
    "ash", "bash", "bun", "csh", "dash", "deno", "dotnet", "expect", "fish", "guile", "java", "jruby", "julia", "ksh", "lua", "luajit", "mksh", "mono", "node", "nodejs",
    "perl", "php", "php-cgi", "pwsh", "pypy", "python", "Rscript", "ruby", "sh", "tclsh", "tcsh", "ts-node", "wish", "zsh",
];

/// Whether a program is one of those, by its file's name, which can end in a version ("python3.12") and begins with "-"
/// for the shell that somebody signs in to.
fn runs_scripts(file: &str) -> bool {
    RUNNERS.contains(&file.trim_start_matches('-').trim_end_matches(|c: char| c.is_ascii_digit() || c == '.'))
}

/// The program in a command line, and the script that it reads. For a program that runs scripts that can be any word after
/// it but an option: one option or several can come first, each with a word of its own, as in "java -cp lib.jar
/// --add-modules java.se Server". A script that is missed would be told as stopped for good, which is worse than a file
/// that counts while it is only worked on. For any other program it is the first word after it, or either
/// of the first two past an option, or a script that has ended would count for as long as its name stands on the line of a
/// tmux or an rclone.
fn named_in(line: &[u8]) -> Vec<String> {
    let file = |word: &[u8]| String::from_utf8_lossy(word).rsplit('/').next().unwrap_or_default().to_string();
    let mut words = line.split(|b| *b == 0).filter(|w| !w.is_empty()).peekable();
    let own = words.next().map(file);
    let most = match words.peek() {
        _ if own.as_deref().is_some_and(runs_scripts) => usize::MAX,
        Some(next) if next.starts_with(b"-") => 2,
        _ => 1,
    };
    let after = words.filter(|w| !w.starts_with(b"-")).take(most).map(file);
    own.into_iter().chain(after).filter(|w| !w.is_empty()).collect()
}

const UNITS: [&str; 6] = [".service", ".timer", ".socket", ".mount", ".target", ".path"];

fn is_unit(name: &str) -> bool {
    UNITS.iter().any(|u| name.ends_with(u))
}

/// The unit that a name can stand for: itself, or the service of that name. None where systemd allows no such name, which
/// can still be a program's. One that it does not allow would leave the others without an answer too.
fn unit_of(name: &str) -> Option<String> {
    let unit = if is_unit(name) { name.to_string() } else { format!("{name}.service") };
    let own = unit.rsplit_once('.')?.0;
    let plain = |c: char| c.is_ascii_alphanumeric() || ":-_.\\@".contains(c);
    (unit.len() < 256 && !own.is_empty() && own.chars().all(plain) && !own.starts_with('@') && !own.ends_with('@')).then_some(unit)
}

/// What systemd says of each unit, in the order asked: whether it runs, or None where there is no such unit. `now` is the
/// kernel's own clock, in millionths of a second. A service that falls over and is started again and again is up for a
/// moment each time, so one that systemd has started again runs only once it has stayed up for a while.
/// The while is shorter than the wait for a notice, so a service that fell over once and came back is not told.
fn units_in(out: &str, now: u64) -> Vec<Option<bool>> {
    const STAYS: u64 = 45_000_000;
    const { assert!(STAYS / 1_000_000 < crate::alert::STOPPED_FOR) };
    out.trim()
        .split("\n\n")
        .map(|one| {
            let value = |name: &str| one.lines().find_map(|l| l.strip_prefix(name)?.strip_prefix('=')).unwrap_or("");
            let there = !matches!(value("LoadState"), "not-found" | "");
            let again = value("NRestarts").parse().unwrap_or(0) > 0;
            let up_for = value("ActiveEnterTimestampMonotonic").parse().map_or(u64::MAX, |at| now.saturating_sub(at));
            let runs = match value("ActiveState") {
                "active" | "reloading" | "refreshing" => !again || up_for >= STAYS,
                "activating" => !again && !value("SubState").starts_with("auto-restart"),
                _ => false,
            };
            there.then_some(runs)
        })
        .collect()
}

/// The kernel's clock that systemd gives its times by, in millionths of a second.
fn clock() -> u64 {
    let mut now = libc::timespec { tv_sec: 0, tv_nsec: 0 };
    unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut now) };
    now.tv_sec as u64 * 1_000_000 + now.tv_nsec as u64 / 1000
}

fn ask_units(units: &[String]) -> Option<Vec<Option<bool>>> {
    if units.is_empty() {
        return Some(Vec::new());
    }
    let mut words = vec!["show", "--property=LoadState,ActiveState,SubState,NRestarts,ActiveEnterTimestampMonotonic", "--"];
    words.extend(units.iter().map(String::as_str));
    let (code, out) = tool::ask("systemctl", &words, "", Duration::from_secs(10))?;
    let found = units_in(&String::from_utf8_lossy(&out), clock());
    (code == 0 && found.len() == units.len()).then_some(found)
}

/// What systemd says of the unit that a name can stand for.
#[derive(Clone, Copy, PartialEq)]
enum Unit {
    Runs(bool),
    /// There is no such unit.
    None,
    /// systemd did not answer, or is not there.
    Silent,
}

/// Whether what a name stands for runs. Where systemd does not answer, a name without a program may be a service whose
/// program is called something else, as sshd is for ssh, so it is not known: only a program that was
/// `seen` to run has stopped. The same holds where the programs of other accounts are `hidden`.
fn state(name: &str, unit: Unit, program: bool, hidden: bool, seen: &mut HashSet<String>) -> Option<bool> {
    match unit {
        Unit::Runs(runs) => return Some(runs),
        // Named as a unit, it is one.
        Unit::None if is_unit(name) => return Some(false),
        Unit::Silent if is_unit(name) => return None,
        _ if !program && (hidden || unit == Unit::Silent) => return seen.contains(name).then_some(false),
        _ => {}
    }
    if program {
        seen.insert(name.to_string());
    }
    Some(program)
}

pub fn running(names: &[String]) -> Vec<Watched> {
    static SEEN: Mutex<Option<HashSet<String>>> = Mutex::new(None);
    if names.is_empty() {
        return Vec::new();
    }
    let programs = programs(Path::new("/proc"));
    let units: Vec<Option<String>> = names.iter().map(|n| unit_of(n)).collect();
    let mut answers = ask_units(&units.iter().flatten().cloned().collect::<Vec<_>>()).map(Vec::into_iter);
    let mut seen = SEEN.lock().unwrap();
    let seen = seen.get_or_insert_default();
    let one = |(name, unit): (&String, &Option<String>)| {
        let unit = match (unit, answers.as_mut()) {
            (None, _) => Unit::None,
            (Some(_), None) => Unit::Silent,
            (Some(_), Some(all)) => all.next().flatten().map_or(Unit::None, Unit::Runs),
        };
        Watched { name: name.clone(), running: state(name, unit, programs.runs(name), programs.hidden, seen) }
    };
    names.iter().zip(&units).map(one).collect()
}

/// The routes that lead everywhere in /proc/net/route, as (interface, router, cost).
fn ways_v4(text: &str) -> Vec<(String, Option<IpAddr>, u32)> {
    text.lines()
        .skip(1)
        .filter_map(|l| {
            let f: Vec<&str> = l.split_whitespace().collect();
            let number = |i: usize| u32::from_str_radix(f.get(i)?, 16).ok();
            const UP: u32 = 1;
            const REJECT: u32 = 0x200;
            if number(1)? != 0 || number(7)? != 0 || number(3)? & (UP | REJECT) != UP {
                return None;
            }
            // As it lies in memory.
            let router = Ipv4Addr::from(number(2)?.to_ne_bytes());
            Some((f[0].to_string(), (!router.is_unspecified()).then_some(router.into()), f.get(6)?.parse().ok()?))
        })
        .collect()
}

/// The same from /proc/net/ipv6_route.
fn ways_v6(text: &str) -> Vec<(String, Option<IpAddr>, u32)> {
    text.lines()
        .filter_map(|l| {
            let f: Vec<&str> = l.split_whitespace().collect();
            let number = |i: usize| u32::from_str_radix(f.get(i)?, 16).ok();
            const REJECT: u32 = 0x200;
            if *f.get(1)? != "00" || !f[0].bytes().all(|b| b == b'0') || number(8)? & REJECT != 0 || *f.get(9)? == "lo" {
                return None;
            }
            let router = Ipv6Addr::from(u128::from_str_radix(f[4], 16).ok()?);
            Some((f[9].to_string(), (!router.is_unspecified()).then_some(router.into()), number(5)?))
        })
        .collect()
}

/// The links that lead everywhere.
pub fn ways_out() -> Vec<String> {
    let read = |path: &str| std::fs::read_to_string(path).unwrap_or_default();
    ways_v4(&read("/proc/net/route")).into_iter().chain(ways_v6(&read("/proc/net/ipv6_route"))).map(|w| w.0).collect()
}

pub fn route() -> Route {
    let real: Vec<String> = crate::detail::links().into_iter().map(|l| l.name).collect();
    let read = |path: &str| std::fs::read_to_string(path).unwrap_or_default();
    let mut ways: Vec<((bool, bool, u32), String, Option<IpAddr>)> = Vec::new();
    for (six, all) in [(false, ways_v4(&read("/proc/net/route"))), (true, ways_v6(&read("/proc/net/ipv6_route")))] {
        ways.extend(all.into_iter().map(|(over, router, cost)| ((router.is_none() || !real.contains(&over), six, cost), over, router)));
    }
    ways.sort_by_key(|w| w.0);
    let card = ways.first().and_then(|(_, over, router)| card_in(&read("/proc/net/arp"), over, (*router)?));
    let router = ways.first().and_then(|(_, over, router)| {
        Some(match (*router)? {
            IpAddr::V4(ip) => SocketAddr::new(ip.into(), 0),
            // An address of the link alone says nothing without the link it is on.
            IpAddr::V6(ip) => SocketAddrV6::new(ip, 0, 0, unsafe { libc::if_nametoindex(std::ffi::CString::new(over.as_str()).ok()?.as_ptr()) }).into(),
        })
    });
    Route { up: !real.is_empty() || !ways.is_empty(), out: !ways.is_empty(), router, card, tunnels: tunnels(Path::new("/sys/class/net")) }
}

/// A router's hardware address in /proc/net/arp, if it has answered with one. Nothing is sent for it.
fn card_in(arp: &str, over: &str, router: IpAddr) -> Option<[u8; 6]> {
    let row = arp.lines().skip(1).map(|l| l.split_whitespace().collect::<Vec<_>>()).find(|f| f.len() == 6 && f[5] == over && f[0].parse() == Ok(router))?;
    let parts: Vec<u8> = row[3].split(':').map(|p| u8::from_str_radix(p, 16).ok()).collect::<Option<_>>()?;
    <[u8; 6]>::try_from(parts).ok().filter(|c| *c != [0; 6])
}

/// The connections made by a VPN and the like, by their numbers. A container's come and go all the time and hide nothing,
/// so they are not among them.
fn tunnels(root: &Path) -> Vec<u64> {
    /// What the kernel calls a WireGuard or tun connection, and one of ppp.
    const KINDS: [u32; 2] = [65534, 512];
    let Ok(all) = std::fs::read_dir(root) else { return Vec::new() };
    let number = |path: &Path, name: &str| {
        let text = std::fs::read_to_string(path.join(name)).ok()?;
        let text = text.trim();
        text.strip_prefix("0x").map_or_else(|| text.parse().ok(), |hex| u32::from_str_radix(hex, 16).ok())
    };
    all.flatten()
        .map(|e| e.path())
        .filter(|p| number(p, "type").is_some_and(|t| KINDS.contains(&t)) || p.join("tun_flags").exists())
        .filter(|p| number(p, "flags").is_some_and(|f| f & libc::IFF_UP as u32 != 0))
        .filter_map(|p| number(&p, "ifindex").map(u64::from))
        .collect()
}

/// One ping through the kernel's own socket for them, which needs no rights where the system lets every account use it,
/// as systemd sets it up. Elsewhere it cannot be asked, and that is not taken for silence.
pub fn ping(to: SocketAddr) -> Got {
    use std::io::{Read, Write};
    use std::os::fd::FromRawFd;
    let (family, protocol, question, reply) = match to {
        SocketAddr::V4(_) => (libc::AF_INET, libc::IPPROTO_ICMP, 8u8, 0u8),
        SocketAddr::V6(_) => (libc::AF_INET6, libc::IPPROTO_ICMPV6, 128, 129),
    };
    let mut line = unsafe {
        let line = libc::socket(family, libc::SOCK_DGRAM | libc::SOCK_CLOEXEC, protocol);
        if line < 0 {
            return Got::Cannot;
        }
        std::fs::File::from_raw_fd(line)
    };
    let joined = unsafe {
        use std::os::fd::AsRawFd;
        let line = line.as_raw_fd();
        let wait = libc::timeval { tv_sec: PATIENCE.as_secs() as _, tv_usec: 0 };
        libc::setsockopt(line, libc::SOL_SOCKET, libc::SO_RCVTIMEO, &wait as *const _ as *const _, size_of_val(&wait) as u32);
        match to {
            SocketAddr::V4(to) => {
                let mut at: libc::sockaddr_in = std::mem::zeroed();
                at.sin_family = libc::AF_INET as _;
                at.sin_addr.s_addr = u32::from_ne_bytes(to.ip().octets());
                libc::connect(line, &at as *const _ as *const _, size_of_val(&at) as u32)
            }
            SocketAddr::V6(to) => {
                let mut at: libc::sockaddr_in6 = std::mem::zeroed();
                at.sin6_family = libc::AF_INET6 as _;
                at.sin6_addr.s6_addr = to.ip().octets();
                at.sin6_scope_id = to.scope_id();
                libc::connect(line, &at as *const _ as *const _, size_of_val(&at) as u32)
            }
        }
    };
    if joined != 0 {
        return Got::Lost;
    }
    // The kernel fills in the checksum and the number that brings the answer back to this socket.
    let mut sent = [b'.'; 40];
    sent[..8].copy_from_slice(&[question, 0, 0, 0, 0, 0, 0, 1]);
    let began = Instant::now();
    if line.write_all(&sent).is_err() {
        return Got::Lost;
    }
    let mut got = [0u8; 256];
    while began.elapsed() < PATIENCE {
        match line.read(&mut got) {
            Ok(n) if n >= 8 && got[0] == reply => return Got::Answer(began.elapsed().as_millis() as u32),
            Ok(_) => {}
            Err(_) => return Got::Lost,
        }
    }
    Got::Lost
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn units_are_read_as_systemd_writes_them() {
        let out = "LoadState=loaded\nActiveState=active\nSubState=running\n\nLoadState=not-found\nActiveState=inactive\nSubState=dead\n\n\
            LoadState=loaded\nActiveState=failed\nSubState=failed\n\nLoadState=loaded\nActiveState=activating\nSubState=auto-restart\n\n\
            LoadState=loaded\nActiveState=activating\nSubState=start\n";
        assert_eq!(units_in(out, 0), [Some(true), None, Some(false), Some(false), Some(true)]);
        assert!(is_unit("nginx.service") && is_unit("backup.timer") && !is_unit("backup.sh") && !is_unit("nginx"));
    }

    /// Up for some seconds, down for some, and so on. A look while it is up does not find it running.
    #[test]
    fn a_service_that_keeps_falling_over_does_not_run() {
        let second = 1_000_000;
        // A service as systemd shows it, entered into its state at a second, looked at a number of seconds later.
        let runs = |state: &str, sub: &str, restarts: u32, up_for: u64| {
            let at = 5000 * second;
            let out = format!("LoadState=loaded\nActiveState={state}\nSubState={sub}\nNRestarts={restarts}\nActiveEnterTimestampMonotonic={at}\n");
            units_in(&out, at + up_for * second)[0]
        };
        for (state, sub, up_for) in [("active", "running", 0), ("active", "running", 20), ("reloading", "reload", 44), ("activating", "auto-restart", 60), ("activating", "auto-restart-queued", 0), ("activating", "start-pre", 0)] {
            assert_eq!(runs(state, sub, 7, up_for), Some(false), "{state} {sub} for {up_for} s");
        }
        assert_eq!(runs("active", "running", 7, 45), Some(true), "it stays up now");
        assert_eq!([runs("active", "running", 0, 0), runs("activating", "start", 0, 0)], [Some(true); 2], "started by hand");
        // systemd before 235 says nothing of it.
        assert_eq!(units_in("LoadState=loaded\nActiveState=active\nSubState=running\n", second), [Some(true)]);
    }

    /// Names go to systemd as they are, and one that it does not allow is not asked, since it would take
    /// the others' answers with it.
    #[test]
    fn a_name_is_the_unit_it_stands_for() {
        let unit = |name: &str| unit_of(name).unwrap_or_default();
        for (name, whole) in [("nginx", "nginx.service"), ("backup.timer", "backup.timer"), ("backup.py", "backup.py.service"), ("getty@tty1", "getty@tty1.service"), ("-.mount", "-.mount"), ("dev-disk-by\\x2duuid.mount", "dev-disk-by\\x2duuid.mount")] {
            assert_eq!(unit(name), whole);
        }
        for name in ["Web Server", "a*", "foo[1]", "getty@", "getty@.service", ".service", "it's", "MSSQL$ONE", "\u{fc}ber", &"n".repeat(250)] {
            assert_eq!(unit(name), "", "{name}");
        }
    }

    /// ssh runs a program called sshd.
    #[test]
    fn without_an_answer_from_systemd_a_name_is_not_said_to_be_stopped() {
        let mut seen = HashSet::new();
        let mut of = |name: &str, unit, program| state(name, unit, program, false, &mut seen);
        assert_eq!([of("ssh", Unit::Runs(true), false), of("ssh", Unit::Silent, false), of("ssh", Unit::Runs(false), false)], [Some(true), None, Some(false)]);
        assert_eq!([of("ssh.service", Unit::Silent, false), of("ssh.service", Unit::None, false)], [None, Some(false)]);
        // A program is known by itself, and has stopped once it was seen to run.
        assert_eq!([of("backup.py", Unit::None, false), of("backup.py", Unit::Silent, false)], [Some(false), None]);
        assert_eq!([of("backup.py", Unit::Silent, true), of("backup.py", Unit::Silent, false)], [Some(true), Some(false)]);
        assert_eq!([of("sync.sh", Unit::None, true), of("sync.sh", Unit::Silent, false)], [Some(true), Some(false)]);
    }

    #[test]
    fn a_vpn_and_the_routers_card_are_read() {
        let arp = "IP address       HW type     Flags       HW address            Mask     Device\n\
            192.168.1.1      0x1         0x2         02:00:5e:10:00:01     *        eth0\n\
            192.168.1.1      0x1         0x0         00:00:00:00:00:00     *        wlan0\n";
        let router: IpAddr = "192.168.1.1".parse().unwrap();
        assert_eq!(card_in(arp, "eth0", router), Some([2, 0, 0x5e, 0x10, 0, 1]));
        assert_eq!([card_in(arp, "wlan0", router), card_in(arp, "eth1", router), card_in("", "eth0", router)], [None; 3]);
        let root = std::env::temp_dir().join(format!("hud-net-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        // Its type, its flags (up is 1), its number, and whether it is a tap.
        for (name, kind, flags, number, tap) in [("eth0", 1, "0x1003", 2, false), ("wg0", 65534, "0x91", 7, false), ("tun0", 65534, "0x90", 8, false), ("tap0", 1, "0x1003", 9, true), ("ppp0", 512, "0x10d1", 10, false), ("veth1", 1, "0x1003", 11, false), ("lo", 772, "0x9", 1, false)] {
            let folder = root.join(name);
            std::fs::create_dir_all(&folder).unwrap();
            for (file, text) in [("type", kind.to_string()), ("flags", flags.to_string()), ("ifindex", number.to_string())] {
                std::fs::write(folder.join(file), text + "\n").unwrap();
            }
            if tap {
                std::fs::write(folder.join("tun_flags"), "0x1002\n").unwrap();
            }
        }
        let mut found = tunnels(&root);
        found.sort();
        let _ = std::fs::remove_dir_all(&root);
        assert_eq!(found, [7, 9, 10]);
    }

    #[test]
    fn programs_are_found_by_either_name() {
        let root = std::env::temp_dir().join(format!("hud-proc-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        for (id, short, words) in [("12", "nginx", "nginx: master\0"), ("40", "python3", "/usr/bin/python3\0/opt/tools/backup.py\0-v\0"), ("77", "a-very-long-nam", ""), ("self", "no", "no\0")] {
            std::fs::create_dir_all(root.join(id)).unwrap();
            std::fs::write(root.join(id).join("comm"), format!("{short}\n")).unwrap();
            std::fs::write(root.join(id).join("cmdline"), words).unwrap();
        }
        let found = programs(&root);
        let _ = std::fs::remove_dir_all(&root);
        for name in ["nginx", "python3", "backup.py", "a-very-long-nam", "a-very-long-name-that-its-line-does-not-tell"] {
            assert!(found.runs(name), "{name}: {:?}", found.names);
        }
        assert!(!found.runs("no") && !found.runs("-v"));
    }

    /// A script is often started with an option before it.
    #[test]
    fn a_script_is_found_past_the_options() {
        let named = |line: &str| named_in(line.replace(' ', "\0").as_bytes());
        for (line, script) in [
            ("/usr/bin/python3 /opt/tools/backup.py", "backup.py"),
            ("/usr/bin/python3 -u /opt/tools/backup.py", "backup.py"),
            ("/usr/bin/python3 -W ignore /opt/tools/backup.py --all", "backup.py"),
            ("/usr/bin/python3 -m http.server", "http.server"),
            ("/usr/bin/java -Xmx512M -jar /srv/minecraft/server.jar nogui", "server.jar"),
            ("/usr/bin/java -cp lib.jar com.example.Server", "com.example.Server"),
            ("/usr/bin/node --enable-source-maps /srv/app/server.js", "server.js"),
            ("/bin/bash -e /opt/tools/sync.sh", "sync.sh"),
            // Two options that each take a word.
            ("node -r ts-node/register -r tsconfig-paths/register src/server.ts", "server.ts"),
            ("node --require dotenv/config --require ./trace.js server.js", "server.js"),
            ("python3 -X dev -W ignore /opt/tools/backup.py", "backup.py"),
            ("java -cp lib.jar --add-modules java.se com.example.Server", "com.example.Server"),
            ("/usr/bin/deno run --allow-net /srv/app/server.ts", "server.ts"),
        ] {
            assert!(named(line).iter().any(|n| n == script), "{line}: {:?}", named(line));
        }
        assert_eq!(named("/usr/bin/python3 -u --log=x.py /opt/backup.py /"), ["python3", "backup.py"], "an option is no name");
        assert!(named("").is_empty() && named("-bash") == ["-bash"]);
    }

    /// A script that has ended does not count as running because its name stands on the line of a program
    /// that runs no scripts.
    #[test]
    fn a_program_that_runs_no_scripts_makes_none_count() {
        let named = |line: &str| named_in(line.replace(' ', "\0").as_bytes());
        for (line, name) in [
            ("tmux new-session -d -s bot python3 bot.py", "bot.py"),
            ("tmux new-session -d -s mc java -Xmx4G -jar server.jar nogui", "server.jar"),
            ("vim /srv/app/config.json /srv/app/server.js", "server.js"),
            ("/usr/bin/rclone sync /srv/data remote: /mnt/backup", "backup"),
            ("/usr/bin/nice -n 10 tail -f /var/log/backup.py", "backup.py"),
        ] {
            assert!(!named(line).iter().any(|n| n == name), "{line}: {:?}", named(line));
        }
        // Its first words can still be what it runs, as before.
        for (line, name) in [
            ("/usr/bin/busybox httpd -f", "httpd"),
            ("/usr/bin/gunicorn --config /etc/app.conf app:web", "app:web"),
            ("/usr/bin/python3.12 -X dev -W ignore /opt/tools/backup.py", "backup.py"),
            ("/usr/bin/php8.3 -d memory_limit=1G -c /etc/php.ini /srv/worker.php", "worker.php"),
            ("-bash -e -o pipefail /opt/tools/sync.sh", "sync.sh"),
        ] {
            assert!(named(line).iter().any(|n| n == name), "{line}: {:?}", named(line));
        }
    }

    #[test]
    fn the_router_is_read_from_the_routes() {
        let v4 = "Iface\tDestination\tGateway \tFlags\tRefCnt\tUse\tMetric\tMask\t\tMTU\tWindow\tIRTT\n\
            eth0\t00000000\t0101A8C0\t0003\t0\t0\t100\t00000000\t0\t0\t0\n\
            tun0\t00000000\t00000000\t0001\t0\t0\t50\t00000000\t0\t0\t0\n\
            eth0\t0001A8C0\t00000000\t0001\t0\t0\t100\t00FFFFFF\t0\t0\t0\n";
        assert_eq!(ways_v4(v4), [("eth0".to_string(), Some("192.168.1.1".parse().unwrap()), 100), ("tun0".to_string(), None, 50)]);
        let zero = "0".repeat(32);
        let v6 = format!(
            "{zero} 00 {zero} 00 fe800000000000000000000000000001 00000400 00000001 00000000 00000003     eth0\n\
             {zero} 00 {zero} 00 {zero} ffffffff 00000001 00000000 00200200       lo\n\
             fe80{} 40 {zero} 00 {zero} 00000100 00000001 00000000 00000001     eth0\n",
            "0".repeat(28)
        );
        assert_eq!(ways_v6(&v6), [("eth0".to_string(), Some("fe80::1".parse().unwrap()), 1024)]);
        assert!(ways_v4("").is_empty() && ways_v6("").is_empty());
    }

    #[test]
    #[ignore = "reads this machine; run with --ignored --nocapture"]
    fn this_computer_reaches() {
        let r = route();
        println!("{r:?} {:?} {:?}", r.router.map(ping), ping("127.0.0.1:0".parse().unwrap()));
    }

    /// A made-up /proc: the number of each program, its short name, its line and its state.
    fn made_up(name: &str, all: &[(u32, &[u8], &[u8], &str)]) -> Programs {
        let root = std::env::temp_dir().join(format!("hud-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        for (id, short, line, state) in all {
            let folder = root.join(id.to_string());
            std::fs::create_dir_all(&folder).unwrap();
            std::fs::write(folder.join("comm"), [short, &b"\n"[..]].concat()).unwrap();
            std::fs::write(folder.join("cmdline"), line).unwrap();
            let short = String::from_utf8_lossy(short);
            // The number of threads is the 18th word after the name.
            let (state, threads) = state.split_once(' ').unwrap_or((state, "1"));
            std::fs::write(folder.join("stat"), format!("{id} ({short}) {state} 1 1 1 0 -1 4 0 0 0 0 0 0 0 0 20 0 {threads} 0 99 0 0\n")).unwrap();
        }
        let found = programs(&root);
        let _ = std::fs::remove_dir_all(&root);
        found
    }

    const FIRST: (u32, &[u8], &[u8], &str) = (1, b"systemd", b"/sbin/init\0", "S");

    /// The kernel's short name is the same for both, and only one of them runs.
    #[test]
    fn a_program_does_not_count_for_another_that_begins_alike() {
        let of = |line: &[u8]| made_up("alike", &[FIRST, (40, b"report-generato", line, "S")]);
        let runs = |p: &Programs| ["report-generator-a", "report-generator-b", "report-generato"].map(|n| p.runs(n));
        assert_eq!(runs(&of(b"/opt/bin/report-generator-b\0--all\0")), [false, true, false]);
        // A script that is started by its own name, and a program that writes what it does into its line.
        assert_eq!(runs(&of(b"/bin/sh\0/opt/report-generator-b\0")), [false, true, false]);
        assert_eq!(runs(&of(b"report-generator-b: worker 2\0")), [false, true, false]);
        assert_eq!(runs(&of(b"/opt/bin/report-generato\0")), [false, false, true]);
        // Where its line does not tell, each of them may be meant.
        assert_eq!(runs(&of(b"worker\0")), [true, true, true]);
    }

    /// It stays in the list until the program that started it takes note, which can be never.
    #[test]
    fn a_program_that_has_ended_does_not_run() {
        let found = made_up("ended", &[FIRST, (7, b"backup", b"", "Z"), (8, b"sync) S 1 (x", b"", "Z 0"), (9, b"mixer", b"", "Z 4"), (10, b"kworker/0:1", b"", "I"), (11, b"nginx", b"nginx\0", "S")]);
        assert_eq!(["backup", "sync) S 1 (x", "mixer", "kworker/0:1", "nginx"].map(|n| found.runs(n)), [false, false, true, true, true]);
        assert!(!has_ended(b"") && !found.hidden);
    }

    /// The kernel counts bytes, and can cut a letter in two.
    #[test]
    fn a_long_name_with_other_letters_is_found() {
        let name = "\u{fc}bersetzungsd\u{fc}ngs";
        let short = &name.as_bytes()[..15];
        assert!(std::str::from_utf8(short).is_err());
        let found = made_up("cut", &[FIRST, (40, short, b"", "S")]);
        assert!(found.runs(name) && !found.runs("\u{fc}bersetzungsliste"));
    }

    /// With hidepid, the programs of other accounts are not seen. One that is not found may run.
    #[test]
    fn a_hidden_program_is_not_said_to_be_stopped() {
        let found = made_up("hidden", &[(40, b"mine", b"mine\0", "S")]);
        assert!(found.hidden && found.runs("mine"));
        assert!(programs(Path::new("/no/such/folder")).hidden);
        let mut seen = HashSet::new();
        let mut of = |name: &str, unit, program| state(name, unit, program, true, &mut seen);
        assert_eq!([of("theirs", Unit::None, false), of("nginx", Unit::Runs(false), false), of("nginx.service", Unit::None, false)], [None, Some(false), Some(false)]);
        assert_eq!([of("mine", Unit::None, true), of("mine", Unit::None, false)], [Some(true), Some(false)]);
    }
}
