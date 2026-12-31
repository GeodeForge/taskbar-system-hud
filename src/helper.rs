use crate::lang::tr;
use crate::own::Image;
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::{Condvar, Mutex};
use std::time::Duration;
use windows::core::{w, BSTR, HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Registry::*;
use windows::Win32::System::Rpc::{RPC_C_AUTHN_WINNT, RPC_C_AUTHZ_NONE};
use windows::Win32::System::Services::*;
use windows::Win32::System::SystemInformation::GetTickCount64;
use windows::Win32::System::Threading::{
    CreateEventW, GetExitCodeProcess, OpenEventW, WaitForSingleObject, INFINITE, SYNCHRONIZATION_SYNCHRONIZE,
};
use windows::Win32::System::Variant::{VariantToStringAlloc, VARIANT};
use windows::Win32::System::Wmi::*;
use windows::Win32::UI::Shell::{
    FOLDERID_ProgramFiles, ShellExecuteExW, SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    MessageBoxW, IDYES, MB_ICONINFORMATION, MB_ICONQUESTION, MB_ICONWARNING, MB_SETFOREGROUND, MB_YESNO, MESSAGEBOX_RESULT,
    MESSAGEBOX_STYLE, SW_SHOWNORMAL,
};

const ADD: &str = "--add-cpu-temperature";
const REMOVE: &str = "--remove-cpu-temperature";
/// Asked of the installed program by its own installer, on a computer whose Intel service can give the reading.
pub const OFFER: &str = "--offer-cpu-temperature";
const SERVE: &str = "--cpu-temperature-service";
const SERVICE: PCWSTR = w!("TaskbarSystemHudTemperature");
const SERVICE_TITLE: PCWSTR = w!("Taskbar System HUD temperature");
const INTEL_SERVICES: [PCWSTR; 2] = [w!("esifsvc"), w!("ipfsvc")];
const OFFERED: PCWSTR = w!("TemperatureOffered");
pub const FOLDER: &str = "Taskbar System HUD";
const FILE: &str = "taskbar-system-hud-helper.exe";
const LIVE_KEY: PCWSTR = w!("SOFTWARE\\Taskbar System HUD");
const LIVE_NAME: PCWSTR = w!("CpuTemperature");
const IN_USE: PCWSTR = w!("Global\\TaskbarSystemHudWantsTemperature");
const EVERY: Duration = Duration::from_secs(2);
const FRESH_MS: u64 = 10_000;
const TRIES: usize = 6;

const MOVED: &str = texts!("Nothing was changed, because the program file is no longer where it was when the meters started.\n\n\
    1. Right-click the meters.\n\
    2. Choose \"Close the meters\".\n\
    3. Open the program again.\n\
    4. Try once more.");
const SHARED: &str = texts!("Nothing was changed, because other people who use this computer could change the program where it is now. This \
    option needs a place that only you can change.\n\n\
    To put the program in such a place:\n\n\
    1. Right-click the meters.\n\
    2. Choose \"Install and start when I sign in\".\n\
    3. Try again.");

const OFFER_IT: &str = texts!("Show the processor temperature as well?\n\n\
    Yes: a small Windows service is added to this computer. A service is a program that runs in the background. This \
    one takes the temperature from Intel's own service and passes it to the meters. Windows will ask for your \
    approval once. If Intel's service gives no temperature here, nothing is added.\n\n\
    No: nothing is added. While the meters show no processor temperature, you can add it later:\n\
    1. Right-click the meters.\n\
    2. Open \"Temperature\".");

// The service's own small program, for people whose meters come from the Store.
const ADD_IT: &str = texts!("Add the CPU temperature service?\n\n\
    Yes: a small Windows service is added to this computer. A service is a program that runs in the background. This \
    one takes the processor temperature from Intel's own service and passes it to the meters. It starts with Windows. \
    Windows will ask for your approval.\n\n\
    No: nothing is added.");
const REMOVE_IT: &str = texts!("The CPU temperature service is already on this computer. Do you want to remove it?\n\n\
    Yes: it is removed. Windows will ask for your approval.\n\n\
    No: it stays as it is.");
const IS_ADDED: &str = texts!("The CPU temperature service is added. The meters show the temperature after a few seconds.\n\n\
    To remove the service, open this file again.");
const IS_REMOVED: &str = texts!("The CPU temperature service is removed.");
const NOT_INTEL: &str = texts!("Nothing was added. The temperature comes from Intel's Dynamic Tuning service, and this computer does not have \
    that service.");
const SHARED_FILE: &str = texts!("Nothing was changed, because other people who use this computer could change this file where it is now.\n\n\
    1. Move it to a folder of your own, such as Downloads.\n\
    2. Open it again.");

static STOP: (Mutex<bool>, Condvar) = (Mutex::new(false), Condvar::new());

pub fn run_if_asked() -> bool {
    match std::env::args().nth(1).as_deref() {
        Some(ADD) => {
            if let Err(why) = add() {
                say(tr(why));
                std::process::exit(1);
            }
        }
        Some(REMOVE) => {
            if !remove_or_say() {
                std::process::exit(1);
            }
        }
        Some(OFFER) => offer(),
        Some(SERVE) => serve(),
        _ => return false,
    }
    true
}

pub fn remove_or_say() -> bool {
    let gone = remove();
    if !gone {
        say(tr("The CPU temperature service could not be removed.\n\n1. Restart Windows.\n2. Try again."));
    }
    gone
}

pub fn say(text: &str) {
    show(text, MB_ICONWARNING);
}

pub fn show(text: &str, style: MESSAGEBOX_STYLE) -> MESSAGEBOX_RESULT {
    #[cfg(test)]
    if let Some(answer) = crate::trial::answer(text) {
        return answer;
    }
    unsafe { MessageBoxW(None, &HSTRING::from(text), w!("Taskbar System HUD"), style | MB_SETFOREGROUND) }
}

/// Whether the installer has something to offer. A person is asked once, and keeps the menu for a change of mind. Nobody
/// is asked to approve a service while MSI Afterburner already gives the reading.
pub fn worth_offering() -> bool {
    offered() && !added() && crate::read_number(crate::OWN_KEY, OFFERED) != Some(1) && crate::afterburner::read().is_none()
}

fn offer() {
    if !worth_offering() {
        return;
    }
    let answer = show(tr(OFFER_IT), MB_YESNO | MB_ICONQUESTION);
    crate::save_number(OFFERED, 1);
    if answer == IDYES {
        approved(ADD, false);
    }
}

/// What the service's own small program does when a person opens it.
pub fn alone() {
    let there = added();
    if !there && !offered() {
        return say(tr(NOT_INTEL));
    }
    if show(tr(if there { REMOVE_IT } else { ADD_IT }), MB_YESNO | MB_ICONQUESTION) != IDYES {
        return;
    }
    let went_well = ended(if there { REMOVE } else { ADD }, true) == Some(0);
    // Anything that went wrong has been said by then, and a refused approval needs no words.
    if went_well && added() != there {
        show(tr(if there { IS_REMOVED } else { IS_ADDED }), MB_ICONINFORMATION);
    }
}

pub struct Handle(pub SC_HANDLE);

impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseServiceHandle(self.0);
        }
    }
}

pub fn manager(access: u32) -> Option<Handle> {
    unsafe { OpenSCManagerW(None, None, access).ok().map(Handle) }
}

pub fn open(manager: &Handle, name: PCWSTR, access: u32) -> Option<Handle> {
    unsafe { OpenServiceW(manager.0, name, access).ok().map(Handle) }
}

pub fn offered() -> bool {
    manager(SC_MANAGER_CONNECT)
        .is_some_and(|m| INTEL_SERVICES.iter().any(|s| open(&m, *s, SERVICE_QUERY_STATUS).is_some()))
}

pub fn added() -> bool {
    is_there(SERVICE)
}

pub fn is_there(service: PCWSTR) -> bool {
    manager(SC_MANAGER_CONNECT).is_some_and(|m| open(&m, service, SERVICE_QUERY_STATUS).is_some())
}

pub fn ask_windows(add: bool) {
    std::thread::spawn(move || approved(if add { ADD } else { REMOVE }, false));
}

/// Removes the service with the person's approval. True only once it is gone.
pub fn remove_and_wait() -> bool {
    approved(REMOVE, true);
    !added()
}

/// Starts this program once more with these words, if Windows and the person agree to it. False only where they do not; what
/// else keeps it from starting is said here.
pub fn approved(what: &str, wait: bool) -> bool {
    ended(what, wait).is_some()
}

/// As `approved`, with the exit code of the approved copy: 0 if it went well or was not waited for.
fn ended(what: &str, wait: bool) -> Option<u32> {
    // No test asks for an administrator's rights.
    if cfg!(test) {
        #[cfg(test)]
        return crate::early::stand_in::approve(what).then_some(0);
    }
    // Held until Windows has started the approved copy, and started by the place it really has, not by the
    // name it was opened under: that is the file and the folders that were checked.
    let Some(held) = Image::hold() else {
        say(tr(MOVED));
        return Some(1);
    };
    let Some(path) = held.path().filter(|_| held.is_private()) else {
        say(tr(if cfg!(feature = "temperature") { SHARED_FILE } else { SHARED }));
        return Some(1);
    };
    let path = HSTRING::from(path.as_os_str());
    let what = HSTRING::from(what);
    let mut start = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOASYNC | SEE_MASK_NOCLOSEPROCESS,
        lpVerb: w!("runas"),
        lpFile: PCWSTR(path.as_ptr()),
        lpParameters: PCWSTR(what.as_ptr()),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    unsafe {
        let started = ShellExecuteExW(&mut start).is_ok();
        drop(held);
        let mut code = 0;
        if started && !start.hProcess.is_invalid() {
            if wait {
                WaitForSingleObject(start.hProcess, INFINITE);
                let _ = GetExitCodeProcess(start.hProcess, &mut code);
            }
            let _ = CloseHandle(start.hProcess);
        }
        started.then_some(code)
    }
}

pub struct Wanted(Option<HANDLE>);

impl Wanted {
    pub fn new() -> Wanted {
        Wanted(None)
    }

    pub fn set(&mut self, on: bool) {
        unsafe {
            if on && self.0.is_none() {
                self.0 = CreateEventW(None, true, false, IN_USE).ok();
            } else if !on {
                if let Some(event) = self.0.take() {
                    let _ = CloseHandle(event);
                }
            }
        }
    }
}

fn wanted() -> bool {
    unsafe { OpenEventW(SYNCHRONIZATION_SYNCHRONIZE, false, IN_USE).map(|e| CloseHandle(e)).is_ok() }
}

fn pack(celsius: f64, now: u64) -> u64 {
    now << 8 | celsius.round().clamp(0.0, 255.0) as u64
}

fn unpack(value: u64, now: u64) -> Option<f64> {
    let age = now.checked_sub(value >> 8)?;
    let celsius = (value & 255) as f64;
    (age <= FRESH_MS && celsius > 0.0).then_some(celsius)
}

pub fn read() -> Option<f64> {
    unsafe {
        let mut value = 0u64;
        let mut size = 8u32;
        let into = &mut value as *mut u64 as *mut _;
        RegGetValueW(HKEY_LOCAL_MACHINE, LIVE_KEY, LIVE_NAME, RRF_RT_REG_QWORD, None, Some(into), Some(&mut size))
            .ok()
            .ok()?;
        unpack(value, GetTickCount64())
    }
}

fn text(value: &VARIANT) -> Option<String> {
    unsafe {
        let copied = VariantToStringAlloc(value).ok()?;
        let text = copied.to_string().ok();
        CoTaskMemFree(Some(copied.0 as *const _));
        text
    }
}

struct Entry {
    name: String,
    temperature: u32,
    power: u32,
}

#[derive(Default)]
struct Processor {
    names: HashSet<String>,
}

impl Processor {
    fn pick(&mut self, entries: &[Entry]) -> Option<f64> {
        self.names.extend(entries.iter().filter(|e| e.power > 0).map(|e| e.name.clone()));
        entries
            .iter()
            .filter(|e| self.names.contains(&e.name))
            .filter_map(|e| crate::heat::believable(celsius(e.temperature)))
            .reduce(f64::max)
    }
}

fn celsius(raw: u32) -> f64 {
    if raw >= 2000 {
        raw as f64 / 10.0 - 273.15
    } else {
        raw as f64
    }
}

struct Intel {
    services: IWbemServices,
    processor: Processor,
}

impl Intel {
    fn open() -> Option<Intel> {
        unsafe {
            let locator: IWbemLocator = CoCreateInstance(&WbemLocator, None, CLSCTX_INPROC_SERVER).ok()?;
            let nothing = BSTR::new();
            let services = locator
                .ConnectServer(&BSTR::from("root\\WMI"), &nothing, &nothing, &nothing, 0, &nothing, None)
                .ok()?;
            CoSetProxyBlanket(
                &services,
                RPC_C_AUTHN_WINNT,
                RPC_C_AUTHZ_NONE,
                None,
                RPC_C_AUTHN_LEVEL_CALL,
                RPC_C_IMP_LEVEL_IMPERSONATE,
                None,
                EOAC_NONE,
            )
            .ok()?;
            Some(Intel { services, processor: Processor::default() })
        }
    }

    fn entries(&self) -> Option<Vec<Entry>> {
        unsafe {
            let question = BSTR::from("SELECT InstanceName, Temperature, Power FROM EsifDeviceInformation");
            let flags = WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY;
            let answer = self.services.ExecQuery(&BSTR::from("WQL"), &question, flags, None).ok()?;
            let mut entries = Vec::new();
            loop {
                let mut row = [None];
                let mut count = 0;
                let done = answer.Next(5000, &mut row, &mut count);
                if done.is_err() {
                    return None;
                }
                let Some(row) = row[0].take().filter(|_| count == 1) else { break };
                let get = |name: PCWSTR| {
                    let mut value = VARIANT::default();
                    row.Get(name, 0, &mut value, None, None).ok().map(|_| value)
                };
                let number = |name| get(name).and_then(|v| u32::try_from(&v).ok());
                let name = get(w!("InstanceName")).and_then(|v| text(&v));
                if let (Some(name), Some(temperature), Some(power)) =
                    (name, number(w!("Temperature")), number(w!("Power")))
                {
                    entries.push(Entry { name, temperature, power });
                }
            }
            Some(entries)
        }
    }

    fn read(&mut self) -> Option<f64> {
        let entries = self.entries()?;
        self.processor.pick(&entries)
    }
}

fn helper_path() -> Option<PathBuf> {
    Some(crate::setup::known_folder(&FOLDERID_ProgramFiles)?.join(FOLDER).join(FILE))
}

pub fn state(service: &Handle) -> Option<SERVICE_STATUS_CURRENT_STATE> {
    let mut status = SERVICE_STATUS::default();
    unsafe { QueryServiceStatus(service.0, &mut status).ok()? };
    Some(status.dwCurrentState)
}

pub fn wait_until(mut done: impl FnMut() -> bool) -> bool {
    for _ in 0..40 {
        if done() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    false
}

fn add() -> Result<(), &'static str> {
    const NO_READING: &str =
        texts!("Nothing was added, because this computer's Intel service did not give a processor temperature.");
    const NOT_ADDED: &str = texts!("The CPU temperature service could not be added, and nothing of it is left on this computer.");
    const HALF_ADDED: &str = texts!("Something went wrong while adding the CPU temperature service. To correct this:\n\n1. Restart Windows.\n2. Wait a minute, and look at the meters. If they show the CPU temperature, you do not need to do anything else.\n3. If they do not, add the service again. If you can only remove it, remove it first and then add it.");
    const SILENT: &str = texts!("The CPU temperature service was added but gave no reading, so it was removed again.");
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    let mut intel = Intel::open().ok_or(NO_READING)?;
    let found = (0..TRIES).any(|_| {
        let seen = intel.read().is_some();
        if !seen {
            std::thread::sleep(Duration::from_secs(1));
        }
        seen
    });
    if !found {
        return Err(NO_READING);
    }
    if !remove() {
        return Err(texts!("An earlier CPU temperature service is still closing.\n\n1. Restart Windows.\n2. Try again."));
    }
    if create().is_none() {
        return Err(if remove() { NOT_ADDED } else { HALF_ADDED });
    }
    let mut asking = Wanted::new();
    asking.set(true);
    if !wait_until(|| read().is_some()) {
        asking.set(false);
        return Err(if remove() { SILENT } else { HALF_ADDED });
    }
    Ok(())
}

fn create() -> Option<()> {
    let path = helper_path()?;
    std::fs::create_dir_all(path.parent()?).ok()?;
    std::fs::write(&path, Image::hold()?.bytes()?).ok()?;
    let command = HSTRING::from(format!("\"{}\" {SERVE}", path.display()));
    unsafe {
        let manager = manager(SC_MANAGER_CREATE_SERVICE)?;
        let service = CreateServiceW(
            manager.0,
            SERVICE,
            SERVICE_TITLE,
            SERVICE_ALL_ACCESS,
            SERVICE_WIN32_OWN_PROCESS,
            SERVICE_AUTO_START,
            SERVICE_ERROR_NORMAL,
            &command,
            None,
            None,
            None,
            None,
            None,
        )
        .ok()
        .map(Handle)?;
        let mut text: Vec<u16> =
            "Reads the processor temperature for the meters on the taskbar.\0".encode_utf16().collect();
        let about = SERVICE_DESCRIPTIONW { lpDescription: PWSTR(text.as_mut_ptr()) };
        ChangeServiceConfig2W(service.0, SERVICE_CONFIG_DESCRIPTION, Some(&about as *const _ as *const _)).ok()?;
        let mut only: Vec<u16> = "SeChangeNotifyPrivilege\0\0".encode_utf16().collect();
        let rights = SERVICE_REQUIRED_PRIVILEGES_INFOW { pmszRequiredPrivileges: PWSTR(only.as_mut_ptr()) };
        let info = Some(&rights as *const _ as *const _);
        ChangeServiceConfig2W(service.0, SERVICE_CONFIG_REQUIRED_PRIVILEGES_INFO, info).ok()?;
        StartServiceW(service.0, None).ok()
    }
}

/// Stops a service and takes it away. True also if there was none.
pub fn remove_service(name: PCWSTR) -> bool {
    let Some(manager) = manager(SC_MANAGER_CONNECT) else { return false };
    if let Some(service) = open(&manager, name, SERVICE_ALL_ACCESS) {
        unsafe {
            let mut status = SERVICE_STATUS::default();
            let _ = ControlService(service.0, SERVICE_CONTROL_STOP, &mut status);
            let stopped = wait_until(|| state(&service) == Some(SERVICE_STOPPED));
            if !stopped || DeleteService(service.0).is_err() {
                return false;
            }
        }
    } else if is_there(name) {
        return false;
    }
    drop(manager);
    wait_until(|| !is_there(name))
}

fn remove() -> bool {
    if !remove_service(SERVICE) {
        return false;
    }
    unsafe {
        let _ = RegDeleteKeyW(HKEY_LOCAL_MACHINE, LIVE_KEY);
    }
    let Some(path) = helper_path() else { return false };
    let gone = wait_until(|| !path.exists() || std::fs::remove_file(&path).is_ok());
    if let Some(folder) = path.parent() {
        let _ = std::fs::remove_dir(folder);
    }
    gone
}

fn serve() {
    dispatch(SERVICE, service_main);
}

/// Hands this process to Windows as a service, until that has stopped.
pub fn dispatch(service: PCWSTR, main: unsafe extern "system" fn(u32, *mut PWSTR)) {
    let mut name: Vec<u16> = unsafe { service.as_wide() }.iter().copied().chain([0]).collect();
    let table = [
        SERVICE_TABLE_ENTRYW { lpServiceName: PWSTR(name.as_mut_ptr()), lpServiceProc: Some(main) },
        SERVICE_TABLE_ENTRYW::default(),
    ];
    unsafe {
        let _ = StartServiceCtrlDispatcherW(table.as_ptr());
    }
}

extern "system" fn on_control(
    control: u32,
    _: u32,
    _: *mut core::ffi::c_void,
    _: *mut core::ffi::c_void,
) -> u32 {
    if control == SERVICE_CONTROL_STOP {
        *STOP.0.lock().unwrap() = true;
        STOP.1.notify_all();
    }
    0
}

/// Waits so long, or until Windows stops the service. True once it is to stop.
pub fn stopped_within(time: Duration) -> bool {
    let stop = STOP.0.lock().unwrap();
    *STOP.1.wait_timeout_while(stop, time, |stop| !*stop).unwrap().0
}

unsafe extern "system" fn service_main(_: u32, _: *mut PWSTR) {
    as_service(SERVICE, publish);
}

/// What a service does while it runs, told to Windows before and after.
pub fn as_service(service: PCWSTR, work: impl FnOnce()) {
    unsafe {
        let Ok(handle) = RegisterServiceCtrlHandlerExW(service, Some(on_control), None) else { return };
        let tell = |state| {
            let status = SERVICE_STATUS {
                dwServiceType: SERVICE_WIN32_OWN_PROCESS,
                dwCurrentState: state,
                dwControlsAccepted: if state == SERVICE_RUNNING { SERVICE_ACCEPT_STOP } else { 0 },
                ..Default::default()
            };
            let _ = SetServiceStatus(handle, &status);
        };
        tell(SERVICE_RUNNING);
        work();
        tell(SERVICE_STOPPED);
    }
}

fn publish() {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let mut key = HKEY::default();
        let made = RegCreateKeyExW(
            HKEY_LOCAL_MACHINE,
            LIVE_KEY,
            None,
            None,
            REG_OPTION_VOLATILE,
            KEY_SET_VALUE,
            None,
            &mut key,
            None,
        );
        if made.is_err() {
            return;
        }
        let mut intel = None;
        loop {
            if wanted() {
                if intel.is_none() {
                    intel = Intel::open();
                }
                match intel.as_mut().map(|i| (i.read(), i.processor.names.is_empty())) {
                    Some((Some(c), _)) => {
                        let value = pack(c, GetTickCount64()).to_le_bytes();
                        let _ = RegSetValueExW(key, LIVE_NAME, None, REG_QWORD, Some(&value));
                    }
                    Some((None, false)) => intel = None,
                    _ => {}
                }
            } else {
                intel = None;
            }
            if stopped_within(EVERY) {
                break;
            }
        }
        let _ = RegCloseKey(key);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(name: &str, temperature: u32, power: u32) -> Entry {
        Entry { name: name.into(), temperature, power }
    }

    #[test]
    fn the_processor_is_the_entry_that_draws_power() {
        let mut p = Processor::default();
        assert_eq!(p.pick(&[entry("board", 90, 0), entry("cpu", 69, 0)]), None);
        assert_eq!(p.pick(&[entry("board", 90, 0), entry("cpu", 71, 296)]), Some(71.0));
        assert_eq!(p.pick(&[entry("board", 90, 0), entry("cpu", 70, 0)]), Some(70.0));
        assert_eq!(p.pick(&[entry("cpu", 0, 296)]), None);
    }

    #[test]
    fn both_ways_of_writing_a_temperature_are_understood() {
        assert_eq!(celsius(71), 71.0);
        assert!((celsius(3442) - 71.05).abs() < 0.01);
    }

    #[test]
    fn an_old_reading_is_not_shown() {
        let value = pack(71.4, 50_000);
        assert_eq!(unpack(value, 52_000), Some(71.0));
        assert_eq!(unpack(value, 61_000), None);
        assert_eq!(unpack(value, 40_000), None);
        assert_eq!(unpack(0, 5_000), None);
    }

    #[test]
    #[ignore = "reads this machine; run with --ignored --nocapture"]
    fn live_helper() {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        println!("intel {:?}", Intel::open().map(|mut i| i.read()));
        println!("helper offered {} added {} reading {:?} worth offering {}", offered(), added(), read(), worth_offering());
    }
}
