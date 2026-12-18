use crate::place::{cells, Gap, Layout, Modules, Want, NAMES, NET};
use crate::lang::{fill, tr};
use crate::sample::{fmt_rate, Memory, Track};
use windows::core::w;
use windows::Win32::Foundation::{COLORREF, HWND, POINT, SIZE};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::WindowsAndMessaging::{UpdateLayeredWindow, ULW_ALPHA};

type Rgb = (u8, u8, u8);

#[derive(Clone, Default)]
pub struct Readings {
    pub cpu: Track,
    pub ram: Track,
    pub gpu: Track,
    /// Download and upload together, which sets the Net graph's scale, and each alone, which it draws.
    pub net: Track,
    pub down: Track,
    pub up: Track,
    pub ram_detail: Option<Memory>,
    pub gpu_detail: Option<Memory>,
    pub net_detail: Option<(f64, f64)>,
    pub net_top: Option<f64>,
    pub heat: [Option<(String, f64)>; 8],
    /// Another computer's meters, read from its web page.
    pub rcpu: Track,
    pub rram: Track,
    pub rgpu: Track,
    pub rnet: Track,
    pub rdown: Track,
    pub rup: Track,
    pub remote_ram: Option<Memory>,
    pub remote_gpu: Option<Memory>,
    pub remote_net: Option<(f64, f64)>,
    pub remote_host: Option<String>,
    pub processes: Option<u32>,
    pub light: bool,
    pub gaps: Vec<Gap>,
    pub modules: Modules,
    /// The meters that keep room for a temperature after the name (see place::Want).
    pub warm: u8,
    pub graphs: bool,
    pub seq: u64,
    pub at: Option<std::time::Instant>,
}

const GRAPH_HEIGHT: i32 = 28;
/// How strongly the panel behind a graph covers the taskbar, and the shade of the highest seconds, as in the log window.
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

/// Blue when cool, green when normal, red at the limit, blended between. Orange is left out: most people read it as
/// close to danger, which a normal temperature is not.
fn heat_color(warmth: f64, light: bool) -> Rgb {
    let (blue, red): (Rgb, Rgb) =
        if light { ((0x1a, 0x5f, 0xb4), (0xc2, 0x1f, 0x2d)) } else { ((0x7c, 0xb8, 0xff), (0xff, 0x6b, 0x66)) };
    let (from, to, part) =
        if warmth < 0.5 { (blue, green(light), warmth * 2.0) } else { (green(light), red, warmth * 2.0 - 1.0) };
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
    bold: HFONT,
    small: HFONT,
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
        Some(Painter { out, mask, bold: font(12.0, 600), small: font(12.0, 400), scale, still: Vec::new() })
    }

    pub fn size(&self) -> (i32, i32) {
        (self.out.w, self.out.h)
    }

    fn px(&self, v: i32) -> i32 {
        (v as f32 * self.scale).round() as i32
    }

    fn text(&mut self, s: &str, x: i32, y: i32, right: Option<i32>, font: HFONT, color: Rgb) -> i32 {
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

    fn hline(&mut self, x0: i32, x1: i32, y: i32, color: Rgb, alpha: f32) {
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
        let cw = self.out.w;
        for pair in points.windows(2) {
            let (Some(a), Some(b)) = (pair[0], pair[1]) else { continue };
            for xx in (a.0.ceil() as i32).max(x)..(b.0.ceil() as i32).min(x + w) {
                let k = ((xx as f32 - a.0) / (b.0 - a.0).max(1e-3)).clamp(0.0, 1.0);
                let (mean, most) = (a.1 + (b.1 - a.1) * k, a.2 + (b.2 - a.2) * k);
                for yy in (most.round() as i32).max(y)..(mean.round() as i32).min(y + h) {
                    blend(&mut self.out.pixels()[(yy * cw + xx) as usize], color, SHADE);
                }
            }
        }
    }

    /// The average as a smooth line.
    fn line(&mut self, points: &[Option<(f32, f32, f32)>], area: (i32, i32, i32, i32), color: Rgb) {
        let (x, y, w, h) = area;
        let half = 0.7 * self.scale;
        let mut cover = vec![0f32; (w * h) as usize];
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

    pub fn draw(&mut self, r: &Readings, layout: Layout, fresh: bool, glide: f32) {
        if fresh || self.still.is_empty() {
            self.out.pixels().fill(0x0100_0000);
            self.draw_words(r, layout);
            self.still = self.out.pixels().to_vec();
        } else {
            let still = std::mem::take(&mut self.still);
            self.out.pixels().copy_from_slice(&still);
            self.still = still;
        }
        self.draw_graphs(r, layout, glide);
    }

    fn want(r: &Readings) -> Want {
        Want { modules: r.modules, warm: r.warm, graphs: r.graphs }
    }

    fn draw_words(&mut self, r: &Readings, layout: Layout) {
        let (ink, soft): (Rgb, Rgb) = if r.light {
            ((0x1a, 0x1a, 0x1a), (0x55, 0x55, 0x5c))
        } else {
            ((0xff, 0xff, 0xff), (0xbd, 0xb8, 0xc8))
        };
        let pct = |t: &Track| t.last().map(|v| format!("{v:.0}%"));
        let speeds = |n: Option<(f64, f64)>| (n.map(|n| format!("\u{2193} {}", fmt_rate(n.0))), n.map(|n| format!("\u{2191} {}", fmt_rate(n.1))));
        let values = [
            (pct(&r.cpu), None),
            (pct(&r.ram), None),
            (pct(&r.gpu), None),
            speeds(r.net_detail),
            (pct(&r.rcpu), None),
            (pct(&r.rram), None),
            (pct(&r.rgpu), None),
            speeds(r.remote_net),
        ];
        let (bold, small) = (self.bold, self.small);
        let h = self.out.h;
        // Two lines in a 32-pixel block: a name over a value, or for Net the two speeds.
        let first = (h - self.px(32)) / 2;
        let second = first + self.px(16);
        let graphs = matches!(layout, Layout::Full(_));
        for cell in cells(layout, Self::want(r)) {
            let i = cell.meter;
            let x = self.px(cell.text);
            // A line sets another computer's meters apart from this one's.
            if let Some(at) = cell.divider {
                let (from, to) = (self.px(6), self.out.h - self.px(6));
                let (w, at) = (self.out.w, self.px(at));
                if (0..w).contains(&at) {
                    for y in from..to {
                        blend(&mut self.out.pixels()[(y * w + at) as usize], soft, 1.0);
                    }
                }
            }
            let (value, below) = &values[i];
            let value = value.as_deref().unwrap_or("\u{2013}");
            if i == NET || i == crate::remote::NET {
                self.text(value, x, first, None, small, ink);
                self.text(below.as_deref().unwrap_or(""), x, second, None, small, ink);
                continue;
            }
            let after = self.text(NAMES[i], x, first, None, small, soft);
            // The temperature follows the name, with its number and unit, so heat is never shown by colour alone.
            if graphs {
                if let Some((heat, warmth)) = &r.heat[i] {
                    self.text(heat, after + self.px(5), first, None, small, heat_color(*warmth, r.light));
                }
            }
            self.text(value, x, second, None, bold, ink);
        }
    }

    fn draw_graphs(&mut self, r: &Readings, layout: Layout, glide: f32) {
        let Layout::Full(_) = layout else { return };
        let most = r.net.peak.unwrap_or(0.0).max(r.net_top.unwrap_or(0.0)).max(10240.0);
        let other_most = r.rnet.peak.unwrap_or(0.0).max(10240.0);
        let palette = crate::look::Palette::plain(!r.light);
        let (one, two) = (palette.series[0], palette.series[1]);
        // Net shows download and upload as two lines, as the log window does.
        let graphs: [(Vec<(&Track, Rgb)>, Scale); 8] = [
            (vec![(&r.cpu, one)], Scale::Percent),
            (vec![(&r.ram, one)], Scale::Percent),
            (vec![(&r.gpu, one)], Scale::Percent),
            (vec![(&r.down, one), (&r.up, two)], Scale::Rate { most, top: r.net_top }),
            (vec![(&r.rcpu, one)], Scale::Percent),
            (vec![(&r.rram, one)], Scale::Percent),
            (vec![(&r.rgpu, one)], Scale::Percent),
            (vec![(&r.rdown, one), (&r.rup, two)], Scale::Rate { most: other_most, top: None }),
        ];
        let h = self.px(GRAPH_HEIGHT);
        let y = (self.out.h - h) / 2;
        for cell in cells(layout, Self::want(r)) {
            let (lines, scale) = &graphs[cell.meter];
            let area = (self.px(cell.graph), y, self.px(cell.graph_width), h);
            self.graph(lines, area, *scale, r.light, glide, r.seq);
        }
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
        }
    }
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

/// What each meter's hover note says: the figures that the slim layout leaves out, in words.
pub fn notes(r: &Readings) -> [String; 8] {
    let pct = |t: &Track| t.last().map_or("\u{2013}".to_string(), |v| format!("{v:.0}%"));
    let heat = |i: usize| r.heat[i].as_ref().map(|h| format!(", {}", h.0)).unwrap_or_default();
    let line = |name: &str, t: &Track, i: usize| format!("{name} {}{}", pct(t), heat(i));
    let speeds = |n: Option<(f64, f64)>| {
        n.map_or(tr("Download and upload: no reading").into(), |n| fill("Download {0}\nUpload {1}", &[&fmt_rate(n.0), &fmt_rate(n.1)]))
    };
    let host = r.remote_host.clone().unwrap_or_else(|| tr("The other computer").into());
    let mut cpu = line("CPU", &r.cpu, crate::place::CPU);
    if let Some(p) = r.processes {
        cpu += &format!("\n{}", fill("{0} processes", &[&p]));
    }
    let mut ram = line("RAM", &r.ram, crate::place::RAM);
    if let Some(m) = r.ram_detail {
        ram += &format!("\n{}", of(m, false));
    }
    let mut gpu = line("GPU", &r.gpu, crate::place::GPU);
    if let Some(m) = r.gpu_detail {
        gpu += &format!("\n{}", of(m, true));
    }
    let mut net = speeds(r.net_detail);
    if let Some(top) = r.net_top {
        net += &format!("\n{}", fill("Top speed {0}", &[&fmt_rate(top)]));
    }
    let mut rram = line("RAM", &r.rram, crate::remote::RAM);
    if let Some(m) = r.remote_ram {
        rram += &format!("\n{}", of(m, false));
    }
    let mut rgpu = line("GPU", &r.rgpu, crate::remote::GPU);
    if let Some(m) = r.remote_gpu {
        rgpu += &format!("\n{}", of(m, true));
    }
    [
        cpu,
        ram,
        gpu,
        net,
        format!("{host}\n{}", line("CPU", &r.rcpu, crate::remote::CPU)),
        format!("{host}\n{rram}"),
        format!("{host}\n{rgpu}"),
        format!("{host}\n{}", speeds(r.remote_net)),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn contrast(a: Rgb, b: Rgb) -> f64 {
        let part = |v: u8| {
            let v = v as f64 / 255.0;
            if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
        };
        let bright = |c: Rgb| 0.2126 * part(c.0) + 0.7152 * part(c.1) + 0.0722 * part(c.2) + 0.05;
        (bright(a) / bright(b)).max(bright(b) / bright(a))
    }

    #[test]
    fn heat_runs_blue_green_red_and_stays_readable() {
        assert_eq!(heat_color(0.0, false), (0x7c, 0xb8, 0xff));
        assert_eq!(heat_color(0.5, false), green(false));
        assert_eq!(heat_color(1.0, false), (0xff, 0x6b, 0x66));
        for step in 0..=20 {
            let warmth = step as f64 / 20.0;
            assert!(contrast(heat_color(warmth, false), (0x20, 0x20, 0x20)) > 4.5, "dark {warmth}");
            assert!(contrast(heat_color(warmth, true), (0xee, 0xee, 0xee)) > 4.5, "light {warmth}");
        }
    }

    #[test]
    #[ignore = "writes a picture of the meters with another computer's beside them; set WIDGET_PICTURE"]
    fn widget_picture() {
        use crate::place::width;
        let eight = Modules(0b1111_1111);
        let warm = 1 << 0 | 1 << 2 | 1 << 4 | 1 << 6;
        let mut r = Readings { modules: eight, warm, graphs: true, processes: Some(312), ..Default::default() };
        for i in 0..60 {
            let wave = (i as f64 / 6.0).sin();
            r.cpu.push(Some(30.0 + 20.0 * wave));
            r.ram.push(Some(48.0));
            r.gpu.push(Some(10.0 + 5.0 * wave));
            r.net.push(Some(2e6 * (1.0 + wave)));
            r.down.push(Some(1.8e6 * (1.0 + wave)));
            r.up.push(Some(2e5 * (1.2 - wave)));
            r.rdown.push(Some(3e6 + 1e6 * wave));
            r.rup.push(Some(4e5 - 1e5 * wave));
            r.rcpu.push(Some(15.0 + 8.0 * wave));
            r.rram.push(Some(66.0));
            r.rgpu.push(Some(40.0 + 30.0 * wave));
            r.rnet.push(Some(3.5e6 + 1e6 * wave));
        }
        r.ram_detail = Some(Memory { used: 15 << 30, total: 32 << 30 });
        r.gpu_detail = Some(Memory { used: 2 << 30, total: 8 << 30 });
        r.net_detail = Some((1.6e6, 2.4e5));
        r.remote_ram = Some(Memory { used: 11 << 30, total: 16 << 30 });
        r.remote_net = Some((3.2e6, 4.4e5));
        r.remote_host = Some(std::env::var("WIDGET_HOST").unwrap_or("home-server".into()));
        r.heat[0] = Some(("62°C".into(), 0.3));
        r.heat[2] = Some(("58°C".into(), 0.5));
        r.heat[crate::remote::CPU] = Some(("65°C".into(), 0.35));
        r.heat[crate::remote::GPU] = Some(("88°C".into(), 0.9));
        r.seq = 61;
        let want = Want { modules: eight, warm, graphs: true };
        let layouts = [Layout::Full(crate::place::GRAPH_MOST), Layout::Full(16), Layout::Compact];
        let w = layouts.iter().map(|l| width(*l, want)).max().unwrap();
        // WIDGET_SCALE 2 draws the picture at twice the size, as a 200% screen shows it.
        let scale: f32 = std::env::var("WIDGET_SCALE").ok().and_then(|s| s.parse().ok()).unwrap_or(1.0);
        let (w, h) = ((w as f32 * scale).round() as i32, (48.0 * scale).round() as i32);
        let mut rows = Vec::new();
        for light in [false, true] {
            r.light = light;
            let paper: u32 = if light { 0xeeeeee } else { 0x202020 };
            for layout in layouts {
                let mut p = unsafe { Painter::new(w, h, scale) }.unwrap();
                p.draw(&r, layout, true, 1.0);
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
        let mut file = format!("P6 {w} {} 255\n", h * 6).into_bytes();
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
        use crate::place::{TEXT, WARM_TEXT};
        let mut p = unsafe { Painter::new(400, 48, 1.0) }.unwrap();
        let (bold, small) = (p.bold, p.small);
        let mut wide = |s: &str, font: HFONT| p.text(s, 0, 0, None, font, (255, 255, 255));
        let name_and_heat = ["CPU", "GPU"].iter().map(|n| wide(n, small) + 5 + wide("188°F", small)).max().unwrap();
        assert!(name_and_heat <= WARM_TEXT, "name and temperature {name_and_heat}");
        let value = wide("100%", bold);
        assert!(value <= TEXT[0], "value {value}");
        for speed in ["\u{2193} 999 KB/s", "\u{2191} 999 MB/s", "\u{2193} 9.9 GB/s"] {
            let w = wide(speed, small);
            assert!(w <= TEXT[NET], "{speed} is {w}");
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
