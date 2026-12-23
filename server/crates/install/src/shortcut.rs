//! Shortcut files (.lnk).
use std::path::{Path, PathBuf};
use windows::core::{Interface, HSTRING};
use windows::Win32::System::Com::*;
use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};

/// Turns COM on for this thread, and off again when dropped, so the rest of the program can choose for itself.
pub struct Com(bool);

impl Com {
    pub fn start() -> Com {
        Com(unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_ok())
    }
}
impl Drop for Com {
    fn drop(&mut self) {
        if self.0 {
            unsafe { CoUninitialize() }
        }
    }
}

pub fn write(file: &Path, target: &Path, arguments: &str) -> Result<(), String> {
    let _com = Com::start();
    let made = || -> windows::core::Result<()> {
        unsafe {
            let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
            link.SetPath(&HSTRING::from(target))?;
            link.SetArguments(&HSTRING::from(arguments))?;
            link.SetDescription(&HSTRING::from("Dotdash"))?;
            link.SetIconLocation(&HSTRING::from(target), 0)?;
            if let Some(folder) = target.parent() {
                link.SetWorkingDirectory(&HSTRING::from(folder))?;
            }
            link.cast::<IPersistFile>()?.Save(&HSTRING::from(file), true)
        }
    };
    made().map_err(|e| format!("{}: {}", file.display(), e.message()))
}

/// Where a shortcut leads, and with which arguments.
pub fn read(file: &Path) -> Option<(PathBuf, String)> {
    if !file.is_file() {
        return None;
    }
    let _com = Com::start();
    let read = || -> windows::core::Result<(PathBuf, String)> {
        unsafe {
            let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
            link.cast::<IPersistFile>()?.Load(&HSTRING::from(file), STGM_READ)?;
            let (mut target, mut arguments) = ([0u16; 1024], [0u16; 4096]);
            link.GetPath(&mut target, std::ptr::null_mut(), 0)?;
            link.GetArguments(&mut arguments)?;
            let text = |chars: &[u16]| String::from_utf16_lossy(chars.split(|c| *c == 0).next().unwrap_or_default());
            Ok((PathBuf::from(text(&target)), text(&arguments)))
        }
    };
    read().ok()
}
