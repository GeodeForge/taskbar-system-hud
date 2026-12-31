use crate::heat::{capacities, Capacity};
use crate::sample::{Graphics, Memory};
use std::collections::HashMap;
use windows::core::{w, PCWSTR};
use windows::Win32::System::Performance::*;

const OWN_MEMORY: u64 = 1 << 30;

pub struct Counters {
    query: PDH_HQUERY,
    engines: PDH_HCOUNTER,
    dedicated: PDH_HCOUNTER,
    shared: PDH_HCOUNTER,
    capacities: Vec<Capacity>,
}

impl Counters {
    pub fn open() -> Option<Counters> {
        unsafe {
            let mut query = PDH_HQUERY::default();
            if PdhOpenQueryW(PCWSTR::null(), 0, &mut query) != 0 {
                return None;
            }
            let mut c = Counters {
                query,
                engines: PDH_HCOUNTER::default(),
                dedicated: PDH_HCOUNTER::default(),
                shared: PDH_HCOUNTER::default(),
                capacities: capacities(),
            };
            let added = [
                PdhAddEnglishCounterW(query, w!("\\GPU Engine(*)\\Utilization Percentage"), 0, &mut c.engines),
                PdhAddEnglishCounterW(query, w!("\\GPU Adapter Memory(*)\\Dedicated Usage"), 0, &mut c.dedicated),
                PdhAddEnglishCounterW(query, w!("\\GPU Adapter Memory(*)\\Shared Usage"), 0, &mut c.shared),
            ];
            (added == [0, 0, 0] && PdhCollectQueryData(query) == 0).then_some(c)
        }
    }

    pub fn read(&self) -> Option<Graphics> {
        if unsafe { PdhCollectQueryData(self.query) } != 0 {
            return None;
        }
        let load = busiest_engine(&values(self.engines)?);
        let busiest = self.busiest_adapter()?;
        let built_in = busiest.as_ref().and_then(|(name, _)| self.capacities.iter().find(|c| name.starts_with(&c.luid))).is_some_and(|c| c.built_in);
        let memory = busiest.map_or(Memory { used: 0, total: 0 }, |(name, (own, borrowed))| {
            let capacity = self.capacities.iter().find(|c| name.starts_with(&c.luid));
            in_use(own as u64, borrowed as u64, capacity.map(|c| (c.own, c.borrowed)))
        });
        let heat = crate::heat::graphics();
        Some(Graphics { load, memory, celsius: heat.map(|h| h.0), limit: heat.and_then(|h| h.1), built_in, watts: None })
    }

    /// The chip with the most memory in use, which is the one that the meter measures.
    fn busiest_adapter(&self) -> Option<Option<(String, (f64, f64))>> {
        let mut adapters: HashMap<String, (f64, f64)> = HashMap::new();
        for (name, bytes) in values(self.dedicated)? {
            adapters.entry(name.to_lowercase()).or_default().0 += bytes;
        }
        for (name, bytes) in values(self.shared)? {
            adapters.entry(name.to_lowercase()).or_default().1 += bytes;
        }
        Some(adapters.into_iter().max_by(|a, b| (a.1 .0 + a.1 .1).total_cmp(&(b.1 .0 + b.1 .1))))
    }

    pub fn name(&self) -> Option<String> {
        let busiest = self.busiest_adapter()??.0;
        self.capacities.iter().find(|c| busiest.starts_with(&c.luid))?.name.clone()
    }
}

impl Drop for Counters {
    fn drop(&mut self) {
        unsafe {
            PdhCloseQuery(self.query);
        }
    }
}

pub fn values(counter: PDH_HCOUNTER) -> Option<Vec<(String, f64)>> {
    unsafe {
        let (mut bytes, mut count) = (0u32, 0u32);
        let first = PdhGetFormattedCounterArrayW(counter, PDH_FMT_DOUBLE, &mut bytes, &mut count, None);
        if first == 0 {
            return Some(Vec::new());
        }
        if first != PDH_MORE_DATA {
            return None;
        }
        let mut buffer = vec![0u64; bytes as usize / 8 + 1];
        let items = buffer.as_mut_ptr() as *mut PDH_FMT_COUNTERVALUE_ITEM_W;
        if PdhGetFormattedCounterArrayW(counter, PDH_FMT_DOUBLE, &mut bytes, &mut count, Some(items)) != 0 {
            return None;
        }
        let items = std::slice::from_raw_parts(items, count as usize);
        Some(
            items
                .iter()
                .filter(|i| matches!(i.FmtValue.CStatus, PDH_CSTATUS_VALID_DATA | PDH_CSTATUS_NEW_DATA))
                .filter_map(|i| Some((i.szName.to_string().ok()?, i.FmtValue.Anonymous.doubleValue)))
                .collect(),
        )
    }
}

fn in_use(own: u64, borrowed: u64, capacity: Option<(u64, u64)>) -> Memory {
    match capacity {
        Some((own_total, _)) if own_total >= OWN_MEMORY => Memory { used: own, total: own_total },
        Some((own_total, borrowed_total)) => Memory { used: own + borrowed, total: own_total + borrowed_total },
        None => Memory { used: own + borrowed, total: 0 },
    }
}

fn busiest_engine(readings: &[(String, f64)]) -> f64 {
    let mut engines: HashMap<&str, f64> = HashMap::new();
    for (name, load) in readings {
        let engine = name.find("luid_").map_or(name.as_str(), |at| &name[at..]);
        *engines.entry(engine).or_default() += load;
    }
    engines.into_values().fold(0.0, f64::max).clamp(0.0, 100.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn programs_sharing_an_engine_add_up_and_separate_engines_do_not() {
        let r = |n: &str, v: f64| (n.to_string(), v);
        let load = busiest_engine(&[
            r("pid_1_luid_0xA_0xB_phys_0_eng_0_engtype_3D", 20.0),
            r("pid_2_luid_0xA_0xB_phys_0_eng_0_engtype_3D", 15.0),
            r("pid_2_luid_0xA_0xB_phys_0_eng_5_engtype_VideoDecode", 30.0),
        ]);
        assert_eq!(load, 35.0);
        assert_eq!(busiest_engine(&[]), 0.0);
    }

    #[test]
    fn memory_is_measured_against_what_the_chip_really_has() {
        const GB: u64 = 1 << 30;
        let pair = |m: Memory| (m.used, m.total);
        assert_eq!(pair(in_use(3 * GB, GB, Some((8 * GB, 12 * GB)))), (3 * GB, 8 * GB));
        assert_eq!(pair(in_use(0, GB, Some((GB / 8, 4 * GB)))), (GB, 4 * GB + GB / 8));
        assert_eq!(pair(in_use(GB, GB, None)), (2 * GB, 0));
    }

    #[test]
    #[ignore = "reads this machine; run with --ignored --nocapture"]
    fn live_counters() {
        let c = Counters::open().unwrap();
        for cap in &c.capacities {
            println!("adapter {:?} own {} MiB built in {}", cap.name, cap.own >> 20, cap.built_in);
        }
        for _ in 0..4 {
            std::thread::sleep(std::time::Duration::from_secs(1));
            let g = c.read().unwrap();
            println!("counters {:.1}% {} of {} MiB {:?} C limit {:?} built in {}", g.load, g.memory.used >> 20, g.memory.total >> 20, g.celsius, g.limit, g.built_in);
        }
    }
}
