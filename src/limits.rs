//! The window where a person sets, for each computer, how little space on a drive is worth a warning: a part of the
//! drive, an amount, and whether either one is enough or both are needed. It opens over the settings window from the
//! Alerts card, and saves for itself: "or" and "and" at once, the figures with Save.

use crate::drives::Limits;
use crate::lang::tr;
use crate::look::{ask, at_once, control, may_close, mix, name_close, not_saved, register, Look, Palette};
use crate::smooth::rounded;
use std::cell::{Cell, RefCell};
use std::sync::OnceLock;
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::SystemServices::{SS_CENTERIMAGE, SS_LEFT, SS_NOPREFIX};
use windows::Win32::UI::Controls::*;
use windows::Win32::UI::HiDpi::{AdjustWindowRectExForDpi, GetDpiForWindow};
use windows::Win32::UI::Input::KeyboardAndMouse::{EnableWindow, GetFocus, IsWindowEnabled, SetFocus};
use windows::Win32::UI::WindowsAndMessaging::*;

pub const CLASS: PCWSTR = w!("TaskbarSystemHudLimits");
pub const TITLE: &str = texts!("Drive limits");
const ABOUT: &str = texts!("You get a warning when a drive has less free space than this. With \"or\", it has to be below one of the two limits. With \"and\", it has to be below both. Type 0 to leave a limit out.");
const STYLE: WINDOW_STYLE = WINDOW_STYLE(WS_CAPTION.0 | WS_SYSMENU.0 | WS_CLIPCHILDREN.0 | WS_POPUP.0);

const SAVE: usize = IDOK.0 as usize;
const CANCEL: usize = IDCANCEL.0 as usize;
const NOTE: usize = 10;
/// The parts of row k are at these plus k.
const NAME: usize = 100;
const PERCENT: usize = 200;
const SIGN: usize = 300;
const EITHER: usize = 400;
const BOTH: usize = 500;
const ROOM: usize = 600;
const UNIT: usize = 700;

/// The places at 100%. More than nine rows take two columns where the screen is wide enough (`fit`).
const EDGE: i32 = 20;
const COLUMN: i32 = 424;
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
    /// Each row as it is saved: Save is greyed while the window holds the same.
    saved: RefCell<Vec<Limits>>,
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

/// The columns and the scale to draw at, so that all of it is on a screen with this much room: in one column on one
/// stood upright, and smaller than the screen's own scale only where neither way fits.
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

/// A part's place at 100%; a box's is that of its frame.
fn place(id: usize, rows: usize, columns: i32) -> Area {
    let (wide, high) = inside(rows, columns);
    match id {
        NOTE => (EDGE, 14, wide - 2 * EDGE, 56),
        SAVE => (wide - EDGE - 186, high - 44, 88, 32),
        CANCEL => (wide - EDGE - 88, high - 44, 88, 32),
        _ => {
            let k = id % 100;
            let deep = deep(rows, columns);
            let x = EDGE + 16 + (k / deep) as i32 * (COLUMN + GAP);
            let y = TOP + (k % deep) as i32 * ROW;
            let (at, w) = match id - k {
                NAME => (0, 150),
                PERCENT => (156, 48),
                SIGN => (210, 18),
                EITHER => (236, 52),
                BOTH => (288, 52),
                ROOM => (348, 48),
                _ => (402, 22),
            };
            (x + at, y, w, 28)
        }
    }
}

/// Every part, in the order Tab goes through them.
fn parts(rows: usize) -> Vec<usize> {
    let each = (0..rows).flat_map(|k| [NAME, PERCENT, SIGN, EITHER, BOTH, ROOM, UNIT].map(|p| p + k));
    [NOTE].into_iter().chain(each).chain([SAVE, CANCEL]).collect()
}

fn is_box(id: usize) -> bool {
    matches!(id - id % 100, PERCENT | ROOM)
}

unsafe fn item(window: HWND, id: usize) -> HWND {
    GetDlgItem(Some(window), id as i32).unwrap_or_default()
}

unsafe fn state<'a>(window: HWND) -> Option<&'a State> {
    (GetWindowLongPtrW(window, GWLP_USERDATA) as *const State).as_ref()
}

/// A row's figures as typed; an empty box counts as 0.
unsafe fn read(window: HWND, k: usize) -> Limits {
    let number = |id: usize| {
        let mut text = [0u16; 16];
        let length = GetWindowTextW(item(window, id), &mut text) as usize;
        String::from_utf16_lossy(&text[..length]).trim().parse().unwrap_or(0)
    };
    let both = SendMessageW(item(window, BOTH + k), BM_GETCHECK, None, None).0 == 1;
    Limits { percent: number(PERCENT + k), gb: number(ROOM + k), both }
}

/// The computers that a choice can be made for: this one, by an empty address, and each in the list by its own.
pub fn computers() -> Vec<String> {
    let mut rows = vec![String::new()];
    for wanted in crate::remote::saved() {
        let address = wanted.address.trim().to_string();
        if crate::remote::parse(&address).is_some() && !rows.contains(&address) {
            rows.push(address);
        }
    }
    rows
}

/// Opens it over the settings window, which waits until it is closed.
pub fn show(parent: HWND) {
    let saved = crate::drives::saved_limits();
    let rows: Vec<(String, Limits)> = computers().into_iter().map(|a| (a.clone(), crate::drives::limits_of(&saved, &a))).collect();
    unsafe {
        if let Some(window) = open(parent, &rows) {
            wait_over(parent, window);
        }
    }
}

/// Shows a window over the settings window, which waits until it is closed.
pub unsafe fn wait_over(parent: HWND, window: HWND) {
    let _ = EnableWindow(parent, false);
    // A test opens windows without showing them.
    let _ = ShowWindow(window, if cfg!(test) { SW_HIDE } else { SW_SHOW });
    let mut msg = MSG::default();
    while IsWindow(Some(window)).as_bool() {
        if GetMessageW(&mut msg, None, 0, 0).0 <= 0 {
            // The program is closing: the settings window's own loop has to hear of it too.
            PostQuitMessage(msg.wParam.0 as i32);
            break;
        }
        if !IsDialogMessageW(window, &msg).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    let _ = EnableWindow(parent, true);
}

/// Makes the window, in the middle of its owner, not yet shown.
pub unsafe fn open(parent: HWND, rows: &[(String, Limits)]) -> Option<HWND> {
    static INSTANCE: OnceLock<Option<isize>> = OnceLock::new();
    let instance = (*INSTANCE.get_or_init(|| register(CLASS, Some(on_message), IDC_ARROW).map(|i| i.0 as isize)))?;
    let made = CreateWindowExW(
        WS_EX_CONTROLPARENT | WS_EX_DLGMODALFRAME,
        CLASS,
        &HSTRING::from(tr(TITLE)),
        STYLE,
        0,
        0,
        0,
        0,
        (!parent.is_invalid()).then_some(parent),
        None,
        Some(HINSTANCE(instance as *mut _)),
        None,
    );
    let window = made.ok()?;
    // Begins on the owner's screen, so that it takes that screen's scale.
    let mut over = RECT::default();
    if !parent.is_invalid() {
        let _ = GetWindowRect(parent, &mut over);
        let _ = SetWindowPos(window, None, over.left, over.top, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
    }
    let look = Look::new(GetDpiForWindow(window));
    look.title_bar(window);
    for id in parts(rows.len()) {
        let (group, stop) = (WS_GROUP.0 as i32, WS_TABSTOP.0 as i32);
        let words = (SS_LEFT.0 | SS_NOPREFIX.0) as i32 | group;
        let limits = rows.get(id % 100).map(|r| r.1).unwrap_or_default();
        let (class, style, text) = match id {
            NOTE => (w!("STATIC"), words, tr(ABOUT).to_string()),
            SAVE => (w!("BUTTON"), BS_DEFPUSHBUTTON | stop | group, tr("Save").to_string()),
            CANCEL => (w!("BUTTON"), BS_PUSHBUTTON | stop | group, tr("Cancel").to_string()),
            _ => match id - id % 100 {
                NAME => {
                    let address = &rows[id % 100].0;
                    let name = if address.is_empty() { tr("This computer").to_string() } else { address.clone() };
                    (w!("STATIC"), words | (SS_CENTERIMAGE.0 | windows::Win32::System::SystemServices::SS_ENDELLIPSIS.0) as i32, name)
                }
                PERCENT => (w!("EDIT"), ES_NUMBER | ES_CENTER | stop | group, limits.percent.to_string()),
                SIGN => (w!("STATIC"), words | SS_CENTERIMAGE.0 as i32, "%".to_string()),
                EITHER => (w!("BUTTON"), BS_AUTORADIOBUTTON | BS_PUSHLIKE | stop | group, tr("or").to_string()),
                BOTH => (w!("BUTTON"), BS_AUTORADIOBUTTON | BS_PUSHLIKE, tr("and").to_string()),
                ROOM => (w!("EDIT"), ES_NUMBER | ES_CENTER | stop | group, limits.gb.to_string()),
                _ => (w!("STATIC"), words | SS_CENTERIMAGE.0 as i32, "GB".to_string()),
            },
        };
        let made = control(window, class, &text, style, id, &look).ok()?;
        match id - id % 100 {
            PERCENT => drop(SendMessageW(made, EM_LIMITTEXT, Some(WPARAM(2)), None)),
            ROOM => drop(SendMessageW(made, EM_LIMITTEXT, Some(WPARAM(4)), None)),
            EITHER => drop(SendMessageW(made, BM_SETCHECK, Some(WPARAM(!limits.both as usize)), None)),
            BOTH => drop(SendMessageW(made, BM_SETCHECK, Some(WPARAM(limits.both as usize)), None)),
            _ => {}
        }
    }
    let state = State { look: RefCell::new(look), columns: Cell::new(1), rows: rows.iter().map(|r| r.0.clone()).collect(), saved: RefCell::new(rows.iter().map(|r| r.1).collect()) };
    SetWindowLongPtrW(window, GWLP_USERDATA, Box::into_raw(Box::new(state)) as isize);
    arrange(window, over);
    can_save(window);
    let _ = SetFocus(Some(item(window, PERCENT)));
    Some(window)
}

/// Gives the window its size, in the middle of `over` and on its screen, and every part its place and its font.
unsafe fn arrange(window: HWND, over: RECT) {
    let Some(state) = state(window) else { return };
    let dpi = GetDpiForWindow(window).max(96);
    let rows = state.rows.len();
    let mut screen = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    let _ = GetMonitorInfoW(MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST), &mut screen);
    let room = screen.rcWork;
    let (columns, drawn) = fit(rows, (room.right - room.left, room.bottom - room.top), dpi);
    state.columns.set(columns);
    let old = state.look.replace(Look::new(drawn));
    let moves: Vec<(usize, i32, i32, i32, i32, HFONT)> = {
        let look = state.look.borrow();
        let each = parts(rows).into_iter().map(|id| {
            let (x, y, w, h) = place(id, rows, columns);
            let (x, y, w, h) = if is_box(id) { (x + 4, y + 5, w - 8, 18) } else { (x, y, w, h) };
            (id, look.px(x), look.px(y), look.px(w), look.px(h), look.text)
        });
        each.collect()
    };
    for (id, x, y, w, h, font) in moves {
        SendMessageW(item(window, id), WM_SETFONT, Some(WPARAM(font.0 as usize)), Some(LPARAM(1)));
        let _ = SetWindowPos(item(window, id), None, x, y, w, h, SWP_NOZORDER | SWP_NOACTIVATE);
    }
    drop(old);
    let (w, h) = outer(rows, columns, drawn, dpi);
    let x = ((over.left + over.right - w) / 2).min(room.right - w).max(room.left);
    let y = ((over.top + over.bottom - h) / 2).min(room.bottom - h).max(room.top);
    let _ = SetWindowPos(window, None, x, y, w, h, SWP_NOZORDER | SWP_NOACTIVATE);
}

fn scaled(v: i32, dpi: u32) -> i32 {
    (v as f32 * dpi as f32 / 96.0).round() as i32
}

unsafe fn unsaved(window: HWND) -> bool {
    state(window).is_some_and(|s| s.saved.borrow().iter().enumerate().any(|(k, saved)| read(window, k) != *saved))
}

unsafe fn save_all(state: &State, rows: &[Limits]) -> bool {
    let all: Vec<(String, Limits)> = state.rows.iter().cloned().zip(rows.iter().copied()).collect();
    crate::drives::save_limits(&all)
}

/// Saves the "or" or "and" just chosen on row k. Beside figures that are not saved yet it waits with them for Save.
unsafe fn chose(window: HWND, k: usize) {
    let Some(state) = state(window) else { return };
    let (now, before) = (read(window, k), state.saved.borrow()[k]);
    if now.both != before.both && (now.percent, now.gb) == (before.percent, before.gb) {
        let mut rows = state.saved.borrow().clone();
        rows[k] = now;
        if save_all(state, &rows) {
            *state.saved.borrow_mut() = rows;
            crate::tell_meters();
        } else {
            for (id, on) in [(EITHER, !before.both), (BOTH, before.both)] {
                SendMessageW(item(window, id + k), BM_SETCHECK, Some(WPARAM(on as usize)), None);
            }
            not_saved(window);
        }
    }
    can_save(window);
}

/// Save is greyed while the window holds what is saved, and the button beside it says Close then.
unsafe fn can_save(window: HWND) {
    let changed = unsaved(window);
    name_close(item(window, CANCEL), changed);
    let save = item(window, SAVE);
    if IsWindowEnabled(save).as_bool() != changed {
        let _ = EnableWindow(save, changed);
        let _ = InvalidateRect(Some(save), None, true);
    }
}

/// Saves the whole window, and says whether it did.
unsafe fn save(window: HWND) -> bool {
    let Some(state) = state(window) else { return true };
    let rows: Vec<Limits> = (0..state.rows.len()).map(|k| read(window, k)).collect();
    if !save_all(state, &rows) {
        ask(window, tr("Windows did not save every setting. Please try again."), MB_ICONWARNING);
        return false;
    }
    crate::tell_meters();
    now_saved(window);
    true
}

/// The window stays open, as the settings window does, with Save greyed until something changes again.
unsafe fn now_saved(window: HWND) {
    let Some(state) = state(window) else { return };
    let held = (0..state.rows.len()).map(|k| read(window, k)).collect();
    *state.saved.borrow_mut() = held;
    let _ = SetFocus(Some(item(window, CANCEL)));
    can_save(window);
}

/// The window under this one is let go first, so that it comes forward and not another program's.
pub unsafe fn close(window: HWND) {
    if let Ok(parent) = GetWindow(window, GW_OWNER) {
        let _ = EnableWindow(parent, true);
    }
    let _ = DestroyWindow(window);
}

/// The box for the percentage of the first row, for the test of the settings window.
#[cfg(test)]
pub unsafe fn first_figure(window: HWND) -> HWND {
    item(window, PERCENT)
}

/// The boxes that open over the settings window, or over each other.
const BOXES: [PCWSTR; 5] = [CLASS, crate::warn_box::CLASS, crate::phone_box::CLASS, crate::watched_box::CLASS, crate::unplugged_box::CLASS];

/// The box that is open over this window, if there is one.
unsafe fn over(window: HWND) -> Option<HWND> {
    BOXES.into_iter().find_map(|class| {
        let mut last = None;
        while let Ok(found) = FindWindowExW(None, last, class, None) {
            if GetWindow(found, GW_OWNER).is_ok_and(|owner| owner == window) {
                return Some(found);
            }
            last = Some(found);
        }
        None
    })
}

/// Closes the boxes over a window that is told to close, the last one first. Each asks for itself what becomes of what was typed in it,
/// which would go with the window under it. False if one stays, or has a question open that waits for its answer.
pub unsafe fn close_over(window: HWND) -> bool {
    while let Some(over) = over(window) {
        if !close_over(over) || !IsWindowEnabled(over).as_bool() {
            return false;
        }
        SendMessageW(over, WM_CLOSE, None, None);
        if IsWindow(Some(over)).as_bool() {
            return false;
        }
    }
    true
}

unsafe fn paint_back(window: HWND, dc: HDC, state: &State) {
    let look = state.look.borrow();
    let p = &look.palette;
    let mut all = RECT::default();
    let _ = GetClientRect(window, &mut all);
    FillRect(dc, &all, look.page);
    let px = |(x, y, w, h): Area| RECT { left: look.px(x), top: look.px(y), right: look.px(x + w), bottom: look.px(y + h) };
    let (rows, columns) = (state.rows.len(), state.columns.get());
    rounded(dc, px(card(rows, columns)), p.paper, Some((if p.dark { p.grid } else { mix(p.grid, p.edge, 0.3) }, 1)), look.px(12));
    let focus = GetFocus();
    for id in parts(rows).into_iter().filter(|id| is_box(*id)) {
        let lit = !focus.is_invalid() && focus == item(window, id);
        rounded(dc, px(place(id, rows, columns)), p.paper, Some(if lit { (p.accent, look.px(2)) } else { (p.edge, 1) }), look.px(8));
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
                    (id, EN_CHANGE) if is_box(id) => can_save(window),
                    (id, BN_CLICKED) if matches!(id - id % 100, EITHER | BOTH) => chose(window, id % 100),
                    (id, EN_SETFOCUS | EN_KILLFOCUS) if is_box(id) => {
                        let look = state.look.borrow();
                        let (x, y, w, h) = place(id, state.rows.len(), state.columns.get());
                        let r = RECT { left: look.px(x - 2), top: look.px(y - 2), right: look.px(x + w + 2), bottom: look.px(y + h + 2) };
                        let _ = InvalidateRect(Some(window), Some(&r), true);
                    }
                    _ => {}
                }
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
                let note = GetDlgCtrlID(HWND(lp.0 as *mut _)) as usize == NOTE;
                return state.look.borrow().color_of(HDC(wp.0 as *mut _), note, !note);
            }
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
                if *id >= NAME {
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

    /// The whole window is on the screen, at the screen's own scale wherever that can be, and never below
    /// three quarters of it.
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
        for dpi in [96u32, 120, 144, 168, 192] {
            for language in Lang::ALL {
                let look = Look::new_in(dpi, language);
                let room = |id| (scaled(place(id, 1, 1).2, dpi), scaled(place(id, 1, 1).3, dpi));
                for (text, id, spare, wrap) in
                    [(ABOUT, NOTE, 0, true), ("This computer", NAME, 0, false), ("or", EITHER, 8, false), ("and", BOTH, 8, false), ("Save", SAVE, 12, false), ("Cancel", CANCEL, 12, false), ("Close", CANCEL, 12, false)]
                {
                    let (w, h) = room(id);
                    let (wide, tall) = unsafe { look.measure(false, language.tr(text), wrap.then_some(w)) };
                    assert!(wide <= w - spare && tall <= h, "{dpi} {language:?} {text}: {wide}x{tall} in {w}x{h}");
                }
            }
        }
    }

    /// The figures read back from a real window as they were put in, with no setting read or written.
    #[test]
    fn the_window_holds_what_it_was_given() {
        let given = [
            (String::new(), Limits::default()),
            ("100.64.0.5:8770".to_string(), Limits { percent: 5, gb: 2000, both: true }),
            ("nas:8770".to_string(), Limits { percent: 0, gb: 40, both: false }),
        ];
        unsafe {
            let window = open(HWND::default(), &given).unwrap();
            for (k, (_, limits)) in given.iter().enumerate() {
                assert_eq!(read(window, k), *limits);
            }
            let _ = SetWindowTextW(item(window, ROOM), w!(""));
            assert_eq!(read(window, 0).gb, 0);
            let _ = DestroyWindow(window);
            // It opens a second time.
            let again = open(HWND::default(), &given[..1]).unwrap();
            let _ = DestroyWindow(again);
        }
    }

    /// "or" and "and" are saved at once where the figures beside them are saved, and go back if Windows refuses.
    /// Save can be chosen only while something else differs, and saving leaves the window open.
    #[test]
    fn a_choice_is_saved_at_once_and_figures_with_save() {
        let own = crate::trial::Settings::new("limits");
        own.answer(IDCANCEL);
        let given = [(String::new(), Limits::default()), ("nas:8770".to_string(), Limits { percent: 5, gb: 40, both: false })];
        unsafe {
            let window = open(HWND::default(), &given).unwrap();
            let lit = || IsWindowEnabled(item(window, SAVE)).as_bool();
            assert!(!lit());
            let _ = SetWindowTextW(item(window, PERCENT + 1), w!("7"));
            assert!(lit());
            // Put back as it was.
            let _ = SetWindowTextW(item(window, PERCENT + 1), w!("5"));
            assert!(!lit());
            let click = |id: usize| SendMessageW(item(window, id), BM_CLICK, None, None);
            let held = |k: usize| crate::drives::limits_of(&crate::drives::saved_limits(), &given[k].0);
            click(BOTH);
            assert!(held(0).both && !lit());
            own.refuse(true);
            click(EITHER);
            assert!(read(window, 0).both && held(0).both && !lit() && own.asked().len() == 1, "refused, so back as it was");
            own.refuse(false);
            // Beside a figure that is not saved yet it waits.
            let _ = SetWindowTextW(item(window, PERCENT + 1), w!("9"));
            click(BOTH + 1);
            assert!(lit() && held(1) == given[1].1);
            SendMessageW(window, WM_CLOSE, None, None);
            assert!(IsWindow(Some(window)).as_bool() && own.asked().len() == 1, "asked, and it stays");
            assert!(save(window) && !lit() && held(1) == Limits { percent: 9, gb: 40, both: true } && held(0).both);
            SendMessageW(window, WM_CLOSE, None, None);
            assert!(!IsWindow(Some(window)).as_bool() && own.asked().is_empty());
        }
    }
}
