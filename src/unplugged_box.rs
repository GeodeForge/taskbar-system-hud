//! The window where a person chooses, for each computer, whether it is told that it is unplugged (warn.rs): a laptop that
//! hardly ever is, yes, and a tablet that is carried around, no. It opens over the list of the kinds of warning, from the
//! line of that kind, and each switch is saved at once. It is made as the window of the drive limits is (limits.rs).

use crate::lang::tr;
use crate::limits::{close, wait_over};
use crate::look::{at_once, control, dpi_of, let_go, mix, not_saved, register, AtWork, Look, Palette};
use crate::smooth::rounded;
use std::cell::{Cell, RefCell};
use std::sync::OnceLock;
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::SystemServices::{SS_LEFT, SS_NOPREFIX};
use windows::Win32::UI::Controls::*;
use windows::Win32::UI::HiDpi::AdjustWindowRectExForDpi;
use windows::Win32::UI::Input::KeyboardAndMouse::SetFocus;
use windows::Win32::UI::WindowsAndMessaging::*;

pub const CLASS: PCWSTR = w!("TaskbarSystemHudUnplugged");
/// The button on the line of that kind, and the window's title, which is that line's own words.
pub const LINK: &str = "Computers";
const TITLE: &str = "A laptop is unplugged";
const ABOUT: &str = texts!("Choose the computers that give you a notice, and an alert on your phone, when they are unplugged. This does not change the warning about a low battery.");
const STYLE: WINDOW_STYLE = WINDOW_STYLE(WS_CAPTION.0 | WS_SYSMENU.0 | WS_CLIPCHILDREN.0 | WS_POPUP.0);

const CLOSE: usize = IDCANCEL.0 as usize;
const NOTE: usize = 10;
/// The switch of row k is at this plus k.
const TICK: usize = 100;

/// The places at 100%. More than nine rows take two columns where the screen is wide enough (`fit`).
const EDGE: i32 = 20;
const COLUMN: i32 = 372;
const GAP: i32 = 24;
const IN_COLUMN: usize = 9;
const TOP: i32 = 84;
const ROW: i32 = 34;

type Area = (i32, i32, i32, i32);

struct State {
    look: RefCell<Look>,
    columns: Cell<i32>,
    /// The addresses of the computers, each on its row; nothing for this one.
    rows: Vec<String>,
}

/// How many rows a column holds.
fn deep(rows: usize, columns: i32) -> usize {
    if columns > 1 { IN_COLUMN } else { rows }
}

/// The window's inside at 100%.
fn inside(rows: usize, columns: i32) -> (i32, i32) {
    (2 * EDGE + 2 * 16 + columns * COLUMN + (columns - 1) * GAP, TOP + deep(rows, columns) as i32 * ROW + 18 + 52)
}

/// The window's outer size, with its content drawn at one scale on a screen at another.
fn outer(rows: usize, columns: i32, drawn: u32, dpi: u32) -> (i32, i32) {
    let (w, h) = inside(rows, columns);
    let mut r = RECT { left: 0, top: 0, right: scaled(w, drawn), bottom: scaled(h, drawn) };
    let _ = unsafe { AdjustWindowRectExForDpi(&mut r, STYLE, false, WS_EX_DLGMODALFRAME, dpi) };
    (r.right - r.left, r.bottom - r.top)
}

/// The columns and the scale to draw at, so that all of it is on a screen with this much room, as in limits.rs.
fn fit(rows: usize, room: (i32, i32), dpi: u32) -> (i32, u32) {
    let ways: &[i32] = if rows > IN_COLUMN { &[2, 1] } else { &[1] };
    let mut best = (ways[0], 48);
    for columns in ways {
        let fits = |drawn: &u32| {
            let (w, h) = outer(rows, *columns, *drawn, dpi);
            w <= room.0 && h <= room.1
        };
        if let Some(drawn) = (48..=dpi).rev().find(fits).filter(|d| *d > best.1) {
            best = (*columns, drawn);
        }
    }
    best
}

/// The card behind the rows.
fn card(rows: usize, columns: i32) -> Area {
    (EDGE, TOP - 10, inside(rows, columns).0 - 2 * EDGE, deep(rows, columns) as i32 * ROW + 14)
}

/// A part's place at 100%.
fn place(id: usize, rows: usize, columns: i32) -> Area {
    let (wide, high) = inside(rows, columns);
    match id {
        NOTE => (EDGE, 14, wide - 2 * EDGE, 56),
        CLOSE => (wide - EDGE - 88, high - 44, 88, 32),
        _ => {
            let (k, deep) = (id - TICK, deep(rows, columns));
            (EDGE + 16 + (k / deep) as i32 * (COLUMN + GAP), TOP + (k % deep) as i32 * ROW, COLUMN, 28)
        }
    }
}

/// Every part, in the order Tab goes through them.
fn parts(rows: usize) -> Vec<usize> {
    [NOTE].into_iter().chain((0..rows).map(|k| TICK + k)).chain([CLOSE]).collect()
}

fn scaled(v: i32, dpi: u32) -> i32 {
    (v as f32 * dpi as f32 / 96.0).round() as i32
}

unsafe fn item(window: HWND, id: usize) -> HWND {
    GetDlgItem(Some(window), id as i32).unwrap_or_default()
}

unsafe fn state<'a>(window: HWND) -> Option<&'a State> {
    (GetWindowLongPtrW(window, GWLP_USERDATA) as *const State).as_ref()
}

unsafe fn ticked(window: HWND, k: usize) -> bool {
    SendMessageW(item(window, TICK + k), BM_GETCHECK, None, None).0 == 1
}

/// Opens it over the list of the kinds, which waits until it is closed.
pub fn show(parent: HWND) {
    let saved = crate::warn::saved_unplugged();
    let rows: Vec<(String, bool)> = crate::limits::computers().into_iter().map(|a| (a.clone(), crate::warn::unplugged_of(&saved, &a))).collect();
    unsafe {
        if let Some(window) = open(parent, &rows) {
            wait_over(parent, window);
        }
    }
}

/// Makes the window, in the middle of its owner, not yet shown. Each row is a computer's address, nothing for this one, and
/// whether it is told.
pub unsafe fn open(parent: HWND, rows: &[(String, bool)]) -> Option<HWND> {
    static INSTANCE: OnceLock<Option<isize>> = OnceLock::new();
    let instance = (*INSTANCE.get_or_init(|| register(CLASS, Some(on_message), IDC_ARROW).map(|i| i.0 as isize)))?;
    let owner = (!parent.is_invalid()).then_some(parent);
    let program = HINSTANCE(instance as *mut _);
    let window = CreateWindowExW(WS_EX_CONTROLPARENT | WS_EX_DLGMODALFRAME, CLASS, &HSTRING::from(tr(TITLE)), STYLE, 0, 0, 0, 0, owner, None, Some(program), None).ok()?;
    // Begins on the owner's screen, so that it takes that screen's scale.
    let mut over = RECT::default();
    if !parent.is_invalid() {
        let _ = GetWindowRect(parent, &mut over);
        let _ = SetWindowPos(window, None, over.left, over.top, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
    }
    let look = Look::new(dpi_of(window));
    look.title_bar(window);
    for id in parts(rows.len()) {
        let (group, stop) = (WS_GROUP.0 as i32, WS_TABSTOP.0 as i32);
        let (class, style, text) = match id {
            NOTE => (w!("STATIC"), (SS_LEFT.0 | SS_NOPREFIX.0) as i32 | group, tr(ABOUT)),
            CLOSE => (w!("BUTTON"), BS_DEFPUSHBUTTON | stop | group, tr("Close")),
            _ => (w!("BUTTON"), BS_AUTOCHECKBOX | stop | group, Some(rows[id - TICK].0.as_str()).filter(|a| !a.is_empty()).unwrap_or(tr("This computer"))),
        };
        let made = control(window, class, text, style, id, &look).ok()?;
        if id >= TICK {
            SendMessageW(made, BM_SETCHECK, Some(WPARAM(rows[id - TICK].1 as usize)), None);
        }
    }
    let state = State { look: RefCell::new(look), columns: Cell::new(1), rows: rows.iter().map(|r| r.0.clone()).collect() };
    SetWindowLongPtrW(window, GWLP_USERDATA, Box::into_raw(Box::new(state)) as isize);
    arrange(window, over);
    let _ = SetFocus(Some(item(window, TICK)));
    Some(window)
}

/// Gives the window its size, in the middle of `over` and on its screen, and every part its place and its font.
unsafe fn arrange(window: HWND, over: RECT) {
    let Some(state) = state(window) else { return };
    let dpi = dpi_of(window);
    let rows = state.rows.len();
    let mut screen = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    let _ = GetMonitorInfoW(MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST), &mut screen);
    let room = screen.rcWork;
    let (columns, drawn) = fit(rows, (room.right - room.left, room.bottom - room.top), dpi);
    state.columns.set(columns);
    let old = state.look.replace(Look::new(drawn));
    let font = state.look.borrow().text;
    for id in parts(rows) {
        let (x, y, w, h) = place(id, rows, columns);
        SendMessageW(item(window, id), WM_SETFONT, Some(WPARAM(font.0 as usize)), Some(LPARAM(1)));
        let _ = SetWindowPos(item(window, id), None, scaled(x, drawn), scaled(y, drawn), scaled(w, drawn), scaled(h, drawn), SWP_NOZORDER | SWP_NOACTIVATE);
    }
    drop(old);
    let (w, h) = outer(rows, columns, drawn, dpi);
    let x = ((over.left + over.right - w) / 2).min(room.right - w).max(room.left);
    let y = ((over.top + over.bottom - h) / 2).min(room.bottom - h).max(room.top);
    let _ = SetWindowPos(window, None, x, y, w, h, SWP_NOZORDER | SWP_NOACTIVATE);
}

/// Saves the switch that was just changed, with all the others as they stand. If Windows refuses, it goes back. Only the
/// computers in the window are saved, so one that is not listed any more is let go.
unsafe fn switched(window: HWND, k: usize) {
    let Some(state) = state(window) else { return };
    let all: Vec<(String, bool)> = state.rows.iter().enumerate().map(|(k, address)| (address.clone(), ticked(window, k))).collect();
    if !crate::warn::save_unplugged(&all) {
        SendMessageW(item(window, TICK + k), BM_SETCHECK, Some(WPARAM(!all[k].1 as usize)), None);
        not_saved(window);
    }
}

unsafe fn paint_back(window: HWND, dc: HDC, state: &State) {
    let look = state.look.borrow();
    let p = &look.palette;
    let mut all = RECT::default();
    let _ = GetClientRect(window, &mut all);
    FillRect(dc, &all, look.page);
    let (x, y, w, h) = card(state.rows.len(), state.columns.get());
    let area = RECT { left: look.px(x), top: look.px(y), right: look.px(x + w), bottom: look.px(y + h) };
    rounded(dc, area, p.paper, Some((if p.dark { p.grid } else { mix(p.grid, p.edge, 0.3) }, 1)), look.px(12));
}

extern "system" fn on_message(window: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let _at_work = AtWork::on(window);
    unsafe {
        let Some(state) = state(window) else { return DefWindowProcW(window, msg, wp, lp) };
        match msg {
            WM_COMMAND => {
                match (wp.0 & 0xffff, (wp.0 >> 16) as u32) {
                    (CLOSE, BN_CLICKED) => close(window),
                    (id, BN_CLICKED) if id >= TICK && id - TICK < state.rows.len() => switched(window, id - TICK),
                    _ => {}
                }
                return LRESULT(0);
            }
            DM_GETDEFID => return LRESULT((DC_HASDEFID << 16) as isize | CLOSE as isize),
            WM_CLOSE => {
                close(window);
                return LRESULT(0);
            }
            WM_NOTIFY => {
                let header = &*(lp.0 as *const NMHDR);
                if header.code == NM_CUSTOMDRAW {
                    let look = state.look.borrow();
                    let ground = if header.idFrom == CLOSE { look.page } else { look.field };
                    return look.draw_button_as(&*(lp.0 as *const NMCUSTOMDRAW), true, ground);
                }
            }
            WM_CTLCOLORSTATIC => return state.look.borrow().color_of(HDC(wp.0 as *mut _), true, false),
            WM_ERASEBKGND => {
                at_once(HDC(wp.0 as *mut _), |dc| paint_back(window, dc, state));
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lang::Lang;

    /// With one computer, with nine and with all seventeen, in one column and in two: nothing overlaps and all of it is
    /// inside.
    #[test]
    fn the_parts_fit() {
        for (rows, columns) in [(1, 1), (4, 1), (9, 1), (10, 1), (10, 2), (17, 1), (17, 2)] {
            let (wide, high) = inside(rows, columns);
            let all: Vec<(usize, Area)> = parts(rows).into_iter().map(|id| (id, place(id, rows, columns))).collect();
            let card = card(rows, columns);
            for (i, (id, a)) in all.iter().enumerate() {
                assert!(a.0 >= 0 && a.1 >= 0 && a.0 + a.2 <= wide && a.1 + a.3 <= high, "{id} of {rows}");
                if *id >= TICK {
                    assert!(a.0 >= card.0 + 8 && a.0 + a.2 <= card.0 + card.2 - 8 && a.1 >= card.1 + 8 && a.1 + a.3 <= card.1 + card.3 - 4, "{id} of {rows}");
                } else {
                    assert!(a.1 + a.3 <= card.1 || a.1 >= card.1 + card.3, "{id} of {rows} on the card");
                }
                for (other, b) in &all[i + 1..] {
                    assert!(a.0 + a.2 <= b.0 || b.0 + b.2 <= a.0 || a.1 + a.3 <= b.1 || b.1 + b.3 <= a.1, "{id} and {other} of {rows}");
                }
            }
        }
    }

    /// The whole window is on the screen, at the screen's own scale wherever that can be, and never below three quarters of
    /// it, as the drive limits are.
    #[test]
    fn it_fits_common_screens() {
        let screens = [(1920, 1080, 96), (1366, 768, 120), (1920, 1080, 144), (1080, 1920, 120), (1080, 1920, 144), (1200, 1920, 144), (1440, 2560, 192), (1280, 720, 144), (1366, 768, 144), (1600, 900, 192)];
        for (wide, high, dpi) in screens {
            let room = (wide, high - scaled(48, dpi));
            for rows in [1, 9, 10, 17] {
                let (columns, drawn) = fit(rows, room, dpi);
                let (w, h) = outer(rows, columns, drawn, dpi);
                assert!(w <= room.0 && h <= room.1, "{rows} on {wide}x{high} at {dpi}: {w}x{h}");
                assert!(drawn * 4 >= dpi * 3, "{rows} on {wide}x{high} at {dpi}: drawn at {drawn}");
                let small = matches!((wide, dpi), (1280, 144) | (1366, 144) | (1600, 192));
                assert!(drawn == dpi || small, "{rows} on {wide}x{high} at {dpi}: drawn at {drawn}");
            }
        }
    }

    #[test]
    fn every_language_fits() {
        let mut wrong = Vec::new();
        for dpi in [96u32, 120, 144, 168, 192] {
            for language in Lang::ALL {
                let look = Look::new_in(dpi, language);
                // The longest address in numbers, beside the words.
                for (text, id, spare, wrap) in [(language.tr(ABOUT), NOTE, 0, true), (language.tr("This computer"), TICK, 52, false), ("[fd7a:115c:a1e0:ab12:1234:cd56:7890:b123]:8770", TICK, 52, false), (language.tr("Close"), CLOSE, 12, false)] {
                    let (_, _, w, h) = place(id, 1, 1);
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

    /// The window has a switch for this computer and one for each in the list, each saved at once and by its address. One
    /// goes back if Windows refuses, and a computer that is not in the list any more is let go.
    #[test]
    fn a_switch_is_saved_at_once() {
        let own = crate::trial::Settings::new("unplugged window");
        assert!(crate::limits::computers() == [""] && !crate::warn::unplugged_of(&crate::warn::saved_unplugged(), ""), "nothing is saved yet");
        assert!(crate::warn::save_unplugged(&["", "gone:8770", "tablet:8770"].map(|a| (a.to_string(), false))));
        let mut list: [crate::remote::Wanted; crate::remote::MOST] = Default::default();
        for (wanted, address) in list.iter_mut().zip(["nas:8770", "", "tablet:8770", "nas:8770"]) {
            wanted.address = address.into();
        }
        assert!(crate::remote::save(&list));
        assert_eq!(crate::limits::computers(), ["", "nas:8770", "tablet:8770"]);
        let saved = crate::warn::saved_unplugged();
        let rows: Vec<(String, bool)> = crate::limits::computers().into_iter().map(|a| (a.clone(), crate::warn::unplugged_of(&saved, &a))).collect();
        let held = || ["", "nas:8770", "tablet:8770", "gone:8770"].map(|a| crate::warn::unplugged_of(&crate::warn::saved_unplugged(), a));
        unsafe {
            let window = open(HWND::default(), &rows).unwrap();
            let shown = || [0, 1, 2].map(|k| ticked(window, k));
            let click = |k: usize| SendMessageW(item(window, TICK + k), BM_CLICK, None, None);
            assert_eq!((shown(), held()), ([false, true, false], [false, true, false, false]), "this computer is off until it is asked for");
            let mut name = [0u16; 64];
            let length = GetWindowTextW(item(window, TICK), &mut name) as usize;
            assert_eq!(String::from_utf16_lossy(&name[..length]), tr("This computer"));
            click(2);
            assert_eq!((shown(), held()), ([false, true, true], [false, true, true, true]));
            click(0);
            assert_eq!((shown(), held()), ([true, true, true], [true; 4]), "all on, and this computer stays on");
            click(0);
            assert_eq!((shown(), held()), ([false, true, true], [false, true, true, true]));
            own.refuse(true);
            click(1);
            assert!(shown() == [false, true, true] && held() == [false, true, true, true] && own.asked().len() == 1, "refused, so back as it was");
            own.refuse(false);
            SendMessageW(window, WM_CLOSE, None, None);
            assert!(!IsWindow(Some(window)).as_bool() && own.asked().is_empty());
            // Esc and Enter come as Close.
            let again = open(HWND::default(), &rows[..1]).unwrap();
            assert_eq!(SendMessageW(again, DM_GETDEFID, None, None).0 & 0xffff, CLOSE as isize);
            SendMessageW(again, WM_COMMAND, Some(WPARAM(CLOSE)), None);
            assert!(!IsWindow(Some(again)).as_bool());
        }
    }
}
