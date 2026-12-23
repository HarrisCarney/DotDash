//! Windows' administrator prompt.
use std::env::current_exe;
use std::path::Path;
use std::thread;

use windows::core::{Owned, HSTRING, PCWSTR};
use windows::Win32::Foundation::{ERROR_CANCELLED, GENERIC_READ, WAIT_OBJECT_0};
use windows::Win32::Storage::FileSystem::{CreateFileW, FILE_ATTRIBUTE_NORMAL, FILE_SHARE_READ, OPEN_EXISTING};
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
use windows::Win32::System::Threading::{GetExitCodeProcess, WaitForSingleObject};
use windows::Win32::UI::Shell::{
    FOLDERID_System, ShellExecuteExW, SEE_MASK_FLAG_NO_UI, SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW,
};
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, SW_HIDE};

use crate::folder::known;
use crate::outcome::Outcome;

/// Long enough for a slow download and a driver installation.
const LIMIT: u32 = 10 * 60 * 1000;

/// Runs this program as administrator, and waits for it.
pub fn as_administrator(arguments: &str) -> Result<Outcome, Outcome> {
    run("runas", &current_exe()?, arguments).map(Outcome::from_code)
}

fn run(verb: &str, program: &Path, arguments: &str) -> Result<u32, Outcome> {
    // The shell wants a thread of its own kind.
    let run = || unsafe {
        let com = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let result = run_here(verb, program, arguments);
        if com.is_ok() {
            CoUninitialize();
        }
        result
    };
    thread::scope(|scope| scope.spawn(run).join()).unwrap_or(Err(Outcome::Stopped))
}

unsafe fn run_here(verb: &str, program: &Path, arguments: &str) -> Result<u32, Outcome> {
    unsafe {
        let (verb, program, arguments) = (HSTRING::from(verb), HSTRING::from(program), HSTRING::from(arguments));
        let system = HSTRING::from(known(&FOLDERID_System)?.as_path());
        // While this is open, no program can put another file in this one's place under the prompt.
        let _held = Owned::new(CreateFileW(
            &program,
            GENERIC_READ.0,
            FILE_SHARE_READ,
            None,
            OPEN_EXISTING,
            FILE_ATTRIBUTE_NORMAL,
            None,
        )?);
        let mut info = SHELLEXECUTEINFOW {
            cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
            fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
            // The setup page's window. Without one in front, the prompt only blinks in the taskbar.
            hwnd: GetForegroundWindow(),
            lpVerb: PCWSTR(verb.as_ptr()),
            lpFile: PCWSTR(program.as_ptr()),
            lpParameters: PCWSTR(arguments.as_ptr()),
            lpDirectory: PCWSTR(system.as_ptr()),
            nShow: SW_HIDE.0,
            ..Default::default()
        };
        ShellExecuteExW(&mut info).map_err(|problem| {
            if problem.code() == ERROR_CANCELLED.to_hresult() { Outcome::Declined } else { problem.into() }
        })?;
        if info.hProcess.is_invalid() {
            return Err(Outcome::Stopped);
        }
        let process = Owned::new(info.hProcess);
        if WaitForSingleObject(*process, LIMIT) != WAIT_OBJECT_0 {
            return Err(Outcome::Stopped);
        }
        let mut code = 0;
        GetExitCodeProcess(*process, &mut code)?;
        Ok(code)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The same path without the prompt.
    #[test]
    fn brings_back_the_exit_code() {
        let cmd = known(&FOLDERID_System).unwrap().join("cmd.exe");
        assert_eq!(run("open", &cmd, "/c exit 0"), Ok(0));
        assert_eq!(run("open", &cmd, "/c exit 3010"), Ok(3010));
        assert_eq!(run("open", &cmd.with_file_name("not there.exe"), ""), Err(Outcome::Windows(2)));
    }
}
