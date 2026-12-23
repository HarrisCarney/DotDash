//! The main graphics card: NVIDIA's own library if there is one, otherwise what Windows knows about any card.
use std::ffi::{c_char, c_void, CStr};

use windows::core::{s, w, PCSTR, PCWSTR};
use windows::Wdk::Graphics::Direct3D::*;
use windows::Win32::Foundation::{HMODULE, LUID};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32};
use windows::Win32::System::Performance::*;

const GIGABYTE: f64 = (1u64 << 30) as f64;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Reading {
    /// Percent.
    pub load: Option<f32>,
    pub temp: Option<f32>,
    pub watts: Option<f32>,
    /// Gigabytes.
    pub used: Option<f32>,
    pub total: Option<f32>,
}

pub enum Card {
    Nvidia(Nvidia),
    Any(AnyCard),
}

impl Card {
    pub fn find() -> Option<Self> {
        Nvidia::find().map(Self::Nvidia).or_else(|| AnyCard::find().map(Self::Any))
    }

    pub fn name(&self) -> &str {
        match self {
            Self::Nvidia(card) => &card.name,
            Self::Any(card) => &card.name,
        }
    }

    /// None when the card has gone, as during a driver update.
    pub fn read(&mut self) -> Option<Reading> {
        let reading = match self {
            Self::Nvidia(card) => card.read(),
            Self::Any(card) => card.read(),
        };
        (reading != Reading::default()).then_some(reading)
    }
}

// ---------- NVIDIA ----------

type Device = *mut c_void;

#[repr(C)]
#[derive(Default)]
struct Utilization {
    gpu: u32,
    memory: u32,
}

#[repr(C)]
struct Memory {
    version: u32,
    total: u64,
    _reserved: u64,
    _free: u64,
    used: u64,
}

impl Default for Memory {
    fn default() -> Self {
        Self { version: size_of::<Self>() as u32 | 2 << 24, total: 0, _reserved: 0, _free: 0, used: 0 }
    }
}

/// `nvml.dll`, which comes with the driver. Every function returns 0 when it worked.
pub struct Nvidia {
    device: Device,
    name: String,
    temperature: unsafe extern "C" fn(Device, u32, *mut u32) -> i32,
    utilization: unsafe extern "C" fn(Device, *mut Utilization) -> i32,
    memory: unsafe extern "C" fn(Device, *mut Memory) -> i32,
    power: unsafe extern "C" fn(Device, *mut u32) -> i32,
}

// SAFETY: NVIDIA documents the library as thread-safe; the handle is only a reference into it.
unsafe impl Send for Nvidia {}

/// SAFETY: `T` has to be the function's real type.
unsafe fn function<T: Copy>(library: HMODULE, name: PCSTR) -> Option<T> {
    const { assert!(size_of::<T>() == size_of::<usize>()) };
    let address = unsafe { GetProcAddress(library, name) }?;
    Some(unsafe { std::mem::transmute_copy(&address) })
}

impl Nvidia {
    fn find() -> Option<Self> {
        // SAFETY: the types below are the ones in NVIDIA's nvml.h. The library stays loaded.
        unsafe {
            let library = LoadLibraryExW(w!("nvml.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok()?;
            let init: unsafe extern "C" fn() -> i32 = function(library, s!("nvmlInit_v2"))?;
            let count: unsafe extern "C" fn(*mut u32) -> i32 = function(library, s!("nvmlDeviceGetCount_v2"))?;
            let by_index: unsafe extern "C" fn(u32, *mut Device) -> i32 = function(library, s!("nvmlDeviceGetHandleByIndex_v2"))?;
            let get_name: unsafe extern "C" fn(Device, *mut c_char, u32) -> i32 = function(library, s!("nvmlDeviceGetName"))?;
            // The first version of this one counts reserved memory as used.
            let memory: unsafe extern "C" fn(Device, *mut Memory) -> i32 = function(library, s!("nvmlDeviceGetMemoryInfo_v2"))?;
            let mut cards = 0;
            if init() != 0 || count(&mut cards) != 0 {
                return None;
            }
            // With several, the one with the most memory is the one games run on.
            let device = (0..cards)
                .filter_map(|i| {
                    let mut device = std::ptr::null_mut();
                    (by_index(i, &mut device) == 0).then_some(device)
                })
                .max_by_key(|&device| ask(device, memory).map_or(0, |m| m.total))?;
            let mut text = [0 as c_char; 96];
            let named = get_name(device, text.as_mut_ptr(), text.len() as u32) == 0;
            text[text.len() - 1] = 0;
            Some(Self {
                device,
                name: if named { CStr::from_ptr(text.as_ptr()).to_string_lossy().into_owned() } else { "NVIDIA graphics card".into() },
                temperature: function(library, s!("nvmlDeviceGetTemperature"))?,
                utilization: function(library, s!("nvmlDeviceGetUtilizationRates"))?,
                memory,
                power: function(library, s!("nvmlDeviceGetPowerUsage"))?,
            })
        }
    }

    fn read(&self) -> Reading {
        const CORE: u32 = 0;
        let mut degrees = 0;
        // SAFETY: a valid device, and room for the answer.
        let temp = (unsafe { (self.temperature)(self.device, CORE, &mut degrees) } == 0).then_some(degrees as f32);
        let memory = ask(self.device, self.memory);
        Reading {
            load: ask(self.device, self.utilization).map(|u| u.gpu as f32),
            temp,
            watts: ask(self.device, self.power).map(|milliwatts| milliwatts as f32 / 1000.0),
            used: memory.as_ref().map(|m| (m.used as f64 / GIGABYTE) as f32),
            total: memory.map(|m| (m.total as f64 / GIGABYTE) as f32),
        }
    }
}

fn ask<T: Default>(device: Device, function: unsafe extern "C" fn(Device, *mut T) -> i32) -> Option<T> {
    let mut answer = T::default();
    // SAFETY: a valid device, and room for the answer.
    (unsafe { function(device, &mut answer) } == 0).then_some(answer)
}

// ---------- any card ----------

/// Temperature from the graphics part of Windows, the rest from the counters Task Manager shows.
pub struct AnyCard {
    adapter: Adapter,
    name: String,
    total: u64,
    counters: Option<Counters>,
}

struct Adapter {
    handle: u32,
    /// How the counters name this card: "luid_0x00000000_0x0000D3A5".
    tag: String,
}

impl Drop for Adapter {
    fn drop(&mut self) {
        // SAFETY: opened by `adapters`, closed once.
        unsafe { _ = D3DKMTCloseAdapter(&D3DKMT_CLOSEADAPTER { hAdapter: self.handle }) };
    }
}

impl Adapter {
    fn ask<T: Default>(&self, what: KMTQUERYADAPTERINFOTYPE) -> Option<T> {
        self.ask_with(what, T::default())
    }

    fn ask_with<T>(&self, what: KMTQUERYADAPTERINFOTYPE, mut answer: T) -> Option<T> {
        let mut query = D3DKMT_QUERYADAPTERINFO {
            hAdapter: self.handle,
            Type: what,
            pPrivateDriverData: (&raw mut answer).cast(),
            PrivateDriverDataSize: size_of::<T>() as u32,
        };
        // SAFETY: room for the answer, and its real size.
        unsafe { D3DKMTQueryAdapterInfo(&mut query) }.is_ok().then_some(answer)
    }

    /// A card that can draw, and not a stand-in: software drawing, or the made-up screens of streaming programs.
    fn is_real(&self) -> bool {
        const RENDERS: u32 = 1;
        const SOFTWARE: u32 = 1 << 2;
        const INDIRECT_DISPLAY: u32 = 1 << 6;
        self.ask::<u32>(KMTQAITYPE_ADAPTERTYPE).is_some_and(|kind| kind & (RENDERS | SOFTWARE | INDIRECT_DISPLAY) == RENDERS)
    }

    fn name(&self) -> Option<String> {
        // SAFETY: plain characters, for which zero is valid.
        let empty: D3DKMT_ADAPTERREGISTRYINFO = unsafe { std::mem::zeroed() };
        let info = self.ask_with(KMTQAITYPE_ADAPTERREGISTRYINFO, empty)?;
        let text = String::from_utf16_lossy(info.AdapterString.split(|&c| c == 0).next()?);
        (!text.trim().is_empty()).then(|| text.trim().to_owned())
    }

    fn temp(&self) -> Option<f32> {
        let data: D3DKMT_ADAPTER_PERFDATA = self.ask(KMTQAITYPE_ADAPTERPERFDATA)?;
        (1..2000).contains(&data.Temperature).then_some(data.Temperature as f32 / 10.0)
    }
}

fn adapters() -> Vec<Adapter> {
    let mut list = [D3DKMT_ADAPTERINFO::default(); 32];
    let mut query = D3DKMT_ENUMADAPTERS2 { NumAdapters: list.len() as u32, pAdapters: list.as_mut_ptr() };
    // SAFETY: room for the number of cards given.
    if unsafe { D3DKMTEnumAdapters2(&mut query) }.is_err() {
        return Vec::new();
    }
    let found = &list[..(query.NumAdapters as usize).min(list.len())];
    found.iter().map(|a| Adapter { handle: a.hAdapter, tag: tag(a.AdapterLuid) }).collect()
}

fn tag(id: LUID) -> String {
    format!("luid_0x{:08X}_0x{:08X}", id.HighPart, id.LowPart)
}

impl AnyCard {
    fn find() -> Option<Self> {
        let cards = adapters().into_iter().filter(Adapter::is_real).map(|adapter| {
            let total = adapter.ask::<D3DKMT_SEGMENTSIZEINFO>(KMTQAITYPE_GETSEGMENTSIZE).map_or(0, |s| s.DedicatedVideoMemorySize);
            (total, adapter)
        });
        let (total, adapter) = cards.max_by_key(|(total, _)| *total)?;
        let name = adapter.name().unwrap_or_else(|| "Graphics card".into());
        let counters = Counters::open(&adapter.tag);
        Some(Self { adapter, name, total, counters })
    }

    fn read(&mut self) -> Reading {
        let (load, used) = self.counters.as_mut().map_or((None, None), Counters::read);
        Reading {
            load,
            temp: self.adapter.temp(),
            watts: None,
            used: used.map(|bytes| (bytes / GIGABYTE) as f32),
            total: (self.total > 0).then_some((self.total as f64 / GIGABYTE) as f32),
        }
    }
}

struct Counters {
    query: PDH_HQUERY,
    engines: PDH_HCOUNTER,
    memory: PDH_HCOUNTER,
    tag: String,
}

// SAFETY: only used from one thread at a time, which is all these functions ask for.
unsafe impl Send for Counters {}

impl Drop for Counters {
    fn drop(&mut self) {
        // SAFETY: opened by `open`, closed once.
        unsafe { PdhCloseQuery(self.query) };
    }
}

impl Counters {
    fn open(tag: &str) -> Option<Self> {
        let mut query = PDH_HQUERY::default();
        // SAFETY: writes one handle.
        if unsafe { PdhOpenQueryW(PCWSTR::null(), 0, &mut query) } != 0 {
            return None;
        }
        let mut counters = Self { query, engines: PDH_HCOUNTER::default(), memory: PDH_HCOUNTER::default(), tag: tag.to_owned() };
        // SAFETY: the query is open; a failure leaves an empty handle, which `values` passes over.
        unsafe {
            PdhAddEnglishCounterW(query, w!(r"\GPU Engine(*)\Utilization Percentage"), 0, &mut counters.engines);
            PdhAddEnglishCounterW(query, w!(r"\GPU Adapter Memory(*)\Dedicated Usage"), 0, &mut counters.memory);
            PdhCollectQueryData(query);
        }
        Some(counters)
    }

    /// How busy the card is in percent, and the memory in use in bytes.
    fn read(&mut self) -> (Option<f32>, Option<f64>) {
        // SAFETY: an open query.
        if unsafe { PdhCollectQueryData(self.query) } != 0 {
            return (None, None);
        }
        let load = values(self.engines).map(|v| busiest_engine(&v, &self.tag));
        let used = values(self.memory).map(|v| v.iter().filter(|(name, _)| has(name, &self.tag)).map(|(_, bytes)| bytes).sum());
        (load, used)
    }
}

fn has(name: &str, tag: &str) -> bool {
    name.to_ascii_lowercase().contains(&tag.to_ascii_lowercase())
}

/// Names look like "pid_1234_luid_0x00000000_0x0000D3A5_phys_0_eng_0_engtype_3D": one for each program on each part of
/// the card. Like Task Manager, the busiest part is the answer.
fn busiest_engine(values: &[(String, f64)], tag: &str) -> f32 {
    let mut engines = std::collections::HashMap::<&str, f64>::new();
    for (name, value) in values.iter().filter(|(name, _)| has(name, tag)) {
        let engine = name.find("_phys_").map_or("", |at| &name[at..]);
        *engines.entry(engine).or_default() += value;
    }
    engines.into_values().fold(0.0, f64::max).min(100.0) as f32
}

fn values(counter: PDH_HCOUNTER) -> Option<Vec<(String, f64)>> {
    if counter.0.is_null() {
        return None;
    }
    let (mut bytes, mut count) = (0, 0);
    // SAFETY: the first call only asks for the size. The second gets that much room, aligned for the items in it.
    unsafe {
        if PdhGetFormattedCounterArrayW(counter, PDH_FMT_DOUBLE, &mut bytes, &mut count, None) != PDH_MORE_DATA {
            return None;
        }
        let mut room = vec![0u64; (bytes as usize).div_ceil(8)];
        let items = room.as_mut_ptr().cast::<PDH_FMT_COUNTERVALUE_ITEM_W>();
        if PdhGetFormattedCounterArrayW(counter, PDH_FMT_DOUBLE, &mut bytes, &mut count, Some(items)) != 0 {
            return None;
        }
        let items = std::slice::from_raw_parts(items, count as usize);
        Some(items.iter().filter(|i| i.FmtValue.CStatus <= 1).map(|i| (i.szName.to_string().unwrap_or_default(), i.FmtValue.Anonymous.doubleValue)).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adds_programs_up_and_takes_the_busiest_part() {
        let on = |pid, card, engine, value| (format!("pid_{pid}_luid_0x00000000_0x0000{card}_phys_0_eng_{engine}"), value);
        let values = [on(1, "d3a5", "0_engtype_3D", 30.0), on(2, "d3a5", "0_engtype_3D", 25.0), on(1, "d3a5", "1_engtype_Copy", 40.0), on(3, "FFFF", "0_engtype_3D", 90.0)];
        assert_eq!(busiest_engine(&values, &tag(LUID { LowPart: 0xD3A5, HighPart: 0 })), 55.0);
    }

    /// Needs a real card: `cargo test -p readings -- --ignored --nocapture both_routes`
    #[test]
    #[ignore]
    fn both_routes_agree() {
        for adapter in adapters() {
            println!("{} {:?} real: {} {:?}", adapter.tag, adapter.name(), adapter.is_real(), adapter.temp());
        }
        let (nvidia, mut any) = (Nvidia::find().expect("an NVIDIA card"), AnyCard::find().expect("a card"));
        println!("{} / {}", nvidia.name, any.name);
        for _ in 0..5 {
            std::thread::sleep(std::time::Duration::from_secs(1));
            let (a, start) = (nvidia.read(), std::time::Instant::now());
            let b = any.read();
            println!("NVIDIA  {a:?}\nWindows {b:?} in {:?}", start.elapsed());
            assert!((a.temp.unwrap() - b.temp.unwrap()).abs() < 3.0);
            assert!((a.total.unwrap() - b.total.unwrap()).abs() < 1.0 && (a.used.unwrap() - b.used.unwrap()).abs() < 1.5);
        }
    }
}
