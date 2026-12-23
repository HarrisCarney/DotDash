//! What Afterburner and RivaTuner publish for other programs, if they happen to be running.
use std::collections::HashMap;

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::System::Memory::{
    MapViewOfFile, OpenFileMappingW, UnmapViewOfFile, VirtualQuery, FILE_MAP_READ, MEMORY_BASIC_INFORMATION,
};
use windows::Win32::System::SystemInformation::GetTickCount;

use crate::frames::Rate;

const HEADER: usize = 32;
const LARGEST: usize = 64_000_000;

/// The CPU temperature, from Afterburner's own driver.
pub fn afterburner_cpu_temp() -> Option<f32> {
    // Header: signature, version, header size, number of readings, size of each.
    let data = copy(w!("MAHMSharedMemory"), |h| u32_at(h, 8)?.checked_add(u32_at(h, 12)?.checked_mul(u32_at(h, 16)?)?))?;
    cpu_temp_in(&data)
}

/// Every program RivaTuner is attached to that is drawing. None when RivaTuner is not running.
pub fn riva_tuner() -> Option<HashMap<u32, Rate>> {
    // Header: signature, version, size of each program, where they start, how many.
    let data = copy(w!("RTSSSharedMemoryV2"), |h| u32_at(h, 12)?.checked_add(u32_at(h, 8)?.checked_mul(u32_at(h, 16)?)?))?;
    // SAFETY: no conditions.
    rates_in(&data, unsafe { GetTickCount() })
}

/// Copies a block of shared memory. `size` works out its length from its first bytes.
fn copy(name: PCWSTR, size: impl Fn(&[u8]) -> Option<usize>) -> Option<Vec<u8>> {
    // SAFETY: the view is only read, within the length Windows reports for it, and released on the way out.
    unsafe {
        let mapping = OpenFileMappingW(FILE_MAP_READ.0, false, name).ok()?;
        let view = MapViewOfFile(mapping, FILE_MAP_READ, 0, 0, 0);
        _ = CloseHandle(mapping);
        if view.Value.is_null() {
            return None;
        }
        let mut info = MEMORY_BASIC_INFORMATION::default();
        let known = VirtualQuery(Some(view.Value), &mut info, size_of::<MEMORY_BASIC_INFORMATION>()) != 0;
        let room = if known { info.RegionSize } else { 0 };
        let read = |length: usize| {
            let mut data = vec![0u8; length];
            std::ptr::copy_nonoverlapping(view.Value.cast::<u8>(), data.as_mut_ptr(), length);
            data
        };
        let data = (room >= HEADER)
            .then(|| read(HEADER))
            .and_then(|header| size(&header))
            .filter(|&length| (HEADER..=room.min(LARGEST)).contains(&length))
            .map(read);
        _ = UnmapViewOfFile(view);
        data
    }
}

fn u32_at(data: &[u8], at: usize) -> Option<usize> {
    data.get(at..)?.first_chunk::<4>().map(|b| u32::from_le_bytes(*b) as usize)
}

fn cpu_temp_in(data: &[u8]) -> Option<f32> {
    let (start, count, size) = (u32_at(data, 8)?, u32_at(data, 12)?, u32_at(data, 16)?);
    if data.get(..4)? != b"MHAM" || size < 1304 {
        return None;
    }
    data.get(start..)?.chunks_exact(size).take(count).find_map(|reading| {
        let name = reading[..260].split(|&b| b == 0).next()?;
        let value = f32::from_le_bytes(*reading[1300..].first_chunk::<4>()?);
        // "No reading" is a huge number.
        (name == b"CPU temperature" && (0.0..1000.0).contains(&value)).then_some(value)
    })
}

fn rates_in(data: &[u8], now: u32) -> Option<HashMap<u32, Rate>> {
    let (size, start, count) = (u32_at(data, 8)?, u32_at(data, 12)?, u32_at(data, 16)?);
    if data.get(..4)? != b"SSTR" || size < 284 {
        return None;
    }
    let rate = |program: &[u8]| {
        let number = |at| u32_at(program, at).map(|v| v as u32);
        let (pid, from, to, frames, micros) = (number(0)?, number(268)?, number(272)?, number(276)?, number(280)?);
        let (span, age) = (to.wrapping_sub(from), now.wrapping_sub(to) as i32);
        if pid == 0 || frames == 0 || span == 0 || span > 60_000 || age > 3000 {
            return None; // an empty place, or not drawing any more
        }
        let fps = 1000.0 * frames as f32 / span as f32;
        let frame_ms = if (1..5_000_000).contains(&micros) { micros as f32 / 1000.0 } else { 1000.0 / fps };
        Some((pid, Rate { fps, low: None, frame_ms }))
    };
    Some(data.get(start..)?.chunks_exact(size).take(count).filter_map(rate).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn put(data: &mut [u8], values: &[(usize, u32)]) {
        for (at, value) in values {
            data[*at..at + 4].copy_from_slice(&value.to_le_bytes());
        }
    }

    #[test]
    fn finds_programs_that_are_drawing() {
        let mut data = vec![0; 64 + 3 * 300];
        data[..4].copy_from_slice(b"SSTR");
        put(&mut data, &[(8, 300), (12, 64), (16, 3)]);
        // Number, start, end, frames, last frame. The second stopped long ago.
        for (i, (pid, from, to)) in [(11, 9_000, 10_000), (12, 1_000, 2_000)].into_iter().enumerate() {
            let o = 64 + i * 300;
            put(&mut data, &[(o, pid), (o + 268, from), (o + 272, to), (o + 276, 144), (o + 280, 7_000)]);
        }
        let rates = rates_in(&data, 10_500).unwrap();
        assert_eq!(rates, HashMap::from([(11, Rate { fps: 144.0, low: None, frame_ms: 7.0 })]));
        assert!(rates_in(&data[..200], 10_500).unwrap().is_empty(), "cut short");
        assert_eq!(rates_in(&data[..20], 10_500), None);
    }

    #[test]
    fn reads_only_the_cpu_temperature() {
        let mut data = vec![0; 32 + 2 * 1324];
        data[..4].copy_from_slice(b"MHAM");
        put(&mut data, &[(8, 32), (12, 2), (16, 1324)]);
        for (i, (name, value)) in [("GPU temperature", 50.0f32), ("CPU temperature", 61.0)].into_iter().enumerate() {
            let o = 32 + i * 1324;
            data[o..o + name.len()].copy_from_slice(name.as_bytes());
            data[o + 1300..o + 1304].copy_from_slice(&value.to_le_bytes());
        }
        assert_eq!(cpu_temp_in(&data), Some(61.0));
        data[32 + 1324 + 1300..][..4].copy_from_slice(&f32::MAX.to_le_bytes());
        assert_eq!(cpu_temp_in(&data), None);
        assert_eq!(cpu_temp_in(&data[..10]), None);
    }
}
