use std::ffi::c_void;
use windows::core::{s, w};
use windows::Win32::System::Com::CoTaskMemAlloc;
use windows::Win32::System::LibraryLoader::{
    GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32,
};

const SENSORS: usize = 256;
const PROCESSOR: usize = 32;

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
    context: Context,
    destroy: DestroyFn,
    query: QueryFn,
    adapter: i32,
}

impl Amd {
    pub fn open() -> Option<Amd> {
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
            let mut amd = Amd { context, destroy, query, adapter: 0 };
            let mut adapters = 0;
            if count(context, &mut adapters) != 0 {
                return None;
            }
            amd.adapter = (0..adapters).find(|a| amd.sensor(*a).and_then(reading).is_some())?;
            Some(amd)
        }
    }

    fn sensor(&self, adapter: i32) -> Option<Sensor> {
        let mut log = Log { size: 0, sensors: [Sensor { supported: 0, value: 0 }; SENSORS] };
        log.size = size_of::<Log>() as i32;
        let answer = unsafe { (self.query)(self.context, adapter, &mut log) };
        (answer == 0).then_some(log.sensors[PROCESSOR])
    }

    pub fn processor(&self) -> Option<f64> {
        self.sensor(self.adapter).and_then(reading)
    }
}

fn reading(sensor: Sensor) -> Option<f64> {
    (sensor.supported != 0).then_some(sensor.value as f64).and_then(crate::heat::believable)
}

impl Drop for Amd {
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
    fn only_a_supported_and_believable_sensor_counts() {
        let r = |supported, value| reading(Sensor { supported, value });
        assert_eq!(r(1, 41), Some(41.0));
        assert_eq!(r(0, 41), None);
        assert_eq!(r(1, 0), None);
        assert_eq!(size_of::<Log>(), 4 + 8 * SENSORS);
    }
}
