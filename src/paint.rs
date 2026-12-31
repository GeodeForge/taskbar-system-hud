use crate::place::{cells, computer, kind, name, tiles, Gap, Layout, Modules, Want, CPU, GPU, LABEL, MINI_BLOCK, NET, RAM, TILE_PAD};
use crate::lang::{fill, tr};
use crate::sample::{fmt_rate, Memory, Track};
use windows::core::w;
use windows::Win32::Foundation::{COLORREF, HWND, POINT, SIZE};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::WindowsAndMessaging::{
    SystemParametersInfoW, UpdateLayeredWindow, SPI_GETCLIENTAREAANIMATION, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, ULW_ALPHA,
};

/// A temperature this close to its limit (about 84°C of 95) pulses: slowly, once every two seconds, deepening toward
/// the
/// text's own colour and back, so that it is noticed without nagging and never reads worse than it
/// does still. It stays still when Windows' "Animation effects" are off.
pub const PULSE: f64 = 0.8;
const PULSE_SECONDS: f32 = 2.0;
const PULSE_DEPTH: f32 = 0.35;

pub fn animations_on() -> bool {
    // A test's picture can show what is drawn where they are off, with Windows' own setting left alone.
    #[cfg(test)]
    if std::env::var_os("HUD_STILL").is_some() {
        return false;
    }
    let mut on = windows::core::BOOL(1);
    let asked = unsafe {
        SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, Some(&mut on as *mut _ as *mut _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0))
    };
    asked.is_err() || on.as_bool()
}

/// How far the pulse has moved the colour now, from 0 to PULSE_DEPTH.
fn pulse_now() -> f32 {
    static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    let t = START.get_or_init(std::time::Instant::now).elapsed().as_secs_f32();
    PULSE_DEPTH * (1.0 - (t / PULSE_SECONDS * std::f32::consts::TAU).cos()) / 2.0
}

/// The colour moved toward the ink, away from the taskbar's own colour, by `part`, so its contrast only grows.
fn deepen(color: Rgb, light: bool, part: f32) -> Rgb {
    let ink: Rgb = if light { (0, 0, 0) } else { (0xff, 0xff, 0xff) };
    let mix = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * part).round() as u8;
    (mix(color.0, ink.0), mix(color.1, ink.1), mix(color.2, ink.2))
}

pub type Rgb = (u8, u8, u8);

/// One computer's figures: this one's, or another's read from what it shares.
#[derive(Clone, Default)]
pub struct Computer {
    pub cpu: Track,
    pub ram: Track,
    pub gpu: Track,
    /// Download and upload together, which sets the Net graph's scale, and each alone, which it draws.
    pub net: Track,
    pub down: Track,
    pub up: Track,
    pub ram_detail: Option<Memory>,
    pub gpu_detail: Option<Memory>,
    /// The graphics are built into the processor (see sample::Graphics).
    pub gpu_built_in: bool,
    pub net_detail: Option<(f64, f64)>,
    /// Another computer's top download speed, if it shares one; this computer's own is Readings::net_top.
    pub net_top: Option<f64>,
    /// The temperatures as written, and how warm they are (heat::warmth).
    pub cpu_heat: Option<(String, f64)>,
    pub gpu_heat: Option<(String, f64)>,
    /// The processor's and the graphics chip's in degrees Celsius, while temperatures are shown.
    pub celsius: [Option<f64>; 2],
    /// Another computer's name, as it gives it.
    pub host: Option<String>,
    /// The address it is listed at in Settings.
    pub address: String,
    /// Its drives' space and its disks' health (drives.rs).
    pub drives: crate::drives::Drives,
    /// Uptime, disk activity, waiting updates and containers (more.rs).
    pub more: crate::more::More,
    /// What the triangle on its mini bars stands for, in words; empty when nothing needs a look (alert.rs).
    pub trouble: Vec<String>,
    /// Its lines in the panel: all that needs a look, seen or not, but for what the person dismissed (dismiss.rs).
    pub warnings: Vec<crate::dismiss::Warning>,
    /// What is wrong with its disks, RAIDs, containers and battery and is not among those, because the person does not want
    /// to be warned of it or has dismissed it. It stands with the plain readings.
    pub unwarned: Vec<crate::dismiss::Warning>,
}

impl Computer {
    /// What another computer is called: the name it gives, or, until it has answered, the address it is listed at, so
    /// that two computers not answering can be told apart.
    pub fn label(&self) -> String {
        match (&self.host, self.address.trim()) {
            (Some(host), _) if !host.is_empty() => host.clone(),
            (_, "") => tr("Other").into(),
            (_, address) => address.to_string(),
        }
    }
}

/// A name cut to a number of characters, with an ellipsis when it was longer.
pub fn cut(name: &str, most: usize) -> String {
    if name.chars().count() <= most {
        name.to_string()
    } else {
        name.chars().take(most - 1).chain(['\u{2026}']).collect()
    }
}

#[derive(Clone)]
pub struct Readings {
    /// This computer, then each other computer in its place in Settings.
    pub computers: Vec<Computer>,
    pub net_top: Option<f64>,
    pub processes: Option<u32>,
    pub light: bool,
    pub gaps: Vec<Gap>,
    /// Where on the taskbar the meters go, as chosen in Settings.
    pub spot: crate::place::Spot,
    pub modules: Modules,
    /// The meters that keep room for a temperature after the name (see place::Want).
    pub warm: u128,
    pub graphs: bool,
    /// The meters of the computers marked "small" in Settings.
    pub small: u128,
    /// The meters of the computers shown as mini bars.
    pub mini: u128,
    /// Every meter the panel shows: this computer's and every listed computer's, those marked "panel only" too.
    pub everyone: Modules,
    pub seq: u64,
    pub at: Option<std::time::Instant>,
}

impl Default for Readings {
    fn default() -> Self {
        Readings {
            computers: vec![Computer::default(); 1 + crate::pack::OTHERS],
            net_top: None,
            processes: None,
            light: false,
            gaps: Vec::new(),
            spot: crate::place::Spot::default(),
            modules: Modules::default(),
            warm: 0,
            graphs: true,
            small: 0,
            mini: 0,
            everyone: Modules::default(),
            seq: 0,
            at: None,
        }
    }
}

impl Readings {
    pub fn of(&self, m: usize) -> &Computer {
        &self.computers[computer(m)]
    }

    pub fn heat(&self, m: usize) -> Option<&(String, f64)> {
        let c = self.of(m);
        match kind(m) {
            CPU => c.cpu_heat.as_ref(),
            GPU => c.gpu_heat.as_ref(),
            _ => None,
        }
    }

    fn track(&self, m: usize) -> &Track {
        let c = self.of(m);
        match kind(m) {
            CPU => &c.cpu,
            RAM => &c.ram,
            GPU => &c.gpu,
            _ => &c.net,
        }
    }
}

/// Where one line of meters is drawn on the canvas, in pixels: its left edge, its top and its height.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Band {
    pub x: i32,
    pub y: i32,
    pub h: i32,
}

/// One line of meters: what it shows, how, and where.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Line {
    pub want: Want,
    pub layout: Layout,
    pub band: Band,
    /// Mini bars alone, as high as a graph: no name under them and no triangle, for the panel, which has both elsewhere.
    pub bare: bool,
}

const GRAPH_HEIGHT: i32 = 28;
/// How strongly the panel behind a graph covers the taskbar, and the shade of the highest seconds, as in the log
/// window.
const PANEL: f32 = 0.85;
const SHADE: f32 = 0.24;

#[derive(Clone, Copy)]
enum Scale {
    Percent,
    Rate { most: f64, top: Option<f64> },
}

impl Scale {
    fn share(&self, v: f64) -> f64 {
        let share = match self {
            Scale::Percent => v / 100.0,
            Scale::Rate { most, .. } => (1.0 + v / 1024.0).ln() / (1.0 + most / 1024.0).ln(),
        };
        share.clamp(0.0, 1.0)
    }
}

fn green(light: bool) -> Rgb {
    if light {
        (0x1b, 0x7a, 0x55)
    } else {
        (0x8f, 0xde, 0xc2)
    }
}

/// The grey of a bar's empty part and how strongly it is laid on: one for the tray icon and the mini bars.
pub fn bar_grey(light: bool) -> (Rgb, f32) {
    (if light { (0, 0, 0) } else { (0x47, 0x47, 0x47) }, 0.28)
}

/// Blue when cool, green for the lower half of normal heat, bronze for the upper half, red at the limit, blended
/// between (see heat::warmth).
pub fn heat_color_of(warmth: f64, light: bool) -> Rgb {
    heat_color(warmth, light)
}

/// RAM's mini bar: a bronze browner than the one of a warm chip and than the upload's orange.
fn ram_bronze(light: bool) -> Rgb {
    if light {
        (0x94, 0x62, 0x30)
    } else {
        (0xb8, 0x83, 0x48)
    }
}

fn heat_color(warmth: f64, light: bool) -> Rgb {
    use crate::heat::{BRONZE, GREEN};
    let (blue, bronze, red): (Rgb, Rgb, Rgb) = if light {
        ((0x1a, 0x5f, 0xb4), (0x8a, 0x5a, 0x12), (0xc2, 0x1f, 0x2d))
    } else {
        ((0x7c, 0xb8, 0xff), (0xe0, 0xa2, 0x4e), (0xff, 0x6b, 0x66))
    };
    let (from, to, part) = if warmth < GREEN {
        (blue, green(light), warmth / GREEN)
    } else if warmth < BRONZE {
        (green(light), bronze, (warmth - GREEN) / (BRONZE - GREEN))
    } else {
        (bronze, red, (warmth - BRONZE) / (1.0 - BRONZE))
    };
    let mix = |a: u8, b: u8| (a as f64 + (b as f64 - a as f64) * part).round() as u8;
    (mix(from.0, to.0), mix(from.1, to.1), mix(from.2, to.2))
}

struct Canvas {
    dc: HDC,
    bitmap: HBITMAP,
    old: HGDIOBJ,
    bits: *mut u32,
    w: i32,
    h: i32,
}

impl Canvas {
    unsafe fn new(w: i32, h: i32) -> Option<Canvas> {
        let dc = CreateCompatibleDC(None);
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits = std::ptr::null_mut();
        let Ok(bitmap) = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0) else {
            let _ = DeleteDC(dc);
            return None;
        };
        let old = SelectObject(dc, bitmap.into());
        Some(Canvas { dc, bitmap, old, bits: bits as *mut u32, w, h })
    }

    fn pixels(&mut self) -> &mut [u32] {
        unsafe { std::slice::from_raw_parts_mut(self.bits, (self.w * self.h) as usize) }
    }
}

impl Drop for Canvas {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.old);
            let _ = DeleteObject(self.bitmap.into());
            let _ = DeleteDC(self.dc);
        }
    }
}

fn blend(dst: &mut u32, (r, g, b): Rgb, alpha: f32) {
    let a = alpha.clamp(0.0, 1.0);
    if a <= 0.0 {
        return;
    }
    let before = *dst;
    let mix = |shift: u32, src: f32| {
        let d = ((before >> shift) & 255) as f32;
        ((src * a + d * (1.0 - a)).round() as u32) << shift
    };
    *dst = mix(24, 255.0) | mix(16, r as f32) | mix(8, g as f32) | mix(0, b as f32);
}

pub struct Painter {
    out: Canvas,
    mask: Canvas,
    pub bold: HFONT,
    pub small: HFONT,
    /// For the names under mini bars.
    tiny: HFONT,
    scale: f32,
    still: Vec<u32>,
}

impl Painter {
    pub unsafe fn new(w: i32, h: i32, scale: f32) -> Option<Painter> {
        let font = |px: f32, weight: i32| {
            CreateFontW(
                -(px * scale).round() as i32,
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
                ANTIALIASED_QUALITY,
                0,
                w!("Segoe UI"),
            )
        };
        let out = Canvas::new(w, h)?;
        let mask = Canvas::new(w, h)?;
        SetBkMode(mask.dc, TRANSPARENT);
        SetTextColor(mask.dc, COLORREF(0x00ff_ffff));
        Some(Painter { out, mask, bold: font(12.0, 600), small: font(12.0, 400), tiny: font(11.0, 400), scale, still: Vec::new() })
    }

    pub fn size(&self) -> (i32, i32) {
        (self.out.w, self.out.h)
    }

    pub fn px(&self, v: i32) -> i32 {
        (v as f32 * self.scale).round() as i32
    }

    pub fn text(&mut self, s: &str, x: i32, y: i32, right: Option<i32>, font: HFONT, color: Rgb) -> i32 {
        let wide: Vec<u16> = s.encode_utf16().collect();
        self.mask.pixels().fill(0);
        let mut size = SIZE::default();
        let x = unsafe {
            let old = SelectObject(self.mask.dc, font.into());
            let _ = GetTextExtentPoint32W(self.mask.dc, &wide, &mut size);
            let x = right.map_or(x, |r| r - size.cx);
            let _ = TextOutW(self.mask.dc, x, y, &wide);
            SelectObject(self.mask.dc, old);
            let _ = GdiFlush();
            x
        };
        let (w, h) = (self.out.w, self.out.h);
        for yy in y.max(0)..(y + size.cy).min(h) {
            for xx in (x - 2).max(0)..(x + size.cx + 2).min(w) {
                let i = (yy * w + xx) as usize;
                let cover = ((self.mask.pixels()[i] >> 8) & 255) as f32 / 255.0;
                blend(&mut self.out.pixels()[i], color, cover);
            }
        }
        x + size.cx
    }

    /// The text cut with a mark to fit a width. Halved and not shortened letter by letter, since each try is measured
    /// and the text can come from another computer.
    pub fn fit(&self, text: &str, font: HFONT, room: i32) -> String {
        if self.text_width(text, font) <= room {
            return text.to_string();
        }
        let (mut fits, mut over) = (1, text.chars().count());
        while over - fits > 1 {
            let middle = (fits + over) / 2;
            if self.text_width(&cut(text, middle), font) <= room {
                fits = middle;
            } else {
                over = middle;
            }
        }
        cut(text, fits)
    }

    /// How wide the words are in a font, in pixels.
    pub fn text_width(&self, s: &str, font: HFONT) -> i32 {
        let wide: Vec<u16> = s.encode_utf16().collect();
        let mut size = SIZE::default();
        unsafe {
            let old = SelectObject(self.mask.dc, font.into());
            let _ = GetTextExtentPoint32W(self.mask.dc, &wide, &mut size);
            SelectObject(self.mask.dc, old);
        }
        size.cx
    }

    /// One pixel, blended in.
    pub fn dot(&mut self, x: i32, y: i32, color: Rgb, alpha: f32) {
        if (0..self.out.w).contains(&x) && (0..self.out.h).contains(&y) {
            let w = self.out.w;
            blend(&mut self.out.pixels()[(y * w + x) as usize], color, alpha);
        }
    }

    pub fn hline(&mut self, x0: i32, x1: i32, y: i32, color: Rgb, alpha: f32) {
        let w = self.out.w;
        if y < 0 || y >= self.out.h {
            return;
        }
        for x in x0.max(0)..x1.min(w) {
            blend(&mut self.out.pixels()[(y * w + x) as usize], color, alpha);
        }
    }

    /// A graph in the log window's style: a soft panel, each track's average as a line in its colour with the
    /// highest second of each point as a light shade above it, and the top speed as a dotted line.
    fn graph(&mut self, lines: &[(&Track, Rgb)], area: (i32, i32, i32, i32), scale: Scale, light: bool, glide: f32, seq: u64) {
        let (x, y, w, h) = area;
        let palette = crate::look::Palette::plain(!light);
        let y_of = |v: f64| y as f32 + 1.0 + (1.0 - scale.share(v) as f32) * (h - 3) as f32;
        let (cw, ch) = (self.out.w, self.out.h);
        for yy in y.max(0)..(y + h).min(ch) {
            for xx in x.max(0)..(x + w).min(cw) {
                blend(&mut self.out.pixels()[(yy * cw + xx) as usize], palette.paper, PANEL);
            }
        }
        // The top speed is dotted, so it is told from the lines by more than its colour.
        if let Scale::Rate { top: Some(top), .. } = scale {
            let at = y_of(top).round() as i32;
            let dot = (2.0 * self.scale).round().max(2.0) as i32;
            for from in (x..x + w).step_by((dot * 2) as usize) {
                self.hline(from, (from + dot).min(x + w), at, palette.series[2], 0.9);
            }
        }
        for (track, color) in lines {
            let points = self.points(track, x, w, &y_of, glide, seq);
            self.shade(&points, area, *color);
            self.line(&points, area, *color);
        }
    }

    /// Each point is the average of two seconds and the higher of them, 2 pixels apart, so a short graph still covers
    /// about half a minute without a jagged line. Pairs are counted from the first reading ever, so they do not shift.
    fn points(&self, t: &Track, x: i32, w: i32, y_of: &dyn Fn(f64) -> f32, glide: f32, seq: u64) -> Vec<Option<(f32, f32, f32)>> {
        let step = 2.0 * self.scale;
        let n = t.values.len();
        let odd = (seq % 2) as usize;
        let mut pairs: Vec<Option<(f64, f64)>> = Vec::new();
        // A newest reading whose pair is not complete waits for it; the figures beside the graph are always current.
        let mut i = n - odd.min(n);
        while i >= 2 {
            let (a, b) = (t.values[i - 2], t.values[i - 1]);
            pairs.push(match (a, b) {
                (Some(a), Some(b)) => Some(((a + b) / 2.0, a.max(b))),
                (a, b) => a.or(b).map(|v| (v, v)),
            });
            i -= 2;
        }
        pairs.reverse();
        let shift = (odd as f32 + glide) / 2.0;
        let right = (x + w - 1) as f32 + (1.0 - shift) * step;
        let count = pairs.len();
        pairs
            .iter()
            .enumerate()
            .map(|(i, v)| v.map(|(mean, most)| (right - (count - 1 - i) as f32 * step, y_of(mean), y_of(most))))
            .collect()
    }

    /// The light shade between each point's average and its higher second.
    fn shade(&mut self, points: &[Option<(f32, f32, f32)>], area: (i32, i32, i32, i32), color: Rgb) {
        let (x, y, w, h) = area;
        // Also inside the canvas: while an edge of the panel is dragged, that can be smaller than the rows are by then.
        let (cw, ch) = (self.out.w, self.out.h);
        for pair in points.windows(2) {
            let (Some(a), Some(b)) = (pair[0], pair[1]) else { continue };
            for xx in (a.0.ceil() as i32).max(x).max(0)..(b.0.ceil() as i32).min(x + w).min(cw) {
                let k = ((xx as f32 - a.0) / (b.0 - a.0).max(1e-3)).clamp(0.0, 1.0);
                let (mean, most) = (a.1 + (b.1 - a.1) * k, a.2 + (b.2 - a.2) * k);
                for yy in (most.round() as i32).max(y).max(0)..(mean.round() as i32).min(y + h).min(ch) {
                    blend(&mut self.out.pixels()[(yy * cw + xx) as usize], color, SHADE);
                }
            }
        }
    }

    /// The average as a smooth line.
    fn line(&mut self, points: &[Option<(f32, f32, f32)>], area: (i32, i32, i32, i32), color: Rgb) {
        let (x, y, w, h) = area;
        let half = 0.7 * self.scale;
        let mut cover = vec![0f32; (w.max(0) * h.max(0)) as usize];
        for pair in points.windows(2) {
            let (Some(a), Some(b)) = (pair[0], pair[1]) else { continue };
            if b.0 < x as f32 {
                continue;
            }
            let (dx, dy) = (b.0 - a.0, b.1 - a.1);
            let len2 = (dx * dx + dy * dy).max(1e-6);
            let reach = half + 1.0;
            for yy in (a.1.min(b.1) - reach).floor() as i32..=(a.1.max(b.1) + reach).ceil() as i32 {
                for xx in (a.0 - reach).floor() as i32..=(b.0 + reach).ceil() as i32 {
                    if xx < x || xx >= x + w || yy < y || yy >= y + h {
                        continue;
                    }
                    let (px, py) = (xx as f32 - a.0, yy as f32 - a.1);
                    let k = ((px * dx + py * dy) / len2).clamp(0.0, 1.0);
                    let d = ((px - k * dx).powi(2) + (py - k * dy).powi(2)).sqrt();
                    let c = &mut cover[((yy - y) * w + xx - x) as usize];
                    *c = c.max((half + 0.5 - d).clamp(0.0, 1.0));
                }
            }
        }
        let (cw, ch) = (self.out.w, self.out.h);
        for yy in y.max(0)..(y + h).min(ch) {
            for xx in x.max(0)..(x + w).min(cw) {
                let c = cover[((yy - y) * w + xx - x) as usize];
                blend(&mut self.out.pixels()[(yy * cw + xx) as usize], color, c);
            }
        }
    }

    /// The meters on the taskbar: one line, the whole canvas high.
    pub fn draw(&mut self, r: &Readings, want: Want, layout: Layout, fresh: bool, glide: f32) {
        let band = Band { x: 0, y: 0, h: self.out.h };
        self.draw_lines(r, &[Line { want, layout, band, bare: false }], None, fresh, glide);
    }

    /// Several lines of meters, on a painted ground or on nothing (the taskbar shows through). `extra` draws more words
    /// after the meters' own, such as the panel's names, and is kept with them between fresh readings.
    pub fn draw_lines(&mut self, r: &Readings, lines: &[Line], ground: Option<Rgb>, fresh: bool, glide: f32) {
        self.draw_lines_with(r, lines, ground, fresh, glide, &mut |_| {});
    }

    pub fn draw_lines_with(&mut self, r: &Readings, lines: &[Line], ground: Option<Rgb>, fresh: bool, glide: f32, extra: &mut dyn FnMut(&mut Painter)) {
        let hot = |l: &Line| {
            cells(l.layout, l.want).iter().any(|c| l.want.graph_of(l.layout, c.meter) && r.heat(c.meter).is_some_and(|h| h.1 >= PULSE))
        };
        let pulsing = lines.iter().any(hot) && animations_on();
        if fresh || self.still.is_empty() || pulsing {
            let back = ground.map_or(0x0100_0000, |(red, green, blue)| 0xff00_0000 | (red as u32) << 16 | (green as u32) << 8 | blue as u32);
            self.out.pixels().fill(back);
            for line in lines {
                self.draw_words(r, line, if pulsing { pulse_now() } else { 0.0 });
            }
            extra(self);
            self.still = self.out.pixels().to_vec();
        } else {
            let still = std::mem::take(&mut self.still);
            self.out.pixels().copy_from_slice(&still);
            self.still = still;
        }
        for line in lines {
            self.draw_graphs(r, line, glide);
        }
    }

    /// Rounds the canvas's corners and draws a thin edge around it, for a window of its own such as the panel. The
    /// canvas is premultiplied, so a corner's pixels fade as a whole.
    pub fn frame(&mut self, radius: i32, edge: Rgb) {
        let (w, h) = (self.out.w, self.out.h);
        let r = radius as f32;
        let (half_w, half_h) = (w as f32 / 2.0, h as f32 / 2.0);
        let pixels = self.out.pixels();
        for y in 0..h {
            for x in 0..w {
                let qx = (x as f32 + 0.5 - half_w).abs() - (half_w - r);
                let qy = (y as f32 + 0.5 - half_h).abs() - (half_h - r);
                let d = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt() + qx.max(qy).min(0.0) - r;
                let i = (y * w + x) as usize;
                // A line one pixel wide just inside the edge.
                let line = (1.0 - (d + 1.0).abs()).clamp(0.0, 1.0);
                if line > 0.0 {
                    blend(&mut pixels[i], edge, line);
                }
                if d > -0.5 {
                    let keep = (0.5 - d).clamp(0.0, 1.0);
                    let v = pixels[i];
                    let part = |shift: u32| ((((v >> shift) & 255) as f32 * keep).round() as u32) << shift;
                    pixels[i] = part(24) | part(16) | part(8) | part(0);
                }
            }
        }
    }

    fn draw_words(&mut self, r: &Readings, line: &Line, pulse: f32) {
        let (ink, soft): (Rgb, Rgb) = if r.light {
            ((0x1a, 0x1a, 0x1a), (0x55, 0x55, 0x5c))
        } else {
            ((0xff, 0xff, 0xff), (0xbd, 0xb8, 0xc8))
        };
        let Line { want, layout, band, .. } = *line;
        let pct = |t: &Track| t.last().map(|v| format!("{v:.0}%"));
        let speeds = |n: Option<(f64, f64)>| (n.map(|n| format!("\u{2193} {}", fmt_rate(n.0))), n.map(|n| format!("\u{2191} {}", fmt_rate(n.1))));
        let (bold, small) = (self.bold, self.small);
        // Two lines in a 32-pixel block: a name over a value, or for Net the two speeds.
        let first = band.y + (band.h - self.px(32)) / 2;
        let second = first + self.px(16);
        // On a tall taskbar a meter with a temperature has three lines: its name, the temperature, then the value.
        let three = band.y + (band.h - self.px(42)) / 2;
        // With other computers beside this one, each computer's meters sit on a faint tile, its name first.
        for (k, from, to) in tiles(layout, want) {
            // Mini bars stand by themselves, with their name under them.
            if want.mini >> (4 * k) & 0b1111 != 0 {
                continue;
            }
            let (left, right) = (band.x + self.px(from), band.x + self.px(to));
            let edge = self.px(4);
            let (top, bottom) = (band.y + edge, band.y + band.h - edge);
            self.tile((left, top, right, bottom), self.px(6), ink, if r.light { 0.07 } else { 0.10 });
            let host = if k == 0 { own_name() } else { r.computers[k].label() };
            let x = left + self.px(TILE_PAD);
            match self.fit_label(&host, self.px(LABEL), bold).as_slice() {
                [one] => {
                    self.text(one, x, band.y + (band.h - self.px(16)) / 2, None, bold, ink);
                }
                [one, two, ..] => {
                    self.text(one, x, first, None, bold, ink);
                    self.text(two, x, second, None, bold, ink);
                }
                [] => {}
            }
        }
        let minis: Vec<usize> = (0..r.computers.len()).filter(|k| (want.mini & want.modules.0) >> (4 * k) & 0b1111 != 0).collect();
        let hosts: Vec<String> = minis.iter().map(|k| if *k == 0 { own_name() } else { r.computers[*k].label() }).collect();
        let labels = mini_labels(&hosts);
        let mut named = None;
        for cell in cells(layout, want) {
            let m = cell.meter;
            if let Some(block) = cell.block {
                // The start of the name, once for each computer, in the middle under its bars.
                if named != Some(block) && !line.bare {
                    named = Some(block);
                    let (mut head, mut tail) = minis.iter().position(|k| *k == computer(m)).map(|i| labels[i].clone()).unwrap_or_default();
                    let tiny = self.tiny;
                    // Letters too wide for the block go from before those that tell two names apart.
                    while self.text_width(&format!("{head}{tail}"), tiny) > self.px(MINI_BLOCK + 2) && (head.pop().is_some() || tail.pop().is_some()) {}
                    let label = &format!("{head}{tail}");
                    let x = band.x + self.px(block) + (self.px(MINI_BLOCK) - self.text_width(label, tiny)) / 2;
                    let (_, bottom) = self.mini_rows(band);
                    self.text(label, x, bottom, None, tiny, ink);
                }
                continue;
            }
            let x = band.x + self.px(cell.text);
            // A line sets another computer's meters apart from this one's.
            if let Some(at) = cell.divider {
                let (from, to) = (band.y + self.px(6), band.y + band.h - self.px(6));
                let (w, at) = (self.out.w, band.x + self.px(at));
                if (0..w).contains(&at) {
                    for y in from.max(0)..to.min(self.out.h) {
                        blend(&mut self.out.pixels()[(y * w + at) as usize], soft, 1.0);
                    }
                }
            }
            if kind(m) == NET {
                let (down, up) = speeds(r.of(m).net_detail);
                self.text(down.as_deref().unwrap_or("\u{2013}"), x, first, None, small, ink);
                self.text(up.as_deref().unwrap_or(""), x, second, None, small, ink);
                continue;
            }
            let value = pct(r.track(m));
            let value = value.as_deref().unwrap_or("\u{2013}");
            let graphs = want.graph_of(layout, m);
            // The temperature, with its number and unit, so heat is never shown by colour alone.
            let heat = r.heat(m).filter(|_| graphs).map(|(text, warmth)| {
                let color = heat_color(*warmth, r.light);
                (text.clone(), if *warmth >= PULSE { deepen(color, r.light, pulse) } else { color })
            });
            if graphs && want.tall && want.warm & (1 << m) != 0 {
                self.text(name(m), x, three, None, small, soft);
                if let Some((heat, color)) = heat {
                    self.text(&heat, x, three + self.px(13), None, small, color);
                }
                self.text(value, x, three + self.px(26), None, bold, ink);
                continue;
            }
            let after = self.text(name(m), x, first, None, small, soft);
            if let Some((heat, color)) = heat {
                self.text(&heat, after + self.px(5), first, None, small, color);
            }
            self.text(value, x, second, None, bold, ink);
        }
    }

    /// A rounded rectangle laid over what is there, for a computer's tile. Edges are left, top, right, bottom.
    pub fn tile(&mut self, (left, top, right, bottom): (i32, i32, i32, i32), radius: i32, color: Rgb, alpha: f32) {
        let (w, h) = (self.out.w, self.out.h);
        let r = radius as f32;
        let (half_w, half_h) = ((right - left) as f32 / 2.0, (bottom - top) as f32 / 2.0);
        let (mid_x, mid_y) = (left as f32 + half_w, top as f32 + half_h);
        let pixels = self.out.pixels();
        for y in top.max(0)..bottom.min(h) {
            for x in left.max(0)..right.min(w) {
                let qx = (x as f32 + 0.5 - mid_x).abs() - (half_w - r);
                let qy = (y as f32 + 0.5 - mid_y).abs() - (half_h - r);
                let d = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt() + qx.max(qy).min(0.0) - r;
                let cover = (0.5 - d).clamp(0.0, 1.0);
                blend(&mut pixels[(y * w + x) as usize], color, alpha * cover);
            }
        }
    }

    /// A computer's name in a column as wide as `room`: on one line if it fits, or on two, broken after a hyphen, dot
    /// or underscore where it can be, and cut with an ellipsis if it is longer still.
    fn fit_label(&self, host: &str, room: i32, font: HFONT) -> Vec<String> {
        let fits = |t: &str| self.text_width(t, font) <= room;
        if fits(host) {
            return vec![host.to_string()];
        }
        let breaks = host.char_indices().filter(|(_, c)| matches!(c, '-' | '.' | '_' | ' ')).map(|(i, c)| i + c.len_utf8());
        for at in breaks.collect::<Vec<_>>().into_iter().rev() {
            let (one, two) = (host[..at].trim_end(), host[at..].trim_start());
            if !two.is_empty() && fits(one) && fits(two) {
                return vec![one.to_string(), two.to_string()];
            }
        }
        let cut = |text: &str, ending: &str| -> (String, usize) {
            let mut end = text.len();
            while end > 0 && !fits(&format!("{}{ending}", &text[..end])) {
                end = text[..end].char_indices().last().map_or(0, |(i, _)| i);
            }
            (format!("{}{ending}", &text[..end]), end)
        };
        let (one, used) = cut(host, "");
        let rest = &host[used..];
        let two = if fits(rest) { rest.to_string() } else { cut(rest, "\u{2026}").0 };
        vec![one, two]
    }

    /// The top and the bottom of the mini bars in a line: as tall as leaves room for the name under them.
    fn mini_rows(&self, band: Band) -> (i32, i32) {
        let name = self.px(13);
        let bars = crate::within(band.h - name - self.px(6), self.px(10), self.px(27));
        let top = band.y + (band.h - bars - name) / 2;
        (top, top + bars)
    }

    /// The top left corner and the width of the triangle for a computer's mini bars. It pulses over the middle of the
    /// name, which is there to read in between. Standing still it would hide it for good, so it stands above the name
    /// then, at the top right corner of the bars, as it does on the icon.
    fn mark_at(&self, band: Band, block: i32, moving: bool) -> (i32, i32, f32) {
        let (top, bottom) = self.mini_rows(band);
        let left = band.x + self.px(block);
        if !moving {
            let wide = self.px(12);
            return (left + self.px(MINI_BLOCK) - wide, top, wide as f32);
        }
        let wide = self.px(16);
        let tall = (wide as f32 * crate::mark::TALL).ceil() as i32;
        (left + (self.px(MINI_BLOCK) - wide) / 2, (bottom + self.px(13) - tall).min(band.y + band.h - tall), wide as f32)
    }

    /// One computer's mini bars: CPU, RAM and GPU, then download and upload side by side in the last bar's place. Each
    /// glides from the reading before to the newest. CPU and GPU take the colour of their temperature, as in the icon by
    /// the clock, and download and upload their colours in the log window. The triangle pulses over the name while something needs a look, or stands beside
    /// the bars where Windows lets nothing move.
    fn draw_mini(&mut self, r: &Readings, &Line { want, layout, band, bare }: &Line, glide: f32) {
        let palette = crate::look::Palette::plain(!r.light);
        let (top, bottom) = if bare {
            let top = band.y + (band.h - self.px(GRAPH_HEIGHT)) / 2;
            (top, top + self.px(GRAPH_HEIGHT))
        } else {
            self.mini_rows(band)
        };
        let (track, faint) = bar_grey(r.light);
        let (down, up) = (palette.series[0], palette.series[1]);
        let (mut marked, moving) = (None, animations_on());
        for cell in cells(layout, want) {
            let Some(block) = cell.block else { continue };
            let m = cell.meter;
            let c = r.of(m);
            let (left, right) = (band.x + self.px(cell.text), band.x + self.px(cell.graph));
            let bars: Vec<(&Track, Rgb, Scale, i32, i32)> = if kind(m) == NET {
                let top = if computer(m) == 0 { r.net_top } else { c.net_top };
                let most = c.net.peak.unwrap_or(0.0).max(top.unwrap_or(0.0)).max(10240.0);
                let scale = Scale::Rate { most, top };
                let middle = (left + right) / 2;
                vec![(&c.down, down, scale, left, middle), (&c.up, up, scale, middle, right)]
            } else {
                // Without a temperature, CPU and GPU keep the plain colours they have in the icon.
                let color = match (kind(m), r.heat(m)) {
                    (RAM, _) => ram_bronze(r.light),
                    (_, Some((_, warmth))) => heat_color(*warmth, r.light),
                    (CPU, None) => palette.series[0],
                    _ => palette.series[1],
                };
                vec![(r.track(m), color, Scale::Percent, left, right)]
            };
            for (values, color, scale, from, to) in bars {
                let newest = values.last();
                let before = values.values.iter().rev().nth(1).copied().flatten().or(newest);
                let filled = newest.zip(before).map_or(0.0, |(new, old)| {
                    let (new, old) = (scale.share(new) as f32, scale.share(old) as f32);
                    ((old + (new - old) * glide) * (bottom - top) as f32).max(1.0)
                });
                for y in top..bottom {
                    // The topmost pixel is covered in part, so that the bar glides and does not step.
                    let lit = (filled - (bottom - 1 - y) as f32).clamp(0.0, 1.0);
                    self.hline(from, to, y, track, faint * (1.0 - lit));
                    self.hline(from, to, y, color, lit);
                }
            }
            if !c.trouble.is_empty() && marked != Some(block) && !bare {
                marked = Some(block);
                let (x, y, wide) = self.mark_at(band, block, moving);
                self.mark(x, y, wide, crate::mark::name_now(moving));
            }
        }
    }

    /// The gold triangle with its top left corner at a place, as strongly as given.
    pub fn mark(&mut self, x0: i32, y0: i32, wide: f32, strength: f32) {
        for y in 0..(wide * crate::mark::TALL).ceil() as i32 {
            for x in 0..wide as i32 {
                let (gold, edge) = crate::mark::cover(x as f32 + 0.5, y as f32 + 0.5, wide);
                self.dot(x0 + x, y0 + y, crate::mark::OUTLINE, (gold + edge) * strength);
                self.dot(x0 + x, y0 + y, crate::mark::GOLD, gold * strength);
            }
        }
    }

    fn draw_graphs(&mut self, r: &Readings, line: &Line, glide: f32) {
        let Line { want, layout, band, .. } = *line;
        if want.mini & want.modules.0 != 0 {
            self.draw_mini(r, line, glide);
        }
        let palette = crate::look::Palette::plain(!r.light);
        let (one, two) = (palette.series[0], palette.series[1]);
        let h = self.px(GRAPH_HEIGHT).min(band.h);
        let y = band.y + (band.h - h) / 2;
        for cell in cells(layout, want) {
            if cell.graph_width == 0 {
                continue;
            }
            let m = cell.meter;
            let c = r.of(m);
            let own = computer(m) == 0;
            // Net shows download and upload as two lines, as the log window does.
            let (lines, scale): (Vec<(&Track, Rgb)>, Scale) = if kind(m) == NET {
                let top = if own { r.net_top } else { c.net_top };
                let most = c.net.peak.unwrap_or(0.0).max(top.unwrap_or(0.0)).max(10240.0);
                (vec![(&c.down, one), (&c.up, two)], Scale::Rate { most, top })
            } else {
                (vec![(r.track(m), one)], Scale::Percent)
            };
            let area = (band.x + self.px(cell.graph), y, self.px(cell.graph_width), h);
            self.graph(&lines, area, scale, r.light, glide, r.seq);
        }
    }

    /// The canvas as a picture file (PPM), over a plain ground.
    #[cfg(test)]
    pub fn picture(&mut self, paper: u32) -> Vec<u8> {
        let mut file = format!("P6 {} {} 255\n", self.out.w, self.out.h).into_bytes();
        for v in self.out.pixels().iter() {
            let a = (v >> 24) as f32 / 255.0;
            let px = |shift: u32| ((v >> shift & 0xff) as f32 + (paper >> shift & 0xff) as f32 * (1.0 - a)).min(255.0) as u8;
            file.extend([px(16), px(8), px(0)]);
        }
        file
    }

    pub unsafe fn present(&self, hwnd: HWND) -> windows::core::Result<()> {
        let size = SIZE { cx: self.out.w, cy: self.out.h };
        let origin = POINT::default();
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        UpdateLayeredWindow(
            hwnd,
            None,
            None,
            Some(&size),
            Some(self.out.dc),
            Some(&origin),
            COLORREF(0),
            Some(&blend),
            ULW_ALPHA,
        )
    }
}

impl Drop for Painter {
    fn drop(&mut self) {
        unsafe {
            let _ = DeleteObject(self.bold.into());
            let _ = DeleteObject(self.small.into());
            let _ = DeleteObject(self.tiny.into());
        }
    }
}

/// This computer's name, as other computers show it.
fn own_name() -> String {
    std::env::var("COMPUTERNAME").map(|n| crate::detail::tidy(&n).to_ascii_lowercase()).unwrap_or_else(|_| tr("This computer").into())
}

/// `graphics` says whether it is graphics memory rather than RAM.
fn of(m: Memory, graphics: bool) -> String {
    let gb = |b: u64| format!("{:.1}", b as f64 / (1u64 << 30) as f64);
    let (alone, both) = if graphics {
        ("{0} GB of graphics memory", "{0} of {1} GB of graphics memory")
    } else {
        ("{0} GB in use", "{0} of {1} GB in use")
    };
    if m.total == 0 {
        return fill(alone, &[&gb(m.used)]);
    }
    fill(both, &[&gb(m.used), &gb(m.total)])
}

/// How many letters of a computer's name go under its mini bars.
const NAME_LETTERS: usize = 8;

/// The start of each computer's name, for the letters that fit under its mini bars, in two parts: where two names
/// begin alike, such as homeserver1 and homeserver2, the second part is up to three letters from where they differ, so
/// they read homeser1 and homeser2. The hover note gives the whole name.
pub fn mini_labels(hosts: &[String]) -> Vec<(String, String)> {
    let names: Vec<Vec<char>> = hosts.iter().map(|h| h.chars().collect()).collect();
    let small = |n: &[char]| n.iter().collect::<String>().to_lowercase();
    let start = |n: &[char], most: usize| n.iter().take(most).collect::<String>();
    let key = |n: &[char]| small(&n[..n.len().min(NAME_LETTERS)]);
    let mut found: Vec<Option<(String, String)>> = vec![None; names.len()];
    // What is already under some bars: a name that fits whole, and the start of one that no other begins like.
    let mut used = Vec::new();
    for (i, name) in names.iter().enumerate() {
        if name.len() <= NAME_LETTERS || names.iter().filter(|o| key(o) == key(name)).all(|o| small(o) == small(name)) {
            let label = start(name, NAME_LETTERS).trim_end_matches(['-', '.', '_', ' ']).to_string();
            used.push(label.to_lowercase());
            found[i] = Some((label, String::new()));
        }
    }
    let alike = |a: &[char], b: &[char]| a.iter().zip(b).take_while(|(x, y)| x.to_lowercase().eq(y.to_lowercase())).count();
    for i in 0..names.len() {
        if found[i].is_some() {
            continue;
        }
        let group: Vec<usize> = (0..names.len()).filter(|k| key(&names[*k]) == key(&names[i])).collect();
        let common = group.iter().map(|k| alike(&names[*k], &names[i])).min().unwrap_or(0);
        let rest: Vec<usize> = group.into_iter().filter(|k| found[*k].is_none()).collect();
        // From where the names differ; if that does not tell each of them from every other, their last letters.
        let label = |way: usize, n: &[char]| {
            let tail = match way {
                0 => n.iter().skip(common).take(3).copied().collect(),
                last => n[n.len().saturating_sub(last + 1)..].to_vec(),
            };
            (start(n, NAME_LETTERS - tail.len()), tail.into_iter().collect::<String>())
        };
        let text = |l: &(String, String)| format!("{}{}", l.0, l.1).to_lowercase();
        let apart = |way: &usize| {
            rest.iter().all(|a| {
                let this = text(&label(*way, &names[*a]));
                !used.contains(&this) && rest.iter().all(|b| small(&names[*a]) == small(&names[*b]) || this != text(&label(*way, &names[*b])))
            })
        };
        let way = (0..4).find(apart).unwrap_or(0);
        for k in rest {
            let label = label(way, &names[k]);
            used.push(text(&label));
            found[k] = Some(label);
        }
    }
    found.into_iter().map(Option::unwrap_or_default).collect()
}

/// What the panel says beside a computer's graphs: its extra figures, as many lines as a row holds, but for those that
/// stand in red under it. `fits` says whether a line has the room it needs: a long name of a disk or a container is cut
/// for it, and not what is said of it.
pub fn plain_lines(c: &Computer, most: usize, fits: &dyn Fn(&str) -> bool) -> Vec<String> {
    let unwarned: Vec<String> = c.unwarned.iter().map(|w| w.fitted(fits)).collect();
    let lines = |m: &crate::more::More| -> Vec<String> { more_lines(m, &unwarned, &c.warnings).into_iter().filter(|l| unwarned.contains(l) || !c.warnings.iter().any(|w| &w.text() == l)).collect() };
    let mut all = lines(&c.more);
    if all.len() > most && c.more.uptime.is_some() {
        // Uptime is the figure that asks for nothing, so it goes first; the hover note on the taskbar keeps it.
        all = lines(&crate::more::More { uptime: None, ..c.more.clone() });
    }
    all.truncate(most);
    all
}

/// A laptop's battery or a UPS, in words.
pub fn battery_line(b: &crate::more::Battery) -> String {
    match (b.ups, b.plugged) {
        (false, true) => fill("Battery {0}%, plugged in", &[&b.charge]),
        (false, false) => fill("Battery {0}%", &[&b.charge]),
        (true, true) => fill("UPS {0}%, on mains power", &[&b.written()]),
        (true, false) => fill("UPS {0}%, power out", &[&b.written()]),
    }
}

/// The same for the hover notes, which have room for every line.
fn all_lines(c: &Computer) -> Vec<String> {
    let unwarned: Vec<String> = c.unwarned.iter().map(|w| w.text()).collect();
    more_lines(&c.more, &unwarned, &c.warnings)
}

/// A computer's extra figures in words, a line each: disk activity, the battery, what is wrong and not warned of
/// (`unwarned`), the network's reach, uptime, waiting updates, stopped containers, and what else the person has watched.
/// What stopped or is out of reach is written in red elsewhere (`red`), and stands here only where the person does not
/// want to be warned of it or has dismissed it.
pub fn more_lines(m: &crate::more::More, unwarned: &[String], red: &[crate::dismiss::Warning]) -> Vec<String> {
    let mut lines = Vec::new();
    // First, since what is missing may be a trouble that was in red before: its silence is not health.
    if m.early() || m.stuck {
        lines.push(tr("Some readings are missing now.").to_string());
    }
    if let Some((read, write)) = m.disk {
        lines.push(fill("Disk: read {0}, write {1}", &[&fmt_rate(read), &fmt_rate(write)]));
    }
    if let Some(b) = m.battery {
        lines.push(battery_line(&b));
    }
    if let Some(p) = m.power {
        lines.push(fill("Power about {0}", &[&crate::power::watts(p.watts)]));
    }
    let (near, devices) = crate::watched::reach_lines(&m.reach);
    lines.extend(near);
    if let Some((days, hours, minutes)) = m.uptime.map(crate::more::uptime_parts) {
        lines.push(if days > 0 { fill("Running for {0} d {1} h", &[&days, &hours]) } else { fill("Running for {0} h {1} min", &[&hours, &minutes]) });
    }
    let waiting = m.updates.filter(|n| *n > 0).map(|n| fill("Updates waiting: {0}", &[&n]));
    let restart = m.restart.then(|| tr("Restart needed").to_string());
    // The restart first: where a line has to be cut, it is what asks for something now.
    let both: Vec<String> = restart.into_iter().chain(waiting).collect();
    if !both.is_empty() {
        lines.push(both.join(" \u{b7} "));
    }
    // After what waits for the person to do: a worn battery stays worn, and would hide it for good.
    lines.extend_from_slice(unwarned);
    let stopped = m.containers.iter().filter(|c| !c.standing.trouble()).count();
    if stopped > 0 {
        lines.push(fill("Containers stopped: {0}", &[&stopped]));
    }
    lines.extend(devices);
    let plain = |text: &String| !red.iter().any(|w| &w.text() == text);
    lines.extend(m.reach.iter().filter(|r| r.answer == crate::watched::Answer::Out).map(crate::watched::reach_text).filter(plain));
    lines.extend(crate::watched::watched_lines(&m.watched));
    lines.extend(m.watched.iter().filter(|w| w.running == Some(false)).map(crate::watched::stopped_text).filter(plain));
    lines.extend(m.protection.map(|p| crate::watched::protection_line(&p)));
    lines
}

/// The hover note over a computer's mini bars: its whole name, what needs a look, then every figure.
pub fn mini_note(r: &Readings, k: usize) -> String {
    let c = &r.computers[k];
    let mut lines = vec![if k == 0 { own_name() } else { c.label() }];
    lines.extend(c.trouble.iter().cloned());
    let [cpu, ram, gpu, net] = meter_notes(r, k);
    lines.extend([cpu, ram]);
    if c.gpu.last().is_some() {
        lines.push(gpu);
    }
    lines.push(net);
    lines.extend(all_lines(c));
    lines.join("\n")
}

/// The figures of each of a computer's meters, in words: those that the slim layout leaves out.
fn meter_notes(r: &Readings, k: usize) -> [String; 4] {
    let c = &r.computers[k];
    let line = |name: &str, t: &Track, heat: &Option<(String, f64)>| {
        let percent = t.last().map_or("\u{2013}".to_string(), |v| format!("{v:.0}%"));
        format!("{name} {percent}{}", heat.as_ref().map(|h| format!(", {}", h.0)).unwrap_or_default())
    };
    let mut cpu = line("CPU", &c.cpu, &c.cpu_heat);
    if let Some(p) = r.processes.filter(|_| k == 0) {
        cpu += &format!("\n{}", fill("{0} processes", &[&p]));
    }
    let mut ram = line("RAM", &c.ram, &None);
    if let Some(m) = c.ram_detail {
        ram += &format!("\n{}", of(m, false));
    }
    let mut gpu = line("GPU", &c.gpu, &c.gpu_heat);
    if let Some(m) = c.gpu_detail {
        gpu += &format!("\n{}", of(m, true));
    }
    // So that a missing temperature is not taken for a fault. Only where the processor's
    // temperature is shown, or the note would point at nothing.
    if c.gpu_built_in && c.gpu_heat.is_none() && c.cpu_heat.is_some() {
        gpu += &format!("\n{}", tr("The graphics chip is built into the processor, so its temperature is shown with the CPU."));
    }
    let mut net = c
        .net_detail
        .map_or(tr("Download and upload: no reading").into(), |n| fill("Download {0}\nUpload {1}", &[&fmt_rate(n.0), &fmt_rate(n.1)]));
    if let Some(top) = if k == 0 { r.net_top } else { c.net_top } {
        net += &format!("\n{}", fill("Top speed {0}", &[&fmt_rate(top)]));
    }
    [cpu, ram, gpu, net]
}

/// What each meter's hover note says. The one over CPU has the computer's extra figures too.
pub fn notes(r: &Readings) -> Vec<String> {
    let mut found = Vec::new();
    for (k, c) in r.computers.iter().enumerate() {
        let mut each = meter_notes(r, k);
        for line in all_lines(c) {
            each[0] += &format!("\n{line}");
        }
        let host = c.label();
        found.extend(each.map(|n| if k == 0 { n } else { format!("{host}\n{n}") }));
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A computer that has not answered is called by its address; a long name is cut with a mark.
    #[test]
    fn a_silent_computer_is_called_by_its_address() {
        let mut c = Computer { address: " 100.64.0.7:8770 ".into(), ..Default::default() };
        assert_eq!(c.label(), "100.64.0.7:8770");
        c.host = Some("nas".into());
        assert_eq!(c.label(), "nas");
        assert_eq!(Computer::default().label(), tr("Other"));
        assert_eq!(cut("my-very-long-nas-name", 16), "my-very-long-na\u{2026}");
        assert_eq!(cut("laptop", 16), "laptop");
    }

    /// The triangle that stands still leaves the name under the bars free, and stays in its computer's block.
    #[test]
    fn a_still_triangle_hides_no_name() {
        for scale in [1.0, 1.25, 1.5, 2.0] {
            for high in [32, 40, 48, 72] {
                let h = (high as f32 * scale) as i32;
                let p = unsafe { Painter::new(200, h, scale) }.unwrap();
                let band = Band { x: 0, y: 0, h };
                let (x, y, wide) = p.mark_at(band, 60, false);
                assert!(y >= 0 && y + (wide * crate::mark::TALL).ceil() as i32 <= p.mini_rows(band).1, "{high} at {scale}");
                assert!(x >= p.px(60) && x + wide as i32 <= p.px(60) + p.px(MINI_BLOCK), "{high} at {scale}");
            }
        }
    }

    #[test]
    fn names_under_mini_bars_are_told_apart() {
        let names = |list: &[&str]| mini_labels(&list.iter().map(|s| s.to_string()).collect::<Vec<_>>()).into_iter().map(|(a, b)| a + &b).collect::<Vec<_>>();
        assert_eq!(names(&["desktop", "a51-nas", "laptop", "pi"]), ["desktop", "a51-nas", "laptop", "pi"]);
        assert_eq!(names(&["raspberrypi1", "raspberrypi2", "nas"]), ["raspber1", "raspber2", "nas"]);
        assert_eq!(names(&["home-server", "homelab-server", ""]), ["home-ser", "homelab", ""]);
        assert_eq!(names(&["server-a1", "server-b1"]), ["server-a", "server-b"]);
        assert_eq!(names(&["homeserver1", "homeserver2"]), ["homeser1", "homeser2"]);
        assert_eq!(names(&["proxmox-01", "Proxmox-11", "pi"]), ["proxmo01", "Proxmo11", "pi"]);
        assert_eq!(names(&["desktop-4k2jq1a", "desktop-9mm3x7a"]), ["deskt4k2", "deskt9mm"]);
        assert_eq!(names(&["raspberrypi", "raspberrypi2"]), ["raspberr", "raspber2"]);
        assert_eq!(names(&["storage-aaa1", "storage-aaa2", "storage-b"]), ["storaga1", "storaga2", "storag-b"]);
        assert_eq!(names(&["nas", "nas"]), ["nas", "nas"]);
        // A label is not the same as another computer's whole name.
        assert_eq!(names(&["nas-1", "nas-11"]), ["nas-1", "nas-11"]);
        assert_eq!(names(&["server-1", "server-2", "server-11", "server-12"]), ["server-1", "server-2", "server11", "server12"]);
    }

    /// The note over mini bars has the whole name, the trouble, and each figure; a computer without a GPU has no line
    /// for one.
    #[test]
    fn the_note_over_mini_bars_says_it_all() {
        let mut r = Readings::default();
        r.computers[1] = Computer { host: Some("a51-nas".into()), net_detail: Some((1e6, 2e5)), net_top: Some(5e6), ram_detail: Some(Memory { used: 8 << 30, total: 16 << 30 }), ..computer(40.0, Some("51\u{b0}C"), false) };
        r.computers[1].trouble = vec!["a51-nas: the RAID md0 is missing a disk.".into()];
        r.computers[1].gpu = Track::default();
        r.computers[1].more = crate::more::More { uptime: Some(200_000), disk: Some((2048.0, 0.0)), updates: Some(3), restart: true, ..Default::default() };
        let note = mini_note(&r, 1);
        let lines: Vec<&str> = note.split('\n').collect();
        assert_eq!(lines[0], "a51-nas");
        assert!(lines[1].contains("md0") && lines[2] == "CPU 40%, 51\u{b0}C" && !note.contains("GPU"), "{note}");
        use crate::more::{Container, Standing};
        r.computers[1].more.containers = vec![Container { name: "web".into(), standing: Standing::Failed }, Container { name: "old".into(), standing: Standing::Stopped }];
        let beside = plain_lines(&r.computers[1], 3, &|_| true);
        assert!(beside.len() == 3 && beside[1].contains("Restart needed") && beside[2].contains("Containers stopped: 1"), "uptime gave way: {beside:?}");
        assert!(note.contains("Running for 2 d 7 h") && note.contains("8.0") && note.contains("Top speed 4.8 MB/s") && note.contains("Restart needed \u{b7} Updates waiting: 3") && note.contains("Disk: read 2.0 KB/s, write 0 B/s"), "{note}");
    }

    /// The empty part of a mini bar is the very grey of the icon's bars, with nothing drawn behind it.
    #[test]
    fn mini_bars_share_the_icons_grey() {
        let shown = Modules(0b1111 | crate::remote::bits(0));
        let want = Want { mini: shown.0, named: true, ..Want::of(shown) };
        for light in [false, true] {
            let mut r = Readings { modules: shown, light, ..Default::default() };
            for c in r.computers.iter_mut().take(2) {
                c.cpu.push(Some(10.0));
                c.ram.push(Some(10.0));
            }
            let icon = crate::panel::bars(&r, 16);
            let grey = icon[16 + 8];
            assert_ne!(grey, 0);
            let (w, h) = (crate::place::width(Layout::Compact, want), 48);
            let mut p = unsafe { Painter::new(w, h, 1.0) }.unwrap();
            p.draw(&r, want, Layout::Compact, true, 1.0);
            let near = |a: u32, b: u32| (0..4).all(|k| (a >> (8 * k) & 0xff).abs_diff(b >> (8 * k) & 0xff) <= 1);
            let band = Band { x: 0, y: 0, h };
            let (top, _) = p.mini_rows(band);
            for cell in cells(Layout::Compact, want).iter().filter(|c| kind(c.meter) == CPU) {
                let found = p.out.pixels()[((top + 1) * w + cell.text + 2) as usize];
                assert!(near(found, grey), "light {light}: {found:08x} and {grey:08x}");
            }
        }
    }

    /// Eight letters fit under the bars at each scale, for names as computers have them.
    #[test]
    fn eight_letters_fit_under_mini_bars() {
        for scale in [1.0, 1.25, 1.5, 1.75, 2.0] {
            let p = unsafe { Painter::new(64, 48, scale) }.unwrap();
            for name in ["homelabs", "raspberr", "proxmo01", "desktop1", "workshop", "server-1", "mediabox"] {
                let wide = p.text_width(name, p.tiny);
                assert!(wide <= p.px(MINI_BLOCK + 2), "{name} at {scale}: {wide} in {}", p.px(MINI_BLOCK + 2));
            }
        }
    }

    /// CPU and GPU in the colour of their temperature, RAM bronze, download and upload as in the log window.
    #[test]
    fn mini_bars_take_the_colours_of_heat_and_of_the_logs() {
        let shown = Modules(0b1111 | crate::remote::bits(0) | crate::remote::gpu_bit(0));
        let want = Want { mini: shown.0, named: true, ..Want::of(shown) };
        for light in [false, true] {
            let mut r = Readings { modules: shown, light, ..Default::default() };
            for c in r.computers.iter_mut().take(2) {
                for t in [&mut c.cpu, &mut c.ram, &mut c.gpu] {
                    t.push(Some(90.0));
                }
                for t in [&mut c.net, &mut c.down, &mut c.up] {
                    t.push(Some(9e6));
                }
            }
            r.computers[0].cpu_heat = Some(("90\u{b0}".into(), 1.0));
            r.computers[0].gpu_heat = Some(("60\u{b0}".into(), crate::heat::GREEN));
            let (w, h) = (crate::place::width(Layout::Compact, want), 48);
            let mut p = unsafe { Painter::new(w, h, 1.0) }.unwrap();
            p.draw(&r, want, Layout::Compact, true, 1.0);
            let (_, bottom) = p.mini_rows(Band { x: 0, y: 0, h });
            let series = crate::look::Palette::plain(!light).series;
            let mut seen = 0;
            for cell in cells(Layout::Compact, want) {
                let at = |x: i32, p: &mut Painter| p.out.pixels()[((bottom - 3) * w + x) as usize] & 0xff_ffff;
                let code = |c: Rgb| (c.0 as u32) << 16 | (c.1 as u32) << 8 | c.2 as u32;
                let own = crate::place::computer(cell.meter) == 0;
                let right = match kind(cell.meter) {
                    CPU if own => heat_color(1.0, light),
                    GPU if own => green(light),
                    RAM => ram_bronze(light),
                    GPU => series[1],
                    _ => series[0],
                };
                assert_eq!(at(cell.text, &mut p), code(right), "light {light}, meter {}", cell.meter);
                if kind(cell.meter) == NET {
                    assert_eq!(at(cell.graph - 1, &mut p), code(series[1]), "light {light}, upload");
                }
                seen += 1;
            }
            assert_eq!(seen, 8);
            let paper: Rgb = if light { (0xee, 0xee, 0xee) } else { (0x20, 0x20, 0x20) };
            assert!(contrast(ram_bronze(light), paper) > 4.0, "light {light}");
        }
    }

    #[test]
    #[ignore = "writes a picture of the mini bars; set MINI_PICTURE"]
    fn mini_picture() {
        use crate::place::width;
        let shown = Modules(0b1111 | crate::remote::bits(0) | crate::remote::gpu_bit(0) | crate::remote::bits(1) | crate::remote::bits(2));
        let mut r = Readings { modules: shown, ..Default::default() };
        for (k, c) in r.computers.iter_mut().enumerate().take(4) {
            let lift = k as f64 * 14.0;
            for v in [30.0, 42.0] {
                c.cpu.push(Some(v + lift));
                c.ram.push(Some(55.0 + lift / 2.0));
                c.gpu.push(Some(20.0 + lift));
                c.net.push(Some(4e6));
                c.down.push(Some(2e6));
                c.up.push(Some(9e4));
            }
            c.host = Some(["", "mediabox", "nas", "workshop"][k].into());
            c.cpu_heat = Some((String::new(), [0.5, 0.2, crate::heat::GREEN, 1.0][k]));
            c.gpu_heat = Some((String::new(), [0.2, crate::heat::GREEN, 0.0, 0.5][k]));
        }
        r.computers[1].trouble = vec!["x".into()];
        let scale: f32 = std::env::var("WIDGET_SCALE").ok().and_then(|s| s.parse().ok()).unwrap_or(1.0);
        let others = Modules(shown.0 & !0b1111);
        let wants = [Want { mini: others.0, named: true, ..Want::of(others) }, Want { mini: shown.0 & !0b1111, named: true, tall: true, ..Want::of(shown) }];
        let w = (wants.iter().map(|w| width(Layout::Full(28), *w)).max().unwrap() as f32 * scale).round() as i32;
        let h = (48.0 * scale).round() as i32;
        let mut rows = Vec::new();
        for light in [false, true] {
            r.light = light;
            let paper: u32 = if light { 0xeeeeee } else { 0x202020 };
            for want in wants {
                let mut p = unsafe { Painter::new(w, h, scale) }.unwrap();
                p.draw(&r, want, Layout::Full(28), true, 0.5);
                for v in p.out.pixels().iter() {
                    let a = (v >> 24) as f32 / 255.0;
                    let px = |shift: u32| ((v >> shift & 0xff) as f32 + (paper >> shift & 0xff) as f32 * (1.0 - a)).min(255.0) as u8;
                    rows.extend([px(16), px(8), px(0)]);
                }
            }
        }
        let mut file = format!("P6 {w} {} 255\n", h * 4).into_bytes();
        file.extend(rows);
        std::fs::write(std::env::var("MINI_PICTURE").unwrap(), file).unwrap();
    }

    fn contrast(a: Rgb, b: Rgb) -> f64 {
        let part = |v: u8| {
            let v = v as f64 / 255.0;
            if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
        };
        let bright = |c: Rgb| 0.2126 * part(c.0) + 0.7152 * part(c.1) + 0.0722 * part(c.2) + 0.05;
        (bright(a) / bright(b)).max(bright(b) / bright(a))
    }

    #[test]
    fn heat_runs_blue_green_bronze_red_and_stays_readable() {
        assert_eq!(heat_color(0.0, false), (0x7c, 0xb8, 0xff));
        assert_eq!(heat_color(crate::heat::GREEN, false), green(false));
        assert_eq!(heat_color(crate::heat::BRONZE, false), (0xe0, 0xa2, 0x4e));
        assert_eq!(heat_color(1.0, false), (0xff, 0x6b, 0x66));
        for step in 0..=20 {
            let warmth = step as f64 / 20.0;
            assert!(contrast(heat_color(warmth, false), (0x20, 0x20, 0x20)) > 4.5, "dark {warmth}");
            assert!(contrast(heat_color(warmth, true), (0xee, 0xee, 0xee)) > 4.5, "light {warmth}");
        }
    }

    /// At every moment of the pulse, a temperature near its limit stays at least as readable as the product asks of
    /// every heat colour, 4.5 to 1 against the taskbar.
    #[test]
    fn the_pulse_never_falls_below_the_contrast_floor() {
        for light in [false, true] {
            let back: Rgb = if light { (0xee, 0xee, 0xee) } else { (0x20, 0x20, 0x20) };
            for step in 0..=20 {
                let warmth = PULSE + (1.0 - PULSE) * step as f64 / 20.0;
                let color = heat_color(warmth, light);
                for phase in 0..=10 {
                    let part = PULSE_DEPTH * phase as f32 / 10.0;
                    let c = contrast(deepen(color, light, part), back);
                    assert!(c >= 4.5 && c >= contrast(color, back) - 0.01, "light {light} warmth {warmth} phase {phase}: {c:.2}");
                }
            }
            // And it moves enough to be seen.
            assert_ne!(deepen(heat_color(1.0, light), light, PULSE_DEPTH), heat_color(1.0, light));
        }
    }

    fn computer(cpu: f64, cpu_heat: Option<&str>, built_in: bool) -> Computer {
        let mut c = Computer { gpu_built_in: built_in, ..Default::default() };
        c.cpu.push(Some(cpu));
        c.gpu.push(Some(3.0));
        c.cpu_heat = cpu_heat.map(|t| (t.to_string(), 0.3));
        c
    }

    /// The built-in graphics' note says its heat is shown with the CPU only when the CPU shows one, and
    /// each other computer's notes carry its own name.
    #[test]
    fn the_built_in_note_points_only_at_a_temperature_that_is_shown() {
        let mut r = Readings::default();
        r.computers[0] = computer(12.0, None, true);
        r.computers[1] = Computer { host: Some("nas".into()), ..computer(40.0, Some("51°C"), true) };
        r.computers[3] = Computer { host: Some("laptop".into()), ..computer(5.0, None, false) };
        let n = notes(&r);
        assert_eq!(n.len(), crate::place::METERS);
        let claim = "is built into the processor";
        assert!(!n[GPU].contains(claim), "{}", n[GPU]);
        assert!(n[4 + GPU].starts_with("nas\n") && n[4 + GPU].contains(claim), "{}", n[4 + GPU]);
        assert!(n[4 + CPU].contains("51°C"));
        assert!(n[12 + CPU].starts_with("laptop\nCPU 5%") && !n[12 + GPU].contains(claim));
    }

    #[test]
    #[ignore = "writes a picture of the meters with other computers' beside them; set WIDGET_PICTURE"]
    fn widget_picture() {
        use crate::place::width;
        let shown = Modules(0b1111 | crate::remote::bits(0) | crate::remote::gpu_bit(0) | crate::remote::bits(1));
        let mut r = Readings { modules: shown, graphs: true, processes: Some(312), ..Default::default() };
        for i in 0..60 {
            let wave = (i as f64 / 6.0).sin();
            for (k, c) in r.computers.iter_mut().enumerate().take(3) {
                let lift = k as f64 * 15.0;
                c.cpu.push(Some(30.0 + lift + 20.0 * wave));
                c.ram.push(Some(48.0 + lift));
                c.gpu.push(Some(10.0 + lift + 5.0 * wave));
                c.net.push(Some(2e6 * (1.0 + wave)));
                c.down.push(Some(1.8e6 * (1.0 + wave)));
                c.up.push(Some(2e5 * (1.2 - wave)));
            }
        }
        for (k, c) in r.computers.iter_mut().enumerate().take(3) {
            c.ram_detail = Some(Memory { used: 15 << 30, total: 32 << 30 });
            c.net_detail = Some((1.6e6, 2.4e5));
            c.cpu_heat = Some((format!("{}°C", 60 + k * 14), 0.3 + k as f64 * 0.3));
        }
        r.computers[0].gpu_detail = Some(Memory { used: 2 << 30, total: 8 << 30 });
        r.computers[0].gpu_heat = Some(("58°C".into(), 0.5));
        r.computers[1].host = Some(std::env::var("WIDGET_HOST").unwrap_or("home-server".into()));
        r.computers[1].gpu_heat = Some(("88°C".into(), 0.9));
        r.computers[2].host = Some("laptop".into());
        // As the meters decide it: every meter that has a temperature shows it.
        let warm = (0..crate::METERS).filter(|m| r.heat(*m).is_some()).fold(0, |w, m| w | 1 << m);
        r.warm = warm;
        r.seq = 61;
        let tall = std::env::var("WIDGET_SHORT").is_err();
        let small = crate::remote::bits(1);
        let want = Want { warm, tall, small, named: std::env::var("WIDGET_PLAIN").is_err(), ..Want::of(shown) };
        let short = Want { short: small, ..want };
        let layouts = [(Layout::Full(crate::place::GRAPH_MOST), want), (Layout::Full(crate::place::GRAPH_MOST), short), (Layout::Full(16), want), (Layout::Compact, want)];
        let w = layouts.iter().map(|(l, w)| width(*l, *w)).max().unwrap();
        // WIDGET_SCALE 2 draws the picture at twice the size, as a 200% screen shows it.
        let scale: f32 = std::env::var("WIDGET_SCALE").ok().and_then(|s| s.parse().ok()).unwrap_or(1.0);
        let (w, h) = ((w as f32 * scale).round() as i32, ((if tall { 48.0 } else { 40.0 }) * scale).round() as i32);
        let mut rows = Vec::new();
        for light in [false, true] {
            r.light = light;
            let paper: u32 = if light { 0xeeeeee } else { 0x202020 };
            for (layout, want) in layouts {
                let mut p = unsafe { Painter::new(w, h, scale) }.unwrap();
                p.draw(&r, want, layout, true, 1.0);
                // Blend the premultiplied picture onto the taskbar's colour.
                for v in p.out.pixels().iter() {
                    let a = (v >> 24) as f32 / 255.0;
                    let px = |shift: u32| ((v >> shift & 0xff) as f32 + (paper >> shift & 0xff) as f32 * (1.0 - a)).min(255.0) as u8;
                    rows.extend([px(16), px(8), px(0)]);
                }
            }
        }
        for n in notes(&r) {
            println!("{n}\n--");
        }
        let mut file = format!("P6 {w} {} 255\n", h * 8).into_bytes();
        file.extend(rows);
        std::fs::write(std::env::var("WIDGET_PICTURE").unwrap(), file).unwrap();
    }

    #[test]
    #[ignore = "writes a picture of the heat colours; set HEAT_PICTURE"]
    fn heat_picture() {
        let (w, h) = (900, 96);
        let mut file = Vec::new();
        file.extend(format!("P6 {w} {h} 255\n").bytes());
        let mut all = Vec::new();
        for light in [false, true] {
            let paper: Rgb = if light { (0xee, 0xee, 0xee) } else { (0x20, 0x20, 0x20) };
            let mut p = unsafe { Painter::new(w, 48, 1.0) }.unwrap();
            p.out.pixels().fill((paper.0 as u32) << 16 | (paper.1 as u32) << 8 | paper.2 as u32);
            for i in 0..14 {
                let c = 40.0 + 5.0 * i as f64;
                let color = heat_color(crate::heat::warmth(c, None), light);
                let small = p.small;
                p.text(&format!("{c:.0}°C"), 10 + i * 62, 16, None, small, color);
            }
            all.extend(p.out.pixels().iter().flat_map(|v| [(v >> 16) as u8, (v >> 8) as u8, *v as u8]));
        }
        file.extend(all);
        std::fs::write(std::env::var("HEAT_PICTURE").unwrap(), file).unwrap();
    }

    /// The widest words each column has to hold, measured in the meters' own fonts at 100%.
    #[test]
    fn the_words_fit_their_columns() {
        use crate::place::{text_of, WARM_TEXT};
        let mut p = unsafe { Painter::new(400, 48, 1.0) }.unwrap();
        let (bold, small) = (p.bold, p.small);
        let mut wide = |s: &str, font: HFONT| p.text(s, 0, 0, None, font, (255, 255, 255));
        let name_and_heat = ["CPU", "GPU"].iter().map(|n| wide(n, small) + 5 + wide("188°F", small)).max().unwrap();
        assert!(name_and_heat <= WARM_TEXT, "name and temperature {name_and_heat}");
        // On a line of its own, the widest temperature fits the plain column.
        let heat = wide("188°F", small);
        assert!(heat <= text_of(0), "temperature alone {heat}");
        let value = wide("100%", bold);
        assert!(value <= text_of(0), "value {value}");
        for speed in ["\u{2193} 999 KB/s", "\u{2191} 999 MB/s", "\u{2193} 9.9 GB/s"] {
            let w = wide(speed, small);
            assert!(w <= text_of(NET), "{speed} is {w}");
        }
    }

    #[test]
    fn everyday_traffic_still_shows_under_a_high_top_speed() {
        let scale = Scale::Rate { most: 40e6, top: Some(40e6) };
        assert_eq!((scale.share(0.0), scale.share(40e6), scale.share(90e6)), (0.0, 1.0, 1.0));
        assert!(scale.share(5.0 * 1024.0) > 0.1);
        assert!(scale.share(1e6) < scale.share(1e7));
    }
}
