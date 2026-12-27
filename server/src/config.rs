//! Settings: config.json, in the same form the first version used, so a copied file keeps devices paired.
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard};
use std::time::Duration;
use std::{fs, io, thread};

use serde::{Deserialize, Serialize};
use windows::Win32::Security::Cryptography::{BCryptGenRandom, BCRYPT_USE_SYSTEM_PREFERRED_RNG};

pub const MAX_APPS: usize = 24;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct App {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub target: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub port: u16,
    /// What opens the setup page. A secret.
    pub key: String,
    pub apps: Vec<App>,
    /// The program behind the chat slider.
    pub chat: String,
    /// Install new versions without asking.
    pub updates: bool,
    /// Networks where another PC is panel.local, and which number this one has there: 2 is panel2.local.
    pub numbers: BTreeMap<String, u16>,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            port: 8765,
            key: String::new(),
            apps: Vec::new(),
            chat: "Discord.exe".into(),
            updates: true,
            numbers: BTreeMap::new(),
        }
    }
}

struct Store {
    file: PathBuf,
    config: Config,
}

static STORE: Mutex<Option<Store>> = Mutex::new(None);

fn store() -> MutexGuard<'static, Option<Store>> {
    STORE.lock().unwrap_or_else(|broken| broken.into_inner())
}

/// Reads the settings from `folder`, or makes new ones.
pub fn load(folder: PathBuf) -> Result<(), String> {
    fs::create_dir_all(&folder).map_err(|e| format!("The folder for settings could not be made: {e}"))?;
    let file = folder.join("config.json");
    let found = read(&file).map_err(|e| format!("The settings could not be read: {e}"))?;
    let mut config = found.clone().unwrap_or_default();
    repair(&mut config)?;
    let changed = found.as_ref() != Some(&config);
    let store_now = Store { file, config };
    if changed {
        write(&store_now)?;
    }
    *store() = Some(store_now);
    Ok(())
}

/// A copy of the settings.
pub fn get() -> Config {
    store().as_ref().map(|s| s.config.clone()).unwrap_or_default()
}

/// Changes the settings and saves them. If saving fails, nothing has changed.
pub fn change(edit: impl FnOnce(&mut Config)) -> Result<(), String> {
    let mut guard = store();
    let store = guard.as_mut().ok_or("The settings are not loaded")?;
    let before = store.config.clone();
    edit(&mut store.config);
    let saved = write(store);
    if saved.is_err() {
        store.config = before;
    }
    saved
}

/// None when there is no file, or a broken one, which is kept as config.json.broken.
fn read(file: &PathBuf) -> io::Result<Option<Config>> {
    let mut tries = 0;
    let bytes = loop {
        match fs::read(file) {
            Ok(bytes) => break bytes,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
            // Backup and antivirus programs hold files for a moment. Starting afresh would lose the apps.
            Err(_) if tries < 10 => {
                tries += 1;
                thread::sleep(Duration::from_millis(200));
            }
            Err(e) => return Err(e),
        }
    };
    let config = parse(&bytes);
    if config.is_none() {
        fs::copy(file, file.with_extension("json.broken"))?;
    }
    Ok(config)
}

fn parse(bytes: &[u8]) -> Option<Config> {
    let text = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
    // The first version could write null for a missing list or key.
    let mut value: serde_json::Value = serde_json::from_slice(text).ok()?;
    value.as_object_mut()?.retain(|_, v| !v.is_null());
    serde_json::from_value(value).ok()
}

fn repair(config: &mut Config) -> Result<(), String> {
    if config.port == 0 {
        config.port = 8765;
    }
    if config.chat.trim().is_empty() {
        config.chat = Config::default().chat;
    }
    if config.key.len() < 20 || !config.key.bytes().all(|b| b.is_ascii_alphanumeric()) {
        config.key = new_key()?;
    }
    Ok(())
}

fn new_key() -> Result<String, String> {
    let mut random = [0u8; 16];
    unsafe { BCryptGenRandom(None, &mut random, BCRYPT_USE_SYSTEM_PREFERRED_RNG) }
        .ok()
        .map_err(|e| format!("Windows gave no random numbers: {e}"))?;
    Ok(random.iter().map(|b| format!("{b:02x}")).collect())
}

/// Through a second file, so that a power cut cannot leave half of one.
fn write(store: &Store) -> Result<(), String> {
    let new = store.file.with_extension("json.new");
    let text = serde_json::to_vec_pretty(&store.config).map_err(|e| e.to_string())?;
    let save = || -> io::Result<()> {
        let mut file = fs::File::create(&new)?;
        io::Write::write_all(&mut file, &text)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&new, &store.file)
    };
    save().map_err(|e| format!("The settings could not be saved: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("dotdash-test-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn reads_the_first_versions_file() {
        let old = br#"{"port":8765,"key":"0123456789abcdef0123456789abcdef","apps":[{"name":"Game","target":"steam://rungameid/1"}]}"#;
        let config = parse(old).unwrap();
        assert_eq!((config.port, config.key.as_str()), (8765, "0123456789abcdef0123456789abcdef"));
        assert_eq!(config.apps[0].target, "steam://rungameid/1");
        assert_eq!(config.chat, "Discord.exe");
        assert!(config.updates && config.numbers.is_empty());
        assert_eq!(parse(br#"{"port":8765,"key":null,"apps":null}"#).unwrap(), Config::default());
        assert!(parse(b"\xEF\xBB\xBF{}").is_some());
        assert!(parse(b"{\"port\":").is_none());
        assert!(parse(b"[]").is_none());
    }

    // One test, because the settings are shared by the whole program.
    #[test]
    fn keeps_changes_and_a_copy_of_a_broken_file() {
        let dir = folder("config");
        load(dir.clone()).unwrap();
        let first = get();
        assert_eq!(first.key.len(), 32);
        let numbers = BTreeMap::from([("home".to_string(), 2)]);
        change(|c| (c.chat, c.numbers) = ("TeamSpeak.exe".into(), numbers.clone())).unwrap();
        load(dir.clone()).unwrap();
        assert_eq!(get(), Config { chat: "TeamSpeak.exe".into(), numbers, ..first.clone() });

        fs::write(dir.join("config.json"), "{ half a fi").unwrap();
        load(dir.clone()).unwrap();
        assert_ne!(get().key, first.key);
        assert_eq!(fs::read_to_string(dir.join("config.json.broken")).unwrap(), "{ half a fi");
        assert!(!dir.join("config.json.new").exists());
        fs::remove_dir_all(dir).unwrap();
    }
}
