//! The settings window. It runs on its own, apart from the meters, and tells them when something was saved.
//!
//! A switch or a choice is saved as soon as it changes. Save is only for what is typed, and for the choices that mean
//! nothing without it (`Typed`), so nothing half typed takes effect and closing loses nothing without a word.
//!
//! Its parts stay real Windows controls, so the keyboard and screen readers work with them as usual; only the paint
//! is ours. Under the GeodeForge band the choices sit on cards in two columns: a tick box is drawn as a switch, round
//! choices join into one bar, and each drop-down's closed box is painted to match the address boxes.

use crate::smooth::rounded;
use crate::choices::{daily_data, in_hours, in_minutes, Choices, Term, MOST};
use crate::lang::{self, fill, safe_question, tr};
use crate::log;
use crate::look::{ask, at_once, at_once_in, bring_forward, control, gdi, may_close, mix, name_close, not_saved, register, Look, Palette, Rgb, SPEAK};
use crate::place::Spot;
use crate::remote::{Show, Wanted};
use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::sync::atomic::{AtomicI32, Ordering};
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::SystemServices::{SS_CENTER, SS_CENTERIMAGE, SS_EDITCONTROL, SS_LEFT, SS_NOPREFIX, SS_PATHELLIPSIS};
use windows::Win32::UI::Controls::*;
use windows::Win32::UI::HiDpi::{AdjustWindowRectExForDpi, GetDpiForSystem, GetDpiForWindow, GetSystemMetricsForDpi};
use windows::Win32::UI::Input::KeyboardAndMouse::{EnableWindow, GetFocus, SetFocus, VK_DOWN, VK_UP};
use windows::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass, ShellExecuteW};
use windows::Win32::UI::WindowsAndMessaging::*;

pub const ASK: &str = "--settings";
pub const CLASS: PCWSTR = w!("TaskbarSystemHudSettings");
const TITLE: &str = "Taskbar System HUD settings";
/// Where "Contact us" leads: the studio's forum, searched for the product's posts.
pub const FORUM: &str = "https://github.com/GeodeForge/geodeforge/discussions?discussions_q=HUD";

/// The window's inside at 100%, below the band. It is the same in every language: the line that says a machine
/// translated the words has its own place in the right-hand column.
const WIDE: i32 = 940;
const HIGH: i32 = 526;
/// On a screen narrower than the window, such as one stood upright, the right-hand column goes under the left one:
/// this far left and this far down, in a window this wide and this tall.
const UNDER: (i32, i32) = (460, 496);
/// The row of Save and Cancel, which in one column sits closer under the last card.
const FOOT: i32 = 484;
const FOOT_UP: i32 = 12;
const ONE_WIDE: i32 = 480;
const ONE_HIGH: i32 = 1010;
/// What is left of the wheel's turns over the list, for a touchpad's small ones.
static WHEEL_LEFT: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);
static ONE_COLUMN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn one_column() -> bool {
    ONE_COLUMN.load(Ordering::Relaxed)
}

/// A part's or a card's place in the layout in use.
fn moved((x, y, w, h): Area, one: bool) -> Area {
    if one && x >= ONE_WIDE {
        (x - UNDER.0, y + UNDER.1 - if y >= FOOT { FOOT_UP } else { 0 }, w, h)
    } else {
        (x, y, w, h)
    }
}
/// The GeodeForge band above everything else.
const BAND: i32 = crate::band::HEIGHT;
/// The band's height as shown: none on a screen too short for the window with it, so Save and Cancel stay in view.
static BAND_SHOWN: AtomicI32 = AtomicI32::new(BAND);

fn band() -> i32 {
    BAND_SHOWN.load(Ordering::Relaxed)
}
const STYLE: WINDOW_STYLE =
    WINDOW_STYLE(WS_CAPTION.0 | WS_SYSMENU.0 | WS_MINIMIZEBOX.0 | WS_MAXIMIZEBOX.0 | WS_THICKFRAME.0 | WS_VSCROLL.0 | WS_CLIPCHILDREN.0);

/// Where the content sits in the window, which a person sizes freely: this far from the left, in units at 100%, to
/// centre it, and scrolled up this many pixels when the window is shorter than it.
static SHIFT_X: AtomicI32 = AtomicI32::new(0);
static SCROLL: AtomicI32 = AtomicI32::new(0);
/// Whether Contact us sits under the band, for want of room beside it.
static CONTACT_UNDER: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// Whether the window opens maximized, as it was when last closed.
static MAXIMIZED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// Set while the layout is being made, so that the scroll bar it shows or hides does not start it again.
static LAYING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// The least height a person can make the window, at 100%.
const LEAST_HIGH: i32 = 320;

/// A place in the content, at 100%, in the window's pixels.
fn at_x(look: &Look, x: i32) -> i32 {
    look.px(x + SHIFT_X.load(Ordering::Relaxed))
}

fn at_y(look: &Look, y: i32) -> i32 {
    look.px(y + band()) - SCROLL.load(Ordering::Relaxed)
}

/// A point in the window's pixels, as a place in the content at 100%.
fn content_point(look: &Look, x: i32, y: i32) -> (i32, i32) {
    ((x as f32 / look.scale) as i32 - SHIFT_X.load(Ordering::Relaxed), ((y + SCROLL.load(Ordering::Relaxed)) as f32 / look.scale) as i32 - band())
}

/// A little more than the 40 KB that a full day of real readings comes to.
const DAY_KB: f64 = 45.0;
/// What each listed computer's eleven columns add to a day, with room to spare.
const OTHER_KB: f64 = 40.0;

const SAVE: usize = IDOK.0 as usize;
const CANCEL: usize = IDCANCEL.0 as usize;
const FOLDER: usize = 10;
const CONTACT: usize = 11;
const TOP: usize = 20;
const EVERY: usize = 21;
const HOURS: usize = 22;
const MINUTES: usize = 23;
const DATA: usize = 24;
const LOG: usize = 30;
const KEEP: usize = 31;
const TERM: usize = 32;
/// The folder finished days go to, and the button that chooses another.
const CHANGE: usize = 35;
const WHERE: usize = 36;
/// At how much charge an unplugged laptop gives a notice, in percent.
const KINDS: usize = 64;
/// Deletes everything in the archive, after asking; shown while the archive holds something.
const CLEAR: usize = 61;
const NAMES: usize = 37;
const ROOM: usize = 38;
const OTHERS_NOTE: usize = 41;
const MACHINE: usize = 42;
const SHARE: usize = 43;
const SHARE_NOTE: usize = 44;
const WARNING: usize = 49;
/// This computer's row at the top of the list: its name and how its meters are shown.
const OWN_WORDS: usize = 45;
const OWN_CHOICE: usize = 46;
/// Where on the taskbar the meters go (place::Spot), the first row of the Computers card.
const SPOT_WORDS: usize = 39;
const SPOT_CHOICE: usize = 40;
/// The alerts' switch and what it covers.
const ALERTS: usize = 47;
const ALERTS_NOTE: usize = 48;
/// Lets the computers that show these meters see the hardware address that wakes this one (more.rs).
const WAKE: usize = 62;
/// Opens the window with each computer's drive limits (limits.rs), in the Alerts card's title row.
const LIMITS: usize = 63;
/// Opens the window for alerts on the phone (phone_box.rs), beside it.
const PHONE: usize = 65;
/// Opens the window for what else is watched (watched_box.rs), beside them.
const WATCH: usize = 66;
const WORDS: usize = 50;
const ALT_NOTE: usize = 60;
/// Whether the words follow Windows or are English (lang.rs), in the Computers card's title row, at the window's top right.
const LANGUAGE_WORDS: usize = 67;
const LANGUAGE: usize = 68;
const LANGUAGES: [&str; 2] = [texts!("Same as Windows"), "English"];
/// The rows of the list of other computers: three at a time, scrolled through all sixteen. Each slot shows the row at
/// its place below the first row in view.
const PLACE: usize = 100;
const ADDRESS: usize = 110;
const CHOICE: usize = 120;
const SLOTS: usize = 3;
const ROW: i32 = 32;
const OTHERS: usize = crate::remote::MOST;

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    /// Words before a box or a bar of choices.
    Words,
    /// The number before an other computer's address.
    Place,
    Note,
    Warning,
    /// A tick box, drawn as a switch.
    Switch,
    /// The first of a bar of choices, and the others in it.
    First,
    Other,
    Number,
    /// A folder, shortened in its middle when it is long.
    Path,
    /// A box for an address.
    Text,
    /// A drop-down list.
    Choice,
    Button,
    Main,
    /// A button drawn as a link.
    Link,
}

type Area = (i32, i32, i32, i32);
type Item = (usize, Kind, &'static str, Area);

/// Each part, its English words, and its place and size at 100%, in the order Tab goes through them. The words are
/// translated when the part is made. A box's place is that of its frame; the box itself sits inside it.
const ITEMS: [Item; 51] = [
    (TOP, Kind::Switch, texts!("&Show the top speed on the Net meter"), (36, 56, 408, 28)),
    (WORDS, Kind::Words, texts!("&Check it every"), (36, 88, 120, 28)),
    (EVERY, Kind::Number, "", (160, 88, 48, 28)),
    (HOURS, Kind::First, texts!("&hours"), (222, 88, 80, 28)),
    (MINUTES, Kind::Other, texts!("&minutes"), (302, 88, 92, 28)),
    (DATA, Kind::Note, "", (36, 120, 408, 20)),
    // In the Logs card's title row, at the right, while the archive holds something.
    (CLEAR, Kind::Link, texts!("Clear the archive"), (300, 160, 144, 35)),
    (LOG, Kind::Switch, texts!("&Keep a log of the readings"), (36, 200, 250, 28)),
    (FOLDER, Kind::Button, texts!("Open the log &folder"), (294, 200, 150, 28)),
    (WORDS + 1, Kind::Words, texts!("Ke&ep each day for"), (36, 232, 120, 28)),
    (KEEP, Kind::Number, "", (160, 232, 48, 28)),
    (TERM, Kind::First, texts!("&days"), (222, 232, 70, 28)),
    (TERM + 1, Kind::Other, texts!("m&onths"), (292, 232, 80, 28)),
    (TERM + 2, Kind::Other, texts!("&years"), (372, 232, 72, 28)),
    (WORDS + 2, Kind::Words, texts!("Folder"), (36, 264, 72, 28)),
    (WHERE, Kind::Path, "", (112, 264, 220, 28)),
    (CHANGE, Kind::Button, texts!("Chan&ge"), (344, 264, 100, 28)),
    (NAMES, Kind::Switch, texts!("&Record the name of the network, such as your Wi-Fi"), (36, 296, 408, 28)),
    (ROOM, Kind::Note, "", (36, 328, 408, 38)),
    (WATCH, Kind::Link, crate::watched_box::LINK, (136, 394, 80, 28)),
    (PHONE, Kind::Link, crate::phone_box::LINK, (218, 394, 84, 28)),
    (LIMITS, Kind::Link, crate::limits::TITLE, (304, 394, 140, 28)),
    (ALERTS, Kind::Switch, texts!("Show a &Windows notice when something needs attention"), (36, 426, 408, 28)),
    (ALERTS_NOTE, Kind::Note, texts!("Choose which warnings you want and when each one starts."), (36, 454, 270, 38)),
    (KINDS, Kind::Button, crate::warn_box::LINK, (312, 458, 132, 28)),
    (LANGUAGE_WORDS, Kind::Words, texts!("L&anguage"), (650, 18, 72, 28)),
    (LANGUAGE, Kind::Choice, "", (728, 18, 176, 28)),
    // Where the meters go, then this computer first, in the same list as the others, with the same choice.
    (SPOT_WORDS, Kind::Words, texts!("Where o&n the taskbar"), (496, 56, 222, 28)),
    (SPOT_CHOICE, Kind::Choice, "", (728, 56, 176, 28)),
    (OWN_WORDS, Kind::Words, texts!("This com&puter"), (496, 88, 222, 28)),
    (OWN_CHOICE, Kind::Choice, "", (728, 88, 176, 28)),
    (PLACE, Kind::Place, "", (496, 120, 22, 28)),
    (ADDRESS, Kind::Text, "", (522, 120, 196, 28)),
    (CHOICE, Kind::Choice, "", (728, 120, 176, 28)),
    (PLACE + 1, Kind::Place, "", (496, 152, 22, 28)),
    (ADDRESS + 1, Kind::Text, "", (522, 152, 196, 28)),
    (CHOICE + 1, Kind::Choice, "", (728, 152, 176, 28)),
    (PLACE + 2, Kind::Place, "", (496, 184, 22, 28)),
    (ADDRESS + 2, Kind::Text, "", (522, 184, 196, 28)),
    (CHOICE + 2, Kind::Choice, "", (728, 184, 176, 28)),
    (OTHERS_NOTE, Kind::Note, texts!("Type the addresses at which up to sixteen other computers share their meters. If the place you chose has no space, the meters move to where there is some. Click them or the icon to see all in a panel."), (496, 220, 408, 58)),
    (WORDS + 4, Kind::Words, texts!("A&t"), (496, 336, 80, 28)),
    (SHARE, Kind::Text, "", (580, 336, 324, 28)),
    (SHARE_NOTE, Kind::Note, texts!("Type this computer's own address and a port, such as 100.64.0.5:8770. Everybody who can reach it can read these meters. Windows may ask you to allow it. Leave it empty to share nothing."), (496, 366, 408, 56)),
    (WAKE, Kind::Switch, texts!("&Let them wake this computer from sleep"), (496, 422, 408, 35)),
    // Shown in the note's place, when the meters could not share at the address in the box.
    (WARNING, Kind::Warning, "", (520, 368, 384, 78)),
    // In a translation, the line that a machine made it, in the middle under the Share card.
    (MACHINE, Kind::Note, "", (480, 465, 440, 19)),
    // At the left of the bottom row, how to see the keyboard shortcuts. The width given is the most it may take;
    // without the band, Contact us follows its words (ALT_AT).
    (ALT_NOTE, Kind::Note, texts!("Press Alt to see the keyboard shortcuts."), (20, 503, 482, 19)),
    (SAVE, Kind::Main, texts!("Save"), (734, FOOT, 88, 32)),
    (CANCEL, Kind::Button, texts!("Cancel"), (832, FOOT, 88, 32)),
    // At the right end of the band (placed); here only on a screen too short for the band.
    (CONTACT, Kind::Link, texts!("Contact us"), (518, FOOT, 200, 32)),
];

/// The cards behind the parts: a Segoe Fluent Icons glyph, the title and the place at 100%.
const CARDS: [(&str, &str, Area); 5] = [
    ("\u{ec4a}", texts!("Top speed"), (20, 12, 440, 136)),
    ("\u{e81c}", texts!("Logs"), (20, 156, 440, 218)),
    ("\u{e977}", texts!("Computers"), (480, 12, 440, 272)),
    ("\u{e72d}", texts!("Share these meters"), (480, 292, 440, 172)),
    ("\u{ea8f}", texts!("Alerts"), (20, 382, 440, 116)),
];
/// The scroll bar beside the rows, at 100%: its left edge, width, top and height.
const TRACK: Area = (908, 120, 6, SLOTS as i32 * ROW - 4);
/// Where a card's title starts, and how much it leaves at the right.
const TITLE_AT: i32 = 44;
const WARN_GLYPH: &str = "\u{e7ba}";
const CHEVRON: &str = "\u{e70d}";
const OPEN_NEW: &str = "\u{e8a7}";

/// What waits for Save: the addresses and figures typed, and the choices that say nothing without them. Those are the
/// unit beside a figure, and how a computer is shown whose address is not saved yet.
#[derive(Clone, Default, PartialEq, Debug)]
struct Typed {
    every: (String, bool),
    keep: (String, usize),
    share: String,
    /// The other computers; a row without an address counts as empty, whatever is chosen beside it.
    rows: Vec<(String, usize)>,
}

struct State {
    look: RefCell<Look>,
    /// What was typed when the window opened or was last saved: Save is greyed while it is the same.
    saved: RefCell<Typed>,
    /// This computer's choice and the meters' place as last saved, by their lines in the drop-downs.
    picks: Cell<(usize, usize)>,
    used: Cell<u64>,
    /// The folder finished days go to.
    place: RefCell<PathBuf>,
    /// Whether that folder can be written to now. Until it can, finished days wait in the program's own folder.
    away: Cell<bool>,
    /// All sixteen rows of the list of other computers: the address typed and the place in Show::ALL chosen.
    rows: RefCell<Vec<(String, usize)>>,
    /// The first row in view.
    top: std::cell::Cell<usize>,
    /// The rows are being put into the slots: what the boxes say of it is nothing that was typed.
    turning: Cell<bool>,
}

#[cfg(test)]
thread_local! {
    /// How many windows' states were freed.
    static FREED: Cell<usize> = const { Cell::new(0) };
    /// How many pictures had to be drawn again (show_at_once).
    static AROUND: Cell<usize> = const { Cell::new(0) };
}

#[cfg(test)]
impl Drop for State {
    fn drop(&mut self) {
        FREED.set(FREED.get() + 1);
    }
}

pub fn show() {
    unsafe {
        if bring_forward(CLASS) {
            return;
        }
        let Some(instance) = register(CLASS, Some(on_message), IDC_ARROW) else { return };
        let made = CreateWindowExW(
            WS_EX_CONTROLPARENT | WS_EX_DLGMODALFRAME,
            CLASS,
            &HSTRING::from(tr(TITLE)),
            STYLE,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            0,
            0,
            None,
            None,
            Some(instance),
            None,
        );
        let Ok(window) = made else { return };
        // The shortcut letters are underlined only once Alt is pressed, as in Windows' own windows.
        SendMessageW(window, WM_CHANGEUISTATE, Some(WPARAM((UIS_INITIALIZE | (UISF_HIDEACCEL | UISF_HIDEFOCUS) << 16) as usize)), None);
        let _ = ShowWindow(window, if MAXIMIZED.load(Ordering::Relaxed) { SW_SHOWMAXIMIZED } else { SW_SHOW });
        let _ = SetForegroundWindow(window);
        let mut msg = MSG::default();
        let mut focus = HWND::default();
        while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
            if !IsDialogMessageW(window, &msg).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            // A part reached with the keyboard is scrolled into view.
            let now = GetFocus();
            if now != focus {
                focus = now;
                show_part(window, now);
            }
        }
    }
}

unsafe fn item(window: HWND, id: usize) -> HWND {
    GetDlgItem(Some(window), id as i32).unwrap_or_default()
}

unsafe fn ticked(window: HWND, id: usize) -> bool {
    SendMessageW(item(window, id), BM_GETCHECK, None, None).0 == 1
}

unsafe fn tick(window: HWND, id: usize, on: bool) {
    SendMessageW(item(window, id), BM_SETCHECK, Some(WPARAM(on as usize)), None);
}

unsafe fn say(window: HWND, id: usize, text: &str) {
    let _ = SetWindowTextW(item(window, id), &HSTRING::from(text));
}

unsafe fn text_of(window: HWND, id: usize) -> String {
    let mut text = [0u16; 128];
    let length = GetWindowTextW(item(window, id), &mut text) as usize;
    String::from_utf16_lossy(&text[..length]).trim().to_string()
}

/// The unit chosen for how long days are kept.
unsafe fn term(window: HWND) -> Term {
    Term::ALL.into_iter().find(|t| ticked(window, TERM + *t as usize)).unwrap_or(Term::Years)
}

/// The least and the most that a number box takes.
unsafe fn limits_of(window: HWND, id: usize) -> (u32, u32) {
    match id {
        KEEP => (1, term(window).most()),
        _ => (1, MOST),
    }
}

unsafe fn number(window: HWND, id: usize) -> Option<u32> {
    let (least, most) = limits_of(window, id);
    text_of(window, id).parse().ok().filter(|n| (least..=most).contains(n))
}

/// The words of a drop-down's lines: where the meters go for the place choice, how a computer is shown for the rest.
fn options(id: usize) -> Vec<&'static str> {
    match id {
        SPOT_CHOICE => Spot::ALL.iter().map(|(_, w)| *w).collect(),
        LANGUAGE => LANGUAGES.to_vec(),
        _ => Show::ALL.iter().map(|(_, w)| *w).collect(),
    }
}

/// What a look at the log's folders found. It is made apart from the window, which a drive or share that does not answer
/// would otherwise hold up.
#[derive(Clone)]
struct Found {
    /// The bytes in use.
    used: u64,
    /// Whether the archive holds anything.
    full: bool,
    /// Whether the archive's folder is out of reach.
    away: bool,
    /// The folder shown when the look began, and the one that the archive is in, which only a look at the folders tells.
    shown: PathBuf,
    place: PathBuf,
    /// Whether the person is to be asked whose the days in Documents are (archive::whose).
    whose: bool,
}
static FOUND: std::sync::Mutex<Found> =
    std::sync::Mutex::new(Found { used: 0, full: false, away: false, shown: PathBuf::new(), place: PathBuf::new(), whose: false });
const LOOKED: u32 = WM_APP + 1;
/// The timer by which the window looks how the listed computers answer.
const LOOK_AGAIN: usize = 1;

unsafe fn look_at_log(window: HWND) {
    let Some(state) = state(window) else { return };
    let (shown, to) = (state.place.borrow().clone(), window.0 as isize);
    std::thread::spawn(move || {
        // A test's window shows the test's own folder, which this thread does not know of.
        let (place, whose) = if cfg!(test) { (shown.clone(), false) } else { (crate::archive::place().unwrap_or_else(|| shown.clone()), crate::archive::whose().is_some()) };
        let Some(places) = places_at(&place) else { return };
        let away = places.archive.as_ref().is_some_and(|a| !log::can_be_there(a) || (log::waiting(&places) && !crate::archive::can_write(a)));
        *FOUND.lock().unwrap() = Found { used: log::size(&places), full: log::archive_size(&places) > 0, away, shown, place, whose };
        let _ = PostMessageW(Some(HWND(to as *mut _)), LOOKED, WPARAM(0), LPARAM(0));
    });
}

/// Takes up what the look found.
unsafe fn looked(window: HWND) {
    let Some(state) = state(window) else { return };
    let found = FOUND.lock().unwrap().clone();
    state.used.set(found.used);
    state.away.set(found.away);
    // Unless the person has chosen another folder since.
    if found.place != found.shown && *state.place.borrow() == found.shown {
        show_folder(window, found.place);
    }
    show_clear(window);
    explain(window);
    // Not over another question, which has the window out of use.
    use windows::Win32::UI::Input::KeyboardAndMouse::IsWindowEnabled;
    if found.whose && ticked(window, LOG) && IsWindowEnabled(window).as_bool() {
        if let Some(folder) = ask_whose(window) {
            show_folder(window, folder);
            look_at_log(window);
        }
    }
}

unsafe fn show_folder(window: HWND, place: PathBuf) {
    say(window, WHERE, &place.to_string_lossy());
    if let Some(state) = state(window) {
        *state.place.borrow_mut() = place;
    }
}

/// Asks whose the days are in the folder in Documents with this computer's name, if they bear another mark and the person
/// was not asked before. Gives the folder if this computer took it over. For the log window too.
pub unsafe fn ask_whose(window: HWND) -> Option<PathBuf> {
    let place = apart(window, crate::archive::whose)?;
    let question = fill("The folder {0} already holds days of a log. They are from another computer with the same name, or from this one before Windows was installed again. Do you want to use this folder?\n\nYes: this computer takes over the folder, shows those days and adds its own.\n\nNo: nothing in the folder is changed. This computer keeps its days in another folder beside it.", &[&place.display()]);
    if ask(window, &question, MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2) != IDYES {
        if !crate::archive::not_ours(&place) {
            not_saved(window);
        }
        return None;
    }
    if !may_delete(window, &place, Choices::read()) {
        return None;
    }
    let at = place.clone();
    if !apart(window, move || crate::archive::take_over(&at)) {
        ask(window, tr("The program could not write to that folder. Please choose another one."), MB_ICONWARNING);
        return None;
    }
    crate::tell_meters();
    Some(place)
}

/// Where the log is, with the archive at the place shown in the window.
fn places_at(place: &std::path::Path) -> Option<log::Places> {
    let place = (!place.as_os_str().is_empty()).then(|| place.to_path_buf());
    log::folder().map(|own| crate::archive::places_with(own, place))
}

/// Does work that a drive or share may hold up on a thread of its own. The window is out of use until it is done, and
/// still draws itself, so Windows does not call it stuck.
unsafe fn apart<T: Send + 'static>(window: HWND, work: impl FnOnce() -> T + Send + 'static) -> T {
    let _at_work = crate::look::AtWork::on(window);
    let (done, wait) = std::sync::mpsc::channel();
    #[cfg(test)]
    let lent = crate::trial::lend();
    std::thread::spawn(move || {
        #[cfg(test)]
        lent.take();
        let _ = done.send(work());
    });
    let (mut closing, mut quit, focus) = (false, None, GetFocus());
    let _ = EnableWindow(window, false);
    let result = loop {
        if let Ok(result) = wait.recv_timeout(std::time::Duration::from_millis(15)) {
            break result;
        }
        let mut msg = MSG::default();
        while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
            match msg.message {
                WM_QUIT => quit = Some(msg.wParam.0 as i32),
                // The window has to outlast the work.
                WM_CLOSE if msg.hwnd == window => closing = true,
                _ => {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
        }
    };
    let _ = EnableWindow(window, true);
    // Someone at the keyboard goes on from the same part. After a question it is the window itself that has the keyboard.
    if focus == window || IsChild(window, focus).as_bool() {
        let _ = SetFocus(Some(focus));
    }
    if closing {
        let _ = PostMessageW(Some(window), WM_CLOSE, WPARAM(0), LPARAM(0));
    }
    if let Some(code) = quit {
        PostQuitMessage(code);
    }
    result
}

/// Asks for another folder for the finished days, with Windows' own window for it.
unsafe fn change(window: HWND) {
    use windows::Win32::System::Com::*;
    use windows::Win32::UI::Shell::{FileOpenDialog, IFileOpenDialog, FOS_FORCEFILESYSTEM, FOS_PICKFOLDERS, SIGDN_FILESYSPATH};
    let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    let pick = || -> Option<PathBuf> {
        let dialog: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        dialog.SetOptions(dialog.GetOptions().ok()? | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM).ok()?;
        dialog.SetTitle(&HSTRING::from(tr("Where to keep finished days of the log"))).ok()?;
        dialog.Show(Some(window)).ok()?;
        let path = dialog.GetResult().ok()?.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let text = path.to_string().ok();
        CoTaskMemFree(Some(path.0 as *const _));
        text.map(PathBuf::from)
    };
    if let Some(picked) = pick() {
        use_folder(window, crate::archive::inside(&picked));
    }
}

/// Finished days go to `place` from now on, if it can be written to and the person agrees to what that brings.
unsafe fn use_folder(window: HWND, place: PathBuf) {
    let Some(state) = state(window) else { return };
    let at = place.clone();
    let (anothers, can_write) = apart(window, move || (crate::archive::is_anothers(&at), crate::archive::can_write(&at)));
    if anothers {
        let question = tr("This folder already holds days of a log. They are from another computer, or from this one before Windows was installed again. Do you want to use this folder?\n\nYes: this computer takes over the folder and adds its days to them.\n\nNo: nothing is changed, and you can choose another folder.");
        if ask(window, question, MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2) != IDYES {
            return;
        }
    }
    if !can_write {
        ask(window, tr("The program could not write to that folder. Please choose another one."), MB_ICONWARNING);
        return;
    }
    // An archive found again may hold days past the time chosen.
    if place != *state.place.borrow() && !may_delete(window, &place, Choices::read()) {
        return;
    }
    // The number of its drive goes with the choice, so another drive in its place is noticed from the first day on.
    let (at, before) = (place.clone(), crate::archive::choice());
    if !apart(window, move || crate::archive::accept_drive(&at)) || !crate::archive::save_place(&place) {
        not_saved(window);
        return;
    }
    // The person said yes to it above. The folder is marked only now, so that a choice that is not saved leaves it to the
    // other computer.
    let at = place.clone();
    if anothers && !apart(window, move || crate::archive::take_over(&at)) {
        let _ = crate::archive::save_choice(&before);
        ask(window, tr("The program could not write to that folder. Please choose another one."), MB_ICONWARNING);
        return;
    }
    show_folder(window, place);
    crate::tell_meters();
    look_at_log(window);
}

/// Whether the days that are past the time in `choices`, in the archive at `place`, may go; asked only if there are any, or
/// may be some in a folder that is away while the time gets shorter. Not asked before a person has settled how long days are
/// kept, since none is deleted until then.
unsafe fn may_delete(window: HWND, place: &std::path::Path, choices: Choices) -> bool {
    if !choices.decided {
        return true;
    }
    let (before, today) = (Choices::read(), crate::dates::day_of(crate::dates::now()));
    let (at, first) = (place.to_path_buf(), !before.decided);
    let (doomed, away) = apart(window, move || places_at(&at).map_or((0, false), |p| {
        // Whether one is away is asked before the days are counted, so that one that wakes in between is asked about too. A new
        // install does not know whether the folder holds days of an earlier one.
        let away = log::some_away(&p) || first && !log::can_be_there(&at);
        (log::would_delete(&p, &choices), away)
    }));
    let shorter = !before.decided || choices.kept_from(today) > before.kept_from(today);
    let question = match doomed {
        // They would go without a word once that folder is back.
        _ if away && shorter => safe_question("A folder for days of your log cannot be reached now, so the program cannot count the days in it. If you go on, every day that is older than the time you chose will be deleted, also in that folder once it can be reached again.\n\nDo you want to go on? If you choose No, nothing is changed.", &[]),
        0 => return true,
        1 => safe_question("1 day in the archive is older than the time you chose. If you go on, it will be deleted, at the latest on the next day that the meters run.\n\nDo you want to go on and delete it? If you choose No, nothing is changed.", &[]),
        n => safe_question("{0} days in the archive are older than the time you chose. If you go on, they will be deleted, at the latest on the next day that the meters run.\n\nDo you want to go on and delete them? If you choose No, nothing is changed.", &[&n]),
    };
    ask(window, &question, MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2) == IDYES
}

/// Shows the link that clears the archive while the archive holds something.
unsafe fn show_clear(window: HWND) {
    let full = FOUND.lock().unwrap().full;
    // The test's picture can show it with the archive empty.
    #[cfg(test)]
    let full = full || std::env::var_os("SETTINGS_SHOW_CLEAR").is_some();
    let _ = ShowWindow(item(window, CLEAR), if full { SW_SHOW } else { SW_HIDE });
}

/// Deletes everything in the archive, once the person has said yes.
unsafe fn clear(window: HWND) {
    let question = safe_question("Delete every day in the archive? This cannot be undone.", &[]);
    if ask(window, &question, MB_YESNO | MB_ICONWARNING | MB_DEFBUTTON2) != IDYES {
        return;
    }
    if !apart(window, || log::places().is_none_or(|p| log::clear_archive(&p, crate::dates::day_of(crate::dates::now())))) {
        ask(window, tr("Some days in the archive could not be deleted. Please try again."), MB_ICONWARNING);
    }
    look_at_log(window);
    let _ = SetFocus(Some(item(window, LOG)));
}

/// The line that a drop-down shows.
unsafe fn picked(window: HWND, id: usize) -> usize {
    (SendMessageW(item(window, id), CB_GETCURSEL, None, None).0.max(0) as usize).min(options(id).len() - 1)
}

unsafe fn pick(window: HWND, id: usize, line: usize) {
    SendMessageW(item(window, id), CB_SETCURSEL, Some(WPARAM(line)), None);
}

/// The saved choices with the figures typed, or the box that holds no usable number.
unsafe fn read(window: HWND) -> Result<Choices, usize> {
    Ok(Choices {
        every: in_minutes(number(window, EVERY).ok_or(EVERY)?, ticked(window, HOURS)),
        keep: number(window, KEEP).ok_or(KEEP)?,
        term: term(window),
        decided: true,
        ..Choices::read()
    })
}

/// Saves a switch that was just changed. One that Windows refuses goes back to what it was.
unsafe fn switched(window: HWND, id: usize) {
    let on = ticked(window, id);
    if id == LOG && on {
        // Days from before Windows was installed again are found as the log is turned on for the first time. The folder
        // may be another one than the window has shown so far, by the answer or by a look at the folders.
        let _ = ask_whose(window);
        if let Some(place) = apart(window, crate::archive::place) {
            show_folder(window, place);
        }
        look_at_log(window);
    }
    let saved = match id {
        TOP => crate::save_number(crate::choices::TOP_SPEED, on as u32),
        // The first time, this also settles how long days are kept, as shown; days from before may be past that. While
        // another time is typed, Save settles it.
        LOG if on && !Choices::read().decided && state(window).is_some_and(|s| s.saved.borrow().keep == typed(window).keep) => {
            let choices = Choices { log: true, decided: true, ..Choices::read() };
            let Some(state) = state(window) else { return };
            let place = state.place.borrow().clone();
            if !may_delete(window, &place, choices) {
                tick(window, id, false);
                return;
            }
            choices.save()
        }
        LOG => crate::save_number(crate::choices::LOG, on as u32),
        NAMES => crate::save_number(crate::choices::NAMES, on as u32),
        ALERTS => crate::alert::save_on(on),
        _ => crate::more::share_wake(on),
    };
    if saved {
        crate::tell_meters();
    } else {
        tick(window, id, !on);
        not_saved(window);
    }
}

/// Saves a line that was just chosen in a drop-down, unless it is beside an address that is not saved yet.
unsafe fn chose(window: HWND, id: usize) {
    let Some(state) = state(window) else { return };
    let (own, spot) = state.picks.get();
    let now = picked(window, id);
    let (before, saved) = match id {
        OWN_CHOICE => (own, now == own || crate::remote::save_own_show(Show::ALL[now].0)),
        SPOT_CHOICE => (spot, now == spot || crate::remote::save_spot(Spot::ALL[now].0)),
        _ => {
            keep_rows(window);
            let k = state.top.get() + id - CHOICE;
            let (address, before) = state.saved.borrow().rows[k].clone();
            if address.is_empty() || state.rows.borrow()[k].0 != address || now == before {
                can_save(window);
                return;
            }
            let mut list = crate::remote::saved();
            list[k].show = Show::ALL[now].0;
            (before, list[k].address.trim() == address && crate::remote::save(&list))
        }
    };
    if now == before {
        return;
    }
    if !saved {
        pick(window, id, before);
        not_saved(window);
    }
    let kept = if saved { now } else { before };
    match id {
        OWN_CHOICE => state.picks.set((kept, spot)),
        SPOT_CHOICE => state.picks.set((own, kept)),
        _ => {
            state.saved.borrow_mut().rows[state.top.get() + id - CHOICE].1 = kept;
            keep_rows(window);
        }
    }
    can_save(window);
    if saved {
        crate::tell_meters();
    }
}

/// Saves the language that was just chosen. Every window that is open and the meters take it up at once.
unsafe fn chose_language(window: HWND) {
    let english = picked(window, LANGUAGE) == 1;
    if english == lang::english_chosen() {
        return;
    }
    if !crate::save_number(lang::ENGLISH, english as u32) {
        pick(window, LANGUAGE, !english as usize);
        return not_saved(window);
    }
    // The box is still at work with its list, so its lines are changed only afterwards.
    let _ = PostMessageW(Some(window), SPEAK, WPARAM(0), LPARAM(0));
    crate::tell_meters();
    crate::viewer::tell_language();
}

/// A part's words in the language there is now. Those about safety have the English under them.
fn words_of(text: &'static str) -> String {
    if lang::SAFETY.contains(&text) { lang::safe(text) } else { tr(text).into() }
}

/// Says every word of the window again after the language changed. What was typed and chosen stays.
unsafe fn speak(window: HWND) {
    lang::reload();
    let Some(state) = state(window) else { return };
    let _ = SetWindowTextW(window, &HSTRING::from(tr(TITLE)));
    for (id, kind, text, _) in ITEMS {
        if kind == Kind::Choice {
            fill_choice(item(window, id), id);
        } else if !text.is_empty() {
            say(window, id, &words_of(text));
        }
    }
    say(window, MACHINE, lang::current().machine_note());
    tell_others(window);
    let old = state.look.replace(Look::new(GetDpiForWindow(window)));
    can_save(window);
    explain(window);
    warn(window);
    layout(window);
    drop(old);
}

/// Puts a drop-down's lines in, and keeps the one that was chosen.
unsafe fn fill_choice(choice: HWND, id: usize) {
    let at = SendMessageW(choice, CB_GETCURSEL, None, None).0;
    SendMessageW(choice, CB_RESETCONTENT, None, None);
    for words in options(id) {
        let words = HSTRING::from(tr(words));
        SendMessageW(choice, CB_ADDSTRING, None, Some(LPARAM(words.as_ptr() as isize)));
    }
    if let Ok(at) = usize::try_from(at) {
        SendMessageW(choice, CB_SETCURSEL, Some(WPARAM(at)), None);
    }
}

fn kind_of(id: usize) -> Option<Kind> {
    ITEMS.iter().find(|i| i.0 == id).map(|i| i.1)
}

unsafe fn create(window: HWND) -> Option<()> {
    let look = Look::new(GetDpiForWindow(window));
    for (id, kind, text, _) in ITEMS {
        let group = WS_GROUP.0 as i32;
        let stop = WS_TABSTOP.0 as i32;
        let words = (SS_LEFT.0) as i32;
        let (class, style) = match kind {
            Kind::Words | Kind::Place => (w!("STATIC"), words | group | SS_CENTERIMAGE.0 as i32),
            Kind::Path => (w!("STATIC"), words | group | (SS_NOPREFIX.0 | SS_PATHELLIPSIS.0 | SS_CENTERIMAGE.0) as i32),
            // The line under the Share card is centred under it.
            Kind::Note if id == MACHINE => (w!("STATIC"), (SS_CENTER.0 | SS_NOPREFIX.0) as i32 | group),
            Kind::Note => (w!("STATIC"), words | group | SS_NOPREFIX.0 as i32),
            // A long reason from Windows shows as whole lines only.
            Kind::Warning => (w!("STATIC"), words | group | (SS_NOPREFIX.0 | SS_EDITCONTROL.0) as i32),
            Kind::Switch => (w!("BUTTON"), BS_AUTOCHECKBOX | stop | group),
            Kind::First => (w!("BUTTON"), BS_AUTORADIOBUTTON | BS_PUSHLIKE | stop | group),
            Kind::Other => (w!("BUTTON"), BS_AUTORADIOBUTTON | BS_PUSHLIKE),
            Kind::Number => (w!("EDIT"), ES_NUMBER | ES_CENTER | stop | group),
            Kind::Text => (w!("EDIT"), ES_AUTOHSCROLL | stop | group),
            Kind::Choice => (w!("COMBOBOX"), CBS_DROPDOWNLIST | CBS_OWNERDRAWFIXED | CBS_HASSTRINGS | stop | group),
            Kind::Button | Kind::Link => (w!("BUTTON"), BS_PUSHBUTTON | stop | group),
            Kind::Main => (w!("BUTTON"), BS_DEFPUSHBUTTON | stop | group),
        };
        let made = control(window, class, &words_of(text), style, id, &look).ok()?;
        match kind {
            Kind::Number => {
                SendMessageW(made, EM_LIMITTEXT, Some(WPARAM(if id == KEEP { 4 } else { 3 })), None);
            }
            Kind::Text => {
                SendMessageW(made, EM_LIMITTEXT, Some(WPARAM(100)), None);
                // An example in the empty box, drawn here in the notes' colour: Windows' own cue text is too faint on a
                // dark page.
                let _ = SetWindowSubclass(made, Some(paint_cue), 2, 0);
            }
            Kind::Choice => {
                fill_choice(made, id);
                let _ = SetWindowSubclass(made, Some(paint_choice), 1, 0);
            }
            _ => {}
        }
    }
    let before = Choices::read();
    let (every, hours) = in_hours(before.every);
    tick(window, TOP, before.top_speed);
    say(window, EVERY, &every.to_string());
    tick(window, if hours { HOURS } else { MINUTES }, true);
    tick(window, LOG, before.log);
    say(window, KEEP, &before.keep.to_string());
    tick(window, TERM + before.term as usize, true);
    // Where it was last; a look at the folders, apart from the window, says whether it is there now.
    let place = crate::archive::place_unseen().unwrap_or_default();
    // The test's picture can show another folder than the person's own.
    #[cfg(test)]
    let place = std::env::var_os("SETTINGS_PLACE").map_or(place, PathBuf::from);
    say(window, WHERE, &place.to_string_lossy());
    tick(window, NAMES, before.names);
    let mut rows = vec![(String::new(), 0); OTHERS];
    for (row, wanted) in rows.iter_mut().zip(crate::remote::saved().iter()) {
        *row = (wanted.address.clone(), Show::ALL.iter().position(|(s, _)| *s == wanted.show).unwrap_or(0));
    }
    say(window, SHARE, &crate::share::saved());
    let own = Show::ALL.iter().position(|(s, _)| *s == crate::remote::own_show()).unwrap_or(0);
    pick(window, OWN_CHOICE, own);
    let spot = Spot::ALL.iter().position(|(s, _)| *s == crate::remote::spot_shown()).unwrap_or(0);
    pick(window, SPOT_CHOICE, spot);
    pick(window, LANGUAGE, lang::english_chosen() as usize);
    tick(window, ALERTS, crate::alert::on());
    tick(window, WAKE, crate::more::wake_shared());
    say(window, MACHINE, lang::current().machine_note());
    look.title_bar(window);
    let state = State {
        look: RefCell::new(look),
        saved: RefCell::default(),
        picks: Cell::new((own, spot)),
        used: Cell::new(0),
        place: RefCell::new(place),
        away: Cell::new(false),
        rows: RefCell::new(rows),
        top: Default::default(),
        turning: Default::default(),
    };
    SetWindowLongPtrW(window, GWLP_USERDATA, Box::into_raw(Box::new(state)) as isize);
    show_rows(window);
    if let Some(made) = self::state(window) {
        *made.saved.borrow_mut() = typed(window);
    }
    can_save(window);
    self::place(window);
    layout(window);
    show_clear(window);
    look_at_log(window);
    explain(window);
    warn(window);
    tell_others(window);
    // The meters find out some seconds after an address was saved.
    SetTimer(Some(window), LOOK_AGAIN, 2000, None);
    let _ = SetFocus(Some(item(window, TOP)));
    Some(())
}

unsafe fn state<'a>(window: HWND) -> Option<&'a State> {
    (GetWindowLongPtrW(window, GWLP_USERDATA) as *const State).as_ref()
}

/// Takes what the slots hold into the rows they show.
unsafe fn keep_rows(window: HWND) {
    let Some(state) = state(window) else { return };
    let top = state.top.get();
    let mut rows = state.rows.borrow_mut();
    for s in 0..SLOTS {
        rows[top + s] = (text_of(window, ADDRESS + s), picked(window, CHOICE + s));
    }
}

/// Puts the rows from the first in view into the slots, with their numbers. Nothing is drawn until all of them are there,
/// and then all of it is, with the bar beside them.
unsafe fn show_rows(window: HWND) {
    let Some(state) = state(window) else { return };
    let top = state.top.get();
    let rows = state.rows.borrow().clone();
    let slots = || (0..SLOTS).flat_map(|s| [PLACE + s, ADDRESS + s, CHOICE + s]);
    let drawn = |on: bool| {
        for id in slots() {
            SendMessageW(item(window, id), WM_SETREDRAW, Some(WPARAM(on as usize)), None);
        }
    };
    drawn(false);
    state.turning.set(true);
    for s in 0..SLOTS {
        let (address, at) = &rows[top + s];
        say(window, PLACE + s, &(top + s + 1).to_string());
        say(window, ADDRESS + s, address);
        pick(window, CHOICE + s, *at);
    }
    state.turning.set(false);
    drawn(true);
    let (from, _, _, _) = frame(PLACE);
    let (x, y, w, h) = moved(TRACK, one_column());
    let Ok(look) = state.look.try_borrow() else { return };
    let area = RECT { left: at_x(&look, from), top: at_y(&look, y - 2), right: at_x(&look, x + w + 2), bottom: at_y(&look, y + h + 2) };
    drop(look);
    show_at_once(window, area, 0);
}

/// The window's inside.
unsafe fn inside_of(window: HWND) -> RECT {
    let mut all = RECT::default();
    let _ = GetClientRect(window, &mut all);
    all
}

/// Puts a new picture of an area of the window on the screen in one go, with the parts where they stand now. What was
/// there has moved `down` so many pixels and is taken from the screen, and only what has come into view is drawn; with
/// none, all of the area is.
unsafe fn show_at_once(window: HWND, area: RECT, down: i32) {
    let all_of_it = RDW_INVALIDATE | RDW_ERASE | RDW_ALLCHILDREN;
    let Some(Ok(look)) = state(window).map(|s| s.look.try_borrow()) else {
        let _ = RedrawWindow(Some(window), Some(&area), None, all_of_it);
        return;
    };
    // Windows works out anew what a DC covers when other windows come or go, and leaves the parts out of this one then, so
    // the picture went around them. The next one is drawn whole, since what is on the screen is no longer right.
    let mut how = all_of_it | RDW_UPDATENOW;
    for first in [true, false, false] {
        // Over the parts too, which the window's own painting leaves out.
        let dc = GetDCEx(Some(window), None, DCX_CACHE | DCX_CLIPSIBLINGS);
        let mut seen = RECT::default();
        let kind = GetClipBox(dc, &mut seen);
        if kind != NULLREGION {
            let caret = HideCaret(None).is_ok();
            // A window that is not wholly on a screen does not have all of its picture there.
            let whole = first && kind == SIMPLEREGION && seen == inside_of(window);
            at_once_in(dc, area, |memory| moved_picture(window, memory, &look, area, down, whole.then_some(dc)));
            if caret {
                let _ = ShowCaret(None);
            }
        }
        let over = GetClipBox(dc, &mut RECT::default()) == kind;
        ReleaseDC(Some(window), dc);
        if over {
            how = RDW_VALIDATE | RDW_NOERASE | RDW_ALLCHILDREN;
            break;
        }
        #[cfg(test)]
        AROUND.set(AROUND.get() + 1);
    }
    let _ = RedrawWindow(Some(window), Some(&area), None, how);
}

/// Draws an area with its parts: what `shown` holds of it, moved down, and the rest anew.
unsafe fn moved_picture(window: HWND, dc: HDC, look: &Look, area: RECT, down: i32, shown: Option<HDC>) {
    let (w, h) = (area.right - area.left, area.bottom - area.top);
    let mut fresh = area;
    if down != 0 && down.abs() < h && shown.is_some_and(|s| BitBlt(dc, area.left, area.top + down, w, h, Some(s), area.left, area.top, SRCCOPY).is_ok()) {
        if down > 0 {
            fresh.bottom = area.top + down;
        } else {
            fresh.top = area.bottom + down;
        }
    }
    let saved = SaveDC(dc);
    IntersectClipRect(dc, fresh.left, fresh.top, fresh.right, fresh.bottom);
    paint_back(window, dc, look);
    let _ = RestoreDC(dc, saved);
    for (part, r) in ITEMS.iter().map(|i| item(window, i.0)).map(|p| (p, place_of(window, p))) {
        let hidden = GetWindowLongW(part, GWL_STYLE) as u32 & WS_VISIBLE.0 == 0;
        if hidden || !IntersectRect(&mut RECT::default(), &r, &fresh).as_bool() {
            continue;
        }
        let saved = SaveDC(dc);
        IntersectClipRect(dc, r.left, r.top, r.right, r.bottom);
        let _ = OffsetViewportOrgEx(dc, r.left, r.top, None);
        SendMessageW(part, WM_PRINT, Some(WPARAM(dc.0 as usize)), Some(LPARAM((PRF_CLIENT | PRF_ERASEBKGND) as isize)));
        let _ = RestoreDC(dc, saved);
    }
}

/// Where a part stands in the window.
unsafe fn place_of(window: HWND, part: HWND) -> RECT {
    let mut r = RECT::default();
    let _ = GetWindowRect(part, &mut r);
    let mut from = POINT::default();
    let _ = ClientToScreen(window, &mut from);
    RECT { left: r.left - from.x, top: r.top - from.y, right: r.right - from.x, bottom: r.bottom - from.y }
}

/// Moves every part down by so many pixels without drawing any.
unsafe fn move_parts(window: HWND, down: i32) -> windows::core::Result<()> {
    let mut all = BeginDeferWindowPos(ITEMS.len() as i32)?;
    for part in ITEMS.iter().map(|i| item(window, i.0)).filter(|p| !p.is_invalid()) {
        let r = place_of(window, part);
        all = DeferWindowPos(all, part, None, r.left, r.top + down, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOREDRAW | SWP_NOCOPYBITS)?;
    }
    EndDeferWindowPos(all)
}

/// Brings the list to begin at row `top`, as far as it goes.
unsafe fn scroll_to(window: HWND, top: isize) {
    let Some(state) = state(window) else { return };
    let top = top.clamp(0, (OTHERS - SLOTS) as isize) as usize;
    if top != state.top.get() {
        keep_rows(window);
        state.top.set(top);
        show_rows(window);
    }
}

/// The thumb of the scroll bar at 100%, for the first row in view.
fn thumb(top: usize) -> (i32, i32) {
    let (_, y, _, h) = TRACK;
    let long = h * SLOTS as i32 / OTHERS as i32;
    (y + (h - long) * top as i32 / (OTHERS - SLOTS) as i32, long)
}

/// Whether a point in the window, at 100%, lies on the list of other computers' card.
fn on_list(x: i32, y: i32) -> bool {
    let (cx, cy, cw, ch) = moved(CARDS[2].2, one_column());
    x >= cx && x < cx + cw && y >= cy && y < cy + ch
}

/// Where a part itself goes, at 100%: a box sits inside its frame.
fn inside(kind: Kind, (x, y, w, h): Area) -> Area {
    match kind {
        Kind::Number => (x + 4, y + 5, w - 8, 18),
        Kind::Text => (x + 8, y + 5, w - 16, 18),
        _ => (x, y, w, h),
    }
}

/// Gives every part its place and its font at the window's scale.
unsafe fn arrange(window: HWND) {
    let Some(state) = state(window) else { return };
    let look = state.look.borrow();
    let (word_x, _, _, _) = area_of(WORDS + 4);
    let word = tr("A&t").replace('&', "");
    let word = (look.width(window, &word) as f32 / look.scale).ceil() as i32;
    SHARE_AT.store((word_x + word + 14).min(SHARE_AT_MOST), Ordering::Relaxed);
    let alt = (look.width(window, tr("Press Alt to see the keyboard shortcuts.")) as f32 / look.scale).ceil() as i32;
    ALT_AT.store((20 + alt + 16).min(area_of(CONTACT).0), Ordering::Relaxed);
    CONTACT_WIDE.store((link_width(window, &look) as f32 / look.scale).ceil() as i32, Ordering::Relaxed);
    let mut moves = Vec::new();
    for (id, kind, _, _) in ITEMS {
        let (x, y, w, h) = inside(kind, frame(id));
        moves.push((item(window, id), kind, (at_x(&look, x), at_y(&look, y), look.px(w), look.px(h))));
    }
    let (font, row, line) = (look.text, look.px(28), look.px(26));
    drop(look);
    // In one column the Alt note has no room above Contact us; the shortcuts still work there.
    let _ = ShowWindow(item(window, ALT_NOTE), if one_column() { SW_HIDE } else { SW_SHOW });
    for (part, kind, (x, y, w, h)) in moves.into_iter().filter(|m| !m.0.is_invalid()) {
        SendMessageW(part, WM_SETFONT, Some(WPARAM(font.0 as usize)), Some(LPARAM(1)));
        if kind == Kind::Choice {
            // The closed box takes the height of its field and Windows' frame; the list below holds all three.
            SendMessageW(part, CB_SETITEMHEIGHT, Some(WPARAM(usize::MAX)), Some(LPARAM((row - 6) as isize)));
            SendMessageW(part, CB_SETITEMHEIGHT, Some(WPARAM(0)), Some(LPARAM(line as isize)));
            let lines = options(GetDlgCtrlID(part) as usize).len() as i32;
            let _ = SetWindowPos(part, None, x, y, w, row + line * lines + 8, SWP_NOZORDER | SWP_NOACTIVATE);
            let mut closed = RECT::default();
            let _ = GetWindowRect(part, &mut closed);
            let off = (h - (closed.bottom - closed.top)) / 2;
            if off != 0 {
                let _ = SetWindowPos(part, None, x, y + off, 0, 0, SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOSIZE);
            }
        } else {
            let _ = SetWindowPos(part, None, x, y, w, h, SWP_NOZORDER | SWP_NOACTIVATE);
        }
    }
}

fn scaled(v: i32, dpi: u32) -> i32 {
    (v as f32 * dpi.max(96) as f32 / 96.0).round() as i32
}

/// The window's outer size at a scale, with the band or without it, in two columns or in one.
fn outer(dpi: u32, band: i32, one: bool) -> (i32, i32) {
    let (wide, high) = if one { (ONE_WIDE, ONE_HIGH) } else { (WIDE, HIGH) };
    let mut r = RECT { left: 0, top: 0, right: scaled(wide, dpi), bottom: scaled(high + band, dpi) };
    let _ = unsafe { AdjustWindowRectExForDpi(&mut r, STYLE, false, WS_EX_DLGMODALFRAME, dpi) };
    (r.right - r.left, r.bottom - r.top)
}

/// Where the window was last and how large, kept between runs, then 1 if it was maximized.
const SETTINGS_AT: crate::Name = w!("SettingsAt");

/// Where it was last and as large, if that screen is still there; otherwise in the middle of the screen it opened on,
/// as large as its content where that fits. Tests neither read nor write the place.
unsafe fn place(window: HWND) {
    let dpi = GetDpiForWindow(window).max(GetDpiForSystem().min(96));
    if let Some(v) = crate::kept::read_place(SETTINGS_AT).filter(|_| !cfg!(test)) {
        let least = (outer(dpi, crate::band::tall(true), true).0, scaled(LEAST_HIGH, dpi));
        if crate::kept::restore(window, &v, least) {
            MAXIMIZED.store(v[4] == 1, Ordering::Relaxed);
            return;
        }
    }
    let mut screen = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    let _ = GetMonitorInfoW(MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST), &mut screen);
    let room = screen.rcWork;
    let one = outer(dpi, 0, false).0 > room.right - room.left;
    // The test's picture can ask for one column on any screen.
    #[cfg(test)]
    let one = one || std::env::var("HUD_PICTURE_ONE").is_ok();
    let (w, h) = outer(dpi, crate::band::tall(one), one);
    // Shorter than its content, it has room across for the scroll bar too.
    let bar = if h > room.bottom - room.top { GetSystemMetricsForDpi(SM_CXVSCROLL, dpi) } else { 0 };
    let (w, h) = ((w + bar).min(room.right - room.left), h.min(room.bottom - room.top));
    let x = (room.left + (room.right - room.left - w) / 2).max(room.left);
    let y = (room.top + (room.bottom - room.top - h) / 2).max(room.top);
    let _ = SetWindowPos(window, None, x, y, w, h, SWP_NOZORDER | SWP_NOACTIVATE);
}

/// Fits the content to the window as it is now: two columns where they fit across, else one; centred; Contact us
/// beside the band or under it; and a scroll bar when the window is shorter than the content.
unsafe fn layout(window: HWND) {
    if LAYING.swap(true, Ordering::SeqCst) {
        return;
    }
    if let Some(state) = state(window) {
        let look = state.look.borrow();
        let mut client = RECT::default();
        let _ = GetClientRect(window, &mut client);
        // Two columns when they fit across without a scroll bar and down, or across beside one; the scroll bar's
        // width is counted as room while it shows, so that it alone never turns a wide window to one column.
        let bar = GetSystemMetricsForDpi(SM_CXVSCROLL, GetDpiForWindow(window).max(96));
        let shown = GetWindowLongW(window, GWL_STYLE) as u32 & WS_VSCROLL.0 != 0;
        let full = client.right + if shown { bar } else { 0 };
        let one = !two_columns(full, client.bottom, bar, &look);
        #[cfg(test)]
        let one = one || std::env::var("HUD_PICTURE_ONE").is_ok();
        ONE_COLUMN.store(one, Ordering::Relaxed);
        let (wide, high) = if one { (ONE_WIDE, ONE_HIGH) } else { (WIDE, HIGH) };
        let across = (client.right as f32 / look.scale) as i32;
        SHIFT_X.store(((across - wide) / 2).max(0), Ordering::Relaxed);
        CONTACT_WIDE.store((link_width(window, &look) as f32 / look.scale).ceil() as i32, Ordering::Relaxed);
        let beside = look.px(20 + 12 + CONTACT_WIDE.load(Ordering::Relaxed));
        let under = crate::band::fit(|v| look.px(v), look.px(wide), beside).under;
        CONTACT_UNDER.store(under, Ordering::Relaxed);
        BAND_SHOWN.store(crate::band::tall(under), Ordering::Relaxed);
        let content = look.px(high + band());
        let scroll = crate::within(SCROLL.load(Ordering::Relaxed), 0, content - client.bottom);
        SCROLL.store(scroll, Ordering::Relaxed);
        let info = SCROLLINFO {
            cbSize: size_of::<SCROLLINFO>() as u32,
            fMask: SIF_RANGE | SIF_PAGE | SIF_POS,
            nMin: 0,
            nMax: content - 1,
            nPage: client.bottom.max(0) as u32,
            nPos: scroll,
            ..Default::default()
        };
        drop(look);
        SetScrollInfo(window, SB_VERT, &info, true);
        arrange(window);
        let _ = RedrawWindow(Some(window), None, None, RDW_INVALIDATE | RDW_ERASE | RDW_ALLCHILDREN);
    }
    LAYING.store(false, Ordering::SeqCst);
    // Showing or hiding the scroll bar changed the width: centred again in it.
    let mut client = RECT::default();
    let _ = GetClientRect(window, &mut client);
    if let Some(state) = state(window) {
        let wide = if one_column() { ONE_WIDE } else { WIDE };
        let across = (client.right as f32 / state.look.borrow().scale) as i32;
        if ((across - wide) / 2).max(0) != SHIFT_X.load(Ordering::Relaxed) && !cfg!(test) {
            layout(window);
        }
    }
}

/// Whether two columns fit a window's inside, `full` pixels across counting a scroll bar's room and `down` high: across
/// and down with no scroll bar, or across beside one.
fn two_columns(full: i32, down: i32, bar: i32, look: &Look) -> bool {
    let (wide, high) = (look.px(WIDE), look.px(HIGH + crate::band::tall(false)));
    (full >= wide && down >= high) || full - bar >= wide
}

/// Scrolls the content to `to` pixels from its top, as far as it goes.
unsafe fn scroll_window(window: HWND, to: i32) {
    let mut info = SCROLLINFO { cbSize: size_of::<SCROLLINFO>() as u32, fMask: SIF_ALL, ..Default::default() };
    let _ = GetScrollInfo(window, SB_VERT, &mut info);
    let to = crate::within(to, 0, info.nMax + 1 - info.nPage as i32);
    if to == SCROLL.load(Ordering::Relaxed) {
        return;
    }
    // What still waits to be drawn is drawn first, since the picture on the screen is used again.
    let _ = RedrawWindow(Some(window), None, None, RDW_ERASENOW | RDW_UPDATENOW | RDW_ALLCHILDREN);
    let down = SCROLL.swap(to, Ordering::Relaxed) - to;
    if move_parts(window, down).is_ok() {
        show_at_once(window, inside_of(window), down);
    } else {
        arrange(window);
        let _ = RedrawWindow(Some(window), None, None, RDW_INVALIDATE | RDW_ERASE | RDW_ALLCHILDREN);
    }
    info.fMask = SIF_POS;
    info.nPos = to;
    SetScrollInfo(window, SB_VERT, &info, true);
}

/// Whether a wheel message's pointer is over the list of other computers.
unsafe fn over_list(window: HWND, lp: LPARAM) -> bool {
    let mut at = POINT { x: (lp.0 & 0xffff) as i16 as i32, y: ((lp.0 >> 16) & 0xffff) as i16 as i32 };
    let _ = ScreenToClient(window, &mut at);
    let Some(state) = state(window) else { return false };
    let (x, y) = content_point(&state.look.borrow(), at.x, at.y);
    on_list(x, y)
}

/// How far the wheel turned in a message.
fn turned(wp: WPARAM) -> isize {
    ((wp.0 >> 16) & 0xffff) as i16 as isize
}

/// Takes the wheel's turns that wait right behind the one in hand, over the list or beside it as that one: while the
/// processor is busy several come at once, and one step shows them all. No key or click that waits is passed.
unsafe fn turns_waiting(window: HWND, list: bool) -> isize {
    let (mut msg, mut turns) = (MSG::default(), 0);
    while !PeekMessageW(&mut msg, None, WM_KEYFIRST, WM_KEYLAST, PM_NOREMOVE).as_bool()
        && PeekMessageW(&mut msg, None, WM_MOUSEFIRST, WM_MOUSELAST, PM_NOREMOVE).as_bool()
        && msg.message == WM_MOUSEWHEEL
        && (msg.hwnd == window || IsChild(window, msg.hwnd).as_bool())
        && over_list(window, msg.lParam) == list
        && PeekMessageW(&mut msg, None, WM_MOUSEWHEEL, WM_MOUSEWHEEL, PM_REMOVE).as_bool()
    {
        turns += turned(msg.wParam);
    }
    turns
}

/// Scrolls a part into view, when the window is shorter than the content.
unsafe fn show_part(window: HWND, part: HWND) {
    if part.is_invalid() || !IsChild(window, part).as_bool() {
        return;
    }
    let mut r = RECT::default();
    let mut client = RECT::default();
    let _ = GetWindowRect(part, &mut r);
    let _ = GetClientRect(window, &mut client);
    let mut top_left = POINT { x: r.left, y: r.top };
    let _ = ScreenToClient(window, &mut top_left);
    let (top, bottom) = (top_left.y, top_left.y + r.bottom - r.top);
    let now = SCROLL.load(Ordering::Relaxed);
    if top < 0 {
        scroll_window(window, now + top - 8);
    } else if bottom > client.bottom {
        scroll_window(window, now + bottom - client.bottom + 8);
    }
}

fn room_text(bytes: f64) -> String {
    match bytes / 1e6 {
        mb if mb < 0.1 => tr("less than 0.1 MB").into(),
        mb if mb < 10.0 => format!("{mb:.1} MB"),
        mb if mb < 1000.0 => format!("{mb:.0} MB"),
        mb => format!("{:.1} GB", mb / 1000.0),
    }
}

fn kept_days(keep: u32, term: Term) -> f64 {
    keep as f64 * [1.0, 30.4, 365.25][term as usize]
}

/// What a day of the log comes to, in KB, with this many other computers listed.
fn day_kb(listed: usize) -> f64 {
    DAY_KB + OTHER_KB * listed as f64
}

/// How many usable addresses are typed for other computers, whose figures then go in the log too.
unsafe fn listed(window: HWND) -> usize {
    keep_rows(window);
    let Some(state) = state(window) else { return 0 };
    let rows = state.rows.borrow();
    rows.iter().filter(|(address, _)| crate::remote::parse(address).is_some()).count()
}

/// The two lines that say what the choices cost.
unsafe fn explain(window: HWND) {
    let Some(state) = state(window) else { return };
    let data = match number(window, EVERY) {
        Some(n) => {
            let minutes = in_minutes(n, ticked(window, HOURS));
            match crate::speed::last_data() {
                Some(bytes) => fill("The last check used {0}. A full day of checks uses about {1}.", &[&room_text(bytes as f64), &daily_data(minutes, bytes)]),
                None => fill("Each check uses up to 150 MB. A full day uses at most {0}.", &[&daily_data(minutes, crate::rate::MOST_BYTES)]),
            }
        }
        None => fill("Type a number from 1 to {0}.", &[&MOST]),
    };
    let term = term(window);
    let room = match number(window, KEEP) {
        None => fill("Type a number from 1 to {0}.", &[&term.most()]),
        Some(_) if state.away.get() => tr("This folder cannot be reached now. Finished days stay on this computer and move there once it can be reached.").into(),
        Some(n) => fill(
            "Each day of the log is deleted after that time. The log can grow to about {0}. It uses {1} now.",
            &[
                &room_text(kept_days(n, term) * day_kb(listed(window)) * 1000.0),
                &if state.used.get() == 0 { tr("nothing").into() } else { room_text(state.used.get() as f64) },
            ],
        ),
    };
    say(window, DATA, &data);
    say(window, ROOM, &room);
}

/// The line under the share box, when the meters could not share at the address it holds.
fn warning_for(typed: &str, problem: Option<(String, String)>) -> String {
    let Some((address, why)) = problem else { return String::new() };
    let typed = typed.trim();
    let same = !typed.is_empty() && (typed == address || crate::share::parse(typed).is_some_and(|a| a.to_string() == address));
    if same {
        crate::share::problem_text(&address, &why)
    } else {
        String::new()
    }
}

/// In the place of the note on the list, once a computer in it gives no readings: which, and what to do.
unsafe fn tell_others(window: HWND) {
    let note = ITEMS.iter().find(|i| i.0 == OTHERS_NOTE).map_or("", |i| i.2);
    let listed: Vec<String> = crate::remote::saved().into_iter().map(|w| w.address).collect();
    let text = crate::remote::refusal(&listed).unwrap_or_else(|| tr(note).to_string());
    // Only what is new is written, so that nothing flickers. text_of reads the beginning.
    let begins = String::from_utf16_lossy(&text.encode_utf16().take(127).collect::<Vec<_>>());
    if text_of(window, OTHERS_NOTE) != begins.trim() {
        say(window, OTHERS_NOTE, &text);
    }
}

/// The meters say soon after Save whether they could use the address, and later that they can again.
unsafe fn warn_again(window: HWND) {
    let text = warning_for(&text_of(window, SHARE), crate::share::problem());
    let begins = String::from_utf16_lossy(&text.encode_utf16().take(127).collect::<Vec<_>>());
    if text_of(window, WARNING) != begins.trim() {
        warn(window);
    }
}

unsafe fn warn(window: HWND) {
    let text = warning_for(&text_of(window, SHARE), crate::share::problem());
    say(window, WARNING, &text);
    let _ = ShowWindow(item(window, WARNING), if text.is_empty() { SW_HIDE } else { SW_SHOW });
    for id in [SHARE_NOTE, WAKE] {
        let _ = ShowWindow(item(window, id), if text.is_empty() { SW_SHOW } else { SW_HIDE });
    }
    if let Some(state) = state(window) {
        let look = state.look.borrow();
        let (x, y, w, h) = frame(WARNING);
        let r = RECT { left: at_x(&look, x - 24), top: at_y(&look, y), right: at_x(&look, x + w), bottom: at_y(&look, y + h) };
        let _ = InvalidateRect(Some(window), Some(&r), true);
    }
}

fn area_of(id: usize) -> Area {
    ITEMS.iter().find(|i| i.0 == id).map_or((0, 0, 0, 0), |i| i.3)
}

/// Where Contact us starts at 100%: just after the line about the keyboard shortcuts, whose length is the language's.
static ALT_AT: AtomicI32 = AtomicI32::new(518);

/// How wide Contact us is at 100%, with its mark.
static CONTACT_WIDE: AtomicI32 = AtomicI32::new(120);

/// Where the share box starts at 100%: just after the word before it, which is longer in some languages.
static SHARE_AT: AtomicI32 = AtomicI32::new(SHARE_AT_MOST);
const SHARE_AT_MOST: i32 = 580;

/// A part's place at 100%, in one column or two. In one column the line that a machine translated the words goes beside
/// Save, on two lines. Contact us is at the right end of the band, level with the middle of its words; without the
/// band it is in the bottom row.
fn placed(id: usize, one: bool) -> Area {
    match id {
        MACHINE if one => (20, FOOT + UNDER.1 - FOOT_UP - 3, 240, 38),
        CONTACT if band() > 0 => {
            let wide = CONTACT_WIDE.load(Ordering::Relaxed);
            let all = if one { ONE_WIDE } else { WIDE };
            let under = CONTACT_UNDER.load(Ordering::Relaxed);
            let x = if under { (all - wide) / 2 } else { all - 20 - wide };
            (x, crate::band::link_top(under) - band(), wide, crate::band::LINK)
        }
        CONTACT if one => (36, FOOT + UNDER.1 - FOOT_UP, 200, 32),
        CONTACT => (ALT_AT.load(Ordering::Relaxed), FOOT, 200, 32),
        ALT_NOTE => (20, 503, ALT_AT.load(Ordering::Relaxed) - 16 - 20, 19),
        _ => moved(area_of(id), one),
    }
}

/// A part's place as drawn: the share box follows the word before it.
fn frame(id: usize) -> Area {
    let (x, y, w, h) = placed(id, one_column());
    let at = SHARE_AT.load(Ordering::Relaxed) + x - area_of(id).0;
    let area = match id {
        SHARE => (at, y, x + w - at, h),
        // The word before it ends short of the box, so it does not hide the box's frame.
        _ if id == WORDS + 4 => (x, y, (at - 6 - x).min(w), h),
        _ => (x, y, w, h),
    };
    area
}

/// A colour for the warning that reads on the card in light and dark.
fn warn_color(p: &Palette) -> Rgb {
    if p.dark {
        (0xff, 0x99, 0xa4)
    } else {
        (0xc4, 0x2b, 0x1c)
    }
}

/// Saves what is typed, and says whether it did. What cannot be used is said, with its box at hand.
unsafe fn save(window: HWND) -> bool {
    let Some(state) = state(window) else { return true };
    let choices = match read(window) {
        Ok(read) => read,
        Err(id) => {
            let text = fill("Please type a number from 1 to {0}.", &[&limits_of(window, id).1]);
            ask(window, &text, MB_ICONINFORMATION);
            let _ = SetFocus(Some(item(window, id)));
            return false;
        }
    };
    keep_rows(window);
    let rows = state.rows.borrow().clone();
    let mut list: [Wanted; OTHERS] = Default::default();
    for (k, (wanted, (address, at))) in list.iter_mut().zip(rows).enumerate() {
        if !address.is_empty() && crate::remote::parse(&address).is_none() {
            ask(window, tr("Please type the address of the other computer's page, such as 100.64.0.5:8770, or leave it empty."), MB_ICONINFORMATION);
            // The row is brought into view, at the top where it can be.
            scroll_to(window, k as isize);
            let _ = SetFocus(Some(item(window, ADDRESS + k - state.top.get())));
            return false;
        }
        *wanted = Wanted { address, show: Show::ALL[at].0 };
    }
    let shared = text_of(window, SHARE);
    if !shared.is_empty() && crate::share::parse(&shared).is_none() {
        ask(window, tr("Please type this computer's own address and a port, such as 100.64.0.5:8770, or leave it empty."), MB_ICONINFORMATION);
        let _ = SetFocus(Some(item(window, SHARE)));
        return false;
    }
    let place = state.place.borrow().clone();
    let ending = |c: &Choices| (c.decided, c.keep, c.term);
    if ending(&Choices::read()) != ending(&choices) && !may_delete(window, &place, choices) {
        return false;
    }
    // A row whose address was changed is taken for the same computer at another address, unless its old one is still
    // in the list.
    let listed = crate::remote::saved();
    let moved: Vec<(String, String)> = listed
        .iter()
        .zip(&list)
        .filter(|(old, new)| !old.address.trim().is_empty() && !new.address.trim().is_empty() && !list.iter().any(|w| w.address.trim() == old.address.trim()))
        .map(|(old, new)| (old.address.clone(), new.address.clone()))
        .filter(|(_, to)| !listed.iter().any(|w| w.address.trim() == to.trim()))
        .collect();
    let shared_before = crate::share::saved();
    if !choices.save() || !crate::remote::save(&list) || !crate::share::save(&shared) {
        // Some of them may have been saved, so the meters are told either way.
        ask(window, tr("Windows did not save every setting. Please try again."), MB_ICONWARNING);
        crate::tell_meters();
        return false;
    }
    let listed = list.map(|w| w.address);
    crate::drives::move_limits(&moved, &listed);
    crate::warn::move_unplugged(&moved, &listed);
    crate::tell_meters();
    // The window stays open, with Save greyed until something changes again.
    let now = typed(window);
    *state.saved.borrow_mut() = now;
    look_at_log(window);
    let _ = SetFocus(Some(item(window, CANCEL)));
    can_save(window);
    take_service_along(window, &shared_before, &shared);
    true
}

/// The service that shares before sign-in keeps the address it was added with. After another was saved, or none, the person
/// is asked once whether it follows. The address is saved either way.
unsafe fn take_service_along(window: HWND, before: &str, now: &str) {
    let Some((still, behind)) = crate::early::Behind::after(before, now) else { return };
    if ask(window, &behind.question(still), MB_YESNO | MB_ICONQUESTION) == IDYES {
        if let Some(done) = apart(window, move || behind.mend()) {
            ask(window, &done, MB_ICONINFORMATION);
        }
    }
}

/// What the window holds now that only Save saves.
unsafe fn typed(window: HWND) -> Typed {
    let Some(state) = state(window) else { return Typed::default() };
    let mut rows = state.rows.borrow().clone();
    let top = state.top.get();
    for s in 0..SLOTS {
        rows[top + s] = (text_of(window, ADDRESS + s), picked(window, CHOICE + s));
    }
    for row in rows.iter_mut().filter(|r| r.0.is_empty()) {
        row.1 = 0;
    }
    Typed {
        every: (text_of(window, EVERY), ticked(window, HOURS)),
        keep: (text_of(window, KEEP), term(window) as usize),
        share: text_of(window, SHARE),
        rows,
    }
}

/// Whether anything typed is not saved.
unsafe fn unsaved(window: HWND) -> bool {
    state(window).is_some_and(|s| *s.saved.borrow() != typed(window))
}

/// Save is greyed while all that is typed is saved, and the button beside it says Close then, since nothing is lost.
unsafe fn can_save(window: HWND) {
    let changed = unsaved(window);
    name_close(item(window, CANCEL), changed);
    let save = item(window, SAVE);
    use windows::Win32::UI::Input::KeyboardAndMouse::IsWindowEnabled;
    if IsWindowEnabled(save).as_bool() != changed {
        let _ = EnableWindow(save, changed);
        let _ = InvalidateRect(Some(save), None, true);
    }
}

unsafe fn open_folder(window: HWND) {
    // Finished days are in the archive; before the first one is, the program's own folder has what there is.
    let look = || {
        let places = log::places()?;
        let folder = places.archive.filter(|a| a.exists()).unwrap_or(places.own);
        let there = folder.exists();
        Some((folder, there))
    };
    let Some((folder, there)) = apart(window, look) else { return };
    if !there {
        ask(window, tr("There is no log yet, so there is no folder to open. The program makes the folder when it starts a log."), MB_ICONINFORMATION);
        return;
    }
    let path = HSTRING::from(folder.as_os_str());
    ShellExecuteW(Some(window), w!("explore"), &path, None, None, SW_SHOWNORMAL);
}

/// Redraws the frame around a box, which shows whether the box has the keyboard.
unsafe fn redraw_frame(window: HWND, id: usize) {
    let Some(state) = state(window) else { return };
    let look = state.look.borrow();
    let (x, y, w, h) = frame(id);
    let r = RECT { left: at_x(&look, x - 2), top: at_y(&look, y - 2), right: at_x(&look, x + w + 2), bottom: at_y(&look, y + h + 2) };
    let _ = InvalidateRect(Some(window), Some(&r), true);
}

extern "system" fn on_message(window: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let _at_work = crate::look::AtWork::on(window);
    unsafe {
        match msg {
            WM_CREATE => return LRESULT(if create(window).is_some() { 0 } else { -1 }),
            WM_COMMAND => {
                let (id, what) = (wp.0 & 0xffff, (wp.0 >> 16) as u32);
                if state(window).is_some_and(|s| s.turning.get()) {
                    return LRESULT(0);
                }
                let address = (ADDRESS..ADDRESS + SLOTS).contains(&id);
                match (id, what) {
                    (SAVE, BN_CLICKED) => drop(save(window)),
                    (TOP | LOG | NAMES | ALERTS | WAKE, BN_CLICKED) => switched(window, id),
                    (CANCEL, BN_CLICKED) => {
                        let _ = DestroyWindow(window);
                    }
                    (FOLDER, BN_CLICKED) => open_folder(window),
                    (CONTACT, BN_CLICKED) => {
                        contact(window);
                    }
                    (SHARE, EN_CHANGE) => warn(window),
                    (EVERY | KEEP, EN_CHANGE) | (HOURS..=MINUTES | TERM..=34, BN_CLICKED)  => explain(window),
                    (CLEAR, BN_CLICKED) => clear(window),
                    (CHANGE, BN_CLICKED) => change(window),
                    (LIMITS, BN_CLICKED) => {
                        crate::limits::show(window);
                        let _ = SetFocus(Some(item(window, LIMITS)));
                    }
                    (KINDS, BN_CLICKED) => {
                        crate::warn_box::show(window);
                        let _ = SetFocus(Some(item(window, KINDS)));
                    }
                    (WATCH, BN_CLICKED) => {
                        crate::watched_box::show(window);
                        let _ = SetFocus(Some(item(window, WATCH)));
                    }
                    (PHONE, BN_CLICKED) => {
                        crate::phone_box::show(window);
                        let _ = SetFocus(Some(item(window, PHONE)));
                    }
                    (_, EN_CHANGE) if address => explain(window),
                    (_, EN_SETFOCUS | EN_KILLFOCUS) => {
                        redraw_frame(window, id);
                        let _ = InvalidateRect(Some(item(window, id)), None, true);
                    }
                    // A choice that is taken back with Esc while the list is open says so only as the list closes.
                    (LANGUAGE, CBN_SELCHANGE | CBN_CLOSEUP) => {
                        // While the list is open the choice may still be taken back.
                        if what == CBN_CLOSEUP || SendMessageW(item(window, id), CB_GETDROPPEDSTATE, None, None).0 == 0 {
                            chose_language(window);
                        }
                        let _ = InvalidateRect(Some(item(window, id)), None, false);
                    }
                    (_, CBN_SELCHANGE | CBN_CLOSEUP) if kind_of(id) == Some(Kind::Choice) => {
                        chose(window, id);
                        let _ = InvalidateRect(Some(item(window, id)), None, false);
                    }
                    (_, CBN_SETFOCUS | CBN_KILLFOCUS | CBN_DROPDOWN) if kind_of(id) == Some(Kind::Choice) => {
                        let _ = InvalidateRect(Some(item(window, id)), None, false);
                    }
                    _ => {}
                }
                if what == EN_CHANGE || what == BN_CLICKED && matches!(kind_of(id), Some(Kind::First | Kind::Other)) {
                    can_save(window);
                }
                return LRESULT(0);
            }
            WM_TIMER if wp.0 == LOOK_AGAIN => {
                tell_others(window);
                warn_again(window);
                return LRESULT(0);
            }
            LOOKED => {
                looked(window);
                return LRESULT(0);
            }
            SPEAK => {
                speak(window);
                return LRESULT(0);
            }
            DM_GETDEFID => return LRESULT((DC_HASDEFID << 16) as isize | SAVE as isize),
            WM_MOUSEWHEEL => {
                if let Some(state) = state(window) {
                    let list = over_list(window, lp);
                    let notches = crate::panel::wheel_steps(&WHEEL_LEFT, turned(wp) + turns_waiting(window, list));
                    if list {
                        scroll_to(window, state.top.get() as isize - notches);
                    } else {
                        // Elsewhere the wheel scrolls the window, when it is shorter than what it holds.
                        let step = state.look.borrow().px(60) as isize;
                        scroll_window(window, SCROLL.load(Ordering::Relaxed) - (notches * step) as i32);
                    }
                    return LRESULT(0);
                }
            }
            WM_LBUTTONDOWN => {
                // A click on the scroll bar above or below its thumb moves the list by a page.
                if let Some(state) = state(window) {
                    let (x, y) = content_point(&state.look.borrow(), (lp.0 & 0xffff) as i16 as i32, ((lp.0 >> 16) & 0xffff) as i16 as i32);
                    let (tx, ty, tw, th) = moved(TRACK, one_column());
                    if x >= tx - 6 && x < tx + tw + 6 && y >= ty && y < ty + th {
                        let (from, long) = thumb(state.top.get());
                        let (_, shift, _, _) = moved((TRACK.0, 0, 0, 0), one_column());
                        let step = if y < from + shift { -(SLOTS as isize) } else if y >= from + shift + long { SLOTS as isize } else { 0 };
                        scroll_to(window, state.top.get() as isize + step);
                        return LRESULT(0);
                    }
                }
            }
            WM_NOTIFY => {
                let header = &*(lp.0 as *const NMHDR);
                if let (NM_CUSTOMDRAW, Some(state)) = (header.code, state(window)) {
                    let draw = &*(lp.0 as *const NMCUSTOMDRAW);
                    let look = state.look.borrow();
                    let id = header.idFrom;
                    return match kind_of(id) {
                        Some(Kind::Link) => draw_link(draw, &look, id == CONTACT),
                        // The footer sits on the page; everything else on a card.
                        Some(Kind::Main) | Some(Kind::Button) if !matches!(id, FOLDER | CHANGE) => look.draw_button_as(draw, true, look.page),
                        _ => look.draw_button_as(draw, true, look.field),
                    };
                }
            }
            WM_SETCURSOR => {
                if [CONTACT, CLEAR, LIMITS, PHONE, WATCH].map(|id| item(window, id)).contains(&HWND(wp.0 as *mut _)) {
                    if let Ok(hand) = LoadCursorW(None, IDC_HAND) {
                        SetCursor(Some(hand));
                        return LRESULT(1);
                    }
                }
            }
            WM_MEASUREITEM => {
                let measure = &mut *(lp.0 as *mut MEASUREITEMSTRUCT);
                if measure.CtlType == ODT_COMBOBOX {
                    measure.itemHeight = scaled(26, GetDpiForWindow(window)) as u32;
                    return LRESULT(1);
                }
            }
            WM_DRAWITEM => {
                let draw = &*(lp.0 as *const DRAWITEMSTRUCT);
                if let (true, Some(state)) = (draw.CtlType == ODT_COMBOBOX, state(window)) {
                    draw_list_item(draw, &state.look.borrow());
                    return LRESULT(1);
                }
            }
            WM_CTLCOLORLISTBOX => {
                if let Some(state) = state(window) {
                    return state.look.borrow().color_of(HDC(wp.0 as *mut _), false, true);
                }
            }
            WM_CTLCOLORSTATIC | WM_CTLCOLOREDIT => {
                if let Some(state) = state(window) {
                    let id = GetDlgCtrlID(HWND(lp.0 as *mut _)) as usize;
                    let dc = HDC(wp.0 as *mut _);
                    let look = state.look.borrow();
                    let soft = matches!(kind_of(id), Some(Kind::Note | Kind::Place));
                    // The line about machine translation sits on the page; everything else on a card.
                    // The notes under the cards sit on the page, the rest on a card.
                    let answer = look.color_of(dc, soft, !matches!(id, MACHINE | ALT_NOTE));
                    if id == WARNING {
                        SetTextColor(dc, gdi(warn_color(&look.palette)));
                    }
                    return answer;
                }
            }
            WM_ERASEBKGND => {
                if let Some(state) = state(window) {
                    at_once(HDC(wp.0 as *mut _), |dc| paint_back(window, dc, &state.look.borrow()));
                    return LRESULT(1);
                }
            }
            WM_DPICHANGED => {
                if let Some(state) = state(window) {
                    let old = state.look.replace(Look::new((wp.0 & 0xffff) as u32));
                    let r = &*(lp.0 as *const RECT);
                    let flags = SWP_NOZORDER | SWP_NOACTIVATE;
                    let _ = SetWindowPos(window, None, r.left, r.top, r.right - r.left, r.bottom - r.top, flags);
                    layout(window);
                    drop(old);
                    let _ = RedrawWindow(Some(window), None, None, RDW_INVALIDATE | RDW_ERASE | RDW_ALLCHILDREN);
                }
                return LRESULT(0);
            }
            WM_SETTINGCHANGE | WM_SYSCOLORCHANGE | WM_THEMECHANGED => {
                if let Some(state) = state(window) {
                    if state.look.borrow().palette != Palette::now() {
                        let old = state.look.replace(Look::new(GetDpiForWindow(window)));
                        state.look.borrow().title_bar(window);
                        arrange(window);
                        drop(old);
                        let _ = RedrawWindow(Some(window), None, None, RDW_INVALIDATE | RDW_ERASE | RDW_ALLCHILDREN);
                    }
                }
            }
            WM_SIZE if wp.0 as u32 != SIZE_MINIMIZED => layout(window),
            WM_MOVING if crate::kept::moving(window, &mut *(lp.0 as *mut RECT)) => return LRESULT(1),
            WM_SIZING => crate::kept::sizing(window),
            WM_DISPLAYCHANGE => crate::kept::back_in_view(window),
            WM_GETMINMAXINFO => {
                // No narrower than one column, so nothing is cut off at the sides.
                let dpi = GetDpiForWindow(window).max(96);
                let limits = &mut *(lp.0 as *mut MINMAXINFO);
                let (w, _) = outer(dpi, crate::band::tall(true), true);
                limits.ptMinTrackSize = POINT { x: w + GetSystemMetricsForDpi(SM_CXVSCROLL, dpi), y: scaled(LEAST_HIGH, dpi) };
            }
            WM_VSCROLL => {
                if let Some(state) = state(window) {
                    let mut info = SCROLLINFO { cbSize: size_of::<SCROLLINFO>() as u32, fMask: SIF_ALL, ..Default::default() };
                    let _ = GetScrollInfo(window, SB_VERT, &mut info);
                    let line = state.look.borrow().px(60);
                    let now = SCROLL.load(Ordering::Relaxed);
                    let to = match SCROLLBAR_COMMAND((wp.0 & 0xffff) as i32) {
                        SB_LINEUP => now - line,
                        SB_LINEDOWN => now + line,
                        SB_PAGEUP => now - info.nPage as i32,
                        SB_PAGEDOWN => now + info.nPage as i32,
                        SB_THUMBTRACK | SB_THUMBPOSITION => info.nTrackPos,
                        SB_TOP => 0,
                        SB_BOTTOM => i32::MAX,
                        _ => now,
                    };
                    scroll_window(window, to);
                }
                return LRESULT(0);
            }
            // An update or an uninstall closes this window also while a box is open over it.
            WM_CLOSE if !crate::limits::close_over(window) || !may_close(window, unsaved(window), || save(window)) => return LRESULT(0),
            WM_ENDSESSION if wp.0 != 0 => {
                let _ = DestroyWindow(window);
                return LRESULT(0);
            }
            WM_DESTROY => {
                if let Some(v) = crate::kept::place_to_keep(window).filter(|_| !cfg!(test)) {
                    crate::kept::save(SETTINGS_AT, &v);
                }
                PostQuitMessage(0);
                return LRESULT(0);
            }
            WM_NCDESTROY => {
                let old = SetWindowLongPtrW(window, GWLP_USERDATA, 0) as *mut State;
                if !old.is_null() {
                    crate::look::let_go(window, Box::from_raw(old));
                }
            }
            _ => {}
        }
        DefWindowProcW(window, msg, wp, lp)
    }
}

/// Words in a font and colour, in an area, with DrawText's flags.
unsafe fn words(dc: HDC, font: HFONT, color: Rgb, text: &str, area: RECT, flags: DRAW_TEXT_FORMAT) -> RECT {
    let old = SelectObject(dc, font.into());
    SetBkMode(dc, TRANSPARENT);
    SetTextColor(dc, gdi(color));
    let mut area = area;
    let mut text: Vec<u16> = text.encode_utf16().collect();
    DrawTextW(dc, &mut text, &mut area, flags | DT_NOPREFIX);
    SelectObject(dc, old);
    area
}

/// The page, the band, the cards with their headings, the frames of the boxes and the warning's mark.
unsafe fn paint_back(window: HWND, dc: HDC, look: &Look) {
    let mut all = RECT::default();
    let _ = GetClientRect(window, &mut all);
    FillRect(dc, &all, look.page);
    // The band goes with the content: as wide as it, and scrolled with it.
    let wide = if one_column() { ONE_WIDE } else { WIDE };
    let strip = RECT { left: at_x(look, 0), top: at_y(look, -band()), right: at_x(look, wide), bottom: at_y(look, 0) };
    crate::band::paint(dc, &strip, look, look.px(20 + 12 + CONTACT_WIDE.load(Ordering::Relaxed)));
    let p = &look.palette;
    let px = |x: i32, y: i32, w: i32, h: i32| RECT { left: at_x(look, x), top: at_y(look, y), right: at_x(look, x + w), bottom: at_y(look, y + h) };
    for (glyph, title, area) in CARDS {
        let (x, y, w, h) = moved(area, one_column());
        rounded(dc, px(x, y, w, h), p.paper, Some((if p.dark { p.grid } else { mix(p.grid, p.edge, 0.3) }, 1)), look.px(12));
        // The icon stands on the card itself, in line with the card's left edge: a tint behind it dulls it.
        words(dc, look.icons, p.accent, glyph, px(x + 16, y + 12, 28, 28), DT_SINGLELINE | DT_VCENTER | DT_LEFT);
        let heading = px(x + TITLE_AT, y + 8, w - TITLE_AT - 16, 36);
        SetTextColor(dc, gdi(p.ink));
        look.draw_words(dc, look.bold, &mut words_of(title).encode_utf16().collect::<Vec<_>>(), heading, DT_LEFT | DT_END_ELLIPSIS, p.soft);
    }
    let focus = GetFocus();
    for (id, kind, _, _) in ITEMS {
        if matches!(kind, Kind::Number | Kind::Text) {
            let (x, y, w, h) = frame(id);
            let edge = if focus == item(window, id) && !focus.is_invalid() { (p.accent, look.px(2)) } else { (p.edge, 1) };
            rounded(dc, px(x, y, w, h), p.paper, Some(edge), look.px(8));
        }
    }
    if GetWindowTextLengthW(item(window, WARNING)) > 0 {
        let (x, y, _, _) = frame(WARNING);
        words(dc, look.icons, warn_color(p), WARN_GLYPH, px(x - 24, y - 1, 20, 20), DT_SINGLELINE | DT_LEFT | DT_TOP);
    }
    if let Some(state) = state(window) {
        let (x, y, w, h) = moved(TRACK, one_column());
        rounded(dc, px(x, y, w, h), mix(p.paper, p.edge, 0.35), None, look.px(3));
        let (from, long) = thumb(state.top.get());
        rounded(dc, px(x, from + y - TRACK.1, w, long), p.soft, None, look.px(3));
    }
}

/// An address box's example, such as "such as 100.64.0.5:8770", while the box is empty and does not have the keyboard.
unsafe extern "system" fn paint_cue(window: HWND, msg: u32, wp: WPARAM, lp: LPARAM, _id: usize, _data: usize) -> LRESULT {
    // The up and down arrows move between the address boxes, scrolling the list at its first and last row in view.
    let slot = (GetDlgCtrlID(window) as usize).wrapping_sub(ADDRESS);
    if msg == WM_KEYDOWN && slot < SLOTS && (wp.0 == VK_DOWN.0 as usize || wp.0 == VK_UP.0 as usize) {
        let parent = GetParent(window).unwrap_or_default();
        if let Some(state) = state(parent) {
            let down = wp.0 == VK_DOWN.0 as usize;
            match (down, slot) {
                (true, s) if s + 1 < SLOTS => drop(SetFocus(Some(item(parent, ADDRESS + s + 1)))),
                (false, s) if s > 0 => drop(SetFocus(Some(item(parent, ADDRESS + s - 1)))),
                _ => {
                    scroll_to(parent, state.top.get() as isize + if down { 1 } else { -1 });
                    SendMessageW(window, EM_SETSEL, Some(WPARAM(0)), Some(LPARAM(-1)));
                }
            }
            return LRESULT(0);
        }
    }
    // The example is drawn over all of the box, so all of it is made empty first: over itself it would get bolder. The
    // box's own drawing, next, takes this as done, so it asks for no other.
    if msg == WM_PAINT && GetWindowTextLengthW(window) == 0 {
        let _ = InvalidateRect(Some(window), None, true);
    }
    let done = DefSubclassProc(window, msg, wp, lp);
    match msg {
        // Asked for a picture of itself, the box is handed the DC to draw on.
        WM_PAINT | WM_PRINTCLIENT if GetWindowTextLengthW(window) == 0 && GetFocus() != window => {
            let parent = GetParent(window).unwrap_or_default();
            if let Some(state) = state(parent) {
                let look = state.look.borrow();
                let mut area = RECT::default();
                SendMessageW(window, EM_GETRECT, None, Some(LPARAM(&mut area as *mut RECT as isize)));
                let own = (msg == WM_PAINT).then(|| GetDC(Some(window)));
                let dc = own.unwrap_or(HDC(wp.0 as *mut _));
                words(dc, look.text, look.palette.soft, tr("such as 100.64.0.5:8770"), area, DT_SINGLELINE | DT_LEFT | DT_END_ELLIPSIS);
                if own.is_some() {
                    ReleaseDC(Some(window), dc);
                }
            }
        }
        WM_NCDESTROY => {
            let _ = RemoveWindowSubclass(window, Some(paint_cue), 2);
        }
        _ => {}
    }
    done
}

/// The closed box of a drop-down, drawn to match the address boxes: rounded, with a chevron, and in the accent when
/// it has the keyboard or is open.
unsafe extern "system" fn paint_choice(window: HWND, msg: u32, wp: WPARAM, lp: LPARAM, _id: usize, _data: usize) -> LRESULT {
    match msg {
        // The wheel scrolls the list of computers, not the choice under the pointer, unless its list is open.
        WM_MOUSEWHEEL if SendMessageW(window, CB_GETDROPPEDSTATE, None, None).0 == 0 => {
            return SendMessageW(GetParent(window).unwrap_or_default(), msg, Some(wp), Some(lp));
        }
        WM_PAINT => {
            let parent = GetParent(window).unwrap_or_default();
            if let Some(state) = state(parent) {
                let mut paint = PAINTSTRUCT::default();
                let dc = BeginPaint(window, &mut paint);
                draw_choice(window, dc, &state.look.borrow());
                let _ = EndPaint(window, &paint);
                return LRESULT(0);
            }
        }
        WM_PRINTCLIENT => {
            if let Some(state) = state(GetParent(window).unwrap_or_default()) {
                draw_choice(window, HDC(wp.0 as *mut _), &state.look.borrow());
                return LRESULT(0);
            }
        }
        WM_ERASEBKGND => return LRESULT(1),
        WM_NCDESTROY => {
            let _ = RemoveWindowSubclass(window, Some(paint_choice), 1);
        }
        _ => {}
    }
    DefSubclassProc(window, msg, wp, lp)
}

unsafe fn draw_choice(window: HWND, dc: HDC, look: &Look) {
    let p = &look.palette;
    let mut all = RECT::default();
    let _ = GetClientRect(window, &mut all);
    FillRect(dc, &all, look.field);
    let open = SendMessageW(window, CB_GETDROPPEDSTATE, None, None).0 != 0;
    let lit = open || GetFocus() == window;
    rounded(dc, all, p.paper, Some(if lit { (p.accent, look.px(2)) } else { (p.edge, 1) }), look.px(8));
    let at = SendMessageW(window, CB_GETCURSEL, None, None).0;
    if let Some(text) = usize::try_from(at).ok().and_then(|i| options(GetDlgCtrlID(window) as usize).get(i).copied()) {
        let area = RECT { left: all.left + look.px(10), right: all.right - look.px(28), ..all };
        words(dc, look.text, p.ink, tr(text), area, DT_SINGLELINE | DT_VCENTER | DT_LEFT | DT_END_ELLIPSIS);
    }
    let mark = RECT { left: all.right - look.px(28), right: all.right - look.px(10), ..all };
    words(dc, look.small_icons, if lit { p.accent } else { p.soft }, CHEVRON, mark, DT_SINGLELINE | DT_VCENTER | DT_RIGHT);
}

/// One line of a drop-down's open list. The closed box is redrawn by `paint_choice` instead.
unsafe fn draw_list_item(draw: &DRAWITEMSTRUCT, look: &Look) {
    if draw.itemState.0 & ODS_COMBOBOXEDIT.0 != 0 {
        let _ = InvalidateRect(Some(draw.hwndItem), None, false);
        return;
    }
    let Some(text) = options(draw.CtlID as usize).get(draw.itemID as usize).copied() else { return };
    let p = &look.palette;
    let picked = draw.itemState.0 & ODS_SELECTED.0 != 0;
    let back = CreateSolidBrush(gdi(if picked { mix(p.paper, p.accent, 0.2) } else { p.paper }));
    FillRect(draw.hDC, &draw.rcItem, back);
    let _ = DeleteObject(back.into());
    let area = RECT { left: draw.rcItem.left + look.px(10), ..draw.rcItem };
    words(draw.hDC, look.text, p.ink, tr(text), area, DT_SINGLELINE | DT_VCENTER | DT_LEFT | DT_END_ELLIPSIS);
}

/// "Contact us", drawn as a link in the accent, underlined under the pointer, with a mark that says it opens a page.
/// Opens the forum, from Contact us here and in the log window.
pub unsafe fn contact(window: HWND) {
    ShellExecuteW(Some(window), w!("open"), &HSTRING::from(FORUM), None, None, SW_SHOWNORMAL);
}

/// How wide Contact us is with the mark after it (draw_link), at the window's scale.
pub unsafe fn link_width(window: HWND, look: &Look) -> i32 {
    look.width(window, tr("Contact us")) + look.px(6 + 14)
}

/// A button drawn as a link: on the page with the mark of a page that opens elsewhere (`away`), or on a card without
/// it.
pub unsafe fn draw_link(draw: &NMCUSTOMDRAW, look: &Look, away: bool) -> LRESULT {
    if draw.dwDrawStage != CDDS_PREPAINT {
        return LRESULT(CDRF_DODEFAULT as isize);
    }
    let p = &look.palette;
    let (dc, area) = (draw.hdc, draw.rc);
    FillRect(dc, &area, if away { look.page } else { look.field });
    let mut text = [0u16; 128];
    let length = GetWindowTextW(draw.hdr.hwndFrom, &mut text) as usize;
    let text = String::from_utf16_lossy(&text[..length]);
    // The English under a translation (lang::safe).
    let (text, english) = text.split_once('\n').unwrap_or((&text, ""));
    let hot = draw.uItemState.contains(CDIS_HOT);
    let mut font = LOGFONTW::default();
    GetObjectW(look.text.into(), size_of::<LOGFONTW>() as i32, Some(&mut font as *mut LOGFONTW as *mut _));
    font.lfUnderline = hot as u8;
    let line = CreateFontIndirectW(&font);
    let color = mix(p.accent, p.ink, if draw.uItemState.contains(CDIS_SELECTED) { 0.25 } else { 0.0 });
    let flags = DT_SINGLELINE | DT_LEFT;
    let size = words(dc, line, color, text, area, flags | DT_CALCRECT);
    let small = if english.is_empty() { RECT::default() } else { words(dc, look.small, p.soft, english, area, flags | DT_CALCRECT) };
    let (over, under) = (size.bottom - size.top, small.bottom - small.top);
    // On a card the link ends at the right, where the card's title leaves room.
    let wide = size.right - size.left;
    let left = if away { area.left } else { (area.right - wide).max(area.left) };
    let top = (area.top + area.bottom - over - under) / 2;
    let shown = RECT { left, top, right: left + wide, bottom: top + over };
    words(dc, line, color, text, shown, flags);
    let beneath = RECT { left: (area.right - (small.right - small.left)).max(area.left), top: top + over, right: area.right, bottom: area.bottom };
    if !english.is_empty() {
        words(dc, look.small, p.soft, english, beneath, flags);
    }
    let _ = DeleteObject(line.into());
    let mark = if away { RECT { left: shown.right + look.px(6), right: shown.right + look.px(22), ..area } } else { shown };
    if away {
        words(dc, look.small_icons, color, OPEN_NEW, mark, DT_SINGLELINE | DT_VCENTER | DT_LEFT);
    }
    if draw.uItemState.contains(CDIS_FOCUS) && draw.uItemState.contains(CDIS_SHOWKEYBOARDCUES) {
        SetTextColor(dc, gdi(p.ink));
        SetBkColor(dc, gdi(p.page));
        let around = RECT { left: area.left - look.px(2), right: mark.right + look.px(2), top: area.top + look.px(4), bottom: area.bottom - look.px(4) };
        let _ = DrawFocusRect(dc, &around);
    }
    LRESULT(CDRF_SKIPDEFAULT as isize)
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::lang::Lang;

    #[test]
    fn the_room_a_log_needs_is_said_in_plain_figures() {
        assert_eq!(room_text(40_000.0), tr("less than 0.1 MB"));
        assert_eq!(room_text(2_700_000.0), "2.7 MB");
        assert_eq!(room_text(25e6), "25 MB");
        assert_eq!(room_text(1.2e9), "1.2 GB");
        assert_eq!(kept_days(2, Term::Years), 730.5);
    }

    #[test]
    fn each_listed_computer_adds_to_the_estimate() {
        assert_eq!(day_kb(0), 45.0);
        assert_eq!(day_kb(1), 85.0);
        assert_eq!(day_kb(4), 205.0);
    }

    /// The real window, not shown, on this test's own settings. One at a time: some of its layout is the program's.
    unsafe fn opened() -> HWND {
        static INSTANCE: std::sync::OnceLock<isize> = std::sync::OnceLock::new();
        let instance = HINSTANCE(*INSTANCE.get_or_init(|| register(CLASS, Some(on_message), IDC_ARROW).unwrap().0 as isize) as *mut _);
        CreateWindowExW(WS_EX_CONTROLPARENT, CLASS, w!("x"), STYLE, 0, 0, 900, 700, None, None, Some(instance), None).unwrap()
    }

    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    const NAS: &str = "nas:8770";

    unsafe fn click(window: HWND, id: usize) {
        SendMessageW(item(window, id), BM_CLICK, None, None);
    }

    /// Chooses a line in a drop-down as a person does: Windows tells the window of it.
    unsafe fn choose(window: HWND, id: usize, line: usize) {
        pick(window, id, line);
        SendMessageW(window, WM_COMMAND, Some(WPARAM(id | (CBN_SELCHANGE as usize) << 16)), None);
    }

    /// An update closes the settings while a box is open over them. What is typed in the box is asked about, there and in a box
    /// over that one, and the settings stay for as long as one of them does.
    #[test]
    fn a_box_with_something_typed_keeps_the_settings_open() {
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        let own = crate::trial::Settings::new("settings-boxes");
        unsafe {
            let window = opened();
            // As wait_over does, without its loop.
            let put = |over: HWND, under: HWND| {
                let _ = EnableWindow(under, false);
                over
            };
            let warnings = put(crate::warn_box::open(window, crate::heat::Unit::Celsius, crate::Modules::ALL).unwrap(), window);
            let limits = put(crate::limits::open(warnings, &[(String::new(), crate::drives::Limits::default())]).unwrap(), warnings);
            let field = crate::limits::first_figure(limits);
            SetWindowTextW(field, w!("37")).unwrap();
            let there = || [window, warnings, limits].map(|w| IsWindow(Some(w)).as_bool());
            assert!(!shut(window));
            assert_eq!((own.asked().len(), there()), (1, [true; 3]), "asked once, by the box that holds it");
            // One whose question is open is not asked a second time.
            let _ = EnableWindow(limits, false);
            assert!(!shut(window) && own.asked().is_empty() && there() == [true; 3]);
            let _ = EnableWindow(limits, true);
            // Nothing typed any more: all of them go.
            SetWindowTextW(field, &HSTRING::from(crate::drives::Limits::default().percent.to_string())).unwrap();
            assert!(shut(window) && own.asked().is_empty() && there() == [false; 3]);
        }
    }

    unsafe fn shut(window: HWND) -> bool {
        SendMessageW(window, WM_CLOSE, None, None);
        !IsWindow(Some(window)).as_bool()
    }

    unsafe fn lit(window: HWND) -> bool {
        windows::Win32::UI::Input::KeyboardAndMouse::IsWindowEnabled(item(window, SAVE)).as_bool()
    }

    /// Every switch and choice as the settings hold them: five switches, this computer's choice, the meters' place and
    /// the listed computer's choice.
    fn held() -> ([bool; 5], Show, Spot, Show) {
        let c = Choices::read();
        ([c.top_speed, c.log, c.names, crate::alert::on(), crate::more::wake_shared()], crate::remote::own_show(), crate::remote::spot_shown(), crate::remote::saved()[0].show)
    }

    fn list_nas() {
        let mut list: [Wanted; OTHERS] = Default::default();
        list[0].address = NAS.into();
        assert!(crate::remote::save(&list));
    }

    /// Each switch and each choice is changed, the window is closed with its X, and all of it is there when it
    /// opens again. Save never lights and nothing is asked.
    #[test]
    fn a_switch_or_a_choice_is_saved_at_once() {
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        let own = crate::trial::Settings::new("at once");
        // Days past the time chosen may be in the log of whoever runs this; nothing here deletes them.
        own.answer(IDYES);
        list_nas();
        let before = held();
        unsafe {
            let window = opened();
            for id in [TOP, LOG, NAMES, ALERTS, WAKE] {
                let was = held();
                click(window, id);
                assert_ne!(held(), was, "{id}");
                assert!(!lit(window) && text_of(window, CANCEL) == tr("Close"), "{id}");
            }
            let line = |id: usize| (picked(window, id) + 1) % options(id).len();
            for (id, line) in [OWN_CHOICE, SPOT_CHOICE, CHOICE].map(|id| (id, line(id))) {
                let was = held();
                choose(window, id, line);
                assert_ne!(held(), was, "{id}");
                assert!(!lit(window), "{id}");
            }
            let after = held();
            assert!((0..5).all(|k| after.0[k] != before.0[k]) && after.1 != before.1 && after.2 != before.2 && after.3 != before.3);
            let folder = std::env::temp_dir().join(format!("hud at once {}", std::process::id()));
            use_folder(window, folder.clone());
            assert_eq!(crate::archive::place().as_deref(), Some(folder.as_path()));
            assert!(!lit(window) && shut(window));
            assert!(own.asked().iter().all(|t| t.contains("older than")));
            assert_eq!(held(), after);
            let again = opened();
            assert_eq!([TOP, LOG, NAMES, ALERTS, WAKE].map(|id| ticked(again, id)), after.0);
            assert_eq!((Show::ALL[picked(again, OWN_CHOICE)].0, Spot::ALL[picked(again, SPOT_CHOICE)].0, Show::ALL[picked(again, CHOICE)].0), (after.1, after.2, after.3));
            assert_eq!(text_of(again, WHERE), folder.to_string_lossy()[..].chars().take(127).collect::<String>());
            assert!(!lit(again) && shut(again));
            let _ = std::fs::remove_dir_all(folder);
        }
    }

    /// A listed computer whose address is changed keeps its drive limits and whether it is told
    /// unplugged.
    #[test]
    fn a_new_address_keeps_what_was_chosen_for_the_computer() {
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        let own = crate::trial::Settings::new("moved");
        own.answer(IDYES);
        list_nas();
        let limits = crate::drives::Limits { percent: 5, gb: 40, both: true };
        assert!(crate::drives::save_limits(&[(NAS.into(), limits)]) && crate::warn::save_unplugged(&[(NAS.into(), false)]));
        unsafe {
            let window = opened();
            say(window, ADDRESS, "nas2:8770");
            assert!(save(window));
            assert!(shut(window));
        }
        let now = [NAS, "nas2:8770"].map(|a| (crate::drives::limits_of(&crate::drives::saved_limits(), a), crate::warn::unplugged_of(&crate::warn::saved_unplugged(), a)));
        assert_eq!(now, [(crate::drives::Limits::default(), true), (limits, false)]);
    }

    /// What is kept for a computer by its address stays with that computer. One that comes to an address where
    /// another one was finds nothing of the other's there, and one that is taken out of the list and put back begins anew.
    /// What stays in the list, and what this computer has, is not touched, also not while Windows refuses to save.
    #[test]
    fn nothing_is_left_at_an_address_for_the_next_computer() {
        use crate::drives::{limits_of, save_limits, saved_limits, Limits};
        use crate::warn::{save_unplugged, saved_unplugged, unplugged_of};
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        let own = crate::trial::Settings::new("next computer");
        own.answer(IDYES);
        let (laptop, tablet, attic) = ("10.0.0.7:8770", "10.0.0.8:8770", "10.0.0.9:8770");
        let (few, first) = (Limits { percent: 5, gb: 0, both: false }, Limits::default());
        // The laptop has nothing kept; the tablet, the attic and this computer have.
        let begin = || {
            let mut list: [Wanted; OTHERS] = Default::default();
            for (wanted, address) in list.iter_mut().zip([laptop, tablet, attic]) {
                wanted.address = address.into();
            }
            let kept = ["", tablet, attic];
            assert!(crate::remote::save(&list) && save_limits(&kept.map(|a| (a.to_string(), few))) && save_unplugged(&kept.map(|a| (a.to_string(), false))));
        };
        let held = |address: &str| (limits_of(&saved_limits(), address), unplugged_of(&saved_unplugged(), address));
        let (chosen, anew) = ((few, false), (first, true));
        // Saves the rows as typed, from the first on.
        let set = |rows: &[(usize, &str)]| unsafe {
            let window = opened();
            rows.iter().for_each(|(k, address)| say(window, ADDRESS + k, address));
            let done = save(window);
            let _ = DestroyWindow(window);
            done
        };
        begin();
        assert!(set(&[(1, "")]));
        assert_eq!([tablet, attic, ""].map(held), [anew, chosen, chosen], "taken out");
        assert!(set(&[(1, tablet)]));
        assert_eq!([tablet, attic, ""].map(held), [anew, chosen, chosen], "put back, or another one there");
        begin();
        assert!(set(&[(1, "")]) && set(&[(0, tablet)]));
        assert_eq!([tablet, laptop, attic, ""].map(held), [anew, anew, chosen, chosen], "the laptop comes to it later");
        // What an older version left there, or this one before it was mended.
        begin();
        assert!(save_limits(&[("10.0.0.5:8770".to_string(), few)]) && save_unplugged(&[("10.0.0.5:8770".to_string(), false)]));
        assert!(set(&[(0, "10.0.0.5:8770")]));
        assert_eq!(held("10.0.0.5:8770"), anew, "left there before");
        begin();
        own.refuse(true);
        assert!(!set(&[(1, "")]));
        own.refuse(false);
        assert_eq!([tablet, attic, ""].map(held), [chosen; 3], "not saved, so nothing is let go");
        // How a computer is shown is saved with the list, at once.
        unsafe {
            let window = opened();
            let line = (picked(window, CHOICE + 1) + 1) % options(CHOICE + 1).len();
            choose(window, CHOICE + 1, line);
            assert!(!lit(window) && shut(window));
        }
        assert_eq!([tablet, attic, ""].map(held), [chosen; 3]);
    }

    /// What is typed waits for Save, and with it the unit beside a figure and how a computer is shown whose
    /// address is not saved. Closing with the X asks; nothing is lost without a word.
    #[test]
    fn what_is_typed_waits_for_save() {
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        let own = crate::trial::Settings::new("typed");
        own.answer(IDYES);
        list_nas();
        assert!(Choices { log: false, ..Choices::FIRST }.save());
        let all = || (Choices::read(), (), crate::share::saved(), crate::remote::saved());
        let before = all();
        unsafe {
            let window = opened();
            let changes: [(&str, &dyn Fn(), &dyn Fn()); 7] = [
                ("every", &|| say(window, EVERY, "7"), &|| say(window, EVERY, "1")),
                ("its unit", &|| click(window, MINUTES), &|| click(window, HOURS)),
                ("keep", &|| say(window, KEEP, "3"), &|| say(window, KEEP, "1")),
                ("its unit", &|| click(window, TERM), &|| click(window, TERM + 2)),
                ("share", &|| say(window, SHARE, "100.64.0.5:8770"), &|| say(window, SHARE, "")),
                ("address", &|| say(window, ADDRESS, "nas2:8770"), &|| say(window, ADDRESS, NAS)),
                ("a second address", &|| say(window, ADDRESS + 1, "pi:8770"), &|| say(window, ADDRESS + 1, "")),
            ];
            for (what, there, back) in changes {
                there();
                assert!(lit(window) && text_of(window, CANCEL) == tr("Cancel"), "{what}");
                back();
                assert!(!lit(window) && text_of(window, CANCEL) == tr("Close"), "{what}");
                assert_eq!(all(), before, "{what}");
            }
            // Beside an empty address a choice says nothing yet; beside one just typed it goes with it.
            choose(window, CHOICE + 1, 2);
            assert!(!lit(window));
            say(window, ADDRESS + 1, "pi:8770");
            choose(window, CHOICE + 1, 1);
            say(window, SHARE, "100.64.0.5:8770");
            say(window, KEEP, "2");
            // A switch turned meanwhile is saved, and nothing of what is typed with it.
            click(window, TOP);
            assert!(all().0 == Choices { top_speed: true, ..before.0 } && all().2.is_empty() && all().3 == before.3 && lit(window));
            assert!(own.asked().is_empty());
            own.answer(IDCANCEL);
            assert!(!shut(window) && lit(window), "stays open");
            own.answer(IDYES);
            say(window, SHARE, "nonsense");
            assert!(!shut(window) && all().2.is_empty(), "what cannot be used is not saved, and the window stays");
            say(window, SHARE, "100.64.0.5:8770");
            own.asked();
            assert!(shut(window));
            assert_eq!(own.asked()[0], tr("What you typed is not saved yet. Do you want to save it?"));
            let after = all();
            assert_eq!((after.0.keep, after.2.as_str(), after.3[1].address.as_str(), after.3[1].show), (2, "100.64.0.5:8770", "pi:8770", Show::ALL[1].0));
            let window = opened();
            say(window, SHARE, "");
            own.answer(IDNO);
            assert!(shut(window) && all() == after, "closed without saving, as asked");
            let window = opened();
            say(window, KEEP, "4");
            assert!(lit(window) && save(window) && !lit(window) && IsWindow(Some(window)).as_bool(), "Save leaves the window open");
            assert_eq!(all().0.keep, 4);
            assert!(shut(window));
        }
    }

    /// The service that shares before sign-in is left behind by a new address or an emptied box: one question, one approval,
    /// and nothing more about it if the person says no. What was typed is saved in every case.
    #[test]
    fn the_service_before_sign_in_goes_along_with_the_address() {
        use crate::early::stand_in;
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        let own = crate::trial::Settings::new("behind");
        let (a, b) = ("100.64.0.5:8770", "100.64.0.6:8770");
        let there = || crate::early::address().map(|a| a.to_string());
        unsafe {
            let window = opened();
            let put = |text: &str| {
                say(window, SHARE, text);
                assert!(save(window) && !lit(window) && windows::Win32::UI::Input::KeyboardAndMouse::IsWindowEnabled(window).as_bool());
                assert_eq!(crate::share::saved(), text);
                (own.asked(), stand_in::asked())
            };
            own.answer(IDYES);
            assert_eq!(put(a), (vec![], vec![]), "no service, no question");
            stand_in::set(Some((a, "1.2.0", None)), true);
            let (asked, words) = put(b);
            assert!(asked.len() == 2 && asked[0].contains(a) && asked[0].contains(b) && asked[1].contains(b), "{asked:?}");
            assert!(words.len() == 1 && words[0].contains(b), "{words:?}");
            assert_eq!(there().as_deref(), Some(b));
            // Something else is saved: no word of the service.
            say(window, KEEP, "4");
            assert!(save(window) && own.asked().is_empty() && stand_in::asked().is_empty());
            // No, in the question, and later approval refused: the service stays where it is.
            own.answer(IDNO);
            let (asked, words) = put(a);
            assert_eq!((asked.len(), words.len(), there().as_deref()), (1, 0, Some(b)));
            assert!(crate::early::line(a.parse().ok()).unwrap().0.contains(b), "the menu names the address where it answers still");
            own.answer(IDYES);
            stand_in::set(Some((b, "1.2.0", None)), false);
            let (asked, words) = put("");
            assert_eq!((asked.len(), words.len(), there().as_deref()), (2, 1, Some(b)));
            assert!(asked[1].contains(b), "it is said that the service stays, and where: {asked:?}");
            assert!(crate::early::line(None).unwrap().0.contains(b));
            // Emptied and approved.
            put(a);
            stand_in::set(Some((a, "1.2.0", None)), true);
            let (asked, words) = put("");
            assert_eq!((asked.len(), words.len(), there()), (2, 1, None));
            assert_eq!(crate::early::line(None), None);
            // Another person's service is left alone.
            stand_in::set(Some((a, "1.2.0", Some("S-1-5-21-1-2-3-4"))), true);
            assert_eq!(put(b), (vec![], vec![]));
            // Asked also when the window is closed with something typed, and it closes only after that.
            stand_in::set(Some((b, "1.2.0", None)), true);
            say(window, SHARE, "");
            assert!(shut(window));
            assert_eq!((own.asked().len(), stand_in::asked().len(), there()), (3, 1, None));
        }
    }

    /// A switch or a choice that Windows does not save goes back to what it was, and the person is told.
    #[test]
    fn what_windows_refuses_goes_back() {
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        let own = crate::trial::Settings::new("refused");
        own.answer(IDYES);
        list_nas();
        assert!(Choices { log: false, ..Choices::FIRST }.save());
        let before = held();
        unsafe {
            let window = opened();
            own.refuse(true);
            let said = [tr("Windows did not save that setting, so nothing was changed. Please try again.")];
            for id in [TOP, LOG, NAMES, ALERTS, WAKE] {
                let was = ticked(window, id);
                click(window, id);
                assert_eq!((ticked(window, id), own.asked()), (was, said.map(String::from).to_vec()), "{id}");
            }
            for id in [OWN_CHOICE, SPOT_CHOICE, CHOICE] {
                let was = picked(window, id);
                choose(window, id, (was + 1) % options(id).len());
                assert_eq!((picked(window, id), own.asked()), (was, said.map(String::from).to_vec()), "{id}");
            }
            let place = text_of(window, WHERE);
            use_folder(window, std::env::temp_dir().join("hud refused"));
            assert_eq!((text_of(window, WHERE), own.asked().pop()), (place, Some(said[0].to_string())));
            say(window, KEEP, "4");
            assert!(!save(window) && lit(window) && text_of(window, KEEP) == "4", "what is typed stays, to try again");
            own.refuse(false);
            assert!(held() == before && save(window) && shut(window));
            let _ = std::fs::remove_dir_all(std::env::temp_dir().join("hud refused"));
        }
    }

    /// The first time the log is turned on, the time that days are kept is settled as shown (Choices::decided).
    #[test]
    fn the_first_switch_of_the_log_settles_how_long_days_are_kept() {
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        let own = crate::trial::Settings::new("first log");
        own.answer(IDYES);
        unsafe {
            let window = opened();
            click(window, NAMES);
            click(window, NAMES);
            assert!(!Choices::read().decided);
            say(window, KEEP, "4");
            click(window, LOG);
            assert_eq!(Choices::read(), Choices { log: true, ..Choices::FIRST }, "another time is typed");
            click(window, LOG);
            say(window, KEEP, "1");
            click(window, LOG);
            assert_eq!(Choices::read(), Choices { log: true, decided: true, ..Choices::FIRST });
            assert!(shut(window));
        }
    }

    /// A folder with days of 1970 in it, which are past any time, under another computer's mark.
    fn anothers(folder: &std::path::Path) {
        std::fs::create_dir_all(folder).unwrap();
        std::fs::write(folder.join("computer.id"), "0123456789abcdef").unwrap();
        for day in 1..=3 {
            std::fs::write(folder.join(crate::dates::write(day) + ".hudlog"), b"x").unwrap();
        }
    }

    fn base(name: &str) -> PathBuf {
        let base = std::env::temp_dir().join(format!("hud-settings-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        base
    }

    /// As the log is turned on for the first time, the person is asked whose the days in Documents are.
    #[test]
    fn turning_the_log_on_asks_about_days_from_before() {
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        for (answer, theirs) in [(IDYES, true), (IDNO, false)] {
            let own = crate::trial::Settings::new("log again");
            let base = base("again");
            own.documents_at(base.clone());
            let first = crate::archive::place_unseen().unwrap();
            anothers(&first);
            own.answer(answer);
            unsafe {
                let window = opened();
                assert_eq!(text_of(window, WHERE), first.to_string_lossy());
                click(window, LOG);
                let asked = own.asked();
                assert!(asked[0].contains(&*first.to_string_lossy()), "{asked:?}");
                // Taken over, its old days are past the time that is settled now, and that is asked as well.
                assert_eq!((asked.len(), Choices::read().log, crate::archive::is_anothers(&first)), (1 + theirs as usize, true, !theirs));
                click(window, LOG);
                click(window, LOG);
                assert!(own.asked().is_empty() && shut(window), "asked once");
            }
            let _ = std::fs::remove_dir_all(&base);
        }
    }

    /// Before the person has settled how long days are kept, a change of the folder asks nothing about
    /// deleting; and a folder of another computer stays that computer's when the choice is not saved.
    #[test]
    fn a_folder_that_is_not_saved_is_not_taken_over() {
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        let own = crate::trial::Settings::new("not taken");
        let folder = base("taken");
        anothers(&folder);
        own.answer(IDYES);
        unsafe {
            let window = opened();
            own.refuse(true);
            use_folder(window, folder.clone());
            assert_eq!(own.asked().len(), 2, "whose it is, and that it was not saved");
            assert!(crate::archive::is_anothers(&folder) && text_of(window, WHERE) != folder.to_string_lossy());
            own.refuse(false);
            use_folder(window, folder.clone());
            assert_eq!(own.asked().len(), 1, "nothing is deleted yet, so nothing is asked about that");
            assert!(!crate::archive::is_anothers(&folder) && text_of(window, WHERE) == folder.to_string_lossy());
            // Once it is settled, the old days are asked about.
            assert!(Choices { decided: true, ..Choices::FIRST }.save());
            let other = base("taken too");
            anothers(&other);
            own.answer(IDNO);
            use_folder(window, other.clone());
            own.answer(IDYES);
            use_folder(window, other.clone());
            assert_eq!(own.asked().len(), 3);
            assert!(shut(window));
            for f in [folder, other] {
                let _ = std::fs::remove_dir_all(f);
            }
        }
    }

    /// Windows ends the window at sign-out while a drive is waited for. What belongs to the window outlasts
    /// the work that uses it.
    #[test]
    fn a_sign_out_during_the_work_leaves_the_windows_state_until_it_is_done() {
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        let _own = crate::trial::Settings::new("sign-out");
        unsafe {
            let window = opened();
            let to = window.0 as isize;
            let before = FREED.get();
            {
                // As a handler of the window's messages has it.
                let _at_work = crate::look::AtWork::on(window);
                let state = state(window).unwrap();
                apart(window, move || SendMessageW(HWND(to as *mut _), WM_ENDSESSION, Some(WPARAM(1)), Some(LPARAM(0))));
                assert!(!IsWindow(Some(window)).as_bool());
                assert_eq!(FREED.get(), before);
                assert_eq!(state.rows.borrow().len(), OTHERS);
            }
            assert_eq!(FREED.get(), before + 1, "and not longer");
        }
    }

    /// The window opens without a look into the archive's folders, which may be on a drive that is slow to
    /// answer. The look comes after, on a thread of its own, and corrects the folder shown.
    #[test]
    fn the_window_does_not_wait_for_the_archive() {
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        let own = crate::trial::Settings::new("slow");
        let base = base("slow");
        own.documents_at(base.clone());
        unsafe {
            let before = crate::archive::LOOKS.get();
            let window = opened();
            assert_eq!(crate::archive::LOOKS.get(), before);
            let shown = PathBuf::from(text_of(window, WHERE));
            let real = shown.with_file_name("PC (2)");
            let found = |shown: &PathBuf| Found { used: 5, full: true, away: false, shown: shown.clone(), place: real.clone(), whose: false };
            *FOUND.lock().unwrap() = found(&base);
            looked(window);
            assert_eq!(PathBuf::from(text_of(window, WHERE)), shown, "another folder was chosen since that look began");
            *FOUND.lock().unwrap() = found(&shown);
            looked(window);
            assert_eq!((PathBuf::from(text_of(window, WHERE)), state(window).unwrap().used.get()), (real, 5));
            assert!(shut(window));
        }
    }

    /// The reason Windows gives most often: the address is not this computer's.
    const WHY: &str = "The requested address is not valid in its context. (os error 10049)";
    /// The longest reason Windows gives, for a port another program holds.
    const LONGEST_WHY: &str = "Only one usage of each socket address (protocol/network address/port) is normally permitted. (os error 10048)";

    /// Every text a language shows, with the room it has: (what, bold, words, room across, room down, wraps).
    fn texts(language: Lang) -> Vec<(String, bool, String, i32, i32, bool)> {
        let mut all = Vec::new();
        let longest = [
            (DATA, language.fill("The last check used {0}. A full day of checks uses about {1}.", &[&"149 MB", &"216 GB"])),
            (ROOM, language.fill("Each day of the log is deleted after that time. The log can grow to about {0}. It uses {1} now.", &[&"160.4 GB", &"999.9 MB"])),
            (MACHINE, language.machine_note().to_string()),
            (OTHERS_NOTE, language.fill("{0} answers, but not with its readings ({1}). Type the address and port at which it shares its meters.", &[&"workshop-computer.fritz.box:65535", &"421"])),
            (WARNING, language.fill("Not sharing: this computer could not use {0} ({1}). It keeps trying. If this stays, please check the address in Settings.", &[&"100.100.100.100:65535", &LONGEST_WHY])),
        ];
        for (id, kind, text, (_, _, w, h)) in ITEMS {
            let own = || if text.len() == 2 { text.to_string() } else if lang::SAFETY.contains(&text) { language.safe(text) } else { language.tr(text).to_string() };
            let text = longest.iter().find(|l| l.0 == id).map_or_else(own, |l| l.1.clone());
            let (room, wrap) = match kind {
                Kind::Switch => (w - 52, false),
                Kind::First | Kind::Other | Kind::Button | Kind::Main => (w - 16, false),
                Kind::Link => (w - 24, false),
                Kind::Note | Kind::Warning => (w, true),
                _ => (w, false),
            };
            all.push((format!("{id}"), false, text, room, h, wrap));
        }
        for (_, title, (x, _, w, _)) in CARDS {
            // The Logs and Alerts cards' titles end before the link in their row.
            let room = match title {
                "Logs" => area_of(CLEAR).0 - x - TITLE_AT - 8,
                "Alerts" => area_of(WATCH).0 - x - TITLE_AT - 8,
                "Computers" => area_of(LANGUAGE_WORDS).0 - x - TITLE_AT - 8,
                _ => w - TITLE_AT - 16,
            };
            let text = if lang::SAFETY.contains(&title) { language.safe(title) } else { language.tr(title).to_string() };
            all.push((title.into(), true, text, room, 36, false));
        }
        for words in options(CHOICE).into_iter().chain(options(SPOT_CHOICE)).chain(options(LANGUAGE)) {
            all.push((words.into(), false, language.tr(words).to_string(), 176 - 10 - 28, 28, false));
        }
        let away = "This folder cannot be reached now. Finished days stay on this computer and move there once it can be reached.";
        let (_, _, w, h) = area_of(ROOM);
        all.push(("away".into(), false, language.tr(away).to_string(), w, h, true));
        let (_, _, w, h) = area_of(OTHERS_NOTE);
        let other = language.fill("{0} answers, but with the page of another program. Type the address and port at which it shares its meters.", &[&"workshop-computer.fritz.box:65535"]);
        all.push(("another program".into(), false, other, w, h, true));
        let (_, _, w, h) = area_of(DATA);
        all.push(("first data".into(), false, language.fill("Each check uses up to 150 MB. A full day uses at most {0}.", &[&"216 GB"]), w, h, true));
        // In one column the line about the translation has two lines beside Save.
        let (_, _, w, h) = placed(MACHINE, true);
        all.push(("machine, one column".into(), false, language.machine_note().to_string(), w, h, true));
        all
    }

    /// Every part's words fit its box in every language, at 100% to 200%, with the boxes grown by the same share.
    /// Fonts do not grow exactly in step with the scale. The notes whose figures change are measured with the longest
    /// figures they can show.
    #[test]
    fn every_language_fits_the_window_at_every_scale() {
        let mut wrong = Vec::new();
        for dpi in [96u32, 120, 144, 168, 192] {
            let grow = |v: i32| scaled(v, dpi);
            for language in Lang::ALL {
                let look = Look::new_in(dpi, language);
                for (what, bold, text, room, h, wrap) in texts(language) {
                    let (room, h) = (grow(room), grow(h));
                    let under = text.contains('\n') && !wrap;
                    let (wide, tall) = unsafe { if under { look.room_for(if bold { look.bold } else { look.text }, &text) } else { look.measure(bold, &text, wrap.then_some(room)) } };
                    if wide > room || tall > h {
                        wrong.push(format!("{dpi} dpi {language:?} {what} {text:?}: {wide}x{tall} in {room}x{h}"));
                    }
                }
            }
        }
        assert!(wrong.is_empty(), "{wrong:#?}");
    }

    /// The language is chosen in the window, which says every word anew at once. What was typed stays, and so does
    /// every other choice. One that Windows refuses goes back.
    #[test]
    fn the_language_is_chosen_and_followed_at_once() {
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        let own = crate::trial::Settings::new("settings-language");
        for windows in Lang::ALL {
            lang::kept::WINDOWS.set(Some(windows));
            let _ = crate::save_number(lang::ENGLISH, 0);
            lang::reload();
            unsafe {
                let window = opened();
                let _ = SetWindowTextW(window, &HSTRING::from(tr(TITLE)));
                let says = |language: Lang| {
                    let mut title = [0u16; 128];
                    let length = GetWindowTextW(window, &mut title) as usize;
                    assert_eq!(String::from_utf16_lossy(&title[..length]), language.tr(TITLE));
                    for (id, kind, text, _) in ITEMS {
                        let now = text_of(window, id);
                        if lang::SAFETY.contains(&text) {
                            assert_eq!(now, language.safe(text));
                            assert!(now.ends_with(&text.replace('&', "")), "{language:?}: {now}");
                        } else if kind == Kind::Choice {
                            assert_eq!(now, language.tr(options(id)[picked(window, id)]), "{language:?} {id}");
                        } else if id == CANCEL {
                            assert_eq!(now, language.tr("Cancel"), "something typed is not saved");
                        } else if !text.is_empty() {
                            assert!(!now.is_empty() && language.tr(text).starts_with(&now), "{now}");
                        }
                    }
                    assert_eq!(text_of(window, MACHINE), language.machine_note());
                    assert_eq!(text_of(window, ADDRESS), "nas:8770");
                };
                say(window, ADDRESS, "nas:8770");
                pick(window, CHOICE, 1);
                can_save(window);
                says(windows);
                for (line, language) in [(1, Lang::En), (0, windows)] {
                    choose(window, LANGUAGE, line);
                    SendMessageW(window, SPEAK, None, None);
                    assert_eq!((lang::current(), lang::english_chosen()), (language, line == 1));
                    assert_eq!((picked(window, LANGUAGE), picked(window, CHOICE)), (line, 1));
                    says(language);
                }
                own.refuse(true);
                choose(window, LANGUAGE, 1);
                assert_eq!((picked(window, LANGUAGE), lang::current(), own.asked().len()), (0, windows, 1));
                own.refuse(false);
                let _ = DestroyWindow(window);
            }
        }
        lang::kept::WINDOWS.set(None);
    }

    /// The log window and the diary say every word anew when the language changes under them.
    #[test]
    fn the_log_and_the_diary_follow_the_language() {
        let _own = crate::trial::Settings::new("log-language");
        let kids = |window: HWND| unsafe {
            unsafe extern "system" fn one(child: HWND, to: LPARAM) -> windows::core::BOOL {
                let mut text = [0u16; 256];
                let length = GetWindowTextW(child, &mut text) as usize;
                (*(to.0 as *mut Vec<String>)).push(String::from_utf16_lossy(&text[..length]));
                TRUE
            }
            let mut all: Vec<String> = Vec::new();
            one(window, LPARAM(&mut all as *mut _ as isize)).unwrap();
            let _ = EnumChildWindows(Some(window), Some(one), LPARAM(&mut all as *mut _ as isize));
            all
        };
        lang::kept::WINDOWS.set(Some(Lang::En));
        lang::reload();
        unsafe {
            for (window, words) in [
                (crate::viewer::open().unwrap(), &["Taskbar System HUD logs", "Temperature", "Power", "Hour", "Day", "Week", "Month", "All", "Zoom in", "Zoom out", "Latest", "Diary", "Save as CSV", "Contact us"][..]),
                (crate::diary_box::open(HWND::default(), 20_000).unwrap(), &["Diary", "Earlier", "Later", "Day", "Month", "Copy the text", "Reading the log."][..]),
            ] {
                for language in Lang::ALL.into_iter().chain([Lang::En]) {
                    lang::kept::WINDOWS.set(Some(language));
                    SendMessageW(window, SPEAK, None, None);
                    let now = kids(window);
                    for word in words {
                        assert!(now.iter().any(|t| t == language.tr(word)), "{language:?}: {word} in {now:?}");
                    }
                    if let Ok(choice) = GetDlgItem(Some(window), 222) {
                        let mut line = [0u16; 128];
                        let length = SendMessageW(choice, CB_GETLBTEXT, Some(WPARAM(0)), Some(LPARAM(line.as_mut_ptr() as isize))).0 as usize;
                        assert_eq!(String::from_utf16_lossy(&line[..length]), language.tr("This computer"));
                    }
                }
                let _ = DestroyWindow(window);
            }
            let _ = PeekMessageW(&mut MSG::default(), None, WM_QUIT, WM_QUIT, PM_REMOVE);
        }
        lang::kept::WINDOWS.set(None);
    }

    /// In every window Tab goes to each thing that can be pressed, chosen or typed in, and on from it. Of a bar of
    /// choices it goes to one, and the arrows to the others.
    #[test]
    fn tab_reaches_everything_in_every_window() {
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        let _own = crate::trial::Settings::new("tab");
        list_nas();
        unsafe extern "system" fn note(child: HWND, to: LPARAM) -> windows::core::BOOL {
            let style = GetWindowLongW(child, GWL_STYLE) as u32;
            let mut class = [0u16; 64];
            let length = GetClassNameW(child, &mut class) as usize;
            let class = String::from_utf16_lossy(&class[..length]);
            if style & WS_VISIBLE.0 != 0 && style & WS_DISABLED.0 == 0 && class != "Static" {
                (*(to.0 as *mut Vec<HWND>)).push(child);
            }
            TRUE
        }
        let rows = [(String::new(), crate::drives::Limits::default()), (NAS.to_string(), crate::drives::Limits::default())];
        unsafe {
            for (name, window) in [
                ("settings", opened()),
                ("log", crate::viewer::open().unwrap()),
                ("diary", crate::diary_box::open(HWND::default(), 20_000).unwrap()),
                ("limits", crate::limits::open(HWND::default(), &rows).unwrap()),
                ("warnings", crate::warn_box::open(HWND::default(), crate::heat::Unit::Celsius, crate::place::Modules::ALL).unwrap()),
                ("unplugged", crate::unplugged_box::open(HWND::default(), &rows.clone().map(|r| (r.0, true))).unwrap()),
                ("watch", crate::watched_box::picture("")),
                ("phone", crate::phone_box::open(HWND::default(), (String::new(), String::new(), false)).unwrap()),
            ] {
                let mut all: Vec<HWND> = Vec::new();
                let _ = EnumChildWindows(Some(window), Some(note), LPARAM(&mut all as *mut _ as isize));
                all.retain(|child| GetParent(*child).is_ok_and(|p| p == window));
                let bar = |child: HWND| GetWindowLongW(child, GWL_STYLE) & (WS_TABSTOP.0 as i32 | BS_TYPEMASK) == BS_AUTORADIOBUTTON;
                for back in [false, true] {
                    let mut keys = [0u8; 256];
                    keys[0x10] = if back { 0x80 } else { 0 };
                    windows::Win32::UI::Input::KeyboardAndMouse::SetKeyboardState(&keys).unwrap();
                    let mut at = GetNextDlgTabItem(window, None, false).unwrap();
                    let mut reached = vec![at];
                    for _ in 0..all.len() {
                        let _ = SetFocus(Some(at));
                        let msg = MSG { hwnd: at, message: WM_KEYDOWN, wParam: WPARAM(9), lParam: LPARAM(1), ..Default::default() };
                        if !IsDialogMessageW(window, &msg).as_bool() {
                            DispatchMessageW(&msg);
                        }
                        at = GetFocus();
                        reached.push(at);
                    }
                    let missed: Vec<i32> = all.iter().filter(|c| !reached.contains(c) && !bar(**c)).map(|c| GetDlgCtrlID(*c)).collect();
                    assert!(missed.is_empty() && all.len() > 2, "{name}, back {back}: {missed:?} of {}", all.len());
                }
                windows::Win32::UI::Input::KeyboardAndMouse::SetKeyboardState(&[0u8; 256]).unwrap();
                let _ = DestroyWindow(window);
            }
            let _ = PeekMessageW(&mut MSG::default(), None, WM_QUIT, WM_QUIT, PM_REMOVE);
        }
    }

    /// After a question it is the window itself that has the keyboard. Work that is done apart then leaves it there, and Tab goes
    /// on. The same goes for a switch that is hidden while it has the keyboard.
    #[test]
    fn work_done_apart_leaves_the_keyboard_in_the_window() {
        crate::trial::out_of_sight("settings-keys", || {
            let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
            let _own = crate::trial::Settings::new("settings-keys");
            unsafe {
                let window = opened();
                let inside = |part: HWND| IsChild(window, part).as_bool();
                for from in [window, item(window, CHANGE)] {
                    let _ = SetFocus(Some(from));
                    apart(window, || ());
                    assert!(GetFocus() == from);
                    assert!(inside(crate::trial::tab(window)));
                }
                let _ = ShowWindow(window, SW_SHOWNOACTIVATE);
                let _ = SetFocus(Some(item(window, WAKE)));
                let _ = ShowWindow(item(window, WAKE), SW_HIDE);
                assert!(GetFocus() != item(window, WAKE) && inside(crate::trial::tab(window)));
                assert!(shut(window));
            }
        });
    }

    /// A shorter time deletes days also in a folder that is away now, once it is back. Nobody can count them then, so it is asked
    /// all the same: once, and only where the time gets shorter or is settled for the first time.
    #[test]
    fn a_shorter_time_is_asked_about_while_the_archive_is_away() {
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        let own = crate::trial::Settings::new("shorter and away");
        let above = std::env::temp_dir().join(format!("hud-away-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&above);
        let (letter, pulled) = (above.join("E"), above.join("E.out"));
        let stick = letter.join("PC");
        std::fs::create_dir_all(&stick).unwrap();
        own.drive_at(&letter, 11);
        assert!(crate::archive::about_to_use(&stick));
        let days = |keep, term| Choices { log: true, decided: true, keep, term, ..Choices::read() };
        let away = "A folder for days of your log cannot be reached now";
        own.answer(IDNO);
        unsafe {
            let window = opened();
            // Whoever runs this may have a log with days that are older, so only what is asked about the folder counts.
            let asked = |choices| {
                own.asked();
                let may = may_delete(window, &stick, choices);
                (may, own.asked().iter().filter(|t| t.contains(away)).count())
            };
            // While it is unplugged, another drive has its letter.
            let out = |out: bool| {
                let _ = std::fs::remove_dir(&letter);
                std::fs::rename(if out { &letter } else { &pulled }, if out { &pulled } else { &letter }).unwrap();
                if out {
                    std::fs::create_dir(&letter).unwrap();
                }
                own.drive_at(&letter, if out { 22 } else { 11 });
            };
            out(true);
            assert!(!Choices::read().decided);
            assert_eq!(asked(days(10, Term::Years)), (false, 1), "settled for the first time");
            assert!(days(10, Term::Years).save());
            out(false);
            assert_eq!(asked(days(7, Term::Days)).1, 0, "it is there, so its days are counted");
            out(true);
            assert_eq!(asked(days(7, Term::Days)), (false, 1));
            own.answer(IDYES);
            assert_eq!(asked(days(9, Term::Years)), (true, 1));
            own.answer(IDNO);
            assert!(days(1, Term::Years).save());
            assert_eq!([days(1, Term::Years), days(2, Term::Years)].map(|c| asked(c).1), [0, 0], "no shorter");
            // One that never held a day is not missed.
            crate::archive::none_left();
            assert_eq!(asked(days(7, Term::Days)).1, 0);
            let _ = DestroyWindow(window);
        }
        let _ = std::fs::remove_dir_all(above);
    }

    /// A new install knows of no folder that held days. One that is away as the time is settled may hold those of an earlier
    /// install, and they would go without a word once it is back.
    #[test]
    fn the_first_time_is_asked_about_while_the_folder_is_away() {
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        let own = crate::trial::Settings::new("first and away");
        let there = std::env::temp_dir().join(format!("hud-first-{}", std::process::id())).join("PC");
        let missing = ('D'..='Z').rev().map(|l| std::path::PathBuf::from(format!("{l}:\\"))).find(|d| !d.exists()).unwrap();
        let first = Choices { log: true, decided: true, ..Choices::FIRST };
        own.answer(IDNO);
        unsafe {
            let window = opened();
            let asked = |place: &std::path::Path| {
                own.asked();
                let may = may_delete(window, place, first);
                (may, own.asked().iter().filter(|t| t.contains("A folder for days of your log cannot be reached now")).count())
            };
            let away = missing.join("Documents").join("Taskbar System HUD").join("PC");
            assert_eq!((Choices::read().decided, asked(&away)), (false, (false, 1)));
            assert_eq!(asked(&there).1, 0, "not made yet, on a drive that is there");
            // Once it is settled, a folder that never held a day is not missed.
            assert!(first.save());
            assert_eq!(asked(&away).1, 0);
            let _ = DestroyWindow(window);
        }
    }

    /// The questions that delete stand in the person's language with the English of all of it under them.
    #[test]
    fn a_question_that_deletes_has_its_english() {
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        let own = crate::trial::Settings::new("settings-question");
        for windows in Lang::ALL {
            lang::kept::WINDOWS.set(Some(windows));
            lang::reload();
            unsafe {
                let window = opened();
                own.answer(IDNO);
                click(window, CLEAR);
                let _ = DestroyWindow(window);
            }
            let asked = own.asked().concat();
            let question = "Delete every day in the archive? This cannot be undone.";
            assert!(asked.starts_with(windows.tr(question)) && asked.ends_with(question), "{asked}");
        }
        lang::kept::WINDOWS.set(None);
    }

    /// Alt and a letter reaches one part only, in every language.
    #[test]
    fn each_key_mark_is_used_once() {
        for language in Lang::ALL {
            let mut keys = std::collections::HashMap::new();
            for (_, _, text, _) in ITEMS {
                let text = if text.len() == 2 { text } else { language.tr(text) };
                if let Some(i) = text.find('&') {
                    let key = text[i + 1..].chars().next().unwrap().to_lowercase().to_string();
                    if let Some(other) = keys.insert(key.clone(), text) {
                        panic!("{language:?}: {key} in {other} and {text}");
                    }
                }
            }
        }
    }

    /// No two parts overlap, each lies on one card below its heading or off the cards altogether, and all of them
    /// lie inside the window.
    #[test]
    fn the_parts_sit_on_their_cards_without_overlapping() {
        let overlap = |a: Area, b: Area| a.0 < b.0 + b.2 && b.0 < a.0 + a.2 && a.1 < b.1 + b.3 && b.1 < a.1 + a.3;
        let within = |a: Area, b: Area| a.0 >= b.0 && a.1 >= b.1 && a.0 + a.2 <= b.0 + b.2 && a.1 + a.3 <= b.1 + b.3;
        for (i, a) in ITEMS.iter().enumerate() {
            assert!(within(a.3, (0, 0, WIDE, HIGH)), "{} outside the window", a.0);
            for b in ITEMS[i + 1..].iter().filter(|b| !(b.0 == WARNING && matches!(a.0, SHARE_NOTE | WAKE))) {
                assert!(!overlap(a.3, b.3), "{} and {} overlap", a.0, b.0);
            }
            let cards: Vec<_> = CARDS.iter().filter(|c| overlap(a.3, c.2)).collect();
            match cards.as_slice() {
                [] => {}
                // These links sit in their card's title row, at the right.
                [(_, title, (x, y, w, _))] if matches!(a.0, CLEAR | LIMITS | PHONE | WATCH | LANGUAGE | LANGUAGE_WORDS) => {
                    assert!(*title == match a.0 { CLEAR => "Logs", LANGUAGE | LANGUAGE_WORDS => "Computers", _ => "Alerts" } && within(a.3, (x + 16, y + 4, w - 32, 36)), "{} is not in {title}'s title row", a.0);
                }
                [(_, title, (x, y, w, h))] => {
                    assert!(within(a.3, (x + 16, y + 44, w - 32, h - 50)), "{} is not inside {title}'s room", a.0);
                }
                _ => panic!("{} lies on two cards", a.0),
            }
        }
        for (i, a) in CARDS.iter().enumerate() {
            assert!(within(a.2, (0, 0, WIDE, HIGH)));
            for b in &CARDS[i + 1..] {
                assert!(!overlap(a.2, b.2), "{} and {} overlap", a.1, b.1);
            }
        }
    }

    /// The window without the band fits the work area of common screens at their usual scales, with a
    /// taskbar of 48 points, in every language (it has one size for all). The band still shows on a 1920x1080 screen
    /// at 150%.
    #[test]
    fn the_window_fits_common_screens() {
        for (wide, high, dpi) in [(1280, 720, 96u32), (1366, 768, 120), (1600, 900, 120), (1920, 1080, 144)] {
            let room = (wide, high - scaled(48, dpi));
            for language in Lang::ALL {
                let (w, h) = outer(dpi, 0, false);
                assert!(w <= room.0 && h <= room.1, "{language:?} {wide}x{high} at {dpi} dpi: {w}x{h} in {room:?}");
            }
        }
        assert!(outer(144, BAND, false).1 <= 1080 - scaled(48, 144), "{:?}", outer(144, BAND, false));
    }

    /// The list of other computers shows three rows at a time over sixteen, under this computer's own row; its thumb
    /// runs from the top of the track to
    /// the bottom, and the widest row number fits its place.
    /// Seen once: a window opened just wide enough for two columns showed one, because the scroll bar
    /// it had before its first layout took some of the width.
    #[test]
    fn a_scroll_bar_alone_never_turns_a_wide_window_to_one_column() {
        let look = Look::new_in(144, Lang::En);
        let (wide, high) = (look.px(WIDE), look.px(HIGH + crate::band::tall(false)));
        let bar = 26;
        assert!(two_columns(wide, high, bar, &look), "exactly wide and high enough");
        assert!(two_columns(wide + bar, high - 100, bar, &look), "short, with room for the scroll bar");
        assert!(!two_columns(wide, high - 100, bar, &look), "short, and the scroll bar would cover the right-hand column");
        assert!(!two_columns(wide - 1, high + 500, bar, &look));
    }

    #[test]
    fn the_list_scrolls_through_sixteen() {
        assert_eq!((OTHERS, SLOTS), (16, 3));
        assert_eq!(thumb(0).0, TRACK.1);
        let (from, long) = thumb(OTHERS - SLOTS);
        assert!(from + long <= TRACK.1 + TRACK.3 && from + long >= TRACK.1 + TRACK.3 - 1);
        let card = CARDS[2].2;
        assert!(TRACK.0 + TRACK.2 <= card.0 + card.2 && TRACK.1 + TRACK.3 <= area_of(OTHERS_NOTE).1);
        for dpi in [96u32, 144, 192] {
            let look = Look::new_in(dpi, Lang::En);
            let (wide, _) = unsafe { look.measure(false, "16", None) };
            assert!(wide <= scaled(area_of(PLACE).2, dpi), "{dpi}: {wide}");
        }
        assert!(on_list(card.0 + 10, card.1 + 10) && !on_list(card.0 - 10, card.1 + 10));
    }

    /// On a screen stood upright the window takes one column, which fits across and down, so its close
    /// button and Save and Cancel stay on the screen.
    #[test]
    fn an_upright_screen_gets_one_column_that_fits() {
        // 175% on an upright 1080 or 1200 by 1920 screen, a scale Windows offers there.
        for (wide, high, dpi) in [(1080, 1920, 120u32), (1824, 2736, 192), (768, 1366, 96), (1200, 1920, 144), (1080, 1920, 168), (1200, 1920, 168)] {
            let room = (wide, high - scaled(48, dpi));
            assert!(outer(dpi, 0, false).0 > room.0 || wide >= 1200, "{wide}x{high}: two columns would fit");
            let (w, h) = outer(dpi, 0, true);
            assert!(w <= room.0 && h <= room.1, "{wide}x{high} at {dpi} dpi: {w}x{h} in {room:?}");
        }
    }

    /// In one column, as in two, no two parts overlap and every part and card lies inside the window.
    #[test]
    fn the_one_column_layout_holds_together() {
        let overlap = |a: Area, b: Area| a.0 < b.0 + b.2 && b.0 < a.0 + a.2 && a.1 < b.1 + b.3 && b.1 < a.1 + a.3;
        let within = |a: Area| a.0 >= 0 && a.1 >= 0 && a.0 + a.2 <= ONE_WIDE && a.1 + a.3 <= ONE_HIGH;
        // The Alt note is hidden in one column (arrange).
        let parts: Vec<(usize, Area)> = ITEMS.iter().filter(|i| i.0 != ALT_NOTE).map(|i| (i.0, placed(i.0, true))).collect();
        for (i, a) in parts.iter().enumerate() {
            // Contact us is on the band, which is above all of these.
            let on_band = a.0 == CONTACT && a.1 .0 >= 0 && a.1 .0 + a.1 .2 <= ONE_WIDE && a.1 .1 >= -BAND && a.1 .1 + a.1 .3 <= 0;
            assert!(within(a.1) || on_band, "{} outside", a.0);
            for b in parts[i + 1..].iter().filter(|b| !(b.0 == WARNING && matches!(a.0, SHARE_NOTE | WAKE))) {
                assert!(!overlap(a.1, b.1), "{} and {} overlap", a.0, b.0);
            }
        }
        let cards: Vec<Area> = CARDS.iter().map(|c| moved(c.2, true)).collect();
        for (i, a) in cards.iter().enumerate() {
            assert!(within(*a));
            for b in &cards[i + 1..] {
                assert!(!overlap(*a, *b));
            }
        }
    }

    #[test]
    fn the_warning_reads_on_the_card() {
        for dark in [false, true] {
            let p = Palette::plain(dark);
            assert!(crate::look::contrast(warn_color(&p), p.paper) > 4.5);
        }
    }

    /// The meters find out after Save whether they can use the address. The window that stays open says so, and stops when they can.
    #[test]
    fn what_comes_of_the_sharing_is_told_while_the_window_is_open() {
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        let _own = crate::trial::Settings::new("sharing-told");
        unsafe {
            let window = opened();
            SetWindowTextW(item(window, SHARE), w!("100.64.0.5:8770")).unwrap();
            let said = || {
                SendMessageW(window, WM_TIMER, Some(WPARAM(LOOK_AGAIN)), None);
                text_of(window, WARNING)
            };
            assert_eq!(said(), "");
            assert!(crate::remote::save_text(name!("ShareProblem"), "100.64.0.5:8770|address not found"));
            assert!(said().contains("100.64.0.5:8770"), "{}", said());
            assert!(crate::remote::save_text(name!("ShareProblem"), ""));
            assert_eq!(said(), "");
            let _ = DestroyWindow(window);
        }
    }

    /// A listed computer that gives no readings is named in the place of the note, and the note comes back.
    #[test]
    fn a_listed_computer_without_readings_is_told() {
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        let _own = crate::trial::Settings::new("others");
        let mut list: [Wanted; OTHERS] = Default::default();
        list[1].address = "desk.lan:80".into();
        assert!(crate::remote::save(&list));
        unsafe {
            let window = opened();
            let said = || text_of(window, OTHERS_NOTE);
            let note = said();
            assert!(note.starts_with(&tr("Type the addresses at which up to sixteen other computers share their meters. If the place you chose has no space, the meters move to where there is some. Click them or the icon to see all in a panel.").chars().take(20).collect::<String>()), "{note}");
            assert!(crate::remote::save_text(crate::remote::REFUSALS, "desk.lan:80|404"));
            SendMessageW(window, WM_TIMER, Some(WPARAM(LOOK_AGAIN)), None);
            assert!(said().contains("desk.lan:80") && said().contains("404"), "{}", said());
            // It changes its language with the rest of the window, at once.
            for windows in Lang::ALL {
                lang::kept::WINDOWS.set(Some(windows));
                SendMessageW(window, SPEAK, None, None);
                let whole = windows.fill("{0} answers, but not with its readings ({1}). Type the address and port at which it shares its meters.", &[&"desk.lan:80", &"404"]);
                assert!(said().len() > 20 && whole.starts_with(&said()), "{windows:?}: {}", said());
            }
            lang::kept::WINDOWS.set(None);
            SendMessageW(window, SPEAK, None, None);
            assert!(crate::remote::save_text(crate::remote::REFUSALS, ""));
            SendMessageW(window, WM_TIMER, Some(WPARAM(LOOK_AGAIN)), None);
            assert_eq!(said(), note);
            assert!(shut(window));
        }
    }

    /// The warning shows only for the address in the box, written either way.
    #[test]
    fn the_share_warning_is_for_the_address_typed() {
        let problem = || Some(("100.64.0.9:8770".to_string(), WHY.to_string()));
        assert!(warning_for("100.64.0.9:8770", problem()).contains("100.64.0.9:8770"));
        assert!(!warning_for("http://100.64.0.9:8770/", problem()).is_empty());
        assert_eq!(warning_for("100.64.0.10:8770", problem()), "");
        assert_eq!(warning_for("", problem()), "");
        assert_eq!(warning_for("100.64.0.9:8770", None), "");
    }

    #[test]
    fn contact_leads_to_the_forum() {
        assert_eq!(FORUM, "https://github.com/GeodeForge/geodeforge/discussions?discussions_q=HUD");
    }

    /// The window at a scale and in one column or two, in a height that has to be scrolled, whatever this screen's size is.
    unsafe fn at_scale(dpi: u32, one: bool) -> HWND {
        let window = opened();
        drop(state(window).unwrap().look.replace(Look::new(dpi)));
        ONE_COLUMN.store(one, Ordering::Relaxed);
        BAND_SHOWN.store(crate::band::tall(one), Ordering::Relaxed);
        SHIFT_X.store(0, Ordering::Relaxed);
        SCROLL.store(0, Ordering::Relaxed);
        let content = scaled(if one { ONE_HIGH } else { HIGH } + band(), dpi);
        let info = SCROLLINFO { cbSize: size_of::<SCROLLINFO>() as u32, fMask: SIF_RANGE | SIF_PAGE, nMin: 0, nMax: content - 1, nPage: scaled(300, dpi) as u32, ..Default::default() };
        // Windows takes the keyboard from a test's window whenever another program comes forward.
        let _ = SetFocus(None);
        // The bar that shows now would have it laid out for this screen.
        LAYING.store(true, Ordering::SeqCst);
        SetScrollInfo(window, SB_VERT, &info, false);
        LAYING.store(false, Ordering::SeqCst);
        arrange(window);
        window
    }

    unsafe fn places(window: HWND) -> Vec<(i32, i32, i32, i32)> {
        ITEMS.iter().map(|i| {
            let mut r = RECT::default();
            let _ = GetWindowRect(item(window, i.0), &mut r);
            (r.left, r.top, r.right, r.bottom)
        }).collect()
    }

    /// The address to share at has its box in one column too, between the word before it and the card's edge. It was drawn
    /// where two columns have it, outside the window.
    #[test]
    fn the_share_box_is_on_its_card_in_one_column() {
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        for one in [false, true] {
            unsafe {
                let window = at_scale(96, one);
                let (card, _, wide, _) = moved(CARDS[3].2, one);
                let (word, _, word_wide, _) = frame(WORDS + 4);
                let (x, _, w, _) = frame(SHARE);
                assert!(word > card && word + word_wide <= x && w > 300 && x + w == card + wide - 16, "one column {one}: {x}, {w} on {card}, {wide}");
                assert!(shut(window));
            }
        }
    }

    /// A step moves each part once and gives none its font or height again, and it leaves each exactly where the layout
    /// would put it: a person saw the window redrawn part by part at every notch while the processor was busy.
    #[test]
    fn a_scroll_step_only_moves_the_parts() {
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        let own = crate::trial::Settings::new("scrolling");
        own.documents_at(base("scrolling"));
        for dpi in [96, 144, 216] {
            for one in [false, true] {
                unsafe {
                    let window = at_scale(dpi, one);
                    scrolled::counted(window);
                    let mut before = SCROLL.load(Ordering::Relaxed);
                    for to in [60, 120, 133, 90, i32::MAX, 200, 199, 7, i32::MIN, 31] {
                        scroll_window(window, to);
                        let [_, _, moves, fonts] = scrolled::sent();
                        let now = SCROLL.load(Ordering::Relaxed);
                        assert!(now != before && fonts == 0 && moves <= ITEMS.len(), "{dpi} {one} to {to}: {moves} moves, {fonts} fonts and heights");
                        before = now;
                        let stand = places(window);
                        arrange(window);
                        assert_eq!(stand, places(window), "{dpi} {one} to {to}");
                        scrolled::sent();
                    }
                    assert!(shut(window));
                }
            }
        }
    }

    /// A step draws only what comes into view, and what the window shows then is what drawing all of it anew gives.
    #[test]
    fn a_scroll_step_shows_what_drawing_it_all_would() {
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        let own = crate::trial::Settings::new("strips");
        own.documents_at(base("strips"));
        list_nas();
        for dpi in [96, 144, 216] {
            for one in [false, true] {
                unsafe {
                    let window = at_scale(dpi, one);
                    scrolled::counted(window);
                    let inside = inside_of(window);
                    let area = RECT { bottom: inside.bottom.min(scaled(300, dpi)), ..inside };
                    let look = state(window).unwrap().look.borrow();
                    let [mut shown, mut anew] = [scrolled::Memory::new(area), scrolled::Memory::new(area)];
                    // Twice: a switch slides at first, if the window before had another one by the same handle.
                    for _ in 0..2 {
                        moved_picture(window, shown.dc, &look, area, 0, None);
                        std::thread::sleep(std::time::Duration::from_millis(180));
                    }
                    scrolled::sent();
                    for to in [60, 97, 0].map(|v| scaled(v, dpi)) {
                        let was = shown.pixels();
                        let next = scrolled::Memory::new(area);
                        let down = SCROLL.swap(to, Ordering::Relaxed) - to;
                        move_parts(window, down).unwrap();
                        moved_picture(window, next.dc, &look, area, down, Some(shown.dc));
                        let few = scrolled::sent()[1];
                        moved_picture(window, anew.dc, &look, area, 0, None);
                        assert!(next.pixels() == anew.pixels() && next.pixels() != was, "{dpi} {one} to {to}");
                        let all = scrolled::sent()[1];
                        assert!(few < all, "{dpi} {one} to {to}: {few} parts drawn of {all}");
                        shown = next;
                        anew = scrolled::Memory::new(area);
                    }
                    drop(look);
                    assert!(shut(window));
                }
            }
        }
    }

    /// Notches that wait in the queue while the processor is busy are one step, and nothing that came between is passed.
    #[test]
    fn notches_that_wait_are_one_step() {
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        let own = crate::trial::Settings::new("notches");
        own.documents_at(base("notches"));
        unsafe {
            let window = at_scale(96, false);
            scrolled::counted(window);
            let wheel = |notches: i32| {
                let (wp, lp) = (WPARAM(((notches * 120) as u16 as usize) << 16), LPARAM(0));
                PostMessageW(Some(item(window, LOG)), WM_MOUSEWHEEL, wp, lp).unwrap();
            };
            let mut msg = MSG::default();
            let mut next = || {
                assert!(PeekMessageW(&mut msg, None, WM_KEYFIRST, WM_MOUSELAST, PM_REMOVE).as_bool());
                SendMessageW(window, msg.message, Some(msg.wParam), Some(msg.lParam));
                SCROLL.load(Ordering::Relaxed)
            };
            (0..3).for_each(|_| wheel(-1));
            assert_eq!(next(), 180);
            assert_eq!(scrolled::sent()[2], ITEMS.len(), "each part has moved once");
            wheel(1);
            wheel(1);
            PostMessageW(Some(window), WM_KEYDOWN, WPARAM(VK_DOWN.0 as usize), LPARAM(0)).unwrap();
            wheel(1);
            let mut left = MSG::default();
            assert_eq!(next(), 120, "a key waits, so only the notch in hand counts");
            assert!(PeekMessageW(&mut left, None, WM_KEYDOWN, WM_KEYDOWN, PM_REMOVE).as_bool());
            assert_eq!(next(), 0);
            assert!(!PeekMessageW(&mut left, None, WM_MOUSEWHEEL, WM_MOUSEWHEEL, PM_NOREMOVE).as_bool());
            assert!(shut(window));
        }
    }

    /// The same on a window that Windows draws, though nobody sees it: after each step it shows what it shows when Windows
    /// has all of its parts draw themselves anew. Where Windows draws no such window there is nothing to compare.
    #[test]
    fn a_step_shows_what_windows_draws() {
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        let own = crate::trial::Settings::new("cloaked");
        own.documents_at(base("cloaked"));
        list_nas();
        unsafe {
            let window = opened();
            let hidden = windows::core::BOOL::from(true);
            windows::Win32::Graphics::Dwm::DwmSetWindowAttribute(window, windows::Win32::Graphics::Dwm::DWMWA_CLOAK, &hidden as *const _ as *const _, 4).unwrap();
            SetWindowPos(window, None, 0, 0, outer(96, 0, false).0 + 40, 440, SWP_NOZORDER | SWP_NOACTIVATE).unwrap();
            let _ = ShowWindow(window, SW_SHOWNOACTIVATE);
            let _ = SetFocus(None);
            scrolled::pump_for(300);
            let area = inside_of(window);
            let seen = || {
                let dc = GetDCEx(Some(window), None, DCX_CACHE | DCX_CLIPSIBLINGS);
                let picture = scrolled::Memory::new(area);
                let whole = GetClipBox(dc, &mut RECT::default()) == SIMPLEREGION;
                let _ = BitBlt(picture.dc, 0, 0, area.right, area.bottom, Some(dc), 0, 0, SRCCOPY);
                ReleaseDC(Some(window), dc);
                whole.then(|| picture.pixels())
            };
            for (list, to) in [(false, 60), (false, 97), (true, 1), (false, 0), (true, 4)] {
                if list { scroll_to(window, to as isize) } else { scroll_window(window, to) }
                let Some(step) = seen() else { continue };
                let _ = RedrawWindow(Some(window), None, None, RDW_INVALIDATE | RDW_ERASE | RDW_ALLCHILDREN | RDW_UPDATENOW);
                scrolled::pump_for(30);
                let anew = seen().unwrap();
                let other: Vec<_> = (0..step.len() as i32).filter(|i| !scrolled::near(step[*i as usize], anew[*i as usize])).map(|i| (i % area.right, i / area.right)).collect();
                let parts: Vec<_> = ITEMS.iter().filter(|i| { let r = place_of(window, item(window, i.0)); other.iter().any(|(x, y)| *x >= r.left && *x < r.right && *y >= r.top && *y < r.bottom) }).map(|i| i.0).collect();
                assert!(other.is_empty(), "{list} {to}: {} points differ, from {:?} to {:?}, in the parts {parts:?}", other.len(), other[0], other[other.len() - 1]);
            }
            assert!(shut(window));
        }
    }

    /// Windows can ask an empty address box to draw only a part of itself, as when something that lay over it goes away. Its
    /// example then looks as it does when the whole box is drawn, not bolder each time, and the box is drawn once for it, not
    /// again and again. Where Windows draws no such window there is nothing to compare.
    #[test]
    fn a_box_drawn_in_part_keeps_its_example_as_it_was() {
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        let own = crate::trial::Settings::new("example");
        own.documents_at(base("example"));
        unsafe {
            let window = opened();
            let hidden = windows::core::BOOL::from(true);
            windows::Win32::Graphics::Dwm::DwmSetWindowAttribute(window, windows::Win32::Graphics::Dwm::DWMWA_CLOAK, &hidden as *const _ as *const _, 4).unwrap();
            let _ = ShowWindow(window, SW_SHOWNOACTIVATE);
            let _ = SetFocus(None);
            scrolled::pump_for(300);
            scrolled::counted(window);
            for part in (0..SLOTS).map(|slot| item(window, ADDRESS + slot)) {
                assert_eq!(GetWindowTextLengthW(part), 0);
                let area = inside_of(part);
                let seen = || {
                    let dc = GetDCEx(Some(part), None, DCX_CACHE | DCX_CLIPSIBLINGS);
                    let (picture, mut clip) = (scrolled::Memory::new(area), RECT::default());
                    let whole = GetClipBox(dc, &mut clip) == SIMPLEREGION && clip == area;
                    let _ = BitBlt(picture.dc, 0, 0, area.right, area.bottom, Some(dc), 0, 0, SRCCOPY);
                    ReleaseDC(Some(part), dc);
                    whole.then(|| picture.pixels())
                };
                let _ = RedrawWindow(Some(part), None, None, RDW_INVALIDATE | RDW_ERASE | RDW_UPDATENOW);
                let Some(all) = seen() else { continue };
                assert!(all.iter().any(|p| !scrolled::near(*p, all[0])), "the example is there");
                for erase in [false, true] {
                    scrolled::sent();
                    let strips = [(0, 12), (30, 60), (20, 90), (area.right - 5, area.right)];
                    for (left, right) in strips {
                        let _ = InvalidateRect(Some(part), Some(&RECT { left, right, ..area }), erase);
                        let _ = UpdateWindow(part);
                        assert!(!GetUpdateRect(part, None, false).as_bool(), "nothing is left to draw");
                    }
                    if let Some(now) = seen() {
                        let other = all.iter().zip(&now).filter(|(a, b)| !scrolled::near(**a, **b)).count();
                        assert_eq!(other, 0, "of {} points differ, erased first: {erase}", all.len());
                    }
                    scrolled::pump_for(100);
                    assert_eq!(scrolled::sent()[0], strips.len(), "one drawing for each part");
                }
            }
            assert!(shut(window));
        }
    }

    /// How calmly the window scrolls, on the real screen and under load: fifty steps of the window and twelve of the list,
    /// while a thread copies the window's inside from the screen as fast as it can. Counts the copies that show neither the
    /// picture before a step nor the one after it, and what the parts are sent. Nothing takes the keyboard.
    #[test]
    #[ignore = "shows a window for some seconds; set SETTINGS_SCROLLED"]
    fn a_scrolling_window_is_never_seen_half_drawn() {
        if std::env::var_os("SETTINGS_SCROLLED").is_some() {
            let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
            unsafe { scrolled::trial() }
        }
    }

    mod scrolled {
        use super::super::*;
        use std::sync::atomic::{AtomicBool, AtomicUsize};
        use std::sync::{Arc, Mutex};
        use std::time::{Duration, Instant};

        /// What the parts were sent since these were last taken: to paint, to print, to move, a font or a height.
        pub static SENT: [AtomicUsize; 4] = [const { AtomicUsize::new(0) }; 4];

        pub fn sent() -> [usize; 4] {
            [0, 1, 2, 3].map(|i| SENT[i].swap(0, Ordering::SeqCst))
        }

        unsafe extern "system" fn count(part: HWND, msg: u32, wp: WPARAM, lp: LPARAM, _: usize, _: usize) -> LRESULT {
            let at = match msg {
                WM_PAINT => Some(0),
                WM_PRINTCLIENT => Some(1),
                WM_WINDOWPOSCHANGED => Some(2),
                WM_SETFONT | CB_SETITEMHEIGHT => Some(3),
                _ => None,
            };
            if let Some(at) = at {
                SENT[at].fetch_add(1, Ordering::SeqCst);
            }
            DefSubclassProc(part, msg, wp, lp)
        }

        pub unsafe fn counted(window: HWND) {
            for (id, ..) in ITEMS {
                assert!(SetWindowSubclass(item(window, id), Some(count), 9, 0).as_bool());
            }
            sent();
        }

        /// Whether the window is drawn by Windows without being seen: its pictures are then taken from the window itself.
        fn cloaked() -> bool {
            std::env::var("SETTINGS_SCROLLED").is_ok_and(|v| v == "cloaked")
        }

        /// A picture in memory.
        pub struct Memory {
            pub dc: HDC,
            bitmap: HBITMAP,
            bits: *const u32,
            size: usize,
        }

        impl Memory {
            pub unsafe fn new(area: RECT) -> Memory {
                let (dc, mut bits) = (CreateCompatibleDC(None), std::ptr::null_mut());
                let info = BITMAPINFO {
                    bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: area.right, biHeight: -area.bottom, biPlanes: 1, biBitCount: 32, biCompression: BI_RGB.0, ..Default::default() },
                    ..Default::default()
                };
                let bitmap = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0).unwrap();
                SelectObject(dc, bitmap.into());
                Memory { dc, bitmap, bits: bits as *const u32, size: (area.right * area.bottom) as usize }
            }

            /// Its colours, without the byte that GDI leaves as it likes.
            pub unsafe fn pixels(&self) -> Vec<u32> {
                let _ = GdiFlush();
                std::slice::from_raw_parts(self.bits, self.size).iter().map(|p| p & 0xff_ffff).collect()
            }
        }

        impl Drop for Memory {
            fn drop(&mut self) {
                unsafe {
                    let _ = DeleteDC(self.dc);
                    let _ = DeleteObject(self.bitmap.into());
                }
            }
        }

        /// Whether two colours are one: smoothed letters can come out a shade apart in memory and on the screen.
        pub fn near(a: u32, b: u32) -> bool {
            a == b || (0..3).all(|c| (a >> (8 * c) & 255).abs_diff(b >> (8 * c) & 255) <= 2)
        }

        /// Copies a part of the screen into memory of its own.
        struct Copier {
            screen: HDC,
            dc: HDC,
            bitmap: HBITMAP,
            bits: *const u32,
            area: Area,
        }

        impl Copier {
            unsafe fn new(window: isize, area: Area) -> Copier {
                let (screen, area) = if cloaked() { (GetDCEx(Some(HWND(window as *mut _)), None, DCX_CACHE | DCX_CLIPSIBLINGS), (0, 0, area.2, area.3)) } else { (GetDC(None), area) };
                let mut bits = std::ptr::null_mut();
                let dc = CreateCompatibleDC(Some(screen));
                let info = BITMAPINFO {
                    bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: area.2, biHeight: -area.3, biPlanes: 1, biBitCount: 32, biCompression: BI_RGB.0, ..Default::default() },
                    ..Default::default()
                };
                let bitmap = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0).unwrap();
                SelectObject(dc, bitmap.into());
                Copier { screen, dc, bitmap, bits: bits as *const u32, area }
            }

            unsafe fn copy(&self) -> Vec<u32> {
                let (x, y, w, h) = self.area;
                BitBlt(self.dc, 0, 0, w, h, Some(self.screen), x, y, SRCCOPY).unwrap();
                let _ = GdiFlush();
                std::slice::from_raw_parts(self.bits, (w * h) as usize).to_vec()
            }
        }

        impl Drop for Copier {
            fn drop(&mut self) {
                unsafe {
                    let _ = DeleteDC(self.dc);
                    let _ = DeleteObject(self.bitmap.into());
                    ReleaseDC(None, self.screen);
                }
            }
        }

        unsafe fn pump() {
            let mut msg = MSG::default();
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }

        pub unsafe fn pump_for(ms: u64) {
            let from = Instant::now();
            while from.elapsed() < Duration::from_millis(ms) {
                pump();
                std::thread::sleep(Duration::from_millis(2));
            }
        }

        pub unsafe fn trial() {
            use windows::Win32::UI::HiDpi::*;
            SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            let own = crate::trial::Settings::new("scrolled");
            own.documents_at(std::env::temp_dir().join(format!("hud-scrolled-{}", std::process::id())));
            let mut list: [crate::remote::Wanted; OTHERS] = Default::default();
            for (k, computer) in list.iter_mut().enumerate() {
                computer.address = format!("192.0.2.{k}:8770");
            }
            assert!(crate::remote::save(&list));
            let mut screen = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
            let _ = GetMonitorInfoW(MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY), &mut screen);
            let room = screen.rcWork;
            let instance = register(CLASS, Some(on_message), IDC_ARROW).unwrap();
            let window = CreateWindowExW(WS_EX_CONTROLPARENT | WS_EX_NOACTIVATE | WS_EX_TOPMOST, CLASS, w!("x"), STYLE, room.left, room.top, 0, 0, None, None, Some(instance), None).unwrap();
            let dpi = GetDpiForWindow(window);
            let w = outer(dpi, 0, false).0 + GetSystemMetricsForDpi(SM_CXVSCROLL, dpi) + 8;
            let h = scaled(440, dpi);
            let shown = Instant::now();
            SetWindowPos(window, Some(HWND_TOPMOST), room.right - w, room.bottom - h, w, h, SWP_NOACTIVATE).unwrap();
            let hidden = windows::core::BOOL::from(cloaked());
            windows::Win32::Graphics::Dwm::DwmSetWindowAttribute(window, windows::Win32::Graphics::Dwm::DWMWA_CLOAK, &hidden as *const _ as *const _, 4).unwrap();
            let _ = ShowWindow(window, SW_SHOWNOACTIVATE);
            say(window, SHARE, "192.0.2.99:8770");
            pump_for(400);
            counted(window);
            let (mut r, mut at) = (RECT::default(), POINT::default());
            let _ = GetClientRect(window, &mut r);
            let _ = ClientToScreen(window, &mut at);
            let area = (at.x, at.y, r.right & !1, r.bottom);
            let step = state(window).unwrap().look.borrow().px(60);
            let mut info = SCROLLINFO { cbSize: size_of::<SCROLLINFO>() as u32, fMask: SIF_ALL, ..Default::default() };
            let _ = GetScrollInfo(window, SB_VERT, &mut info);
            let most = info.nMax + 1 - info.nPage as i32;
            let places: Vec<i32> = (0..).map(|k| k * step).take_while(|p| *p < most).chain([most]).collect();
            // Down to the end and up again, by turns.
            let turn = |k: usize, n: usize| { let k = k % (2 * (n - 1)); if k < n { k } else { 2 * (n - 1) - k } };
            let go = |list: bool, k: usize| if list { scroll_to(window, turn(k, 5) as isize) } else { scroll_window(window, places[turn(k, places.len())]) };
            let stop = Arc::new(AtomicBool::new(false));
            // Never longer on the screen than ten seconds, whatever happens.
            let over = stop.clone();
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(9800).saturating_sub(shown.elapsed()));
                if !cloaked() && !over.load(Ordering::Relaxed) {
                    println!("stopped after {:.1} s", shown.elapsed().as_secs_f64());
                    std::process::exit(3);
                }
            });
            let busy: Vec<_> = (0..6).map(|_| { let stop = stop.clone(); std::thread::spawn(move || while !stop.load(Ordering::Relaxed) { std::hint::spin_loop() }) }).collect();
            let mut said = Vec::new();
            for (list, what, steps, all, until) in [(false, "window", 50, places.len(), 6500), (true, "list", 12, 5, 9000)] {
                // The pictures when all is drawn, drawn anew as Windows does it.
                let own = Copier::new(window.0 as isize, area);
                let mut still = Vec::new();
                for k in 0..all {
                    go(list, k);
                    let _ = RedrawWindow(Some(window), None, None, RDW_INVALIDATE | RDW_ERASE | RDW_ALLCHILDREN);
                    pump_for(40);
                    let _ = windows::Win32::Graphics::Dwm::DwmFlush();
                    still.push(own.copy());
                }
                let still = Arc::new(still);
                go(list, 0);
                pump_for(100);
                sent();
                let seen = Arc::new(Mutex::new(Vec::new()));
                let end = Arc::new(AtomicBool::new(false));
                let own_window = window.0 as isize;
                let copying = {
                    let (seen, end, still) = (seen.clone(), end.clone(), still.clone());
                    std::thread::spawn(move || {
                        SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
                        let copier = Copier::new(own_window, area);
                        while !end.load(Ordering::Relaxed) {
                            let from = Instant::now();
                            let picture = copier.copy();
                            let like: Vec<bool> = still.iter().map(|s| s.iter().zip(&picture).all(|(a, b)| near(*a, *b))).collect();
                            seen.lock().unwrap().push((from, like));
                            // Windows lets one at a time at the screen, and the window has to come to it too.
                            std::thread::sleep(Duration::from_millis(1));
                        }
                    })
                };
                let (mut began, mut took) = (Vec::new(), Vec::new());
                for k in 1..=steps {
                    if !cloaked() && shown.elapsed().as_millis() > until {
                        break;
                    }
                    began.push(Instant::now());
                    go(list, k);
                    pump();
                    took.push(began[k - 1].elapsed());
                    pump_for(60);
                }
                let steps = began.len();
                if steps == 0 {
                    said.push(format!("{what}: no time was left"));
                }
                let messages = sent();
                end.store(true, Ordering::Relaxed);
                copying.join().unwrap();
                let seen = seen.lock().unwrap();
                let (mut torn, mut copies, mut steps_torn) = (0, 0, std::collections::HashSet::new());
                for (at, like) in seen.iter() {
                    let k = began.partition_point(|b| b <= at);
                    if k == 0 {
                        continue;
                    }
                    copies += 1;
                    if !like[turn(k - 1, all)] && !like[turn(k, all)] {
                        torn += 1;
                        steps_torn.insert(k);
                    }
                }
                if steps == 0 {
                    continue;
                }
                took.sort();
                said.push(format!(
                    "{what}: {steps} steps, {copies} copies, {torn} half drawn, in {} steps; a step took {:.1} ms in the middle, {:.1} at most; for each step {:.1} paints, {:.1} prints, {:.1} moves, {:.1} fonts and heights; {} pictures drawn again",
                    steps_torn.len(), took[steps / 2].as_secs_f64() * 1e3, took[steps - 1].as_secs_f64() * 1e3,
                    messages[0] as f64 / steps as f64, messages[1] as f64 / steps as f64, messages[2] as f64 / steps as f64, messages[3] as f64 / steps as f64, AROUND.replace(0),
                ));
                go(list, 0);
            }
            let _ = DestroyWindow(window);
            stop.store(true, Ordering::Relaxed);
            let shown = shown.elapsed();
            pump();
            busy.into_iter().for_each(|b| b.join().unwrap());
            println!("shown for {:.1} s at {dpi} dpi, {}x{}\n{}", shown.as_secs_f64(), area.2, area.3, said.join("\n"));
        }
    }

    /// The real window, drawn by Windows, for comparing with the approved mockup. Set SETTINGS_PICTURE to a path for a
    /// .ppm picture;
    /// TASKBAR_SYSTEM_HUD_LANGUAGE picks the language and Windows' own setting light or dark.
    #[test]
    #[ignore = "writes a picture of the settings window; set SETTINGS_PICTURE"]
    fn settings_picture() {
        picture::take(&std::env::var("SETTINGS_PICTURE").unwrap());
    }

    pub mod picture {
        use super::super::*;
        use windows::Win32::System::Com::*;

        #[link(name = "user32")]
        extern "system" {
            fn PrintWindow(window: HWND, dc: HDC, flags: u32) -> i32;
        }

        pub fn take(path: &str) {
            unsafe {
                let _ = windows::Win32::UI::HiDpi::SetProcessDpiAwarenessContext(windows::Win32::UI::HiDpi::DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
                let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
                let instance = register(CLASS, Some(on_message), IDC_ARROW).unwrap();
                // SETTINGS_ENGLISH takes it with settings of its own: 1 with English chosen, 0 with Windows' language.
                let _own = std::env::var("SETTINGS_ENGLISH").ok().map(|v| {
                    let own = crate::trial::Settings::new("picture");
                    let _ = crate::save_number(lang::ENGLISH, (v == "1") as u32);
                    lang::reload();
                    // SETTINGS_REFUSED has a computer in the list answer without readings: "address|number".
                    if let Ok(refused) = std::env::var("SETTINGS_REFUSED") {
                        let mut list: [Wanted; OTHERS] = Default::default();
                        list[0].address = refused.split('|').next().unwrap().into();
                        assert!(crate::remote::save(&list) && crate::remote::save_text(crate::remote::REFUSALS, &refused));
                    }
                    own
                });
                // SETTINGS_LIMITS takes the window of the drive limits instead, with that many computers.
                let limits = std::env::var("SETTINGS_LIMITS").ok().and_then(|n| n.parse::<usize>().ok());
                let rows: Vec<_> = (0..limits.unwrap_or(0))
                    .map(|k| (if k == 0 { String::new() } else { format!("192.0.2.{k}:8770") }, crate::drives::Limits { both: k % 3 == 1, ..Default::default() }))
                    .collect();
                // SETTINGS_UNPLUGGED takes the choice of the computers that are told unplugged, with that many computers.
                let unplugged = std::env::var("SETTINGS_UNPLUGGED").ok().and_then(|n| n.parse::<usize>().ok());
                let told: Vec<_> = (0..unplugged.unwrap_or(0)).map(|k| (if k == 0 { String::new() } else { format!("192.0.2.{k}:8770") }, k > 0 && k % 3 != 2)).collect();
                // SETTINGS_LOGS takes the log window, with this computer's own log.
                let window = if unplugged.is_some() { crate::unplugged_box::open(HWND::default(), &told).unwrap() } else if std::env::var("SETTINGS_LOGS").is_ok() { crate::viewer::open().unwrap() } else if limits.is_some() { crate::limits::open(HWND::default(), &rows).unwrap() } else if std::env::var("SETTINGS_PHONE").is_ok() { crate::phone_box::open(HWND::default(), ("http://100.64.0.5:8090/hud-x7k2m9".into(), String::new(), false)).unwrap() } else if std::env::var("SETTINGS_KINDS").is_ok() { crate::warn_box::open(HWND::default(), if std::env::var("SETTINGS_KINDS").is_ok_and(|v| v == "hidden") { crate::heat::Unit::Off } else { crate::heat::Unit::Celsius }, crate::place::Modules::ALL).unwrap() } else if let Ok(found) = std::env::var("SETTINGS_WATCH") { crate::watched_box::picture(&found) } else { CreateWindowExW(WS_EX_CONTROLPARENT | WS_EX_DLGMODALFRAME, CLASS, &HSTRING::from(tr(TITLE)), STYLE, 0, 0, 0, 0, None, None, Some(instance), None).unwrap() };
                of(window, path);
            }
        }

        /// The picture of a window that is not shown yet.
        pub fn of(window: HWND, path: &str) {
            unsafe {
                // Not brought forward, so that it takes no key meant for another window.
                let _ = ShowWindow(window, SW_SHOWNOACTIVATE);
                // SETTINGS_SIZE gives the window a size of its own, "width,height" in pixels, as a person drags it.
                if let Some((w, h)) = std::env::var("SETTINGS_SIZE").ok().and_then(|v| v.split_once(',').and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?)))) {
                    let _ = SetWindowPos(window, None, 0, 0, w, h, SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE);
                }
                let started = std::time::Instant::now();
                let mut msg = MSG::default();
                while started.elapsed().as_millis() < 1500 {
                    while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                        let _ = TranslateMessage(&msg);
                        DispatchMessageW(&msg);
                    }
                    std::thread::sleep(std::time::Duration::from_millis(15));
                }
                let mut r = RECT::default();
                let _ = GetWindowRect(window, &mut r);
                let (w, h) = (r.right - r.left, r.bottom - r.top);
                // The window's rectangle holds an invisible border for resizing; the picture keeps what is seen.
                let mut seen = RECT::default();
                let _ = windows::Win32::Graphics::Dwm::DwmGetWindowAttribute(
                    window,
                    windows::Win32::Graphics::Dwm::DWMWA_EXTENDED_FRAME_BOUNDS,
                    &mut seen as *mut RECT as *mut _,
                    size_of::<RECT>() as u32,
                );
                let (left, top) = (seen.left - r.left, seen.top - r.top);
                let (sw, sh) = (seen.right - seen.left, seen.bottom - seen.top);
                let screen = GetDC(None);
                let dc = CreateCompatibleDC(Some(screen));
                let bitmap = CreateCompatibleBitmap(screen, w, h);
                let old = SelectObject(dc, bitmap.into());
                // 2: what the window shows on screen, drawn by the compositor.
                let _ = PrintWindow(window, dc, 2);
                let mut info = BITMAPINFO {
                    bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, biCompression: BI_RGB.0, ..Default::default() },
                    ..Default::default()
                };
                let mut pixels = vec![0u8; (w * h * 4) as usize];
                GetDIBits(dc, bitmap, 0, h as u32, Some(pixels.as_mut_ptr() as *mut _), &mut info, DIB_RGB_COLORS);
                SelectObject(dc, old);
                let _ = DeleteObject(bitmap.into());
                let _ = DeleteDC(dc);
                ReleaseDC(None, screen);
                let _ = DestroyWindow(window);
                let mut file = format!("P6 {sw} {sh} 255\n").into_bytes();
                for y in top..top + sh {
                    for x in left..left + sw {
                        let p = &pixels[((y * w + x) * 4) as usize..];
                        file.extend([p[2], p[1], p[0]]);
                    }
                }
                std::fs::write(path, file).unwrap();
            }
        }
    }
}
