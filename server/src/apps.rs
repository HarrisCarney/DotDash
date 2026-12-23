//! The app keys: finding programs to put on them, starting them, and their pictures.
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use windows::core::{Result, HSTRING, PCWSTR};
use windows::Win32::Foundation::{E_FAIL, E_OUTOFMEMORY, SIZE};
use windows::Win32::Graphics::Gdi::{
    DeleteObject, GetDC, GetDIBits, GetObjectW, ReleaseDC, BITMAP, BITMAPINFO, BITMAPINFOHEADER, BI_RGB,
    DIB_RGB_COLORS, HBITMAP,
};
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_ContainerFormatPng, GUID_WICPixelFormat32bppBGRA, IWICImagingFactory,
    WICBitmapEncoderNoCache,
};
use windows::Win32::System::Com::{
    CoCreateInstance, IBindCtx, CLSCTX_INPROC_SERVER, STREAM_SEEK_END, STREAM_SEEK_SET,
};
use windows::Win32::UI::Shell::{
    FOLDERID_CommonPrograms, FOLDERID_Programs, IShellItemImageFactory, SHCreateItemFromParsingName, SHCreateMemStream,
    ShellExecuteExW, SEE_MASK_FLAG_NO_UI, SEE_MASK_NOASYNC, SHELLEXECUTEINFOW, SIIGBF_ICONONLY,
};
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

use crate::config::App;
use crate::win;

/// Opens a program, shortcut, web address or steam:// link, like a double-click would.
pub fn open(target: &str) -> Result<()> {
    win::in_shell(|| unsafe {
        let file = HSTRING::from(target);
        let folder = Path::new(target).parent().filter(|_| Path::new(target).is_file());
        let folder = HSTRING::from(folder.unwrap_or(Path::new("")).as_os_str());
        let mut info = SHELLEXECUTEINFOW {
            cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
            // This thread ends straight after, so Windows has to be done by then.
            fMask: SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
            lpFile: PCWSTR(file.as_ptr()),
            nShow: SW_SHOWNORMAL.0,
            ..Default::default()
        };
        if !folder.is_empty() {
            info.lpDirectory = PCWSTR(folder.as_ptr());
        }
        ShellExecuteExW(&mut info)
    })
    .unwrap_or_else(|| Err(E_FAIL.into()))
}

// ---------- finding ----------

/// Steam games and Start menu programs, by name.
pub fn find() -> Vec<App> {
    let mut list = Vec::new();
    if let Some(root) = steam() {
        steam_games(&root, &mut list);
    }
    for id in [&FOLDERID_Programs, &FOLDERID_CommonPrograms] {
        if let Some(folder) = win::known_folder(id) {
            start_menu(&folder, &mut list, 0);
        }
    }
    let mut seen = HashSet::new();
    list.retain(|app| seen.insert(app.name.to_lowercase()));
    list.sort_by_key(|app| app.name.to_lowercase());
    list
}

fn start_menu(folder: &Path, list: &mut Vec<App>, depth: u32) {
    if depth > 4 {
        return;
    }
    for path in files_in(folder) {
        if path.is_dir() {
            start_menu(&path, list, depth + 1);
            continue;
        }
        let kind = path.extension().unwrap_or_default().to_string_lossy().to_lowercase();
        let name = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        if (kind == "lnk" || kind == "url") && !is_clutter(&name) {
            list.push(App { name, target: path.to_string_lossy().into_owned() });
        }
    }
}

fn is_clutter(name: &str) -> bool {
    let name = name.to_lowercase();
    ["uninstall", "readme", "help", "manual", "website", "license"].iter().any(|word| name.contains(word))
}

fn files_in(folder: &Path) -> Vec<PathBuf> {
    fs::read_dir(folder).map(|entries| entries.flatten().map(|e| e.path()).collect()).unwrap_or_default()
}

fn steam() -> Option<PathBuf> {
    win::registry_text("Software\\Valve\\Steam", "SteamPath").map(PathBuf::from)
}

fn steam_games(root: &Path, list: &mut Vec<App>) {
    let mut libraries = vec![root.to_path_buf()];
    if let Ok(text) = fs::read_to_string(root.join("steamapps").join("libraryfolders.vdf")) {
        libraries.extend(steam_values(&text, "path").map(PathBuf::from));
    }
    for library in libraries {
        for file in files_in(&library.join("steamapps")) {
            let name = file.file_name().unwrap_or_default().to_string_lossy().into_owned();
            if !(name.starts_with("appmanifest_") && name.ends_with(".acf")) {
                continue;
            }
            let Ok(text) = fs::read(&file) else { continue };
            list.extend(steam_game(&String::from_utf8_lossy(&text)));
        }
    }
}

fn steam_game(manifest: &str) -> Option<App> {
    let id = steam_values(manifest, "appid").next()?;
    let name = steam_values(manifest, "name").next()?;
    let tool = ["Redistributable", "Proton ", "Steam Linux"].iter().any(|word| name.contains(word));
    let good = !tool && !name.is_empty() && !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit());
    good.then(|| App { name, target: format!("steam://rungameid/{id}") })
}

/// The values of `key` in one of Steam's text files, where each line is `"key" "value"`.
fn steam_values<'a>(text: &'a str, key: &'a str) -> impl Iterator<Item = String> + 'a {
    text.lines().filter_map(move |line| {
        let rest = line.trim_start().strip_prefix('"')?.strip_prefix(key)?.strip_prefix('"')?;
        let mut letters = rest.trim_start().strip_prefix('"')?.chars();
        let mut value = String::new();
        loop {
            match letters.next()? {
                '"' => return Some(value),
                '\\' => value.push(letters.next()?),
                letter => value.push(letter),
            }
        }
    })
}

// ---------- pictures ----------

pub struct Picture {
    pub kind: &'static str,
    pub bytes: Vec<u8>,
}

/// Steam's cover art, or the icon Windows shows for a program.
pub fn picture(target: &str) -> Option<Arc<Picture>> {
    static KNOWN: Mutex<Option<HashMap<String, Arc<Picture>>>> = Mutex::new(None);
    let mut known = KNOWN.lock().unwrap_or_else(|broken| broken.into_inner());
    let known = known.get_or_insert_with(HashMap::new);
    if let Some(picture) = known.get(target) {
        return Some(picture.clone());
    }
    let made = match steam_id(target) {
        Some(id) => steam()
            .and_then(|root| cover(&root.join("appcache").join("librarycache"), id))
            .map(|bytes| Picture { kind: "image/jpeg", bytes }),
        None if Path::new(target).is_file() => win::in_shell(|| program_icon(target).ok())
            .flatten()
            .map(|bytes| Picture { kind: "image/png", bytes }),
        None => None,
    };
    let made = Arc::new(made?);
    known.insert(target.to_string(), made.clone());
    Some(made)
}

fn steam_id(target: &str) -> Option<&str> {
    let rest = target.strip_prefix("steam://rungameid/").or_else(|| target.strip_prefix("steam://run/"))?;
    let end = rest.find(|c: char| !c.is_ascii_digit()).unwrap_or(rest.len());
    (end > 0).then(|| &rest[..end])
}

/// The wide cover first: the keys on the dashboard have its shape.
fn cover(cache: &Path, id: &str) -> Option<Vec<u8>> {
    let folder = cache.join(id);
    let names = ["library_header.jpg", "header.jpg", "library_hero.jpg", "library_600x900.jpg", "library_capsule.jpg"];
    if folder.is_dir() {
        if let Some(file) = names.iter().find_map(|name| find_file(&folder, name, 0)) {
            return fs::read(file).ok();
        }
    }
    // Where older versions of Steam keep them.
    ["_header.jpg", "_library_600x900.jpg"].iter().find_map(|end| fs::read(cache.join(format!("{id}{end}"))).ok())
}

fn find_file(folder: &Path, name: &str, depth: u32) -> Option<PathBuf> {
    let direct = folder.join(name);
    if direct.is_file() {
        return Some(direct);
    }
    if depth > 3 {
        return None;
    }
    files_in(folder).iter().filter(|p| p.is_dir()).find_map(|p| find_file(p, name, depth + 1))
}

/// A picture as blue, green, red, alpha for each pixel, colours not multiplied by alpha.
struct Pixels {
    width: usize,
    height: usize,
    bytes: Vec<u8>,
}

fn program_icon(path: &str) -> Result<Vec<u8>> {
    let mut icon = shell_icon(path, 256)?;
    if only_a_speck(&icon) {
        icon = shell_icon(path, 48)?;
    }
    png(&icon)
}

fn shell_icon(path: &str, size: i32) -> Result<Pixels> {
    unsafe {
        let item: IShellItemImageFactory = SHCreateItemFromParsingName(&HSTRING::from(path), None::<&IBindCtx>)?;
        let bitmap = item.GetImage(SIZE { cx: size, cy: size }, SIIGBF_ICONONLY)?;
        let pixels = read_bitmap(bitmap);
        let _ = DeleteObject(bitmap.into());
        let mut pixels = pixels?;
        undo_alpha(&mut pixels.bytes);
        Ok(pixels)
    }
}

unsafe fn read_bitmap(bitmap: HBITMAP) -> Result<Pixels> {
    let mut about = BITMAP::default();
    GetObjectW(bitmap.into(), size_of::<BITMAP>() as i32, Some((&raw mut about).cast()));
    let (width, height) = (about.bmWidth.max(0) as usize, about.bmHeight.max(0) as usize);
    let mut bytes = vec![0u8; width * height * 4];
    let mut info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: about.bmWidth,
            biHeight: -about.bmHeight, // top row first
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let screen = GetDC(None);
    let rows =
        GetDIBits(screen, bitmap, 0, height as u32, Some(bytes.as_mut_ptr().cast()), &mut info, DIB_RGB_COLORS);
    ReleaseDC(None, screen);
    if rows == 0 || bytes.is_empty() {
        return Err(E_FAIL.into());
    }
    Ok(Pixels { width, height, bytes })
}

/// Windows hands icons over with the colours already multiplied by alpha, which PNG does not want.
fn undo_alpha(bytes: &mut [u8]) {
    // Very old icons have no alpha at all, and would come out invisible.
    let (pixels, _) = bytes.as_chunks_mut::<4>();
    if pixels.iter().all(|p| p[3] == 0) {
        pixels.iter_mut().filter(|p| p[..3] != [0, 0, 0]).for_each(|p| p[3] = 255);
        return;
    }
    for pixel in pixels {
        let alpha = u32::from(pixel[3]);
        if alpha > 0 && alpha < 255 {
            for colour in &mut pixel[..3] {
                *colour = ((u32::from(*colour) * 255 + alpha / 2) / alpha).min(255) as u8;
            }
        }
    }
}

/// For a program without a large icon, Windows puts the small one in the middle of an empty frame.
fn only_a_speck(picture: &Pixels) -> bool {
    let width = picture.width as i32;
    let (half, speck, frame) = (width / 2, width / 6, width * 3 / 8);
    let near = |v: i32| (v - half).abs() <= speck;
    (half - frame..half + frame).all(|y| {
        (half - frame..half + frame).all(|x| {
            let alpha = picture.bytes.get(((y * width + x) * 4 + 3) as usize).copied().unwrap_or(0);
            (near(x) && near(y)) || alpha <= 24
        })
    })
}

/// Written by Windows' own picture library.
fn png(picture: &Pixels) -> Result<Vec<u8>> {
    let nothing = || windows::core::Error::from(E_OUTOFMEMORY);
    unsafe {
        let factory: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let stream = SHCreateMemStream(None).ok_or_else(nothing)?;
        let encoder = factory.CreateEncoder(&GUID_ContainerFormatPng, std::ptr::null())?;
        encoder.Initialize(&stream, WICBitmapEncoderNoCache)?;
        let mut frame = None;
        encoder.CreateNewFrame(&mut frame, std::ptr::null_mut())?;
        let frame = frame.ok_or_else(nothing)?;
        frame.Initialize(None)?;
        frame.SetSize(picture.width as u32, picture.height as u32)?;
        let mut format = GUID_WICPixelFormat32bppBGRA;
        frame.SetPixelFormat(&mut format)?;
        frame.WritePixels(picture.height as u32, picture.width as u32 * 4, &picture.bytes)?;
        frame.Commit()?;
        encoder.Commit()?;
        let mut length = 0;
        stream.Seek(0, STREAM_SEEK_END, Some(&mut length))?;
        stream.Seek(0, STREAM_SEEK_SET, None)?;
        let mut bytes = vec![0u8; length as usize];
        let mut got = 0;
        stream.Read(bytes.as_mut_ptr().cast(), length as u32, Some(&mut got)).ok()?;
        bytes.truncate(got as usize);
        Ok(bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_steams_files() {
        let libraries = "\"libraryfolders\"\n{\n\t\"0\"\n\t{\n\t\t\"path\"\t\t\"C:\\\\Program Files (x86)\\\\Steam\"\n\t\t\"label\"\t\t\"\"\n\t}\n\t\"1\"\n\t{\n\t\t\"path\"\t\t\"D:\\\\Games\"\n";
        let paths: Vec<_> = steam_values(libraries, "path").collect();
        assert_eq!(paths, ["C:\\Program Files (x86)\\Steam", "D:\\Games"]);
        let game = "\"AppState\"\n{\n\t\"appid\"\t\t\"1091500\"\n\t\"name\"\t\t\"Cyberpunk 2077\"\n}";
        assert_eq!(
            steam_game(game),
            Some(App { name: "Cyberpunk 2077".into(), target: "steam://rungameid/1091500".into() })
        );
        assert_eq!(steam_game("\"appid\" \"228980\"\n\"name\" \"Steamworks Common Redistributables\""), None);
        assert_eq!(steam_game("\"appid\" \"1\""), None);
        assert_eq!(steam_id("steam://rungameid/1091500"), Some("1091500"));
        assert_eq!(steam_id("steam://run/440//-novid"), Some("440"));
        assert_eq!(steam_id("steam://rungameid/..\\x"), None);
        assert_eq!(steam_id("C:\\Games\\game.exe"), None);
    }

    #[test]
    fn leaves_out_clutter() {
        assert!(is_clutter("Uninstall Blender") && is_clutter("Product Website"));
        assert!(!is_clutter("Blender 5.0"));
    }

    #[test]
    fn takes_alpha_out_of_colours() {
        let mut half = vec![64, 0, 128, 128, 10, 20, 30, 255, 0, 0, 0, 0];
        undo_alpha(&mut half);
        assert_eq!(half, [128, 0, 255, 128, 10, 20, 30, 255, 0, 0, 0, 0]);
        let mut ancient = vec![1, 2, 3, 0, 0, 0, 0, 0];
        undo_alpha(&mut ancient);
        assert_eq!(ancient, [1, 2, 3, 255, 0, 0, 0, 0]);
    }

    #[test]
    fn spots_a_small_icon_in_a_large_frame() {
        let picture = |from: usize, to: usize| {
            let mut bytes = vec![0u8; 256 * 256 * 4];
            for y in from..to {
                for x in from..to {
                    bytes[(y * 256 + x) * 4 + 3] = 255;
                }
            }
            Pixels { width: 256, height: 256, bytes }
        };
        assert!(only_a_speck(&picture(104, 152)));
        assert!(!only_a_speck(&picture(20, 236)));
    }

    #[test]
    fn finds_covers_in_new_and_old_places() {
        let cache = std::env::temp_dir().join(format!("dotdash-test-{}-covers", std::process::id()));
        let deep = cache.join("10").join("abc123");
        fs::create_dir_all(&deep).unwrap();
        fs::write(cache.join("10").join("library_600x900.jpg"), "tall").unwrap();
        fs::write(deep.join("library_header.jpg"), "wide").unwrap();
        fs::write(cache.join("20_header.jpg"), "old").unwrap();
        assert_eq!(cover(&cache, "10").unwrap(), b"wide");
        assert_eq!(cover(&cache, "20").unwrap(), b"old");
        assert!(cover(&cache, "30").is_none());
        fs::remove_dir_all(cache).unwrap();
    }

    #[test]
    fn makes_a_png_from_a_windows_icon() {
        let notepad = format!("{}\\System32\\notepad.exe", std::env::var("SystemRoot").unwrap());
        let picture = picture(&notepad).unwrap();
        assert_eq!((picture.kind, &picture.bytes[..8]), ("image/png", &b"\x89PNG\r\n\x1a\n"[..]));
        assert!(picture.bytes.len() > 500);
        assert!(super::picture("C:\\no\\such\\file.exe").is_none());
    }
}
