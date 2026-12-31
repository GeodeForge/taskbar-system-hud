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

/// Where green and bronze sit on the scale from cool (0) to the limit (1).
pub const GREEN: f64 = 0.4;
pub const BRONZE: f64 = 0.6;

/// How warm a reading is for its part, from 0 (cool, shown blue) through GREEN (the lower half of normal heat) and
/// BRONZE (the upper half) to 1 (at its limit, red): cool at 50 degrees or more below the limit, green from 40 to 32
/// below, bronze from 28 to 20 below, and at the limit 3 below it, blended between.
pub fn warmth(celsius: f64, limit: Option<f64>) -> f64 {
    let left = limit.unwrap_or(USUAL_LIMIT) - celsius;
    // Blue, then green for the lower half of normal heat and bronze for the upper half, then red.
    let warmth = match left {
        l if l > 40.0 => ((50.0 - l) / 10.0).max(0.0) * GREEN,
        l if l > 32.0 => GREEN,
        l if l > 28.0 => GREEN + (32.0 - l) / 4.0 * (BRONZE - GREEN),
        l if l >= 20.0 => BRONZE,
        l => BRONZE + (20.0 - l) / 17.0 * (1.0 - BRONZE),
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

/// The zones, read aside, because it is the computer's firmware that answers. They are looked for again while there are none:
/// each second for the first `quick` times, since the counter may not be ready soon after a start, then each minute.
pub fn zones_aside(quick: u32) -> crate::aside::Aside<(), Option<f64>> {
    crate::aside::Aside::each_second(move || {
        let (mut zones, mut missed) = (Zones::open(), 0u32);
        move |()| {
            if zones.is_none() {
                missed = missed.wrapping_add(1);
                if missed <= quick || missed % 60 == 0 {
                    zones = Zones::open();
                }
                return None;
            }
            zones.as_mut().and_then(|z| z.read())
        }
    })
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
    /// Windows says the chip is built into the processor. Its own memory says nothing about that: some processors set
    /// aside tens of gigabytes for their graphics.
    pub built_in: bool,
    /// It is a chip, and no screen that a program makes.
    pub chip: bool,
}

/// Whether an adapter is a chip, by what Windows says of its kind (D3DKMT_ADAPTERTYPE, whose bits stand in this order). The
/// screen of a remote desktop, a shared one and one on a USB cable have an "indirect display device", which draws nothing
/// itself and gives the memory of the chip that does as its own. One that Windows does not tell the kind of is taken for a chip.
pub fn is_chip(kind: Option<u32>) -> bool {
    const SOFTWARE: u32 = 1 << 2;
    const INDIRECT_DISPLAY: u32 = 1 << 6;
    kind.is_none_or(|k| k & (SOFTWARE | INDIRECT_DISPLAY) == 0)
}

/// The adapters that Windows marks as built into the processor, by their identifier (LUID).
fn built_in_adapters() -> Vec<(i32, u32)> {
    use windows::Win32::Foundation::LUID;
    use windows::Win32::Graphics::DXCore::*;
    let mut found = Vec::new();
    unsafe {
        let Ok(factory) = DXCoreCreateAdapterFactory::<IDXCoreAdapterFactory>() else { return found };
        let Ok(list) = factory.CreateAdapterList::<IDXCoreAdapterList>(&[DXCORE_ADAPTER_ATTRIBUTE_D3D12_GRAPHICS]) else { return found };
        for i in 0..list.GetAdapterCount() {
            let Ok(adapter) = list.GetAdapter::<IDXCoreAdapter>(i) else { continue };
            let (mut luid, mut integrated) = (LUID::default(), 0u8);
            let asked = adapter.GetProperty(InstanceLuid, size_of::<LUID>(), &mut luid as *mut _ as *mut _).is_ok()
                && adapter.GetProperty(IsIntegrated, 1, &mut integrated as *mut _ as *mut _).is_ok();
            if asked && integrated != 0 {
                found.push((luid.HighPart, luid.LowPart));
            }
        }
    }
    found
}

pub fn capacities() -> Vec<Capacity> {
    let mut found = Vec::new();
    let built_in = built_in_adapters();
    each_adapter(|adapter| {
        if let Some(size) = ask::<D3DKMT_SEGMENTSIZEINFO>(adapter, KMTQAITYPE_GETSEGMENTSIZE) {
            let luid = adapter.AdapterLuid;
            let about = ask::<D3DKMT_ADAPTERREGISTRYINFO>(adapter, KMTQAITYPE_ADAPTERREGISTRYINFO);
            found.push(Capacity {
                luid: format!("luid_0x{:08x}_0x{:08x}", luid.HighPart, luid.LowPart),
                own: size.DedicatedVideoMemorySize,
                borrowed: size.DedicatedSystemMemorySize + size.SharedSystemMemorySize,
                name: about.map(|a| until_zero(&a.AdapterString)).filter(|n| !n.is_empty()),
                built_in: built_in.contains(&(luid.HighPart, luid.LowPart)),
                chip: is_chip(ask::<D3DKMT_ADAPTERTYPE>(adapter, KMTQAITYPE_ADAPTERTYPE).map(|t| unsafe { t.Anonymous.Value })),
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
    #[ignore = "reads this machine; run with --ignored --nocapture"]
    fn live_adapters() {
        let built_in = built_in_adapters();
        each_adapter(|a| {
            let kind = |what| ask::<D3DKMT_ADAPTERTYPE>(a, what).map(|t| format!("{:#018b}", unsafe { t.Anonymous.Value }));
            let name = ask::<D3DKMT_ADAPTERREGISTRYINFO>(a, KMTQAITYPE_ADAPTERREGISTRYINFO).map(|r| until_zero(&r.AdapterString));
            let size = ask::<D3DKMT_SEGMENTSIZEINFO>(a, KMTQAITYPE_GETSEGMENTSIZE).map(|s| [s.DedicatedVideoMemorySize, s.DedicatedSystemMemorySize, s.SharedSystemMemorySize].map(|b| b >> 20));
            let heat = ask::<D3DKMT_ADAPTER_PERFDATA>(a, KMTQAITYPE_ADAPTERPERFDATA).map(|d| d.Temperature);
            let limits = ask::<D3DKMT_ADAPTER_PERFDATACAPS>(a, KMTQAITYPE_ADAPTERPERFDATA_CAPS).map(|c| (c.TemperatureWarning, c.TemperatureMax));
            let luid = (a.AdapterLuid.HighPart, a.AdapterLuid.LowPart);
            println!("{luid:x?} {name:?}, type {:?}, of its rendering {:?}, MiB {size:?}, built in {}, heat {heat:?} of {limits:?}", kind(KMTQAITYPE_ADAPTERTYPE), kind(KMTQAITYPE_ADAPTERTYPE_RENDER), built_in.contains(&luid));
        });
    }

    #[test]
    fn warmth_follows_the_distance_to_the_limit() {
        assert_eq!(warmth(40.0, Some(95.0)), 0.0);
        assert_eq!(warmth(45.0, Some(95.0)), 0.0);
        assert_eq!(warmth(50.0, Some(95.0)), GREEN / 2.0);
        // Green from 55 to 63, then bronze by 67 until 75, against a limit of 95.
        assert_eq!((warmth(55.0, Some(95.0)), warmth(63.0, Some(95.0))), (GREEN, GREEN));
        assert_eq!((warmth(67.0, Some(95.0)), warmth(75.0, Some(95.0))), (BRONZE, BRONZE));
        assert_eq!(warmth(92.0, Some(95.0)), 1.0);
        assert_eq!(warmth(60.0, None), GREEN);
        assert!(warmth(85.0, Some(105.0)) < warmth(85.0, Some(95.0)));
        assert!((1..120).all(|c| warmth(c as f64, None) <= warmth(c as f64 + 1.0, None)));
        assert_eq!((sane_limit(0.0), sane_limit(95.0)), (None, Some(95.0)));
    }
}
