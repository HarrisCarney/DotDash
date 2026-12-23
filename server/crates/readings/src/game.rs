//! Which of the running programs is the game.
use std::collections::HashMap;
use std::time::{Duration, Instant, SystemTime};

use windows::core::{w, BOOL};
use windows::Win32::Foundation::{HWND, LPARAM, RECT};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST};
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::frames::Rate;
use crate::programs::{Kind, Program, Programs};
use crate::Game;

/// A game has to last this long before it counts, so that a splash screen does not flip the dashboard.
const SETTLE: Duration = Duration::from_secs(3);
/// Some games hang around unseen after closing. Without a window or frames for this long, one is over.
const VANISHED: Duration = Duration::from_secs(60);

/// One running program, as far as choosing goes.
#[derive(Clone, Copy, Debug)]
struct Candidate {
    pid: u32,
    kind: Kind,
    fps: Option<f32>,
    window: Option<Window>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Window {
    /// The one being used.
    front: bool,
    /// Fills its screen, without a title bar.
    full: bool,
}

impl Candidate {
    /// `frames`: whether frames can be seen at all right now.
    fn is_game(&self, frames: bool) -> bool {
        let Some(window) = self.window else { return false };
        let drawing = self.fps.is_some_and(|fps| fps >= 10.0);
        match self.kind {
            Kind::Never => false,
            // Launchers and settings programs live there too, but they hardly draw and are not full screen.
            Kind::Store => drawing || window.full || !frames,
            Kind::Listed => window.front && (drawing || window.full),
            Kind::Unknown => window.front && window.full && drawing,
        }
    }
}

#[derive(Default)]
struct Chooser {
    /// Since when each program has looked like a game.
    since: HashMap<u32, Instant>,
    current: Option<u32>,
    seen: Option<Instant>,
}

impl Chooser {
    /// `candidates` has to contain the current game for as long as it is running.
    fn choose(&mut self, now: Instant, frames: bool, candidates: &[Candidate]) -> Option<u32> {
        let games: HashMap<u32, &Candidate> = candidates.iter().filter(|c| c.is_game(frames)).map(|c| (c.pid, c)).collect();
        self.since.retain(|pid, _| games.contains_key(pid));
        for &pid in games.keys() {
            self.since.entry(pid).or_insert(now);
        }

        // Loading screens and switching to another window do not end a game. Only closing it does.
        let current = candidates.iter().find(|c| Some(c.pid) == self.current);
        if current.is_some_and(|c| c.window.is_some() || c.fps.is_some()) {
            self.seen = Some(now);
        }
        if current.is_none() || self.seen.is_none_or(|seen| now - seen > VANISHED) {
            self.current = None;
        }

        let settled = || games.values().filter(|c| now - self.since[&c.pid] >= SETTLE);
        let front = settled().find(|c| c.window.is_some_and(|w| w.front)).map(|c| c.pid);
        let busiest = || settled().max_by(|a, b| a.fps.unwrap_or(0.0).total_cmp(&b.fps.unwrap_or(0.0)).then(a.pid.cmp(&b.pid))).map(|c| c.pid);
        let choice = front.or(self.current).or_else(busiest);
        if choice != self.current {
            (self.current, self.seen) = (choice, Some(now));
        }
        self.current
    }
}

pub struct Finder {
    programs: Programs,
    chooser: Chooser,
    /// The current game, so that its name is only looked up once.
    game: Option<(u32, Program, String, SystemTime)>,
}

impl Finder {
    pub fn new() -> Self {
        Self { programs: Programs::new(), chooser: Chooser::default(), game: None }
    }

    /// `frames` is None when there is no way to see frames right now.
    pub fn find(&mut self, running: &HashMap<u32, String>, frames: Option<&HashMap<u32, Rate>>) -> Option<Game> {
        self.programs.refresh(running);
        let mut candidates: HashMap<u32, Candidate> = HashMap::new();
        let blank = |pid| Candidate { pid, kind: Kind::Unknown, fps: None, window: None };
        for (pid, window) in windows() {
            candidates.entry(pid).or_insert(blank(pid)).window = Some(window);
        }
        for (&pid, rate) in frames.into_iter().flatten() {
            candidates.entry(pid).or_insert(blank(pid)).fps = Some(rate.fps);
        }
        if let Some(pid) = self.chooser.current {
            candidates.entry(pid).or_insert(blank(pid));
        }
        candidates.retain(|pid, _| running.contains_key(pid) && *pid != std::process::id());
        for (pid, candidate) in &mut candidates {
            candidate.kind = self.programs.get(*pid, &running[pid]).kind;
        }

        let candidates: Vec<Candidate> = candidates.into_values().collect();
        let Some(pid) = self.chooser.choose(Instant::now(), frames.is_some(), &candidates) else {
            self.game = None;
            return None;
        };
        if self.game.as_ref().is_none_or(|(old, ..)| *old != pid) {
            let program = self.programs.get(pid, &running[&pid]).clone();
            let name = self.programs.name(&program);
            let started = program.started.unwrap_or_else(SystemTime::now);
            self.game = Some((pid, program, name, started));
        }
        self.game.as_ref().map(|(pid, program, name, started)| Game {
            pid: *pid,
            path: program.real_path.clone(),
            name: name.clone(),
            seconds: started.elapsed().unwrap_or_default().as_secs(),
        })
    }
}

/// Every program with a window worth the name, and what is known about that window.
fn windows() -> HashMap<u32, Window> {
    unsafe extern "system" fn each(handle: HWND, found: LPARAM) -> BOOL {
        // SAFETY: the map given to EnumWindows below, which outlives the call.
        let found = unsafe { &mut *(found.0 as *mut HashMap<u32, Window>) };
        if let Some((pid, window)) = look_at(handle) {
            let best = found.entry(pid).or_default();
            best.front |= window.front;
            best.full |= window.full;
        }
        true.into()
    }
    let mut found = HashMap::<u32, Window>::new();
    // SAFETY: `each` matches, and gets the map it expects.
    unsafe { _ = EnumWindows(Some(each), LPARAM(&raw mut found as isize)) };
    found
}

fn look_at(handle: HWND) -> Option<(u32, Window)> {
    // SAFETY: these only ask about a window, and fail harmlessly if it has just closed.
    unsafe {
        let extra = GetWindowLongPtrW(handle, GWL_EXSTYLE) as u32;
        if !IsWindowVisible(handle).as_bool() || extra & WS_EX_TOOLWINDOW.0 != 0 {
            return None;
        }
        // Windows from the Microsoft Store sit inside one that belongs to Windows.
        let owner = FindWindowExW(Some(handle), None, w!("Windows.UI.Core.CoreWindow"), None).unwrap_or(handle);
        let mut pid = 0;
        GetWindowThreadProcessId(owner, Some(&mut pid));
        let front = GetForegroundWindow() == handle;
        if IsIconic(handle).as_bool() {
            return Some((pid, Window::default())); // minimised: still there, but its size means nothing
        }
        let mut hidden = 0u32;
        _ = DwmGetWindowAttribute(handle, DWMWA_CLOAKED, (&raw mut hidden).cast(), size_of::<u32>() as u32);
        let mut area = RECT::default();
        if hidden != 0 || GetWindowRect(handle, &mut area).is_err() || area.right - area.left < 600 || area.bottom - area.top < 340 {
            return None;
        }
        let mut screen = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let known = GetMonitorInfoW(MonitorFromWindow(handle, MONITOR_DEFAULTTONEAREST), &mut screen).as_bool();
        let all = screen.rcMonitor;
        let covers = known && area.left <= all.left && area.top <= all.top && area.right >= all.right && area.bottom >= all.bottom;
        // An ordinary window can cover the screen too, when the taskbar hides itself.
        let titled = GetWindowLongPtrW(handle, GWL_STYLE) as u32 & WS_CAPTION.0 == WS_CAPTION.0;
        Some((pid, Window { front, full: covers && !titled }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FULL: Window = Window { front: true, full: true };
    const FRONT: Window = Window { front: true, full: false };
    const BEHIND: Window = Window { front: false, full: false };

    fn program(pid: u32, kind: Kind, fps: Option<f32>, window: impl Into<Option<Window>>) -> Candidate {
        Candidate { pid, kind, fps, window: window.into() }
    }

    /// Asks once a second, starting at the given second, and gives the last answer.
    fn run(chooser: &mut Chooser, start: Instant, seconds: std::ops::Range<u64>, frames: bool, candidates: &[Candidate]) -> Option<u32> {
        seconds.map(|s| chooser.choose(start + Duration::from_secs(s), frames, candidates)).last().flatten()
    }

    #[test]
    fn a_game_appears_after_three_seconds() {
        let (mut chooser, start) = (Chooser::default(), Instant::now());
        let game = [program(1, Kind::Store, Some(90.0), FRONT)];
        assert_eq!(run(&mut chooser, start, 0..3, true, &game), None);
        assert_eq!(run(&mut chooser, start, 3..4, true, &game), Some(1));
    }

    #[test]
    fn it_stays_through_loading_and_switching_windows_and_goes_when_closed() {
        let (mut chooser, start) = (Chooser::default(), Instant::now());
        run(&mut chooser, start, 0..5, true, &[program(1, Kind::Store, Some(90.0), FULL)]);
        let browser = program(2, Kind::Never, Some(60.0), FULL);
        assert_eq!(run(&mut chooser, start, 5..90, true, &[program(1, Kind::Store, None, BEHIND), browser]), Some(1));
        assert_eq!(run(&mut chooser, start, 90..120, true, &[program(1, Kind::Store, None, None), browser]), Some(1));
        assert_eq!(run(&mut chooser, start, 120..121, true, &[browser]), None);
    }

    #[test]
    fn a_game_that_hangs_around_unseen_is_over() {
        let (mut chooser, start) = (Chooser::default(), Instant::now());
        run(&mut chooser, start, 0..5, true, &[program(1, Kind::Store, Some(90.0), FULL)]);
        assert_eq!(run(&mut chooser, start, 5..80, true, &[program(1, Kind::Store, None, None)]), None);
    }

    #[test]
    fn works_without_seeing_frames() {
        let (mut chooser, start) = (Chooser::default(), Instant::now());
        let all = [program(1, Kind::Store, None, BEHIND), program(2, Kind::Unknown, None, FULL), program(3, Kind::Listed, None, BEHIND)];
        assert_eq!(run(&mut chooser, start, 0..5, false, &all), Some(1));
        let mut chooser = Chooser::default();
        assert_eq!(run(&mut chooser, start, 0..5, false, &[program(3, Kind::Listed, None, FULL)]), Some(3));
    }

    #[test]
    fn a_launcher_in_a_game_folder_is_not_the_game() {
        let (mut chooser, start) = (Chooser::default(), Instant::now());
        assert_eq!(run(&mut chooser, start, 0..9, true, &[program(1, Kind::Store, Some(2.0), FRONT)]), None);
    }

    #[test]
    fn unknown_programs_have_to_fill_the_screen_and_draw() {
        let (mut chooser, start) = (Chooser::default(), Instant::now());
        for not in [program(1, Kind::Unknown, Some(60.0), FRONT), program(1, Kind::Unknown, None, FULL), program(1, Kind::Never, Some(60.0), FULL)] {
            assert_eq!(run(&mut chooser, start, 0..9, true, &[not]), None, "{not:?}");
        }
        assert_eq!(run(&mut chooser, start, 9..19, true, &[program(1, Kind::Unknown, Some(60.0), FULL)]), Some(1));
        assert_eq!(run(&mut chooser, start, 19..29, true, &[program(1, Kind::Unknown, Some(60.0), BEHIND)]), Some(1), "once chosen, it stays");
    }

    #[test]
    fn the_one_in_front_wins_then_the_current_then_the_busiest() {
        let (mut chooser, start) = (Chooser::default(), Instant::now());
        let two = |a, b| [program(1, Kind::Store, Some(60.0), a), program(2, Kind::Store, Some(144.0), b)];
        assert_eq!(run(&mut chooser, start, 0..5, true, &two(BEHIND, BEHIND)), Some(2), "busiest");
        assert_eq!(run(&mut chooser, start, 5..9, true, &two(FRONT, BEHIND)), Some(1), "in front");
        assert_eq!(run(&mut chooser, start, 9..19, true, &two(BEHIND, BEHIND)), Some(1), "current");
    }

    /// What the rules make of this PC: `cargo test -p readings -- --ignored --nocapture this_pc`
    #[test]
    #[ignore]
    fn this_pc() {
        let (running, mut programs) = (crate::programs::running(), Programs::new());
        for (pid, window) in windows() {
            let program = programs.get(pid, &running[&pid]).clone();
            println!("open: {:?} {} {window:?}", program.kind, running[&pid]);
        }
        for (path, kind, name) in programs.installed() {
            println!("in Windows' list: {kind:?} {name:?} {path}");
        }
    }
}
