//! The current user's part of the registry. Tests use a registry file of their own.
use windows::core::HSTRING;
use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS, WIN32_ERROR};
use windows::Win32::System::Registry::*;

/// Settings > Apps.
pub const UNINSTALL: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Dotdash";
/// Where Task Manager keeps which startup shortcuts are turned off.
pub const STARTUP_APPROVED: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\StartupFolder";

#[cfg(not(any(test, feature = "testing")))]
fn root() -> HKEY {
    HKEY_CURRENT_USER
}

#[cfg(any(test, feature = "testing"))]
fn root() -> HKEY {
    static KEY: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    let key = KEY.get_or_init(|| {
        let file = match std::env::var_os("DOTDASH_TEST_ROOT") {
            Some(root) => std::path::PathBuf::from(root).join("registry.dat"),
            None => {
                let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/test-registry");
                std::fs::create_dir_all(&folder).unwrap();
                folder.join(format!("{}.dat", std::process::id()))
            }
        };
        let mut key = HKEY::default();
        let done = unsafe { RegLoadAppKeyW(&HSTRING::from(file.as_path()), &mut key, KEY_ALL_ACCESS.0, 0, None) };
        assert_eq!(done, ERROR_SUCCESS, "test registry");
        key.0 as usize
    });
    HKEY(*key as _)
}

fn check(done: WIN32_ERROR) -> Result<(), String> {
    done.ok().map_err(|e| e.message())
}

fn set(key: &str, name: &str, kind: REG_VALUE_TYPE, data: &[u8]) -> Result<(), String> {
    unsafe {
        let mut open = HKEY::default();
        check(RegCreateKeyExW(root(), &HSTRING::from(key), None, None, REG_OPTION_NON_VOLATILE, KEY_SET_VALUE, None, &mut open, None))?;
        let done = RegSetValueExW(open, &HSTRING::from(name), None, kind, Some(data));
        let _ = RegCloseKey(open);
        check(done)
    }
}

pub fn set_text(key: &str, name: &str, value: &str) -> Result<(), String> {
    let data: Vec<u8> = value.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect();
    set(key, name, REG_SZ, &data)
}

pub fn set_number(key: &str, name: &str, value: u32) -> Result<(), String> {
    set(key, name, REG_DWORD, &value.to_le_bytes())
}

fn get(key: &str, name: &str, kind: REG_ROUTINE_FLAGS) -> Option<Vec<u8>> {
    let (key, name) = (HSTRING::from(key), HSTRING::from(name));
    let mut data = vec![0u8; 4096];
    let mut size = data.len() as u32;
    let done = unsafe { RegGetValueW(root(), &key, &name, kind, None, Some(data.as_mut_ptr() as _), Some(&mut size)) };
    data.truncate(size as usize);
    (done == ERROR_SUCCESS).then_some(data)
}

pub fn get_text(key: &str, name: &str) -> Option<String> {
    let data = get(key, name, RRF_RT_REG_SZ)?;
    let text: Vec<u16> = data.as_chunks().0.iter().map(|pair| u16::from_le_bytes(*pair)).take_while(|c| *c != 0).collect();
    String::from_utf16(&text).ok()
}

pub fn get_bytes(key: &str, name: &str) -> Option<Vec<u8>> {
    get(key, name, RRF_RT_REG_BINARY)
}

pub fn remove_value(key: &str, name: &str) {
    unsafe {
        let _ = RegDeleteKeyValueW(root(), &HSTRING::from(key), &HSTRING::from(name));
    }
}

pub fn remove_key(key: &str) -> Result<(), String> {
    match unsafe { RegDeleteTreeW(root(), &HSTRING::from(key)) } {
        ERROR_FILE_NOT_FOUND => Ok(()),
        done => check(done),
    }
}
