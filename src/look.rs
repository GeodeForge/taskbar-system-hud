//! What the settings and the log window have in common: colours that follow Windows, fonts, and buttons drawn in them.

use crate::smooth::rounded;
use crate::read_number;
use std::cell::RefCell;
use windows::core::{w, BOOL, HSTRING, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_USE_IMMERSIVE_DARK_MODE};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW};
use windows::Win32::UI::Controls::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const DWM_KEY: PCWSTR = w!("Software\\Microsoft\\Windows\\DWM");
const BOX_EMPTY: &str = "\u{e739}";
const BOX_FULL: &str = "\u{e73b}";
const TICK: &str = "\u{e73e}";
const RING: &str = "\u{ecca}";
const RING_FULL: &str = "\u{eccb}";
/// How long a switch takes to slide from one end to the other, and how often it is drawn meanwhile.
const GLIDE_MS: f64 = 160.0;
const GLIDE_TICK: u32 = 15;
/// The slide's timer, apart from any the button's own drawing may use.
const GLIDE_TIMER: usize = 0x4855;

/// Each switch, by its window: its state as last drawn, when that last changed, and how much of the way the knob had
/// already gone toward that state then (more than none when it turned back in the middle of a slide).
struct Switch {
    key: isize,
    on: bool,
    since: Option<std::time::Instant>,
    from: f64,
}

static SWITCHES: std::sync::Mutex<Vec<Switch>> = std::sync::Mutex::new(Vec::new());

/// How far a switch's knob is from its off end, 0 to 1. A switch whose state changed since it was last drawn slides,
/// easing in and out, from wherever its knob is, and asks to be drawn again until it is there. Where Windows lets
/// nothing move, it is at its end place at once.
unsafe fn knob_at(button: HWND, on: bool, moving: bool) -> f64 {
    let mut switches = SWITCHES.lock().unwrap();
    switches.retain(|s| IsWindow(Some(HWND(s.key as *mut _))).as_bool());
    let key = button.0 as isize;
    if !moving {
        switches.retain(|s| s.key != key);
    }
    let ms = |since: Option<std::time::Instant>| since.map(|t| t.elapsed().as_secs_f64() * 1000.0);
    let part = match switches.iter_mut().find(|s| s.key == key) {
        Some(s) if s.on != on => {
            // Turned back: the new slide starts where the knob is, not at the far end.
            let gone = travelled(s.from, ms(s.since));
            *s = Switch { key, on, since: Some(std::time::Instant::now()), from: 1.0 - gone };
            s.from
        }
        Some(s) => travelled(s.from, ms(s.since)),
        None => {
            switches.push(Switch { key, on, since: None, from: 1.0 });
            1.0
        }
    };
    if part < 1.0 {
        SetTimer(Some(button), GLIDE_TIMER, GLIDE_TICK, Some(glide_tick));
    }
    if on { part } else { 1.0 - part }
}

/// How much of the way toward its state a knob has gone, having started `from` of the way, after so many ms.
fn travelled(from: f64, ms: Option<f64>) -> f64 {
    from + (1.0 - from) * glide(ms)
}

/// The share of the way a slide has gone after so many milliseconds, eased; none started is all the way.
fn glide(ms: Option<f64>) -> f64 {
    let t = ms.map_or(1.0, |ms| (ms / GLIDE_MS).clamp(0.0, 1.0));
    t * t * (3.0 - 2.0 * t)
}

unsafe extern "system" fn glide_tick(button: HWND, _: u32, id: usize, _: u32) {
    let _ = KillTimer(Some(button), id);
    let _ = InvalidateRect(Some(button), None, false);
}

thread_local! {
    /// The windows whose handlers are at work on this thread, one entry for each handler.
    static AT_WORK: RefCell<Vec<isize>> = const { RefCell::new(Vec::new()) };
    /// What belonged to a window that ended meanwhile.
    static LEFT: RefCell<Vec<(isize, Box<dyn std::any::Any>)>> = const { RefCell::new(Vec::new()) };
}

/// Held while a window's message is handled. A handler may ask something or wait for a drive, and Windows can end the
/// window meanwhile, as at sign-out. What belongs to the window is then kept until the handler is done with it.
pub struct AtWork(isize);

impl AtWork {
    pub fn on(window: HWND) -> AtWork {
        AT_WORK.with_borrow_mut(|a| a.push(window.0 as isize));
        AtWork(window.0 as isize)
    }
}

impl Drop for AtWork {
    fn drop(&mut self) {
        let more = AT_WORK.with_borrow_mut(|a| {
            a.pop();
            a.contains(&self.0)
        });
        if !more {
            let done: Vec<_> = LEFT.with_borrow_mut(|l| l.extract_if(.., |l| l.0 == self.0).collect());
            drop(done);
        }
    }
}

/// Frees what belongs to a window as it ends, once no handler of the window uses it any more.
pub fn let_go<T: 'static>(window: HWND, belongings: Box<T>) {
    let key = window.0 as isize;
    if AT_WORK.with_borrow(|a| a.contains(&key)) {
        LEFT.with_borrow_mut(|l| l.push((key, belongings)));
    }
}

/// Says or asks something over a window.
pub unsafe fn ask(window: HWND, text: &str, kind: MESSAGEBOX_STYLE) -> MESSAGEBOX_RESULT {
    #[cfg(test)]
    if let Some(answer) = crate::trial::answer(text) {
        return answer;
    }
    MessageBoxW(Some(window), &HSTRING::from(text), w!("Taskbar System HUD"), kind)
}

/// A switch or a choice is saved as soon as it changes. One that Windows refused has gone back to what it was.
pub unsafe fn not_saved(window: HWND) {
    ask(window, crate::lang::tr("Windows did not save that setting, so nothing was changed. Please try again."), MB_ICONWARNING);
}

/// The words of the button beside Save: Cancel while something typed is not saved, else Close, since nothing is lost.
pub unsafe fn name_close(button: HWND, unsaved: bool) {
    let words = crate::lang::tr(if unsaved { "Cancel" } else { "Close" });
    let mut shown = [0u16; 64];
    let length = GetWindowTextW(button, &mut shown) as usize;
    if String::from_utf16_lossy(&shown[..length]) != words {
        let _ = SetWindowTextW(button, &HSTRING::from(words));
    }
}

/// Whether a window may close now: what is typed and not saved is not lost without a word. `save` says whether it did.
pub unsafe fn may_close(window: HWND, typed: bool, save: impl FnOnce() -> bool) -> bool {
    if !typed {
        return true;
    }
    match ask(window, crate::lang::tr("What you typed is not saved yet. Do you want to save it?"), MB_YESNOCANCEL | MB_ICONQUESTION) {
        IDYES => save(),
        IDNO => true,
        _ => false,
    }
}

pub type Rgb = (u8, u8, u8);

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Palette {
    pub dark: bool,
    pub page: Rgb,
    pub paper: Rgb,
    pub ink: Rgb,
    pub soft: Rgb,
    pub grid: Rgb,
    pub edge: Rgb,
    pub accent: Rgb,
    pub on_accent: Rgb,
    pub series: [Rgb; 3],
}

impl Palette {
    const LIGHT: Palette = Palette {
        dark: false,
        page: (0xf9, 0xf9, 0xf9),
        paper: (0xff, 0xff, 0xff),
        ink: (0x19, 0x19, 0x19),
        soft: (0x66, 0x66, 0x66),
        grid: (0xe7, 0xe7, 0xe7),
        edge: (0xc2, 0xc2, 0xc2),
        accent: (0x23, 0x70, 0xcd),
        on_accent: (0xff, 0xff, 0xff),
        series: [(0x25, 0x7d, 0xe0), (0xf4, 0x72, 0x30), (0x00, 0xb8, 0x94)],
    };
    const DARK: Palette = Palette {
        dark: true,
        page: (0x0b, 0x0b, 0x0b),
        paper: (0x19, 0x19, 0x19),
        ink: (0xef, 0xef, 0xef),
        soft: (0x9c, 0x9c, 0x9c),
        grid: (0x30, 0x30, 0x30),
        edge: (0x47, 0x47, 0x47),
        accent: (0x33, 0x8c, 0xed),
        on_accent: (0x0b, 0x0b, 0x0b),
        series: [(0x33, 0x8c, 0xed), (0xe7, 0x66, 0x24), (0x00, 0xa8, 0x88)],
    };

    pub fn plain(dark: bool) -> Palette {
        if dark {
            Palette::DARK
        } else {
            Palette::LIGHT
        }
    }

    /// The colours Windows is set to now: light or dark for apps, the accent, or a contrast theme.
    pub fn now() -> Palette {
        // The pictures that the tests write can ask for light or dark, whatever Windows is set to.
        #[cfg(test)]
        if let Ok(dark) = std::env::var("HUD_PICTURE_DARK") {
            // A contrast theme's four colours, such as Windows' own "Night sky" has: black, white, blue and black on that.
            if dark == "contrast" {
                return Palette::contrast_of((0, 0, 0), (0xff, 0xff, 0xff), (0x8e, 0xe3, 0xf0), (0x26, 0x3b, 0x50));
            }
            return Palette::plain(dark == "1");
        }
        if high_contrast() {
            return Palette::contrast();
        }
        let light = read_number(crate::THEME_KEY, w!("AppsUseLightTheme")) != Some(0);
        let mut p = Palette::plain(!light);
        if let Some(saved) = read_number(DWM_KEY, w!("AccentColor")) {
            let accent = (saved as u8, (saved >> 8) as u8, (saved >> 16) as u8);
            // An accent that would vanish against the window is left out.
            if contrast(accent, p.page) >= 2.5 {
                p.accent = accent;
                p.on_accent = readable_on(accent);
            }
        }
        p
    }

    fn contrast() -> Palette {
        let system = |i| {
            let c = unsafe { GetSysColor(i) };
            (c as u8, (c >> 8) as u8, (c >> 16) as u8)
        };
        Palette::contrast_of(system(COLOR_WINDOW), system(COLOR_WINDOWTEXT), system(COLOR_HIGHLIGHT), system(COLOR_HIGHLIGHTTEXT))
    }

    fn contrast_of(paper: Rgb, ink: Rgb, mark: Rgb, on_mark: Rgb) -> Palette {
        let dark = contrast(paper, (0, 0, 0)) < contrast(paper, (255, 255, 255));
        let base = Palette::plain(dark);
        Palette {
            page: paper,
            paper,
            ink,
            soft: ink,
            edge: ink,
            accent: mark,
            on_accent: on_mark,
            ..base
        }
    }
}

/// The scale that a window is drawn at, in dots per inch: its screen's.
pub fn dpi_of(window: HWND) -> u32 {
    // The pictures that the tests write can ask for a scale, whatever the screen has.
    #[cfg(test)]
    if let Some(dpi) = std::env::var("HUD_PICTURE_DPI").ok().and_then(|d| d.parse().ok()) {
        return dpi;
    }
    unsafe { windows::Win32::UI::HiDpi::GetDpiForWindow(window) }.max(96)
}

fn high_contrast() -> bool {
    let size = size_of::<HIGHCONTRASTW>() as u32;
    let mut state = HIGHCONTRASTW { cbSize: size, ..Default::default() };
    let into = &mut state as *mut HIGHCONTRASTW as *mut _;
    let asked = unsafe { SystemParametersInfoW(SPI_GETHIGHCONTRAST, size, Some(into), Default::default()) };
    asked.is_ok() && state.dwFlags.contains(HCF_HIGHCONTRASTON)
}

pub fn contrast(a: Rgb, b: Rgb) -> f64 {
    let part = |v: u8| {
        let v = v as f64 / 255.0;
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    let bright = |c: Rgb| 0.2126 * part(c.0) + 0.7152 * part(c.1) + 0.0722 * part(c.2) + 0.05;
    (bright(a) / bright(b)).max(bright(b) / bright(a))
}

fn readable_on(c: Rgb) -> Rgb {
    let (white, black) = ((0xff, 0xff, 0xff), (0x0b, 0x0b, 0x0b));
    if contrast(c, white) >= contrast(c, black) {
        white
    } else {
        black
    }
}

pub fn mix(a: Rgb, b: Rgb, part: f64) -> Rgb {
    let one = |a: u8, b: u8| (a as f64 + (b as f64 - a as f64) * part).round() as u8;
    (one(a.0, b.0), one(a.1, b.1), one(a.2, b.2))
}

pub fn gdi(c: Rgb) -> COLORREF {
    COLORREF(c.0 as u32 | (c.1 as u32) << 8 | (c.2 as u32) << 16)
}

/// The brushes and fonts for one window at one scale and in one set of colours.
pub struct Look {
    pub palette: Palette,
    pub scale: f32,
    pub text: HFONT,
    pub bold: HFONT,
    /// For the English under a translation.
    pub small: HFONT,
    pub icons: HFONT,
    /// The same icons at a smaller size, for chevrons and marks beside words.
    pub small_icons: HFONT,
    pub page: HBRUSH,
    pub field: HBRUSH,
}

impl Look {
    pub fn new(dpi: u32) -> Look {
        Look::new_in(dpi, crate::lang::current())
    }

    /// The look with the font that suits a language; the tests measure every language this way.
    pub fn new_in(dpi: u32, language: crate::lang::Lang) -> Look {
        let palette = Palette::now();
        let scale = dpi.max(96) as f32 / 96.0;
        let font = |size: f32, weight: i32, name: PCWSTR| unsafe {
            CreateFontW(
                -(size * scale).round() as i32,
                0,
                0,
                0,
                weight,
                0,
                0,
                0,
                DEFAULT_CHARSET,
                OUT_DEFAULT_PRECIS,
                CLIP_DEFAULT_PRECIS,
                CLEARTYPE_QUALITY,
                0,
                name,
            )
        };
        // Chinese and Japanese take the face that Windows uses for them; the others Segoe UI.
        let face = HSTRING::from(language.face());
        let face = PCWSTR(face.as_ptr());
        unsafe {
            Look {
                palette,
                scale,
                text: font(13.0, 400, face),
                bold: font(14.0, 600, face),
                small: font(11.0, 400, face),
                icons: font(17.0, 400, w!("Segoe Fluent Icons")),
                small_icons: font(11.0, 400, w!("Segoe Fluent Icons")),
                page: CreateSolidBrush(gdi(palette.page)),
                field: CreateSolidBrush(gdi(palette.paper)),
            }
        }
    }

    pub fn px(&self, v: i32) -> i32 {
        (v as f32 * self.scale).round() as i32
    }

    pub unsafe fn title_bar(&self, window: HWND) {
        let dark = BOOL::from(self.palette.dark);
        let _ = DwmSetWindowAttribute(
            window,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            &dark as *const BOOL as *const _,
            size_of::<BOOL>() as u32,
        );
    }

    /// The answer to WM_CTLCOLORSTATIC and WM_CTLCOLOREDIT.
    pub unsafe fn color_of(&self, dc: HDC, soft: bool, field: bool) -> LRESULT {
        let p = &self.palette;
        SetTextColor(dc, gdi(if soft { p.soft } else { p.ink }));
        SetBkColor(dc, gdi(if field { p.paper } else { p.page }));
        LRESULT(if field { self.field.0 } else { self.page.0 } as isize)
    }

    pub unsafe fn width(&self, window: HWND, text: &str) -> i32 {
        let dc = GetDC(Some(window));
        let old = SelectObject(dc, self.text.into());
        let mut size = SIZE::default();
        let _ = GetTextExtentPoint32W(dc, &text.encode_utf16().collect::<Vec<_>>(), &mut size);
        SelectObject(dc, old);
        ReleaseDC(Some(window), dc);
        size.cx
    }

    /// The width and height that the words take, as DrawText lays them out: on one line, or broken into lines no
    /// wider than `wrap`. An & is taken as a key mark, as the controls take it.
    pub unsafe fn measure(&self, bold: bool, text: &str, wrap: Option<i32>) -> (i32, i32) {
        if text.is_empty() {
            return (0, 0);
        }
        let dc = GetDC(None);
        let old = SelectObject(dc, if bold { self.bold } else { self.text }.into());
        let mut area = RECT { left: 0, top: 0, right: wrap.unwrap_or(10_000), bottom: 0 };
        let mut words: Vec<u16> = text.encode_utf16().collect();
        let flags = DT_CALCRECT | if wrap.is_some() { DT_WORDBREAK | DT_NOPREFIX } else { DT_SINGLELINE };
        DrawTextW(dc, &mut words, &mut area, flags);
        SelectObject(dc, old);
        ReleaseDC(None, dc);
        (area.right - area.left, area.bottom - area.top)
    }

    /// Words on one line in the middle of an area, in the colour the device has now. English that follows on a second line
    /// (lang::safe) stands under them, smaller and in the colour given, and both together in the middle.
    pub unsafe fn draw_words(&self, dc: HDC, font: HFONT, words: &mut [u16], area: RECT, flags: DRAW_TEXT_FORMAT, soft: Rgb) {
        let old = SelectObject(dc, font.into());
        SetBkMode(dc, TRANSPARENT);
        let mut area = area;
        let Some(cut) = words.iter().position(|c| *c == '\n' as u16) else {
            DrawTextW(dc, words, &mut area, DT_SINGLELINE | DT_VCENTER | flags);
            SelectObject(dc, old);
            return;
        };
        let (over, under) = words.split_at_mut(cut);
        let (first, second) = (line_of(dc, font), line_of(dc, self.small));
        area.top += (area.bottom - area.top - first - second) / 2;
        SelectObject(dc, font.into());
        DrawTextW(dc, over, &mut area, DT_SINGLELINE | DT_TOP | flags);
        area.top += first;
        SelectObject(dc, self.small.into());
        let color = SetTextColor(dc, gdi(soft));
        DrawTextW(dc, &mut under[1..], &mut area, DT_SINGLELINE | DT_TOP | DT_NOPREFIX | flags);
        SetTextColor(dc, color);
        SelectObject(dc, old);
    }

    /// The room that a text takes as `draw_words` draws it.
    #[cfg(test)]
    pub unsafe fn room_for(&self, font: HFONT, text: &str) -> (i32, i32) {
        let dc = GetDC(None);
        let (mut wide, mut high) = (0, 0);
        for (i, line) in text.split('\n').enumerate() {
            let font = if i == 0 { font } else { self.small };
            high += line_of(dc, font);
            let old = SelectObject(dc, font.into());
            let mut area = RECT { right: 10_000, ..Default::default() };
            let mut line: Vec<u16> = line.encode_utf16().collect();
            DrawTextW(dc, &mut line, &mut area, DT_CALCRECT | DT_SINGLELINE);
            SelectObject(dc, old);
            wide = wide.max(area.right);
        }
        ReleaseDC(None, dc);
        (wide, high)
    }

    /// Draws a button, a tick box or a round choice. They stay real Windows controls, so the keyboard and screen
    /// readers work with them as usual; only the paint is ours.
    pub unsafe fn draw_button(&self, draw: &NMCUSTOMDRAW) -> LRESULT {
        self.draw_button_as(draw, false, self.page)
    }

    /// As `draw_button`, on a ground of the given brush. With `switches`, a tick box is drawn as a switch, and round
    /// choices drawn as buttons join into one bar, rounded only at its ends.
    pub unsafe fn draw_button_as(&self, draw: &NMCUSTOMDRAW, switches: bool, ground: HBRUSH) -> LRESULT {
        if draw.dwDrawStage != CDDS_PREPAINT {
            return LRESULT(CDRF_DODEFAULT as isize);
        }
        let button = draw.hdr.hwndFrom;
        let style = GetWindowLongW(button, GWL_STYLE);
        let on = SendMessageW(button, BM_GETCHECK, None, None).0 == 1;
        let mut words = [0u16; 128];
        let length = GetWindowTextW(button, &mut words) as usize;
        let state = draw.uItemState;
        let (hot, down) = (state.contains(CDIS_HOT), state.contains(CDIS_SELECTED));
        let off = state.contains(CDIS_DISABLED);
        // The letters of the keyboard shortcuts are underlined only once Alt is pressed, as Windows draws its own.
        let cues = if state.contains(CDIS_SHOWKEYBOARDCUES) { DRAW_TEXT_FORMAT(0) } else { DT_HIDEPREFIX };
        let p = &self.palette;
        let (dc, mut area) = (draw.hdc, draw.rc);
        let old = SelectObject(dc, self.text.into());
        SetBkMode(dc, TRANSPARENT);
        let kind = style & BS_TYPEMASK;
        let round = kind == BS_AUTORADIOBUTTON;
        if switches && kind == BS_AUTOCHECKBOX && style & BS_PUSHLIKE == 0 {
            FillRect(dc, &area, ground);
            let (w, h) = (self.px(40), self.px(20));
            let top = (area.top + area.bottom - h) / 2;
            // The knob slides between its ends and the colours follow it.
            let at = knob_at(button, on, crate::paint::animations_on());
            let off_track = mix(p.paper, p.soft, if hot { 0.18 } else { 0.0 });
            let off_mark = if hot { p.ink } else { p.soft };
            let track = mix(off_track, p.accent, at);
            let edge = mix(off_mark, p.accent, at);
            rounded(dc, RECT { left: area.left, top, right: area.left + w, bottom: top + h }, track, Some((edge, 1)), h);
            let knob = mix(off_mark, p.on_accent, at);
            let size = self.px(12);
            let travel = w - self.px(8) - size;
            let x = area.left + self.px(4) + (travel as f64 * at).round() as i32;
            let y = top + (h - size) / 2;
            rounded(dc, RECT { left: x, top: y, right: x + size, bottom: y + size }, knob, None, size);
            SetTextColor(dc, gdi(if off { p.soft } else { p.ink }));
            area.left += w + self.px(12);
            self.draw_words(dc, self.text, &mut words[..length], area, DT_LEFT | DT_END_ELLIPSIS | cues, p.soft);
            area.left -= self.px(2);
        } else if switches && round && style & BS_PUSHLIKE != 0 {
            // One part of a bar of choices: rounded at the bar's ends only, with a line between parts.
            FillRect(dc, &area, ground);
            let first = style & WS_GROUP.0 as i32 != 0;
            let next = GetWindow(button, GW_HWNDNEXT).unwrap_or_default();
            let next_style = if next.is_invalid() { 0 } else { GetWindowLongW(next, GWL_STYLE) };
            let last = next_style & WS_GROUP.0 as i32 != 0 || next_style & BS_TYPEMASK != BS_AUTORADIOBUTTON || next_style & BS_PUSHLIKE == 0;
            let corner = self.px(8);
            let face = if on { p.accent } else { mix(p.paper, p.ink, if down { 0.12 } else if hot { 0.06 } else { 0.0 }) };
            let left = if first { area.left } else { area.left - corner };
            let right = if last { area.right } else { area.right + corner };
            let edge = if on { p.accent } else { p.edge };
            rounded(dc, RECT { left, right, ..area }, face, Some((edge, 1)), corner);
            if !first {
                let line = CreateSolidBrush(gdi(p.edge));
                FillRect(dc, &RECT { right: area.left + 1, ..area }, line);
                let _ = DeleteObject(line.into());
            }
            SelectObject(dc, self.text.into());
            SetTextColor(dc, gdi(if on { p.on_accent } else if off { p.soft } else { p.ink }));
            DrawTextW(dc, &mut words[..length], &mut area, DT_SINGLELINE | DT_VCENTER | DT_CENTER | cues);
            let _ = InflateRect(&mut area, -self.px(3), -self.px(3));
        } else if (round || kind == BS_AUTOCHECKBOX) && style & BS_PUSHLIKE == 0 {
            FillRect(dc, &area, ground);
            SelectObject(dc, self.icons.into());
            let mut place = RECT { right: area.left + self.px(20), ..area };
            let mut icon = |glyph: &str, color: Rgb| {
                SetTextColor(dc, gdi(color));
                let mut glyph: Vec<u16> = glyph.encode_utf16().collect();
                DrawTextW(dc, &mut glyph, &mut place, DT_SINGLELINE | DT_VCENTER | DT_LEFT | DT_NOPREFIX);
            };
            let empty = if hot { p.ink } else { p.soft };
            match (round, on) {
                (true, true) => icon(RING_FULL, p.accent),
                (true, false) => icon(RING, empty),
                (false, true) => {
                    icon(BOX_FULL, p.accent);
                    icon(TICK, p.on_accent);
                }
                (false, false) => icon(BOX_EMPTY, empty),
            }
            SelectObject(dc, self.text.into());
            SetTextColor(dc, gdi(if off { p.soft } else { p.ink }));
            area.left += self.px(26);
            DrawTextW(dc, &mut words[..length], &mut area, DT_SINGLELINE | DT_VCENTER | DT_LEFT | cues);
            area.left -= self.px(2);
        } else {
            // A greyed main button, such as Save with nothing changed, is drawn plain with faint words.
            let strong = (on || kind == BS_DEFPUSHBUTTON) && !off;
            let (face, ink) = if strong { (p.accent, p.on_accent) } else { (p.paper, if off { p.soft } else { p.ink }) };
            let face = mix(face, ink, if down { 0.18 } else if hot { 0.08 } else { 0.0 });
            FillRect(dc, &area, ground);
            rounded(dc, area, face, Some((if strong { face } else { p.edge }, 1)), self.px(6));
            SetTextColor(dc, gdi(ink));
            DrawTextW(dc, &mut words[..length], &mut area, DT_SINGLELINE | DT_VCENTER | DT_CENTER | cues);
            let _ = InflateRect(&mut area, -self.px(3), -self.px(3));
        }
        if state.contains(CDIS_FOCUS) && state.contains(CDIS_SHOWKEYBOARDCUES) {
            SetTextColor(dc, gdi(p.ink));
            SetBkColor(dc, gdi(p.page));
            let _ = DrawFocusRect(dc, &area);
        }
        SelectObject(dc, old);
        LRESULT(CDRF_SKIPDEFAULT as isize)
    }
}

impl Drop for Look {
    fn drop(&mut self) {
        unsafe {
            for font in [self.text, self.bold, self.small, self.icons, self.small_icons] {
                let _ = DeleteObject(font.into());
            }
            for brush in [self.page, self.field] {
                let _ = DeleteObject(brush.into());
            }
        }
    }
}

/// How high a line in a font is.
unsafe fn line_of(dc: HDC, font: HFONT) -> i32 {
    let old = SelectObject(dc, font.into());
    let mut size = TEXTMETRICW::default();
    let _ = GetTextMetricsW(dc, &mut size);
    SelectObject(dc, old);
    size.tmHeight
}

/// Posted to a window that is open when the language changes: it says all its words again.
pub const SPEAK: u32 = WM_APP + 20;

pub unsafe fn register(class: PCWSTR, on_message: WNDPROC, cursor: PCWSTR) -> Option<HINSTANCE> {
    let instance: HINSTANCE = GetModuleHandleW(None).ok()?.into();
    let class = WNDCLASSEXW {
        cbSize: size_of::<WNDCLASSEXW>() as u32,
        style: CS_DBLCLKS,
        lpfnWndProc: on_message,
        hInstance: instance,
        lpszClassName: class,
        hCursor: LoadCursorW(None, cursor).unwrap_or_default(),
        hIcon: LoadIconW(Some(instance), PCWSTR(1 as *const u16)).unwrap_or_default(),
        ..Default::default()
    };
    // A window that is opened a second time in one run finds its class there.
    (RegisterClassExW(&class) != 0 || GetLastError() == ERROR_CLASS_ALREADY_EXISTS).then_some(instance)
}

pub unsafe fn control(
    parent: HWND,
    class: PCWSTR,
    text: &str,
    style: i32,
    id: usize,
    look: &Look,
) -> windows::core::Result<HWND> {
    let made = CreateWindowExW(
        WS_EX_NOPARENTNOTIFY,
        class,
        &HSTRING::from(text),
        WS_CHILD | WS_VISIBLE | WINDOW_STYLE(style as u32),
        0,
        0,
        0,
        0,
        Some(parent),
        Some(HMENU(id as *mut _)),
        None,
        None,
    )?;
    SendMessageW(made, WM_SETFONT, Some(WPARAM(look.text.0 as usize)), Some(LPARAM(1)));
    Ok(made)
}

/// Draws what a DC is asked for in memory and puts it there in one go: drawn straight on the window, a page, its cards
/// and their boxes would be seen one after the other.
pub unsafe fn at_once(dc: HDC, draw: impl FnOnce(HDC)) {
    let mut area = RECT::default();
    if GetClipBox(dc, &mut area) == NULLREGION {
        return;
    }
    at_once_in(dc, area, draw);
}

/// The same for an area of it.
pub unsafe fn at_once_in(dc: HDC, area: RECT, draw: impl FnOnce(HDC)) {
    let (w, h) = (area.right - area.left, area.bottom - area.top);
    let memory = CreateCompatibleDC(Some(dc));
    let picture = CreateCompatibleBitmap(dc, w, h);
    if memory.is_invalid() || picture.is_invalid() {
        draw(dc);
    } else {
        let old = SelectObject(memory, picture.into());
        let _ = SetViewportOrgEx(memory, -area.left, -area.top, None);
        draw(memory);
        let _ = BitBlt(dc, area.left, area.top, w, h, Some(memory), area.left, area.top, SRCCOPY);
        SelectObject(memory, old);
    }
    let _ = DeleteObject(picture.into());
    let _ = DeleteDC(memory);
}

/// The window itself, or a question or another window that is open over it, since it takes no key itself meanwhile.
unsafe fn front_of(open: HWND) -> HWND {
    GetLastActivePopup(open)
}

/// Brings a window of this program to the front if it is already open.
pub unsafe fn bring_forward(class: PCWSTR) -> bool {
    let Ok(open) = FindWindowW(class, None) else { return false };
    if IsIconic(open).as_bool() {
        let _ = ShowWindow(open, SW_RESTORE);
    }
    // It may be out of view since a screen went. It looks for itself, as it does when the screens change.
    let _ = PostMessageW(Some(open), WM_DISPLAYCHANGE, WPARAM(0), LPARAM(0));
    let _ = SetForegroundWindow(front_of(open));
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A window that is asked for again while another one is open over it: that one comes to the front, not the one that takes
    /// no key.
    #[test]
    fn a_window_over_the_one_asked_for_comes_to_the_front() {
        extern "system" fn any(window: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
            unsafe { DefWindowProcW(window, msg, wp, lp) }
        }
        crate::trial::out_of_sight("in-front", || unsafe {
            use windows::Win32::UI::Input::KeyboardAndMouse::{EnableWindow, SetActiveWindow};
            let class = w!("TaskbarSystemHudTestInFront");
            let instance = register(class, Some(any), IDC_ARROW).unwrap();
            let make = |class, over| CreateWindowExW(WINDOW_EX_STYLE(0), class, w!("t"), WS_POPUP | WS_VISIBLE, 0, 0, 50, 50, over, None, Some(instance), None).unwrap();
            let below = make(class, None);
            let over = make(w!("STATIC"), Some(below));
            let _ = SetActiveWindow(over);
            let _ = EnableWindow(below, false);
            assert!(front_of(below) == over);
            let _ = (EnableWindow(below, true), DestroyWindow(over));
            assert!(front_of(below) == below);
            let _ = DestroyWindow(below);
        });
    }

    #[test]
    fn a_switch_slides_smoothly_from_end_to_end() {
        assert_eq!(glide(None), 1.0);
        assert_eq!(glide(Some(0.0)), 0.0);
        assert_eq!(glide(Some(GLIDE_MS)), 1.0);
        assert_eq!(glide(Some(GLIDE_MS * 3.0)), 1.0);
        assert!((glide(Some(GLIDE_MS / 2.0)) - 0.5).abs() < 1e-9);
        let steps: Vec<f64> = (0..=16).map(|i| glide(Some(GLIDE_MS * i as f64 / 16.0))).collect();
        assert!(steps.windows(2).all(|w| w[1] >= w[0]), "{steps:?}");
        assert!(steps[1] < 0.05 && steps[15] > 0.95, "eases in and out: {steps:?}");
    }

    #[test]
    fn a_switch_turned_back_mid_slide_starts_where_its_knob_is() {
        // Halfway toward on, then turned off: the knob is still halfway, and goes on from there to off.
        let gone = travelled(0.0, Some(GLIDE_MS / 2.0));
        let from = 1.0 - gone;
        let knob_off = |ms: f64| 1.0 - travelled(from, Some(ms));
        assert!((knob_off(0.0) - gone).abs() < 1e-9, "no jump: {} then {}", gone, knob_off(0.0));
        assert!(knob_off(GLIDE_MS / 4.0) < gone && knob_off(GLIDE_MS) == 0.0);
        assert_eq!(travelled(1.0, Some(0.0)), 1.0, "a switch at rest stays where it is");
    }

    /// With Windows' "Animation effects" off, a real switch is at its end place the first time it is drawn after
    /// a change, also when they are turned off in the middle of a slide. With them on it sets out from where it was.
    #[test]
    fn a_switch_jumps_when_windows_says_nothing_moves() {
        unsafe {
            let button = CreateWindowExW(Default::default(), w!("BUTTON"), None, WS_POPUP, 0, 0, 10, 10, None, None, None, None).unwrap();
            assert_eq!(knob_at(button, false, false), 0.0);
            assert_eq!([true, false, true].map(|on| knob_at(button, on, false)), [1.0, 0.0, 1.0]);
            assert_eq!(knob_at(button, true, true), 1.0, "at rest, whichever way it came there");
            assert!(knob_at(button, false, true) > 0.8, "sets out from where it was");
            assert_eq!(knob_at(button, false, false), 0.0, "turned off in the middle of a slide");
            assert_eq!(knob_at(button, false, true), 0.0, "and it does not set out again");
            let _ = DestroyWindow(button);
        }
    }

    #[test]
    fn words_stay_readable_in_light_and_dark() {
        for p in [Palette::LIGHT, Palette::DARK] {
            for back in [p.page, p.paper] {
                assert!(contrast(p.ink, back) > 7.0);
                assert!(contrast(p.soft, back) > 4.5);
            }
            assert!(contrast(p.on_accent, p.accent) > 4.5, "{}", contrast(p.on_accent, p.accent));
        }
        assert_eq!(readable_on((0xff, 0xd0, 0x00)), (0x0b, 0x0b, 0x0b));
        assert_eq!(readable_on((0x00, 0x40, 0x90)), (0xff, 0xff, 0xff));
    }
}
