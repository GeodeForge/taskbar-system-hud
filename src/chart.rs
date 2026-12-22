//! Draws the graphs with Windows' own drawing library, Direct2D.

use crate::clock;
use crate::dates::{day_of, DAY_SECONDS};
use crate::heat::Unit;
use crate::lang::{self, fill, tr};
use crate::look::{Palette, Rgb};
use crate::pack::*;
use crate::sample::fmt_rate;
use crate::shelf::{Shelf, View, WIDE_STEP};
use crate::span::{marks, Marks, Span};
use windows::core::{s, w, Interface, GUID, HRESULT, HSTRING, PCSTR};
use windows::Win32::Foundation::{D2DERR_RECREATE_TARGET, HWND, RECT};
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::WindowsAndMessaging::GetClientRect;
use windows_numerics::Vector2;

pub const METERS: [&str; 5] = ["CPU", "RAM", "GPU", "Net", texts!("Temperature")];

const LEFT: f32 = 66.0;
const RIGHT: f32 = 16.0;
const TOP_ROW: f32 = 28.0;
const HEAD: f32 = 26.0;
const UNDER: f32 = 10.0;
const AXIS: f32 = 26.0;
/// The least height a graph keeps under its heading while stretches are picked.
const GRAPH_LEAST: f32 = HEAD + UNDER + 16.0;
const BAND: f32 = 0.24;
const MOST_CHANGES: usize = 12;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Scale {
    Percent,
    Rate { most: f64 },
    Heat { most: f64 },
}

impl Scale {
    const COOLEST: f64 = 20.0;

    fn share(self, v: f64) -> f32 {
        let share = match self {
            Scale::Percent => v / 100.0,
            // Doubling after doubling, so that a trickle and a full line both show.
            Scale::Rate { most } => (1.0 + v / 1024.0).ln() / (1.0 + most / 1024.0).ln(),
            Scale::Heat { most } => (v - Scale::COOLEST) / (most - Scale::COOLEST),
        };
        share.clamp(0.0, 1.0) as f32
    }

    fn ticks(self, unit: Unit) -> Vec<(f64, String)> {
        match self {
            Scale::Percent => [0.0, 50.0, 100.0].map(|v| (v, format!("{v:.0}%"))).into(),
            Scale::Rate { most } => [0.0, 10240.0, 1048576.0, 104857600.0, 1073741824.0]
                .into_iter()
                .filter(|v| *v <= most)
                .map(|v| (v, if v == 0.0 { "0".into() } else { fmt_rate(v).replace(".0 ", " ") }))
                .collect(),
            Scale::Heat { most } => (1..=10)
                .map(|i| i as f64 * 20.0)
                .filter(|v| *v <= most)
                .map(|v| (v, unit.write(v).unwrap_or_default()))
                .collect(),
        }
    }
}

/// One line of a graph: the column it comes from, the column with its highest values, and its colour. A line `alone`
/// has its own scale, from nothing to a little above its highest value in view, and no marks at the side: its value is
/// read from the figures above the graph.
struct Line {
    column: usize,
    most: Option<usize>,
    color: usize,
    label: &'static str,
    alone: bool,
}

const fn line(column: usize, most: Option<usize>, color: usize, label: &'static str) -> Line {
    Line { column, most, color, label, alone: false }
}

/// The number of processes shares the CPU graph, on its own scale.
const CPU_LINES: [Line; 2] = [
    line(CPU, Some(CPU_MOST), 0, texts!("average")),
    Line { column: PROCESSES, most: None, color: 2, label: texts!("processes"), alone: true },
];
const RAM_LINES: [Line; 1] = [line(RAM, None, 0, texts!("in use"))];
const GPU_LINES: [Line; 2] = [line(GPU, Some(GPU_MOST), 0, texts!("load")), line(GPU_MEMORY, None, 1, texts!("memory"))];
const NET_LINES: [Line; 3] =
    [line(DOWN, Some(DOWN_MOST), 0, texts!("down")), line(UP, Some(UP_MOST), 1, texts!("up")), line(TOP, None, 2, texts!("top speed"))];
const HEAT_LINES: [Line; 2] = [line(CPU_HEAT, None, 0, "CPU"), line(GPU_HEAT, None, 1, "GPU")];

fn lines_of(meter: usize) -> &'static [Line] {
    [&CPU_LINES[..], &RAM_LINES, &GPU_LINES, &NET_LINES, &HEAT_LINES][meter]
}

/// With several computers ticked, each computer's lines in a graph: the first solid, a second dashed. The top speed and
/// the shades of highest values are left out, so that the computers can be told apart. Each computer's count of
/// processes is its dashed line in the CPU graph, all on one scale.
fn lines_of_many(meter: usize) -> &'static [Line] {
    [&CPU_LINES[..], &RAM_LINES, &GPU_LINES, &NET_LINES[..2], &HEAT_LINES][meter]
}

/// More colours for the computers, after the window's three. Each is at least 3 to 1 against the graphs' paper in light
/// and in dark (test computer_colours_stand_out). Beyond ten computers the colours repeat.
const MORE_COLOURS: [Rgb; 7] =
    [(0xd6, 0x27, 0x28), (0x94, 0x67, 0xbd), (0xa0, 0x62, 0x55), (0xc8, 0x4f, 0xa8), (0x80, 0x80, 0x80), (0x80, 0x8a, 0x10), (0x10, 0x8c, 0xa0)];

/// The colour of the computer in place `i` of the choice.
pub fn computer_colour(p: &Palette, i: usize) -> Rgb {
    match i % 10 {
        i if i < 3 => p.series[i],
        i => MORE_COLOURS[i - 3],
    }
}

/// What a computer is called in the graphs and the totals.
pub fn view_name(view: &View) -> String {
    view.who.clone().unwrap_or_else(|| tr("This computer").to_string())
}

fn about(meter: usize) -> Option<About> {
    [Some(About::Cpu), Some(About::Ram), Some(About::Gpu), Some(About::Net), None][meter]
}

fn decode(column: usize, v: u8) -> f64 {
    match column {
        DOWN..=TOP => to_rate(v),
        CPU_HEAT | GPU_HEAT => v as f64,
        PROCESSES => to_count(v),
        _ => to_percent(v),
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Point {
    pub at: f64,
    pub mean: f64,
    pub most: f64,
}

/// The points of one line, in pieces that end where the log has a gap. No piece has much more than one point for
/// each unit of width.
fn points(shelf: &View, span: Span, width: f32, line: &Line) -> Vec<Vec<Point>> {
    let each = span.long() / width.max(1.0) as f64;
    let close = near(span, width);
    let mut pieces: Vec<Vec<Point>> = Vec::new();
    let mut hand: Option<(i64, f64, f64, f64, f64)> = None;
    let mut before: Option<(i64, i64)> = None;
    let lay = |hand: &mut Option<(i64, f64, f64, f64, f64)>, pieces: &mut Vec<Vec<Point>>| {
        if let (Some((_, time, sum, count, most)), Some(piece)) = (hand.take(), pieces.last_mut()) {
            piece.push(Point { at: time / count, mean: sum / count, most });
        }
    };
    let edge = each.max(WIDE_STEP as f64) as i64 * 2;
    let (from, to) = (span.from as i64 - edge, span.to as i64 + edge);
    for day in day_of(from)..=day_of(to) {
        let Some(sheet) = shelf.sheet(day, close) else { continue };
        let start = day * DAY_SECONDS;
        let first = ((from - start) / sheet.step).max(0) as usize;
        for (i, row) in sheet.rows.iter().enumerate().skip(first) {
            let at = start + i as i64 * sheet.step + sheet.step / 2;
            if at > to {
                break;
            }
            let Some(row) = row.filter(|r| r[line.column] != NONE) else { continue };
            let mean = decode(line.column, row[line.column]);
            let most = line.most.map(|c| row[c]).filter(|v| *v != NONE).map_or(mean, |v| decode(line.column, v));
            if before.is_none_or(|(t, step)| at - t > step.max(sheet.step) * 3 / 2) {
                lay(&mut hand, &mut pieces);
                pieces.push(Vec::new());
            }
            before = Some((at, sheet.step));
            let group = if each > sheet.step as f64 { (at as f64 / each) as i64 } else { at };
            match &mut hand {
                Some((g, time, sum, count, highest)) if *g == group => {
                    *time += at as f64;
                    *sum += mean;
                    *count += 1.0;
                    *highest = highest.max(most);
                }
                _ => {
                    lay(&mut hand, &mut pieces);
                    hand = Some((group, at as f64, mean, 1.0, most));
                }
            }
        }
    }
    lay(&mut hand, &mut pieces);
    pieces
}

/// Whether single rows, and not only five-minute averages, can be told apart.
pub fn near(span: Span, width: f32) -> bool {
    span.long() / (width.max(1.0) as f64) < WIDE_STEP as f64
}

fn nearest(pieces: &[Vec<Point>], at: f64, reach: f64) -> Option<Point> {
    let all = pieces.iter().flatten();
    all.min_by(|a, b| (a.at - at).abs().total_cmp(&(b.at - at).abs())).filter(|p| (p.at - at).abs() <= reach).copied()
}

pub struct Scene<'a> {
    pub shelf: &'a Shelf,
    pub span: Span,
    /// Which of `METERS` to show, one bit each.
    pub shown: u8,
    pub cursor: Option<f64>,
    pub unit: Unit,
    pub palette: Palette,
    pub message: Option<&'a str>,
    /// The stretches picked with Shift and drag, whose totals are shown.
    pub picked: &'a [Span],
}

struct Paint {
    /// The same thing twice: as a window's surface, which can be resized, and as something to draw on.
    surface: Option<ID2D1HwndRenderTarget>,
    target: ID2D1RenderTarget,
    brush: ID2D1SolidColorBrush,
}

pub struct Chart {
    factory: ID2D1Factory,
    writer: IDWriteFactory,
    text: IDWriteTextFormat,
    bold: IDWriteTextFormat,
    /// For a computer's second line, when several are ticked.
    dashes: Option<ID2D1StrokeStyle>,
    paint: Option<Paint>,
}

type Make = unsafe extern "system" fn(i32, *const GUID, *const std::ffi::c_void, *mut *mut std::ffi::c_void) -> HRESULT;
type MakeWriter = unsafe extern "system" fn(i32, *const GUID, *mut *mut std::ffi::c_void) -> HRESULT;

/// Looked up by name, so that the meters themselves never load the drawing libraries.
unsafe fn entry(library: windows::core::PCWSTR, name: PCSTR) -> Option<unsafe extern "system" fn() -> isize> {
    GetProcAddress(LoadLibraryExW(library, None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok()?, name)
}

/// The part of a window that belongs to the graphs, from the left and right edge of the lines.
pub fn plot(width: f32) -> (f32, f32) {
    (LEFT, (width - RIGHT).max(LEFT + 10.0))
}

impl Chart {
    pub fn new() -> Option<Chart> {
        unsafe {
            let make: Make = std::mem::transmute(entry(w!("d2d1.dll"), s!("D2D1CreateFactory"))?);
            let make_writer: MakeWriter = std::mem::transmute(entry(w!("dwrite.dll"), s!("DWriteCreateFactory"))?);
            let mut raw = std::ptr::null_mut();
            make(0, &ID2D1Factory::IID, std::ptr::null(), &mut raw).ok().ok()?;
            let factory = ID2D1Factory::from_raw(raw);
            let mut raw = std::ptr::null_mut();
            make_writer(0, &IDWriteFactory::IID, &mut raw).ok().ok()?;
            let writer = IDWriteFactory::from_raw(raw);
            let font = |size: f32, weight| {
                let f = writer.CreateTextFormat(
                    w!("Segoe UI"),
                    None,
                    weight,
                    DWRITE_FONT_STYLE_NORMAL,
                    DWRITE_FONT_STRETCH_NORMAL,
                    size,
                    &HSTRING::from(lang::current().locale()),
                )?;
                f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
                f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
                windows::core::Result::Ok(f)
            };
            let text = font(12.0, DWRITE_FONT_WEIGHT_NORMAL).ok()?;
            let bold = font(13.0, DWRITE_FONT_WEIGHT_SEMI_BOLD).ok()?;
            let dots = writer.CreateEllipsisTrimmingSign(&text).ok()?;
            let trim = DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, ..Default::default() };
            text.SetTrimming(&trim, &dots).ok()?;
            let dashed = D2D1_STROKE_STYLE_PROPERTIES { dashStyle: D2D1_DASH_STYLE_DASH, ..Default::default() };
            let dashes = factory.CreateStrokeStyle(&dashed, None).ok();
            Some(Chart { factory, writer, text, bold, dashes, paint: None })
        }
    }

    unsafe fn ready(&mut self, window: HWND) -> Option<(f32, f32)> {
        let dpi = GetDpiForWindow(window).max(96) as f32;
        let mut r = RECT::default();
        GetClientRect(window, &mut r).ok()?;
        let size = D2D_SIZE_U { width: r.right.max(1) as u32, height: r.bottom.max(1) as u32 };
        if self.paint.is_none() {
            let of_target = D2D1_RENDER_TARGET_PROPERTIES { dpiX: dpi, dpiY: dpi, ..Default::default() };
            let of_window = D2D1_HWND_RENDER_TARGET_PROPERTIES { hwnd: window, pixelSize: size, ..Default::default() };
            let surface = self.factory.CreateHwndRenderTarget(&of_target, &of_window).ok()?;
            let target: ID2D1RenderTarget = surface.cast().ok()?;
            let brush = target.CreateSolidColorBrush(&color((0, 0, 0), 1.0), None).ok()?;
            self.paint = Some(Paint { surface: Some(surface), target, brush });
        }
        let paint = self.paint.as_ref()?;
        if let Some(surface) = paint.surface.as_ref().filter(|s| s.GetPixelSize() != size) {
            surface.Resize(&size).ok()?;
        }
        paint.target.SetDpi(dpi, dpi);
        Some((size.width as f32 * 96.0 / dpi, size.height as f32 * 96.0 / dpi))
    }

    /// Gives back what the graph shows at the pointer, in words.
    pub fn draw(&mut self, window: HWND, scene: &Scene) -> Option<String> {
        unsafe {
            let (w, h) = self.ready(window)?;
            let target = self.paint.as_ref()?.target.clone();
            target.BeginDraw();
            target.Clear(Some(&color(scene.palette.page, 1.0)));
            let words = self.scene(scene, w, h);
            if let Err(why) = target.EndDraw(None, None) {
                self.paint = None;
                if why.code() == D2DERR_RECREATE_TARGET {
                    let _ = windows::Win32::Graphics::Gdi::InvalidateRect(Some(window), None, false);
                }
            }
            words
        }
    }

    unsafe fn ink(&self, c: Rgb, alpha: f32) -> Option<(&ID2D1RenderTarget, &ID2D1SolidColorBrush)> {
        let paint = self.paint.as_ref()?;
        paint.brush.SetColor(&color(c, alpha));
        Some((&paint.target, &paint.brush))
    }

    unsafe fn rule(&self, a: (f32, f32), b: (f32, f32), c: Rgb, thick: f32) {
        if let Some((target, brush)) = self.ink(c, 1.0) {
            target.DrawLine(Vector2 { X: a.0, Y: a.1 }, Vector2 { X: b.0, Y: b.1 }, brush, thick, None);
        }
    }

    unsafe fn fill(&self, r: (f32, f32, f32, f32), c: Rgb, alpha: f32) {
        if let Some((target, brush)) = self.ink(c, alpha) {
            target.FillRectangle(&rect(r), brush);
        }
    }

    /// `side` is 0 for text that begins at the left, 1 for the middle and 2 for text that ends at the right.
    unsafe fn write(&self, text: &str, format: &IDWriteTextFormat, r: (f32, f32, f32, f32), side: usize, c: Rgb) {
        let sides = [DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_TRAILING];
        let _ = format.SetTextAlignment(sides[side]);
        if let Some((target, brush)) = self.ink(c, 1.0) {
            let wide: Vec<u16> = text.encode_utf16().collect();
            let options = D2D1_DRAW_TEXT_OPTIONS_CLIP;
            target.DrawText(&wide, format, &rect(r), brush, options, DWRITE_MEASURING_MODE_NATURAL);
        }
    }

    unsafe fn width(&self, text: &str, format: &IDWriteTextFormat) -> f32 {
        let wide: Vec<u16> = text.encode_utf16().collect();
        let mut size = DWRITE_TEXT_METRICS::default();
        let layout = self.writer.CreateTextLayout(&wide, format, 4000.0, 100.0);
        let _ = layout.and_then(|l| l.GetMetrics(&mut size));
        size.widthIncludingTrailingWhitespace
    }

    unsafe fn scene(&self, scene: &Scene, w: f32, h: f32) -> Option<String> {
        let p = &scene.palette;
        if let Some(message) = scene.message {
            // A message may be longer than the window is wide, above all in German or French.
            let _ = self.text.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP);
            self.write(message, &self.text, (20.0, 0.0, w - 20.0, h), 1, p.soft);
            let _ = self.text.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
            return Some(message.to_string());
        }
        let (left, right) = plot(w);
        let span = scene.span;
        let x_of = |t: f64| left + ((t - span.from) / span.long()) as f32 * (right - left);
        let range = range_text(span);
        self.write(&range, &self.bold, (left, 0.0, right, TOP_ROW), 0, p.ink);
        // How to pick a stretch, while nothing is picked; and with several computers ticked, that their lines can lie
        // on
        // top of one another. The note comes
        // first, and each is shown only where there is room beside the dates.
        let hint = tr("Shift and drag to pick a stretch, with Ctrl to add more. Esc clears.");
        let overlap = tr("Each computer has its own colour, and their lines can lie on top of one another.");
        let mut said: Vec<&str> = Vec::new();
        if scene.shelf.views.len() > 1 {
            said.push(overlap);
        }
        if scene.picked.is_empty() {
            said.push(hint);
        }
        let room = right - left - self.width(&range, &self.bold) - 40.0;
        while !said.is_empty() && self.width(&said.join("   "), &self.text) > room {
            said.pop();
        }
        if !said.is_empty() {
            self.write(&said.join("   "), &self.text, (left, 0.0, right, TOP_ROW), 2, p.soft);
        }

        let meters: Vec<usize> = (0..METERS.len()).filter(|m| scene.shown >> m & 1 == 1).collect();
        let bottom = h - AXIS;
        // The totals of what is picked go in a strip under the dates, in as many columns as fit.
        let summary = if scene.picked.is_empty() {
            Vec::new()
        } else {
            crate::summary::summary(scene.shelf, scene.picked, near(span, right - left), scene.unit, scene.shown)
        };
        // The first line, in bold, has a row of its own across the width, and wraps if it must; the others go in up
        // to three columns. The graphs keep room enough to be read: lines that do not fit are left to the
        // screen-reader text, which has them all.
        let wide = right - left;
        let (first, rest) = summary.split_first().map_or((None, &[][..]), |(f, r)| (Some(f), r));
        let first_rows = first.map_or(0, |f| ((self.width(f, &self.bold) / wide.max(1.0)).ceil() as usize).clamp(1, 3));
        let column = rest.iter().map(|l| self.width(l, &self.text)).fold(0.0, f32::max) + 28.0;
        let columns = ((wide / column) as usize).clamp(1, 3);
        let room = bottom - TOP_ROW - 8.0 - meters.len() as f32 * GRAPH_LEAST;
        let fit = ((room / 18.0).floor() as usize).saturating_sub(first_rows);
        let rows = rest.len().div_ceil(columns).min(fit);
        let shown = rows * columns;
        let top_row = TOP_ROW + if summary.is_empty() { 0.0 } else { (first_rows + rows) as f32 * 18.0 + 8.0 };
        if let Some(first) = first {
            let _ = self.bold.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP);
            self.write(first, &self.bold, (left, TOP_ROW, right, TOP_ROW + first_rows as f32 * 18.0), 0, p.ink);
            let _ = self.bold.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
            // Some totals left out for want of room: say how to see them, where there is room beside the first line.
            let more = tr("More totals fit in a taller window or with fewer graphs.");
            if shown < rest.len() && self.width(first, &self.bold) + self.width(more, &self.text) + 40.0 < wide {
                self.write(more, &self.text, (left, TOP_ROW, right, TOP_ROW + 18.0), 2, p.soft);
            }
        }
        for (i, line) in rest.iter().enumerate().take(shown) {
            let x = left + (i / rows.max(1)) as f32 * column;
            let y = TOP_ROW + (first_rows + i % rows.max(1)) as f32 * 18.0;
            self.write(line, &self.text, (x, y, (x + column).min(right), y + 18.0), 0, p.ink);
        }
        let tall = (bottom - top_row) / meters.len().max(1) as f32;
        let (kind, times) = marks(span, ((right - left) / 84.0) as usize, clock::offset);
        let mut said = Vec::new();
        let mut areas = Vec::new();
        for (i, meter) in meters.iter().enumerate() {
            let top = top_row + i as f32 * tall;
            let area = (left, top + HEAD, right, top + tall - UNDER);
            if area.3 - area.1 < 8.0 {
                continue;
            }
            self.fill(area, p.paper, 1.0);
            areas.push(area);
            for t in &times {
                let x = x_of(*t as f64).round() + 0.5;
                self.rule((x, area.1), (x, area.3), p.grid, 1.0);
            }
            said.push(self.meter(scene, *meter, area, &x_of));
            if let Some(at) = scene.cursor {
                let x = x_of(at).round() + 0.5;
                self.rule((x, area.1), (x, area.3), p.soft, 1.0);
            }
        }
        for t in &times {
            let text = match kind {
                Marks::Seconds => clock::time(*t, true),
                Marks::Times if (t + clock::offset(*t)) % DAY_SECONDS == 0 => clock::day(*t),
                Marks::Times => clock::time(*t, false),
                Marks::Days => clock::day(*t),
                Marks::Months => clock::month(*t),
            };
            let x = x_of(*t as f64);
            self.write(&text, &self.text, (x - 60.0, bottom, x + 60.0, h - 2.0), 1, p.soft);
        }
        self.picked(scene, &areas, &x_of);
        let mut when = range_text(span) + ". ";
        if let Some(at) = scene.cursor {
            let x = x_of(at).round() + 0.5;
            when = format!("{}, {}", clock::day_and_year(at as i64), clock::time(at as i64, true));
            let half = self.width(&when, &self.text) / 2.0 + 8.0;
            let middle = x.clamp(half, (w - half).max(half));
            self.fill((middle - half, bottom + 2.0, middle + half, h - 2.0), p.ink, 1.0);
            self.write(&when, &self.text, (middle - half, bottom + 2.0, middle + half, h - 2.0), 1, p.page);
            when.push_str(". ");
        }
        Some(when + &said.join(". ") + &summary.iter().map(|l| format!(". {l}")).collect::<String>())
    }

    /// Shades the picked stretches on every graph.
    unsafe fn picked(&self, scene: &Scene, areas: &[(f32, f32, f32, f32)], x_of: &dyn Fn(f64) -> f32) {
        let p = &scene.palette;
        for stretch in scene.picked {
            for area in areas {
                let (a, b) = (x_of(stretch.from).max(area.0), x_of(stretch.to).min(area.2));
                if b > a {
                    self.fill((a, area.1, b.max(a + 1.0), area.3), p.accent, 0.16);
                    self.rule((a, area.1), (a, area.3), p.accent, 1.0);
                    self.rule((b, area.1), (b, area.3), p.accent, 1.0);
                }
            }
        }
    }

    unsafe fn meter(
        &self,
        scene: &Scene,
        meter: usize,
        area: (f32, f32, f32, f32),
        x_of: &dyn Fn(f64) -> f32,
    ) -> String {
        let p = &scene.palette;
        let (left, top, right, bottom) = area;
        let unit = if scene.unit == Unit::Off { Unit::Celsius } else { scene.unit };
        let traces = traces(scene, meter);
        let all: Vec<_> = traces.iter().map(|t| points(t.view, scene.span, right - left, t.line)).collect();
        let shared = traces.iter().zip(&all).filter(|(t, _)| !t.line.alone);
        let highest = shared.flat_map(|(_, p)| p.iter().flatten()).map(|p| p.most).fold(0.0, f64::max);
        let scale = match meter {
            3 => Scale::Rate { most: (highest * 1.2).max(2_097_152.0) },
            4 => Scale::Heat { most: (highest + 5.0).max(100.0) },
            _ => Scale::Percent,
        };
        let y_of = |v: f64| bottom - 1.0 - scale.share(v) * (bottom - top - 3.0);
        // The lines on their own scale (the counts of processes, one for each computer) share it: from nothing to a
        // little above the highest of them in view, so that the computers' counts can be compared.
        let alone_most = traces.iter().zip(&all).filter(|(t, _)| t.line.alone).flat_map(|(_, p)| p.iter().flatten()).map(|p| p.most).fold(0.0, f64::max);
        let alone = {
            let most = alone_most.max(1.0) * 1.15;
            move |v: f64| bottom - 1.0 - (v / most).clamp(0.0, 1.0) as f32 * (bottom - top - 3.0)
        };
        let mut lowest = f32::INFINITY;
        for (v, text) in scale.ticks(unit) {
            let y = y_of(v).round() + 0.5;
            if lowest - y < 15.0 {
                continue;
            }
            lowest = y;
            self.rule((left, y), (right, y), p.grid, 1.0);
            self.write(&text, &self.text, (0.0, y - 9.0, left - 8.0, y + 9.0), 2, p.soft);
        }
        if meter == 3 && scene.shelf.views.len() == 1 {
            self.changes(scene, area, x_of);
        }
        if let Some((target, _)) = self.ink(p.ink, 1.0) {
            target.PushAxisAlignedClip(&rect(area), D2D1_ANTIALIAS_MODE_ALIASED);
            for (trace, pieces) in traces.iter().zip(&all) {
                for piece in pieces.iter().filter(|_| trace.shade) {
                    self.band(piece, trace.colour, x_of, &y_of);
                }
            }
            for (trace, pieces) in traces.iter().zip(&all).rev() {
                let y_of: &dyn Fn(f64) -> f32 = if trace.line.alone { &alone } else { &y_of };
                for piece in pieces {
                    self.curve(piece, trace.colour, trace.dashed, x_of, y_of);
                }
            }
            target.PopAxisAlignedClip();
        }
        // The lines on their own scale say what they are and how high their scale reaches, so they are not read against
        // the percentages at the side: in their colour for one computer, dashed and in the soft ink for several.
        if let Some(first) = traces.iter().find(|t| t.line.alone).filter(|_| alone_most > 0.0) {
            let text = fill("{0} processes", &[&format!("{alone_most:.0}")]);
            let wide = self.width(&text, &self.text);
            let x = right - 6.0 - wide;
            if x - 18.0 > left && bottom - top >= 34.0 {
                let mark = if scene.shelf.views.len() > 1 { p.soft } else { first.colour };
                if scene.shelf.views.len() > 1 {
                    for i in 0..2 {
                        let from = x - 16.0 + i as f32 * 7.0;
                        self.rule((from, top + 10.5), (from + 4.0, top + 10.5), mark, 2.0);
                    }
                } else {
                    self.rule((x - 16.0, top + 10.5), (x - 4.0, top + 10.5), mark, 2.0);
                }
                self.write(&text, &self.text, (x, top + 2.0, right - 6.0, top + 19.0), 0, p.soft);
            }
        }
        self.head(scene, meter, &traces, &all, unit, area)
    }

    /// A thin mark wherever another connection took over.
    unsafe fn changes(&self, scene: &Scene, area: (f32, f32, f32, f32), x_of: &dyn Fn(f64) -> f32) {
        let mut last: Option<&str> = None;
        let mut marks = Vec::new();
        let Some(view) = scene.shelf.views.first() else { return };
        for day in day_of(scene.span.from as i64)..=day_of(scene.span.to as i64) {
            let Some(notes) = view.notes.get(&day) else { continue };
            for note in notes.iter().filter(|n| n.about == About::Net) {
                let at = (day * DAY_SECONDS + note.row as i64 * STEP) as f64;
                let inside = (scene.span.from..=scene.span.to).contains(&at);
                if inside && last.is_some_and(|l| l != note.text) {
                    marks.push(x_of(at).round() + 0.5);
                }
                last = Some(&note.text);
            }
        }
        // Far out there can be more of them than a person could use.
        if marks.len() <= MOST_CHANGES {
            for x in marks {
                self.rule((x, area.1), (x, area.3), scene.palette.soft, 1.0);
            }
        }
    }

    unsafe fn shape(&self, points: &[(f32, f32)], filled: bool) -> Option<ID2D1PathGeometry> {
        let (first, rest) = points.split_first()?;
        let shape = self.factory.CreatePathGeometry().ok()?;
        let sink = shape.Open().ok()?;
        let (begin, end) = if filled {
            (D2D1_FIGURE_BEGIN_FILLED, D2D1_FIGURE_END_CLOSED)
        } else {
            (D2D1_FIGURE_BEGIN_HOLLOW, D2D1_FIGURE_END_OPEN)
        };
        sink.BeginFigure(Vector2 { X: first.0, Y: first.1 }, begin);
        for (x, y) in rest {
            sink.AddLine(Vector2 { X: *x, Y: *y });
        }
        sink.EndFigure(end);
        sink.Close().ok()?;
        Some(shape)
    }

    unsafe fn band(&self, piece: &[Point], c: Rgb, x_of: &dyn Fn(f64) -> f32, y_of: &dyn Fn(f64) -> f32) {
        let over = piece.iter().map(|p| (x_of(p.at), y_of(p.most)));
        let under = piece.iter().rev().map(|p| (x_of(p.at), y_of(p.mean)));
        let outline: Vec<_> = over.chain(under).collect();
        if let (Some(shape), Some((target, brush))) = (self.shape(&outline, true), self.ink(c, BAND)) {
            target.FillGeometry(&shape, brush, None);
        }
    }

    unsafe fn curve(&self, piece: &[Point], c: Rgb, dashed: bool, x_of: &dyn Fn(f64) -> f32, y_of: &dyn Fn(f64) -> f32) {
        let line: Vec<_> = piece.iter().map(|p| (x_of(p.at), y_of(p.mean))).collect();
        if let [(x, y)] = line[..] {
            self.fill((x - 1.0, y - 1.0, x + 1.0, y + 1.0), c, 1.0);
        } else if let (Some(shape), Some((target, brush))) = (self.shape(&line, false), self.ink(c, 1.0)) {
            let dashes = self.dashes.as_ref().filter(|_| dashed);
            target.DrawGeometry(&shape, brush, 1.6, dashes);
        }
    }

    /// The name of the meter, what it measured, and its values at the pointer or at the right edge. With several
    /// computers ticked each value is marked in its computer's colour and named, which makes the heading the legend.
    unsafe fn head(
        &self,
        scene: &Scene,
        meter: usize,
        traces: &[Trace],
        all: &[Vec<Vec<Point>>],
        unit: Unit,
        area: (f32, f32, f32, f32),
    ) -> String {
        let p = &scene.palette;
        let (left, right) = (area.0, area.2);
        let (top, under) = (area.1 - HEAD, area.1);
        let write = |column: usize, v: f64| match column {
            DOWN..=TOP => fmt_rate(v),
            CPU_HEAT | GPU_HEAT => unit.write(v).unwrap_or_default(),
            PROCESSES => format!("{v:.0}"),
            _ => format!("{v:.0}%"),
        };
        let many = scene.shelf.views.len() > 1;
        let each = scene.span.long() / (right - left) as f64;
        let row = if near(scene.span, right - left) { STEP } else { WIDE_STEP };
        // A mark for the line or the shade, the value and what it is; and whether it may be left out for want of room.
        let mut values: Vec<Mark> = Vec::new();
        for (trace, pieces) in traces.iter().zip(all) {
            let at = match scene.cursor {
                Some(at) => nearest(pieces, at, (each * 1.5).max(row as f64)),
                None => pieces.iter().flatten().rfind(|p| p.at <= scene.span.to).copied(),
            };
            let label = if many && !trace.dashed { view_name(trace.view) } else { tr(trace.line.label).to_string() };
            let Some(at) = at else {
                // With several computers, one with nothing here is still named, so the legend is whole.
                if many && !trace.dashed {
                    values.push(Mark { colour: trace.colour, shade: false, dashed: false, text: "–".into(), label, spare: false });
                }
                continue;
            };
            let text = write(trace.line.column, at.mean);
            values.push(Mark { colour: trace.colour, shade: false, dashed: trace.dashed, text, label, spare: trace.dashed });
            if trace.shade {
                let text = write(trace.line.column, at.most);
                values.push(Mark { colour: trace.colour, shade: true, dashed: false, text, label: tr("highest").into(), spare: true });
            }
        }
        let about_at = scene.cursor.unwrap_or(scene.span.to.min(crate::dates::now() as f64)) as i64;
        let latest = all.iter().flatten().flatten().map(|p| p.at).filter(|t| *t <= about_at as f64).fold(0.0, f64::max);
        let detail = about(meter).filter(|_| !many).and_then(|a| {
            let view = scene.shelf.views.first()?;
            let note = view.note(about_at, a).or_else(|| view.note(latest as i64, a))?;
            // The log keeps the connection's words in English; they are shown in the window's language.
            Some(if a == About::Net { lang::connection(note) } else { note.to_string() })
        });
        let detail = detail.as_deref();
        let title = tr(METERS[meter]);
        let words: Vec<String> = values.iter().filter(|v| v.text != "–").map(|v| format!("{} {}", v.label, v.text)).collect();
        let said = format!("{} {}: {}", title, detail.unwrap_or(""), words.join(", "));

        let name = self.width(title, &self.bold);
        let wide = |v: &Mark| 16.0 + self.width(&v.text, &self.bold) + 4.0 + self.width(&v.label, &self.text) + 14.0;
        let room = right - left - name - 20.0;
        if values.iter().map(wide).sum::<f32>() > room {
            values.retain(|v| !v.spare);
        }
        // Still too many: as many as fit, from the first; the screen-reader text has them all.
        let mut used = 0.0;
        values.retain(|v| {
            used += wide(v);
            used <= room
        });
        let mut x = right + 14.0 - values.iter().map(wide).sum::<f32>();
        self.write(title, &self.bold, (left, top, left + name + 4.0, under), 0, p.ink);
        if let Some(detail) = detail {
            self.write(detail, &self.text, (left + name + 10.0, top, x - 16.0, under), 0, p.soft);
        }
        let middle = (top + under) / 2.0;
        for value in &values {
            let c = value.colour;
            if value.shade {
                self.fill((x, middle - 4.0, x + 11.0, middle + 4.0), c, BAND + 0.1);
            } else if value.dashed {
                self.fill((x, middle - 1.0, x + 4.0, middle + 1.0), c, 1.0);
                self.fill((x + 7.0, middle - 1.0, x + 11.0, middle + 1.0), c, 1.0);
            } else {
                self.fill((x, middle - 1.0, x + 11.0, middle + 1.0), c, 1.0);
            }
            let after = x + 16.0 + self.width(&value.text, &self.bold);
            self.write(&value.text, &self.bold, (x + 16.0, top, after + 2.0, under), 0, p.ink);
            self.write(&value.label, &self.text, (after + 4.0, top, x + wide(value) - 10.0, under), 0, p.soft);
            x += wide(value);
        }
        said
    }
}

/// One value in a graph's heading.
struct Mark {
    colour: Rgb,
    shade: bool,
    dashed: bool,
    text: String,
    label: String,
    spare: bool,
}

/// One line drawn in a graph: whose, which, in what colour, and how.
struct Trace<'a> {
    view: &'a View,
    line: &'static Line,
    colour: Rgb,
    dashed: bool,
    shade: bool,
}

/// The lines of a graph: one computer's as before, or, with several ticked, each computer's in its own colour.
fn traces<'a>(scene: &Scene<'a>, meter: usize) -> Vec<Trace<'a>> {
    let p = &scene.palette;
    match &scene.shelf.views[..] {
        [one] => lines_of(meter)
            .iter()
            .map(|line| Trace { view: one, line, colour: p.series[line.color], dashed: false, shade: line.most.is_some() })
            .collect(),
        views => views
            .iter()
            .enumerate()
            .flat_map(|(i, view)| {
                lines_of_many(meter).iter().enumerate().map(move |(j, line)| Trace {
                    view,
                    line,
                    colour: computer_colour(p, i),
                    dashed: j > 0,
                    shade: false,
                })
            })
            .collect(),
    }
}

fn range_text(span: Span) -> String {
    let (from, to) = (span.from as i64, span.to as i64);
    let (first, last) = (clock::day_and_year(from), clock::day_and_year(to));
    let (start, end) = (clock::time(from, false), clock::time(to, false));
    if first == last {
        return fill("{0}, {1} to {2}", &[&first, &start, &end]);
    }
    if span.long() < 3.0 * DAY_SECONDS as f64 {
        return fill("{0}, {1} to {2}, {3}", &[&first, &start, &last, &end]);
    }
    fill("{0} to {1}", &[&first, &last])
}

fn color(c: Rgb, alpha: f32) -> D2D1_COLOR_F {
    let part = |v: u8| v as f32 / 255.0;
    D2D1_COLOR_F { r: part(c.0), g: part(c.1), b: part(c.2), a: alpha }
}

fn rect(r: (f32, f32, f32, f32)) -> D2D_RECT_F {
    D2D_RECT_F { left: r.0, top: r.1, right: r.2.max(r.0), bottom: r.3.max(r.1) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shelf::Sheet;
    use std::sync::Arc;

    fn shelf() -> View {
        let mut s = View::default();
        let rows = (0..ROWS).map(|i| {
            let mut r = OWN_EMPTY;
            r[CPU] = 20;
            r[CPU_MOST] = if i == 100 { 200 } else { 30 };
            (!(200..300).contains(&i)).then_some(r)
        });
        s.close.insert(0, Arc::new(Sheet::close(rows.collect())));
        s
    }

    #[test]
    fn a_short_peak_is_still_there_when_zoomed_out() {
        let span = Span { from: 0.0, to: 86_400.0 };
        let found = points(&shelf(), span, 400.0, &CPU_LINES[0]);
        assert_eq!(found.len(), 2, "a gap ends a piece");
        let all: Vec<_> = found.iter().flatten().collect();
        assert!(all.len() <= 402, "{}", all.len());
        assert_eq!(all.iter().filter(|p| p.most == 100.0).count(), 1);
        assert!(all.iter().all(|p| p.mean == 10.0));
        assert!(all.windows(2).all(|p| p[0].at < p[1].at));
    }

    #[test]
    fn close_in_every_row_is_a_point() {
        let span = Span { from: 1000.0, to: 1300.0 };
        let found = points(&shelf(), span, 400.0, &CPU_LINES[0]);
        let inside = found.iter().flatten().filter(|p| (1000.0..1300.0).contains(&p.at)).count();
        assert_eq!(inside, 30);
        let peak = nearest(&found, 1004.0, 10.0).unwrap();
        assert_eq!((peak.at, peak.most), (1005.0, 100.0));
        assert_eq!(nearest(&points(&shelf(), span, 400.0, &RAM_LINES[0]), 1004.0, 10.0), None);
    }

    #[test]
    fn computer_colours_stand_out() {
        for dark in [false, true] {
            let p = Palette::plain(dark);
            for c in MORE_COLOURS {
                let against = crate::look::contrast(c, p.paper);
                assert!(against >= 3.0, "{c:?} on {:?}: {against:.2}", p.paper);
            }
            let first: Vec<Rgb> = (0..10).map(|i| computer_colour(&p, i)).collect();
            assert!(first.iter().enumerate().all(|(i, c)| !first[..i].contains(c)), "ten colours, all different");
            assert_eq!(computer_colour(&p, 10), computer_colour(&p, 0));
        }
    }

    /// With several computers ticked, each graph draws each computer's lines in that computer's colour, the second
    /// dashed, and none of the shades or lines on their own scale; with one, the graphs are as before.
    #[test]
    fn each_ticked_computer_has_its_own_lines() {
        let mut shelf = Shelf::default();
        for who in [None, Some("nas".to_string()), Some("pi".to_string())] {
            shelf.views.push(View { who, ..shelf_view() });
        }
        let p = Palette::plain(false);
        let scene = |shelf| Scene { shelf, span: Span { from: 0.0, to: 1.0 }, shown: 31, cursor: None, unit: Unit::Celsius, palette: p, message: None, picked: &[] };
        let three = scene(&shelf);
        let net = traces(&three, 3);
        assert_eq!(net.len(), 6);
        assert_eq!(net.iter().map(|t| (t.colour, t.dashed, t.line.column)).collect::<Vec<_>>(), [
            (p.series[0], false, DOWN), (p.series[0], true, UP),
            (p.series[1], false, DOWN), (p.series[1], true, UP),
            (p.series[2], false, DOWN), (p.series[2], true, UP),
        ]);
        assert!(net.iter().all(|t| !t.shade && !t.line.alone));
        assert_eq!(traces(&three, 0).len(), 6, "each computer's processes are its dashed line");
        assert!(traces(&three, 0).iter().all(|t| t.dashed == (t.line.column == PROCESSES)));
        assert_eq!(view_name(&three.shelf.views[0]), "This computer");
        assert_eq!(view_name(&three.shelf.views[2]), "pi");
        let mut alone = Shelf::default();
        alone.views.push(shelf_view());
        let one = scene(&alone);
        assert_eq!(traces(&one, 0).iter().map(|t| (t.line.column, t.shade)).collect::<Vec<_>>(), [(CPU, true), (PROCESSES, false)]);
        assert_eq!(traces(&one, 3).len(), 3);
    }

    fn shelf_view() -> View {
        shelf()
    }

    #[test]
    fn scales_run_from_the_bottom_to_the_top() {
        for scale in [Scale::Percent, Scale::Rate { most: 1e9 }, Scale::Heat { most: 100.0 }] {
            let shares: Vec<f32> = scale.ticks(Unit::Celsius).iter().map(|t| scale.share(t.0)).collect();
            assert_eq!(shares[0], 0.0);
            assert!(shares.windows(2).all(|s| s[0] < s[1]) && shares.iter().all(|s| *s <= 1.0), "{shares:?}");
        }
    }

    /// PICTURE names the file, VIEW the hours to show, the width and the height, and DARK the colours. LOGS may name
    /// another log folder.
    #[test]
    #[ignore = "draws the log on this computer to a picture; run with --ignored"]
    fn log_picture() {
        use crate::shelf::{Loader, Wish};
        use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
        use windows::Win32::Graphics::Gdi::*;
        let view = std::env::var("VIEW").unwrap();
        let view: Vec<f64> = view.split(',').map(|v| v.parse().unwrap()).collect();
        let (w, h) = (view[1] as i32, view[2] as i32);
        let to = crate::dates::now() as f64 - view.get(3).unwrap_or(&0.0) * 3600.0;
        let span = Span { from: to - view[0] * 3600.0, to };
        let loader = Loader::start(std::env::var("LOGS").map(std::path::PathBuf::from).unwrap_or_else(|_| crate::log::folder().unwrap()), || {});
        let (from, until) = (day_of(span.from as i64), day_of(to as i64));
        // LOG_OTHER names other computers to show, split by commas; "-" is this one.
        let who = std::env::var("LOG_OTHER").map_or(vec![None], |o| o.split(',').map(|n| (n != "-").then(|| n.to_string())).collect());
        loader.wish(Wish { archive: true, from, to: until, close: near(span, w as f32), who });
        std::thread::sleep(std::time::Duration::from_secs(4));
        let mut palette = Palette::plain(std::env::var("DARK").is_ok());
        palette.accent = palette.series[0];
        unsafe {
            let mut chart = Chart::new().unwrap();
            let dc = CreateCompatibleDC(None);
            let head = BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            };
            let mut bits = std::ptr::null_mut();
            let info = BITMAPINFO { bmiHeader: head, ..Default::default() };
            let bitmap = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0).unwrap();
            SelectObject(dc, bitmap.into());
            let format = D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_IGNORE };
            let of_target = D2D1_RENDER_TARGET_PROPERTIES { pixelFormat: format, dpiX: 96.0, dpiY: 96.0, ..Default::default() };
            let surface = chart.factory.CreateDCRenderTarget(&of_target).unwrap();
            surface.BindDC(dc, &RECT { left: 0, top: 0, right: w, bottom: h }).unwrap();
            let target: ID2D1RenderTarget = surface.cast().unwrap();
            let brush = target.CreateSolidColorBrush(&color((0, 0, 0), 1.0), None).unwrap();
            chart.paint = Some(Paint { surface: None, target: target.clone(), brush });
            let shelf = loader.shelf();
            let cursor = view.get(4).map(|part| span.from + part * span.long());
            // Two more parts of the view, if given, pick a stretch between them.
            let picked: Vec<Span> = match (view.get(5), view.get(6)) {
                (Some(a), Some(b)) => vec![Span { from: span.from + a * span.long(), to: span.from + b * span.long() }],
                _ => Vec::new(),
            };
            let scene = Scene { shelf: &shelf, span, shown: 0b11111, cursor, unit: Unit::Celsius, palette, message: None, picked: &picked };
            target.BeginDraw();
            target.Clear(Some(&color(palette.page, 1.0)));
            let began = std::time::Instant::now();
            println!("{:?}", chart.scene(&scene, w as f32, h as f32));
            target.EndDraw(None, None).unwrap();
            println!("drawn in {:?}", began.elapsed());
            let _ = GdiFlush();
            let pixels = std::slice::from_raw_parts(bits as *const u32, (w * h) as usize);
            let mut file = format!("P6 {w} {h} 255\n").into_bytes();
            file.extend(pixels.iter().flat_map(|v| [(v >> 16) as u8, (v >> 8) as u8, *v as u8]));
            std::fs::write(std::env::var("PICTURE").unwrap(), file).unwrap();
        }
    }
}
