use crate::place::{Gap, Layout, Modules, COMPACT, GAP, GRAPH_GAP, MARGIN, NAMES, NET, TEXT};
use crate::sample::{fmt_gb, fmt_rate, Memory, Track};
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
    pub net: Track,
    pub ram_detail: Option<Memory>,
    pub gpu_detail: Option<Memory>,
    pub net_detail: Option<(f64, f64)>,
    pub net_top: Option<f64>,
    pub heat: [Option<(String, f64)>; 4],
    pub processes: Option<u32>,
    pub light: bool,
    pub gaps: Vec<Gap>,
    pub modules: Modules,
    pub seq: u64,
    pub at: Option<std::time::Instant>,
}

const LINE: i32 = 13;
const CONTENT_HEIGHT: i32 = 40;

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

fn heat_color(warmth: f64, light: bool) -> Rgb {
    let (orange, red): (Rgb, Rgb) =
        if light { ((0xa3, 0x52, 0x00), (0xc2, 0x1f, 0x2d)) } else { ((0xff, 0xa9, 0x3f), (0xff, 0x6b, 0x66)) };
    let (from, to, part) =
        if warmth < 0.5 { (green(light), orange, warmth * 2.0) } else { (orange, red, warmth * 2.0 - 1.0) };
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
        Some(Painter { out, mask, bold: font(12.0, 600), small: font(11.0, 400), scale, still: Vec::new() })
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

    fn graph(&mut self, t: &Track, area: (i32, i32, i32, i32), scale: Scale, light: bool, glide: f32) {
        let (x, y, w, h) = area;
        let (line, peak, grid): (Rgb, Rgb, Rgb) = if light {
            ((0x9a, 0x64, 0x00), (0xb8, 0x3a, 0x44), (0x54, 0x65, 0x7f))
        } else {
            ((0xe2, 0xb0, 0x57), (0xf0, 0x9a, 0xa0), (0xa7, 0xb9, 0xd3))
        };
        let y_of = |v: f64| y as f32 + 1.0 + (1.0 - scale.share(v) as f32) * (h - 3) as f32;
        self.hline(x, x + w, y + h / 2, grid, 0.20);
        if let Some(p) = t.peak {
            self.hline(x, x + w, y_of(p).round() as i32, peak, 0.45);
        }
        if let Scale::Rate { top: Some(top), .. } = scale {
            self.hline(x, x + w, y_of(top).round() as i32, green(light), 0.9);
        }
        let step = 2.0 * self.scale;
        let right = (x + w - 1) as f32 + (1.0 - glide) * step;
        let n = t.values.len();
        let points: Vec<Option<(f32, f32)>> = t
            .values
            .iter()
            .enumerate()
            .map(|(i, v)| v.map(|v| (right - (n - 1 - i) as f32 * step, y_of(v))))
            .collect();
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
                blend(&mut self.out.pixels()[(yy * cw + xx) as usize], line, c);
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

    fn draw_words(&mut self, r: &Readings, layout: Layout) {
        let (ink, soft): (Rgb, Rgb) = if r.light {
            ((0x1a, 0x1a, 0x1a), (0x55, 0x55, 0x5c))
        } else {
            ((0xff, 0xff, 0xff), (0xbd, 0xb8, 0xc8))
        };
        let pct = |t: &Track| t.last().map(|v| format!("{v:.0}%"));
        let net = r.net_detail;
        let cells = [
            (pct(&r.cpu), r.processes.map(|p| format!("{p} P")), None),
            (pct(&r.ram), r.ram_detail.map(fmt_gb), None),
            (pct(&r.gpu), r.gpu_detail.map(fmt_gb), None),
            (
                net.map(|n| format!("↓ {}", fmt_rate(n.0))),
                net.map(|n| format!("↑ {}", fmt_rate(n.1))),
                r.net_top,
            ),
        ];
        let (bold, small) = (self.bold, self.small);
        let h = self.out.h;
        let top = (h - self.px(32)) / 2;
        let second = top + self.px(16);
        let mut x = self.px(MARGIN);
        for (i, (value, detail, top_speed)) in cells.into_iter().enumerate() {
            if !r.modules.has(i) {
                continue;
            }
            let name = NAMES[i];
            let value = value.as_deref().unwrap_or("–");
            let detail = detail.as_deref().unwrap_or("");
            if let Layout::Full(graph) = layout {
                let w = self.px(TEXT[i]);
                let line = self.px(LINE);
                let first = (h - line * 2 - self.px(15)) / 2;
                let below = if i == NET { ink } else { soft };
                let font = if i == NET { small } else { bold };
                let after = self.text(name, x, first, None, small, soft);
                if let Some((heat, warmth)) = &r.heat[i] {
                    let color = heat_color(*warmth, r.light);
                    self.text(heat, after + self.px(5), first, None, small, color);
                }
                if let Some(top) = top_speed {
                    self.text(&fmt_rate(top), x, first, Some(x + w), small, green(r.light));
                }
                self.text(value, x, first + line, None, font, ink);
                self.text(detail, x, first + line * 2, None, small, below);
                x += w + self.px(GRAPH_GAP);
                x += self.px(graph) + self.px(GAP);
            } else {
                if i == NET {
                    self.text(value, x, top, None, small, ink);
                    self.text(detail, x, second, None, small, ink);
                } else {
                    self.text(name, x, top, None, small, soft);
                    self.text(value, x, second, None, bold, ink);
                }
                x += self.px(COMPACT[i]) + self.px(GAP);
            }
        }
    }

    fn draw_graphs(&mut self, r: &Readings, layout: Layout, glide: f32) {
        let Layout::Full(graph) = layout else { return };
        let most = r.net.peak.unwrap_or(0.0).max(r.net_top.unwrap_or(0.0)).max(10240.0);
        let graphs = [
            (&r.cpu, Scale::Percent),
            (&r.ram, Scale::Percent),
            (&r.gpu, Scale::Percent),
            (&r.net, Scale::Rate { most, top: r.net_top }),
        ];
        let (w, h) = (self.px(graph), self.px(CONTENT_HEIGHT));
        let y = (self.out.h - h) / 2;
        let mut x = self.px(MARGIN);
        for (i, (track, scale)) in graphs.into_iter().enumerate() {
            if !r.modules.has(i) {
                continue;
            }
            x += self.px(TEXT[i]) + self.px(GRAPH_GAP);
            self.graph(track, (x, y, w, h), scale, r.light, glide);
            x += w + self.px(GAP);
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
    fn heat_runs_green_orange_red_and_stays_readable() {
        assert_eq!(heat_color(0.0, false), green(false));
        assert_eq!(heat_color(0.5, false), (0xff, 0xa9, 0x3f));
        assert_eq!(heat_color(1.0, false), (0xff, 0x6b, 0x66));
        for step in 0..=20 {
            let warmth = step as f64 / 20.0;
            assert!(contrast(heat_color(warmth, false), (0x20, 0x20, 0x20)) > 4.5, "dark {warmth}");
            assert!(contrast(heat_color(warmth, true), (0xee, 0xee, 0xee)) > 4.5, "light {warmth}");
        }
    }

    #[test]
    #[ignore = "writes a picture; run with --ignored"]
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

    #[test]
    fn everyday_traffic_still_shows_under_a_high_top_speed() {
        let scale = Scale::Rate { most: 40e6, top: Some(40e6) };
        assert_eq!((scale.share(0.0), scale.share(40e6), scale.share(90e6)), (0.0, 1.0, 1.0));
        assert!(scale.share(5.0 * 1024.0) > 0.1);
        assert!(scale.share(1e6) < scale.share(1e7));
    }
}
