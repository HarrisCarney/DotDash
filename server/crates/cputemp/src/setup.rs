//! The administrator step. It gets nothing from outside but the word `on` or `off`: every place, address and check is
//! fixed in here, because any program of this user could start it or change what it finds.
use std::fs;
use std::path::PathBuf;
use std::thread::sleep;
use std::time::{Duration, Instant};

use cputemp_service::{Cpu, LICENCE, PIPE};
use windows::Win32::System::LibraryLoader::{SetDefaultDllDirectories, LOAD_LIBRARY_SEARCH_SYSTEM32};
use windows::Win32::UI::Shell::{FOLDERID_ProgramFiles, IsUserAnAdmin};

use crate::folder::{known, Folder, ADMINISTRATORS};
use crate::outcome::Outcome;
use crate::{client, pawnio, service};

pub const ARGUMENT: &str = "--cputemp";

static SERVICE_EXE: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/service.exe"));

pub fn handle(args: &[String]) -> Option<i32> {
    let (first, rest) = args.split_first()?;
    if first != ARGUMENT {
        return None;
    }
    let outcome = match rest {
        [what] if what == "on" => step(on),
        [what] if what == "off" => step(off),
        _ => Outcome::Stopped,
    };
    Some(outcome.code() as i32)
}

fn step(work: fn() -> Result<(), Outcome>) -> Outcome {
    unsafe {
        // Dotdash's own folder can be written by any program of this user, so nothing more may be loaded from it.
        if let Err(problem) = SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32) {
            return problem.into();
        }
        if !IsUserAnAdmin().as_bool() {
            return Outcome::NotAdministrator;
        }
    }
    work().err().unwrap_or(Outcome::Done)
}

fn place() -> Result<PathBuf, Outcome> {
    Ok(known(&FOLDERID_ProgramFiles)?.join("Dotdash"))
}

pub fn folder_exists() -> bool {
    place().is_ok_and(|place| place.exists())
}

fn on() -> Result<(), Outcome> {
    if Cpu::detect().is_none() {
        return Err(Outcome::Unsupported);
    }
    let folder = Folder::create(place()?, ADMINISTRATORS)?;
    let result = install(&folder);
    // Only works, and only should, when it is still empty.
    _ = fs::remove_dir(folder.path());
    result
}

fn install(folder: &Folder) -> Result<(), Outcome> {
    // On a repair or an update. A running program's file can't be replaced, nor a driver that is in use.
    service::stop()?;
    let restart = pawnio::install(folder).inspect_err(|_| _ = service::start())?;
    let exe = folder.write("dotdash-cputemp.exe", &[SERVICE_EXE])?;
    folder.write("Licence of PawnIO.Modules.txt", &LICENCE.map(str::as_bytes))?;
    service::install(&exe)?;
    if restart {
        return Err(Outcome::RestartToRead);
    }
    service::start()?;
    let start = Instant::now();
    while client::read(PIPE).is_none() {
        if start.elapsed() > Duration::from_secs(6) {
            return Err(Outcome::NoReading);
        }
        sleep(Duration::from_millis(300));
    }
    Ok(())
}

fn off() -> Result<(), Outcome> {
    service::remove()?;
    if !folder_exists() {
        return Ok(());
    }
    let folder = Folder::create(place()?, ADMINISTRATORS)?;
    // First PawnIO: whether Dotdash brought it is written in the folder.
    let pawnio = pawnio::remove(&folder);
    let start = Instant::now();
    // The service's file can still be in use for a moment.
    while let Err(problem) = fs::remove_dir_all(folder.path()) {
        if start.elapsed() > Duration::from_secs(5) {
            return Err(problem.into());
        }
        sleep(Duration::from_millis(200));
    }
    if pawnio == Outcome::Done { Ok(()) } else { Err(pawnio) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn call(args: &[&str]) -> Option<Outcome> {
        let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
        handle(&args).map(|code| Outcome::from_code(code as u32))
    }

    #[test]
    fn only_its_own_words() {
        assert_eq!(call(&[]), None);
        assert_eq!(call(&["--uninstall"]), None);
        assert_eq!(call(&["on"]), None);
        for wrong in [&["--cputemp"][..], &["--cputemp", "ON"], &["--cputemp", "on", r"C:\evil.exe"], &["--cputemp", ""]] {
            assert_eq!(call(wrong), Some(Outcome::Stopped));
        }
    }

    /// Never as administrator: it would install the real thing.
    #[test]
    fn nothing_without_an_administrator() {
        if unsafe { IsUserAnAdmin() }.as_bool() {
            return;
        }
        // It is there already on a PC where somebody turned this on.
        let before = folder_exists();
        assert_eq!(call(&["--cputemp", "on"]), Some(Outcome::NotAdministrator));
        assert_eq!(call(&["--cputemp", "off"]), Some(Outcome::NotAdministrator));
        assert_eq!(folder_exists(), before);
    }

    #[test]
    fn the_service_is_inside() {
        assert!(SERVICE_EXE.starts_with(b"MZ"));
        assert!(SERVICE_EXE.len() < 1 << 20, "{} bytes", SERVICE_EXE.len());
    }
}
