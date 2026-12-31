//! The Diary window, opened from the log window: a day of the diary, or a month added up, as plain text that can be
//! copied. It only reads, on a thread of its own, since the days may lie on a drive that is slow to answer.

use crate::dates;
use crate::diary_text::{local_day, month, month_busy, month_of};
use crate::lang::{current, tr};
use crate::limits::{close, wait_over};
use crate::log;
use crate::look::{at_once, control, let_go, register, AtWork, Look, Palette, SPEAK};
use crate::smooth::rounded;
use std::cell::{Cell, RefCell};
use std::sync::OnceLock;
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::Controls::*;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::{EnableWindow, GetFocus, SetFocus};
use windows::Win32::UI::WindowsAndMessaging::*;

pub const CLASS: PCWSTR = w!("TaskbarSystemHudDiary");
/// The button in the log window that opens it, and its title.
pub const LINK: &str = texts!("Diary");
const STYLE: WINDOW_STYLE = WINDOW_STYLE(WS_CAPTION.0 | WS_SYSMENU.0 | WS_THICKFRAME.0 | WS_MAXIMIZEBOX.0 | WS_CLIPCHILDREN.0 | WS_POPUP.0);

const CANCEL: usize = IDCANCEL.0 as usize;
const EARLIER: usize = 10;
const DATE: usize = 11;
const LATER: usize = 12;
const DAY: usize = 13;
const MONTH: usize = 14;
const COPY: usize = 15;
const TEXT: usize = 16;
const NOTE: usize = 17;
/// What a person should know of it, always there at the foot.
const WHAT: &str = texts!("The log also keeps a diary of what changed. The diary holds the names of your computers and devices.");
/// The buttons, in their order, with what they say. The box for the date stands after the first.
const BUTTONS: [(usize, &str); 5] = [(EARLIER, texts!("Earlier")), (LATER, texts!("Later")), (DAY, texts!("Day")), (MONTH, texts!("Month")), (COPY, texts!("Copy the text"))];
/// A text has come: which it answers, and whether more follows.
const READ: u32 = WM_APP + 1;
/// All of the answer to a question has come.
const DONE: u32 = WM_APP + 2;
/// The text is read again this often while the window is open: a day each time, a month each tenth time, since it takes longer.
const RENEW_MS: u32 = 60_000;
const MONTH_EACH: usize = 10;
const MORE: i32 = 26;
const DATE_WIDE: i32 = 104;
const HIGH: i32 = 30;
const EDGE: i32 = 16;
const GAP: i32 = 6;
/// The least a person can make the window.
const SMALLEST: (i32, i32) = (420, 300);

struct State {
    look: RefCell<Look>,
    /// The local day shown, or one of the month shown.
    day: Cell<i64>,
    whole_month: Cell<bool>,
    /// Counts what was asked for, so that a late answer to an earlier question is not shown.
    asked: Cell<usize>,
    /// Whether an answer to the last question has come, and the part of the text that is then at the top.
    came: Cell<bool>,
    top: Cell<usize>,
    /// The last question is not answered to the end.
    waits: Cell<bool>,
    /// The question that only reads again what is shown, and how often the time for it has come.
    renewed: Cell<usize>,
    turns: Cell<usize>,
}

/// Opens it over the log window, which waits until it is closed.
pub fn show(parent: HWND, at: i64) {
    unsafe {
        if let Some(window) = open(parent, local_day(at)) {
            wait_over(parent, window);
        }
    }
}

unsafe fn state<'a>(window: HWND) -> Option<&'a State> {
    (GetWindowLongPtrW(window, GWLP_USERDATA) as *const State).as_ref()
}

unsafe fn item(window: HWND, id: usize) -> HWND {
    GetDlgItem(Some(window), id as i32).unwrap_or_default()
}

/// Makes the window, in the middle of its owner, not yet shown.
pub unsafe fn open(parent: HWND, day: i64) -> Option<HWND> {
    static INSTANCE: OnceLock<Option<isize>> = OnceLock::new();
    let instance = (*INSTANCE.get_or_init(|| register(CLASS, Some(on_message), IDC_ARROW).map(|i| i.0 as isize)))?;
    let owner = (!parent.is_invalid()).then_some(parent);
    let mut over = RECT { left: 0, top: 0, right: 900, bottom: 700 };
    if !parent.is_invalid() {
        let _ = GetWindowRect(parent, &mut over);
    }
    let title = HSTRING::from(tr(LINK));
    let place = HINSTANCE(instance as *mut _);
    let window = CreateWindowExW(WS_EX_CONTROLPARENT, CLASS, &title, STYLE, over.left, over.top, 10, 10, owner, None, Some(place), None).ok()?;
    let look = Look::new(GetDpiForWindow(window));
    look.title_bar(window);
    let stop = WS_TABSTOP.0 as i32;
    for (i, (id, name)) in BUTTONS.iter().enumerate() {
        if i == 1 {
            control(window, w!("EDIT"), "", ES_CENTER | stop, DATE, &look).ok()?;
        }
        let kind = if matches!(*id, DAY | MONTH) { BS_AUTORADIOBUTTON | BS_PUSHLIKE } else { BS_PUSHBUTTON };
        let group = if *id == MONTH { 0 } else { WS_GROUP.0 as i32 };
        control(window, w!("BUTTON"), tr(name), kind | stop | group, *id, &look).ok()?;
    }
    let lines = ES_MULTILINE | ES_READONLY | ES_AUTOVSCROLL | WS_VSCROLL.0 as i32 | WS_GROUP.0 as i32 | stop;
    let text = control(window, w!("EDIT"), "", lines, TEXT, &look).ok()?;
    control(window, w!("STATIC"), tr(WHAT), 0, NOTE, &look).ok()?;
    if look.palette.dark {
        let _ = SetWindowTheme(text, w!("DarkMode_Explorer"), PCWSTR::null());
    }
    SendMessageW(item(window, DATE), EM_LIMITTEXT, Some(WPARAM(10)), None);
    let state = State { look: RefCell::new(look), day: Cell::new(day), whole_month: Cell::new(false), asked: Cell::new(0), came: Cell::new(false), top: Cell::new(0), waits: Cell::new(false), renewed: Cell::new(0), turns: Cell::new(0) };
    SetWindowLongPtrW(window, GWLP_USERDATA, Box::into_raw(Box::new(state)) as isize);
    first_place(window, over);
    arrange(window);
    turn(window);
    SetTimer(Some(window), 1, RENEW_MS, None);
    let _ = SetFocus(Some(item(window, TEXT)));
    Some(window)
}

/// In the middle of its owner, and on its screen.
unsafe fn first_place(window: HWND, over: RECT) {
    let mut screen = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    let _ = GetMonitorInfoW(MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST), &mut screen);
    let room = screen.rcWork;
    let dpi = GetDpiForWindow(window).max(96) as i32;
    let (w, h) = ((860 * dpi / 96).min((room.right - room.left) * 9 / 10), (620 * dpi / 96).min((room.bottom - room.top) * 9 / 10));
    let x = ((over.left + over.right - w) / 2).min(room.right - w).max(room.left);
    let y = ((over.top + over.bottom - h) / 2).min(room.bottom - h).max(room.top);
    let _ = SetWindowPos(window, None, x, y, w, h, SWP_NOZORDER | SWP_NOACTIVATE);
}

/// Where the parts of the first rows go: each one's left, top and width, and where the text begins. `widths` are those of
/// the parts in their order, and a row is begun when the next would not fit.
fn rows(widths: &[i32], right: i32, px: impl Fn(i32) -> i32) -> (Vec<(i32, i32, i32)>, i32) {
    let (edge, gap, high) = (px(EDGE), px(GAP), px(HIGH));
    let (mut x, mut y) = (edge, edge);
    let mut places = Vec::new();
    for w in widths {
        if x > edge && x + w > right - edge {
            (x, y) = (edge, y + high + gap);
        }
        places.push((x, y, *w));
        x += w + gap;
    }
    (places, y + high + gap * 2)
}

/// Where the note at the foot begins and how high it is, in a window so wide and high.
fn foot(look: &Look, note: &str, right: i32, bottom: i32) -> (i32, i32) {
    let edge = look.px(EDGE);
    let high = unsafe { look.measure(false, note, Some((right - 2 * edge).max(1))).1 };
    (bottom - look.px(GAP * 2) - high, high)
}

unsafe fn arrange(window: HWND) {
    let Some(state) = state(window) else { return };
    let mut area = RECT::default();
    let _ = GetClientRect(window, &mut area);
    let mut moves = Vec::new();
    let font = {
        let look = state.look.borrow();
        let width = |name: &str| look.width(window, name) + look.px(MORE);
        let mut ids: Vec<(usize, i32)> = BUTTONS.iter().map(|(id, name)| (*id, width(tr(name)))).collect();
        ids.insert(1, (DATE, look.px(DATE_WIDE)));
        let widths: Vec<i32> = ids.iter().map(|i| i.1).collect();
        let (places, top) = rows(&widths, area.right, |v| look.px(v));
        for ((id, _), (x, y, w)) in ids.into_iter().zip(places) {
            // The box for the date lies inside a frame that the window draws.
            let inside = if id == DATE { look.px(6) } else { 0 };
            moves.push((id, x + inside, y + inside, w - 2 * inside, look.px(HIGH) - 2 * inside));
        }
        let (edge, inner) = (look.px(EDGE), look.px(10));
        let (note, high) = foot(&look, tr(WHAT), area.right, area.bottom);
        moves.push((NOTE, edge, note, (area.right - 2 * edge).max(0), high));
        moves.push((TEXT, edge + inner, top + inner, (area.right - 2 * edge - inner - look.px(4)).max(0), (note - look.px(GAP) - top - 2 * inner).max(0)));
        look.text
    };
    for (id, x, y, w, h) in moves {
        SendMessageW(item(window, id), WM_SETFONT, Some(WPARAM(font.0 as usize)), Some(LPARAM(0)));
        let _ = SetWindowPos(item(window, id), None, x, y, w, h, SWP_NOZORDER | SWP_NOACTIVATE);
    }
    let _ = RedrawWindow(Some(window), None, None, RDW_INVALIDATE | RDW_ERASE | RDW_ALLCHILDREN);
}

/// The first day of the month before or after a day's, or the day before or after it; never after today.
fn next(day: i64, whole_month: bool, later: bool, today: i64) -> i64 {
    let to = match (whole_month, later) {
        (false, false) => day - 1,
        (false, true) => day + 1,
        (true, false) => month_of(month_of(day).0 - 1).0,
        (true, true) => month_of(day).1,
    };
    to.min(today)
}

/// How the day or the month stands in the box.
fn shown(day: i64, whole_month: bool) -> String {
    let date = dates::write(day);
    if whole_month { date[..7].to_string() } else { date }
}

/// Reads what a person types: a day, or a month, which is taken for its first day.
fn typed(text: &str) -> Option<i64> {
    let text = text.trim();
    dates::read(text).or_else(|| dates::read(&format!("{text}-01")))
}

/// Shows the day or month there is now.
unsafe fn turn(window: HWND) {
    let Some(state) = state(window) else { return };
    let whole_month = state.whole_month.get();
    let today = local_day(dates::now());
    let _ = SetWindowTextW(item(window, DATE), &HSTRING::from(shown(state.day.get(), whole_month)));
    for (id, on) in [(DAY, !whole_month), (MONTH, whole_month)] {
        SendMessageW(item(window, id), BM_SETCHECK, Some(WPARAM(on as usize)), None);
    }
    can_go_later(window, !is_last(state.day.get(), whole_month, today));
    state.top.set(0);
    ask(window, Some(tr("Reading the log.")));
}

/// Switches the button for a later day on or off. One that has the keyboard hands it to the text first, or no key would do
/// anything in the window.
unsafe fn can_go_later(window: HWND, on: bool) {
    let button = item(window, LATER);
    if !on && GetFocus() == button {
        let _ = SetFocus(Some(item(window, TEXT)));
    }
    let _ = EnableWindow(button, on);
}

/// Whether nothing comes after the day or the month shown.
fn is_last(day: i64, whole_month: bool, today: i64) -> bool {
    if whole_month { month_of(day).1 > today } else { day >= today }
}

/// The window may be open for days: what it shows goes on, and once the day is over there is a later one.
unsafe fn renew(window: HWND) {
    let Some(state) = state(window) else { return };
    let whole_month = state.whole_month.get();
    can_go_later(window, !is_last(state.day.get(), whole_month, local_day(dates::now())));
    let turn = state.turns.get() + 1;
    state.turns.set(turn);
    // One question at a time, also where the log's folder gives no answer.
    if state.waits.get() || whole_month && turn % MONTH_EACH != 0 {
        return;
    }
    state.renewed.set(state.asked.get() + 1);
    ask(window, None);
}

/// Shows an answer. One that only renews the text leaves alone what the person has marked in it, and stays where they read.
unsafe fn show_text(window: HWND, state: &State, words: &str) {
    let text = item(window, TEXT);
    let words: Vec<u16> = words.replace('\n', "\r\n").encode_utf16().collect();
    if state.asked.get() == state.renewed.get() {
        let (mut from, mut to) = (0u32, 0u32);
        SendMessageW(text, EM_GETSEL, Some(WPARAM(&mut from as *mut u32 as usize)), Some(LPARAM(&mut to as *mut u32 as isize)));
        if words == words_in(text) || from != to && GetFocus() == text {
            return;
        }
        state.top.set(part_at_top(text));
    }
    let _ = SetWindowTextW(text, &HSTRING::from_wide(&words));
    state.came.set(true);
    bring_to_top(text, state.top.get());
}

/// Which part of the text, each one from one end of a line to the next, is at the top. A part keeps its number in every
/// language, while the lines that it is broken into do not.
unsafe fn part_at_top(text: HWND) -> usize {
    let line = SendMessageW(text, EM_GETFIRSTVISIBLELINE, None, None).0;
    let from = SendMessageW(text, EM_LINEINDEX, Some(WPARAM(line as usize)), None).0.max(0) as usize;
    words_in(text).iter().take(from).filter(|c| **c == 10).count()
}

/// Scrolls the text so that this part of it is at the top, or as near it as the text goes.
unsafe fn bring_to_top(text: HWND, part: usize) {
    let words = words_in(text);
    let from = part.checked_sub(1).and_then(|before| words.iter().enumerate().filter(|c| *c.1 == 10).nth(before)).map_or(0, |c| c.0 + 1);
    let line = SendMessageW(text, EM_LINEFROMCHAR, Some(WPARAM(from)), None).0;
    let now = SendMessageW(text, EM_GETFIRSTVISIBLELINE, None, None).0;
    SendMessageW(text, EM_LINESCROLL, Some(WPARAM(0)), Some(LPARAM(line - now)));
}

unsafe fn words_in(text: HWND) -> Vec<u16> {
    let mut words = vec![0u16; GetWindowTextLengthW(text).max(0) as usize + 1];
    let length = GetWindowTextW(text, &mut words).max(0) as usize;
    words.truncate(length);
    words
}

/// Says every word of the window again after the language changed, and has the text read in it. The date stays as far as it
/// was typed, and the text where it was read.
unsafe fn speak(window: HWND) {
    crate::lang::reload();
    let Some(state) = state(window) else { return };
    if state.came.get() {
        state.top.set(part_at_top(item(window, TEXT)));
    }
    let _ = SetWindowTextW(window, &HSTRING::from(tr(LINK)));
    for (id, words) in BUTTONS.iter().copied().chain([(NOTE, WHAT)]) {
        let _ = SetWindowTextW(item(window, id), &HSTRING::from(tr(words)));
    }
    let old = state.look.replace(Look::new(GetDpiForWindow(window)));
    arrange(window);
    drop(old);
    // The text in the old language stands until the new one has come.
    ask(window, (!state.came.get()).then(|| tr("Reading the log.")));
}

/// Has the text read. `meanwhile` stands there until it has come, or else what stands there now.
unsafe fn ask(window: HWND, meanwhile: Option<&str>) {
    let Some(state) = state(window) else { return };
    if let Some(meanwhile) = meanwhile {
        let _ = SetWindowTextW(item(window, TEXT), &HSTRING::from(meanwhile));
        state.came.set(false);
    }
    let asked = state.asked.get() + 1;
    state.asked.set(asked);
    state.waits.set(true);
    let renews = asked == state.renewed.get();
    let (day, whole_month, to) = (state.day.get(), state.whole_month.get(), window.0 as isize);
    #[cfg(test)]
    let lent = crate::trial::lend();
    std::thread::spawn(move || {
        #[cfg(test)]
        lent.take();
        let places = log::places();
        let give = |text: String| {
            let text = Box::into_raw(Box::new(text));
            if PostMessageW(Some(HWND(to as *mut _)), READ, WPARAM(asked), LPARAM(text as isize)).is_err() {
                drop(Box::from_raw(text));
            }
        };
        match places {
            None => give(tr("The program could not find out where the log is.").into()),
            Some(places) if !whole_month => give(crate::diary_text::day(current(), &places, day)),
            Some(places) => {
                let first = month(current(), &places, day, dates::now());
                // The log itself takes longer to read than the diary.
                if !renews {
                    give(format!("{first}\n\n{}", tr("Reading the log.")));
                }
                let busy = month_busy(current(), &places, day, dates::now());
                give(if busy.is_empty() { first } else { format!("{first}\n\n{busy}") });
            }
        }
        let _ = PostMessageW(Some(HWND(to as *mut _)), DONE, WPARAM(asked), LPARAM(0));
    });
}

unsafe fn go(window: HWND, day: i64, whole_month: bool) {
    let Some(state) = state(window) else { return };
    if (state.day.get(), state.whole_month.get()) != (day, whole_month) {
        state.day.set(day);
        state.whole_month.set(whole_month);
        turn(window);
    }
}

unsafe fn command(window: HWND, id: usize, what: u32) {
    let Some(state) = state(window) else { return };
    let (day, whole_month, today) = (state.day.get(), state.whole_month.get(), local_day(dates::now()));
    match (id, what) {
        (CANCEL, _) => close(window),
        (EARLIER | LATER, BN_CLICKED) => go(window, next(day, whole_month, id == LATER, today), whole_month),
        (DAY | MONTH, BN_CLICKED) => go(window, day, id == MONTH),
        (COPY, BN_CLICKED) => {
            let text = item(window, TEXT);
            SendMessageW(text, EM_SETSEL, Some(WPARAM(0)), Some(LPARAM(-1)));
            SendMessageW(text, WM_COPY, None, None);
        }
        (DATE, EN_CHANGE) => {
            let mut words = [0u16; 16];
            let length = GetWindowTextW(item(window, DATE), &mut words) as usize;
            let text = String::from_utf16_lossy(&words[..length]);
            // What the window itself puts there is what is shown already.
            if text != shown(day, whole_month) {
                if let Some(to) = typed(&text).filter(|d| *d <= today) {
                    go(window, to, text.trim().len() == 7);
                    // The mark stays at the end, where the person goes on typing.
                    SendMessageW(item(window, DATE), EM_SETSEL, Some(WPARAM(10)), Some(LPARAM(10)));
                }
            }
        }
        (DATE, EN_SETFOCUS | EN_KILLFOCUS) => {
            // What was typed and is no day to show gives way to the one that is shown.
            if what == EN_KILLFOCUS {
                let _ = SetWindowTextW(item(window, DATE), &HSTRING::from(shown(day, whole_month)));
            }
            let _ = InvalidateRect(Some(window), None, true);
        }
        _ => {}
    }
}

unsafe fn paint_back(window: HWND, dc: HDC, look: &Look) {
    let p = &look.palette;
    let mut all = RECT::default();
    let _ = GetClientRect(window, &mut all);
    FillRect(dc, &all, look.page);
    let around = |id: usize, by: i32| {
        let mut r = RECT::default();
        let _ = GetWindowRect(item(window, id), &mut r);
        let mut ends = [POINT { x: r.left, y: r.top }, POINT { x: r.right, y: r.bottom }];
        MapWindowPoints(None, Some(window), &mut ends);
        RECT { left: ends[0].x - by, top: ends[0].y - by, right: ends[1].x + by, bottom: ends[1].y + by }
    };
    let text = around(TEXT, look.px(10));
    rounded(dc, RECT { right: all.right - look.px(EDGE), ..text }, p.paper, Some((if p.dark { p.grid } else { p.edge }, 1)), look.px(12));
    rounded(dc, around(DATE, look.px(6)), p.paper, Some((p.edge, 1)), look.px(6));
}

extern "system" fn on_message(window: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let _at_work = AtWork::on(window);
    unsafe {
        let Some(state) = state(window) else { return DefWindowProcW(window, msg, wp, lp) };
        match msg {
            WM_COMMAND => command(window, wp.0 & 0xffff, (wp.0 >> 16) as u32),
            SPEAK => speak(window),
            WM_TIMER => renew(window),
            DONE if wp.0 == state.asked.get() => state.waits.set(false),
            // The text box keeps Tab from the window and asks its parent to pass the keyboard on.
            WM_NEXTDLGCTL => {
                let next = if lp.0 & 0xffff != 0 { HWND(wp.0 as *mut _) } else { GetNextDlgTabItem(window, Some(GetFocus()), wp.0 != 0).unwrap_or_default() };
                let _ = SetFocus(Some(next));
            }
            READ => {
                let text = Box::from_raw(lp.0 as *mut String);
                if wp.0 == state.asked.get() {
                    show_text(window, state, &text);
                }
            }
            WM_NOTIFY => {
                let header = &*(lp.0 as *const NMHDR);
                if header.code == NM_CUSTOMDRAW {
                    return state.look.borrow().draw_button(&*(lp.0 as *const NMCUSTOMDRAW));
                }
            }
            WM_CTLCOLORSTATIC | WM_CTLCOLOREDIT => {
                let note = GetDlgCtrlID(HWND(lp.0 as *mut _)) == NOTE as i32;
                return state.look.borrow().color_of(HDC(wp.0 as *mut _), note, !note);
            }
            WM_ERASEBKGND => {
                at_once(HDC(wp.0 as *mut _), |dc| paint_back(window, dc, &state.look.borrow()));
                return LRESULT(1);
            }
            WM_SIZE => arrange(window),
            WM_GETMINMAXINFO => {
                let dpi = GetDpiForWindow(window).max(96) as i32;
                (*(lp.0 as *mut MINMAXINFO)).ptMinTrackSize = POINT { x: SMALLEST.0 * dpi / 96, y: SMALLEST.1 * dpi / 96 };
            }
            WM_DPICHANGED => {
                let old = state.look.replace(Look::new((wp.0 & 0xffff) as u32));
                let r = &*(lp.0 as *const RECT);
                let _ = SetWindowPos(window, None, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE);
                arrange(window);
                drop(old);
            }
            WM_SETTINGCHANGE | WM_SYSCOLORCHANGE | WM_THEMECHANGED => {
                let changed = state.look.borrow().palette != Palette::now();
                if changed {
                    let old = state.look.replace(Look::new(GetDpiForWindow(window)));
                    state.look.borrow().title_bar(window);
                    arrange(window);
                    drop(old);
                }
                return DefWindowProcW(window, msg, wp, lp);
            }
            WM_CLOSE => close(window),
            WM_NCDESTROY => {
                let_go(window, Box::from_raw(SetWindowLongPtrW(window, GWLP_USERDATA, 0) as *mut State));
                return DefWindowProcW(window, msg, wp, lp);
            }
            _ => return DefWindowProcW(window, msg, wp, lp),
        }
        LRESULT(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dates::to_days;
    use crate::lang::Lang;

    #[test]
    fn a_step_goes_by_the_day_or_by_the_month_and_never_past_today() {
        let (day, today) = (to_days(2026, 3, 31), to_days(2026, 5, 2));
        assert_eq!([next(day, false, false, today), next(day, false, true, today)], [day - 1, day + 1]);
        assert_eq!([next(day, true, false, today), next(day, true, true, today)], [to_days(2026, 2, 1), to_days(2026, 4, 1)]);
        assert_eq!(next(to_days(2026, 1, 9), true, false, today), to_days(2025, 12, 1));
        assert_eq!([next(today, false, true, today), next(today, true, true, today)], [today; 2]);
        assert_eq!((shown(day, false).as_str(), shown(day, true).as_str()), ("2026-03-31", "2026-03"));
        assert_eq!([typed("2026-03-31 "), typed("2026-03"), typed("2026-3"), typed("31.3.2026")], [Some(day), Some(to_days(2026, 3, 1)), None, None]);
    }

    /// In every language each button fits the narrowest window, and at first all stand in one row.
    #[test]
    fn every_language_fits() {
        for (dpi, language) in [96, 144, 192].into_iter().flat_map(|d| Lang::ALL.map(|l| (d, l))) {
            let look = Look::new_in(dpi, language);
            let mut widths: Vec<i32> = BUTTONS.iter().map(|b| unsafe { look.measure(false, language.tr(b.1), None).0 } + look.px(MORE)).collect();
            widths.insert(1, look.px(DATE_WIDE));
            assert!(widths.iter().all(|w| *w <= look.px(400 - 2 * EDGE)), "{language:?}");
            let (places, _) = rows(&widths, look.px(844), |v| look.px(v));
            assert!(places.iter().all(|p| p.1 == places[0].1), "{language:?} at {dpi}: {widths:?}");
        }
    }

    /// The note at the foot leaves room for the text, four lines or more, in the smallest window in every language.
    #[test]
    fn the_note_leaves_room_for_the_text() {
        for dpi in [96u32, 120, 144, 168, 192, 216, 240, 288, 336] {
            for language in Lang::ALL {
                let look = Look::new_in(dpi, language);
                let mut frame = RECT::default();
                unsafe { windows::Win32::UI::HiDpi::AdjustWindowRectExForDpi(&mut frame, STYLE, false, WS_EX_CONTROLPARENT, dpi) }.unwrap();
                let (right, bottom) = (look.px(SMALLEST.0) - (frame.right - frame.left), look.px(SMALLEST.1) - (frame.bottom - frame.top));
                let mut widths: Vec<i32> = BUTTONS.iter().map(|b| unsafe { look.measure(false, language.tr(b.1), None).0 } + look.px(MORE)).collect();
                widths.insert(1, look.px(DATE_WIDE));
                let (_, top) = rows(&widths, right, |v| look.px(v));
                let (note, high) = foot(&look, language.tr(WHAT), right, bottom);
                let line = unsafe { look.measure(false, "Ag", None).1 };
                let lines = (note - look.px(GAP) - top - 2 * look.px(10)) / line;
                assert!(note + high < bottom && lines >= 4, "{language:?} at {dpi}: {lines} lines beside a note {high} high");
            }
        }
    }

    /// The real window with a made-up diary, to be looked at. DIARY_PICTURE is the path of the .ppm picture, with "month"
    /// in its name for a month, and with "small" for the smallest window.
    #[test]
    #[ignore = "writes a picture of the diary's window; set DIARY_PICTURE"]
    fn diary_picture() {
        use crate::diary::{add, Kind, Line, What};
        use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
        let path = std::env::var("DIARY_PICTURE").unwrap();
        let own = crate::trial::Settings::new("diary-picture");
        let folder = crate::diary::tests::place("diary-picture");
        own.documents_at(folder.clone());
        let archive = log::places().unwrap().archive.unwrap();
        // Years before the first log, so that no real one is shown.
        let first = to_days(1990, 5, 1);
        for day in first..first + 25 {
            let at = |h: i64, m: i64| day * 86_400 + h * 3600 + m * 60;
            let space = |who: &str, drive: &str, free: i64, total: i64| Line::new(at(0, 1), What::Space, Kind::Drive, who, drive).with("free", free << 30).with("total", total << 30);
            let mut lines = vec![
                Line::new(at(0, 0), What::Up, Kind::Computer, "", ""),
                Line::new(at(0, 0), What::Watches, Kind::Router, "", ""),
                Line::new(at(0, 0), What::Watches, Kind::Internet, "", ""),
                Line::new(at(0, 0), What::Still, Kind::Restart, "", "").with("since", at(0, 0) - 12 * 86_400),
                space("", "C:", 214 - (day - first), 931),
                space("nas", "/srv", 1210, 3725),
            ];
            if day % 6 == 3 {
                lines.push(Line::new(at(3, 12), What::Began, Kind::Internet, "", ""));
                lines.push(Line::new(at(4, 47), What::Ended, Kind::Internet, "", "").with("since", at(3, 12)).with("out", 5700));
                lines.push(Line::new(at(9, 30), What::Began, Kind::Silent, "nas", ""));
                lines.push(Line::new(at(9, 38), What::Ended, Kind::Silent, "nas", "").with("since", at(9, 30)).with("out", 480));
                lines.push(Line::new(at(10, 2), What::Began, Kind::Disk, "nas", "WD Red 4 TB").with("level", 0));
                lines.push(Line::new(at(13, 5), What::Paused, Kind::Computer, "", "").with("seconds", 4000));
                lines.push(Line::new(at(15, 0), What::Began, Kind::Updates, "nas", "").with("count", 14));
            }
            add(&archive, day, &lines).unwrap();
        }
        unsafe {
            let _ = windows::Win32::UI::HiDpi::SetProcessDpiAwarenessContext(windows::Win32::UI::HiDpi::DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let day = (first..first + 25).find(|d| d % 6 == 3).unwrap();
            let window = open(HWND::default(), day).unwrap();
            if path.contains("month") {
                go(window, day, true);
            }
            if path.contains("small") {
                let dpi = GetDpiForWindow(window) as i32;
                let _ = SetWindowPos(window, None, 0, 0, SMALLEST.0 * dpi / 96, SMALLEST.1 * dpi / 96, SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOMOVE);
            }
            crate::settings::tests::picture::of(window, &path);
        }
        std::fs::remove_dir_all(folder).unwrap();
    }

    /// The language changes while a person types a date and reads further down: the date stays as far as it was typed, and the
    /// text in the new language begins where the old one did, though its lines are of another length.
    #[test]
    fn a_new_language_leaves_what_is_typed_and_read() {
        let _own = crate::trial::Settings::new("diary-place");
        crate::lang::kept::WINDOWS.set(Some(Lang::En));
        crate::lang::reload();
        unsafe {
            let window = open(HWND::default(), to_days(1990, 5, 17)).unwrap();
            let text = item(window, TEXT);
            let give = |long: usize| {
                let words: Vec<String> = (0..300).map(|k| format!("part {k} {}", "word ".repeat(if k % 3 == 0 { long } else { 1 }))).collect();
                let words = Box::into_raw(Box::new(words.join("\n")));
                SendMessageW(window, READ, Some(WPARAM(state(window).unwrap().asked.get())), Some(LPARAM(words as isize)));
            };
            let top = || {
                let line = SendMessageW(text, EM_GETFIRSTVISIBLELINE, None, None).0;
                let mut words = [0u16; 64];
                words[0] = 60;
                let length = SendMessageW(text, EM_GETLINE, Some(WPARAM(line as usize)), Some(LPARAM(words.as_mut_ptr() as isize))).0 as usize;
                String::from_utf16_lossy(&words[..length]).split(' ').take(2).collect::<Vec<_>>().join(" ")
            };
            give(1);
            SendMessageW(text, EM_LINESCROLL, Some(WPARAM(0)), Some(LPARAM(121)));
            assert_eq!(top(), "part 121");
            let _ = SetWindowTextW(item(window, DATE), w!("1991-0"));
            crate::lang::kept::WINDOWS.set(Some(Lang::De));
            SendMessageW(window, SPEAK, None, None);
            let mut date = [0u16; 16];
            let length = GetWindowTextW(item(window, DATE), &mut date) as usize;
            assert_eq!(String::from_utf16_lossy(&date[..length]), "1991-0");
            // A month comes in two pieces, and the place holds for both.
            for long in [90, 60] {
                give(long);
                assert_eq!(top(), "part 121");
            }
            // Another day begins at its beginning.
            go(window, to_days(1990, 5, 18), false);
            give(1);
            assert_eq!(top(), "part 0");
            let _ = DestroyWindow(window);
        }
        crate::lang::kept::WINDOWS.set(None);
    }

    /// The step that comes to today switches its own button off. The keyboard is in the text then, and goes on from there.
    #[test]
    fn the_last_step_leaves_the_keyboard_in_the_text() {
        crate::trial::out_of_sight("diary-keys", || unsafe {
            let _own = crate::trial::Settings::new("diary-keys");
            let window = open(HWND::default(), local_day(dates::now()) - 2).unwrap();
            let (later, text) = (item(window, LATER), item(window, TEXT));
            let _ = SetFocus(Some(later));
            SendMessageW(later, BM_CLICK, None, None);
            assert!(GetFocus() == later, "there is another day");
            SendMessageW(later, BM_CLICK, None, None);
            assert!(GetFocus() == text);
            let next = crate::trial::tab(window);
            assert!(next != text && GetParent(next).is_ok_and(|p| p == window));
            crate::trial::until(window, DONE);
            let _ = DestroyWindow(window);
        });
    }

    /// What was typed and is no day to show does not stay above the text of another day.
    #[test]
    fn a_date_that_is_none_gives_way_to_the_day_shown() {
        crate::trial::out_of_sight("diary-date", || unsafe {
            let _own = crate::trial::Settings::new("diary-date");
            let today = local_day(dates::now());
            let window = open(HWND::default(), today - 2).unwrap();
            let date = item(window, DATE);
            let there = || {
                let mut words = [0u16; 16];
                let length = GetWindowTextW(date, &mut words) as usize;
                String::from_utf16_lossy(&words[..length])
            };
            for typed in [dates::write(today + 5), "2026-02-31".into(), "2026-1".into(), String::new()] {
                let _ = SetFocus(Some(date));
                let _ = SetWindowTextW(date, &HSTRING::from(typed.as_str()));
                assert_eq!(there(), typed, "left alone while it is typed");
                let _ = SetFocus(Some(item(window, TEXT)));
                assert_eq!((there(), state(window).unwrap().day.get()), (dates::write(today - 2), today - 2));
            }
            crate::trial::until(window, DONE);
            let _ = DestroyWindow(window);
        });
    }

    /// The window stays open: a line that is written meanwhile comes into it, the place where the person reads stays, what they
    /// marked stays, and after midnight there is a later day.
    #[test]
    fn a_window_that_stays_open_goes_on() {
        use crate::diary::{add, Kind, Line, What};
        use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
        let own = crate::trial::Settings::new("diary-open");
        let folder = crate::diary::tests::place("diary-open");
        own.documents_at(folder.clone());
        let archive = log::places().unwrap().archive.unwrap();
        let day = to_days(1990, 5, 17);
        let line = |hour: i64, name: &str| Line::new(day * 86_400 + hour * 3600, What::Began, Kind::Service, "", name);
        add(&archive, day, &[line(12, "First")]).unwrap();
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let window = open(HWND::default(), day).unwrap();
            let state = state(window).unwrap();
            let text = item(window, TEXT);
            let settle = || {
                for _ in 0..2000 {
                    let mut msg = MSG::default();
                    while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                        DispatchMessageW(&msg);
                    }
                    if !state.waits.get() {
                        return String::from_utf16_lossy(&words_in(text));
                    }
                    std::thread::sleep(std::time::Duration::from_millis(5));
                }
                panic!("no answer");
            };
            let tick = || SendMessageW(window, WM_TIMER, Some(WPARAM(1)), None);
            let first = settle();
            assert!(first.contains("First") && !first.contains("Second"), "{first}");
            add(&archive, day, &[line(13, "Second")]).unwrap();
            tick();
            assert!(settle().contains("Second"));
            // Marked by the person, who is in the text.
            let _ = SetFocus(Some(text));
            SendMessageW(text, EM_SETSEL, Some(WPARAM(0)), Some(LPARAM(5)));
            add(&archive, day, &[line(14, "Third")]).unwrap();
            tick();
            assert_eq!(settle().contains("Third"), GetFocus() != text);
            SendMessageW(text, EM_SETSEL, Some(WPARAM(0)), Some(LPARAM(0)));
            tick();
            assert!(settle().contains("Third"));
            // Midnight comes.
            let later = || windows::Win32::UI::Input::KeyboardAndMouse::IsWindowEnabled(item(window, LATER)).as_bool();
            let today = local_day(dates::now());
            go(window, today, false);
            assert!(!later());
            state.day.set(today - 1);
            settle();
            tick();
            assert!(later());
            settle();
            let _ = DestroyWindow(window);
        }
        std::fs::remove_dir_all(folder).unwrap();
    }

    /// The real window, never shown: what it says of a day, and what its buttons and its box do.
    #[test]
    fn the_window_shows_the_day_asked_for() {
        use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
        let _own = crate::trial::Settings::new("diary");
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let day = to_days(1990, 5, 17);
            let window = open(HWND::default(), day).unwrap();
            let text = |id| {
                let mut words = [0u16; 400];
                let length = GetWindowTextW(item(window, id), &mut words) as usize;
                String::from_utf16_lossy(&words[..length])
            };
            let wait = |starts: &str| {
                for _ in 0..2000 {
                    let mut msg = MSG::default();
                    while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                        DispatchMessageW(&msg);
                    }
                    if text(TEXT).starts_with(starts) && !text(TEXT).ends_with(tr("Reading the log.")) {
                        return;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(5));
                }
                panic!("{} is not {starts}", text(TEXT));
            };
            assert_eq!(text(DATE), "1990-05-17");
            wait(tr("The diary has nothing for this day. It is written only while the log is kept."));
            SendMessageW(item(window, EARLIER), BM_CLICK, None, None);
            assert_eq!(text(DATE), "1990-05-16");
            SendMessageW(item(window, MONTH), BM_CLICK, None, None);
            assert_eq!(text(DATE), "1990-05");
            wait(tr("The diary has nothing for this month. It is written only while the log is kept."));
            let _ = SetWindowTextW(item(window, DATE), w!("1991-02-0"));
            assert_eq!(state(window).unwrap().day.get(), day - 1, "not a date yet");
            let _ = SetWindowTextW(item(window, DATE), w!("1991-02-03"));
            assert_eq!((state(window).unwrap().day.get(), state(window).unwrap().whole_month.get()), (to_days(1991, 2, 3), false));
            SendMessageW(window, WM_COMMAND, Some(WPARAM(CANCEL)), None);
            assert!(!IsWindow(Some(window)).as_bool());
        }
    }
}
