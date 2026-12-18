use windows::core::{w, PCWSTR};
use windows::Wdk::Graphics::Direct3D::*;
use windows::Win32::Globalization::{GetLocaleInfoEx, LOCALE_IMEASURE, LOCALE_RETURN_NUMBER};
use windows::Win32::System::Performance::*;

const PROOF_OF_LIFE: f64 = 3.0;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Unit {
    Off,
    Celsius,
    Fahrenheit,
}

impl Unit {
    /// The menu's choices; the names go through lang::tr, which leaves the two units as they are.
    pub const CHOICES: [(Unit, &'static str); 3] = [(Unit::Celsius, "°C"), (Unit::Fahrenheit, "°F"), (Unit::Off, texts!("Off"))];

    pub fn from_saved(saved: Option<u32>) -> Unit {
        match saved {
            Some(0) => Unit::Off,
            Some(1) => Unit::Celsius,
            Some(2) => Unit::Fahrenheit,
            _ if region_uses_fahrenheit() => Unit::Fahrenheit,
            _ => Unit::Celsius,
        }
    }

    pub fn write(self, celsius: f64) -> Option<String> {
        match self {
            Unit::Off => None,
            Unit::Celsius => Some(format!("{celsius:.0}°C")),
            Unit::Fahrenheit => Some(format!("{:.0}°F", celsius * 1.8 + 32.0)),
        }
    }
}

fn region_uses_fahrenheit() -> bool {
    let mut number = [0u16; 2];
    let size = unsafe { GetLocaleInfoEx(None, LOCALE_IMEASURE | LOCALE_RETURN_NUMBER, Some(&mut number)) };
    size != 0 && number[0] == 1
}

pub fn believable(celsius: f64) -> Option<f64> {
    (5.0..=125.0).contains(&celsius).then_some(celsius)
}

const USUAL_LIMIT: f64 = 95.0;

pub fn sane_limit(celsius: f64) -> Option<f64> {
    (70.0..=125.0).contains(&celsius).then_some(celsius)
}

/// How warm a reading is for its part, from 0 (cool, shown blue) through 0.5 (normal, green) to 1 (at its limit,
/// red): cool at 50 degrees or more below the limit, normal from 40 to 20 below, and at the limit 3 below it,
/// blended between.
pub fn warmth(celsius: f64, limit: Option<f64>) -> f64 {
    let left = limit.unwrap_or(USUAL_LIMIT) - celsius;
    let warmth = match left {
        l if l > 40.0 => (50.0 - l) / 20.0,
        l if l >= 20.0 => 0.5,
        l => 0.5 + (20.0 - l) / 34.0,
    };
    warmth.clamp(0.0, 1.0)
}

pub struct Moving {
    low: f64,
    high: f64,
}

impl Moving {
    pub fn new() -> Moving {
        Moving { low: f64::INFINITY, high: f64::NEG_INFINITY }
    }

    pub fn accept(&mut self, celsius: f64) -> Option<f64> {
        let celsius = believable(celsius)?;
        self.low = self.low.min(celsius);
        self.high = self.high.max(celsius);
        (self.high - self.low >= PROOF_OF_LIFE).then_some(celsius)
    }
}

pub struct Zones {
    query: PDH_HQUERY,
    counter: PDH_HCOUNTER,
    moving: Moving,
}

impl Zones {
    pub fn open() -> Option<Zones> {
        unsafe {
            let mut query = PDH_HQUERY::default();
            if PdhOpenQueryW(PCWSTR::null(), 0, &mut query) != 0 {
                return None;
            }
            let mut z = Zones { query, counter: PDH_HCOUNTER::default(), moving: Moving::new() };
            let path = w!("\\Thermal Zone Information(*)\\High Precision Temperature");
            (PdhAddEnglishCounterW(query, path, 0, &mut z.counter) == 0).then_some(z)
        }
    }

    pub fn read(&mut self) -> Option<f64> {
        if unsafe { PdhCollectQueryData(self.query) } != 0 {
            return None;
        }
        let hottest = crate::counters::values(self.counter)?
            .into_iter()
            .map(|(_, tenths_kelvin)| tenths_kelvin / 10.0 - 273.15)
            .fold(f64::NEG_INFINITY, f64::max);
        self.moving.accept(hottest)
    }
}

impl Drop for Zones {
    fn drop(&mut self) {
        unsafe {
            PdhCloseQuery(self.query);
        }
    }
}

fn each_adapter(mut visit: impl FnMut(&D3DKMT_ADAPTERINFO)) {
    unsafe {
        let mut list = D3DKMT_ENUMADAPTERS2::default();
        if D3DKMTEnumAdapters2(&mut list).is_err() || list.NumAdapters == 0 {
            return;
        }
        let mut adapters = vec![D3DKMT_ADAPTERINFO::default(); list.NumAdapters as usize];
        list.pAdapters = adapters.as_mut_ptr();
        if D3DKMTEnumAdapters2(&mut list).is_err() {
            return;
        }
        for adapter in &adapters[..(list.NumAdapters as usize).min(adapters.len())] {
            visit(adapter);
            let _ = D3DKMTCloseAdapter(&D3DKMT_CLOSEADAPTER { hAdapter: adapter.hAdapter });
        }
    }
}

fn ask<T: Default>(adapter: &D3DKMT_ADAPTERINFO, what: KMTQUERYADAPTERINFOTYPE) -> Option<T> {
    let mut data = T::default();
    let mut query = D3DKMT_QUERYADAPTERINFO {
        hAdapter: adapter.hAdapter,
        Type: what,
        pPrivateDriverData: &mut data as *mut T as *mut _,
        PrivateDriverDataSize: size_of::<T>() as u32,
    };
    unsafe { D3DKMTQueryAdapterInfo(&mut query) }.is_ok().then_some(data)
}

pub fn graphics() -> Option<(f64, Option<f64>)> {
    let mut hottest: Option<(f64, Option<f64>)> = None;
    each_adapter(|adapter| {
        let data = ask::<D3DKMT_ADAPTER_PERFDATA>(adapter, KMTQAITYPE_ADAPTERPERFDATA);
        if let Some(t) = data.and_then(|d| believable(d.Temperature as f64 / 10.0)) {
            if hottest.is_none_or(|h| t > h.0) {
                let caps = ask::<D3DKMT_ADAPTER_PERFDATACAPS>(adapter, KMTQAITYPE_ADAPTERPERFDATA_CAPS);
                let limits = caps.map_or([0, 0], |c| [c.TemperatureWarning, c.TemperatureMax]);
                hottest = Some((t, limits.into_iter().find_map(|l| sane_limit(l as f64 / 10.0))));
            }
        }
    });
    hottest
}

fn until_zero(wide: &[u16]) -> String {
    let end = wide.iter().position(|c| *c == 0).unwrap_or(wide.len());
    String::from_utf16_lossy(&wide[..end])
}

pub struct Capacity {
    pub luid: String,
    pub own: u64,
    pub borrowed: u64,
    pub name: Option<String>,
}

pub fn capacities() -> Vec<Capacity> {
    let mut found = Vec::new();
    each_adapter(|adapter| {
        if let Some(size) = ask::<D3DKMT_SEGMENTSIZEINFO>(adapter, KMTQAITYPE_GETSEGMENTSIZE) {
            let luid = adapter.AdapterLuid;
            let about = ask::<D3DKMT_ADAPTERREGISTRYINFO>(adapter, KMTQAITYPE_ADAPTERREGISTRYINFO);
            found.push(Capacity {
                luid: format!("luid_0x{:08x}_0x{:08x}", luid.HighPart, luid.LowPart),
                own: size.DedicatedVideoMemorySize,
                borrowed: size.DedicatedSystemMemorySize + size.SharedSystemMemorySize,
                name: about.map(|a| until_zero(&a.AdapterString)).filter(|n| !n.is_empty()),
            });
        }
    });
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sensor_that_never_moves_is_not_shown() {
        let mut m = Moving::new();
        for _ in 0..1000 {
            assert_eq!(m.accept(27.9), None);
        }
    }

    #[test]
    fn a_sensor_that_moves_is_shown_from_then_on() {
        let mut m = Moving::new();
        assert_eq!(m.accept(45.0), None);
        assert_eq!(m.accept(47.0), None);
        assert_eq!(m.accept(48.0), Some(48.0));
        assert_eq!(m.accept(46.0), Some(46.0));
        assert_eq!(m.accept(-273.0), None);
    }

    #[test]
    fn units() {
        assert_eq!(Unit::Celsius.write(48.4).as_deref(), Some("48°C"));
        assert_eq!(Unit::Fahrenheit.write(100.0).as_deref(), Some("212°F"));
        assert_eq!(Unit::Off.write(48.0), None);
        assert_eq!(Unit::from_saved(Some(0)), Unit::Off);
    }

    #[test]
    #[ignore = "reads this machine; run with --ignored --nocapture"]
    fn live_heat() {
        println!("graphics {:?} C, zones {:?}", graphics(), Zones::open().and_then(|mut z| z.read()));
        println!("fahrenheit region {}, processes {:?}", region_uses_fahrenheit(), crate::sample::read_processes());
    }

    #[test]
    fn warmth_follows_the_distance_to_the_limit() {
        assert_eq!(warmth(40.0, Some(95.0)), 0.0);
        assert_eq!(warmth(45.0, Some(95.0)), 0.0);
        assert_eq!(warmth(50.0, Some(95.0)), 0.25);
        assert_eq!((warmth(55.0, Some(95.0)), warmth(75.0, Some(95.0))), (0.5, 0.5));
        assert_eq!(warmth(92.0, Some(95.0)), 1.0);
        assert_eq!(warmth(65.0, None), 0.5);
        assert!(warmth(85.0, Some(105.0)) < warmth(85.0, Some(95.0)));
        assert!((1..120).all(|c| warmth(c as f64, None) <= warmth(c as f64 + 1.0, None)));
        assert_eq!((sane_limit(0.0), sane_limit(95.0)), (None, Some(95.0)));
    }
}
