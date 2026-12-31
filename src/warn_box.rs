//! The list of the kinds of warning (warn.rs): a tick for each, saved at once, and beside those that wait for a figure
//! its box, saved with Save. It opens over the settings window from the Alerts card. A drive's
//! figures have a window of their own (limits.rs), reached from its line here too, and so has the choice of the computers that
//! are told unplugged (unplugged_box.rs).

use crate::heat::Unit;
use crate::lang::{fill, tr};
use crate::limits::{close, wait_over};
use crate::look::{ask, at_once, control, dpi_of, let_go, may_close, mix, name_close, not_saved, register, AtWork, Look, Palette};
use crate::place::{Modules, CPU, GPU};
use crate::smooth::rounded;
use crate::warn::{self, Figure, Rules, Sort};
use std::cell::RefCell;
use std::sync::OnceLock;
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::SystemServices::{SS_CENTERIMAGE, SS_LEFT, SS_NOPREFIX};
use windows::Win32::UI::Controls::*;
use windows::Win32::UI::HiDpi::AdjustWindowRectExForDpi;
use windows::Win32::UI::Input::KeyboardAndMouse::{EnableWindow, GetFocus, IsWindowEnabled, SetFocus};
use windows::Win32::UI::WindowsAndMessaging::*;

pub const CLASS: PCWSTR = w!("TaskbarSystemHudWarnings");
/// The button on the Alerts card that opens it, and its title.
pub const LINK: &str = texts!("Warnings");
const ABOUT: &str = texts!("If you turn a warning off, it gives no notice, no triangle, no red text and no alert on your phone. The number is where the warning starts.");
const HOT_ABOUT: &str = texts!("If you leave the temperature empty, the chip's own limit counts.");
/// The same place while the meters show no temperatures, or not all of this computer's: what they do not read for the
/// person is not warned of either, so a figure in the box above would wait for nothing.
const HOT_HIDDEN: &str = texts!("The meters show no temperatures now, so there is no temperature warning. To show them, choose a unit under \"Temperature\" in the meters' menu.");
const HOT_NO_CPU: &str = texts!("The CPU meter is not shown, so there is no temperature warning for this computer's processor.");
const HOT_NO_GPU: &str = texts!("The GPU meter is not shown, so there is no temperature warning for this computer's graphics chip.");
const HOT_OTHERS: &str = texts!("The CPU and GPU meters are not shown, so there is no temperature warning for this computer.");
const STYLE: WINDOW_STYLE = WINDOW_STYLE(WS_CAPTION.0 | WS_SYSMENU.0 | WS_CLIPCHILDREN.0 | WS_POPUP.0);

/// The kinds in the order they are listed, six to a card, each with the figure it waits for and that figure's unit. The
/// temperature is the last on its card, with the note about it right under it.
const ROWS: [(Sort, &str, Option<(Figure, &str)>); 12] = [
    (Sort::Silent, texts!("A computer does not answer"), Some((warn::SILENT, MINUTES))),
    (Sort::Drive, texts!("A drive is low on space"), None),
    (Sort::Disk, texts!("A disk or RAID has a problem"), None),
    (Sort::Container, texts!("A container failed"), None),
    (Sort::Stopped, texts!("A service or program stopped"), Some((warn::STOPPED, MINUTES))),
    (Sort::Hot, texts!("A chip is too hot, from"), Some((warn::HOT, ""))),
    (Sort::Unplugged, texts!("A laptop is unplugged"), None),
    (Sort::PowerOut, texts!("The power is out (UPS)"), Some((warn::POWER_OUT, texts!("sec")))),
    (Sort::Low, texts!("A battery is low, from"), Some((warn::LOW, "%"))),
    (Sort::Worn, texts!("A battery is worn, below"), Some((warn::WORN, "%"))),
    (Sort::Out, texts!("The network does not answer"), Some((warn::OUT, MINUTES))),
    (Sort::Unguarded, texts!("Antivirus or firewall needs attention"), None),
];
const MINUTES: &str = texts!("min");

const SAVE: usize = IDOK.0 as usize;
const CANCEL: usize = IDCANCEL.0 as usize;
const NOTE: usize = 10;
const HOT_NOTE: usize = 11;
const LIMITS: usize = 12;
/// Opens the choice for each computer, from the line of the unplugged ones (unplugged_box.rs).
const UNPLUGGED: usize = 13;
/// A line's tick, box and unit are these and its place in ROWS.
const TICK: usize = 100;
const FIGURE: usize = 200;
const UNIT: usize = 300;

type Area = (i32, i32, i32, i32);

const WIDE: i32 = 864;
const HIGH: i32 = 332;
const CARDS: [Area; 2] = [(20, 58, 406, 212), (438, 58, 406, 212)];

/// Each part and its place at 100%, in the order Tab goes through them; a box's is that of its frame.
fn parts() -> Vec<(usize, Area)> {
    let mut all = vec![(NOTE, (20, 12, 824, 40))];
    for (i, (sort, _, figure)) in ROWS.iter().enumerate() {
        let (x, y) = (CARDS[i / 6].0 + 14, CARDS[0].1 + 8 + 33 * (i % 6) as i32);
        let link = [(Sort::Drive, LIMITS), (Sort::Unplugged, UNPLUGGED)].into_iter().find(|l| l.0 == *sort);
        let wide = if link.is_some() { 236 } else if figure.is_some() { 272 } else { 378 };
        all.push((TICK + i, (x, y, wide, 28)));
        if figure.is_some() {
            all.push((FIGURE + i, (x + 278, y, 48, 28)));
            all.push((UNIT + i, (x + 332, y, 46, 28)));
        }
        if let Some((_, id)) = link {
            all.push((id, (x + 238, y, 140, 28)));
        }
    }
    all.extend([(HOT_NOTE, (20, HIGH - 48, 620, 40)), (SAVE, (658, HIGH - 44, 88, 32)), (CANCEL, (756, HIGH - 44, 88, 32))]);
    all
}

/// What is said under the temperature, by what the meters show: the unit, and which of this computer's are on.
fn hot_about(shown: Unit, meters: Modules) -> &'static str {
    match (shown, meters.has(CPU), meters.has(GPU)) {
        (Unit::Off, ..) => HOT_HIDDEN,
        (_, false, false) => HOT_OTHERS,
        (_, false, _) => HOT_NO_CPU,
        (_, _, false) => HOT_NO_GPU,
        _ => HOT_ABOUT,
    }
}

/// A saved figure as it stands in its box.
fn written(f: Figure, v: u32, unit: Unit) -> String {
    match (f.sort, unit) {
        (Sort::Hot, _) if v == 0 => String::new(),
        (Sort::Hot, Unit::Fahrenheit) => format!("{:.0}", v as f64 * 0.18 + 32.0),
        (Sort::Hot, _) => format!("{:.0}", v as f64 / 10.0),
        _ => v.to_string(),
    }
}

/// What is typed in a figure's box, as it is saved; none if it cannot be used.
fn typed(f: Figure, text: &str, unit: Unit) -> Option<u32> {
    if f.sort == Sort::Hot && text.is_empty() {
        return Some(0);
    }
    let v: u32 = text.parse().ok()?;
    let v = match (f.sort, unit) {
        (Sort::Hot, Unit::Fahrenheit) => ((v as f64 - 32.0) / 0.18).round().max(0.0) as u32,
        (Sort::Hot, _) => v.checked_mul(10)?,
        _ => v,
    };
    (f.least..=f.most).contains(&v).then_some(v)
}

struct State {
    look: RefCell<Look>,
    unit: Unit,
    /// The figures as saved: Save is greyed while the boxes hold the same.
    saved: RefCell<Vec<String>>,
}

fn figures() -> impl Iterator<Item = (usize, Figure)> {
    ROWS.iter().enumerate().filter_map(|(i, r)| Some((i, r.2?.0)))
}

fn scaled(v: i32, dpi: u32) -> i32 {
    (v as f32 * dpi as f32 / 96.0).round() as i32
}

fn is_box(id: usize) -> bool {
    (FIGURE..UNIT).contains(&id)
}

unsafe fn item(window: HWND, id: usize) -> HWND {
    GetDlgItem(Some(window), id as i32).unwrap_or_default()
}

unsafe fn state<'a>(window: HWND) -> Option<&'a State> {
    (GetWindowLongPtrW(window, GWLP_USERDATA) as *const State).as_ref()
}

unsafe fn read(window: HWND) -> Vec<String> {
    let text = |id| {
        let mut text = [0u16; 8];
        let length = GetWindowTextW(item(window, id), &mut text) as usize;
        String::from_utf16_lossy(&text[..length]).trim().to_string()
    };
    figures().map(|(i, _)| text(FIGURE + i)).collect()
}

/// Opens it over the settings window, which waits until it is closed.
pub fn show(parent: HWND) {
    unsafe {
        if let Some(window) = open(parent, crate::saved_unit(), crate::saved_modules()) {
            wait_over(parent, window);
        }
    }
}

/// Makes the window, in the middle of its owner, not yet shown. `shown` is the unit that the meters show temperatures in,
/// and `meters` those of this computer that are on.
pub unsafe fn open(parent: HWND, shown: Unit, meters: Modules) -> Option<HWND> {
    // A temperature is typed in Celsius while the meters show none.
    let unit = if shown == Unit::Fahrenheit { Unit::Fahrenheit } else { Unit::Celsius };
    static INSTANCE: OnceLock<Option<isize>> = OnceLock::new();
    let instance = (*INSTANCE.get_or_init(|| register(CLASS, Some(on_message), IDC_ARROW).map(|i| i.0 as isize)))?;
    let owner = (!parent.is_invalid()).then_some(parent);
    let place = HINSTANCE(instance as *mut _);
    let window = CreateWindowExW(WS_EX_CONTROLPARENT | WS_EX_DLGMODALFRAME, CLASS, &HSTRING::from(tr(LINK)), STYLE, 0, 0, 0, 0, owner, None, Some(place), None).ok()?;
    // Begins on the owner's screen, so that it takes that screen's scale.
    let mut over = RECT::default();
    if !parent.is_invalid() {
        let _ = GetWindowRect(parent, &mut over);
        let _ = SetWindowPos(window, None, over.left, over.top, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
    }
    let look = Look::new(dpi_of(window));
    look.title_bar(window);
    let rules = Rules::read();
    for (id, _) in parts() {
        let (group, stop) = (WS_GROUP.0 as i32, WS_TABSTOP.0 as i32);
        let words = (SS_LEFT.0 | SS_NOPREFIX.0) as i32 | group;
        let row = ROWS[id % 100 % ROWS.len()];
        let figure = row.2.map(|f| f.0);
        let (class, style, text) = match id {
            NOTE => (w!("STATIC"), words, tr(ABOUT).to_string()),
            HOT_NOTE => (w!("STATIC"), words, tr(hot_about(shown, meters)).to_string()),
            LIMITS => (w!("BUTTON"), BS_PUSHBUTTON | stop | group, tr(crate::limits::TITLE).to_string()),
            UNPLUGGED => (w!("BUTTON"), BS_PUSHBUTTON | stop | group, tr(crate::unplugged_box::LINK).to_string()),
            SAVE => (w!("BUTTON"), BS_DEFPUSHBUTTON | stop | group, tr("Save").to_string()),
            CANCEL => (w!("BUTTON"), BS_PUSHBUTTON | stop | group, tr("Close").to_string()),
            _ if id < FIGURE => (w!("BUTTON"), BS_AUTOCHECKBOX | stop | group, tr(row.1).to_string()),
            _ if id < UNIT => (w!("EDIT"), ES_NUMBER | ES_CENTER | stop | group, figure.map_or(String::new(), |f| written(f, warn::saved(f), unit))),
            _ if row.0 == Sort::Hot => (w!("STATIC"), words | SS_CENTERIMAGE.0 as i32, if unit == Unit::Fahrenheit { "\u{b0}F" } else { "\u{b0}C" }.to_string()),
            _ => (w!("STATIC"), words | SS_CENTERIMAGE.0 as i32, row.2.map_or("", |f| if f.1 == "%" { "%" } else { tr(f.1) }).to_string()),
        };
        let made = control(window, class, &text, style, id, &look).ok()?;
        if is_box(id) {
            SendMessageW(made, EM_LIMITTEXT, Some(WPARAM(3)), None);
        } else if (TICK..FIGURE).contains(&id) {
            SendMessageW(made, BM_SETCHECK, Some(WPARAM(rules.wants(row.0) as usize)), None);
        }
    }
    let state = State { look: RefCell::new(look), unit, saved: RefCell::new(read(window)) };
    SetWindowLongPtrW(window, GWLP_USERDATA, Box::into_raw(Box::new(state)) as isize);
    arrange(window, over);
    can_save(window);
    let _ = SetFocus(Some(item(window, TICK)));
    Some(window)
}

/// The window's outer size with its parts drawn at one scale, on a screen of another.
fn outer(drawn: u32, dpi: u32) -> (i32, i32) {
    let mut r = RECT { left: 0, top: 0, right: scaled(WIDE, drawn), bottom: scaled(HIGH, drawn) };
    let _ = unsafe { AdjustWindowRectExForDpi(&mut r, STYLE, false, WS_EX_DLGMODALFRAME, dpi) };
    (r.right - r.left, r.bottom - r.top)
}

/// The largest scale up to the screen's own at which all of it fits there, as on a screen that stands upright.
fn fit(room: (i32, i32), dpi: u32) -> u32 {
    (48..=dpi).rev().find(|drawn| {
        let (w, h) = outer(*drawn, dpi);
        w <= room.0 && h <= room.1
    }).unwrap_or(48)
}

/// Gives the window its size, in the middle of `over` and on its screen, and every part its place and its font.
unsafe fn arrange(window: HWND, over: RECT) {
    let Some(state) = state(window) else { return };
    let dpi = dpi_of(window);
    let mut screen = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    let _ = GetMonitorInfoW(MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST), &mut screen);
    let room = screen.rcWork;
    let drawn = fit((room.right - room.left, room.bottom - room.top), dpi);
    let old = state.look.replace(Look::new(drawn));
    let font = state.look.borrow().text;
    for (id, (x, y, w, h)) in parts() {
        let (x, y, w, h) = if is_box(id) { (x + 6, y + 5, w - 12, 18) } else { (x, y, w, h) };
        SendMessageW(item(window, id), WM_SETFONT, Some(WPARAM(font.0 as usize)), Some(LPARAM(1)));
        let _ = SetWindowPos(item(window, id), None, scaled(x, drawn), scaled(y, drawn), scaled(w, drawn), scaled(h, drawn), SWP_NOZORDER | SWP_NOACTIVATE);
    }
    drop(old);
    let (w, h) = outer(drawn, dpi);
    let x = ((over.left + over.right - w) / 2).min(room.right - w).max(room.left);
    let y = ((over.top + over.bottom - h) / 2).min(room.bottom - h).max(room.top);
    let _ = SetWindowPos(window, None, x, y, w, h, SWP_NOZORDER | SWP_NOACTIVATE);
}

unsafe fn unsaved(window: HWND) -> bool {
    state(window).is_some_and(|s| *s.saved.borrow() != read(window))
}

/// Save is greyed while the boxes hold what is saved, and the button beside it says Close then.
unsafe fn can_save(window: HWND) {
    let (changed, save) = (unsaved(window), item(window, SAVE));
    if IsWindowEnabled(save).as_bool() != changed {
        let _ = EnableWindow(save, changed);
        let _ = InvalidateRect(Some(save), None, true);
    }
    name_close(item(window, CANCEL), changed);
}

/// Saves the tick that was just changed. If Windows refuses, it goes back.
unsafe fn switched(window: HWND, id: usize) {
    let on = SendMessageW(item(window, id), BM_GETCHECK, None, None).0 == 1;
    if !warn::save_ticked(ROWS[id - TICK].0, on) {
        SendMessageW(item(window, id), BM_SETCHECK, Some(WPARAM(!on as usize)), None);
        not_saved(window);
    }
}

/// Saves the figures, and says whether it did. One that cannot be used is said, with its box at hand.
unsafe fn save(window: HWND) -> bool {
    let Some(state) = state(window) else { return true };
    let now = read(window);
    let mut all = Vec::new();
    for ((i, f), text) in figures().zip(&now) {
        let Some(v) = typed(f, text, state.unit) else {
            let ends = [f.least, f.most].map(|v| written(f, v, state.unit));
            let what = if f.sort == Sort::Hot { texts!("Please type a temperature from {0} to {1}, or leave it empty.") } else { texts!("Please type a number from {0} to {1}.") };
            ask(window, &fill(what, &[&ends[0], &ends[1]]), MB_ICONINFORMATION);
            let _ = SetFocus(Some(item(window, FIGURE + i)));
            return false;
        };
        all.push((f, v));
    }
    if !all.into_iter().all(|(f, v)| warn::saved(f) == v || crate::save_number(f.name, v)) {
        ask(window, tr("Windows did not save every setting. Please try again."), MB_ICONWARNING);
        return false;
    }
    // The window stays open, as the settings window does, with Save greyed until something changes again.
    *state.saved.borrow_mut() = now;
    let _ = SetFocus(Some(item(window, CANCEL)));
    can_save(window);
    true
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
    for (id, area) in parts().into_iter().filter(|p| is_box(p.0)) {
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
                    (LIMITS, BN_CLICKED) => {
                        crate::limits::show(window);
                        let _ = SetFocus(Some(item(window, LIMITS)));
                    }
                    (UNPLUGGED, BN_CLICKED) => {
                        crate::unplugged_box::show(window);
                        let _ = SetFocus(Some(item(window, UNPLUGGED)));
                    }
                    (id @ TICK..FIGURE, BN_CLICKED) => switched(window, id),
                    (id, EN_CHANGE) if is_box(id) => can_save(window),
                    (id, EN_SETFOCUS | EN_KILLFOCUS) if is_box(id) => {
                        let _ = InvalidateRect(Some(window), None, true);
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
                    let draw = &*(lp.0 as *const NMCUSTOMDRAW);
                    return match header.idFrom {
                        LIMITS | UNPLUGGED => crate::settings::draw_link(draw, &look, false),
                        SAVE | CANCEL => look.draw_button_as(draw, true, look.page),
                        _ => look.draw_button_as(draw, true, look.field),
                    };
                }
            }
            WM_CTLCOLORSTATIC | WM_CTLCOLOREDIT => {
                let id = GetDlgCtrlID(HWND(lp.0 as *mut _)) as usize;
                let note = matches!(id, NOTE | HOT_NOTE);
                return state.look.borrow().color_of(HDC(wp.0 as *mut _), note, !note);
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lang::Lang;

    #[test]
    fn the_parts_fit_in_every_language() {
        let inside = |a: Area, b: Area| a.0 >= b.0 && a.1 >= b.1 && a.0 + a.2 <= b.0 + b.2 && a.1 + a.3 <= b.1 + b.3;
        let all = parts();
        for (i, (id, a)) in all.iter().enumerate() {
            assert!(inside(*a, (0, 0, WIDE, HIGH)), "{id}");
            assert_eq!(CARDS.iter().any(|c| inside(*a, *c)), !matches!(*id, NOTE | HOT_NOTE | SAVE | CANCEL), "{id}");
            for (other, b) in &all[i + 1..] {
                assert!(a.0 + a.2 <= b.0 || b.0 + b.2 <= a.0 || a.1 + a.3 <= b.1 || b.1 + b.3 <= a.1, "{id} and {other}");
            }
        }
        for (wide, high, dpi) in [(1366, 768, 120), (1920, 1080, 144), (1366, 768, 144)] {
            let (w, h) = outer(dpi, dpi);
            assert!(w <= wide && h <= high - scaled(48, dpi), "{wide}x{high} at {dpi}: {w}x{h}");
            assert_eq!(fit((wide, high - scaled(48, dpi)), dpi), dpi);
        }
        // Screens that stand upright: smaller, and all of it there.
        for (wide, high, dpi) in [(1080, 1920, 144), (1080, 1920, 168), (1200, 1920, 144)] {
            let drawn = fit((wide, high - scaled(48, dpi)), dpi);
            assert!(outer(drawn, dpi).0 <= wide && drawn < dpi && drawn >= 96, "{wide}x{high} at {dpi}: {drawn}");
        }
        let mut wrong = Vec::new();
        for dpi in [96u32, 120, 144, 168, 192] {
            for language in Lang::ALL {
                let look = Look::new_in(dpi, language);
                let mut texts = vec![(NOTE, language.tr(ABOUT), 0, true), (LIMITS, language.tr(crate::limits::TITLE), 24, false), (UNPLUGGED, language.tr(crate::unplugged_box::LINK), 24, false)];
                texts.extend([HOT_ABOUT, HOT_HIDDEN, HOT_NO_CPU, HOT_NO_GPU, HOT_OTHERS].map(|t| (HOT_NOTE, language.tr(t), 0, true)));
                for (i, (_, words, figure)) in ROWS.iter().enumerate() {
                    texts.push((TICK + i, language.tr(words), 52, false));
                    texts.extend(figure.filter(|f| f.1.len() > 1).map(|f| (UNIT + i, language.tr(f.1), 0, false)));
                }
                for (id, text, spare, wrap) in texts {
                    let (_, _, w, h) = all.iter().find(|p| p.0 == id).unwrap().1;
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

    /// A tick is saved at once and goes back if Windows refuses it; a figure waits for Save, and one that was saved by
    /// an older version stands in its box.
    #[test]
    fn a_tick_is_saved_at_once_and_a_figure_with_save() {
        let own = crate::trial::Settings::new("warnings");
        own.answer(IDCANCEL);
        assert!(crate::save_number(warn::LOW.name, 35));
        unsafe {
            let window = open(HWND::default(), Unit::Celsius, Modules::ALL).unwrap();
            let lit = || IsWindowEnabled(item(window, SAVE)).as_bool();
            let say = |sort: Sort, text: &str| {
                let at = ROWS.iter().position(|r| r.0 == sort).unwrap();
                let _ = SetWindowTextW(item(window, FIGURE + at), &HSTRING::from(text));
            };
            assert_eq!(read(window), ["5", "1", "", "30", "35", "70", "3"]);
            for (i, (sort, ..)) in ROWS.iter().enumerate() {
                let turn = || SendMessageW(item(window, TICK + i), BM_CLICK, None, None);
                assert!(Rules::read().wants(*sort), "{sort:?} is ticked at first");
                turn();
                let others = ROWS.iter().filter(|r| r.0 != *sort).all(|r| Rules::read().wants(r.0));
                assert!(!Rules::read().wants(*sort) && others && !lit(), "{sort:?}");
                own.refuse(true);
                turn();
                assert!(!Rules::read().wants(*sort) && own.asked().len() == 1, "{sort:?}: refused, so back as it was");
                assert_eq!(SendMessageW(item(window, TICK + i), BM_GETCHECK, None, None).0, 0);
                own.refuse(false);
                turn();
                assert!(Rules::read() == Rules { low: 35, ..Default::default() } && own.asked().is_empty());
            }
            say(Sort::Hot, "85");
            say(Sort::Out, "10");
            assert!(lit() && Rules::read().hot.is_none() && Rules::read().out == 180, "waits for Save");
            SendMessageW(window, WM_CLOSE, None, None);
            assert!(IsWindow(Some(window)).as_bool() && own.asked().len() == 1, "asked, and it stays");
            for (sort, nonsense) in [(Sort::Silent, "0"), (Sort::Silent, ""), (Sort::Hot, "12"), (Sort::PowerOut, "4")] {
                let was = read(window);
                say(sort, nonsense);
                assert!(!save(window) && own.asked().len() == 1 && Rules::read().hot.is_none(), "{sort:?} {nonsense}");
                for ((i, _), text) in figures().zip(&was) {
                    let _ = SetWindowTextW(item(window, FIGURE + i), &HSTRING::from(text));
                }
            }
            assert!(save(window) && !lit());
            assert_eq!(Rules::read(), Rules { low: 35, hot: Some(85.0), out: 600, ..Default::default() });
            SendMessageW(window, WM_CLOSE, None, None);
            assert!(!IsWindow(Some(window)).as_bool() && own.asked().is_empty());
        }
    }

    /// While the meters show no temperatures, or not all of this computer's, no warning of that
    /// heat can come, and the window says so right under the box. The first half looks at the causes, as the readings hand them over then.
    #[test]
    fn the_window_says_when_no_warning_of_heat_comes() {
        use crate::alert::{causes, facts_by};
        let hot = Rules { hot: Some(60.0), ..Default::default() };
        let with = |celsius: [Option<f64>; 2]| {
            let all = [crate::paint::Computer { celsius, ..Default::default() }];
            causes(&facts_by(&all, &[], hot)).len()
        };
        let read = |unit| crate::degrees([Some(95.0), Some(95.0)], unit);
        assert_eq!([Unit::Celsius, Unit::Fahrenheit, Unit::Off].map(|u| with(read(u))), [2, 2, 0]);
        let own = crate::trial::Settings::new("warnings-heat");
        let all = Modules::ALL;
        let without = |meter| all.toggled(meter).unwrap();
        let neither = without(CPU).toggled(GPU).unwrap();
        for (shown, meters, text) in [
            (Unit::Celsius, all, HOT_ABOUT),
            (Unit::Off, all, HOT_HIDDEN),
            (Unit::Off, neither, HOT_HIDDEN),
            (Unit::Fahrenheit, without(CPU), HOT_NO_CPU),
            (Unit::Celsius, without(GPU), HOT_NO_GPU),
            (Unit::Celsius, neither, HOT_OTHERS),
        ] {
            unsafe {
                let window = open(HWND::default(), shown, meters).unwrap();
                let mut said = [0u16; 256];
                let length = GetWindowTextW(item(window, HOT_NOTE), &mut said) as usize;
                assert_eq!(String::from_utf16_lossy(&said[..length]), tr(text));
                SendMessageW(window, WM_CLOSE, None, None);
            }
        }
        assert!(own.asked().is_empty());
        // Right under it, with nothing between.
        let all = parts();
        let place = |id| all.iter().find(|p| p.0 == id).unwrap().1;
        let row = ROWS.iter().position(|r| r.0 == Sort::Hot).unwrap();
        let (hot, note) = (place(FIGURE + row), place(HOT_NOTE));
        assert!(note.1 - (hot.1 + hot.3) < 30 && !all.iter().any(|p| p.1 .0 < 420 && p.1 .1 > hot.1 && p.0 != HOT_NOTE), "{hot:?} {note:?}");
    }

    /// The settings are a program of their own, in which no meters run. So the window goes by what is saved, and not by what
    /// the meters know.
    #[test]
    fn it_knows_the_temperatures_from_what_is_saved() {
        let _own = crate::trial::Settings::new("warnings-saved");
        assert!(crate::save_number(crate::HEAT_NAME, Unit::Fahrenheit as u32) && crate::save_number(crate::MODULES_NAME, Modules::ALL.toggled(GPU).unwrap().0 as u32));
        assert!(crate::saved_unit() == Unit::Fahrenheit && !crate::saved_modules().has(GPU) && crate::saved_modules().has(CPU));
        // Nothing here has loaded them for the meters.
        assert!(crate::heat_unit() != Unit::Fahrenheit);
        thread_local! {
            static SAID: std::cell::RefCell<String> = const { std::cell::RefCell::new(String::new()) };
        }
        unsafe extern "system" fn look(window: HWND, _: LPARAM) -> windows::core::BOOL {
            let mut class = [0u16; 64];
            let length = GetClassNameW(window, &mut class) as usize;
            if String::from_utf16_lossy(&class[..length]) == "TaskbarSystemHudWarnings" {
                let mut said = [0u16; 256];
                let length = GetWindowTextW(item(window, HOT_NOTE), &mut said) as usize;
                SAID.replace(String::from_utf16_lossy(&said[..length]));
                SendMessageW(window, WM_CLOSE, None, None);
            }
            true.into()
        }
        unsafe extern "system" fn tick(_: HWND, _: u32, id: usize, _: u32) {
            let _ = KillTimer(None, id);
            let _ = EnumThreadWindows(windows::Win32::System::Threading::GetCurrentThreadId(), Some(look), LPARAM(0));
        }
        unsafe { SetTimer(None, 0, 50, Some(tick)) };
        show(HWND::default());
        assert_eq!(SAID.take(), tr(HOT_NO_GPU));
    }

    /// Beside "A laptop is unplugged" a button opens the choice for each computer, and the list
    /// waits until that is closed.
    #[test]
    fn the_button_opens_the_choice_for_each_computer() {
        use std::cell::Cell;
        thread_local! {
            static FOUND: Cell<u32> = const { Cell::new(0) };
        }
        unsafe extern "system" fn look(window: HWND, _: LPARAM) -> windows::core::BOOL {
            let mut class = [0u16; 64];
            let length = GetClassNameW(window, &mut class) as usize;
            if String::from_utf16_lossy(&class[..length]) == "TaskbarSystemHudUnplugged" {
                FOUND.set(FOUND.get() + 1);
                let owner = GetWindow(window, GW_OWNER).unwrap();
                assert!(!IsWindowEnabled(owner).as_bool(), "the list waits");
                SendMessageW(window, WM_CLOSE, None, None);
            }
            true.into()
        }
        unsafe extern "system" fn tick(_: HWND, _: u32, id: usize, _: u32) {
            let _ = KillTimer(None, id);
            let _ = EnumThreadWindows(windows::Win32::System::Threading::GetCurrentThreadId(), Some(look), LPARAM(0));
        }
        let own = crate::trial::Settings::new("warnings-unplugged");
        let all = parts();
        let row = ROWS.iter().position(|r| r.0 == Sort::Unplugged).unwrap();
        let place = |id| all.iter().find(|p| p.0 == id).expect("the button").1;
        assert_eq!(place(UNPLUGGED).1, place(TICK + row).1, "on the same line");
        unsafe {
            let window = open(HWND::default(), Unit::Celsius, Modules::ALL).unwrap();
            SetTimer(None, 0, 50, Some(tick));
            SendMessageW(item(window, UNPLUGGED), BM_CLICK, None, None);
            assert_eq!(FOUND.get(), 1);
            assert!(IsWindowEnabled(window).as_bool());
            SendMessageW(window, WM_CLOSE, None, None);
            assert!(!IsWindow(Some(window)).as_bool() && own.asked().is_empty());
        }
    }

    #[test]
    fn a_temperature_is_given_back_as_it_was_typed() {
        for f in 86..=257u32 {
            let text = f.to_string();
            assert_eq!(typed(warn::HOT, &text, Unit::Fahrenheit).map(|v| written(warn::HOT, v, Unit::Fahrenheit)), Some(text));
        }
        assert_eq!((typed(warn::HOT, "85", Unit::Celsius), typed(warn::HOT, "", Unit::Celsius), typed(warn::HOT, "20", Unit::Fahrenheit)), (Some(850), Some(0), None));
    }
}
