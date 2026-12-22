//! Where each window was last put, kept beside the settings so that it opens there again after a restart or an
//! update. Uninstalling forgets it with the rest. A place on a screen that is no longer there is not used.

use crate::remote::{read_text, save_text};
use crate::Name;
use windows::Win32::Foundation::{HWND, POINT, RECT};
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromPoint, MonitorFromRect, MONITORINFO, MONITOR_DEFAULTTONEAREST, MONITOR_DEFAULTTONULL};
use windows::Win32::UI::WindowsAndMessaging::{
    GetCursorPos, GetWindowPlacement, GetWindowRect, IsIconic, IsZoomed, SetWindowPos, SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER,
    WINDOWPLACEMENT, WPF_RESTORETOMAXIMIZED,
};

/// The numbers kept under a name, if there are exactly `count` of them.
pub fn read(name: Name, count: usize) -> Option<Vec<i32>> {
    numbers(&read_text(name), count)
}

pub fn save(name: Name, values: &[i32]) {
    let text: Vec<String> = values.iter().map(|v| v.to_string()).collect();
    let _ = save_text(name, &text.join(","));
}

fn numbers(text: &str, count: usize) -> Option<Vec<i32>> {
    let values: Vec<i32> = text.split(',').map(|v| v.trim().parse().ok()).collect::<Option<_>>()?;
    (values.len() == count).then_some(values)
}

/// Whether a point lies on a screen that is there now.
pub fn on_a_screen(x: i32, y: i32) -> bool {
    unsafe { !MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONULL).is_invalid() }
}

/// Whether some of a rectangle lies on a screen that is there now.
pub fn touches_a_screen(r: &RECT) -> bool {
    unsafe { !MonitorFromRect(r, MONITOR_DEFAULTTONULL).is_invalid() }
}

/// The place to keep for a window a person sizes, on the screen: where the window is now, 1 if it is maximized, and
/// where it was set by hand. Snapped to a side or a corner, the first is the snapped place and the last the place and
/// size from before the snap, which Windows returns to when the window is dragged away; maximized or minimized, both are
/// the place it returns to.
pub unsafe fn place_of(window: HWND) -> Option<[i32; 9]> {
    let mut place = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
    GetWindowPlacement(window, &mut place).ok()?;
    let maximized = IsZoomed(window).as_bool() || (IsIconic(window).as_bool() && place.flags.contains(WPF_RESTORETOMAXIMIZED));
    // Windows gives the place set by hand counted from the work area's corner, not the screen's.
    let mut normal = place.rcNormalPosition;
    let mut screen = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    let _ = GetMonitorInfoW(MonitorFromRect(&normal, MONITOR_DEFAULTTONEAREST), &mut screen);
    let (dx, dy) = (screen.rcWork.left - screen.rcMonitor.left, screen.rcWork.top - screen.rcMonitor.top);
    normal = RECT { left: normal.left + dx, top: normal.top + dy, right: normal.right + dx, bottom: normal.bottom + dy };
    let mut r = RECT::default();
    if maximized || IsIconic(window).as_bool() || GetWindowRect(window, &mut r).is_err() {
        r = normal;
    } else if let Some((_, w, h)) = UNSNAP.lock().unwrap().filter(|u| u.0 == window.0 as isize) {
        // Put back snapped and not dragged since: its own size is still the one from before.
        normal = RECT { left: r.left, top: r.top, right: r.left + w, bottom: r.top + h };
    }
    Some([r.left, r.top, r.right, r.bottom, maximized as i32, normal.left, normal.top, normal.right, normal.bottom])
}

/// A window put back in a snapped place, and the size it was set to by hand, which it takes again when dragged away.
static UNSNAP: std::sync::Mutex<Option<(isize, i32, i32)>> = std::sync::Mutex::new(None);

/// While a window is dragged: one put back in a snapped place takes its own size again, as a snapped window does, under
/// the pointer where it was taken. True when the place was changed.
pub unsafe fn moving(window: HWND, r: &mut RECT) -> bool {
    let mut unsnap = UNSNAP.lock().unwrap();
    let Some((_, w, h)) = unsnap.filter(|u| u.0 == window.0 as isize) else { return false };
    *unsnap = None;
    let mut cursor = POINT::default();
    if GetCursorPos(&mut cursor).is_err() {
        return false;
    }
    *r = unsnapped(*r, cursor, (w, h));
    true
}

/// A window resized by its edge keeps that size, snapped or not.
pub fn sizing(window: HWND) {
    let mut unsnap = UNSNAP.lock().unwrap();
    if unsnap.is_some_and(|u| u.0 == window.0 as isize) {
        *unsnap = None;
    }
}

/// The place a dragged snapped window takes at its own size: its top where it is, and the pointer as far across it.
fn unsnapped(r: RECT, cursor: POINT, (w, h): (i32, i32)) -> RECT {
    let across = (r.right - r.left).max(1) as f64;
    let part = ((cursor.x - r.left) as f64 / across).clamp(0.0, 1.0);
    let left = cursor.x - (part * w as f64).round() as i32;
    RECT { left, top: r.top, right: left + w, bottom: r.top + h }
}

/// Puts a window where it was kept, no smaller than given, if some of that is on a screen that is there now. Whether
/// it was maximized is the caller's to show.
pub unsafe fn restore(window: HWND, v: &[i32], least: (i32, i32)) -> bool {
    let r = RECT { left: v[0], top: v[1], right: v[2], bottom: v[3] };
    if v.len() < 4 || r.right - r.left < least.0 || r.bottom - r.top < least.1 || !touches_a_screen(&r) {
        return false;
    }
    // Moved first, so that it takes that screen's scale, then given its size.
    let flags = SWP_NOZORDER | SWP_NOACTIVATE;
    let _ = SetWindowPos(window, None, r.left, r.top, 0, 0, flags | SWP_NOSIZE);
    if SetWindowPos(window, None, r.left, r.top, r.right - r.left, r.bottom - r.top, flags).is_err() {
        return false;
    }
    // Put back snapped: the size set by hand waits for the first drag.
    if let [.., 0, nl, nt, nr, nb] = v[..] {
        let (w, h) = (nr - nl, nb - nt);
        if w >= least.0 && h >= least.1 && (w, h) != (r.right - r.left, r.bottom - r.top) {
            *UNSNAP.lock().unwrap() = Some((window.0 as isize, w, h));
        }
    }
    true
}

/// A kept place: the full one, or one kept by an earlier trial with the place set by hand left out.
pub fn read_place(name: Name) -> Option<Vec<i32>> {
    read(name, 9).or_else(|| read(name, 5))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_snapped_window_dragged_away_takes_its_own_size_under_the_pointer() {
        // Snapped to the left half, 960 by 1200; taken by the title bar a quarter of the way across.
        let r = RECT { left: 100, top: 50, right: 1060, bottom: 1250 };
        let back = unsnapped(r, POINT { x: 340, y: 60 }, (800, 600));
        assert_eq!((back.right - back.left, back.bottom - back.top), (800, 600));
        assert_eq!((back.left, back.top), (140, 50), "the pointer stays a quarter of the way across");
    }

    #[test]
    fn only_a_whole_place_is_read() {
        assert_eq!(numbers("10,-20,300,400", 4), Some(vec![10, -20, 300, 400]));
        assert_eq!(numbers(" 5, 6 ", 2), Some(vec![5, 6]));
        assert_eq!(numbers("", 2), None);
        assert_eq!(numbers("1,2,3", 2), None);
        assert_eq!(numbers("1,x", 2), None);
        assert_eq!(numbers("1,99999999999", 2), None);
    }
}
