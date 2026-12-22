//! The settings window. It runs on its own, apart from the meters, and tells them when something was saved.
//!
//! Its parts stay real Windows controls, so the keyboard and screen readers work with them as usual; only the paint
//! is ours. Under the GeodeForge band the choices sit on cards in two columns: a tick box is drawn as a switch, round
//! choices join into one bar, and each drop-down's closed box is painted to match the address boxes.

use crate::smooth::rounded;
use crate::choices::{daily_data, in_hours, in_minutes, Choices, Term, MOST};
use crate::lang::{self, fill, tr};
use crate::log;
use crate::look::{bring_forward, control, gdi, mix, register, Look, Palette, Rgb};
use crate::place::Spot;
use crate::remote::{Show, Wanted};
use std::cell::{Cell, RefCell};
use std::sync::atomic::{AtomicI32, Ordering};
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::SystemServices::{SS_CENTER, SS_CENTERIMAGE, SS_EDITCONTROL, SS_LEFT, SS_NOPREFIX};
use windows::Win32::UI::Controls::*;
use windows::Win32::UI::HiDpi::{AdjustWindowRectExForDpi, GetDpiForSystem, GetDpiForWindow, GetSystemMetricsForDpi};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetFocus, SetFocus, VK_DOWN, VK_UP};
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
/// On a screen narrower than the window, such as one stood upright, the right-hand column goes under the left one
/// (review033 F3): this far left and this far down, in a window this wide and this tall.
const UNDER: (i32, i32) = (460, 496);
/// The row of Save and Cancel, which in one column sits closer under the last card (review034 F12).
const FOOT: i32 = 484;
const FOOT_UP: i32 = 12;
const ONE_WIDE: i32 = 480;
const ONE_HIGH: i32 = 1010;
/// What is left of the wheel's turns over the list, for a touchpad's small ones (review034 F7).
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
/// What each listed computer's nine columns add to a day, with room to spare.
const OTHER_KB: f64 = 35.0;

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
/// What happens to a day after its time: deleted, or archived for good or for some years.
const AFTER: usize = 35;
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
const WORDS: usize = 50;
const ALT_NOTE: usize = 60;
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
const ITEMS: [Item; 45] = [
    (TOP, Kind::Switch, texts!("&Show the top speed on Net"), (36, 56, 408, 28)),
    (WORDS, Kind::Words, texts!("&Check it every"), (36, 88, 120, 28)),
    (EVERY, Kind::Number, "", (160, 88, 48, 28)),
    (HOURS, Kind::First, texts!("&hours"), (222, 88, 80, 28)),
    (MINUTES, Kind::Other, texts!("&minutes"), (302, 88, 92, 28)),
    (DATA, Kind::Note, "", (36, 120, 408, 20)),
    // In the Logs card's title row, at the right, while the archive holds something.
    (CLEAR, Kind::Link, texts!("Clear the archive"), (300, 168, 144, 28)),
    (LOG, Kind::Switch, texts!("&Keep a log of the readings"), (36, 200, 250, 28)),
    (FOLDER, Kind::Button, texts!("Open the log &folder"), (294, 200, 150, 28)),
    (WORDS + 1, Kind::Words, texts!("K&eep each day for"), (36, 232, 120, 28)),
    (KEEP, Kind::Number, "", (160, 232, 48, 28)),
    (TERM, Kind::First, texts!("&days"), (222, 232, 70, 28)),
    (TERM + 1, Kind::Other, texts!("m&onths"), (292, 232, 80, 28)),
    (TERM + 2, Kind::Other, texts!("&years"), (372, 232, 72, 28)),
    (WORDS + 2, Kind::Words, texts!("After that"), (36, 264, 120, 28)),
    (AFTER, Kind::Choice, "", (160, 264, 284, 28)),
    (NAMES, Kind::Switch, texts!("&Record the name of the network, such as your Wi-Fi"), (36, 296, 408, 28)),
    (ROOM, Kind::Note, "", (36, 328, 408, 38)),
    (LIMITS, Kind::Link, crate::limits::TITLE, (270, 394, 174, 28)),
    (ALERTS, Kind::Switch, texts!("&Windows notices when something needs a look"), (36, 426, 408, 28)),
    (ALERTS_NOTE, Kind::Note, texts!("A computer stops, a drive fills, a part runs hot."), (36, 456, 408, 20)),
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
    (OTHERS_NOTE, Kind::Note, texts!("Up to sixteen, each the address it shares its meters at. Without room at the chosen place, the meters move to where there is some. Click them or the icon to see all in a panel."), (496, 220, 408, 58)),
    (WORDS + 4, Kind::Words, texts!("A&t"), (496, 342, 80, 28)),
    (SHARE, Kind::Text, "", (580, 342, 324, 28)),
    (SHARE_NOTE, Kind::Note, texts!("This computer's own address and a port, so that another computer can show these meters. Windows may ask you to allow it. Leave it empty to share nothing."), (496, 372, 408, 58)),
    (WAKE, Kind::Switch, texts!("&Let them wake this computer from sleep"), (496, 430, 408, 28)),
    // Shown in the note's place, when the meters could not share at the address in the box.
    (WARNING, Kind::Warning, "", (520, 374, 384, 78)),
    // In a translation, the line that a machine made it, in the middle under the Share card.
    (MACHINE, Kind::Note, "", (480, 465, 440, 19)),
    // At the left of the bottom row, how to see the keyboard shortcuts. The width given is the most it may take;
    // without the band, Contact us follows its words (ALT_AT).
    (ALT_NOTE, Kind::Note, texts!("Press Alt to see the keyboard shortcuts."), (20, 491, 482, 19)),
    (SAVE, Kind::Main, texts!("Save"), (734, FOOT, 88, 32)),
    (CANCEL, Kind::Button, texts!("Cancel"), (832, FOOT, 88, 32)),
    // At the right end of the band (placed); here only on a screen too short for the band.
    (CONTACT, Kind::Link, texts!("Contact us"), (518, FOOT, 200, 32)),
];

/// The cards behind the parts: a Segoe Fluent Icons glyph, the title and the place at 100%.
const CARDS: [(&str, &str, Area); 5] = [
    ("\u{ec4a}", texts!("Top speed"), (20, 12, 440, 136)),
    ("\u{e81c}", texts!("Logs"), (20, 156, 440, 218)),
    ("\u{e977}", texts!("Computers"), (480, 12, 440, 278)),
    ("\u{e72d}", texts!("Share these meters"), (480, 298, 440, 166)),
    ("\u{ea8f}", texts!("Alerts"), (20, 382, 440, 100)),
];
/// The scroll bar beside the rows, at 100%: its left edge, width, top and height.
const TRACK: Area = (908, 120, 6, SLOTS as i32 * ROW - 4);
/// Where a card's title starts, and how much it leaves at the right.
const TITLE_AT: i32 = 44;
const WARN_GLYPH: &str = "\u{e7ba}";
const CHEVRON: &str = "\u{e70d}";
const OPEN_NEW: &str = "\u{e8a7}";

struct State {
    look: RefCell<Look>,
    before: RefCell<Choices>,
    /// What the window held when it opened or was last saved (see snapshot): Save is greyed while it holds the same.
    saved: RefCell<String>,
    used: Cell<u64>,
    /// All sixteen rows of the list of other computers: the address typed and the place in Show::ALL chosen.
    rows: RefCell<Vec<(String, usize)>>,
    /// The first row in view.
    top: std::cell::Cell<usize>,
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

unsafe fn number(window: HWND, id: usize) -> Option<u32> {
    text_of(window, id).parse().ok().filter(|n| (1..=MOST).contains(n))
}

/// The words of a drop-down's lines: where the meters go for the place choice, how a computer is shown for the rest.
fn options(id: usize) -> Vec<&'static str> {
    match id {
        SPOT_CHOICE => Spot::ALL.iter().map(|(_, w)| *w).collect(),
        AFTER => AFTER_WORDS.iter().map(|(_, w)| *w).collect(),
        _ => Show::ALL.iter().map(|(_, w)| *w).collect(),
    }
}

/// The lines of the choice of what happens to a day after its time, with the years an archived day is kept (0 for
/// good, None to delete it). The years are choices::ARCHIVE_YEARS_OFFERED.
const AFTER_WORDS: [(Option<u32>, &str); 5] = [
    (None, texts!("delete it")),
    (Some(0), texts!("move it to the archive")),
    (Some(1), texts!("archive it for 1 year")),
    (Some(2), texts!("archive it for 2 years")),
    (Some(5), texts!("archive it for 5 years")),
];

/// What the choice of what happens after says: whether to archive, and for how many years.
unsafe fn after(window: HWND) -> (bool, u32) {
    let at = (SendMessageW(item(window, AFTER), CB_GETCURSEL, None, None).0.max(0) as usize).min(AFTER_WORDS.len() - 1);
    AFTER_WORDS[at].0.map_or((false, 0), |years| (true, years))
}

/// Shows the link that clears the archive while the archive holds something.
unsafe fn show_clear(window: HWND) {
    let full = log::archive_size() > 0;
    // The test's picture can show it with the archive empty.
    #[cfg(test)]
    let full = full || std::env::var_os("SETTINGS_SHOW_CLEAR").is_some();
    let _ = ShowWindow(item(window, CLEAR), if full { SW_SHOW } else { SW_HIDE });
}

/// Deletes everything in the archive, once the person has said yes.
unsafe fn clear(window: HWND) {
    let Some(state) = state(window) else { return };
    let question = tr("Delete every day in the archive? This cannot be undone.");
    if ask(window, question, MB_YESNO | MB_ICONWARNING | MB_DEFBUTTON2) != IDYES {
        return;
    }
    if !log::clear_archive() {
        ask(window, tr("Some days in the archive could not be deleted. Please try again."), MB_ICONWARNING);
    }
    state.used.set(log::size());
    explain(window);
    show_clear(window);
    let _ = SetFocus(Some(item(window, LOG)));
}

/// The place in `Show::ALL` that a drop-down shows.
unsafe fn chosen(window: HWND, s: usize) -> usize {
    (SendMessageW(item(window, CHOICE + s), CB_GETCURSEL, None, None).0.max(0) as usize).min(Show::ALL.len() - 1)
}

/// What the window says now, or the box that holds no usable number.
unsafe fn read(window: HWND) -> Result<Choices, usize> {
    Ok(Choices {
        top_speed: ticked(window, TOP),
        every: in_minutes(number(window, EVERY).ok_or(EVERY)?, ticked(window, HOURS)),
        log: ticked(window, LOG),
        keep: number(window, KEEP).ok_or(KEEP)?,
        term: Term::ALL.into_iter().find(|t| ticked(window, TERM + *t as usize)).unwrap_or(Term::Months),
        archive: after(window).0,
        archive_years: after(window).1,
        names: ticked(window, NAMES),
        decided: true,
    })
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
        let made = control(window, class, tr(text), style, id, &look).ok()?;
        match kind {
            Kind::Number => {
                SendMessageW(made, EM_LIMITTEXT, Some(WPARAM(3)), None);
            }
            Kind::Text => {
                SendMessageW(made, EM_LIMITTEXT, Some(WPARAM(100)), None);
                // An example in the empty box, drawn here in the notes' colour: Windows' own cue text is too faint on a
                // dark page (review033 F5).
                let _ = SetWindowSubclass(made, Some(paint_cue), 2, 0);
            }
            Kind::Choice => {
                for words in options(id) {
                    let words = HSTRING::from(tr(words));
                    SendMessageW(made, CB_ADDSTRING, None, Some(LPARAM(words.as_ptr() as isize)));
                }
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
    let kept = if before.archive { Some(before.archive_years) } else { None };
    let at = AFTER_WORDS.iter().position(|(years, _)| *years == kept).unwrap_or(1);
    SendMessageW(item(window, AFTER), CB_SETCURSEL, Some(WPARAM(at)), None);
    show_clear(window);
    tick(window, NAMES, before.names);
    let mut rows = vec![(String::new(), 0); OTHERS];
    for (row, wanted) in rows.iter_mut().zip(crate::remote::saved().iter()) {
        *row = (wanted.address.clone(), Show::ALL.iter().position(|(s, _)| *s == wanted.show).unwrap_or(0));
    }
    say(window, SHARE, &crate::share::saved());
    let own = Show::ALL.iter().position(|(s, _)| *s == crate::remote::own_show()).unwrap_or(0);
    SendMessageW(item(window, OWN_CHOICE), CB_SETCURSEL, Some(WPARAM(own)), None);
    let spot = Spot::ALL.iter().position(|(s, _)| *s == crate::remote::spot_shown()).unwrap_or(0);
    SendMessageW(item(window, SPOT_CHOICE), CB_SETCURSEL, Some(WPARAM(spot)), None);
    tick(window, ALERTS, crate::alert::on());
    tick(window, WAKE, crate::more::wake_shared());
    say(window, MACHINE, lang::current().machine_note());
    look.title_bar(window);
    let state = State {
        look: RefCell::new(look),
        before: RefCell::new(before),
        saved: RefCell::new(String::new()),
        used: Cell::new(log::size()),
        rows: RefCell::new(rows),
        top: Default::default(),
    };
    SetWindowLongPtrW(window, GWLP_USERDATA, Box::into_raw(Box::new(state)) as isize);
    show_rows(window);
    if let Some(made) = self::state(window) {
        *made.saved.borrow_mut() = snapshot(window);
    }
    can_save(window);
    place(window);
    layout(window);
    explain(window);
    warn(window);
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
        rows[top + s] = (text_of(window, ADDRESS + s), chosen(window, s));
    }
}

/// Puts the rows from the first in view into the slots, with their numbers.
unsafe fn show_rows(window: HWND) {
    let Some(state) = state(window) else { return };
    let top = state.top.get();
    let rows = state.rows.borrow().clone();
    for s in 0..SLOTS {
        let (address, at) = &rows[top + s];
        say(window, PLACE + s, &(top + s + 1).to_string());
        say(window, ADDRESS + s, address);
        SendMessageW(item(window, CHOICE + s), CB_SETCURSEL, Some(WPARAM(*at)), None);
    }
    let Some(look) = state.look.try_borrow().ok() else { return };
    let (x, y, w, h) = moved((TRACK.0 - 2, TRACK.1, TRACK.2 + 4, TRACK.3), one_column());
    let r = RECT { left: at_x(&look, x), top: at_y(&look, y), right: at_x(&look, x + w), bottom: at_y(&look, y + h) };
    let _ = InvalidateRect(Some(window), Some(&r), true);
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
        let scroll = SCROLL.load(Ordering::Relaxed).clamp(0, (content - client.bottom).max(0));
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
    let most = (info.nMax + 1 - info.nPage as i32).max(0);
    let to = to.clamp(0, most);
    if to == SCROLL.load(Ordering::Relaxed) {
        return;
    }
    SCROLL.store(to, Ordering::Relaxed);
    info.fMask = SIF_POS;
    info.nPos = to;
    SetScrollInfo(window, SB_VERT, &info, true);
    arrange(window);
    let _ = RedrawWindow(Some(window), None, None, RDW_INVALIDATE | RDW_ERASE | RDW_ALLCHILDREN);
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
            fill("Each check downloads up to 50 MB: about {0} in a full day.", &[&daily_data(minutes)])
        }
        None => fill("Type a number from 1 to {0}.", &[&MOST]),
    };
    let term = Term::ALL.into_iter().find(|t| ticked(window, TERM + *t as usize)).unwrap_or(Term::Months);
    let room = match number(window, KEEP) {
        Some(n) => fill(
            "The log stays on this computer. Expect up to about {0} for that time. In use now: {1}.",
            &[
                &room_text(kept_days(n, term) * day_kb(listed(window)) * 1000.0),
                &if state.used.get() == 0 { tr("nothing").into() } else { room_text(state.used.get() as f64) },
            ],
        ),
        None => fill("Type a number from 1 to {0}.", &[&MOST]),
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

/// A part's place at 100%, in one column or two. In one column the line that a machine translated the words goes under
/// the left-hand cards. Contact us is at the right end of the band, level with the middle of its words; without the
/// band it is in the bottom row.
fn placed(id: usize, one: bool) -> Area {
    match id {
        MACHINE if one => (20, 486, 440, 20),
        CONTACT if band() > 0 => {
            let wide = CONTACT_WIDE.load(Ordering::Relaxed);
            let all = if one { ONE_WIDE } else { WIDE };
            let under = CONTACT_UNDER.load(Ordering::Relaxed);
            let x = if under { (all - wide) / 2 } else { all - 20 - wide };
            (x, crate::band::link_top(under) - band(), wide, crate::band::LINK)
        }
        CONTACT if one => (36, FOOT + UNDER.1 - FOOT_UP, 200, 32),
        CONTACT => (ALT_AT.load(Ordering::Relaxed), FOOT, 200, 32),
        ALT_NOTE => (20, 491, ALT_AT.load(Ordering::Relaxed) - 16 - 20, 19),
        _ => moved(area_of(id), one),
    }
}

/// A part's place as drawn: the share box follows the word before it.
fn frame(id: usize) -> Area {
    let (x, y, w, h) = placed(id, one_column());
    let at = SHARE_AT.load(Ordering::Relaxed);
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

unsafe fn ask(window: HWND, text: &str, kind: MESSAGEBOX_STYLE) -> MESSAGEBOX_RESULT {
    MessageBoxW(Some(window), &HSTRING::from(text), w!("Taskbar System HUD"), kind)
}

unsafe fn save(window: HWND) {
    let Some(state) = state(window) else { return };
    let choices = match read(window) {
        // The menu may have changed this one since the window opened.
        Ok(choices) if state.before.borrow().top_speed == choices.top_speed => Choices { top_speed: Choices::read().top_speed, ..choices },
        Ok(choices) => choices,
        Err(id) => {
            ask(window, &fill("Please type a number from 1 to {0}.", &[&MOST]), MB_ICONINFORMATION);
            let _ = SetFocus(Some(item(window, id)));
            return;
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
            return;
        }
        *wanted = Wanted { address, show: Show::ALL[at].0 };
    }
    let shared = text_of(window, SHARE);
    if !shared.is_empty() && crate::share::parse(&shared).is_none() {
        ask(window, tr("Please type this computer's own address and a port, such as 100.64.0.5:8770, or leave it empty."), MB_ICONINFORMATION);
        let _ = SetFocus(Some(item(window, SHARE)));
        return;
    }
    let doomed = log::would_delete(&choices);
    let ending = |c: &Choices| (c.decided, c.keep, c.term, c.archive);
    if doomed > 0 && ending(&state.before.borrow()) != ending(&choices) {
        let question = if doomed == 1 {
            tr("1 day of logs is older than the time you chose and will be deleted, at the latest the next day that the meters run. To keep them, choose \"move it to the archive\" instead.\n\nDo you want to save and delete them?").to_string()
        } else {
            fill("{0} days of logs are older than the time you chose and will be deleted, at the latest the next day that the meters run. To keep them, choose \"move it to the archive\" instead.\n\nDo you want to save and delete them?", &[&doomed])
        };
        if ask(window, &question, MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2) != IDYES {
            return;
        }
    }
    // Archived days that the years chosen leave past their time.
    let archived = log::would_delete_archived(&choices);
    let before = *state.before.borrow();
    if archived > 0 && (before.archive, before.archive_years) != (choices.archive, choices.archive_years) {
        let question = if archived == 1 {
            tr("1 day in the archive is older than the time you chose and will be deleted, at the latest the next day that the meters run.\n\nDo you want to save and delete it?").to_string()
        } else {
            fill("{0} days in the archive are older than the time you chose and will be deleted, at the latest the next day that the meters run.\n\nDo you want to save and delete them?", &[&archived])
        };
        if ask(window, &question, MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2) != IDYES {
            return;
        }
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
    let own = Show::ALL[(SendMessageW(item(window, OWN_CHOICE), CB_GETCURSEL, None, None).0.max(0) as usize).min(Show::ALL.len() - 1)].0;
    let spot = Spot::ALL[(SendMessageW(item(window, SPOT_CHOICE), CB_GETCURSEL, None, None).0.max(0) as usize).min(Spot::ALL.len() - 1)].0;
    let saved_own = crate::remote::save_own_show(own) && crate::remote::save_spot(spot) && crate::alert::save_on(ticked(window, ALERTS)) && crate::more::share_wake(ticked(window, WAKE));
    if !choices.save() || !crate::remote::save(&list) || !crate::share::save(&shared) || !saved_own {
        // Some of them may have been saved, so the meters are told either way.
        ask(window, tr("Windows did not save every setting. Please try again."), MB_ICONWARNING);
        crate::tell_meters();
        return;
    }
    crate::drives::move_limits(&moved);
    crate::tell_meters();
    // The window stays open, with Save greyed until something changes again.
    *state.before.borrow_mut() = Choices::read();
    *state.saved.borrow_mut() = snapshot(window);
    show_clear(window);
    let _ = SetFocus(Some(item(window, CANCEL)));
    say(window, CANCEL, tr("Close"));
    can_save(window);
}

/// Everything the window holds, in one piece of text, to tell whether anything differs from what is saved.
unsafe fn snapshot(window: HWND) -> String {
    let Some(state) = state(window) else { return String::new() };
    let mut rows = state.rows.borrow().clone();
    let top = state.top.get();
    for s in 0..SLOTS {
        rows[top + s] = (text_of(window, ADDRESS + s), chosen(window, s));
    }
    let ticks: String = [TOP, HOURS, MINUTES, LOG, TERM, TERM + 1, TERM + 2, NAMES, ALERTS, WAKE]
        .iter()
        .map(|id| if ticked(window, *id) { '1' } else { '0' })
        .collect();
    let picks = [OWN_CHOICE, SPOT_CHOICE, AFTER].map(|id| SendMessageW(item(window, id), CB_GETCURSEL, None, None).0);
    format!("{ticks}|{}|{}|{}|{picks:?}|{rows:?}", text_of(window, EVERY), text_of(window, KEEP), text_of(window, SHARE))
}

/// Save is greyed while the window holds what is saved.
unsafe fn can_save(window: HWND) {
    let Some(state) = state(window) else { return };
    let changed = *state.saved.borrow() != snapshot(window);
    let save = item(window, SAVE);
    use windows::Win32::UI::Input::KeyboardAndMouse::{EnableWindow, IsWindowEnabled};
    if IsWindowEnabled(save).as_bool() != changed {
        let _ = EnableWindow(save, changed);
        let _ = InvalidateRect(Some(save), None, true);
    }
}

unsafe fn open_folder(window: HWND) {
    let Some(folder) = log::folder() else { return };
    if !folder.exists() {
        ask(window, tr("There are no logs yet. The folder is made with the first one."), MB_ICONINFORMATION);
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
    unsafe {
        match msg {
            WM_CREATE => return LRESULT(if create(window).is_some() { 0 } else { -1 }),
            WM_COMMAND => {
                let (id, what) = (wp.0 & 0xffff, (wp.0 >> 16) as u32);
                let address = (ADDRESS..ADDRESS + SLOTS).contains(&id);
                let choice = (CHOICE..CHOICE + SLOTS).contains(&id);
                match (id, what) {
                    (SAVE, BN_CLICKED) => save(window),
                    (CANCEL, BN_CLICKED) => {
                        let _ = DestroyWindow(window);
                    }
                    (FOLDER, BN_CLICKED) => open_folder(window),
                    (CONTACT, BN_CLICKED) => {
                        contact(window);
                    }
                    (SHARE, EN_CHANGE) => warn(window),
                    (EVERY | KEEP, EN_CHANGE) | (HOURS..=MINUTES | TERM..=34, BN_CLICKED) | (AFTER, CBN_SELCHANGE) => explain(window),
                    (CLEAR, BN_CLICKED) => clear(window),
                    (LIMITS, BN_CLICKED) => {
                        crate::limits::show(window);
                        let _ = SetFocus(Some(item(window, LIMITS)));
                    }
                    (_, EN_CHANGE) if address => explain(window),
                    (_, EN_SETFOCUS | EN_KILLFOCUS) => {
                        redraw_frame(window, id);
                        let _ = InvalidateRect(Some(item(window, id)), None, true);
                    }
                    (_, CBN_SELCHANGE) if choice => {
                        keep_rows(window);
                        let _ = InvalidateRect(Some(item(window, id)), None, false);
                    }
                    (_, CBN_SETFOCUS | CBN_KILLFOCUS | CBN_DROPDOWN | CBN_CLOSEUP) if choice => {
                        let _ = InvalidateRect(Some(item(window, id)), None, false);
                    }
                    _ => {}
                }
                if matches!(what, EN_CHANGE | BN_CLICKED | CBN_SELCHANGE) && !matches!(id, SAVE | CANCEL | FOLDER | CONTACT | CLEAR | LIMITS) {
                    can_save(window);
                }
                return LRESULT(0);
            }
            DM_GETDEFID => return LRESULT((DC_HASDEFID << 16) as isize | SAVE as isize),
            WM_MOUSEWHEEL => {
                if let Some(state) = state(window) {
                    let mut at = POINT { x: (lp.0 & 0xffff) as i16 as i32, y: ((lp.0 >> 16) & 0xffff) as i16 as i32 };
                    let _ = ScreenToClient(window, &mut at);
                    let (x, y) = content_point(&state.look.borrow(), at.x, at.y);
                    let notches = crate::panel::wheel_steps(&WHEEL_LEFT, ((wp.0 >> 16) & 0xffff) as i16 as isize);
                    if on_list(x, y) {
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
                        Some(Kind::Main) | Some(Kind::Button) if id != FOLDER => look.draw_button_as(draw, true, look.page),
                        _ => look.draw_button_as(draw, true, look.field),
                    };
                }
            }
            WM_SETCURSOR => {
                if [CONTACT, CLEAR, LIMITS].map(|id| item(window, id)).contains(&HWND(wp.0 as *mut _)) {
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
                    paint_back(window, HDC(wp.0 as *mut _), &state.look.borrow());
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
            WM_ENDSESSION if wp.0 != 0 => {
                let _ = DestroyWindow(window);
                return LRESULT(0);
            }
            WM_DESTROY => {
                if let Some(v) = crate::kept::place_of(window).filter(|_| !cfg!(test)) {
                    crate::kept::save(SETTINGS_AT, &v);
                }
                PostQuitMessage(0);
                return LRESULT(0);
            }
            WM_NCDESTROY => {
                let old = SetWindowLongPtrW(window, GWLP_USERDATA, 0) as *mut State;
                if !old.is_null() {
                    drop(Box::from_raw(old));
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
        let heading = px(x + TITLE_AT, y + 12, w - TITLE_AT - 16, 28);
        words(dc, look.bold, p.ink, tr(title), heading, DT_SINGLELINE | DT_VCENTER | DT_LEFT | DT_END_ELLIPSIS);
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
    let done = DefSubclassProc(window, msg, wp, lp);
    match msg {
        WM_PAINT if GetWindowTextLengthW(window) == 0 && GetFocus() != window => {
            let parent = GetParent(window).unwrap_or_default();
            if let Some(state) = state(parent) {
                let look = state.look.borrow();
                let mut area = RECT::default();
                SendMessageW(window, EM_GETRECT, None, Some(LPARAM(&mut area as *mut RECT as isize)));
                let dc = GetDC(Some(window));
                words(dc, look.text, look.palette.soft, tr("such as 100.64.0.5:8770"), area, DT_SINGLELINE | DT_LEFT | DT_END_ELLIPSIS);
                ReleaseDC(Some(window), dc);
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
    let mut text = [0u16; 64];
    let length = GetWindowTextW(draw.hdr.hwndFrom, &mut text) as usize;
    let text = String::from_utf16_lossy(&text[..length]);
    let hot = draw.uItemState.contains(CDIS_HOT);
    let mut font = LOGFONTW::default();
    GetObjectW(look.text.into(), size_of::<LOGFONTW>() as i32, Some(&mut font as *mut LOGFONTW as *mut _));
    font.lfUnderline = hot as u8;
    let line = CreateFontIndirectW(&font);
    let color = mix(p.accent, p.ink, if draw.uItemState.contains(CDIS_SELECTED) { 0.25 } else { 0.0 });
    let size = words(dc, line, color, &text, area, DT_SINGLELINE | DT_VCENTER | DT_LEFT | DT_CALCRECT);
    // On a card the link ends at the right, where the card's title leaves room.
    let wide = size.right - size.left;
    let left = if away { area.left } else { (area.right - wide).max(area.left) };
    let shown = RECT { left, top: area.top, right: left + wide, bottom: area.bottom };
    words(dc, line, color, &text, shown, DT_SINGLELINE | DT_VCENTER | DT_LEFT);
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
mod tests {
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
        assert_eq!(day_kb(1), 80.0);
        assert_eq!(day_kb(4), 185.0);
    }

    /// The reason Windows gives most often: the address is not this computer's.
    const WHY: &str = "The requested address is not valid in its context. (os error 10049)";
    /// The longest reason Windows gives, for a port another program holds (review033 F4).
    const LONGEST_WHY: &str = "Only one usage of each socket address (protocol/network address/port) is normally permitted. (os error 10048)";

    /// Every text a language shows, with the room it has: (what, bold, words, room across, room down, wraps).
    fn texts(language: Lang) -> Vec<(String, bool, String, i32, i32, bool)> {
        let mut all = Vec::new();
        let longest = [
            (DATA, language.fill("Each check downloads up to 50 MB: about {0} in a full day.", &[&"72 GB"])),
            (ROOM, language.fill("The log stays on this computer. Expect up to about {0} for that time. In use now: {1}.", &[&"16020.4 GB", &"999.9 MB"])),
            (MACHINE, language.machine_note().to_string()),
            (WARNING, language.fill("Not sharing: {0} could not be used on this computer ({1}).", &[&"100.100.100.100:65535", &LONGEST_WHY])),
        ];
        for (id, kind, text, (_, _, w, h)) in ITEMS {
            let text = longest.iter().find(|l| l.0 == id).map_or(if text.len() == 2 { text.to_string() } else { language.tr(text).to_string() }, |l| l.1.clone());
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
                "Alerts" => area_of(LIMITS).0 - x - TITLE_AT - 8,
                _ => w - TITLE_AT - 16,
            };
            all.push((title.into(), true, language.tr(title).to_string(), room, 28, false));
        }
        for words in options(CHOICE).into_iter().chain(options(SPOT_CHOICE)) {
            all.push((words.into(), false, language.tr(words).to_string(), 176 - 10 - 28, 28, false));
        }
        for words in options(AFTER) {
            all.push((words.into(), false, language.tr(words).to_string(), 284 - 10 - 28, 28, false));
        }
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
                    let (wide, tall) = unsafe { look.measure(bold, &text, wrap.then_some(room)) };
                    if wide > room || tall > h {
                        wrong.push(format!("{dpi} dpi {language:?} {what} {text:?}: {wide}x{tall} in {room}x{h}"));
                    }
                }
            }
        }
        assert!(wrong.is_empty(), "{wrong:#?}");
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
                [(_, title, (x, y, w, _))] if matches!(a.0, CLEAR | LIMITS) => {
                    assert!(*title == if a.0 == CLEAR { "Logs" } else { "Alerts" } && within(a.3, (x + 16, y + 4, w - 32, 36)), "{} is not in {title}'s title row", a.0);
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

    /// review030 F9: the window without the band fits the work area of common screens at their usual scales, with a
    /// taskbar of 48 points, in every language (it has one size for all). The band still shows on a 1920x1080 screen
    /// at 150%.
    #[test]
    fn f9_the_window_fits_common_screens() {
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
    /// The owner's report, 2026-12-22: a window opened just wide enough for two columns showed one, because the scroll bar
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

    /// review033 F3: on a screen stood upright the window takes one column, which fits across and down, so its close
    /// button and Save and Cancel stay on the screen.
    #[test]
    fn f3_an_upright_screen_gets_one_column_that_fits() {
        // review034 F12: 175% on an upright 1080 or 1200 by 1920 screen, a scale Windows offers there.
        for (wide, high, dpi) in [(1080, 1920, 120u32), (1824, 2736, 192), (768, 1366, 96), (1200, 1920, 144), (1080, 1920, 168), (1200, 1920, 168)] {
            let room = (wide, high - scaled(48, dpi));
            assert!(outer(dpi, 0, false).0 > room.0 || wide >= 1200, "{wide}x{high}: two columns would fit");
            let (w, h) = outer(dpi, 0, true);
            assert!(w <= room.0 && h <= room.1, "{wide}x{high} at {dpi} dpi: {w}x{h} in {room:?}");
        }
    }

    /// In one column, as in two, no two parts overlap and every part and card lies inside the window.
    #[test]
    fn f3_the_one_column_layout_holds_together() {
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

    /// The real window, drawn by Windows, for comparing with the approved mockup. Set SETTINGS_PICTURE to a path for a
    /// .ppm picture;
    /// TASKBAR_SYSTEM_HUD_LANGUAGE picks the language and Windows' own setting light or dark.
    #[test]
    #[ignore = "writes a picture of the settings window; set SETTINGS_PICTURE"]
    fn settings_picture() {
        picture::take(&std::env::var("SETTINGS_PICTURE").unwrap());
    }

    mod picture {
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
                // SETTINGS_LIMITS takes the window of the drive limits instead, with that many computers.
                let limits = std::env::var("SETTINGS_LIMITS").ok().and_then(|n| n.parse::<usize>().ok());
                let rows: Vec<_> = (0..limits.unwrap_or(0))
                    .map(|k| (if k == 0 { String::new() } else { format!("192.0.2.{k}:8770") }, crate::drives::Limits { both: k % 3 == 1, ..Default::default() }))
                    .collect();
                // SETTINGS_LOGS takes the log window, with this computer's own log.
                let window = if std::env::var("SETTINGS_LOGS").is_ok() { crate::viewer::open().unwrap() } else if limits.is_some() { crate::limits::open(HWND::default(), &rows).unwrap() } else { CreateWindowExW(WS_EX_CONTROLPARENT | WS_EX_DLGMODALFRAME, CLASS, &HSTRING::from(tr(TITLE)), STYLE, 0, 0, 0, 0, None, None, Some(instance), None).unwrap() };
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
