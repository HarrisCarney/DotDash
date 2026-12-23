//! The main volume, the microphone, and the volume of single programs.
//!
//! Every call works on whatever devices are there at that moment, so plugging a headset in or out needs no care.
//! `start` keeps one shared COM apartment alive, so any thread can call in here.
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::ptr::null;
use std::sync::Mutex;

use windows::core::{Interface, Result, GUID};
use windows::Win32::Foundation::ERROR_NOT_FOUND;
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::{
    eCapture, eCommunications, eConsole, eRender, AudioSessionStateExpired, EDataFlow, ERole, IAudioSessionControl2,
    IAudioSessionManager2, IMMDeviceEnumerator, ISimpleAudioVolume, MMDeviceEnumerator, DEVICE_STATE_ACTIVE,
};
use windows::Win32::System::Com::{CoCreateInstance, CoIncrementMTAUsage, CLSCTX_ALL};

use crate::win;

pub fn start() -> Result<()> {
    unsafe { CoIncrementMTAUsage() }.map(|_| ())
}

fn devices() -> Result<IMMDeviceEnumerator> {
    unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }
}

fn endpoint(flow: EDataFlow, role: ERole) -> Result<IAudioEndpointVolume> {
    unsafe { devices()?.GetDefaultAudioEndpoint(flow, role)?.Activate(CLSCTX_ALL, None) }
}

/// Main volume from 0 to 1, and whether it is muted.
pub fn speakers() -> Result<(f32, bool)> {
    let speakers = endpoint(eRender, eConsole)?;
    unsafe { Ok((speakers.GetMasterVolumeLevelScalar()?, speakers.GetMute()?.as_bool())) }
}

pub fn toggle_speakers() -> Result<()> {
    let speakers = endpoint(eRender, eConsole)?;
    unsafe { speakers.SetMute(!speakers.GetMute()?.as_bool(), null()) }
}

/// Sets the main volume from 0 to 1. Above 0 also ends mute.
pub fn set_speakers(volume: f32) -> Result<()> {
    let speakers = endpoint(eRender, eConsole)?;
    unsafe {
        speakers.SetMasterVolumeLevelScalar(volume.clamp(0.0, 1.0), null())?;
        if volume > 0.0 {
            speakers.SetMute(false, null())?;
        }
    }
    Ok(())
}

/// Moves the main volume. Turning it up also ends mute.
pub fn step(by: f32) -> Result<()> {
    let speakers = endpoint(eRender, eConsole)?;
    unsafe {
        let volume = (speakers.GetMasterVolumeLevelScalar()? + by).clamp(0.0, 1.0);
        speakers.SetMasterVolumeLevelScalar(volume, null())?;
        if by > 0.0 {
            speakers.SetMute(false, null())?;
        }
    }
    Ok(())
}

pub fn mic_muted() -> Result<bool> {
    unsafe { Ok(endpoint(eCapture, eConsole)?.GetMute()?.as_bool()) }
}

pub fn toggle_mic() -> Result<()> {
    let mic = endpoint(eCapture, eConsole)?;
    unsafe {
        let mute = !mic.GetMute()?.as_bool();
        mic.SetMute(mute, null())?;
        // Voice chat may use a different "communications" microphone, so keep both in step.
        if let Ok(other) = endpoint(eCapture, eCommunications) {
            let _ = other.SetMute(mute, null());
        }
    }
    Ok(())
}

/// One program's sound on one output. A program can have several.
struct Session {
    path: PathBuf,
    volume: ISimpleAudioVolume,
}

impl Session {
    fn exe(&self) -> String {
        self.path.file_name().unwrap_or_default().to_string_lossy().into_owned()
    }

    fn level(&self) -> Result<f32> {
        unsafe { Ok(if self.volume.GetMute()?.as_bool() { 0.0 } else { self.volume.GetMasterVolume()? }) }
    }
}

/// Every program's sound on every output, because voice chat is often sent to another one than games.
fn sessions() -> Result<Vec<Session>> {
    let mut all = Vec::new();
    let mut paths: HashMap<u32, Option<PathBuf>> = HashMap::new();
    unsafe {
        let outputs = devices()?.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)?;
        for i in 0..outputs.GetCount()? {
            // One output that is just being unplugged should not hide the others.
            let Ok(list) = outputs
                .Item(i)
                .and_then(|output| output.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None))
                .and_then(|manager| manager.GetSessionEnumerator())
            else {
                continue;
            };
            for j in 0..list.GetCount().unwrap_or(0) {
                let Ok(control) = list.GetSession(j) else { continue };
                if control.GetState() == Ok(AudioSessionStateExpired) {
                    continue;
                }
                let Ok(pid) = control.cast::<IAudioSessionControl2>().and_then(|c| c.GetProcessId()) else { continue };
                if pid == 0 {
                    continue; // Windows' own sounds
                }
                let path = paths.entry(pid).or_insert_with(|| win::process_path(pid)).clone();
                if let (Some(path), Ok(volume)) = (path, control.cast()) {
                    all.push(Session { path, volume });
                }
            }
        }
    }
    Ok(all)
}

/// A program that has sound.
pub struct Program {
    /// The name people know it by.
    pub name: String,
    /// From 0 to 1. The loudest of its sessions counts.
    pub volume: f32,
}

/// Each of these programs, or None where one has no sound.
pub fn programs<const N: usize>(exes: [Option<&str>; N]) -> [Option<Program>; N] {
    let sessions = sessions().unwrap_or_default();
    exes.map(|exe| {
        let mine = || sessions.iter().filter(|s| exe.is_some_and(|exe| win::same_name(&s.exe(), exe)));
        let volume = mine().filter_map(|s| s.level().ok()).reduce(f32::max)?;
        Some(Program { name: friendly_name(&mine().next()?.path), volume })
    })
}

/// Sets a program's volume from 0 to 1, everywhere it makes sound. Above 0 also ends its mute.
pub fn set_program(exe: &str, volume: f32) -> Result<()> {
    let mut result = Err(ERROR_NOT_FOUND.to_hresult().into());
    for session in sessions()?.iter().filter(|s| win::same_name(&s.exe(), exe)) {
        let set = unsafe {
            session.volume.SetMasterVolume(volume.clamp(0.0, 1.0), &GUID::zeroed()).and_then(|()| {
                if volume > 0.0 {
                    session.volume.SetMute(false, &GUID::zeroed())
                } else {
                    Ok(())
                }
            })
        };
        if result.is_err() {
            result = set;
        }
    }
    result
}

/// Programs with sound, as file name and the name people know them by.
pub fn programs_with_sound() -> Vec<(String, String)> {
    let mut found: Vec<(String, String)> = Vec::new();
    for session in sessions().unwrap_or_default() {
        let exe = session.exe();
        if !found.iter().any(|(known, _)| win::same_name(known, &exe)) {
            let name = friendly_name(&session.path);
            found.push((exe, name));
        }
    }
    found.sort_by_key(|(_, name)| name.to_lowercase());
    found
}

/// The name people know a program by. Remembered, because it means opening the file.
fn friendly_name(path: &Path) -> String {
    static KNOWN: Mutex<Option<HashMap<PathBuf, String>>> = Mutex::new(None);
    let mut known = KNOWN.lock().unwrap_or_else(|broken| broken.into_inner());
    known
        .get_or_insert_with(HashMap::new)
        .entry(path.to_path_buf())
        .or_insert_with(|| win::description(path).unwrap_or_else(|| stem(&path.to_string_lossy())))
        .clone()
}

/// What to call a program from its file name alone, or better if it is making sound now.
pub fn name_of(exe: &str) -> String {
    let running = sessions().unwrap_or_default().into_iter().find(|s| win::same_name(&s.exe(), exe));
    running.map_or_else(|| stem(exe), |s| friendly_name(&s.path))
}

fn stem(exe: &str) -> String {
    let file = exe.rsplit(['\\', '/']).next().unwrap_or(exe);
    match file.to_lowercase().strip_suffix(".exe") {
        Some(short) if file.is_char_boundary(short.len()) => file[..short.len()].to_string(),
        _ => file.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Media::Audio::{IAudioClient, AUDCLNT_SHAREMODE_SHARED};
    use windows::Win32::System::Com::CoTaskMemFree;

    #[test]
    fn names_from_files() {
        assert_eq!(stem("Discord.exe"), "Discord");
        assert_eq!(stem("C:\\Games\\bf6.EXE"), "bf6");
        assert_eq!(stem("ts3client"), "ts3client");
    }

    /// Opens a silent sound session for this test program only, and changes the volume of that.
    #[test]
    fn sets_volumes() {
        start().unwrap();
        let me = std::env::current_exe().unwrap();
        let exe = me.file_name().unwrap().to_string_lossy().into_owned();
        assert!(set_program("no-such-program.exe", 0.5).is_err());
        let Ok(output) = (unsafe { devices().unwrap().GetDefaultAudioEndpoint(eRender, eConsole) }) else {
            return; // no sound card, as on a build server
        };
        unsafe {
            let client: IAudioClient = output.Activate(CLSCTX_ALL, None).unwrap();
            let format = client.GetMixFormat().unwrap();
            client.Initialize(AUDCLNT_SHAREMODE_SHARED, 0, 1_000_000, 0, format, None).unwrap();
            CoTaskMemFree(Some(format.cast()));
            let before = speakers().unwrap();
            let volume = || programs([Some(&exe)])[0].as_ref().map(|p| p.volume);

            set_program(&exe.to_uppercase(), 0.3).unwrap();
            let [mine, none, other] = programs([Some(&exe), None, Some("no-such-program.exe")]);
            assert!((mine.unwrap().volume - 0.3).abs() < 0.001);
            assert!(none.is_none() && other.is_none());
            set_program(&exe, 0.0).unwrap();
            assert_eq!(volume(), Some(0.0));
            set_program(&exe, 1.0).unwrap();
            assert_eq!(volume(), Some(1.0));
            assert!(programs_with_sound().iter().any(|(e, _)| *e == exe));
            assert_eq!(speakers().unwrap(), before, "the main volume must not move");
            // Only what it already is, so that nobody hears this test.
            if let (volume, false) = before {
                set_speakers(volume).unwrap();
                let (after, mute) = speakers().unwrap();
                assert!((after - volume).abs() < 0.001 && !mute);
            }
        }
    }
}
