//! The panel: every computer in its own row, with full graphs, in a small window above the meters. And the icon by the
//! clock, which shows the
//! meters as tiny bars, beside the meters on the taskbar or in their place.

use crate::lang::tr;
use crate::paint::{Band, Line, Painter, Readings, Rgb};
use crate::place::{width, Layout, Modules, Want, CPU, GPU, RAM};
use crate::sample::fmt_rate;
use std::sync::atomic::{AtomicBool, Ordering};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{GetDpiForWindow, GetSystemMetricsForDpi};
use windows::Win32::UI::Input::KeyboardAndMouse::VK_ESCAPE;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

pub const CLASS: PCWSTR = w!("TaskbarSystemHudPanel");
pub const TRAY_CLASS: PCWSTR = w!("TaskbarSystemHudTray");
/// Posted to the meters' own thread: open or close the panel. WPARAM ICON_CLICK when the icon by the clock was clicked.
pub const OPEN: u32 = WM_APP + 6;
/// Sent by the icon by the clock.
const FROM_ICON: u32 = WM_APP + 5;
const ICON_ID: u32 = 1;
/// What the icon says happened, with version 4 of the icon's messages: a click or Enter on it.
const ICON_CLICKED: u32 = WM_USER;
const ICON_KEYED: u32 = WM_USER + 1;
/// A click on a notice from the icon (NIN_BALLOONUSERCLICK).
const NOTICE_CLICKED: u32 = WM_USER + 5;
/// Each row, the name column, and the graphs, at 100%.
const ROW: i32 = 52;
const NAME: i32 = 128;
const GRAPH: i32 = 64;
/// The column after the graphs: disk activity, uptime and waiting updates, or the button that wakes a computer.
const DETAIL: i32 = 232;
const DETAIL_LINES: usize = 3;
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

/// The computer whose Wake button holds a place in the panel.
fn wake_at(x: i32, y: i32) -> Option<String> {
    WAKES.lock().unwrap().iter().find(|((l, t, r, b), _)| (*l..*r).contains(&x) && (*t..*b).contains(&y)).map(|w| w.1.clone())
}
/// Whether there is room on the screen for the column after the graphs. Without it the panel is as wide as in 0.3.0.
static DETAILED: AtomicBool = AtomicBool::new(true);
/// The computers whose rows are in view, a bit for each by its place.
static IN_VIEW: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
/// The pointer has moved over the panel, or its wheel has turned, so a person is looking at it.
static LOOKED: AtomicBool = AtomicBool::new(false);

/// What the rows in view show has been seen by a person.
pub fn looked() {
    crate::alert::seen(IN_VIEW.load(Ordering::SeqCst));
}

/// When the panel last closed because another window took the keyboard.
static LEFT_AT: std::sync::Mutex<Option<std::time::Instant>> = std::sync::Mutex::new(None);
/// A click on the icon this soon after the panel closed that way is the click that closed it: the taskbar takes the
/// keyboard when the mouse goes down, before the icon tells of the click (review033 F6).
const SAME_CLICK: std::time::Duration = std::time::Duration::from_millis(500);
/// What OPEN's WPARAM says: 0 from the meters or the menu, ICON_CLICK from a click on the icon itself, NOTICE_CLICK
/// from a click on a notice, which opens the panel and never closes it (review034 F9).
pub const ICON_CLICK: usize = 2;
pub const NOTICE_CLICK: usize = 3;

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
/// How many computers there are, for the edge that resizes, which cannot ask.
static ALL_ROWS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(1);
/// Where the panel was last put by hand: its right edge, and the edge it grows away from, its bottom when it sits
/// low on the screen.
static SPOT: std::sync::Mutex<Option<(i32, i32, bool)>> = std::sync::Mutex::new(None);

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

/// The whole rows that fit a height at a scale: at least one, at most every computer.
fn rows_for(height: i32, scale: f32, all: usize) -> usize {
    let rows = ((height as f32 / scale - (HEAD + EDGE) as f32) / ROW as f32).round();
    (rows.max(1.0) as usize).min(all.max(1))
}
/// The whole rows that fit within a height, so that the panel at its tallest is never taller than the screen
/// (review034 F10): rounded down, at least one.
fn rows_within(height: i32, scale: f32) -> usize {
    (((height as f32 / scale - (HEAD + EDGE) as f32) / ROW as f32).floor().max(1.0)) as usize
}

/// Wheel turns in whole steps of 120, with what is left over kept for the next turn: a precision touchpad sends
/// smaller ones, which would each come to nothing alone (review034 F7). Gives the whole steps.
pub fn wheel_steps(left: &std::sync::atomic::AtomicIsize, delta: isize) -> isize {
    let total = left.load(Ordering::SeqCst) + delta;
    left.store(total % 120, Ordering::SeqCst);
    total / 120
}
static WHEEL_LEFT: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);

/// The first computer in view, when there are more than MOST_ROWS.
static FIRST: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// The computers in view, from the first, and how many there are in all.
fn in_view(r: &Readings) -> (Vec<(usize, Modules)>, usize) {
    let all = rows(r);
    let first = FIRST.load(Ordering::SeqCst).min(all.len().saturating_sub(shown_rows()));
    FIRST.store(first, Ordering::SeqCst);
    (all.iter().skip(first).take(shown_rows()).copied().collect(), all.len())
}

fn graphs_wide(r: &Readings) -> i32 {
    rows(r).iter().map(|(_, m)| width(Layout::Full(GRAPH), want(r, *m))).max().unwrap_or(0)
}

/// Whether the panel with its last column fits across a screen, with the room it keeps from the edges (review040w 5).
fn detail_fits(r: &Readings, across: i32, scale: f32) -> bool {
    ((NAME + graphs_wide(r) + DETAIL + EDGE + 16) as f32 * scale) as i32 <= across
}

/// The panel's size at 100%.
pub fn size(r: &Readings) -> (i32, i32) {
    let rows = rows(r);
    let detail = if DETAILED.load(Ordering::SeqCst) { DETAIL } else { 0 };
    (NAME + graphs_wide(r) + detail + EDGE, HEAD + ROW * rows.len().min(shown_rows()) as i32 + EDGE)
}

pub struct Panel {
    hwnd: HWND,
    painter: Option<Painter>,
    seq: u64,
}

impl Panel {
    pub unsafe fn create() -> Option<Panel> {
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

    unsafe fn place(&mut self, r: &Readings, near: RECT) {
        let spot = *SPOT.lock().unwrap();
        let near = match spot {
            Some((right, edge, _)) => RECT { left: right - 1, top: edge - 1, right, bottom: edge },
            None => near,
        };
        let work = work_of(&near);
        let scale = dpi_of(self.hwnd, near) as f32 / 96.0;
        // Never taller than the screen: fewer rows, and the wheel for the rest.
        let fit = rows_within(work.bottom - work.top - (16.0 * scale) as i32, scale);
        if shown_rows() > fit {
            SHOWN_ROWS.store(fit, Ordering::SeqCst);
        }
        DETAILED.store(detail_fits(r, work.right - work.left, scale), Ordering::SeqCst);
        let (w, h) = size(r);
        let (w, h) = ((w as f32 * scale).round() as i32, (h as f32 * scale).round() as i32);
        let gap = (8.0 * scale) as i32;
        let (x, y) = match spot {
            Some((right, edge, low)) => (right - w, if low { edge - h } else { edge }),
            None => {
                let x = (near.right - w).clamp(work.left + gap, (work.right - w - gap).max(work.left));
                // Above a taskbar at the bottom, below one at the top.
                (x, if near.top >= (work.top + work.bottom) / 2 { work.bottom - h - gap } else { work.top + gap })
            }
        };
        let at = kept_on(RECT { left: x, top: y, right: x + w, bottom: y + h }, work);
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
        // The scale of the screen it is on now: dragged to a screen at another scale, it is made again at that scale
        // (review034 F11).
        let scale = dpi_of(self.hwnd, rect) as f32 / 96.0;
        let work = work_of(&rect);
        DETAILED.store(detail_fits(r, work.right - work.left, scale), Ordering::SeqCst);
        let (w, h) = size(r);
        let drawn_at = self.painter.as_ref().map_or(1.0, |p| p.px(100) as f32 / 100.0);
        let fits = (drawn_at - scale).abs() < 0.01
            && self.painter.as_ref().is_some_and(|p| p.size() == ((w as f32 * scale).round() as i32, (h as f32 * scale).round() as i32));
        // Also when a screen went away or changed its size under the panel.
        let on_screen = kept_on(rect, work) == rect;
        if !fits || !on_screen {
            // A computer was added or left: the panel keeps its bottom right corner.
            let near = RECT { left: rect.right - 1, top: rect.bottom + 1, right: rect.right + (8.0 * scale) as i32, bottom: rect.bottom + 2 };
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
        let palette = crate::look::Palette::plain(!r.light);
        let ground = palette.paper;
        let (ink, soft): (Rgb, Rgb) = (palette.ink, palette.soft);
        let (rows, all) = in_view(r);
        ALL_ROWS.store(all, Ordering::SeqCst);
        let first = FIRST.load(Ordering::SeqCst);
        IN_VIEW.store(rows.iter().fold(0, |all, (c, _)| all | 1 << c), Ordering::SeqCst);
        let detailed = DETAILED.load(Ordering::SeqCst);
        let lines: Vec<Line> = rows
            .iter()
            .enumerate()
            .map(|(i, (_, m))| Line {
                want: want(r, *m),
                layout: Layout::Full(GRAPH),
                band: Band { x: p.px(NAME), y: p.px(HEAD + ROW * i as i32), h: p.px(ROW) },
            })
            .collect();
        let pinned = PINNED.load(Ordering::SeqCst);
        let (w, _) = p.size();
        p.draw_lines_with(r, &lines, Some(ground), fresh, glide, &mut |p: &mut Painter| {
            let (bold, small) = (p.bold, p.small);
            p.text(tr("All computers"), p.px(EDGE + 4), p.px(10), None, small, soft);
            // The pin: a small switch and its words, at the right of the top line.
            let words = tr("Keep open");
            let right = w - p.px(EDGE + 4);
            p.text(words, 0, p.px(10), Some(right), small, if pinned { ink } else { soft });
            let words_left = right - p.text_width(words, small);
            let switch = (words_left - p.px(36), p.px(11), words_left - p.px(8), p.px(25));
            pill(p, switch, pinned, palette.accent, soft, palette.on_accent);
            *PIN.lock().unwrap() = (switch.0 - p.px(4), 0, w, p.px(HEAD));
            WAKES.lock().unwrap().clear();
            for (i, (c, _)) in rows.iter().enumerate() {
                let top = p.px(HEAD + ROW * i as i32);
                if i > 0 {
                    p.hline(p.px(EDGE), w - p.px(EDGE), top, palette.grid, 1.0);
                }
                let computer = &r.computers[*c];
                let name = if *c == 0 { tr("This computer").to_string() } else { computer.label() };
                let name = crate::paint::cut(&name, 16);
                p.text(&name, p.px(EDGE + 4), top + p.px(ROW / 2 - 17), None, bold, ink);
                let figures = [&computer.cpu, &computer.ram, &computer.gpu, &computer.down];
                let quiet = *c > 0 && figures.iter().all(|t| t.last().is_none());
                let beside = w - p.px(EDGE + DETAIL - 8);
                if quiet {
                    let place = if detailed { (beside, false) } else { (w - p.px(EDGE + 4), true) };
                    wake_button(p, &computer.address, place, top, palette.accent, palette.on_accent, soft);
                } else if detailed {
                    let lines = crate::paint::panel_lines(&beside_warnings(computer), &computer.more, DETAIL_LINES);
                    let first = top + (p.px(ROW) - p.px(15) * lines.len() as i32) / 2;
                    for (n, (line, warn)) in lines.iter().enumerate() {
                        let line = p.fit(line, small, p.px(DETAIL - 12));
                        p.text(&line, beside, first + p.px(15) * n as i32, None, small, if *warn { WARN } else { soft });
                    }
                }
                // Under the name: whether it answers, else a disk in trouble, else its fullest drive's space.
                let (under, warn) = under_name(computer, quiet, !detailed);
                let colour = if warn { WARN } else { soft };
                p.text(&crate::paint::cut(&under, 20), p.px(EDGE + 4), top + p.px(ROW / 2 + 1), None, small, colour);
            }
            if all > rows.len() {
                // Where the rows in view sit among all of them.
                let (track, top) = (p.px(ROW) * rows.len() as i32 - p.px(8), p.px(HEAD + 4));
                let long = track * rows.len() as i32 / all as i32;
                let at = top + (track - long) * first as i32 / (all - rows.len()) as i32;
                for y in at..at + long {
                    p.hline(w - p.px(6), w - p.px(3), y, soft, 0.8);
                }
            }
            p.frame(p.px(CORNER), palette.edge);
        });
        let _ = p.present(self.hwnd);
    }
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

/// A warm red for a drive nearly full or a disk in trouble, readable on the panel's light and dark paper.
const WARN: Rgb = (0xd6, 0x27, 0x28);

/// The disks, RAIDs and drives of a computer that need a look, in the panel's words, the one to show under its name
/// first.
fn disk_warnings(c: &crate::paint::Computer) -> Vec<String> {
    let mut found: Vec<String> = c.drives.ailing().chain(c.drives.broken()).map(|d| format!("\u{26a0} {}", d.name)).collect();
    let mut low: Vec<&crate::drives::Drive> = c.drives.drives.iter().filter(|d| d.low(c.drives.limits)).collect();
    low.sort_by(|a, b| a.free_percent().total_cmp(&b.free_percent()));
    found.extend(low.iter().map(|d| space_on(d)));
    found
}

/// What else needs a look, for the column beside the graphs: every cause but the one under the name, so that a person
/// who opens the panel sees all that the triangle stood for (review040w 4).
fn beside_warnings(c: &crate::paint::Computer) -> Vec<String> {
    let disks = disk_warnings(c).into_iter().skip(1).map(|w| w.trim_start_matches(['\u{26a0}', ' ']).to_string());
    disks.chain(c.more.troubled().map(|c| c.name.clone())).collect()
}

/// The figure before the drive's name, so that a long mount such as /srv/dev-disk-by-uuid-... cuts the name and not the
/// figure, and no language puts two colons together (review034 F13).
fn space_on(d: &crate::drives::Drive) -> String {
    crate::lang::fill("{1} free on {0}", &[&d.name, &crate::sample::fmt_total(d.free)])
}

/// The line under a computer's name in the panel, and whether it warns. `alone` says that there is no column beside
/// the graphs, so this line counts all that needs a look.
pub fn under_name(c: &crate::paint::Computer, quiet: bool, alone: bool) -> (String, bool) {
    if quiet {
        return (tr("Not answering").into(), false);
    }
    // A warning sign before the disk's name, in red, in every language, so that a long name is all that is cut short
    // (review034 F13).
    let (disks, others) = (disk_warnings(c), beside_warnings(c));
    if alone && !others.is_empty() {
        // How many there are, then the first, as the column beside the graphs has it.
        let count = others.len() + !disks.is_empty() as usize;
        let first = disks.first().unwrap_or(&others[0]).trim_start_matches(['\u{26a0}', ' ']);
        return (if count > 1 { format!("\u{26a0} {count}: {first}") } else { format!("\u{26a0} {first}") }, true);
    }
    if let Some(first) = disks.into_iter().next() {
        return (first, true);
    }
    // Nothing more to say without a drive: the name says the rest.
    (c.drives.fullest().map(space_on).unwrap_or_default(), false)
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
            let cx = (x as f32 + 0.5).clamp(l as f32 + radius, r as f32 - radius);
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
    unsafe {
        match msg {
            WM_ACTIVATE if (wp.0 & 0xffff) as u32 == WA_INACTIVE && !PINNED.load(Ordering::SeqCst) => {
                *LEFT_AT.lock().unwrap() = Some(std::time::Instant::now());
                let _ = ShowWindow(hwnd, SW_HIDE);
                LRESULT(0)
            }
            WM_KEYDOWN if wp.0 == VK_ESCAPE.0 as usize => {
                let _ = ShowWindow(hwnd, SW_HIDE);
                LRESULT(0)
            }
            WM_LBUTTONUP => {
                let (x, y) = ((lp.0 & 0xffff) as i16 as i32, ((lp.0 >> 16) & 0xffff) as i16 as i32);
                let pin = *PIN.lock().unwrap();
                if x >= pin.0 && x < pin.2 && y >= pin.1 && y < pin.3 {
                    PINNED.fetch_xor(true, Ordering::SeqCst);
                    CHANGED.store(true, Ordering::SeqCst);
                } else if let Some(address) = wake_at(x, y) {
                    crate::wake::send(&address);
                    CHANGED.store(true, Ordering::SeqCst);
                }
                LRESULT(0)
            }
            WM_RBUTTONUP | WM_NCRBUTTONUP => {
                let _ = PostMessageW(None, crate::MENU_ASKED, WPARAM(0), LPARAM(0));
                LRESULT(0)
            }
            WM_CONTEXTMENU | WM_NCRBUTTONDOWN => LRESULT(0),
            // The panel moves by any place but the pin, and grows by its edge away from the taskbar.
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
                let pin = *PIN.lock().unwrap();
                if at.x >= pin.0 && at.x < pin.2 && at.y >= pin.1 && at.y < pin.3 {
                    return LRESULT(HTCLIENT as isize);
                }
                if wake_at(at.x, at.y).is_some() {
                    return LRESULT(HTCLIENT as isize);
                }
                let band = (6 * GetDpiForWindow(hwnd).max(96) / 96) as i32;
                let low = low_on_screen(&rect);
                let height = rect.bottom - rect.top;
                LRESULT(match () {
                    _ if low && at.y < band => HTTOP,
                    _ if !low && at.y >= height - band => HTBOTTOM,
                    _ => HTCAPTION,
                } as isize)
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
                let work = work_of(r);
                let fit = rows_within(work.bottom - work.top, scale);
                let rows = rows_for(r.bottom - r.top, scale, ALL_ROWS.load(Ordering::SeqCst)).min(fit.max(1));
                let h = ((HEAD + ROW * rows as i32 + EDGE) as f32 * scale).round() as i32;
                if wp.0 as u32 == WMSZ_TOP {
                    r.top = (r.bottom - h).max(work.top);
                    r.bottom = r.top + h;
                } else {
                    r.bottom = (r.top + h).min(work.bottom);
                    r.top = r.bottom - h;
                }
                if rows != shown_rows() {
                    SHOWN_ROWS.store(rows, Ordering::SeqCst);
                    CHANGED.store(true, Ordering::SeqCst);
                }
                LRESULT(1)
            }
            WM_DPICHANGED => {
                // Made again at the new scale on the next refresh.
                CHANGED.store(true, Ordering::SeqCst);
                LRESULT(0)
            }
            WM_EXITSIZEMOVE => {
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
    added: bool,
    icon: Option<HICON>,
    restarted: u32,
    /// Whether the triangle stands, and when it was last drawn.
    marked: bool,
    drawn: std::time::Instant,
}

impl Tray {
    pub unsafe fn create() -> Option<Tray> {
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
        Some(Tray { hwnd, added: false, icon: None, restarted, marked: false, drawn: std::time::Instant::now() })
    }

    pub fn restarted_message(&self) -> u32 {
        self.restarted
    }

    fn data(&self) -> NOTIFYICONDATAW {
        NOTIFYICONDATAW { cbSize: size_of::<NOTIFYICONDATAW>() as u32, hWnd: self.hwnd, uID: ICON_ID, ..Default::default() }
    }

    /// Shows the icon or takes it away. After Explorer starts again, `again` puts it back.
    pub unsafe fn set(&mut self, on: bool, r: &Readings) {
        if on && !self.added {
            let mut data = self.data();
            data.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_SHOWTIP;
            data.uCallbackMessage = FROM_ICON;
            data.hIcon = self.picture(r).unwrap_or_default();
            put(&mut data.szTip, &tip(r));
            if Shell_NotifyIconW(NIM_ADD, &data).as_bool() {
                data.Anonymous.uVersion = NOTIFYICON_VERSION_4;
                let _ = Shell_NotifyIconW(NIM_SETVERSION, &data);
                self.added = true;
            }
        } else if !on && self.added {
            let _ = Shell_NotifyIconW(NIM_DELETE, &self.data());
            self.added = false;
        }
    }

    pub unsafe fn again(&mut self, r: &Readings) {
        self.added = false;
        self.set(true, r);
    }

    /// New bars and figures, once a second.
    pub unsafe fn update(&mut self, r: &Readings) {
        if !self.added {
            return;
        }
        let mut data = self.data();
        data.uFlags = NIF_ICON | NIF_TIP | NIF_SHOWTIP;
        data.hIcon = self.picture(r).unwrap_or_default();
        put(&mut data.szTip, &tip(r));
        if !Shell_NotifyIconW(NIM_MODIFY, &data).as_bool() {
            self.added = false;
        }
    }

    /// While the triangle stands, the icon is drawn again ten times a second, which is smooth enough for a slow pulse
    /// and little for Explorer to do.
    pub unsafe fn pulse(&mut self, shared: &std::sync::Mutex<Readings>) {
        if !self.added || !self.marked || self.drawn.elapsed() < std::time::Duration::from_millis(95) {
            return;
        }
        let mut data = self.data();
        data.uFlags = NIF_ICON;
        data.hIcon = self.picture(&shared.lock().unwrap()).unwrap_or_default();
        let _ = Shell_NotifyIconW(NIM_MODIFY, &data);
    }

    /// A notice from the icon by the clock, without a sound; Windows holds it back while do-not-disturb is on. A click
    /// on it opens the panel. False when it could not be shown, so that it waits (review034 F8).
    pub unsafe fn notify(&mut self, text: &str, warning: bool) -> bool {
        if !self.added {
            return false;
        }
        let mut data = self.data();
        data.uFlags = NIF_INFO;
        put(&mut data.szInfoTitle, "Taskbar System HUD");
        put(&mut data.szInfo, text);
        data.dwInfoFlags = if warning { NIIF_WARNING } else { NIIF_INFO } | NIIF_NOSOUND | NIIF_RESPECT_QUIET_TIME;
        Shell_NotifyIconW(NIM_MODIFY, &data).as_bool()
    }

    /// Where the icon is on the screen, for the panel.
    pub unsafe fn place(&self) -> Option<RECT> {
        let id = NOTIFYICONIDENTIFIER { cbSize: size_of::<NOTIFYICONIDENTIFIER>() as u32, hWnd: self.hwnd, uID: ICON_ID, ..Default::default() };
        Shell_NotifyIconGetRect(&id).ok()
    }

    unsafe fn picture(&mut self, r: &Readings) -> Option<HICON> {
        let dpi = crate::taskbar().map_or(96, |t| GetDpiForWindow(t).max(96));
        let size = GetSystemMetricsForDpi(SM_CXSMICON, dpi).max(16);
        let mut pixels = bars(r, size);
        self.marked = r.computers.iter().any(|c| !c.trouble.is_empty());
        self.drawn = std::time::Instant::now();
        if self.marked {
            put_mark(&mut pixels, size, crate::mark::icon_now());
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
                let _ = Shell_NotifyIconW(NIM_DELETE, &self.data());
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
    let mut lines: Vec<String> = r.computers.iter().flat_map(|c| &c.trouble).take(1).map(|t| format!("\u{26a0} {}", crate::paint::cut(t, 60))).collect();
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
                ICON_CLICKED | ICON_KEYED => {
                    let _ = PostMessageW(None, OPEN, WPARAM(ICON_CLICK), LPARAM(0));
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
        // Rows: whole ones, at least one, at most every computer.
        let height = |rows: i32, scale: f32| ((HEAD + ROW * rows + EDGE) as f32 * scale).round() as i32;
        assert_eq!(rows_for(height(3, 1.0), 1.0, 17), 3);
        assert_eq!(rows_for(height(5, 1.5) + 20, 1.5, 17), 5);
        assert_eq!(rows_for(10, 1.0, 17), 1);
        assert_eq!(rows_for(height(12, 1.0), 1.0, 4), 4);
        // review034 F10: the rows that fit a screen are never taller than it, at any scale.
        for (screen, scale) in [(1080 - 48, 1.25), (1440 - 60, 1.5), (1200 - 60, 1.5), (1600 - 96, 2.0)] {
            assert!(height(rows_within(screen, scale) as i32, scale) <= screen, "{screen} at {scale}");
            assert!(height(rows_within(screen, scale) as i32 + 1, scale) > screen);
        }
    }

    /// review034 F13: the line under a name never puts two colons together, and a long drive name is what is cut short.
    #[test]
    fn f13_the_drive_line_keeps_its_figure() {
        use crate::lang::Lang;
        for language in Lang::ALL {
            let line = language.tr("{1} free on {0}").replace("{0}", "C:").replace("{1}", "120.0 GB");
            assert!(!line.contains("::") && !line.contains(": :"), "{line}");
        }
        let mut c = crate::paint::Computer::default();
        c.drives.drives = vec![crate::drives::Drive { name: "/srv/dev-disk-by-uuid-0123456789abcdef".into(), total: 1000, free: 400 }];
        let (line, _) = under_name(&c, false, false);
        assert!(line.chars().take(20).collect::<String>().contains(" free on "), "{line}");
    }

    /// review034 F7: a touchpad's small turns add up to whole steps; a mouse's 120 is one.
    #[test]
    fn f7_small_wheel_turns_add_up() {
        let left = std::sync::atomic::AtomicIsize::new(0);
        let steps: isize = (0..12).map(|_| wheel_steps(&left, 40)).sum();
        assert_eq!(steps, 4);
        assert_eq!(wheel_steps(&left, -120), -1);
        assert_eq!((0..3).map(|_| wheel_steps(&left, -40)).sum::<isize>(), -1);
    }

    /// review033 F6: a click on the icon just after the panel closed by losing the keyboard is the click that closed
    /// it.
    #[test]
    fn f6_a_click_on_the_icon_closes_the_open_panel() {
        use std::time::Duration;
        assert!(opens_on_icon_click(None));
        assert!(!opens_on_icon_click(Some(Duration::from_millis(80))));
        assert!(opens_on_icon_click(Some(Duration::from_secs(3))));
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

    /// review040w 4: every cause that the triangle stands for is named in the panel, with the column and without it.
    #[test]
    fn r040_the_panel_names_every_cause() {
        use crate::drives::{Disk, Drive, Health};
        use crate::more::{Container, Standing};
        let gb = 1u64 << 30;
        let mut c = crate::paint::Computer::default();
        c.drives.drives = vec![Drive { name: "C:".into(), total: 1000 * gb, free: 200 * gb }, Drive { name: "D:".into(), total: 60 * gb, free: 14 * gb }];
        assert_eq!(under_name(&c, false, false), ("14.0 GB free on D:".to_string(), true));
        assert!(beside_warnings(&c).is_empty());
        c.drives.drives[0].free = 100 * gb;
        c.drives.disks = vec![Disk { name: "WD Red".into(), health: Health::Warning }];
        c.more.containers = vec![Container { name: "web".into(), standing: Standing::Failed }, Container { name: "old".into(), standing: Standing::Stopped }];
        assert_eq!(under_name(&c, false, false).0, "\u{26a0} WD Red");
        assert_eq!(beside_warnings(&c), ["100.0 GB free on C:", "14.0 GB free on D:", "web"]);
        assert_eq!(under_name(&c, false, true), ("\u{26a0} 4: WD Red".to_string(), true));
        c.drives = Default::default();
        assert_eq!(under_name(&c, false, true), ("\u{26a0} web".to_string(), true));
        assert_eq!(under_name(&c, false, false), (String::new(), false));
    }

    /// review040w 5: the column goes where the screen has no room for it.
    #[test]
    fn r040_the_panel_fits_narrow_screens() {
        let mut r = readings();
        r.everyone = Modules(0b1111 | crate::remote::bits(0) | crate::remote::gpu_bit(0));
        for (across, scale, fits) in [(1920, 1.0, true), (1920, 2.0, true), (1080, 1.5, false), (1200, 1.5, false), (1440, 2.0, false), (1280, 1.5, false)] {
            assert_eq!(detail_fits(&r, across, scale), fits, "{across} at {scale}");
            assert!(fits || ((NAME + graphs_wide(&r) + EDGE) as f32 * scale) as i32 <= across, "{across} at {scale}");
        }
    }

    /// Each figure of the column fits it in every language, with the longest values it can have; in English a restart
    /// and the updates fit on one line too.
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
                    put("Up {0} d {1} h", &[&888, &23]),
                    put("Updates waiting: {0}", &[&888]),
                    put("Containers stopped: {0}", &[&88]),
                    lang.tr("Restart needed").to_string(),
                ];
                if lang == Lang::En {
                    lines.push(format!("{} \u{b7} {}", lines[4], lines[2]));
                }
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
        r.computers[0].more = More { uptime: Some(273_000), disk: Some((3.2e6, 1.1e6)), updates: Some(2), ..Default::default() };
        r.computers[1].more = More { uptime: Some(4_000_000), disk: Some((1.2e8, 0.0)), updates: Some(14), restart: true, containers: vec![Container { name: "jellyfin".into(), standing: Standing::Restarting }], mac: None, blind: vec![] };
        r.computers[2].more = More { uptime: Some(4000), disk: Some((0.0, 4e4)), ..Default::default() };
        crate::wake::keep_for_test("192.0.2.3:8770", [0, 1, 2, 3, 4, 5]);
        // Several things at once on one computer, and the panel of a narrow screen.
        r.computers[1].drives.drives = vec![
            crate::drives::Drive { name: "/".into(), total: 60 << 30, free: 9 << 30 },
            crate::drives::Drive { name: "/srv/media".into(), total: 8000 << 30, free: 700 << 30 },
        ];
        DETAILED.store(std::env::var("PANEL_NARROW").is_err(), Ordering::SeqCst);
        let bits = crate::remote::bits;
        r.everyone = Modules(0b1111 | bits(0) | crate::remote::gpu_bit(0) | bits(1) | bits(2));
        r.light = std::env::var("PANEL_LIGHT").is_ok();
        let scale: f32 = std::env::var("WIDGET_SCALE").ok().and_then(|s| s.parse().ok()).unwrap_or(1.0);
        let (w, h) = size(&r);
        let (w, h) = ((w as f32 * scale).round() as i32, (h as f32 * scale).round() as i32);
        let mut panel = Panel { hwnd: HWND::default(), painter: unsafe { Painter::new(w, h, scale) }, seq: 0 };
        unsafe { panel.draw(&r, true) };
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
