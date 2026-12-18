//! Installs the logger as a systemd service that starts with the computer, under an account of its own that can
//! write only its own folder, and takes it away again.

use super::{FIRST_SETTINGS, SYSTEM_HOME};
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::Command;

pub const INSTALL: &str = "--install";
pub const UNINSTALL: &str = "--uninstall";
const PROGRAM: &str = "/usr/local/bin/taskbar-system-hud";
const UNIT: &str = "/etc/systemd/system/taskbar-system-hud.service";
const ACCOUNT: &str = "taskbar-system-hud";
const SERVICE: &str = "taskbar-system-hud.service";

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
ProtectKernelModules=yes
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

fn run(program: &str, args: &[&str]) -> bool {
    match Command::new(program).args(args).status() {
        Ok(s) if s.success() => true,
        Ok(s) => {
            eprintln!("{program} {} ended with {s}.", args.join(" "));
            false
        }
        Err(why) => {
            eprintln!("Could not run {program}: {why}.");
            false
        }
    }
}

fn is_root() -> bool {
    unsafe { libc::geteuid() == 0 }
}

fn write_file(path: &str, text: &[u8], mode: u32) -> std::io::Result<()> {
    let part = format!("{path}.part");
    std::fs::write(&part, text)?;
    std::fs::set_permissions(&part, std::fs::Permissions::from_mode(mode))?;
    std::fs::rename(&part, path)
}

pub fn install() -> i32 {
    if !is_root() {
        eprintln!("Installing needs the administrator: run it again with sudo in front.");
        return 1;
    }
    if !Path::new("/run/systemd/system").exists() {
        eprintln!("This system does not run systemd, so the service cannot be installed. Run taskbar-system-hud by itself instead.");
        return 1;
    }
    let Ok(me) = std::env::current_exe() else {
        eprintln!("Could not find this program's own file.");
        return 1;
    };
    if me != Path::new(PROGRAM) {
        let copied = std::fs::read(&me).and_then(|bytes| write_file(PROGRAM, &bytes, 0o755));
        if let Err(why) = copied {
            eprintln!("Could not copy the program to {PROGRAM}: {why}.");
            return 1;
        }
    }
    let known = Command::new("id").arg("-u").arg(ACCOUNT).output().is_ok_and(|o| o.status.success());
    if !known
        && !run("useradd", &["--system", "--no-create-home", "--home-dir", "/nonexistent", "--shell", "/usr/sbin/nologin", ACCOUNT])
    {
        return 1;
    }
    let logs = format!("{SYSTEM_HOME}/Logs");
    if let Err(why) = std::fs::create_dir_all(&logs) {
        eprintln!("Could not make {logs}: {why}.");
        return 1;
    }
    let _ = std::fs::set_permissions(SYSTEM_HOME, std::fs::Permissions::from_mode(0o755));
    let settings = format!("{SYSTEM_HOME}/settings.conf");
    if !Path::new(&settings).exists() {
        if let Err(why) = write_file(&settings, FIRST_SETTINGS.as_bytes(), 0o644) {
            eprintln!("Could not write {settings}: {why}.");
            return 1;
        }
    }
    // The service writes its log and its own notes; the settings stay the administrator's.
    let owner = format!("{ACCOUNT}:{ACCOUNT}");
    if !run("chown", &[&owner, SYSTEM_HOME]) || !run("chown", &["-R", &owner, &logs]) {
        return 1;
    }
    if let Err(why) = write_file(UNIT, unit_text(&nvidia_devices(Path::new("/dev"))).as_bytes(), 0o644) {
        eprintln!("Could not write {UNIT}: {why}.");
        return 1;
    }
    if !run("systemctl", &["daemon-reload"]) || !run("systemctl", &["enable", SERVICE]) || !run("systemctl", &["restart", SERVICE]) {
        return 1;
    }
    println!(
        "Taskbar System HUD is installed and keeping the log in {logs}.\n\
         Its settings are in {settings}; the web page is off until you give it an address there.\n\
         A report: taskbar-system-hud --report"
    );
    0
}

pub fn uninstall(delete_logs: bool) -> i32 {
    if !is_root() {
        eprintln!("Uninstalling needs the administrator: run it again with sudo in front.");
        return 1;
    }
    if Path::new(UNIT).exists() {
        let _ = run("systemctl", &["disable", "--now", SERVICE]);
        let _ = std::fs::remove_file(UNIT);
        let _ = run("systemctl", &["daemon-reload"]);
    }
    let _ = std::fs::remove_file(PROGRAM);
    if delete_logs {
        let _ = std::fs::remove_dir_all(SYSTEM_HOME);
        let _ = run("userdel", &[ACCOUNT]);
        println!("Taskbar System HUD and its logs are removed.");
    } else {
        println!("Taskbar System HUD is removed. Its logs and settings are kept in {SYSTEM_HOME}.");
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
