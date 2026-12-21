//! The copy from the Microsoft Store. Windows installs, updates and removes it, keeps its choices and its log apart from
//! those of the download, and starts it at sign-in by a task named in the package.

use std::path::PathBuf;
use std::sync::OnceLock;
use windows::core::{h, w};
use windows::ApplicationModel::Activation::ActivationKind;
use windows::ApplicationModel::{AppInstance, StartupTask, StartupTaskState};
use windows::Storage::ApplicationData;
use windows::Win32::Foundation::APPMODEL_ERROR_NO_PACKAGE;
use windows::Win32::Storage::Packaging::Appx::GetCurrentPackageFullName;
use windows::Win32::System::Recovery::{RegisterApplicationRestart, RESTART_NO_CRASH, RESTART_NO_HANG, RESTART_NO_REBOOT};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

/// Whether this copy came as a package. It stays the same as long as the program runs.
pub fn packaged() -> bool {
    static KNOWN: OnceLock<bool> = OnceLock::new();
    *KNOWN.get_or_init(|| unsafe { GetCurrentPackageFullName(&mut 0, None) != APPMODEL_ERROR_NO_PACKAGE })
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
}
