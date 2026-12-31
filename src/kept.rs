//! Where each window was last put, kept beside the settings so that it opens there again after a restart or an
//! update. Uninstalling forgets it with the rest. A place on a screen that is no longer there, or that is smaller now, is
//! brought into view for the time being, and the person's own one stays the one that is kept.

use crate::remote::{read_text, save_text};
use crate::Name;
use windows::Win32::Foundation::{HWND, POINT, RECT};
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromPoint, MonitorFromRect, MONITORINFO, MONITOR_DEFAULTTONEAREST, MONITOR_DEFAULTTONULL};
use windows::Win32::UI::WindowsAndMessaging::{
    GetCursorPos, GetWindowPlacement, GetWindowRect, IsIconic, IsWindow, IsZoomed, SetWindowPos, SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER,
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

/// A place as this screen can show it. One of which at least half shows each way, with its title bar, stays as it was, also when
/// an edge is off the screen, as a snapped window's thin border is. One kept from a larger or another screen, of which
/// only a strip would show, is brought wholly into the room there is, and made smaller if it has to be.
fn in_reach(r: RECT, room: RECT) -> RECT {
    let (w, h) = (r.right - r.left, r.bottom - r.top);
    let across = r.right.min(room.right) - r.left.max(room.left);
    let down = r.bottom.min(room.bottom) - r.top.max(room.top);
    if across * 2 >= w && down * 2 >= h && r.top >= room.top - 16 {
        return r;
    }
    let (w, h) = (w.min(room.right - room.left), h.min(room.bottom - room.top));
    let (left, top) = (crate::within(r.left, room.left, room.right - w), crate::within(r.top, room.top, room.bottom - h));
    RECT { left, top, right: left + w, bottom: top + h }
}

/// The room on the screen nearest to a place.
unsafe fn room_at(r: &RECT) -> Option<RECT> {
    let mut screen = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    GetMonitorInfoW(MonitorFromRect(r, MONITOR_DEFAULTTONEAREST), &mut screen).as_bool().then_some(screen.rcWork)
}

/// A window that was brought into view: where it was put, and the place to keep for it, unless a person moves it. One for
/// each window, since Settings and the log window can both be open as a screen goes.
type Forced = (isize, RECT, Vec<i32>);
static FORCED: std::sync::Mutex<Vec<Forced>> = std::sync::Mutex::new(Vec::new());

unsafe fn forced(window: HWND, own: Vec<i32>) {
    let mut now = RECT::default();
    if GetWindowRect(window, &mut now).is_ok() {
        let mut all = FORCED.lock().unwrap();
        all.retain(|f| f.0 != window.0 as isize && IsWindow(Some(HWND(f.0 as *mut _))).as_bool());
        all.push((window.0 as isize, now, own));
    }
}

/// The place to keep for a window as it closes: where it is, or the person's own one while it is only where the screen
/// forced it. Maximized or not is kept as it is now, on that own place too.
pub unsafe fn place_to_keep(window: HWND) -> Option<Vec<i32>> {
    let now = place_of(window)?;
    let at = RECT { left: now[0], top: now[1], right: now[2], bottom: now[3] };
    let forced = FORCED.lock().unwrap().iter().find(|f| f.0 == window.0 as isize && f.1 == at).cloned();
    let Some((_, _, mut own)) = forced else { return Some(now.to_vec()) };
    if let Some(maximized) = own.get_mut(4) {
        *maximized = now[4];
    }
    Some(own)
}

/// Brings an open window into view after a change of the screens, or when it is asked for again.
pub unsafe fn back_in_view(window: HWND) {
    let mut r = RECT::default();
    if IsZoomed(window).as_bool() || IsIconic(window).as_bool() || GetWindowRect(window, &mut r).is_err() {
        return;
    }
    let Some(to) = room_at(&r).map(|room| in_reach(r, room)).filter(|to| *to != r) else { return };
    let Some(own) = place_to_keep(window) else { return };
    let _ = SetWindowPos(window, None, to.left, to.top, to.right - to.left, to.bottom - to.top, SWP_NOZORDER | SWP_NOACTIVATE);
    forced(window, own);
}

/// Puts a window where it was kept, no smaller than given, and where it can be seen (`in_reach`). Whether it was maximized is the caller's to show.
pub unsafe fn restore(window: HWND, v: &[i32], least: (i32, i32)) -> bool {
    let r = RECT { left: v[0], top: v[1], right: v[2], bottom: v[3] };
    if v.len() < 4 || r.right - r.left < least.0 || r.bottom - r.top < least.1 {
        return false;
    }
    let kept = r;
    let r = room_at(&kept).map_or(kept, |room| in_reach(kept, room));
    // Moved first, so that it takes that screen's scale, then given its size.
    let flags = SWP_NOZORDER | SWP_NOACTIVATE;
    let _ = SetWindowPos(window, None, r.left, r.top, 0, 0, flags | SWP_NOSIZE);
    if SetWindowPos(window, None, r.left, r.top, r.right - r.left, r.bottom - r.top, flags).is_err() {
        return false;
    }
    if r != kept {
        forced(window, v.to_vec());
        return true;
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

    /// Seen on a laptop: a place kept from a wider screen left only a strip of the window in view.
    #[test]
    fn a_place_kept_from_a_wider_screen_comes_back_into_view() {
        let rect = |left, top, right, bottom| RECT { left, top, right, bottom };
        let room = rect(0, 0, 1280, 805);
        assert_eq!(in_reach(rect(1250, 200, 2190, 820), room), rect(340, 185, 1280, 805));
        assert_eq!(in_reach(rect(-900, 100, 40, 700), room), rect(0, 100, 940, 700));
        assert_eq!(in_reach(rect(200, 790, 1140, 1410), room), rect(200, 185, 1140, 805));
        assert_eq!(in_reach(rect(1000, 0, 2920, 1200), room), rect(0, 0, 1280, 805), "larger than the screen");
        // Snapped to the left half, with its thin borders over the edge; and one a person left partly over the side.
        for stays in [rect(-7, 0, 647, 812), rect(700, 60, 1500, 700)] {
            assert_eq!(in_reach(stays, room), stays);
        }
    }

    /// A place the screen forced is not kept in place of the person's own, until the person moves the window.
    #[test]
    fn a_forced_place_does_not_replace_the_persons_own() {
        use windows::Win32::UI::WindowsAndMessaging::{CreateWindowExW, DestroyWindow, WINDOW_EX_STYLE, WS_OVERLAPPEDWINDOW};
        unsafe {
            let window = CreateWindowExW(WINDOW_EX_STYLE(0), windows::core::w!("STATIC"), None, WS_OVERLAPPEDWINDOW, 0, 0, 400, 300, None, None, None, None).unwrap();
            let own = vec![90_000, 90_000, 90_600, 90_500, 0, 90_000, 90_000, 90_600, 90_500];
            assert!(restore(window, &own, (200, 150)));
            let mut r = RECT::default();
            GetWindowRect(window, &mut r).unwrap();
            assert_eq!((in_reach(r, room_at(&r).unwrap()), r.right - r.left), (r, 600));
            assert_eq!(place_to_keep(window), Some(own.clone()));
            back_in_view(window);
            assert_eq!(place_to_keep(window), Some(own));
            SetWindowPos(window, None, r.left - 40, r.top - 40, 600, 500, SWP_NOZORDER | SWP_NOACTIVATE).unwrap();
            assert_eq!(place_to_keep(window).unwrap()[..2], [r.left - 40, r.top - 40]);
            // Pushed out of view, as when a screen goes. Windows puts no window further out than 32767.
            SetWindowPos(window, None, 30_000, 30_000, 600, 500, SWP_NOZORDER | SWP_NOACTIVATE).unwrap();
            back_in_view(window);
            GetWindowRect(window, &mut r).unwrap();
            assert_eq!((in_reach(r, room_at(&r).unwrap()), place_to_keep(window).unwrap()[0]), (r, 30_000));
            // Settings and the log window can both be open as a screen goes, and each keeps its own.
            let other = CreateWindowExW(WINDOW_EX_STYLE(0), windows::core::w!("STATIC"), None, WS_OVERLAPPEDWINDOW, 0, 0, 400, 300, None, None, None, None).unwrap();
            assert!(restore(other, &[70_000, 70_000, 70_500, 70_400, 0, 70_000, 70_000, 70_500, 70_400], (200, 150)));
            assert_eq!([window, other].map(|w| place_to_keep(w).unwrap()[0]), [30_000, 70_000]);
            let _ = DestroyWindow(other);
            let _ = DestroyWindow(window);
        }
    }

    /// A window kept maximized on a second screen, opened and closed while that screen is away. It is
    /// never shown here: it only gets the mark of a maximized window.
    #[test]
    fn a_maximized_window_keeps_its_own_screen() {
        use windows::Win32::UI::WindowsAndMessaging::{CreateWindowExW, DestroyWindow, GetWindowLongW, SetWindowLongW, GWL_STYLE, WINDOW_EX_STYLE, WS_MAXIMIZE, WS_OVERLAPPEDWINDOW};
        unsafe {
            let window = CreateWindowExW(WINDOW_EX_STYLE(0), windows::core::w!("STATIC"), None, WS_OVERLAPPEDWINDOW, 0, 0, 400, 300, None, None, None, None).unwrap();
            let style = GetWindowLongW(window, GWL_STYLE);
            let own = vec![30_000, 100, 31_000, 800, 1, 30_000, 100, 31_000, 800];
            assert!(restore(window, &own, (200, 150)));
            SetWindowLongW(window, GWL_STYLE, style | WS_MAXIMIZE.0 as i32);
            assert!(IsZoomed(window).as_bool());
            assert_eq!(place_to_keep(window), Some(own.clone()));
            // Made smaller again by the person: on its own screen it opens at that size next time.
            SetWindowLongW(window, GWL_STYLE, style);
            assert_eq!(place_to_keep(window).map(|p| (p[..4].to_vec(), p[4])), Some((own[..4].to_vec(), 0)));
            // Moved by the person, so that place counts.
            SetWindowPos(window, None, 60, 60, 600, 500, SWP_NOZORDER | SWP_NOACTIVATE).unwrap();
            assert_eq!(place_to_keep(window).map(|p| (p[0], p[4])), Some((60, 0)));
            let _ = DestroyWindow(window);
        }
    }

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
