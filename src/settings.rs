//! The settings window. It runs on its own, apart from the meters, and tells them when something was saved.

use crate::choices::{daily_data, in_hours, in_minutes, Choices, Term, MOST};
use crate::lang::{self, fill, tr};
use crate::log;
use crate::look::{bring_forward, control, gdi, register, Look};
use std::cell::RefCell;
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::SystemServices::{SS_LEFT, SS_NOPREFIX};
use windows::Win32::UI::Controls::*;
use windows::Win32::UI::HiDpi::{AdjustWindowRectExForDpi, GetDpiForSystem, GetDpiForWindow};
use windows::Win32::UI::Input::KeyboardAndMouse::SetFocus;
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::*;

pub const ASK: &str = "--settings";
pub const CLASS: PCWSTR = w!("TaskbarSystemHudSettings");
const TITLE: &str = "Taskbar System HUD settings";
/// The window's size at 100%. A translated window is taller by one line, which says that a machine translated it.
fn size() -> (i32, i32) {
    (470, if lang::current() == lang::Lang::En { 512 } else { 540 })
}
/// The GeodeForge band above everything else.
const BAND: i32 = crate::band::HEIGHT;
/// The band's height as shown: none on a screen too short for the window with it, so Save and Cancel stay in view.
static BAND_SHOWN: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(BAND);

fn band() -> i32 {
    BAND_SHOWN.load(std::sync::atomic::Ordering::Relaxed)
}
const STYLE: WINDOW_STYLE = WINDOW_STYLE(WS_CAPTION.0 | WS_SYSMENU.0 | WS_MINIMIZEBOX.0 | WS_CLIPCHILDREN.0);

/// A little more than the 40 KB that a full day of real readings comes to.
const DAY_KB: f64 = 45.0;

const SAVE: usize = IDOK.0 as usize;
const CANCEL: usize = IDCANCEL.0 as usize;
const FOLDER: usize = 10;
const TOP: usize = 20;
const EVERY: usize = 21;
const HOURS: usize = 22;
const MINUTES: usize = 23;
const DATA: usize = 24;
const LOG: usize = 30;
const KEEP: usize = 31;
const TERM: usize = 32;
const DELETE: usize = 35;
const ARCHIVE: usize = 36;
const NAMES: usize = 37;
const ROOM: usize = 38;
const REMOTE: usize = 40;
const REMOTE_NOTE: usize = 41;
const MACHINE: usize = 42;
const HEADING: usize = 50;

#[derive(Clone, Copy)]
enum Kind {
    Heading,
    Words,
    Note,
    Tick,
    /// The first of a group of round choices, and the others in it.
    First,
    Other,
    Number,
    /// A box for an address.
    Text,
    Button,
    Main,
}

type Item = (usize, Kind, &'static str, (i32, i32, i32, i32));

/// Each part, its English words, and its place and size at 100%. The words are translated when the part is made.
const ITEMS: [Item; 27] = [
    (HEADING, Kind::Heading, texts!("Top speed"), (20, 16, 400, 22)),
    (TOP, Kind::Tick, texts!("&Show the top speed on Net"), (20, 44, 400, 24)),
    (HEADING + 1, Kind::Words, texts!("&Check it every"), (20, 77, 120, 20)),
    (EVERY, Kind::Number, "", (146, 77, 44, 20)),
    (HOURS, Kind::First, texts!("&hours"), (208, 74, 76, 24)),
    (MINUTES, Kind::Other, texts!("&minutes"), (288, 74, 90, 24)),
    (DATA, Kind::Note, "", (20, 106, 430, 20)),
    (HEADING + 2, Kind::Heading, texts!("Logs"), (20, 146, 400, 22)),
    (LOG, Kind::Tick, texts!("&Keep a log of the readings"), (20, 174, 400, 24)),
    (HEADING + 3, Kind::Words, texts!("K&eep each day for"), (20, 207, 120, 20)),
    (KEEP, Kind::Number, "", (146, 207, 44, 20)),
    (TERM, Kind::First, texts!("&days"), (208, 204, 70, 24)),
    (TERM + 1, Kind::Other, texts!("m&onths"), (282, 204, 80, 24)),
    (TERM + 2, Kind::Other, texts!("&years"), (370, 204, 70, 24)),
    (HEADING + 4, Kind::Words, texts!("After that"), (20, 237, 120, 20)),
    (DELETE, Kind::First, texts!("de&lete it"), (146, 234, 90, 24)),
    (ARCHIVE, Kind::Other, texts!("move it to the &archive"), (240, 234, 200, 24)),
    (NAMES, Kind::Tick, texts!("&Record the name of the network, such as your Wi-Fi"), (20, 264, 420, 24)),
    (ROOM, Kind::Note, "", (20, 296, 430, 38)),
    (HEADING + 5, Kind::Heading, texts!("Another computer"), (20, 356, 400, 22)),
    (HEADING + 6, Kind::Words, texts!("Sho&w the meters of"), (20, 389, 126, 20)),
    (REMOTE, Kind::Text, "", (156, 389, 210, 20)),
    (REMOTE_NOTE, Kind::Note, texts!("The address of its web page from Taskbar System HUD for Linux, such as 100.64.0.5:8770 or its name and :8770. Leave it empty for none."), (20, 416, 430, 39)),
    (FOLDER, Kind::Button, texts!("Open the log &folder"), (20, 470, 150, 30)),
    (SAVE, Kind::Main, texts!("Save"), (264, 470, 88, 30)),
    (CANCEL, Kind::Button, texts!("Cancel"), (362, 470, 88, 30)),
    (MACHINE, Kind::Note, "", (20, 512, 430, 20)),
];

struct State {
    look: RefCell<Look>,
    before: Choices,
    used: u64,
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
        let _ = ShowWindow(window, SW_SHOW);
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

unsafe fn number(window: HWND, id: usize) -> Option<u32> {
    let mut text = [0u16; 8];
    let length = GetWindowTextW(item(window, id), &mut text) as usize;
    String::from_utf16_lossy(&text[..length]).trim().parse().ok().filter(|n| (1..=MOST).contains(n))
}

/// What the window says now, or the box that holds no usable number.
unsafe fn read(window: HWND) -> Result<Choices, usize> {
    Ok(Choices {
        top_speed: ticked(window, TOP),
        every: in_minutes(number(window, EVERY).ok_or(EVERY)?, ticked(window, HOURS)),
        log: ticked(window, LOG),
        keep: number(window, KEEP).ok_or(KEEP)?,
        term: Term::ALL.into_iter().find(|t| ticked(window, TERM + *t as usize)).unwrap_or(Term::Months),
        archive: ticked(window, ARCHIVE),
        names: ticked(window, NAMES),
        decided: true,
    })
}

unsafe fn create(window: HWND) -> Option<()> {
    let look = Look::new(GetDpiForWindow(window));
    for (id, kind, text, _) in ITEMS {
        let group = WS_GROUP.0 as i32;
        let stop = WS_TABSTOP.0 as i32;
        let words = (SS_LEFT.0) as i32;
        let (class, style) = match kind {
            Kind::Heading | Kind::Words => (w!("STATIC"), words | group),
            Kind::Note => (w!("STATIC"), words | group | SS_NOPREFIX.0 as i32),
            Kind::Tick => (w!("BUTTON"), BS_AUTOCHECKBOX | stop | group),
            Kind::First => (w!("BUTTON"), BS_AUTORADIOBUTTON | stop | group),
            Kind::Other => (w!("BUTTON"), BS_AUTORADIOBUTTON),
            Kind::Number => (w!("EDIT"), ES_NUMBER | ES_CENTER | stop | group),
            Kind::Text => (w!("EDIT"), ES_AUTOHSCROLL | stop | group),
            Kind::Button => (w!("BUTTON"), BS_PUSHBUTTON | stop | group),
            Kind::Main => (w!("BUTTON"), BS_DEFPUSHBUTTON | stop | group),
        };
        let made = control(window, class, tr(text), style, id, &look).ok()?;
        if matches!(kind, Kind::Number) {
            SendMessageW(made, EM_LIMITTEXT, Some(WPARAM(3)), None);
        }
        if matches!(kind, Kind::Text) {
            SendMessageW(made, EM_LIMITTEXT, Some(WPARAM(100)), None);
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
    tick(window, if before.archive { ARCHIVE } else { DELETE }, true);
    tick(window, NAMES, before.names);
    say(window, REMOTE, &crate::remote::saved());
    say(window, MACHINE, lang::current().machine_note());
    look.title_bar(window);
    let state = State { look: RefCell::new(look), before, used: log::size() };
    SetWindowLongPtrW(window, GWLP_USERDATA, Box::into_raw(Box::new(state)) as isize);
    place(window);
    arrange(window);
    explain(window);
    let _ = SetFocus(Some(item(window, TOP)));
    Some(())
}

unsafe fn state<'a>(window: HWND) -> Option<&'a State> {
    (GetWindowLongPtrW(window, GWLP_USERDATA) as *const State).as_ref()
}

/// Gives every part its place and its font at the window's scale.
unsafe fn arrange(window: HWND) {
    let Some(state) = state(window) else { return };
    let look = state.look.borrow();
    let mut moves = Vec::new();
    for (id, kind, _, (x, y, w, h)) in ITEMS {
        let font = if matches!(kind, Kind::Heading) { look.bold } else { look.text };
        moves.push((item(window, id), font, (look.px(x), look.px(y + band()), look.px(w), look.px(h))));
    }
    drop(look);
    for (part, font, (x, y, w, h)) in moves.into_iter().filter(|m| !m.0.is_invalid()) {
        SendMessageW(part, WM_SETFONT, Some(WPARAM(font.0 as usize)), Some(LPARAM(1)));
        let _ = SetWindowPos(part, None, x, y, w, h, SWP_NOZORDER | SWP_NOACTIVATE);
    }
}

/// In the middle of the screen it opened on, as large as its content.
unsafe fn place(window: HWND) {
    let dpi = GetDpiForWindow(window).max(GetDpiForSystem().min(96));
    let part = |v: i32| v * dpi as i32 / 96;
    let mut screen = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    let _ = GetMonitorInfoW(MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST), &mut screen);
    let room = screen.rcWork;
    let outer = |band: i32| {
        let mut r = RECT { left: 0, top: 0, right: part(size().0), bottom: part(size().1 + band) };
        let _ = AdjustWindowRectExForDpi(&mut r, STYLE, false, WS_EX_DLGMODALFRAME, dpi);
        (r.right - r.left, r.bottom - r.top)
    };
    let fits = outer(BAND).1 <= room.bottom - room.top;
    BAND_SHOWN.store(if fits { BAND } else { 0 }, std::sync::atomic::Ordering::Relaxed);
    let (w, h) = outer(band());
    let x = room.left + (room.right - room.left - w) / 2;
    let y = (room.top + (room.bottom - room.top - h) / 2).max(room.top);
    let _ = SetWindowPos(window, None, x, y, w, h, SWP_NOZORDER | SWP_NOACTIVATE);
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
                &room_text(kept_days(n, term) * DAY_KB * 1000.0),
                &if state.used == 0 { tr("nothing").into() } else { room_text(state.used as f64) },
            ],
        ),
        None => fill("Type a number from 1 to {0}.", &[&MOST]),
    };
    say(window, DATA, &data);
    say(window, ROOM, &room);
}

unsafe fn ask(window: HWND, text: &str, kind: MESSAGEBOX_STYLE) -> MESSAGEBOX_RESULT {
    MessageBoxW(Some(window), &HSTRING::from(text), w!("Taskbar System HUD"), kind)
}

unsafe fn save(window: HWND) {
    let choices = match read(window) {
        // The menu may have changed this one since the window opened.
        Ok(choices) if state(window).is_some_and(|s| s.before.top_speed == choices.top_speed) => {
            Choices { top_speed: Choices::read().top_speed, ..choices }
        }
        Ok(choices) => choices,
        Err(id) => {
            ask(window, &fill("Please type a number from 1 to {0}.", &[&MOST]), MB_ICONINFORMATION);
            let _ = SetFocus(Some(item(window, id)));
            return;
        }
    };
    let mut address = [0u16; 128];
    let length = GetWindowTextW(item(window, REMOTE), &mut address) as usize;
    let address = String::from_utf16_lossy(&address[..length]).trim().to_string();
    if !address.is_empty() && crate::remote::parse(&address).is_none() {
        ask(window, tr("Please type the address of the other computer's page, such as 100.64.0.5:8770, or leave it empty."), MB_ICONINFORMATION);
        let _ = SetFocus(Some(item(window, REMOTE)));
        return;
    }
    let doomed = log::would_delete(&choices);
    let ending = |c: &Choices| (c.decided, c.keep, c.term, c.archive);
    if doomed > 0 && state(window).is_some_and(|s| ending(&s.before) != ending(&choices)) {
        let question = if doomed == 1 {
            tr("1 day of logs is older than the time you chose and will be deleted, at the latest the next day that the meters run. To keep them, choose \"move it to the archive\" instead.\n\nDo you want to save and delete them?").to_string()
        } else {
            fill("{0} days of logs are older than the time you chose and will be deleted, at the latest the next day that the meters run. To keep them, choose \"move it to the archive\" instead.\n\nDo you want to save and delete them?", &[&doomed])
        };
        if ask(window, &question, MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2) != IDYES {
            return;
        }
    }
    if !choices.save() || !crate::remote::save(&address) {
        // Some of them may have been saved, so the meters are told either way.
        ask(window, tr("Windows did not save every setting. Please try again."), MB_ICONWARNING);
        crate::tell_meters();
        return;
    }
    crate::tell_meters();
    let _ = DestroyWindow(window);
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

extern "system" fn on_message(window: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_CREATE => return LRESULT(if create(window).is_some() { 0 } else { -1 }),
            WM_COMMAND => {
                let (id, what) = (wp.0 & 0xffff, (wp.0 >> 16) as u32);
                match (id, what) {
                    (SAVE, BN_CLICKED) => save(window),
                    (CANCEL, BN_CLICKED) => {
                        let _ = DestroyWindow(window);
                    }
                    (FOLDER, BN_CLICKED) => open_folder(window),
                    (EVERY | KEEP, EN_CHANGE) | (HOURS..=MINUTES | TERM..=ARCHIVE, BN_CLICKED) => explain(window),
                    _ => {}
                }
                return LRESULT(0);
            }
            DM_GETDEFID => return LRESULT((DC_HASDEFID << 16) as isize | SAVE as isize),
            WM_NOTIFY => {
                let header = &*(lp.0 as *const NMHDR);
                if let (NM_CUSTOMDRAW, Some(state)) = (header.code, state(window)) {
                    return state.look.borrow().draw_button(&*(lp.0 as *const NMCUSTOMDRAW));
                }
            }
            WM_CTLCOLORSTATIC | WM_CTLCOLOREDIT => {
                if let Some(state) = state(window) {
                    let id = GetDlgCtrlID(HWND(lp.0 as *mut _)) as usize;
                    let dc = HDC(wp.0 as *mut _);
                    return state.look.borrow().color_of(dc, matches!(id, DATA | ROOM | REMOTE_NOTE | MACHINE), msg == WM_CTLCOLOREDIT);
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
                    // The new screen may be too short for the band, or have room for it again.
                    place(window);
                    arrange(window);
                    drop(old);
                    let _ = InvalidateRect(Some(window), None, true);
                }
                return LRESULT(0);
            }
            WM_SETTINGCHANGE | WM_SYSCOLORCHANGE | WM_THEMECHANGED => {
                if let Some(state) = state(window) {
                    if state.look.borrow().palette != crate::look::Palette::now() {
                        let old = state.look.replace(Look::new(GetDpiForWindow(window)));
                        state.look.borrow().title_bar(window);
                        arrange(window);
                        drop(old);
                        let _ = RedrawWindow(Some(window), None, None, RDW_INVALIDATE | RDW_ERASE | RDW_ALLCHILDREN);
                    }
                }
            }
            WM_DESTROY => {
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

/// The page, the frames of the number boxes and the line between the two parts.
unsafe fn paint_back(window: HWND, dc: HDC, look: &Look) {
    let mut all = RECT::default();
    let _ = GetClientRect(window, &mut all);
    FillRect(dc, &all, look.page);
    if band() > 0 {
        crate::band::paint(dc, &all, look);
    }
    let pen = CreatePen(PS_SOLID, 1, gdi(look.palette.edge));
    let (old_pen, old_brush) = (SelectObject(dc, pen.into()), SelectObject(dc, look.field.into()));
    for (_, kind, _, (x, y, w, h)) in ITEMS {
        if matches!(kind, Kind::Number | Kind::Text) {
            let corner = look.px(6);
            let (left, top) = (look.px(x - 4), look.px(y + band() - 5));
            let _ = RoundRect(dc, left, top, look.px(x + w + 4), look.px(y + band() + h + 4), corner, corner);
        }
    }
    SelectObject(dc, old_pen);
    SelectObject(dc, old_brush);
    let _ = DeleteObject(pen.into());
    let line = CreateSolidBrush(gdi(look.palette.grid));
    for y in [137, 343, 456] {
        let r = RECT { left: look.px(20), top: look.px(y + band()), right: all.right - look.px(20), bottom: look.px(y + band()) + 1 };
        FillRect(dc, &r, line);
    }
    let _ = DeleteObject(line.into());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_room_a_log_needs_is_said_in_plain_figures() {
        assert_eq!(room_text(40_000.0), tr("less than 0.1 MB"));
        assert_eq!(room_text(2_700_000.0), "2.7 MB");
        assert_eq!(room_text(25e6), "25 MB");
        assert_eq!(room_text(1.2e9), "1.2 GB");
        assert_eq!(kept_days(2, Term::Years), 730.5);
    }

    /// Every part's words fit its fixed box in every language, at 100% with the font that language uses. The two
    /// notes whose figures change are measured with the longest figures they can show.
    #[test]
    fn every_language_fits_the_window() {
        use crate::lang::Lang;
        let mut wrong = Vec::new();
        for language in Lang::ALL {
            let look = Look::new_in(96, language);
            let longest = [
                (DATA, language.fill("Each check downloads up to 50 MB: about {0} in a full day.", &[&"72 GB"])),
                (ROOM, language.fill(
                    "The log stays on this computer. Expect up to about {0} for that time. In use now: {1}.",
                    &[&"16020.4 GB", &"999.9 MB"],
                )),
                (MACHINE, language.machine_note().to_string()),
            ];
            for (id, kind, text, (_, _, w, h)) in ITEMS {
                let text = longest.iter().find(|l| l.0 == id).map_or(language.tr(text).to_string(), |l| l.1.clone());
                let (room, wrap) = match kind {
                    Kind::Tick | Kind::First | Kind::Other => (w - 26, false),
                    Kind::Button | Kind::Main => (w - 16, false),
                    Kind::Note => (w, true),
                    _ => (w, false),
                };
                let (wide, tall) = unsafe { look.measure(matches!(kind, Kind::Heading), &text, wrap.then_some(w)) };
                if wide > room || tall > h {
                    wrong.push(format!("{language:?} {text:?}: {wide}x{tall} in {room}x{h}"));
                }
            }
        }
        assert!(wrong.is_empty(), "{wrong:#?}");
    }

    /// The same measure as every_language_fits_the_window, at 125, 150, 175 and 200 percent, with
    /// the boxes grown by the same share. Fonts do not grow exactly in step with the scale.
    #[test]
    fn r12_every_language_fits_the_window_when_scaled() {
        use crate::lang::Lang;
        let mut wrong = Vec::new();
        for dpi in [120u32, 144, 168, 192] {
            let grow = |v: i32| (v as f32 * dpi as f32 / 96.0).round() as i32;
            for language in Lang::ALL {
                let look = Look::new_in(dpi, language);
                let longest = [
                    (DATA, language.fill("Each check downloads up to 50 MB: about {0} in a full day.", &[&"72 GB"])),
                    (ROOM, language.fill(
                        "The log stays on this computer. Expect up to about {0} for that time. In use now: {1}.",
                        &[&"16020.4 GB", &"999.9 MB"],
                    )),
                    (MACHINE, language.machine_note().to_string()),
                ];
                for (id, kind, text, (_, _, w, h)) in ITEMS {
                    let text = longest.iter().find(|l| l.0 == id).map_or(language.tr(text).to_string(), |l| l.1.clone());
                    let (w, h) = (grow(w), grow(h));
                    let (room, wrap) = match kind {
                        Kind::Tick | Kind::First | Kind::Other => (w - grow(26), false),
                        Kind::Button | Kind::Main => (w - grow(16), false),
                        Kind::Note => (w, true),
                        _ => (w, false),
                    };
                    let (wide, tall) = unsafe { look.measure(matches!(kind, Kind::Heading), &text, wrap.then_some(w)) };
                    if wide > room || tall > h {
                        wrong.push(format!("{dpi} dpi {language:?} {text:?}: {wide}x{tall} in {room}x{h}"));
                    }
                }
            }
        }
        assert!(wrong.is_empty(), "{wrong:#?}");
    }

    /// Alt and a letter reaches one part only, in every language.
    #[test]
    fn each_key_mark_is_used_once() {
        for language in crate::lang::Lang::ALL {
            let mut keys = std::collections::HashMap::new();
            for (_, _, text, _) in ITEMS {
                let text = language.tr(text);
                if let Some(i) = text.find('&') {
                    let key = text[i + 1..].chars().next().unwrap().to_lowercase().to_string();
                    if let Some(other) = keys.insert(key.clone(), text) {
                        panic!("{language:?}: {key} in {other} and {text}");
                    }
                }
            }
        }
    }
}
