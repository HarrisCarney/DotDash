//! Reads the temperature from the service.
use std::thread::sleep;
use std::time::{Duration, Instant};

use cputemp_service::{decode, finish, Message};
use windows::core::{Owned, HSTRING};
use windows::Win32::Foundation::{ERROR_PIPE_BUSY, GENERIC_READ};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, ReadFile, FILE_FLAG_OVERLAPPED, FILE_SHARE_NONE, OPEN_EXISTING, SECURITY_ANONYMOUS,
    SECURITY_SQOS_PRESENT,
};
use windows::Win32::System::IO::OVERLAPPED;

/// Normally takes well under a millisecond.
const LIMIT: Duration = Duration::from_millis(250);

pub fn read(pipe: &str) -> Option<f32> {
    let name = HSTRING::from(pipe);
    let deadline = Instant::now() + LIMIT;
    // Whoever is on the other side may not act as this user.
    let flags = FILE_FLAG_OVERLAPPED | SECURITY_SQOS_PRESENT | SECURITY_ANONYMOUS;
    let pipe = loop {
        match unsafe { CreateFileW(&name, GENERIC_READ.0, FILE_SHARE_NONE, None, OPEN_EXISTING, flags, None) } {
            Ok(pipe) => break unsafe { Owned::new(pipe) },
            // Another program is being answered.
            Err(e) if e.code() == ERROR_PIPE_BUSY.to_hresult() && Instant::now() < deadline => {
                sleep(Duration::from_millis(2));
            }
            Err(_) => return None,
        }
    };
    let mut message = Message::default();
    let mut reading = OVERLAPPED::default();
    let started = unsafe { ReadFile(*pipe, Some(&mut message), None, Some(&mut reading)) };
    let length = finish(*pipe, started, &reading, deadline.saturating_duration_since(Instant::now())).ok()?;
    (length as usize == message.len()).then(|| decode(&message))?
}

/// The service's own code with a made-up driver, as a normal program.
#[cfg(test)]
mod tests {
    use std::process::{id, Command};
    use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
    use std::sync::Arc;
    use std::thread::{spawn, JoinHandle};

    use cputemp_service::{serve, Access, Cpu, Driver, PawnIo, Register, PIPE, PIPE_ACCESS};
    use windows::core::{Error, Result, HRESULT};
    use windows::Win32::Foundation::{ERROR_ACCESS_DENIED, GENERIC_WRITE, HANDLE};
    use windows::Wdk::Storage::FileSystem::{FileAccessInformation, NtQueryInformationFile};
    use windows::Win32::Storage::FileSystem::{WriteFile, PIPE_ACCESS_OUTBOUND};
    use windows::Win32::System::IO::IO_STATUS_BLOCK;
    use windows::Win32::System::Pipes::{CreateNamedPipeW, PIPE_TYPE_BYTE, PIPE_UNLIMITED_INSTANCES};
    use windows::Win32::System::Threading::{CreateEventW, SetEvent};

    use super::*;

    /// The real rules leave out whoever runs this test, so they are only for what must fail.
    const EVERYTHING_FOR_ME: &str = "D:P(A;;FA;;;OW)";

    /// The service's real rules. An owner can always change the rules, and here that is this test instead of the
    /// system, so take that away to be like any other program.
    fn as_a_stranger() -> String {
        format!("{PIPE_ACCESS}(A;;RC;;;OW)")
    }

    #[derive(Clone, Default)]
    struct Fake {
        opened: Arc<AtomicU32>,
        reads: Arc<AtomicU32>,
        /// Degrees below 100. Zero: there is no driver.
        below: Arc<AtomicU32>,
    }

    impl Driver for Fake {
        fn read(&mut self, register: Register) -> Option<u64> {
            Some(match register {
                Register::IntelTarget => 100 << 16,
                Register::IntelPackage => {
                    self.reads.fetch_add(1, Relaxed);
                    1 << 31 | u64::from(self.below.load(Relaxed)) << 16
                }
                Register::AmdCurrent => return None,
            })
        }
    }

    struct Running {
        name: String,
        stop: Owned<HANDLE>,
        thread: Option<JoinHandle<Result<()>>>,
    }

    impl Running {
        fn new(test: &str, access: &str, fake: Fake) -> Self {
            let name = format!(r"\\.\pipe\dotdash-test-{test}-{}", id());
            let stop = unsafe { CreateEventW(None, true, false, None).unwrap() };
            let (pipe, access, raw) = (name.clone(), access.to_owned(), stop.0 as usize);
            let thread = spawn(move || {
                serve(&pipe, &access, HANDLE(raw as _), Cpu::Intel, |_| {
                    fake.opened.fetch_add(1, Relaxed);
                    (fake.below.load(Relaxed) > 0).then(|| fake.clone())
                })
            });
            sleep(Duration::from_millis(100));
            Self { name, stop: unsafe { Owned::new(stop) }, thread: Some(thread) }
        }

        fn end(mut self) -> Result<()> {
            unsafe { SetEvent(*self.stop).unwrap() };
            let start = Instant::now();
            let result = self.thread.take().unwrap().join().unwrap();
            assert!(start.elapsed() < Duration::from_secs(1));
            result
        }
    }

    fn open(name: &str, access: u32) -> Result<Owned<HANDLE>> {
        let flags = FILE_FLAG_OVERLAPPED;
        unsafe { CreateFileW(&HSTRING::from(name), access, FILE_SHARE_NONE, None, OPEN_EXISTING, flags, None).map(|h| Owned::new(h)) }
    }

    fn add_pipe(name: &str, access: Option<&Access>) -> HRESULT {
        let attributes = access.map(Access::attributes);
        let rules = attributes.as_ref().map(|a| &raw const *a);
        unsafe {
            let name = HSTRING::from(name);
            let pipe = CreateNamedPipeW(&name, PIPE_ACCESS_OUTBOUND, PIPE_TYPE_BYTE, PIPE_UNLIMITED_INSTANCES, 64, 0, 0, rules);
            let problem = Error::from_thread().code();
            if pipe.is_invalid() { problem } else { drop(Owned::new(pipe)); HRESULT(0) }
        }
    }

    #[test]
    fn from_driver_to_reader() {
        let fake = Fake::default();
        let service = Running::new("flow", EVERYTHING_FOR_ME, fake.clone());
        assert_eq!(read(&service.name), None, "no driver yet");
        fake.below.store(62, Relaxed);
        sleep(Duration::from_secs(1));
        assert_eq!(read(&service.name), Some(38.0), "found without a restart");

        // Many programs at once: everyone gets an answer, and the driver is hardly used more.
        let readers: Vec<_> = (0..8)
            .map(|_| {
                let name = service.name.clone();
                spawn(move || (0..50).filter(|_| read(&name) == Some(38.0)).count())
            })
            .collect();
        let start = Instant::now();
        let answers: usize = readers.into_iter().map(|r| r.join().unwrap()).sum();
        assert_eq!(answers, 400);
        assert!(fake.reads.load(Relaxed) <= 2 + start.elapsed().as_secs() as u32, "{} reads", fake.reads.load(Relaxed));
        assert_eq!(fake.opened.load(Relaxed), 2);

        // Nobody asks, so the driver is let go. It comes back with the next question. The copies of `fake`: this one,
        // the one the service opens from, and the open one.
        let copies = || Arc::strong_count(&fake.reads);
        assert_eq!(copies(), 3);
        sleep(Duration::from_millis(3_500));
        assert_eq!(copies(), 2);
        assert_eq!(read(&service.name), Some(38.0));
        service.end().unwrap();
        assert_eq!(copies(), 1, "nothing left open");
    }

    #[test]
    fn nobody_can_hold_it_up() {
        let fake = Fake::default();
        fake.below.store(50, Relaxed);
        let service = Running::new("slow", EVERYTHING_FOR_ME, fake);
        // They connect, never read, and stay. Some leave at once.
        let silent: Vec<_> = (0..40)
            .filter_map(|i| {
                sleep(Duration::from_millis(3));
                let pipe = open(&service.name, GENERIC_READ.0).ok();
                if i % 2 == 0 { pipe } else { None }
            })
            .collect();
        assert!(silent.len() >= 15);
        let start = Instant::now();
        assert_eq!(read(&service.name), Some(50.0));
        assert!(start.elapsed() < Duration::from_millis(100));
        service.end().unwrap();
    }

    #[test]
    fn a_silent_service_does_not_hold_up_dotdash() {
        let name = format!(r"\\.\pipe\dotdash-test-silent-{}", id());
        let access = Access::new(EVERYTHING_FOR_ME).unwrap();
        let _pipe = unsafe {
            let rules = access.attributes();
            let name = HSTRING::from(&name);
            Owned::new(CreateNamedPipeW(&name, PIPE_ACCESS_OUTBOUND, PIPE_TYPE_BYTE, 1, 64, 0, 0, Some(&rules)))
        };
        // First connected but unanswered, then without a free pipe.
        for _ in 0..2 {
            let start = Instant::now();
            assert_eq!(read(&name), None);
            assert!(start.elapsed() < LIMIT + Duration::from_millis(150), "{:?}", start.elapsed());
        }
        assert_eq!(read(r"\\.\pipe\dotdash-test-none"), None);
    }

    #[test]
    fn others_may_only_read() {
        let fake = Fake::default();
        fake.below.store(60, Relaxed);
        let mut service = Running::new("rules", &as_a_stranger(), fake);
        let denied = ERROR_ACCESS_DENIED.to_hresult();
        // Sending, changing the rules, and taking it over.
        for wrong in [GENERIC_WRITE.0, (GENERIC_READ | GENERIC_WRITE).0, 0x2, 0x40000, 0x80000] {
            assert_eq!(open(&service.name, wrong).err().map(|e| e.code()), Some(denied), "{wrong:#x}");
        }
        assert_eq!(add_pipe(&service.name, None), denied, "a second pipe of that name");

        let groups = Command::new("whoami").args(["/groups", "/fo", "csv"]).output().unwrap().stdout;
        if String::from_utf8_lossy(&groups).contains("\"S-1-5-4\"") {
            assert!(open(&service.name, GENERIC_READ.0).is_ok(), "someone signed in at this PC may read");
            // The service adds its next pipe now. Under these rules only the system may, and this is not the system.
            let ended = service.thread.take().unwrap().join().unwrap();
            assert_eq!(ended.unwrap_err().code(), denied);
        }
    }

    /// Windows gives everyone who opens a pipe the right to add one of that name (4), whatever the rules say. It is
    /// worth nothing on that handle: neither sending nor adding a pipe works.
    #[test]
    fn a_right_windows_always_gives() {
        // Checked first: once someone connects, a service that is not the system ends (see above).
        let service = Running::new("extra", &as_a_stranger(), Fake::default());
        assert_eq!(add_pipe(&service.name, None), ERROR_ACCESS_DENIED.to_hresult());
        if let Ok(pipe) = open(&service.name, 0x4) {
            let mut sending = OVERLAPPED::default();
            let started = unsafe { WriteFile(*pipe, Some(b"hello"), None, Some(&mut sending)) };
            let sent = finish(*pipe, started, &sending, LIMIT);
            assert_eq!(sent.unwrap_err().code(), ERROR_ACCESS_DENIED.to_hresult());
            let mut granted = 0u32;
            let mut status = IO_STATUS_BLOCK::default();
            let asked = unsafe {
                NtQueryInformationFile(*pipe, &mut status, (&raw mut granted).cast(), 4, FileAccessInformation)
            };
            assert!(asked.is_ok());
            assert_eq!(granted & !0x100084, 0, "granted {granted:#x}, more than that, waiting and looking at attributes");
        }
    }

    #[test]
    fn nobody_can_pose_as_the_service() {
        if unsafe { windows::Win32::UI::Shell::IsUserAnAdmin() }.as_bool() {
            return;
        }
        assert_eq!(add_pipe(PIPE, None), ERROR_ACCESS_DENIED.to_hresult());
    }

    /// Without PawnIO, or without administrator rights, there is simply no driver.
    #[test]
    fn the_real_driver_is_out_of_reach() {
        if !unsafe { windows::Win32::UI::Shell::IsUserAnAdmin() }.as_bool() {
            assert!(PawnIo::open(Cpu::Intel).is_none());
        }
    }
}
