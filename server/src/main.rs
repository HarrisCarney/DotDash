//! Dotdash: a dashboard for this PC, shown in the browser of an iPad or phone on the same Wi-Fi.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod api;
mod apps;
mod audio;
mod config;
mod name;
mod tray;
mod web;
mod win;

use std::path::PathBuf;
use std::process::exit;
use std::sync::atomic::Ordering;
use std::thread;
use std::time::Duration;

use windows::core::w;
use windows::Win32::Foundation::{CloseHandle, GetLastError, ERROR_ALREADY_EXISTS};
use windows::Win32::System::Threading::CreateMutexW;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Some(code) = cputemp::handle_arguments(&args) {
        exit(code);
    }
    if args.first().is_some_and(|a| a == "--portable") {
        if let Err(problem) = portable(&args[1..]) {
            eprintln!("{problem}");
            exit(1);
        }
        return;
    }
    install::on_uninstall(|| match cputemp::turn_off() {
        Err(why) if matches!(cputemp::status(), cputemp::Status::On | cputemp::Status::Failed) => Err(why),
        done_or_news => Ok(done_or_news.err()),
    });
    match install::begin(&args) {
        install::Next::Exit(code) => exit(code),
        install::Next::Run { first_run } => {
            if let Err(problem) = run(first_run) {
                win::message_box(&format!("Dotdash could not start.\n\n{problem}"));
                exit(1);
            }
            exit(0); // Quit was chosen: the threads stop with the program
        }
    }
}

fn run(first_run: bool) -> Result<(), String> {
    // Windows frees this when the program ends, however it ends.
    let (one, already) = unsafe {
        let one = CreateMutexW(None, false, w!("Local\\Dotdash")).map_err(|e| e.message())?;
        (one, GetLastError() == ERROR_ALREADY_EXISTS)
    };
    config::load(install::data_dir())?;
    if already {
        return open_setup();
    }
    let port = config::get().port;
    let Ok(main_door) = web::open_soon(port, Duration::from_secs(5)) else {
        let _ = unsafe { CloseHandle(one) }; // or the next copy would think that this one runs
        if install::update::start_over() {
            return Ok(());
        }
        return Err(format!(
            "Another program is using port {port}. If an older Dotdash or Side Panel is still running, \
             quit it with its icon by the clock first."
        ));
    };
    // Port 80 is what browsers use when an address has no number in it.
    let plain_door = if port == 80 { None } else { web::open_soon(80, Duration::from_secs(1)).ok() };
    let _ = api::DOORS.set(api::Doors { port, plain: plain_door.is_some() });
    audio::start().map_err(|e| e.message())?;
    readings::start(api::watching);
    web::serve(main_door);
    if let Some(door) = plain_door {
        web::serve(door);
    }
    name::start();
    if first_run {
        let _ = open_setup(); // the icon by the clock opens it too
    }
    install::on_close(tray::close);
    // Last: after an update, this tells the previous version that the new one works.
    install::update::start(|| config::get().updates, api::busy);
    tray::run().map_err(|e| e.message())
}

fn open_setup() -> Result<(), String> {
    apps::open(&api::setup_address()).map_err(|_| "Windows could not open the browser".into())
}

/// For tests and development: `--portable <folder> [--lan] [--tray]`. Settings come from that folder, and nothing is
/// installed or updated. Only this PC can connect unless `--lan` is given, which makes Windows' firewall ask about it.
/// `--tray` adds the icon by the clock.
fn portable(args: &[String]) -> Result<(), String> {
    let folder = args.first().filter(|a| !a.starts_with("--")).ok_or("Usage: --portable <folder> [--lan] [--tray]")?;
    let has = |flag: &str| args.iter().any(|a| a == flag);
    let lan = has("--lan");
    api::PORTABLE.store(true, Ordering::Relaxed);
    name::use_test_name();
    config::load(PathBuf::from(folder))?;
    let port = config::get().port;
    let door = web::open(port, !lan).map_err(|e| format!("Port {port} could not be opened: {e}"))?;
    let _ = api::DOORS.set(api::Doors { port, plain: false });
    audio::start().map_err(|e| e.message())?;
    readings::start(api::watching);
    web::serve(door);
    if lan {
        name::start();
    }
    println!("Running on port {port}. Stop with Ctrl+C.");
    if has("--tray") {
        return tray::run().map_err(|e| e.message());
    }
    loop {
        thread::park();
    }
}
