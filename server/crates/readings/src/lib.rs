//! What the PC is doing: frames, graphics card, processor, and which game is running.
use std::path::PathBuf;
use std::sync::{Mutex, Once, PoisonError};
use std::time::{Duration, Instant};

mod cpu;
mod fps;
mod frames;
mod game;
mod gpu;
mod programs;
mod shared_memory;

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

static LATEST: Mutex<Option<Snapshot>> = Mutex::new(None);

/// Starts the background threads. `watching` says whether a dashboard is open; costly readings pause when none is.
pub fn start(watching: fn() -> bool) {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        std::thread::spawn(move || run(watching));
    });
}

pub fn snapshot() -> Snapshot {
    LATEST.lock().unwrap_or_else(PoisonError::into_inner).clone().unwrap_or_default()
}

/// Once a second, everything. Without a dashboard only the game, every few seconds: updates wait for it to end.
fn run(watching: fn() -> bool) {
    const EVERY: Duration = Duration::from_secs(1);
    const UNWATCHED: u32 = 3;
    let (mut cpu, mut card, mut frames, mut games) = (cpu::Cpu::default(), Card::default(), fps::Source::new(), game::Finder::new());
    let mut turn = 0u32;
    loop {
        let start = Instant::now();
        let watched = watching();
        if watched || turn.is_multiple_of(UNWATCHED) {
            let running = programs::running();
            let shown = frames.read(watched, |pid| running.contains_key(&pid));
            // Nobody counts frames without a dashboard, so then there are none to go by.
            let visible = (watched && shown.source.is_some()).then_some(&shown.rates);
            let game = games.find(&running, visible);
            let rate = game.as_ref().and_then(|game| shown.rates.get(&game.pid));
            let gpu = if watched { card.read() } else { gpu::Reading::default() };
            let memory = cpu::memory();
            let latest = Snapshot {
                cpu: cpu.read(),
                cpu_temp: shared_memory::afterburner_cpu_temp(),
                gpu: gpu.load,
                gpu_temp: gpu.temp,
                gpu_name: card.name(),
                watts: gpu.watts,
                ram: memory.map(|m| m.0),
                ram_max: memory.map(|m| m.1),
                vram: gpu.used,
                vram_max: gpu.total,
                fps: rate.map(|r| r.fps),
                low: rate.and_then(|r| r.low),
                frame_ms: rate.map(|r| r.frame_ms),
                fps_state: match shown.source {
                    Some(_) if rate.is_some() => FpsState::Ok,
                    Some(_) => FpsState::NoGame,
                    None if shown.denied => FpsState::Permission,
                    None => FpsState::Error,
                },
                fps_source: shown.source,
                game,
            };
            *LATEST.lock().unwrap_or_else(PoisonError::into_inner) = Some(latest);
        }
        turn = turn.wrapping_add(1);
        std::thread::sleep(EVERY.saturating_sub(start.elapsed()));
    }
}

/// The graphics card, looked for again when it goes away, as it does during a driver update.
#[derive(Default)]
struct Card {
    found: Option<gpu::Card>,
    tried: Option<Instant>,
}

impl Card {
    fn look(&mut self) {
        if self.found.is_none() && self.tried.is_none_or(|at| at.elapsed() > Duration::from_secs(30)) {
            self.tried = Some(Instant::now());
            self.found = gpu::Card::find();
        }
    }

    fn read(&mut self) -> gpu::Reading {
        self.look();
        let reading = self.found.as_mut().and_then(gpu::Card::read);
        if reading.is_none() {
            self.found = None;
        }
        reading.unwrap_or_default()
    }

    /// Also without a dashboard, for the setup page.
    fn name(&mut self) -> Option<String> {
        self.look();
        self.found.as_ref().map(|card| card.name().to_owned())
    }
}
