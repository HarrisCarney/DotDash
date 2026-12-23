//! Installing and removing PawnIO, the driver. Only the administrator step uses this.
use std::collections::BTreeMap;
use std::ffi::OsString;
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::Command;
use std::thread::sleep;
use std::time::{Duration, Instant};

use windows::core::{Owned, HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::{ERROR_SUCCESS, ERROR_SUCCESS_REBOOT_REQUIRED, ERROR_TIMEOUT};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::Registry::{
    RegCloseKey, RegEnumKeyExW, RegGetValueW, RegOpenKeyExW, HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ,
    RRF_RT_REG_SZ,
};
use windows::Win32::System::Threading::CREATE_NO_WINDOW;
use windows::Win32::UI::Shell::{FOLDERID_ProgramFiles, FOLDERID_System, FOLDERID_Windows};

use crate::download;
use crate::folder::{delete, known, Folder};
use crate::outcome::Outcome;

const HOST: &str = "github.com";
const FILE: &str = "/namazso/PawnIO.Setup/releases/download/2.2.0/PawnIO_setup.exe";
const SIZE: usize = 3_410_960;
const SHA256: &str = "1f519a22e47187f70a1379a48ca604981c4fcf694f4e65b734aaa74a9fba3032";
const VERSION: [u32; 3] = [2, 2, 0];
/// The installer replaces this version and later ones itself. Earlier ones have to be uninstalled first.
const REPLACEABLE: [u32; 3] = [2, 1, 0];

/// Its presence says that Dotdash brought PawnIO to this PC.
const OURS: &str = "PawnIO was installed by Dotdash.txt";

const UNINSTALL: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall";
const UNINSTALL_32: &str = r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall";

#[derive(Debug, PartialEq, Eq)]
enum Plan {
    Keep,
    Install,
    TooOld,
}

fn plan(installed: Option<[u32; 3]>) -> Plan {
    match installed {
        None => Plan::Install,
        Some(version) if version >= VERSION => Plan::Keep,
        Some(version) if version >= REPLACEABLE => Plan::Install,
        Some(_) => Plan::TooOld,
    }
}

/// `true` when Windows has to restart before the driver works.
pub fn install(folder: &Folder) -> Result<bool, Outcome> {
    let installed = installed();
    match plan(installed) {
        Plan::Keep => return Ok(false),
        Plan::TooOld => return Err(Outcome::OldPawnIo),
        Plan::Install => {}
    }
    let file = download().ok_or(Outcome::NoDownload)?;
    if download::sha256(&file) != SHA256 {
        return Err(Outcome::WrongDownload);
    }
    // Written by this step, where no normal program can touch it before it runs.
    let setup = folder.write("PawnIO_setup.exe", &[&file])?;
    let result = if download::signed(&setup) { run(&setup, "-install", folder) } else { Err(Outcome::WrongDownload) };
    _ = delete(&setup);
    let restart = result?;
    if installed.is_none() {
        folder.write(OURS, &[b"Turning off the CPU temperature removes PawnIO again.\r\n"])?;
    }
    Ok(restart)
}

/// GitHub's file servers sometimes let a connection crawl for minutes, while a new one takes a second. So give up
/// early, and be more patient each time for a PC that really is on slow internet.
fn download() -> Option<Vec<u8>> {
    [20, 60, 180].into_iter().find_map(|seconds| {
        download::get(HOST, FILE, SIZE, Duration::from_secs(seconds)).ok().flatten()
    })
}

/// Removes PawnIO if Dotdash brought it and no program that is known to use it is here.
pub fn remove(folder: &Folder) -> Outcome {
    if installed().is_none() {
        return Outcome::Done;
    }
    // Always this place, because the installer ran silently. Anywhere else might not be safe to run from.
    let Ok(setup) = known(&FOLDERID_ProgramFiles).map(|p| p.join(r"PawnIO\uninstall.exe")) else {
        return Outcome::PawnIoStays;
    };
    if !folder.path().join(OURS).exists() || !setup.exists() || used_by_others() {
        return Outcome::PawnIoStays;
    }
    match run(&setup, "-uninstall", folder) {
        Ok(false) => Outcome::Done,
        Ok(true) => Outcome::RestartToRemove,
        Err(_) => Outcome::PawnIoStays,
    }
}

/// PawnIO's own setup program. `-silent` shows nothing, not even errors; its exit code is a Windows error number.
fn run(setup: &Path, what: &str, folder: &Folder) -> Result<bool, Outcome> {
    let mut setup = Command::new(setup)
        .args([what, "-silent"])
        .env_clear()
        .envs(environment(folder.path())?)
        .current_dir(known(&FOLDERID_System)?)
        .creation_flags(CREATE_NO_WINDOW.0)
        .spawn()?;
    let start = Instant::now();
    loop {
        match setup.try_wait()?.map(|status| status.code().unwrap_or(-1) as u32) {
            Some(code) if code == ERROR_SUCCESS.0 => return Ok(false),
            Some(code) if code == ERROR_SUCCESS_REBOOT_REQUIRED.0 => return Ok(true),
            Some(code) => return Err(Outcome::PawnIoFailed(code as u16)),
            // Left alone: ending it halfway through a driver would be worse.
            None if start.elapsed() > Duration::from_secs(4 * 60) => {
                return Err(Outcome::PawnIoFailed(ERROR_TIMEOUT.0 as u16));
            }
            None => sleep(Duration::from_millis(200)),
        }
    }
}

/// Only what Windows' own parts need. Any program of this user can change the variables this step was started with,
/// and PawnIO's setup finds its place through `ProgramFiles`. Temporary files go where only administrators can write.
fn environment(temporary: &Path) -> Result<BTreeMap<&'static str, OsString>, Outcome> {
    let windows = known(&FOLDERID_Windows)?;
    let system = known(&FOLDERID_System)?;
    let programs = known(&FOLDERID_ProgramFiles)?;
    let drive = windows.components().next().map(|c| c.as_os_str().to_owned()).unwrap_or_default();
    // Windows' own answer for this one follows the SystemDrive variable.
    let mut data = drive.clone();
    data.push(r"\ProgramData");
    Ok(BTreeMap::from([
        ("SystemDrive", drive),
        ("SystemRoot", windows.clone().into()),
        ("windir", windows.into()),
        ("PATH", system.into()),
        ("ProgramData", data),
        ("ProgramFiles", programs.clone().into()),
        ("ProgramW6432", programs.into()),
        ("TEMP", temporary.into()),
        ("TMP", temporary.into()),
    ]))
}

fn installed() -> Option<[u32; 3]> {
    // Its setup looks in both places too.
    let found = [UNINSTALL, UNINSTALL_32].map(|place| {
        text(HKEY_LOCAL_MACHINE, &format!(r"{place}\PawnIO"), "DisplayVersion")
    });
    version(&found.into_iter().flatten().next()?)
}

/// Something unreadable counts as very old.
fn version(text: &str) -> Option<[u32; 3]> {
    let mut parts = text.trim().split('.').map(|part| part.parse().unwrap_or(0));
    Some([(); 3].map(|()| parts.next().unwrap_or(0)))
}

/// The best-known programs that use PawnIO. Others offer to install it again.
fn used_by_others() -> bool {
    uses_pawnio(running().into_iter().chain(programs()))
}

fn uses_pawnio(names: impl IntoIterator<Item = String>) -> bool {
    let known = ["fancontrol", "librehardwaremonitor", "openrgb", "ghelper", "legiontoolkit"];
    names.into_iter().any(|name| {
        let plain: String = name.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect();
        known.iter().any(|program| plain.contains(program))
    })
}

fn running() -> Vec<String> {
    let mut names = Vec::new();
    unsafe {
        let Ok(list) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return names };
        let list = Owned::new(list);
        let mut entry = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut more = Process32FirstW(*list, &mut entry).is_ok();
        while more {
            names.push(until_zero(&entry.szExeFile));
            more = Process32NextW(*list, &mut entry).is_ok();
        }
    }
    names
}

/// The names in Windows' Settings, under Apps.
fn programs() -> Vec<String> {
    let mut names = Vec::new();
    let places = [(HKEY_LOCAL_MACHINE, UNINSTALL), (HKEY_LOCAL_MACHINE, UNINSTALL_32), (HKEY_CURRENT_USER, UNINSTALL)];
    for (root, place) in places {
        let mut key = HKEY::default();
        unsafe {
            if RegOpenKeyExW(root, &HSTRING::from(place), None, KEY_READ, &mut key).is_err() {
                continue;
            }
            for index in 0.. {
                let mut name = [0; 256];
                let mut length = name.len() as u32;
                let found = RegEnumKeyExW(key, index, Some(PWSTR(name.as_mut_ptr())), &mut length, None, None, None, None);
                if found.is_err() {
                    break;
                }
                names.extend(text(root, &format!(r"{place}\{}", until_zero(&name)), "DisplayName"));
            }
            _ = RegCloseKey(key);
        }
    }
    names
}

fn text(root: HKEY, key: &str, value: &str) -> Option<String> {
    let (key, value) = (HSTRING::from(key), HSTRING::from(value));
    let mut buffer = [0u16; 512];
    let mut size = size_of_val(&buffer) as u32;
    let read = unsafe {
        let into = Some(buffer.as_mut_ptr().cast());
        RegGetValueW(root, PCWSTR(key.as_ptr()), PCWSTR(value.as_ptr()), RRF_RT_REG_SZ, None, into, Some(&mut size))
    };
    read.is_ok().then(|| until_zero(&buffer))
}

fn until_zero(text: &[u16]) -> String {
    String::from_utf16_lossy(text.split(|unit| *unit == 0).next().unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions() {
        assert_eq!(version("2.2.0.0"), Some([2, 2, 0]));
        assert_eq!(version("2.10"), Some([2, 10, 0]));
        assert_eq!(plan(None), Plan::Install);
        assert_eq!(plan(version("2.1.0.0")), Plan::Install);
        assert_eq!(plan(version("2.2.0")), Plan::Keep);
        assert_eq!(plan(version("2.10.0")), Plan::Keep);
        assert_eq!(plan(version("2.0.1.0")), Plan::TooOld);
        assert_eq!(plan(version("what")), Plan::TooOld);
    }

    #[test]
    fn other_programs() {
        let uses = |name: &str| uses_pawnio([name.to_string()]);
        assert!(uses("FanControl.exe") && uses("Fan Control V200") && uses("Lenovo Legion Toolkit") && uses("GHelper.exe"));
        assert!(!uses("Dotdash.exe") && !uses("PawnIO") && !uses(""));
        assert!(running().iter().any(|name| name.eq_ignore_ascii_case("explorer.exe") || name.contains("cputemp")));
        assert!(!programs().is_empty());
    }

    /// Windows' own folders, even when another program of this user has filled the environment with its own.
    #[test]
    fn a_clean_environment() {
        const AGAIN: &str = "DOTDASH_TEST_AGAIN";
        if std::env::var_os(AGAIN).is_none() {
            let mut again = Command::new(std::env::current_exe().unwrap());
            again.args(["--exact", "pawnio::tests::a_clean_environment"]).env(AGAIN, "1");
            for name in ["ProgramFiles", "ProgramW6432", "ProgramData", "windir", "SystemDrive", "TEMP", "TMP", "PATH"] {
                again.env(name, r"C:\evil");
            }
            let output = again.output().unwrap();
            assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stdout));
            return;
        }
        assert_eq!(std::env::var("ProgramFiles").unwrap(), r"C:\evil");
        let clean = environment(Path::new(r"C:\Protected")).unwrap();
        assert_eq!(clean["TEMP"], r"C:\Protected");
        assert_eq!(clean["SystemDrive"].len(), 2);
        assert!(Path::new(&clean["SystemRoot"]).join("System32").join("kernel32.dll").exists());
        assert!(Path::new(&clean["ProgramData"]).exists() && !clean.contains_key("USERPROFILE"));
        for (name, value) in clean {
            assert!(!value.to_string_lossy().contains("evil"), "{name} is {value:?}");
        }
    }

    /// Downloads PawnIO's setup and checks it, but never runs it. Needs the internet: `cargo test -- --ignored`.
    #[test]
    #[ignore]
    fn the_real_download() {
        let limit = Duration::from_secs(20);
        let file = download().unwrap();
        assert_eq!(download::sha256(&file), SHA256);
        let path = std::env::temp_dir().join(format!("dotdash-pawnio-{}.exe", std::process::id()));
        std::fs::write(&path, &file).unwrap();
        assert!(download::signed(&path));
        // One changed byte in the middle.
        let mut changed = file;
        changed[SIZE / 2] ^= 1;
        std::fs::write(&path, &changed).unwrap();
        assert!(!download::signed(&path));
        std::fs::remove_file(&path).unwrap();
        assert_eq!(download::get(HOST, "/namazso/PawnIO.Setup/releases/download/0/none", SIZE, limit).unwrap(), None);
        assert_eq!(download::get(HOST, FILE, SIZE - 1, limit).unwrap(), None);
        assert_eq!(download::get(HOST, FILE, SIZE, Duration::ZERO).unwrap(), None);
        assert!(download::get("no-such-place.invalid", "/", 1, limit).is_err());
    }
}
