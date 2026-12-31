//! Installs the logger as a systemd service that starts with the computer, under an account of its own that can
//! write only its own folder, and takes it away again.

use super::helper::{self, Parts};
use super::{myself, FIRST_SETTINGS, PROGRAM, SYSTEM_HOME};
use std::io::Write;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::Path;
use std::process::Command;

pub const INSTALL: &str = "--install";
pub const UNINSTALL: &str = "--uninstall";
const UNIT: &str = "/etc/systemd/system/taskbar-system-hud.service";
pub const ACCOUNT: &str = "taskbar-system-hud";
const SERVICE: &str = "taskbar-system-hud.service";

// Not ProtectKernelModules: it hides /lib/modules, where a newer kernel waiting for a restart is seen. The service has
// no rights to load a module anyway, and the filter refuses the calls.
pub const UNIT_TEXT: &str = "\
[Unit]
Description=Taskbar System HUD log
After=network-online.target
Wants=network-online.target

[Service]
User=taskbar-system-hud
Group=taskbar-system-hud
Environment=TASKBAR_SYSTEM_HUD_HOME=/var/lib/taskbar-system-hud
ExecStart=/usr/local/bin/taskbar-system-hud --serve
Restart=on-failure
RestartSec=10
UMask=0022
NoNewPrivileges=yes
ProtectSystem=strict
ReadWritePaths=/var/lib/taskbar-system-hud
ProtectHome=yes
PrivateTmp=yes
PrivateDevices=yes
ProtectKernelTunables=yes
SystemCallFilter=~@module
ProtectKernelLogs=yes
ProtectControlGroups=yes
ProtectClock=yes
ProtectHostname=yes
RestrictAddressFamilies=AF_INET AF_INET6 AF_UNIX
RestrictNamespaces=yes
RestrictRealtime=yes
RestrictSUIDSGID=yes
LockPersonality=yes
MemoryDenyWriteExecute=yes
SystemCallArchitectures=native
CapabilityBoundingSet=
AmbientCapabilities=

[Install]
WantedBy=multi-user.target
";

/// NVIDIA's device files, which its nvidia-smi needs to read the card: /dev/nvidiactl, /dev/nvidia0 and the like.
fn nvidia_devices(dev: &Path) -> Vec<String> {
    let Ok(all) = std::fs::read_dir(dev) else { return Vec::new() };
    let mut found: Vec<String> = all
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n == "nvidiactl" || n.strip_prefix("nvidia").is_some_and(|d| !d.is_empty() && d.chars().all(|c| c.is_ascii_digit())))
        .map(|n| format!("/dev/{n}"))
        .collect();
    found.sort();
    found
}

/// The service's settings. On a computer with an NVIDIA card, the service may open that card's device files and no
/// other device beyond the harmless standard ones, instead of having no devices at all.
fn unit_text(nvidia: &[String]) -> String {
    if nvidia.is_empty() {
        return UNIT_TEXT.to_string();
    }
    let allow: String = nvidia.iter().map(|d| format!("DeviceAllow={d} rw\n")).collect();
    UNIT_TEXT.replace("PrivateDevices=yes\n", &format!("PrivateDevices=no\nDevicePolicy=closed\n{allow}"))
}

/// Where a program of the system is. The person's own path can be without /usr/sbin, as after a plain `su` on Debian.
fn at(program: &str) -> String {
    super::tool::find(program).unwrap_or_else(|| program.to_string())
}

fn run(program: &str, args: &[&str]) -> bool {
    match Command::new(at(program)).args(args).status() {
        Ok(s) if s.success() => true,
        Ok(s) => {
            eprintln!("The command {program} {} failed ({s}).", args.join(" "));
            false
        }
        Err(why) => {
            eprintln!("The command {program} could not be run ({why}).");
            false
        }
    }
}

fn is_root() -> bool {
    unsafe { libc::geteuid() == 0 }
}

/// Written by root, also into a folder of the service's account. So the part is made anew, and a link of its name that is there
/// already is not followed.
fn write_file(path: &str, text: &[u8], mode: u32) -> std::io::Result<()> {
    let part = format!("{path}.part");
    let _ = std::fs::remove_file(&part);
    let mut file = std::fs::OpenOptions::new().write(true).create_new(true).mode(mode).open(&part)?;
    file.write_all(text)?;
    file.set_permissions(std::fs::Permissions::from_mode(mode))?;
    drop(file);
    std::fs::rename(&part, path)
}

/// The account of the service, and a group of the same name, which some systems do not make with an account: openSUSE puts new
/// ones into `users`. `known` is whether the account is there; the group may still be missing then, after a try that failed.
fn make_account(known: bool, run: impl Fn(&str, &[&str]) -> bool) -> bool {
    // With --force, a group that is there already is no failure.
    run("groupadd", &["--force", "--system", ACCOUNT])
        && (known || run("useradd", &["--system", "--gid", ACCOUNT, "--no-create-home", "--home-dir", "/nonexistent", "--shell", "/usr/sbin/nologin", ACCOUNT]))
}

pub fn install() -> i32 {
    if !is_root() {
        eprintln!("Only an administrator can install the program. Use: sudo {} {INSTALL}", myself());
        return 1;
    }
    if !Path::new("/run/systemd/system").exists() {
        eprintln!("The service cannot be installed, because this system does not run systemd. You can run taskbar-system-hud by itself instead.");
        return 1;
    }
    let Ok(me) = std::env::current_exe() else {
        eprintln!("The program was not installed, because it could not find its own file.");
        return 1;
    };
    if me != Path::new(PROGRAM) {
        let copied = std::fs::read(&me).and_then(|bytes| write_file(PROGRAM, &bytes, 0o755));
        if let Err(why) = copied {
            eprintln!("The program was not installed, because it could not be copied to {PROGRAM} ({why}).");
            return 1;
        }
    }
    let known = Command::new("id").arg("-u").arg(ACCOUNT).output().is_ok_and(|o| o.status.success());
    if !make_account(known, run) {
        return 1;
    }
    let logs = format!("{SYSTEM_HOME}/Logs");
    if let Err(why) = std::fs::create_dir_all(&logs) {
        eprintln!("The installation is not complete, because the folder {logs} could not be made ({why}).");
        return 1;
    }
    let _ = std::fs::set_permissions(SYSTEM_HOME, std::fs::Permissions::from_mode(0o755));
    let settings = format!("{SYSTEM_HOME}/settings.conf");
    if !Path::new(&settings).exists() {
        if let Err(why) = write_file(&settings, FIRST_SETTINGS.as_bytes(), 0o644) {
            eprintln!("The installation is not complete, because {settings} could not be written ({why}).");
            return 1;
        }
    }
    // The service writes its log and its own notes; the settings stay the administrator's.
    let owner = format!("{ACCOUNT}:{ACCOUNT}");
    if !run("chown", &[&owner, SYSTEM_HOME]) || !run("chown", &["-R", &owner, &logs]) {
        return 1;
    }
    if let Err(why) = write_file(UNIT, unit_text(&nvidia_devices(Path::new("/dev"))).as_bytes(), 0o644) {
        eprintln!("The installation is not complete, because {UNIT} could not be written ({why}).");
        return 1;
    }
    if !run("systemctl", &["daemon-reload"]) || !run("systemctl", &["enable", SERVICE]) || !run("systemctl", &["restart", SERVICE]) {
        return 1;
    }
    // The helper, if it was added, runs the same program file, so it takes up the new one too.
    if helper_parts().is_some_and(|parts| !add_helper(parts)) {
        return 1;
    }
    println!(
        "Taskbar System HUD is installed and keeping the log in {logs}.\n\
         Its settings are in {settings}. To get a web page, give it an address there.\n\
         To see a report, use: taskbar-system-hud --report"
    );
    0
}

/// What the helper was last added for, as its own service file says.
fn helper_parts() -> Option<Parts> {
    parts_in(&std::fs::read_to_string(helper::UNIT).ok()?)
}

fn parts_in(unit: &str) -> Option<Parts> {
    let words = unit.lines().find_map(|l| l.strip_prefix("ExecStart=")?.split_once(helper::RUN).map(|w| w.1))?;
    Parts::read(words.split_whitespace())
}

fn add_helper(parts: Parts) -> bool {
    if let Err(why) = write_file(helper::UNIT, helper::unit_text(parts).as_bytes(), 0o644) {
        eprintln!("The helper was not set up, because {} could not be written ({why}).", helper::UNIT);
        return false;
    }
    run("systemctl", &["daemon-reload"]) && run("systemctl", &["enable", helper::SERVICE]) && run("systemctl", &["restart", helper::SERVICE])
}

/// Whether a service still runs, or is on its way up or down. Without an answer it may.
fn still_runs(service: &str) -> bool {
    let state = || super::tool::ask("systemctl", &["show", "--property=ActiveState", service], "", std::time::Duration::from_secs(10));
    Path::new("/run/systemd/system").exists() && !state().is_some_and(|(_, out)| matches!(String::from_utf8_lossy(&out).trim(), "ActiveState=inactive" | "ActiveState=failed"))
}

/// Stops a service and deletes its file, or says what is left of it. While it still runs, its file stays, so that the next
/// try finds what to stop.
fn take_away(service: &str, unit: &Path, run: impl Fn(&str, &[&str]) -> bool, still_runs: impl Fn(&str) -> bool) -> Option<String> {
    if !unit.exists() && !still_runs(service) {
        return None;
    }
    // Without its file, a service that runs cannot be disabled, and is stopped all the same.
    if !run("systemctl", &["disable", "--now", service]) && still_runs(service) {
        let _ = run("systemctl", &["stop", service]);
    }
    if still_runs(service) {
        return Some(format!("The service {service} may still run, because systemd did not confirm that it has stopped."));
    }
    let left = delete(unit);
    let _ = run("systemctl", &["daemon-reload"]);
    left
}

/// Deletes a file, or says why it is still there.
fn delete(file: &Path) -> Option<String> {
    let why = std::fs::remove_file(file).err()?;
    (why.kind() != std::io::ErrorKind::NotFound).then(|| format!("The file {} could not be deleted ({why}).", file.display()))
}

const TRY_AGAIN: &str = "Do this:\n1. Use the same command again.\n2. If that does not help, restart the computer and use the command once more.";

fn remove_helper() -> Option<String> {
    take_away(helper::SERVICE, Path::new(helper::UNIT), run, still_runs)
}

/// The file that the Releases page has for this kind of processor.
pub fn download(arch: &str) -> &'static str {
    if arch == "aarch64" {
        "taskbar-system-hud-linux-arm64"
    } else {
        "taskbar-system-hud-linux-x64"
    }
}

/// Adds the helper for what the person names, or takes it away.
pub fn helper(words: &[String]) -> i32 {
    let Some(parts) = Parts::read(words.iter().map(String::as_str)) else {
        eprintln!("Please say what the helper is for. After {0}, write disks, containers or power, or several of them with commas between, such as {0} disks,power. To remove the helper, use {0} none.", helper::CHOOSE);
        return 2;
    };
    if !is_root() {
        eprintln!("Only an administrator can add or remove the helper. Use: sudo {} {} {}", myself(), helper::CHOOSE, words.join(" "));
        return 1;
    }
    if parts == Parts::default() {
        if let Some(left) = remove_helper() {
            eprintln!("The helper is not completely removed. {left} {TRY_AGAIN}");
            return 1;
        }
        println!("The helper is removed.");
        return 0;
    }
    if !Path::new(UNIT).exists() || !Path::new(PROGRAM).exists() {
        eprintln!("The helper needs Taskbar System HUD to be installed first. Use: sudo {} {INSTALL}", myself());
        return 1;
    }
    if !add_helper(parts) {
        return 1;
    }
    if parts.disks && super::tool::find("smartctl").is_none() {
        println!("The helper is added, but it cannot read the health of the disks until smartctl is installed. Please install the package smartmontools.");
    } else {
        println!("The helper is added. Its first readings show within a minute or two.");
    }
    if parts.power && super::power::Energy::open(Path::new(super::power::COUNTERS)).is_none() {
        println!("The power that the processor uses cannot be read, because this computer's processor has no energy counters.");
    }
    if parts.containers && !helper::SOCKETS.iter().any(|s| Path::new(s).exists()) {
        println!(
            "The helper finds no containers yet, because neither Docker nor Podman answers here. If you use Podman, \
             turn on its socket with:\n\
               sudo systemctl enable --now podman.socket"
        );
    }
    0
}

pub fn uninstall(delete_logs: bool) -> i32 {
    if !is_root() {
        eprintln!("Only an administrator can uninstall the program. Use: sudo {} {UNINSTALL}{}", myself(), if delete_logs { " --delete-logs" } else { "" });
        return 1;
    }
    let mut left: Vec<String> = remove_helper().into_iter().chain(take_away(SERVICE, Path::new(UNIT), run, still_runs)).collect();
    // What still runs needs its program, and would write the log anew.
    if left.is_empty() {
        left.extend(delete(Path::new(PROGRAM)));
    }
    if !left.is_empty() {
        eprintln!("Taskbar System HUD is not completely removed. {} The log and the settings were not deleted. {TRY_AGAIN}", left.join(" "));
        return 1;
    }
    if delete_logs {
        let left = std::fs::remove_dir_all(SYSTEM_HOME).err().filter(|_| Path::new(SYSTEM_HOME).exists());
        let _ = run("userdel", &[ACCOUNT]);
        // On most systems the group went with the account, and groupdel then complains that there is none.
        let _ = Command::new(at("groupdel")).arg(ACCOUNT).stderr(std::process::Stdio::null()).status();
        if let Some(why) = left {
            eprintln!("Taskbar System HUD is removed, but the folder {SYSTEM_HOME} could not be deleted completely ({why}). Parts of the log and the settings may still be in it. To delete it, use: sudo rm -r {SYSTEM_HOME}");
            return 1;
        }
        println!("Taskbar System HUD, its log and its settings are removed.");
    } else {
        println!("Taskbar System HUD is removed. Its log and settings are kept in {SYSTEM_HOME}.");
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A link that waits under the name of the part is replaced, and what it leads to stays as it is.
    #[test]
    fn no_link_is_followed() {
        let folder = std::env::temp_dir().join(format!("hud-link-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let (file, other) = (folder.join("settings.conf"), folder.join("other"));
        std::fs::write(&other, "theirs").unwrap();
        std::os::unix::fs::symlink(&other, folder.join("settings.conf.part")).unwrap();
        write_file(file.to_str().unwrap(), b"ours", 0o644).unwrap();
        assert_eq!((std::fs::read(&file).unwrap(), std::fs::read(&other).unwrap()), (b"ours".to_vec(), b"theirs".to_vec()));
        assert_eq!(std::fs::symlink_metadata(&file).unwrap().permissions().mode() & 0o7777, 0o644);
        std::fs::remove_dir_all(&folder).unwrap();
    }

    /// The folder and the service need a group of the account's name, also where the system makes none with an account, and
    /// where a try before this one left the account without it.
    #[test]
    fn the_account_has_a_group_of_its_name() {
        use std::cell::RefCell;
        for (makes_groups, known) in [(true, false), (false, false), (true, true), (false, true)] {
            let (groups, account) = (RefCell::new(Vec::new()), RefCell::new(known.then(|| "users".to_string())));
            let system = |program: &str, words: &[&str]| {
                assert_eq!(words.last(), Some(&ACCOUNT));
                match program {
                    "groupadd" => {
                        assert!(words.contains(&"--force") && words.contains(&"--system"));
                        groups.borrow_mut().push(ACCOUNT.to_string());
                    }
                    "useradd" => {
                        assert!(words.contains(&"--system") && account.borrow().is_none());
                        let named = words.iter().position(|w| *w == "--gid").map(|at| words[at + 1].to_string());
                        if named.as_ref().is_some_and(|g| !groups.borrow().contains(g)) {
                            return false;
                        }
                        if named.is_none() && makes_groups {
                            groups.borrow_mut().push(ACCOUNT.to_string());
                        }
                        *account.borrow_mut() = Some(named.unwrap_or_else(|| if makes_groups { ACCOUNT } else { "users" }.into()));
                    }
                    other => panic!("{other}"),
                }
                true
            };
            assert!(make_account(known, system));
            assert_eq!(*groups.borrow(), [ACCOUNT], "{makes_groups} {known}");
            assert_eq!(account.borrow().as_deref(), Some(if known { "users" } else { ACCOUNT }), "{makes_groups} {known}");
        }
        assert!(!make_account(false, |program, _| program != "groupadd") && !make_account(false, |program, _| program != "useradd"));
    }

    /// Every program that the setup runs is found without the person's own path.
    #[test]
    fn the_systems_programs_are_found_without_a_path() {
        for program in ["groupadd", "useradd", "userdel", "groupdel", "chown", "systemctl"] {
            assert!(at(program).starts_with('/'), "{program}");
        }
        assert_eq!(at("no-such-program"), "no-such-program");
    }

    #[test]
    fn the_download_is_named_for_the_processor() {
        assert_eq!(download("aarch64"), "taskbar-system-hud-linux-arm64");
        assert_eq!(download("x86_64"), "taskbar-system-hud-linux-x64");
        // The help names the same file, and has nothing left to fill in.
        let help = crate::linux::help();
        assert!(help.contains(&format!("sudo ./{} --install", download(std::env::consts::ARCH))) && !help.contains(['{', '}']), "{help}");
        assert!(download(std::env::consts::ARCH).ends_with(if cfg!(target_arch = "aarch64") { "arm64" } else { "x64" }));
    }

    /// An update adds the helper again for what it was added for before.
    #[test]
    fn the_helpers_choice_outlives_an_update() {
        for parts in [Parts { disks: true, ..Default::default() }, Parts { disks: true, containers: true, power: true }, Parts { power: true, ..Default::default() }] {
            assert_eq!(parts_in(&helper::unit_text(parts)), Some(parts));
        }
        assert_eq!(parts_in(UNIT_TEXT), None);
    }

    #[test]
    fn an_nvidia_card_opens_only_its_own_devices() {
        assert_eq!(unit_text(&[]), UNIT_TEXT);
        let root = std::env::temp_dir().join(format!("hud-dev-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        for n in ["nvidiactl", "nvidia0", "nvidia1", "nvidia-uvm", "null", "nvidiax"] {
            std::fs::write(root.join(n), "").unwrap();
        }
        let found = nvidia_devices(&root);
        let _ = std::fs::remove_dir_all(&root);
        assert_eq!(found, ["/dev/nvidia0", "/dev/nvidia1", "/dev/nvidiactl"]);
        let text = unit_text(&found);
        assert!(!text.contains("PrivateDevices=yes"));
        assert!(text.contains("PrivateDevices=no\nDevicePolicy=closed\nDeviceAllow=/dev/nvidia0 rw\nDeviceAllow=/dev/nvidia1 rw\nDeviceAllow=/dev/nvidiactl rw\n"));
        assert!(text.contains("ProtectSystem=strict") && text.contains("NoNewPrivileges=yes"));
    }

    /// A service that cannot be stopped keeps its file, so that the next try can stop it, and nobody is told that it is gone.
    #[test]
    fn what_still_runs_is_not_said_to_be_removed() {
        use std::cell::RefCell;
        let unit = std::env::temp_dir().join(format!("hud-unit-{}.service", std::process::id()));
        // What systemd can do: disable and stop in one, stop alone, or neither.
        let away = |disables: bool, stops: bool, runs_before: bool, file: bool| {
            let _ = std::fs::remove_file(&unit);
            if file {
                std::fs::write(&unit, "x").unwrap();
            }
            let (runs, asked) = (RefCell::new(runs_before), RefCell::new(Vec::new()));
            let system = |program: &str, words: &[&str]| {
                assert_eq!(program, "systemctl");
                asked.borrow_mut().push(words[0].to_string());
                let done = match words[0] {
                    "disable" => disables && unit.exists(),
                    "stop" => stops,
                    _ => return true,
                };
                *runs.borrow_mut() &= !done;
                done
            };
            let left = take_away("x.service", &unit, system, |_| *runs.borrow());
            (left, unit.exists(), asked.into_inner().join(" "))
        };
        assert_eq!(away(true, true, true, true), (None, false, "disable daemon-reload".into()));
        assert_eq!(away(false, true, true, true), (None, false, "disable stop daemon-reload".into()));
        assert_eq!(away(false, true, true, false), (None, false, "disable stop daemon-reload".into()), "an older version deleted its file");
        assert_eq!(away(true, true, false, false), (None, false, String::new()), "never added");
        let (left, file, _) = away(false, false, true, true);
        assert!(file && left.is_some_and(|l| l.contains("x.service") && l.contains("may still run")));
        let _ = std::fs::remove_file(&unit);
        // A file that cannot be deleted is named: here a folder.
        std::fs::create_dir_all(&unit).unwrap();
        assert!(delete(&unit).is_some_and(|l| l.contains("could not be deleted")));
        std::fs::remove_dir(&unit).unwrap();
        assert_eq!(delete(&unit), None);
    }
}
