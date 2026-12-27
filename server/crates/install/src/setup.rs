//! Copying Dotdash to its place, and taking it away again.
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

use crate::places::{same_file, Places};
use crate::version::{version, Version};
use crate::{dialog, here, permission, process, registry, shortcut, QUIET, UNINSTALL};

/// Runs when this program was started from anywhere but its own place, such as the Downloads folder.
pub fn install(places: &Places) -> Result<(), String> {
    let this = std::env::current_exe().map_err(|e| e.to_string())?;
    let bytes = fs::read(&this).map_err(|e| e.to_string())?;
    put(places, &bytes)?;
    take_over_old_version(places)?;
    process::start(&places.exe(), &[]).map(drop)
}

/// Makes these bytes the installed program, unless what is there is the same or newer.
fn put(places: &Places, bytes: &[u8]) -> Result<(), String> {
    let installed = places.exe().is_file().then(|| registry::get_text(registry::UNINSTALL, "DisplayVersion")).flatten();
    let newer_there = installed.as_deref().and_then(Version::parse) > Version::parse(version());
    let same_there = || fs::read(places.exe()).is_ok_and(|there| there == bytes);

    if !newer_there && !same_there() {
        process::close_running(places)?;
        fs::create_dir_all(&places.program).map_err(|e| format!("{}: {e}", places.program.display()))?;
        // Written anew rather than copied, and only renamed once complete, so a half-written program never runs.
        fs::write(places.new_exe(), bytes).map_err(|e| format!("{}: {e}", places.new_exe().display()))?;
        if places.exe().exists() {
            swap(places)?;
        } else {
            rename(&places.new_exe(), &places.exe())?;
        }
        shortcut::write(&places.start_menu_shortcut(), &places.exe(), "")?;
        list_in_settings(places, bytes.len())?;
    }
    Ok(())
}

/// Puts the new exe in place and keeps the present one as the old one. A running program can be renamed, not replaced.
pub fn swap(places: &Places) -> Result<(), String> {
    let _ = fs::remove_file(places.old_exe());
    rename(&places.exe(), &places.old_exe())?;
    rename(&places.new_exe(), &places.exe()).inspect_err(|_| {
        let _ = rename(&places.old_exe(), &places.exe());
    })
}

/// Virus scanners hold on to new programs for a moment, so try for a while.
pub fn rename(from: &Path, to: &Path) -> Result<(), String> {
    let mut done = fs::rename(from, to);
    for _ in 0..20 {
        if done.is_ok() {
            break;
        }
        std::thread::sleep(Duration::from_millis(150));
        done = fs::rename(from, to);
    }
    done.map_err(|e| format!("{} could not be moved to {}: {e}", from.display(), to.display()))
}

/// Each start of the installed copy: clears what an update left behind and corrects the version in Settings > Apps.
pub fn tidy(places: &Places) {
    let _ = fs::remove_file(places.bad_exe());
    if registry::get_text(registry::UNINSTALL, "DisplayVersion").as_deref() != Some(version()) {
        let size = fs::metadata(places.exe()).map_or(0, |file| file.len() as usize);
        let _ = list_in_settings(places, size);
    }
}

/// The entry in Settings > Apps.
fn list_in_settings(places: &Places, size: usize) -> Result<(), String> {
    let exe = places.exe().display().to_string();
    let text = |name, value: &str| registry::set_text(registry::UNINSTALL, name, value);
    text("DisplayName", "Dotdash")?;
    text("DisplayVersion", version())?;
    text("DisplayIcon", &exe)?;
    text("Publisher", "Dotdash")?;
    text("InstallLocation", &places.program.display().to_string())?;
    text("UninstallString", &format!("\"{exe}\" {UNINSTALL}"))?;
    text("QuietUninstallString", &format!("\"{exe}\" {UNINSTALL} {QUIET}"))?;
    if let Some(repository) = crate::update::REPOSITORY {
        text("URLInfoAbout", &format!("https://github.com/{repository}"))?;
    }
    registry::set_number(registry::UNINSTALL, "EstimatedSize", (size / 1024) as u32)?;
    registry::set_number(registry::UNINSTALL, "NoModify", 1)?;
    registry::set_number(registry::UNINSTALL, "NoRepair", 1)
}

/// The version before this one was a folder with app\start.ps1, started by a shortcut. Its settings hold the key the
/// iPad knows, so they come along, and its shortcut makes way for one to this program.
fn take_over_old_version(places: &Places) -> Result<(), String> {
    for name in ["Dotdash.lnk", "Side Panel.lnk"] {
        let link = places.startup.join(name);
        let Some(app) = shortcut::read(&link).and_then(|(_, arguments)| old_app_folder(&arguments)) else { continue };
        let settings = places.data.join("config.json");
        if !settings.exists() {
            if let Some(bytes) = old_settings(&app.join("config.json")) {
                fs::create_dir_all(&places.data).map_err(|e| e.to_string())?;
                fs::write(&settings, bytes).map_err(|e| format!("{}: {e}", settings.display()))?;
            }
        }
        write_startup_shortcut(places)?;
        if !same_file(&link, &places.startup_shortcut()) {
            fs::remove_file(&link).map_err(|e| format!("{}: {e}", link.display()))?;
        }
    }
    Ok(())
}

/// The folder of the `start.ps1` in `... -File "C:\...\app\start.ps1" -Quiet`.
fn old_app_folder(arguments: &str) -> Option<PathBuf> {
    let (_, rest) = arguments.split_once("-File \"")?;
    let script = Path::new(rest.split_once('"')?.0);
    (script.file_name()? == "start.ps1").then(|| script.parent().map(Path::to_path_buf)).flatten()
}

fn old_settings(file: &Path) -> Option<Vec<u8>> {
    let small = fs::metadata(file).ok()?.len() < 1_000_000;
    let bytes = small.then(|| fs::read(file).ok()).flatten()?;
    let settings: serde_json::Value = serde_json::from_slice(bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&bytes)).ok()?;
    settings.get("key")?.as_str()?;
    serde_json::to_vec(&settings).ok()
}

// ---------- starting with Windows ----------

fn write_startup_shortcut(places: &Places) -> Result<(), String> {
    shortcut::write(&places.startup_shortcut(), &places.exe(), QUIET)
}

pub fn starts_with_windows() -> bool {
    here().places.as_ref().is_some_and(starts)
}

fn starts(places: &Places) -> bool {
    !turned_off_in_task_manager() && shortcut::read(&places.startup_shortcut()).is_some_and(|(target, _)| same_file(&target, &places.exe()))
}

/// Task Manager can turn a shortcut off without removing it: an odd first byte means off.
fn turned_off_in_task_manager() -> bool {
    registry::get_bytes(registry::STARTUP_APPROVED, "Dotdash.lnk").is_some_and(|state| state.first().is_some_and(|byte| byte & 1 == 1))
}

pub fn set_starts_with_windows(on: bool) -> Result<(), String> {
    let Some(places) = &here().places else { return Err("A portable copy cannot start with Windows".into()) };
    set_starts(places, on)
}

fn set_starts(places: &Places, on: bool) -> Result<(), String> {
    if !on {
        return remove(&places.startup_shortcut());
    }
    write_startup_shortcut(places)?;
    // That choice was made in Windows, so it is changed there, not behind the person's back.
    if turned_off_in_task_manager() {
        return Err("Dotdash is turned off in Task Manager. Turn it on there, under Startup apps.".into());
    }
    Ok(())
}

fn remove(file: &Path) -> Result<(), String> {
    match fs::remove_file(file) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(format!("{}: {e}", file.display())),
        _ => Ok(()),
    }
}

// ---------- removing ----------

/// `Err` when something is still there, and `Ok` with words when it is gone but there is something to tell.
type AlsoRemove = fn() -> Result<Option<String>, String>;
static ALSO: Mutex<Option<AlsoRemove>> = Mutex::new(None);

/// What else to remove, while the program is still there to do it. Call it before `begin`.
pub fn on_uninstall(work: AlsoRemove) {
    *ALSO.lock().unwrap() = Some(work);
}

/// Settings > Apps > Uninstall. Windows has already asked whether to remove Dotdash.
pub fn uninstall(places: &Places, quiet: bool) -> i32 {
    let keep = if quiet {
        true
    } else {
        let question = "Keep your settings?\n\nYes: your apps and paired devices are still there if you install Dotdash again.\nNo: everything is removed.";
        match dialog::ask(question) {
            Some(keep) => keep,
            None => return 1,
        }
    };
    // Before anything else goes: without Dotdash, nothing could remove this later.
    let also = *ALSO.lock().unwrap();
    let news = match also.map_or(Ok(None), |work| work()) {
        Ok(news) => news,
        Err(_) if quiet => return 1,
        Err(why) => match dialog::ask(&format!("{why}\n\nA part of Dotdash is still on this PC. Remove the rest anyway?")) {
            Some(true) => None,
            _ => return 1,
        },
    };
    if let Err(why) = process::close_running(places) {
        if !quiet {
            dialog::say(&why);
        }
        return 1;
    }
    // These need the administrator prompt again, so only when there is something to undo and someone to answer.
    let undone = quiet || permission::undo(places);

    let mut problems = Vec::new();
    problems.extend(remove(&places.startup_shortcut()).err());
    problems.extend(remove(&places.start_menu_shortcut()).err());
    registry::remove_value(registry::STARTUP_APPROVED, "Dotdash.lnk");
    for file in ["update.json", "permission.json"] {
        problems.extend(remove(&places.data.join(file)).err());
    }
    if !keep && places.data.ends_with("Dotdash") && places.data.exists() {
        problems.extend(fs::remove_dir_all(&places.data).err().map(|e| format!("{}: {e}", places.data.display())));
    }
    for file in [places.old_exe(), places.new_exe(), places.bad_exe()] {
        problems.extend(remove(&file).err());
    }
    problems.extend(registry::remove_key(registry::UNINSTALL).err());
    problems.extend(remove_this_program(places).err());

    if !quiet {
        let mut text = String::from("Dotdash has been removed.");
        if let Some(news) = news {
            text += &format!("\n\n{news}");
        }
        if !undone {
            text += "\n\nThe firewall rule and the permission to count frames are still there, because the administrator prompt was not approved.";
        }
        if !problems.is_empty() {
            text += &format!("\n\nThis could not be removed:\n{}", problems.join("\n"));
        }
        dialog::say(&text);
    }
    if problems.is_empty() { 0 } else { 1 }
}

/// A running program cannot delete its own file, but it can move it. So the file goes to the temporary files, which
/// Windows clears by itself, and the folder goes for good.
fn remove_this_program(places: &Places) -> Result<(), String> {
    if places.exe().exists() {
        let name = format!("Dotdash, removed {}.exe", std::process::id());
        fs::rename(places.exe(), places.temporary.join(name)).map_err(|e| format!("{}: {e}", places.exe().display()))?;
    }
    // Windows does not remove a folder that a program is working in.
    let _ = std::env::set_current_dir(std::env::temp_dir());
    // Only when empty: anything else in there is not ours.
    fs::remove_dir(&places.program).map_err(|e| format!("{}: {e}", places.program.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Text files stand in for the programs. The registry is a file of the test's own.
    #[test]
    fn installs_imports_and_is_removed() {
        let root = std::env::temp_dir().join(format!("dotdash setup {}", std::process::id()));
        let places = Places::under(&root);
        let old = root.join("Side Panel").join("app");
        fs::create_dir_all(&old).unwrap();
        fs::write(old.join("config.json"), "\u{feff}{\"port\":8765,\"key\":\"made-up\",\"apps\":[]}").unwrap();
        let powershell = Path::new(r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe");
        let link = places.startup.join("Side Panel.lnk");
        shortcut::write(&link, powershell, &format!("-NoProfile -File \"{}\" -Quiet", old.join("start.ps1").display())).unwrap();

        put(&places, b"works 0.1.0").unwrap();
        take_over_old_version(&places).unwrap();
        assert_eq!(fs::read(places.exe()).unwrap(), b"works 0.1.0");
        // Not compared as text: a shortcut gives the full name where the temporary folder has a short one, as on GitHub.
        let starts_it = |link: &Path, with: &str| shortcut::read(link).is_some_and(|(target, arguments)| same_file(&target, &places.exe()) && arguments == with);
        assert!(starts_it(&places.start_menu_shortcut(), ""));
        assert!(starts_it(&places.startup_shortcut(), QUIET));
        assert!(!link.exists() && old.join("config.json").exists());
        let settings = places.data.join("config.json");
        assert!(fs::read_to_string(&settings).unwrap().contains("made-up"));
        let listed = |name| registry::get_text(registry::UNINSTALL, name);
        assert_eq!(listed("DisplayVersion").as_deref(), Some(version()));
        assert_eq!(listed("UninstallString"), Some(format!("\"{}\" --uninstall", places.exe().display())));

        // A newer download: the previous program is kept, the settings stay as they are.
        fs::write(&settings, "{\"key\":\"newer\"}").unwrap();
        put(&places, b"works 0.2.0").unwrap();
        take_over_old_version(&places).unwrap();
        assert_eq!(fs::read(places.old_exe()).unwrap(), b"works 0.1.0");
        assert_eq!(fs::read_to_string(&settings).unwrap(), "{\"key\":\"newer\"}");
        // An older one changes nothing.
        registry::set_text(registry::UNINSTALL, "DisplayVersion", "99.0.0").unwrap();
        put(&places, b"works 0.1.5").unwrap();
        assert_eq!(fs::read(places.exe()).unwrap(), b"works 0.2.0");

        assert!(starts(&places));
        set_starts(&places, false).unwrap();
        assert!(!starts(&places) && !places.startup_shortcut().exists());
        set_starts(&places, true).unwrap();
        assert!(starts(&places));

        assert_eq!(uninstall(&places, true), 0);
        assert!(!places.program.exists() && !places.start_menu_shortcut().exists() && !places.startup_shortcut().exists());
        assert!(settings.exists(), "a quiet removal keeps the settings");
        assert_eq!(listed("DisplayName"), None);
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn finds_the_old_version() {
        let from = |arguments| old_app_folder(arguments).map(|path| path.display().to_string());
        assert_eq!(
            from(r#"-NoProfile -ExecutionPolicy Bypass -WindowStyle Hidden -File "C:\Some Where\Side Panel\app\start.ps1" -Quiet"#).as_deref(),
            Some(r"C:\Some Where\Side Panel\app")
        );
        assert_eq!(from("--quiet"), None);
        assert_eq!(from(r#"-File "C:\Tools\ChatMix.ps1""#), None);
        assert_eq!(from(r#"-File "C:\unfinished\start.ps1"#), None);
    }
}
