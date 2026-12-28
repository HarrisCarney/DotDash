//! A stand-in for Dotdash in the tests: installs, updates and removes itself, and writes down what happens.
//! Text at the end of the file gives its version and whether it works: `DOTDASH-TRIAL version=0.2.0;does=crash;`
//! With a port number in the file "port" it opens that, as Dotdash does, and cannot run without it.
use std::net::TcpListener;
use std::os::windows::io::AsRawSocket;
use std::io::Write;
use std::path::PathBuf;
use std::time::{Duration, Instant};

fn root() -> PathBuf {
    std::env::var_os("DOTDASH_TEST_ROOT").expect("DOTDASH_TEST_ROOT").into()
}

fn note(text: String) {
    let mut log = std::fs::OpenOptions::new().append(true).create(true).open(root().join("log.txt")).unwrap();
    log.write_all(format!("{} {text}\n", install::version()).as_bytes()).unwrap();
}

/// Opens the port the way Dotdash did before 0.1.3, so that programs it starts could get it too.
fn open(port: u16) -> Option<TcpListener> {
    use windows::Win32::Foundation::{SetHandleInformation, HANDLE, HANDLE_FLAG_INHERIT};
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(2) {
        if let Ok(door) = TcpListener::bind(("127.0.0.1", port)) {
            unsafe { SetHandleInformation(HANDLE(door.as_raw_socket() as _), HANDLE_FLAG_INHERIT.0, HANDLE_FLAG_INHERIT) }.unwrap();
            return Some(door);
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    None
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let first_run = match install::begin(&args) {
        install::Next::Exit(code) => std::process::exit(code),
        install::Next::Run { first_run } => first_run,
    };
    let port = std::fs::read_to_string(root().join("port")).ok().map(|port| port.parse().unwrap());
    let door = port.map(open);
    if let Some(None) = door {
        let again = install::update::start_over();
        note(format!("port taken, starts over: {again}"));
        std::process::exit(if again { 0 } else { 4 });
    }
    let does = install::does();
    note(format!("runs first_run={first_run} startup={}", install::starts_with_windows()));
    match does.as_deref() {
        Some("crash") => std::process::exit(3),
        Some("hang") => std::thread::sleep(Duration::from_secs(20)),
        _ => {}
    }
    if root().join("start with windows").exists() {
        install::set_starts_with_windows(true).unwrap();
        note(format!("startup={}", install::starts_with_windows()));
        install::set_starts_with_windows(false).unwrap();
        note(format!("startup={}", install::starts_with_windows()));
        install::set_starts_with_windows(true).unwrap();
    }
    if root().join("ask permission").exists() {
        note(format!("permission {:?}", install::request_permission()));
    }
    install::on_close(|| {
        note("closes".into());
        std::process::exit(0);
    });
    install::update::start(|| !root().join("no updates").exists(), || root().join("busy").exists());

    let (start, mut last, mut checked) = (Instant::now(), String::new(), false);
    while start.elapsed() < Duration::from_secs(40) && !root().join("stop").exists() {
        if std::fs::remove_file(root().join("check now")).is_ok() {
            install::update::check_now();
        }
        let status = install::update::status();
        let now = format!("{:?} {}", status.state, status.available.unwrap_or_default());
        if now != last {
            note(now.trim().into());
            last = now;
        }
        // A quick check can be over between two looks at the state, so the first one that found nothing gets its own line.
        if !checked && status.state == install::update::State::Current && status.checked.is_some() {
            note("checked".into());
            checked = true;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}
