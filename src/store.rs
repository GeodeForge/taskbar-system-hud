//! The copy from the Microsoft Store. Windows installs, updates and removes it, keeps its choices and its log apart from
//! those of the download, and starts it at sign-in by a task named in the package.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use windows::core::{h, w, PWSTR};
use windows::ApplicationModel::Activation::ActivationKind;
use windows::ApplicationModel::{AppInstance, StartupTask, StartupTaskState};
use windows::Storage::ApplicationData;
use windows::Win32::Foundation::{ERROR_SUCCESS, WIN32_ERROR};
use windows::Win32::Storage::Packaging::Appx::{GetCurrentPackageFullName, GetCurrentPackagePath};
use windows::Win32::System::Recovery::{RegisterApplicationRestart, RESTART_NO_CRASH, RESTART_NO_HANG, RESTART_NO_REBOOT};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

/// Whether this copy came as a package. It stays the same as long as the program runs.
pub fn packaged() -> bool {
    static KNOWN: OnceLock<bool> = OnceLock::new();
    *KNOWN.get_or_init(|| {
        let name = said(|size, text| unsafe { GetCurrentPackageFullName(size, text) });
        let folder = said(|size, text| unsafe { GetCurrentPackagePath(size, text) });
        std::env::current_exe().is_ok_and(|program| holds(name.as_deref(), folder.as_deref(), &program))
    })
}

/// What Windows says of the package that this program runs in; none where it runs in no package.
fn said(ask: impl Fn(&mut u32, Option<PWSTR>) -> WIN32_ERROR) -> Option<String> {
    let mut text = [0u16; 1024];
    let mut size = text.len() as u32;
    let answer = ask(&mut size, Some(PWSTR(text.as_mut_ptr())));
    (answer == ERROR_SUCCESS).then(|| String::from_utf16_lossy(&text[..(size as usize).saturating_sub(1)]))
}

/// Whether the package holds the program. A program that a packaged app starts can run in that app's package: Windows Settings
/// does so with an uninstall, and the download then took itself for the copy from the Store and opened the meters
/// instead. A package's folder has the package's full name, also on another drive.
fn holds(name: Option<&str>, folder: Option<&str>, program: &Path) -> bool {
    let parts = |path: &Path| path.components().map(|c| c.as_os_str().to_string_lossy().to_lowercase()).collect::<Vec<_>>();
    let program = parts(program);
    let within = |folder: &str| {
        let folder = parts(Path::new(folder));
        !folder.is_empty() && program.starts_with(&folder)
    };
    name.is_some_and(|n| !n.is_empty() && program.contains(&n.to_lowercase())) || folder.is_some_and(within)
}

/// Asks Windows to open the meters again once it has closed them to update them, and at no other time.
pub fn come_back_after_an_update() {
    let _ = unsafe { RegisterApplicationRestart(None, RESTART_NO_CRASH | RESTART_NO_HANG | RESTART_NO_REBOOT) };
}

fn task() -> windows::core::Result<StartupTask> {
    StartupTask::GetAsync(h!("TaskbarSystemHud"))?.join()
}

fn on(state: StartupTaskState) -> bool {
    state == StartupTaskState::Enabled || state == StartupTaskState::EnabledByPolicy
}

/// Whether Windows started this copy at sign-in, and not a person.
pub fn started_at_sign_in() -> bool {
    packaged() && AppInstance::GetActivatedEventArgs().and_then(|how| how.Kind()).is_ok_and(|kind| kind == ActivationKind::StartupTask)
}

pub fn starts_with_windows() -> bool {
    task().and_then(|t| t.State()).is_ok_and(on)
}

/// Windows does not let a program switch itself on again once the person has switched it off in Settings, so that
/// page is opened instead.
pub fn set_starts_with_windows(wanted: bool) -> bool {
    let Ok(task) = task() else { return false };
    if !wanted {
        return task.Disable().is_ok();
    }
    match task.RequestEnableAsync().and_then(|asked| asked.join()) {
        Ok(StartupTaskState::DisabledByUser) => unsafe {
            ShellExecuteW(None, w!("open"), w!("ms-settings:startupapps"), None, None, SW_SHOWNORMAL).0 as usize > 32
        },
        Ok(state) => on(state),
        Err(_) => false,
    }
}

/// The package's own place under AppData\Local, by the name that other programs, such as Explorer, know it by.
pub fn local_folder() -> Option<PathBuf> {
    let folder = ApplicationData::Current().ok()?.LocalCacheFolder().ok()?.Path().ok()?;
    Some(PathBuf::from(folder.to_os_string()).join("Local"))
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_program_that_is_not_in_a_package_is_not_taken_for_one() {
        assert!(!super::packaged());
    }

    /// Seen once: Uninstall in Windows Settings opened the meters, because Settings had started the program in its own package.
    #[test]
    fn a_program_in_another_programs_package_is_not_the_copy_from_the_store() {
        let holds = |name, folder, program: &str| super::holds(name, folder, std::path::Path::new(program));
        let download = r"C:\Users\Someone\AppData\Local\Programs\Taskbar System HUD\taskbar-system-hud.exe";
        let settings = "windows.immersivecontrolpanel_10.0.8.1000_neutral_neutral_cw5n1h2txyewy";
        assert!(!holds(Some(settings), Some(r"C:\Windows\ImmersiveControlPanel"), download));
        assert!(!holds(None, None, download), "in no package");
        assert!(!holds(Some(""), Some(""), download), "Windows says nothing");
        assert!(!holds(None, Some(r"C:\Users\Someone\AppData\Local\Programs\Taskbar"), download), "half a folder's name");
        let ours = "Example.TaskbarSystemHUD_1.2.0.0_x64__abcdefghjkmnp";
        let folder = format!(r"C:\Program Files\WindowsApps\{ours}");
        assert!(holds(Some(ours), Some(&folder), &format!(r"{folder}\taskbar-system-hud.exe")));
        assert!(holds(Some(ours), Some(&folder), &format!(r"D:\WindowsApps\{}\taskbar-system-hud.exe", ours.to_uppercase())), "moved to another drive");
        assert!(holds(Some(ours), Some(r"C:\Trial\layout"), r"c:\trial\LAYOUT\taskbar-system-hud.exe"), "a trial from a folder");
    }
}
