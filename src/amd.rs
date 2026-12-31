use std::ffi::c_void;
use windows::core::{s, w};
use windows::Win32::System::Com::CoTaskMemAlloc;
use windows::Win32::System::LibraryLoader::{
    GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32,
};

const SENSORS: usize = 256;
const PROCESSOR: usize = 32;
/// What a graphics chip draws, and what its whole card does, in watts.
const CHIP_POWER: usize = 23;
const CARD_POWER: usize = 73;

type Context = *mut c_void;
type RawFn = unsafe extern "system" fn() -> isize;
type Allocate = unsafe extern "system" fn(i32) -> *mut c_void;
type CreateFn = unsafe extern "C" fn(Allocate, i32, *mut Context) -> i32;
type DestroyFn = unsafe extern "C" fn(Context) -> i32;
type CountFn = unsafe extern "C" fn(Context, *mut i32) -> i32;
type QueryFn = unsafe extern "C" fn(Context, i32, *mut Log) -> i32;

#[repr(C)]
#[derive(Clone, Copy)]
struct Sensor {
    supported: i32,
    value: i32,
}

#[repr(C)]
struct Log {
    size: i32,
    sensors: [Sensor; SENSORS],
}

unsafe extern "system" fn allocate(size: i32) -> *mut c_void {
    CoTaskMemAlloc(size.max(0) as usize)
}

pub struct Amd {
    driver: Driver,
    adapter: i32,
}

/// AMD's driver, once it has been opened.
struct Driver {
    context: Context,
    destroy: DestroyFn,
    query: QueryFn,
    adapters: i32,
}

impl Amd {
    pub fn open() -> Option<Amd> {
        let driver = Driver::open()?;
        let adapter = (0..driver.adapters).find(|a| driver.sensors(*a).and_then(|s| reading(s[PROCESSOR])).is_some())?;
        Some(Amd { driver, adapter })
    }

    pub fn processor(&self) -> Option<f64> {
        self.driver.sensors(self.adapter).and_then(|s| reading(s[PROCESSOR]))
    }
}

/// The processor's temperature by AMD's driver, read aside, because a driver can hang. Asked with whether it is wanted. The driver is
/// opened again a minute after it did not answer, at most `tries` times one after the other.
pub fn processor_aside(tries: u32) -> crate::aside::Aside<bool, Option<f64>> {
    const RETRY: u32 = 60;
    crate::aside::Aside::each_second(move || {
        let (mut amd, mut left, mut wait): (Option<Amd>, u32, u32) = (None, tries, 0);
        move |wanted: bool| {
            wait = wait.saturating_sub(1);
            if !wanted {
                return None;
            }
            if amd.is_none() && left > 0 && wait == 0 {
                amd = Amd::open();
                wait = RETRY;
                left = if amd.is_some() { tries } else { left - 1 };
            }
            let read = amd.as_ref().and_then(|a| a.processor());
            if read.is_none() && amd.take().is_some() {
                wait = RETRY;
            }
            read
        }
    })
}

/// The graphics cards that AMD's driver knows, for what they draw. Not tried on a real one.
pub struct Graphics(Driver);

impl Graphics {
    pub fn open() -> Option<Graphics> {
        Driver::open().map(Graphics)
    }

    pub fn watts(&self) -> Option<f64> {
        let all: Vec<_> = (0..self.0.adapters).filter_map(|a| self.0.sensors(a)).collect();
        card_watts(&all)
    }
}

/// The driver lists a card once for each of its sockets, so the highest of its answers is taken and not their sum: with
/// two cards only one counts. Graphics that know the processor's temperature are built into it, and in its own figure.
fn card_watts(adapters: &[[Sensor; SENSORS]]) -> Option<f64> {
    let watts = |s: &[Sensor; SENSORS]| {
        let read = |i: usize| Some(s[i]).filter(|s| s.supported != 0 && s.value > 0).map(|s| s.value as f64);
        read(CARD_POWER).or_else(|| Some(read(CHIP_POWER)? * crate::power::CARD_OVER_CHIP))
    };
    adapters.iter().filter(|s| s[PROCESSOR].supported == 0).filter_map(watts).reduce(f64::max)
}

impl Driver {
    fn open() -> Option<Driver> {
        unsafe {
            let lib = LoadLibraryExW(w!("atiadlxx.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok()?;
            let create = std::mem::transmute::<RawFn, CreateFn>(GetProcAddress(lib, s!("ADL2_Main_Control_Create"))?);
            let destroy =
                std::mem::transmute::<RawFn, DestroyFn>(GetProcAddress(lib, s!("ADL2_Main_Control_Destroy"))?);
            let count =
                std::mem::transmute::<RawFn, CountFn>(GetProcAddress(lib, s!("ADL2_Adapter_NumberOfAdapters_Get"))?);
            let query =
                std::mem::transmute::<RawFn, QueryFn>(GetProcAddress(lib, s!("ADL2_New_QueryPMLogData_Get"))?);
            let mut context: Context = std::ptr::null_mut();
            if create(allocate, 1, &mut context) != 0 {
                return None;
            }
            let mut driver = Driver { context, destroy, query, adapters: 0 };
            (count(context, &mut driver.adapters) == 0).then_some(driver)
        }
    }

    fn sensors(&self, adapter: i32) -> Option<[Sensor; SENSORS]> {
        let mut log = Log { size: 0, sensors: [Sensor { supported: 0, value: 0 }; SENSORS] };
        log.size = size_of::<Log>() as i32;
        let answer = unsafe { (self.query)(self.context, adapter, &mut log) };
        (answer == 0).then_some(log.sensors)
    }
}

fn reading(sensor: Sensor) -> Option<f64> {
    (sensor.supported != 0).then_some(sensor.value as f64).and_then(crate::heat::believable)
}

impl Drop for Driver {
    fn drop(&mut self) {
        unsafe {
            (self.destroy)(self.context);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_card_is_counted_once_and_built_in_graphics_not_at_all() {
        let made = |set: &[(usize, i32)]| {
            let mut s = [Sensor { supported: 0, value: 0 }; SENSORS];
            set.iter().for_each(|(i, value)| s[*i] = Sensor { supported: 1, value: *value });
            s
        };
        // Two sockets of one card, whose driver tells of the whole card, and the processor's own graphics.
        let card = made(&[(CHIP_POWER, 90), (CARD_POWER, 118)]);
        let own = made(&[(CHIP_POWER, 150), (PROCESSOR, 61)]);
        assert_eq!(card_watts(&[card, card, own]), Some(118.0));
        // A driver that knows the chip alone: the memory and the board draw besides.
        assert!((card_watts(&[made(&[(CHIP_POWER, 100)])]).unwrap() - 117.0).abs() < 1e-9);
        assert_eq!(card_watts(&[own]), None);
        assert_eq!(card_watts(&[made(&[(CHIP_POWER, 0)])]), None);
    }

    #[test]
    fn only_a_supported_and_believable_sensor_counts() {
        let r = |supported, value| reading(Sensor { supported, value });
        assert_eq!(r(1, 41), Some(41.0));
        assert_eq!(r(0, 41), None);
        assert_eq!(r(1, 0), None);
        assert_eq!(size_of::<Log>(), 4 + 8 * SENSORS);
    }
}
