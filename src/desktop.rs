// The Windows program: the meters on the taskbar. Included by main.rs on Windows only.

use heat::Unit;
use paint::{Painter, Readings};
use place::{cells, gaps_with_start, place_some_at, width, Gap, Layout, Modules, Want, CPU, GPU, METERS, NET, OWN, RAM};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU8, Ordering};
use std::sync::mpsc::{channel, Receiver};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::core::{w, HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED,
};
use windows::Win32::System::LibraryLoader::{
    GetModuleHandleW, SetDefaultDllDirectories, LOAD_LIBRARY_SEARCH_SYSTEM32,
};
use windows::Win32::System::Registry::*;
use windows::Win32::System::Threading::{CreateMutexW, GetCurrentProcessId};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::Controls::*;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Shell::ShellExecuteW;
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
const MENU_LOGS: usize = 6;
const MENU_SETTINGS: usize = 7;
/// Sent by the settings window after it has saved.
const CHOICES_CHANGED: u32 = WM_APP + 1;
const MENU_MEASURE: usize = 3;
const MENU_TOP_SPEED: usize = 4;
const MENU_MODULES: usize = 10;
const MODULES_NAME: PCWSTR = w!("Meters");
const MENU_INSTALL: usize = 5;
const MENU_NEWS: usize = 40;
const ONLY_ONE: PCWSTR = w!("Local\\TaskbarSystemHudOnlyOne");
const NO_METERS: &str = texts!("Taskbar System HUD is already running, but its meters are not on the taskbar.\n\nIf they do not appear within a minute, restart the computer, or do this:\n\n1. End \"Taskbar System HUD\" in Task Manager.\n2. Open it again.");
const WIDGET_CLASS: PCWSTR = w!("TaskbarSystemHud");
const MENU_HEAT: usize = 20;
const MENU_CPU_HEAT: usize = 30;
const MENU_HEAT_HELP: usize = 31;
/// The part of the readme that says where the processor temperature can come from.
const HEAT_HELP: PCWSTR = w!("https://github.com/GeodeForge/taskbar-system-hud#processor-temperature");
const MENU_GRAPHS: usize = 8;
const MENU_EARLY: usize = 41;
const GRAPHS_NAME: PCWSTR = w!("Graphs");
const MENU_PANEL: usize = 9;
/// Posted to the meters' own thread by the icon by the clock and the panel: show the meters' menu.
const MENU_ASKED: u32 = WM_APP + 7;
const HEAT_NAME: PCWSTR = w!("Temperature");
/// How long after one look at the taskbar for free room the next one comes.
const LOOK_EVERY: Duration = Duration::from_secs(2);
const AMD_TRIES: u32 = 5;
const OWN_KEY: PCWSTR = w!("Software\\Taskbar System HUD");

/// This computer's own meters, as the menu leaves them: the four lowest bits of place::Modules.
static MODULES: AtomicU32 = AtomicU32::new(Modules::ALL.0 as u32);

fn modules() -> Modules {
    Modules(MODULES.load(Ordering::SeqCst) as u128)
}

static HEAT: AtomicU8 = AtomicU8::new(0);
/// Whether there was a processor temperature the last time.
static HEAT_KNOWN: AtomicBool = AtomicBool::new(false);
/// Explorer started again, so the icon by the clock is put back.
static EXPLORER_AGAIN: AtomicBool = AtomicBool::new(false);
static EXPLORER_MESSAGE: AtomicU32 = AtomicU32::new(0);
/// Whether the meters draw graphs where there is room; without them they take the short form.
static GRAPHS: AtomicBool = AtomicBool::new(true);

/// What the person chose, as it is saved. The settings window is a program of its own and knows only that.
fn saved_unit() -> Unit {
    Unit::from_saved(read_number(OWN_KEY, HEAT_NAME))
}

fn saved_modules() -> Modules {
    Modules::from_saved(read_number(OWN_KEY, MODULES_NAME))
}

fn heat_unit() -> Unit {
    Unit::from_saved(Some(HEAT.load(Ordering::SeqCst) as u32))
}

/// The temperatures that the warnings go by: none while the meters show none.
fn degrees(read: [Option<f64>; 2], unit: Unit) -> [Option<f64>; 2] {
    read.map(|c| c.filter(|_| unit != Unit::Off))
}

/// This computer's processor temperature as the meters show it and warn of it, whichever source gave one: none with the
/// CPU meter off, although Windows' own zone is read then too.
fn own_cpu_heat(read: Option<f64>, meters: Modules, unit: Unit) -> Option<f64> {
    read.filter(|_| unit != Unit::Off && meters.has(CPU))
}

/// Of what was read, only what the meters show: none of a meter that is off, and no temperatures where they are off.
fn as_shown(mut n: crate::share::Now, meters: Modules, unit: Unit) -> crate::share::Now {
    if !meters.has(CPU) {
        (n.cpu, n.cpu_heat, n.processes) = (None, None, None);
    }
    if !meters.has(RAM) {
        (n.ram, n.ram_used, n.ram_total) = (None, None, None);
    }
    if !meters.has(GPU) {
        (n.gpu, n.gpu_used, n.gpu_total, n.gpu_heat, n.gpu_built_in) = (None, None, None, None, false);
    }
    if !meters.has(NET) {
        (n.down, n.up, n.top) = (None, None, None);
    }
    if unit == Unit::Off {
        (n.cpu_heat, n.gpu_heat, n.heat_off) = (None, None, true);
    }
    n
}

fn net_on() -> bool {
    modules().has(NET)
}

fn taskbar() -> Option<HWND> {
    unsafe { FindWindowW(w!("Shell_TrayWnd"), None).ok() }
}

/// The program's own key, or in a test of what is saved the test's own (trial.rs).
fn key_here(key: PCWSTR) -> PCWSTR {
    #[cfg(test)]
    let key = trial::key(key);
    key
}

fn read_number(key: PCWSTR, name: PCWSTR) -> Option<u32> {
    let mut value = 0u32;
    let mut size = 4u32;
    let read = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key_here(key),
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
    #[cfg(test)]
    trial::count();
    #[cfg(test)]
    if trial::refused() {
        return false;
    }
    unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            key_here(OWN_KEY),
            name,
            REG_DWORD.0,
            Some(&value as *const u32 as *const _),
            4,
        )
        .is_ok()
    }
}

/// Takes over what has been saved while the meters were running.
fn take_choices() {
    if lang::reload() {
        panel::changed();
    }
    choices::reload();
    let top_speed = choices::now().top_speed;
    if top_speed != speed::on() {
        speed::set_on(top_speed);
    }
    log::tell(log::Message::Choices);
}

pub fn tell_meters() {
    // A test leaves the meters of the person at this computer alone.
    if cfg!(test) {
        return;
    }
    unsafe {
        let Some(tray) = taskbar() else { return };
        if let Ok(running) = FindWindowExW(Some(tray), None, WIDGET_CLASS, None) {
            let _ = PostMessageW(Some(running), CHOICES_CHANGED, WPARAM(0), LPARAM(0));
        }
    }
}

/// How far the graphs and bars have gone from the reading before to the newest. Where Windows lets nothing move they
/// are at the newest as soon as it is there.
fn glide(r: &Readings, moving: bool) -> f32 {
    r.at.filter(|_| moving).map_or(1.0, |at| (at.elapsed().as_secs_f32() / SAMPLE.as_secs_f32()).clamp(0.0, 1.0))
}

unsafe fn say_not_saved() {
    MessageBoxW(
        None,
        &HSTRING::from(lang::tr("Windows did not save that setting, so nothing was changed. Please try again.")),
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
    if store::packaged() {
        return store::starts_with_windows();
    }
    will_start(saved_startup_command().as_deref(), startup_command().as_deref(), switched_off_in_windows())
}

fn set_starts_with_windows(on: bool) -> bool {
    if store::packaged() {
        return store::set_starts_with_windows(on);
    }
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
        cache.AddProperty(UIA_ProcessIdPropertyId).ok()?;
        cache.AddProperty(UIA_AutomationIdPropertyId).ok()?;
        let pane = VARIANT::from(UIA_PaneControlTypeId.0);
        let panes = uia.CreatePropertyCondition(UIA_ControlTypePropertyId, &pane).ok()?;
        let not_panes = uia.CreateNotCondition(&panes).ok()?;
        let root = uia.ElementFromHandle(tray).ok()?;
        let found = root.FindAllBuildCache(TreeScope_Descendants, &not_panes, &cache).ok()?;
        let mut taken = Vec::new();
        let mut tray_from = wide;
        let mut start = None;
        let me = GetCurrentProcessId() as i32;
        for i in 0..found.Length().ok()? {
            let Ok(item) = found.GetElement(i) else { continue };
            let Ok(r) = item.CachedBoundingRectangle() else { continue };
            let mine = item.CachedProcessId().is_ok_and(|p| p == me);
            if !place::blocks((r.left, r.top, r.right, r.bottom), (bar.left, bar.top, bar.right, bar.bottom), mine) {
                continue;
            }
            let (from, to) = (r.left - bar.left, r.right - bar.left);
            if item.CachedClassName().is_ok_and(|c| c.to_string().starts_with("SystemTray.")) {
                tray_from = tray_from.min(from);
            }
            if item.CachedAutomationId().is_ok_and(|a| a == "StartButton") {
                start = Some(from);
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
        Some(gaps_with_start(&taken, tray_from, start))
    }
}

/// The free room on the taskbar, found by a thread of its own. The look asks Explorer and every window on the taskbar, and
/// when one of them does not answer it takes half a minute and more. The readings never wait for it: until it is back, the
/// room it found last still holds.
struct Looks(Receiver<Vec<Gap>>);

impl Looks {
    /// `make` runs in the new thread, because what a look needs there belongs to that thread.
    fn start<L: FnMut() -> Option<Vec<Gap>>>(every: Duration, make: impl FnOnce() -> L + Send + 'static) -> Looks {
        let (tell, told) = channel();
        std::thread::spawn(move || {
            let mut look = make();
            loop {
                if look().is_some_and(|free| tell.send(free).is_err()) {
                    return;
                }
                std::thread::sleep(every);
            }
        });
        Looks(told)
    }

    /// What the last look found, if one has ended since this was asked before.
    fn latest(&self) -> Option<Vec<Gap>> {
        self.0.try_iter().last()
    }
}

/// Looks at the taskbar itself.
fn look_at_taskbar() -> impl FnMut() -> Option<Vec<Gap>> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    let mut uia: Option<IUIAutomation> = None;
    move || {
        if uia.is_none() {
            uia = unsafe { CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).ok() };
        }
        uia.as_ref().and_then(taken_space)
    }
}

fn sampler(shared: Arc<Mutex<Readings>>) {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    let looks = Looks::start(LOOK_EVERY, look_at_taskbar);
    // What a driver answers is read aside, so that one that hangs leaves its own figure out and holds up nothing else.
    let mut chip = sample::graphics_aside();
    let mut chip_there = false;
    let mut adapters = sample::net_aside();
    let mut cpu_before = sample::read_cpu();
    let mut net_before = adapters.ask(()).flatten();
    let mut test_before = speed::state();
    let mut learner = crate::rate::Learner::default();
    let mut tick = 0u64;
    let mut named = false;
    let mut logged = false;
    let mut zones = crate::heat::zones_aside(0);
    let mut wanted = helper::Wanted::new();
    let mut power = crate::power::Power::aside();
    let mut amd = amd::processor_aside(AMD_TRIES);
    // Which meters have shown a temperature, and whether each other computer has reported a GPU, since the start or
    // since its address changed: their room is kept from then on, so the bar does not jump when a reading is missed.
    let mut seen_heat = 0u128;
    let mut other_gpu = [false; remote::MOST];
    // When each listed computer last answered, and the alerts' clock.
    let mut heard = crate::warn::Heard::default();
    let mut quiet = [0u32; remote::MOST];
    let mut watch = crate::alert::Watch::open(0);
    let mut board = crate::dismiss::Board::open(0);
    let mut phone = crate::phone::Phone::start();
    let started = Instant::now();
    let mut other_address: [String; remote::MOST] = Default::default();
    let mut next = Instant::now();
    loop {
        let modules = modules();
        if !modules.has(GPU) {
            if std::mem::take(&mut chip_there) {
                log::tell(log::Message::Gpu(None));
            }
            named = false;
        }
        let now = Instant::now();
        next = (next + SAMPLE).max(now);
        std::thread::sleep(next - now);

        let cpu_now = sample::read_cpu();
        let cpu = cpu_before.zip(cpu_now).and_then(|(a, b)| sample::cpu_percent(a, b));
        cpu_before = cpu_now;
        let ram = sample::read_ram();
        let net_now = adapters.ask(()).flatten();
        let net = net_before
            .as_ref()
            .zip(net_now.as_ref())
            .and_then(|(a, b)| sample::net_rate(&a.0, &b.0, (b.1 - a.1).as_secs_f64()));
        net_before = net_now;
        let test_now = speed::state();
        let testing = test_now.0 || test_now != test_before;
        test_before = test_now;
        let logging = choices::now().log;
        named &= logging;
        let (graphics, name) = chip.ask((modules.has(GPU), logging && !named)).unwrap_or_default();
        // One that comes a little late may be from before the meter was turned off.
        let graphics = graphics.filter(|_| modules.has(GPU));
        chip_there |= graphics.is_some();
        // What the computer draws, whichever meters are on. A card that is not read leaves it unknown.
        let draw = power.ask((graphics.and_then(|g| g.watts), cpu)).flatten();
        crate::more::change(|m| (m.power, m.stuck) = (draw, crate::aside::stuck()));
        if let Some(name) = name.filter(|_| logging && !named && graphics.is_some()) {
            log::tell(log::Message::Gpu(name));
            named = true;
        }
        let light = light_theme();
        let processes = sample::read_processes();
        let unit = heat_unit();
        let cpu_heat_shown = unit != Unit::Off && modules.has(CPU);
        wanted.set(cpu_heat_shown);
        let amd_heat = amd.ask(cpu_heat_shown).flatten().filter(|_| cpu_heat_shown);
        let zone_heat = zones.ask(()).flatten();
        // The surest source first. The zone that Windows reports may be another part's, so it comes last.
        let cpu_heat = helper::read()
            .or(amd_heat)
            .or_else(|| if cpu_heat_shown { afterburner::read() } else { None })
            .or(zone_heat);
        HEAT_KNOWN.store(cpu_heat.is_some(), Ordering::SeqCst);
        let cpu_heat = own_cpu_heat(cpu_heat, modules, unit);

        // What another computer may read, if this one shares its meters (share.rs): only the meters turned on here, and
        // temperatures only as the meters show them.
        let net_shared = net.filter(|_| !testing);
        let shared_top = shared.lock().unwrap().net_top;
        let read = crate::share::Now {
            cpu,
            cpu_heat,
            ram: ram.map(|m| m.percent()),
            ram_used: ram.map(|m| m.used as f64),
            ram_total: ram.map(|m| m.total as f64),
            gpu: graphics.map(|g| g.load),
            gpu_used: graphics.filter(|g| g.memory.total > 0).map(|g| g.memory.used as f64),
            gpu_total: graphics.filter(|g| g.memory.total > 0).map(|g| g.memory.total as f64),
            gpu_heat: graphics.and_then(|g| g.celsius),
            gpu_built_in: graphics.is_some_and(|g| g.built_in),
            down: net_shared.map(|n| n.0),
            up: net_shared.map(|n| n.1),
            processes: processes.map(f64::from),
            top: shared_top,
            heat_off: false,
        };
        crate::share::set(as_shown(read, modules, unit));
        let wanted_list = remote::saved();
        let drive_limits = crate::drives::saved_limits();
        let own_show = remote::own_show();
        let others: Vec<Option<remote::Reading>> = (0..remote::MOST).map(|k| remote::latest(k, &wanted_list[k].address)).collect();
        // One more after logging was turned off, so that the log closes its file.
        if logging || logged {
            // The other computers' figures go in the same row, so that one log holds them all.
            for (k, other) in others.iter().enumerate() {
                log::tell(log::Message::Other(k, other.as_ref().map(|o| o.host.clone())));
            }
            let top = shared.lock().unwrap().net_top;
            log::tell(log::Message::Net(modules.has(NET)));
            log::tell(log::Message::Second(log::Second {
                at: dates::now(),
                cpu: cpu.filter(|_| modules.has(CPU)),
                cpu_heat,
                ram: ram.filter(|_| modules.has(RAM)).map(|m| m.percent()),
                gpu: graphics.map(|g| g.load),
                gpu_memory: graphics.filter(|g| g.memory.total > 0).map(|g| g.memory.percent()),
                gpu_heat: graphics.and_then(|g| g.celsius).filter(|_| unit != Unit::Off),
                // The program's own speed checks are not the person's traffic.
                net: net.filter(|_| modules.has(NET) && !testing),
                top: top.filter(|_| modules.has(NET)),
                processes: processes.filter(|_| modules.has(CPU)).map(f64::from),
                power: draw,
                other: std::array::from_fn(|k| {
                    let o = others[k].as_ref();
                    log::Other {
                        cpu: o.and_then(|o| o.cpu),
                        cpu_heat: o.and_then(|o| o.cpu_heat).filter(|_| unit != Unit::Off),
                        ram: o.and_then(|o| o.ram),
                        gpu: o.and_then(|o| o.gpu),
                        gpu_heat: o.and_then(|o| o.gpu_heat).filter(|_| unit != Unit::Off),
                        down: o.and_then(|o| o.down),
                        up: o.and_then(|o| o.up),
                        processes: o.and_then(|o| o.processes),
                        power: o.and_then(|o| o.more.power),
                    }
                }),
            }));
        }
        logged = logging;

        let mut s = shared.lock().unwrap();
        let show = |c: f64, limit| unit.write(c).map(|text| (text, heat::warmth(c, limit)));
        {
            let me = &mut s.computers[0];
            me.cpu.push(cpu);
            me.ram.push(ram.map(|m| m.percent()));
            me.gpu.push(graphics.map(|g| g.load));
            let rate = net.map(|n| n.0 + n.1);
            if testing {
                me.net.push_without_peak(rate);
                me.down.push_without_peak(net.map(|n| n.0));
                me.up.push_without_peak(net.map(|n| n.1));
            } else {
                me.net.push(rate);
                me.down.push(net.map(|n| n.0));
                me.up.push(net.map(|n| n.1));
            }
            me.ram_detail = ram;
            me.gpu_detail = graphics.map(|g| g.memory);
            me.gpu_built_in = graphics.is_some_and(|g| g.built_in);
            me.net_detail = net;
            me.cpu_heat = cpu_heat.and_then(|c| show(c, None));
            me.gpu_heat = graphics.and_then(|g| show(g.celsius?, g.limit));
            me.celsius = degrees([cpu_heat, graphics.and_then(|g| g.celsius)], unit);
        }
        // Asked while the readings are not held, since it looks through the computer's connections.
        let top_now = s.net_top;
        drop(s);
        let faster = learner.look(top_now, net.map(|n| n.0).filter(|_| !testing), speed::near);
        if let Some(top) = faster {
            speed::learn(top);
        }
        let mut s = shared.lock().unwrap();
        if faster.is_some() {
            s.net_top = faster;
        }
        if !speed::on() || !net_on() {
            s.net_top = None;
        }
        s.light = light;
        s.processes = processes;
        if let Some(free) = looks.latest() {
            s.gaps = free;
        }
        s.spot = remote::spot();
        // Each other computer's meters keep their places when it goes quiet for a moment, so the bar does not jump. One
        // that stays quiet leaves the taskbar until it answers again.
        let mut theirs = Theirs::default();
        for k in 0..remote::MOST {
            let wanted = &wanted_list[k];
            let address_wanted = remote::parse(&wanted.address).is_some();
            if wanted.address != other_address[k] {
                other_address[k] = wanted.address.clone();
                seen_heat &= !(1 << remote::first_meter(k) | 1 << (remote::first_meter(k) + 2));
                other_gpu[k] = false;
                quiet[k] = 0;
                s.computers[k + 1] = Default::default();
            }
            let other = others[k].as_ref();
            other_gpu[k] |= other.is_some_and(|o| o.gpu.is_some());
            let c = &mut s.computers[k + 1];
            c.address = wanted.address.trim().to_string();
            c.cpu.push(other.and_then(|o| o.cpu));
            c.ram.push(other.and_then(|o| o.ram));
            c.gpu.push(other.and_then(|o| o.gpu));
            c.net.push(other.and_then(|o| Some(o.down? + o.up?)));
            c.down.push(other.and_then(|o| o.down));
            c.up.push(other.and_then(|o| o.up));
            c.gpu_built_in = other.is_some_and(|o| o.gpu_built_in);
            c.gpu_detail = other.and_then(|o| Some(sample::Memory { used: o.gpu_used? as u64, total: o.gpu_total? as u64 }));
            c.ram_detail = other.and_then(|o| Some(sample::Memory { used: o.ram_used? as u64, total: o.ram_total? as u64 }));
            c.net_detail = other.and_then(|o| Some((o.down?, o.up?)));
            c.net_top = other.and_then(|o| o.top);
            c.host = other.map(|o| o.host.clone()).or_else(|| c.host.clone().filter(|_| address_wanted));
            c.cpu_heat = other.and_then(|o| show(o.cpu_heat?, None));
            c.gpu_heat = other.and_then(|o| show(o.gpu_heat?, None));
            c.celsius = degrees([other.and_then(|o| o.cpu_heat), other.and_then(|o| o.gpu_heat)], unit);
            // The drives are kept while it is silent, so a notice can still say how full one was. The rest would be old
            // figures beside no figures.
            c.more = other.map(|o| o.more.clone()).unwrap_or_default();
            if let Some(o) = other {
                c.drives = o.drives.clone();
            }
            c.drives.limits = crate::drives::limits_of(&drive_limits, &wanted.address);
            quiet[k] = if other.is_some() { 0 } else { quiet[k].saturating_add(1) };
            if address_wanted {
                let bits = remote::bits(k) | if other_gpu[k] { remote::gpu_bit(k) } else { 0 };
                theirs.add(wanted.show, bits, quiet[k] >= GONE_AFTER);
            }
        }
        let Theirs { bar: other_bits, small, mut mini, panel: panel_only } = theirs;
        for m in 0..METERS {
            if s.heat(m).is_some() {
                seen_heat |= 1 << m;
            }
        }
        s.warm = if unit == Unit::Off { 0 } else { seen_heat };
        s.graphs = GRAPHS.load(Ordering::SeqCst);
        // This computer's meters as chosen in Settings: with graphs, small, or only in the panel, as another's are.
        let mine = self::modules().0;
        let (on_bar, mine_small, mine_panel) = match own_show {
            remote::Show::Graphs => (mine, 0, 0),
            remote::Show::Small => (mine, mine, 0),
            remote::Show::Mini => {
                mini |= mine;
                (mine, 0, 0)
            }
            remote::Show::Panel => (0, 0, mine),
        };
        s.modules = Modules(on_bar | other_bits);
        s.small = small | mine_small;
        s.mini = mini;
        s.everyone = Modules(s.modules.0 | panel_only | mine_panel);
        s.computers[0].drives = crate::drives::latest();
        s.computers[0].more = crate::more::latest();
        // Notices of trouble, and what the triangles stand for (alert.rs).
        let asked: Vec<_> = (0..remote::MOST)
            .map(|k| {
                let address = Some(wanted_list[k].address.trim().to_string()).filter(|a| remote::parse(a).is_some());
                (address, others[k].as_ref().map(|o| o.more.battery))
            })
            .collect();
        let silent = heard.look(started.elapsed().as_secs(), &asked);
        let mut trouble: Vec<Vec<String>> = vec![Vec::new(); s.computers.len()];
        let (warnings, unwarned);
        {
            let facts = crate::alert::facts(&s.computers, &silent);
            let mut causes = crate::alert::causes(&facts);
            let clock = started.elapsed().as_secs();
            // What a computer that gives no readings had is neither there nor over, nor what one cannot tell before sign-in.
            let away: Vec<u64> = (0..remote::MOST)
                .filter(|k| others[*k].is_none() && remote::parse(&wanted_list[*k].address).is_some())
                .map(|k| crate::alert::owner(&wanted_list[k].address))
                .collect();
            let away = crate::alert::not_known(away, &facts);
            // The panel's lines, and what the person dismissed there. They stand while the notices are off, too.
            board.well(&crate::alert::well(&facts));
            board.look(clock, &facts[0].rules, &crate::dismiss::take_asked(), &mut causes, &away);
            warnings = board.warnings(clock, &causes, &facts);
            unwarned = crate::dismiss::unwarned(&facts, &warnings);
            board.keep();
            let seen = crate::alert::take_seen();
            if crate::alert::on() {
                let say = |h: &crate::alert::Held| crate::alert::say(h, facts.get(h.cause.place()));
                crate::alert::tell(watch.check(clock, &causes, &away).iter().map(say).collect());
                for h in &watch.standing(clock, &causes, seen) {
                    trouble[h.cause.place()].push(say(h));
                }
            } else {
                watch.forget();
            }
            watch.keep(clock);
            if tick % 5 == 0 {
                phone.look(facts, &away, &board);
            }
        }
        if tick % crate::book::EVERY == 0 {
            let listed = |k: usize| remote::parse(&wanted_list[k].address).map(|_| others[k].is_some());
            let top = s.net_top.filter(|_| speed::on());
            log::tell(log::Message::Diary(dates::now(), Box::new(crate::book::seen(&s.computers, &silent, &listed, (unit != Unit::Off).then(|| [CPU, GPU].map(|m| modules.has(m))), top))));
        }
        for (((c, trouble), warnings), unwarned) in s.computers.iter_mut().zip(trouble).zip(warnings).zip(unwarned) {
            (c.trouble, c.warnings, c.unwarned) = (trouble, warnings, unwarned);
        }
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
        for m in 0..OWN {
            let check = if shown.has(m) { MF_CHECKED } else { MF_UNCHECKED };
            let last = if shown.toggled(m).is_none() { MF_GRAYED } else { MF_ENABLED };
            let _ = AppendMenuW(menu, MF_STRING | check | last, MENU_MODULES + m, &HSTRING::from(place::name(m)));
        }
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
        let unit = heat_unit();
        if let Ok(heat) = CreatePopupMenu() {
            for (i, (choice, name)) in Unit::CHOICES.iter().enumerate() {
                let check = if *choice == unit { MF_CHECKED } else { MF_UNCHECKED };
                let _ = AppendMenuW(heat, MF_STRING | check, MENU_HEAT + i, &HSTRING::from(lang::tr(name)));
            }
            // Nothing to choose while there is a temperature, wherever it comes from. The Store does not take a program
            // that asks for administrator rights, so its copy opens the page with the service's own small program.
            let missing = unit != Unit::Off && shown.has(CPU) && !HEAT_KNOWN.load(Ordering::SeqCst);
            let line = if helper_added && !store::packaged() {
                Some((MENU_CPU_HEAT, texts!("Remove the CPU temperature service (Windows asks for approval)")))
            } else if missing && !store::packaged() && helper::offered() {
                Some((MENU_CPU_HEAT, texts!("Get the CPU temperature (Windows asks for approval)")))
            } else if missing {
                Some((MENU_HEAT_HELP, texts!("Get the CPU temperature (opens a web page)")))
            } else {
                None
            };
            if let Some((item, text)) = line {
                let _ = AppendMenuW(heat, MF_SEPARATOR, 0, None);
                let _ = AppendMenuW(heat, MF_STRING, item, &HSTRING::from(lang::tr(text)));
            }
            let _ = AppendMenuW(menu, MF_POPUP, heat.0 as usize, &HSTRING::from(lang::tr("Temperature")));
        }
        let graphs = GRAPHS.load(Ordering::SeqCst);
        let graphs_check = if graphs { MF_CHECKED } else { MF_UNCHECKED };
        let _ = AppendMenuW(menu, MF_STRING | graphs_check, MENU_GRAPHS, &HSTRING::from(lang::tr("Show graphs")));
        let on = starts_with_windows();
        let check = if on { MF_CHECKED } else { MF_UNCHECKED };
        let top = speed::on();
        let top_check = if top { MF_CHECKED } else { MF_UNCHECKED };
        let has_net = if net_on() { MF_ENABLED } else { MF_GRAYED };
        let measure = if top { has_net } else { MF_GRAYED };
        let show_top = lang::fill("Show top speed on the Net meter (checked {0})", &[&choices::every_text(choices::now().every)]);
        let _ = AppendMenuW(menu, MF_STRING | top_check | has_net, MENU_TOP_SPEED, &HSTRING::from(show_top));
        let _ = AppendMenuW(menu, MF_STRING | measure, MENU_MEASURE, &HSTRING::from(lang::tr("Check the top speed now (uses up to 150 MB of data)")));
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
        // Whether sharing works, so that a wrong address is not found out only on the other computer.
        let sharing = match crate::share::status() {
            serve::Status::Listening(address) => Some(lang::fill("Sharing these meters at {0}", &[&address])),
            serve::Status::Cannot(address, why) => Some(crate::share::problem_text(&address.to_string(), &why)),
            serve::Status::Off => None,
        };
        let shared_at = match crate::share::status() {
            serve::Status::Listening(address) => Some(address),
            _ => None,
        };
        let early = early::line(shared_at);
        let more = sharing.is_some() || early.is_some();
        if let Some(text) = sharing {
            let _ = AppendMenuW(menu, MF_STRING | MF_GRAYED, 0, &HSTRING::from(text));
        }
        if let Some((text, ticked)) = early {
            let check = if ticked { MF_CHECKED } else { MF_UNCHECKED };
            let _ = AppendMenuW(menu, MF_STRING | check, MENU_EARLY, &HSTRING::from(text));
        }
        if more {
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
        }
        let _ = AppendMenuW(menu, MF_STRING, MENU_PANEL, &HSTRING::from(lang::tr("Show all computers")));
        let _ = AppendMenuW(menu, MF_STRING, MENU_LOGS, &HSTRING::from(lang::tr("Show logs")));
        let _ = AppendMenuW(menu, MF_STRING, MENU_SETTINGS, &HSTRING::from(lang::tr("Settings")));
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
        let _ = AppendMenuW(menu, MF_STRING | check, MENU_STARTUP, &HSTRING::from(lang::tr("Start when I sign in")));
        let news_check = if news::on() { MF_CHECKED } else { MF_UNCHECKED };
        let _ = AppendMenuW(menu, MF_STRING | news_check, MENU_NEWS, &HSTRING::from(lang::tr("Tell me when there is a new version")));
        if !store::packaged() && !setup::is_installed() {
            let _ = AppendMenuW(menu, MF_STRING, MENU_INSTALL, &HSTRING::from(lang::tr("Install and start when I sign in")));
        }
        let _ = AppendMenuW(menu, MF_STRING, MENU_CLOSE, &HSTRING::from(lang::tr("Close the meters")));
        let mut at = POINT::default();
        let _ = GetCursorPos(&mut at);
        let _ = SetForegroundWindow(menu_host);
        let flags = TPM_RETURNCMD | TPM_NONOTIFY | TPM_BOTTOMALIGN;
        let picked = TrackPopupMenu(menu, flags, at.x, at.y, None, menu_host, None);
        match picked.0 as usize {
            item @ MENU_MODULES.. if item < MENU_MODULES + OWN => {
                if let Some(next) = shown.toggled(item - MENU_MODULES) {
                    if save_number(MODULES_NAME, next.0 as u32) {
                        MODULES.store(next.0 as u32, Ordering::SeqCst);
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
            MENU_EARLY => early::chosen(shared_at, early::Off::of(modules(), heat_unit() != Unit::Off)),
            MENU_HEAT_HELP => {
                ShellExecuteW(None, w!("open"), HEAT_HELP, None, None, SW_SHOWNORMAL);
            }
            MENU_GRAPHS => {
                if save_number(GRAPHS_NAME, !graphs as u32) {
                    GRAPHS.store(!graphs, Ordering::SeqCst);
                } else {
                    say_not_saved();
                }
            }
            MENU_STARTUP => {
                if !set_starts_with_windows(!on) {
                    say_not_saved();
                }
            }
            MENU_TOP_SPEED => {
                if save_number(choices::TOP_SPEED, !top as u32) {
                    take_choices();
                } else {
                    say_not_saved();
                }
            }
            MENU_PANEL => {
                // Enter is still down when it chose the line.
                let enter = windows::Win32::UI::Input::KeyboardAndMouse::GetKeyState(windows::Win32::UI::Input::KeyboardAndMouse::VK_RETURN.0 as i32) < 0;
                let _ = PostMessageW(None, panel::OPEN, WPARAM(panel::menu_asks(enter)), LPARAM(0));
            }
            MENU_LOGS => open_window(viewer::CLASS, viewer::ASK),
            MENU_SETTINGS => open_window(settings::CLASS, settings::ASK),
            MENU_NEWS => {
                if !news::set_on(!news::on()) {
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

/// The hover notes: a tooltip window with one note for each meter's place, which follows the mouse over the meters.
unsafe fn make_tips(widget: HWND) -> Option<HWND> {
    let controls = INITCOMMONCONTROLSEX { dwSize: size_of::<INITCOMMONCONTROLSEX>() as u32, dwICC: ICC_WIN95_CLASSES };
    let _ = InitCommonControlsEx(&controls);
    let tips = CreateWindowExW(
        WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
        TOOLTIPS_CLASSW,
        None,
        WINDOW_STYLE(WS_POPUP.0 | TTS_ALWAYSTIP | TTS_NOPREFIX),
        CW_USEDEFAULT,
        CW_USEDEFAULT,
        CW_USEDEFAULT,
        CW_USEDEFAULT,
        Some(widget),
        None,
        Some(GetModuleHandleW(None).ok()?.into()),
        None,
    )
    .ok()?;
    // Several lines, each kept whole; the note stays while the mouse rests on the meter.
    SendMessageW(tips, TTM_SETMAXTIPWIDTH, None, Some(LPARAM(600)));
    SendMessageW(tips, TTM_SETDELAYTIME, Some(WPARAM(TTDT_AUTOPOP as usize)), Some(LPARAM(30_000)));
    for i in 0..METERS {
        let mut empty = [0u16; 1];
        let mut tool = TTTOOLINFOW {
            cbSize: size_of::<TTTOOLINFOW>() as u32,
            uFlags: TTF_SUBCLASS,
            hwnd: widget,
            uId: i,
            lpszText: PWSTR(empty.as_mut_ptr()),
            ..Default::default()
        };
        SendMessageW(tips, TTM_ADDTOOLW, None, Some(LPARAM(&mut tool as *mut _ as isize)));
    }
    Some(tips)
}

/// The logs and the settings are windows of a second run of this program, so that they cost nothing while closed.
unsafe fn open_window(class: PCWSTR, ask: &str) {
    if !look::bring_forward(class) && !setup::start_again(ask) {
        let text = HSTRING::from(lang::tr("Windows did not open that window. Please try again."));
        MessageBoxW(None, &text, w!("Taskbar System HUD"), MB_ICONWARNING);
    }
}

/// Opens the menu of the meters that are already running. False when no meters are on the taskbar, after waiting a
/// few seconds for meters that are just starting.
unsafe fn open_running_menu() -> bool {
    for _ in 0..20 {
        if let Some(running) = taskbar().and_then(|tray| FindWindowExW(Some(tray), None, WIDGET_CLASS, None).ok()) {
            let _ = AllowSetForegroundWindow(ASFW_ANY);
            let _ = PostMessageW(Some(running), WM_RBUTTONUP, WPARAM(0), LPARAM(0));
            return true;
        }
        std::thread::sleep(std::time::Duration::from_millis(250));
    }
    false
}

extern "system" fn on_message(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_RBUTTONUP => {
                show_menu();
                LRESULT(0)
            }
            // A click on the meters opens the panel with every computer.
            WM_LBUTTONUP => {
                let _ = PostMessageW(None, panel::OPEN, WPARAM(0), LPARAM(0));
                LRESULT(0)
            }
            WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
            CHOICES_CHANGED => {
                take_choices();
                LRESULT(0)
            }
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

/// The icon by the clock's window: it also hears when Explorer starts again, which takes every icon away.
extern "system" fn on_tray(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let again = EXPLORER_MESSAGE.load(Ordering::SeqCst);
    if again != 0 && msg == again {
        EXPLORER_AGAIN.store(true, Ordering::SeqCst);
        return LRESULT(0);
    }
    // Windows is shutting down or signing out, or is about to update this program. Only a window of its own hears it,
    // not the meters, which belong to the taskbar. Without an answer an update waits half a minute and then ends it.
    if msg == WM_ENDSESSION && wp.0 != 0 {
        unsafe {
            let _ = EndMenu();
            PostQuitMessage(0);
        }
        return LRESULT(0);
    }
    panel::on_tray_message(hwnd, msg, wp, lp)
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
    /// The meters as they fit, with those in the short form.
    want: Want,
    readings: Readings,
    /// The hover notes, one for each meter's place.
    tips: Option<HWND>,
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
        // Meters that were started as an administrator still close when an ordinary setup asks them to.
        let _ = ChangeWindowMessageFilterEx(hwnd, WM_CLOSE, MSGFLT_ALLOW, None);
        let tips = make_tips(hwnd);
        let want = Want { modules: Modules::ALL, warm: 0, graphs: true, tall: false, small: 0, short: 0, mini: 0, named: false };
        Some(Widget { hwnd, tray, painter: None, placed: (0, 0, 0), layout: Layout::Hidden, want, readings: Readings::default(), tips })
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
        let still = self.layout == Layout::Compact && self.want.mini & self.want.modules.0 == 0;
        if self.layout == Layout::Hidden || (still && !fresh) {
            return true;
        }
        let Some(p) = self.painter.as_mut() else { return true };
        p.draw(&self.readings, self.want, self.layout, fresh, glide(&self.readings, paint::animations_on()));
        let _ = p.present(self.hwnd);
        if fresh && !IsWindowVisible(self.hwnd).as_bool() {
            let flags = SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW;
            let _ = SetWindowPos(self.hwnd, Some(HWND_TOP), 0, 0, 0, 0, flags);
        }
        true
    }

    /// Gives each meter's hover note its place and its words. A meter not shown gets no place, so no note.
    unsafe fn update_tips(&self, want: Want, scale: f32) {
        let Some(tips) = self.tips else { return };
        let notes = paint::notes(&self.readings);
        let shown = if self.layout == Layout::Hidden { Vec::new() } else { cells(self.layout, want) };
        let mut bar = RECT::default();
        let _ = GetClientRect(self.tray, &mut bar);
        for (i, note) in notes.iter().enumerate() {
            let cell = shown.iter().find(|c| c.meter == i);
            let mini = cell.and_then(|c| c.block);
            // Mini bars have one note for the whole computer, over its whole block, given by its first bar.
            let note = if mini.is_some() { &paint::mini_note(&self.readings, place::computer(i)) } else { note };
            let first = mini.is_none() || shown.iter().find(|c| c.block == mini).is_some_and(|c| c.meter == i);
            let mut text: Vec<u16> = note.encode_utf16().chain([0]).collect();
            let rect = cell.filter(|_| first).map_or(RECT::default(), |c| RECT {
                left: ((mini.unwrap_or(c.text) - if mini.is_some() { place::TILE_PAD / 2 } else { place::GAP / 2 }) as f32 * scale) as i32,
                top: 0,
                right: ((place::end_of(c) + if mini.is_some() { place::TILE_PAD / 2 } else { place::GAP / 2 }) as f32 * scale) as i32,
                bottom: bar.bottom,
            });
            let mut tool = TTTOOLINFOW {
                cbSize: size_of::<TTTOOLINFOW>() as u32,
                hwnd: self.hwnd,
                uId: i,
                rect,
                lpszText: PWSTR(text.as_mut_ptr()),
                ..Default::default()
            };
            SendMessageW(tips, TTM_NEWTOOLRECTW, None, Some(LPARAM(&mut tool as *mut _ as isize)));
            SendMessageW(tips, TTM_UPDATETIPTEXTW, None, Some(LPARAM(&mut tool as *mut _ as isize)));
        }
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
                before_start: g.before_start,
            })
            .collect();
        let height = (bar.bottom as f32 / scale) as i32;
        let want = Want {
            modules,
            warm: self.readings.warm,
            graphs: self.readings.graphs,
            tall: place::tall(height),
            small: self.readings.small,
            short: 0,
            mini: self.readings.mini,
            named: true,
        };
        let (x, layout, want) = place_some_at(&free, height, want, self.readings.spot, (bar.right as f32 / scale / 2.0) as i32);
        // The painter draws only the meters that found room, as they fit.
        self.want = want;
        self.layout = layout;
        self.update_tips(want, scale);
        if self.layout == Layout::Hidden {
            let _ = ShowWindow(self.hwnd, SW_HIDE);
            return;
        }
        let w = (width(self.layout, want) as f32 * scale).round() as i32;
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
    match std::env::args().nth(1).as_deref() {
        Some(viewer::ASK) => return viewer::show(),
        Some(settings::ASK) => return settings::show(),
        Some(report::ASK) => std::process::exit(report::run(&std::env::args().skip(2).collect::<Vec<_>>())),
        Some(connector::ASK) => return connector::serve(),
        _ => {}
    }
    if cfg!(feature = "temperature") {
        if !helper::run_if_asked() {
            helper::alone();
        }
        return;
    }
    if !store::packaged() && (helper::run_if_asked() || early::run_if_asked() || matches!(setup::begin(), setup::Next::Finished)) {
        return;
    }
    unsafe {
        let _only = CreateMutexW(None, false, ONLY_ONE);
        if GetLastError() == ERROR_ALREADY_EXISTS {
            // The download and the copy from the Store may both start at sign-in. Nobody asked for the menu then.
            if !store::started_at_sign_in() && !setup::just_opened() && !open_running_menu() {
                // The other copy holds the place but has no meters on the taskbar: the person is told, rather than
                // nothing happening (seen on a computer that needed a restart).
                MessageBoxW(None, &HSTRING::from(lang::tr(NO_METERS)), w!("Taskbar System HUD"), MB_ICONWARNING | MB_SETFOREGROUND);
            }
            return;
        }
        let Ok(instance) = GetModuleHandleW(None) else { return };
        let cursor = LoadCursorW(None, IDC_ARROW).unwrap_or_default();
        let classes: [(PCWSTR, WNDPROC); 4] = [
            (WIDGET_CLASS, Some(on_message)),
            (w!("TaskbarSystemHudMenu"), Some(on_menu_message)),
            (panel::CLASS, Some(panel::on_message)),
            (panel::TRAY_CLASS, Some(on_tray)),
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

        if store::packaged() {
            store::come_back_after_an_update();
        }
        news::start();
        choices::reload();
        log::start();
        remote::start();
        crate::share::start();
        crate::drives::start();
        crate::more::start();
        let shared = Arc::new(Mutex::new(Readings::default()));
        let for_sampler = shared.clone();
        std::thread::spawn(move || sampler(for_sampler));
        speed::set_on(choices::now().top_speed);
        MODULES.store(saved_modules().0 as u32, Ordering::SeqCst);
        HEAT.store(saved_unit() as u8, Ordering::SeqCst);
        GRAPHS.store(read_number(OWN_KEY, GRAPHS_NAME) != Some(0), Ordering::SeqCst);
        speed::start(shared.clone());

        SetTimer(None, 0, FRAME_MS, None);
        let mut widget: Option<Widget> = None;
        let mut panel = panel::Panel::create(shared.clone());
        let mut tray = panel::Tray::create();
        if let Some(t) = tray.as_ref() {
            EXPLORER_MESSAGE.store(t.restarted_message(), Ordering::SeqCst);
        }
        let mut tray_seq = 0;
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
            if msg.message == panel::OPEN && msg.hwnd.is_invalid() {
                if msg.wParam.0 == panel::NOTICE_CLICK && news::clicked(|| open_window(settings::CLASS, settings::ASK)) {
                    continue;
                }
                let r = shared.lock().unwrap().clone();
                // Above the icon when it was clicked, else above the meters, or above the icon while they are hidden.
                let (by_key, from_icon) = panel::how(msg.wParam.0);
                let by_icon = || tray.as_ref().and_then(|t| t.place());
                let by_meters = || {
                    let w = widget.as_ref().filter(|w| IsWindowVisible(w.hwnd).as_bool())?;
                    let mut r = RECT::default();
                    GetWindowRect(w.hwnd, &mut r).ok().map(|_| r)
                };
                let near = if from_icon { by_icon().or_else(by_meters) } else { by_meters().or_else(by_icon) };
                let near = near.or_else(|| {
                    let mut r = RECT::default();
                    GetWindowRect(taskbar()?, &mut r).ok()?;
                    Some(RECT { left: r.right - 2, ..r })
                });
                if let (Some(p), Some(near)) = (panel.as_mut(), near) {
                    // A click on a notice shows the panel; if it is open already, it stays open.
                    // What stands in the rows in view is on show there, so the triangles stop for it, also when the
                    // click closes a panel that was kept open.
                    let was_open = p.shown();
                    if by_key {
                        p.by_key(&r, near);
                    } else if !(msg.wParam.0 == panel::NOTICE_CLICK && was_open) {
                        p.toggle(&r, near, msg.wParam.0 == panel::ICON_CLICK);
                    }
                    if was_open || p.shown() {
                        panel::looked();
                    }
                }
                continue;
            }
            if msg.message == MENU_ASKED && msg.hwnd.is_invalid() {
                show_menu();
                continue;
            }
            if msg.message == WM_TIMER && msg.hwnd.is_invalid() {
                if let Some(t) = tray.as_mut() {
                    t.follow(&shared, &mut tray_seq, EXPLORER_AGAIN.swap(false, Ordering::SeqCst));
                    news::next(std::time::Instant::now(), |text, warning| t.notify(text, warning));
                }
                if let Some(p) = panel.as_mut().filter(|p| p.shown()) {
                    let r = shared.lock().unwrap().clone();
                    p.refresh(&r, glide(&r, paint::animations_on()));
                }
                if widget.is_none() {
                    widget = Widget::create();
                    // While the taskbar was away, the settings window could not reach the meters.
                    if widget.is_some() {
                        take_choices();
                    }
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

/// A computer that gives no readings for this many seconds leaves the taskbar. A reading counts for
/// five seconds (remote::STALE), so that is half a minute after its last one.
const GONE_AFTER: u32 = 25;

/// Where the other computers' meters go, a bit for each meter.
#[derive(Default, PartialEq, Debug)]
struct Theirs {
    bar: u128,
    small: u128,
    mini: u128,
    panel: u128,
}

impl Theirs {
    /// One computer's meters, as chosen in Settings. While it is gone they are only in the panel.
    fn add(&mut self, show: remote::Show, bits: u128, gone: bool) {
        if gone || show == remote::Show::Panel {
            self.panel |= bits;
            return;
        }
        self.bar |= bits;
        match show {
            remote::Show::Small => self.small |= bits,
            remote::Show::Mini => self.mini |= bits,
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Seen once: a window on the taskbar did not answer, each look took 38 seconds, and the readings waited for it.
    #[test]
    fn a_look_that_hangs_holds_nothing_up() {
        let room = |to| vec![Gap { from: 0, to, beside_tray: true, before_start: false }];
        let (go_on, hangs) = channel::<()>();
        let looks = Looks::start(Duration::from_millis(1), move || {
            let mut count = 0;
            move || {
                count += 1;
                match count {
                    1 => Some(room(100)),
                    // One that finds nothing out changes nothing.
                    2 => None,
                    3 => {
                        let _ = hangs.recv();
                        Some(room(200))
                    }
                    _ => {
                        std::thread::sleep(Duration::from_secs(60));
                        None
                    }
                }
            }
        });
        let soon = || (0..500).find_map(|_| looks.latest().or_else(|| { std::thread::sleep(Duration::from_millis(10)); None }));
        assert_eq!(soon().map(|g| g[0].to), Some(100));
        let began = Instant::now();
        for _ in 0..50 {
            assert!(looks.latest().is_none());
            std::thread::sleep(Duration::from_millis(2));
        }
        assert!(began.elapsed() < Duration::from_secs(5), "asked for while a look hangs, it answers at once");
        go_on.send(()).unwrap();
        assert_eq!(soon().map(|g| g[0].to), Some(200), "the look goes on once the taskbar answers again");
    }

    /// docs/read-with-other-tools.md promises that a meter that is off leaves its figures out at /now, and so with the temperatures.
    #[test]
    fn what_is_switched_off_is_not_shared() {
        use crate::share::Now;
        let one = Some(1.0);
        #[rustfmt::skip]
        let all = Now {
            cpu: one, cpu_heat: one, ram: one, ram_used: one, ram_total: one, gpu: one, gpu_used: one, gpu_total: one, gpu_heat: one, gpu_built_in: true,
            down: one, up: one, processes: one, top: one, heat_off: false,
        };
        let without = |meter| as_shown(all, Modules::ALL.toggled(meter).unwrap(), Unit::Celsius);
        assert_eq!(as_shown(all, Modules::ALL, Unit::Fahrenheit), all);
        assert_eq!(without(CPU), Now { cpu: None, cpu_heat: None, processes: None, ..all });
        assert_eq!(without(RAM), Now { ram: None, ram_used: None, ram_total: None, ..all });
        assert_eq!(without(GPU), Now { gpu: None, gpu_used: None, gpu_total: None, gpu_heat: None, gpu_built_in: false, ..all });
        assert_eq!(without(NET), Now { down: None, up: None, top: None, ..all });
        assert_eq!(as_shown(all, Modules::ALL, Unit::Off), Now { cpu_heat: None, gpu_heat: None, heat_off: true, ..all });
    }

    /// Windows closes a program this way to update it, to sign out and to shut down. A question alone closes nothing.
    #[test]
    fn the_meters_close_when_windows_ends_them() {
        let quits = || unsafe { PeekMessageW(&mut MSG::default(), None, WM_QUIT, WM_QUIT, PM_REMOVE) }.as_bool();
        on_tray(HWND::default(), WM_ENDSESSION, WPARAM(0), LPARAM(0));
        assert!(!quits());
        on_tray(HWND::default(), WM_ENDSESSION, WPARAM(1), LPARAM(1));
        assert!(quits());
    }

    /// A computer that is gone is off the taskbar, in whichever form it was shown, and still in the panel.
    #[test]
    fn a_gone_computer_leaves_the_taskbar_and_stays_in_the_panel() {
        use remote::{bits, Show};
        for show in [Show::Graphs, Show::Small, Show::Mini] {
            let (mut here, mut gone) = (Theirs::default(), Theirs::default());
            here.add(show, bits(0), false);
            gone.add(show, bits(0), true);
            for t in [&mut here, &mut gone] {
                t.add(Show::Mini, bits(1), false);
            }
            assert_eq!((here.bar, here.panel), (bits(0) | bits(1), 0));
            assert_eq!(gone, Theirs { bar: bits(1), small: 0, mini: bits(1), panel: bits(0) });
        }
    }

    /// The zone that Windows reports is read whatever the meters are, and with the CPU meter off it is not
    /// shown and not warned of, as the Warnings window says.
    #[test]
    fn a_zone_warns_only_with_the_cpu_meter_on() {
        let without = Modules::ALL.toggled(CPU).unwrap();
        let read = |meters, unit| own_cpu_heat(Some(96.0), meters, unit);
        assert_eq!([read(Modules::ALL, Unit::Celsius), read(Modules::ALL, Unit::Off)], [Some(96.0), None]);
        assert_eq!([read(without, Unit::Celsius), read(without, Unit::Fahrenheit), read(without, Unit::Off)], [None; 3]);
    }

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
