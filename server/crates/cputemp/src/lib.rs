//! CPU temperature without Afterburner. Off until the user turns it on, because it installs a driver (PawnIO).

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
    Status::Off
}

/// Degrees Celsius.
pub fn temperature() -> Option<f32> {
    None
}

/// Handles this crate's own administrator step. `Some` is an exit code: the call was for this crate.
pub fn handle_arguments(_args: &[String]) -> Option<i32> {
    None
}

/// Shows Windows' administrator prompt, and returns once it is done.
pub fn turn_on() -> Result<(), String> {
    Err("Not built yet".into())
}

pub fn turn_off() -> Result<(), String> {
    Ok(())
}
