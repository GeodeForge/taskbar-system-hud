//! What a program changes can stay hidden inside the app that started it. Windows keeps some of what a packaged app and its
//! children write to the registry in a store of that app alone. A setup started that way looks right from where it runs, and
//! nobody else finds it: no entry in Windows Settings, no start at sign-in. So the setup
//! and the uninstall look first, through a service of Windows that runs outside every app, and have Explorer start them again if need be.

use crate::own::Image;
use std::sync::mpsc::{channel, RecvTimeoutError};
use std::time::Duration;
use windows::core::{w, Interface, BSTR, HSTRING, PCWSTR};
use windows::Win32::Foundation::ERROR_SUCCESS;
use windows::Win32::System::Com::*;
use windows::Win32::System::Registry::*;
use windows::Win32::System::Rpc::{RPC_C_AUTHN_WINNT, RPC_C_AUTHZ_NONE};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::System::Wmi::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::{AllowSetForegroundWindow, GetShellWindow, IsHungAppWindow, SW_SHOWNORMAL};

/// Added when Explorer starts the program again, so that this is tried only once.
pub const AGAIN: &str = "--started-again";

/// Whether what this program writes to the registry is hidden from the rest of the computer. False also where Windows gives
/// no answer within some seconds.
pub fn hidden_here() -> bool {
    let (tell, told) = channel();
    std::thread::spawn(move || {
        let _ = tell.send(look());
    });
    told.recv_timeout(Duration::from_secs(10)).ok().flatten().unwrap_or(false)
}

/// Writes a key and asks for it from outside. A key that is there for everybody is asked for first, to know that the answer counts.
fn look() -> Option<bool> {
    let me = crate::own::me()?;
    let outside = Outside::open()?;
    if !outside.has(&format!("{me}\\Software"))? {
        return None;
    }
    let name = format!("Software\\Taskbar System HUD check {}", std::process::id());
    let key = HSTRING::from(&name);
    let mut made = HKEY::default();
    unsafe {
        // Kept in memory only, so that none is left after a cut.
        let new = RegCreateKeyExW(HKEY_CURRENT_USER, &key, None, PCWSTR::null(), REG_OPTION_VOLATILE, KEY_READ, None, &mut made, None);
        if new != ERROR_SUCCESS {
            return None;
        }
        let _ = RegCloseKey(made);
        let seen = outside.has(&format!("{me}\\{name}"));
        let _ = RegDeleteKeyW(HKEY_CURRENT_USER, &key);
        seen.map(|seen| !seen)
    }
}

/// The registry as a program sees it that no app has started.
struct Outside {
    services: IWbemServices,
    question: IWbemClassObject,
}

impl Outside {
    fn open() -> Option<Outside> {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let locator: IWbemLocator = CoCreateInstance(&WbemLocator, None, CLSCTX_INPROC_SERVER).ok()?;
            let nothing = BSTR::new();
            let services = locator.ConnectServer(&BSTR::from("root\\default"), &nothing, &nothing, &nothing, 0, &nothing, None).ok()?;
            CoSetProxyBlanket(&services, RPC_C_AUTHN_WINNT, RPC_C_AUTHZ_NONE, None, RPC_C_AUTHN_LEVEL_CALL, RPC_C_IMP_LEVEL_IMPERSONATE, None, EOAC_NONE)
                .ok()?;
            let (mut class, mut question) = (None, None);
            services.GetObject(&BSTR::from("StdRegProv"), WBEM_GENERIC_FLAG_TYPE(0), None, Some(&mut class), None).ok()?;
            class?.GetMethod(w!("EnumKey"), 0, &mut question, std::ptr::null_mut()).ok()?;
            Some(Outside { services, question: question? })
        }
    }

    /// Whether a key under HKEY_USERS is there. None if that is not known.
    fn has(&self, key: &str) -> Option<bool> {
        unsafe {
            let ask = self.question.SpawnInstance(0).ok()?;
            ask.Put(w!("hDefKey"), 0, &VARIANT::from(HKEY_USERS.0 as usize as u32 as i32), 0).ok()?;
            ask.Put(w!("sSubKeyName"), 0, &VARIANT::from(BSTR::from(key)), 0).ok()?;
            let mut said = None;
            self.services
                .ExecMethod(&BSTR::from("StdRegProv"), &BSTR::from("EnumKey"), WBEM_GENERIC_FLAG_TYPE(0), None, &ask, Some(&mut said), None)
                .ok()?;
            let mut code = VARIANT::default();
            said?.Get(w!("ReturnValue"), 0, &mut code, None, None).ok()?;
            match i32::try_from(&code).ok()? {
                0 => Some(true),
                // ERROR_FILE_NOT_FOUND
                2 => Some(false),
                _ => None,
            }
        }
    }
}

/// Has Explorer start this program again, with this word if there is one. The file is held until then, so that nobody can put
/// another one in its place. False if Explorer is not there, hangs or refuses.
pub fn start(word: Option<&str>) -> bool {
    let Some(held) = Image::hold() else { return false };
    let Some(program) = held.path() else { return false };
    let words = word.into_iter().chain([AGAIN]).collect::<Vec<_>>().join(" ");
    by_explorer(&HSTRING::from(program.as_os_str()).to_string_lossy(), &words, SW_SHOWNORMAL.0)
}

fn by_explorer(program: &str, words: &str, show: i32) -> bool {
    let (tell, told) = channel();
    let (program, words) = (program.to_string(), words.to_string());
    std::thread::spawn(move || {
        let _ = tell.send(ask_explorer(&program, &words, show).is_ok());
    });
    loop {
        match told.recv_timeout(Duration::from_secs(1)) {
            Ok(done) => return done,
            Err(RecvTimeoutError::Disconnected) => return false,
            // Windows may have a question of its own about the file, so an Explorer that answers is waited for.
            Err(RecvTimeoutError::Timeout) => {
                let desktop = unsafe { GetShellWindow() };
                if desktop.is_invalid() || unsafe { IsHungAppWindow(desktop) }.as_bool() {
                    return false;
                }
            }
        }
    }
}

fn ask_explorer(program: &str, words: &str, show: i32) -> windows::core::Result<()> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let open: IShellWindows = CoCreateInstance(&ShellWindows, None, CLSCTX_LOCAL_SERVER)?;
        let nothing = VARIANT::default();
        let mut window = 0;
        let desktop = open.FindWindowSW(&VARIANT::from(0), &nothing, SWC_DESKTOP, &mut window, SWFO_NEEDDISPATCH)?;
        let browser: IShellBrowser = desktop.cast::<IServiceProvider>()?.QueryService(&SID_STopLevelBrowser)?;
        let background: IDispatch = browser.QueryActiveShellView()?.GetItemObject(SVGIO_BACKGROUND)?;
        let shell: IShellDispatch2 = background.cast::<IShellFolderViewDual>()?.Application()?.cast()?;
        // The new program's question should come to the front.
        let _ = AllowSetForegroundWindow(u32::MAX);
        shell.ShellExecute(&BSTR::from(program), &VARIANT::from(BSTR::from(words)), &nothing, &nothing, &VARIANT::from(show))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    const CHILD: &str = "hud-started-by-explorer.exe";

    #[test]
    fn the_registry_is_read_from_outside() {
        let me = crate::own::me().unwrap();
        let outside = Outside::open().unwrap();
        assert_eq!(outside.has(&format!("{me}\\Software\\Microsoft")), Some(true));
        assert_eq!(outside.has(&format!("{me}\\Software\\Taskbar System HUD, not there")), Some(false));
        assert!(look().is_some(), "it is known whether this program is shut in");
        let left = format!("{me}\\Software\\Taskbar System HUD check {}", std::process::id());
        assert_eq!(outside.has(&left), Some(false));
    }

    /// Says beside its own file what it found. Only the copy that the next test makes does so.
    #[test]
    #[ignore = "a part of the next test, which has Explorer start it"]
    fn child_of_explorer() {
        let here = std::env::current_exe().unwrap();
        if here.ends_with(CHILD) {
            let said = format!("{:?} {}", look(), std::env::args().any(|a| a == "child_of_explorer"));
            std::fs::write(here.with_extension("part"), said).unwrap();
            std::fs::rename(here.with_extension("part"), here.with_extension("txt")).unwrap();
        }
    }

    /// Where these tests are started from inside a packaged app, the first answer is that this program is shut in. Started by Explorer
    /// it never is.
    #[test]
    fn a_program_that_explorer_starts_is_seen_by_everybody() {
        let folder: PathBuf = std::env::temp_dir().join(format!("hud-outside-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let program = folder.join(CHILD);
        std::fs::copy(std::env::current_exe().unwrap(), &program).unwrap();
        println!("shut in here: {:?}", look());
        assert!(by_explorer(program.to_str().unwrap(), "child_of_explorer --ignored", 0));
        let answer = program.with_extension("txt");
        let said = (0..300).find_map(|_| {
            std::thread::sleep(Duration::from_millis(100));
            std::fs::read_to_string(&answer).ok()
        });
        assert_eq!(said.as_deref(), Some("Some(false) true"));
        for _ in 0..50 {
            if std::fs::remove_dir_all(&folder).is_ok() {
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        assert!(!folder.exists());
    }
}
