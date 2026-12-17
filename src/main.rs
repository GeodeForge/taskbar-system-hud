#![windows_subsystem = "windows"]

mod amd;
mod counters;
mod heat;
mod helper;
mod own;
mod paint;
mod place;
mod sample;
mod setup;
mod speed;

use heat::{Unit, Zones};
use paint::{Painter, Readings};
use place::{gaps, place, width, Gap, Layout, Modules, CPU, GPU, NAMES, NET};
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED,
};
use windows::Win32::System::LibraryLoader::{
    GetModuleHandleW, SetDefaultDllDirectories, LOAD_LIBRARY_SEARCH_SYSTEM32,
};
use windows::Win32::System::Registry::*;
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::WindowsAndMessaging::*;

const RUN_KEY: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
const APPROVED_KEY: PCWSTR =
    w!("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\StartupApproved\\Run");
const RUN_NAME: PCWSTR = w!("Taskbar System HUD");
const THEME_KEY: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize");
const FRAME_MS: u32 = 30;
const SAMPLE: Duration = Duration::from_secs(1);
const MENU_STARTUP: usize = 1;
const MENU_CLOSE: usize = 2;
const MENU_MEASURE: usize = 3;
const MENU_TOP_SPEED: usize = 4;
const MENU_MODULES: usize = 10;
const MODULES_NAME: PCWSTR = w!("Meters");
const MENU_INSTALL: usize = 5;
const ONLY_ONE: PCWSTR = w!("Local\\TaskbarSystemHudOnlyOne");
const WIDGET_CLASS: PCWSTR = w!("TaskbarSystemHud");
const MENU_HEAT: usize = 20;
const MENU_CPU_HEAT: usize = 30;
const HEAT_NAME: PCWSTR = w!("Temperature");
const LOOK_EVERY: u64 = 2;
const GPU_RETRY: u64 = 60;
const GPU_QUICK_TRIES: u32 = 60;
const AMD_TRIES: u32 = 5;
const OWN_KEY: PCWSTR = w!("Software\\Taskbar System HUD");
const TOP_SPEED_NAME: PCWSTR = w!("ShowTopSpeed");

static MODULES: AtomicU8 = AtomicU8::new(Modules::ALL.0);

fn modules() -> Modules {
    Modules(MODULES.load(Ordering::SeqCst))
}

static HEAT: AtomicU8 = AtomicU8::new(0);

fn heat_unit() -> Unit {
    Unit::from_saved(Some(HEAT.load(Ordering::SeqCst) as u32))
}

fn net_on() -> bool {
    modules().has(NET)
}

fn taskbar() -> Option<HWND> {
    unsafe { FindWindowW(w!("Shell_TrayWnd"), None).ok() }
}

fn read_number(key: PCWSTR, name: PCWSTR) -> Option<u32> {
    let mut value = 0u32;
    let mut size = 4u32;
    let read = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key,
            name,
            RRF_RT_REG_DWORD,
            None,
            Some(&mut value as *mut u32 as *mut _),
            Some(&mut size),
        )
    };
    read.is_ok().then_some(value)
}

fn light_theme() -> bool {
    read_number(THEME_KEY, w!("SystemUsesLightTheme")) == Some(1)
}

fn save_number(name: PCWSTR, value: u32) -> bool {
    unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            OWN_KEY,
            name,
            REG_DWORD.0,
            Some(&value as *const u32 as *const _),
            4,
        )
        .is_ok()
    }
}

unsafe fn say_not_saved() {
    MessageBoxW(
        None,
        w!("Windows did not save that setting. Nothing was changed."),
        w!("Taskbar System HUD"),
        MB_ICONWARNING,
    );
}

fn startup_command() -> Option<String> {
    std::env::current_exe().ok().map(|exe| command_for(&exe))
}

fn command_for(exe: &std::path::Path) -> String {
    format!("\"{}\"", exe.display())
}

fn saved_startup_command() -> Option<String> {
    let mut text = [0u16; 2048];
    let mut size = size_of_val(&text) as u32;
    let read = unsafe {
        let into = text.as_mut_ptr() as *mut _;
        RegGetValueW(HKEY_CURRENT_USER, RUN_KEY, RUN_NAME, RRF_RT_REG_SZ, None, Some(into), Some(&mut size))
    };
    read.is_ok().then(|| String::from_utf16_lossy(&text).trim_end_matches('\0').to_string())
}

fn switched_off_in_windows() -> bool {
    let mut state = [0u8; 64];
    let mut size = state.len() as u32;
    let read = unsafe {
        let into = state.as_mut_ptr() as *mut _;
        RegGetValueW(HKEY_CURRENT_USER, APPROVED_KEY, RUN_NAME, RRF_RT_REG_BINARY, None, Some(into), Some(&mut size))
    };
    read.is_ok() && state[0] & 1 == 1
}

fn will_start(saved: Option<&str>, ours: Option<&str>, switched_off: bool) -> bool {
    !switched_off && saved.zip(ours).is_some_and(|(s, o)| s.to_lowercase() == o.to_lowercase())
}

fn starts_with_windows() -> bool {
    will_start(saved_startup_command().as_deref(), startup_command().as_deref(), switched_off_in_windows())
}

fn set_starts_with_windows(on: bool) -> bool {
    unsafe {
        if !on {
            return RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN_KEY, RUN_NAME).is_ok();
        }
        std::env::current_exe().is_ok_and(|exe| set_starts_with_windows_at(&exe)) && starts_with_windows()
    }
}

fn set_starts_with_windows_at(exe: &std::path::Path) -> bool {
    unsafe {
        let command: Vec<u16> = command_for(exe).encode_utf16().chain([0]).collect();
        let saved = RegSetKeyValueW(
            HKEY_CURRENT_USER,
            RUN_KEY,
            RUN_NAME,
            REG_SZ.0,
            Some(command.as_ptr() as *const _),
            (command.len() * 2) as u32,
        );
        let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, APPROVED_KEY, RUN_NAME);
        saved.is_ok()
    }
}

/// Leaves the entry alone when it starts some other copy.
fn forget_startup_of(exe: &std::path::Path) {
    if will_start(saved_startup_command().as_deref(), Some(&command_for(exe)), false) {
        unsafe {
            let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN_KEY, RUN_NAME);
            let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, APPROVED_KEY, RUN_NAME);
        }
    }
}

fn taken_space(uia: &IUIAutomation) -> Option<Vec<Gap>> {
    unsafe {
        let tray = taskbar()?;
        let mut bar = RECT::default();
        GetWindowRect(tray, &mut bar).ok()?;
        let wide = bar.right - bar.left;
        let cache = uia.CreateCacheRequest().ok()?;
        cache.AddProperty(UIA_BoundingRectanglePropertyId).ok()?;
        cache.AddProperty(UIA_ClassNamePropertyId).ok()?;
        let pane = VARIANT::from(UIA_PaneControlTypeId.0);
        let panes = uia.CreatePropertyCondition(UIA_ControlTypePropertyId, &pane).ok()?;
        let not_panes = uia.CreateNotCondition(&panes).ok()?;
        let root = uia.ElementFromHandle(tray).ok()?;
        let found = root.FindAllBuildCache(TreeScope_Descendants, &not_panes, &cache).ok()?;
        let mut taken = Vec::new();
        let mut tray_from = wide;
        for i in 0..found.Length().ok()? {
            let Ok(item) = found.GetElement(i) else { continue };
            let Ok(r) = item.CachedBoundingRectangle() else { continue };
            let (from, to) = (r.left - bar.left, r.right - bar.left);
            if to <= from || to - from > wide * 9 / 10 {
                continue;
            }
            if item.CachedClassName().is_ok_and(|c| c.to_string().starts_with("SystemTray.")) {
                tray_from = tray_from.min(from);
            }
            taken.push((from, to));
        }
        if taken.is_empty() {
            return None;
        }
        if let Ok(notify) = FindWindowExW(Some(tray), None, w!("TrayNotifyWnd"), None) {
            let mut r = RECT::default();
            if GetWindowRect(notify, &mut r).is_ok() && r.right > r.left {
                tray_from = tray_from.min(r.left - bar.left);
            }
        }
        Some(gaps(&taken, tray_from))
    }
}

fn sampler(shared: Arc<Mutex<Readings>>) {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    let mut uia: Option<IUIAutomation> = None;
    let mut gpu = None;
    let mut cpu_before = sample::read_cpu();
    let mut net_before = sample::read_net().map(|n| (n, Instant::now()));
    let mut test_before = speed::state();
    let mut tick = 0u64;
    let mut gpu_next = 0u64;
    let mut gpu_tries = GPU_QUICK_TRIES;
    let mut zones = Zones::open();
    let mut wanted = helper::Wanted::new();
    let mut amd = None;
    let mut amd_next = 0;
    let mut amd_tries = AMD_TRIES;
    let mut next = Instant::now();
    loop {
        let modules = modules();
        if !modules.has(GPU) {
            gpu = None;
            gpu_next = tick;
        } else if gpu.is_none() && tick >= gpu_next {
            gpu = sample::Gpu::open();
            // Windows can need some seconds before it has figures, above all just after sign-in.
            gpu_next = tick + if gpu_tries > 0 { 1 } else { GPU_RETRY };
            gpu_tries = gpu_tries.saturating_sub(1);
        }
        if uia.is_none() {
            uia = unsafe { CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).ok() };
        }
        let free = if tick % LOOK_EVERY == 0 { uia.as_ref().and_then(taken_space) } else { None };
        let now = Instant::now();
        next = (next + SAMPLE).max(now);
        std::thread::sleep(next - now);

        let cpu_now = sample::read_cpu();
        let cpu = cpu_before.zip(cpu_now).and_then(|(a, b)| sample::cpu_percent(a, b));
        cpu_before = cpu_now;
        let ram = sample::read_ram();
        let net_now = sample::read_net().map(|n| (n, Instant::now()));
        let net = net_before
            .zip(net_now)
            .and_then(|(a, b)| sample::net_rate(a.0, b.0, (b.1 - a.1).as_secs_f64()));
        net_before = net_now;
        let test_now = speed::state();
        let testing = test_now.0 || test_now != test_before;
        test_before = test_now;
        let graphics = gpu.as_ref().and_then(|g| g.read());
        if graphics.is_none() {
            gpu = None;
        }
        let light = light_theme();
        let processes = sample::read_processes();
        let unit = heat_unit();
        let cpu_heat_shown = unit != Unit::Off && modules.has(CPU);
        wanted.set(cpu_heat_shown);
        if cpu_heat_shown && amd.is_none() && amd_tries > 0 && tick >= amd_next {
            amd = amd::Amd::open();
            amd_next = tick + GPU_RETRY;
            amd_tries = if amd.is_some() { AMD_TRIES } else { amd_tries - 1 };
        }
        let amd_heat = if cpu_heat_shown { amd.as_ref().and_then(|a| a.processor()) } else { None };
        if cpu_heat_shown && amd.is_some() && amd_heat.is_none() {
            amd = None;
            amd_next = tick + GPU_RETRY;
        }
        let zone_heat = zones.as_mut().and_then(|z| z.read());
        let cpu_heat = helper::read().or(amd_heat).or(zone_heat);

        let mut s = shared.lock().unwrap();
        s.cpu.push(cpu);
        s.ram.push(ram.map(|m| m.percent()));
        s.gpu.push(graphics.map(|g| g.load));
        let rate = net.map(|n| n.0 + n.1);
        if testing {
            s.net.push_without_peak(rate);
        } else {
            s.net.push(rate);
            if let (Some(top), Some((down, _))) = (s.net_top, net) {
                s.net_top = Some(top.max(down));
            }
        }
        if !speed::on() || !net_on() {
            s.net_top = None;
        }
        s.ram_detail = ram;
        s.gpu_detail = graphics.map(|g| g.memory);
        s.net_detail = net;
        s.light = light;
        s.processes = processes;
        let show = |c: f64, limit| unit.write(c).map(|text| (text, heat::warmth(c, limit)));
        s.heat[CPU] = cpu_heat.and_then(|c| show(c, None));
        s.heat[GPU] = graphics.and_then(|g| show(g.celsius?, g.limit));
        if let Some(free) = free {
            s.gaps = free;
        }
        s.modules = self::modules();
        s.seq += 1;
        s.at = Some(next);
        drop(s);
        tick += 1;
    }
}

unsafe fn show_menu() {
    let Ok(instance) = GetModuleHandleW(None) else { return };
    let Ok(menu_host) = CreateWindowExW(
        WS_EX_TOOLWINDOW,
        w!("TaskbarSystemHudMenu"),
        None,
        WS_POPUP,
        0,
        0,
        0,
        0,
        None,
        None,
        Some(instance.into()),
        None,
    ) else {
        return;
    };
    if let Ok(menu) = CreatePopupMenu() {
        let helper_added = helper::added();
        let shown = modules();
        for (m, name) in NAMES.iter().enumerate() {
            let check = if shown.has(m) { MF_CHECKED } else { MF_UNCHECKED };
            let last = if shown.toggled(m).is_none() { MF_GRAYED } else { MF_ENABLED };
            let _ = AppendMenuW(menu, MF_STRING | check | last, MENU_MODULES + m, &HSTRING::from(*name));
        }
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
        let unit = heat_unit();
        if let Ok(heat) = CreatePopupMenu() {
            for (i, (choice, name)) in Unit::CHOICES.iter().enumerate() {
                let check = if *choice == unit { MF_CHECKED } else { MF_UNCHECKED };
                let _ = AppendMenuW(heat, MF_STRING | check, MENU_HEAT + i, *name);
            }
            if helper_added || helper::offered() {
                let check = if helper_added { MF_CHECKED } else { MF_UNCHECKED };
                let _ = AppendMenuW(heat, MF_SEPARATOR, 0, None);
                let _ = AppendMenuW(heat, MF_STRING | check, MENU_CPU_HEAT, w!("Intel CPU temperature (Windows asks for approval)"));
            }
            let _ = AppendMenuW(menu, MF_POPUP, heat.0 as usize, w!("Temperature"));
        }
        let on = starts_with_windows();
        let check = if on { MF_CHECKED } else { MF_UNCHECKED };
        let top = speed::on();
        let top_check = if top { MF_CHECKED } else { MF_UNCHECKED };
        let has_net = if net_on() { MF_ENABLED } else { MF_GRAYED };
        let measure = if top { has_net } else { MF_GRAYED };
        let _ = AppendMenuW(menu, MF_STRING | top_check | has_net, MENU_TOP_SPEED, w!("Show top speed on Net (downloads 50 MB an hour)"));
        let _ = AppendMenuW(menu, MF_STRING | measure, MENU_MEASURE, w!("Measure top speed now (uses 50 MB of data)"));
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
        let _ = AppendMenuW(menu, MF_STRING | check, MENU_STARTUP, w!("Start with Windows"));
        if !setup::is_installed() {
            let _ = AppendMenuW(menu, MF_STRING, MENU_INSTALL, w!("Install and start with Windows"));
        }
        let _ = AppendMenuW(menu, MF_STRING, MENU_CLOSE, w!("Close the meters"));
        let mut at = POINT::default();
        let _ = GetCursorPos(&mut at);
        let _ = SetForegroundWindow(menu_host);
        let flags = TPM_RETURNCMD | TPM_NONOTIFY | TPM_BOTTOMALIGN;
        let picked = TrackPopupMenu(menu, flags, at.x, at.y, None, menu_host, None);
        match picked.0 as usize {
            item @ MENU_MODULES.. if item < MENU_MODULES + NAMES.len() => {
                if let Some(next) = shown.toggled(item - MENU_MODULES) {
                    if save_number(MODULES_NAME, next.0 as u32) {
                        MODULES.store(next.0, Ordering::SeqCst);
                        if next.has(NET) && !shown.has(NET) && speed::on() {
                            speed::measure_now();
                        }
                    } else {
                        say_not_saved();
                    }
                }
            }
            item @ MENU_HEAT.. if item < MENU_HEAT + Unit::CHOICES.len() => {
                let choice = Unit::CHOICES[item - MENU_HEAT].0 as u8;
                if save_number(HEAT_NAME, choice as u32) {
                    HEAT.store(choice, Ordering::SeqCst);
                } else {
                    say_not_saved();
                }
            }
            MENU_CPU_HEAT => helper::ask_windows(!helper_added),
            MENU_STARTUP => {
                if !set_starts_with_windows(!on) {
                    say_not_saved();
                }
            }
            MENU_TOP_SPEED => {
                if save_number(TOP_SPEED_NAME, !top as u32) {
                    speed::set_on(!top);
                } else {
                    say_not_saved();
                }
            }
            MENU_INSTALL => setup::install_this(),
            MENU_MEASURE => speed::measure_now(),
            MENU_CLOSE => PostQuitMessage(0),
            _ => {}
        }
        let _ = DestroyMenu(menu);
    }
    let _ = DestroyWindow(menu_host);
}

unsafe fn open_running_menu() {
    let Some(tray) = taskbar() else { return };
    if let Ok(running) = FindWindowExW(Some(tray), None, WIDGET_CLASS, None) {
        let _ = AllowSetForegroundWindow(ASFW_ANY);
        let _ = PostMessageW(Some(running), WM_RBUTTONUP, WPARAM(0), LPARAM(0));
    }
}

extern "system" fn on_message(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_RBUTTONUP => {
                show_menu();
                LRESULT(0)
            }
            WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
            // Sent by an install or an uninstall. An open menu is put away first.
            WM_CLOSE => {
                let _ = EndMenu();
                PostQuitMessage(0);
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wp, lp),
        }
    }
}

extern "system" fn on_menu_message(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe { DefWindowProcW(hwnd, msg, wp, lp) }
}

struct Widget {
    hwnd: HWND,
    tray: HWND,
    painter: Option<Painter>,
    placed: (i32, i32, i32),
    layout: Layout,
    readings: Readings,
}

impl Widget {
    unsafe fn create() -> Option<Widget> {
        let tray = taskbar()?;
        let hwnd = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
            WIDGET_CLASS,
            w!("Taskbar System HUD"),
            WS_CHILD | WS_CLIPSIBLINGS,
            0,
            0,
            1,
            1,
            Some(tray),
            None,
            Some(GetModuleHandleW(None).ok()?.into()),
            None,
        )
        .ok()?;
        Some(Widget { hwnd, tray, painter: None, placed: (0, 0, 0), layout: Layout::Hidden, readings: Readings::default() })
    }

    unsafe fn alive(&self) -> bool {
        IsWindow(Some(self.hwnd)).as_bool() && taskbar() == Some(self.tray)
    }

    unsafe fn refresh(&mut self, shared: &Mutex<Readings>) -> bool {
        let fresh = {
            let s = shared.lock().unwrap();
            let fresh = s.seq != self.readings.seq;
            if fresh {
                self.readings = s.clone();
            }
            fresh
        };
        if fresh {
            if !self.alive() {
                return false;
            }
            self.arrange();
        }
        if self.layout == Layout::Hidden || (self.layout == Layout::Compact && !fresh) {
            return true;
        }
        let Some(p) = self.painter.as_mut() else { return true };
        let glide = self.readings.at.map_or(1.0, |at| at.elapsed().as_secs_f32() / SAMPLE.as_secs_f32());
        p.draw(&self.readings, self.layout, fresh, glide.clamp(0.0, 1.0));
        let _ = p.present(self.hwnd);
        if fresh && !IsWindowVisible(self.hwnd).as_bool() {
            let flags = SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW;
            let _ = SetWindowPos(self.hwnd, Some(HWND_TOP), 0, 0, 0, 0, flags);
        }
        true
    }

    unsafe fn arrange(&mut self) {
        let mut bar = RECT::default();
        if GetClientRect(self.tray, &mut bar).is_err() {
            return;
        }
        let scale = GetDpiForWindow(self.tray).max(96) as f32 / 96.0;
        let modules = self.readings.modules;
        let free: Vec<Gap> = self
            .readings
            .gaps
            .iter()
            .map(|g| Gap {
                from: (g.from as f32 / scale).ceil() as i32,
                to: (g.to as f32 / scale).floor() as i32,
                beside_tray: g.beside_tray,
            })
            .collect();
        let (x, layout) = place(&free, (bar.bottom as f32 / scale) as i32, modules);
        self.layout = layout;
        if self.layout == Layout::Hidden {
            let _ = ShowWindow(self.hwnd, SW_HIDE);
            return;
        }
        let w = (width(self.layout, modules) as f32 * scale).round() as i32;
        let h = bar.bottom;
        if self.painter.as_ref().is_none_or(|p| p.size() != (w, h)) {
            self.painter = Painter::new(w, h, scale);
        }
        let x = (x as f32 * scale).round() as i32;
        if self.placed != (x, w, h) {
            let _ = SetWindowPos(self.hwnd, Some(HWND_TOP), x, 0, w, h, SWP_NOACTIVATE);
            self.placed = (x, w, h);
        }
    }
}

fn main() {
    // Before anything else, so that no library is ever taken from the program's own folder.
    if unsafe { SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32) }.is_err() {
        return;
    }
    if helper::run_if_asked() || matches!(setup::begin(), setup::Next::Finished) {
        return;
    }
    unsafe {
        let _only = CreateMutexW(None, false, ONLY_ONE);
        if GetLastError() == ERROR_ALREADY_EXISTS {
            open_running_menu();
            return;
        }
        let Ok(instance) = GetModuleHandleW(None) else { return };
        let cursor = LoadCursorW(None, IDC_ARROW).unwrap_or_default();
        let classes: [(PCWSTR, WNDPROC); 2] = [
            (WIDGET_CLASS, Some(on_message)),
            (w!("TaskbarSystemHudMenu"), Some(on_menu_message)),
        ];
        for (name, proc) in classes {
            let class = WNDCLASSW {
                lpfnWndProc: proc,
                hInstance: instance.into(),
                lpszClassName: name,
                hCursor: cursor,
                ..Default::default()
            };
            if RegisterClassW(&class) == 0 {
                return;
            }
        }

        let shared = Arc::new(Mutex::new(Readings::default()));
        let for_sampler = shared.clone();
        std::thread::spawn(move || sampler(for_sampler));
        speed::set_on(read_number(OWN_KEY, TOP_SPEED_NAME) == Some(1));
        MODULES.store(Modules::from_saved(read_number(OWN_KEY, MODULES_NAME)).0, Ordering::SeqCst);
        HEAT.store(Unit::from_saved(read_number(OWN_KEY, HEAT_NAME)) as u8, Ordering::SeqCst);
        speed::start(shared.clone());

        SetTimer(None, 0, FRAME_MS, None);
        let mut widget: Option<Widget> = None;
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
            if msg.message == WM_TIMER && msg.hwnd.is_invalid() {
                if widget.is_none() {
                    widget = Widget::create();
                }
                if widget.as_mut().is_some_and(|w| !w.refresh(&shared)) {
                    if let Some(old) = widget.take() {
                        let _ = DestroyWindow(old.hwnd);
                    }
                }
            } else {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        if let Some(w) = widget {
            let _ = DestroyWindow(w.hwnd);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn startup_is_ticked_only_when_windows_would_start_this_copy() {
        let here = Some("\"C:\\Taskbar System HUD\\taskbar-system-hud.exe\"");
        let elsewhere = Some("\"D:\\Old folder\\taskbar-system-hud.exe\"");
        assert!(will_start(here, here, false));
        assert!(!will_start(elsewhere, here, false));
        assert!(!will_start(None, here, false));
        assert!(!will_start(here, here, true));
    }
}
