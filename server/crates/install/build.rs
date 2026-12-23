//! Hands the version of the whole program, not of this crate, to the code.
use std::{env, fs, path::Path};

fn main() {
    let manifest = Path::new(&env::var("CARGO_MANIFEST_DIR").unwrap()).join("../../Cargo.toml");
    println!("cargo:rerun-if-changed={}", manifest.display());
    let text = fs::read_to_string(&manifest).unwrap();
    let package = text.split("[package]").nth(1).expect("no [package] in server/Cargo.toml");
    let version = package.lines().take_while(|line| !line.starts_with('[')).find_map(|line| line.strip_prefix("version = \""));
    println!("cargo:rustc-env=DOTDASH_VERSION={}", version.expect("no version in server/Cargo.toml").trim_end().trim_end_matches('"'));
}
