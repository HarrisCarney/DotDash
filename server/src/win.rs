//! Small pieces of Windows used in more than one place.
use std::path::{Path, PathBuf};
use std::thread;

use windows::core::{HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::Networking::NetworkListManager::{
    INetworkListManager, NetworkListManager, NLM_CONNECTIVITY_IPV4_INTERNET, NLM_ENUM_NETWORK_CONNECTED,
    NLM_NETWORK_CATEGORY_PUBLIC,
};
use windows::Win32::Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_ALL, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE,
};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_SZ};
use windows::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::Shell::{SHGetKnownFolderPath, KF_FLAG_DEFAULT};
use windows::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR, MB_OK, MB_SETFOREGROUND};

/// Runs `work` on a thread of its own, set up the way the Windows shell wants.
pub fn in_shell<T: Send>(work: impl FnOnce() -> T + Send) -> Option<T> {
    thread::scope(|scope| {
        scope
            .spawn(|| unsafe {
                let ready = CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE).is_ok();
                let result = work();
                if ready {
                    CoUninitialize();
                }
                result
            })
            .join()
            .ok()
    })
}

/// The program file of a running process.
pub fn process_path(pid: u32) -> Option<PathBuf> {
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buffer = [0u16; 1024];
        let mut length = buffer.len() as u32;
        let found = QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, PWSTR(buffer.as_mut_ptr()), &mut length);
        let _ = CloseHandle(process);
        found.ok()?;
        Some(PathBuf::from(String::from_utf16_lossy(&buffer[..length as usize])))
    }
}

/// Whether a program with this file name is running.
pub fn is_running(exe: &str) -> bool {
    unsafe {
        let Ok(list) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return false };
        let mut entry = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut more = Process32FirstW(list, &mut entry).is_ok();
        let mut found = false;
        while more && !found {
            found = same_name(&until_zero(&entry.szExeFile), exe);
            more = Process32NextW(list, &mut entry).is_ok();
        }
        let _ = CloseHandle(list);
        found
    }
}

pub fn same_name(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}

/// Text from a fixed-size buffer that ends at the first zero.
pub fn until_zero(buffer: &[u16]) -> String {
    let end = buffer.iter().position(|c| *c == 0).unwrap_or(buffer.len());
    String::from_utf16_lossy(&buffer[..end])
}

/// What the program calls itself ("Google Chrome"), from its version details.
pub fn description(path: &Path) -> Option<String> {
    let file = HSTRING::from(path.as_os_str());
    unsafe {
        let size = GetFileVersionInfoSizeW(&file, None);
        if size == 0 {
            return None;
        }
        let mut data = vec![0u8; size as usize];
        GetFileVersionInfoW(&file, None, size, data.as_mut_ptr().cast()).ok()?;
        let read = |query: &str| -> Option<(*const u16, usize)> {
            let (mut at, mut length) = (std::ptr::null_mut(), 0);
            let found = VerQueryValueW(data.as_ptr().cast(), &HSTRING::from(query), &mut at, &mut length);
            (found.as_bool() && !at.is_null() && length > 0).then_some((at as *const u16, length as usize))
        };
        // The languages it is written in, as pairs of language and code page. The first one will do.
        let (languages, _) = read("\\VarFileInfo\\Translation")?;
        let (language, page) = (*languages, *languages.add(1));
        let (text, length) = read(&format!("\\StringFileInfo\\{language:04x}{page:04x}\\FileDescription"))?;
        let name = until_zero(std::slice::from_raw_parts(text, length)).trim().to_string();
        (!name.is_empty()).then_some(name)
    }
}

/// A folder such as the Start menu's.
pub fn known_folder(id: &windows::core::GUID) -> Option<PathBuf> {
    unsafe {
        let text = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).ok()?;
        let path = text.to_string().ok().map(PathBuf::from);
        CoTaskMemFree(Some(text.0.cast()));
        path
    }
}

/// A text value from this user's part of the registry.
pub fn registry_text(key: &str, value: &str) -> Option<String> {
    let mut buffer = [0u16; 1024];
    let mut size = size_of_val(&buffer) as u32;
    let result = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            &HSTRING::from(key),
            &HSTRING::from(value),
            RRF_RT_REG_SZ,
            None,
            Some(buffer.as_mut_ptr().cast()),
            Some(&mut size),
        )
    };
    result.is_ok().then(|| until_zero(&buffer))
}

/// There is no window to write to, so problems at the start are said in a box.
pub fn message_box(text: &str) {
    unsafe {
        MessageBoxW(
            None,
            PCWSTR(HSTRING::from(text).as_ptr()),
            PCWSTR(HSTRING::from("Dotdash").as_ptr()),
            MB_OK | MB_ICONERROR | MB_SETFOREGROUND,
        );
    }
}

/// The networks that lead to the internet: whether Windows marks each as public, and the name Windows knows it by, which
/// stays the same for a home. VPNs and virtual machines have networks of their own, but rarely with the internet on them.
fn internet() -> Vec<(bool, String)> {
    let ask = || unsafe {
        let manager: INetworkListManager = CoCreateInstance(&NetworkListManager, None, CLSCTX_ALL).ok()?;
        let list = manager.GetNetworks(NLM_ENUM_NETWORK_CONNECTED).ok()?;
        let mut found = Vec::new();
        loop {
            let (mut one, mut got) = ([None], 0);
            if list.Next(&mut one, Some(&mut got)).is_err() || got == 0 {
                return Some(found);
            }
            let Some(network) = one[0].take() else { continue };
            if network.GetConnectivity().is_ok_and(|to| to.0 & NLM_CONNECTIVITY_IPV4_INTERNET.0 != 0) {
                let public = network.GetCategory().is_ok_and(|category| category == NLM_NETWORK_CATEGORY_PUBLIC);
                let id = network.GetNetworkId().map(|id| format!("{id:?}")).unwrap_or_default();
                found.push((public, id));
            }
        }
    };
    in_shell(ask).flatten().unwrap_or_default()
}

/// Whether every network that leads to the internet is marked as public in Windows. False when Windows does not say.
pub fn public_network() -> bool {
    let all = internet();
    !all.is_empty() && all.iter().all(|(public, _)| *public)
}

/// Tells one home from another. None while there is no internet. With several networks, always the same one of them.
pub fn network_id() -> Option<String> {
    internet().into_iter().map(|(_, id)| id).filter(|id| !id.is_empty()).min()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// There may be no internet where this runs, but asking twice has to give the same answer.
    #[test]
    fn knows_a_network_again() {
        let id = network_id();
        println!("{id:?}");
        assert!(id.as_ref().is_none_or(|id| id.len() == 36), "{id:?}");
        assert_eq!(id, network_id());
    }
}
