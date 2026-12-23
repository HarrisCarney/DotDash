//! Turns "this program showed a frame at this moment" into frames per second. Knows nothing about Windows.
use std::collections::{HashMap, VecDeque};

/// Where a frame was seen. A DirectX game's frames pass through both, so only one of them may count.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Via {
    /// DirectX, as the game asks for it.
    Runtime,
    /// The graphics part of Windows itself. The only place Vulkan and OpenGL games show up.
    Kernel,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rate {
    pub fps: f32,
    /// Average of the slowest 1% of recent frames, as a rate.
    pub low: Option<f32>,
    pub frame_ms: f32,
}

// All times are in microseconds.
const SECOND: u64 = 1_000_000;
/// Slow frames are looked for this far back.
const HISTORY: u64 = 30 * SECOND;
/// Events arrive up to a second late, so a program counts as drawing for this long after its last frame.
const STILL_DRAWING: u64 = 2_500_000;
/// A longer gap is a loading screen, not a slow frame.
const PAUSE: u64 = SECOND;
/// Fewer frames than this say nothing about the slowest 1%.
const ENOUGH: usize = 100;

/// What identifies one stream of frames in a program: a program can draw to several windows.
type Stream = (Via, u64);

#[derive(Default)]
pub struct Frames {
    programs: HashMap<u32, HashMap<Stream, VecDeque<u64>>>,
}

impl Frames {
    pub fn add(&mut self, pid: u32, via: Via, target: u64, at: u64) {
        let times = self.programs.entry(pid).or_default().entry((via, target)).or_default();
        // Events from different processor cores can arrive slightly out of order.
        let place = times.iter().rev().take_while(|&&t| t > at).count();
        times.insert(times.len() - place, at);
        while times.front().is_some_and(|&t| t + HISTORY < at) {
            times.pop_front();
        }
    }

    /// Forgets programs that have closed, so that a new one with the same number starts fresh.
    pub fn keep(&mut self, running: impl Fn(u32) -> bool) {
        self.programs.retain(|&pid, _| running(pid));
    }

    /// Every program that is drawing right now.
    pub fn rates(&mut self, now: u64) -> HashMap<u32, Rate> {
        for streams in self.programs.values_mut() {
            streams.retain(|_, times| times.back().is_some_and(|&t| t + HISTORY >= now));
        }
        self.programs.retain(|_, streams| !streams.is_empty());
        self.programs.iter().filter_map(|(&pid, streams)| Some((pid, busiest(streams, now)?))).collect()
    }

    #[cfg(test)]
    pub fn seen(&self, pid: u32) -> Vec<(Via, u64, usize)> {
        self.programs.get(&pid).into_iter().flatten().map(|((via, target), times)| (*via, *target, times.len())).collect()
    }
}

fn busiest(streams: &HashMap<Stream, VecDeque<u64>>, now: u64) -> Option<Rate> {
    let drawing = |via: Via| {
        streams.iter().filter(move |((v, _), times)| *v == via && times.back().is_some_and(|&t| t + STILL_DRAWING >= now))
    };
    // DirectX frames show up in the kernel as well. Counting them there too would double the number.
    let via = if drawing(Via::Runtime).next().is_some() { Via::Runtime } else { Via::Kernel };
    drawing(via).filter_map(|(_, times)| rate(times)).max_by(|a, b| a.fps.total_cmp(&b.fps))
}

fn rate(times: &VecDeque<u64>) -> Option<Rate> {
    let last = *times.back()?;
    let recent = times.iter().rev().take_while(|&&t| t + SECOND > last).count();
    let first = times[times.len() - recent];
    // Two frames in quick succession after a pause are not a frame rate yet.
    if recent < 2 || last - first < SECOND / 2 {
        return None;
    }
    let frame = (last - first) as f32 / (recent - 1) as f32;
    Some(Rate { fps: SECOND as f32 / frame, low: slowest(times), frame_ms: frame / 1000.0 })
}

fn slowest(times: &VecDeque<u64>) -> Option<f32> {
    let mut gaps: Vec<u64> = times.iter().zip(times.iter().skip(1)).map(|(a, b)| b - a).filter(|&gap| gap < PAUSE).collect();
    if gaps.len() < ENOUGH {
        return None;
    }
    let count = gaps.len().div_ceil(100);
    let place = gaps.len() - count;
    gaps.select_nth_unstable(place);
    let total: u64 = gaps[place..].iter().sum();
    (total > 0).then(|| SECOND as f32 * count as f32 / total as f32)
}

#[cfg(test)]
mod tests {
    use super::*;

    const GAME: u32 = 7;

    /// Frames every `gap` microseconds from `from` up to `to`.
    fn draw(frames: &mut Frames, pid: u32, via: Via, target: u64, from: u64, to: u64, gap: u64) {
        (from..to).step_by(gap as usize).for_each(|at| frames.add(pid, via, target, at));
    }

    fn near(value: f32, wanted: f32) -> bool {
        (value - wanted).abs() < wanted * 0.02
    }

    #[test]
    fn steady_rate() {
        let mut frames = Frames::default();
        draw(&mut frames, GAME, Via::Runtime, 1, 0, 10 * SECOND, 10_000);
        let rate = frames.rates(10 * SECOND)[&GAME];
        assert!(near(rate.fps, 100.0) && near(rate.frame_ms, 10.0) && near(rate.low.unwrap(), 100.0), "{rate:?}");
    }

    #[test]
    fn stutter_shows_in_the_low_but_hardly_in_the_average() {
        let mut frames = Frames::default();
        let mut at = 0;
        for i in 0..2000 {
            at += if i % 100 == 0 { 50_000 } else { 5_000 };
            frames.add(GAME, Via::Runtime, 1, at);
        }
        let rate = frames.rates(at)[&GAME];
        assert!(rate.fps > 150.0 && (19.0..22.0).contains(&rate.low.unwrap()), "{rate:?}");
    }

    #[test]
    fn a_pause_ends_the_reading_and_is_not_a_slow_frame() {
        let mut frames = Frames::default();
        draw(&mut frames, GAME, Via::Runtime, 1, 0, 5 * SECOND, 10_000);
        assert!(frames.rates(6 * SECOND).contains_key(&GAME), "late events are normal");
        assert!(!frames.rates(8 * SECOND).contains_key(&GAME));
        frames.add(GAME, Via::Runtime, 1, 10 * SECOND);
        frames.add(GAME, Via::Runtime, 1, 10 * SECOND + 5_000);
        assert!(!frames.rates(10 * SECOND + 5_000).contains_key(&GAME), "two frames are not 200 FPS");
        draw(&mut frames, GAME, Via::Runtime, 1, 10 * SECOND + 10_000, 15 * SECOND, 10_000);
        assert!(near(frames.rates(15 * SECOND)[&GAME].low.unwrap(), 100.0));
    }

    #[test]
    fn two_programs_and_two_windows_stay_apart() {
        let mut frames = Frames::default();
        draw(&mut frames, GAME, Via::Runtime, 1, 0, 3 * SECOND, 10_000);
        draw(&mut frames, GAME, Via::Runtime, 2, 0, 3 * SECOND, 100_000);
        draw(&mut frames, 8, Via::Runtime, 1, 0, 3 * SECOND, 20_000);
        let rates = frames.rates(3 * SECOND);
        assert!(near(rates[&GAME].fps, 100.0) && near(rates[&8].fps, 50.0), "{rates:?}");
    }

    #[test]
    fn a_closed_program_is_forgotten() {
        let mut frames = Frames::default();
        draw(&mut frames, GAME, Via::Runtime, 1, 0, 3 * SECOND, 10_000);
        frames.keep(|pid| pid != GAME);
        assert!(frames.rates(3 * SECOND).is_empty());
    }

    #[test]
    fn kernel_frames_only_count_without_directx() {
        let mut frames = Frames::default();
        for at in (0..3 * SECOND).step_by(10_000) {
            frames.add(GAME, Via::Runtime, 1, at);
            frames.add(GAME, Via::Kernel, 0, at + 300);
            frames.add(8, Via::Kernel, 0, at);
        }
        let rates = frames.rates(3 * SECOND);
        assert!(near(rates[&GAME].fps, 100.0) && near(rates[&8].fps, 100.0), "{rates:?}");
    }

    #[test]
    fn a_program_can_move_from_directx_to_vulkan() {
        let mut frames = Frames::default();
        draw(&mut frames, GAME, Via::Runtime, 1, 0, 2 * SECOND, 10_000);
        draw(&mut frames, GAME, Via::Kernel, 0, 2 * SECOND, 8 * SECOND, 20_000);
        assert!(near(frames.rates(8 * SECOND)[&GAME].fps, 50.0));
    }

    #[test]
    fn out_of_order_events() {
        let mut frames = Frames::default();
        for at in (0..3 * SECOND).step_by(20_000) {
            frames.add(GAME, Via::Runtime, 1, at + 10_000);
            frames.add(GAME, Via::Runtime, 1, at);
        }
        let rate = frames.rates(3 * SECOND)[&GAME];
        assert!(near(rate.fps, 100.0) && near(rate.low.unwrap(), 100.0), "{rate:?}");
    }

    #[test]
    fn history_is_limited() {
        let mut frames = Frames::default();
        draw(&mut frames, GAME, Via::Runtime, 1, 0, 100 * SECOND, 10_000);
        assert!(frames.programs[&GAME][&(Via::Runtime, 1)].len() <= 3001);
    }
}
