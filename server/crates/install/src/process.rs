//! Finding, starting and closing copies of Dotdash.
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use windows::core::{HSTRING, PWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::System::Diagnostics::ToolHelp::*;
use windows::Win32::System::Threading::*;

use crate::places::{same_file, Places};

/// How long a copy gets to close.
const CLOSING: Duration = Duration::from_secs(if cfg!(any(test, feature = "testing")) { 4 } else { 15 });

/// A handle that closes itself.
pub struct Handle(pub HANDLE);

// A handle is only a number to Windows, valid on every thread.
unsafe impl Send for Handle {}
unsafe impl Sync for Handle {}

impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

impl Handle {
    /// True once it is signalled (an event) or has ended (a process).
    pub fn wait(&self, time: Duration) -> bool {
        unsafe { WaitForSingleObject(self.0, time.as_millis() as u32) == WAIT_OBJECT_0 }
    }

    pub fn process(pid: u32, access: PROCESS_ACCESS_RIGHTS) -> Option<Handle> {
        unsafe { OpenProcess(access, false, pid) }.ok().map(Handle)
    }
}

/// A name only this installation uses, so a test and the real one never hear each other.
pub fn event_name(places: &Places, what: &str) -> HSTRING {
    let folder = places.program.to_string_lossy().to_lowercase();
    let hash = folder.bytes().fold(0xcbf29ce484222325u64, |hash, byte| (hash ^ byte as u64).wrapping_mul(0x100000001b3));
    HSTRING::from(format!(r"Local\Dotdash.{what}.{hash:016x}"))
}

pub fn create_event(name: &HSTRING) -> Option<Handle> {
    unsafe { CreateEventW(None, true, false, name) }.ok().map(Handle)
}

/// Signals an event if somebody waits for it.
pub fn signal(name: &HSTRING) -> bool {
    unsafe { OpenEventW(EVENT_MODIFY_STATE, false, name) }.is_ok_and(|event| unsafe { SetEvent(Handle(event).0) }.is_ok())
}

/// Other processes running this file.
fn copies(exe: &Path) -> Vec<u32> {
    let mut found = Vec::new();
    unsafe {
        let Ok(list) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return found };
        let list = Handle(list);
        let mut entry = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut more = Process32FirstW(list.0, &mut entry).is_ok();
        while more {
            let pid = entry.th32ProcessID;
            if pid != 0 && pid != std::process::id() && file_of(pid).is_some_and(|file| same_file(&file, exe)) {
                found.push(pid);
            }
            more = Process32NextW(list.0, &mut entry).is_ok();
        }
    }
    found
}

fn file_of(pid: u32) -> Option<PathBuf> {
    let process = Handle::process(pid, PROCESS_QUERY_LIMITED_INFORMATION)?;
    let mut text = [0u16; 1024];
    let mut length = text.len() as u32;
    unsafe { QueryFullProcessImageNameW(process.0, PROCESS_NAME_WIN32, PWSTR(text.as_mut_ptr()), &mut length) }.ok()?;
    Some(PathBuf::from(String::from_utf16_lossy(&text[..length as usize])))
}

pub fn wait_until_closed(exe: &Path, time: Duration) -> bool {
    let start = Instant::now();
    loop {
        if copies(exe).is_empty() {
            return true;
        }
        if start.elapsed() > time {
            return false;
        }
        std::thread::sleep(Duration::from_millis(150));
    }
}

/// Asks the installed copy to close, and waits. It is never forced.
pub fn close_running(places: &Places) -> Result<(), String> {
    if copies(&places.exe()).is_empty() {
        return Ok(());
    }
    signal(&event_name(places, "Close"));
    if wait_until_closed(&places.exe(), CLOSING) {
        return Ok(());
    }
    Err("Dotdash is still running. Choose Quit from its icon by the clock, then try again.".into())
}

static HANDLER: Mutex<Option<fn()>> = Mutex::new(None);

/// What to do when an update or a newer download asks this copy to close: take the icon away and end the program.
/// Without a handler the program just ends.
pub fn on_close(handler: fn()) {
    *HANDLER.lock().unwrap() = Some(handler);
}

/// Closes this program the way it wants to be closed, or anyway after a while.
pub fn close_this() {
    let handler = *HANDLER.lock().unwrap();
    if let Some(handler) = handler {
        std::thread::spawn(handler);
        std::thread::sleep(CLOSING / 2);
    }
    std::process::exit(0);
}

pub fn listen_for_close(places: &Places) {
    let Some(event) = create_event(&event_name(places, "Close")) else { return };
    std::thread::spawn(move || {
        event.wait(Duration::from_millis(INFINITE as u64));
        drop(event); // so the next copy does not find it already signalled
        close_this();
    });
}

/// A program this one started.
#[cfg(not(test))]
pub struct Started(Handle);

#[cfg(not(test))]
impl Started {
    pub fn has_ended(&mut self) -> bool {
        self.0.wait(Duration::ZERO)
    }
    pub fn end(&mut self) {
        let _ = unsafe { TerminateProcess(self.0 .0, 1) };
        self.0.wait(Duration::from_secs(5));
    }
}

/// Starts a program that outlives this one, without keeping hold of the folder this one was started in. It gets none of
/// what this one has open: with the port in the hands of an update's helper, the new version could not open it. Rust's
/// own way to start programs always hands everything on.
#[cfg(not(test))]
pub fn start(exe: &Path, args: &[&str]) -> Result<Started, String> {
    use std::os::windows::ffi::OsStrExt;

    // Versions before 0.1.3 did hand everything on. A test updates from one like that.
    #[cfg(feature = "testing")]
    let hands_on = crate::does().as_deref() == Some("hands on");
    #[cfg(not(feature = "testing"))]
    let hands_on = false;

    let folder = std::env::var_os("SystemRoot").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    let setup = STARTUPINFOW { cb: size_of::<STARTUPINFOW>() as u32, ..Default::default() };
    let mut new = PROCESS_INFORMATION::default();
    let mut line: Vec<u16> = command_line(exe, args).encode_wide().chain([0]).collect();
    unsafe {
        CreateProcessW(
            &HSTRING::from(exe),
            Some(PWSTR(line.as_mut_ptr())),
            None,
            None,
            hands_on,
            PROCESS_CREATION_FLAGS(0),
            None,
            &HSTRING::from(folder.as_path()),
            &setup,
            &mut new,
        )
    }
    .map_err(|e| format!("{} did not start: {}", exe.display(), e.message()))?;
    drop(Handle(new.hThread));
    Ok(Started(Handle(new.hProcess)))
}

/// Everything in quotes. Neither file names nor the arguments used here can have quotes in them, or end in a backslash.
fn command_line(exe: &Path, args: &[&str]) -> OsString {
    let mut line = OsString::from("\"");
    line.push(exe);
    line.push("\"");
    for arg in args {
        debug_assert!(!arg.contains('"') && !arg.ends_with('\\'), "{arg}");
        line.push(format!(" \"{arg}\""));
    }
    line
}

#[cfg(test)]
#[test]
fn puts_names_with_spaces_in_quotes() {
    let line = command_line(Path::new(r"C:\A folder\Dotdash.old.exe"), &["--finish-update", "12", "0.1.3"]);
    assert_eq!(line, r#""C:\A folder\Dotdash.old.exe" "--finish-update" "12" "0.1.3""#);
}

/// Unit tests start nothing. Their programs are text files that say what a real one would do.
#[cfg(test)]
pub use fake::*;

#[cfg(test)]
mod fake {
    use super::*;

    /// What would have been started, with which arguments.
    pub static STARTED: Mutex<Vec<(PathBuf, Vec<String>)>> = Mutex::new(Vec::new());

    pub struct Started {
        crashed: bool,
    }
    impl Started {
        pub fn has_ended(&mut self) -> bool {
            self.crashed
        }
        pub fn end(&mut self) {}
    }

    pub fn start(exe: &Path, args: &[&str]) -> Result<Started, String> {
        STARTED.lock().unwrap().push((exe.into(), args.iter().map(|arg| arg.to_string()).collect()));
        let text = std::fs::read_to_string(exe).map_err(|e| e.to_string())?;
        match text.split(' ').next() {
            Some("works") => {
                if let [crate::UPDATED, event] = args {
                    signal(&event_name(&Places::under(exe.ancestors().nth(3).unwrap()), event));
                }
                Ok(Started { crashed: false })
            }
            Some("crashes") => Ok(Started { crashed: true }),
            Some("hangs") => Ok(Started { crashed: false }),
            _ => Err("not a program".into()),
        }
    }
}
