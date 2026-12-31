//! The window that shows the log. It runs on its own, apart from the meters, and only reads.

use crate::chart::{near, plot, Chart, Scene, METERS};
use crate::choices::Choices;
use crate::csv::write_csv;
use crate::dates::{day_of, now, DAY_SECONDS};
use crate::heat::Unit;
use crate::lang::tr;
use crate::log;
use crate::look::{bring_forward, control, gdi, mix, register, Look, Palette, Rgb, SPEAK};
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
const TITLE: &str = texts!("Taskbar System HUD logs");
const GRAPHS: PCWSTR = w!("TaskbarSystemHudGraphs");
const SHOWN: PCWSTR = w!("LogMeters");

const METER: usize = 100;
const RANGE: usize = 200;
const NEARER: usize = 210;
const FURTHER: usize = 211;
const LATEST: usize = 212;
const EXPORT: usize = 221;
const OTHERS: usize = 222;
const CONTACT: usize = 223;
const DIARY: usize = 224;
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
const BUTTON_MORE: i32 = 22;
/// The choice of computers needs room for its arrow, and its list for the tick boxes.
const CHOICE_MORE: i32 = 40;
const TICK_ROOM: i32 = 26;
/// A tick in Segoe Fluent Icons and Segoe MDL2 Assets.
const TICK: &str = "\u{e73e}";
const NEWS: u32 = WM_APP + 2;
const SAVED: u32 = WM_APP + 3;
const WHOSE: u32 = WM_APP + 4;
const REFRESH_MS: u32 = 5000;
const ZOOM: f64 = 0.8;
/// How far an arrow of the scroll bar or a notch of the wheel over it moves the graphs, at 100 percent.
const STEP_DOWN: f32 = 60.0;

struct State {
    look: RefCell<Look>,
    chart: RefCell<Chart>,
    loader: Loader,
    graph: Cell<HWND>,
    /// The part that had the keyboard when the window was last left.
    focus: Cell<HWND>,
    span: Cell<Span>,
    /// The right edge follows the clock.
    live: Cell<bool>,
    /// The span has been set from what the log holds.
    placed: Cell<bool>,
    shown: Cell<u8>,
    /// The computers whose figures the graphs show (see shelf::Wish), as last applied.
    who: RefCell<Vec<Option<String>>>,
    /// The other computers in the choice, after "This computer", in its order.
    names: RefCell<Vec<String>>,
    /// Which lines of the choice are ticked: "This computer" first, then `names`.
    ticks: RefCell<Vec<bool>>,
    cursor: Cell<Option<f64>>,
    drag: Cell<Option<(i32, Span)>>,
    said: RefCell<String>,
    saving: Cell<bool>,
    /// The stretches picked with Shift and drag, and the one being dragged: where it began, and whether Ctrl adds it
    /// to the others.
    picked: RefCell<Vec<Span>>,
    picking: Cell<Option<(f64, bool)>>,
}

/// The graphs shown, one bit each, from the saved number. The power graph came in version 1.2.0, and its bit is kept the
/// other way round, so that it is there for a person whose choice was saved before.
fn shown_from(saved: Option<u32>) -> u8 {
    const POWER: u8 = 1 << 5;
    saved.map_or(0b111111, |s| (s as u8 & 0b111111) ^ POWER)
}

fn shown_kept(shown: u8) -> u32 {
    (shown ^ 1 << 5) as u32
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

/// Tells the log window and the diary over it, which run apart from Settings, that the language changed.
pub fn tell_language() {
    // A test leaves the windows of the person at this computer alone.
    if cfg!(test) {
        return;
    }
    for class in [CLASS, crate::diary_box::CLASS] {
        if let Ok(open) = unsafe { FindWindowW(class, None) } {
            let _ = unsafe { PostMessageW(Some(open), SPEAK, WPARAM(0), LPARAM(0)) };
        }
    }
}

/// Says every word of the window again after the language changed.
unsafe fn speak(window: HWND) {
    crate::lang::reload();
    let Some(state) = state(window) else { return };
    let part = |id: usize| GetDlgItem(Some(window), id as i32).unwrap_or_default();
    let _ = SetWindowTextW(window, &HSTRING::from(tr(TITLE)));
    let meters = METERS.iter().enumerate().map(|(i, name)| (METER + i, *name));
    let ranges = RANGES.iter().enumerate().map(|(i, (name, _))| (RANGE + i, *name));
    let others = [(DIARY, crate::diary_box::LINK), (EXPORT, "Save as CSV"), (CONTACT, "Contact us")];
    for (id, words) in meters.chain(ranges).chain(ZOOMS).chain(others) {
        let _ = SetWindowTextW(part(id), &HSTRING::from(tr(words)));
    }
    // The choice's first line is this computer; the names after it are not ours to translate.
    let choice = part(OTHERS);
    let at = SendMessageW(choice, CB_GETCURSEL, None, None).0.max(0) as usize;
    SendMessageW(choice, CB_DELETESTRING, Some(WPARAM(0)), None);
    SendMessageW(choice, CB_INSERTSTRING, Some(WPARAM(0)), Some(LPARAM(HSTRING::from(tr("This computer")).as_ptr() as isize)));
    SendMessageW(choice, CB_SETCURSEL, Some(WPARAM(at)), None);
    if let Some(chart) = Chart::new() {
        *state.chart.borrow_mut() = chart;
    }
    let old = state.look.replace(Look::new(GetDpiForWindow(window)));
    arrange(window);
    drop(old);
    let _ = RedrawWindow(Some(window), None, None, RDW_INVALIDATE | RDW_ERASE | RDW_ALLCHILDREN);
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
    if let Some(v) = crate::kept::place_to_keep(window).filter(|_| !cfg!(test)) {
        crate::kept::save(LOG_AT, &v);
    }
}

/// Makes the window, not yet shown.
pub unsafe fn open() -> Option<HWND> {
    let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    // Where the archive is, is looked up by the thread that reads the days: its folders may be on a drive or a share that
    // is slow to answer, and the window opens without them.
    let own = log::folder()?;
    let Some(chart) = Chart::new() else { return None };
    let Some(instance) = register(CLASS, Some(on_message), IDC_ARROW) else { return None };
    if register(GRAPHS, Some(on_graph), IDC_CROSS).is_none() {
        return None;
    }
    let made = CreateWindowExW(
        WS_EX_CONTROLPARENT,
        CLASS,
        &HSTRING::from(tr(TITLE)),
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
    let loader = Loader::start(move || log::places().unwrap_or_else(|| log::Places::only(own.clone())), move || {
        let _ = PostMessageW(Some(HWND(to as *mut _)), NEWS, WPARAM(0), LPARAM(0));
    });
    // Someone who looks for days from before Windows was installed again is asked about them here.
    #[cfg(not(test))]
    std::thread::spawn(move || {
        if crate::archive::whose().is_some() {
            let _ = PostMessageW(Some(HWND(to as *mut _)), WHOSE, WPARAM(0), LPARAM(0));
        }
    });
    let end = now() as f64;
    let state = State {
        look: RefCell::new(Look::new(GetDpiForWindow(window))),
        chart: RefCell::new(chart),
        loader,
        graph: Cell::new(HWND::default()),
        focus: Cell::new(HWND::default()),
        span: Cell::new(Span { from: end - 3600.0, to: end }),
        live: Cell::new(true),
        placed: Cell::new(false),
        shown: Cell::new(shown_from(read_number(OWN_KEY, SHOWN))),
        who: RefCell::new(vec![None]),
        names: RefCell::new(Vec::new()),
        ticks: RefCell::new(vec![true]),
        cursor: Cell::new(None),
        drag: Cell::new(None),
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
        control(window, w!("BUTTON"), tr(crate::diary_box::LINK), push | group, DIARY, &look).ok()?;
        control(window, w!("BUTTON"), tr("Save as CSV"), push | group, EXPORT, &look).ok()?;
        state.graph.set(control(window, GRAPHS, "Graphs", stop | group, GRAPH, &look).ok()?);
        state.focus.set(state.graph.get());
        if look.palette.dark {
            let _ = SetWindowTheme(state.graph.get(), w!("DarkMode_Explorer"), PCWSTR::null());
        }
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
    let (w, h) = ((1120 * dpi / 96).min(wide * 9 / 10), (860 * dpi / 96).min(tall * 9 / 10).max(least_high(dpi, tall)));
    let (x, y) = (room.left + (wide - w) / 2, room.top + (tall - h) / 2);
    let _ = SetWindowPos(window, None, x, y, w, h, SWP_NOZORDER | SWP_NOACTIVATE);
}

/// The least height of the window on a screen with so much room: never more than there is.
fn least_high(dpi: i32, room: i32) -> i32 {
    ((380 + crate::band::HEIGHT) * dpi / 96).min(room)
}

/// Sets the buttons in rows, as many as the width asks for, and gives the graphs the rest.
unsafe fn arrange(window: HWND) {
    let Some(state) = state(window) else { return };
    let mut area = RECT::default();
    let _ = GetClientRect(window, &mut area);
    let groups: [&[usize]; 4] = [
        &[METER, METER + 1, METER + 2, METER + 3, METER + 4, METER + 5],
        &[RANGE, RANGE + 1, RANGE + 2, RANGE + 3, RANGE + 4],
        &[NEARER, FURTHER, LATEST],
        &[OTHERS, DIARY, EXPORT],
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
                        let more = BUTTON_MORE;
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
            let _ = save_number(SHOWN, shown_kept(state.shown.get()));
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
        EXPORT => export(window),
        // The day in the middle of the graphs, or today while they follow the clock.
        DIARY => {
            let span = state.span.get();
            crate::diary_box::show(window, if state.live.get() { now() } else { ((span.from + span.to) / 2.0) as i64 });
            let _ = SetFocus(GetDlgItem(Some(window), DIARY as i32).ok());
        }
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

/// What stands in place of the graphs, if there is nothing to draw. With the archive's drive away, no day at hand does not
/// mean that there is no log.
fn message(shelf: &crate::shelf::Shelf, logging: bool, shown: u8) -> Option<&'static str> {
    match () {
        _ if !shelf.known => Some(tr("Reading the log.")),
        _ if shelf.days.is_empty() && shelf.away => Some(tr(crate::report::LEFT_OUT)),
        _ if shelf.days.is_empty() && logging => Some(tr("The first readings will be here in a moment.")),
        _ if shelf.days.is_empty() => {
            Some(tr("There is no log yet. To start one:\n\n1. Right-click the meters.\n2. Choose \"Settings\".\n3. Tick \"Keep a log of the readings\"."))
        }
        _ if shown == 0 => Some(tr("Choose a meter above.")),
        _ => None,
    }
}

/// What the window says while no log was ever started.
#[cfg(test)]
pub fn empty_log() -> &'static str {
    message(&crate::shelf::Shelf { known: true, ..Default::default() }, false, 1).unwrap()
}

unsafe fn paint(window: HWND, graph: HWND) {
    let mut p = PAINTSTRUCT::default();
    BeginPaint(graph, &mut p);
    if let Some(state) = state(window) {
        let shelf = state.loader.shelf();
        let message = message(&shelf, Choices::read().log, state.shown.get());
        let picked = state.picked.borrow();
        let scene = Scene {
            picked: &picked,
            shelf: &shelf,
            span: state.span.get(),
            shown: state.shown.get(),
            cursor: state.cursor.get(),
            unit: Unit::from_saved(read_number(OWN_KEY, crate::HEAT_NAME)),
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
    if let Some(state) = state(window) {
        fit_bar(window, state);
    }
}

/// Gives the graphs a scroll bar as high as all of them, or takes it away where the window has room for them.
unsafe fn fit_bar(window: HWND, state: &State) {
    let Ok((down, full)) = state.chart.try_borrow().map(|c| (c.down.get(), c.full.get())) else { return };
    let (graph, scale) = (state.graph.get(), scale(state));
    let mut inside = RECT::default();
    let _ = GetClientRect(graph, &mut inside);
    let mut now = SCROLLINFO { cbSize: size_of::<SCROLLINFO>() as u32, fMask: SIF_RANGE | SIF_PAGE | SIF_POS, ..Default::default() };
    let _ = GetScrollInfo(graph, SB_VERT, &mut now);
    let (most, page) = if full > 0.0 { ((full * scale).ceil() as i32 - 1, inside.bottom.max(1) as u32) } else { (0, 0) };
    let to = (down * scale).round() as i32;
    if (now.nMax, now.nPage, now.nPos) == (most, page, to) {
        return;
    }
    let shown = has_bar(graph);
    SetScrollInfo(graph, SB_VERT, &SCROLLINFO { nMin: 0, nMax: most, nPage: page, nPos: to, ..now }, true);
    if has_bar(graph) != shown {
        // The graphs are narrower or wider now.
        wish(window);
        let _ = InvalidateRect(Some(graph), None, false);
    }
}

unsafe fn has_bar(graph: HWND) -> bool {
    GetWindowLongW(graph, GWL_STYLE) as u32 & WS_VSCROLL.0 != 0
}

/// Scrolls the graphs to so many dots from the top; drawing them keeps to their end.
unsafe fn scroll_to(state: &State, to: i32) {
    if let Ok(chart) = state.chart.try_borrow() {
        chart.down.set(to.max(0) as f32 / scale(state));
    }
    let _ = InvalidateRect(Some(state.graph.get()), None, false);
}

unsafe fn scrolled(graph: HWND, state: &State, how: SCROLLBAR_COMMAND) {
    let mut info = SCROLLINFO { cbSize: size_of::<SCROLLINFO>() as u32, fMask: SIF_ALL, ..Default::default() };
    let _ = GetScrollInfo(graph, SB_VERT, &mut info);
    let (line, page) = ((STEP_DOWN * scale(state)) as i32, info.nPage as i32);
    scroll_to(state, match how {
        SB_LINEUP => info.nPos - line,
        SB_LINEDOWN => info.nPos + line,
        SB_PAGEUP => info.nPos - page,
        SB_PAGEDOWN => info.nPos + page,
        SB_THUMBTRACK | SB_THUMBPOSITION => info.nTrackPos,
        SB_TOP => 0,
        SB_BOTTOM => info.nMax,
        _ => return,
    });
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
            WM_VSCROLL => scrolled(graph, state, SCROLLBAR_COMMAND((wp.0 & 0xffff) as i32)),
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
                    // What is in view is picked, as by Shift and a drag from side to side, or with Ctrl added to the others.
                    VK_SPACE => {
                        let mut picked = std::mem::take(&mut *state.picked.borrow_mut());
                        if GetKeyState(VK_CONTROL.0 as i32) >= 0 {
                            picked.clear();
                        }
                        picked.push(state.span.get());
                        *state.picked.borrow_mut() = crate::summary::join(picked);
                        let _ = InvalidateRect(Some(graph), None, false);
                    }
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

/// The wheel zooms about the pointer; with Shift, or tilted, it moves through time. Over the graphs' scroll bar it scrolls.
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
        let mut inside = RECT::default();
        let _ = GetClientRect(state.graph.get(), &mut inside);
        if has_bar(state.graph.get()) && at.x >= inside.right {
            let down = state.chart.try_borrow().map_or(0.0, |c| c.down.get());
            return scroll_to(state, ((down - turns as f32 * STEP_DOWN) * scale(state)).round() as i32);
        }
        zoom(window, Some(moment(state, at.x)), ZOOM.powf(turns));
    }
}

extern "system" fn on_message(window: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let _at_work = crate::look::AtWork::on(window);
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
            // Windows gives the keyboard to the window itself when a person comes back to it: it goes to the part that had it.
            WM_ACTIVATE => {
                let at = GetFocus();
                if (wp.0 & 0xffff) as u32 == WA_INACTIVE && IsChild(window, at).as_bool() {
                    state.focus.set(at);
                }
                return DefWindowProcW(window, msg, wp, lp);
            }
            WM_SETFOCUS => {
                let _ = SetFocus(Some(state.focus.get()));
            }
            WM_TIMER => refresh(window),
            NEWS => news(window),
            SPEAK => speak(window),
            WHOSE => {
                if crate::settings::ask_whose(window).is_some() {
                    wish(window);
                }
            }
            SAVED => {
                state.saving.set(false);
                if wp.0 == 0 {
                    let text = tr("The file could not be written.\n\n1. Choose another place.\n2. Try again.");
                    tell(window, text, MB_ICONWARNING);
                } else if wp.0 == 2 {
                    tell(window, tr("The file is saved, but some days of the log are not in it, because they could not be read just now. Their folder may be out of reach or in use by another program. To include them, save the file again later."), MB_ICONWARNING);
                }
            }
            WM_ERASEBKGND => {
                let mut area = RECT::default();
                let _ = GetClientRect(window, &mut area);
                let look = state.look.borrow();
                let beside = crate::settings::link_width(window, &look) + look.px(24);
                crate::look::at_once(HDC(wp.0 as *mut _), |dc| {
                    FillRect(dc, &area, look.page);
                    crate::band::paint(dc, &area, &look, beside);
                });
                return LRESULT(1);
            }
            WM_SIZE => {
                arrange(window);
                wish(window);
            }
            WM_DISPLAYCHANGE => crate::kept::back_in_view(window),
            WM_MOVING if crate::kept::moving(window, &mut *(lp.0 as *mut RECT)) => return LRESULT(1),
            WM_SIZING => {
                crate::kept::sizing(window);
                return DefWindowProcW(window, msg, wp, lp);
            }
            WM_GETMINMAXINFO => {
                let dpi = GetDpiForWindow(window).max(96) as i32;
                let limits = &mut *(lp.0 as *mut MINMAXINFO);
                let mut screen = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
                let known = GetMonitorInfoW(MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST), &mut screen).as_bool();
                let room = if known { screen.rcWork.bottom - screen.rcWork.top } else { i32::MAX };
                limits.ptMinTrackSize = POINT { x: 420 * dpi / 96, y: least_high(dpi, room) };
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
                let question = tr("The CSV file is not finished yet. Do you want to close this window now? If you do, the file stays incomplete.");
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
                crate::look::let_go(window, Box::from_raw(SetWindowLongPtrW(window, GWLP_USERDATA, 0) as *mut State));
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
    if state.saving.get() {
        tell(window, tr("The last file is still being written. Please wait a moment."), MB_ICONINFORMATION);
        return;
    }
    let nothing = nothing_to_save(&state.loader.shelf());
    if let Some(why) = nothing {
        tell(window, why, MB_ICONINFORMATION);
        return;
    }
    // The stretches picked, if any; else the whole view.
    let picked = state.picked.borrow().clone();
    let Some(file) = ask_where(window, save_title(!picked.is_empty())) else { return };
    let spans = if picked.is_empty() { vec![state.span.get()] } else { picked };
    let (who, to) = (state.who.borrow().clone(), window.0 as isize);
    state.saving.set(true);
    std::thread::spawn(move || {
        let written = log::places().and_then(|places| write_csv(&places, &file, &spans, &who).ok());
        let done = written.map_or(0, |all| if all { 1 } else { 2 });
        let _ = PostMessageW(Some(HWND(to as *mut _)), SAVED, WPARAM(done), LPARAM(0));
    });
}

/// Why there is nothing to save, if there is nothing. While the log is being read, or its folder is away, nobody knows yet.
fn nothing_to_save(shelf: &crate::shelf::Shelf) -> Option<&'static str> {
    shelf.days.is_empty().then(|| match message(shelf, true, 1) {
        Some(why) if !shelf.known || shelf.away => why,
        _ => tr("There are no readings to save yet."),
    })
}

/// The title of the window that asks where the file goes. With periods selected, those alone are saved, and not all in view.
fn save_title(picked: bool) -> &'static str {
    tr(if picked { "Save as CSV" } else { "Save the readings in view" })
}

unsafe fn ask_where(window: HWND, title: &str) -> Option<PathBuf> {
    let dialog: IFileSaveDialog = CoCreateInstance(&FileSaveDialog, None, CLSCTX_INPROC_SERVER).ok()?;
    let kind_name = HSTRING::from(tr("Comma separated values"));
    let kinds = [COMDLG_FILTERSPEC { pszName: PCWSTR(kind_name.as_ptr()), pszSpec: w!("*.csv") }];
    dialog.SetFileTypes(&kinds).ok()?;
    dialog.SetDefaultExtension(w!("csv")).ok()?;
    dialog.SetTitle(&HSTRING::from(title)).ok()?;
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

    /// Space on the graphs picks the stretch in view, which only the mouse could do; Ctrl adds another, Esc clears.
    #[test]
    fn a_stretch_is_picked_by_keys() {
        let _own = crate::trial::Settings::new("pick");
        unsafe {
            let window = open().unwrap();
            let state = state(window).unwrap();
            let press = |key: VIRTUAL_KEY, ctrl: bool| {
                let mut keys = [0u8; 256];
                keys[VK_CONTROL.0 as usize] = if ctrl { 0x80 } else { 0 };
                SetKeyboardState(&keys).unwrap();
                SendMessageW(state.graph.get(), WM_KEYDOWN, Some(WPARAM(key.0 as usize)), Some(LPARAM(1)));
                SetKeyboardState(&[0u8; 256]).unwrap();
            };
            let picked = || state.picked.borrow().iter().map(|s| (s.from, s.to)).collect::<Vec<_>>();
            for (from, ctrl, all) in [(1000.0, false, vec![(1000.0, 1600.0)]), (5000.0, true, vec![(1000.0, 1600.0), (5000.0, 5600.0)]), (9000.0, false, vec![(9000.0, 9600.0)])] {
                state.span.set(Span { from, to: from + 600.0 });
                press(VK_SPACE, ctrl);
                assert_eq!(picked(), all);
            }
            press(VK_ESCAPE, false);
            assert!(picked().is_empty());
            let _ = DestroyWindow(window);
            let _ = PeekMessageW(&mut MSG::default(), None, WM_QUIT, WM_QUIT, PM_REMOVE);
        }
    }

    /// The log window at its smallest, on a desktop of its own, with one made-up day of readings, all six graphs and temperatures
    /// in °F.
    fn at_its_smallest(name: &'static str, look: fn(HWND, &State)) {
        crate::trial::out_of_sight(name, || unsafe {
            let _own = crate::trial::Settings::new(name);
            let window = open().unwrap();
            let state = state(window).unwrap();
            let _ = ShowWindow(window, SW_SHOW);
            let _ = SetWindowPos(window, None, 0, 0, 10, 10, SWP_NOZORDER);
            state.shown.set(63);
            assert!(save_number(crate::HEAT_NAME, Unit::Fahrenheit as u32));
            // The window's own reader may put the log of this computer there meanwhile; then once more.
            for _ in 0..200 {
                {
                    let mut row = crate::pack::OWN_EMPTY;
                    row[crate::pack::CPU_HEAT] = 40;
                    let today = day_of(now());
                    let mut view = crate::shelf::View::default();
                    for day in [today - 1, today] {
                        let sheet = std::sync::Arc::new(crate::shelf::Sheet::close(vec![Some(row); crate::pack::ROWS]));
                        view.close.insert(day, sheet.clone());
                        view.wide.insert(day, sheet);
                    }
                    let mut shelf = state.loader.shelf();
                    (shelf.known, shelf.days, shelf.views) = (true, vec![today - 1, today], vec![view]);
                }
                let to = now() as f64;
                state.span.set(Span { from: to - 3600.0, to });
                paint(window, state.graph.get());
                if state.said.borrow().contains("104°F") && has_bar(state.graph.get()) {
                    look(window, state);
                    let _ = DestroyWindow(window);
                    return;
                }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            panic!("bar {}: {}", has_bar(state.graph.get()), state.said.borrow());
        });
    }

    /// Too low for all graphs, the window has a scroll bar, which goes to the last graph; with fewer graphs it has none. The
    /// unit of the temperatures is the one that is chosen now, also in a window that was open before.
    #[test]
    fn a_low_window_scrolls_through_its_graphs() {
        at_its_smallest("log-low", |window, state| unsafe {
            let graph = state.graph.get();
            let down = || state.chart.borrow().down.get();
            let press = |how: SCROLLBAR_COMMAND| {
                SendMessageW(graph, WM_VSCROLL, Some(WPARAM(how.0 as usize)), Some(LPARAM(0)));
                paint(window, graph);
                down()
            };
            assert_eq!((press(SB_LINEDOWN), press(SB_LINEUP)), (STEP_DOWN, 0.0));
            assert!(press(SB_PAGEDOWN) > STEP_DOWN);
            let end = press(SB_BOTTOM);
            assert!(end > 200.0 && press(SB_PAGEDOWN) == end, "{end}");
            // The wheel over the bar scrolls, and over the graphs it zooms as before.
            let mut inside = RECT::default();
            let _ = GetClientRect(graph, &mut inside);
            let wheel = |x: i32| {
                let mut at = POINT { x, y: 20 };
                let _ = ClientToScreen(graph, &mut at);
                let long = state.span.get().long();
                SendMessageW(graph, WM_MOUSEWHEEL, Some(WPARAM((WHEEL_DELTA as usize) << 16)), Some(LPARAM(((at.y as isize) << 16) | (at.x as isize & 0xffff))));
                (down() - end, state.span.get().long() == long)
            };
            assert_eq!(wheel(inside.right + 3), (-STEP_DOWN, true));
            state.chart.borrow().down.set(end);
            assert_eq!(wheel(inside.right / 2), (0.0, false));
            state.shown.set(1);
            paint(window, graph);
            assert!(!has_bar(graph) && down() == 0.0);
        });
    }

    /// A person who comes back to the window, from another one or from a message over it, goes on where they were.
    #[test]
    fn coming_back_gives_the_keyboard_to_the_part_that_had_it() {
        at_its_smallest("log-back", |window, state| unsafe {
            let other = CreateWindowExW(WINDOW_EX_STYLE(0), w!("STATIC"), w!("over"), WS_POPUP | WS_VISIBLE, 0, 0, 50, 50, Some(window), None, None, None).unwrap();
            let _ = SetActiveWindow(window);
            let part = |id: usize| GetDlgItem(Some(window), id as i32).unwrap();
            assert!(GetFocus() == state.graph.get(), "at first the graphs, for the arrow keys");
            for at in [state.graph.get(), part(EXPORT), part(METER)] {
                let _ = SetFocus(Some(at));
                for modal in [false, true] {
                    let _ = EnableWindow(window, !modal);
                    let _ = SetActiveWindow(other);
                    assert!(GetFocus() != at);
                    let _ = EnableWindow(window, true);
                    let _ = SetActiveWindow(window);
                    assert!(GetFocus() == at);
                }
            }
        });
    }

    /// While the log is read, or its folder is away, the window does not say that there are no readings. With periods selected
    /// it does not say that all in view is saved.
    #[test]
    fn saving_says_what_is_so() {
        let shelf = |known, days: &[i64], away| crate::shelf::Shelf { known, days: days.to_vec(), away, ..Default::default() };
        assert_eq!(nothing_to_save(&shelf(false, &[], false)), Some(tr("Reading the log.")));
        assert_eq!(nothing_to_save(&shelf(true, &[], true)), Some(tr(crate::report::LEFT_OUT)));
        assert_eq!(nothing_to_save(&shelf(true, &[], false)), Some(tr("There are no readings to save yet.")));
        assert_eq!(nothing_to_save(&shelf(true, &[5], true)), None);
        assert_eq!([save_title(false), save_title(true)], [tr("Save the readings in view"), tr("Save as CSV")]);
    }

    /// The window is never made higher than the screen has room.
    #[test]
    fn the_smallest_window_fits_a_small_screen() {
        // 1920x1080 with its taskbar, from 100 to 350 percent.
        for dpi in [96, 120, 144, 168, 192, 216, 240, 288, 336] {
            let room = 1080 - 48 * dpi / 96;
            assert_eq!(least_high(dpi, room), room.min(440 * dpi / 96));
        }
    }

    /// The buttons' words in a language, measured as `arrange` measures them, in its groups.
    fn widths(language: Lang, look: &Look) -> Vec<Vec<i32>> {
        let words = |text: &'static str, more: i32| unsafe { look.measure(false, language.tr(text), None).0 + more };
        vec![
            METERS.iter().map(|m| words(m, BUTTON_MORE)).collect(),
            RANGES.iter().map(|r| words(r.0, BUTTON_MORE)).collect(),
            ZOOMS.iter().map(|z| words(z.1, BUTTON_MORE)).collect(),
            vec![words("This computer", CHOICE_MORE + TICK_ROOM), words("Diary", BUTTON_MORE), words("Save as CSV", BUTTON_MORE)],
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

    /// With the archive's drive away, the window does not say that there is no log, or that the first
    /// readings are on their way.
    #[test]
    fn an_archive_that_is_away_is_not_an_empty_log() {
        let shelf = |known, days: &[i64], away| crate::shelf::Shelf { known, days: days.to_vec(), away, ..Default::default() };
        for logging in [true, false] {
            assert_eq!(message(&shelf(true, &[], true), logging, 1), Some(tr(crate::report::LEFT_OUT)));
            assert_ne!(message(&shelf(true, &[], false), logging, 1), Some(tr(crate::report::LEFT_OUT)));
            // With days at hand there are graphs, and a line above them says it (chart.rs).
            assert_eq!(message(&shelf(true, &[5], true), logging, 1), None);
        }
        assert_eq!(message(&shelf(false, &[], true), true, 1), Some(tr("Reading the log.")));
    }

    /// The power graph is there for a person who chose their graphs before there was one, and goes away when asked to.
    #[test]
    fn the_power_graph_is_shown_until_it_is_turned_off() {
        assert_eq!((shown_from(None), shown_from(Some(0b00011))), (0b111111, 0b100011));
        for shown in 0..64u8 {
            assert_eq!(shown_from(Some(shown_kept(shown))), shown);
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
    fn every_language_fits_the_log_window_when_scaled() {
        for dpi in [144u32, 192] {
            let s = dpi as f32 / 96.0;
            for language in Lang::ALL {
                let look = Look::new_in(dpi, language);
                let words = |text: &'static str, more: i32| unsafe { look.measure(false, language.tr(text), None).0 + look.px(more) };
                let groups = vec![
                    METERS.iter().map(|m| words(m, BUTTON_MORE)).collect::<Vec<_>>(),
                    RANGES.iter().map(|r| words(r.0, BUTTON_MORE)).collect(),
                    ZOOMS.iter().map(|z| words(z.1, BUTTON_MORE)).collect(),
                    vec![words("This computer", CHOICE_MORE + TICK_ROOM), words("Diary", BUTTON_MORE), words("Save as CSV", BUTTON_MORE)],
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
