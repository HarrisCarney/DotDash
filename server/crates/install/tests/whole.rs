//! The whole way: a download is run, installs itself, updates itself from a made-up GitHub, and is removed again.
//! Every folder, and the registry, is inside a folder of the test's own.
//!
//! `cargo test -p install --features testing --test whole`, meant for GitHub's machines. Microsoft Defender takes these
//! programs for malware ("Bearfoos.A!ml", a guess by its machine learning): unsigned programs that copy, replace and
//! remove themselves. Do not turn Defender off or make exceptions for them on a PC somebody uses; the same steps are
//! tested without real programs in src/update.rs.
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};
use std::{fs, thread};

#[path = "../fake_github.rs"]
mod fake_github;
use fake_github::{FakeGitHub, PRIVATE};

/// One made-up PC with its own made-up GitHub.
struct Pc {
    root: PathBuf,
    github: FakeGitHub,
}

/// The trial program as some version. `does` is "work", "crash", "hang" or "hands on" (its open port, to what it starts).
fn program(version: &str, does: &str) -> Vec<u8> {
    let mut file = fs::read(env!("CARGO_BIN_EXE_trial")).unwrap();
    file.extend_from_slice(format!("DOTDASH-TRIAL version={version};does={does};").as_bytes());
    file
}

impl Pc {
    fn new() -> Pc {
        static COUNT: AtomicUsize = AtomicUsize::new(0);
        // A space, an ampersand, a percent sign and an accent, as in real folder names.
        let name = format!("dotdash test & 100% é {} {}", std::process::id(), COUNT.fetch_add(1, Ordering::Relaxed));
        let root = std::env::temp_dir().join(name);
        fs::create_dir_all(root.join("Downloads")).unwrap();
        fs::create_dir_all(root.join("Startup")).unwrap();
        Pc { root, github: FakeGitHub::start() }
    }

    fn path(&self, name: &str) -> PathBuf {
        self.root.join(name)
    }
    fn installed(&self, name: &str) -> PathBuf {
        self.root.join("Programs/Dotdash").join(name)
    }

    fn command(&self, exe: &Path) -> Command {
        let mut command = Command::new(exe);
        command
            .env("DOTDASH_TEST_ROOT", &self.root)
            .env("DOTDASH_TEST_SERVER", &self.github.address)
            .env("DOTDASH_TEST_KEY", sign::to_hex(&sign::public_of(&PRIVATE)))
            .env_remove("DOTDASH_TEST_ANSWER")
            .env_remove("DOTDASH_TEST_ADMINISTRATOR");
        command
    }

    /// Runs a download by double-clicking it, so to speak. Returns what it said.
    fn run_download(&self, version: &str, does: &str) -> String {
        let exe = self.path("Downloads").join(format!("Dotdash {version}.exe"));
        fs::write(&exe, program(version, does)).unwrap();
        // The mark Windows puts on downloads.
        fs::write(format!("{}:Zone.Identifier", exe.display()), "[ZoneTransfer]\r\nZoneId=3\r\n").unwrap();
        self.said(self.command(&exe)).1
    }

    /// Runs something to its end, and gives its exit code and what it said. Not through a pipe: the copy it starts
    /// would hold on to that, and the test would wait for it.
    fn said(&self, mut command: Command) -> (Option<i32>, String) {
        let file = self.path("said.txt");
        let code = command.stdout(fs::File::create(&file).unwrap()).status().unwrap().code();
        (code, fs::read_to_string(&file).unwrap())
    }

    fn publish_real(&self, version: &str, does: &str) {
        self.github.publish_real(version, program(version, does));
    }

    fn log(&self) -> String {
        fs::read_to_string(self.path("log.txt")).unwrap_or_default()
    }
    fn wait_for(&self, line: &str) {
        self.wait(line, || self.log().lines().any(|l| l == line));
    }
    fn wait(&self, what: &str, done: impl Fn() -> bool) {
        let start = Instant::now();
        while !done() {
            assert!(start.elapsed() < Duration::from_secs(30), "waited for: {what}\nlog:\n{}", self.log());
            thread::sleep(Duration::from_millis(30));
        }
    }
    fn is_version(&self, name: &str, version: &str, does: &str) -> bool {
        fs::read(self.installed(name)).is_ok_and(|file| file == program(version, does))
    }
}

impl Drop for Pc {
    fn drop(&mut self) {
        let _ = fs::write(self.path("stop"), "");
        // The programs notice the file and end by themselves.
        for _ in 0..100 {
            thread::sleep(Duration::from_millis(100));
            if fs::remove_dir_all(&self.root).is_ok() || !self.root.exists() {
                return;
            }
            let _ = fs::create_dir_all(&self.root).and_then(|_| fs::write(self.path("stop"), ""));
        }
        eprintln!("left behind: {}", self.root.display());
    }
}

#[test]
fn installs_imports_and_is_removed() {
    let pc = Pc::new();
    // The version before this one, with a made-up key, in a folder with a space.
    let old = pc.path("Side Panel").join("app");
    fs::create_dir_all(&old).unwrap();
    fs::write(old.join("config.json"), r#"{"port":8765,"key":"made-up-key-for-a-test","apps":[]}"#).unwrap();
    let make = format!(
        "$l = (New-Object -ComObject WScript.Shell).CreateShortcut($env:LINK); $l.TargetPath = \"$env:SystemRoot\\System32\\WindowsPowerShell\\v1.0\\powershell.exe\"; $l.Arguments = '-NoProfile -ExecutionPolicy Bypass -WindowStyle Hidden -File \"{}\" -Quiet'; $l.Save()",
        old.join("start.ps1").display()
    );
    let link = pc.path("Startup").join("Side Panel.lnk");
    assert!(Command::new("powershell").args(["-NoProfile", "-Command", &make]).env("LINK", &link).status().unwrap().success());
    assert!(link.exists());

    assert_eq!(pc.run_download("0.1.0", "work"), "");
    pc.wait_for("0.1.0 runs first_run=true startup=true");
    assert!(pc.is_version("Dotdash.exe", "0.1.0", "work"));
    assert!(fs::read(format!("{}:Zone.Identifier", pc.installed("Dotdash.exe").display())).is_err(), "still marked as a download");
    assert!(pc.path("Start Menu/Dotdash.lnk").exists());
    assert!(pc.path("Startup/Dotdash.lnk").exists() && !link.exists());
    assert!(fs::read_to_string(pc.path("AppData/Dotdash/config.json")).unwrap().contains("made-up-key-for-a-test"));
    assert!(old.join("config.json").exists(), "the old version must keep working");

    // Settings are never overwritten by a second run, and a running copy closes for a newer download.
    fs::write(pc.path("AppData/Dotdash/config.json"), r#"{"key":"newer"}"#).unwrap();
    assert_eq!(pc.run_download("0.2.0", "work"), "");
    pc.wait_for("0.1.0 closes");
    pc.wait_for("0.2.0 runs first_run=true startup=true");
    assert!(pc.is_version("Dotdash.exe", "0.2.0", "work") && pc.is_version("Dotdash.old.exe", "0.1.0", "work"));
    assert_eq!(fs::read_to_string(pc.path("AppData/Dotdash/config.json")).unwrap(), r#"{"key":"newer"}"#);

    // An older download only starts what is there.
    assert_eq!(pc.run_download("0.1.5", "work"), "");
    assert!(pc.is_version("Dotdash.exe", "0.2.0", "work"));

    // Removing: first a change of mind, then keeping the settings.
    let remove = |answer: &str| {
        let mut command = pc.command(&pc.installed("Dotdash.exe"));
        command.arg("--uninstall").env("DOTDASH_TEST_ANSWER", answer);
        pc.said(command)
    };
    assert_eq!(remove("cancel").0, Some(1));
    assert!(pc.installed("Dotdash.exe").exists());
    let (code, said) = remove("yes");
    assert_eq!(code, Some(0), "{said}");
    assert!(said.contains("Dotdash has been removed.") && !said.contains("could not"), "{said}");
    pc.wait("the program folder to go", || !pc.path("Programs/Dotdash").exists());
    assert!(!pc.path("Start Menu/Dotdash.lnk").exists() && !pc.path("Startup/Dotdash.lnk").exists());
    assert!(pc.path("AppData/Dotdash/config.json").exists());

    // Again, without keeping them. This time a permission was given, and taking it away is declined, then approved.
    fs::write(pc.path("ask permission"), "").unwrap();
    assert_eq!(pc.run_download("0.3.0", "work"), "");
    pc.wait("a refused permission", || pc.log().contains("0.3.0 permission Err(\"You chose No"));
    fs::write(pc.path("AppData/Dotdash/permission.json"), r#"{"group":true}"#).unwrap();
    let (code, said) = remove("no");
    assert_eq!(code, Some(0), "{said}");
    assert!(said.contains("ADMINISTRATOR: --revoke-permission S-1-") && said.contains("are still there"), "{said}");
    pc.wait("the program folder to go", || !pc.path("Programs/Dotdash").exists());
    assert!(!pc.path("AppData/Dotdash").exists());
}

#[test]
fn starts_with_windows_when_asked() {
    let pc = Pc::new();
    fs::write(pc.path("start with windows"), "").unwrap();
    pc.run_download("0.1.0", "work");
    pc.wait_for("0.1.0 startup=false");
    let log = pc.log();
    assert!(log.contains("0.1.0 runs first_run=true startup=false") && log.contains("0.1.0 startup=true"), "{log}");
    // The shortcut starts it without the setup page.
    pc.wait("the shortcut", || pc.path("Startup/Dotdash.lnk").exists());
    let link = fs::read(pc.path("Startup/Dotdash.lnk")).unwrap();
    let quiet: Vec<u8> = "--quiet".encode_utf16().flat_map(u16::to_le_bytes).collect();
    assert!(link.windows(quiet.len()).any(|part| part == quiet));
    let mut copy = pc.command(&pc.installed("Dotdash.exe")).arg("--quiet").spawn().unwrap();
    pc.wait_for("0.1.0 runs first_run=false startup=true");
    fs::write(pc.path("stop"), "").unwrap();
    copy.wait().unwrap();
}

#[test]
fn a_portable_copy_installs_nothing() {
    let pc = Pc::new();
    pc.publish_real("0.2.0", "work");
    let exe = pc.path("Downloads").join("Dotdash.exe");
    fs::write(&exe, program("0.1.0", "work")).unwrap();
    let mut copy = pc.command(&exe).arg("--portable").spawn().unwrap();
    pc.wait_for("0.1.0 Unavailable");
    thread::sleep(Duration::from_millis(600));
    assert!(!pc.path("Programs").exists() && !pc.path("AppData").exists() && !pc.path("registry.dat").exists());
    assert_eq!(pc.log(), "0.1.0 runs first_run=true startup=false\n0.1.0 Unavailable\n");
    fs::write(pc.path("stop"), "").unwrap();
    copy.wait().unwrap();
}

#[test]
fn updates_once_the_game_is_over() {
    let pc = Pc::new();
    fs::write(pc.path("busy"), "").unwrap();
    pc.publish_real("0.10.0", "work");
    pc.run_download("0.9.0", "work");
    pc.wait_for("0.9.0 Ready 0.10.0");
    thread::sleep(Duration::from_millis(500));
    assert!(pc.is_version("Dotdash.exe", "0.9.0", "work"), "it must wait for the game");
    fs::remove_file(pc.path("busy")).unwrap();
    pc.wait_for("0.10.0 runs first_run=false startup=false");
    pc.wait_for("0.10.0 Current");
    assert!(pc.is_version("Dotdash.exe", "0.10.0", "work") && pc.is_version("Dotdash.old.exe", "0.9.0", "work"));
    // Once the new one has said it is well, nothing goes back.
    thread::sleep(Duration::from_secs(6));
    assert!(pc.is_version("Dotdash.exe", "0.10.0", "work"));
    assert_eq!(pc.log().matches("runs").count(), 2, "{}", pc.log());
    // The next update replaces the kept version.
    pc.publish_real("0.11.0", "work");
    fs::write(pc.path("check now"), "").unwrap();
    pc.wait_for("0.11.0 Current");
    assert!(pc.is_version("Dotdash.old.exe", "0.10.0", "work"));
}

/// Updates a version that has a port open. Gives back the log.
fn update_with_a_port(does: &str) -> String {
    let pc = Pc::new();
    let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    fs::write(pc.path("port"), port.to_string()).unwrap();
    pc.publish_real("0.2.0", "work");
    pc.run_download("0.1.0", does);
    pc.wait_for("0.2.0 checked");
    // Longer than the previous version waits before it would go back.
    thread::sleep(Duration::from_secs(6));
    assert!(pc.is_version("Dotdash.exe", "0.2.0", "work"), "{}", pc.log());
    assert_eq!(pc.log().matches("0.1.0 runs").count(), 1, "{}", pc.log());
    assert!(std::net::TcpListener::bind(("127.0.0.1", port)).is_err(), "the new version has the port");
    pc.log()
}

#[test]
fn updates_with_its_port_open() {
    let log = update_with_a_port("work");
    assert!(!log.contains("port taken"), "{log}");
}

/// As versions before 0.1.3 are, on the PCs that have them.
#[test]
fn updates_a_version_that_hands_its_port_on() {
    let log = update_with_a_port("hands on");
    assert!(log.contains("0.2.0 port taken, starts over: true"), "{log}");
    assert_eq!(log.matches("0.2.0 runs first_run=false").count(), 1, "{log}");
}

#[test]
fn does_not_update_by_itself_when_that_is_off() {
    let pc = Pc::new();
    fs::write(pc.path("no updates"), "").unwrap();
    pc.publish_real("0.2.0", "work");
    pc.run_download("0.1.0", "work");
    pc.wait_for("0.1.0 Current");
    thread::sleep(Duration::from_secs(1));
    assert!(!pc.log().contains("Checking"), "{}", pc.log());
    fs::write(pc.path("check now"), "").unwrap();
    pc.wait_for("0.2.0 Current");
}

/// Offers an update that must be refused, and checks that nothing changed.
fn must_refuse(offer: impl Fn(&Pc)) {
    let pc = Pc::new();
    offer(&pc);
    pc.run_download("0.5.0", "work");
    pc.wait("a check", || pc.log().contains("Failed") || pc.log().contains("0.5.0 checked"));
    thread::sleep(Duration::from_millis(500));
    assert!(pc.is_version("Dotdash.exe", "0.5.0", "work") && !pc.installed("Dotdash.new.exe").exists());
    assert_eq!(pc.log().matches("runs").count(), 1, "{}", pc.log());
}

#[test]
fn refuses_a_wrong_signature() {
    must_refuse(|pc| {
        let file = program("0.6.0", "work");
        let signature = sign::sign(&[1; 32], "0.6.0", &file);
        pc.github.publish("0.6.0", file, signature);
    });
}

#[test]
fn refuses_a_changed_program() {
    must_refuse(|pc| {
        let signature = sign::sign(&PRIVATE, "0.6.0", &program("0.6.0", "work"));
        pc.github.publish("0.6.0", program("0.6.0", "crash"), signature);
    });
}

#[test]
fn refuses_an_old_release_offered_as_a_new_one() {
    must_refuse(|pc| {
        let old = program("0.4.0", "work");
        let signature = sign::sign(&PRIVATE, "0.4.0", &old); // a real signature, for what it really is
        pc.github.publish("0.6.0", old, signature);
    });
}

#[test]
fn never_goes_down() {
    must_refuse(|pc| pc.publish_real("0.4.9", "work"));
    must_refuse(|pc| pc.publish_real("0.5.0", "work"));
}

#[test]
fn refuses_half_a_download() {
    must_refuse(|pc| {
        pc.publish_real("0.6.0", "work");
        pc.github.cut_short();
    });
}

#[test]
fn copes_without_releases_or_with_nonsense() {
    must_refuse(|_| {}); // 404
    must_refuse(|pc| pc.github.put("/latest", "<html>"));
    must_refuse(|pc| pc.github.publish("9.9.9/../../evil", vec![], [0; 64]));
}

/// The new version runs but never gets going, so the previous one comes back and stays.
fn must_go_back(does: &str) {
    let pc = Pc::new();
    pc.publish_real("0.2.0", does);
    pc.run_download("0.1.0", "work");
    pc.wait_for("0.2.0 runs first_run=false startup=false");
    pc.wait("the previous version", || pc.log().matches("0.1.0 runs").count() == 2);
    pc.wait("the check after that", || pc.log().ends_with("Failed 0.2.0\n"));
    assert!(pc.is_version("Dotdash.exe", "0.1.0", "work"));
    // Not tried again, not even when asked.
    fs::write(pc.path("check now"), "").unwrap();
    pc.wait("a second check", || pc.log().matches("Failed").count() == 2);
    assert_eq!(pc.log().matches("0.2.0 runs").count(), 1, "{}", pc.log());
    // A later version is.
    pc.publish_real("0.3.0", "work");
    fs::write(pc.path("check now"), "").unwrap();
    pc.wait_for("0.3.0 Current");
}

#[test]
fn goes_back_when_the_new_version_crashes() {
    must_go_back("crash");
}

#[test]
fn goes_back_when_the_new_version_hangs() {
    must_go_back("hang");
}

#[test]
fn goes_back_when_the_new_version_is_no_program() {
    let pc = Pc::new();
    let file = b"This is not a program".to_vec();
    let signature = sign::sign(&PRIVATE, "0.2.0", &file);
    pc.github.publish("0.2.0", file, signature);
    pc.run_download("0.1.0", "work");
    pc.wait("the previous version", || pc.log().matches("0.1.0 runs").count() == 2);
    assert!(pc.is_version("Dotdash.exe", "0.1.0", "work"));
}
