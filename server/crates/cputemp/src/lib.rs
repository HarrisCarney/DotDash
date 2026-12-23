//! CPU temperature without Afterburner. Off until the user turns it on, because it installs a driver (PawnIO).
//!
//! `turn_on` runs this program once as administrator. That step installs PawnIO if it is missing, and a small service
//! (../cputemp-service) in `Program Files\Dotdash`. The service alone uses the driver; Dotdash only reads its pipe.

mod client;
mod download;
mod folder;
mod outcome;
mod pawnio;
mod prompt;
mod service;
mod setup;

use std::sync::Mutex;
use std::time::{Duration, Instant};

use cputemp_service::{Cpu, PIPE};
use outcome::Outcome;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    /// Not an Intel or AMD processor this knows how to read.
    Unsupported,
    Off,
    On,
    /// Turned on, but there is no reading.
    Failed,
}

pub fn status() -> Status {
    if Cpu::detect().is_none() {
        Status::Unsupported
    } else if !service::installed() {
        Status::Off
    } else if temperature().is_some() {
        Status::On
    } else {
        Status::Failed
    }
}

/// Degrees Celsius.
pub fn temperature() -> Option<f32> {
    static LAST: Mutex<Option<(Instant, Option<f32>)>> = Mutex::new(None);
    let mut last = LAST.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    match *last {
        Some((at, temperature)) if at.elapsed() < Duration::from_millis(500) => temperature,
        _ => {
            let temperature = client::read(PIPE);
            *last = Some((Instant::now(), temperature));
            temperature
        }
    }
}

/// Handles this crate's own administrator step. `Some` is an exit code: the call was for this crate.
///
/// Call it first in `main`, before anything that reads or loads a file. An uninstaller that already runs as
/// administrator can call it with `["--cputemp", "off"]` instead of showing a second prompt.
pub fn handle_arguments(args: &[String]) -> Option<i32> {
    setup::handle(args)
}

/// Shows Windows' administrator prompt, and returns once it is done.
pub fn turn_on() -> Result<(), String> {
    if Cpu::detect().is_none() {
        return Outcome::Unsupported.into_result();
    }
    ask("on")
}

/// Shows Windows' administrator prompt if there is anything to remove. An error can also be news, such as that PawnIO
/// stays for other programs; `status` tells whether it is off.
pub fn turn_off() -> Result<(), String> {
    if !service::installed() && !setup::folder_exists() {
        return Ok(());
    }
    ask("off")
}

fn ask(what: &str) -> Result<(), String> {
    static ASKING: Mutex<()> = Mutex::new(());
    let Ok(_asking) = ASKING.try_lock() else {
        return Err("Windows is already asking. Answer its question first.".into());
    };
    prompt::as_administrator(&format!("{} {what}", setup::ARGUMENT)).unwrap_or_else(Outcome::from).into_result()
}
