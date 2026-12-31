//! For the tests of what the windows save: a settings key of the test's own, saves that are refused, and answers to
//! the questions a window asks. All of it is for the test's own thread, so tests can run side by side, and no test
//! touches the settings of the person at this computer.

use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::System::Registry::{RegDeleteKeyW, RegDeleteTreeW, HKEY_CURRENT_USER};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::Input::KeyboardAndMouse::GetFocus;
use windows::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, IsDialogMessageW, PeekMessageW, MESSAGEBOX_RESULT, MSG, PM_REMOVE, WM_KEYDOWN, WM_SYSKEYDOWN,
};

thread_local! {
    static KEY: Cell<Option<PCWSTR>> = const { Cell::new(None) };
    static NUMBER: Cell<Option<isize>> = const { Cell::new(None) };
    static REFUSED: Cell<bool> = const { Cell::new(false) };
    static ASKED: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    static ANSWER: Cell<MESSAGEBOX_RESULT> = const { Cell::new(MESSAGEBOX_RESULT(0)) };
    static DOCUMENTS: RefCell<Option<PathBuf>> = const { RefCell::new(None) };
    static DRIVES: RefCell<Vec<(PathBuf, u32)>> = const { RefCell::new(Vec::new()) };
}

/// A console program that a test starts. The test program has no console, so without the flag Windows opens a window for it.
pub fn hidden(program: &str) -> std::process::Command {
    let mut command = std::process::Command::new(program);
    std::os::windows::process::CommandExt::creation_flags(&mut command, 0x0800_0000);
    command
}

/// Runs a test's work on a desktop of its own, where its windows cannot be seen and cannot take the keyboard.
pub fn out_of_sight(name: &str, work: impl FnOnce() + Send) {
    #[link(name = "user32")]
    unsafe extern "system" {
        fn CreateDesktopW(name: PCWSTR, device: PCWSTR, mode: *const u8, flags: u32, access: u32, security: *const u8) -> isize;
        fn SetThreadDesktop(desktop: isize) -> i32;
        fn CloseDesktop(desktop: isize) -> i32;
    }
    const GENERIC_ALL: u32 = 0x1000_0000;
    let name = HSTRING::from(format!("HudTests-{name}-{}", std::process::id()));
    let desktop = unsafe { CreateDesktopW(PCWSTR(name.as_ptr()), PCWSTR::null(), std::ptr::null(), 0, GENERIC_ALL, std::ptr::null()) };
    assert!(desktop != 0, "no desktop for the test");
    let done = std::thread::scope(|s| {
        s.spawn(|| {
            assert!(unsafe { SetThreadDesktop(desktop) } != 0);
            work();
        })
        .join()
    });
    unsafe { CloseDesktop(desktop) };
    if let Err(why) = done {
        std::panic::resume_unwind(why);
    }
}

/// Presses Tab in a window as Windows hands it over, and gives the part that has the keyboard then. While nothing has it a key
/// comes to the window as a system key.
pub unsafe fn tab(window: HWND) -> HWND {
    let at = GetFocus();
    let (to, key) = if at.is_invalid() { (window, WM_SYSKEYDOWN) } else { (at, WM_KEYDOWN) };
    let msg = MSG { hwnd: to, message: key, wParam: WPARAM(9), lParam: LPARAM(1), ..Default::default() };
    if !IsDialogMessageW(window, &msg).as_bool() {
        DispatchMessageW(&msg);
    }
    GetFocus()
}

/// Hands a window its messages until this one has come.
pub unsafe fn until(window: HWND, wanted: u32) {
    for _ in 0..4000 {
        let mut msg = MSG::default();
        while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
            DispatchMessageW(&msg);
            if msg.hwnd == window && msg.message == wanted {
                return;
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    panic!("no answer");
}

/// While it lives, the settings are read from and saved to an empty key, and an empty folder stands in for Documents.
pub struct Settings {
    key: HSTRING,
    folder: PathBuf,
}

impl Settings {
    pub fn new(name: &str) -> Settings {
        let key = HSTRING::from(format!("Software\\Taskbar System HUD Tests\\{name} {}", std::process::id()));
        let folder = std::env::temp_dir().join(format!("hud-documents-{name}-{}", std::process::id()));
        let all = Settings { key, folder };
        all.empty();
        all.documents_at(all.folder.clone());
        KEY.set(Some(PCWSTR(all.key.as_ptr())));
        NUMBER.set(Some(TESTS.fetch_add(1, std::sync::atomic::Ordering::SeqCst)));
        ASKED.take();
        all
    }

    fn empty(&self) {
        let _ = unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, &self.key) };
        let _ = std::fs::remove_dir_all(&self.folder);
    }

    /// Windows refuses every save from now on, or takes them again.
    pub fn refuse(&self, refused: bool) {
        REFUSED.set(refused);
    }

    /// This folder stands in for Documents from now on.
    pub fn documents_at(&self, folder: PathBuf) {
        DOCUMENTS.set(Some(folder));
    }

    /// A folder stands in for a drive with this number from now on.
    pub fn drive_at(&self, folder: &Path, number: u32) {
        DRIVES.with_borrow_mut(|d| {
            d.retain(|(f, _)| f != folder);
            d.push((folder.into(), number));
        });
    }

    /// How the questions from now on are answered.
    pub fn answer(&self, answer: MESSAGEBOX_RESULT) {
        ANSWER.set(answer);
    }

    /// What was said or asked in message boxes since this was last called.
    pub fn asked(&self) -> Vec<String> {
        ASKED.take()
    }
}

impl Drop for Settings {
    fn drop(&mut self) {
        KEY.set(None);
        NUMBER.set(None);
        REFUSED.set(false);
        DOCUMENTS.set(None);
        DRIVES.take();
        self.empty();
        // The folder of these keys goes with the last of them; Windows keeps it while it holds one.
        let _ = unsafe { RegDeleteKeyW(HKEY_CURRENT_USER, w!("Software\\Taskbar System HUD Tests")) };
    }
}

pub fn key(as_it_is: PCWSTR) -> PCWSTR {
    let own = unsafe { as_it_is.as_wide() == crate::OWN_KEY.as_wide() };
    KEY.get().filter(|_| own).unwrap_or(as_it_is)
}

static SAVES: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// Something is being saved, by whichever thread.
pub fn count() {
    SAVES.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
}

/// How often something was saved since this program started.
pub fn saves() -> usize {
    SAVES.load(std::sync::atomic::Ordering::SeqCst)
}

pub fn refused() -> bool {
    REFUSED.get()
}

/// Whether the test on this thread has no settings of its own.
pub fn none() -> bool {
    KEY.get().is_none()
}

static TESTS: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(1);

/// Tells the test on this thread, or the one it works for, from every other of this run, also from those that are over.
pub fn number() -> Option<isize> {
    NUMBER.get()
}

/// The folder that stands in for Documents.
pub fn documents() -> Option<PathBuf> {
    DOCUMENTS.with_borrow(|d| d.clone())
}

/// The number of the drive that a folder stands in for.
pub fn drive(place: &Path) -> Option<u32> {
    DRIVES.with_borrow(|d| d.iter().find(|(f, _)| place.starts_with(f)).map(|d| d.1))
}

/// What a test has of its own, for a thread that works for the test while it waits.
pub struct Lent {
    key: Option<isize>,
    number: Option<isize>,
    refused: bool,
    documents: Option<PathBuf>,
    drives: Vec<(PathBuf, u32)>,
}

pub fn lend() -> Lent {
    Lent { key: KEY.get().map(|k| k.0 as isize), number: number(), refused: REFUSED.get(), documents: documents(), drives: DRIVES.with_borrow(|d| d.clone()) }
}

impl Lent {
    pub fn take(self) {
        KEY.set(self.key.map(|k| PCWSTR(k as *const u16)));
        NUMBER.set(self.number);
        REFUSED.set(self.refused);
        DOCUMENTS.set(self.documents);
        DRIVES.set(self.drives);
    }
}

/// The answer to a question, or none where no test looks after them.
pub fn answer(text: &str) -> Option<MESSAGEBOX_RESULT> {
    KEY.get()?;
    ASKED.with_borrow_mut(|a| a.push(text.to_string()));
    Some(ANSWER.get())
}

/// No test is taken for one that is over, whose key may have stood at the same place in memory.
#[test]
fn every_test_has_a_number_of_its_own() {
    let all: Vec<_> = (0..40).map(|_| (Settings::new("number"), number().unwrap()).1).collect();
    let mut each = all.clone();
    each.sort();
    each.dedup();
    assert_eq!(each.len(), all.len());
    assert_eq!(number(), None);
}
