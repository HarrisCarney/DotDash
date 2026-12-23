//! `sign new-key <private key file> <public key file>`: makes the release key.
//! `sign release <version> <exe> <public key file>`: writes `<exe>.sig`, with the private key in DOTDASH_RELEASE_KEY.
use std::io::Write;
use std::{env, fs, process::ExitCode};

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let done = match args[..] {
        ["new-key", private, public] => new_key(private, public),
        ["release", version, exe, public] => release(version, exe, public),
        _ => Err("Use: sign new-key <private key file> <public key file>\n     sign release <version> <exe> <public key file>".into()),
    };
    match done {
        Ok(text) => {
            println!("{text}");
            ExitCode::SUCCESS
        }
        Err(text) => {
            eprintln!("{text}");
            ExitCode::FAILURE
        }
    }
}

fn new_key(private_file: &str, public_file: &str) -> Result<String, String> {
    if fs::read_to_string(public_file).is_ok_and(|text| !text.trim().is_empty()) {
        return Err(format!("{public_file} already holds a key, so no key was made. Every installed Dotdash only trusts that one."));
    }
    let mut private = [0; 32];
    getrandom::fill(&mut private).map_err(|e| format!("Windows gave no random numbers: {e}"))?;
    // Never over an existing file: losing the old key means no installed Dotdash can be updated any more.
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(private_file)
        .map_err(|e| format!("{private_file} could not be created, so no key was made: {e}"))?;
    writeln!(file, "{}", sign::to_hex(&private)).map_err(|e| format!("{private_file}: {e}"))?;
    fs::write(public_file, sign::to_hex(&sign::public_of(&private)) + "\n").map_err(|e| format!("{public_file}: {e}"))?;
    Ok(format!(
        "Private key: {private_file}. Keep it secret, and keep a copy somewhere safe.\nPublic key: {public_file}. This one belongs in the repository."
    ))
}

fn release(version: &str, exe: &str, public_file: &str) -> Result<String, String> {
    let secret = env::var("DOTDASH_RELEASE_KEY").unwrap_or_default();
    let private = sign::from_hex(&secret).ok_or("DOTDASH_RELEASE_KEY is not a private key made by `sign new-key`")?;
    let public = fs::read_to_string(public_file).map_err(|e| format!("{public_file}: {e}"))?;
    let public = sign::from_hex(&public).ok_or(format!("{public_file} holds no public key yet"))?;
    let file = fs::read(exe).map_err(|e| format!("{exe}: {e}"))?;
    let signature = sign::sign(&private, version, &file);
    // The same check every installed Dotdash will make.
    if !sign::verify(&public, version, &file, &signature) {
        return Err(format!("The private key does not belong to {public_file}, so every Dotdash would refuse this release"));
    }
    fs::write(format!("{exe}.sig"), sign::to_hex(&signature) + "\n").map_err(|e| e.to_string())?;
    Ok(format!("{exe}.sig written for version {version}"))
}
