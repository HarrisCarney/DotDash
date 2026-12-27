//! What the pages ask for and what they can do. The contract is docs/api.md.
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::thread;
use std::time::{Duration, Instant};

use readings::{FpsSource, FpsState, Snapshot};
use serde::de::DeserializeOwned;
use serde::Deserialize;
use serde_json::{json, Value};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYBD_EVENT_FLAGS, KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP,
    VIRTUAL_KEY, VK_MEDIA_NEXT_TRACK, VK_MEDIA_PLAY_PAUSE, VK_MEDIA_PREV_TRACK,
};

use crate::web::{Reply, Request};
use crate::{apps, audio, config, name, win};

/// How long after its last question a page still counts as open.
const OPEN_FOR: u64 = 10_000;

static PANEL_SEEN: AtomicU64 = AtomicU64::new(0);
static SETUP_SEEN: AtomicU64 = AtomicU64::new(0);

/// Milliseconds since the program started, never 0.
fn now() -> u64 {
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_millis() as u64 + 1
}

fn seen_lately(when: &AtomicU64) -> bool {
    let at = when.load(Ordering::Relaxed);
    at != 0 && now().saturating_sub(at) < OPEN_FOR
}

fn connected() -> bool {
    seen_lately(&PANEL_SEEN)
}

/// Whether anyone is looking at the readings.
pub fn watching() -> bool {
    connected() || seen_lately(&SETUP_SEEN)
}

/// Running from a folder of its own (`--portable`): nothing outside that folder may change.
pub static PORTABLE: AtomicBool = AtomicBool::new(false);

/// Held while Windows shows its administrator prompt for us, and until what it was for is done.
static ASKING: Mutex<()> = Mutex::new(());

/// Not a good moment for an update to restart the program.
pub fn busy() -> bool {
    readings::snapshot().game.is_some() || ASKING.try_lock().is_err()
}

/// Where the server can be reached, known once it runs.
pub struct Doors {
    pub port: u16,
    /// Port 80 is open as well: addresses need no number.
    pub plain: bool,
}

pub static DOORS: OnceLock<Doors> = OnceLock::new();

/// The address with a name in it, http://panel.local, or panel2.local for a second PC. Without port 80 it needs ":8765".
pub fn named_address() -> String {
    let doors = DOORS.get().unwrap_or(&Doors { port: 80, plain: true });
    let port = if doors.plain || doors.port == 80 { String::new() } else { format!(":{}", doors.port) };
    format!("http://{}{port}", name::host())
}

pub fn setup_address() -> String {
    let config = config::get();
    format!("http://127.0.0.1:{}/setup#{}", config.port, config.key)
}

/// Answers a call to /api/`what`, from someone who may make it. None when there is no such call.
pub fn call(what: &str, request: &Request) -> Option<Reply> {
    let reply = match (request.method.as_str(), what) {
        ("GET", "state") => {
            // The dashboard says so itself; another device can only be one.
            if !request.local || request.query.split('&').any(|part| part == "panel=1") {
                PANEL_SEEN.store(now(), Ordering::Relaxed);
            }
            Ok(state())
        }
        ("POST", "do") => {
            PANEL_SEEN.store(now(), Ordering::Relaxed);
            body(request).and_then(act).map(|()| state())
        }
        ("GET", "icon") => return Some(icon(&request.query)),
        ("GET", "setup") => Ok(setup()),
        ("GET", "setup/found") => Ok(found()),
        ("POST", "setup/apps") => body(request).and_then(choose_apps).map(|()| setup()),
        ("POST", "setup/chat") => body(request).and_then(choose_chat).map(|()| setup()),
        ("POST", "setup/startup") => {
            let change = |Switch { on }| installed().and_then(|()| install::set_starts_with_windows(on));
            body(request).and_then(change).map(|()| setup())
        }
        ("POST", "setup/updates") => body(request)
            .and_then(|Updates { automatic }| config::change(|c| c.updates = automatic))
            .map(|()| setup()),
        ("POST", "setup/update-now") => installed().map(|()| {
            // It goes on for as long as the download takes. The page follows it through `updates.state`.
            thread::spawn(install::update::check_now);
            thread::sleep(Duration::from_millis(50));
            setup()
        }),
        // These two can take a minute. Other calls go on meanwhile, on threads of their own.
        ("POST", "setup/permission") => as_administrator(install::request_permission).map(|()| setup()),
        ("POST", "setup/cputemp") => {
            let change = |Switch { on }| as_administrator(if on { cputemp::turn_on } else { cputemp::turn_off });
            body(request).and_then(change).map(|()| setup())
        }
        _ => return None,
    };
    if what.starts_with("setup") {
        SETUP_SEEN.store(now(), Ordering::Relaxed);
    }
    Some(Reply::json(&reply.unwrap_or_else(|problem| json!({ "error": sentence(problem) }))))
}

/// The pages may put another sentence after a problem, so it has to end like one.
fn sentence(mut problem: String) -> String {
    problem.truncate(problem.trim_end().len());
    if !problem.ends_with(['.', '!', '?']) {
        problem.push('.');
    }
    problem
}

fn body<T: DeserializeOwned>(request: &Request) -> Result<T, String> {
    serde_json::from_slice(&request.body).map_err(|_| "Dotdash did not understand that.".into())
}

// ---------- readings ----------

fn whole(value: Option<f32>) -> Option<i64> {
    value.filter(|v| v.is_finite()).map(|v| v.round() as i64)
}

fn tenths(value: Option<f32>) -> Option<f64> {
    value.filter(|v| v.is_finite()).map(|v| (f64::from(v) * 10.0).round() / 10.0)
}

fn percent(volume: f32) -> i64 {
    (volume * 100.0).round() as i64
}

fn state() -> Value {
    let now = readings::snapshot();
    let config = config::get();
    let speakers = audio::speakers().ok();
    let game_exe = now.game.as_ref().and_then(|g| g.path.file_name()).map(|n| n.to_string_lossy());
    let [game, chat] = audio::programs([game_exe.as_deref(), Some(&config.chat)]);
    let refused = now.fps_state == FpsState::Permission;
    let (cpu_temp, _) = cpu_temp(&now);
    json!({
        "fps": whole(now.fps),
        "low": whole(now.low),
        "ms": tenths(now.frame_ms),
        "fpsState": fps_state(now.fps_state, if refused { permission() } else { install::Permission::Granted }),
        "game": now.game.as_ref().map(|g| json!({ "name": g.name, "seconds": g.seconds })),
        "cpu": whole(now.cpu),
        "cpuT": whole(cpu_temp),
        "gpu": whole(now.gpu),
        "gpuT": whole(now.gpu_temp),
        "ram": tenths(now.ram),
        "ramMax": tenths(now.ram_max),
        "vram": tenths(now.vram),
        "vramMax": tenths(now.vram_max),
        "watts": whole(now.watts),
        "micOff": audio::mic_muted().ok(),
        "mute": speakers.map(|(_, mute)| mute),
        "vol": speakers.map(|(volume, _)| percent(volume)),
        "mix": {
            "game": game.zip(now.game.as_ref()).map(|(p, g)| json!({ "name": g.name, "vol": percent(p.volume) })),
            "chat": chat.map(|p| json!({ "name": p.name, "vol": percent(p.volume) })),
        },
        "apps": config.apps.iter().map(|app| &app.name).collect::<Vec<_>>(),
    })
}

/// The CPU's temperature and who measured it. Afterburner goes first, as its reading costs nothing.
fn cpu_temp(now: &Snapshot) -> (Option<f32>, Option<&'static str>) {
    match now.cpu_temp {
        Some(_) => (now.cpu_temp, Some("afterburner")),
        None => {
            let own = cputemp::temperature();
            (own, own.map(|_| "dotdash"))
        }
    }
}

/// Counting frames can be refused because setup is not finished, or because Windows only takes it into account at the
/// next sign-in.
fn fps_state(state: FpsState, permission: install::Permission) -> &'static str {
    match (state, permission) {
        (FpsState::Ok, _) => "ok",
        (FpsState::NoGame, _) => "nogame",
        (FpsState::Permission, install::Permission::Missing) => "permission",
        (FpsState::Permission, install::Permission::NeedsSignOut) => "signout",
        (FpsState::Permission, install::Permission::Granted) | (FpsState::Error, _) => "error",
    }
}

/// The setup page keeps offering to finish setup while RivaTuner fills in.
fn setup_fps(now: &Snapshot, permission: install::Permission) -> &'static str {
    match permission {
        _ if now.fps_source == Some(FpsSource::Windows) => fps_state(now.fps_state, permission),
        install::Permission::Missing => "permission",
        install::Permission::NeedsSignOut => "signout",
        install::Permission::Granted => fps_state(now.fps_state, permission),
    }
}

/// Asked for every second by every page, so the answer is kept for a moment.
fn permission() -> install::Permission {
    static KNOWN: Mutex<Option<(Instant, install::Permission)>> = Mutex::new(None);
    let mut known = KNOWN.lock().unwrap_or_else(|broken| broken.into_inner());
    match *known {
        Some((when, answer)) if when.elapsed() < Duration::from_secs(3) => answer,
        _ => {
            let answer = install::permission();
            *known = Some((Instant::now(), answer));
            answer
        }
    }
}

/// Whether Windows treats the network with the internet on it as a public place. The firewall rule covers private ones
/// only, so that nobody in a café gets to see the dashboard. Kept for a moment, like `permission`.
fn public_network() -> bool {
    static KNOWN: Mutex<Option<(Instant, bool)>> = Mutex::new(None);
    let mut known = KNOWN.lock().unwrap_or_else(|broken| broken.into_inner());
    match *known {
        Some((when, answer)) if when.elapsed() < Duration::from_secs(3) => answer,
        _ => {
            let answer = win::public_network();
            *known = Some((Instant::now(), answer));
            answer
        }
    }
}

fn icon(query: &str) -> Reply {
    let index = query.split('&').find_map(|part| part.strip_prefix("i=")).and_then(|i| i.parse::<usize>().ok());
    let target = index.and_then(|i| config::get().apps.get(i).map(|app| app.target.clone()));
    match target.and_then(|t| apps::picture(&t)) {
        Some(picture) => Reply { code: 200, kind: picture.kind, body: picture.bytes.clone().into() },
        None => Reply::text(404, "No picture"),
    }
}

// ---------- actions ----------

#[derive(Deserialize)]
struct Action {
    a: String,
    #[serde(default)]
    i: Option<i64>,
    #[serde(default)]
    v: Option<f32>,
}

fn act(action: Action) -> Result<(), String> {
    let sound = |result: windows::core::Result<()>| result.map_err(|_| "Windows has no device for that sound.".to_string());
    let level = || {
        let asked = action.v.filter(|v| v.is_finite()).ok_or("Dotdash did not understand that.")?;
        Ok::<f32, String>(asked.clamp(0.0, 100.0) / 100.0)
    };
    match action.a.as_str() {
        "mic" => sound(audio::toggle_mic()),
        "mute" => sound(audio::toggle_speakers()),
        "volup" => sound(audio::step(0.04)),
        "voldown" => sound(audio::step(-0.04)),
        "play" => tap(VK_MEDIA_PLAY_PAUSE),
        "next" => tap(VK_MEDIA_NEXT_TRACK),
        "prev" => tap(VK_MEDIA_PREV_TRACK),
        "vol" => {
            let level = level()?;
            sound(audio::set_speakers(level))
        }
        "gamevol" => {
            let game = readings::snapshot().game.ok_or("No game is running.")?;
            let exe = game.path.file_name().unwrap_or_default().to_string_lossy().into_owned();
            audio::set_program(&exe, level()?).map_err(|_| format!("{} is not using sound.", game.name))
        }
        "chatvol" => {
            let exe = config::get().chat;
            audio::set_program(&exe, level()?).map_err(|_| format!("{} is not using sound.", audio::name_of(&exe)))
        }
        "launch" => {
            let list = config::get().apps;
            let app = action.i.and_then(|i| usize::try_from(i).ok()).and_then(|i| list.get(i));
            let app = app.ok_or("That app is no longer in the list.")?;
            apps::open(&app.target).map_err(|_| format!("Windows could not open {}.", app.name))
        }
        _ => Err("Dotdash does not know that button.".into()),
    }
}

fn tap(key: VIRTUAL_KEY) -> Result<(), String> {
    let press = |flags: KEYBD_EVENT_FLAGS| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT { wVk: key, dwFlags: KEYEVENTF_EXTENDEDKEY | flags, ..Default::default() },
        },
    };
    let both = [press(KEYBD_EVENT_FLAGS(0)), press(KEYEVENTF_KEYUP)];
    match unsafe { SendInput(&both, size_of::<INPUT>() as i32) } {
        2 => Ok(()),
        _ => Err("Windows did not take the key press.".into()),
    }
}

// ---------- setup ----------

#[derive(Deserialize)]
struct Switch {
    on: bool,
}

#[derive(Deserialize)]
struct Updates {
    automatic: bool,
}

#[derive(Deserialize)]
struct Chat {
    exe: String,
}

fn setup() -> Value {
    let now = readings::snapshot();
    let config = config::get();
    let update = install::update::status();
    json!({
        "version": env!("CARGO_PKG_VERSION"),
        "pair": {
            "named": name::running().then(|| format!("{}/", named_address())),
            "address": format!("http://{}:{}/", name::lan_address(), config.port),
        },
        "connected": connected(),
        "publicNetwork": public_network(),
        "apps": config.apps,
        "fps": setup_fps(&now, permission()),
        "fpsSource": now.fps_source.map(|source| match source {
            FpsSource::Windows => "windows",
            FpsSource::RivaTuner => "rivatuner",
        }),
        "game": now.game.as_ref().map(|g| &g.name),
        "cpuTemp": cpu_temp(&now).1,
        "cpuTempDriver": cpu_temp_driver(cputemp::status()),
        "gpu": now.gpu_name,
        "mic": audio::mic_muted().is_ok(),
        "chat": {
            "exe": config.chat,
            "name": audio::name_of(&config.chat),
            "running": win::is_running(&config.chat),
        },
        "startup": install::starts_with_windows(),
        "updates": {
            "automatic": config.updates,
            "state": update_state(update.state),
            "available": update.available,
            "checked": update.checked,
        },
    })
}

fn cpu_temp_driver(status: cputemp::Status) -> &'static str {
    use cputemp::Status;
    match status {
        Status::Unsupported => "unsupported",
        Status::Off => "off",
        Status::On => "on",
        Status::Failed => "failed",
    }
}

fn update_state(state: install::update::State) -> &'static str {
    use install::update::State;
    match state {
        State::Unavailable => "unavailable",
        State::Current => "current",
        State::Checking => "checking",
        State::Downloading => "downloading",
        State::Ready => "ready",
        State::Failed => "failed",
    }
}

fn found() -> Value {
    let sound = audio::programs_with_sound();
    json!({
        "apps": apps::find(),
        "sound": sound.iter().map(|(exe, name)| json!({ "exe": exe, "name": name })).collect::<Vec<_>>(),
    })
}

fn choose_apps(mut list: Vec<config::App>) -> Result<(), String> {
    list.retain(|app| !app.name.trim().is_empty() && !app.target.trim().is_empty());
    list.truncate(config::MAX_APPS);
    config::change(|c| c.apps = list)
}

fn choose_chat(chat: Chat) -> Result<(), String> {
    let exe = chat.exe.trim();
    if exe.is_empty() || exe.len() > 260 || exe.contains(['\\', '/', ':', '"']) {
        return Err("That is not a program's file name.".into());
    }
    config::change(|c| c.chat = exe.into())
}

fn installed() -> Result<(), String> {
    match PORTABLE.load(Ordering::Relaxed) {
        true => Err("This is a test copy, which changes nothing on this PC.".into()),
        false => Ok(()),
    }
}

/// Does something that makes Windows ask for permission, one at a time.
fn as_administrator(work: fn() -> Result<(), String>) -> Result<(), String> {
    installed()?;
    let Ok(_one) = ASKING.try_lock() else {
        return Err("Windows is already asking about something else. Answer that first.".into());
    };
    work()
}

#[cfg(test)]
mod tests {
    use super::*;
    use install::Permission::{Granted, Missing, NeedsSignOut};

    #[test]
    fn says_why_there_is_no_fps() {
        assert_eq!(fps_state(FpsState::Permission, Missing), "permission");
        assert_eq!(fps_state(FpsState::Permission, NeedsSignOut), "signout");
        assert_eq!(fps_state(FpsState::Permission, Granted), "error");
        assert_eq!(fps_state(FpsState::NoGame, Granted), "nogame");
    }

    #[test]
    fn keeps_offering_setup_while_rivatuner_fills_in() {
        let with = |fps_state, fps_source| Snapshot { fps_state, fps_source, ..Default::default() };
        let riva = with(FpsState::Ok, Some(FpsSource::RivaTuner));
        assert_eq!(setup_fps(&riva, Missing), "permission");
        assert_eq!(setup_fps(&riva, NeedsSignOut), "signout");
        assert_eq!(setup_fps(&riva, Granted), "ok");
        assert_eq!(setup_fps(&with(FpsState::Ok, Some(FpsSource::Windows)), Missing), "ok");
        assert_eq!(setup_fps(&with(FpsState::NoGame, None), Missing), "permission");
    }

    #[test]
    fn afterburner_goes_first() {
        let now = Snapshot { cpu_temp: Some(61.0), ..Default::default() };
        assert_eq!(cpu_temp(&now), (Some(61.0), Some("afterburner")));
    }

    #[test]
    fn problems_are_sentences() {
        assert_eq!(sentence("Not now".into()), "Not now.");
        assert_eq!(sentence("Access is denied. (os error 5)\r\n".into()), "Access is denied. (os error 5).");
        assert_eq!(sentence("Really?".into()), "Really?");
    }

    #[test]
    fn asks_windows_one_thing_at_a_time() {
        fn inner() -> Result<(), String> {
            assert!(busy(), "an update must wait");
            as_administrator(|| panic!("asked twice"))
        }
        assert!(as_administrator(inner).unwrap_err().contains("already asking"));
        assert_eq!(as_administrator(|| Ok(())), Ok(()));
    }

    #[test]
    fn rounds() {
        assert_eq!((whole(Some(142.6)), whole(Some(f32::NAN)), whole(None)), (Some(143), None, None));
        assert_eq!((tenths(Some(6.94)), tenths(Some(f32::INFINITY))), (Some(6.9), None));
        assert_eq!(percent(0.58), 58);
    }
}
