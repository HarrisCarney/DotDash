//! Fetching a file with Windows' own web client, so its proxy settings and certificates apply.
use std::ffi::c_void;
use windows::core::{w, HSTRING, PCWSTR, PWSTR};
use windows::Win32::Networking::WinHttp::*;

/// Says nothing about the person or the PC. GitHub refuses requests without a name.
const NAME: PCWSTR = w!("dotdash-updater");

struct Web(*mut c_void);

impl Web {
    fn new(handle: *mut c_void) -> Result<Web, String> {
        if handle.is_null() { Err(windows::core::Error::from_thread().message()) } else { Ok(Web(handle)) }
    }
}
impl Drop for Web {
    fn drop(&mut self) {
        unsafe {
            let _ = WinHttpCloseHandle(self.0);
        }
    }
}

#[cfg(not(any(test, feature = "testing")))]
fn is_test_server(_url: &str) -> bool {
    false
}
#[cfg(any(test, feature = "testing"))]
fn is_test_server(url: &str) -> bool {
    url.starts_with("http://127.0.0.1:")
}

/// The status and the body, which may not be larger than `limit`.
pub fn get(url: &str, limit: usize) -> Result<(u32, Vec<u8>), String> {
    let secure = url.starts_with("https://");
    if !secure && !is_test_server(url) {
        return Err("Only https addresses are allowed".into());
    }
    let words = |e: windows::core::Error| e.message();
    unsafe {
        let wide: Vec<u16> = url.encode_utf16().collect();
        let (mut host, mut path) = ([0u16; 256], [0u16; 2048]);
        let mut parts = URL_COMPONENTS {
            dwStructSize: size_of::<URL_COMPONENTS>() as u32,
            lpszHostName: PWSTR(host.as_mut_ptr()),
            dwHostNameLength: host.len() as u32,
            lpszUrlPath: PWSTR(path.as_mut_ptr()),
            dwUrlPathLength: path.len() as u32,
            ..Default::default()
        };
        WinHttpCrackUrl(&wide, 0, &mut parts).map_err(words)?;

        let session = Web::new(WinHttpOpen(NAME, WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, PCWSTR::null(), PCWSTR::null(), 0))?;
        WinHttpSetTimeouts(session.0, 15_000, 15_000, 30_000, 30_000).map_err(words)?;
        let server = Web::new(WinHttpConnect(session.0, PCWSTR(host.as_ptr()), parts.nPort, 0))?;
        let flags = if secure { WINHTTP_FLAG_SECURE } else { WINHTTP_OPEN_REQUEST_FLAGS(0) };
        // Redirects are followed, but never from https to http: that is how WinHTTP behaves unless told otherwise.
        let request = Web::new(WinHttpOpenRequest(server.0, w!("GET"), PCWSTR(path.as_ptr()), PCWSTR::null(), PCWSTR::null(), std::ptr::null(), flags))?;
        let headers: Vec<u16> = HSTRING::from("Accept: application/vnd.github+json, application/octet-stream\r\n").to_vec();
        WinHttpSendRequest(request.0, Some(&headers), None, 0, 0, 0).map_err(words)?;
        WinHttpReceiveResponse(request.0, std::ptr::null_mut()).map_err(words)?;

        let status = number(&request, WINHTTP_QUERY_STATUS_CODE).ok_or("The answer had no status")?;
        let length = number(&request, WINHTTP_QUERY_CONTENT_LENGTH);
        if length.is_some_and(|length| length as usize > limit) {
            return Err(format!("The file is larger than the {limit} bytes allowed"));
        }
        let mut body = Vec::new();
        let mut part = vec![0u8; 64 * 1024];
        loop {
            let mut read = 0;
            WinHttpReadData(request.0, part.as_mut_ptr() as _, part.len() as u32, &mut read).map_err(words)?;
            if read == 0 {
                break;
            }
            if body.len() + read as usize > limit {
                return Err(format!("The file is larger than the {limit} bytes allowed"));
            }
            body.extend_from_slice(&part[..read as usize]);
        }
        if length.is_some_and(|length| length as usize != body.len()) {
            return Err("The download stopped halfway".into());
        }
        Ok((status, body))
    }
}

unsafe fn number(request: &Web, what: u32) -> Option<u32> {
    let mut value = 0u32;
    let mut size = size_of::<u32>() as u32;
    unsafe { WinHttpQueryHeaders(request.0, what | WINHTTP_QUERY_FLAG_NUMBER, PCWSTR::null(), Some(&mut value as *mut _ as _), &mut size, std::ptr::null_mut()) }.ok()?;
    Some(value)
}

#[cfg(test)]
mod tests {
    #[test]
    fn refuses_plain_http() {
        assert!(super::get("http://example.com/", 1000).is_err());
    }

    /// Needs the internet: `cargo test -p install -- --ignored`.
    #[test]
    #[ignore]
    fn reads_github() {
        let (status, body) = super::get("https://api.github.com/repos/opencoredev/dithercn/license", 200_000).unwrap();
        assert_eq!(status, 200);
        assert!(serde_json::from_slice::<serde_json::Value>(&body).unwrap()["license"].is_object());
        let (status, _) = super::get("https://api.github.com/repos/opencoredev/no-such-repository-here/releases/latest", 200_000).unwrap();
        assert_eq!(status, 404);
        // A release file, which GitHub answers with a redirect to another server.
        let (status, body) = super::get("https://github.com/BurntSushi/ripgrep/releases/download/14.1.1/ripgrep-14.1.1-x86_64-pc-windows-msvc.zip.sha256", 1000).unwrap();
        assert_eq!(status, 200);
        assert!(body.len() > 60);
        assert!(super::get("https://github.com/BurntSushi/ripgrep/releases/download/14.1.1/ripgrep-14.1.1-x86_64-pc-windows-msvc.zip", 1000).is_err());
        assert!(super::get("https://expired.badssl.com/", 100_000).is_err());
    }
}
