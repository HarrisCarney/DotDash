//! What the PC is doing: frames, graphics card, processor, and which game is running.
use std::path::PathBuf;

#[derive(Clone, Debug, Default)]
pub struct Snapshot {
    pub cpu: Option<f32>,
    /// Only while Afterburner is running. Windows does not offer it.
    pub cpu_temp: Option<f32>,
    pub gpu: Option<f32>,
    pub gpu_temp: Option<f32>,
    pub gpu_name: Option<String>,
    pub watts: Option<f32>,
    /// Gigabytes.
    pub ram: Option<f32>,
    pub ram_max: Option<f32>,
    pub vram: Option<f32>,
    pub vram_max: Option<f32>,
    pub fps: Option<f32>,
    /// Average of the slowest 1% of recent frames.
    pub low: Option<f32>,
    pub frame_ms: Option<f32>,
    pub fps_state: FpsState,
    pub fps_source: Option<FpsSource>,
    pub game: Option<Game>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FpsState {
    Ok,
    #[default]
    NoGame,
    /// Windows refused to share frame events.
    Permission,
    Error,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FpsSource {
    Windows,
    RivaTuner,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Game {
    pub pid: u32,
    pub path: PathBuf,
    /// For people: "Cyberpunk 2077", not "Cyberpunk2077.exe".
    pub name: String,
    /// Since the game's program started.
    pub seconds: u64,
}

/// Starts the background threads. `watching` says whether a dashboard is open; costly readings pause when none is.
pub fn start(_watching: fn() -> bool) {}

pub fn snapshot() -> Snapshot {
    Snapshot::default()
}
