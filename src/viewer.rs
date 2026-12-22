//! The window that shows the log. It runs on its own, apart from the meters, and only reads.

use crate::chart::{near, plot, Chart, Scene, METERS};
use crate::choices::Choices;
use crate::csv::write_csv;
use crate::dates::{day_of, now, DAY_SECONDS};
use crate::heat::Unit;
use crate::lang::tr;
use crate::log;
use crate::look::{bring_forward, control, gdi, mix, register, Look, Palette, Rgb};
use crate::shelf::{Loader, Wish};
use crate::span::Span;
use crate::{read_number, save_number, OWN_KEY};
use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::SystemServices::{MK_CONTROL, MK_SHIFT};
use windows::Win32::UI::Controls::*;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::*;

pub const ASK: &str = "--logs";
pub const CLASS: PCWSTR = w!("TaskbarSystemHudLogs");
const GRAPHS: PCWSTR = w!("TaskbarSystemHudGraphs");
const SHOWN: PCWSTR = w!("LogMeters");

const METER: usize = 100;
const RANGE: usize = 200;
const NEARER: usize = 210;
const FURTHER: usize = 211;
const LATEST: usize = 212;
const OLDER: usize = 220;
const EXPORT: usize = 221;
const OTHERS: usize = 222;
const CONTACT: usize = 223;
const GRAPH: usize = 300;

const RANGES: [(&str, f64); 5] = [
    (texts!("Hour"), 3600.0),
    (texts!("Day"), 86_400.0),
    (texts!("Week"), 7.0 * 86_400.0),
    (texts!("Month"), 30.4 * 86_400.0),
    (texts!("All"), f64::INFINITY),
];
const ZOOMS: [(usize, &str); 3] = [(NEARER, texts!("Zoom in")), (FURTHER, texts!("Zoom out")), (LATEST, texts!("Latest"))];
/// The tick box needs room for its box as well as its words; a button for its edges.
const TICK_MORE: i32 = 34;
const BUTTON_MORE: i32 = 22;
/// The choice of computers needs room for its arrow, and its list for the tick boxes.
const CHOICE_MORE: i32 = 40;
const TICK_ROOM: i32 = 26;
/// A tick in Segoe Fluent Icons and Segoe MDL2 Assets.
const TICK: &str = "\u{e73e}";
const NEWS: u32 = WM_APP + 2;
const SAVED: u32 = WM_APP + 3;
const REFRESH_MS: u32 = 5000;
const ZOOM: f64 = 0.8;

struct State {
    look: RefCell<Look>,
    chart: RefCell<Chart>,
    loader: Loader,
    graph: Cell<HWND>,
    span: Cell<Span>,
    /// The right edge follows the clock.
    live: Cell<bool>,
    /// The span has been set from what the log holds.
    placed: Cell<bool>,
    shown: Cell<u8>,
    archive: Cell<bool>,
    /// The computers whose figures the graphs show (see shelf::Wish), as last applied.
    who: RefCell<Vec<Option<String>>>,
    /// The other computers in the choice, after "This computer", in its order.
    names: RefCell<Vec<String>>,
    /// Which lines of the choice are ticked: "This computer" first, then `names`.
    ticks: RefCell<Vec<bool>>,
    cursor: Cell<Option<f64>>,
    drag: Cell<Option<(i32, Span)>>,
    unit: Unit,
    said: RefCell<String>,
    saving: Cell<bool>,
    /// The stretches picked with Shift and drag, and the one being dragged: where it began, and whether Ctrl adds it
    /// to the others.
    picked: RefCell<Vec<Span>>,
    picking: Cell<Option<(f64, bool)>>,
}

pub fn show() {
    unsafe {
        if bring_forward(CLASS) {
            return;
        }
        let Some(window) = open() else { return };
        let maximized = MAXIMIZED.load(std::sync::atomic::Ordering::SeqCst);
        let _ = ShowWindow(window, if maximized { SW_SHOWMAXIMIZED } else { SW_SHOW });
        let _ = SetForegroundWindow(window);
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
            if !IsDialogMessageW(window, &msg).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    }
}

/// Puts the window where it was kept, if some of that is on a screen that is there now.
unsafe fn restore(window: HWND, v: &[i32]) -> bool {
    if !crate::kept::restore(window, v, (200, 150)) {
        return false;
    }
    MAXIMIZED.store(v[4] == 1, std::sync::atomic::Ordering::SeqCst);
    true
}

/// Whether the window opens maximized, as it was when last closed.
static MAXIMIZED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Keeps where the window is and how large, for the next time it opens.
unsafe fn keep_place(window: HWND) {
    if let Some(v) = crate::kept::place_of(window).filter(|_| !cfg!(test)) {
        crate::kept::save(LOG_AT, &v);
    }
}

/// Makes the window, not yet shown.
pub unsafe fn open() -> Option<HWND> {
    let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    let Some(folder) = log::folder() else { return None };
    let Some(chart) = Chart::new() else { return None };
    let Some(instance) = register(CLASS, Some(on_message), IDC_ARROW) else { return None };
    if register(GRAPHS, Some(on_graph), IDC_CROSS).is_none() {
        return None;
    }
    let made = CreateWindowExW(
        WS_EX_CONTROLPARENT,
        CLASS,
        &HSTRING::from(tr("Taskbar System HUD logs")),
        WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
        CW_USEDEFAULT,
        CW_USEDEFAULT,
        CW_USEDEFAULT,
        CW_USEDEFAULT,
        None,
        None,
        Some(instance),
        None,
    );
    let Ok(window) = made else { return None };
    let to = window.0 as isize;
    let loader = Loader::start(folder, move || {
        let _ = PostMessageW(Some(HWND(to as *mut _)), NEWS, WPARAM(0), LPARAM(0));
    });
    let end = now() as f64;
    let state = State {
        look: RefCell::new(Look::new(GetDpiForWindow(window))),
        chart: RefCell::new(chart),
        loader,
        graph: Cell::new(HWND::default()),
        span: Cell::new(Span { from: end - 3600.0, to: end }),
        live: Cell::new(true),
        placed: Cell::new(false),
        shown: Cell::new(read_number(OWN_KEY, SHOWN).map_or(0b11111, |s| s as u8 & 0b11111)),
        archive: Cell::new(Choices::read().archive),
        who: RefCell::new(vec![None]),
        names: RefCell::new(Vec::new()),
        ticks: RefCell::new(vec![true]),
        cursor: Cell::new(None),
        drag: Cell::new(None),
        unit: Unit::from_saved(read_number(OWN_KEY, crate::HEAT_NAME)),
        said: RefCell::new(String::new()),
        saving: Cell::new(false),
        picked: RefCell::new(Vec::new()),
        picking: Cell::new(None),
    };
    SetWindowLongPtrW(window, GWLP_USERDATA, Box::into_raw(Box::new(state)) as isize);
    if build(window).is_none() {
        let _ = DestroyWindow(window);
        return None;
    }
    SetTimer(Some(window), 1, REFRESH_MS, None);
    wish(window);
    // The shortcut letters are underlined only once Alt is pressed, as in Windows' own windows.
    SendMessageW(window, WM_CHANGEUISTATE, Some(WPARAM((UIS_INITIALIZE | (UISF_HIDEACCEL | UISF_HIDEFOCUS) << 16) as usize)), None);
    Some(window)
}

unsafe fn state<'a>(window: HWND) -> Option<&'a State> {
    (GetWindowLongPtrW(window, GWLP_USERDATA) as *const State).as_ref()
}

unsafe fn build(window: HWND) -> Option<()> {
    let state = state(window)?;
    {
        let look = state.look.borrow();
        let (group, stop) = (WS_GROUP.0 as i32, WS_TABSTOP.0 as i32);
        let push = BS_PUSHBUTTON | stop;
        let first = |i: usize| if i == 0 { group } else { 0 };
        for (i, name) in METERS.iter().enumerate() {
            let style = BS_AUTOCHECKBOX | BS_PUSHLIKE | stop | first(i);
            let made = control(window, w!("BUTTON"), tr(name), style, METER + i, &look).ok()?;
            SendMessageW(made, BM_SETCHECK, Some(WPARAM((state.shown.get() >> i & 1) as usize)), None);
        }
        for (i, (name, _)) in RANGES.iter().enumerate() {
            control(window, w!("BUTTON"), tr(name), push | first(i), RANGE + i, &look).ok()?;
        }
        for (i, (id, name)) in ZOOMS.iter().enumerate() {
            control(window, w!("BUTTON"), tr(name), push | first(i), *id, &look).ok()?;
        }
        let tick = BS_AUTOCHECKBOX | stop | group;
        let older = control(window, w!("BUTTON"), tr("With archive"), tick, OLDER, &look).ok()?;
        SendMessageW(older, BM_SETCHECK, Some(WPARAM(state.archive.get() as usize)), None);
        // A list of tick boxes: a click on a line
        // ticks it and leaves the list open; the graphs change when it closes.
        let style = CBS_DROPDOWNLIST | CBS_OWNERDRAWFIXED | CBS_HASSTRINGS | WS_VSCROLL.0 as i32 | stop;
        let choice = control(window, w!("COMBOBOX"), "", style, OTHERS, &look).ok()?;
        SendMessageW(choice, CB_ADDSTRING, None, Some(LPARAM(HSTRING::from(tr("This computer")).as_ptr() as isize)));
        SendMessageW(choice, CB_SETCURSEL, Some(WPARAM(0)), None);
        if look.palette.dark {
            let _ = SetWindowTheme(choice, w!("DarkMode_CFD"), PCWSTR::null());
        }
        let _ = SetWindowSubclass(choice, Some(on_choice), 1, 0);
        let mut info = COMBOBOXINFO { cbSize: size_of::<COMBOBOXINFO>() as u32, ..Default::default() };
        if GetComboBoxInfo(choice, &mut info).is_ok() {
            // A drop-down's list has no parent to ask, so it is told which window it belongs to.
            let _ = SetWindowSubclass(info.hwndList, Some(on_choice_list), 2, window.0 as usize);
        }
        control(window, w!("BUTTON"), tr("Save as CSV"), push | group, EXPORT, &look).ok()?;
        state.graph.set(control(window, GRAPHS, "Graphs", stop | group, GRAPH, &look).ok()?);
        control(window, w!("BUTTON"), tr("Contact us"), push | group, CONTACT, &look).ok()?;
        look.title_bar(window);
    }
    first_place(window);
    arrange(window);
    Some(())
}

/// A comfortable size in the middle of the screen, or as much of it as there is.
/// Where the window was last and how large, kept between runs: its place when not maximized, in Windows' own
/// terms, then 1 if it was maximized.
const LOG_AT: crate::Name = w!("LogAt");

/// Where it was last, if some of that is on a screen that is there now; otherwise in the middle, nine tenths of the
/// screen at most. Tests neither read nor write the place.
unsafe fn first_place(window: HWND) {
    if let Some(v) = crate::kept::read_place(LOG_AT).filter(|_| !cfg!(test)) {
        if restore(window, &v) {
            return;
        }
    }
    let dpi = GetDpiForWindow(window).max(96) as i32;
    let mut screen = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    let _ = GetMonitorInfoW(MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST), &mut screen);
    let room = screen.rcWork;
    let (wide, tall) = (room.right - room.left, room.bottom - room.top);
    let (w, h) = ((1120 * dpi / 96).min(wide * 9 / 10), (860 * dpi / 96).min(tall * 9 / 10));
    let (x, y) = (room.left + (wide - w) / 2, room.top + (tall - h) / 2);
    let _ = SetWindowPos(window, None, x, y, w, h, SWP_NOZORDER | SWP_NOACTIVATE);
}

/// Sets the buttons in rows, as many as the width asks for, and gives the graphs the rest.
unsafe fn arrange(window: HWND) {
    let Some(state) = state(window) else { return };
    let mut area = RECT::default();
    let _ = GetClientRect(window, &mut area);
    let groups: [&[usize]; 4] = [
        &[METER, METER + 1, METER + 2, METER + 3, METER + 4],
        &[RANGE, RANGE + 1, RANGE + 2, RANGE + 3, RANGE + 4],
        &[NEARER, FURTHER, LATEST],
        &[OLDER, OTHERS, EXPORT],
    ];
    let mut moves = Vec::new();
    let (top, text) = {
        let look = state.look.borrow();
        let tall = look.px(30);
        let mut parts = Vec::new();
        let widths: Vec<Vec<i32>> = groups
            .iter()
            .map(|group| {
                group
                    .iter()
                    .filter_map(|id| {
                        let part = GetDlgItem(Some(window), *id as i32).ok()?;
                        parts.push(part);
                        if *id == OTHERS {
                            let names = state.names.borrow();
                            let widest = names.iter().map(|n| look.width(window, n)).chain([look.width(window, tr("This computer"))]).max();
                            return Some(widest.unwrap_or(0) + look.px(CHOICE_MORE + TICK_ROOM));
                        }
                        let mut words = [0u16; 64];
                        let length = GetWindowTextW(part, &mut words) as usize;
                        let more = if *id == OLDER { TICK_MORE } else { BUTTON_MORE };
                        let words = String::from_utf16_lossy(&words[..length]);
                        Some(look.width(window, &words) + look.px(more))
                    })
                    .collect()
            })
            .collect();
        let band = crate::band::tall(band_fit(window, &look, area.right).under);
        let (places, bottom) = rows(&widths, area.right, look.scale, band);
        let choice = GetDlgItem(Some(window), OTHERS as i32).unwrap_or_default();
        for (part, (x, y, w)) in parts.into_iter().zip(places) {
            // The choice's height holds its list as well, when it is open.
            moves.push((part, (x, y + if part == choice { look.px(3) } else { 0 }, w, if part == choice { tall * 8 } else { tall })));
        }
        (bottom, look.text)
    };
    moves.push((GetDlgItem(Some(window), CONTACT as i32).unwrap_or_default(), contact_at(window, &state.look.borrow(), area.right)));
    for (part, (x, y, w, h)) in moves {
        SendMessageW(part, WM_SETFONT, Some(WPARAM(text.0 as usize)), Some(LPARAM(0)));
        let _ = SetWindowPos(part, None, x, y, w, h, SWP_NOZORDER | SWP_NOACTIVATE);
    }
    let (w, h) = (area.right.max(0), (area.bottom - top).max(0));
    let _ = SetWindowPos(state.graph.get(), None, 0, top, w, h, SWP_NOZORDER | SWP_NOACTIVATE);
    let _ = RedrawWindow(Some(window), None, None, RDW_INVALIDATE | RDW_ERASE | RDW_ALLCHILDREN);
}

/// How the band fits the window's width: Contact us beside it, or under it in the middle.
unsafe fn band_fit(window: HWND, look: &Look, right: i32) -> crate::band::Fit {
    let beside = crate::settings::link_width(window, look) + look.px(24);
    crate::band::fit(|v| look.px(v), right, beside)
}

/// Contact us at the right end of the band, level with the middle of its words, or in the middle under the band when
/// there is no room beside it: its left, top, width and height.
unsafe fn contact_at(window: HWND, look: &Look, right: i32) -> (i32, i32, i32, i32) {
    let wide = crate::settings::link_width(window, look);
    let tall = look.px(crate::band::LINK);
    let under = band_fit(window, look, right).under;
    let x = if under { (right - wide) / 2 } else { right - look.px(12) - wide };
    (x, look.px(crate::band::link_top(under)), wide, tall)
}

/// Where each button goes: a group stays on one row when it can, and a row is begun when the next would not fit.
/// Gives each button's left, top and width, and where the graphs begin, at the window's scale.
fn rows(groups: &[Vec<i32>], right: i32, scale: f32, band: i32) -> (Vec<(i32, i32, i32)>, i32) {
    let px = |v: i32| (v as f32 * scale).round() as i32;
    let (edge, tall, gap) = (px(12), px(30), px(4));
    let (mut x, mut y) = (edge, edge + px(band));
    let mut places = Vec::new();
    for group in groups {
        let whole: i32 = group.iter().map(|w| w + gap).sum();
        if x > edge && x + whole > right - edge {
            (x, y) = (edge, y + tall + gap * 2);
        }
        for w in group {
            if x > edge && x + w > right - edge {
                (x, y) = (edge, y + tall + gap * 2);
            }
            places.push((x, y, *w));
            x += w + gap;
        }
        x += px(14);
    }
    (places, y + tall + gap * 2)
}

unsafe fn scale(state: &State) -> f32 {
    GetDpiForWindow(state.graph.get()).max(96) as f32 / 96.0
}

/// The width of the graphs in units that do not depend on the scale of the screen.
unsafe fn wide(state: &State) -> f32 {
    let mut r = RECT::default();
    let _ = GetClientRect(state.graph.get(), &mut r);
    r.right as f32 / scale(state)
}

/// From the first reading to now, and never less than ten minutes.
fn all(state: &State) -> Span {
    let to = now() as f64;
    let first = state.loader.shelf().first_reading().map_or(to, |at| at as f64);
    Span { from: first.min(to - 600.0), to }
}

unsafe fn wish(window: HWND) {
    let Some(state) = state(window) else { return };
    let span = state.span.get();
    state.loader.wish(Wish {
        archive: state.archive.get(),
        from: day_of(span.from as i64),
        to: day_of(span.to as i64),
        close: near(span, wide(state)),
        who: state.who.borrow().clone(),
    });
}

unsafe fn look_at(window: HWND, span: Span) {
    let Some(state) = state(window) else { return };
    let all = all(state);
    let span = span.inside(all);
    state.live.set(all.to - span.to < 1.0);
    state.placed.set(true);
    state.span.set(span);
    wish(window);
    let _ = InvalidateRect(Some(state.graph.get()), None, false);
}

unsafe fn moment(state: &State, x: i32) -> f64 {
    let (left, right) = plot(wide(state));
    let share = ((x as f32 / scale(state) - left) / (right - left)).clamp(0.0, 1.0);
    let span = state.span.get();
    span.from + share as f64 * span.long()
}

unsafe fn zoom(window: HWND, at: Option<f64>, factor: f64) {
    let Some(state) = state(window) else { return };
    let (span, all) = (state.span.get(), all(state));
    let Some(at) = at else {
        // The newest reading stays in view when the buttons or keys are used on a live graph.
        let span = if state.live.get() { Span::last(span.long(), all) } else { span };
        let at = if state.live.get() { span.to } else { (span.from + span.to) / 2.0 };
        return look_at(window, span.zoom(at, factor, all));
    };
    look_at(window, span.zoom(at, factor, all));
}

unsafe fn slide(window: HWND, part: f64) {
    let Some(state) = state(window) else { return };
    let span = state.span.get();
    look_at(window, span.slide(span.long() * part, all(state)));
}

unsafe fn command(window: HWND, id: usize) {
    let Some(state) = state(window) else { return };
    match id {
        METER.. if id < METER + METERS.len() => {
            state.shown.set(state.shown.get() ^ 1 << (id - METER));
            let _ = save_number(SHOWN, state.shown.get() as u32);
            let _ = InvalidateRect(Some(state.graph.get()), None, false);
        }
        RANGE.. if id < RANGE + RANGES.len() => {
            let all = all(state);
            let long = RANGES[id - RANGE].1.min(all.long());
            let to = if state.live.get() { all.to } else { state.span.get().to };
            look_at(window, Span { from: to - long, to });
        }
        NEARER => zoom(window, None, 0.5),
        FURTHER => zoom(window, None, 2.0),
        LATEST => look_at(window, Span::last(state.span.get().long(), all(state))),
        OLDER => {
            state.archive.set(!state.archive.get());
            wish(window);
        }
        EXPORT => export(window),
        _ => {}
    }
}

unsafe fn refresh(window: HWND) {
    let Some(state) = state(window) else { return };
    // A graph that somebody is pointing at stays still.
    if state.live.get() && state.drag.get().is_none() && state.cursor.get().is_none() {
        state.span.set(Span::last(state.span.get().long(), all(state)));
    }
    wish(window);
    let _ = InvalidateRect(Some(state.graph.get()), None, false);
}

/// The computers ticked, in the order of the list: None for this one, else another by its name. With none ticked,
/// this computer, so that the graphs are never empty for want of a choice.
fn ticked(ticks: &[bool], names: &[String]) -> Vec<Option<String>> {
    let who: Vec<Option<String>> = ticks
        .iter()
        .enumerate()
        .filter(|(_, on)| **on)
        .filter_map(|(i, _)| if i == 0 { Some(None) } else { names.get(i - 1).map(|n| Some(n.clone())) })
        .collect();
    if who.is_empty() {
        vec![None]
    } else {
        who
    }
}

/// What the closed choice says: the computers ticked, by name.
fn ticked_text(who: &[Option<String>]) -> String {
    let name = |w: &Option<String>| w.clone().unwrap_or_else(|| tr("This computer").to_string());
    who.iter().map(name).collect::<Vec<_>>().join(", ")
}

/// Ticks or clears a line of the choice, and the graphs follow at once, with the list still open.
unsafe fn tick(window: HWND, line: usize) {
    let Some(state) = state(window) else { return };
    if let Some(on) = state.ticks.borrow_mut().get_mut(line) {
        *on = !*on;
    }
    choose_computer(window, false);
}

/// The computers ticked above the graphs. When the list closes with every line cleared, this computer's line is
/// ticked again, as the graphs show it; while it is open the line stays clear, so another can be ticked instead.
unsafe fn choose_computer(window: HWND, closed: bool) {
    let Some(state) = state(window) else { return };
    let who = ticked(&state.ticks.borrow(), &state.names.borrow());
    if closed && !state.ticks.borrow().iter().any(|t| *t) {
        state.ticks.borrow_mut()[0] = true;
    }
    let choice = GetDlgItem(Some(window), OTHERS as i32).unwrap_or_default();
    let _ = InvalidateRect(Some(choice), None, false);
    if *state.who.borrow() != who {
        *state.who.borrow_mut() = who;
        wish(window);
        let _ = InvalidateRect(Some(state.graph.get()), None, false);
    }
}

/// The closed choice keeps the keyboard's Space for ticking the line in view while its list is open.
unsafe extern "system" fn on_choice(choice: HWND, msg: u32, wp: WPARAM, lp: LPARAM, _id: usize, _data: usize) -> LRESULT {
    match msg {
        WM_CHAR if wp.0 == ' ' as usize && SendMessageW(choice, CB_GETDROPPEDSTATE, None, None).0 != 0 => {
            let line = SendMessageW(choice, CB_GETCURSEL, None, None).0;
            if let (Ok(line), Ok(window)) = (usize::try_from(line), GetParent(choice)) {
                tick(window, line);
                let mut info = COMBOBOXINFO { cbSize: size_of::<COMBOBOXINFO>() as u32, ..Default::default() };
                if GetComboBoxInfo(choice, &mut info).is_ok() {
                    let _ = InvalidateRect(Some(info.hwndList), None, false);
                }
            }
            return LRESULT(0);
        }
        WM_NCDESTROY => {
            let _ = RemoveWindowSubclass(choice, Some(on_choice), 1);
        }
        _ => {}
    }
    DefSubclassProc(choice, msg, wp, lp)
}

/// The open list: a press on a line ticks it, and the release that would close the list is kept from it, so that
/// several can be ticked in one go. A click outside the list, Enter or Esc closes it.
unsafe extern "system" fn on_choice_list(list: HWND, msg: u32, wp: WPARAM, lp: LPARAM, _id: usize, window: usize) -> LRESULT {
    match msg {
        WM_LBUTTONDOWN => {
            let at = POINT { x: (lp.0 & 0xffff) as i16 as i32, y: (lp.0 >> 16) as i16 as i32 };
            let mut inside = RECT::default();
            let _ = GetClientRect(list, &mut inside);
            if PtInRect(&inside, at).as_bool() {
                let found = SendMessageW(list, LB_ITEMFROMPOINT, None, Some(LPARAM(((at.y as isize) << 16) | (at.x as isize & 0xffff)))).0;
                // The high word says the point is past the last line.
                let (line, past) = ((found & 0xffff) as usize, (found >> 16) & 0xffff != 0);
                if !past {
                    tick(HWND(window as *mut _), line);
                    let mut item = RECT::default();
                    SendMessageW(list, LB_GETITEMRECT, Some(WPARAM(line)), Some(LPARAM(&mut item as *mut RECT as isize)));
                    let _ = InvalidateRect(Some(list), Some(&item), false);
                }
            }
        }
        WM_LBUTTONUP => return LRESULT(0),
        WM_NCDESTROY => {
            let _ = RemoveWindowSubclass(list, Some(on_choice_list), 2);
        }
        _ => {}
    }
    DefSubclassProc(list, msg, wp, lp)
}

/// One line of the choice: a tick box and a name in the open list; the computers ticked in the closed box.
unsafe fn draw_choice(state: &State, draw: &DRAWITEMSTRUCT) {
    let look = state.look.borrow();
    let p = &look.palette;
    let dc = draw.hDC;
    let closed = draw.itemState.0 & ODS_COMBOBOXEDIT.0 != 0;
    let lit = !closed && draw.itemState.0 & ODS_SELECTED.0 != 0;
    let back = CreateSolidBrush(gdi(if lit { mix(p.paper, p.accent, 0.2) } else { p.paper }));
    FillRect(dc, &draw.rcItem, back);
    let _ = DeleteObject(back.into());
    let r = draw.rcItem;
    let flags = DT_SINGLELINE | DT_VCENTER | DT_LEFT | DT_END_ELLIPSIS | DT_NOPREFIX;
    if closed {
        let text = ticked_text(&state.who.borrow());
        put_words(dc, look.text, p.ink, &text, RECT { left: r.left + look.px(4), ..r }, flags);
        return;
    }
    let line = draw.itemID as usize;
    let on = state.ticks.borrow().get(line).copied().unwrap_or(false);
    let size = look.px(14);
    let top = r.top + (r.bottom - r.top - size) / 2;
    let boxed = RECT { left: r.left + look.px(6), top, right: r.left + look.px(6) + size, bottom: top + size };
    let (fill, edge) = if on { (p.accent, p.accent) } else { (p.paper, p.soft) };
    crate::smooth::rounded(dc, boxed, fill, Some((edge, 1)), look.px(4));
    if on {
        put_words(dc, look.small_icons, p.on_accent, TICK, boxed, DT_SINGLELINE | DT_VCENTER | DT_CENTER | DT_NOPREFIX);
    }
    let mut text = vec![0u16; SendMessageW(draw.hwndItem, CB_GETLBTEXTLEN, Some(WPARAM(line)), None).0.max(0) as usize + 1];
    let length = SendMessageW(draw.hwndItem, CB_GETLBTEXT, Some(WPARAM(line)), Some(LPARAM(text.as_mut_ptr() as isize))).0.max(0) as usize;
    let text = String::from_utf16_lossy(&text[..length.min(text.len())]);
    put_words(dc, look.text, p.ink, &text, RECT { left: r.left + look.px(TICK_ROOM), ..r }, flags);
}

unsafe fn put_words(dc: HDC, font: HFONT, color: Rgb, text: &str, area: RECT, flags: DRAW_TEXT_FORMAT) {
    let old = SelectObject(dc, font.into());
    SetBkMode(dc, TRANSPARENT);
    SetTextColor(dc, gdi(color));
    let mut area = area;
    let mut text: Vec<u16> = text.encode_utf16().collect();
    DrawTextW(dc, &mut text, &mut area, flags);
    SelectObject(dc, old);
}

/// Adds the computers the log has named since the choice was last filled.
unsafe fn more_names(window: HWND) {
    let Some(state) = state(window) else { return };
    let found = state.loader.shelf().names.clone();
    let choice = GetDlgItem(Some(window), OTHERS as i32).unwrap_or_default();
    let mut grew = false;
    for name in found {
        if !state.names.borrow().contains(&name) {
            SendMessageW(choice, CB_ADDSTRING, None, Some(LPARAM(HSTRING::from(name.as_str()).as_ptr() as isize)));
            state.names.borrow_mut().push(name);
            state.ticks.borrow_mut().push(false);
            grew = true;
        }
    }
    if grew {
        arrange(window);
    }
}

unsafe fn news(window: HWND) {
    let Some(state) = state(window) else { return };
    more_names(window);
    let known = {
        let shelf = state.loader.shelf();
        // With several days the last one is a full one. With fewer, the first reading says where to begin.
        shelf.days.len() > 2 || shelf.first_read()
    };
    if known && !state.placed.get() {
        // Opens on the last day, or on less if the log is younger.
        let all = all(state);
        look_at(window, Span::last(all.long().min(DAY_SECONDS as f64), all));
    }
    let _ = InvalidateRect(Some(state.graph.get()), None, false);
}

unsafe fn paint(window: HWND, graph: HWND) {
    let mut p = PAINTSTRUCT::default();
    BeginPaint(graph, &mut p);
    if let Some(state) = state(window) {
        let shelf = state.loader.shelf();
        let message = match () {
            _ if !shelf.known => Some(tr("Reading the log.")),
            _ if shelf.days.is_empty() && Choices::read().log => Some(tr("The first readings will be here in a moment.")),
            _ if shelf.days.is_empty() => {
                Some(tr("There is no log yet. Right-click the meters, choose Settings and tick \"Keep a log of the readings\"."))
            }
            _ if state.shown.get() == 0 => Some(tr("Choose a meter above.")),
            _ => None,
        };
        let picked = state.picked.borrow();
        let scene = Scene {
            picked: &picked,
            shelf: &shelf,
            span: state.span.get(),
            shown: state.shown.get(),
            cursor: state.cursor.get(),
            unit: state.unit,
            palette: state.look.borrow().palette,
            message,
        };
        if let Ok(mut chart) = state.chart.try_borrow_mut() {
            if let Some(said) = chart.draw(graph, &scene) {
                state.said.replace(said);
            }
        }
    }
    let _ = EndPaint(graph, &p);
}

unsafe fn point_at(graph: HWND, state: &State, at: Option<f64>) {
    state.cursor.set(at);
    let _ = InvalidateRect(Some(graph), None, false);
}

extern "system" fn on_graph(graph: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        let Ok(window) = GetParent(graph) else { return DefWindowProcW(graph, msg, wp, lp) };
        let Some(state) = state(window) else { return DefWindowProcW(graph, msg, wp, lp) };
        let x = (lp.0 & 0xffff) as i16 as i32;
        match msg {
            WM_PAINT => paint(window, graph),
            WM_ERASEBKGND => return LRESULT(1),
            WM_GETDLGCODE => {
                // Esc clears what is picked, when something is; otherwise it is left to the window as usual.
                let message = (lp.0 as *const MSG).as_ref();
                let escape = message.is_some_and(|m| m.message == WM_KEYDOWN && m.wParam.0 == VK_ESCAPE.0 as usize);
                let wanted = if escape && !state.picked.borrow().is_empty() { DLGC_WANTMESSAGE } else { 0 };
                return LRESULT((DLGC_WANTARROWS | DLGC_WANTCHARS | wanted) as isize);
            }
            // What the graph shows, for screen readers.
            WM_GETTEXTLENGTH => return LRESULT(state.said.borrow().encode_utf16().count() as isize),
            WM_GETTEXT if wp.0 > 0 && lp.0 != 0 => {
                let said = state.said.borrow();
                let mut units: Vec<u16> = said.encode_utf16().take(wp.0 - 1).collect();
                units.push(0);
                std::ptr::copy_nonoverlapping(units.as_ptr(), lp.0 as *mut u16, units.len());
                return LRESULT(units.len() as isize - 1);
            }
            WM_LBUTTONDOWN => {
                let _ = SetFocus(Some(graph));
                SetCapture(graph);
                let keys = wp.0 as u32;
                if keys & MK_SHIFT.0 != 0 {
                    // Shift picks a stretch; with Ctrl it is added to those picked before.
                    let at = moment(state, x);
                    let add = keys & MK_CONTROL.0 != 0;
                    let mut picked = state.picked.borrow_mut();
                    if !add {
                        picked.clear();
                    }
                    picked.push(Span { from: at, to: at });
                    state.picking.set(Some((at, add)));
                } else {
                    state.drag.set(Some((x, state.span.get())));
                }
            }
            WM_LBUTTONUP | WM_CAPTURECHANGED => {
                let picking = state.picking.take().is_some();
                if (state.drag.take().is_some() || picking) && msg == WM_LBUTTONUP {
                    let _ = ReleaseCapture();
                }
                if picking {
                    // A click without a drag picks nothing; the others stay.
                    let mut picked = state.picked.borrow_mut();
                    let joined = crate::summary::join(std::mem::take(&mut *picked));
                    *picked = joined;
                    drop(picked);
                    let _ = InvalidateRect(Some(graph), None, false);
                }
            }
            WM_LBUTTONDBLCLK => zoom(window, Some(moment(state, x)), 0.5),
            WM_MOUSEMOVE => {
                if let Some((began, _)) = state.picking.get() {
                    let at = moment(state, x);
                    if let Some(last) = state.picked.borrow_mut().last_mut() {
                        *last = Span { from: began.min(at), to: began.max(at) };
                    }
                }
                if let Some((from, span)) = state.drag.get() {
                    let (left, right) = plot(wide(state));
                    let part = (from - x) as f32 / scale(state) / (right - left);
                    look_at(window, span.slide(span.long() * part as f64, all(state)));
                }
                point_at(graph, state, Some(moment(state, x)));
                let mut leave = TRACKMOUSEEVENT {
                    cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: graph,
                    dwHoverTime: 0,
                };
                let _ = TrackMouseEvent(&mut leave);
            }
            WM_MOUSELEAVE => point_at(graph, state, None),
            WM_MOUSEWHEEL | WM_MOUSEHWHEEL => wheel(window, msg, wp, lp),
            WM_KEYDOWN => {
                let far = all(state);
                let long = state.span.get().long();
                match VIRTUAL_KEY(wp.0 as u16) {
                    VK_LEFT => slide(window, -0.1),
                    VK_RIGHT => slide(window, 0.1),
                    VK_PRIOR => slide(window, -1.0),
                    VK_NEXT => slide(window, 1.0),
                    VK_UP | VK_ADD | VK_OEM_PLUS => zoom(window, None, ZOOM),
                    VK_DOWN | VK_SUBTRACT | VK_OEM_MINUS => zoom(window, None, 1.0 / ZOOM),
                    VK_HOME => look_at(window, Span { from: far.from, to: far.from + long }),
                    VK_END => look_at(window, Span::last(long, far)),
                    VK_ESCAPE => {
                        state.picked.borrow_mut().clear();
                        let _ = InvalidateRect(Some(graph), None, false);
                    }
                    _ => return DefWindowProcW(graph, msg, wp, lp),
                }
            }
            _ => return DefWindowProcW(graph, msg, wp, lp),
        }
        LRESULT(0)
    }
}

/// The wheel zooms about the pointer; with Shift, or tilted, it moves through time.
unsafe fn wheel(window: HWND, msg: u32, wp: WPARAM, lp: LPARAM) {
    let Some(state) = state(window) else { return };
    let turns = (wp.0 >> 16) as i16 as f64 / WHEEL_DELTA as f64;
    if msg == WM_MOUSEHWHEEL {
        slide(window, turns * 0.1);
    } else if wp.0 as u32 & MK_SHIFT.0 != 0 {
        slide(window, -turns * 0.1);
    } else {
        let mut at = POINT { x: (lp.0 & 0xffff) as i16 as i32, y: (lp.0 >> 16) as i16 as i32 };
        let _ = ScreenToClient(state.graph.get(), &mut at);
        zoom(window, Some(moment(state, at.x)), ZOOM.powf(turns));
    }
}

extern "system" fn on_message(window: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        let Some(state) = state(window) else { return DefWindowProcW(window, msg, wp, lp) };
        match msg {
            WM_COMMAND => {
                let (id, what) = (wp.0 & 0xffff, (wp.0 >> 16) as u32);
                if id == OTHERS {
                    if what == CBN_CLOSEUP {
                        choose_computer(window, true);
                    }
                } else if id == CONTACT && what == BN_CLICKED {
                    crate::settings::contact(window);
                } else if what == BN_CLICKED {
                    command(window, id);
                }
            }
            WM_NOTIFY => {
                let header = &*(lp.0 as *const NMHDR);
                if header.code == NM_CUSTOMDRAW && header.idFrom == CONTACT {
                    return crate::settings::draw_link(&*(lp.0 as *const NMCUSTOMDRAW), &state.look.borrow(), true);
                }
                if header.code == NM_CUSTOMDRAW {
                    return state.look.borrow().draw_button(&*(lp.0 as *const NMCUSTOMDRAW));
                }
            }
            WM_MEASUREITEM => {
                let measure = &mut *(lp.0 as *mut MEASUREITEMSTRUCT);
                if measure.CtlType == ODT_COMBOBOX {
                    measure.itemHeight = state.look.borrow().px(24) as u32;
                    return LRESULT(1);
                }
            }
            WM_DRAWITEM => {
                let draw = &*(lp.0 as *const DRAWITEMSTRUCT);
                if draw.CtlType == ODT_COMBOBOX {
                    draw_choice(state, draw);
                    return LRESULT(1);
                }
            }
            WM_SETCURSOR => {
                if GetDlgItem(Some(window), CONTACT as i32).is_ok_and(|link| link == HWND(wp.0 as *mut _)) {
                    if let Ok(hand) = LoadCursorW(None, IDC_HAND) {
                        SetCursor(Some(hand));
                        return LRESULT(1);
                    }
                }
                return DefWindowProcW(window, msg, wp, lp);
            }
            WM_MOUSEWHEEL | WM_MOUSEHWHEEL => wheel(window, msg, wp, lp),
            WM_TIMER => refresh(window),
            NEWS => news(window),
            SAVED => {
                state.saving.set(false);
                if wp.0 == 0 {
                    let text = tr("The file could not be written. Please choose another place and try again.");
                    tell(window, text, MB_ICONWARNING);
                }
            }
            WM_ERASEBKGND => {
                let mut area = RECT::default();
                let _ = GetClientRect(window, &mut area);
                FillRect(HDC(wp.0 as *mut _), &area, state.look.borrow().page);
                let look = state.look.borrow();
                let beside = crate::settings::link_width(window, &look) + look.px(24);
                crate::band::paint(HDC(wp.0 as *mut _), &area, &look, beside);
                return LRESULT(1);
            }
            WM_SIZE => {
                arrange(window);
                wish(window);
            }
            WM_MOVING if crate::kept::moving(window, &mut *(lp.0 as *mut RECT)) => return LRESULT(1),
            WM_SIZING => {
                crate::kept::sizing(window);
                return DefWindowProcW(window, msg, wp, lp);
            }
            WM_GETMINMAXINFO => {
                let dpi = GetDpiForWindow(window).max(96) as i32;
                let limits = &mut *(lp.0 as *mut MINMAXINFO);
                limits.ptMinTrackSize = POINT { x: 420 * dpi / 96, y: (380 + crate::band::HEIGHT) * dpi / 96 };
            }
            WM_DPICHANGED => {
                let old = state.look.replace(Look::new((wp.0 & 0xffff) as u32));
                let r = &*(lp.0 as *const RECT);
                let flags = SWP_NOZORDER | SWP_NOACTIVATE;
                let _ = SetWindowPos(window, None, r.left, r.top, r.right - r.left, r.bottom - r.top, flags);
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
            WM_CLOSE => {
                let question = tr("The CSV file is still being written. Do you want to close and leave it unfinished?");
                let kind = MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2;
                if !state.saving.get() || tell(window, question, kind) == IDYES {
                    let _ = DestroyWindow(window);
                }
            }
            WM_ENDSESSION if wp.0 != 0 => {
                let _ = DestroyWindow(window);
            }
            WM_DESTROY => {
                keep_place(window);
                PostQuitMessage(0);
            }
            WM_NCDESTROY => {
                drop(Box::from_raw(SetWindowLongPtrW(window, GWLP_USERDATA, 0) as *mut State));
                return DefWindowProcW(window, msg, wp, lp);
            }
            _ => return DefWindowProcW(window, msg, wp, lp),
        }
        LRESULT(0)
    }
}

unsafe fn tell(window: HWND, text: &str, kind: MESSAGEBOX_STYLE) -> MESSAGEBOX_RESULT {
    MessageBoxW(Some(window), &HSTRING::from(text), w!("Taskbar System HUD"), kind)
}

unsafe fn export(window: HWND) {
    let Some(state) = state(window) else { return };
    let Some(folder) = log::folder() else { return };
    if state.saving.get() {
        tell(window, tr("The last file is still being written. Please wait a moment."), MB_ICONINFORMATION);
        return;
    }
    if state.loader.shelf().days.is_empty() {
        tell(window, tr("There are no readings to save yet."), MB_ICONINFORMATION);
        return;
    }
    let Some(file) = ask_where(window) else { return };
    // The stretches picked, if any; else the whole view.
    let picked = state.picked.borrow().clone();
    let spans = if picked.is_empty() { vec![state.span.get()] } else { picked };
    let (who, archive, to) = (state.who.borrow().clone(), state.archive.get(), window.0 as isize);
    state.saving.set(true);
    std::thread::spawn(move || {
        let done = write_csv(&folder, &file, &spans, &who, archive).is_ok();
        let _ = PostMessageW(Some(HWND(to as *mut _)), SAVED, WPARAM(done as usize), LPARAM(0));
    });
}

unsafe fn ask_where(window: HWND) -> Option<PathBuf> {
    let dialog: IFileSaveDialog = CoCreateInstance(&FileSaveDialog, None, CLSCTX_INPROC_SERVER).ok()?;
    let kind_name = HSTRING::from(tr("Comma separated values"));
    let kinds = [COMDLG_FILTERSPEC { pszName: PCWSTR(kind_name.as_ptr()), pszSpec: w!("*.csv") }];
    dialog.SetFileTypes(&kinds).ok()?;
    dialog.SetDefaultExtension(w!("csv")).ok()?;
    dialog.SetTitle(&HSTRING::from(tr("Save the readings in view"))).ok()?;
    dialog.SetFileName(w!("Taskbar System HUD log.csv")).ok()?;
    dialog.Show(Some(window)).ok()?;
    let path = dialog.GetResult().ok()?.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
    let text = path.to_string().ok();
    CoTaskMemFree(Some(path.0 as *const _));
    text.map(PathBuf::from)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lang::Lang;

    /// The buttons' words in a language, measured as `arrange` measures them, in its groups.
    fn widths(language: Lang, look: &Look) -> Vec<Vec<i32>> {
        let words = |text: &'static str, more: i32| unsafe { look.measure(false, language.tr(text), None).0 + more };
        vec![
            METERS.iter().map(|m| words(m, BUTTON_MORE)).collect(),
            RANGES.iter().map(|r| words(r.0, BUTTON_MORE)).collect(),
            ZOOMS.iter().map(|z| words(z.1, BUTTON_MORE)).collect(),
            vec![words("With archive", TICK_MORE), words("This computer", CHOICE_MORE + TICK_ROOM), words("Save as CSV", BUTTON_MORE)],
        ]
    }

    /// In every language each button fits the narrowest window, and at the width the window opens with the buttons
    /// take two rows at most, so the graphs keep their room.
    #[test]
    fn every_language_fits_the_window() {
        for language in Lang::ALL {
            let look = Look::new_in(96, language);
            let groups = widths(language, &look);
            let narrowest = 420 - 2 * 12;
            for w in groups.iter().flatten() {
                assert!(*w <= narrowest, "{language:?}: a button of {w}");
            }
            let (places, _) = rows(&groups, 1120 - 16, 1.0, crate::band::HEIGHT);
            let lines: std::collections::HashSet<i32> = places.iter().map(|p| p.1).collect();
            assert!(lines.len() <= 2, "{language:?}: {} rows", lines.len());
            assert!(places.iter().all(|(x, _, w)| x + w <= 1120 - 16 - 12), "{language:?}");
        }
    }

    /// The ticks become the computers shown, in the list's order; with none ticked, this computer.
    #[test]
    #[ignore = "opens the log window for a moment, without reading or writing the registry"]
    fn the_window_opens_where_it_was_kept() {
        unsafe {
            let window = open().expect("the log window");
            let kept = [140, 90, 1040, 790, 0];
            assert!(restore(window, &kept));
            let _ = ShowWindow(window, SW_SHOWNOACTIVATE);
            let mut r = RECT::default();
            let _ = GetWindowRect(window, &mut r);
            let again = crate::kept::place_of(window).unwrap();
            println!("window {:?}, kept again {again:?}", (r.left, r.top, r.right, r.bottom));
            // Snapped to the left half by hand: what is kept is where it is now, not where it was before the snap.
            let mut screen = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
            let _ = GetMonitorInfoW(MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST), &mut screen);
            let half = screen.rcWork;
            let _ = SetWindowPos(window, None, half.left, half.top, (half.right - half.left) / 2, half.bottom - half.top, SWP_NOZORDER | SWP_NOACTIVATE);
            let mut moved = RECT::default();
            let _ = GetWindowRect(window, &mut moved);
            let snapped = crate::kept::place_of(window).unwrap();
            let _ = DestroyWindow(window);
            assert_eq!((r.left, r.top, r.right, r.bottom), (140, 90, 1040, 790));
            assert_eq!(again[..5], [140, 90, 1040, 790, 0]);
            assert_eq!(snapped[..4], [moved.left, moved.top, moved.right, moved.bottom]);
        }
    }

    #[test]
    fn the_ticked_computers_are_shown() {
        let names = vec!["nas".to_string(), "pi".to_string()];
        assert_eq!(ticked(&[true, false, false], &names), [None]);
        assert_eq!(ticked(&[false, true, true], &names), [Some("nas".to_string()), Some("pi".to_string())]);
        assert_eq!(ticked(&[true, false, true], &names), [None, Some("pi".to_string())]);
        assert_eq!(ticked(&[false, false, false], &names), [None]);
        assert_eq!(ticked_text(&[None, Some("pi".into())]), "This computer, pi");
    }

    /// The same at 150 and 200 percent.
    #[test]
    fn r12_every_language_fits_the_log_window_when_scaled() {
        for dpi in [144u32, 192] {
            let s = dpi as f32 / 96.0;
            for language in Lang::ALL {
                let look = Look::new_in(dpi, language);
                let words = |text: &'static str, more: i32| unsafe { look.measure(false, language.tr(text), None).0 + look.px(more) };
                let groups = vec![
                    METERS.iter().map(|m| words(m, BUTTON_MORE)).collect::<Vec<_>>(),
                    RANGES.iter().map(|r| words(r.0, BUTTON_MORE)).collect(),
                    ZOOMS.iter().map(|z| words(z.1, BUTTON_MORE)).collect(),
                    vec![words("With archive", TICK_MORE), words("This computer", CHOICE_MORE + TICK_ROOM), words("Save as CSV", BUTTON_MORE)],
                ];
                let narrowest = ((420 - 2 * 12) as f32 * s) as i32;
                for w in groups.iter().flatten() {
                    assert!(*w <= narrowest, "{dpi} {language:?}: a button of {w}");
                }
                let right = ((1120 - 16) as f32 * s) as i32;
                let (places, _) = rows(&groups, right, s, crate::band::HEIGHT);
                let lines: std::collections::HashSet<i32> = places.iter().map(|p| p.1).collect();
                assert!(lines.len() <= 2, "{dpi} {language:?}: {} rows", lines.len());
            }
        }
    }
}
