//! New versions from GitHub.
//!
//! An update goes like this. This program downloads the new one, checks its signature and waits until no game runs. It
//! renames itself to Dotdash.old.exe, puts the new one in its place, starts `Dotdash.old.exe --finish-update` and
//! closes. That helper starts the new version and waits for it to say it is well; if it does not, the helper puts the
//! old version back and starts that.
use std::path::Path;
use std::sync::{Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};
use std::{fs, thread};

use windows::Win32::System::Threading::{PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE};

use crate::places::Places;
use crate::process::{self, Handle};
use crate::version::{version, Version};
use crate::{here, http, setup, QUIET, UPDATED};

/// "owner/name". GitHub Actions sets it while building a release; a build made anywhere else does not update itself.
pub const REPOSITORY: Option<&str> = option_env!("GITHUB_REPOSITORY");
/// Made by `sign new-key`. Empty until there is one.
const RELEASE_KEY: &str = include_str!("../release-key.txt");

const EXE: &str = "Dotdash.exe";
const LARGEST_EXE: usize = 64 * 1024 * 1024;
const LARGEST_TEXT: usize = 2 * 1024 * 1024;

const fn time(real: u64, testing: u64) -> Duration {
    Duration::from_millis(if cfg!(any(test, feature = "testing")) { testing } else { real * 1000 })
}
/// After starting, so it does not slow down signing in to Windows.
const FIRST_CHECK: Duration = time(30, 200);
const NEXT_CHECK: Duration = time(24 * 3600, 60_000);
const AFTER_A_FAILURE: Duration = time(3600, 60_000);
const WHILE_BUSY: Duration = time(5, 100);
/// A version that runs this long after `start` is well.
const WELL_AFTER: Duration = time(5, 300);
/// How long the old version waits to hear that.
const WAIT_FOR_WELL: Duration = time(60, 5_000);
const WAIT_FOR_CLOSE: Duration = time(40, 8_000);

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

struct Shared {
    state: State,
    available: Option<Version>,
    checked: Option<Instant>,
    /// Somebody pressed "check now".
    asked: bool,
    /// The event the previous version waits for, after an update.
    waiting: Option<String>,
}

static SHARED: Mutex<Shared> = Mutex::new(Shared { state: State::Unavailable, available: None, checked: None, asked: false, waiting: None });
static ASKED: Condvar = Condvar::new();

fn shared() -> MutexGuard<'static, Shared> {
    SHARED.lock().unwrap_or_else(|broken| broken.into_inner())
}

/// Where releases come from, and the key that proves they are real.
struct Source {
    latest: String,
    download: String,
    key: [u8; 32],
}

#[cfg(not(any(test, feature = "testing")))]
fn source() -> Option<Source> {
    let repository = REPOSITORY.filter(|name| name.split('/').count() == 2)?;
    Some(Source {
        latest: format!("https://api.github.com/repos/{repository}/releases/latest"),
        download: format!("https://github.com/{repository}/releases/download"),
        key: sign::from_hex(RELEASE_KEY)?,
    })
}

#[cfg(any(test, feature = "testing"))]
fn source() -> Option<Source> {
    let _ = RELEASE_KEY;
    let server = std::env::var("DOTDASH_TEST_SERVER").ok()?;
    Some(Source { latest: format!("{server}/latest"), download: format!("{server}/download"), key: sign::from_hex(&std::env::var("DOTDASH_TEST_KEY").ok()?)? })
}

/// Starts the daily check. `automatic` and `busy` (a game is running) are asked each time.
///
/// Call it last in `main`, once the server answers and the icon is there: after an update, this is what tells the
/// previous version that the new one works. A version that never gets here is replaced by the previous one.
pub fn start(automatic: fn() -> bool, busy: fn() -> bool) {
    let Some(places) = &here().places else { return };
    if let Some(event) = shared().waiting.take() {
        thread::spawn(move || {
            thread::sleep(WELL_AFTER);
            process::signal(&process::event_name(places, &event));
        });
    }
    let Some(source) = source() else { return };
    shared().state = State::Current;
    thread::spawn(move || {
        let mut pause = FIRST_CHECK;
        loop {
            let asked = wait(pause);
            pause = NEXT_CHECK;
            if !asked && !automatic() {
                continue;
            }
            match check(places, &source, asked, automatic, busy) {
                Ok(false) => {}
                Ok(true) => process::close_this(),
                Err(_) => {
                    shared().state = State::Failed;
                    pause = AFTER_A_FAILURE;
                }
            }
        }
    });
}

/// For when the port is taken right after an update. Versions before 0.1.3 handed their open ports to the programs they
/// started: to the helper that waits for this version, and through it to this one as well. So tell the helper that all is
/// well, which makes it close, and start a copy that was handed nothing. True when this one has to close for that copy.
pub fn start_over() -> bool {
    let Some(places) = &here().places else { return false };
    let Some(event) = shared().waiting.take() else { return false };
    process::signal(&process::event_name(places, &event));
    thread::sleep(Duration::from_secs(1)); // or the helper could see this one end before it hears
    process::start(&places.exe(), &[QUIET]).is_ok()
}

/// Waits, or less when somebody asks for a check. True when they did.
fn wait(time: Duration) -> bool {
    let (mut shared, _) = ASKED.wait_timeout_while(shared(), time, |shared| !shared.asked).unwrap_or_else(|broken| broken.into_inner());
    std::mem::take(&mut shared.asked)
}

pub fn status() -> Status {
    let shared = shared();
    Status {
        state: shared.state,
        available: shared.available.map(|version| version.to_string()),
        checked: shared.checked.map(|at| at.elapsed().as_secs()),
    }
}

/// Checks now, and installs what it finds even when automatic updates are off.
pub fn check_now() {
    let mut shared = shared();
    // One at a time: while a check is going on, asking again changes nothing.
    if matches!(shared.state, State::Current | State::Failed) {
        shared.asked = true;
        shared.state = State::Checking;
        ASKED.notify_all();
    }
}

/// True when a new version is in place and this one has to close for it.
fn check(places: &Places, source: &Source, asked: bool, automatic: fn() -> bool, busy: fn() -> bool) -> Result<bool, String> {
    shared().state = State::Checking;
    let latest = latest(source)?;
    {
        let mut shared = shared();
        shared.checked = Some(Instant::now());
        shared.available = latest.filter(|latest| Some(*latest) > Version::parse(version()));
    }
    let Some(new) = shared().available else {
        shared().state = State::Current;
        return Ok(false);
    };
    if refused(places).contains(&new.to_string()) {
        return Err(format!("{new} did not start before"));
    }

    shared().state = State::Downloading;
    let file = download(source, new)?;
    fs::write(places.new_exe(), &file).map_err(|e| e.to_string())?;
    drop(file);

    shared().state = State::Ready;
    while busy() {
        thread::sleep(WHILE_BUSY);
    }
    // Turned off while waiting for the game to end.
    if !asked && !automatic() {
        let _ = fs::remove_file(places.new_exe());
        shared().state = State::Current;
        return Ok(false);
    }
    setup::swap(places)?;
    let pid = std::process::id().to_string();
    if let Err(why) = process::start(&places.old_exe(), &[crate::FINISH_UPDATE, &pid, &new.to_string()]) {
        put_back(places)?;
        return Err(why);
    }
    Ok(true)
}

/// The newest release, if there is one with a plain version number.
fn latest(source: &Source) -> Result<Option<Version>, String> {
    let (status, body) = http::get(&source.latest, LARGEST_TEXT)?;
    match status {
        404 => return Ok(None), // nothing released yet
        200 => {}
        _ => return Err(format!("GitHub answered {status}")),
    }
    let release: serde_json::Value = serde_json::from_slice(&body).map_err(|e| e.to_string())?;
    let tag = release.get("tag_name").and_then(|tag| tag.as_str()).ok_or("The release has no name")?;
    Ok(tag.strip_prefix('v').and_then(Version::parse))
}

fn download(source: &Source, new: Version) -> Result<Vec<u8>, String> {
    let get = |name: &str, limit| match http::get(&format!("{}/v{new}/{name}", source.download), limit)? {
        (200, body) => Ok(body),
        (status, _) => Err(format!("GitHub answered {status} for {name}")),
    };
    let signature = String::from_utf8(get(&format!("{EXE}.sig"), 1000)?).map_err(|e| e.to_string())?;
    let signature = sign::from_hex(&signature).ok_or("The signature is not one")?;
    let file = get(EXE, LARGEST_EXE)?;
    if !sign::verify(&source.key, &new.to_string(), &file, &signature) {
        return Err("The signature does not match, so this is not a real release".into());
    }
    Ok(file)
}

// ---------- the new version's side ----------

/// `--updated <event>`: the previous version waits for this event.
pub fn remember_who_waits(event: Option<&String>) {
    let plain = |event: &&String| event.len() < 60 && event.bytes().all(|b| b.is_ascii_alphanumeric());
    shared().waiting = event.filter(plain).cloned();
}

// ---------- the previous version's side ----------

/// `--finish-update <process to wait for> <new version>`, run by the previous version from Dotdash.old.exe.
pub fn finish(places: &Places, args: &[String]) -> i32 {
    let [pid, new] = args else { return 1 };
    let (Ok(pid), Some(new)) = (pid.parse::<u32>(), Version::parse(new)) else { return 1 };

    if let Some(previous) = Handle::process(pid, PROCESS_SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION) {
        previous.wait(WAIT_FOR_CLOSE);
    }
    if is_well(places) {
        return 0;
    }
    refuse(places, new);
    if let Err(why) = put_back(places) {
        crate::dialog::say(&format!("Dotdash could not go back to the version before the update. Download it again to repair it.\n\n{why}"));
        return 1;
    }
    match process::start(&places.exe(), &[QUIET]) {
        Ok(_) => 0,
        Err(_) => 1,
    }
}

/// Starts the new version and waits for it to say so.
fn is_well(places: &Places) -> bool {
    let name = format!("Well{}", std::process::id());
    let Some(event) = process::create_event(&process::event_name(places, &name)) else { return false };
    let Ok(mut new) = process::start(&places.exe(), &[UPDATED, &name]) else { return false };
    let start = Instant::now();
    while start.elapsed() < WAIT_FOR_WELL {
        if event.wait(Duration::from_millis(200)) {
            return true;
        }
        if new.has_ended() {
            return false; // it closed or crashed
        }
    }
    // Stuck. It is a program this one started, so it may be ended.
    new.end();
    false
}

/// Makes the previous version the installed one again. The new one may be gone already: an antivirus program can take it.
fn put_back(places: &Places) -> Result<(), String> {
    let _ = fs::remove_file(places.bad_exe());
    if places.exe().exists() {
        setup::rename(&places.exe(), &places.bad_exe())?;
    }
    setup::rename(&places.old_exe(), &places.exe())?;
    let _ = fs::remove_file(places.bad_exe());
    Ok(())
}

/// Versions that did not start on this PC, so they are not tried again.
fn refused(places: &Places) -> Vec<String> {
    let list = fs::read(places.data.join("update.json")).ok();
    let list: Option<serde_json::Value> = list.and_then(|bytes| serde_json::from_slice(&bytes).ok());
    let list = list.as_ref().and_then(|list| list.get("refused")?.as_array());
    list.into_iter().flatten().filter_map(|version| Some(version.as_str()?.to_string())).collect()
}

fn refuse(places: &Places, new: Version) {
    let mut list = refused(places);
    list.push(new.to_string());
    let _ = fs::create_dir_all(&places.data);
    let _ = write_whole(&places.data.join("update.json"), &serde_json::json!({ "refused": list }).to_string());
}

fn write_whole(file: &Path, text: &str) -> std::io::Result<()> {
    let part = file.with_extension("part");
    fs::write(&part, text)?;
    fs::rename(part, file)
}

#[cfg(test)]
#[path = "../fake_github.rs"]
mod fake_github;

/// The whole update, except that text files stand in for the programs. `tests/whole.rs` does it with real ones.
#[cfg(test)]
mod tests {
    use super::fake_github::{FakeGitHub, PRIVATE};
    use super::*;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

    /// The state is shared by the whole program, so these take turns.
    static TURN: Mutex<()> = Mutex::new(());
    static BUSY: AtomicBool = AtomicBool::new(false);
    const YES: fn() -> bool = || true;
    const NO: fn() -> bool = || false;

    struct Pc {
        github: FakeGitHub,
        source: Source,
        places: Places,
        root: PathBuf,
        _turn: MutexGuard<'static, ()>,
    }

    impl Pc {
        fn new() -> Pc {
            static COUNT: AtomicUsize = AtomicUsize::new(0);
            let turn = TURN.lock().unwrap_or_else(|broken| broken.into_inner());
            let root = std::env::temp_dir().join(format!("dotdash update {} {}", std::process::id(), COUNT.fetch_add(1, Ordering::Relaxed)));
            let places = Places::under(&root);
            fs::create_dir_all(&places.program).unwrap();
            fs::write(places.exe(), "works 0.1.0").unwrap();
            let github = FakeGitHub::start();
            let source = Source { latest: format!("{}/latest", github.address), download: format!("{}/download", github.address), key: sign::public_of(&PRIVATE) };
            process::STARTED.lock().unwrap().clear();
            *shared() = Shared { state: State::Current, available: None, checked: None, asked: false, waiting: None };
            Pc { github, source, places, root, _turn: turn }
        }
        fn check(&self) -> Result<bool, String> {
            check(&self.places, &self.source, false, YES, NO)
        }
        fn finish(&self, new: &str) -> i32 {
            finish(&self.places, &["0".into(), new.into()])
        }
        fn installed(&self) -> String {
            fs::read_to_string(self.places.exe()).unwrap()
        }
        fn last_started(&self) -> (PathBuf, Vec<String>) {
            process::STARTED.lock().unwrap().last().cloned().unwrap()
        }
        /// Nothing on the PC changed.
        fn untouched(&self) {
            assert_eq!(self.installed(), "works 0.1.0");
            assert!(!self.places.new_exe().exists() && !self.places.old_exe().exists());
            assert!(process::STARTED.lock().unwrap().is_empty());
        }
    }
    impl Drop for Pc {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.root);
        }
    }

    #[test]
    fn updates_when_the_game_is_over() {
        let pc = Pc::new();
        pc.github.publish_real("0.10.0", "works 0.10.0");
        BUSY.store(true, Ordering::Relaxed);
        thread::scope(|scope| {
            let checking = scope.spawn(|| check(&pc.places, &pc.source, false, YES, || BUSY.load(Ordering::Relaxed)));
            let start = Instant::now();
            while status().state != State::Ready && start.elapsed() < Duration::from_secs(10) {
                thread::sleep(Duration::from_millis(20));
            }
            let waiting = status();
            thread::sleep(Duration::from_millis(400));
            let installed = pc.installed();
            // Before any check can fail, or the other thread would wait forever.
            BUSY.store(false, Ordering::Relaxed);
            assert_eq!(checking.join().unwrap(), Ok(true));
            assert_eq!((waiting.state, waiting.available.as_deref()), (State::Ready, Some("0.10.0")));
            assert_eq!(installed, "works 0.1.0", "it must wait for the game");
        });
        assert_eq!(pc.installed(), "works 0.10.0");
        let (helper, args) = pc.last_started();
        assert_eq!(helper, pc.places.old_exe());
        assert_eq!(args, ["--finish-update".to_string(), std::process::id().to_string(), "0.10.0".into()]);

        // The helper starts the new version, hears that it is well, and leaves it alone.
        assert_eq!(pc.finish("0.10.0"), 0);
        assert_eq!(pc.last_started().0, pc.places.exe());
        assert_eq!(pc.installed(), "works 0.10.0");
        assert!(refused(&pc.places).is_empty());
    }

    #[test]
    fn stops_when_updates_are_turned_off_while_waiting() {
        let pc = Pc::new();
        pc.github.publish_real("0.2.0", "works 0.2.0");
        assert_eq!(check(&pc.places, &pc.source, false, NO, NO), Ok(false));
        pc.untouched();
        // Asking for it still works.
        assert_eq!(check(&pc.places, &pc.source, true, NO, NO), Ok(true));
        assert_eq!(pc.installed(), "works 0.2.0");
    }

    /// The new version is in place but does not get going.
    fn goes_back(spoil: impl Fn(&Pc)) {
        let pc = Pc::new();
        pc.github.publish_real("0.2.0", "works 0.2.0");
        assert_eq!(pc.check(), Ok(true));
        spoil(&pc);
        assert_eq!(pc.finish("0.2.0"), 0);
        assert_eq!(pc.installed(), "works 0.1.0");
        assert_eq!(pc.last_started(), (pc.places.exe(), vec!["--quiet".to_string()]));
        assert!(!pc.places.bad_exe().exists());
        // Not tried again, but a later version is.
        assert!(pc.check().is_err());
        assert_eq!(status().available.as_deref(), Some("0.2.0"));
        assert_eq!(pc.installed(), "works 0.1.0");
        pc.github.publish_real("0.3.0", "works 0.3.0");
        assert_eq!(pc.check(), Ok(true));
        assert_eq!(pc.installed(), "works 0.3.0");
    }

    #[test]
    fn goes_back_when_the_new_version_crashes() {
        goes_back(|pc| fs::write(pc.places.exe(), "crashes").unwrap());
    }
    #[test]
    fn goes_back_when_the_new_version_hangs() {
        goes_back(|pc| fs::write(pc.places.exe(), "hangs").unwrap());
    }
    #[test]
    fn goes_back_when_the_new_version_is_no_program() {
        goes_back(|pc| fs::write(pc.places.exe(), "nonsense").unwrap());
    }
    #[test]
    fn goes_back_when_the_new_version_was_taken_away() {
        goes_back(|pc| fs::remove_file(pc.places.exe()).unwrap());
    }

    #[test]
    fn refuses_what_is_not_signed_for_that_version() {
        let pc = Pc::new();
        let good = sign::sign(&PRIVATE, "0.2.0", b"works 0.2.0");
        for (file, signature) in [
            ("works 0.2.0", sign::sign(&[1; 32], "0.2.0", b"works 0.2.0")), // somebody else's key
            ("changed 0.2.0", good),
            ("works 0.0.5", sign::sign(&PRIVATE, "0.0.5", b"works 0.0.5")), // an old release offered as a new one
            ("works 0.2.0", [0; 64]),
        ] {
            pc.github.publish("0.2.0", file, signature);
            assert!(pc.check().unwrap_err().contains("not a real release"), "{file}");
            pc.untouched();
        }
        pc.github.publish("0.2.0", "works 0.2.0", good);
        assert_eq!(pc.check(), Ok(true));
    }

    #[test]
    fn refuses_half_a_download() {
        let pc = Pc::new();
        pc.github.publish_real("0.2.0", "works 0.2.0 and then some more");
        pc.github.cut_short();
        assert!(pc.check().is_err());
        pc.untouched();
    }

    #[test]
    fn never_goes_down_and_copes_with_nonsense() {
        let pc = Pc::new();
        assert_eq!(pc.check(), Ok(false)); // no releases yet
        for version in ["0.0.9", "0.1.0", "0.2.0-beta", "9.9.9/../../evil"] {
            pc.github.publish_real(version, "works");
            assert_eq!(pc.check(), Ok(false), "{version}");
            assert_eq!(status().state, State::Current);
        }
        for body in ["<html>", "{}", ""] {
            pc.github.put("/latest", body);
            assert!(pc.check().is_err(), "{body}");
        }
        pc.untouched();
    }
}
