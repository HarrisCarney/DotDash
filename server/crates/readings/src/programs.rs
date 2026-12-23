//! What a program is: a game, something that can never be one, or unknown. And what people call it.
use std::collections::{HashMap, HashSet};
use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use windows::core::{w, PCWSTR, PWSTR};
use windows::Win32::Foundation::{CloseHandle, FILETIME, HANDLE};
use windows::Win32::Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::Threading::{
    GetProcessTimes, OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows_registry::{CURRENT_USER, LOCAL_MACHINE};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A browser, a chat app, a launcher, part of Windows.
    Never,
    Unknown,
    /// Windows' own list of games has it. That list has the odd mistake, such as an app for a second screen.
    Listed,
    /// It lives where a game store puts its games.
    Store,
}

#[derive(Clone, Debug)]
pub struct Program {
    /// Lower case, for looking things up.
    path: String,
    pub real_path: PathBuf,
    pub kind: Kind,
    pub started: Option<SystemTime>,
}

/// Remembers what has been looked up, as programs come and go far less often than this is asked.
pub struct Programs {
    known: HashMap<u32, Program>,
    games: Games,
    refreshed: Instant,
}

/// Where the games on this PC are.
#[derive(Default)]
struct Games {
    /// Windows' list.
    listed: HashSet<String>,
    /// Folders and names from stores that let people pick any folder.
    installed: Vec<(String, String)>,
}

impl Programs {
    pub fn new() -> Self {
        Self { known: HashMap::new(), games: Games::find(), refreshed: Instant::now() }
    }

    /// Forgets closed programs, and now and then looks for newly installed games.
    pub fn refresh(&mut self, running: &HashMap<u32, String>) {
        self.known.retain(|pid, program| running.get(pid).is_some_and(|exe| program.path.ends_with(exe.as_str())));
        if self.refreshed.elapsed() > Duration::from_secs(60) {
            self.refreshed = Instant::now();
            self.games = Games::find();
            for program in self.known.values_mut() {
                program.kind = self.games.kind(&program.path);
            }
        }
    }

    /// `exe` is the file name, for when Windows does not give the full path.
    pub fn get(&mut self, pid: u32, exe: &str) -> &Program {
        self.known.entry(pid).or_insert_with(|| {
            let (real_path, started) = look_up(pid);
            let real_path = real_path.unwrap_or_else(|| exe.into());
            let path = real_path.to_string_lossy().to_lowercase();
            Program { kind: self.games.kind(&path), path, real_path, started }
        })
    }

    pub fn name(&self, program: &Program) -> String {
        name(&program.real_path, &self.games.installed)
    }

    #[cfg(test)]
    pub fn installed(&self) -> Vec<(&str, Kind, String)> {
        self.games.listed.iter().map(|path| (path.as_str(), self.games.kind(path), name(Path::new(path), &self.games.installed))).collect()
    }
}

/// The number and lower-case file name of everything that is running.
pub fn running() -> HashMap<u32, String> {
    let mut found = HashMap::new();
    // SAFETY: the entry says how big it is, and the snapshot is closed at the end.
    unsafe {
        let Ok(list) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return found };
        let mut entry = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut more = Process32FirstW(list, &mut entry).is_ok();
        while more {
            found.insert(entry.th32ProcessID, text(&entry.szExeFile).to_lowercase());
            more = Process32NextW(list, &mut entry).is_ok();
        }
        _ = CloseHandle(list);
    }
    found
}

fn text(characters: &[u16]) -> String {
    String::from_utf16_lossy(characters.split(|&c| c == 0).next().unwrap_or_default())
}

/// Path and start time. Asks for the least Windows can give, which every program allows, and lets go straight away.
fn look_up(pid: u32) -> (Option<PathBuf>, Option<SystemTime>) {
    // SAFETY: the handle is closed below, and every call gets room for its answer.
    unsafe {
        let Ok(process) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return (None, None) };
        let answer = (path_of(process), start_of(process));
        _ = CloseHandle(process);
        answer
    }
}

unsafe fn path_of(process: HANDLE) -> Option<PathBuf> {
    let mut room = [0u16; 1024];
    let mut length = room.len() as u32;
    unsafe { QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, PWSTR(room.as_mut_ptr()), &mut length) }.ok()?;
    Some(String::from_utf16_lossy(&room[..length as usize]).into())
}

unsafe fn start_of(process: HANDLE) -> Option<SystemTime> {
    let (mut created, mut other) = (FILETIME::default(), [FILETIME::default(); 3]);
    let [exited, kernel, user] = &mut other;
    unsafe { GetProcessTimes(process, &mut created, exited, kernel, user) }.ok()?;
    // Windows counts tenths of microseconds from 1601.
    let ticks = u64::from(created.dwHighDateTime) << 32 | u64::from(created.dwLowDateTime);
    let since_1970 = ticks.checked_sub(116_444_736_000_000_000)?;
    Some(SystemTime::UNIX_EPOCH + Duration::from_micros(since_1970 / 10))
}

// ---------- what kind of program ----------

/// File names without ".exe". Many of these draw frames all day, some of them full screen.
const NEVER: &[&str] = &[
    // Windows, when it does not say where they are
    "applicationframehost", "csrss", "dwm", "explorer", "lockapp", "searchhost", "shellexperiencehost", "startmenuexperiencehost",
    "textinputhost",
    // Browsers
    "arc", "brave", "chrome", "chromium", "firefox", "floorp", "iexplore", "librewolf", "msedge", "msedgewebview2", "opera",
    "operagx", "thorium", "vivaldi", "waterfox", "zen",
    // Chat
    "discord", "discordcanary", "discordptb", "ms-teams", "signal", "skype", "slack", "teams", "teamspeak", "telegram",
    "ts3client_win64", "vesktop", "whatsapp", "zoom",
    // Stores and their helpers
    "agent", "amazon games", "battle.net", "eabackgroundservice", "eaconnect_microsoft", "eadesktop", "epicwebhelper",
    "galaxyclient", "gameoverlayui", "gameoverlayui64", "heroic", "itch", "leagueclient", "leagueclientux",
    "leagueclientuxrender", "origin", "playnite.desktopapp", "playnite.fullscreenapp", "riot client", "riotclientservices",
    "riotclientux", "riotclientuxrender", "rockstarservice", "socialclubhelper", "steam", "steamservice", "ubisoftconnect",
    "upc", "xboxapp", "xboxpcapp", "xboxpcappft", "xboxpctray",
    // Overlays, recorders, device software
    "amdrsserv", "cncmd", "dotdash", "duet", "encoderserver", "gamebar", "gamebarftserver", "icue", "lghub", "lively",
    "livelywpf", "losslessscaling", "medal", "msiafterburner", "nvcontainer", "nvidia app", "nvidia overlay", "nvidia share",
    "nvsphelper64", "obs32", "obs64", "outplayed", "overwolf", "overwolfbrowser", "radeonsoftware", "rainmeter",
    "razerappengine", "rtss", "sharex", "steelseriesggclient", "streamlabs obs", "synapse3", "voicemod", "wallpaper32",
    "wallpaper64",
    // Video and music
    "kodi", "microsoft.media.player", "mpc-be64", "mpc-hc", "mpc-hc64", "mpv", "netflix", "plex", "plex htpc",
    "plexmediaplayer", "potplayer", "potplayer64", "potplayermini64", "smplayer", "spotify", "stremio", "tidal", "video.ui",
    "vlc", "wmplayer",
    // Work
    "acrobat", "adobe premiere pro", "afterfx", "blender", "code", "cursor", "devenv", "excel", "figma", "godot", "lightroom",
    "photoshop", "powerpnt", "resolve", "rider64", "unity", "unity hub", "unrealeditor", "windowsterminal", "winword",
    // Other computers
    "anydesk", "mstsc", "parsecd", "rustdesk", "teamviewer", "virtualboxvm", "vmconnect", "vmware", "vmware-vmx",
];

/// Parts of names that only helpers have.
const HELPERS: &[&str] = &[
    "anticheat", "beservice", "bootstrap", "cefprocess", "crash", "installer", "launcher", "overlay", "redist", "setup",
    "start_protected_game", "subprocess", "unins", "updater", "webhelper",
];

/// Things Steam sells, or installs, that are not games.
const TOOLS: &[&str] = &[
    "3dmark", "aseprite", "blender", "borderless gaming", "crosshair x", "displayfusion", "fpsvr", "lossless scaling",
    "obs studio", "openvr advanced settings", "ovr toolkit", "pcmark 10", "rainmeter", "rpg maker", "sharex", "soundpad",
    "steam controller configs", "steamvr", "steamworks shared", "virtual desktop", "voicemod", "vtube studio",
    "wallpaper_engine", "xsoverlay",
];

/// Folders that stores put games in. The folder after it is the game's own.
const FOLDERS: &[&str] = &[
    "\\steamapps\\common\\", "\\epic games\\", "\\gog games\\", "\\gog galaxy\\games\\", "\\riot games\\", "\\xboxgames\\",
    "\\ea games\\", "\\origin games\\", "\\ubisoft game launcher\\games\\", "\\rockstar games\\", "\\amazon games\\library\\",
];

/// What stores keep for themselves inside those folders.
const NOT_GAMES: &[&str] = &["launcher", "epic online services", "directxredist", "riot client", "social club"];

impl Games {
    fn find() -> Self {
        Self { listed: windows_list().unwrap_or_default(), installed: epic().into_iter().chain(gog().unwrap_or_default()).collect() }
    }

    /// `path` in lower case.
    fn kind(&self, path: &str) -> Kind {
        let exe = path.rsplit('\\').next().unwrap_or(path);
        let exe = exe.strip_suffix(".exe").unwrap_or(exe);
        let windows = std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".into()).to_lowercase() + "\\";
        if path.starts_with(&windows) || NEVER.contains(&exe) || HELPERS.iter().any(|part| exe.contains(part)) {
            return Kind::Never;
        }
        if let Some((_, folder)) = store_folder(path) {
            if NOT_GAMES.contains(&folder) || TOOLS.contains(&folder) || folder.starts_with("ue_") || folder.starts_with("proton ") {
                return Kind::Never;
            }
            return Kind::Store;
        }
        if self.installed.iter().any(|(folder, _)| inside(path, folder)) || from_battle_net(path) {
            Kind::Store
        } else if self.listed.contains(path) {
            Kind::Listed
        } else {
            Kind::Unknown
        }
    }
}

/// The start of the path up to the game's folder, and that folder's name.
fn store_folder(path: &str) -> Option<(&str, &str)> {
    let lower = path.to_ascii_lowercase();
    let start = FOLDERS.iter().find_map(|folder| lower.find(folder).map(|at| at + folder.len()))?;
    let (game, _) = path[start..].split_once('\\')?; // a program right inside it belongs to the store
    Some((&path[..start], game))
}

fn inside(path: &str, folder: &str) -> bool {
    path.strip_prefix(folder.trim_end_matches('\\')).is_some_and(|rest| rest.starts_with('\\'))
}

/// Battle.net leaves these files at the top of every game's folder.
fn from_battle_net(path: &str) -> bool {
    Path::new(path).ancestors().skip(1).take(4).any(|folder| folder.join(".build.info").exists() && folder.join(".product.db").exists())
}

fn windows_list() -> Option<HashSet<String>> {
    let list = CURRENT_USER.open(r"System\GameConfigStore\Children").ok()?;
    let games = list.keys().ok()?.filter_map(|name| list.open(name).ok()?.get_string("MatchedExeFullPath").ok());
    Some(games.map(|path| path.to_lowercase()).collect())
}

fn epic() -> Vec<(String, String)> {
    let data = std::env::var("ProgramData").unwrap_or_else(|_| "C:\\ProgramData".into());
    let Ok(files) = std::fs::read_dir(Path::new(&data).join(r"Epic\EpicGamesLauncher\Data\Manifests")) else { return Vec::new() };
    let files = files.filter_map(|file| Some(file.ok()?.path())).filter(|path| path.extension().is_some_and(|e| e == "item"));
    files.filter_map(|path| epic_game(&std::fs::read_to_string(path).ok()?)).collect()
}

fn epic_game(manifest: &str) -> Option<(String, String)> {
    let value = |key: &str| {
        let rest = manifest.split_once(&format!("\"{key}\""))?.1.trim_start().strip_prefix(':')?.trim_start().strip_prefix('"')?;
        Some(rest.split('"').next()?.replace("\\\\", "\\").replace('/', "\\"))
    };
    Some((value("InstallLocation")?.to_lowercase(), value("DisplayName")?)).filter(|(folder, _)| folder.len() > 3)
}

fn gog() -> Option<Vec<(String, String)>> {
    let list = LOCAL_MACHINE.open(r"SOFTWARE\WOW6432Node\GOG.com\Games").ok()?;
    let game = |id: String| {
        let key = list.open(id).ok()?;
        Some((key.get_string("path").ok()?.to_lowercase(), key.get_string("gameName").ok()?))
    };
    Some(list.keys().ok()?.filter_map(game).filter(|(folder, _)| folder.len() > 3).collect())
}

// ---------- names ----------

fn name(path: &Path, installed: &[(String, String)]) -> String {
    let text = path.to_string_lossy();
    let lower = text.to_lowercase();
    let store = store_folder(&text);
    let from_steam = store.and_then(|(before, folder)| steam_name(before, folder));
    let from_store = || installed.iter().find(|(folder, _)| inside(&lower, folder)).map(|(_, name)| name.clone());
    // The other stores name folders for people. Steam's can be anything.
    let from_folder = || store.filter(|(before, _)| !before.to_ascii_lowercase().ends_with("\\common\\")).map(|(_, folder)| folder.to_owned());
    let chosen = from_steam.or_else(from_store).or_else(from_folder).or_else(|| described(path));
    let name = chosen.unwrap_or_else(|| tidy(&path.file_stem().unwrap_or_default().to_string_lossy()));
    name.replace(['™', '®', '©'], "").split_whitespace().collect::<Vec<_>>().join(" ")
}

/// From the list Steam keeps of what is installed. `common` ends in "\steamapps\common\".
fn steam_name(common: &str, folder: &str) -> Option<String> {
    let steamapps = Path::new(common).parent().filter(|p| p.ends_with("steamapps"))?;
    std::fs::read_dir(steamapps).ok()?.filter_map(|file| Some(file.ok()?.path())).filter(|p| p.extension().is_some_and(|e| e == "acf")).find_map(|file| {
        let manifest = std::fs::read_to_string(file).ok()?;
        (steam_value(&manifest, "installdir")?.eq_ignore_ascii_case(folder)).then(|| steam_value(&manifest, "name").map(str::to_owned))?
    })
}

/// Steam writes `"key" "value"`, one on each line, with tabs between them.
fn steam_value<'a>(manifest: &'a str, key: &str) -> Option<&'a str> {
    manifest.lines().find_map(|line| {
        let mut parts = line.split('"');
        (parts.nth(1)? == key).then(|| parts.nth(1))?
    })
}

/// What the program says about itself.
fn described(path: &Path) -> Option<String> {
    let file: Vec<u16> = path.to_string_lossy().encode_utf16().chain([0]).collect();
    let file = PCWSTR(file.as_ptr());
    // SAFETY: Windows fills the block and points into it; the answers are copied before it goes.
    unsafe {
        let size = GetFileVersionInfoSizeW(file, None);
        if size == 0 {
            return None;
        }
        let mut block = vec![0u8; size as usize];
        GetFileVersionInfoW(file, None, size, block.as_mut_ptr().cast()).ok()?;
        let find = |what: PCWSTR| {
            let (mut at, mut length) = (std::ptr::null_mut::<c_void>(), 0u32);
            (VerQueryValueW(block.as_ptr().cast(), what, &mut at, &mut length).as_bool() && !at.is_null() && length > 0).then_some((at, length as usize))
        };
        let (language, length) = find(w!(r"\VarFileInfo\Translation"))?;
        if length < 4 {
            return None;
        }
        let [language, page] = std::ptr::read_unaligned(language.cast::<[u16; 2]>());
        ["ProductName", "FileDescription"].into_iter().find_map(|key| {
            let what: Vec<u16> = format!(r"\StringFileInfo\{language:04x}{page:04x}\{key}").encode_utf16().chain([0]).collect();
            let (at, length) = find(PCWSTR(what.as_ptr()))?;
            let value = text(std::slice::from_raw_parts(at.cast::<u16>(), length));
            says_something(&value).then(|| value.trim().to_owned())
        })
    }
}

/// Engines fill these in when the makers of a game do not.
fn says_something(name: &str) -> bool {
    const EMPTY: &[&str] = &["bootstrappackagedgame", "unreal", "unity", "todo:", "microsoft® windows", "application", "game"];
    let name = name.trim().to_lowercase();
    !name.is_empty() && !EMPTY.iter().any(|empty| if empty.len() < 12 { name == *empty || name.starts_with(&format!("{empty} ")) } else { name.contains(empty) }) && !name.starts_with("todo:")
}

/// "SandFall-Win64-Shipping" becomes "Sand Fall".
fn tidy(file: &str) -> String {
    let mut name = file.to_owned();
    for end in ["-Win64-Shipping", "-WinGDK-Shipping", "-Win32-Shipping", "-Shipping", "-Win64", "_x64", "_x86", ".x64", "x64", "_win64", "_dx12", "_dx11"] {
        if name.len() > end.len() && name.is_char_boundary(name.len() - end.len()) && name[name.len() - end.len()..].eq_ignore_ascii_case(end) {
            name.truncate(name.len() - end.len());
        }
    }
    let mut out = String::new();
    let (mut before, mut letters) = (' ', 0);
    for c in name.chars().map(|c| if c == '_' { ' ' } else { c }) {
        // "Cyberpunk2077" is two words, "F1" is one.
        if (c.is_uppercase() && before.is_lowercase()) || (c.is_ascii_digit() && letters > 3) {
            out.push(' ');
            letters = 0;
        }
        out.push(if out.is_empty() { c.to_ascii_uppercase() } else { c });
        letters = if c.is_alphabetic() { letters + 1 } else { 0 };
        before = c;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kind(path: &str) -> Kind {
        let games = Games { listed: [r"c:\portable\oldgame.exe".to_owned()].into(), installed: vec![(r"d:\stuff\hades".into(), "Hades II".into())] };
        games.kind(&path.to_lowercase())
    }

    #[test]
    fn games_from_stores() {
        for path in [
            r"C:\Program Files (x86)\Steam\steamapps\common\Battlefield 6\bf6.exe",
            r"D:\SteamLibrary\steamapps\common\The Finals\Discovery\Binaries\Win64\Discovery-e.exe",
            r"C:\Program Files\EA Games\F1 25\F1_25.exe",
            r"C:\Riot Games\VALORANT\live\ShooterGame\Binaries\Win64\VALORANT-Win64-Shipping.exe",
            r"D:\Stuff\Hades\Hades2.exe",
            r"C:\XboxGames\Halo Infinite\Content\HaloInfinite.exe",
        ] {
            assert_eq!(kind(path), Kind::Store, "{path}");
        }
        assert_eq!(kind(r"C:\Portable\OldGame.exe"), Kind::Listed);
        assert_eq!(kind(r"C:\Portable\Other.exe"), Kind::Unknown);
        assert_eq!(kind(r"D:\Stuff\Hades Notes\Notes.exe"), Kind::Unknown);
    }

    #[test]
    fn never_games() {
        for path in [
            r"C:\Program Files\Google\Chrome\Application\chrome.exe",
            r"C:\Program Files (x86)\Steam\steam.exe",
            r"C:\Program Files (x86)\Steam\bin\cef\cef.win7x64\steamwebhelper.exe",
            r"C:\Program Files (x86)\Steam\steamapps\common\wallpaper_engine\wallpaper64.exe",
            r"C:\Program Files (x86)\Steam\steamapps\common\SteamVR\bin\win64\vrserver.exe",
            r"C:\Program Files (x86)\Steam\steamapps\common\Some Game\UnityCrashHandler64.exe",
            r"C:\Program Files (x86)\Steam\steamapps\common\Battlefield 6\EAAntiCheat.GameServiceLauncher.exe",
            r"C:\Program Files\Epic Games\UE_5.6\Engine\Binaries\Win64\Something.exe",
            r"C:\Program Files (x86)\Epic Games\Launcher\Portal\Binaries\Win64\Thing.exe",
            r"C:\Riot Games\Riot Client\RiotClientServices.exe",
            r"C:\Program Files\Kairos\Duet Display\duet.exe",
            r"C:\Windows\explorer.exe",
            "dwm.exe",
        ] {
            assert_eq!(kind(path), Kind::Never, "{path}");
        }
    }

    #[test]
    fn names_for_people() {
        assert_eq!(tidy("SandFall-Win64-Shipping"), "Sand Fall");
        assert_eq!(tidy("valheim"), "Valheim");
        assert_eq!(tidy("F1_25"), "F1 25");
        assert_eq!(tidy("Cyberpunk2077"), "Cyberpunk 2077");
        assert_eq!(tidy("bf6"), "Bf6");
        assert!(says_something("Cyberpunk 2077") && says_something("Gamecube Racer"));
        assert!(!says_something("BootstrapPackagedGame") && !says_something("Unreal Engine") && !says_something("  "));
        let ea = Path::new(r"C:\Program Files\EA Games\F1 25\F1_25.exe");
        assert_eq!(name(ea, &[]), "F1 25");
        assert_eq!(name(Path::new(r"D:\Stuff\Hades\x.exe"), &[(r"d:\stuff\hades".into(), "Hades II".into())]), "Hades II");
    }

    #[test]
    fn reads_the_stores_own_lists() {
        let steam = "\"AppState\"\n{\n\t\"appid\"\t\t\"1091500\"\n\t\"name\"\t\t\"Cyberpunk 2077\"\n\t\"installdir\"\t\t\"Cyberpunk 2077\"\n}";
        assert_eq!(steam_value(steam, "name"), Some("Cyberpunk 2077"));
        assert_eq!(steam_value(steam, "nothing"), None);
        let epic = r#"{ "DisplayName": "Alan Wake 2", "InstallLocation": "D:\\Games\\AlanWake2" }"#;
        assert_eq!(epic_game(epic), Some((r"d:\games\alanwake2".into(), "Alan Wake 2".into())));
    }

    #[test]
    fn looks_up_this_very_program() {
        let me = std::process::id();
        let all = running();
        let mut programs = Programs::new();
        let program = programs.get(me, &all[&me]).clone();
        assert_eq!(program.real_path.canonicalize().unwrap(), std::env::current_exe().unwrap().canonicalize().unwrap());
        assert!(program.started.unwrap().elapsed().unwrap() < Duration::from_secs(600));
    }
}
