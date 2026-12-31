//! The panel: every computer in its own row, with full graphs, in a small window above the meters. And the icon by the
//! clock, which shows the
//! meters as tiny bars, beside the meters on the taskbar or in their place.

use crate::lang::tr;
use crate::paint::{Band, Line, Painter, Readings, Rgb};
use crate::place::{width, Layout, Modules, Want, CPU, GPU, RAM};
use crate::sample::fmt_rate;
use crate::dismiss::Warning;
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use windows::core::{w, GUID, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{GetDpiForWindow, GetSystemMetricsForDpi};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

pub const CLASS: PCWSTR = w!("TaskbarSystemHudPanel");
pub const TRAY_CLASS: PCWSTR = w!("TaskbarSystemHudTray");
/// Posted to the meters' own thread: open or close the panel. WPARAM ICON_CLICK when the icon by the clock was clicked.
pub const OPEN: u32 = WM_APP + 6;
/// Sent by the icon by the clock.
const FROM_ICON: u32 = WM_APP + 5;
const ICON_ID: u32 = 1;
/// The number beside an ID of its own, which Windows does not go by. Another one, so that the icon without the ID can be taken
/// away and the one with it stay.
const BESIDE_ID: u32 = 2;
/// What Windows knows the icon of the copy from the Store by. Windows knows an icon by its program's path otherwise, and
/// a package's path holds the version, so each update would be a new icon in a new place. It never changes, and no
/// other program and no other copy may use it: Windows gives one ID to one icon.
const STORE_ICON: GUID = GUID::from_u128(0xa3237511_af50_4770_ae8a_3bf7e31a3fc0);

/// The download stays in one folder and needs no ID.
fn icon_id(packaged: bool) -> Option<GUID> {
    packaged.then_some(STORE_ICON)
}

/// Every message about the icon goes this way.
unsafe fn tell_explorer(what: NOTIFY_ICON_MESSAGE, data: &NOTIFYICONDATAW) -> bool {
    #[cfg(test)]
    if let Some(answer) = tests::explorer(what, data) {
        return answer;
    }
    Shell_NotifyIconW(what, data).as_bool()
}
/// What the icon says happened, with version 4 of the icon's messages: a click or Enter on it.
const ICON_CLICKED: u32 = WM_USER;
const ICON_KEYED: u32 = WM_USER + 1;
/// A click on a notice from the icon (NIN_BALLOONUSERCLICK).
const NOTICE_CLICKED: u32 = WM_USER + 5;
/// Each row, the name column, and the graphs, at 100%.
const ROW: i32 = 52;
const NAME: i32 = 128;
const GRAPH: i32 = 64;
/// How short and how long the graphs become with the panel's width. A longer one would have no readings to show.
const GRAPH_SHORTEST: i32 = 40;
const GRAPH_LONGEST: i32 = 240;
/// The column after the graphs: disk activity, uptime and waiting updates, or the button that wakes a computer.
const DETAIL: i32 = 232;
const DETAIL_LINES: usize = 3;
/// The mini bars' column, before the figures, in a narrow panel.
const MINI: i32 = 44;
/// The line of a warning under its computer's row, the room under the last of them, and the most of them. With more, the
/// last says how many there are.
const WARNING: i32 = 22;
const UNDER: i32 = 4;
const MOST_LINES: usize = 6;
/// Where a warning's words begin, after its triangle.
const WORDS: i32 = EDGE + 22;
/// The narrowest panel: the top line, a warning with its button, and the Wake button fit it in every language.
const LEAST: i32 = 352;
const HEAD: i32 = 34;
const EDGE: i32 = 10;
const CORNER: i32 = 8;

/// The panel stays open when it is pinned; otherwise a click elsewhere or Esc closes it.
static PINNED: AtomicBool = AtomicBool::new(false);
/// The pin was clicked, so the words are drawn again.
static CHANGED: AtomicBool = AtomicBool::new(false);
/// Where the pin is, in the panel's pixels: left, top, right, bottom.
static PIN: std::sync::Mutex<(i32, i32, i32, i32)> = std::sync::Mutex::new((0, 0, 0, 0));
/// Where each Wake button is, in the same way, and the address in Settings of the computer it wakes.
type Button = ((i32, i32, i32, i32), String);
static WAKES: std::sync::Mutex<Vec<Button>> = std::sync::Mutex::new(Vec::new());

/// The dot of the panel's own at the corner by which its place is kept, so that it opens on the screen it was on. The edge is
/// its lower one where it was `low` on the screen, else its upper one.
fn corner_of((right, edge, low): (i32, i32, bool)) -> RECT {
    let row = if low { edge - 1 } else { edge };
    RECT { left: right - 1, top: row, right, bottom: row + 1 }
}

/// The computer whose Wake button holds a place in the panel.
fn wake_at(x: i32, y: i32) -> Option<String> {
    WAKES.lock().unwrap().iter().find(|((l, t, r, b), _)| (*l..*r).contains(&x) && (*t..*b).contains(&y)).map(|w| w.1.clone())
}
/// Where each Dismiss button is, in the same way, and the warning it takes away.
static DISMISSES: std::sync::Mutex<Vec<((i32, i32, i32, i32), Warning)>> = std::sync::Mutex::new(Vec::new());
/// The warning whose button the mouse went down on, and when one was last dismissed.
static PRESSED: std::sync::Mutex<Option<Warning>> = std::sync::Mutex::new(None);
static DISMISSED_AT: std::sync::Mutex<Option<std::time::Instant>> = std::sync::Mutex::new(None);
/// The computer whose Wake button the mouse went down on: the rows can move before it is let go.
static WAKE_PRESSED: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

/// The mouse went down as that second half, so letting it go does nothing either.
static IGNORED: AtomicBool = AtomicBool::new(false);

/// Whether the mouse goes down as the second half of a double click on Dismiss. The rows move when a line goes, so another
/// button can be under the pointer by then, such as Wake.
fn again() -> bool {
    let double = std::time::Duration::from_millis(unsafe { GetDoubleClickTime() } as u64);
    DISMISSED_AT.lock().unwrap().is_some_and(|at| at.elapsed() < double)
}

fn dismiss_at(x: i32, y: i32) -> Option<Warning> {
    DISMISSES.lock().unwrap().iter().find(|((l, t, r, b), _)| (*l..*r).contains(&x) && (*t..*b).contains(&y)).map(|w| w.1.clone())
}

/// What a key can press in the panel. Wake and Dismiss hold the place of their computer in the readings.
#[derive(Clone)]
enum Control {
    Pin,
    Wake(usize, String),
    Dismiss(usize, Warning),
}

impl Control {
    fn is(&self, other: &Control) -> bool {
        match (self, other) {
            (Control::Pin, Control::Pin) => true,
            (Control::Wake(c, a), Control::Wake(d, b)) => c == d && a == b,
            (Control::Dismiss(c, a), Control::Dismiss(d, b)) => c == d && a.is(b),
            _ => false,
        }
    }

    fn press(&self) {
        match self {
            Control::Pin => drop(PINNED.fetch_xor(true, Ordering::SeqCst)),
            Control::Wake(_, address) => drop(crate::wake::send(address)),
            Control::Dismiss(_, warning) => crate::dismiss::dismiss(warning),
        }
        CHANGED.store(true, Ordering::SeqCst);
    }
}

/// Every control of the panel in the order Tab goes through them, in view or not, and the row it is in; none for the pin.
static CONTROLS: std::sync::Mutex<Vec<(Option<usize>, Control)>> = std::sync::Mutex::new(Vec::new());
/// The control the keyboard has reached, if any, and its place among them. It is known by what it does and not by its
/// place: when it goes away, nothing has the focus until Tab goes on from there.
static FOCUS: std::sync::Mutex<(usize, Option<Control>)> = std::sync::Mutex::new((0, None));

/// How much wider or narrower a key makes the panel, at 100%.
const WIDER: i32 = 20;
/// The width it is drawn at now, at 100%.
static DRAWN: AtomicI32 = AtomicI32::new(LEAST);

fn controls(r: &Readings) -> Vec<(Option<usize>, Control)> {
    let mut all = vec![(None, Control::Pin)];
    for (row, (c, _)) in rows(r).into_iter().enumerate() {
        let computer = &r.computers[c];
        let address = &computer.address;
        if quiet(r, c) && !crate::wake::just_sent(address) && crate::wake::known(address).is_some() {
            all.push((Some(row), Control::Wake(c, address.clone())));
        }
        let warnings = shown_warnings(computer);
        all.extend(warnings[..with_a_line(warnings.len())].iter().map(|w| (Some(row), Control::Dismiss(c, (*w).clone()))));
    }
    all
}

/// The controls as they are now. The focus stays with its control wherever that has moved to, and goes when it is gone.
fn keep_focus(r: &Readings) {
    let all = controls(r);
    let mut focus = FOCUS.lock().unwrap();
    if let (_, Some(on)) = &*focus {
        let found = all.iter().position(|(_, c)| c.is(on));
        *focus = found.map_or((focus.0, None), |at| (at, Some(all[at].1.clone())));
    }
    *CONTROLS.lock().unwrap() = all;
}

/// The mouse is used, another window has the keyboard, or the panel closes.
fn unfocus() {
    if std::mem::replace(&mut *FOCUS.lock().unwrap(), (0, None)).1.is_some() {
        CHANGED.store(true, Ordering::SeqCst);
    }
}

/// The rows in view when the first is asked for, by what was last drawn.
fn view_from(first: usize, most: usize) -> std::ops::Range<usize> {
    view(&HEIGHTS.lock().unwrap(), first, most, ROOM.lock().unwrap().1 - HEAD - EDGE)
}

/// Scrolls as little as it takes to bring a row into view. False when it was in view.
fn bring_into_view(row: usize) -> bool {
    let now = view_from(FIRST.load(Ordering::SeqCst), shown_rows());
    if now.contains(&row) {
        return false;
    }
    let first = (now.start.min(row)..=row).find(|first| view_from(*first, shown_rows()).contains(&row));
    FIRST.store(first.unwrap_or(row), Ordering::SeqCst);
    true
}

/// Tab, or with Shift the other way, from where the focus is or was last.
fn tab(back: bool) {
    let all = CONTROLS.lock().unwrap();
    let mut focus = FOCUS.lock().unwrap();
    let step = if back { all.len().max(1) - 1 } else { focus.1.is_some() as usize };
    let at = (focus.0.min(all.len()) + step) % all.len().max(1);
    let Some((row, control)) = all.get(at) else { return };
    *focus = (at, Some(control.clone()));
    if let Some(row) = row {
        bring_into_view(*row);
    }
}

/// Presses what has the focus. One that was scrolled out of view only comes back into view.
fn press_focused() {
    let Some(control) = FOCUS.lock().unwrap().1.clone() else { return };
    let row = CONTROLS.lock().unwrap().iter().find(|(_, c)| c.is(&control)).map(|c| c.0);
    match row {
        Some(Some(row)) if bring_into_view(row) => {}
        Some(_) => control.press(),
        None => {}
    }
}

/// A key goes down in the panel, or is held down.
fn on_key(key: VIRTUAL_KEY, held: bool) {
    let down = |k: VIRTUAL_KEY| unsafe { GetKeyState(k.0 as i32) } < 0;
    let now = view_from(FIRST.load(Ordering::SeqCst), shown_rows());
    let scroll = |first: usize| FIRST.store(view_from(first, shown_rows()).start, Ordering::SeqCst);
    let rows = |rows: usize| {
        let rows = rows.max(1);
        if view_from(now.start, rows).len() != now.len() {
            SHOWN_ROWS.store(rows, Ordering::SeqCst);
            let _ = crate::save_number(ROWS_NAME, rows as u32);
        }
    };
    let wider = |by: i32| {
        let (least, most) = *LIMITS.lock().unwrap();
        let before = DRAWN.load(Ordering::SeqCst);
        let wide = (before + by).min(most).min(ROOM.lock().unwrap().0).max(least);
        if wide != before {
            WIDE.store(wide, Ordering::SeqCst);
            let _ = crate::save_number(WIDE_NAME, wide as u32);
        }
    };
    match key {
        VK_TAB => tab(down(VK_SHIFT)),
        VK_RETURN | VK_SPACE if !held => press_focused(),
        VK_UP if down(VK_CONTROL) => rows(now.len().saturating_sub(1)),
        VK_DOWN if down(VK_CONTROL) => rows(now.len() + 1),
        VK_UP => scroll(now.start.saturating_sub(1)),
        VK_DOWN => scroll(now.start + 1),
        VK_PRIOR => scroll(now.start.saturating_sub(now.len())),
        VK_NEXT => scroll(now.end),
        VK_HOME => scroll(0),
        VK_END => scroll(usize::MAX),
        VK_LEFT => wider(-WIDER),
        VK_RIGHT => wider(WIDER),
        _ => return,
    }
    LOOKED.store(true, Ordering::SeqCst);
    CHANGED.store(true, Ordering::SeqCst);
}

/// The panel's width as it was set by hand, at 100%; 0 until it is, and then it is as wide as its rows are whole.
static WIDE: AtomicI32 = AtomicI32::new(0);
const WIDE_NAME: PCWSTR = w!("PanelWide");
/// It was made wider or narrower since the mouse went down on its edge, so that is to be kept.
static WIDENED: AtomicBool = AtomicBool::new(false);
/// A person is moving it or its edges now.
static SIZING: AtomicBool = AtomicBool::new(false);
/// The room on its screen, across and down, at 100%.
static ROOM: std::sync::Mutex<(i32, i32)> = std::sync::Mutex::new((100_000, 100_000));
/// How high each row is, in view or not, and the narrowest and the widest the panel can be, for its edges, which cannot
/// ask.
static HEIGHTS: std::sync::Mutex<Vec<i32>> = std::sync::Mutex::new(Vec::new());
static LIMITS: std::sync::Mutex<(i32, i32)> = std::sync::Mutex::new((LEAST, 100_000));
/// The readings, for drawing while an edge is dragged: Windows runs a loop of its own then.
static SHARED: std::sync::OnceLock<std::sync::Arc<std::sync::Mutex<Readings>>> = std::sync::OnceLock::new();
/// The computers whose rows are in view, a bit for each by its place.
static IN_VIEW: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
/// The pointer has moved over the panel, or its wheel has turned, so a person is looking at it.
static LOOKED: AtomicBool = AtomicBool::new(false);

/// Its words are drawn again, as after a change of the language.
pub fn changed() {
    CHANGED.store(true, Ordering::SeqCst);
}

/// What the rows in view show has been seen by a person.
pub fn looked() {
    crate::alert::seen(IN_VIEW.load(Ordering::SeqCst));
}

/// When the panel last closed because another window took the keyboard.
static LEFT_AT: std::sync::Mutex<Option<std::time::Instant>> = std::sync::Mutex::new(None);
/// A click on the icon this soon after the panel closed that way is the click that closed it: the taskbar takes the
/// keyboard when the mouse goes down, before the icon tells of the click.
const SAME_CLICK: std::time::Duration = std::time::Duration::from_millis(500);
/// What OPEN's WPARAM says: 0 from the meters or the menu, ICON_CLICK from a click on the icon itself, NOTICE_CLICK
/// from a click on a notice, which opens the panel and never closes it.
pub const ICON_CLICK: usize = 2;
pub const NOTICE_CLICK: usize = 3;
/// From Enter or Space on the icon: it opens the panel, or goes to it when it is open already, and gives its first control the
/// focus. MENU_KEY is the same from Enter in the menu, above the meters, where a click on that line opens it.
pub const KEY: usize = 4;
pub const MENU_KEY: usize = 5;

/// What the menu's line asks OPEN for, with Enter down as it was chosen or not.
pub fn menu_asks(enter: bool) -> usize {
    if enter { MENU_KEY } else { 0 }
}

/// Whether the panel is opened by a key, and whether it goes above the icon by the clock and not above the meters.
pub fn how(asked: usize) -> (bool, bool) {
    (matches!(asked, KEY | MENU_KEY), matches!(asked, ICON_CLICK | NOTICE_CLICK | KEY))
}

/// Whether a click on the icon should open the panel, given how long ago it closed by losing the keyboard.
fn opens_on_icon_click(closed_ago: Option<std::time::Duration>) -> bool {
    closed_ago.is_none_or(|ago| ago > SAME_CLICK)
}

/// The computers the panel shows, each with its meters.
pub fn rows(r: &Readings) -> Vec<(usize, Modules)> {
    (0..r.computers.len())
        .map(|c| (c, Modules(r.everyone.0 & (0b1111 << (4 * c)))))
        .filter(|(_, m)| m.0 != 0)
        .collect()
}

fn want(r: &Readings, modules: Modules) -> Want {
    // The panel writes each computer's name itself.
    Want { modules, warm: r.warm, graphs: true, tall: true, small: 0, short: 0, mini: 0, named: false }
}

/// The computers the panel shows at once, until it is made taller or shorter by its edge; the wheel scrolls through the
/// rest. Eight rows fit a 768-pixel-high screen at 125%. The number chosen is kept.
const MOST_ROWS: usize = 8;
static SHOWN_ROWS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(MOST_ROWS);
const ROWS_NAME: PCWSTR = w!("PanelRows");
/// Where the panel was last put by hand: its right edge, the edge nearer the taskbar, and whether that is the bottom.
const PANEL_AT: PCWSTR = w!("PanelAt");
/// Where the panel was last put by hand: its right edge, and the edge it grows away from, its bottom when it sits
/// low on the screen.
static SPOT: std::sync::Mutex<Option<(i32, i32, bool)>> = std::sync::Mutex::new(None);

/// The number of rows as an edge was taken hold of.
static ROWS_BEFORE: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(1);

fn shown_rows() -> usize {
    SHOWN_ROWS.load(Ordering::SeqCst).max(1)
}

/// A window's place moved, as little as it takes, to lie wholly on the work area of the screen it is most on; if it is
/// larger than the screen, its top left corner stays on.
pub fn kept_on(r: RECT, work: RECT) -> RECT {
    let (w, h) = (r.right - r.left, r.bottom - r.top);
    let x = r.left.min(work.right - w).max(work.left);
    let y = r.top.min(work.bottom - h).max(work.top);
    RECT { left: x, top: y, right: x + w, bottom: y + h }
}

/// The work area of the screen a window's place is most on, or nearest to.
unsafe fn work_of(r: &RECT) -> RECT {
    let mut screen = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    let _ = GetMonitorInfoW(MonitorFromRect(r, MONITOR_DEFAULTTONEAREST), &mut screen);
    screen.rcWork
}

/// The rows in view, from the first that is asked for: at most `most`, and as many as fit the room, at least one. Turned
/// to the end, the last row is the last one in view.
fn view(heights: &[i32], first: usize, most: usize, room: i32) -> std::ops::Range<usize> {
    let fits = |from: usize| {
        let mut high = 0;
        heights[from..].iter().take(most).take_while(|h| { high += **h; high <= room }).count().max(1)
    };
    let last = (0..heights.len()).find(|from| from + fits(*from) >= heights.len()).unwrap_or(0);
    let first = first.min(last);
    first..(first + fits(first)).min(heights.len())
}

/// The number of rows that comes nearest to a height, at 100%.
fn rows_for(height: i32, heights: &[i32], first: usize, room: i32) -> usize {
    let off = |rows: &usize| (HEAD + EDGE + heights[view(heights, first, *rows, room)].iter().sum::<i32>() - height).abs();
    (1..=heights.len().max(1)).min_by_key(off).unwrap_or(1)
}

/// Which edges the pointer is on: the sides, and the edge away from the taskbar, which sets the rows.
fn edge_at((x, y): (i32, i32), (w, h): (i32, i32), band: i32, low: bool) -> Option<u32> {
    let grows = if low { y < band } else { y >= h - band };
    match (x < band, x >= w - band, grows) {
        (true, _, true) => Some(if low { HTTOPLEFT } else { HTBOTTOMLEFT }),
        (_, true, true) => Some(if low { HTTOPRIGHT } else { HTBOTTOMRIGHT }),
        (true, ..) => Some(HTLEFT),
        (_, true, _) => Some(HTRIGHT),
        (.., true) => Some(if low { HTTOP } else { HTBOTTOM }),
        _ => None,
    }
}

/// What a dragged edge or corner makes of the panel: its place, and the rows and the width at 100%, each where that edge
/// sets it. The other edges stay where they are, and it never leaves the screen. `chosen` is the number of rows as the drag
/// began: it stays while as many are in view as it gives here. So a corner that is dragged sideways changes nothing for a
/// larger screen or for a computer that is listed later.
fn sized(edge: u32, mut r: RECT, work: RECT, scale: f32, heights: &[i32], chosen: usize, (least, most): (i32, i32)) -> (RECT, Option<usize>, Option<i32>) {
    let units = |px: i32| px as f32 / scale;
    let px = |units: i32| (units as f32 * scale).round() as i32;
    let left = matches!(edge, WMSZ_LEFT | WMSZ_TOPLEFT | WMSZ_BOTTOMLEFT);
    let wide = (left || matches!(edge, WMSZ_RIGHT | WMSZ_TOPRIGHT | WMSZ_BOTTOMRIGHT)).then(|| {
        let room = units(if left { r.right - work.left } else { work.right - r.left }).floor() as i32;
        let wide = (units(r.right - r.left).round() as i32).min(room).min(most).max(least);
        if left {
            r.left = r.right - px(wide);
        } else {
            r.right = r.left + px(wide);
        }
        wide
    });
    let top = matches!(edge, WMSZ_TOP | WMSZ_TOPLEFT | WMSZ_TOPRIGHT);
    let rows = (top || matches!(edge, WMSZ_BOTTOM | WMSZ_BOTTOMLEFT | WMSZ_BOTTOMRIGHT)).then(|| {
        let first = FIRST.load(Ordering::SeqCst);
        let room = units(work.bottom - work.top) as i32 - HEAD - EDGE;
        let rows = rows_for(units(r.bottom - r.top).round() as i32, heights, first, room);
        let rows = if view(heights, first, rows, room) == view(heights, first, chosen, room) { chosen } else { rows };
        let h = px(HEAD + EDGE + heights[view(heights, first, rows, room)].iter().sum::<i32>());
        if top {
            r.top = (r.bottom - h).max(work.top);
            r.bottom = r.top + h;
        } else {
            r.bottom = (r.top + h).min(work.bottom);
            r.top = r.bottom - h;
        }
        rows
    });
    (r, rows, wide)
}

/// Wheel turns in whole steps of 120, with what is left over kept for the next turn: a precision touchpad sends
/// smaller ones, which would each come to nothing alone. Gives the whole steps.
pub fn wheel_steps(left: &std::sync::atomic::AtomicIsize, delta: isize) -> isize {
    let total = left.load(Ordering::SeqCst) + delta;
    left.store(total % 120, Ordering::SeqCst);
    total / 120
}
static WHEEL_LEFT: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);

/// The first computer in view, when there are more than MOST_ROWS.
static FIRST: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

fn graphs_wide(r: &Readings, graph: i32) -> i32 {
    rows(r).iter().map(|(_, m)| width(Layout::Full(graph), want(r, *m))).max().unwrap_or(0)
}

fn figures_wide(r: &Readings) -> i32 {
    rows(r).iter().map(|(_, m)| width(Layout::Compact, want(r, *m))).max().unwrap_or(0)
}

/// The longest graphs with which every row fits a room.
fn graph_in(r: &Readings, room: i32) -> i32 {
    let one = |(_, m): &(usize, Modules)| (room - width(Layout::Full(0), want(r, *m))) / m.0.count_ones() as i32;
    rows(r).iter().map(one).min().unwrap_or(GRAPH).clamp(GRAPH_SHORTEST, GRAPH_LONGEST)
}

/// How much of a row there is room for: all of it; the graphs without the column
/// after them; the mini bars beside the full-size figures; those figures alone.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Step {
    Whole,
    Graphs,
    Minis,
    Figures,
}

/// The panel as it is drawn now, at 100%.
#[derive(Clone, PartialEq, Debug)]
struct Shape {
    step: Step,
    /// How long the graphs are, and where the meters begin, after the names.
    graph: i32,
    name: i32,
    wide: i32,
    high: i32,
    /// The rows in view, and how high each row is.
    view: std::ops::Range<usize>,
    heights: Vec<i32>,
}

/// The step at a width. The graphs take what is left over, and without them the names do.
fn step_at(r: &Readings, wide: i32) -> (Step, i32, i32) {
    let (room, figures) = (wide - NAME - EDGE, figures_wide(r));
    if room >= graphs_wide(r, GRAPH) + DETAIL {
        (Step::Whole, graph_in(r, room - DETAIL), NAME)
    } else if room >= graphs_wide(r, GRAPH_SHORTEST) {
        (Step::Graphs, graph_in(r, room), NAME)
    } else if room >= MINI + figures {
        (Step::Minis, 0, wide - EDGE - figures - MINI)
    } else {
        (Step::Figures, 0, wide - EDGE - figures)
    }
}

/// The narrowest and the widest the panel can be.
fn limits(r: &Readings) -> (i32, i32) {
    let least = (NAME + figures_wide(r) + EDGE).max(LEAST);
    (least, (NAME + graphs_wide(r, GRAPH_LONGEST) + DETAIL + EDGE).max(least))
}

/// `chosen` is the width set by hand, or 0. Without one the panel is as wide as its whole rows, or without their last
/// column where the screen has no room for that.
fn shape(r: &Readings, chosen: i32, (across, down): (i32, i32)) -> Shape {
    let (least, most) = limits(r);
    let whole = NAME + graphs_wide(r, GRAPH) + DETAIL + EDGE;
    let wide = match chosen {
        0 if whole + 16 <= across => whole,
        0 => (whole - DETAIL).min(across - 16),
        _ => chosen,
    };
    let wide = crate::within(wide.min(across), least, most);
    let (step, graph, name) = step_at(r, wide);
    let heights: Vec<i32> = rows(r).iter().map(|(c, _)| ROW + under_row(shown_warnings(&r.computers[*c]).len())).collect();
    let view = view(&heights, FIRST.load(Ordering::SeqCst), shown_rows(), down - HEAD - EDGE);
    let high = HEAD + heights[view.clone()].iter().sum::<i32>() + EDGE;
    Shape { step, graph, name, wide, high, view, heights }
}

fn shape_now(r: &Readings) -> Shape {
    shape(r, WIDE.load(Ordering::SeqCst), *ROOM.lock().unwrap())
}

/// The room that so many warnings take under their computer's row.
fn under_row(warnings: usize) -> i32 {
    if warnings == 0 { 0 } else { WARNING * warnings.min(MOST_LINES) as i32 + UNDER }
}

/// How many of a computer's warnings have a line with a button.
fn with_a_line(warnings: usize) -> usize {
    if warnings > MOST_LINES { MOST_LINES - 1 } else { warnings }
}

/// Whether another computer gives no readings.
fn quiet(r: &Readings, c: usize) -> bool {
    let o = &r.computers[c];
    c > 0 && [&o.cpu, &o.ram, &o.gpu, &o.down].iter().all(|t| t.last().is_none())
}

/// A computer's warnings but for what was dismissed a moment ago.
fn shown_warnings(c: &crate::paint::Computer) -> Vec<&Warning> {
    c.warnings.iter().filter(|w| !crate::dismiss::going(w)).collect()
}

/// The panel's size at 100%.
pub fn size(r: &Readings) -> (i32, i32) {
    let now = shape_now(r);
    (now.wide, now.high)
}

pub struct Panel {
    hwnd: HWND,
    painter: Option<Painter>,
    seq: u64,
}

impl Panel {
    pub unsafe fn create(shared: std::sync::Arc<std::sync::Mutex<Readings>>) -> Option<Panel> {
        let _ = SHARED.set(shared);
        let hwnd = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
            CLASS,
            w!("Taskbar System HUD"),
            WS_POPUP,
            0,
            0,
            1,
            1,
            None,
            None,
            Some(GetModuleHandleW(None).ok()?.into()),
            None,
        )
        .ok()?;
        if let Some(rows) = crate::read_number(crate::OWN_KEY, ROWS_NAME).filter(|r| (1..=64).contains(r)) {
            SHOWN_ROWS.store(rows as usize, Ordering::SeqCst);
        }
        if let Some(wide) = crate::read_number(crate::OWN_KEY, WIDE_NAME).filter(|w| (LEAST as u32..=10_000).contains(w)) {
            WIDE.store(wide as i32, Ordering::SeqCst);
        }
        if let Some(v) = crate::kept::read(PANEL_AT, 3) {
            let low = v[2] != 0;
            if crate::kept::on_a_screen(v[0] - 1, if low { v[1] - 1 } else { v[1] }) {
                *SPOT.lock().unwrap() = Some((v[0], v[1], low));
            }
        }
        Some(Panel { hwnd, painter: None, seq: 0 })
    }

    pub unsafe fn shown(&self) -> bool {
        IsWindowVisible(self.hwnd).as_bool()
    }

    /// Opens the panel above `near` (the meters or the icon, on the screen), or closes it if it is open.
    pub unsafe fn toggle(&mut self, r: &Readings, near: RECT, icon_click: bool) {
        if self.shown() {
            let _ = ShowWindow(self.hwnd, SW_HIDE);
            return;
        }
        if icon_click && !opens_on_icon_click(LEFT_AT.lock().unwrap().map(|at| at.elapsed())) {
            return;
        }
        // A place chosen by hand holds, after a restart or an update too; until there is one, it opens by the icon or
        // the meters.
        self.place(r, near);
        self.draw(r, true);
        let _ = ShowWindow(self.hwnd, SW_SHOW);
        let _ = SetForegroundWindow(self.hwnd);
    }

    /// Opens the panel by a key, or goes to it when it is open, with its first control in the focus.
    pub unsafe fn by_key(&mut self, r: &Readings, near: RECT) {
        if self.shown() {
            let _ = SetForegroundWindow(self.hwnd);
        } else {
            self.toggle(r, near, false);
        }
        *FOCUS.lock().unwrap() = (0, Some(Control::Pin));
        CHANGED.store(true, Ordering::SeqCst);
    }

    unsafe fn place(&mut self, r: &Readings, near: RECT) {
        let spot = *SPOT.lock().unwrap();
        let near = match spot {
            Some(spot) => corner_of(spot),
            None => near,
        };
        let scale = dpi_of(self.hwnd, near) as f32 / 96.0;
        let at = placed(r, near, spot, work_of(&near), scale);
        let (w, h) = (at.right - at.left, at.bottom - at.top);
        let _ = SetWindowPos(self.hwnd, Some(HWND_TOPMOST), at.left, at.top, w, h, SWP_NOACTIVATE);
        if self.painter.as_ref().is_none_or(|p| p.size() != (w, h)) {
            self.painter = Painter::new(w, h, scale);
        }
    }

    /// Draws the panel again while it is open: in full when there are new readings, otherwise the graphs glide.
    pub unsafe fn refresh(&mut self, r: &Readings, glide: f32) {
        if !self.shown() {
            return;
        }
        let mut rect = RECT::default();
        let _ = GetWindowRect(self.hwnd, &mut rect);
        // The scale of the screen it is on now: dragged to a screen at another scale, it is made again at that scale.
        let scale = dpi_of(self.hwnd, rect) as f32 / 96.0;
        let work = work_of(&rect);
        make_room(work, scale);
        let (w, h) = size(r);
        let drawn_at = self.painter.as_ref().map_or(1.0, |p| p.px(100) as f32 / 100.0);
        let fits = (drawn_at - scale).abs() < 0.01
            && self.painter.as_ref().is_some_and(|p| p.size() == ((w as f32 * scale).round() as i32, (h as f32 * scale).round() as i32));
        // Also when a screen went away or changed its size under the panel.
        let on_screen = kept_on(rect, work) == rect;
        if !fits || !on_screen {
            // A computer was added or left: the panel keeps its bottom right corner.
            let near = RECT { left: rect.right - 1, top: rect.bottom + 1, right: rect.right, bottom: rect.bottom + 2 };
            self.place(r, near);
        }
        let fresh = r.seq != self.seq || CHANGED.swap(false, Ordering::SeqCst) || !fits;
        self.seq = r.seq;
        self.draw_with(r, fresh, glide);
        if LOOKED.swap(false, Ordering::SeqCst) {
            looked();
        }
    }

    unsafe fn draw(&mut self, r: &Readings, fresh: bool) {
        self.draw_with(r, fresh, 1.0);
    }

    unsafe fn draw_with(&mut self, r: &Readings, fresh: bool, glide: f32) {
        let Some(p) = self.painter.as_mut() else { return };
        draw_on(p, r, fresh, glide);
        let _ = p.present(self.hwnd);
    }
}

/// Where the panel opens on a screen, and how large: at the place chosen by hand, or by the icon or the meters, with a gap
/// to the screen's edges. One as wide as its screen has no room for the gaps and is brought onto it without them.
fn placed(r: &Readings, near: RECT, spot: Option<(i32, i32, bool)>, work: RECT, scale: f32) -> RECT {
    make_room(work, scale);
    let (w, h) = size(r);
    let (w, h) = ((w as f32 * scale).round() as i32, (h as f32 * scale).round() as i32);
    let gap = (8.0 * scale) as i32;
    let (x, y) = match spot {
        Some((right, edge, low)) => (right - w, if low { edge - h } else { edge }),
        None => {
            let x = crate::within(near.right - w, work.left + gap, work.right - w - gap);
            // Above a taskbar at the bottom, below one at the top.
            (x, if near.top >= (work.top + work.bottom) / 2 { work.bottom - h - gap } else { work.top + gap })
        }
    };
    kept_on(RECT { left: x, top: y, right: x + w, bottom: y + h }, work)
}

/// Never taller or wider than the screen: fewer rows, and the wheel for the rest. What the person chose is kept for a
/// larger screen.
fn make_room(work: RECT, scale: f32) {
    let units = |px: i32| (px as f32 / scale) as i32;
    *ROOM.lock().unwrap() = (units(work.right - work.left), units(work.bottom - work.top) - 16);
}

/// The panel as it is now, on a canvas of its size.
fn draw_on(p: &mut Painter, r: &Readings, fresh: bool, glide: f32) {
    let palette = crate::look::Palette::plain(!r.light);
    let (ink, soft): (Rgb, Rgb) = (palette.ink, palette.soft);
    let now = shape_now(r);
    let all = now.heights.len();
    FIRST.store(now.view.start, Ordering::SeqCst);
    *LIMITS.lock().unwrap() = limits(r);
    DRAWN.store(now.wide, Ordering::SeqCst);
    keep_focus(r);
    // Each row in view, with its top.
    let mut top = HEAD;
    let mut in_view = Vec::new();
    for ((c, m), high) in rows(r).into_iter().zip(&now.heights).skip(now.view.start).take(now.view.len()) {
        in_view.push((c, m, top));
        top += high;
    }
    let bottom = top;
    *HEIGHTS.lock().unwrap() = now.heights;
    IN_VIEW.store(in_view.iter().fold(0, |all, (c, ..)| all | 1 << c), Ordering::SeqCst);
    let quiet = |c: usize| quiet(r, c);
    let mut lines: Vec<Line> = Vec::new();
    for (c, m, top) in &in_view {
        // Without the last column the Wake button stands where the meters are, which have nothing to say then.
        if now.step != Step::Whole && quiet(*c) && crate::wake::known(&r.computers[*c].address).is_some() {
            continue;
        }
        let want = want(r, *m);
        let mut line = |x: i32, want: Want, layout: Layout, bare: bool| lines.push(Line { want, layout, band: Band { x: p.px(x), y: p.px(*top), h: p.px(ROW) }, bare });
        match now.step {
            Step::Whole | Step::Graphs => line(now.name, want, Layout::Full(now.graph), false),
            Step::Figures => line(now.name, want, Layout::Compact, false),
            Step::Minis => {
                line(now.name - crate::place::MARGIN, Want { mini: m.0, ..want }, Layout::Compact, true);
                line(now.name + MINI, want, Layout::Compact, false);
            }
        }
    }
    let pinned = PINNED.load(Ordering::SeqCst);
    let (w, _) = p.size();
    p.draw_lines_with(r, &lines, Some(palette.paper), fresh, glide, &mut |p: &mut Painter| {
        let (bold, small) = (p.bold, p.small);
        let edge = w - p.px(EDGE + 4);
        p.text(tr("All computers"), p.px(EDGE + 4), p.px(10), None, small, soft);
        // The pin: a small switch and its words, at the right of the top line.
        let words = tr("Keep open");
        p.text(words, 0, p.px(10), Some(edge), small, if pinned { ink } else { soft });
        let words_left = edge - p.text_width(words, small);
        let switch = (words_left - p.px(36), p.px(11), words_left - p.px(8), p.px(25));
        pill(p, switch, pinned, palette.accent, soft, palette.on_accent);
        *PIN.lock().unwrap() = (switch.0 - p.px(4), 0, w, p.px(HEAD));
        WAKES.lock().unwrap().clear();
        DISMISSES.lock().unwrap().clear();
        let names = p.px(now.name) - p.px(EDGE + 4);
        for (i, (c, _, top)) in in_view.iter().enumerate() {
            let row = p.px(*top);
            if i > 0 {
                p.hline(p.px(EDGE), w - p.px(EDGE), row, palette.grid, 1.0);
            }
            let computer = &r.computers[*c];
            let name = if *c == 0 { tr("This computer").to_string() } else { computer.label() };
            let name = p.fit(&name, bold, names);
            p.text(&name, p.px(EDGE + 4), row + p.px(ROW / 2 - 17), None, bold, ink);
            let beside = w - p.px(EDGE + DETAIL - 8);
            if quiet(*c) {
                let place = if now.step == Step::Whole { (beside, false) } else { (edge, true) };
                wake_button(p, &computer.address, place, row, palette.accent, palette.on_accent, soft);
            } else if now.step == Step::Whole {
                let room = p.px(DETAIL - 12);
                let lines = crate::paint::plain_lines(computer, DETAIL_LINES, &|text| p.text_width(text, small) <= room);
                let first = row + (p.px(ROW) - p.px(15) * lines.len() as i32) / 2;
                for (n, line) in lines.iter().enumerate() {
                    let line = p.fit(line, small, room);
                    p.text(&line, beside, first + p.px(15) * n as i32, None, small, soft);
                }
            }
            let under = p.fit(&under_name(computer, quiet(*c)), small, names);
            p.text(&under, p.px(EDGE + 4), row + p.px(ROW / 2 + 1), None, small, soft);
            let warnings = shown_warnings(computer);
            let shown = with_a_line(warnings.len());
            for (n, warning) in warnings[..shown].iter().enumerate() {
                warning_line(p, warning, p.px(top + ROW + WARNING * n as i32), edge, &palette);
            }
            if shown < warnings.len() {
                let more = crate::lang::fill("and {0} more", &[&(warnings.len() - shown)]);
                p.text(&more, p.px(WORDS), p.px(top + ROW + WARNING * shown as i32) + p.px(3), None, small, soft);
            }
        }
        if all > in_view.len() {
            // Where the rows in view sit among all of them.
            let (track, top) = (p.px(bottom - HEAD - 8), p.px(HEAD + 4));
            let long = track * in_view.len() as i32 / all as i32;
            let at = top + (track - long) * now.view.start as i32 / (all - in_view.len()) as i32;
            for y in at..at + long {
                p.hline(w - p.px(6), w - p.px(3), y, soft, 0.8);
            }
        }
        // The focus, as Windows draws it in the other windows. The first of two places that wake one address has it.
        let ring = match &FOCUS.lock().unwrap().1 {
            Some(Control::Pin) => Some(((switch.0 - p.px(6), p.px(6), edge + p.px(6), p.px(30)), ink)),
            Some(Control::Wake(_, a)) => WAKES.lock().unwrap().iter().find(|w| w.1 == *a).map(|w| (inside(w.0, p.px(3)), palette.on_accent)),
            Some(Control::Dismiss(_, a)) => DISMISSES.lock().unwrap().iter().find(|d| d.1.is(a)).map(|d| (inside(d.0, p.px(2)), ink)),
            None => None,
        };
        if let Some((place, color)) = ring {
            dotted(p, place, color);
        }
        p.frame(p.px(CORNER), palette.edge);
    });
}

fn inside((l, t, r, b): (i32, i32, i32, i32), by: i32) -> (i32, i32, i32, i32) {
    (l + by, t + by, r - by, b - by)
}

/// A frame of single dots around a place, every other pixel.
fn dotted(p: &mut Painter, (l, t, r, b): (i32, i32, i32, i32), color: Rgb) {
    let sides = (l..r).flat_map(|x| [(x, t), (x, b - 1)]).chain((t + 1..b - 1).flat_map(|y| [(l, y), (r - 1, y)]));
    for (x, y) in sides.filter(|(x, y)| (x + y) % 2 == 0) {
        p.dot(x, y, color, 1.0);
    }
}

/// One warning under its computer's row: the triangle, what it is in red, and its button at the right end.
fn warning_line(p: &mut Painter, warning: &Warning, top: i32, edge: i32, palette: &crate::look::Palette) {
    let small = p.small;
    let (wide, high) = (p.px(13) as f32, p.px(WARNING));
    let tall = (wide * crate::mark::TALL).ceil() as i32;
    p.mark(p.px(EDGE + 4), top + (high - tall) / 2, wide, 1.0);
    let words = tr("Dismiss");
    let (y, deep) = (top + p.px(2), high - p.px(4));
    let button = (edge - p.text_width(words, small) - p.px(16), y, edge, y + deep);
    p.tile(button, p.px(4), palette.ink, 0.12);
    p.text(words, button.0 + p.px(8), y + (deep - p.px(16)) / 2, None, small, palette.ink);
    let room = button.0 - p.px(8) - p.px(WORDS);
    let said = warning.fitted(&|text| p.text_width(text, small) <= room);
    let said = p.fit(&said, small, room);
    p.text(&said, p.px(WORDS), top + (high - p.px(16)) / 2, None, small, red_on(palette.paper, palette.ink));
    DISMISSES.lock().unwrap().push((button, warning.clone()));
}

/// The button that wakes a computer that does not answer, where its hardware address is known. After a press it says
/// for a minute that the signal was sent, since only the computer's own answer can say more.
fn wake_button(p: &mut Painter, address: &str, (x, from_right): (i32, bool), top: i32, accent: Rgb, on_accent: Rgb, soft: Rgb) {
    let small = p.small;
    if crate::wake::just_sent(address) {
        p.text(tr("Wake signal sent"), x, top + p.px(ROW / 2 - 8), from_right.then_some(x), small, soft);
    } else if crate::wake::known(address).is_some() {
        let words = tr("Wake");
        let (wide, high) = (p.text_width(words, small) + p.px(24), p.px(24));
        let y = top + (p.px(ROW) - high) / 2;
        let left = if from_right { x - wide } else { x };
        let place = (left, y, left + wide, y + high);
        p.tile(place, p.px(4), accent, 1.0);
        p.text(words, left + p.px(12), y + (high - p.px(16)) / 2, None, small, on_accent);
        WAKES.lock().unwrap().push((place, address.to_string()));
    }
}

/// The red for what needs a look, on a light and on a dark paper.
const WARN: [Rgb; 2] = [(0xd6, 0x27, 0x28), (0xf4, 0x5b, 0x5b)];

/// The red that can be read on a paper, at 4.5 to 1 or better as small words need it. No one red does on
/// both papers. A contrast theme can have a paper on which neither does; there the words take its ink.
fn red_on(paper: Rgb, ink: Rgb) -> Rgb {
    WARN.into_iter().find(|red| crate::look::contrast(*red, paper) >= 4.5).unwrap_or(ink)
}

/// The figure before the drive's name, so that a long mount such as /srv/dev-disk-by-uuid-... cuts the name and not the
/// figure, and no language puts two colons together.
fn space_on(d: &crate::drives::Drive) -> String {
    crate::lang::fill("{1} free on {0}", &[&d.name, &crate::sample::fmt_total(d.free)])
}

/// The line under a computer's name in the panel: whether it answers, or the space on its fullest drive, but for those
/// that stand in red under the row.
pub fn under_name(c: &crate::paint::Computer, quiet: bool) -> String {
    if quiet {
        return tr("Not answering").into();
    }
    let red: Vec<String> = shown_warnings(c).iter().map(|w| w.text()).collect();
    let plain = c.drives.drives.iter().filter(|d| !red.contains(&space_on(d))).cloned().collect();
    crate::drives::Drives { drives: plain, limits: c.drives.limits, ..Default::default() }.fullest().map(space_on).unwrap_or_default()
}

/// A switch: a rounded track, filled when on, with its knob at the right when on.
fn pill(p: &mut Painter, (l, t, r, b): (i32, i32, i32, i32), on: bool, accent: Rgb, soft: Rgb, knob_on: Rgb) {
    let h = b - t;
    let radius = h as f32 / 2.0;
    let knob = if on { (r - h / 2) as f32 } else { (l + h / 2) as f32 };
    for y in t..b {
        let mut cover = Vec::new();
        for x in l..r {
            let cy = t as f32 + radius;
            let cx = crate::within(x as f32 + 0.5, l as f32 + radius, r as f32 - radius);
            let d = ((x as f32 + 0.5 - cx).powi(2) + (y as f32 + 0.5 - cy).powi(2)).sqrt();
            let inside = (radius - d + 0.5).clamp(0.0, 1.0);
            let ring = (1.0 - (radius - 0.5 - d).abs()).clamp(0.0, 1.0);
            let dot = (radius * 0.55 - ((x as f32 + 0.5 - knob).powi(2) + (y as f32 + 0.5 - cy).powi(2)).sqrt() + 0.5).clamp(0.0, 1.0);
            cover.push((x, inside, ring, dot));
        }
        for (x, inside, ring, dot) in cover {
            if on {
                p.dot(x, y, accent, inside);
                p.dot(x, y, knob_on, dot);
            } else {
                p.dot(x, y, soft, ring);
                p.dot(x, y, soft, dot);
            }
        }
    }
}

/// Whether a place sits in the lower half of its screen, where the panel grows upward from its bottom.
unsafe fn low_on_screen(r: &RECT) -> bool {
    let work = work_of(r);
    (r.top + r.bottom) / 2 >= (work.top + work.bottom) / 2
}

unsafe fn dpi_of(window: HWND, near: RECT) -> u32 {
    let monitor = MonitorFromRect(&near, MONITOR_DEFAULTTONEAREST);
    let mut x = 0;
    let mut y = 0;
    if windows::Win32::UI::HiDpi::GetDpiForMonitor(monitor, windows::Win32::UI::HiDpi::MDT_EFFECTIVE_DPI, &mut x, &mut y).is_ok() && x > 0 {
        return x;
    }
    GetDpiForWindow(window).max(96)
}

pub extern "system" fn on_message(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let left = msg == WM_ACTIVATE && (wp.0 & 0xffff) as u32 == WA_INACTIVE;
    if left || matches!(msg, WM_LBUTTONDOWN | WM_NCLBUTTONDOWN | WM_RBUTTONDOWN | WM_NCRBUTTONDOWN) {
        unfocus();
    }
    unsafe {
        match msg {
            WM_ACTIVATE if left && !PINNED.load(Ordering::SeqCst) => {
                *LEFT_AT.lock().unwrap() = Some(std::time::Instant::now());
                let _ = ShowWindow(hwnd, SW_HIDE);
                LRESULT(0)
            }
            // Alt+F4 closes it as Esc does; Windows would end the window, and it could not open again.
            WM_KEYDOWN | WM_CLOSE if msg == WM_CLOSE || wp.0 == VK_ESCAPE.0 as usize => {
                unfocus();
                let _ = ShowWindow(hwnd, SW_HIDE);
                LRESULT(0)
            }
            WM_KEYDOWN => {
                on_key(VIRTUAL_KEY(wp.0 as u16), lp.0 >> 30 & 1 == 1);
                LRESULT(0)
            }
            WM_LBUTTONDOWN => {
                IGNORED.store(again(), Ordering::SeqCst);
                let (x, y) = ((lp.0 & 0xffff) as i16 as i32, ((lp.0 >> 16) & 0xffff) as i16 as i32);
                *PRESSED.lock().unwrap() = dismiss_at(x, y);
                *WAKE_PRESSED.lock().unwrap() = wake_at(x, y);
                LRESULT(0)
            }
            // Beside the buttons too, where it would take hold of the panel.
            WM_NCLBUTTONDOWN if again() => LRESULT(0),
            WM_LBUTTONUP if IGNORED.swap(false, Ordering::SeqCst) => LRESULT(0),
            WM_LBUTTONUP => {
                let (x, y) = ((lp.0 & 0xffff) as i16 as i32, ((lp.0 >> 16) & 0xffff) as i16 as i32);
                let pin = *PIN.lock().unwrap();
                let pressed = PRESSED.lock().unwrap().take();
                let woken = WAKE_PRESSED.lock().unwrap().take();
                if x >= pin.0 && x < pin.2 && y >= pin.1 && y < pin.3 {
                    PINNED.fetch_xor(true, Ordering::SeqCst);
                    CHANGED.store(true, Ordering::SeqCst);
                } else if let Some(address) = wake_at(x, y).filter(|a| woken.as_ref() == Some(a)) {
                    crate::wake::send(&address);
                    CHANGED.store(true, Ordering::SeqCst);
                } else if let Some(warning) = dismiss_at(x, y).filter(|w| pressed.is_some_and(|p| p.is(w))) {
                    crate::dismiss::dismiss(&warning);
                    *DISMISSED_AT.lock().unwrap() = Some(std::time::Instant::now());
                    CHANGED.store(true, Ordering::SeqCst);
                }
                LRESULT(0)
            }
            WM_RBUTTONUP | WM_NCRBUTTONUP => {
                let _ = PostMessageW(None, crate::MENU_ASKED, WPARAM(0), LPARAM(0));
                LRESULT(0)
            }
            WM_CONTEXTMENU | WM_NCRBUTTONDOWN => LRESULT(0),
            // The panel moves by any place but its buttons, and grows by its sides and its edge away from the taskbar.
            WM_NCHITTEST => {
                let mut at = POINT { x: (lp.0 & 0xffff) as i16 as i32, y: ((lp.0 >> 16) & 0xffff) as i16 as i32 };
                // Asked again when the pointer moves over the panel, and now and then without it moving.
                static POINTER: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(-1);
                if POINTER.swap(lp.0, Ordering::SeqCst) != lp.0 {
                    LOOKED.store(true, Ordering::SeqCst);
                }
                let mut rect = RECT::default();
                let _ = GetWindowRect(hwnd, &mut rect);
                let _ = ScreenToClient(hwnd, &mut at);
                let band = (6 * GetDpiForWindow(hwnd).max(96) / 96) as i32;
                if let Some(edge) = edge_at((at.x, at.y), (rect.right - rect.left, rect.bottom - rect.top), band, low_on_screen(&rect)) {
                    return LRESULT(edge as isize);
                }
                let pin = *PIN.lock().unwrap();
                let on_pin = at.x >= pin.0 && at.x < pin.2 && at.y >= pin.1 && at.y < pin.3;
                let on_button = on_pin || wake_at(at.x, at.y).is_some() || dismiss_at(at.x, at.y).is_some();
                LRESULT(if on_button { HTCLIENT } else { HTCAPTION } as isize)
            }
            WM_NCLBUTTONDBLCLK => LRESULT(0),
            WM_MOVING => {
                // Kept wholly on a screen while it is dragged.
                let r = &mut *(lp.0 as *mut RECT);
                *r = kept_on(*r, work_of(r));
                LRESULT(1)
            }
            WM_SIZING => {
                let r = &mut *(lp.0 as *mut RECT);
                let scale = GetDpiForWindow(hwnd).max(96) as f32 / 96.0;
                let heights = HEIGHTS.lock().unwrap().clone();
                let (place, rows, wide) = sized(wp.0 as u32, *r, work_of(r), scale, &heights, ROWS_BEFORE.load(Ordering::SeqCst), *LIMITS.lock().unwrap());
                *r = place;
                if let Some(rows) = rows {
                    SHOWN_ROWS.store(rows, Ordering::SeqCst);
                }
                if let Some(wide) = wide {
                    WIDE.store(wide, Ordering::SeqCst);
                    WIDENED.store(true, Ordering::SeqCst);
                }
                CHANGED.store(true, Ordering::SeqCst);
                LRESULT(1)
            }
            WM_ENTERSIZEMOVE => {
                SIZING.store(true, Ordering::SeqCst);
                ROWS_BEFORE.store(shown_rows(), Ordering::SeqCst);
                LRESULT(0)
            }
            // Drawn again at each new size, so that a person sees each step as they drag.
            WM_SIZE if SIZING.load(Ordering::SeqCst) => {
                let (w, h) = ((lp.0 & 0xffff) as i32, ((lp.0 >> 16) & 0xffff) as i32);
                if let Some((shared, mut p)) = SHARED.get().zip(Painter::new(w, h, GetDpiForWindow(hwnd).max(96) as f32 / 96.0)) {
                    let r = shared.lock().unwrap().clone();
                    draw_on(&mut p, &r, true, 1.0);
                    let _ = p.present(hwnd);
                }
                LRESULT(0)
            }
            WM_DPICHANGED => {
                // Made again at the new scale on the next refresh.
                CHANGED.store(true, Ordering::SeqCst);
                LRESULT(0)
            }
            WM_EXITSIZEMOVE => {
                SIZING.store(false, Ordering::SeqCst);
                if WIDENED.swap(false, Ordering::SeqCst) {
                    let _ = crate::save_number(WIDE_NAME, WIDE.load(Ordering::SeqCst) as u32);
                }
                let mut rect = RECT::default();
                let _ = GetWindowRect(hwnd, &mut rect);
                let low = low_on_screen(&rect);
                let edge = if low { rect.bottom } else { rect.top };
                *SPOT.lock().unwrap() = Some((rect.right, edge, low));
                crate::kept::save(PANEL_AT, &[rect.right, edge, low as i32]);
                let _ = crate::save_number(ROWS_NAME, shown_rows() as u32);
                CHANGED.store(true, Ordering::SeqCst);
                LRESULT(0)
            }
            WM_MOUSEWHEEL => {
                let notches = wheel_steps(&WHEEL_LEFT, ((wp.0 >> 16) & 0xffff) as i16 as isize);
                let first = FIRST.load(Ordering::SeqCst) as isize - notches;
                LOOKED.store(true, Ordering::SeqCst);
                // in_view keeps it short of the end when it next draws.
                FIRST.store(first.max(0) as usize, Ordering::SeqCst);
                CHANGED.store(true, Ordering::SeqCst);
                LRESULT(0)
            }
            WM_MOUSEACTIVATE => LRESULT(MA_ACTIVATE as isize),
            _ => DefWindowProcW(hwnd, msg, wp, lp),
        }
    }
}

/// The icon by the clock: tiny live bars for CPU, RAM and the GPU, the figures in its note, the panel on a click and
/// the meters' menu on a right click.
pub struct Tray {
    hwnd: HWND,
    /// The ID that Windows knows the icon by; none where it is known by the program's path and a number.
    id: Option<GUID>,
    /// The ID that this copy has, also while Windows refuses it.
    own: Option<GUID>,
    /// The icon was asked for without the ID, so one without it may be there.
    bare: bool,
    added: bool,
    /// It was by the clock before, in this run.
    was_there: bool,
    icon: Option<HICON>,
    restarted: u32,
    /// Whether the triangle stands, and when it was last drawn.
    marked: bool,
    /// Whether that triangle was drawn standing still.
    stands: bool,
    drawn: std::time::Instant,
}

impl Tray {
    pub unsafe fn create() -> Option<Tray> {
        Tray::with(icon_id(crate::store::packaged()))
    }

    unsafe fn with(id: Option<GUID>) -> Option<Tray> {
        // A hidden window of its own, not a message-only one, so that it hears when Explorer starts again.
        let hwnd = CreateWindowExW(
            WS_EX_TOOLWINDOW,
            TRAY_CLASS,
            w!("Taskbar System HUD"),
            WS_POPUP,
            0,
            0,
            0,
            0,
            None,
            None,
            Some(GetModuleHandleW(None).ok()?.into()),
            None,
        )
        .ok()?;
        let restarted = RegisterWindowMessageW(w!("TaskbarCreated"));
        Some(Tray { hwnd, id, own: id, bare: false, added: false, was_there: false, icon: None, restarted, marked: false, stands: false, drawn: std::time::Instant::now() })
    }

    pub fn restarted_message(&self) -> u32 {
        self.restarted
    }

    fn data(&self) -> NOTIFYICONDATAW {
        let data = NOTIFYICONDATAW { cbSize: size_of::<NOTIFYICONDATAW>() as u32, hWnd: self.hwnd, uID: ICON_ID, ..Default::default() };
        self.id.map_or(data, |id| NOTIFYICONDATAW { uFlags: NIF_GUID, guidItem: id, uID: BESIDE_ID, ..data })
    }

    /// Adds the icon as `data` or, where Windows refuses its ID, without one: another copy has it, or Windows holds it for
    /// another path. While Explorer takes no icon at all, the ID is kept for the next try.
    ///
    /// An icon that is there cannot be added. It is there when only the taskbar's scale changed, of which Windows says that the
    /// taskbar was made, and when Explorer was too busy to answer and added it all the same a moment later.
    unsafe fn add(&mut self, data: &mut NOTIFYICONDATAW) -> bool {
        // Without an ID it is known by this program's own window, so what is there is this one.
        let plain = |data: &NOTIFYICONDATAW| tell_explorer(NIM_ADD, data) || tell_explorer(NIM_MODIFY, data);
        if self.id.is_none() {
            return plain(data);
        }
        let mut bare = *data;
        bare.uFlags &= !NIF_GUID;
        (bare.guidItem, bare.uID) = (GUID::zeroed(), ICON_ID);
        // With an ID it can also be the icon of a run that ended without a word, whose clicks go to a window that is gone. So
        // one that this run has not seen there is taken away and added anew.
        if tell_explorer(NIM_ADD, data) || self.was_there && !self.bare && tell_explorer(NIM_MODIFY, data) || tell_explorer(NIM_DELETE, data) && tell_explorer(NIM_ADD, data) {
            if std::mem::take(&mut self.bare) {
                tell_explorer(NIM_DELETE, &bare);
            }
            return true;
        }
        self.bare = true;
        if !plain(&bare) {
            return false;
        }
        // One with the ID may have come meanwhile.
        tell_explorer(NIM_DELETE, data);
        self.id = None;
        *data = bare;
        true
    }

    /// Shows the icon or takes it away. After Explorer starts again, `again` puts it back.
    pub unsafe fn set(&mut self, on: bool, r: &Readings) {
        if on && !self.added {
            let mut data = self.data();
            data.uFlags |= NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_SHOWTIP;
            data.uCallbackMessage = FROM_ICON;
            data.hIcon = self.picture(r).unwrap_or_default();
            put(&mut data.szTip, &tip(r));
            if self.add(&mut data) {
                data.Anonymous.uVersion = NOTIFYICON_VERSION_4;
                tell_explorer(NIM_SETVERSION, &data);
                (self.added, self.was_there) = (true, true);
            }
        } else if !on && self.added {
            tell_explorer(NIM_DELETE, &self.data());
            (self.added, self.was_there) = (false, false);
        }
    }

    /// An ID that was refused is tried again.
    pub unsafe fn again(&mut self, r: &Readings) {
        self.added = false;
        self.id = self.own;
        self.set(true, r);
    }

    /// Keeps the icon up with the readings; `shown` are the last it has shown. Explorer is given a copy of them, because it can
    /// take many seconds to answer, and nobody who has readings to put there or to take may wait for it.
    pub unsafe fn follow(&mut self, shared: &std::sync::Mutex<Readings>, shown: &mut u64, explorer_again: bool) {
        let r = {
            let now = shared.lock().unwrap();
            (explorer_again || now.seq != *shown).then(|| now.clone())
        };
        let Some(r) = r else { return self.pulse(shared) };
        *shown = r.seq;
        if explorer_again {
            self.again(&r);
        }
        // The icon stays by the clock whether or not the meters are on the taskbar.
        self.set(true, &r);
        self.update(&r);
    }

    /// New bars and figures, once a second.
    pub unsafe fn update(&mut self, r: &Readings) {
        if !self.added {
            return;
        }
        let mut data = self.data();
        data.uFlags |= NIF_ICON | NIF_TIP | NIF_SHOWTIP;
        data.hIcon = self.picture(r).unwrap_or_default();
        put(&mut data.szTip, &tip(r));
        if !tell_explorer(NIM_MODIFY, &data) {
            self.added = false;
        }
    }

    /// While the triangle pulses, the icon is drawn again ten times a second, which is smooth enough for a slow pulse
    /// and little for Explorer to do. Where Windows lets nothing move it is drawn once more, at full strength, and then
    /// only with new readings; Windows is asked each time, so a change of its setting counts at once.
    pub unsafe fn pulse(&mut self, shared: &std::sync::Mutex<Readings>) {
        if !self.added || !self.marked || self.drawn.elapsed() < std::time::Duration::from_millis(95) {
            return;
        }
        if self.stands && !crate::paint::animations_on() {
            return;
        }
        let mut data = self.data();
        data.uFlags |= NIF_ICON;
        let r = shared.lock().unwrap().clone();
        data.hIcon = self.picture(&r).unwrap_or_default();
        tell_explorer(NIM_MODIFY, &data);
    }

    /// A notice from the icon by the clock, without a sound; Windows holds it back while do-not-disturb is on. A click
    /// on it opens the panel. False when it could not be shown, so that it waits.
    pub unsafe fn notify(&mut self, text: &str, warning: bool) -> bool {
        if !self.added {
            return false;
        }
        let mut data = self.data();
        data.uFlags |= NIF_INFO;
        put(&mut data.szInfoTitle, "Taskbar System HUD");
        put(&mut data.szInfo, text);
        data.dwInfoFlags = if warning { NIIF_WARNING } else { NIIF_INFO } | NIIF_NOSOUND | NIIF_RESPECT_QUIET_TIME;
        tell_explorer(NIM_MODIFY, &data)
    }

    fn which(&self) -> NOTIFYICONIDENTIFIER {
        NOTIFYICONIDENTIFIER { cbSize: size_of::<NOTIFYICONIDENTIFIER>() as u32, hWnd: self.hwnd, uID: ICON_ID, guidItem: self.id.unwrap_or(GUID::zeroed()) }
    }

    /// Where the icon is on the screen, for the panel.
    pub unsafe fn place(&self) -> Option<RECT> {
        Shell_NotifyIconGetRect(&self.which()).ok()
    }

    unsafe fn picture(&mut self, r: &Readings) -> Option<HICON> {
        let dpi = crate::taskbar().map_or(96, |t| GetDpiForWindow(t).max(96));
        let size = GetSystemMetricsForDpi(SM_CXSMICON, dpi).max(16);
        let mut pixels = bars(r, size);
        self.marked = r.computers.iter().any(|c| !c.trouble.is_empty());
        self.drawn = std::time::Instant::now();
        if self.marked {
            let moving = crate::paint::animations_on();
            put_mark(&mut pixels, size, crate::mark::icon_now(moving));
            self.stands = !moving;
        }
        let icon = icon_of(&pixels, size)?;
        if let Some(old) = self.icon.replace(icon) {
            let _ = DestroyIcon(old);
        }
        Some(icon)
    }
}

impl Drop for Tray {
    fn drop(&mut self) {
        unsafe {
            if self.added {
                tell_explorer(NIM_DELETE, &self.data());
            }
            if let Some(icon) = self.icon.take() {
                let _ = DestroyIcon(icon);
            }
        }
    }
}

fn put(into: &mut [u16], text: &str) {
    let wide: Vec<u16> = text.encode_utf16().take(into.len() - 1).collect();
    into[..wide.len()].copy_from_slice(&wide);
    into[wide.len()] = 0;
}

/// The icon's note: this computer's figures, then each other computer's on the taskbar, as many as fit in the 127
/// characters Windows allows.
pub fn tip(r: &Readings) -> String {
    let pct = |t: &crate::sample::Track| t.last().map_or("\u{2013}".to_string(), |v| format!("{v:.0}%"));
    let me = &r.computers[0];
    // What the triangle stands for comes first, cut to leave room for the figures.
    let mut lines: Vec<String> = r.computers.iter().flat_map(|c| &c.trouble).take(1).map(|t| format!("\u{26a0} {}", crate::paint::cut(t, 75))).collect();
    lines.extend([format!("CPU {} \u{b7} RAM {}{}", pct(&me.cpu), pct(&me.ram), me.gpu.last().map(|g| format!(" \u{b7} GPU {g:.0}%")).unwrap_or_default())]);
    if let Some((down, up)) = me.net_detail {
        lines.push(format!("\u{2193} {}  \u{2191} {}", fmt_rate(down), fmt_rate(up)));
    }
    for (c, _) in rows(r).into_iter().skip_while(|(c, _)| *c == 0) {
        let other = &r.computers[c];
        let name = crate::paint::cut(&other.label(), 16);
        lines.push(format!("{name}: CPU {} \u{b7} RAM {}", pct(&other.cpu), pct(&other.ram)));
    }
    let mut text = String::new();
    for line in lines {
        let next = if text.is_empty() { line } else { format!("{text}\n{line}") };
        if next.encode_utf16().count() > 127 {
            break;
        }
        text = next;
    }
    text
}

/// A Windows icon of these premultiplied pixels. An icon's colours are plain, not premultiplied: Windows multiplies
/// them itself, so handing them over as they are showed every half-clear part too dark.
unsafe fn icon_of(pixels: &[u32], size: i32) -> Option<HICON> {
    let plain = |v: u32| {
        let a = v >> 24;
        let part = |shift: u32| ((v >> shift & 255) * 255 + a / 2).checked_div(a).unwrap_or(0).min(255) << shift;
        a << 24 | part(16) | part(8) | part(0)
    };
    let pixels: Vec<u32> = pixels.iter().map(|v| plain(*v)).collect();
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: size,
            biHeight: -size,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut bits = std::ptr::null_mut();
    let color = CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut bits, None, 0).ok()?;
    std::ptr::copy_nonoverlapping(pixels.as_ptr(), bits as *mut u32, pixels.len());
    let mask = CreateBitmap(size, size, 1, 1, None);
    let made = CreateIconIndirect(&ICONINFO { fIcon: TRUE, hbmMask: mask, hbmColor: color, ..Default::default() });
    let _ = DeleteObject(color.into());
    let _ = DeleteObject(mask.into());
    made.ok()
}

/// The icon's picture, premultiplied, top row first: a bar for CPU, RAM and, if there is one, the GPU, each filled to
/// its figure, in the heat colours when a temperature is shown.
pub fn bars(r: &Readings, size: i32) -> Vec<u32> {
    let me = &r.computers[0];
    let palette = crate::look::Palette::plain(!r.light);
    let mut meters = vec![(CPU, me.cpu.last(), palette.series[0]), (RAM, me.ram.last(), palette.series[2])];
    if me.gpu.last().is_some() {
        meters.push((GPU, me.gpu.last(), palette.series[1]));
    }
    let n = meters.len() as i32;
    let gap = (size / 16).max(1);
    let bar = (size - gap * (n + 1)) / n;
    let left = (size - (bar * n + gap * (n - 1))) / 2;
    let (track, faint) = crate::paint::bar_grey(r.light);
    let mut pixels = vec![0u32; (size * size) as usize];
    let put = |pixels: &mut Vec<u32>, x: i32, y: i32, (red, green, blue): Rgb, alpha: f32| {
        let a = alpha.clamp(0.0, 1.0);
        let c = |v: u8| (v as f32 * a).round() as u32;
        pixels[(y * size + x) as usize] = ((a * 255.0).round() as u32) << 24 | c(red) << 16 | c(green) << 8 | c(blue);
    };
    for (i, (m, value, plain)) in meters.into_iter().enumerate() {
        let color = r.heat(m).map_or(plain, |h| crate::paint::heat_color_of(h.1, r.light));
        let x0 = left + i as i32 * (bar + gap);
        let filled = (value.unwrap_or(0.0).clamp(0.0, 100.0) / 100.0 * (size - 2) as f64).round() as i32;
        let filled = if value.is_some() { filled.max(1) } else { 0 };
        for y in 1..size - 1 {
            let lit = size - 1 - y <= filled;
            for x in x0..x0 + bar {
                if lit {
                    put(&mut pixels, x, y, color, 1.0);
                } else {
                    put(&mut pixels, x, y, track, faint);
                }
            }
        }
    }
    pixels
}

/// The triangle in the icon's top right corner, half the icon wide, over what is there, as strongly as given.
pub fn put_mark(pixels: &mut [u32], size: i32, strength: f32) {
    let wide = size as f32 / 2.0;
    let left = size as f32 - wide;
    for y in 0..(wide * crate::mark::TALL).ceil() as i32 {
        for x in left as i32..size {
            let (gold, edge) = crate::mark::cover(x as f32 + 0.5 - left, y as f32 + 0.5, wide);
            let (gold, edge) = (gold * strength, edge * strength);
            let keep = 1.0 - gold - edge;
            let v = &mut pixels[(y * size + x) as usize];
            let part = |shift: u32, g: u8, e: u8| {
                let under = (*v >> shift & 255) as f32;
                ((under * keep + g as f32 * gold + e as f32 * edge).round() as u32).min(255) << shift
            };
            let (g, e) = (crate::mark::GOLD, crate::mark::OUTLINE);
            *v = part(24, 255, 255) | part(16, g.0, e.0) | part(8, g.1, e.1) | part(0, g.2, e.2);
        }
    }
}

pub extern "system" fn on_tray_message(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        if msg == FROM_ICON {
            match (lp.0 & 0xffff) as u32 {
                ICON_CLICKED => {
                    let _ = PostMessageW(None, OPEN, WPARAM(ICON_CLICK), LPARAM(0));
                }
                ICON_KEYED => {
                    let _ = PostMessageW(None, OPEN, WPARAM(KEY), LPARAM(0));
                }
                NOTICE_CLICKED => {
                    let _ = PostMessageW(None, OPEN, WPARAM(NOTICE_CLICK), LPARAM(0));
                }
                WM_CONTEXTMENU => {
                    let _ = PostMessageW(None, crate::MENU_ASKED, WPARAM(0), LPARAM(0));
                }
                _ => {}
            }
            return LRESULT(0);
        }
        DefWindowProcW(hwnd, msg, wp, lp)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two screens one above the other: a panel at the very top of the lower one stays there.
    #[test]
    fn a_panel_at_the_top_of_a_lower_screen_stays_on_it() {
        assert_eq!((corner_of((900, 0, false)).top, corner_of((900, 1080, true)).top), (0, 1079));
    }

    /// Whatever width was kept, and however long Right is held down, the panel opens wholly on its screen, or from the left
    /// edge of one that is narrower than the panel can be.
    #[test]
    fn a_panel_as_wide_as_its_screen_opens_on_it() {
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        let _own = crate::trial::Settings::new("panel-wide");
        let mut r = readings();
        r.warm = u128::MAX;
        let bits = crate::remote::bits;
        r.everyone = Modules(0b1111 | bits(0) | crate::remote::gpu_bit(0) | bits(1) | bits(2));
        let mut whole = 0;
        for (across, down) in [(0, 0), (320, 200), (800, 600), (1366, 728), (1080, 1880), (1920, 1040), (2560, 1528), (3840, 2100), (7680, 4260)] {
            for scale in [1.0f32, 1.25, 1.5, 1.75, 2.0, 3.0, 5.0] {
                for (left, top) in [(0, 0), (-across, 40)] {
                    let work = RECT { left, top, right: left + across, bottom: top + down };
                    let icon = RECT { left: work.right - 60, top: work.bottom + 2, right: work.right - 20, bottom: work.bottom + 30 };
                    for spot in [None, Some((work.right, work.bottom, true)), Some((left + 100, top, false)), Some((90_000, -90_000, true))] {
                        for kept in [0, LEAST, 900, across, across - 8, 2600, 10_000] {
                            WIDE.store(kept.max(0), Ordering::SeqCst);
                            for key in 0..3 {
                                let at = placed(&r, icon, spot, work, scale);
                                if at.right - at.left <= across {
                                    assert!(at.left >= work.left && at.right <= work.right, "{kept} on {across} at {scale}, key {key}: {at:?}");
                                    whole += (at.right - at.left + 16 > across) as i32;
                                } else {
                                    assert_eq!(at.left, work.left, "{kept} on {across} at {scale}, key {key}");
                                }
                                *LIMITS.lock().unwrap() = limits(&r);
                                DRAWN.store(size(&r).0, Ordering::SeqCst);
                                (0..60).for_each(|_| on_key(VK_RIGHT, true));
                            }
                        }
                    }
                }
            }
        }
        assert!(whole > 100, "{whole} were as wide as their screen");
        WIDE.store(0, Ordering::SeqCst);
        *ROOM.lock().unwrap() = (100_000, 100_000);
    }

    /// While an edge is dragged the panel is drawn at the window's size, and a warning that comes just then makes the rows
    /// higher than that.
    #[test]
    fn rows_beyond_the_canvas_are_cut_off_at_its_edge() {
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        // All rows, whatever a test before this one has left.
        WIDE.store(0, Ordering::SeqCst);
        FIRST.store(0, Ordering::SeqCst);
        SHOWN_ROWS.store(MOST_ROWS, Ordering::SeqCst);
        *ROOM.lock().unwrap() = (100_000, 100_000);
        let mut r = readings();
        for i in 0..80 {
            let v = Some(if i % 2 == 0 { 0.0 } else { 100.0 });
            r.computers[2].cpu.push(v);
            r.computers[0].cpu.push(v);
        }
        let (w, h) = size(&r);
        for (across, down) in [(w, h - 30), (w, HEAD + ROW + 10), (w - 300, h), (60, 40), (1, 1)] {
            for scale in [1.0, 1.5] {
                let mut p = unsafe { Painter::new(across, down, scale) }.unwrap();
                draw_on(&mut p, &r, true, 1.0);
                draw_on(&mut p, &r, false, 0.5);
            }
        }
    }

    /// The panel can be dragged anywhere but never off a screen, and is made taller or shorter in whole rows.
    #[test]
    fn the_panel_stays_on_its_screen_and_resizes_in_rows() {
        let work = RECT { left: 0, top: 0, right: 1920, bottom: 1032 };
        let r = |l, t| RECT { left: l, top: t, right: l + 400, bottom: t + 300 };
        assert_eq!(kept_on(r(100, 100), work), r(100, 100));
        assert_eq!(kept_on(r(-250, 900), work), r(0, 732));
        assert_eq!(kept_on(r(1800, -40), work), r(1520, 0));
        // A second screen to the left, with negative places.
        let left = RECT { left: -1280, top: 0, right: 0, bottom: 984 };
        assert_eq!(kept_on(r(-100, 50), left), r(-400, 50));
        // Larger than the screen: its top left corner stays on.
        let tall = RECT { left: 10, top: -50, right: 410, bottom: 1950 };
        assert_eq!((kept_on(tall, work).left, kept_on(tall, work).top), (10, 0));
        // Rows: whole ones, at least one, at most every computer, whatever stands under them.
        let heights = [ROW, ROW + under_row(2), ROW, ROW, ROW + under_row(9), ROW];
        let high = |range: std::ops::Range<usize>| HEAD + EDGE + heights[range].iter().sum::<i32>();
        for (rows, off) in [(1, -20), (2, 10), (3, -25), (4, 25), (5, 0), (6, 400)] {
            assert_eq!(rows_for(high(0..rows) + off, &heights, 0, 9999), rows, "{rows}");
        }
        assert_eq!(rows_for(10, &[], 0, 9999), 1);
        // The rows in view are never higher than the room there is, and the last one can be reached.
        for room in (ROW..700).step_by(7) {
            for first in 0..9 {
                let seen = view(&heights, first, 4, room);
                let sum: i32 = heights[seen.clone()].iter().sum();
                assert!(!seen.is_empty() && seen.len() <= 4 && (sum <= room || seen.len() == 1), "{room} {first}: {seen:?}");
                assert!(first < 5 || seen.end == 6, "{room} {first}: {seen:?}");
            }
        }
        assert_eq!(view(&[], 3, 8, 500), 0..0);
    }

    /// Tests that draw or drag the panel change what the whole program knows of it, so they go one at a time.
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());

    /// The panel is taken hold of at its sides, at the edge that sets the rows, and at the corners between.
    #[test]
    fn the_panel_has_sides_to_take_hold_of() {
        let at = |x, y, low| edge_at((x, y), (400, 300), 6, low);
        assert_eq!([at(2, 150, true), at(397, 150, true), at(200, 2, true), at(200, 298, true), at(200, 150, true)], [Some(HTLEFT), Some(HTRIGHT), Some(HTTOP), None, None]);
        assert_eq!([at(2, 2, true), at(397, 2, true), at(2, 298, true)], [Some(HTTOPLEFT), Some(HTTOPRIGHT), Some(HTLEFT)]);
        assert_eq!([at(2, 298, false), at(397, 298, false), at(200, 298, false), at(200, 2, false)], [Some(HTBOTTOMLEFT), Some(HTBOTTOMRIGHT), Some(HTBOTTOM), None]);
    }

    /// A dragged side moves alone, within what the rows need and the screen has, at any scale; a side leaves the
    /// rows alone, the edge leaves the width, and a corner sets both.
    #[test]
    fn a_dragged_side_sets_the_width() {
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        FIRST.store(0, Ordering::SeqCst);
        let work = RECT { left: 0, top: 0, right: 1920, bottom: 1032 };
        let heights = [ROW; 5];
        for scale in [1.0, 1.25, 1.5, 2.0f32] {
            let px = |v: i32| (v as f32 * scale).round() as i32;
            let r = |l, t, rt, b| RECT { left: l, top: t, right: rt, bottom: b };
            let drag = |edge, from| sized(edge, from, work, scale, &heights, 3, (352, 700));
            let high = px(HEAD + EDGE + 3 * ROW);
            let start = r(1800 - px(500), 1000 - high, 1800, 1000);
            assert_eq!(drag(WMSZ_LEFT, start), (start, None, Some(500)));
            let (narrow, _, wide) = drag(WMSZ_LEFT, RECT { left: 1790, ..start });
            assert_eq!((narrow.left, narrow.right, wide), (1800 - px(352), 1800, Some(352)), "its right side stays");
            let (broad, rows, wide) = drag(WMSZ_RIGHT, r(10, 10, 1900, 300));
            assert_eq!((broad.left, broad.right, broad.bottom, rows, wide), (10, 10 + px(700), 300, None, Some(700)));
            let (edge, ..) = drag(WMSZ_RIGHT, r(1920 - px(400), 10, 2600, 300));
            assert!(edge.right <= 1920 && edge.right > 1916, "{edge:?}");
            let (corner, rows, wide) = drag(WMSZ_TOPLEFT, r(1800 - px(420), 1000 - high - px(20), 1800, 1000));
            assert_eq!((corner, rows, wide), (r(1800 - px(420), 1000 - high, 1800, 1000), Some(3), Some(420)));
            assert_eq!(drag(WMSZ_BOTTOM, r(10, 10, 700, 10 + px(HEAD + EDGE + 2 * ROW))).1, Some(2));
        }
    }

    /// A corner dragged sideways leaves the number of rows that was chosen, where the screen has room for
    /// fewer, and where fewer computers are listed. One dragged up or down sets it.
    #[test]
    fn a_corner_dragged_sideways_keeps_the_rows() {
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        FIRST.store(0, Ordering::SeqCst);
        let mut warned = [ROW; 8];
        warned[1] += under_row(2);
        for (heights, seen) in [(&[ROW; 8][..], 5), (&warned[..], 4), (&[ROW; 3][..], 3)] {
            let work = RECT { left: 0, top: 0, right: 1366, bottom: HEAD + EDGE + 5 * ROW + 30 };
            let high = |rows: usize| HEAD + EDGE + heights[..rows].iter().sum::<i32>();
            let start = RECT { left: 400, top: 10, right: 1300, bottom: 10 + high(seen) };
            let drag = |up: i32| sized(WMSZ_BOTTOMRIGHT, RECT { bottom: start.bottom - up, ..start }, work, 1.0, heights, 8, (352, 1500));
            for up in [0, 5, -5] {
                assert_eq!(drag(up), (start, Some(8), Some(900)), "{seen} in view, {up} up");
            }
            assert_eq!(drag(heights[seen - 1]).1, Some(seen - 1));
        }
    }

    /// The red words can be read on each paper, by the rule for small text.
    #[test]
    fn the_red_words_stand_out_on_both_papers() {
        use crate::look::{contrast, Palette};
        for p in [Palette::plain(false), Palette::plain(true)] {
            let red = red_on(p.paper, p.ink);
            assert!(contrast(red, p.paper) >= 4.5 && red.0 > 0xd0 && red.1 < 0x80, "dark {}: {:.2}", p.dark, contrast(red, p.paper));
        }
        for (paper, ink) in [((0, 0, 0), (255, 255, 255)), ((255, 255, 255), (0, 0, 0)), ((0x80, 0x80, 0x80), (0, 0, 0))] {
            assert!(contrast(red_on(paper, ink), paper) >= 4.5, "{paper:?}");
        }
        assert_eq!(red_on((0x80, 0x80, 0x80), (0, 0, 0)), (0, 0, 0));
    }

    /// Above a taskbar at the bottom, the row over the line that is dismissed comes down under the pointer.
    /// The second half of a double click does nothing there, neither on Wake nor on the pin, and the next click does.
    /// What was dismissed takes no place from a restart or updates that wait.
    #[test]
    fn a_gray_line_pushes_no_restart_out() {
        let more = crate::more::More {
            disk: Some((1.0, 1.0)),
            battery: Some(crate::more::Battery { charge: 80, plugged: true, health: Some(62), ups: false, draining: false }),
            uptime: Some(9000),
            updates: Some(3),
            restart: true,
            ..Default::default()
        };
        let unwarned = vec![Warning::for_test("Battery worn (62%)", "", "", 1)];
        let c = crate::paint::Computer { more, unwarned, ..Default::default() };
        let lines = crate::paint::plain_lines(&c, 9, &|_| true);
        assert_eq!(lines[3..], ["Restart needed \u{b7} Updates waiting: 3", "Battery worn (62%)"]);
        assert_eq!(crate::paint::plain_lines(&c, 3, &|_| true), [&lines[..2], &lines[3..4]].concat(), "without the uptime");
    }

    #[test]
    fn a_double_click_on_dismiss_presses_nothing_else() {
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        let address = "192.0.2.91:8770";
        crate::wake::keep_for_test(address, [0, 1, 2, 3, 4, 5]);
        let mut r = readings();
        r.computers[2].address = address.into();
        r.computers[2].cpu = Default::default();
        r.computers[2].warnings = vec![Warning::for_test("No answer for 3 hours", "", "", 0x91_0000)];
        WIDE.store(420, Ordering::SeqCst);
        let mut p = unsafe { Painter::new(size(&r).0, size(&r).1, 1.0) }.unwrap();
        draw_on(&mut p, &r, true, 1.0);
        let middle = |(l, t, right, b): (i32, i32, i32, i32)| LPARAM((((t + b) / 2) << 16 | ((l + right) / 2)) as isize);
        let click = |at: LPARAM| [WM_LBUTTONDOWN, WM_LBUTTONUP].map(|m| on_message(HWND::default(), m, WPARAM(0), at));
        let (dismiss, wake, pin) = (middle(DISMISSES.lock().unwrap()[0].0), middle(WAKES.lock().unwrap()[0].0), middle(*PIN.lock().unwrap()));
        let pinned = PINNED.load(Ordering::SeqCst);
        *DISMISSED_AT.lock().unwrap() = None;
        click(dismiss);
        for place in [wake, pin] {
            *DISMISSED_AT.lock().unwrap() = Some(std::time::Instant::now());
            click(place);
            assert!(!crate::wake::just_sent(address) && PINNED.load(Ordering::SeqCst) == pinned, "the second half of a double click");
        }
        // Nor does it take hold of the panel. Windows would run a loop of its own there until the button is let go.
        *DISMISSED_AT.lock().unwrap() = Some(std::time::Instant::now());
        assert!(again());
        *DISMISSED_AT.lock().unwrap() = None;
        assert!(!again());
        click(pin);
        assert_ne!(PINNED.swap(pinned, Ordering::SeqCst), pinned, "a click of its own counts");
        WIDE.store(0, Ordering::SeqCst);
    }

    /// The four steps in their order as the panel narrows. At every width between its narrowest and its widest the
    /// meters, the names before them and the column after them stand clear of each other.
    #[test]
    fn a_narrower_panel_shows_less_in_four_steps() {
        let mut r = readings();
        r.everyone = Modules(0b1111 | crate::remote::bits(0) | crate::remote::gpu_bit(0) | crate::remote::bits(1));
        let (least, most) = limits(&r);
        let mut steps = Vec::new();
        for wide in (least..=most).rev() {
            let (step, graph, name) = step_at(&r, wide);
            if steps.last() != Some(&step) {
                steps.push(step);
            }
            let meters = match step {
                Step::Whole => graphs_wide(&r, graph) + DETAIL,
                Step::Graphs => graphs_wide(&r, graph),
                Step::Minis => MINI + figures_wide(&r),
                Step::Figures => figures_wide(&r),
            };
            assert!(name >= NAME && name + meters + EDGE <= wide, "{wide}: {step:?} {graph} {name} {meters}");
            assert!(!matches!(step, Step::Whole | Step::Graphs) || (GRAPH_SHORTEST..=GRAPH_LONGEST).contains(&graph));
            // Where the graphs can grow, nothing is left over but less than a unit for each of them.
            assert!(graph == GRAPH_LONGEST || !matches!(step, Step::Whole | Step::Graphs) || wide - name - meters - EDGE < 4, "{wide}");
        }
        assert_eq!(steps, [Step::Whole, Step::Graphs, Step::Minis, Step::Figures]);
        // This computer with one meter is still wide enough for the top line.
        r.everyone = Modules(1);
        assert_eq!(limits(&r).0, LEAST);
    }

    /// The first opening is as wide as before the panel could be made narrower, and a width set by hand holds, also on a
    /// screen too small for it, where it is only shown narrower.
    #[test]
    fn the_panel_opens_as_wide_as_it_was() {
        let mut r = readings();
        r.everyone = Modules(0b1111 | crate::remote::bits(0) | crate::remote::gpu_bit(0));
        let whole = NAME + graphs_wide(&r, GRAPH) + DETAIL + EDGE;
        assert_eq!(whole, 856, "as in 1.1.0");
        for (across, scale, wide) in [(1920, 1.0, whole), (1920, 2.0, whole), (1080, 1.5, whole - DETAIL), (1440, 2.0, whole - DETAIL), (1280, 1.5, whole - DETAIL), (1200, 2.0, 584)] {
            let now = shape(&r, 0, ((across as f32 / scale) as i32, 900));
            assert_eq!((now.wide, now.step), (wide, if wide == whole { Step::Whole } else { Step::Graphs }), "{across} at {scale}");
        }
        assert_eq!([400, 700, 1200].map(|chosen| shape(&r, chosen, (1920, 900)).wide), [400, 700, 1200]);
        assert_eq!((shape(&r, 1200, (640, 900)).wide, shape(&r, 100, (1920, 900)).wide), (640, 352));
    }

    /// Everything the narrowest panel has to hold fits it in every language and at every scale: the top line, the names'
    /// column, the Wake button, and each warning beside its button. A long name gives way to what is said of it.
    #[test]
    fn nothing_is_cut_in_the_narrowest_panel() {
        use crate::lang::Lang;
        for dpi in [96u32, 120, 144, 168, 192] {
            let p = unsafe { Painter::new(8, 8, dpi as f32 / 96.0) }.unwrap();
            let (small, px) = (p.small, |v| p.px(v));
            for lang in Lang::ALL {
                let wide = |text: &str| p.text_width(text, small);
                let top = px(EDGE + 4) + wide(lang.tr("All computers")) + px(8 + 36) + wide(lang.tr("Keep open")) + px(EDGE + 4);
                assert!(top <= px(LEAST), "{dpi} {lang:?}: the top line, {top}");
                let names = px(NAME) - px(EDGE + 4);
                assert!(p.text_width(lang.tr("This computer"), p.bold) <= names && wide(lang.tr("Not answering")) <= names, "{dpi} {lang:?}");
                let space = lang.fill("{1} free on {0}", &[&"C:", &"210.0 GB"]);
                assert!(wide(&space) <= names, "{dpi} {lang:?}: {space}, {} in {names}", wide(&space));
                assert!(wide(lang.tr("Wake signal sent")).max(wide(lang.tr("Wake")) + px(24)) <= px(LEAST - EDGE - 4) - px(NAME), "{dpi} {lang:?}");
                let room = px(LEAST) - px(EDGE + 4) - wide(lang.tr("Dismiss")) - px(16) - px(8) - px(WORDS);
                let time = crate::warn::time_in(lang, 23 * 3600 + 59 * 60);
                let guard = |part: &'static str| lang.tr(part);
                for (text, with) in [
                    ("No answer for {0}", [time.as_str(), ""]),
                    ("{1} free on {0}", ["/srv/media", "210.0 GB"]),
                    ("Disk {0} is failing", ["WD Red", ""]),
                    ("Disk {0} has a problem", ["WD Red", ""]),
                    ("RAID {0} is not running", ["md127", ""]),
                    ("RAID {0} is missing a disk", ["md127", ""]),
                    ("{0} keeps restarting", ["jellyfin", ""]),
                    ("{0} is not healthy", ["jellyfin", ""]),
                    ("{0} stopped with an error", ["jellyfin", ""]),
                    ("{0} too hot: {1}", ["CPU", "210 \u{b0}F"]),
                    ("Battery {0}%", ["18", ""]),
                    ("UPS {0}%, power out", ["100", ""]),
                    ("Battery worn ({0}%)", ["69", ""]),
                    ("{0}: not running", ["MSSQLSERVER", ""]),
                    ("{0}: no answer", [lang.tr("Internet"), ""]),
                    ("{0}: no answer", [lang.tr("Router"), ""]),
                    ("{0} needs attention", [guard(crate::watched::ANTIVIRUS), ""]),
                    ("{0} off", [guard(crate::watched::FIREWALL), ""]),
                    ("and {0} more", ["99", ""]),
                ] {
                    let said = lang.fill(text, &[&with[0], &with[1]]);
                    assert!(wide(&said) <= room, "{dpi} {lang:?}: {said}, {} in {room}", wide(&said));
                }
            }
        }
    }

    /// The drives of one computer and more, as the readings hand them to the panel, with nothing dismissed.
    fn with_warnings(r: &mut Readings) {
        let quiet: Vec<_> = r.computers[1..].iter().map(|c| c.host.as_deref().filter(|h| *h == "laptop").map(|_| crate::warn::Quiet { seconds: 11_400, charge: None })).collect();
        let facts = crate::alert::facts_by(&r.computers, &quiet, Default::default());
        let mut board = crate::dismiss::Board::default();
        let mut now = crate::alert::causes(&facts);
        board.look(0, &Default::default(), &[], &mut now, &[]);
        let found = board.warnings(1000, &now, &facts);
        for (c, warnings) in r.computers.iter_mut().zip(found) {
            c.warnings = warnings;
        }
    }

    /// Each warning has a line under its computer's row and a button that takes that one away, at once and at
    /// every width. The other lines stay, and the second half of a double click does not take the next.
    #[test]
    fn dismiss_takes_its_own_line_away() {
        use crate::drives::Drive;
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        for (n, step) in [(0, Step::Whole), (600, Step::Graphs), (420, Step::Minis), (352, Step::Figures)] {
            let mut r = readings();
            r.computers[2].address = format!("nas{n}:1");
            r.computers[2].drives.drives = ["/", "/home", "/srv"].map(|d| Drive { name: d.into(), total: 1000 << 30, free: 90 << 30 }).to_vec();
            r.computers[2].drives.limits = crate::drives::Limits { percent: 10, gb: 0, both: false };
            with_warnings(&mut r);
            WIDE.store(n, Ordering::SeqCst);
            assert_eq!(shape_now(&r).step, step);
            let draw = |r: &Readings| {
                let (w, h) = size(r);
                let mut p = unsafe { Painter::new(w, h, 1.0) }.unwrap();
                draw_on(&mut p, r, true, 1.0);
                (h, DISMISSES.lock().unwrap().iter().map(|(at, w)| (*at, w.text())).collect::<Vec<_>>())
            };
            let (high, lines) = draw(&r);
            assert_eq!(high, HEAD + 2 * ROW + 3 * WARNING + UNDER + EDGE);
            assert_eq!(lines.iter().map(|l| l.1.as_str()).collect::<Vec<_>>(), ["90.0 GB free on /", "90.0 GB free on /home", "90.0 GB free on /srv"]);
            assert_eq!(under_name(&r.computers[2], false), "", "the line in red says it");
            assert!(lines.iter().all(|((l, t, right, b), _)| *l > WORDS && *right <= size(&r).0 - EDGE && b - t >= 16));
            let click = |(l, t, _, _): (i32, i32, i32, i32)| {
                let at = LPARAM(((t + 4) << 16 | (l + 4)) as isize);
                for m in [WM_LBUTTONDOWN, WM_LBUTTONUP] {
                    on_message(HWND::default(), m, WPARAM(0), at);
                }
            };
            *DISMISSED_AT.lock().unwrap() = None;
            click(lines[1].0);
            let (lower, left) = draw(&r);
            assert_eq!((high - lower, left.iter().map(|l| l.1.as_str()).collect::<Vec<_>>()), (WARNING, vec!["90.0 GB free on /", "90.0 GB free on /srv"]));
            // Drawing takes its time in a test, so the moment is set again.
            assert!(DISMISSED_AT.lock().unwrap().replace(std::time::Instant::now()).is_some());
            click(lines[1].0);
            assert_eq!(draw(&r).1.len(), 2, "the second half of a double click");
            // The mouse goes down on one line and up on another.
            *DISMISSED_AT.lock().unwrap() = None;
            let point = |(l, t, _, _): (i32, i32, i32, i32)| LPARAM(((t + 4) << 16 | (l + 4)) as isize);
            on_message(HWND::default(), WM_LBUTTONDOWN, WPARAM(0), point(left[0].0));
            on_message(HWND::default(), WM_LBUTTONUP, WPARAM(0), point(left[1].0));
            assert_eq!(draw(&r).1.len(), 2);
        }
        WIDE.store(0, Ordering::SeqCst);
    }

    /// A key goes down in the panel: a new press, not one that is held.
    fn key(k: VIRTUAL_KEY) {
        on_message(HWND::default(), WM_KEYDOWN, WPARAM(k.0 as usize), LPARAM(1));
    }

    /// Shift or Ctrl is held for as long as the work takes, for this test's thread alone.
    fn held(k: VIRTUAL_KEY, work: impl FnOnce()) {
        let mut keys = [0u8; 256];
        keys[k.0 as usize] = 0x80;
        unsafe { SetKeyboardState(&keys) }.unwrap();
        work();
        unsafe { SetKeyboardState(&[0u8; 256]) }.unwrap();
    }

    fn drawn(r: &Readings) -> Vec<u8> {
        let (w, h) = size(r);
        let mut p = unsafe { Painter::new(w, h, 1.0) }.unwrap();
        draw_on(&mut p, r, true, 1.0);
        p.picture(0x808080)
    }

    /// Four computers with a warning here and there, of which the screen has room for two; the third gives no answer and
    /// can be woken.
    fn crowded(tag: u64) -> (Readings, String) {
        let address = format!("192.0.2.92:{tag}");
        crate::wake::keep_for_test(&address, [0, 1, 2, 3, 4, 5]);
        let bits = crate::remote::bits;
        let mut r = readings();
        r.everyone = Modules(0b1111 | bits(0) | bits(1) | bits(2));
        for c in [1, 2] {
            r.computers[c].cpu.push(Some(7.0));
        }
        r.computers[3].cpu = Default::default();
        r.computers[3].address = address.clone();
        let warning = |n: u64| Warning::for_test("line ", &n.to_string(), "", tag << 8 | n);
        r.computers[1].warnings = vec![warning(1), warning(2)];
        r.computers[3].warnings = vec![warning(3)];
        *ROOM.lock().unwrap() = (1900, HEAD + EDGE + 2 * ROW + under_row(2));
        FIRST.store(0, Ordering::SeqCst);
        WIDE.store(0, Ordering::SeqCst);
        SHOWN_ROWS.store(MOST_ROWS, Ordering::SeqCst);
        on_message(HWND::default(), WM_LBUTTONDOWN, WPARAM(0), LPARAM(0));
        on_message(HWND::default(), WM_LBUTTONUP, WPARAM(0), LPARAM(0xffff_ffff));
        drawn(&r);
        (r, address)
    }

    /// The panel scrolls by keys, and Tab reaches each control, brings it into view and Enter or Space presses it.
    #[test]
    fn the_panel_is_worked_by_keys_alone() {
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        let (r, address) = crowded(0x1566);
        let first = || {
            drawn(&r);
            FIRST.load(Ordering::SeqCst)
        };
        let after = |k| {
            key(k);
            first()
        };
        assert_eq!([after(VK_DOWN), after(VK_DOWN), after(VK_DOWN), after(VK_UP)], [1, 2, 2, 1]);
        assert_eq!([after(VK_HOME), after(VK_NEXT), after(VK_PRIOR), after(VK_END)], [0, 2, 0, 2]);
        // Nothing has the focus until Tab gives it, so a word typed too late presses nothing.
        let state = || {
            let gone = r.computers.iter().flat_map(|c| &c.warnings).filter(|w| crate::dismiss::going(w)).count();
            (PINNED.load(Ordering::SeqCst), gone, crate::wake::just_sent(&address))
        };
        let pinned = state().0;
        for k in [VK_RETURN, VK_SPACE] {
            key(k);
        }
        assert_eq!(state(), (pinned, 0, false));
        // Shift and Tab goes back: from the first warning to the switch, and from there round to the last warning.
        key(VK_TAB);
        key(VK_TAB);
        let on = || FOCUS.lock().unwrap().1.clone();
        assert!(matches!(on(), Some(Control::Dismiss(1, _))));
        held(VK_SHIFT, || key(VK_TAB));
        assert!(matches!(on(), Some(Control::Pin)));
        held(VK_SHIFT, || key(VK_TAB));
        assert!(matches!(on(), Some(Control::Dismiss(3, _))));
        unfocus();
        key(VK_END);
        drawn(&r);
        // The switch, then the two warnings of the first row that has some, then the button that wakes the last computer, and
        // its own warning. Each is in view as it is pressed, though the panel was scrolled to its end.
        let mut seen = Vec::new();
        for k in [VK_RETURN, VK_SPACE, VK_RETURN, VK_SPACE, VK_RETURN] {
            assert_eq!(after(VK_TAB), if seen.len() < 3 && !seen.is_empty() { 1 } else { 2 }, "{seen:?}");
            // A key that is held, as Enter still is from the menu, presses nothing.
            on_message(HWND::default(), WM_KEYDOWN, WPARAM(k.0 as usize), LPARAM(1 | 1 << 30));
            let was = state();
            assert!(seen.last().is_none_or(|s| *s == was));
            key(k);
            seen.push(state());
            drawn(&r);
        }
        assert_eq!(seen, [(!pinned, 0, false), (!pinned, 1, false), (!pinned, 2, false), (!pinned, 2, true), (!pinned, 3, true)]);
        // Only the switch is left, and Tab comes round to it from both sides.
        for back in [false, true] {
            if back { held(VK_SHIFT, || key(VK_TAB)) } else { key(VK_TAB) }
            drawn(&r);
            key(VK_SPACE);
            assert_eq!(state().0, pinned ^ back);
        }
        PINNED.store(false, Ordering::SeqCst);
        *ROOM.lock().unwrap() = (100_000, 100_000);
    }

    /// A control that goes away while it has the focus leaves the next Enter without one. Tab goes on from there.
    #[test]
    fn a_control_that_vanishes_hands_its_enter_to_no_other() {
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        let (mut r, address) = crowded(0x1567);
        *ROOM.lock().unwrap() = (1900, 9000);
        drawn(&r);
        let pinned = PINNED.load(Ordering::SeqCst);
        key(VK_TAB);
        key(VK_TAB);
        drawn(&r);
        let ended = r.computers[1].warnings.remove(0);
        for _ in 0..2 {
            drawn(&r);
            key(VK_RETURN);
            key(VK_SPACE);
        }
        let going = |w: &Warning| crate::dismiss::going(w);
        assert!(!going(&ended) && !going(&r.computers[1].warnings[0]) && !going(&r.computers[3].warnings[0]));
        assert!(!crate::wake::just_sent(&address) && PINNED.load(Ordering::SeqCst) == pinned);
        // The next is the one that took its place.
        key(VK_TAB);
        drawn(&r);
        key(VK_RETURN);
        assert!(going(&r.computers[1].warnings[0]) && !going(&r.computers[3].warnings[0]));
        // One that is pressed goes as well, and a second Enter finds nothing.
        drawn(&r);
        key(VK_RETURN);
        assert!(!crate::wake::just_sent(&address));
        *ROOM.lock().unwrap() = (100_000, 100_000);
    }

    /// The focus is drawn while the keyboard is in use, and a click or another window takes it away.
    #[test]
    fn the_focus_shows_only_with_the_keyboard() {
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        let (r, _) = crowded(0x1568);
        *ROOM.lock().unwrap() = (1900, 9000);
        let plain = drawn(&r);
        for away in [(WM_LBUTTONDOWN, 0), (WM_NCLBUTTONDOWN, HTCAPTION as usize), (WM_ACTIVATE, WA_INACTIVE as usize)] {
            let mut rings = Vec::new();
            for _ in 0..5 {
                key(VK_TAB);
                let ring = drawn(&r);
                assert!(ring != plain && !rings.contains(&ring));
                rings.push(ring);
            }
            key(VK_TAB);
            assert!(drawn(&r) == rings[0], "round to the first again");
            on_message(HWND::default(), away.0, WPARAM(away.1), LPARAM(0));
            assert!(drawn(&r) == plain, "{}", away.0);
        }
        *ROOM.lock().unwrap() = (100_000, 100_000);
    }

    /// What the mouse drags can be set by keys: Left and Right the width, Ctrl with Up and Down the rows. Both are kept.
    #[test]
    fn keys_set_the_width_and_the_rows() {
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        let _own = crate::trial::Settings::new("panel-keys");
        let (r, _) = crowded(0x1569);
        *ROOM.lock().unwrap() = (1900, 9000);
        drawn(&r);
        let saved = |name| crate::read_number(crate::OWN_KEY, name);
        let wide = || {
            drawn(&r);
            size(&r).0
        };
        let whole = wide();
        key(VK_LEFT);
        assert_eq!((wide(), saved(WIDE_NAME)), (whole - 20, Some(whole as u32 - 20)));
        key(VK_RIGHT);
        assert_eq!(wide(), whole);
        let (least, most) = limits(&r);
        for (k, end, near) in [(VK_LEFT, least, least + 30), (VK_RIGHT, most, most - 30)] {
            WIDE.store(near, Ordering::SeqCst);
            drawn(&r);
            for _ in 0..3 {
                key(k);
                drawn(&r);
            }
            assert_eq!((wide(), saved(WIDE_NAME)), (end, Some(end as u32)));
        }
        let rows = || {
            drawn(&r);
            shape_now(&r).view.len()
        };
        assert_eq!(rows(), 4);
        let sized = [VK_UP, VK_UP, VK_UP, VK_UP, VK_DOWN].map(|k| {
            held(VK_CONTROL, || key(k));
            rows()
        });
        assert_eq!((sized, saved(ROWS_NAME)), ([3, 2, 1, 1, 2], Some(2)));
        // Where the screen has room for no more, the number that was chosen stays.
        SHOWN_ROWS.store(MOST_ROWS, Ordering::SeqCst);
        *ROOM.lock().unwrap() = (1900, HEAD + EDGE + 2 * ROW + under_row(2));
        drawn(&r);
        held(VK_CONTROL, || key(VK_DOWN));
        assert_eq!(shown_rows(), MOST_ROWS);
        WIDE.store(0, Ordering::SeqCst);
        *ROOM.lock().unwrap() = (100_000, 100_000);
    }

    /// Opened by a key the panel has the keyboard and its first control the focus, also when it was open already;
    /// opened by the mouse nothing has the focus. Esc and Alt+F4 close it, and it opens again.
    #[test]
    fn the_panel_opens_by_keyboard() {
        crate::trial::out_of_sight("panel-opens", opens_by_keyboard);
    }

    fn opens_by_keyboard() {
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        let _own = crate::trial::Settings::new("panel-opens");
        let (r, _) = crowded(0x156a);
        unsafe {
            let class = WNDCLASSW { lpfnWndProc: Some(on_message), hInstance: GetModuleHandleW(None).unwrap().into(), lpszClassName: CLASS, ..Default::default() };
            assert_ne!(RegisterClassW(&class), 0);
            let mut panel = Panel::create(Default::default()).unwrap();
            // Out of sight of the person at this computer.
            use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_CLOAK};
            let _ = DwmSetWindowAttribute(panel.hwnd, DWMWA_CLOAK, &TRUE as *const _ as *const _, 4);
            SHOWN_ROWS.store(MOST_ROWS, Ordering::SeqCst);
            WIDE.store(0, Ordering::SeqCst);
            let near = RECT { left: 600, top: 500, right: 640, bottom: 540 };
            let focused = || FOCUS.lock().unwrap().1.is_some();
            for close in [(WM_KEYDOWN, VK_ESCAPE.0 as usize), (WM_CLOSE, 0)] {
                panel.toggle(&r, near, false);
                assert!(panel.shown() && !focused());
                PINNED.store(true, Ordering::SeqCst);
                panel.by_key(&r, near);
                assert!(panel.shown() && focused(), "it stays open");
                PINNED.store(false, Ordering::SeqCst);
                SendMessageW(panel.hwnd, close.0, Some(WPARAM(close.1)), Some(LPARAM(1)));
                assert!(!panel.shown() && !focused() && IsWindow(Some(panel.hwnd)).as_bool());
                panel.by_key(&r, near);
                assert!(panel.shown() && focused());
                SendMessageW(panel.hwnd, close.0, Some(WPARAM(close.1)), Some(LPARAM(1)));
            }
            let _ = DestroyWindow(panel.hwnd);
        }
    }

    /// Many warnings at once: six lines at most, the last of which counts the rest.
    #[test]
    fn many_warnings_end_in_a_count() {
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        let mut r = readings();
        r.computers[0].warnings = (0..9).map(|n| Warning::for_test("line ", &n.to_string(), "", 0xbbb0 + n)).collect();
        assert_eq!(size(&r).1, HEAD + 2 * ROW + 6 * WARNING + UNDER + EDGE);
        let mut p = unsafe { Painter::new(size(&r).0, size(&r).1, 1.0) }.unwrap();
        draw_on(&mut p, &r, true, 1.0);
        assert_eq!(DISMISSES.lock().unwrap().len(), 5);
        r.computers[0].warnings.truncate(6);
        draw_on(&mut p, &r, true, 1.0);
        assert_eq!(DISMISSES.lock().unwrap().len(), 6);
    }

    /// A long drive name is what is cut short, and never its figure.
    #[test]
    fn the_drive_line_keeps_its_figure() {
        use crate::lang::Lang;
        for language in Lang::ALL {
            let line = language.tr("{1} free on {0}").replace("{0}", "C:").replace("{1}", "120.0 GB");
            assert!(!line.contains("::") && !line.contains(": :"), "{line}");
        }
        let mut c = crate::paint::Computer::default();
        c.drives.drives = vec![crate::drives::Drive { name: "/srv/dev-disk-by-uuid-0123456789abcdef".into(), total: 1000, free: 400 }];
        assert!(under_name(&c, false).chars().take(20).collect::<String>().contains(" free on "), "{}", under_name(&c, false));
    }

    /// A touchpad's small turns add up to whole steps; a mouse's 120 is one.
    #[test]
    fn small_wheel_turns_add_up() {
        let left = std::sync::atomic::AtomicIsize::new(0);
        let steps: isize = (0..12).map(|_| wheel_steps(&left, 40)).sum();
        assert_eq!(steps, 4);
        assert_eq!(wheel_steps(&left, -120), -1);
        assert_eq!((0..3).map(|_| wheel_steps(&left, -40)).sum::<isize>(), -1);
    }

    /// A click on the icon just after the panel closed by losing the keyboard is the click that closed
    /// it.
    #[test]
    fn a_click_on_the_icon_closes_the_open_panel() {
        use std::time::Duration;
        assert!(opens_on_icon_click(None));
        assert!(!opens_on_icon_click(Some(Duration::from_millis(80))));
        assert!(opens_on_icon_click(Some(Duration::from_secs(3))));
    }

    /// Explorer as far as the icon goes, for this test's thread: which icons it has, whose window each belongs to and its
    /// number there, whether it is there, whether it refuses the ID, and which of the next questions it is too busy to answer, a bit for
    /// each. What it is told then happens all the same, and Windows says that it did not.
    #[derive(Default)]
    struct Explorer {
        icons: Vec<(Option<GUID>, HWND, u32)>,
        away: bool,
        refuses: bool,
        busy: u32,
        told: Vec<(NOTIFY_ICON_MESSAGE, bool)>,
        /// The readings, and how often they were held while Explorer was told something.
        readings: Option<std::sync::Arc<std::sync::Mutex<Readings>>>,
        held: u32,
    }
    thread_local!(static EXPLORER: std::cell::RefCell<Option<Explorer>> = const { std::cell::RefCell::new(None) });

    pub fn explorer(what: NOTIFY_ICON_MESSAGE, data: &NOTIFYICONDATAW) -> Option<bool> {
        EXPLORER.with_borrow_mut(|e| {
            let e = e.as_mut()?;
            let id = data.uFlags.contains(NIF_GUID).then_some(data.guidItem);
            e.held += e.readings.as_ref().is_some_and(|r| r.try_lock().is_err()) as u32;
            e.told.push((what, id.is_some()));
            // Asked for by an ID it is known by that alone, whatever window asks; else by the window and the number.
            let has = e.icons.iter().position(|i| if id.is_some() { i.0 == id } else { (i.1, i.2) == (data.hWnd, data.uID) });
            let done = match what {
                _ if e.away => false,
                NIM_ADD if has.is_some() || id.is_some() && e.refuses => false,
                NIM_ADD => {
                    e.icons.push((id, data.hWnd, data.uID));
                    true
                }
                NIM_DELETE => has.map(|at| e.icons.remove(at)).is_some(),
                _ => has.is_some(),
            };
            let answers = e.busy & 1 == 0;
            e.busy >>= 1;
            Some(done && answers)
        })
    }

    /// The copy from the Store has an ID for its icon, which is for good, and the download has none. Every
    /// message names the icon in the same way, since one that does not is lost without a word. Where Windows refuses the
    /// ID there is an icon all the same, and one only, also when Explorer starts again or only the scale changed.
    #[test]
    fn the_store_copy_has_an_icon_with_an_id_of_its_own() {
        assert_eq!((icon_id(true), icon_id(false)), (Some(GUID::from_u128(0xa3237511_af50_4770_ae8a_3bf7e31a3fc0)), None));
        unsafe {
            let class = WNDCLASSW { lpfnWndProc: Some(on_tray_message), hInstance: GetModuleHandleW(None).unwrap().into(), lpszClassName: TRAY_CLASS, ..Default::default() };
            RegisterClassW(&class);
        }
        let marked = std::sync::Mutex::new(readings());
        marked.lock().unwrap().computers[0].trouble = vec!["This computer: a trouble.".into()];
        let icons = || EXPLORER.with_borrow(|e| e.as_ref().unwrap().icons.iter().map(|i| i.0).collect::<Vec<_>>());
        let now = |change: &dyn Fn(&mut Explorer)| EXPLORER.with_borrow_mut(|e| change(e.as_mut().unwrap()));
        for (packaged, refuses) in [(true, false), (true, true), (false, false), (false, true)] {
            EXPLORER.set(Some(Explorer { refuses, away: true, ..Default::default() }));
            let own = if refuses { None } else { icon_id(packaged) };
            unsafe {
                assert_eq!(Tray::create().unwrap().id, None, "a test is no package");
                let mut tray = Tray::with(icon_id(packaged)).unwrap();
                let r = marked.lock().unwrap().clone();
                // At sign-in Explorer may not be there yet. That is no refusal.
                tray.set(true, &r);
                assert!(!tray.added && tray.id == icon_id(packaged));
                now(&|e| e.away = false);
                tray.set(true, &r);
                assert_eq!((icons(), tray.id), (vec![own], own), "{packaged} {refuses}");
                let every = |tray: &mut Tray| {
                    now(&|e| e.told.clear());
                    tray.update(&r);
                    tray.drawn = std::time::Instant::now() - std::time::Duration::from_secs(1);
                    tray.stands = false;
                    tray.pulse(&marked);
                    assert!(tray.added && tray.notify("A notice", true));
                    assert_eq!(tray.which().guidItem, own.unwrap_or(GUID::zeroed()));
                    let told = EXPLORER.with_borrow(|e| e.as_ref().unwrap().told.clone());
                    assert!(told.len() == 3 && told.iter().all(|t| t.1 == own.is_some()), "{told:?}");
                };
                every(&mut tray);
                // The scale changed: the icon is still there. Then Explorer starts again without it.
                tray.again(&r);
                assert_eq!(icons(), [own]);
                assert!(EXPLORER.with_borrow(|e| !e.as_ref().unwrap().told.contains(&(NIM_DELETE, own.is_some()))), "it is not taken away for that");
                every(&mut tray);
                now(&|e| e.icons.clear());
                tray.again(&r);
                assert_eq!(icons(), [own]);
                every(&mut tray);
                tray.set(false, &r);
                assert_eq!(icons(), []);
                tray.set(true, &r);
                assert_eq!(icons(), [own]);
                drop(tray);
            }
            assert_eq!(icons(), []);
            EXPLORER.take();
        }
    }

    /// Explorer can take many seconds to answer. Nothing that it is told is said while the readings are held, or they would
    /// stop for as long.
    #[test]
    fn the_readings_are_free_while_explorer_is_told() {
        unsafe {
            let class = WNDCLASSW { lpfnWndProc: Some(on_tray_message), hInstance: GetModuleHandleW(None).unwrap().into(), lpszClassName: TRAY_CLASS, ..Default::default() };
            RegisterClassW(&class);
        }
        let shared = std::sync::Arc::new(std::sync::Mutex::new(readings()));
        {
            let mut r = shared.lock().unwrap();
            r.computers[0].trouble = vec!["This computer: a trouble.".into()];
            r.seq = 7;
        }
        EXPLORER.set(Some(Explorer { readings: Some(shared.clone()), ..Default::default() }));
        let told = || EXPLORER.with_borrow_mut(|e| std::mem::take(&mut e.as_mut().unwrap().told).into_iter().map(|t| t.0).collect::<Vec<_>>());
        unsafe {
            let mut tray = Tray::with(None).unwrap();
            let mut shown = 0;
            tray.follow(&shared, &mut shown, false);
            assert_eq!((shown, told()), (7, vec![NIM_ADD, NIM_SETVERSION, NIM_MODIFY]), "new readings");
            tray.follow(&shared, &mut shown, false);
            assert_eq!(told(), [], "nothing new, and too soon for the triangle");
            tray.drawn = std::time::Instant::now() - std::time::Duration::from_secs(1);
            tray.stands = false;
            tray.follow(&shared, &mut shown, false);
            assert_eq!(told(), [NIM_MODIFY], "the triangle pulses");
            EXPLORER.with_borrow_mut(|e| e.as_mut().unwrap().icons.clear());
            tray.follow(&shared, &mut shown, true);
            assert_eq!(told(), [NIM_ADD, NIM_SETVERSION, NIM_MODIFY], "Explorer started again");
        }
        assert_eq!(EXPLORER.take().unwrap().held, 0);
    }

    /// Windows may say that the icon was not added while Explorer, busy as at sign-in, adds it a moment later. Whichever
    /// questions go without an answer there is one icon in the end, it is drawn, and none is left when the program ends.
    #[test]
    fn a_busy_explorer_has_one_icon_in_the_end() {
        unsafe {
            let class = WNDCLASSW { lpfnWndProc: Some(on_tray_message), hInstance: GetModuleHandleW(None).unwrap().into(), lpszClassName: TRAY_CLASS, ..Default::default() };
            RegisterClassW(&class);
        }
        let r = readings();
        let icons = || EXPLORER.with_borrow(|e| e.as_ref().unwrap().icons.iter().map(|i| (i.0, i.1)).collect::<Vec<_>>());
        for (packaged, refuses) in [(false, false), (true, false), (true, true)] {
            for busy in 0..64 {
                EXPLORER.set(Some(Explorer { refuses, busy, ..Default::default() }));
                unsafe {
                    let mut tray = Tray::with(icon_id(packaged)).unwrap();
                    for _ in 0..8 {
                        tray.set(true, &r);
                        tray.update(&r);
                    }
                    assert!(tray.added && icons() == [(tray.id, tray.hwnd)], "{packaged} {refuses} {busy}: {:?}", icons());
                    // The same again when only the scale changes.
                    EXPLORER.with_borrow_mut(|e| e.as_mut().unwrap().busy = busy);
                    tray.again(&r);
                    for _ in 0..8 {
                        tray.set(true, &r);
                        tray.update(&r);
                    }
                    assert!(tray.added && icons() == [(tray.id, tray.hwnd)], "{packaged} {refuses} {busy}, again: {:?}", icons());
                }
                assert_eq!(icons(), [], "{packaged} {refuses} {busy}");
            }
        }
        // A run that ended without a word left its icon. It is taken away, and the new one, whose clicks come here, has the ID.
        EXPLORER.set(Some(Explorer { icons: vec![(icon_id(true), HWND(0x99 as *mut _), BESIDE_ID)], ..Default::default() }));
        unsafe {
            let mut tray = Tray::with(icon_id(true)).unwrap();
            tray.set(true, &r);
            assert_eq!(icons(), [(icon_id(true), tray.hwnd)]);
            // Refused at first, the ID is tried again when Explorer starts anew, and there is one icon still.
            for cleared in [true, false] {
                EXPLORER.set(Some(Explorer { refuses: true, ..Default::default() }));
                let mut tray = Tray::with(icon_id(true)).unwrap();
                tray.set(true, &r);
                assert_eq!(icons(), [(None, tray.hwnd)]);
                EXPLORER.with_borrow_mut(|e| {
                    let e = e.as_mut().unwrap();
                    e.refuses = false;
                    if cleared {
                        e.icons.clear();
                    }
                });
                tray.again(&r);
                assert_eq!((icons(), tray.id), (vec![(icon_id(true), tray.hwnd)], icon_id(true)));
            }
        }
        EXPLORER.take();
    }

    /// Enter on the menu's line opens the panel by a key and above the meters, where a click on that line opens it; Enter on
    /// the icon opens it by the icon.
    #[test]
    fn a_key_opens_the_panel_where_a_click_does() {
        assert_eq!([menu_asks(false), menu_asks(true)].map(how), [(false, false), (true, false)]);
        assert_eq!([ICON_CLICK, NOTICE_CLICK, KEY].map(how), [(false, true), (false, true), (true, true)]);
    }

    /// The same with Windows itself. It puts an icon by the clock of the person at this computer for a moment.
    #[test]
    #[ignore = "shows an icon by the clock for a moment"]
    fn windows_takes_the_id_and_gives_it_to_one_icon() {
        unsafe {
            let class = WNDCLASSW { lpfnWndProc: Some(on_tray_message), hInstance: GetModuleHandleW(None).unwrap().into(), lpszClassName: TRAY_CLASS, ..Default::default() };
            RegisterClassW(&class);
            // Not the real one, which this computer's own copy may have.
            let id = GUID::new().unwrap();
            let r = readings();
            let (mut first, mut second) = (Tray::with(Some(id)).unwrap(), Tray::with(Some(id)).unwrap());
            first.set(true, &r);
            assert!(first.added && first.id == Some(id) && first.place().is_some());
            // The first ends without a word, and the second takes its place.
            first.added = false;
            drop(first);
            second.set(true, &r);
            assert!(second.added && second.id == Some(id) && second.place().is_some());
            second.again(&r);
            assert!(second.added && second.id == Some(id) && second.place().is_some());
            let gone = second.which();
            drop(second);
            assert!(Shell_NotifyIconGetRect(&gone).is_err());
        }
    }

    fn readings() -> Readings {
        let mut r = Readings::default();
        r.computers[0].cpu.push(Some(50.0));
        r.computers[0].ram.push(Some(25.0));
        r.computers[2].host = Some("a-rather-long-computer-name".into());
        r.computers[2].cpu.push(Some(7.0));
        r.everyone = Modules(0b1111 | crate::remote::bits(1));
        r
    }

    /// The panel has a row for this computer and each listed one; the note fits in Windows' 127 characters, whatever
    /// the names.
    #[test]
    fn the_panel_and_the_icon_show_every_listed_computer() {
        // The width that another test drags it to is the whole program's.
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        let r = readings();
        assert_eq!(rows(&r).iter().map(|r| r.0).collect::<Vec<_>>(), [0, 2]);
        let (w, h) = size(&r);
        assert_eq!(h, HEAD + 2 * ROW + EDGE);
        assert!(w > NAME + DETAIL + 200 && w < 900, "{w}");
        let note = tip(&r);
        assert!(note.starts_with("CPU 50% \u{b7} RAM 25%") && note.contains("a-rather-long-c\u{2026}: CPU 7%"), "{note}");
        let mut many = r.clone();
        many.everyone = Modules(0b1111 | crate::remote::bits(0) | crate::remote::bits(1) | crate::remote::bits(2) | crate::remote::bits(3));
        for c in &mut many.computers[1..] {
            c.host = Some("x".repeat(40));
        }
        many.computers[0].net_detail = Some((1e6, 2e5));
        assert!(tip(&many).encode_utf16().count() <= 127);
    }

    /// Everything that needs a look has its line in the panel, a disk first; what is not ticked
    /// has none and keeps its plain reading.
    #[test]
    fn a_kind_without_its_tick_has_no_line() {
        use crate::drives::{Disk, Drive, Health};
        use crate::more::{Battery, Container, Standing};
        use crate::warn::{Rules, Sort};
        use crate::watched::{Answer, Guard, Protection, Reach, Target, Watched};
        let mut c = crate::paint::Computer::default();
        c.drives.drives = vec![Drive { name: "D:".into(), total: 60 << 30, free: 5 << 30 }];
        c.drives.disks = vec![Disk { name: "WD Red".into(), health: Health::Warning, tag: 0 }];
        c.drives.arrays = vec![Disk { name: "md0".into(), health: Health::Bad, tag: 0 }];
        c.more.containers = vec![Container { name: "web".into(), standing: Standing::Failed }];
        c.more.battery = Some(Battery { charge: 9, plugged: false, health: Some(50), ups: true, draining: true });
        c.more.watched = vec![Watched { name: "nginx".into(), running: Some(false) }];
        c.more.reach = vec![Reach { target: Target::Device, name: "Printer".into(), answer: Answer::Out, ms: None, lost: None }];
        c.more.protection = Some(Protection { antivirus: Guard::Off, firewall: Guard::On, bitlocker: Guard::On });
        c.cpu_heat = Some(("99\u{b0}C".into(), 1.0));
        let with = |rules: Rules| {
            let all = [c.clone()];
            let facts = crate::alert::facts_by(&all, &[], rules);
            let mut now = crate::alert::causes(&facts);
            let mut board = crate::dismiss::Board::default();
            board.look(0, &rules, &[], &mut now, &[]);
            let warnings = board.warnings(1000, &now, &facts);
            let unwarned = crate::dismiss::unwarned(&facts, &warnings).remove(0);
            crate::paint::Computer { warnings: warnings.concat(), unwarned, ..c.clone() }
        };
        let red = |rules| -> Vec<String> { with(rules).warnings.iter().map(Warning::text).collect() };
        let first = Rules::default();
        let all = ["Disk WD Red has a problem", "RAID md0 is not running", "5.0 GB free on D:", "web stopped with an error", "UPS 9%, power out", "Battery worn (50%)", "nginx: not running", "Printer: no answer", "Antivirus off", "CPU too hot: 99\u{b0}C"];
        assert_eq!(red(first), all);
        for (sort, gone) in [(Sort::Drive, 2), (Sort::Container, 3), (Sort::Worn, 5), (Sort::Stopped, 6), (Sort::Out, 7), (Sort::Unguarded, 8), (Sort::Hot, 9)] {
            let left = red(first.without(sort));
            assert!(left.len() == all.len() - 1 && !left.iter().any(|w| w == all[gone]), "{sort:?}: {left:?}");
        }
        assert_eq!(red(first.without(Sort::Disk)), all[2..], "a disk and a RAID are one kind");
        assert_eq!(red(first.without(Sort::PowerOut)).len(), all.len(), "it is low as well");
        assert_eq!(red(first.without(Sort::PowerOut).without(Sort::Low)).len(), all.len() - 1);
        let none = with(Rules { off: 0xfff, ..first });
        assert!(none.warnings.is_empty());
        assert_eq!(under_name(&none, false), "5.0 GB free on D:");
        // A disk, a RAID, a container and a worn battery have a plain reading too, in the row and in the note.
        let readings = ["UPS 9%, power out", "nginx: not running", "Printer: no answer", "Disk WD Red has a problem", "RAID md0 is not running", "web stopped with an error", "Battery worn (50%)"];
        let plain = crate::paint::plain_lines(&none, 9, &|_| true);
        assert!(readings.iter().all(|t| plain.iter().any(|l| l == t)), "{plain:?}");
        let note = |c: &crate::paint::Computer| crate::paint::mini_note(&Readings { computers: vec![c.clone()], ..Default::default() }, 0);
        assert!(readings.iter().all(|t| note(&none).lines().any(|l| l == *t)), "{}", note(&none));
        let beside = crate::paint::plain_lines(&with(first), 9, &|_| true);
        assert!(!readings.iter().any(|t| beside.iter().any(|l| l == t)), "{beside:?}");
        assert_eq!(under_name(&with(first), false), "");
        // One of two disks of one model that was dismissed stands there though the other is in red with the same words.
        let mut two = c.clone();
        two.drives.disks = [1, 2].map(|tag| Disk { name: "WD Red".into(), health: Health::Bad, tag }).to_vec();
        let all = [two];
        let facts = crate::alert::facts_by(&all, &[], first);
        let mut now = crate::alert::causes(&facts);
        let mut board = crate::dismiss::Board::default();
        let one = now.iter().find(|h| h.sort == Sort::Disk).unwrap().about();
        board.look(0, &first, &[one], &mut now, &[]);
        let red = board.warnings(1000, &now, &facts);
        let shown = crate::paint::Computer { warnings: red[0].clone(), unwarned: crate::dismiss::unwarned(&facts, &red).remove(0), ..Default::default() };
        assert_eq!(shown.warnings.iter().filter(|w| w.text() == "Disk WD Red is failing").count(), 1);
        assert_eq!(crate::paint::plain_lines(&shown, 9, &|_| true), ["Disk WD Red is failing"]);
        // A long name gives way to what is said of it.
        let long = crate::paint::plain_lines(&crate::paint::Computer { unwarned: vec![Warning::for_test("Disk ", &"x".repeat(40), " is failing", 1)], ..Default::default() }, 3, &|t| t.chars().count() <= 30);
        assert!(long.len() == 1 && long[0].ends_with("\u{2026} is failing"), "{long:?}");
    }

    /// Each figure of the column fits it in every language, with the longest values it can have, and a restart
    /// with the updates on one line too.
    #[test]
    fn the_column_after_the_graphs_holds_its_words() {
        use crate::lang::Lang;
        for dpi in [96u32, 144, 168] {
            let room = (DETAIL - 12) * dpi as i32 / 96;
            let painter = unsafe { Painter::new(8, 8, dpi as f32 / 96.0) }.unwrap();
            let small = painter.small;
            for lang in Lang::ALL {
                let put = |text: &'static str, with: &[&dyn std::fmt::Display]| lang.fill(text, with);
                let mut lines = vec![
                    put("Disk: read {0}, write {1}", &[&"888 MB/s", &"888 MB/s"]),
                    put("Running for {0} d {1} h", &[&888, &23]),
                    put("Updates waiting: {0}", &[&888]),
                    put("Containers stopped: {0}", &[&88]),
                    lang.tr("Restart needed").to_string(),
                    lang.tr("Some readings are missing now.").to_string(),
                    put("Battery {0}%, plugged in", &[&100]),
                    put("UPS {0}%, on mains power", &[&100]),
                    put("UPS {0}%, power out", &[&100]),
                ];
                lines.push(format!("{} \u{b7} {}", lines[4], lines[2]));
                for line in lines {
                    let wide = painter.text_width(&line, small);
                    assert!(wide <= room, "{dpi} {lang:?} {line}: {wide} in {room}");
                }
            }
        }
    }

    #[test]
    #[ignore = "writes a picture of the panel; set PANEL_PICTURE"]
    fn panel_picture() {
        use crate::more::{Container, More, Standing};
        let mut r = Readings::default();
        for (k, c) in r.computers.iter_mut().enumerate().take(4) {
            for i in 0..80 {
                let v = 35.0 + 20.0 * (i as f64 / 6.0 + k as f64).sin();
                let some = (k != 3).then_some(v);
                c.cpu.push(some);
                c.ram.push(some.map(|v| v * 0.7 + 20.0));
                c.gpu.push(some.filter(|_| k < 2));
                c.net.push(some.map(|v| v * 3e4));
                c.down.push(some.map(|v| v * 2e4));
                c.up.push(some.map(|v| v * 1e4));
            }
            c.net_detail = (k != 3).then_some((8e5, 3e5));
            c.host = Some(["", "media", "nas", "laptop"][k].into());
            c.address = format!("192.0.2.{k}:8770");
            c.drives.drives = vec![crate::drives::Drive { name: "C:".into(), total: 500 << 30, free: 210 << 30 }];
        }
        r.computers[0].more = More { uptime: Some(273_000), disk: Some((3.2e6, 1.1e6)), updates: Some(2), battery: Some(crate::more::Battery { charge: 63, plugged: false, health: Some(91), ups: false, draining: true }), ..Default::default() };
        r.computers[1].more = More { uptime: Some(4_000_000), disk: Some((1.2e8, 0.0)), updates: Some(14), restart: true, battery: None, containers: vec![Container { name: "jellyfin".into(), standing: Standing::Restarting }], ..Default::default() };
        r.computers[2].more = More { uptime: Some(4000), disk: Some((0.0, 4e4)), ..Default::default() };
        if std::env::var("PANEL_WATCH").is_ok() {
            use crate::watched::{Answer, Guard, Protection, Reach, Target, Watched};
            let reach = |target, name: &str, answer, ms, lost| Reach { target, name: name.into(), answer, ms, lost: Some(lost) };
            r.computers[0].more.reach = vec![reach(Target::Router, "", Answer::Yes, Some(2), 0), reach(Target::Internet, "", Answer::Yes, Some(14), 7)];
            r.computers[0].more.battery = None;
            r.computers[1].more = More { uptime: Some(4_000_000), disk: Some((1.2e8, 0.0)), ..Default::default() };
            r.computers[1].more.watched = vec![Watched { name: "backup.exe".into(), running: Some(false) }, Watched { name: "Spooler".into(), running: Some(true) }];
            r.computers[1].more.reach = vec![reach(Target::Device, "Printer", Answer::Out, None, 100)];
            r.computers[1].more.protection = Some(Protection { antivirus: Guard::On, firewall: Guard::Off, bitlocker: Guard::On });
        }
        if std::env::var("PANEL_WARN").is_ok() {
            use crate::watched::Watched;
            r.computers[1].more.containers[0].standing = Standing::Failed;
            r.computers[2].more.watched = vec![Watched { name: "backup".into(), running: Some(false) }];
        }
        crate::wake::keep_for_test("192.0.2.3:8770", [0, 1, 2, 3, 4, 5]);
        // Several things at once on one computer, and the panel of a narrow screen.
        r.computers[1].drives.drives = vec![
            crate::drives::Drive { name: "/".into(), total: 60 << 30, free: 9 << 30 },
            crate::drives::Drive { name: "/srv/media".into(), total: 8000 << 30, free: 700 << 30 },
        ];
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        WIDE.store(std::env::var("PANEL_WIDE").ok().and_then(|w| w.parse().ok()).unwrap_or(0), Ordering::SeqCst);
        if std::env::var("PANEL_WARN").is_ok() {
            with_warnings(&mut r);
        }
        let bits = crate::remote::bits;
        r.everyone = Modules(0b1111 | bits(0) | crate::remote::gpu_bit(0) | bits(1) | bits(2));
        r.light = std::env::var("PANEL_LIGHT").is_ok();
        let scale: f32 = std::env::var("WIDGET_SCALE").ok().and_then(|s| s.parse().ok()).unwrap_or(1.0);
        let (w, h) = size(&r);
        let (w, h) = ((w as f32 * scale).round() as i32, (h as f32 * scale).round() as i32);
        let mut panel = Panel { hwnd: HWND::default(), painter: unsafe { Painter::new(w, h, scale) }, seq: 0 };
        unsafe { panel.draw(&r, true) };
        // PANEL_TAB presses Tab that many times first.
        for _ in 0..std::env::var("PANEL_TAB").ok().and_then(|n| n.parse().ok()).unwrap_or(0) {
            key(VK_TAB);
            unsafe { panel.draw(&r, true) };
        }
        std::fs::write(std::env::var("PANEL_PICTURE").unwrap(), panel.painter.unwrap().picture(0x808080)).unwrap();
    }

    /// The triangle covers the icon's top right corner, half its width, and fades without leaving anything behind.
    #[test]
    fn the_triangle_sits_in_the_icons_corner() {
        for size in [16, 20, 24, 28, 32] {
            let plain = bars(&readings(), size);
            let mut marked = plain.clone();
            put_mark(&mut marked, size, 1.0);
            let changed: Vec<(i32, i32)> = (0..size * size).filter(|i| plain[*i as usize] != marked[*i as usize]).map(|i| (i % size, i / size)).collect();
            assert!(changed.len() as i32 > size * size / 16, "{size}");
            assert!(changed.iter().all(|(x, y)| *x >= size / 2 && *y <= size / 2), "{size}: {changed:?}");
            let gold = marked[(size / 8 * size + size * 3 / 4) as usize];
            assert!(gold >> 16 & 255 > 200 && gold & 255 < 60, "{size}: {gold:x}");
            let mut none = plain.clone();
            put_mark(&mut none, size, 0.0);
            assert_eq!(none, plain);
        }
        let mut r = readings();
        // German has "nicht" at the end, after the time.
        let german = "Dieser Computer: der Router antwortet seit 23 Stunden 59 Minuten nicht.";
        r.computers[0].trouble = vec![german.into()];
        assert!(tip(&r).contains(german) && tip(&r).contains("CPU 50%"), "{}", tip(&r));
        r.computers[0].trouble.clear();
        r.computers[2].trouble = vec!["nas: the RAID md0 is missing a disk or is not running.".into()];
        assert!(tip(&r).starts_with("\u{26a0} nas: the RAID md0") && tip(&r).contains("CPU 50%") && tip(&r).encode_utf16().count() <= 127);
    }

    /// Windows paints the icon on a dark and a light taskbar: the grey that shows is the grey of the mini bars.
    #[test]
    fn the_icons_grey_as_windows_paints_it() {
        for light in [false, true] {
            let mut r = readings();
            r.light = light;
            let size = 16;
            let paper: u32 = if light { 0xee } else { 0x1c };
            let shown = unsafe {
                let icon = icon_of(&bars(&r, size), size).unwrap();
                let dc = CreateCompatibleDC(None);
                let info = BITMAPINFO {
                    bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: size, biHeight: -size, biPlanes: 1, biBitCount: 32, ..Default::default() },
                    ..Default::default()
                };
                let mut bits = std::ptr::null_mut();
                let map = CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut bits, None, 0).unwrap();
                let all = std::slice::from_raw_parts_mut(bits as *mut u32, (size * size) as usize);
                all.fill(0xff00_0000 | paper * 0x010101);
                let old = SelectObject(dc, map.into());
                DrawIconEx(dc, 0, 0, icon, size, size, 0, None, DI_NORMAL).unwrap();
                let _ = GdiFlush();
                let found = all[(size + 3) as usize] & 255;
                SelectObject(dc, old);
                let _ = (DeleteObject(map.into()), DeleteDC(dc), DestroyIcon(icon));
                found
            };
            let (grey, faint) = crate::paint::bar_grey(light);
            let mini = (grey.0 as f32 * faint + paper as f32 * (1.0 - faint)).round() as u32;
            assert!(shown.abs_diff(mini) <= 1, "light {light}: the icon shows {shown}, a mini bar {mini}");
        }
    }

    /// The icon's bars: CPU half full, RAM a quarter, and no GPU bar without a GPU.
    #[test]
    fn the_icons_bars_follow_the_figures() {
        let r = readings();
        let size = 16;
        let pixels = bars(&r, size);
        let lit = |x: i32| (1..size - 1).filter(|y| pixels[(y * size + x) as usize] >> 24 == 255).count() as i32;
        let gap = 1;
        let bar = (size - gap * 3) / 2;
        let left = (size - (bar * 2 + gap)) / 2;
        assert_eq!(lit(left), 7);
        assert_eq!(lit(left + bar + gap), 4);
        assert_eq!(pixels[0], 0);
    }
}
