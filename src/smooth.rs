//! Rounded boxes and round dots with smooth edges, for the windows' own controls. Windows' RoundRect and Ellipse colour
//! each pixel wholly or not at all, so their curves come out stepped, above all at 100% scale. Here each pixel at an
//! edge is blended by how much of it the shape covers.

use crate::paint::Rgb;
use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Gdi::*;

/// How much of a pixel lies inside a rounded box, from 0 to 1. The pixel is given by its middle, the box by its size,
/// both from the box's own corner.
fn cover(x: f32, y: f32, w: f32, h: f32, radius: f32) -> f32 {
    let r = radius.min(w / 2.0).min(h / 2.0).max(0.0);
    let qx = (x - w / 2.0).abs() - (w / 2.0 - r);
    let qy = (y - h / 2.0).abs() - (h / 2.0 - r);
    let d = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt() + qx.max(qy).min(0.0) - r;
    (0.5 - d).clamp(0.0, 1.0)
}

/// The box's pixels, premultiplied, top row first: its fill, inside an edge of the given width.
fn pixels(w: i32, h: i32, fill: Rgb, edge: Option<(Rgb, i32)>, radius: f32) -> Vec<u32> {
    let (fw, fh) = (w as f32, h as f32);
    let (edge_color, width) = edge.map_or((fill, 0.0), |(c, t)| (c, t as f32));
    let mut all = Vec::with_capacity((w * h) as usize);
    for y in 0..h {
        for x in 0..w {
            let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
            let whole = cover(px, py, fw, fh, radius);
            let inner = if width > 0.0 {
                cover(px - width, py - width, fw - 2.0 * width, fh - 2.0 * width, radius - width).min(whole)
            } else {
                whole
            };
            let part = |f: u8, e: u8| (f as f32 * inner + e as f32 * (whole - inner)).round() as u32;
            let (r, g, b) = (part(fill.0, edge_color.0), part(fill.1, edge_color.1), part(fill.2, edge_color.2));
            all.push(((whole * 255.0).round() as u32) << 24 | r << 16 | g << 8 | b);
        }
    }
    all
}

/// Draws a rounded box over what is there. `corner` is the width of a whole corner curve, as RoundRect takes it: twice
/// the radius. A corner as wide as the box makes a circle.
///
/// Only the corners need to be blended. A large box is drawn from a small one, of which the four corners are placed and
/// the straight parts between them filled, so a card costs no more than a button.
pub unsafe fn rounded(dc: HDC, r: RECT, fill: Rgb, edge: Option<(Rgb, i32)>, corner: i32) {
    let (w, h) = (r.right - r.left, r.bottom - r.top);
    // Nothing of it is seen where only a strip of the window is drawn.
    if w <= 0 || h <= 0 || w > 8192 || h > 8192 || !RectVisible(dc, &r).as_bool() {
        return;
    }
    let width = edge.map_or(0, |e| e.1);
    let part = corner / 2 + width + 2;
    let (small_w, small_h) = (w.min(2 * part), h.min(2 * part));
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: small_w,
            biHeight: -small_h,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let memory = CreateCompatibleDC(Some(dc));
    let mut bits = std::ptr::null_mut();
    if let Ok(bitmap) = CreateDIBSection(Some(memory), &info, DIB_RGB_COLORS, &mut bits, None, 0) {
        let drawn = pixels(small_w, small_h, fill, edge, corner as f32 / 2.0);
        std::ptr::copy_nonoverlapping(drawn.as_ptr(), bits as *mut u32, drawn.len());
        let old = SelectObject(memory, bitmap.into());
        let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 };
        // Where each part of the small box goes: whole along a side that is short, in two halves along a long one.
        let halves = |small: i32, long: i32| if small == long { vec![(0, 0, small)] } else { vec![(0, 0, part), (part, long - part, part)] };
        for (from_x, x, wide) in halves(small_w, w) {
            for (from_y, y, high) in halves(small_h, h) {
                let _ = AlphaBlend(dc, r.left + x, r.top + y, wide, high, memory, from_x, from_y, wide, high, blend);
            }
        }
        SelectObject(memory, old);
        let _ = DeleteObject(bitmap.into());
        // Between the corners: the edge along each side, and the fill inside it.
        let brush = |c: Rgb| CreateSolidBrush(crate::look::gdi(c));
        let (inside, around) = (brush(fill), brush(edge.map_or(fill, |e| e.0)));
        let put = |l: i32, t: i32, rr: i32, b: i32, with: HBRUSH| {
            if l < rr && t < b {
                FillRect(dc, &RECT { left: r.left + l, top: r.top + t, right: r.left + rr, bottom: r.top + b }, with);
            }
        };
        let (x0, x1) = if small_w < w { (part, w - part) } else { (0, 0) };
        let (y0, y1) = if small_h < h { (part, h - part) } else { (0, 0) };
        if small_w < w {
            put(x0, 0, x1, width, around);
            put(x0, h - width, x1, h, around);
            put(x0, width, x1, h - width, inside);
        }
        if small_h < h {
            for (l, rr, left) in if small_w < w { vec![(0, part, true), (w - part, w, false)] } else { vec![(0, w / 2, true), (w / 2, w, false)] } {
                let (edge_l, edge_r) = if left { (l, l + width) } else { (rr - width, rr) };
                put(edge_l, y0, edge_r, y1, around);
                put(if left { edge_r } else { l }, y0, if left { rr } else { edge_l }, y1, inside);
            }
        }
        let _ = DeleteObject(inside.into());
        let _ = DeleteObject(around.into());
    }
    let _ = DeleteDC(memory);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A box drawn from its corners is the box computed pixel by pixel, whichever of its sides are short.
    #[test]
    fn a_large_box_is_the_same_drawn_from_its_corners() {
        unsafe {
            for (w, h, corner, edge) in [(300, 120, 12, 1), (300, 120, 24, 2), (40, 20, 20, 1), (12, 12, 12, 0), (200, 28, 8, 1), (6, 90, 3, 0), (90, 22, 16, 1), (21, 80, 8, 2)] {
                let edge = (edge > 0).then_some(((200, 100, 50), edge));
                let screen = GetDC(None);
                let dc = CreateCompatibleDC(Some(screen));
                let bitmap = CreateCompatibleBitmap(screen, w, h);
                let old = SelectObject(dc, bitmap.into());
                let _ = PatBlt(dc, 0, 0, w, h, BLACKNESS);
                rounded(dc, RECT { left: 0, top: 0, right: w, bottom: h }, (10, 20, 30), edge, corner);
                for (i, wanted) in pixels(w, h, (10, 20, 30), edge, corner as f32 / 2.0).iter().enumerate() {
                    let got = GetPixel(dc, i as i32 % w, i as i32 / w).0;
                    let near = |a: u32, b: u32| a.abs_diff(b) <= 4;
                    let (r, g, b) = (got & 255, got >> 8 & 255, got >> 16 & 255);
                    assert!(near(r, wanted >> 16 & 255) && near(g, wanted >> 8 & 255) && near(b, wanted & 255), "{w}x{h} corner {corner} at {},{}: {got:x} {wanted:x}", i as i32 % w, i as i32 / w);
                }
                SelectObject(dc, old);
                let _ = DeleteObject(bitmap.into());
                let _ = DeleteDC(dc);
                ReleaseDC(None, screen);
            }
        }
    }

    /// The curves have pixels that are partly covered, which is what makes them smooth; the middle and the straight
    /// edges are whole, and nothing is drawn outside the corners.
    #[test]
    fn the_corners_are_smooth_and_the_rest_is_whole() {
        for (w, h, corner) in [(40, 20, 20), (12, 12, 12), (70, 35, 35), (300, 120, 12)] {
            let p = pixels(w, h, (10, 20, 30), Some(((200, 100, 50), 1)), corner as f32 / 2.0);
            let alpha = |x: i32, y: i32| p[(y * w + x) as usize] >> 24;
            assert_eq!(alpha(0, 0), 0, "{w}x{h}");
            assert!(alpha(w / 2, 0) > 240 && alpha(0, h / 2) > 240);
            assert_eq!(p[(h / 2 * w + w / 2) as usize], 0xff0a141e);
            let partly = p.iter().filter(|v| (1..255).contains(&(*v >> 24))).count();
            assert!(partly >= 8, "{w}x{h}: {partly}");
            // The same at all four corners.
            for y in 0..h {
                for x in 0..w {
                    assert_eq!(alpha(x, y), alpha(w - 1 - x, y));
                    assert_eq!(alpha(x, y), alpha(x, h - 1 - y));
                }
            }
            // Premultiplied: no colour is stronger than its own cover.
            assert!(p.iter().all(|v| (v >> 16 & 255) <= (v >> 24) + 1));
        }
    }
}
