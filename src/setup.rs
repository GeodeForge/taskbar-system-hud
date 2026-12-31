use crate::early::Whose;
use crate::lang::{fill, tr};
use crate::own::Image;
use std::fs::{File, OpenOptions};
use std::io::Write;
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use windows::core::{w, Interface, GUID, HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Security::{GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY};
use windows::Win32::Storage::FileSystem::{DELETE, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_DELETE_ON_CLOSE, FILE_SHARE_READ};
use windows::Win32::System::Com::*;
use windows::Win32::System::Diagnostics::ToolHelp::*;
use windows::Win32::System::Registry::*;
use windows::Win32::System::SystemInformation::GetSystemTimeAsFileTime;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const INSTALL: &str = "--install";
const UNINSTALL: &str = "--uninstall";
const FOLDER: &str = "Taskbar System HUD";
const FILE: &str = "taskbar-system-hud.exe";
const FRESH: &str = "taskbar-system-hud.new";
/// How the name ends that the program file has from the moment it is being removed, so that nothing starts it again.
const GOING: &str = ".old";
/// Held by a setup from its first change to its last, and by an uninstall from before its first question.
const TURN: PCWSTR = w!("Local\\TaskbarSystemHudSetup");
const APPS_KEY: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\TaskbarSystemHUD");
const CLOSING: Duration = Duration::from_secs(10);
/// How long what clears up after an uninstall of an older version may take to see that there is nothing left for it.
const CLEARING: Duration = Duration::from_secs(3);
/// How long Windows may take to end a program.
const ENDING: Duration = Duration::from_secs(5);
/// Each uninstall has this mark, with its number, for as long as it runs. Versions before 1.2.0 have none.
const MARK: &str = "Local\\TaskbarSystemHudUninstall";
/// How long a setup or an uninstall waits for the other one to finish.
const OTHERS_TURN: Duration = Duration::from_secs(20);

const NEW: &str = texts!("Install Taskbar System HUD?\n\n\
    Yes: the meters are installed for your Windows account. They start now, and again each time you sign in. You can \
    remove them in Windows Settings, under Apps.\n\n\
    No: nothing is installed, and the meters open this one time.");
const NOT_INSTALLED: &str = texts!("Taskbar System HUD could not be installed. A part of it may still be open.\n\n1. Right-click the meters.\n2. Choose \"Close the meters\".\n3. Close the log window, the settings window and any assistant that reads the log.\n4. Try again.\n\nIf you see this again, restart the computer and try once more.");
const NOT_CLOSED: &str = texts!("Taskbar System HUD could not be installed. The meters that are open now were started as an administrator, and this setup is not allowed to close them.\n\n1. Right-click the meters on the taskbar.\n2. Choose \"Close the meters\".\n3. Open this file again.");
const BUSY: &str = texts!("Taskbar System HUD is already being installed or removed.\n\n1. If it is asking you something, answer the question. It can be behind another window.\n2. Wait a minute.\n3. Try again.\n\nIf you see this again, restart the computer and try once more.");
const HIDDEN: &str = texts!("Taskbar System HUD was opened from inside another app. What is installed that way can stay hidden inside that app, so nothing was changed.\n\nTo install the meters, open this file in File Explorer:\n{0}");
const HIDDEN_STAYS: &str = texts!("Taskbar System HUD was not removed, because the uninstall was started from inside another app. Windows can hide the change inside that app.\n\n1. Restart the computer.\n2. Open Windows Settings.\n3. Choose \"Apps\".\n4. Choose \"Installed apps\".\n5. Find Taskbar System HUD.\n6. Choose \"Uninstall\".");
const NOT_OPENED: &str = texts!("Taskbar System HUD is installed, but Windows did not open it. You can try it from the Start menu.");
const SERVICE_STAYS: &str = texts!("The CPU temperature service was not removed. Removing it needs your approval, and it can also fail after that. Do \
    you want to remove the meters without it?\n\n\
    Yes: the meters are removed and the service stays. It serves everyone who uses this computer, so this is the \
    right choice if somebody else still wants it.\n\n\
    No: the meters stay, and you can try again.");
const NOT_GONE: &str = texts!("Taskbar System HUD was not removed, because a part of it is still in use.\n\n1. Right-click the meters.\n2. Choose \"Close the meters\".\n3. Close the log window, the settings window and any assistant that reads the log.\n4. Try again.\n\nIf you see this again, restart the computer and try once more.");

const DELETE_LOGS: &str = texts!("Do you want to delete your log as well?\n\n\
    Yes: every day of the log is deleted for good, including the days in the archive, the folder where finished days \
    are kept.\n\n\
    No: the log stays in {0}. If you install the meters again later, they can show it.");

const LOG_LEFT: &str = texts!("Some days of the log could not be deleted. These folders still have days in them, or could not be reached:\n\n{0}\n\n1. If another program uses the days, close it.\n2. If a folder is on a drive that is not connected, connect the drive.\n3. Delete the days that are left in these folders.");
const LOG_STAYS: &str = texts!("Your log is still there.");
const LOG_GONE: &str = texts!("Your log is already deleted.");
const HEAT_GONE: &str = texts!("The CPU temperature service is already removed.");
const EARLY_GONE: &str = texts!("The service that shares these meters while nobody is signed in is already removed.");

pub enum Next {
    ShowMeters,
    Finished,
}

/// Decides what this start of the program is for: installing, removing or showing the meters.
pub fn begin() -> Next {
    let word = std::env::args().nth(1);
    if word.as_deref() == Some(UNINSTALL) {
        mark();
    }
    let next = match word.as_deref() {
        Some(word @ (INSTALL | UNINSTALL)) if handed_over(Some(word)) => Next::Finished,
        Some(INSTALL) => finish(install().map_err(said)),
        Some(UNINSTALL) => finish(uninstall()),
        _ => offer(),
    };
    // An uninstall has given this program's file another name, or an update has while a message was open. It goes with the program.
    if let (Next::Finished, Some(file)) = (&next, own_file_set_aside()) {
        delete_soon(&file);
    }
    next
}

/// Whether this start ends here, because the app that started it would keep the changes to itself. Explorer starts the program
/// again then, outside that app, or the person is told how to.
fn handed_over(word: Option<&str>) -> bool {
    if !crate::outside::hidden_here() {
        return false;
    }
    let again = std::env::args().any(|a| a == crate::outside::AGAIN);
    if again || !crate::outside::start(word) {
        let here = Image::hold().and_then(|i| i.path()).or_else(|| std::env::current_exe().ok()).unwrap_or_default();
        ask(&hidden_text(word, &here), MB_ICONWARNING);
    }
    true
}

fn hidden_text(word: Option<&str>, here: &Path) -> String {
    if word == Some(UNINSTALL) {
        return tr(HIDDEN_STAYS).into();
    }
    fill(HIDDEN, &[&here.display()])
}

/// The right to change what is installed. A setup and an uninstall change the same things: the program file, the entry in
/// Settings, the shortcut and the start at sign-in. So only one of them does at a time, and the next one looks at what is there,
/// and at whether it is still the installed program itself, only when it has the turn. A question of the uninstall is a part of its turn: what is answered is done, or said not to be.
/// Windows gives the turn on if the program that has it ends. What changes the installation asks for the turn, so that nothing
/// does so without it.
struct Turn(HANDLE);

impl Turn {
    fn of_an_uninstall() -> Option<Turn> {
        Turn::take(TURN, OTHERS_TURN)
    }

    fn of_a_setup(file: &Path) -> Option<Turn> {
        Turn::once_free(file, TURN, OTHERS_TURN)
    }

    /// An uninstall of a version before 1.2.0 knows no turn, so a setup also waits until there is none. It gives the turn back
    /// meanwhile. This only keeps the meters from being closed for nothing: another one can start right after. `swap` looks again
    /// when none can.
    fn once_free(file: &Path, name: PCWSTR, wait: Duration) -> Option<Turn> {
        let began = Instant::now();
        loop {
            let turn = Turn::take(name, wait.saturating_sub(began.elapsed()))?;
            if !older_from(file) {
                return Some(turn);
            }
            drop(turn);
            if began.elapsed() >= wait {
                return None;
            }
            std::thread::sleep(Duration::from_millis(250));
        }
    }

    fn take(name: PCWSTR, wait: Duration) -> Option<Turn> {
        let began = Instant::now();
        loop {
            // Refused where one that runs as an administrator has it.
            if let Ok(turn) = unsafe { CreateMutexW(None, false, name) } {
                let left = wait.saturating_sub(began.elapsed()).as_millis() as u32;
                if matches!(unsafe { WaitForSingleObject(turn, left) }, WAIT_OBJECT_0 | WAIT_ABANDONED) {
                    return Some(Turn(turn));
                }
                let _ = unsafe { CloseHandle(turn) };
            }
            if began.elapsed() >= wait {
                return None;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }
}

impl Drop for Turn {
    fn drop(&mut self) {
        unsafe {
            let _ = ReleaseMutex(self.0);
            let _ = CloseHandle(self.0);
        }
    }
}

/// Shows every setup that this is an uninstall which knows of turns. Windows takes the mark away when the program ends.
fn mark() {
    let name = HSTRING::from(format!("{MARK}{}", std::process::id()));
    let _ = unsafe { CreateMutexW(None, false, &name) };
}

fn marked(id: u32) -> bool {
    in_use(PCWSTR(HSTRING::from(format!("{MARK}{id}")).as_ptr()))
}

/// Whether a program has this name in use, also one that this program may not look at.
fn in_use(name: PCWSTR) -> bool {
    unsafe {
        match OpenMutexW(SYNCHRONIZATION_SYNCHRONIZE, false, name) {
            Ok(mutex) => {
                let _ = CloseHandle(mutex);
                true
            }
            Err(why) => why.code() != ERROR_FILE_NOT_FOUND.to_hresult(),
        }
    }
}

fn said(why: &'static str) -> String {
    tr(why).into()
}

fn finish(done: Result<(), String>) -> Next {
    if let Err(why) = done {
        ask(&why, MB_ICONWARNING);
    }
    Next::Finished
}

fn offer() -> Next {
    let (Ok(here), Some(installed)) = (std::env::current_exe(), installed_path()) else { return Next::ShowMeters };
    if same_file(&here, &installed) || crate::starts_with_windows() || running().is_some_and(|r| same(&r.path, &here)) {
        return Next::ShowMeters;
    }
    if handed_over(None) {
        return Next::Finished;
    }
    let before = installed_version();
    if before.is_none() || !installed.exists() {
        return match ask(tr(NEW), MB_YESNOCANCEL | MB_ICONQUESTION) {
            IDYES => finish(install().map_err(said)),
            IDNO => Next::ShowMeters,
            _ => Next::Finished,
        };
    }
    if std::fs::read(&here).ok() != std::fs::read(&installed).ok() {
        match ask(&replace_question(&before.unwrap_or_default()), MB_YESNOCANCEL | MB_ICONQUESTION) {
            IDYES => return finish(install().map_err(said)),
            IDNO => {}
            _ => return Next::Finished,
        }
    }
    // Meters that open now would keep the program's file when an uninstall of an older version takes the rest away.
    if older_from(&installed) {
        return finish(Err(said(BUSY)));
    }
    // Opens the meters, or their menu if they are already there. If they were removed while the question was open, this copy opens.
    if open(&installed).is_none() {
        return Next::ShowMeters;
    }
    Next::Finished
}

fn replace_question(before: &str) -> String {
    fill(
        "Taskbar System HUD {0} is already installed. Do you want to replace it with version {1}?\n\n\
         Yes: version {1} is installed, and your settings are kept.\n\n\
         No: nothing is changed, and version {0} opens.",
        &[&before, &env!("CARGO_PKG_VERSION")],
    )
}

/// Starts the installed program from its own folder, so that it does not keep the download's folder in use.
/// A setup that was started as an administrator has Explorer open it, so that the meters get the person's ordinary rights.
fn open(installed: &Path) -> Option<()> {
    let mut start = if as_administrator() {
        let mut explorer = std::process::Command::new(known_folder(&FOLDERID_Windows)?.join("explorer.exe"));
        explorer.arg(installed);
        explorer
    } else {
        std::process::Command::new(installed)
    };
    start.current_dir(installed.parent()?).spawn().ok().map(|_| ())
}

fn as_administrator() -> bool {
    unsafe {
        let mut token = HANDLE::default();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).is_err() {
            return false;
        }
        let mut raised = TOKEN_ELEVATION::default();
        let mut size = 0;
        let into = Some(&mut raised as *mut _ as *mut _);
        let known = GetTokenInformation(token, TokenElevation, into, size_of::<TOKEN_ELEVATION>() as u32, &mut size);
        let _ = CloseHandle(token);
        known.is_ok() && raised.TokenIsElevated != 0
    }
}

/// The version in the list of installed apps. A setup writes it last, so a program file without it is only a part of an
/// installation. An uninstall that is cut can leave it without a program file, so whoever asks looks for the file too.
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
    std::env::current_exe().ok().zip(installed_path()).is_some_and(|(here, there)| same_file(&here, &there))
}

/// Used by the menu of a copy that is not installed. It runs on its own, because it closes the meters.
pub fn install_this() {
    if !start_again(INSTALL) {
        std::thread::spawn(|| ask(tr(NOT_INSTALLED), MB_ICONWARNING));
    }
}

/// Runs this program once more for another purpose. The file is held until it has been started, so that nobody can
/// put another one in its place.
pub fn start_again(ask: &str) -> bool {
    Image::hold().and_then(|held| std::process::Command::new(held.path()?).arg(ask).spawn().ok()).is_some()
}

fn same(a: &Path, b: &Path) -> bool {
    a.as_os_str().to_string_lossy().to_lowercase() == b.as_os_str().to_string_lossy().to_lowercase()
}

/// The same, also where one of the two goes through a link. Explorer starts the program again by its real place.
fn same_file(a: &Path, b: &Path) -> bool {
    same(&real(a), &real(b))
}

pub fn known_folder(id: &GUID) -> Option<PathBuf> {
    folder_of(id, KF_FLAG_DEFAULT)
}

/// Where a folder is, without a look at whether it is there now, which a share that is slow or away would hold up.
pub fn known_folder_unseen(id: &GUID) -> Option<PathBuf> {
    folder_of(id, KF_FLAG_DONT_VERIFY)
}

fn folder_of(id: &GUID, how: KNOWN_FOLDER_FLAG) -> Option<PathBuf> {
    unsafe {
        let found = SHGetKnownFolderPath(id, how, None).ok()?;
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

impl Running {
    /// Windows drops what an ordinary program sends to the window of one that runs as an administrator.
    fn refuses(&self) -> bool {
        unsafe { PostMessageW(Some(self.window), WM_CLOSE, WPARAM(0), LPARAM(0)) }.is_err_and(|e| e.code() == ERROR_ACCESS_DENIED.to_hresult())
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

/// Whether the meters on the taskbar were opened within the last minute.
pub fn just_opened() -> bool {
    let Some(meters) = running() else { return false };
    let (mut began, mut unused) = (FILETIME::default(), [FILETIME::default(); 3]);
    let [ended, kernel, user] = &mut unused;
    let count = |t: FILETIME| (t.dwHighDateTime as u64) << 32 | t.dwLowDateTime as u64;
    unsafe {
        GetProcessTimes(meters.process, &mut began, ended, kernel, user).is_ok()
            && count(GetSystemTimeAsFileTime()).saturating_sub(count(began)) < 60 * 10_000_000
    }
}

/// Closes the meters: asks them first, and ends them if they do not close. Meters that hang hear nothing, and without this
/// they could be neither replaced nor removed. What they logged is on the disk row by row.
fn close_meters() -> bool {
    // Meters can hang before they have a window. Those are found by their file.
    let end = || end_owner_of(crate::panel::TRAY_CLASS) | end_installed();
    ask_to_close() || end() && gone_soon(meters_open)
}

/// Asks the connectors to leave, and ends those that do not.
fn close_connectors() -> bool {
    crate::connector::close_all() || end_installed() && crate::connector::close_all()
}

/// Ends whatever else runs from the installed file. False if nothing did, or if some of it may not be ended.
fn end_installed() -> bool {
    let Some(path) = installed_path() else { return false };
    let others = others_from(&path);
    !others.is_empty() && others.into_iter().fold(true, |all, id| end(id) && all)
}

/// Whether nothing else runs from the installed file any more. A program can run from it without a window or with one that
/// nobody here knows, such as a question or a report. Each gets some seconds to finish and is ended then.
fn nothing_left() -> bool {
    installed_path().is_none_or(|path| nothing_left_of(&path))
}

fn nothing_left_of(file: &Path) -> bool {
    gone_soon(|| !others_from(file).is_empty()) || end_all_of(file)
}

/// Ends all that runs from this file. An assistant may start its connector again at once, so this is done more than once.
fn end_all_of(file: &Path) -> bool {
    (0..3).any(|_| {
        for id in others_from(file) {
            end(id);
        }
        others_from(file).is_empty()
    })
}

/// The programs that run from this file and may be ended, without this one. An uninstall may not: it has a question open, or an
/// answer to carry out, or something to say.
fn others_from(file: &Path) -> Vec<u32> {
    running_from(file).into_iter().filter(|id| !is_uninstall(*id)).collect()
}

fn uninstalls_from(file: &Path) -> Vec<u32> {
    running_from(file).into_iter().filter(|id| is_uninstall(*id)).collect()
}

/// Whether an uninstall of a version before 1.2.0 runs from this file. It knows no turn and goes on whatever else is at work, and
/// what it takes away has the same names in every version.
fn older_from(file: &Path) -> bool {
    uninstalls_from(file).into_iter().any(|id| !marked(id))
}

/// In versions before 1.2.0, an uninstall from Windows Settings opened the meters instead. Those are meters, with that word.
fn is_uninstall(id: u32) -> bool {
    // One that is only just starting cannot be asked yet.
    let words = crate::own::words_of(id).or_else(|| {
        std::thread::sleep(Duration::from_millis(20));
        crate::own::words_of(id)
    });
    words.is_some_and(|w| w.iter().skip(1).any(|w| w == UNINSTALL)) && owner_of(crate::panel::TRAY_CLASS) != Some(id)
}

/// All that runs from this file, without this program.
fn running_from(file: &Path) -> Vec<u32> {
    let mut found = Vec::new();
    // Windows names the real place of a running program, also where the way to it goes through a link.
    let file = &real(file);
    unsafe {
        let Ok(all) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return found };
        let mut one = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut more = Process32FirstW(all, &mut one).is_ok();
        while more {
            let id = one.th32ProcessID;
            if id != GetCurrentProcessId() && file_of(id).is_some_and(|f| same(&f, file)) {
                found.push(id);
            }
            more = Process32NextW(all, &mut one).is_ok();
        }
        let _ = CloseHandle(all);
    }
    found
}

fn real(file: &Path) -> PathBuf {
    std::fs::canonicalize(file).map_or_else(|_| file.into(), |found| crate::own::plain(&found.to_string_lossy()))
}

/// The file that a program runs from, if this program may know it.
unsafe fn file_of(id: u32) -> Option<PathBuf> {
    let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, id).ok()?;
    let mut name = [0u16; 1024];
    let mut length = name.len() as u32;
    let known = QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, PWSTR(name.as_mut_ptr()), &mut length);
    let _ = CloseHandle(process);
    known.ok().map(|_| String::from_utf16_lossy(&name[..length as usize]).into())
}

/// Ends a program and waits until it is gone. Whoever started it is told that it did not finish: a script must not take half a
/// report for a whole one.
fn end(id: u32) -> bool {
    unsafe {
        let Ok(process) = OpenProcess(PROCESS_TERMINATE | PROCESS_SYNCHRONIZE, false, id) else { return false };
        let ended = TerminateProcess(process, 1).is_ok() && WaitForSingleObject(process, ENDING.as_millis() as u32) == WAIT_OBJECT_0;
        let _ = CloseHandle(process);
        ended
    }
}

/// Ends the program that a window of this class belongs to. The meters have the one of the icon by the clock for as long as they run,
/// also while they have no place on the taskbar. False if there is none, or if this program may not end it, as with
/// meters that run as an administrator.
fn end_owner_of(class: PCWSTR) -> bool {
    owner_of(class).is_some_and(|id| id != std::process::id() && end(id))
}

fn owner_of(class: PCWSTR) -> Option<u32> {
    unsafe {
        let window = FindWindowW(class, None).ok()?;
        let mut id = 0;
        GetWindowThreadProcessId(window, Some(&mut id));
        (id != 0).then_some(id)
    }
}

fn gone_soon(mut open: impl FnMut() -> bool) -> bool {
    let began = Instant::now();
    while open() {
        if began.elapsed() > ENDING {
            return false;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    true
}

/// Asks the meters to close, as their own menu does, and waits until they are gone.
fn ask_to_close() -> bool {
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

/// The log and settings windows run from the same file, which cannot be replaced or deleted while they are open.
/// Each is asked once, because the log window may have a question of its own before it closes. There can be more than one.
fn close_windows(_: &Turn) -> bool {
    [crate::viewer::CLASS, crate::settings::CLASS].into_iter().all(|class| close_all_of(class, CLOSING))
}

fn close_all_of(class: PCWSTR, wait: Duration) -> bool {
    let there = || unsafe { FindWindowW(class, None) }.is_ok();
    (0..20).all(|_| !there() || close_window(class, wait)) && !there()
}

/// A window that hangs is ended. One that still answers has a reason to stay, such as a question, and is left alone.
fn close_window(class: PCWSTR, wait: Duration) -> bool {
    unsafe {
        let Ok(window) = FindWindowW(class, None) else { return true };
        let mut id = 0;
        GetWindowThreadProcessId(window, Some(&mut id));
        let process = OpenProcess(PROCESS_SYNCHRONIZE, false, id);
        let _ = PostMessageW(Some(window), WM_CLOSE, WPARAM(0), LPARAM(0));
        let Ok(process) = process else { return !IsWindow(Some(window)).as_bool() };
        let closed = WaitForSingleObject(process, wait.as_millis() as u32) == WAIT_OBJECT_0;
        let _ = CloseHandle(process);
        closed || IsHungAppWindow(window).as_bool() && end_owner_of(class)
    }
}

/// Whether the meters are open within some seconds of being started.
fn opened_soon() -> bool {
    let began = Instant::now();
    while !meters_open() {
        if began.elapsed() > CLOSING {
            return false;
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    true
}

fn meters_open() -> bool {
    in_use(crate::ONLY_ONE)
}

fn install() -> Result<(), &'static str> {
    let path = installed_path().ok_or(NOT_INSTALLED)?;
    let bytes = Image::hold().and_then(|mut i| i.bytes()).ok_or(NOT_INSTALLED)?;
    let turn = Turn::of_a_setup(&path).ok_or(BUSY)?;
    // Another copy than the installed one, if the setup was started from the menu of that copy.
    let ran = running().map(|meters| meters.path.clone());
    if !close_windows(&turn) {
        return Err(NOT_INSTALLED);
    }
    if !close_meters() {
        return Err(if running().is_some_and(|m| m.refuses()) { NOT_CLOSED } else { NOT_INSTALLED });
    }
    let closed = close_connectors() && nothing_left();
    if closed {
        let _ = path.parent().is_none_or(|folder| gone_soon(|| worked_in(folder)));
    }
    let there = path.exists();
    let removed = || installed_version().is_none();
    let new = if closed { put(&turn, &path, &bytes, ENDING, &removed) } else { None };
    if new.is_none() && older_from(&path) {
        // It has closed the meters itself, or is about to.
        return Err(BUSY);
    }
    if new.is_none() {
        // What was there before is still whole, so it is opened again: the installed program, or a copy where there is none.
        let _ = Some(path).filter(|path| path.exists()).or(ran).and_then(|program| open(&program));
        return Err(NOT_INSTALLED);
    }
    path.parent().map(clear_leftovers);
    // Only now is it known: an uninstall of an older version may have finished until the new file was in.
    let first = !there || removed();
    // A first install starts with Windows. A new version keeps what the person chose.
    if first || (crate::saved_startup_command().is_some() && !crate::switched_off_in_windows()) {
        crate::set_starts_with_windows_at(&path);
    }
    make_shortcut(&turn, &path);
    // Last, so that a setup that was cut before this asks again.
    list_in_settings(&turn, &path, bytes.len());
    open(&path).ok_or(NOT_OPENED)?;
    // Through Explorer, a start can be lost without a word, so the meters are looked for.
    if !opened_soon() {
        return Err(NOT_OPENED);
    }
    drop((new, turn));
    // Asked by the installed program, because approval is only sought for a file that nobody else can change.
    let mut asks = to_ask(crate::early::worth_renewing(), crate::helper::worth_offering()).peekable();
    while let Some(word) = asks.next() {
        let started = std::process::Command::new(&path).arg(word).spawn();
        // One question at a time.
        if let (Ok(mut asking), true) = (started, asks.peek().is_some()) {
            let _ = asking.wait();
        }
    }
    Ok(())
}

/// What the installed program has to ask after an installation, in this order.
fn to_ask(renew: bool, offer: bool) -> impl Iterator<Item = &'static str> {
    [(renew, crate::early::RENEW), (offer, crate::helper::OFFER)].into_iter().filter_map(|(due, word)| due.then_some(word))
}

/// Whether another program has this folder as its working folder. The command that clears up after an uninstall has. In versions
/// before 1.2.0 it deletes the program file by its name, a new one too, so the setup lets it finish first.
fn worked_in(folder: &Path) -> bool {
    let asked = OpenOptions::new().access_mode(DELETE.0).custom_flags(FILE_FLAG_BACKUP_SEMANTICS.0).open(folder);
    asked.is_err_and(|e| e.raw_os_error() == Some(ERROR_SHARING_VIOLATION.0 as i32))
}

/// Deletes what a setup or an uninstall that was cut left in the installed folder. What still runs stays.
fn clear_leftovers(folder: &Path) {
    for file in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        let name = file.file_name().to_string_lossy().to_string();
        if name == FRESH || is_aside(&name) {
            let _ = std::fs::remove_file(file.path());
        }
    }
}

/// Puts the new program file in the old one's place, whole or not at all. It tries for this long, because an assistant may start its
/// connector again, or a virus scanner may hold the old file for a moment, and four times as long for an uninstall of an older
/// version. `removed` says whether the entry in Settings is gone. None if the old file stays. The file that comes back is the new
/// one, held so that nobody deletes or replaces it, or nothing where another program does not let it be held.
fn put(_: &Turn, path: &Path, bytes: &[u8], wait: Duration, removed: &dyn Fn() -> bool) -> Option<Option<File>> {
    let folder = path.parent()?;
    let fresh = folder.join(FRESH);
    // On the disk before it takes the old one's place: a power cut must not leave an empty program.
    let write = || File::create(&fresh).and_then(|mut f| f.write_all(bytes).and_then(|_| f.sync_all()));
    let began = Instant::now();
    let (mut ready, mut placed) = (false, false);
    // Since when no file has the program's name, and what became of the one that had it.
    let mut nameless: Option<Instant> = None;
    let aside = name_aside(path);
    loop {
        let waits = nameless.is_none_or(|since| since.elapsed() < CLEARING);
        if !placed && waits && removed() && clears_up(folder) {
            // It deletes by the program's name for a minute, a new file too, and ends as soon as there is none.
            if !path.exists() || std::fs::rename(path, &aside).is_ok() {
                nameless.get_or_insert_with(Instant::now);
            }
        } else if !placed {
            // Never one that was there before, which a cut may have left in part. Made again if what clears up after an uninstall
            // took the folder.
            ready = ready && fresh.exists() || std::fs::create_dir_all(folder).is_ok() && write().is_ok();
            placed = ready && swap(&fresh, path);
        }
        if placed {
            match OpenOptions::new().read(true).share_mode(FILE_SHARE_READ.0).open(path) {
                Ok(new) => {
                    if nameless.is_some() && aside.exists() {
                        delete_soon(&aside);
                    }
                    return Some(Some(new));
                }
                // If it is gone, what clears up after an uninstall of an older version took it.
                Err(_) => placed = path.exists(),
            }
        }
        let over = began.elapsed() >= if older_from(path) { wait * 4 } else { wait };
        if over && nameless.is_none_or(|since| since.elapsed() >= CLEARING) {
            let _ = std::fs::remove_file(&fresh);
            return placed.then_some(None);
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// Whether something may be clearing up in this folder. A command that was only just started is there after a moment.
fn clears_up(folder: &Path) -> bool {
    worked_in(folder) || {
        std::thread::sleep(Duration::from_millis(200));
        worked_in(folder)
    }
}

/// Gives the new file the old one's name. An uninstall that waits for its turn runs from the old file, and Windows replaces no file
/// that runs. So the old one gets another name then. Between the two names nobody can start it, so whoever is found then is all
/// that there will be: an uninstall that knows no turn would take the new version's entry, and is given its name back.
fn swap(fresh: &Path, path: &Path) -> bool {
    // The two right after each other, before anything can be started again.
    if older_from(path) || !end_all_of(path) {
        return false;
    }
    if std::fs::rename(fresh, path).is_ok() {
        return true;
    }
    let aside = name_aside(path);
    if std::fs::rename(path, &aside).is_err() {
        return false;
    }
    // One that Windows is only just starting is found after a moment.
    std::thread::sleep(Duration::from_millis(50));
    if older_from(&aside) || std::fs::rename(fresh, path).is_err() {
        let _ = std::fs::rename(&aside, path);
        return false;
    }
    end_all_of(&aside);
    true
}

/// A name that no other setup or uninstall gives to a program file.
fn name_aside(path: &Path) -> PathBuf {
    path.with_extension(format!("{}{GOING}", std::process::id()))
}

fn is_aside(name: &str) -> bool {
    name.starts_with(FILE.trim_end_matches("exe")) && name.ends_with(GOING)
}

/// Whether this program runs from this file now. A setup can have put another version in its place since it was started.
fn runs_from(file: &Path) -> bool {
    unsafe { file_of(std::process::id()) }.is_some_and(|own| same_file(&own, file))
}

/// The file that this program runs from, if a setup or an uninstall gave it another name.
fn own_file_set_aside() -> Option<PathBuf> {
    let file = unsafe { file_of(std::process::id()) }?;
    let ours = is_aside(&file.file_name()?.to_string_lossy()) && same_file(file.parent()?, installed_path()?.parent()?);
    ours.then_some(file)
}

fn list_in_settings(_: &Turn, path: &Path, size: usize) {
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

fn make_shortcut(_: &Turn, path: &Path) -> Option<()> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        link.SetPath(&HSTRING::from(path.as_os_str())).ok()?;
        link.SetWorkingDirectory(&HSTRING::from(path.parent()?.as_os_str())).ok()?;
        link.SetDescription(&HSTRING::from(tr("CPU, RAM, GPU and network meters on the taskbar"))).ok()?;
        link.cast::<IPersistFile>().ok()?.Save(&HSTRING::from(shortcut_path()?.as_os_str()), true).ok()
    }
}

fn uninstall() -> Result<(), String> {
    let path = installed_path().ok_or_else(|| said(NOT_GONE))?;
    // Before the first question, so that a setup which is started meanwhile waits for the answer.
    let turn = Turn::of_an_uninstall().ok_or_else(|| said(BUSY))?;
    // Only the installed program removes itself. This one is a download, or an update came while it waited for its turn.
    if !runs_from(&path) {
        if path.exists() {
            return start_uninstall_of(&path).ok_or_else(|| said(NOT_GONE));
        }
        end_what_was_cut(&turn, &path);
        return Ok(());
    }
    let had = services();
    // First, while the program that can do it is still here.
    let Some(agreed) = end_services() else { return Ok(()) };
    let delete = crate::log::places().filter(|p| crate::log::size(p) > 0).map(|places| {
        let folder = places.archive.clone().unwrap_or_else(|| places.own.clone());
        let mut question = crate::lang::safe_question(DELETE_LOGS, &[&folder.display()]);
        if crate::archive::is_chosen() {
            question += "\n\n";
            question += tr("You chose this folder yourself. If you install the meters again later, choose it again in Settings.");
        }
        ask(&question, MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2) == IDYES
    });
    let so_far = |log: Option<&'static str>| so_far(had, services(), log.filter(|_| delete == Some(true)));
    let open_again = || {
        if !meters_open() {
            let _ = open(&path);
        }
    };
    let closed = close_windows(&turn) && close_meters() && close_connectors() && nothing_left();
    // The question that comes after an installation can have added a service while this one asked.
    if closed && stay(crate::helper::added(), crate::early::whose()) != agreed && end_services().is_none() {
        open_again();
        if let Some(note) = so_far(Some(LOG_STAYS)) {
            ask(&note, MB_ICONINFORMATION);
        }
        return Ok(());
    }
    // Whether the file can get another name is known before the log is touched.
    let Some(ready) = closed.then(|| free_to_go(&path)).flatten() else {
        open_again();
        return Err(not_gone(so_far(Some(LOG_STAYS))));
    };
    // While the entry and the program are still there, so that a person can try again if this is cut.
    let left = delete.and_then(|delete| end_of_log(&turn, delete));
    let going = put_aside(&turn, &path);
    if going.is_none() {
        // The program is still whole. Its file is let go first, because its windows open only where nobody holds it.
        drop(ready);
        open_again();
        let so_far = so_far(left.is_none().then_some(LOG_GONE));
        if let Some(note) = left {
            ask(&note, MB_ICONWARNING);
        }
        return Err(not_gone(so_far));
    }
    let ready = (ready, forget_unless_taken(&turn, &path));
    path.parent().map(clear_leftovers);
    drop((ready, turn));
    if let Some(note) = left {
        ask(&note, MB_ICONWARNING);
    }
    Ok(())
}

/// Another uninstall had the turn before this one, and the program is gone. If it was cut, this does the rest.
fn end_what_was_cut(turn: &Turn, path: &Path) {
    let _name = forget_unless_taken(turn, path);
    path.parent().map(clear_leftovers);
}

/// Takes the program's name while the rest is taken away, so that nobody can install under it meanwhile. A setup of a version before
/// 1.2.0 knows no turn. If one has put its program there in the last moment, what belongs to that program stays. The name is free
/// again when this file is let go, or when this program ends.
fn forget_unless_taken(turn: &Turn, path: &Path) -> Option<File> {
    let name = take_name(path);
    if name.is_some() || !path.exists() {
        forget(turn, path);
    }
    name
}

fn take_name(path: &Path) -> Option<File> {
    let mut empty = OpenOptions::new();
    empty.write(true).create_new(true).access_mode(DELETE.0).share_mode(0).custom_flags(FILE_FLAG_DELETE_ON_CLOSE.0);
    empty.open(path).ok()
}

/// Has the installed program remove itself. It works outside its folder, which could not be deleted otherwise.
fn start_uninstall_of(installed: &Path) -> Option<()> {
    std::process::Command::new(installed).arg(UNINSTALL).current_dir(known_folder(&FOLDERID_System)?).spawn().ok().map(|_| ())
}

/// Which services of this person are there: the temperature's, and the one that shares before sign-in.
fn services() -> [bool; 2] {
    [crate::helper::added(), matches!(crate::early::whose(), Some(Whose::Own | Whose::Rest))]
}

/// What an uninstall that did not get to its end has done all the same, and what it was told to do with the log and has not.
fn so_far(had: [bool; 2], has: [bool; 2], log: Option<&'static str>) -> Option<String> {
    let gone = [HEAT_GONE, EARLY_GONE].into_iter().zip(had.into_iter().zip(has)).filter(|(_, (had, has))| *had && !has).map(|(text, _)| text);
    let all: Vec<&str> = gone.chain(log).map(tr).collect();
    (!all.is_empty()).then(|| all.join("\n"))
}

fn not_gone(so_far: Option<String>) -> String {
    [Some(said(NOT_GONE)), so_far].into_iter().flatten().collect::<Vec<_>>().join("\n\n")
}

/// Takes the program out of Settings, the start at sign-in and the Start menu, and forgets what the person chose.
fn forget(_: &Turn, path: &Path) {
    unsafe {
        let _ = RegDeleteKeyW(HKEY_CURRENT_USER, APPS_KEY);
    }
    crate::forget_startup_of(path);
    if let Some(shortcut) = shortcut_path() {
        let _ = std::fs::remove_file(shortcut);
    }
    unsafe {
        let _ = RegDeleteKeyW(HKEY_CURRENT_USER, crate::OWN_KEY);
    }
}

/// Removes the services and asks about what stays. None if the person would rather keep the meters then, else what they agreed to.
fn end_services() -> Option<Vec<String>> {
    remove_services(crate::helper::added(), crate::early::whose());
    let early = crate::early::whose();
    let stays = stay(crate::helper::added(), early);
    if stays.iter().any(|question| ask(question, MB_YESNO | MB_ICONQUESTION) != IDYES) {
        return None;
    }
    if let Some(note) = anothers(early) {
        ask(&note, MB_ICONINFORMATION);
    }
    Some(stays)
}

/// Deletes the log, or takes all of it to the archive. The answer is what the person has to know if that did not work. It names every
/// folder where days are left, because the program forgets them with this.
fn end_of_log(_: &Turn, delete: bool) -> Option<String> {
    let mut places = crate::log::places()?;
    let names = |folders: &[PathBuf], between: &str| folders.iter().map(|f| f.display().to_string()).collect::<Vec<_>>().join(between);
    if delete {
        crate::log::delete_all(&places);
        let left = crate::log::left_in(&places);
        return (!left.is_empty()).then(|| fill(LOG_LEFT, &[&names(&left, "\n")]));
    }
    // Today's part too, so that all of it is in the one place that a later install looks in.
    if crate::log::put_all_away(&mut places) {
        return None;
    }
    let mut left = crate::log::left_in(&places);
    left.retain(|folder| places.archive.as_ref() != Some(folder));
    if left.is_empty() {
        left.push(places.own.clone());
    }
    Some(fill("Some days of the log could not be moved to that folder, so they are not with the others. They are still in {0}.", &[&names(&left, ", ")]))
}

/// Holds the program file so that it can be given another name, and nobody else can keep that from happening. None if something
/// already does.
fn free_to_go(path: &Path) -> Option<File> {
    let mut held = None;
    gone_soon(|| {
        held = OpenOptions::new().access_mode(DELETE.0).open(path).ok();
        held.is_none()
    });
    held
}

/// Gives the program file a name of its own, which Windows allows while it runs, and ends what was started from it in the last
/// moment. None if something holds the file, or goes on running from it. The file has its old name then.
fn put_aside(_: &Turn, path: &Path) -> Option<PathBuf> {
    let going = name_aside(path);
    if !gone_soon(|| std::fs::rename(path, &going).is_err()) {
        return None;
    }
    if !end_all_of(&going) {
        let _ = std::fs::rename(&going, path);
        return None;
    }
    Some(going)
}

/// Takes away the services that are there, with one approval also where both are. The one that shares before sign-in is left
/// alone where another person added it.
fn remove_services(heat: bool, early: Option<Whose>) {
    match (heat, matches!(early, Some(Whose::Own | Whose::Rest))) {
        (true, true) => crate::early::remove_both_and_wait(),
        (true, false) => drop(crate::helper::remove_and_wait()),
        (false, true) => drop(crate::early::remove_and_wait()),
        (false, false) => {}
    }
}

/// The questions about what was not removed: the temperature's service, the one that shares before sign-in, or both in one,
/// and what is left of a service that is gone.
fn stay(heat: bool, early: Option<Whose>) -> Vec<String> {
    let safe = |text| crate::lang::safe_question(text, &[]);
    let service = match (heat, early == Some(Whose::Own)) {
        (true, true) => Some(safe(crate::early::BOTH_STAY)),
        (true, false) => Some(tr(SERVICE_STAYS).into()),
        (false, true) => Some(safe(crate::early::STAYS)),
        (false, false) => None,
    };
    let rest = (early == Some(Whose::Rest)).then(|| safe(crate::early::REST_STAYS));
    service.into_iter().chain(rest).collect()
}

/// That the service another person added stays.
fn anothers(early: Option<Whose>) -> Option<String> {
    let Some(Whose::Another(address)) = early else { return None };
    Some(fill(crate::early::ANOTHERS, &[&address]))
}

/// A program cannot delete its own file while it runs, so Windows' command prompt does it just afterwards. A setup may be at work
/// by then, so the command knows only the name that this file alone has. It works inside the installed folder, so that no path
/// has to be written out, and the folder goes only if nothing else is in it.
fn delete_soon(going: &Path) {
    let (Some(system), Some(folder), Some(name)) = (known_folder(&FOLDERID_System), going.parent(), going.file_name()) else { return };
    let name = name.to_string_lossy();
    let wait = format!("(for /l %i in (1,1,60) do @(del /f /q {name} >nul 2>&1 & if exist {name} ping -n 2 127.0.0.1 >nul))");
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

    /// Stands in for the turn where a test has files of its own.
    const TEST: Turn = Turn(HANDLE(std::ptr::null_mut()));

    const HANGS: PCWSTR = w!("TaskbarSystemHudTestHangs");

    /// A program that hangs: its window is there, if it has one, and it takes no message. Or one that answers and stays open, as with a question.
    #[test]
    #[ignore = "a part of the next test, which runs it in a program of its own"]
    fn child_that_hangs() {
        let Ok(name) = std::env::var("HUD_TEST_HANGS") else { return };
        unsafe extern "system" fn any(window: HWND, message: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
            if message == WM_CLOSE {
                return LRESULT(0);
            }
            DefWindowProcW(window, message, wp, lp)
        }
        let answers = name.ends_with("Answers");
        let class_name = HSTRING::from(&name);
        if !name.is_empty() {
            unsafe {
                let class = WNDCLASSW { lpfnWndProc: Some(any), lpszClassName: PCWSTR(class_name.as_ptr()), ..Default::default() };
                RegisterClassW(&class);
                CreateWindowExW(WS_EX_TOOLWINDOW, &class_name, None, WS_POPUP, 0, 0, 0, 0, None, None, None, None).unwrap();
            }
        }
        let began = Instant::now();
        while answers && began.elapsed() < Duration::from_secs(60) {
            let mut msg = MSG::default();
            while unsafe { PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE) }.as_bool() {
                unsafe { DispatchMessageW(&msg) };
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        std::thread::sleep(Duration::from_secs(60).saturating_sub(began.elapsed()));
    }

    fn child(program: &Path, class: &str) -> std::process::Child {
        let mut child = crate::trial::hidden(program.to_str().unwrap());
        child.args(["--exact", "setup::tests::child_that_hangs", "--ignored"]).env("HUD_TEST_HANGS", class).stdout(std::process::Stdio::null());
        child.spawn().unwrap()
    }

    /// The same with the word of an uninstall, which the test's own arguments pass over.
    fn uninstall_child(program: &Path) -> std::process::Child {
        let mut child = crate::trial::hidden(program.to_str().unwrap());
        child.args(["--exact", "setup::tests::child_that_hangs", "--ignored", "--", UNINSTALL]).env("HUD_TEST_HANGS", "").stdout(std::process::Stdio::null());
        let child = child.spawn().unwrap();
        assert!((0..100).any(|_| {
            std::thread::sleep(Duration::from_millis(50));
            uninstalls_from(program).contains(&child.id())
        }));
        child
    }

    fn there_soon(class: PCWSTR) -> Option<HWND> {
        (0..200).find_map(|_| {
            std::thread::sleep(Duration::from_millis(50));
            unsafe { FindWindowW(class, None) }.ok()
        })
    }

    /// The log and settings windows hold the program's file. One that hangs is ended; one that still answers is left alone.
    #[test]
    fn a_window_that_hangs_is_ended_and_one_that_answers_is_not() {
        let program = std::env::current_exe().unwrap();
        for (class, name, hangs) in [(w!("TaskbarSystemHudTestStuck"), "TaskbarSystemHudTestStuck", true), (w!("TaskbarSystemHudTestAnswers"), "TaskbarSystemHudTestAnswers", false)] {
            assert!(close_window(class, Duration::ZERO), "there is none yet");
            let mut child = child(&program, name);
            let there = there_soon(class).is_some();
            let closed = close_window(class, Duration::from_secs(8));
            let gone = child.try_wait().unwrap().is_some();
            let _ = child.kill();
            let _ = child.wait();
            assert_eq!((there, closed, gone), (true, hangs, hangs), "{name}");
        }
    }

    /// Meters that hang before they have a window can only be found by their file. This program never finds itself.
    #[test]
    fn a_program_without_a_window_is_found_by_its_file() {
        let here = std::env::current_exe().unwrap();
        assert!(!others_from(&here).contains(&std::process::id()));
        let folder = std::env::temp_dir().join(format!("hud-others-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let copy = folder.join("copy.exe");
        std::fs::copy(&here, &copy).unwrap();
        assert!(others_from(&copy).is_empty());
        let mut child = child(&copy, "");
        std::thread::sleep(Duration::from_secs(1));
        let found = others_from(&folder.join("COPY.exe"));
        let ended = found.iter().all(|id| end(*id));
        let gone = child.try_wait().unwrap().is_some();
        let _ = child.kill();
        let _ = child.wait();
        assert_eq!(found, [child.id()]);
        assert!(ended && gone && others_from(&copy).is_empty(), "{ended} {gone}");
        std::fs::remove_dir_all(&folder).unwrap();
    }

    /// A question that stays open, or any other copy without a known window, kept the program's
    /// file, and the uninstall took its entry out of Settings all the same.
    #[test]
    fn whatever_runs_from_the_installed_file_is_ended() {
        let base = std::env::temp_dir().join(format!("hud-left-{}", std::process::id()));
        let (folder, link) = (base.join(FOLDER), base.join("link"));
        std::fs::create_dir_all(&folder).unwrap();
        let program = folder.join(FILE);
        std::fs::copy(std::env::current_exe().unwrap(), &program).unwrap();
        let made = crate::trial::hidden("cmd").args(["/c", "mklink", "/J"]).arg(&link).arg(&folder).output().unwrap();
        assert!(made.status.success());
        assert!(nothing_left_of(&program), "nothing runs yet");
        assert!(same_file(&program, &link.join(FILE)) && !same_file(&program, &folder.join(FRESH)));
        let mut open = [child(&program, ""), child(&program, "TaskbarSystemHudTestLeftAnswers"), child(&link.join(FILE), "")];
        assert!(there_soon(w!("TaskbarSystemHudTestLeftAnswers")).is_some());
        let found = (0..100).any(|_| {
            std::thread::sleep(Duration::from_millis(50));
            others_from(&link.join(FILE)).len() == 3 && others_from(&program).len() == 3
        });
        let held = std::fs::write(&program, b"new").is_err();
        let gone = nothing_left_of(&link.join(FILE));
        let ended = open.iter_mut().filter_map(|c| c.try_wait().unwrap()).filter(|how| how.code() == Some(1)).count();
        for child in &mut open {
            let _ = child.kill();
            let _ = child.wait();
        }
        assert_eq!((found, held, gone, ended), (true, true, true, 3), "all are ended, and none says that it finished");
        assert!(put(&TEST, &program, b"new", Duration::ZERO, &|| false).is_some(), "a new version goes in now");
        std::fs::remove_dir(&link).unwrap();
        std::fs::remove_dir_all(&base).unwrap();
    }

    fn installed_folder(name: &str) -> (PathBuf, PathBuf) {
        let base = std::env::temp_dir().join(format!("hud-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(base.join(FOLDER)).unwrap();
        let program = base.join(FOLDER).join(FILE);
        (base, program)
    }

    /// Lets others read the file and neither delete nor rename it.
    fn hold(file: &Path) -> File {
        OpenOptions::new().read(true).share_mode(1).open(file).unwrap()
    }

    /// A program that is being removed cannot be started again under its name. What was started in the last moment is ended.
    #[test]
    fn a_program_that_runs_is_put_aside() {
        let (base, program) = installed_folder("aside");
        std::fs::copy(std::env::current_exe().unwrap(), &program).unwrap();
        let mut child = child(&program, "");
        std::thread::sleep(Duration::from_millis(500));
        let going = put_aside(&TEST, &program);
        let ended = child.try_wait().unwrap().is_some();
        let _ = child.kill();
        let _ = child.wait();
        let going = going.unwrap();
        assert!(ended && !program.exists() && going.exists());
        assert_eq!(going.file_name().unwrap().to_string_lossy(), format!("taskbar-system-hud.{}.old", std::process::id()));
        // One that cannot be put aside stays as it is.
        std::fs::rename(&going, &program).unwrap();
        let held = hold(&program);
        assert!(free_to_go(&program).is_none());
        assert!(put_aside(&TEST, &program).is_none() && program.exists() && !going.exists());
        drop(held);
        // Held for that, nobody can keep it any more.
        let ready = free_to_go(&program);
        assert!(ready.is_some() && OpenOptions::new().read(true).share_mode(1).open(&program).is_err());
        assert!(put_aside(&TEST, &program).is_some() && !program.exists());
        std::fs::remove_dir_all(&base).unwrap();
    }

    /// A setup and an uninstall that overlap. One waits for the other, also after the other was cut.
    #[test]
    fn only_one_changes_the_installation_at_a_time() {
        let name = HSTRING::from(format!("Local\\TaskbarSystemHudTestTurn{}", std::process::id()));
        let take = |wait: u64| Turn::take(PCWSTR(name.as_ptr()), Duration::from_millis(wait));
        let elsewhere = |wait: u64| std::thread::scope(|s| s.spawn(|| take(wait).is_some()).join().unwrap());
        assert!(elsewhere(0));
        let turn = take(0).unwrap();
        assert!(!elsewhere(200));
        let waits = std::thread::scope(|s| {
            let other = s.spawn(|| take(10_000).is_some());
            std::thread::sleep(Duration::from_millis(300));
            assert!(!other.is_finished());
            drop(turn);
            other.join().unwrap()
        });
        assert!(waits);
        std::thread::scope(|s| s.spawn(|| std::mem::forget(take(0).unwrap())).join().unwrap());
        assert!(elsewhere(0), "one that ended without a word does not keep the turn");
    }

    /// M1 again: something holds the removed file, and the program is installed again meanwhile.
    #[test]
    fn what_clears_up_leaves_a_new_installation_alone() {
        let (base, program) = installed_folder("again");
        std::fs::write(&program, b"old").unwrap();
        let going = put_aside(&TEST, &program).unwrap();
        let busy = hold(&going);
        delete_soon(&going);
        assert!(put(&TEST, &program, b"new", ENDING, &|| false).is_some());
        std::thread::sleep(Duration::from_secs(3));
        assert!(going.exists());
        drop(busy);
        assert!(gone_soon(|| going.exists()) && gone_soon(|| worked_in(program.parent().unwrap())));
        assert_eq!(std::fs::read(&program).unwrap(), b"new");
        // The command goes one folder up before it ends, so it can still be at work in this one for a moment.
        assert!(gone_soon(|| std::fs::remove_dir_all(&base).is_err() && base.exists()));
    }

    /// A setup ended an uninstall that had an answer to carry out. It goes on now, from a file with
    /// another name, and what else runs is still ended.
    #[test]
    fn a_new_version_leaves_an_uninstall_alone() {
        let (base, program) = installed_folder("asked");
        std::fs::copy(std::env::current_exe().unwrap(), &program).unwrap();
        let (mut asks, mut other) = (uninstall_child(&program), child(&program, ""));
        let id = asks.id();
        assert!((0..100).any(|_| {
            std::thread::sleep(Duration::from_millis(50));
            others_from(&program) == [other.id()]
        }));
        let gone = nothing_left_of(&program);
        // One of this version. One without the mark is waited for: the test after the next.
        let mark = unsafe { CreateMutexW(None, false, &HSTRING::from(format!("{MARK}{id}"))) }.unwrap();
        let new = put(&TEST, &program, b"new", ENDING, &|| false).is_some();
        let _ = unsafe { CloseHandle(mark) };
        let aside = name_aside(&program);
        let (stays, ended) = (asks.try_wait().unwrap().is_none(), other.try_wait().unwrap().is_some());
        let found = uninstalls_from(&aside);
        for child in [&mut asks, &mut other] {
            let _ = child.kill();
            let _ = child.wait();
        }
        assert_eq!((gone, new, stays, ended), (true, true, true, true));
        assert_eq!(found, [id]);
        assert_eq!(std::fs::read(&program).unwrap(), b"new");
        clear_leftovers(program.parent().unwrap());
        assert!(!aside.exists());
        std::fs::remove_dir_all(&base).unwrap();
    }

    /// One of a version that knows no turn is waited for, and the turn is free meanwhile. One with the mark waits for the setup.
    #[test]
    fn a_setup_waits_for_an_uninstall_that_knows_no_turn() {
        let (base, program) = installed_folder("knows");
        std::fs::copy(std::env::current_exe().unwrap(), &program).unwrap();
        let name = HSTRING::from(format!("Local\\TaskbarSystemHudTestOlder{}", std::process::id()));
        let turn = |wait: u64| Turn::once_free(&program, PCWSTR(name.as_ptr()), Duration::from_millis(wait)).is_some();
        assert!(turn(0));
        let mut asks = uninstall_child(&program);
        let refused = !turn(600);
        let free = std::thread::scope(|s| {
            let setup = s.spawn(|| turn(3000));
            std::thread::sleep(Duration::from_millis(300));
            let free = Turn::take(PCWSTR(name.as_ptr()), Duration::from_millis(1000)).is_some();
            free && !setup.join().unwrap()
        });
        let mark = unsafe { CreateMutexW(None, false, &HSTRING::from(format!("{MARK}{}", asks.id()))) }.unwrap();
        let knows = marked(asks.id()) && turn(0);
        let _ = unsafe { CloseHandle(mark) };
        let forgets = !marked(asks.id());
        let after = std::thread::scope(|s| {
            let setup = s.spawn(|| turn(10_000));
            std::thread::sleep(Duration::from_millis(500));
            let _ = asks.kill();
            let _ = asks.wait();
            setup.join().unwrap()
        });
        assert_eq!((refused, free, knows, forgets, after), (true, true, true, true, true));
        std::fs::remove_dir_all(&base).unwrap();
    }

    /// An uninstall of 1.1.0 that was started while the setup had its turn already kept its question, and
    /// took the entry of the new version afterwards. No new file goes in while it is there.
    #[test]
    fn no_new_version_goes_in_beside_an_uninstall_that_knows_no_turn() {
        let (base, program) = installed_folder("late");
        std::fs::copy(std::env::current_exe().unwrap(), &program).unwrap();
        let mut asks = uninstall_child(&program);
        let wait = Duration::from_millis(500);
        let began = Instant::now();
        let refused = put(&TEST, &program, b"new", wait, &|| false).is_none();
        let (waited, stays) = (began.elapsed() >= wait * 4, asks.try_wait().unwrap().is_none());
        let old = uninstalls_from(&program) == [asks.id()] && !program.with_file_name(FRESH).exists() && !name_aside(&program).exists();
        let mark = unsafe { CreateMutexW(None, false, &HSTRING::from(format!("{MARK}{}", asks.id()))) }.unwrap();
        let knows = put(&TEST, &program, b"new", wait, &|| false).is_some();
        let _ = unsafe { CloseHandle(mark) };
        let _ = asks.kill();
        let _ = asks.wait();
        assert_eq!((refused, waited, stays, old, knows), (true, true, true, true, true));
        assert_eq!(std::fs::read(&program).unwrap(), b"new");
        std::fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    #[ignore = "a part of the next test, which runs it in a program of its own"]
    fn child_that_tells_where_it_runs() {
        let Some(program) = std::env::var_os("HUD_TEST_RUNS_FROM").map(PathBuf::from) else { return };
        let tell = |name: &str| std::fs::write(program.with_file_name(name), format!("{} {}", runs_from(&program), is_installed())).unwrap();
        tell("before.txt");
        assert!(gone_soon(|| !program.with_file_name("moved.txt").exists()));
        tell("after.txt");
    }

    /// An uninstall that had waited for a setup went on as if it were the installed program, which was another file by then.
    #[test]
    fn a_program_knows_that_another_one_took_its_place() {
        let (base, program) = installed_folder("place");
        std::fs::copy(std::env::current_exe().unwrap(), &program).unwrap();
        let read = |name: &str| std::fs::read_to_string(program.with_file_name(name)).unwrap_or_default();
        let mut child = crate::trial::hidden(program.to_str().unwrap());
        child.args(["--exact", "setup::tests::child_that_tells_where_it_runs", "--ignored"]).env("HUD_TEST_RUNS_FROM", &program).stdout(std::process::Stdio::null());
        let mut child = child.spawn().unwrap();
        assert!(gone_soon(|| read("before.txt").is_empty()));
        std::fs::rename(&program, name_aside(&program)).unwrap();
        std::fs::write(&program, b"new").unwrap();
        std::fs::write(program.with_file_name("moved.txt"), b"x").unwrap();
        assert!(child.wait().unwrap().success());
        assert_eq!([read("before.txt"), read("after.txt")], ["true false", "false false"]);
        std::fs::remove_dir_all(&base).unwrap();
    }

    /// The other way round: a setup of 1.1.0 that came while an uninstall took the entry away left a program without one.
    #[test]
    fn nobody_installs_under_a_name_that_is_being_removed() {
        let (base, program) = installed_folder("name");
        let fresh = program.with_file_name(FRESH);
        std::fs::write(&fresh, b"older").unwrap();
        let name = take_name(&program).unwrap();
        assert!(std::fs::rename(&fresh, &program).is_err() && take_name(&program).is_none());
        clear_leftovers(program.parent().unwrap());
        assert!(program.exists() && !fresh.exists());
        drop(name);
        assert!(!program.exists());
        // One that was there first is left alone.
        std::fs::write(&program, b"older").unwrap();
        assert!(take_name(&program).is_none());
        assert_eq!(std::fs::read(&program).unwrap(), b"older");
        std::fs::remove_dir_all(&base).unwrap();
    }

    /// "was not removed" said nothing of what the uninstall had done by then, or been told to do.
    #[test]
    fn an_uninstall_that_fails_says_what_it_has_done() {
        let both = [true, true];
        assert_eq!([so_far(both, both, None), so_far([false; 2], [false; 2], None)], [None, None]);
        assert_eq!(so_far([false; 2], both, Some(LOG_STAYS)), Some(tr(LOG_STAYS).into()), "one that was added meanwhile is not gone");
        assert_eq!(so_far(both, [false, true], None), Some(tr(HEAT_GONE).into()));
        assert_eq!(so_far([false, true], [false; 2], None), Some(tr(EARLY_GONE).into()));
        assert_eq!(so_far(both, [false; 2], Some(LOG_GONE)), Some([HEAT_GONE, EARLY_GONE, LOG_GONE].map(tr).join("\n")));
        assert_eq!(not_gone(None), tr(NOT_GONE));
        assert_eq!(not_gone(Some("What was done.".into())), format!("{}\n\nWhat was done.", tr(NOT_GONE)));
    }

    #[test]
    fn an_uninstall_is_known_by_the_words_it_was_started_with() {
        let mut child = uninstall_child(&std::env::current_exe().unwrap());
        let words = crate::own::words_of(child.id());
        let _ = child.kill();
        let _ = child.wait();
        assert_eq!(words.unwrap()[1..], ["--exact", "setup::tests::child_that_hangs", "--ignored", "--", UNINSTALL]);
        assert_eq!(crate::own::words_of(std::process::id()).unwrap()[1..], std::env::args().skip(1).collect::<Vec<_>>());
        assert!(!is_uninstall(std::process::id()) && crate::own::words_of(0).is_none());
    }

    /// A program that has the new file open for writing keeps the setup from holding it, and the setup said that
    /// nothing was installed.
    #[test]
    fn a_new_version_that_cannot_be_held_is_in_place_all_the_same() {
        let (base, program) = installed_folder("open");
        let fresh = program.with_file_name(FRESH);
        let done = std::sync::atomic::AtomicBool::new(false);
        let (new, caught) = std::thread::scope(|s| {
            let other = s.spawn(|| {
                let mut open = None;
                while !done.load(std::sync::atomic::Ordering::SeqCst) {
                    open = open.or_else(|| OpenOptions::new().append(true).open(&fresh).ok());
                }
                open.is_some()
            });
            let new = put(&TEST, &program, b"new", Duration::from_millis(500), &|| false);
            done.store(true, std::sync::atomic::Ordering::SeqCst);
            (new, other.join().unwrap())
        });
        assert!(caught && matches!(new, Some(None)), "{caught} {new:?}");
        assert_eq!(std::fs::read(&program).unwrap(), b"new");
        std::fs::remove_dir_all(&base).unwrap();
    }

    /// What changes the installation needs the turn to compile. This looks at when the two take it and let it go.
    #[test]
    fn a_setup_and_an_uninstall_have_the_turn_for_all_they_do() {
        let source = include_str!("setup.rs").replace("\r\n", "\n");
        let body = |name: &str| {
            let from = source.find(&format!("\nfn {name}() -> Result")).unwrap();
            source[from..from + source[from..].find("\n}\n").unwrap()].to_string()
        };
        let order = |body: &str, parts: &[&str]| {
            let at: Vec<_> = parts.iter().map(|p| body.find(p).unwrap_or_else(|| panic!("{p}"))).collect();
            assert!(at.is_sorted(), "{parts:?} {at:?}");
        };
        let (setup, uninstall) = (body("install"), body("uninstall"));
        order(&setup, &["Turn::of_a_setup(&path)", "close_windows(", "close_meters(", "installed_version(", "put(", "list_in_settings(", "opened_soon(", "drop((new, turn))"]);
        order(&uninstall, &["Turn::of_an_uninstall()", "end_services()", "ask(", "close_windows(", "end_of_log(", "put_aside(", "clear_leftovers", "drop((ready, turn))"]);
        order(&uninstall, &["Turn::of_an_uninstall()", "runs_from(&path)", "end_services()"]);
        let fails = &uninstall[uninstall.find("going.is_none()").unwrap()..];
        order(fails, &["drop(ready)", "open_again()", "ask(&note", "Err(not_gone(so_far))", "forget_unless_taken("]);
        assert_eq!([&setup, &uninstall].map(|b| b.matches("turn))").count()), [1, 1], "each lets it go once");
    }

    /// Versions before 1.2.0 clear up by the program's own name, for a minute.
    #[test]
    fn what_an_older_version_clears_up_is_waited_for() {
        let (base, program) = installed_folder("older");
        let folder = program.parent().unwrap();
        std::fs::write(&program, b"old").unwrap();
        assert!(!worked_in(folder) && !worked_in(&base.join("not there")));
        let busy = hold(&program);
        let mut older = crate::trial::hidden("cmd.exe");
        older.raw_arg("/d /c \"(for /l %i in (1,1,60) do @if exist taskbar-system-hud.exe \
            (del /f /q taskbar-system-hud.exe >nul 2>&1 & if exist taskbar-system-hud.exe ping -n 2 127.0.0.1 >nul)) & cd .. & rd \"Taskbar System HUD\"\"");
        let mut older = older.current_dir(folder).spawn().unwrap();
        std::thread::sleep(Duration::from_millis(300));
        assert!(worked_in(folder));
        drop(busy);
        assert!(gone_soon(|| worked_in(folder)));
        let new = put(&TEST, &program, b"new", ENDING, &|| false);
        // While the setup holds the new file, nobody deletes it.
        assert!(new.is_some() && std::fs::remove_file(&program).is_err());
        older.wait().unwrap();
        drop(new);
        assert_eq!(std::fs::read(&program).unwrap(), b"new");
        std::fs::remove_dir_all(&base).unwrap();
    }

    /// It goes on for a minute if something holds the old file, and took the new one once the meters were closed.
    #[test]
    fn what_an_older_version_clears_up_ends_before_a_new_one_goes_in() {
        let (base, program) = installed_folder("minute");
        let folder = program.parent().unwrap();
        std::fs::write(&program, b"old").unwrap();
        // Another program may give the file another name, and the command cannot delete it.
        let busy = OpenOptions::new().read(true).share_mode(1).open(&program).unwrap();
        let mut older = crate::trial::hidden("cmd.exe");
        older.raw_arg("/d /c \"(for /l %i in (1,1,60) do @if exist taskbar-system-hud.exe \
            (del /f /q taskbar-system-hud.exe >nul 2>&1 & if exist taskbar-system-hud.exe ping -n 2 127.0.0.1 >nul)) & cd .. & rd \"Taskbar System HUD\"\"");
        let mut older = older.current_dir(folder).spawn().unwrap();
        std::thread::sleep(Duration::from_millis(300));
        assert!(worked_in(folder));
        let new = std::thread::scope(|s| {
            s.spawn(|| {
                std::thread::sleep(Duration::from_millis(1500));
                drop(busy);
            });
            put(&TEST, &program, b"new", ENDING, &|| true)
        });
        let over = older.try_wait().unwrap().is_some();
        drop(new);
        std::thread::sleep(Duration::from_millis(1500));
        let stays = std::fs::read(&program).is_ok_and(|f| f == b"new");
        let _ = older.kill();
        let _ = older.wait();
        assert_eq!((over, stays), (true, true));
        // Somebody else's work in the folder does not keep a new version out.
        let mut other = crate::trial::hidden("cmd.exe").args(["/d", "/k"]).stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::null()).current_dir(folder).spawn().unwrap();
        std::thread::sleep(Duration::from_millis(300));
        let went = worked_in(folder) && put(&TEST, &program, b"newer", ENDING, &|| true).is_some();
        let _ = other.kill();
        let _ = other.wait();
        assert!(went && std::fs::read(&program).unwrap() == b"newer");
        assert!(gone_soon(|| std::fs::remove_dir_all(&base).is_err() && base.exists()));
    }

    /// An assistant that starts its connector again a moment after it was ended does not keep a new version out.
    #[test]
    fn a_new_version_goes_in_between_two_starts() {
        let (base, program) = installed_folder("between");
        std::fs::copy(std::env::current_exe().unwrap(), &program).unwrap();
        let done = std::sync::atomic::AtomicBool::new(false);
        let new = std::thread::scope(|s| {
            s.spawn(|| {
                while !done.load(std::sync::atomic::Ordering::SeqCst) {
                    let mut command = crate::trial::hidden(program.to_str().unwrap());
                    command.args(["--exact", "setup::tests::child_that_hangs", "--ignored"]).env("HUD_TEST_HANGS", "").stdout(std::process::Stdio::null());
                    if let Ok(mut child) = command.spawn() {
                        while child.try_wait().unwrap().is_none() && !done.load(std::sync::atomic::Ordering::SeqCst) {
                            std::thread::sleep(Duration::from_millis(5));
                        }
                        let _ = child.kill();
                        let _ = child.wait();
                    }
                    std::thread::sleep(Duration::from_millis(50));
                }
            });
            std::thread::sleep(Duration::from_millis(500));
            let new = put(&TEST, &program, b"new", ENDING, &|| false).is_some();
            done.store(true, std::sync::atomic::Ordering::SeqCst);
            new
        });
        assert!(new);
        assert_eq!(std::fs::read(&program).unwrap(), b"new");
        std::fs::remove_dir_all(&base).unwrap();
    }

    /// What a setup that was cut had begun to write is never taken for the new version.
    #[test]
    fn a_part_of_a_new_version_is_written_again() {
        let (base, program) = installed_folder("part");
        std::fs::write(program.with_file_name(FRESH), b"half of an older o").unwrap();
        assert!(put(&TEST, &program, b"new", Duration::ZERO, &|| false).is_some());
        assert_eq!(std::fs::read(&program).unwrap(), b"new");
        std::fs::remove_dir_all(&base).unwrap();
    }

    /// A virus scanner can hold the old file for a second or two.
    #[test]
    fn a_new_version_waits_for_a_file_that_is_held_for_a_moment() {
        let (base, program) = installed_folder("held");
        std::fs::write(&program, b"old").unwrap();
        let busy = hold(&program);
        std::thread::scope(|s| {
            s.spawn(|| {
                std::thread::sleep(Duration::from_millis(1500));
                drop(busy);
            });
            assert!(put(&TEST, &program, b"new", ENDING, &|| false).is_some());
        });
        assert_eq!(std::fs::read(&program).unwrap(), b"new");
        std::fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn what_a_cut_left_is_cleared() {
        let (base, program) = installed_folder("cut");
        let folder = program.parent().unwrap();
        let names = [FILE, FRESH, "taskbar-system-hud.old", "taskbar-system-hud.1234.old", "mine.old", "taskbar-system-hud.txt"];
        for name in names {
            std::fs::write(folder.join(name), b"x").unwrap();
        }
        clear_leftovers(folder);
        assert_eq!(names.map(|name| folder.join(name).exists()), [true, false, false, false, true, true]);
        clear_leftovers(&base.join("not there"));
        std::fs::remove_dir_all(&base).unwrap();
    }

    /// A person who removes the meters is not told how to install them.
    #[test]
    fn a_start_from_inside_an_app_is_answered_by_what_it_was_for() {
        let here = Path::new("C:\\a folder\\setup.exe");
        for word in [None, Some(INSTALL)] {
            assert!(hidden_text(word, here).contains("C:\\a folder\\setup.exe"));
        }
        assert_eq!(hidden_text(Some(UNINSTALL), here), tr(HIDDEN_STAYS));
    }

    /// Two log windows can be open at once. Each is asked, and one that answers and stays keeps the setup from going on.
    #[test]
    fn every_window_of_a_kind_is_closed() {
        let program = std::env::current_exe().unwrap();
        for (class, name, closes) in [(w!("TaskbarSystemHudTestTwo"), "TaskbarSystemHudTestTwo", true), (w!("TaskbarSystemHudTestTwoAnswers"), "TaskbarSystemHudTestTwoAnswers", false)] {
            let mut open = [child(&program, name), child(&program, name)];
            assert!(there_soon(class).is_some());
            std::thread::sleep(Duration::from_secs(1));
            let closed = close_all_of(class, Duration::from_secs(8));
            let ended = open.iter_mut().filter_map(|c| c.try_wait().unwrap()).count();
            for child in &mut open {
                let _ = child.kill();
                let _ = child.wait();
            }
            assert_eq!((closed, ended), (closes, if closes { 2 } else { 0 }), "{name}");
        }
    }

    /// Meters that hang do not close when they are asked, and are ended. The class is the test's own, so that the meters of the
    /// person at this computer are left alone.
    #[test]
    fn a_program_that_hangs_is_ended() {
        assert!(!end_owner_of(HANGS), "there is none yet");
        let mut child = child(&std::env::current_exe().unwrap(), "TaskbarSystemHudTestHangs");
        let window = there_soon(HANGS);
        let asked = window.is_some_and(|w| unsafe { PostMessageW(Some(w), WM_CLOSE, WPARAM(0), LPARAM(0)) }.is_ok());
        std::thread::sleep(Duration::from_secs(1));
        let stays = child.try_wait().unwrap().is_none();
        let ended = end_owner_of(HANGS);
        let gone = child.try_wait().unwrap().is_some();
        let _ = child.kill();
        let _ = child.wait();
        assert!(asked && stays, "it was there, and being asked did not close it: {asked} {stays}");
        assert!(ended && gone && !end_owner_of(HANGS), "{ended} {gone}");
        assert!(gone_soon(|| false) && !gone_soon(|| true));
    }

    #[test]
    fn the_program_file_is_deleted_even_when_it_is_busy_for_a_while() {
        for own_file in [false, true] {
            let (base, program) = installed_folder("delete");
            let folder = program.parent().unwrap();
            std::fs::write(&program, b"x").unwrap();
            if own_file {
                std::fs::write(folder.join("mine.txt"), b"x").unwrap();
            }
            let going = put_aside(&TEST, &program).unwrap();
            let busy = hold(&going);
            delete_soon(&going);
            std::thread::sleep(Duration::from_secs(3));
            assert!(going.exists());
            drop(busy);
            std::thread::sleep(Duration::from_secs(4));
            assert!(!going.exists());
            assert_eq!(folder.exists(), own_file);
            std::fs::remove_dir_all(&base).unwrap();
        }
    }

    /// Two services take one approval, and one question if that is not given. The words fit what is really left, and a service
    /// that another person added is neither removed nor asked about, but named.
    #[test]
    fn what_stays_is_asked_about_once() {
        use crate::early::{ANOTHERS, BOTH_STAY, REST_STAYS, STAYS};
        let safe = |text| crate::lang::safe_question(text, &[]);
        let heat = || tr(SERVICE_STAYS).to_string();
        let other = Some(Whose::Another("100.64.0.5:8770".parse().unwrap()));
        assert_eq!([stay(false, None), stay(true, None)], [vec![], vec![heat()]]);
        assert_eq!([stay(false, Some(Whose::Own)), stay(true, Some(Whose::Own))], [vec![safe(STAYS)], vec![safe(BOTH_STAY)]]);
        assert_eq!([stay(false, Some(Whose::Rest)), stay(true, Some(Whose::Rest))], [vec![safe(REST_STAYS)], vec![heat(), safe(REST_STAYS)]]);
        assert_eq!([stay(false, other), stay(true, other)], [vec![], vec![heat()]]);
        assert_eq!(anothers(other), Some(fill(ANOTHERS, &[&"100.64.0.5:8770"])));
        assert_eq!([None, Some(Whose::Own), Some(Whose::Rest)].map(anothers), [None, None, None]);
        let _own = crate::trial::Settings::new("both");
        crate::early::stand_in::set(Some(("100.64.0.5:8770", "1.2.0", None)), true);
        remove_services(true, crate::early::whose());
        assert_eq!(crate::early::stand_in::asked().len(), 1);
        assert!(!crate::early::trace());
        for (heat, early, asked) in [(true, None, 1), (false, Some(Whose::Own), 1), (false, Some(Whose::Rest), 1), (false, None, 0), (false, other, 0), (true, other, 1)] {
            crate::early::stand_in::set(Some(("100.64.0.5:8770", "1.2.0", Some("S-1-5-21-1-2-3-4"))), true);
            remove_services(heat, early);
            assert_eq!(crate::early::stand_in::asked().len(), asked, "{heat} {early:?}");
            assert!(early != other || crate::early::trace(), "another person's service is still there");
        }
    }

    #[test]
    fn the_installer_asks_one_thing_after_another() {
        let asks = |renew, offer| to_ask(renew, offer).collect::<Vec<_>>();
        assert_eq!(asks(true, true), [crate::early::RENEW, crate::helper::OFFER]);
        assert_eq!((asks(true, false), asks(false, true), asks(false, false)), (vec![crate::early::RENEW], vec![crate::helper::OFFER], vec![]));
    }

    #[test]
    fn a_new_version_replaces_the_old_one_whole_or_not_at_all() {
        let folder = std::env::temp_dir().join(format!("hud-setup-{}", std::process::id()));
        let path = folder.join("deep").join("a.exe");
        assert!(put(&TEST, &path, b"one", Duration::ZERO, &|| false).is_some());
        assert!(put(&TEST, &path, b"two", Duration::ZERO, &|| false).is_some());
        assert_eq!(std::fs::read(&path).unwrap(), b"two");
        let held = hold(&path);
        assert!(put(&TEST, &path, b"three", Duration::ZERO, &|| false).is_none());
        drop(held);
        assert_eq!(std::fs::read(&path).unwrap(), b"two");
        assert_eq!(std::fs::read_dir(path.parent().unwrap()).unwrap().count(), 1);
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
