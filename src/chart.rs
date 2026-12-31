//! Draws the graphs with Windows' own drawing library, Direct2D.

use crate::clock;
use crate::dates::{day_of, DAY_SECONDS};
use crate::heat::Unit;
use crate::lang::{self, fill, tr};
use crate::look::{Palette, Rgb};
use crate::pack::*;
use crate::power::{From, Ways};
use crate::sample::fmt_rate;
use crate::shelf::{Shelf, View, WIDE_STEP};
use crate::span::{marks, Marks, Span};
use std::cell::Cell;
use windows::core::{s, w, Interface, GUID, HRESULT, HSTRING, PCSTR};
use windows::Win32::Foundation::{D2DERR_RECREATE_TARGET, HWND, RECT};
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::WindowsAndMessaging::GetClientRect;
use windows_numerics::Vector2;

pub const METERS: [&str; 6] = ["CPU", "RAM", "GPU", "Net", texts!("Temperature"), texts!("Power")];
const POWER: usize = 5;
/// In the power graph where there is nothing to draw.
const NO_WATTS: &str = texts!("There is no power reading here. The processor or a separate graphics card does not report its power, this is a virtual machine, or the log is from before version 1.2.0.");

const LEFT: f32 = 66.0;
const RIGHT: f32 = 16.0;
const TOP_ROW: f32 = 28.0;
const HEAD: f32 = 26.0;
const UNDER: f32 = 10.0;
/// A line of words under a graph's heading, and the least height that the graph keeps beside it.
const SAID: f32 = 17.0;
const SAID_BESIDE: f32 = 40.0;
const AXIS: f32 = 26.0;
/// The least height a graph keeps under its heading while stretches are picked.
const GRAPH_LEAST: f32 = HEAD + UNDER + 16.0;
/// What each graph takes with its heading where the window is too low for all of them and scrolls.
const GRAPH_SCROLLED: f32 = HEAD + UNDER + 40.0;
const BAND: f32 = 0.24;
const MOST_CHANGES: usize = 12;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Scale {
    Percent,
    Rate { most: f64 },
    Heat { most: f64 },
    Watts { most: f64 },
}

impl Scale {
    const COOLEST: f64 = 20.0;

    fn share(self, v: f64) -> f32 {
        let share = match self {
            Scale::Percent => v / 100.0,
            // Doubling after doubling, so that a trickle and a full line both show.
            Scale::Rate { most } => (1.0 + v / 1024.0).ln() / (1.0 + most / 1024.0).ln(),
            Scale::Heat { most } => (v - Scale::COOLEST) / (most - Scale::COOLEST),
            Scale::Watts { most } => v / most,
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
            Scale::Watts { most } => {
                // Two to five marks at 1, 2 or 5 of some size.
                let size = 10f64.powf((most / 2.0).log10().floor());
                let step = [5.0, 2.0, 1.0].into_iter().map(|s| s * size).find(|s| s * 2.0 <= most).unwrap_or(size);
                (0..=5).map(|i| i as f64 * step).filter(|v| *v <= most).map(|v| (v, format!("{v} W"))).collect()
            }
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
const POWER_LINES: [Line; 1] = [line(WATTS, None, 0, texts!("average"))];

fn lines_of(meter: usize) -> &'static [Line] {
    [&CPU_LINES[..], &RAM_LINES, &GPU_LINES, &NET_LINES, &HEAT_LINES, &POWER_LINES][meter]
}

/// With several computers ticked, each computer's lines in a graph: the first solid, a second dashed. The top speed and
/// the shades of highest values are left out, so that the computers can be told apart. Each computer's count of
/// processes is its dashed line in the CPU graph, all on one scale.
fn lines_of_many(meter: usize) -> &'static [Line] {
    [&CPU_LINES[..], &RAM_LINES, &GPU_LINES, &NET_LINES[..2], &HEAT_LINES, &POWER_LINES][meter]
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
    [Some(About::Cpu), Some(About::Ram), Some(About::Gpu), Some(About::Net), None, None][meter]
}

fn decode(column: usize, v: u8) -> f64 {
    match column {
        DOWN..=TOP => to_rate(v),
        CPU_HEAT | GPU_HEAT => v as f64,
        PROCESSES => to_count(v),
        WATTS => to_watts(v),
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

/// In which ways the watts of a stretch were made, for all the computers shown: a note holds until the next one, and each
/// day begins with one. It counts only where there are watts, since it holds on while there are none.
fn ways(shelf: &Shelf, span: Span) -> Ways {
    let mut ways = Ways::default();
    for view in &shelf.views {
        for day in day_of(span.from as i64)..=day_of(span.to as i64) {
            let (Some(notes), Some(sheet)) = (view.notes.get(&day), view.sheet(day, true)) else { continue };
            let start = (day * DAY_SECONDS) as f64;
            let power: Vec<&Note> = notes.iter().filter(|n| n.about == About::Power).collect();
            let at = |row: i64| start + (row * STEP) as f64;
            for (i, note) in power.iter().enumerate() {
                let until = power.get(i + 1).map_or(at(ROWS as i64), |n| at(n.row as i64)).min(span.to);
                let from = at(note.row as i64).max(span.from);
                let place = |at: f64| (at - start) / sheet.step as f64;
                let here = |i: usize| (place(from).floor() as usize..place(until).ceil() as usize).contains(&i);
                if from < until && sheet.rows.iter().enumerate().any(|(i, r)| r.is_some_and(|r| r[WATTS] != NONE) && here(i)) {
                    ways.add(From::from_word(&note.text));
                }
            }
        }
    }
    ways
}

/// Whether single rows, and not only five-minute averages, can be told apart.
pub fn near(span: Span, width: f32) -> bool {
    span.long() / (width.max(1.0) as f64) < WIDE_STEP as f64
}

fn nearest(pieces: &[Vec<Point>], at: f64, reach: f64) -> Option<Point> {
    let all = pieces.iter().flatten();
    all.min_by(|a, b| (a.at - at).abs().total_cmp(&(b.at - at).abs())).filter(|p| (p.at - at).abs() <= reach).copied()
}

/// The last reading in view, for a heading, which has no time beside it: none where it is from before a gap. The log and the
/// window are up to half a minute behind.
fn at_the_edge(pieces: &[Vec<Point>], to: f64, now: f64, reach: f64) -> Option<Point> {
    pieces.iter().flatten().rfind(|p| p.at <= to).filter(|p| to.min(now) - p.at <= reach.max(60.0)).copied()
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
    /// How far the graphs are scrolled down, where the window is too low for all of them.
    pub down: Cell<f32>,
    /// How high all of it was when it was last drawn, or nothing where the window had room for it.
    pub full: Cell<f32>,
}

type Make = unsafe extern "system" fn(i32, *const GUID, *const std::ffi::c_void, *mut *mut std::ffi::c_void) -> HRESULT;
type MakeWriter = unsafe extern "system" fn(i32, *const GUID, *mut *mut std::ffi::c_void) -> HRESULT;

/// Looked up by name, so that the meters themselves never load the drawing libraries.
unsafe fn entry(library: windows::core::PCWSTR, name: PCSTR) -> Option<unsafe extern "system" fn() -> isize> {
    GetProcAddress(LoadLibraryExW(library, None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok()?, name)
}

/// How much of the height each of the graphs gets below `top`, and how high all of it is. In a window without room for the
/// least of each, all of it is higher than the window, which then scrolls: no graph is ever left out.
fn share(h: f32, top: f32, graphs: usize) -> (f32, f32) {
    let n = graphs.max(1) as f32;
    let each = (h - AXIS - top) / n;
    // A hair less is a sum that was rounded.
    if each >= GRAPH_LEAST - 0.01 { (each, h) } else { (GRAPH_SCROLLED, top + n * GRAPH_SCROLLED + AXIS) }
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
            Some(Chart { factory, writer, text, bold, dashes, paint: None, down: Cell::new(0.0), full: Cell::new(0.0) })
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

    /// How wide the longest line of a text is that breaks its lines at `most`. A little is added, so that no line breaks
    /// anew when the text gets just this width.
    unsafe fn block(&self, text: &str, most: f32) -> f32 {
        let wide: Vec<u16> = text.encode_utf16().collect();
        let _ = self.text.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_LEADING);
        let mut size = DWRITE_TEXT_METRICS::default();
        let layout = self.writer.CreateTextLayout(&wide, &self.text, most.max(1.0), 100.0);
        match layout.and_then(|l| l.GetMetrics(&mut size)) {
            Ok(()) => (size.width.ceil() + 1.0).min(most),
            Err(_) => most,
        }
    }

    /// How high a text is that breaks its lines at `most`, as the format now has them broken.
    unsafe fn high(&self, text: &str, most: f32) -> f32 {
        let wide: Vec<u16> = text.encode_utf16().collect();
        let mut size = DWRITE_TEXT_METRICS::default();
        // Lines beyond the height asked for would not be counted.
        let layout = self.writer.CreateTextLayout(&wide, &self.text, most.max(1.0), 10_000.0);
        let _ = layout.and_then(|l| l.GetMetrics(&mut size));
        size.height.ceil()
    }

    /// Keeps how high all of it is, and gives how far it is scrolled down, which is never past its end.
    fn scrolled(&self, h: f32, full: f32) -> f32 {
        self.full.set(if full > h { full } else { 0.0 });
        self.down.set(self.down.get().min(full - h).max(0.0));
        self.down.get()
    }

    unsafe fn scene(&self, scene: &Scene, w: f32, h: f32) -> Option<String> {
        let p = &scene.palette;
        if let Some(message) = scene.message {
            // A message may be longer than the window is wide, above all in German or French.
            let _ = self.text.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP);
            let full = self.high(message, w - 40.0).max(h);
            let down = self.scrolled(h, full);
            let place = (20.0, -down, w - 20.0, full - down);
            // The numbers of steps stand under each other: several lines are one block, and the block is in the middle.
            if message.contains('\n') {
                let wide = self.block(message, place.2 - place.0);
                let from = (w - wide) / 2.0;
                self.write(message, &self.text, (from, place.1, from + wide, place.3), 0, p.soft);
            } else {
                self.write(message, &self.text, place, 1, p.soft);
            }
            let _ = self.text.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
            return Some(message.to_string());
        }
        let (left, right) = plot(w);
        let span = scene.span;
        let x_of = |t: f64| left + ((t - span.from) / span.long()) as f32 * (right - left);
        let range = range_text(span);
        let wide = right - left;
        // Days in view that could not be read are gaps like those of a computer that was off, so a line says so.
        let left_out = scene.shelf.left_out(day_of(span.from as i64), day_of(span.to as i64)).then(|| tr(crate::report::LEFT_OUT));
        let left_out_rows = left_out.map_or(0, |t| ((self.width(t, &self.text) / wide.max(1.0)).ceil() as usize).clamp(1, 3));
        let begin = TOP_ROW + if left_out_rows == 0 { 0.0 } else { left_out_rows as f32 * 18.0 + 6.0 };
        let meters: Vec<usize> = (0..METERS.len()).filter(|m| scene.shown >> m & 1 == 1).collect();
        let bottom = h - AXIS;
        let target = &self.paint.as_ref()?.target;
        // The totals of what is picked go in a strip under the dates, in as many columns as fit.
        let summary = if scene.picked.is_empty() {
            Vec::new()
        } else {
            crate::summary::summary(scene.shelf, scene.picked, near(span, right - left), scene.unit, scene.shown)
        };
        // The first line, in bold, has a row of its own across the width, and wraps if it must; the others go in up
        // to three columns. The graphs keep room enough to be read: lines that do not fit are left to the
        // screen-reader text, which has them all.
        let (first, rest) = summary.split_first().map_or((None, &[][..]), |(f, r)| (Some(f), r));
        let first_rows = first.map_or(0, |f| ((self.width(f, &self.bold) / wide.max(1.0)).ceil() as usize).clamp(1, 3));
        let column = rest.iter().map(|l| self.width(l, &self.text)).fold(0.0, f32::max) + 28.0;
        let columns = ((wide / column) as usize).clamp(1, 3);
        let room = bottom - begin - 8.0 - meters.len() as f32 * GRAPH_LEAST;
        let fit = ((room / 18.0).floor() as usize).saturating_sub(first_rows);
        let rows = rest.len().div_ceil(columns).min(fit);
        let shown = rows * columns;
        let top_row = begin + if summary.is_empty() { 0.0 } else { (first_rows + rows) as f32 * 18.0 + 8.0 };
        let (tall, full) = share(h, top_row, meters.len());
        let down = self.scrolled(h, full);
        let (first_row, begin, top_row) = (-down, begin - down, top_row - down);
        // Scrolled, the graphs go under the dates at the foot, which stay where they are.
        if full > h {
            target.PushAxisAlignedClip(&rect((0.0, 0.0, w, bottom)), D2D1_ANTIALIAS_MODE_ALIASED);
        }
        self.write(&range, &self.bold, (left, first_row, right, first_row + TOP_ROW), 0, p.ink);
        // How to pick a stretch, while nothing is picked; and with several computers ticked, that their lines can lie
        // on
        // top of one another. The note comes
        // first, and each is shown only where there is room beside the dates.
        let hint = tr("Hold Shift and drag to select a period, with Ctrl to add more. Esc clears it.");
        let overlap = tr("Each computer has its own colour, and the lines can overlap.");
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
            self.write(&said.join("   "), &self.text, (left, first_row, right, first_row + TOP_ROW), 2, p.soft);
        }

        if let Some(text) = left_out {
            let _ = self.text.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP);
            self.write(text, &self.text, (left, first_row + TOP_ROW, right, begin - 6.0), 0, p.ink);
            let _ = self.text.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
        }
        if let Some(first) = first {
            let _ = self.bold.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP);
            self.write(first, &self.bold, (left, begin, right, begin + first_rows as f32 * 18.0), 0, p.ink);
            let _ = self.bold.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
            // Some totals left out for want of room: say how to see them, where there is room beside the first line.
            let more = tr("To see more totals, make the window taller or show fewer graphs.");
            if shown < rest.len() && self.width(first, &self.bold) + self.width(more, &self.text) + 40.0 < wide {
                self.write(more, &self.text, (left, begin, right, begin + 18.0), 2, p.soft);
            }
        }
        for (i, line) in rest.iter().enumerate().take(shown) {
            let x = left + (i / rows.max(1)) as f32 * column;
            let y = begin + (first_rows + i % rows.max(1)) as f32 * 18.0;
            self.write(line, &self.text, (x, y, (x + column).min(right), y + 18.0), 0, p.ink);
        }
        let (kind, times) = marks(span, ((right - left) / 84.0) as usize, clock::offset);
        let mut said = Vec::new();
        let mut areas = Vec::new();
        for (i, meter) in meters.iter().enumerate() {
            let top = top_row + i as f32 * tall;
            // How the watts were made goes under the heading of the power, where the graph has room for it.
            let note = if *meter == POWER { ways(scene.shelf, span).sentence().map_or("", tr) } else { "" };
            let rows = ((self.width(note, &self.text) / wide.max(1.0)).ceil()).min(2.0);
            let said_rows = if note.is_empty() || tall - HEAD - UNDER - rows * SAID < SAID_BESIDE { 0.0 } else { rows };
            let area = (left, top + HEAD + said_rows * SAID, right, top + tall - UNDER);
            self.fill(area, p.paper, 1.0);
            areas.push(area);
            for t in &times {
                let x = x_of(*t as f64).round() + 0.5;
                self.rule((x, area.1), (x, area.3), p.grid, 1.0);
            }
            let mut words = self.meter(scene, *meter, area, top, &x_of);
            if said_rows > 0.0 {
                let _ = self.text.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP);
                self.write(note, &self.text, (left, top + HEAD - 3.0, right, area.1 - 3.0), 0, p.soft);
                let _ = self.text.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
            }
            if !note.is_empty() {
                words = words + ". " + note.trim_end_matches(['.', '\u{3002}']);
            }
            said.push(words);
            if let Some(at) = scene.cursor {
                let x = x_of(at).round() + 0.5;
                self.rule((x, area.1), (x, area.3), p.soft, 1.0);
            }
        }
        self.picked(scene, &areas, &x_of);
        if full > h {
            target.PopAxisAlignedClip();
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
        let mut when = range_text(span) + ". ";
        if let Some(at) = scene.cursor {
            let x = x_of(at).round() + 0.5;
            when = format!("{}, {}", clock::day_and_year(at as i64), clock::time(at as i64, true));
            let half = self.width(&when, &self.text) / 2.0 + 8.0;
            let middle = crate::within(x, half, w - half);
            self.fill((middle - half, bottom + 2.0, middle + half, h - 2.0), p.ink, 1.0);
            self.write(&when, &self.text, (middle - half, bottom + 2.0, middle + half, h - 2.0), 1, p.page);
            when.push_str(". ");
        }
        if let Some(text) = left_out {
            when = when + text + " ";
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
        head: f32,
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
            POWER => Scale::Watts { most: (highest * 1.15).max(10.0) },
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
        if meter == POWER && all.iter().all(Vec::is_empty) {
            let _ = self.text.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP);
            // In a graph too low for all of it, it begins at the top.
            let high = self.high(tr(NO_WATTS), right - left - 16.0);
            let under = if high > bottom - top { top + high } else { bottom };
            let clip = self.ink(p.soft, 1.0).filter(|_| under > bottom).map(|i| i.0);
            if let Some(target) = clip {
                target.PushAxisAlignedClip(&rect(area), D2D1_ANTIALIAS_MODE_ALIASED);
            }
            self.write(tr(NO_WATTS), &self.text, (left + 8.0, top, right - 8.0, under), 1, p.soft);
            if let Some(target) = clip {
                target.PopAxisAlignedClip();
            }
            let _ = self.text.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
        }
        self.head(scene, meter, &traces, &all, unit, (left, head, right, head + HEAD))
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
        let (left, top, right, under) = area;
        let write = |column: usize, v: f64| match column {
            DOWN..=TOP => fmt_rate(v),
            CPU_HEAT | GPU_HEAT => unit.write(v).unwrap_or_default(),
            PROCESSES => format!("{v:.0}"),
            WATTS => crate::power::watts(v),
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
                None => at_the_edge(pieces, scene.span.to, crate::dates::now() as f64, (each * 1.5).max(row as f64 * 3.0)),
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
        // The power's own words: what was used in all that is in view, as far as it was logged.
        let detail = detail.or_else(|| {
            let view = scene.shelf.views.first().filter(|_| meter == POWER && !many)?;
            let t = crate::summary::totals(view, &[scene.span], near(scene.span, right - left));
            let used = crate::power::energy(t.energy()?);
            // Another computer may have run on while this one did not log it.
            let away = || view.who.is_some().then(|| t.energy_of(scene.span.to.min(crate::dates::now() as f64) - scene.span.from)).flatten();
            Some(match t.energy_time().or_else(away) {
                Some(with) => fill("about {0} used in the {1} with a power reading", &[&used, &crate::summary::long(with)]),
                None => fill("about {0} used in the period shown", &[&used]),
            })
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
pub mod tests {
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

    /// The sentence under the power graph tells of what is in view, and of nothing that is not.
    #[test]
    fn the_power_graph_says_how_what_is_in_view_was_made() {
        let note = |row, text: &str| Note { row, about: About::Power, text: text.into() };
        let mut shelf = Shelf::default();
        shelf.views.push(View::default());
        let watts = |rows: &[std::ops::Range<usize>]| {
            let row = |i: usize| {
                let mut row = [NONE; OWN_COLUMNS];
                row[CPU] = 20;
                if rows.iter().any(|r| r.contains(&i)) {
                    row[WATTS] = from_watts(20.0);
                }
                row
            };
            std::sync::Arc::new(Sheet::close((0..ROWS).map(|i| Some(row(i))).collect()))
        };
        shelf.views[0].close.insert(0, watts(&[0..5500, 8000..8001]));
        shelf.views[0].notes.insert(0, vec![note(0, "chips"), note(4000, "whole"), note(5000, "chips")]);
        let of = |shelf: &Shelf, a: i64, b: i64| ways(shelf, Span { from: (a * STEP) as f64, to: (b * STEP) as f64 }).word();
        assert_eq!([of(&shelf, 0, 3000), of(&shelf, 4100, 4900), of(&shelf, 3000, 4100), of(&shelf, 0, 8000)], [Some("chips"), Some("whole"), Some("mixed"), Some("mixed")]);
        assert_eq!(of(&shelf, 9000, 9100), None);
        // Plugged in at 5500, or with a card that gives no figure, there are no watts, and nothing is said of how they were made.
        assert_eq!([of(&shelf, 5500, 8000), of(&shelf, 5500, 8001)], [None, Some("chips")]);
        // Nor on the next day, which begins with the last note again.
        shelf.views[0].close.insert(1, watts(&[]));
        shelf.views[0].notes.insert(1, vec![note(0, "chips")]);
        assert_eq!(of(&shelf, 8640, 9000), None);
        shelf.views.push(View { who: Some("pi".into()), ..View::default() });
        shelf.views[1].notes.insert(0, vec![note(0, "load")]);
        shelf.views[1].close.insert(0, watts(&[0..10]));
        assert_eq!(of(&shelf, 0, 3000), Some("mixed"));
    }

    /// Each of those sentences fits the two lines it gets, in every language and in the narrowest window. Measured in the
    /// window's own letters, which are a little larger than the graph's.
    #[test]
    fn how_the_watts_were_made_fits_two_lines() {
        use crate::lang::Lang;
        let wide = 420 - 16 - (LEFT + RIGHT) as i32;
        for language in Lang::ALL {
            let look = crate::look::Look::new_in(96, language);
            let line = unsafe { look.measure(false, "Ag", None).1 };
            for ways in (1..16).map(Ways) {
                let text = language.tr(ways.sentence().unwrap());
                let high = unsafe { look.measure(false, text, Some(wide)).1 };
                assert!(high <= 2 * line, "{language:?}: {} lines for {text}", high / line);
            }
        }
    }

    /// A computer that went quiet hours ago has no reading of now in the heading.
    #[test]
    fn a_heading_gives_no_old_reading() {
        let point = |at: f64| Point { at, mean: at, most: at };
        let pieces = vec![vec![point(100.0), point(110.0)], vec![point(5000.0)]];
        let at = |to: f64, now: f64, reach: f64| at_the_edge(&pieces, to, now, reach).map(|p| p.at);
        assert_eq!((at(5030.0, 9e9, 30.0), at(86_400.0, 5040.0, 30.0)), (Some(5000.0), Some(5000.0)), "the right edge can lie ahead of now");
        assert_eq!((at(86_400.0, 77_000.0, 30.0), at(4000.0, 9e9, 30.0)), (None, None));
        assert_eq!(at(5800.0, 9e9, 900.0), Some(5000.0), "far out a row stands for five minutes");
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
        for scale in [Scale::Percent, Scale::Rate { most: 1e9 }, Scale::Heat { most: 100.0 }, Scale::Watts { most: 10.0 }, Scale::Watts { most: 71.0 }, Scale::Watts { most: 2400.0 }] {
            let shares: Vec<f32> = scale.ticks(Unit::Celsius).iter().map(|t| scale.share(t.0)).collect();
            assert_eq!(shares[0], 0.0);
            assert!((2..=8).contains(&shares.len()), "{scale:?}");
            assert!(shares.windows(2).all(|s| s[0] < s[1]) && shares.iter().all(|s| *s <= 1.0), "{shares:?}");
        }
    }

    /// Draws into memory, on a sheet of that many dots at that many to the inch. Gives the dots, 0xRRGGBB each.
    pub fn drawn(w: i32, h: i32, dpi: u32, palette: &Palette, draw: impl FnOnce(&Chart, f32, f32)) -> Vec<u32> {
        use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
        use windows::Win32::Graphics::Gdi::*;
        unsafe {
            let mut chart = Chart::new().unwrap();
            let dc = CreateCompatibleDC(None);
            let head = BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, ..Default::default() };
            let mut bits = std::ptr::null_mut();
            let bitmap = CreateDIBSection(Some(dc), &BITMAPINFO { bmiHeader: head, ..Default::default() }, DIB_RGB_COLORS, &mut bits, None, 0).unwrap();
            let before = SelectObject(dc, bitmap.into());
            let format = D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_IGNORE };
            let of_target = D2D1_RENDER_TARGET_PROPERTIES { r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE, pixelFormat: format, dpiX: dpi as f32, dpiY: dpi as f32, ..Default::default() };
            let surface = chart.factory.CreateDCRenderTarget(&of_target).unwrap();
            surface.BindDC(dc, &RECT { left: 0, top: 0, right: w, bottom: h }).unwrap();
            let target: ID2D1RenderTarget = surface.cast().unwrap();
            let brush = target.CreateSolidColorBrush(&color((0, 0, 0), 1.0), None).unwrap();
            chart.paint = Some(Paint { surface: None, target: target.clone(), brush });
            target.BeginDraw();
            target.Clear(Some(&color(palette.page, 1.0)));
            draw(&chart, w as f32 * 96.0 / dpi as f32, h as f32 * 96.0 / dpi as f32);
            target.EndDraw(None, None).unwrap();
            let _ = GdiFlush();
            let dots = std::slice::from_raw_parts(bits as *const u32, (w * h) as usize).iter().map(|v| v & 0xffffff).collect();
            SelectObject(dc, before);
            let _ = (DeleteObject(bitmap.into()), DeleteDC(dc));
            dots
        }
    }

    /// The graphs that are ticked, of a log without a reading, scrolled down so far. Gives the dots, how far down that was and
    /// how high all of it is.
    fn graphs(shown: u8, (w, h): (i32, i32), dpi: u32, down: f32) -> (Vec<u32>, f32, f32) {
        let mut shelf = Shelf::default();
        shelf.views.push(View::default());
        let palette = Palette::plain(false);
        let scene = Scene { shelf: &shelf, span: Span { from: 0.0, to: 86_400.0 }, shown, cursor: None, unit: Unit::Celsius, palette, message: None, picked: &[] };
        let mut at = (0.0, 0.0);
        let dots = drawn(w, h, dpi, &palette, |chart, w, h| unsafe {
            chart.down.set(down);
            let said = chart.scene(&scene, w, h).unwrap();
            assert_eq!(METERS.iter().filter(|m| said.contains(&format!("{} :", tr(m)))).count(), shown.count_ones() as usize, "{said}");
            at = (chart.down.get(), if chart.full.get() > 0.0 { chart.full.get() } else { h });
        });
        (dots, at.0, at.1)
    }

    /// At every height and scale each ticked graph is there, at once or by scrolling, and high enough to be read; and wherever
    /// the graphs are scrolled to, something of them is in view.
    #[test]
    fn no_height_leaves_a_graph_out() {
        for graphs in 1..=6 {
            for h in 40..1200 {
                for top in [TOP_ROW, TOP_ROW + 24.0, TOP_ROW + 60.0, TOP_ROW + 122.0] {
                    let (each, full) = share(h as f32, top, graphs);
                    assert!(each - HEAD - UNDER > 15.9, "{graphs} graphs in {h}: {each} each");
                    assert!((top + graphs as f32 * each + AXIS - full).abs() < 0.1 && full >= h as f32);
                }
            }
        }
        let page = Palette::plain(false).page;
        let page = (page.0 as u32) << 16 | (page.1 as u32) << 8 | page.2 as u32;
        for dpi in [96u32, 120, 144, 192, 336] {
            let px = |v: f32| (v * dpi as f32 / 96.0).round() as usize;
            for (h, shown) in [(47, 63), (65, 63), (103, 63), (177, 63), (177, 1), (222, 63), (222, 15), (259, 63), (313, 63), (365, 63), (366, 63), (419, 63), (600, 63)] {
                let (w, h) = (px(404.0), px(h as f32));
                // The graphs' right edge, dot by dot from the top of all of it to its end: paper, or page between two graphs.
                let (mut column, mut down): (Vec<bool>, f32) = (Vec::new(), 0.0);
                loop {
                    let (dots, at, full) = graphs(shown, (w as i32, h as i32), dpi, down);
                    let part: Vec<bool> = (0..h - px(AXIS)).map(|y| dots[y * w + w - px(RIGHT) - 3] != page).collect();
                    let words = dots[..(h - px(AXIS)) * w].iter().any(|d| *d != page);
                    assert!(words, "nothing in view: {h} dots at {dpi}, {at} down");
                    let from = px(at).min(column.len());
                    column.truncate(from);
                    column.extend(part);
                    if at + h as f32 * 96.0 / dpi as f32 >= full - 0.5 {
                        break;
                    }
                    assert!(at >= down - 0.01);
                    // By whole dots, as the scroll bar goes.
                    down = (px(at) + h - px(AXIS) - px(8.0)) as f32 * 96.0 / dpi as f32;
                }
                // A line of a graph's grid can look like the page; what lies above each graph is far higher.
                let runs: Vec<usize> = column[px(TOP_ROW)..].split(|paper| *paper).map(<[bool]>::len).filter(|page| *page > px(20.0)).collect();
                assert!(column.iter().rev().take(px(20.0)).any(|paper| *paper), "the last one is drawn");
                assert_eq!(runs.len(), shown.count_ones() as usize, "{h} dots at {dpi}: {runs:?}");
            }
        }
    }

    /// Scrolled past the end, or in a window that was made higher, the graphs end at the dates; a message that is longer than the
    /// window scrolls as well.
    #[test]
    fn scrolling_ends_with_the_last_graph() {
        let (_, at, full) = graphs(63, (404, 177), 96, 9e9);
        assert_eq!((at, full), (full - 177.0, TOP_ROW + 6.0 * GRAPH_SCROLLED + AXIS));
        assert_eq!(graphs(63, (404, 400), 96, 9e9).1, 0.0);
        let (shelf, palette) = (Shelf::default(), Palette::plain(false));
        let text = "Some words. ".repeat(60);
        let scene = Scene { shelf: &shelf, span: Span { from: 0.0, to: 1.0 }, shown: 63, cursor: None, unit: Unit::Celsius, palette, message: Some(&text), picked: &[] };
        drawn(404, 60, 96, &palette, |chart, w, h| unsafe {
            chart.scene(&scene, w, h);
            assert!(chart.full.get() > 150.0 && chart.down.get() == 0.0, "{} high", chart.full.get());
        });
    }

    /// In the lowest power graph there still are words where there are no readings.
    #[test]
    fn the_lowest_power_graph_says_why_it_is_empty() {
        let (dots, _, full) = graphs(63, (700, 366), 96, 0.0);
        assert_eq!(full, 366.0, "all in view, each as low as it gets");
        let ink = |y: usize| dots[y * 700 + 80..y * 700 + 680].iter().filter(|d| (**d & 255) < 150).count();
        let top = (TOP_ROW + 5.0 * GRAPH_LEAST + HEAD) as usize;
        assert!((top..top + 16).map(ink).sum::<usize>() > 200);
    }

    /// What stands in place of the graphs, as `drawn` gives it.
    fn message(text: &str, w: i32, h: i32, dpi: u32) -> Vec<u32> {
        let (shelf, palette) = (Shelf::default(), Palette::plain(false));
        let scene = Scene { shelf: &shelf, span: Span { from: 0.0, to: 1.0 }, shown: 31, cursor: None, unit: Unit::Celsius, palette, message: Some(text), picked: &[] };
        drawn(w, h, dpi, &palette, |chart, w, h| unsafe {
            assert_eq!(chart.scene(&scene, w, h).as_deref(), Some(text));
        })
    }

    /// Where the ink of each line of a picture begins and ends, from the top.
    fn lines(dots: &[u32], w: i32) -> Vec<(i32, i32)> {
        // The edge of a place between two dots changes the paper by a shade that nobody sees; ink is darker by far.
        let ink = |d: &u32| (*d & 255) + 24 < (dots[0] & 255);
        let mut all: Vec<Option<(i32, i32)>> = vec![None];
        for row in dots.chunks(w as usize) {
            let here = row.iter().position(ink).map(|first| (first as i32, row.iter().rposition(ink).unwrap() as i32));
            match (here, all.last_mut().unwrap()) {
                (Some(i), Some(line)) => *line = (line.0.min(i.0), line.1.max(i.1)),
                (Some(i), last) => *last = Some(i),
                (None, Some(_)) => all.push(None),
                (None, None) => {}
            }
        }
        all.into_iter().flatten().collect()
    }

    /// The numbered lines for a log that was never started begin under each other, and the block is in the middle, in every
    /// language, from 100 to 200 percent, in a wide window and in the narrowest, where a longer text may break its lines. A
    /// message of one line is drawn in the middle, as it always was.
    #[test]
    fn the_steps_of_an_empty_log_begin_under_each_other() {
        use crate::lang::{self, Lang};
        for language in Lang::ALL {
            lang::kept::WINDOWS.set(Some(language));
            lang::reload();
            let steps = crate::viewer::empty_log();
            assert_eq!(steps.lines().filter(|l| l.starts_with(|c: char| c.is_ascii_digit())).count(), 3, "{language:?}");
            for dpi in [96, 120, 144, 168, 192] {
                let px = |v: i32| v * dpi as i32 / 96;
                for (wide, narrowest) in [(700, false), (404, true)] {
                    let (w, h) = (px(wide), px(160));
                    let found = lines(&message(steps, w, h, dpi), w);
                    let at = format!("{language:?}, {dpi} to the inch, {wide} wide: {found:?}");
                    // The empty line has no ink. A dot over a letter can stand apart from it, so there may be more.
                    assert!(found.len() >= 4, "{at}");
                    let (left, right) = (found.iter().map(|l| l.0).min().unwrap(), found.iter().map(|l| l.1).max().unwrap());
                    assert!(left >= px(20) - 1 && right <= w - px(20) + 1, "{at}");
                    if !narrowest {
                        assert_eq!(found.len(), 4, "{at}");
                        assert!(found.iter().all(|l| l.0 - left <= px(3)), "{at}");
                    }
                    // A Chinese or Japanese full stop has half a letter of empty room after it.
                    assert!((left + right - w).abs() <= px(14), "not in the middle: {at}");
                }
            }
            let one = lang::tr("Reading the log.");
            let (w, h) = (700, 100);
            let p = Palette::plain(false);
            let before = drawn(w, h, 96, &p, |chart, w, h| unsafe { chart.write(one, &chart.text, (20.0, 0.0, w - 20.0, h), 1, p.soft) });
            assert!(message(one, w, h, 96) == before, "{language:?}");
        }
    }

    /// The same text to be looked at, one language above the other, drawn in memory only: no window is made.
    /// EMPTY_LOG_PICTURE names the .ppm file, EMPTY_LOG_WIDE the width at 100 percent, HUD_PICTURE_DPI the scale.
    #[test]
    #[ignore = "writes a picture of the message for a log that was never started; set EMPTY_LOG_PICTURE"]
    fn empty_log_picture() {
        use crate::lang::{self, Lang};
        let number = |name: &str| std::env::var(name).ok().and_then(|v| v.parse::<u32>().ok());
        let dpi = number("HUD_PICTURE_DPI").unwrap_or(96);
        let px = |v: u32| (v * dpi / 96) as i32;
        let (w, h) = (px(number("EMPTY_LOG_WIDE").unwrap_or(1104)), px(200));
        let mut file = format!("P6 {w} {} 255\n", h * Lang::ALL.len() as i32).into_bytes();
        for language in Lang::ALL {
            lang::kept::WINDOWS.set(Some(language));
            lang::reload();
            file.extend(message(crate::viewer::empty_log(), w, h, dpi).iter().flat_map(|v| [(v >> 16) as u8, (v >> 8) as u8, *v as u8]));
        }
        std::fs::write(std::env::var("EMPTY_LOG_PICTURE").unwrap(), file).unwrap();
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
        let loader = Loader::start(|| std::env::var("LOGS").map_or_else(|_| crate::log::places().unwrap(), |l| crate::log::Places::only(l.into())), || {});
        let (from, until) = (day_of(span.from as i64), day_of(to as i64));
        // LOG_OTHER names other computers to show, split by commas; "-" is this one.
        let who = std::env::var("LOG_OTHER").map_or(vec![None], |o| o.split(',').map(|n| (n != "-").then(|| n.to_string())).collect());
        loader.wish(Wish { from, to: until, close: near(span, w as f32), who });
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
            let scene = Scene { shelf: &shelf, span, shown: 0b111111, cursor, unit: Unit::Celsius, palette, message: None, picked: &picked };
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
