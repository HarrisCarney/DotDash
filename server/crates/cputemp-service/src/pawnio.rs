use std::ffi::c_void;

use windows::core::{w, Owned, Result};
use windows::Win32::Foundation::{GENERIC_READ, GENERIC_WRITE, HANDLE, WAIT_ABANDONED, WAIT_OBJECT_0};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_ATTRIBUTE_NORMAL, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
};
use windows::Win32::System::Threading::{
    CreateMutexExW, ReleaseMutex, WaitForSingleObject, MUTEX_MODIFY_STATE, SYNCHRONIZATION_SYNCHRONIZE,
};
use windows::Win32::System::IO::DeviceIoControl;

use crate::{Access, Cpu, Driver, Register};

// From PawnIO's pawnio_um.h: CTL_CODE(41394, function, METHOD_BUFFERED, FILE_ANY_ACCESS)
const LOAD_BINARY: u32 = 41394 << 16 | 0x821 << 2;
const EXECUTE_FN: u32 = 41394 << 16 | 0x841 << 2;

static INTEL: &[u8] = include_bytes!("../modules/IntelMSR.bin");
static AMD: &[u8] = include_bytes!("../modules/AMDFamily17.bin");

/// PawnIO's driver with the one module this processor needs. The driver itself checks the module's signature.
pub struct PawnIo {
    device: Owned<HANDLE>,
    /// Shared by every program that reads AMD's registers, because it takes two steps that must not mix.
    turn: Option<Owned<HANDLE>>,
}

impl PawnIo {
    pub fn open(cpu: Cpu) -> Option<Self> {
        Self::load(cpu).ok()
    }

    fn load(cpu: Cpu) -> Result<Self> {
        let (module, turn) = match cpu {
            Cpu::Intel => (INTEL, None),
            Cpu::Amd { .. } => (AMD, Some(shared_turn()?)),
        };
        unsafe {
            // The full device path. The short name `\\.\PawnIO` could be taken by another program.
            let device = Owned::new(CreateFileW(
                w!(r"\\?\GLOBALROOT\Device\PawnIO"),
                (GENERIC_READ | GENERIC_WRITE).0,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                None,
                OPEN_EXISTING,
                FILE_ATTRIBUTE_NORMAL,
                None,
            )?);
            DeviceIoControl(*device, LOAD_BINARY, Some(module.as_ptr().cast()), module.len() as u32, None, 0, None, None)?;
            Ok(Self { device, turn })
        }
    }

    fn execute(&self, request: &[u8; 40]) -> Option<u64> {
        let (mut value, mut written) = (0u64, 0);
        unsafe {
            DeviceIoControl(
                *self.device,
                EXECUTE_FN,
                Some(request.as_ptr().cast()),
                request.len() as u32,
                Some((&raw mut value).cast::<c_void>()),
                size_of::<u64>() as u32,
                Some(&mut written),
                None,
            )
            .ok()?;
        }
        (written == 8).then_some(value)
    }
}

/// The function's name in 32 bytes, then the one number it takes.
fn request(register: Register) -> [u8; 40] {
    let (function, address) = match register {
        Register::IntelTarget => ("ioctl_read_msr", 0x1a2u64),
        Register::IntelPackage => ("ioctl_read_msr", 0x1b1),
        Register::AmdCurrent => ("ioctl_read_smn", 0x59800),
    };
    let mut request = [0; 40];
    request[..function.len()].copy_from_slice(function.as_bytes());
    request[32..].copy_from_slice(&address.to_le_bytes());
    request
}

fn shared_turn() -> Result<Owned<HANDLE>> {
    // If this service is the first to need it, other hardware monitors must still be able to use it.
    let access = Access::new("D:(A;;GA;;;SY)(A;;GA;;;BA)(A;;0x100001;;;AU)")?;
    let rights = SYNCHRONIZATION_SYNCHRONIZE | MUTEX_MODIFY_STATE;
    unsafe { Ok(Owned::new(CreateMutexExW(Some(&access.attributes()), w!(r"Global\Access_PCI"), 0, rights.0)?)) }
}

impl Driver for PawnIo {
    fn read(&mut self, register: Register) -> Option<u64> {
        let request = request(register);
        let Some(turn) = &self.turn else { return self.execute(&request) };
        // No turn, no reading: mixing with another program could make it write to the wrong register.
        let waited = unsafe { WaitForSingleObject(**turn, 50) };
        if waited != WAIT_OBJECT_0 && waited != WAIT_ABANDONED {
            return None;
        }
        let value = self.execute(&request);
        unsafe { _ = ReleaseMutex(**turn) };
        value
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_and_requests() {
        assert_eq!((LOAD_BINARY, EXECUTE_FN), (0xa1b2_2084, 0xa1b2_2104));
        let sent = request(Register::IntelPackage);
        assert_eq!(&sent[..15], b"ioctl_read_msr\0");
        assert_eq!(sent[32..], [0xb1, 1, 0, 0, 0, 0, 0, 0]);
        assert_eq!(request(Register::AmdCurrent)[32..], [0, 0x98, 5, 0, 0, 0, 0, 0]);
    }
}
