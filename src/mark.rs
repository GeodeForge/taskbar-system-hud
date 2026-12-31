//! The gold triangle that says something needs a look (alert.rs): point down, with a thin dark outline. It sits in the
//! top right corner of the icon by the clock, and over the middle of a computer's name under its mini bars. It
//! pulses, or stands still at full strength where Windows' "Animation effects" are off, until it has been seen.

use crate::paint::Rgb;

pub const GOLD: Rgb = (0xf5, 0xb8, 0x00);
pub const OUTLINE: Rgb = (0x11, 0x11, 0x11);
/// Its height for its width.
pub const TALL: f32 = 14.0 / 16.0;
/// One pulse of the icon's triangle, and how faint it gets.
const ICON_SECONDS: f32 = 1.6;
const ICON_FAINT: f32 = 0.2;
/// One round of the triangle over a name: it swells in for nearly a quarter of it, fades for as long, and the name
/// stands alone for the rest, about three of the five and a half seconds.
const NAME_SECONDS: f32 = 5.5;
const NAME_SWELL: f32 = 0.24;

fn clock() -> f32 {
    static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    (START.get_or_init(std::time::Instant::now).elapsed().as_secs_f64() % 1000.0 * 1.0) as f32
}

fn eased(part: f32) -> f32 {
    (1.0 - (part.clamp(0.0, 1.0) * std::f32::consts::PI).cos()) / 2.0
}

fn icon_at(seconds: f32) -> f32 {
    let part = (seconds / ICON_SECONDS).fract();
    ICON_FAINT + (1.0 - ICON_FAINT) * eased(1.0 - (part * 2.0 - 1.0).abs())
}

fn name_at(seconds: f32) -> f32 {
    let part = (seconds / NAME_SECONDS).fract();
    eased(1.0 - part.min(1.0 - part) / NAME_SWELL)
}

fn strength(at: fn(f32) -> f32, seconds: f32, moving: bool) -> f32 {
    if moving { at(seconds) } else { 1.0 }
}

/// How strongly the icon's triangle shows now, and the one over a name. `moving` says whether Windows lets things move.
pub fn icon_now(moving: bool) -> f32 {
    strength(icon_at, clock(), moving)
}

pub fn name_now(moving: bool) -> f32 {
    strength(name_at, clock(), moving)
}

/// How much of a pixel the triangle's gold and its outline cover. The pixel is given by its middle, from the top left
/// corner of the triangle's own box, which is `width` wide.
pub fn cover(x: f32, y: f32, width: f32) -> (f32, f32) {
    let unit = width / 16.0;
    // The corners in a box of 16 by 14.
    let corners = [(1.0, 1.0), (15.0, 1.0), (8.0, 13.0)].map(|(a, b): (f32, f32)| (a * unit, b * unit));
    let mut outside = f32::MIN;
    let mut nearest = f32::MAX;
    for i in 0..3 {
        let (a, b) = (corners[i], corners[(i + 1) % 3]);
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let length = (dx * dx + dy * dy).sqrt();
        // Clockwise on the screen, so the inside is on the right of each side.
        outside = outside.max(((x - a.0) * dy - (y - a.1) * dx) / length);
        let k = (((x - a.0) * dx + (y - a.1) * dy) / (length * length)).clamp(0.0, 1.0);
        nearest = nearest.min(((x - a.0 - k * dx).powi(2) + (y - a.1 - k * dy).powi(2)).sqrt());
    }
    let d = if outside <= 0.0 { -nearest } else { nearest };
    // The outline is centred on the shape's edge, at least a pixel wide.
    let half = (unit / 2.0).max(0.5);
    let whole = (half + 0.5 - d).clamp(0.0, 1.0);
    let gold = (0.5 - d - half).clamp(0.0, 1.0);
    (gold, (whole - gold).max(0.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_triangle_points_down_with_a_dark_edge() {
        for width in [8.0f32, 12.0, 16.0, 32.0] {
            let row = |part: f32| (0..width as i32).map(|x| { let c = cover(x as f32 + 0.5, width * TALL * part, width); c.0 + c.1 }).sum::<f32>();
            assert!(row(0.15) > row(0.5) && row(0.5) > row(0.85), "{width}: narrower downward");
            assert!(cover(width / 2.0, width * 0.3, width).0 > 0.9, "{width}: gold in the middle");
            assert!(cover(0.2, width * TALL - 0.2, width) == (0.0, 0.0), "{width}: nothing beside the point");
            let edge: f32 = (0..width as i32).map(|x| cover(x as f32 + 0.5, width * 0.4, width).1).sum();
            assert!(edge > 0.8, "{width}: {edge}");
        }
    }

    /// With Windows' "Animation effects" off, neither moves, and both show at full strength.
    #[test]
    fn it_stands_still_when_windows_says_so() {
        for i in 0..600 {
            let t = i as f32 / 100.0;
            assert_eq!((strength(icon_at, t, false), strength(name_at, t, false)), (1.0, 1.0), "{t}");
            assert_eq!((strength(icon_at, t, true), strength(name_at, t, true)), (icon_at(t), name_at(t)), "{t}");
        }
    }

    /// The icon's never goes out; the one over a name leaves the name alone for more than half of each round, and
    /// neither jumps from one picture to the next.
    #[test]
    fn the_pulses_are_smooth_and_leave_the_name_readable() {
        let steps: Vec<f32> = (0..=550).map(|i| name_at(i as f32 / 100.0)).collect();
        assert!(steps[0] > 0.99 && steps.iter().filter(|v| **v == 0.0).count() > 270);
        assert!(steps.windows(2).all(|w| (w[0] - w[1]).abs() < 0.02));
        let icon: Vec<f32> = (0..=160).map(|i| icon_at(i as f32 / 100.0)).collect();
        assert!(icon.iter().all(|v| (0.19..=1.0).contains(v)) && icon.iter().any(|v| *v > 0.99));
        assert!(icon.windows(2).all(|w| (w[0] - w[1]).abs() < 0.03));
    }
}
