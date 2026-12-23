//! Processor use and memory, from Windows.
use windows::Win32::Foundation::FILETIME;
use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows::Win32::System::Threading::GetSystemTimes;

const GIGABYTE: f32 = (1u64 << 30) as f32;

fn ticks(time: FILETIME) -> u64 {
    u64::from(time.dwHighDateTime) << 32 | u64::from(time.dwLowDateTime)
}

/// Works out use from how far the counters moved since last time.
#[derive(Default)]
pub struct Cpu {
    idle: u64,
    total: u64,
}

impl Cpu {
    pub fn read(&mut self) -> Option<f32> {
        let (mut idle, mut kernel, mut user) = Default::default();
        // SAFETY: writes three times.
        unsafe { GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user)) }.ok()?;
        // Kernel time already includes idle time.
        self.step(ticks(idle), ticks(kernel) + ticks(user))
    }

    fn step(&mut self, idle: u64, total: u64) -> Option<f32> {
        let before = std::mem::replace(self, Self { idle, total });
        let passed = total.checked_sub(before.total).filter(|&passed| passed > 0 && before.total > 0)?;
        Some((100.0 * (1.0 - idle.saturating_sub(before.idle) as f32 / passed as f32)).clamp(0.0, 100.0))
    }
}

/// Memory in use and in total, in gigabytes.
pub fn memory() -> Option<(f32, f32)> {
    let mut status = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    // SAFETY: the block says how big it is.
    unsafe { GlobalMemoryStatusEx(&mut status) }.ok()?;
    Some(((status.ullTotalPhys - status.ullAvailPhys) as f32 / GIGABYTE, status.ullTotalPhys as f32 / GIGABYTE))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn use_is_the_share_that_was_not_idle() {
        let mut cpu = Cpu::default();
        assert_eq!(cpu.step(500, 1000), None, "nothing to compare with yet");
        assert_eq!(cpu.step(575, 1100), Some(25.0));
        assert_eq!(cpu.step(575, 1100), None);
    }
}
