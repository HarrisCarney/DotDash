//! One file over HTTPS, and whether it is the right one.
use std::ffi::c_void;
use std::path::Path;
use std::time::{Duration, Instant};

use windows::core::{w, Result, HSTRING, PCWSTR};
use windows::Win32::Foundation::{
    CERT_E_REVOCATION_FAILURE, CRYPT_E_NO_REVOCATION_CHECK, CRYPT_E_REVOCATION_OFFLINE, HWND,
};
use windows::Win32::Networking::WinHttp::{
    WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest, WinHttpQueryDataAvailable, WinHttpQueryHeaders,
    WinHttpReadData, WinHttpReceiveResponse, WinHttpSendRequest, WinHttpSetTimeouts, WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
    WINHTTP_FLAG_SECURE, WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_QUERY_STATUS_CODE,
};
use windows::Win32::Security::Cryptography::{BCryptHash, BCRYPT_SHA256_ALG_HANDLE};
use windows::Win32::Security::WinTrust::{
    WinVerifyTrust, WINTRUST_ACTION_GENERIC_VERIFY_V2, WINTRUST_DATA, WINTRUST_DATA_0, WINTRUST_FILE_INFO,
    WTD_CHOICE_FILE, WTD_REVOKE_NONE, WTD_REVOKE_WHOLECHAIN, WTD_STATEACTION_CLOSE, WTD_STATEACTION_VERIFY, WTD_UI_NONE,
};

struct Handle(*mut c_void);

impl Handle {
    fn new(handle: *mut c_void) -> Result<Self> {
        if handle.is_null() { Err(windows::core::Error::from_thread()) } else { Ok(Self(handle)) }
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        unsafe { _ = WinHttpCloseHandle(self.0) };
    }
}

/// `None` when the server has no such file, or not exactly `size` bytes within the limit. Windows checks the server's
/// certificate, follows redirects, and does not follow one to plain HTTP.
pub fn get(host: &str, path: &str, size: usize, limit: Duration) -> Result<Option<Vec<u8>>> {
    let start = Instant::now();
    unsafe {
        let session = Handle::new(WinHttpOpen(
            w!("cputemp"),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            PCWSTR::null(),
            PCWSTR::null(),
            0,
        ))?;
        WinHttpSetTimeouts(session.0, 10_000, 10_000, 10_000, 10_000)?;
        let connection = Handle::new(WinHttpConnect(session.0, &HSTRING::from(host), 443, 0))?;
        let request = Handle::new(WinHttpOpenRequest(
            connection.0,
            w!("GET"),
            &HSTRING::from(path),
            PCWSTR::null(),
            PCWSTR::null(),
            std::ptr::null(),
            WINHTTP_FLAG_SECURE,
        ))?;
        WinHttpSendRequest(request.0, None, None, 0, 0, 0)?;
        WinHttpReceiveResponse(request.0, std::ptr::null_mut())?;

        let (mut status, mut length) = (0u32, 4);
        WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some((&raw mut status).cast()),
            &mut length,
            std::ptr::null_mut(),
        )?;
        if status != 200 {
            return Ok(None);
        }

        let mut file = Vec::with_capacity(size);
        let mut part = [0u8; 16 * 1024];
        while file.len() <= size && start.elapsed() < limit {
            // Only what has arrived: reading more waits for it, however long that takes.
            let (mut arrived, mut read) = (0, 0);
            WinHttpQueryDataAvailable(request.0, &mut arrived)?;
            let length = arrived.min(part.len() as u32);
            WinHttpReadData(request.0, part.as_mut_ptr().cast(), length, &mut read)?;
            if read == 0 {
                break;
            }
            file.extend_from_slice(&part[..read as usize]);
        }
        Ok((file.len() == size).then_some(file))
    }
}

/// In lowercase hexadecimal.
pub fn sha256(data: &[u8]) -> String {
    let mut hash = [0; 32];
    // It can only fail on wrong arguments, and then the empty hash matches nothing.
    _ = unsafe { BCryptHash(BCRYPT_SHA256_ALG_HANDLE, None, data, &mut hash) };
    hash.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// Whether Windows trusts who signed this program, and it is as they signed it.
pub fn signed(program: &Path) -> bool {
    match verify(program, true) {
        // The list of withdrawn certificates is out of reach. The file is the known one, so this alone is no reason to stop.
        CRYPT_E_REVOCATION_OFFLINE | CRYPT_E_NO_REVOCATION_CHECK | CERT_E_REVOCATION_FAILURE => verify(program, false).is_ok(),
        result => result.is_ok(),
    }
}

fn verify(program: &Path, withdrawn: bool) -> windows::core::HRESULT {
    let path = HSTRING::from(program);
    let mut file = WINTRUST_FILE_INFO {
        cbStruct: size_of::<WINTRUST_FILE_INFO>() as u32,
        pcwszFilePath: PCWSTR(path.as_ptr()),
        ..Default::default()
    };
    let mut data = WINTRUST_DATA {
        cbStruct: size_of::<WINTRUST_DATA>() as u32,
        dwUIChoice: WTD_UI_NONE,
        fdwRevocationChecks: if withdrawn { WTD_REVOKE_WHOLECHAIN } else { WTD_REVOKE_NONE },
        dwUnionChoice: WTD_CHOICE_FILE,
        Anonymous: WINTRUST_DATA_0 { pFile: &mut file },
        dwStateAction: WTD_STATEACTION_VERIFY,
        ..Default::default()
    };
    let mut action = WINTRUST_ACTION_GENERIC_VERIFY_V2;
    unsafe {
        let window = HWND(-1isize as *mut c_void);
        let result = WinVerifyTrust(window, &mut action, (&raw mut data).cast());
        data.dwStateAction = WTD_STATEACTION_CLOSE;
        WinVerifyTrust(window, &mut action, (&raw mut data).cast());
        windows::core::HRESULT(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hashes() {
        assert_eq!(sha256(b"abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    }

    #[test]
    fn this_test_is_not_signed() {
        assert!(!signed(&std::env::current_exe().unwrap()));
        assert!(!signed(Path::new("not there.exe")));
    }
}
