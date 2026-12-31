//! The Linux program. It has no screen: it keeps the same log as the Windows meters, answers `--report` and the
//! connector the same way, and can show the meters on a web page for the computers that should see them. All three hold
//! the other computers too that the person lists (fleet.rs).

pub mod fleet;
pub mod gpu;
pub mod helper;
pub mod power;
pub mod sample;
pub mod setup;
pub mod speed;
pub mod tool;
pub mod upkeep;
pub mod ups;
pub mod watched;
pub mod web;

use crate::other::Seen;
use crate::{choices, connector, dates, log, phone, report};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

pub const SYSTEM_HOME: &str = "/var/lib/taskbar-system-hud";
pub const SETTINGS: &str = "settings.conf";
const STATE: &str = "state.conf";
const LOCK: &str = ".running";
const SAMPLE: Duration = Duration::from_secs(1);
const RELOAD: Duration = Duration::from_secs(60);

/// Stands in for the Windows registry key the settings live under.
pub const OWN_KEY: () = ();

pub const FIRST_SETTINGS: &str = "\
# Taskbar System HUD settings. Each line has a name, an equals sign and a value. The program reads this file again every
# minute, so a change takes effect without a restart.

# Keep a log of the readings: 1 yes, 0 no.
Logs = 1

# How long the log keeps each day before it deletes it. The first line is a number. The second line is its unit: 0 days,
# 1 months, 2 years. If the second line is missing, the unit is years. Ten years is the longest.
# A file from before 1.2.0 has LogKeep, LogArchive and their units instead. Those count until these two lines are here.
LogArchiveFor = 1
LogArchiveForUnit = 2

# The web page with the meters. Give an address and a port of this computer, such as 100.64.0.5:8770 for a Tailscale
# address. Anyone who can reach that address can see the page, so give one that only your own devices can reach.
# With 0.0.0.0, everybody on every network this computer is on can open the page, and with it the log and the diary.
# Leave it empty for no web page.
WebAddress =

# Find the top speed of the connection: 1 yes, 0 no. This needs the program curl. The only way to measure the speed is to
# use the connection, so each check downloads from speed.cloudflare.com until the speed is steady. A check uses some 30 MB
# on a connection of 100 Mbit/s, and never more than 150 MB. At 150 MB an hour, that is 3.6 GB a day.
ShowTopSpeed = 0

# Minutes from one check of the top speed to the next.
SpeedCheckMinutes = 60

# Other computers to read, log and show beside this one. Give at most 16, with commas between them. For each, give the
# address and port at which it shares its meters, such as 100.64.0.7:8770, 100.64.0.8:8770. On a Windows computer, that is
# the address under \"Share these meters\" in its settings. On a Linux computer, it is WebAddress.
# This program asks each of them once a second. Their readings go into this log and onto this web page, where everyone who
# can open the page can see them.
Computers =

# Computers from that list that are often asleep or turned off, such as a laptop. You get no alert when one of them
# stops answering.
ComputersMayBeOff =

# Computers from that list that are often unplugged, such as a tablet. The page does not mark them in red for that, and you
# get no alert for it, even with AlertOthers = 1 below. The page still marks a low battery. With AlertOthers = 1, you still
# get an alert for it too. To choose this for this computer and all of them together, write unplugged after AlertsOff below.
ComputersUnpluggedOff =

# Send an alert to your phone when something here needs attention: a drive that is low on space, a disk or a RAID with a
# problem, a container that failed, a temperature that stays red. This uses the app ntfy on your phone. Leave it empty for
# no alerts. To set it up:
#   1. Give the address of an ntfy server and a channel of your own on it, such as http://100.64.0.5:8090/hud-x7k2m9.
#   2. Follow the same channel in the app.
#   3. Test it with: sudo /usr/local/bin/taskbar-system-hud --test-alert
#      If you run the program yourself, without the service, use your own copy of it and leave out sudo, as in:
#      ./taskbar-system-hud-linux-x64 --test-alert
AlertAddress =

# The access token, if your ntfy server asks for one. Leave this line empty, because others with an account on this computer
# can read this file. Give the token with this command instead: sudo /usr/local/bin/taskbar-system-hud --alert-token
# If you run the program yourself, without the service, use your own copy of it and leave out sudo, as in:
# ./taskbar-system-hud-linux-x64 --alert-token
AlertToken =

# With 0 and with 1, you get an alert when a computer in the list above stops answering, once each time, unless it is under
# ComputersMayBeOff. Computers that stop within a minute of each other share one alert. With 1, you also get what those
# computers report, such as a full drive, by the limits set here. Leave it at 0 if they send alerts of their own, or you get
# those twice.
AlertOthers = 0

# When a drive is low on space: less than this percentage of it is free, or less than this many GB. 0 leaves a limit out.
# With DriveAlertBoth = 1, the drive has to be below both limits. The web page marks a drive by these limits too.
DriveAlertPercent = 15
DriveAlertGB = 15
DriveAlertBoth = 0

# The warnings you do not want, with commas between them. A warning named here is not sent to the phone and not marked on
# the page. The names are:
#   silent      a computer in the list does not answer
#   drive       a drive is low on space
#   disk        a disk or a RAID has a problem
#   container   a container failed, keeps restarting or is unhealthy
#   hot         a processor or a graphics chip is too hot
#   unplugged   a laptop runs on its battery
#   power       the power is out, and a UPS supplies the computer
#   battery     a battery is low
#   worn        a battery is worn
#   service     a service or a program is not running
#   network     the router, the internet or a device does not answer
#   protection  the antivirus or the firewall of a Windows computer in the list needs attention
AlertsOff =

# When each warning starts:
#   AlertSilentMinutes    minutes without an answer from a computer in the list
#   BatteryAlertPercent   a laptop's battery runs down and is at this percentage or less
#   BatteryWornPercent    a battery holds less than this percentage of the charge it held when new
#   AlertHotCelsius       a processor or graphics chip is at this many degrees Celsius for a minute and a half; if this is
#                         empty, it starts at 92
#   AlertPowerOutSeconds  seconds on a UPS
#   AlertStoppedMinutes   minutes that a service or program has not run
#   AlertOutMinutes       minutes without an answer from the network
AlertSilentMinutes = 5
BatteryAlertPercent = 20
BatteryWornPercent = 70
AlertHotCelsius =
AlertPowerOutSeconds = 30
AlertStoppedMinutes = 1
AlertOutMinutes = 3

# Services and programs that should be running. Give at most 8, with commas between them: a systemd unit such as
# nginx.service or just nginx, or a program by its file name. When one is not running, you see it on the page and on the
# Windows computers that list this one, and you get an alert on your phone.
WatchNames =

# Watch the network. The program checks every ten seconds.
#   WatchRouter           the router: 1 yes, 0 no
#   WatchInternet         the internet: 1 yes, 0 no
#   WatchInternetAddress  the address that is asked for the internet. If 1.1.1.1 does not answer, 9.9.9.9 is asked too, and
#                         the internet counts as not answering only when neither of them answers. If you give another
#                         address, only that one is asked, and it is shown by the name you give here.
#   WatchDevices          at most 8 devices, each with a name of its own, with commas between them, such as
#                         Printer=192.168.1.50. If a device does not answer a ping, add a port at which it does answer, such
#                         as NAS=192.168.1.60:445. If you give a name in place of the address, this computer's name server
#                         has to know it. A name that ends in .local is usually not known there.
# You are told when one of them does not answer. While the router does not answer, you are told only of the router.
WatchRouter = 0
WatchInternet = 0
WatchInternetAddress = 1.1.1.1
WatchDevices =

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

/// The text of a file that a person may have written with any editor. A letter that is not UTF-8 spoils nothing beside it: it
/// is taken for one of Western Europe's older sets, which most such files are in. A mark at the start that says how the
/// letters are written is no part of the first name, and with two bytes for each letter they are read as such.
fn text_of(bytes: &[u8]) -> String {
    let wide = |rest: &[u8], two: fn([u8; 2]) -> u16| String::from_utf16_lossy(&rest.chunks_exact(2).map(|c| two([c[0], c[1]])).collect::<Vec<_>>());
    let bytes = match bytes {
        [0xff, 0xfe, rest @ ..] => return wide(rest, u16::from_le_bytes),
        [0xfe, 0xff, rest @ ..] => return wide(rest, u16::from_be_bytes),
        [0xef, 0xbb, 0xbf, rest @ ..] => rest,
        all => all,
    };
    let old = |b: &u8| if *b < 0xa0 { char::REPLACEMENT_CHARACTER } else { char::from(*b) };
    bytes.utf8_chunks().flat_map(|c| c.valid().chars().chain(c.invalid().iter().map(old))).collect()
}

/// The person's settings, or why there are none to be had. A file with nothing in it is one that a full disk left behind, or
/// that is being written just now.
fn read_settings(file: &Path) -> std::io::Result<String> {
    let text = text_of(&std::fs::read(file)?);
    if text.trim().is_empty() { Err(std::io::Error::other("it is empty")) } else { Ok(text) }
}

/// The person's settings as they were read last, and the file that they are from.
type Last = Option<(PathBuf, String)>;
static LAST: std::sync::Mutex<Last> = std::sync::Mutex::new(None);

/// The settings as they are now. While they cannot be read, those that were read last go on: without them the log, the
/// page and the alerts would all stop.
fn settings_now(file: &Path, read: std::io::Result<String>, last: &mut Last) -> Option<String> {
    if let Ok(text) = read {
        *last = Some((file.into(), text));
    }
    last.as_ref().filter(|l| l.0 == file).map(|l| l.1.clone())
}

/// How long ago an editor has to have written the settings before they count. One that is still at it has written a part, and
/// that part can say "keep each day for 1" where the whole says "10".
const WRITTEN: Duration = Duration::from_secs(2);

/// The same, but for a file that was written just now those that were read last go on until the next look.
fn settings_at(file: &Path, last: &mut Last) -> Option<String> {
    let known = last.as_ref().is_some_and(|l| l.0 == file);
    let fresh = || std::fs::metadata(file).and_then(|about| about.modified()).is_ok_and(|at| at.elapsed().is_ok_and(|ago| ago < WRITTEN));
    let read = if known && fresh() { Err(std::io::Error::other("it is being written")) } else { read_settings(file) };
    settings_now(file, read, last)
}

fn notes(home: &Path) -> Option<String> {
    std::fs::read(home.join(STATE)).ok().map(|notes| text_of(&notes))
}

pub fn setting(name: &str) -> Option<String> {
    let home = home()?;
    // The program's own notes first, so that a person's edit of the settings cannot undo one.
    let note = notes(&home).and_then(|notes| value_in(&notes, name));
    let found = note.or_else(|| value_in(&settings_at(&home.join(SETTINGS), &mut LAST.lock().unwrap())?, name));
    found.filter(|v| !v.is_empty())
}

/// The numbers in the settings, all from one look at the files: two that belong together, such as a time and its unit, are never
/// one from before a change and one from after it.
pub fn numbers() -> impl Fn(&str) -> Option<u32> {
    let files = home().map(|home| [notes(&home), settings_at(&home.join(SETTINGS), &mut LAST.lock().unwrap())]);
    move |name| number_in(files.iter().flatten().flatten(), name)
}

/// The number under a name in the first of the texts that has the name.
fn number_in<'a>(mut texts: impl Iterator<Item = &'a String>, name: &str) -> Option<u32> {
    texts.find_map(|text| value_in(text, name))?.parse().ok()
}

/// Names that no first settings hold any more, or never did, and that count all the same.
const MORE_NAMES: [&str; 5] = ["LogKeep", "LogKeepUnit", "LogArchive", "LogArchiveYears", "LogNetworkNames"];

/// Those that are 1 for yes and 0 for no.
const YES_OR_NO: [&str; 7] = ["Logs", "ShowTopSpeed", "AlertOthers", "DriveAlertBoth", "WatchRouter", "WatchInternet", "ShareWake"];

/// The settings that cannot be used, for the journal: one line for each, with nothing of what stands there, since an access
/// token can. The first few are enough. Once they are mended, the next ones come.
fn wrong_lines(text: &str) -> Vec<String> {
    const FEW: usize = 8;
    let first = |name: &str| value_in(FIRST_SETTINGS, name);
    let is_number = |name: &str, value: &str| match name {
        "DriveAlertPercent" | "DriveAlertGB" | "DriveAlertBoth" => value.trim_end_matches(|c: char| c == '%' || c == ' ' || c.is_ascii_alphabetic()).parse::<f64>().is_ok(),
        _ => value.parse::<u32>().is_ok(),
    };
    let wrong = |line: &str| {
        let Some((name, value)) = line.split_once('=').map(|(name, value)| (name.trim(), value.trim())) else { return Some("it has no equals sign".to_string()) };
        let old = MORE_NAMES.contains(&name);
        if first(name).is_none() && !old {
            return Some("there is no setting of that name".to_string());
        }
        if let Some(needed) = crate::warn::needed(name, value).filter(|_| !value.is_empty()) {
            return Some(format!("{name} needs {needed}"));
        }
        let number = old || first(name).is_some_and(|v| v.parse::<u32>().is_ok());
        if value.is_empty() || !number || is_number(name, value) && !(YES_OR_NO.contains(&name) && value.parse::<u32>().is_ok_and(|v| v > 1)) {
            return None;
        }
        Some(format!("{name} needs {}", if YES_OR_NO.contains(&name) { "0 or 1" } else { "a number" }))
    };
    let lines = text.lines().enumerate().filter(|(_, l)| !l.trim().is_empty() && !l.trim_start().starts_with('#'));
    let kinds = |line: &str| line.split_once('=').and_then(|(name, value)| crate::warn::names_no_kind(name.trim(), value));
    let told = |(i, line): (usize, &str)| match wrong(line) {
        Some(why) => Some(format!("Line {} of the settings file cannot be used, because {why}. Please correct it.", i + 1)),
        None => kinds(line).map(|all| format!("A word in line {} of the settings file cannot be used, because there is no alert of that name. Please correct it. The names are: {all}.", i + 1)),
    };
    lines.filter_map(told).take(FEW).collect()
}

/// What is wrong with the settings, in words for the journal. `last` is whether they were read before.
fn settings_wrong(file: &Path, read: &std::io::Result<String>, last: bool) -> Vec<String> {
    let text = match read {
        Ok(text) => text,
        Err(why) => {
            let then = if last { "The program goes on with the settings that it read last, but only until it is started again." } else { "Until it can be read, the program keeps no log, shows no web page and sends no alerts." };
            let may = match why.kind() {
                // An access token can stand in it, so it is given to the service's account and not opened to all. -h: a link that somebody
                // put in its place is changed itself, and not the file that it leads to.
                std::io::ErrorKind::PermissionDenied if file.parent() == Some(Path::new(SYSTEM_HOME)) => {
                    format!(" This command lets the program read it and opens it to no other account: sudo chown -h {} {}", setup::ACCOUNT, file.display())
                }
                // Where there is none at a start, the first settings are written.
                std::io::ErrorKind::NotFound if last => " Please put the file back before that.".into(),
                _ => String::new(),
            };
            return vec![format!("The settings file {} cannot be read ({why}). {then}{may}", file.display())];
        }
    };
    let mut wrong = wrong_lines(text);
    if !matches!(value_in(text, "Logs").and_then(|v| v.parse::<u32>().ok()), Some(0 | 1)) {
        wrong.push("No log is kept. To keep one, add this line at the end of the settings file: Logs = 1".into());
    }
    wrong
}

/// Says in the journal what is wrong with the settings, each thing once for as long as it stays so.
fn tell_of_settings(home: &Path, told: &mut Vec<String>) {
    let file = home.join(SETTINGS);
    let last = LAST.lock().unwrap().as_ref().is_some_and(|l| l.0 == file);
    let wrong = settings_wrong(&file, &read_settings(&file), last);
    for new in wrong.iter().filter(|w| !told.contains(w)) {
        eprintln!("{new}");
    }
    *told = wrong;
}

/// Writes the first settings where there are none yet. The file comes whole or not at all. One that is there and cannot
/// be read stays as it is.
fn first_settings(home: &Path) {
    let file = home.join(SETTINGS);
    let none = match std::fs::read(&file) {
        Ok(bytes) => text_of(&bytes).trim().is_empty(),
        Err(why) => why.kind() == std::io::ErrorKind::NotFound,
    };
    let part = home.join(format!("{SETTINGS}.part"));
    if none && std::fs::write(&part, FIRST_SETTINGS).and_then(|()| std::fs::rename(&part, &file)).is_err() {
        let _ = std::fs::remove_file(&part);
    }
}

pub fn read_number(_: (), name: &str) -> Option<u32> {
    setting(name)?.parse().ok()
}

/// Saves one of the program's own notes. The person's settings file is never written over.
pub fn save_number(name: &str, value: u32) -> bool {
    // More than one thread keeps a note.
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _one = ONE.lock().unwrap();
    let Some(home) = home() else { return false };
    let file = home.join(STATE);
    let old = match std::fs::read(&file) {
        Ok(notes) => text_of(&notes),
        Err(why) if why.kind() == std::io::ErrorKind::NotFound => String::new(),
        // The other notes would be lost.
        Err(_) => return false,
    };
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
        return Err(format!("This copy stops, because Taskbar System HUD is already keeping the log in {}.", home.display()));
    }
    Ok(file)
}

/// Where the program lies once it is installed. A command with sudo names it whole: on the Red Hat family, sudo does not look
/// in /usr/local/bin.
pub const PROGRAM: &str = "/usr/local/bin/taskbar-system-hud";

/// This program's own file as a command names it, wherever it was started from.
pub fn myself() -> String {
    let file = std::env::current_exe().map_or(PROGRAM.to_string(), |f| f.display().to_string());
    let plain = |c: char| c.is_alphanumeric() || "/._-+".contains(c);
    if file.chars().all(plain) { file } else { format!("'{}'", file.replace('\'', r"'\''")) }
}

const HELP: &str = "Taskbar System HUD for Linux keeps a log of CPU, RAM, temperature and network use.

  taskbar-system-hud                 keep the log (the service runs this)
  taskbar-system-hud --report ...    show a report of the log; --report --help shows the choices
  taskbar-system-hud --mcp           connect an assistant, over standard input and output
  sudo ./{DOWNLOAD} --install
                                     install it as a service that starts with the computer
  sudo /usr/local/bin/taskbar-system-hud --uninstall [--delete-logs]
                                     remove it; the log and the settings stay unless you add --delete-logs
  sudo /usr/local/bin/taskbar-system-hud --helper disks,containers,power
                                     add the helper, for one or more of these: the health of the disks, the
                                     containers, the power that the processor uses;
                                     --helper none removes the helper
  sudo /usr/local/bin/taskbar-system-hud --test-alert
                                     send a test alert to the phone address in the settings
  sudo /usr/local/bin/taskbar-system-hud --alert-token
                                     save the access token for that address where others cannot read it
  taskbar-system-hud --version       show the version

If you run the program yourself, without the service, use your own copy of it in these commands, and leave out sudo for
--test-alert and --alert-token.";

/// The help, with the name of the file that a person of this kind of computer downloads. Before the first install there is no
/// other, and an update comes from it too.
pub fn help() -> String {
    HELP.replace("{DOWNLOAD}", setup::download(std::env::consts::ARCH))
}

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
        Some(phone::GIVE_TOKEN) => std::process::exit(phone::give_token()),
        Some("--version") => println!("taskbar-system-hud {}", env!("CARGO_PKG_VERSION")),
        Some("--help" | "-h") => println!("{}", help()),
        Some(other) => {
            eprintln!("There is no choice {other}. These are the choices:\n\n{}", help());
            std::process::exit(2);
        }
    }
}

/// What goes into the log for a second: this computer's readings, and beside them those of the computers in the list.
fn second(at: i64, now: &sample::Now, listed: &[Seen]) -> log::Second {
    log::Second {
        at,
        cpu: now.cpu,
        cpu_heat: now.cpu_heat,
        ram: now.ram,
        gpu: now.gpu.map(|g| g.load),
        gpu_memory: now.gpu.and_then(|g| g.memory).map(|(used, total)| used as f64 * 100.0 / total as f64),
        gpu_heat: now.gpu.and_then(|g| g.heat),
        net: now.net,
        top: now.top,
        processes: now.processes.map(f64::from),
        power: now.power,
        other: std::array::from_fn(|k| match listed.get(k).and_then(|s| s.reading.as_ref()) {
            None => log::Other::default(),
            Some(r) => log::Other {
                cpu: r.cpu,
                cpu_heat: r.cpu_heat,
                ram: r.ram,
                gpu: r.gpu,
                gpu_heat: r.gpu_heat,
                down: r.down,
                up: r.up,
                processes: r.processes,
                power: r.more.power,
            },
        }),
    }
}

/// How this computer and those in the list stand, for the diary.
fn standing(now: &sample::Now, listed: &[Seen]) -> crate::book::Seen {
    use crate::book::{one, silent, Facts};
    let rules = crate::warn::Rules::read();
    let hot = |heat: Option<f64>| heat.map(|h| h >= rules.hot.unwrap_or(phone::RED));
    let heat = [now.cpu_heat, now.gpu.and_then(|g| g.heat)];
    let drives = crate::drives::latest();
    let own = one(0, None, &Facts { drives: &drives, more: &crate::more::latest(), hot: heat.map(hot), celsius: heat, wanted: [now.cpu.is_some(), now.gpu.is_some()].map(Some) }, &rules);
    let others = listed.iter().map(|s| {
        let id = crate::alert::owner(&s.address);
        // Of one that has not answered since the start the diary has nothing new to tell.
        let Some(r) = &s.reading else { return silent(id, s.host.clone().filter(|_| s.quiet.is_some()), s.quiet.map(|q| q.seconds)) };
        let theirs = crate::drives::Drives { limits: drives.limits, ..r.drives.clone() };
        let heat = [r.cpu_heat, r.gpu_heat];
        one(id, s.host.clone(), &Facts { drives: &theirs, more: &r.more, hot: heat.map(hot), celsius: heat, wanted: crate::book::wanted([r.cpu, r.gpu], !r.more.heat_off) }, &rules)
    });
    crate::book::Seen { all: std::iter::once(own).chain(others).collect(), top: now.top }
}

/// Whether this computer slept or its clock was set since the look before: the clock and the steady time, which stands
/// still in a sleep, no longer went on together.
fn jumped(before: &mut Option<(i64, Duration)>, at: i64, steady: Duration) -> bool {
    let last = before.replace((at, steady));
    last.is_some_and(|(then, was)| ((at - then) - steady.saturating_sub(was).as_secs() as i64).abs() > 10)
}

fn serve() {
    let Some(home) = home() else {
        eprintln!("The program cannot keep a log, because HOME is not set and it does not know which folder to use. Do this:\n1. Set HOME.\n2. Try again.");
        std::process::exit(1);
    };
    if std::fs::create_dir_all(home.join("Logs")).is_err() {
        eprintln!("The program cannot keep a log, because it could not make the folder {}.", home.join("Logs").display());
        std::process::exit(1);
    }
    first_settings(&home);
    let _lock = match only_one(&home) {
        Ok(lock) => lock,
        Err(why) => {
            eprintln!("{why}");
            std::process::exit(1);
        }
    };
    crate::stopped::start(&home);
    choices::reload();
    let mut told = Vec::new();
    tell_of_settings(&home, &mut told);
    log::start();
    log::tell(log::Message::Net(true));
    let shared = web::Shared::new(home.join("Logs"));
    web::start(shared.clone());
    crate::drives::start();
    crate::more::start();
    speed::start();
    let mut phone = phone::Phone::start();
    let mut fleet = fleet::Fleet::new();
    let started = Instant::now();
    let mut before = None;
    let mut seconds = 0u64;
    let mut test_before = speed::state();
    let mut learner = crate::rate::Learner::default();
    let mut sampler = sample::Sampler::new();
    let mut power = crate::power::Power::aside();
    let mut next = Instant::now();
    let mut reloaded = Instant::now();
    let mut gpu_named: Option<Option<String>> = None;
    loop {
        let mut now = sampler.read();
        now.power = power.ask((now.gpu.and_then(|g| g.watts), now.cpu)).flatten();
        crate::more::change(|m| (m.power, m.stuck) = (now.power, sampler.gpu_hangs || crate::aside::stuck()));
        let test_now = speed::state();
        // The program's own speed checks are not the person's traffic.
        let testing = test_now.0 || test_now != test_before;
        test_before = test_now;
        now.net = now.net.filter(|_| !testing);
        speed::look(&mut learner, now.net.map(|n| n.0));
        now.top = speed::top();
        let at = dates::now();
        if jumped(&mut before, at, started.elapsed()) {
            fleet.forget();
        }
        let listed = fleet.look(started.elapsed().as_secs());
        if seconds % 5 == 0 {
            phone.look(now.cpu_heat, now.gpu.and_then(|g| g.heat), &listed);
        }
        // Before the first row of the log, whose last one says until when the program ran before.
        if seconds % crate::book::EVERY == 0 {
            log::tell(log::Message::Diary(at, Box::new(standing(&now, &listed))));
        }
        seconds += 1;
        let name = sampler.gpu_name();
        if gpu_named.as_ref() != Some(&name) {
            log::tell(log::Message::Gpu(name.clone()));
            gpu_named = Some(name);
        }
        for k in 0..fleet::MOST {
            log::tell(log::Message::Other(k, listed.get(k).and_then(|s| s.reading.as_ref()).map(|r| r.host.clone())));
        }
        log::tell(log::Message::Second(second(at, &now, &listed)));
        shared.add(at, now);
        if !listed.is_empty() {
            web::read_ahead(&shared);
        }
        shared.add_listed(at, listed);
        if reloaded.elapsed() >= RELOAD {
            reloaded = Instant::now();
            choices::reload();
            tell_of_settings(&home, &mut told);
            fleet.reload();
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

    /// The whole of the service beside a device that hangs, for a trial by hand. It ends after the seconds it is given.
    #[test]
    #[ignore = "a trial by hand: give TASKBAR_SYSTEM_HUD_HOME and HUD_TRIAL_SECONDS"]
    fn the_service_runs_for_a_while() {
        let Some(seconds) = std::env::var("HUD_TRIAL_SECONDS").ok().and_then(|s| s.parse().ok()) else { return };
        std::thread::spawn(serve);
        std::thread::sleep(Duration::from_secs(seconds));
    }

    /// The list knows the name of one that is off from before. The diary hears of it once it has answered.
    #[test]
    fn one_that_has_not_answered_since_the_start_is_no_news() {
        let off = |quiet| Seen { address: "desk:1".into(), name: "desk".into(), host: Some("desk".into()), quiet, ..Default::default() };
        let name = |quiet| standing(&sample::Now::default(), &[off(quiet)]).all[1].name.clone();
        assert_eq!(name(None), None);
        assert_eq!(name(Some(crate::warn::Quiet { seconds: 5, charge: None })).as_deref(), Some("desk"));
    }

    #[test]
    fn a_sleep_and_a_clock_that_is_set_are_noticed() {
        let mut before = None;
        let mut look = |at, steady| jumped(&mut before, at, Duration::from_millis(steady));
        assert!(!look(1000, 0) && !look(1001, 1000) && !look(1003, 2900));
        assert!(!look(1010, 10_100), "a computer that was busy");
        assert!(look(4610, 11_100), "an hour asleep");
        assert!(!look(4611, 12_100) && look(1011, 13_100), "set back");
    }

    #[test]
    fn a_listed_computer_goes_into_the_log_in_its_place() {
        use crate::other::Reading;
        let desk = Reading { cpu: Some(12.0), ram: Some(40.0), gpu_heat: Some(61.0), up: Some(5.0), processes: Some(212.0), ..Default::default() };
        let listed = [Seen::default(), Seen { reading: Some(desk), ..Default::default() }];
        let own = sample::Now { cpu: Some(3.0), processes: Some(90), ..Default::default() };
        let s = second(7, &own, &listed);
        assert_eq!((s.at, s.cpu, s.processes), (7, Some(3.0), Some(90.0)));
        assert_eq!((s.other[1].cpu, s.other[1].ram, s.other[1].gpu_heat, s.other[1].up, s.other[1].processes), (Some(12.0), Some(40.0), Some(61.0), Some(5.0), Some(212.0)));
        assert!(s.other[0].cpu.is_none() && s.other[2].cpu.is_none());
    }

    /// Nothing is read and nothing is sent until the person writes something there.
    #[test]
    fn the_first_settings_list_nobody() {
        for name in ["Computers", "ComputersMayBeOff", "ComputersUnpluggedOff"] {
            assert_eq!(value_in(FIRST_SETTINGS, name).as_deref(), Some(""), "{name}");
        }
        assert_eq!((value_in(FIRST_SETTINGS, "AlertOthers").as_deref(), value_in(FIRST_SETTINGS, "AlertSilentMinutes").as_deref()), (Some("0"), Some("5")));
    }

    /// Whoever gives the page this address is told beside it what that does.
    #[test]
    fn the_first_settings_say_what_every_address_opens() {
        let said = FIRST_SETTINGS.lines().skip_while(|l| !l.starts_with("# The web page")).take_while(|l| !l.starts_with("WebAddress"));
        assert!(said.clone().any(|l| l.contains("0.0.0.0") && l.contains("the log and the diary") && l.contains("every network")));
    }

    #[test]
    fn settings_are_read_by_name() {
        let text = "# Logs = 0\nLogs = 1\n  LogKeep=3 \nWebAddress =\nLogKeep = 4\nbroken line\n";
        assert_eq!(value_in(text, "Logs").as_deref(), Some("1"));
        assert_eq!(value_in(text, "LogKeep").as_deref(), Some("4"));
        assert_eq!(value_in(text, "WebAddress").as_deref(), Some(""));
        assert_eq!(value_in(text, "Missing"), None);
        assert_eq!(value_in(FIRST_SETTINGS, "LogArchiveForUnit").as_deref(), Some("2"));
    }

    /// One letter from another set, a mark at the start of the file or two bytes for each letter: the settings count all the same.
    #[test]
    fn an_odd_letter_spoils_nothing_beside_it() {
        let two = |text: &str, bytes: fn(u16) -> [u8; 2]| text.encode_utf16().flat_map(bytes).collect::<Vec<u8>>();
        let plain = "Logs = 1\r\n# K\u{fc}che\r\nWatchDevices = K\u{fc}che=203.0.113.5\r\n";
        let ways: [(&str, Vec<u8>); 5] = [
            ("UTF-8", plain.into()),
            ("with a mark", ["\u{feff}", plain].concat().into()),
            ("Windows-1252", plain.chars().map(|c| c as u32 as u8).collect()),
            ("UTF-16", two(&["\u{feff}", plain].concat(), u16::to_le_bytes)),
            ("UTF-16 the other way", two(&["\u{feff}", plain].concat(), u16::to_be_bytes)),
        ];
        for (way, bytes) in ways {
            let text = text_of(&bytes);
            assert_eq!([value_in(&text, "Logs").as_deref(), value_in(&text, "WatchDevices").as_deref()], [Some("1"), Some("K\u{fc}che=203.0.113.5")], "{way}");
            assert!(wrong_lines(&text).is_empty(), "{way}");
        }
        // Both sets in one file, and a byte that stands for no letter in most sets.
        assert_eq!(text_of(b"\xc3\xbc \xfc \x81"), "\u{fc} \u{fc} \u{fffd}");
    }

    /// An editor that is writing the file, or a copy that only the administrator can open, does not switch the log off.
    #[test]
    fn settings_that_cannot_be_read_go_on_as_they_were() {
        let folder = std::env::temp_dir().join(format!("hud-settings-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let file = folder.join(SETTINGS);
        let mut last = None;
        let mut logs = || value_in(&settings_now(&file, read_settings(&file), &mut last)?, "Logs");
        assert_eq!(logs(), None);
        std::fs::write(&file, "Logs = 1\n").unwrap();
        assert_eq!(logs().as_deref(), Some("1"));
        std::fs::write(&file, "").unwrap();
        assert_eq!(logs().as_deref(), Some("1"), "empty");
        std::fs::remove_file(&file).unwrap();
        assert_eq!(logs().as_deref(), Some("1"), "gone");
        std::fs::write(&file, "Logs = 0\n").unwrap();
        assert_eq!(logs().as_deref(), Some("0"));
        assert_eq!(settings_now(&folder.join("other"), read_settings(&folder.join("other")), &mut last), None, "another file's");
        std::fs::remove_dir_all(&folder).unwrap();
    }

    /// An editor is in the middle of the file: what stands there so far is not taken for the settings. With the next look it is.
    #[test]
    fn settings_that_are_being_written_wait_for_the_next_look() {
        let folder = std::env::temp_dir().join(format!("hud-written-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let file = folder.join(SETTINGS);
        let mut last = None;
        let mut keep = || value_in(&settings_at(&file, &mut last)?, "LogArchiveFor");
        let ago = |seconds| std::fs::File::options().write(true).open(&file).unwrap().set_modified(std::time::SystemTime::now() - Duration::from_secs(seconds)).unwrap();
        std::fs::write(&file, "LogArchiveFor = 10\n").unwrap();
        assert_eq!(keep().as_deref(), Some("10"), "the first look waits for nothing");
        std::fs::write(&file, "LogArchiveFor = 1").unwrap();
        assert_eq!(keep().as_deref(), Some("10"));
        ago(5);
        assert_eq!(keep().as_deref(), Some("1"));
        // A clock that was put back since is no reason to wait.
        std::fs::write(&file, "LogArchiveFor = 3").unwrap();
        std::fs::File::options().write(true).open(&file).unwrap().set_modified(std::time::SystemTime::now() + Duration::from_secs(900)).unwrap();
        assert_eq!(keep().as_deref(), Some("3"));
        std::fs::remove_dir_all(&folder).unwrap();
    }

    /// The notes come before the settings, also where a name stands in them with nothing after it.
    #[test]
    fn numbers_come_from_the_first_text_that_has_them() {
        let texts = ["LogLooked = 7\nLogArchiveFor =\n".to_string(), "LogArchiveFor = 3\nLogArchiveForUnit = 1\n".to_string()];
        let of = |name| number_in(texts.iter(), name);
        assert_eq!([of("LogLooked"), of("LogArchiveFor"), of("LogArchiveForUnit"), of("Logs")], [Some(7), None, Some(1), None]);
    }

    #[test]
    fn what_is_wrong_with_the_settings_is_said() {
        let file = Path::new("/var/lib/x/settings.conf");
        let said = |text: &str| settings_wrong(file, &Ok(text.to_string()), true).join("\n");
        assert_eq!(said(FIRST_SETTINGS), "");
        assert_eq!(said("Logs = 0\nLogKeep = 3\nLogArchive = 1\nLogNetworkNames = 0\nDriveAlertPercent = 12.5 %\nDriveAlertGB = 20 GB\nAlertHotCelsius = 85,5\nAlertOutMinutes =\n"), "");
        let odd = said("# x\nLogs = yes\n\nweb address\nAlertTokn = tk_secret\nWatchRouter = on\nAlertHotCelsius = hot\n");
        for part in ["Line 2 of", "Logs needs 0 or 1", "Line 4 of", "no equals sign", "Line 5 of", "no setting of that name", "Line 6 of", "WatchRouter needs 0 or 1", "Line 7 of", "AlertHotCelsius needs a number from 30 to 125", "No log is kept."] {
            assert!(odd.contains(part), "{part}: {odd}");
        }
        assert!(!odd.contains("tk_secret") && odd.lines().count() == 6, "{odd}");
        for none in ["WebAddress = 100.64.0.5:8770\n", "Logs =\n", "Logs = 2\n", "Logs = 1\nLogs = yes\n"] {
            assert!(said(none).contains("No log is kept."), "{none}");
        }
        assert!(said("Logs = 1\nWatchInternet = 2\n").contains("WatchInternet needs 0 or 1") && said("Logs = 1\nDriveAlertBoth = 1 %\nLogArchiveForUnit = 2\n").is_empty());
        for name in YES_OR_NO {
            assert!(matches!(value_in(FIRST_SETTINGS, name).as_deref(), Some("0" | "1")), "{name}");
        }
        // A figure that no alert goes by, and a word that switches none off, are told too: the person would wait for it in vain.
        for (line, wrong) in [
            ("BatteryAlertPercent = 500", "BatteryAlertPercent needs a whole number from 0 to 99"),
            ("AlertSilentMinutes = 0", "AlertSilentMinutes needs a whole number from 1 to 999"),
            ("AlertOutMinutes = 2.5", "AlertOutMinutes needs a whole number from 1 to 999"),
            ("AlertHotCelsius = 185", "AlertHotCelsius needs a number from 30 to 125"),
            ("AlertsOff = drive, batery", "no alert of that name. Please correct it. The names are: "),
        ] {
            let said = said(&format!("Logs = 1\n{line}\n"));
            assert!(said.contains(wrong) && said.contains("ine 2 of") && said.lines().count() == 1 && !said.contains("batery"), "{line}: {said}");
        }
        assert_eq!(said("Logs = 1\nBatteryAlertPercent = 0\nAlertHotCelsius = 30,5\nAlertsOff = Drive, unplugged,\nAlertPowerOutSeconds = 999\n"), "");
        // A file that is no settings file at all is not told line by line.
        assert_eq!(said(&"x\n".repeat(5000)).lines().count(), 9);
        let why = |kind: std::io::ErrorKind, last| settings_wrong(file, &Err(kind.into()), last).join("\n");
        let (shut, gone) = (why(std::io::ErrorKind::PermissionDenied, false), why(std::io::ErrorKind::NotFound, true));
        assert!(shut.contains("keeps no log") && !shut.contains("sudo"), "the file of a person's own copy: {shut}");
        let ours = settings_wrong(&Path::new(SYSTEM_HOME).join(SETTINGS), &Err(std::io::ErrorKind::PermissionDenied.into()), false).join("\n");
        assert!(ours.ends_with("to no other account: sudo chown -h taskbar-system-hud /var/lib/taskbar-system-hud/settings.conf") && !ours.contains("chmod"), "{ours}");
        assert!(gone.contains("read last") && gone.ends_with("before that.") && !gone.contains("sudo") && !gone.contains("no log"), "{gone}");
    }

    /// A full disk leaves an empty file, and with it neither a log nor a word on how to have one.
    #[test]
    fn the_first_settings_are_written_where_there_are_none() {
        let home = std::env::temp_dir().join(format!("hud-first-{}", std::process::id()));
        std::fs::create_dir_all(&home).unwrap();
        let file = home.join(SETTINGS);
        for before in [None, Some(""), Some("\n \n"), Some("Logs = 0\n")] {
            let _ = std::fs::remove_file(&file);
            before.map(|text| std::fs::write(&file, text).unwrap());
            first_settings(&home);
            let kept = before.filter(|b| b.contains("Logs")).unwrap_or(FIRST_SETTINGS);
            assert!(std::fs::read_to_string(&file).unwrap() == kept, "{before:?}");
        }
        // One that is there and cannot be read stays: here a folder of that name.
        std::fs::remove_file(&file).unwrap();
        std::fs::create_dir(&file).unwrap();
        first_settings(&home);
        assert!(file.is_dir() && std::fs::read_dir(&home).unwrap().count() == 1);
        std::fs::remove_dir_all(&home).unwrap();
    }
}
