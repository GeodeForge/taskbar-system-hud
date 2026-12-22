//! The processor temperature from MSI Afterburner, while it is running. It shares its readings with other programs in
//! a block of memory, laid out as its own MAHMSharedMemory.h says (version 2). Reading it needs no administrator
//! rights. Any program of the same person could make a block by that name, so nothing in it is trusted unchecked.

use std::time::{SystemTime, UNIX_EPOCH};
use windows::core::w;
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::System::Memory::{
    MapViewOfFile, OpenFileMappingW, UnmapViewOfFile, VirtualQuery, FILE_MAP_READ, MEMORY_BASIC_INFORMATION,
};

const SIGNATURE: u32 = u32::from_be_bytes(*b"MAHM");
const MAJOR: u32 = 2;
const HEADER: usize = 32;
const NAME: usize = 260;
const VALUE: usize = 5 * NAME;
const SOURCE: usize = VALUE + 20;
const ENTRY: usize = SOURCE + 4;
const PROCESSOR_HEAT: u32 = 0x80;
/// More than Afterburner ever writes; a longer block is not read past this.
const MOST: usize = 1 << 20;
/// Afterburner can be set to look as seldom as once a minute.
const FRESH: i64 = 65;

pub fn read() -> Option<f64> {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).ok()?.as_secs() as i64;
    processor(&block()?, now)
}

/// A copy of the block. It is opened anew each time, so that it goes away when Afterburner closes.
fn block() -> Option<Vec<u8>> {
    unsafe {
        let mapping = OpenFileMappingW(FILE_MAP_READ.0, false, w!("MAHMSharedMemory")).ok()?;
        let view = MapViewOfFile(mapping, FILE_MAP_READ, 0, 0, 0);
        let _ = CloseHandle(mapping);
        if view.Value.is_null() {
            return None;
        }
        let mut about = MEMORY_BASIC_INFORMATION::default();
        let known = VirtualQuery(Some(view.Value), &mut about, size_of::<MEMORY_BASIC_INFORMATION>());
        let size = if known == 0 { 0 } else { about.RegionSize.min(MOST) };
        let mut copy = vec![0u8; size];
        std::ptr::copy_nonoverlapping(view.Value as *const u8, copy.as_mut_ptr(), size);
        let _ = UnmapViewOfFile(view);
        Some(copy)
    }
}

fn number(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(bytes.get(at..at.checked_add(4)?)?.try_into().ok()?))
}

/// The hottest reading that is marked as the processor's, in degrees Celsius.
fn processor(bytes: &[u8], now: i64) -> Option<f64> {
    let head = |i: usize| number(bytes, i * 4);
    if head(0)? != SIGNATURE || head(1)? >> 16 != MAJOR {
        return None;
    }
    let (start, count, size) = (head(2)? as usize, head(3)? as usize, head(4)? as usize);
    // The clock may be put right between two looks, so a stamp a little ahead of it is taken as well.
    let age = now - head(5)? as i64;
    if start < HEADER || size < ENTRY || !(-FRESH..=FRESH).contains(&age) {
        return None;
    }
    bytes
        .get(start..)?
        .chunks_exact(size)
        .take(count)
        .filter(|e| number(e, SOURCE) == Some(PROCESSOR_HEAT))
        .filter_map(|e| {
            let value = f32::from_bits(number(e, VALUE)?) as f64;
            let unit = e[NAME..2 * NAME].split(|b| *b == 0).next()?;
            crate::heat::believable(if unit.ends_with(b"F") { (value - 32.0) / 1.8 } else { value })
        })
        .reduce(f64::max)
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: i64 = 1_797_852_513;

    fn made(entries: &[(u32, f32, &[u8])]) -> Vec<u8> {
        let head = [SIGNATURE, 0x20000, HEADER as u32, entries.len() as u32, ENTRY as u32, NOW as u32, 1, 1304];
        let mut bytes: Vec<u8> = head.iter().flat_map(|n| n.to_le_bytes()).collect();
        for (source, value, unit) in entries {
            let mut e = vec![0u8; ENTRY];
            e[NAME..NAME + unit.len()].copy_from_slice(unit);
            e[VALUE..VALUE + 4].copy_from_slice(&value.to_le_bytes());
            e[SOURCE..].copy_from_slice(&source.to_le_bytes());
            bytes.extend(e);
        }
        bytes.resize(bytes.len().next_multiple_of(4096), 0);
        bytes
    }

    fn with(at: usize, number: u32) -> Vec<u8> {
        let mut bytes = made(&[(0x80, 66.0, b"\xB0C")]);
        bytes[at * 4..at * 4 + 4].copy_from_slice(&number.to_le_bytes());
        bytes
    }

    #[test]
    fn only_the_processor_temperature_is_taken() {
        let bytes = made(&[(0, 57.0, b"\xB0C"), (0x80, 66.0, b"\xB0C"), (0x90, 99.0, b"%")]);
        assert_eq!(processor(&bytes, NOW), Some(66.0));
        assert_eq!(processor(&made(&[(0, 57.0, b"\xB0C"), (0x90, 99.0, b"%")]), NOW), None);
        assert_eq!(processor(&made(&[(0x80, 61.0, b"\xB0C"), (0x80, 72.0, b"\xB0C")]), NOW), Some(72.0));
        assert_eq!(processor(&made(&[(0x80, 212.0, b"\xB0F")]), NOW), Some(100.0));
    }

    #[test]
    fn a_missing_or_impossible_reading_is_not_shown() {
        for value in [f32::MAX, f32::NAN, f32::INFINITY, 0.0, -40.0, 300.0] {
            assert_eq!(processor(&made(&[(0x80, value, b"\xB0C")]), NOW), None, "{value}");
        }
    }

    #[test]
    fn an_old_block_or_one_that_is_closing_is_not_read() {
        let bytes = made(&[(0x80, 66.0, b"\xB0C")]);
        assert_eq!(processor(&bytes, NOW + 60), Some(66.0));
        assert_eq!(processor(&bytes, NOW + 66), None);
        assert_eq!(processor(&bytes, NOW - 66), None);
        assert_eq!(processor(&with(0, 0xDEAD), NOW), None);
        assert_eq!(processor(&with(1, 0x10000), NOW), None);
    }

    #[test]
    fn a_block_with_false_sizes_is_harmless() {
        for (at, number) in [(2, 0), (2, u32::MAX), (2, 5000), (4, 0), (4, 100), (4, u32::MAX), (3, 0)] {
            assert_eq!(processor(&with(at, number), NOW), None, "{at} {number}");
        }
        assert_eq!(processor(&with(3, u32::MAX), NOW), Some(66.0));
        let whole = made(&[(0x80, 66.0, b"\xB0C")]);
        for length in [0, 3, 31, 32, HEADER + ENTRY - 1] {
            assert_eq!(processor(&whole[..length], NOW), None, "{length}");
        }
    }

    #[test]
    #[ignore = "reads this machine; run with --ignored --nocapture"]
    fn live_afterburner() {
        println!("afterburner {:?} in {:?} bytes", read(), block().map(|b| b.len()));
    }
}
