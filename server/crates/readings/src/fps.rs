//! Frames, from the events Windows sends when a program shows one. Only listens: nothing is put into the game.
//! Windows shares these events with administrators and with members of "Performance Log Users".
use std::collections::HashMap;
use std::ffi::c_void;
use std::mem::{offset_of, size_of};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard, Once, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use windows::core::{GUID, PCWSTR, PWSTR};
use windows::Win32::Foundation::{ERROR_ACCESS_DENIED, ERROR_ALREADY_EXISTS, ERROR_INVALID_PARAMETER, ERROR_SUCCESS, WIN32_ERROR};
use windows::Win32::System::Diagnostics::Etw::*;
use windows::Win32::System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency};

use crate::frames::{Frames, Rate, Via};
use crate::shared_memory;
use crate::FpsSource;

const NAME: &str = "Dotdash frames";
/// How long to wait before asking a Windows that refused again.
const RETRY: Duration = Duration::from_secs(15);
/// Kept running this long after the last dashboard closes, so that a page refresh does not restart it.
const LINGER: Duration = Duration::from_secs(20);

/// One kind of event: who sends it, which numbers mean "a frame was shown", and the keywords they are sent under.
struct Provider {
    id: GUID,
    events: &'static [u16],
    keywords: u64,
}
const DXGI: Provider = Provider { id: GUID::from_u128(0xca11c036_0102_4a2d_a6ad_f03cfed5d3c9), events: &[42, 55], keywords: 0x2 };
const D3D9: Provider = Provider { id: GUID::from_u128(0x783aca0a_790e_4d7f_8451_aa850511c6b9), events: &[1], keywords: 0x2 };
const DXGKRNL: Provider = Provider { id: GUID::from_u128(0x802ec45a_1e99_4b83_9920_87c98277ba9d), events: &[184], keywords: 0x800_0000 };

static FRAMES: Mutex<Option<Frames>> = Mutex::new(None);
/// The running session, for stopping it when the program ends. Windows would keep it going.
static SESSION: AtomicU64 = AtomicU64::new(0);

fn frames() -> MutexGuard<'static, Option<Frames>> {
    FRAMES.lock().unwrap_or_else(PoisonError::into_inner)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Refusal {
    Denied,
    Failed(u32),
}

/// What is known about frames right now.
#[derive(Debug, Default)]
pub struct Reading {
    /// Every program that is drawing, by process number.
    pub rates: HashMap<u32, Rate>,
    pub source: Option<FpsSource>,
    /// Windows said no, and RivaTuner is not running either.
    pub denied: bool,
}

pub struct Source {
    session: Option<Session>,
    refusal: Option<Refusal>,
    tried: Option<Instant>,
    wanted: Instant,
}

impl Source {
    pub fn new() -> Self {
        Self { session: None, refusal: None, tried: None, wanted: Instant::now() }
    }

    /// `watching`: a dashboard is open. `running`: whether a process still exists.
    pub fn read(&mut self, watching: bool, running: impl Fn(u32) -> bool) -> Reading {
        if watching {
            self.wanted = Instant::now();
        }
        if self.session.as_ref().is_some_and(|s| s.ended.load(Ordering::Relaxed)) {
            self.session = None; // somebody else stopped it
        }
        let due = self.tried.is_none_or(|at| at.elapsed() > RETRY);
        // Without a dashboard there is nothing to count, but whether Windows allows it is still worth knowing.
        let needed = if self.refusal.is_some() || self.tried.is_none() { due } else { watching && self.session.is_none() };
        if needed {
            self.tried = Some(Instant::now());
            match Session::start() {
                Ok(session) => (self.session, self.refusal) = (Some(session), None),
                Err(refusal) => self.refusal = Some(refusal),
            }
        } else if self.session.is_some() && self.wanted.elapsed() > LINGER {
            self.session = None;
        }
        if self.refusal.is_none() {
            let mut frames = frames();
            let rates = frames.as_mut().map(|frames| {
                frames.keep(running);
                frames.rates(now())
            });
            return Reading { rates: rates.unwrap_or_default(), source: Some(FpsSource::Windows), denied: false };
        }
        match shared_memory::riva_tuner() {
            Some(rates) => Reading { rates, source: Some(FpsSource::RivaTuner), denied: false },
            None => Reading { denied: self.refusal == Some(Refusal::Denied), ..Reading::default() },
        }
    }
}

struct Session {
    control: CONTROLTRACE_HANDLE,
    consumer: PROCESSTRACE_HANDLE,
    ended: &'static AtomicBool,
}

impl Session {
    fn start() -> Result<Self, Refusal> {
        let control = open_session()?;
        SESSION.store(control.Value, Ordering::SeqCst);
        stop_at_exit();
        let started = [DXGI, D3D9, DXGKRNL].iter().try_for_each(|p| enable(control, p)).and_then(|()| {
            *frames() = Some(Frames::default());
            listen()
        });
        match started {
            Ok((consumer, ended)) => Ok(Self { control, consumer, ended }),
            Err(refusal) => {
                stop(control);
                Err(refusal)
            }
        }
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        stop(self.control);
        // SAFETY: opened by `listen`, closed once.
        unsafe { _ = CloseTrace(self.consumer) };
        *frames() = None;
    }
}

/// The settings block Windows wants, with room for the name behind it.
#[repr(C)]
struct Properties {
    base: EVENT_TRACE_PROPERTIES,
    name: [u16; 64],
}

impl Properties {
    fn new() -> Self {
        // SAFETY: plain numbers, for which zero is valid.
        let mut p: Self = unsafe { std::mem::zeroed() };
        p.base.Wnode.BufferSize = size_of::<Self>() as u32;
        p.base.Wnode.Flags = WNODE_FLAG_TRACED_GUID;
        p.base.Wnode.ClientContext = 1; // times from the performance counter
        p.base.LogFileMode = EVENT_TRACE_REAL_TIME_MODE;
        p.base.FlushTimer = 1; // seconds
        p.base.LoggerNameOffset = offset_of!(Self, name) as u32;
        p
    }
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

fn check(code: WIN32_ERROR) -> Result<(), Refusal> {
    match code {
        ERROR_SUCCESS => Ok(()),
        ERROR_ACCESS_DENIED => Err(Refusal::Denied),
        other => Err(Refusal::Failed(other.0)),
    }
}

fn open_session() -> Result<CONTROLTRACE_HANDLE, Refusal> {
    let name = wide(NAME);
    let begin = || {
        let mut handle = CONTROLTRACE_HANDLE::default();
        let mut properties = Properties::new();
        // SAFETY: the block says how big it is, and both live through the call.
        let code = unsafe { StartTraceW(&mut handle, PCWSTR(name.as_ptr()), &mut properties.base) };
        (code, handle)
    };
    let (mut code, mut handle) = begin();
    if code == ERROR_ALREADY_EXISTS {
        // Left behind by a Dotdash that was ended without warning.
        // SAFETY: as above.
        unsafe { _ = ControlTraceW(CONTROLTRACE_HANDLE::default(), PCWSTR(name.as_ptr()), &mut Properties::new().base, EVENT_TRACE_CONTROL_STOP) };
        (code, handle) = begin();
    }
    check(code).map(|()| handle)
}

fn stop(control: CONTROLTRACE_HANDLE) {
    // Only once: the number could belong to somebody else's session later.
    if SESSION.compare_exchange(control.Value, 0, Ordering::SeqCst, Ordering::SeqCst).is_ok() {
        // SAFETY: a session this program started.
        unsafe { _ = ControlTraceW(control, PCWSTR::null(), &mut Properties::new().base, EVENT_TRACE_CONTROL_STOP) };
    }
}

fn stop_at_exit() {
    extern "C" {
        fn atexit(run: extern "C" fn()) -> i32;
    }
    extern "C" fn at_exit() {
        stop(CONTROLTRACE_HANDLE { Value: SESSION.load(Ordering::SeqCst) });
    }
    static ONCE: Once = Once::new();
    // SAFETY: part of the C runtime Rust programs already use; the function touches no locks.
    ONCE.call_once(|| unsafe { _ = atexit(at_exit) });
}

/// The list of event numbers, in the shape of EVENT_FILTER_EVENT_ID.
#[repr(C)]
struct Only {
    filter_in: u8,
    reserved: u8,
    count: u16,
    events: [u16; 4],
}

fn enable(control: CONTROLTRACE_HANDLE, provider: &Provider) -> Result<(), Refusal> {
    let mut only = Only { filter_in: 1, reserved: 0, count: provider.events.len() as u16, events: [0; 4] };
    only.events[..provider.events.len()].copy_from_slice(provider.events);
    let used = offset_of!(Only, events) + size_of_val(provider.events);
    let mut filter = EVENT_FILTER_DESCRIPTOR { Ptr: &raw const only as u64, Size: used as u32, Type: EVENT_FILTER_TYPE_EVENT_ID };
    let filtered = ENABLE_TRACE_PARAMETERS { Version: ENABLE_TRACE_PARAMETERS_VERSION_2, EnableFilterDesc: &mut filter, FilterDescCount: 1, ..Default::default() };
    // Level 5, everything: some of these events are not sent at a lower one.
    // SAFETY: the filter and what it points at live through the call.
    let ask = |parameters| unsafe { EnableTraceEx2(control, &provider.id, EVENT_CONTROL_CODE_ENABLE_PROVIDER.0, 5, provider.keywords, 0, 0, parameters) };
    match ask(Some(&filtered)) {
        // Not every kind of session takes a list of numbers. `frame` looks at them again anyway, so it only saves work.
        ERROR_INVALID_PARAMETER => check(ask(None)),
        code => check(code),
    }
}

/// Opens the session for reading, and reads it on a thread of its own until it is stopped.
fn listen() -> Result<(PROCESSTRACE_HANDLE, &'static AtomicBool), Refusal> {
    let mut name = wide(NAME);
    let mut log = EVENT_TRACE_LOGFILEW { LoggerName: PWSTR(name.as_mut_ptr()), ..Default::default() };
    log.Anonymous1.ProcessTraceMode = PROCESS_TRACE_MODE_REAL_TIME | PROCESS_TRACE_MODE_EVENT_RECORD | PROCESS_TRACE_MODE_RAW_TIMESTAMP;
    log.Anonymous2.EventRecordCallback = Some(on_event);
    // SAFETY: the name lives through the call.
    let consumer = unsafe { OpenTraceW(&mut log) };
    if consumer.Value == u64::MAX {
        return Err(match windows::core::Error::from_thread().code() {
            code if code == ERROR_ACCESS_DENIED.to_hresult() => Refusal::Denied,
            code => Refusal::Failed(code.0 as u32),
        });
    }
    // A few bytes per session, and there are only ever a handful.
    let ended: &'static AtomicBool = Box::leak(Box::new(AtomicBool::new(false)));
    std::thread::spawn(move || {
        // SAFETY: a valid handle. Returns when the session is stopped.
        unsafe { _ = ProcessTrace(&[consumer], None, None) };
        ended.store(true, Ordering::Relaxed);
    });
    Ok((consumer, ended))
}

/// Called by Windows for every event.
unsafe extern "system" fn on_event(record: *mut EVENT_RECORD) {
    // SAFETY: Windows passes a valid record.
    let Some(record) = (unsafe { record.as_ref() }) else { return };
    let header = &record.EventHeader;
    let data = if record.UserData.is_null() {
        &[][..]
    } else {
        // SAFETY: Windows gives the length with the data.
        unsafe { std::slice::from_raw_parts(record.UserData as *const c_void as *const u8, record.UserDataLength as usize) }
    };
    let small = u32::from(header.Flags) & EVENT_HEADER_FLAG_32_BIT_HEADER != 0;
    if let Some((via, target)) = frame(&header.ProviderId, header.EventDescriptor.Id, data, small) {
        if let Some(frames) = frames().as_mut() {
            frames.add(header.ProcessId, via, target, micros(header.TimeStamp));
        }
    }
}

/// What an event says about a frame: how it was seen, and which window's (swap chain's) it is.
fn frame(provider: &GUID, id: u16, data: &[u8], small: bool) -> Option<(Via, u64)> {
    if *provider == DXGKRNL.id {
        return DXGKRNL.events.contains(&id).then_some((Via::Kernel, 0));
    }
    let dxgi = *provider == DXGI.id && DXGI.events.contains(&id);
    if !dxgi && !(*provider == D3D9.id && D3D9.events.contains(&id)) {
        return None;
    }
    // Both begin with the swap chain's address, then the flags of the call.
    let (target, rest) = if small {
        let (address, rest) = data.split_first_chunk::<4>()?;
        (u32::from_le_bytes(*address).into(), rest)
    } else {
        let (address, rest) = data.split_first_chunk::<8>()?;
        (u64::from_le_bytes(*address), rest)
    };
    const TEST: u32 = 1; // DXGI_PRESENT_TEST: asks whether a frame would show, without one
    let flags = rest.first_chunk::<4>().map_or(0, |f| u32::from_le_bytes(*f));
    (!dxgi || flags & TEST == 0).then_some((Via::Runtime, target))
}

/// Performance counter ticks as microseconds.
fn micros(ticks: i64) -> u64 {
    static FREQUENCY: OnceLock<i128> = OnceLock::new();
    let frequency = FREQUENCY.get_or_init(|| {
        let mut f = 0;
        // SAFETY: writes one number.
        unsafe { _ = QueryPerformanceFrequency(&mut f) };
        i128::from(f.max(1))
    });
    (i128::from(ticks) * 1_000_000 / frequency) as u64
}

fn now() -> u64 {
    let mut ticks = 0;
    // SAFETY: writes one number.
    unsafe { _ = QueryPerformanceCounter(&mut ticks) };
    micros(ticks)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_swap_chain_and_skips_test_calls() {
        let mut data = 0x1122_3344_5566u64.to_le_bytes().to_vec();
        data.extend(0u32.to_le_bytes());
        data.extend(1u32.to_le_bytes());
        assert_eq!(frame(&DXGI.id, 42, &data, false), Some((Via::Runtime, 0x1122_3344_5566)));
        data[8] = 1;
        assert_eq!(frame(&DXGI.id, 42, &data, false), None);
        assert_eq!(frame(&DXGI.id, 43, &data, false), None);
    }

    #[test]
    fn reads_events_from_32_bit_games() {
        let data = [0x44, 0x33, 0x22, 0x11, 0, 0, 0, 0];
        assert_eq!(frame(&D3D9.id, 1, &data, true), Some((Via::Runtime, 0x1122_3344)));
    }

    #[test]
    fn survives_short_events() {
        assert_eq!(frame(&DXGI.id, 42, &[1, 2, 3], false), None);
        assert_eq!(frame(&DXGKRNL.id, 184, &[], false), Some((Via::Kernel, 0)));
        assert_eq!(frame(&GUID::zeroed(), 42, &[0; 16], false), None);
    }

    /// The real thing, short of needing permission: Windows lets a program record its own events into a file. Draws frames
    /// off screen with DirectX, records them with the settings used above, and reads the file with the code used above.
    #[test]
    fn counts_real_directx_frames() {
        use windows::core::Interface;
        use windows::Win32::Foundation::HMODULE;
        use windows::Win32::Graphics::{Direct3D::*, Direct3D11::*, Dxgi::Common::*, Dxgi::*};

        const FRAMES_DRAWN: u32 = 100;
        let file = std::env::temp_dir().join(format!("dotdash-test-{}.etl", std::process::id()));

        // SAFETY: a test. Every block says how big it is and outlives the calls that use it.
        unsafe {
            let mut device = None;
            D3D11CreateDevice(None, D3D_DRIVER_TYPE_WARP, HMODULE::default(), D3D11_CREATE_DEVICE_BGRA_SUPPORT, None, D3D11_SDK_VERSION, Some(&mut device), None, None).unwrap();
            let device = device.unwrap();
            let factory: IDXGIFactory2 = CreateDXGIFactory1().unwrap();
            let description = DXGI_SWAP_CHAIN_DESC1 {
                Width: 64,
                Height: 64,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                BufferCount: 2,
                SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
                AlphaMode: DXGI_ALPHA_MODE_PREMULTIPLIED,
                ..Default::default()
            };
            let chain = factory.CreateSwapChainForComposition(&device, &description, None).unwrap();

            #[repr(C)]
            struct Private {
                properties: Properties,
                file: [u16; 512],
            }
            let settings = || {
                let mut p: Private = std::mem::zeroed();
                p.properties = Properties::new();
                p.properties.base.Wnode.BufferSize = size_of::<Private>() as u32;
                p.properties.base.Wnode.Guid = DXGI.id;
                p.properties.base.FlushTimer = 0;
                p.properties.base.LogFileMode = EVENT_TRACE_FILE_MODE_SEQUENTIAL | EVENT_TRACE_PRIVATE_LOGGER_MODE | EVENT_TRACE_PRIVATE_IN_PROC;
                p.properties.base.LogFileNameOffset = offset_of!(Private, file) as u32;
                let path = wide(&file.to_string_lossy());
                p.file[..path.len()].copy_from_slice(&path);
                p
            };
            let mut session = CONTROLTRACE_HANDLE::default();
            let name = wide("Dotdash test");
            assert_eq!(StartTraceW(&mut session, PCWSTR(name.as_ptr()), &mut settings().properties.base), ERROR_SUCCESS);
            assert_eq!(enable(session, &DXGI), Ok(()));
            for _ in 0..FRAMES_DRAWN {
                _ = chain.Present(0, DXGI_PRESENT_TEST);
                chain.Present(0, DXGI_PRESENT(0)).unwrap();
                std::thread::sleep(Duration::from_millis(10));
            }
            assert_eq!(ControlTraceW(session, PCWSTR::null(), &mut settings().properties.base, EVENT_TRACE_CONTROL_STOP), ERROR_SUCCESS);

            *frames() = Some(Frames::default());
            let written = [file.clone(), format!("{}_{}", file.display(), std::process::id()).into()].into_iter().find(|f| f.exists()).expect("a recording");
            let mut path = wide(&written.to_string_lossy());
            let mut log = EVENT_TRACE_LOGFILEW { LogFileName: PWSTR(path.as_mut_ptr()), ..Default::default() };
            log.Anonymous1.ProcessTraceMode = PROCESS_TRACE_MODE_EVENT_RECORD | PROCESS_TRACE_MODE_RAW_TIMESTAMP;
            log.Anonymous2.EventRecordCallback = Some(on_event);
            let reader = OpenTraceW(&mut log);
            assert_ne!(reader.Value, u64::MAX);
            assert_eq!(ProcessTrace(&[reader], None, None), ERROR_SUCCESS);
            _ = CloseTrace(reader);
            _ = std::fs::remove_file(written);

            let counted = frames().take().unwrap();
            assert_eq!(counted.seen(std::process::id()), vec![(Via::Runtime, chain.as_raw() as u64, FRAMES_DRAWN as usize)]);
        }
    }
}
