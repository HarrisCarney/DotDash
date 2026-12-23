//! Builds the service (../cputemp-service) and puts its bytes inside this crate, so Dotdash stays one download.
//!
//! One `cargo build` does everything, with the gnu tools and with MSVC. The service is always a release build with
//! its C runtime inside, because it has to start on a PC without Visual C++.
use std::path::{Path, PathBuf};
use std::process::Command;
use std::{env, fs};

fn main() {
    let var = |name: &str| env::var(name).unwrap_or_else(|_| panic!("cargo did not set {name}"));
    let service = Path::new(&var("CARGO_MANIFEST_DIR")).with_file_name("cputemp-service");
    let workspace = service.ancestors().nth(2).expect("the crate is in server/crates");
    let watched = [service.join("src"), service.join("modules"), service.join("Cargo.toml"), workspace.join("Cargo.toml")];
    for path in watched {
        println!("cargo::rerun-if-changed={}", path.display());
    }

    let (target, out) = (var("TARGET"), PathBuf::from(var("OUT_DIR")));
    // Its own target folder, because the main one is locked by the build that is running now. Not inside OUT_DIR:
    // that is so deep that the gnu tools hit Windows' limit of 260 characters. Cargo marks its target folder.
    let main_target = out.ancestors().find(|folder| folder.join("CACHEDIR.TAG").exists());
    let own_target = main_target.unwrap_or(&out).join("service");
    let mut flags = env::var("CARGO_ENCODED_RUSTFLAGS").unwrap_or_default();
    if !flags.is_empty() {
        flags.push('\x1f');
    }
    flags.push_str("-Ctarget-feature=+crt-static");
    let status = Command::new(var("CARGO"))
        .args(["build", "--release", "--locked", "--bin", "dotdash-cputemp", "--target", &target])
        .arg("--target-dir")
        .arg(&own_target)
        .arg("--manifest-path")
        .arg(service.join("Cargo.toml"))
        .env("CARGO_ENCODED_RUSTFLAGS", flags)
        .env("CARGO_PROFILE_RELEASE_PANIC", "abort")
        // `cargo clippy` checks through this. The service has to be compiled for real.
        .env_remove("RUSTC_WORKSPACE_WRAPPER")
        .status()
        .expect("cargo should start");
    assert!(status.success(), "the CPU temperature service did not build");

    let built = own_target.join(target).join("release/dotdash-cputemp.exe");
    fs::copy(built, out.join("service.exe")).expect("the service should have been built");
}
