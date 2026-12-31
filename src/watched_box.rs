//! The window where a person says what is to be watched (watched.rs): services and programs, the network's reach, and
//! whether Windows' own protection is on. "Check now" looks at what is typed, saved or not, so that a wrong name shows
//! at once. It opens over the settings window from the Alerts card, and saves for itself: each switch at once, what is
//! typed with Save.

use crate::lang::{fill, tr};
use crate::limits::{close, wait_over};
use crate::look::{ask, at_once, control, let_go, may_close, mix, name_close, not_saved, register, AtWork, Look, Palette};
use crate::smooth::rounded;
use crate::watched::{self, Choices};
use std::cell::{Cell, RefCell};
use std::sync::{Mutex, OnceLock};
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::SystemServices::{SS_CENTERIMAGE, SS_EDITCONTROL, SS_LEFT, SS_NOPREFIX};
use windows::Win32::UI::Controls::*;
use windows::Win32::UI::HiDpi::{AdjustWindowRectExForDpi, GetDpiForWindow};
use windows::Win32::UI::Input::KeyboardAndMouse::{EnableWindow, GetFocus, IsWindowEnabled, SetFocus};
use windows::Win32::UI::WindowsAndMessaging::*;

pub const CLASS: PCWSTR = w!("TaskbarSystemHudWatched");
/// The link on the Alerts card that opens it.
pub const LINK: &str = texts!("Watch");
const TITLE: &str = texts!("Watch more");
const ABOUT: &str = texts!("Nothing here is checked until you choose it. This computer does the checks, and the computers that list it see the results too. If 1.1.1.1 does not answer, it also asks 9.9.9.9. If you type another address, it asks only that one.");
const NAMES_TITLE: &str = texts!("Services and programs");
const NAMES_ABOUT: &str = texts!("Type up to 8, with commas between them, such as Spooler, backup.exe. You get a notice when one is not running.");
const PROTECTION_ON: &str = texts!("Antivirus, firewall and BitLocker");
const PROTECTION_ABOUT: &str = texts!("The program checks these and never changes them. You get a notice when the antivirus or the firewall is off.");
const ROUTER_ON: &str = texts!("The router");
const INTERNET_ON: &str = texts!("The internet, by asking this");
const DEVICES_ABOUT: &str = texts!("Type up to 8, with commas between them, such as Printer=192.168.1.50. If one does not answer a ping, add a port, such as nas.local:445. You get a notice when one does not answer.");
const STYLE: WINDOW_STYLE = WINDOW_STYLE(WS_CAPTION.0 | WS_SYSMENU.0 | WS_CLIPCHILDREN.0 | WS_POPUP.0);

const SAVE: usize = IDOK.0 as usize;
const CANCEL: usize = IDCANCEL.0 as usize;
const NOTE: usize = 10;
const NAMES_WORDS: usize = 11;
const NAMES: usize = 12;
const NAMES_NOTE: usize = 13;
const PROTECTION: usize = 14;
const PROTECTION_NOTE: usize = 15;
const ROUTER: usize = 16;
const INTERNET: usize = 17;
const OUTSIDE: usize = 18;
const DEVICES_WORDS: usize = 19;
const DEVICES: usize = 20;
const DEVICES_NOTE: usize = 21;
const TEST: usize = 22;
const RESULT: usize = 23;
/// Told when the answers are there.
const ANSWERED: u32 = WM_APP + 1;
/// The most letters in a box: room for eight names as Windows shows them.
const LONGEST: usize = 1000;

type Area = (i32, i32, i32, i32);

const WIDE: i32 = 800;
const HIGH: i32 = 376;
const CARDS: [Area; 2] = [(20, 58, 374, 216), (406, 58, 374, 216)];
/// Each part and its place at 100%, in the order Tab goes through them; a box's is that of its frame.
const PARTS: [(usize, Area); 16] = [
    (NOTE, (20, 12, 760, 40)),
    (NAMES_WORDS, (36, 68, 342, 26)),
    (NAMES, (36, 96, 342, 28)),
    (NAMES_NOTE, (36, 128, 342, 58)),
    (PROTECTION, (36, 192, 342, 28)),
    (PROTECTION_NOTE, (36, 222, 342, 40)),
    (ROUTER, (422, 66, 342, 28)),
    (INTERNET, (422, 96, 226, 28)),
    (OUTSIDE, (652, 96, 112, 28)),
    (DEVICES_WORDS, (422, 130, 84, 28)),
    (DEVICES, (510, 130, 254, 28)),
    (DEVICES_NOTE, (422, 164, 342, 98)),
    (TEST, (20, 288, 132, 32)),
    (RESULT, (164, 284, 418, 84)),
    (SAVE, (594, HIGH - 44, 88, 32)),
    (CANCEL, (692, HIGH - 44, 88, 32)),
];

/// What the window holds, as typed.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Typed {
    pub names: String,
    pub protection: bool,
    pub router: bool,
    pub internet: bool,
    pub outside: String,
    pub devices: String,
}

impl Typed {
    fn saved() -> Typed {
        Typed {
            names: watched::text(watched::NAMES),
            protection: watched::ticked(watched::PROTECTION),
            router: watched::ticked(watched::ROUTER),
            internet: watched::ticked(watched::INTERNET),
            outside: Some(watched::text(watched::INTERNET_AT)).filter(|t| !t.is_empty()).unwrap_or(watched::OUTSIDE.into()),
            devices: watched::text(watched::DEVICES),
        }
    }

    /// Saves what is typed, and then the internet's switch, which may have waited for its address. The other switches are
    /// saved as they are turned.
    fn save(&self) -> bool {
        use crate::remote::save_text;
        let typed = save_text(watched::NAMES, &self.names) && save_text(watched::DEVICES, &self.devices) && save_text(watched::INTERNET_AT, &self.outside);
        typed && crate::save_number(watched::INTERNET, self.internet as u32)
    }

    fn choices(&self) -> Choices {
        Choices {
            names: watched::read_names(&self.names),
            router: self.router,
            internet: self.internet.then(|| watched::read_outside(&self.outside)),
            devices: watched::read_devices(&self.devices),
            protection: self.protection,
        }
    }

    /// The first thing that could not be used, or would not be watched: the box it is in, and what to say.
    fn wrong(&self) -> Option<(usize, String)> {
        let (names, devices) = watched::left_out(&self.names, &self.devices);
        if let Some(text) = names {
            return Some((NAMES, text));
        }
        let what = |name: &str| fill("Please type {0} as a name or an address, such as Printer=192.168.1.50, with a port after a colon if it needs one.", &[&name]);
        // Asked for or not: the switch is saved by itself later, and has to find an address that can be used.
        if watched::read_outside(&self.outside).host.is_empty() {
            return Some((OUTSIDE, what(&self.outside)));
        }
        let unclear = watched::read_devices(&self.devices).into_iter().find(|d| d.host.is_empty()).map(|d| what(&d.name));
        unclear.or(devices).map(|text| (DEVICES, text))
    }
}

struct State {
    look: RefCell<Look>,
    /// What is saved: Save is greyed while the window holds the same.
    saved: RefCell<Typed>,
    /// A check is on its way. Its button does nothing until the answer is there, but is not switched off: Windows would take the
    /// keyboard from it, and no key would do anything in the window.
    asking: Cell<bool>,
}

/// What the last check found, for the window it was asked from.
static ANSWER: Mutex<String> = Mutex::new(String::new());

fn scaled(v: i32, dpi: u32) -> i32 {
    (v as f32 * dpi as f32 / 96.0).round() as i32
}

fn is_box(id: usize) -> bool {
    matches!(id, NAMES | OUTSIDE | DEVICES)
}

fn is_note(id: usize) -> bool {
    matches!(id, NOTE | NAMES_NOTE | PROTECTION_NOTE | DEVICES_NOTE | RESULT)
}

unsafe fn item(window: HWND, id: usize) -> HWND {
    GetDlgItem(Some(window), id as i32).unwrap_or_default()
}

unsafe fn state<'a>(window: HWND) -> Option<&'a State> {
    (GetWindowLongPtrW(window, GWLP_USERDATA) as *const State).as_ref()
}

unsafe fn text_of(window: HWND, id: usize) -> String {
    let mut text = [0u16; LONGEST + 1];
    let length = GetWindowTextW(item(window, id), &mut text) as usize;
    String::from_utf16_lossy(&text[..length]).trim().to_string()
}

unsafe fn say(window: HWND, id: usize, text: &str) {
    let _ = SetWindowTextW(item(window, id), &HSTRING::from(text));
}

unsafe fn read(window: HWND) -> Typed {
    let on = |id: usize| SendMessageW(item(window, id), BM_GETCHECK, None, None).0 == 1;
    Typed { names: text_of(window, NAMES), protection: on(PROTECTION), router: on(ROUTER), internet: on(INTERNET), outside: text_of(window, OUTSIDE), devices: text_of(window, DEVICES) }
}

/// Opens it over the settings window, which waits until it is closed.
pub fn show(parent: HWND) {
    unsafe {
        if let Some(window) = open(parent, Typed::saved()) {
            wait_over(parent, window);
        }
    }
}

/// Makes the window, in the middle of its owner, not yet shown.
pub unsafe fn open(parent: HWND, held: Typed) -> Option<HWND> {
    static INSTANCE: OnceLock<Option<isize>> = OnceLock::new();
    let instance = (*INSTANCE.get_or_init(|| register(CLASS, Some(on_message), IDC_ARROW).map(|i| i.0 as isize)))?;
    let owner = (!parent.is_invalid()).then_some(parent);
    let place = HINSTANCE(instance as *mut _);
    let window = CreateWindowExW(WS_EX_CONTROLPARENT | WS_EX_DLGMODALFRAME, CLASS, &HSTRING::from(tr(TITLE)), STYLE, 0, 0, 0, 0, owner, None, Some(place), None).ok()?;
    // Begins on the owner's screen, so that it takes that screen's scale.
    let mut over = RECT::default();
    if !parent.is_invalid() {
        let _ = GetWindowRect(parent, &mut over);
        let _ = SetWindowPos(window, None, over.left, over.top, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
    }
    let look = Look::new(GetDpiForWindow(window));
    look.title_bar(window);
    for (id, _) in PARTS {
        let (group, stop) = (WS_GROUP.0 as i32, WS_TABSTOP.0 as i32);
        let words = (SS_LEFT.0 | SS_NOPREFIX.0) as i32 | group;
        let (class, style, text) = match id {
            NOTE => (w!("STATIC"), words, tr(ABOUT)),
            NAMES_WORDS => (w!("STATIC"), words | SS_CENTERIMAGE.0 as i32, tr(NAMES_TITLE)),
            NAMES => (w!("EDIT"), ES_AUTOHSCROLL | stop | group, held.names.as_str()),
            NAMES_NOTE => (w!("STATIC"), words, tr(NAMES_ABOUT)),
            PROTECTION => (w!("BUTTON"), BS_AUTOCHECKBOX | stop | group, tr(PROTECTION_ON)),
            PROTECTION_NOTE => (w!("STATIC"), words, tr(PROTECTION_ABOUT)),
            ROUTER => (w!("BUTTON"), BS_AUTOCHECKBOX | stop | group, tr(ROUTER_ON)),
            INTERNET => (w!("BUTTON"), BS_AUTOCHECKBOX | stop | group, tr(INTERNET_ON)),
            OUTSIDE => (w!("EDIT"), ES_AUTOHSCROLL | stop | group, held.outside.as_str()),
            DEVICES_WORDS => (w!("STATIC"), words | SS_CENTERIMAGE.0 as i32, tr("Devices")),
            DEVICES => (w!("EDIT"), ES_AUTOHSCROLL | stop | group, held.devices.as_str()),
            DEVICES_NOTE => (w!("STATIC"), words, tr(DEVICES_ABOUT)),
            TEST => (w!("BUTTON"), BS_PUSHBUTTON | stop | group, tr("Check now")),
            RESULT => (w!("STATIC"), words | SS_EDITCONTROL.0 as i32, ""),
            SAVE => (w!("BUTTON"), BS_DEFPUSHBUTTON | stop | group, tr("Save")),
            _ => (w!("BUTTON"), BS_PUSHBUTTON | stop | group, tr("Cancel")),
        };
        let made = control(window, class, text, style, id, &look).ok()?;
        if is_box(id) {
            SendMessageW(made, EM_LIMITTEXT, Some(WPARAM(if id == OUTSIDE { 100 } else { LONGEST })), None);
        }
    }
    for (id, on) in [(PROTECTION, held.protection), (ROUTER, held.router), (INTERNET, held.internet)] {
        SendMessageW(item(window, id), BM_SETCHECK, Some(WPARAM(on as usize)), None);
    }
    let state = State { look: RefCell::new(look), saved: RefCell::new(held), asking: Cell::new(false) };
    SetWindowLongPtrW(window, GWLP_USERDATA, Box::into_raw(Box::new(state)) as isize);
    arrange(window, over);
    can_save(window);
    let _ = SetFocus(Some(item(window, NAMES)));
    Some(window)
}

/// The window's outer size at a scale.
fn outer(dpi: u32) -> (i32, i32) {
    let mut r = RECT { left: 0, top: 0, right: scaled(WIDE, dpi), bottom: scaled(HIGH, dpi) };
    let _ = unsafe { AdjustWindowRectExForDpi(&mut r, STYLE, false, WS_EX_DLGMODALFRAME, dpi) };
    (r.right - r.left, r.bottom - r.top)
}

/// Gives the window its size, in the middle of `over` and on its screen, and every part its place and its font.
unsafe fn arrange(window: HWND, over: RECT) {
    let Some(state) = state(window) else { return };
    let dpi = GetDpiForWindow(window).max(96);
    let mut screen = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    let _ = GetMonitorInfoW(MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST), &mut screen);
    let room = screen.rcWork;
    let old = state.look.replace(Look::new(dpi));
    let moves = {
        let look = state.look.borrow();
        PARTS.map(|(id, (x, y, w, h))| {
            let (x, y, w, h) = if is_box(id) { (x + 8, y + 5, w - 16, 18) } else { (x, y, w, h) };
            (id, look.px(x), look.px(y), look.px(w), look.px(h), look.text)
        })
    };
    for (id, x, y, w, h, font) in moves {
        SendMessageW(item(window, id), WM_SETFONT, Some(WPARAM(font.0 as usize)), Some(LPARAM(1)));
        let _ = SetWindowPos(item(window, id), None, x, y, w, h, SWP_NOZORDER | SWP_NOACTIVATE);
    }
    drop(old);
    let (w, h) = outer(dpi);
    let x = ((over.left + over.right - w) / 2).min(room.right - w).max(room.left);
    let y = ((over.top + over.bottom - h) / 2).min(room.bottom - h).max(room.top);
    let _ = SetWindowPos(window, None, x, y, w, h, SWP_NOZORDER | SWP_NOACTIVATE);
}

unsafe fn enable(window: HWND, id: usize, on: bool) {
    let part = item(window, id);
    if IsWindowEnabled(part).as_bool() != on {
        let _ = EnableWindow(part, on);
        let _ = InvalidateRect(Some(part), None, true);
    }
}

unsafe fn unsaved(window: HWND) -> bool {
    state(window).is_some_and(|s| *s.saved.borrow() != read(window))
}

/// Save is greyed while the window holds what is saved, and the button beside it says Close then.
unsafe fn can_save(window: HWND) {
    let changed = unsaved(window);
    enable(window, SAVE, changed);
    name_close(item(window, CANCEL), changed);
}

/// Saves the switch that was just turned. If Windows refuses, it goes back. The internet's waits for Save while the address
/// beside it is typed and not saved: nothing is asked at another address than the one shown.
unsafe fn switched(window: HWND, id: usize) {
    let Some(state) = state(window) else { return };
    let now = read(window);
    if id == INTERNET && now.outside != state.saved.borrow().outside {
        can_save(window);
        return;
    }
    let (name, on) = match id {
        PROTECTION => (watched::PROTECTION, now.protection),
        ROUTER => (watched::ROUTER, now.router),
        _ => (watched::INTERNET, now.internet),
    };
    if crate::save_number(name, on as u32) {
        let mut saved = state.saved.borrow_mut();
        match id {
            PROTECTION => saved.protection = on,
            ROUTER => saved.router = on,
            _ => saved.internet = on,
        }
        drop(saved);
        can_save(window);
    } else {
        SendMessageW(item(window, id), BM_SETCHECK, Some(WPARAM(!on as usize)), None);
        not_saved(window);
    }
}

/// Says what cannot be used, with its box at hand; true when all can.
unsafe fn usable(window: HWND, typed: &Typed) -> bool {
    let Some((id, text)) = typed.wrong() else { return true };
    ask(window, &text, MB_ICONINFORMATION);
    let _ = SetFocus(Some(item(window, id)));
    false
}

/// Looks at what is typed, saved or not, on a thread of its own.
unsafe fn test(window: HWND) {
    let Some(state) = state(window).filter(|s| !s.asking.get()) else { return };
    let typed = read(window);
    if !usable(window, &typed) {
        return;
    }
    state.asking.set(true);
    say(window, RESULT, tr("Checking..."));
    let back = window.0 as isize;
    std::thread::spawn(move || {
        *ANSWER.lock().unwrap() = watched::try_now(&typed.choices());
        let _ = PostMessageW(Some(HWND(back as *mut _)), ANSWERED, WPARAM(0), LPARAM(0));
    });
}

/// Saves what is typed, and says whether it did.
unsafe fn save(window: HWND) -> bool {
    let typed = read(window);
    if !usable(window, &typed) {
        return false;
    }
    if !typed.save() {
        ask(window, tr("Windows did not save every setting. Please try again."), MB_ICONWARNING);
        return false;
    }
    now_saved(window);
    true
}

/// The window stays open, as the settings window does, with Save greyed until something changes again.
unsafe fn now_saved(window: HWND) {
    let Some(state) = state(window) else { return };
    let held = read(window);
    *state.saved.borrow_mut() = held;
    let _ = SetFocus(Some(item(window, CANCEL)));
    can_save(window);
}

unsafe fn paint_back(window: HWND, dc: HDC, look: &Look) {
    let p = &look.palette;
    let mut all = RECT::default();
    let _ = GetClientRect(window, &mut all);
    FillRect(dc, &all, look.page);
    let px = |(x, y, w, h): Area| RECT { left: look.px(x), top: look.px(y), right: look.px(x + w), bottom: look.px(y + h) };
    for card in CARDS {
        rounded(dc, px(card), p.paper, Some((if p.dark { p.grid } else { mix(p.grid, p.edge, 0.3) }, 1)), look.px(12));
    }
    let focus = GetFocus();
    for (id, area) in PARTS.into_iter().filter(|p| is_box(p.0)) {
        let lit = !focus.is_invalid() && focus == item(window, id);
        rounded(dc, px(area), p.paper, Some(if lit { (p.accent, look.px(2)) } else { (p.edge, 1) }), look.px(8));
    }
}

extern "system" fn on_message(window: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let _at_work = AtWork::on(window);
    unsafe {
        let Some(state) = state(window) else { return DefWindowProcW(window, msg, wp, lp) };
        match msg {
            WM_COMMAND => {
                match (wp.0 & 0xffff, (wp.0 >> 16) as u32) {
                    (SAVE, BN_CLICKED) if IsWindowEnabled(item(window, SAVE)).as_bool() => drop(save(window)),
                    (CANCEL, BN_CLICKED) => close(window),
                    (TEST, BN_CLICKED) => test(window),
                    (id @ (PROTECTION | ROUTER | INTERNET), BN_CLICKED) => switched(window, id),
                    (id, EN_CHANGE) if is_box(id) => can_save(window),
                    (id, EN_SETFOCUS | EN_KILLFOCUS) if is_box(id) => {
                        let look = state.look.borrow();
                        let (x, y, w, h) = PARTS.iter().find(|p| p.0 == id).map_or((0, 0, 0, 0), |p| p.1);
                        let r = RECT { left: look.px(x - 2), top: look.px(y - 2), right: look.px(x + w + 2), bottom: look.px(y + h + 2) };
                        let _ = InvalidateRect(Some(window), Some(&r), true);
                    }
                    _ => {}
                }
                return LRESULT(0);
            }
            ANSWERED => {
                say(window, RESULT, &ANSWER.lock().unwrap());
                state.asking.set(false);
                return LRESULT(0);
            }
            DM_GETDEFID => return LRESULT((DC_HASDEFID << 16) as isize | SAVE as isize),
            WM_CLOSE => {
                if may_close(window, unsaved(window), || save(window)) {
                    close(window);
                }
                return LRESULT(0);
            }
            WM_NOTIFY => {
                let header = &*(lp.0 as *const NMHDR);
                if header.code == NM_CUSTOMDRAW {
                    let look = state.look.borrow();
                    let ground = if matches!(header.idFrom, SAVE | CANCEL | TEST) { look.page } else { look.field };
                    return look.draw_button_as(&*(lp.0 as *const NMCUSTOMDRAW), true, ground);
                }
            }
            WM_CTLCOLORSTATIC | WM_CTLCOLOREDIT => {
                let id = GetDlgCtrlID(HWND(lp.0 as *mut _)) as usize;
                return state.look.borrow().color_of(HDC(wp.0 as *mut _), is_note(id), !matches!(id, NOTE | RESULT));
            }
            WM_ERASEBKGND => {
                at_once(HDC(wp.0 as *mut _), |dc| paint_back(window, dc, &state.look.borrow()));
                return LRESULT(1);
            }
            WM_DPICHANGED => {
                arrange(window, *(lp.0 as *const RECT));
                let _ = RedrawWindow(Some(window), None, None, RDW_INVALIDATE | RDW_ERASE | RDW_ALLCHILDREN);
                return LRESULT(0);
            }
            WM_SETTINGCHANGE | WM_SYSCOLORCHANGE | WM_THEMECHANGED if state.look.borrow().palette != Palette::now() => {
                let mut at = RECT::default();
                let _ = GetWindowRect(window, &mut at);
                arrange(window, at);
                state.look.borrow().title_bar(window);
                let _ = RedrawWindow(Some(window), None, None, RDW_INVALIDATE | RDW_ERASE | RDW_ALLCHILDREN);
            }
            WM_NCDESTROY => {
                let old = SetWindowLongPtrW(window, GWLP_USERDATA, 0) as *mut State;
                let_go(window, Box::from_raw(old));
            }
            _ => {}
        }
        DefWindowProcW(window, msg, wp, lp)
    }
}

/// The window with made-up things to watch, for a picture. With the word "checked" it shows made-up answers too.
#[cfg(test)]
pub unsafe fn picture(what: &str) -> HWND {
    use crate::watched::{Answer, Guard, Protection, Reach, Target, Watched};
    let window = open(HWND::default(), Typed { internet: true, devices: "Printer=192.0.2.50, nas.local:445".into(), ..tests::some() }).unwrap();
    if what == "checked" {
        let reach = |target, name: &str, ms| watched::reach_text(&Reach { target, name: name.into(), answer: if ms > 0 { Answer::Yes } else { Answer::Out }, ms: Some(ms), lost: None });
        let running = [Watched { name: "Spooler".into(), running: Some(true) }];
        let lines = [
            watched::stopped_text(&Watched { name: "backup.exe".into(), running: Some(false) }),
            watched::watched_lines(&running).join(""),
            [reach(Target::Router, "", 2), reach(Target::Internet, "", 14), reach(Target::Device, "Printer", 0), reach(Target::Device, "nas.local:445", 1)].join(" \u{b7} "),
            watched::protection_line(&Protection { antivirus: Guard::On, firewall: Guard::On, bitlocker: Guard::Paused }),
        ];
        say(window, RESULT, &lines.join("\n"));
    }
    window
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lang::Lang;

    #[test]
    fn the_parts_fit() {
        let inside = |a: Area, b: Area| a.0 >= b.0 && a.1 >= b.1 && a.0 + a.2 <= b.0 + b.2 && a.1 + a.3 <= b.1 + b.3;
        for (i, (id, a)) in PARTS.iter().enumerate() {
            assert!(inside(*a, (0, 0, WIDE, HIGH)), "{id}");
            assert_eq!(CARDS.iter().any(|c| inside(*a, *c)), !matches!(*id, NOTE | TEST | RESULT | SAVE | CANCEL), "{id}");
            for (other, b) in &PARTS[i + 1..] {
                assert!(a.0 + a.2 <= b.0 || b.0 + b.2 <= a.0 || a.1 + a.3 <= b.1 || b.1 + b.3 <= a.1, "{id} and {other}");
            }
        }
        for (wide, high, dpi) in [(1366, 768, 120), (1920, 1080, 144), (1280, 720, 144)] {
            let (w, h) = outer(dpi);
            assert!(w <= wide && h <= high - scaled(48, dpi), "{wide}x{high} at {dpi}: {w}x{h}");
        }
    }

    /// Someone at the keyboard stays on the button while the answer is awaited and once it is there, and goes on from it. A second
    /// press meanwhile asks nothing.
    #[test]
    fn a_check_leaves_the_keyboard_where_it_is() {
        crate::trial::out_of_sight("a_check-keys", || unsafe {
            let _own = crate::trial::Settings::new("a_check-keys");
            let window = open(HWND::default(), Typed::saved()).unwrap();
            let button = item(window, TEST);
            let _ = SetFocus(Some(button));
            for _ in 0..2 {
                SendMessageW(button, BM_CLICK, None, None);
                assert!(GetFocus() == button && text_of(window, RESULT) == tr("Checking..."));
                say(window, RESULT, "-");
                SendMessageW(button, BM_CLICK, None, None);
                assert_eq!(text_of(window, RESULT), "-", "asked once");
                crate::trial::until(window, ANSWERED);
                assert!(GetFocus() == button && text_of(window, RESULT) != "-");
            }
            let next = crate::trial::tab(window);
            assert!(next != button && GetParent(next).is_ok_and(|p| p == window));
            SendMessageW(window, WM_CLOSE, None, None);
            assert!(!IsWindow(Some(window)).as_bool());
        });
    }

    #[test]
    fn every_language_fits() {
        let mut wrong = Vec::new();
        for dpi in [96u32, 120, 144, 168, 192] {
            for language in Lang::ALL {
                let look = Look::new_in(dpi, language);
                let texts = [
                    (NOTE, language.tr(ABOUT), 0, true),
                    (NAMES_WORDS, language.tr(NAMES_TITLE), 0, false),
                    (NAMES_NOTE, language.tr(NAMES_ABOUT), 0, true),
                    (PROTECTION, language.tr(PROTECTION_ON), 52, false),
                    (PROTECTION_NOTE, language.tr(PROTECTION_ABOUT), 0, true),
                    (ROUTER, language.tr(ROUTER_ON), 52, false),
                    (INTERNET, language.tr(INTERNET_ON), 52, false),
                    (DEVICES_WORDS, language.tr("Devices"), 0, false),
                    (DEVICES_NOTE, language.tr(DEVICES_ABOUT), 0, true),
                    (TEST, language.tr("Check now"), 12, false),
                ];
                for (id, text, spare, wrap) in texts {
                    let (_, _, w, h) = PARTS.iter().find(|p| p.0 == id).unwrap().1;
                    let (w, h) = (scaled(w - spare, dpi), scaled(h, dpi));
                    let (wide, tall) = unsafe { look.measure(false, text, wrap.then_some(w)) };
                    if wide > w || tall > h {
                        wrong.push(format!("{dpi} {language:?} {text}: {wide}x{tall} in {w}x{h}"));
                    }
                }
            }
        }
        assert!(wrong.is_empty(), "{wrong:#?}");
    }

    pub fn some() -> Typed {
        Typed { names: "Spooler, backup.exe".into(), protection: true, router: true, internet: false, outside: "1.1.1.1".into(), devices: "Printer=192.0.2.50".into() }
    }

    /// The window gives back what it was given, and Save can be chosen only while something typed differs. Each switch
    /// is saved at once, and goes back if Windows refuses it.
    #[test]
    fn a_switch_is_saved_at_once_and_what_is_typed_with_save() {
        let own = crate::trial::Settings::new("watched");
        own.answer(IDCANCEL);
        unsafe {
            let window = open(HWND::default(), some()).unwrap();
            let lit = || IsWindowEnabled(item(window, SAVE)).as_bool();
            assert_eq!(read(window), some());
            assert!(!lit());
            for (id, name) in [(PROTECTION, watched::PROTECTION), (ROUTER, watched::ROUTER), (INTERNET, watched::INTERNET)] {
                let turn = || SendMessageW(item(window, id), BM_CLICK, None, None);
                turn();
                turn();
                turn();
                let on = id == INTERNET;
                assert!(watched::ticked(name) == on && !lit(), "{id}");
                own.refuse(true);
                turn();
                assert!(watched::ticked(name) == on && !lit() && own.asked().len() == 1, "{id}: refused, so back as it was");
                own.refuse(false);
            }
            say(window, NAMES, "Spooler");
            assert!(lit());
            SendMessageW(item(window, ROUTER), BM_CLICK, None, None);
            assert!(lit() && watched::ticked(watched::ROUTER) && watched::text(watched::NAMES).is_empty(), "the switch alone");
            SendMessageW(window, WM_CLOSE, None, None);
            assert!(IsWindow(Some(window)).as_bool() && own.asked().len() == 1, "asked, and it stays");
            assert!(save(window) && !lit());
            let held = read(window);
            SendMessageW(window, WM_CLOSE, None, None);
            assert!(!IsWindow(Some(window)).as_bool() && own.asked().is_empty());
            assert_eq!(Typed::saved(), held);
        }
    }

    /// The address in the window is the one that is asked, or nothing is. The internet's switch waits for
    /// Save while the address beside it does, and is saved at once when that one is.
    #[test]
    fn the_internet_is_asked_at_the_address_that_is_shown() {
        let own = crate::trial::Settings::new("watched-outside");
        let asked = || watched::choices().internet.map(|d| d.host);
        unsafe {
            let window = open(HWND::default(), Typed::saved()).unwrap();
            let lit = || IsWindowEnabled(item(window, SAVE)).as_bool();
            let turn = |id| SendMessageW(item(window, id), BM_CLICK, None, None);
            say(window, OUTSIDE, "192.0.2.53");
            turn(INTERNET);
            assert!(asked().is_none() && read(window).internet && lit(), "not 1.1.1.1 behind the person's back");
            turn(ROUTER);
            assert!(watched::choices().router && asked().is_none() && lit(), "the others are saved as before");
            own.refuse(true);
            assert!(!save(window) && asked().is_none() && own.asked().len() == 1);
            own.refuse(false);
            assert!(save(window) && !lit());
            assert_eq!(asked().as_deref(), Some("192.0.2.53"));
            // The address is saved now, so the switch is saved as it is turned.
            turn(INTERNET);
            assert!(asked().is_none() && !lit());
            turn(INTERNET);
            assert!(asked().as_deref() == Some("192.0.2.53") && !lit());
            // Another address is typed and the switch turned off, then Cancel: all stays as it was.
            say(window, OUTSIDE, "192.0.2.54");
            turn(INTERNET);
            assert!(asked().as_deref() == Some("192.0.2.53") && lit());
            SendMessageW(window, WM_COMMAND, Some(WPARAM(CANCEL)), None);
            assert!(!IsWindow(Some(window)).as_bool() && own.asked().is_empty());
            assert_eq!(asked().as_deref(), Some("192.0.2.53"));
        }
    }

    /// What would not be watched is said with its box at hand, and nothing is saved until it is settled.
    #[test]
    fn what_would_be_left_out_is_said_before_it_is_saved() {
        let own = crate::trial::Settings::new("watched-left");
        let nine = (1..=9).map(|n| format!("p{n}")).collect::<Vec<_>>().join(", ");
        unsafe {
            let window = open(HWND::default(), Typed::saved()).unwrap();
            say(window, NAMES, &nine);
            assert!(!save(window) && watched::text(watched::NAMES).is_empty());
            assert!(own.asked().iter().any(|t| t.contains("p9") && !t.contains("p8")));
            say(window, NAMES, "MSSQL$SQLEXPRESS, Spouleur d'impression");
            say(window, DEVICES, "Printer=192.0.2.50, Printer=192.0.2.51");
            assert!(!save(window) && own.asked().iter().any(|t| t.contains("Printer 2")));
            say(window, DEVICES, "Printer=192.0.2.50, Printer 2=192.0.2.51");
            assert!(save(window) && own.asked().is_empty());
            let all = watched::choices();
            assert_eq!((all.names, all.devices.len()), (vec!["MSSQL$SQLEXPRESS".to_string(), "Spouleur d'impression".to_string()], 2));
            let _ = DestroyWindow(window);
        }
    }

    #[test]
    fn what_cannot_be_used_is_said_with_its_box() {
        assert_eq!(some().wrong(), None);
        let device = Typed { devices: "Printer=192.0.2.50, My nas".into(), ..some() };
        assert!(device.wrong().is_some_and(|(id, text)| id == DEVICES && text.contains("My nas")));
        let outside = Typed { outside: "http://example.com".into(), internet: true, ..some() };
        assert_eq!(outside.wrong().map(|w| w.0), Some(OUTSIDE));
        assert_eq!(Typed { internet: false, ..outside }.wrong().map(|w| w.0), Some(OUTSIDE), "the switch may be turned later");
        assert_eq!(Typed { outside: String::new(), ..some() }.wrong(), None, "empty stands for 1.1.1.1");
        let all = some().choices();
        assert_eq!((all.names.len(), all.router, all.internet, all.devices.len(), all.protection), (2, true, None, 1, true));
        assert_eq!(Typed::default().choices(), Choices::default());
    }
}
