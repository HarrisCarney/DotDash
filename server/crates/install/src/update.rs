//! New versions from GitHub.

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum State {
    /// This build does not know where its releases are.
    #[default]
    Unavailable,
    Current,
    Checking,
    Downloading,
    /// Downloaded and checked. Waits for the game to end.
    Ready,
    Failed,
}

#[derive(Clone, Debug, Default)]
pub struct Status {
    pub state: State,
    pub available: Option<String>,
    /// Seconds since the last check.
    pub checked: Option<u64>,
}

/// Starts the daily check. `automatic` and `busy` (a game is running) are asked each time.
pub fn start(_automatic: fn() -> bool, _busy: fn() -> bool) {}

pub fn status() -> Status {
    Status::default()
}

/// Checks now, and installs what it finds even when automatic updates are off.
pub fn check_now() {}
