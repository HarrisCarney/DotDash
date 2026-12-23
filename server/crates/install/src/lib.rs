//! Getting onto a PC, staying up to date, and the one administrator prompt.
use std::path::PathBuf;

pub mod update;

/// What `main` should do after `begin`.
pub enum Next {
    /// Run normally. `first_run` opens the setup page.
    Run { first_run: bool },
    /// This was a helper call, or the installed copy has been started instead.
    Exit(i32),
}

/// Call first in `main`. Handles helper arguments (administrator step, uninstall, after an update) and copies the
/// program to its fixed place when it runs from anywhere else.
pub fn begin(_args: &[String]) -> Next {
    Next::Run { first_run: false }
}

/// Where settings live, created if missing.
pub fn data_dir() -> PathBuf {
    PathBuf::from(".")
}

pub fn starts_with_windows() -> bool {
    false
}

pub fn set_starts_with_windows(_on: bool) -> Result<(), String> {
    Ok(())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Permission {
    Granted,
    /// Granted, but this sign-in started before it was.
    NeedsSignOut,
    Missing,
}

pub fn permission() -> Permission {
    Permission::Missing
}

/// Shows Windows' administrator prompt and waits for the answer.
pub fn request_permission() -> Result<(), String> {
    Err("Not built yet".into())
}
