use crate::own::Image;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use windows::core::{w, Interface, GUID, HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Registry::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const INSTALL: &str = "--install";
const UNINSTALL: &str = "--uninstall";
const FOLDER: &str = "Taskbar System HUD";
const FILE: &str = "taskbar-system-hud.exe";
const FRESH: &str = "taskbar-system-hud.new";
const APPS_KEY: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\TaskbarSystemHUD");
const CLOSING: Duration = Duration::from_secs(10);

const NEW: &str = "Install Taskbar System HUD?\n\n\
    Yes: the meters are installed for your Windows account, start now, and start each time you sign in. \
    You can remove them in Settings, under Apps.\n\n\
    No: the meters open this once and nothing is installed.";
const NOT_INSTALLED: &str = "Taskbar System HUD could not be installed. If the meters are open, close them and try again.";
const NOT_OPENED: &str = "Taskbar System HUD is installed, but Windows did not open it. You can try it from the Start menu.";
const SERVICE_STAYS: &str = "The Intel CPU temperature service is still there, because removing it needs approval. \
    Do you want to remove the meters without it?\n\n\
    Yes: the meters are removed and the service stays. It serves everyone who uses this computer, \
    so this is the right choice if somebody else still wants it.\n\n\
    No: nothing is removed, and you can try again.";
const NOT_GONE: &str = "Taskbar System HUD could not be closed, so it was not removed. Close the meters and try again.";

pub enum Next {
    ShowMeters,
    Finished,
}

/// Decides what this start of the program is for: installing, removing or showing the meters.
pub fn begin() -> Next {
    match std::env::args().nth(1).as_deref() {
        Some(INSTALL) => finish(install()),
        Some(UNINSTALL) => finish(uninstall()),
        _ => offer(),
    }
}

fn finish(done: Result<(), &'static str>) -> Next {
    if let Err(why) = done {
        ask(why, MB_ICONWARNING);
    }
    Next::Finished
}

fn offer() -> Next {
    let (Ok(here), Some(installed)) = (std::env::current_exe(), installed_path()) else { return Next::ShowMeters };
    if same(&here, &installed) || crate::starts_with_windows() || running().is_some_and(|r| same(&r.path, &here)) {
        return Next::ShowMeters;
    }
    let before = installed_version();
    if before.is_none() || !installed.exists() {
        return match ask(NEW, MB_YESNOCANCEL | MB_ICONQUESTION) {
            IDYES => finish(install()),
            IDNO => Next::ShowMeters,
            _ => Next::Finished,
        };
    }
    if std::fs::read(&here).ok() != std::fs::read(&installed).ok() {
        match ask(&replace_question(&before.unwrap_or_default()), MB_YESNOCANCEL | MB_ICONQUESTION) {
            IDYES => return finish(install()),
            IDNO => {}
            _ => return Next::Finished,
        }
    }
    // Opens the meters, or their menu if they are already there.
    let _ = open(&installed);
    Next::Finished
}

fn replace_question(before: &str) -> String {
    format!(
        "Taskbar System HUD {before} is already installed. Do you want to replace it with this one, {}?\n\n\
         Yes: it is replaced, and your choices are kept.\n\n\
         No: the installed one opens and nothing is changed.",
        env!("CARGO_PKG_VERSION")
    )
}

/// Starts the installed program from its own folder, so that it does not keep the download's folder in use.
fn open(installed: &Path) -> Option<()> {
    std::process::Command::new(installed).current_dir(installed.parent()?).spawn().ok().map(|_| ())
}

/// The version in the list of installed apps. An uninstall takes it away first, so a program file without it is
/// only a leftover.
fn installed_version() -> Option<String> {
    let mut text = [0u16; 64];
    let mut size = size_of_val(&text) as u32;
    let into = text.as_mut_ptr() as *mut _;
    unsafe {
        RegGetValueW(HKEY_CURRENT_USER, APPS_KEY, w!("DisplayVersion"), RRF_RT_REG_SZ, None, Some(into), Some(&mut size))
    }
    .is_ok()
    .then(|| String::from_utf16_lossy(&text).trim_end_matches('\0').to_string())
}

fn ask(text: &str, kind: MESSAGEBOX_STYLE) -> MESSAGEBOX_RESULT {
    unsafe { MessageBoxW(None, &HSTRING::from(text), w!("Taskbar System HUD"), kind | MB_SETFOREGROUND) }
}

pub fn is_installed() -> bool {
    std::env::current_exe().ok().zip(installed_path()).is_some_and(|(here, there)| same(&here, &there))
}

/// Used by the menu of a copy that is not installed. It runs on its own, because it closes the meters.
/// The file is held until it has been started, so that nobody can put another one in its place.
pub fn install_this() {
    let started = Image::hold().and_then(|held| std::process::Command::new(held.path()?).arg(INSTALL).spawn().ok());
    if started.is_none() {
        std::thread::spawn(|| ask(NOT_INSTALLED, MB_ICONWARNING));
    }
}

fn same(a: &Path, b: &Path) -> bool {
    a.as_os_str().to_string_lossy().to_lowercase() == b.as_os_str().to_string_lossy().to_lowercase()
}

pub fn known_folder(id: &GUID) -> Option<PathBuf> {
    unsafe {
        let found = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).ok()?;
        let path = found.to_string().ok();
        CoTaskMemFree(Some(found.0 as *const _));
        path.map(PathBuf::from)
    }
}

fn installed_path() -> Option<PathBuf> {
    Some(known_folder(&FOLDERID_LocalAppData)?.join("Programs").join(FOLDER).join(FILE))
}

fn shortcut_path() -> Option<PathBuf> {
    Some(known_folder(&FOLDERID_Programs)?.join("Taskbar System HUD.lnk"))
}

struct Running {
    path: PathBuf,
    window: HWND,
    process: HANDLE,
}

impl Drop for Running {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.process);
        }
    }
}

fn running() -> Option<Running> {
    unsafe {
        let window = FindWindowExW(Some(crate::taskbar()?), None, crate::WIDGET_CLASS, None).ok()?;
        let mut id = 0;
        GetWindowThreadProcessId(window, Some(&mut id));
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE, false, id).ok()?;
        let mut running = Running { path: PathBuf::new(), window, process };
        let mut name = [0u16; 1024];
        let mut length = name.len() as u32;
        QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, PWSTR(name.as_mut_ptr()), &mut length).ok()?;
        running.path = String::from_utf16_lossy(&name[..length as usize]).into();
        Some(running)
    }
}

/// Asks the meters to close, as their own menu does, and waits until they are gone.
fn close_meters() -> bool {
    let began = Instant::now();
    while meters_open() {
        if began.elapsed() > CLOSING {
            return false;
        }
        // They may be open without a place on the taskbar, for example while Windows restarts it.
        match running() {
            Some(meters) => unsafe {
                let _ = PostMessageW(Some(meters.window), WM_CLOSE, WPARAM(0), LPARAM(0));
                WaitForSingleObject(meters.process, 2000);
            },
            None => std::thread::sleep(Duration::from_millis(250)),
        }
    }
    true
}

fn meters_open() -> bool {
    unsafe {
        match OpenMutexW(SYNCHRONIZATION_SYNCHRONIZE, false, crate::ONLY_ONE) {
            Ok(mutex) => {
                let _ = CloseHandle(mutex);
                true
            }
            Err(why) => why.code() != ERROR_FILE_NOT_FOUND.to_hresult(),
        }
    }
}

fn install() -> Result<(), &'static str> {
    let path = installed_path().ok_or(NOT_INSTALLED)?;
    let first = installed_version().is_none() || !path.exists();
    let bytes = Image::hold().and_then(|mut i| i.bytes()).ok_or(NOT_INSTALLED)?;
    if !close_meters() {
        return Err(NOT_INSTALLED);
    }
    if put(&path, &bytes).is_none() {
        // What was there before is still whole, so it is opened again.
        let _ = open(&path);
        return Err(NOT_INSTALLED);
    }
    // A first install starts with Windows. A new version keeps what the person chose.
    if first || (crate::saved_startup_command().is_some() && !crate::switched_off_in_windows()) {
        crate::set_starts_with_windows_at(&path);
    }
    list_in_settings(&path, bytes.len());
    make_shortcut(&path);
    open(&path).ok_or(NOT_OPENED)
}

fn put(path: &Path, bytes: &[u8]) -> Option<()> {
    let folder = path.parent()?;
    std::fs::create_dir_all(folder).ok()?;
    let fresh = folder.join(FRESH);
    let done = std::fs::write(&fresh, bytes).and_then(|_| std::fs::rename(&fresh, path));
    if done.is_err() {
        let _ = std::fs::remove_file(&fresh);
    }
    done.ok()
}

fn list_in_settings(path: &Path, size: usize) {
    let text = |name: PCWSTR, value: &str| {
        let value: Vec<u16> = value.encode_utf16().chain([0]).collect();
        let bytes = (value.len() * 2) as u32;
        unsafe {
            let _ = RegSetKeyValueW(HKEY_CURRENT_USER, APPS_KEY, name, REG_SZ.0, Some(value.as_ptr() as *const _), bytes);
        }
    };
    let number = |name: PCWSTR, value: u32| unsafe {
        let _ = RegSetKeyValueW(HKEY_CURRENT_USER, APPS_KEY, name, REG_DWORD.0, Some(&raw const value as *const _), 4);
    };
    let exe = path.display().to_string();
    text(w!("DisplayName"), "Taskbar System HUD");
    text(w!("DisplayVersion"), env!("CARGO_PKG_VERSION"));
    text(w!("Publisher"), "GeodeForge");
    text(w!("DisplayIcon"), &exe);
    text(w!("InstallLocation"), &path.parent().unwrap_or(path).display().to_string());
    text(w!("UninstallString"), &format!("\"{exe}\" {UNINSTALL}"));
    text(w!("URLInfoAbout"), "https://github.com/GeodeForge/taskbar-system-hud");
    number(w!("EstimatedSize"), (size / 1024) as u32);
    number(w!("NoModify"), 1);
    number(w!("NoRepair"), 1);
}

fn make_shortcut(path: &Path) -> Option<()> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        link.SetPath(&HSTRING::from(path.as_os_str())).ok()?;
        link.SetWorkingDirectory(&HSTRING::from(path.parent()?.as_os_str())).ok()?;
        link.SetDescription(w!("CPU, RAM, GPU and network meters on the taskbar")).ok()?;
        link.cast::<IPersistFile>().ok()?.Save(&HSTRING::from(shortcut_path()?.as_os_str()), true).ok()
    }
}

fn uninstall() -> Result<(), &'static str> {
    // First, while the program that can do it is still here.
    if crate::helper::added() && !crate::helper::remove_and_wait() {
        if ask(SERVICE_STAYS, MB_YESNO | MB_ICONQUESTION) != IDYES {
            return Ok(());
        }
    }
    if !close_meters() {
        return Err(NOT_GONE);
    }
    if let Some(path) = installed_path() {
        crate::forget_startup_of(&path);
    }
    if let Some(shortcut) = shortcut_path() {
        let _ = std::fs::remove_file(shortcut);
    }
    unsafe {
        let _ = RegDeleteKeyW(HKEY_CURRENT_USER, crate::OWN_KEY);
        let _ = RegDeleteKeyW(HKEY_CURRENT_USER, APPS_KEY);
    }
    if is_installed() {
        delete_when_closed();
    }
    Ok(())
}

/// A program cannot delete its own file while it runs, so Windows' command prompt does it just afterwards.
/// It works inside the installed folder and names only this program's files, so no path has to be written out, and
/// the folder goes only if nothing else is in it.
fn delete_when_closed() {
    if let Some(folder) = installed_path().as_deref().and_then(Path::parent) {
        delete_soon(folder);
    }
}

fn delete_soon(folder: &Path) {
    let Some(system) = known_folder(&FOLDERID_System) else { return };
    let wait = "(for /l %i in (1,1,60) do @if exist taskbar-system-hud.exe \
        (del /f /q taskbar-system-hud.exe >nul 2>&1 & if exist taskbar-system-hud.exe ping -n 2 127.0.0.1 >nul))";
    let _ = std::process::Command::new(system.join("cmd.exe"))
        .raw_arg(format!("/d /c \"{wait} & cd .. & rd \"{FOLDER}\"\""))
        .env("PATH", &system)
        .current_dir(folder)
        .creation_flags(CREATE_NO_WINDOW.0)
        .spawn();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_program_lives_in_the_persons_own_folder() {
        let path = installed_path().unwrap();
        assert!(path.ends_with("Programs\\Taskbar System HUD\\taskbar-system-hud.exe"));
        assert!(!is_installed());
        assert!(same(Path::new("C:\\A\\b.EXE"), Path::new("c:\\a\\B.exe")));
        assert!(!same(Path::new("C:\\A\\b.exe"), Path::new("C:\\A\\c.exe")));
    }

    #[test]
    fn the_program_file_is_deleted_even_when_it_is_busy_for_a_while() {
        use std::os::windows::fs::OpenOptionsExt;
        let base = std::env::temp_dir().join(format!("hud-delete-{}", std::process::id()));
        for own_file in [false, true] {
            let folder = base.join(FOLDER);
            std::fs::create_dir_all(&folder).unwrap();
            std::fs::write(folder.join(FILE), b"x").unwrap();
            if own_file {
                std::fs::write(folder.join("mine.txt"), b"x").unwrap();
            }
            let busy = std::fs::OpenOptions::new().read(true).share_mode(1).open(folder.join(FILE)).unwrap();
            delete_soon(&folder);
            std::thread::sleep(Duration::from_secs(3));
            assert!(folder.join(FILE).exists());
            drop(busy);
            std::thread::sleep(Duration::from_secs(4));
            assert!(!folder.join(FILE).exists());
            assert_eq!(folder.exists(), own_file);
        }
        std::fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn a_new_version_replaces_the_old_one_whole_or_not_at_all() {
        let folder = std::env::temp_dir().join(format!("hud-setup-{}", std::process::id()));
        let path = folder.join("deep").join("a.exe");
        assert!(put(&path, b"one").is_some());
        assert!(put(&path, b"two").is_some());
        assert_eq!(std::fs::read(&path).unwrap(), b"two");
        use std::os::windows::fs::OpenOptionsExt;
        let held = std::fs::OpenOptions::new().read(true).share_mode(1).open(&path).unwrap();
        assert!(put(&path, b"three").is_none());
        drop(held);
        assert_eq!(std::fs::read(&path).unwrap(), b"two");
        assert_eq!(std::fs::read_dir(path.parent().unwrap()).unwrap().count(), 1);
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
