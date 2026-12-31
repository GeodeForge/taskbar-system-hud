//! The window where a person sets up alerts on the phone (phone.rs): the address of an ntfy server with a channel, its
//! token if it asks for one, and a button that sends a test. It opens over the settings window from the Alerts card,
//! and saves for itself: the switch at once, what is typed with Save.

use crate::lang::{fill, tr};
use crate::limits::{close, wait_over};
use crate::look::{ask, at_once, control, may_close, mix, name_close, not_saved, register, Look, Palette};
use crate::phone;
use crate::smooth::rounded;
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

pub const CLASS: PCWSTR = w!("TaskbarSystemHudPhone");
/// The link on the Alerts card that opens it.
pub const LINK: &str = texts!("Phone");
const TITLE: &str = texts!("Alerts on your phone");
const ABOUT: &str = texts!("Your phone can get an alert when something needs attention. This uses ntfy, a free app. Type the address of an ntfy server and a channel name of your own that is hard to guess, such as http://100.64.0.5:8090/hud-x7k2m9. Follow the same channel in the app. Leave the box empty to send nothing.");
const TOKEN_ABOUT: &str = texts!("Only if your server asks for one.");
const TOKEN_SHUT: &str = texts!("The saved token cannot be read here. Please type it again.");
const OTHERS_TOO: &str = texts!("Also send what the other computers in the list report");
const OTHERS_ABOUT: &str = texts!("Without this, you get alerts about this computer, and about any other that stops answering. A Linux computer can send its own alerts.");
const STYLE: WINDOW_STYLE = WINDOW_STYLE(WS_CAPTION.0 | WS_SYSMENU.0 | WS_CLIPCHILDREN.0 | WS_POPUP.0);

const SAVE: usize = IDOK.0 as usize;
const CANCEL: usize = IDCANCEL.0 as usize;
const NOTE: usize = 10;
const ADDRESS_WORDS: usize = 11;
const ADDRESS: usize = 12;
const TOKEN_WORDS: usize = 13;
const TOKEN: usize = 14;
const TOKEN_NOTE: usize = 15;
const OTHERS: usize = 16;
const OTHERS_NOTE: usize = 17;
const TEST: usize = 18;
const RESULT: usize = 19;
/// Told when the test's answer is there.
const ANSWERED: u32 = WM_APP + 1;

type Area = (i32, i32, i32, i32);

const WIDE: i32 = 580;
const HIGH: i32 = 384;
const CARD: Area = (20, 104, 540, 224);
/// Each part and its place at 100%, in the order Tab goes through them; a box's is that of its frame.
const PARTS: [(usize, Area); 12] = [
    (NOTE, (20, 14, 540, 80)),
    (ADDRESS_WORDS, (36, 116, 96, 28)),
    (ADDRESS, (136, 116, 408, 28)),
    (TOKEN_WORDS, (36, 152, 96, 28)),
    (TOKEN, (136, 152, 408, 28)),
    (TOKEN_NOTE, (136, 183, 408, 20)),
    (OTHERS, (36, 208, 508, 28)),
    (OTHERS_NOTE, (36, 238, 508, 38)),
    (TEST, (36, 284, 132, 32)),
    (RESULT, (180, 282, 364, 38)),
    (SAVE, (374, HIGH - 44, 88, 32)),
    (CANCEL, (472, HIGH - 44, 88, 32)),
];

struct State {
    look: RefCell<Look>,
    /// The address and the token when the window opened or was last saved: Save is greyed while they are the same.
    saved: RefCell<(String, String)>,
    /// The saved token could not be opened, so Save can be chosen though nothing is typed: with an empty box there is none.
    shut: Cell<bool>,
    /// The person has typed in the token's box since then. Until they do, it holds the saved one, which is for the saved
    /// address's server alone.
    typed: Cell<bool>,
    /// A test is on its way. Its button does nothing until the answer is there, but is not switched off: Windows would take the
    /// keyboard from it, and no key would do anything in the window.
    asking: Cell<bool>,
}

/// How the last test went, for the window it was sent from.
static ANSWER: Mutex<String> = Mutex::new(String::new());

fn scaled(v: i32, dpi: u32) -> i32 {
    (v as f32 * dpi as f32 / 96.0).round() as i32
}

fn is_box(id: usize) -> bool {
    matches!(id, ADDRESS | TOKEN)
}

fn is_note(id: usize) -> bool {
    matches!(id, NOTE | TOKEN_NOTE | OTHERS_NOTE | RESULT)
}

unsafe fn item(window: HWND, id: usize) -> HWND {
    GetDlgItem(Some(window), id as i32).unwrap_or_default()
}

unsafe fn state<'a>(window: HWND) -> Option<&'a State> {
    (GetWindowLongPtrW(window, GWLP_USERDATA) as *const State).as_ref()
}

unsafe fn text_of(window: HWND, id: usize) -> String {
    let mut text = [0u16; 256];
    let length = GetWindowTextW(item(window, id), &mut text) as usize;
    String::from_utf16_lossy(&text[..length]).trim().to_string()
}

unsafe fn say(window: HWND, id: usize, text: &str) {
    let _ = SetWindowTextW(item(window, id), &HSTRING::from(text));
}

/// The address and the token typed.
unsafe fn read(window: HWND) -> (String, String) {
    (text_of(window, ADDRESS), text_of(window, TOKEN))
}

unsafe fn others_ticked(window: HWND) -> bool {
    SendMessageW(item(window, OTHERS), BM_GETCHECK, None, None).0 == 1
}

unsafe fn tick_others(window: HWND, on: bool) {
    SendMessageW(item(window, OTHERS), BM_SETCHECK, Some(WPARAM(on as usize)), None);
}

/// Opens it over the settings window, which waits until it is closed.
pub fn show(parent: HWND) {
    let held = (phone::setting(phone::ADDRESS).unwrap_or_default(), phone::kept_token().ok().flatten().unwrap_or_default(), phone::others_too());
    unsafe {
        if let Some(window) = open(parent, held) {
            wait_over(parent, window);
        }
    }
}

/// Makes the window, in the middle of its owner, not yet shown.
pub unsafe fn open(parent: HWND, held: (String, String, bool)) -> Option<HWND> {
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
    let shut = phone::kept_token().is_err();
    let look = Look::new(GetDpiForWindow(window));
    look.title_bar(window);
    for (id, _) in PARTS {
        let (group, stop) = (WS_GROUP.0 as i32, WS_TABSTOP.0 as i32);
        let words = (SS_LEFT.0 | SS_NOPREFIX.0) as i32 | group;
        let (class, style, text) = match id {
            NOTE => (w!("STATIC"), words, tr(ABOUT)),
            ADDRESS_WORDS => (w!("STATIC"), words | SS_CENTERIMAGE.0 as i32, tr("Address")),
            TOKEN_WORDS => (w!("STATIC"), words | SS_CENTERIMAGE.0 as i32, tr("Access token")),
            ADDRESS => (w!("EDIT"), ES_AUTOHSCROLL | stop | group, held.0.as_str()),
            // Hidden as a password is, since the window may be shown to others.
            TOKEN => (w!("EDIT"), ES_AUTOHSCROLL | ES_PASSWORD | stop | group, held.1.as_str()),
            TOKEN_NOTE => (w!("STATIC"), words, tr(if shut { TOKEN_SHUT } else { TOKEN_ABOUT })),
            OTHERS => (w!("BUTTON"), BS_AUTOCHECKBOX | stop | group, tr(OTHERS_TOO)),
            OTHERS_NOTE => (w!("STATIC"), words, tr(OTHERS_ABOUT)),
            TEST => (w!("BUTTON"), BS_PUSHBUTTON | stop | group, tr("Send a test")),
            RESULT => (w!("STATIC"), words | SS_EDITCONTROL.0 as i32, ""),
            SAVE => (w!("BUTTON"), BS_DEFPUSHBUTTON | stop | group, tr("Save")),
            _ => (w!("BUTTON"), BS_PUSHBUTTON | stop | group, tr("Cancel")),
        };
        let made = control(window, class, text, style, id, &look).ok()?;
        if is_box(id) {
            SendMessageW(made, EM_LIMITTEXT, Some(WPARAM(200)), None);
        }
    }
    tick_others(window, held.2);
    let state = State { look: RefCell::new(look), saved: RefCell::new((held.0, held.1)), shut: Cell::new(shut), typed: Cell::new(false), asking: Cell::new(false) };
    SetWindowLongPtrW(window, GWLP_USERDATA, Box::into_raw(Box::new(state)) as isize);
    arrange(window, over);
    can_save(window);
    let _ = SetFocus(Some(item(window, ADDRESS)));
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

/// The saved token goes out of its box as another server is typed, so that neither a test nor Save hands it to that one, and
/// comes back with the server that it is for.
unsafe fn keep_to_its_server(window: HWND) {
    let Some(state) = state(window).filter(|s| !s.typed.get()) else { return };
    let (address, token) = state.saved.borrow().clone();
    let server = |text: &str| phone::Address::read(text).map(|to| to.server());
    let now = text_of(window, ADDRESS);
    let wanted = match server(&now) {
        _ if now == address => token,
        Some(to) if server(&address) == Some(to.clone()) => token,
        Some(_) => String::new(),
        // Not an address yet, or none: nothing is sent.
        None => return,
    };
    if text_of(window, TOKEN) != wanted {
        say(window, TOKEN, &wanted);
        state.typed.set(false);
    }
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

/// Save is greyed while all that is typed is saved, and the button beside it says Close then.
unsafe fn can_save(window: HWND) {
    let changed = unsaved(window);
    enable(window, SAVE, changed || state(window).is_some_and(|s| s.shut.get()));
    name_close(item(window, CANCEL), changed);
}

/// Saves the switch that was just turned. If Windows refuses, it goes back.
unsafe fn switched(window: HWND) {
    let on = others_ticked(window);
    if !phone::save_others_too(on) {
        tick_others(window, !on);
        not_saved(window);
    }
}

/// The address and token typed, if they can be used; else says what is wrong, with the box at hand.
unsafe fn usable(window: HWND) -> Option<(phone::Address, Option<String>)> {
    let (address, token) = read(window);
    let wrong = |id: usize, text: &str| {
        ask(window, text, MB_ICONINFORMATION);
        let _ = SetFocus(Some(item(window, id)));
    };
    let Some(to) = phone::Address::read(&address) else {
        wrong(ADDRESS, tr("Please type the address of an ntfy server with a channel, such as http://100.64.0.5:8090/hud-x7k2m9, or leave it empty."));
        return None;
    };
    if !token.is_empty() && phone::token(Some(token.clone())).is_none() {
        wrong(TOKEN, tr("An access token can contain only letters, digits, dots, hyphens and underscores. Please check what you typed."));
        return None;
    }
    Some((to, phone::token(Some(token))))
}

/// Sends a test to what is typed, saved or not, on a thread of its own.
unsafe fn test(window: HWND) {
    let Some(state) = state(window).filter(|s| !s.asking.get()) else { return };
    let Some((to, token)) = usable(window) else { return };
    state.asking.set(true);
    say(window, RESULT, tr("Sending..."));
    let back = window.0 as isize;
    std::thread::spawn(move || {
        let answer = match phone::send(&to, token.as_deref(), &phone::test_line()) {
            Ok(()) => tr("Sent. It should be on your phone now.").to_string(),
            Err(why) => fill("Not sent: {0}.", &[&why.trim_end_matches(['.', '\u{3002}'])]),
        };
        *ANSWER.lock().unwrap() = answer;
        let _ = PostMessageW(Some(HWND(back as *mut _)), ANSWERED, WPARAM(0), LPARAM(0));
    });
}

/// Saves what is typed, and says whether it did.
unsafe fn save(window: HWND) -> bool {
    let held = read(window);
    // Without an address nothing is sent, whatever the token.
    if !held.0.is_empty() && usable(window).is_none() {
        return false;
    }
    if !phone::save(&held.0, &held.1) {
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
    state.typed.set(false);
    if state.shut.replace(false) {
        say(window, TOKEN_NOTE, tr(TOKEN_ABOUT));
    }
    let _ = SetFocus(Some(item(window, CANCEL)));
    can_save(window);
}

unsafe fn paint_back(window: HWND, dc: HDC, look: &Look) {
    let p = &look.palette;
    let mut all = RECT::default();
    let _ = GetClientRect(window, &mut all);
    FillRect(dc, &all, look.page);
    let px = |(x, y, w, h): Area| RECT { left: look.px(x), top: look.px(y), right: look.px(x + w), bottom: look.px(y + h) };
    rounded(dc, px(CARD), p.paper, Some((if p.dark { p.grid } else { mix(p.grid, p.edge, 0.3) }, 1)), look.px(12));
    let focus = GetFocus();
    for (id, area) in PARTS.into_iter().filter(|p| is_box(p.0)) {
        let lit = !focus.is_invalid() && focus == item(window, id);
        rounded(dc, px(area), p.paper, Some(if lit { (p.accent, look.px(2)) } else { (p.edge, 1) }), look.px(8));
    }
}

extern "system" fn on_message(window: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let _at_work = crate::look::AtWork::on(window);
    unsafe {
        let Some(state) = state(window) else { return DefWindowProcW(window, msg, wp, lp) };
        match msg {
            WM_COMMAND => {
                match (wp.0 & 0xffff, (wp.0 >> 16) as u32) {
                    (SAVE, BN_CLICKED) if IsWindowEnabled(item(window, SAVE)).as_bool() => drop(save(window)),
                    (CANCEL, BN_CLICKED) => close(window),
                    (TEST, BN_CLICKED) => test(window),
                    (OTHERS, BN_CLICKED) => switched(window),
                    (id, EN_CHANGE) if is_box(id) => {
                        if id == TOKEN {
                            state.typed.set(true);
                        } else {
                            keep_to_its_server(window);
                        }
                        can_save(window);
                    }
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
                    let ground = if matches!(header.idFrom, SAVE | CANCEL) { look.page } else { look.field };
                    return look.draw_button_as(&*(lp.0 as *const NMCUSTOMDRAW), true, ground);
                }
            }
            WM_CTLCOLORSTATIC | WM_CTLCOLOREDIT => {
                let id = GetDlgCtrlID(HWND(lp.0 as *mut _)) as usize;
                return state.look.borrow().color_of(HDC(wp.0 as *mut _), is_note(id), id != NOTE);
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
                crate::look::let_go(window, Box::from_raw(old));
            }
            _ => {}
        }
        DefWindowProcW(window, msg, wp, lp)
    }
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
            assert_eq!(inside(*a, CARD), !matches!(*id, NOTE | SAVE | CANCEL), "{id}");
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
    fn a_test_leaves_the_keyboard_where_it_is() {
        crate::trial::out_of_sight("a_test-keys", || unsafe {
            let _own = crate::trial::Settings::new("a_test-keys");
            let window = open(HWND::default(), ("http://localhost:1/hud-a1".into(), String::new(), false)).unwrap();
            let button = item(window, TEST);
            let _ = SetFocus(Some(button));
            for _ in 0..2 {
                SendMessageW(button, BM_CLICK, None, None);
                assert!(GetFocus() == button && text_of(window, RESULT) == tr("Sending..."));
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
        let long = "the server refused it ({0}); it may need an access token";
        for dpi in [96u32, 120, 144, 168, 192] {
            for language in Lang::ALL {
                let look = Look::new_in(dpi, language);
                let refused = language.fill("Not sent: {0}.", &[&language.fill(long, &[&403])]);
                let certificate = language.fill("Not sent: {0}.", &[&language.tr("the server did not answer, or Windows does not trust its certificate")]);
                let texts = [
                    (NOTE, language.tr(ABOUT), 0, true),
                    (ADDRESS_WORDS, language.tr("Address"), 0, false),
                    (TOKEN_WORDS, language.tr("Access token"), 0, false),
                    (TOKEN_NOTE, language.tr(TOKEN_ABOUT), 0, false),
                    (TOKEN_NOTE, language.tr(TOKEN_SHUT), 0, false),
                    (OTHERS, language.tr(OTHERS_TOO), 52, false),
                    (OTHERS_NOTE, language.tr(OTHERS_ABOUT), 0, true),
                    (TEST, language.tr("Send a test"), 12, false),
                    (RESULT, language.tr("Sent. It should be on your phone now."), 0, true),
                    (RESULT, refused.as_str(), 0, true),
                    (RESULT, certificate.as_str(), 0, true),
                ];
                for (id, text, spare, wrap) in texts {
                    let (_, _, w, h) = PARTS.iter().find(|p| p.0 == id).unwrap().1;
                    let (w, h) = (scaled(w - spare, dpi), scaled(h, dpi));
                    let (wide, tall) = unsafe { look.measure(false, text, wrap.then_some(w)) };
                    assert!(wide <= w && tall <= h, "{dpi} {language:?} {text}: {wide}x{tall} in {w}x{h}");
                }
            }
        }
    }

    /// The window gives back what it was given, and Save can be chosen only while something typed differs. The switch
    /// is saved at once, and goes back if Windows refuses it.
    #[test]
    fn the_switch_is_saved_at_once_and_what_is_typed_with_save() {
        let own = crate::trial::Settings::new("phone");
        own.answer(IDCANCEL);
        unsafe {
            let window = open(HWND::default(), ("http://nas:8090/hud-a1".into(), "tk_1".into(), true)).unwrap();
            let lit = || IsWindowEnabled(item(window, SAVE)).as_bool();
            assert_eq!((read(window), others_ticked(window)), (("http://nas:8090/hud-a1".to_string(), "tk_1".to_string()), true));
            assert!(!lit() && text_of(window, CANCEL) == tr("Close"));
            say(window, ADDRESS, "http://nas:8090/hud-a2");
            assert!(lit() && text_of(window, CANCEL) == tr("Cancel") && usable(window).is_some());
            let turn = || SendMessageW(item(window, OTHERS), BM_CLICK, None, None);
            turn();
            turn();
            assert!(phone::others_too() && phone::setting(phone::ADDRESS).is_none(), "the switch alone");
            own.refuse(true);
            turn();
            assert_eq!((others_ticked(window), own.asked()), (true, vec![tr("Windows did not save that setting, so nothing was changed. Please try again.").to_string()]));
            own.refuse(false);
            SendMessageW(window, WM_CLOSE, None, None);
            assert!(IsWindow(Some(window)).as_bool() && own.asked().len() == 1, "asked, and it stays");
            assert!(save(window) && !lit());
            turn();
            SendMessageW(window, WM_CLOSE, None, None);
            assert!(!IsWindow(Some(window)).as_bool() && own.asked().is_empty());
            assert!(!phone::others_too() && phone::setting(phone::ADDRESS).as_deref() == Some("http://nas:8090/hud-a2"));
        }
    }

    /// The saved token is for its own server: with another one in the address, neither a test nor Save has it. It comes back
    /// with its server, and one that the person types is theirs to give to any.
    #[test]
    fn no_other_server_gets_the_saved_token() {
        let _own = crate::trial::Settings::new("token-server");
        unsafe {
            assert!(phone::save("http://nas:8090/hud-a1", "tk_1"));
            let opened = || open(HWND::default(), (phone::setting(phone::ADDRESS).unwrap_or_default(), phone::kept_token().unwrap().unwrap_or_default(), false)).unwrap();
            let window = opened();
            let with = |address: &str| {
                say(window, ADDRESS, address);
                usable(window).and_then(|(_, token)| token)
            };
            assert_eq!(with("http://Nas:8090/another-channel").as_deref(), Some("tk_1"), "the same server");
            for other in ["http://other.example:80/hud-b7", "http://nas/hud-a1", "https://nas:8090/hud-a1", "http://nas.example:8090/hud-a1"] {
                assert_eq!(with(other), None, "{other}");
            }
            // Half an address changes nothing, and with its own server the token is there again.
            say(window, ADDRESS, "http://na");
            assert_eq!((text_of(window, TOKEN).as_str(), with("http://nas:8090/hud-a1").as_deref()), ("", Some("tk_1")));
            assert_eq!(with("http://other.example/hud-b7"), None);
            assert!(save(window) && phone::kept_token() == Ok(None) && phone::setting(phone::ADDRESS).as_deref() == Some("http://other.example/hud-b7"));
            say(window, TOKEN, "tk_2");
            assert_eq!(with("http://third.example/hud-b7").as_deref(), Some("tk_2"), "typed for this one");
            assert!(save(window) && phone::kept_token() == Ok(Some("tk_2".into())));
            // Alerts are switched off, and later on again with another server.
            say(window, ADDRESS, "");
            assert!(save(window));
            SendMessageW(window, WM_CLOSE, None, None);
            let window = opened();
            say(window, ADDRESS, "http://fourth.example/hud-b7");
            assert_eq!(usable(window).and_then(|(_, token)| token), None);
            SendMessageW(window, WM_CLOSE, None, None);
        }
    }

    /// The token goes into the registry locked, one that cannot be opened is asked for again, and what is typed then
    /// takes its place.
    #[test]
    fn the_token_is_kept_locked_and_asked_for_again() {
        let _own = crate::trial::Settings::new("token");
        let kept = || crate::remote::read_long_text(phone::TOKEN).unwrap_or_default();
        unsafe {
            let window = open(HWND::default(), ("http://nas:8090/hud-a1".into(), String::new(), false)).unwrap();
            let lit = || IsWindowEnabled(item(window, SAVE)).as_bool();
            assert!(!lit() && text_of(window, TOKEN_NOTE) == tr(TOKEN_ABOUT));
            say(window, TOKEN, "tk_1");
            assert!(save(window) && !lit());
            assert!(kept().starts_with("locked:") && !kept().contains("tk_1"), "{}", kept());
            assert_eq!(phone::kept_token(), Ok(Some("tk_1".into())));
            SendMessageW(window, WM_CLOSE, None, None);
            // The profile was moved to another computer.
            assert!(crate::remote::save_text(phone::TOKEN, "locked:00112233"));
            assert_eq!(phone::kept_token(), Err(phone::Shut));
            let window = open(HWND::default(), ("http://nas:8090/hud-a1".into(), String::new(), false)).unwrap();
            let lit = || IsWindowEnabled(item(window, SAVE)).as_bool();
            assert!(lit() && !unsaved(window) && text_of(window, TOKEN_NOTE) == tr(TOKEN_SHUT));
            say(window, TOKEN, "tk_2");
            assert!(save(window) && !lit() && text_of(window, TOKEN_NOTE) == tr(TOKEN_ABOUT));
            assert_eq!(phone::kept_token(), Ok(Some("tk_2".into())));
            SendMessageW(window, WM_CLOSE, None, None);
        }
    }
}
