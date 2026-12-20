//! The Linux program. It has no screen: it keeps the same log as the Windows meters, answers `--report` and the
//! connector the same way, and can show the meters on a web page for the computers that should see them.

pub mod gpu;
pub mod helper;
pub mod phone;
pub mod sample;
pub mod setup;
pub mod speed;
pub mod tool;
pub mod upkeep;
pub mod web;

use crate::{choices, connector, dates, log, report};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

pub const SYSTEM_HOME: &str = "/var/lib/taskbar-system-hud";
const SETTINGS: &str = "settings.conf";
const STATE: &str = "state.conf";
const LOCK: &str = ".running";
const SAMPLE: Duration = Duration::from_secs(1);
const RELOAD: Duration = Duration::from_secs(60);

/// Stands in for the Windows registry key the settings live under.
pub const OWN_KEY: () = ();

pub const FIRST_SETTINGS: &str = "\
# Taskbar System HUD settings. Each line is a name, an equals sign and a value. The program reads this file again
# every minute, so a change takes effect without a restart.

# Keep a log of the readings: 1 yes, 0 no.
Logs = 1

# How long logs are kept: a number, and the unit (0 days, 1 months, 2 years).
LogKeep = 1
LogKeepUnit = 2

# Move old days to the Archive folder instead of deleting them: 1 yes, 0 no.
LogArchive = 0

# How many years a day stays in the Archive folder before it is deleted: 1, 2 or 5, or 0 to keep it for good.
LogArchiveYears = 0

# The web page with the meters, at an address and port of this computer, such as 100.64.0.5:8770 for a Tailscale
# address. Anyone who can reach that address can see the page, so give one that only your own devices reach.
# Leave it empty for no web page.
WebAddress =

# Find the top speed of the connection: 1 yes, 0 no. The only way to measure it is to use it, so each check downloads
# 50 MB from speed.cloudflare.com; once an hour can come to 1.2 GB a day. It needs the program curl.
ShowTopSpeed = 0

# Minutes from one check of the top speed to the next.
SpeedCheckMinutes = 60

# Send a line to your phone when something here needs a look: a drive running out of room, a disk or a RAID in trouble,
# a container that failed, a temperature that stays red. Give the address of an ntfy server and a channel of your own
# on it, such as http://100.64.0.5:8090/hud-x7k2m9, and follow the same channel in the ntfy app on the phone. Leave it
# empty for no alerts. To try it: taskbar-system-hud --test-alert
AlertAddress =

# The access token, if your ntfy server asks for one. Others with an account on this computer can read this file.
AlertToken =

# When a drive is low: less than this many percent of it free, or less than this many GB. 0 leaves a figure out. With
# DriveAlertBoth = 1 both have to be true before it counts. The web page marks a drive by these too.
DriveAlertPercent = 15
DriveAlertGB = 15
DriveAlertBoth = 0

# Let the computers that can read these meters see this computer's hardware address, which they need to wake it from
# sleep: 1 yes, 0 no.
ShareWake = 0
";

/// The folder that holds the settings and the log. Set by the service, or the system one if it is installed, or
/// the person's own.
pub fn home() -> Option<PathBuf> {
    if let Some(h) = std::env::var_os("TASKBAR_SYSTEM_HUD_HOME").filter(|h| !h.is_empty()) {
        return Some(h.into());
    }
    if let Some(s) = std::env::var("STATE_DIRECTORY").ok().and_then(|s| s.split(':').next().map(PathBuf::from)) {
        if s.is_absolute() {
            return Some(s);
        }
    }
    let system = Path::new(SYSTEM_HOME);
    if system.join(SETTINGS).exists() {
        return Some(system.into());
    }
    let data = std::env::var_os("XDG_DATA_HOME")
        .filter(|d| !d.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))?;
    Some(data.join("taskbar-system-hud"))
}

pub fn log_folder() -> Option<PathBuf> {
    Some(home()?.join("Logs"))
}

/// The value under a name in a file of name = value lines, the last one if there are several.
pub fn value_in(text: &str, name: &str) -> Option<String> {
    text.lines()
        .filter(|l| !l.trim_start().starts_with('#'))
        .filter_map(|l| l.split_once('='))
        .filter(|(k, _)| k.trim() == name)
        .map(|(_, v)| v.trim().to_string())
        .last()
}

pub fn setting(name: &str) -> Option<String> {
    let home = home()?;
    // The program's own notes first, so that a person's edit of the settings cannot undo one.
    for file in [STATE, SETTINGS] {
        if let Some(v) = std::fs::read_to_string(home.join(file)).ok().and_then(|t| value_in(&t, name)) {
            return Some(v).filter(|v| !v.is_empty());
        }
    }
    None
}

pub fn read_number(_: (), name: &str) -> Option<u32> {
    setting(name)?.parse().ok()
}

/// Saves one of the program's own notes. The person's settings file is never written over.
pub fn save_number(name: &str, value: u32) -> bool {
    let Some(home) = home() else { return false };
    let file = home.join(STATE);
    let old = std::fs::read_to_string(&file).unwrap_or_default();
    let mut lines: Vec<String> = old.lines().filter(|l| l.split_once('=').map_or(true, |(k, _)| k.trim() != name)).map(String::from).collect();
    lines.push(format!("{name} = {value}"));
    let part = home.join(format!("{STATE}.part"));
    let written = std::fs::File::create(&part).and_then(|mut f| {
        f.write_all((lines.join("\n") + "\n").as_bytes())?;
        f.sync_all()
    });
    written.is_ok() && std::fs::rename(&part, &file).is_ok()
}

/// Holds a lock on the home folder while the logger runs, so that a second copy does not write the same log. Says why
/// if it cannot: another copy holds it, or this account may not write there.
fn only_one(home: &Path) -> Result<std::fs::File, String> {
    use std::os::unix::io::AsRawFd;
    let file = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(home.join(LOCK))
        .map_err(|why| format!("This account cannot keep the log in {} ({why}).", home.display()))?;
    if unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } != 0 {
        return Err(format!("Taskbar System HUD is already keeping the log in {}.", home.display()));
    }
    Ok(file)
}

const HELP: &str = "Taskbar System HUD for Linux keeps a log of CPU, RAM, temperature and network use.

  taskbar-system-hud                 keep the log (this is what the service runs)
  taskbar-system-hud --report ...    a report of the log; --report --help for the choices
  taskbar-system-hud --mcp           the connector for an assistant, over standard input and output
  sudo taskbar-system-hud --install  install it as a service that starts with the computer
  sudo taskbar-system-hud --uninstall [--delete-logs]
  sudo taskbar-system-hud --helper disks,containers
                                     add the helper, which watches the disks' health, the containers or both;
                                     --helper none takes it away
  taskbar-system-hud --test-alert    send a line to the phone address in the settings
  taskbar-system-hud --version";

pub fn main() {
    let words: Vec<String> = std::env::args().skip(1).collect();
    match words.first().map(String::as_str) {
        None | Some("--serve") => serve(),
        Some(report::ASK) => std::process::exit(report::run(&words[1..])),
        Some(connector::ASK) => connector::serve(),
        Some(setup::INSTALL) => std::process::exit(setup::install()),
        Some(setup::UNINSTALL) => std::process::exit(setup::uninstall(words.iter().any(|w| w == "--delete-logs"))),
        Some(helper::CHOOSE) => std::process::exit(setup::helper(&words[1..])),
        Some(helper::RUN) => std::process::exit(helper::run(&words[1..])),
        Some(phone::TEST) => std::process::exit(phone::test()),
        Some("--version") => println!("taskbar-system-hud {}", env!("CARGO_PKG_VERSION")),
        Some("--help" | "-h") => println!("{HELP}"),
        Some(other) => {
            eprintln!("Unknown choice: {other}\n\n{HELP}");
            std::process::exit(2);
        }
    }
}

fn serve() {
    let Some(home) = home() else {
        eprintln!("There is no folder to keep the log in: HOME is not set.");
        std::process::exit(1);
    };
    if std::fs::create_dir_all(home.join("Logs")).is_err() {
        eprintln!("Could not make the folder {}.", home.join("Logs").display());
        std::process::exit(1);
    }
    if !home.join(SETTINGS).exists() {
        let _ = std::fs::write(home.join(SETTINGS), FIRST_SETTINGS);
    }
    let _lock = match only_one(&home) {
        Ok(lock) => lock,
        Err(why) => {
            eprintln!("{why}");
            std::process::exit(1);
        }
    };
    choices::reload();
    log::start();
    log::tell(log::Message::Net(true));
    let shared = web::Shared::new(home.join("Logs"));
    web::start(shared.clone());
    crate::drives::start();
    crate::more::start();
    speed::start();
    let mut phone = phone::Phone::start();
    let mut seconds = 0u64;
    let mut test_before = speed::state();
    let mut sampler = sample::Sampler::new();
    let mut next = Instant::now();
    let mut reloaded = Instant::now();
    let mut gpu_named: Option<Option<String>> = None;
    loop {
        let mut now = sampler.read();
        let test_now = speed::state();
        // The program's own speed checks are not the person's traffic.
        let testing = test_now.0 || test_now != test_before;
        test_before = test_now;
        now.net = now.net.filter(|_| !testing);
        now.top = speed::top();
        if seconds % 5 == 0 {
            phone.look(now.cpu_heat, now.gpu.and_then(|g| g.heat));
        }
        seconds += 1;
        let at = dates::now();
        let name = sampler.gpu_name();
        if gpu_named.as_ref() != Some(&name) {
            log::tell(log::Message::Gpu(name.clone()));
            gpu_named = Some(name);
        }
        log::tell(log::Message::Second(log::Second {
            at,
            cpu: now.cpu,
            cpu_heat: now.cpu_heat,
            ram: now.ram,
            gpu: now.gpu.map(|g| g.load),
            gpu_memory: now.gpu.and_then(|g| g.memory).map(|(used, total)| used as f64 * 100.0 / total as f64),
            gpu_heat: now.gpu.and_then(|g| g.heat),
            net: now.net,
            top: now.top,
            processes: sample::processes(),
            ..Default::default()
        }));
        shared.add(at, now);
        if reloaded.elapsed() >= RELOAD {
            reloaded = Instant::now();
            choices::reload();
            log::tell(log::Message::Choices);
            web::reload(&shared);
        }
        next += SAMPLE;
        let wait = next.saturating_duration_since(Instant::now());
        if wait.is_zero() {
            next = Instant::now();
        }
        std::thread::sleep(wait);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_are_read_by_name() {
        let text = "# Logs = 0\nLogs = 1\n  LogKeep=3 \nWebAddress =\nLogKeep = 4\nbroken line\n";
        assert_eq!(value_in(text, "Logs").as_deref(), Some("1"));
        assert_eq!(value_in(text, "LogKeep").as_deref(), Some("4"));
        assert_eq!(value_in(text, "WebAddress").as_deref(), Some(""));
        assert_eq!(value_in(text, "Missing"), None);
        assert_eq!(value_in(FIRST_SETTINGS, "LogKeepUnit").as_deref(), Some("2"));
    }
}
