//! The service itself. Windows starts it; started any other way, it ends at once. It has no arguments.
#![windows_subsystem = "windows"]

use std::ffi::c_void;
use std::sync::OnceLock;

use cputemp_service::{serve, Cpu, PawnIo, PIPE, PIPE_ACCESS, SERVICE};
use windows::core::{Owned, Result, HSTRING, PWSTR};
use windows::Win32::Foundation::{ERROR_CALL_NOT_IMPLEMENTED, HANDLE, NO_ERROR};
use windows::Win32::System::Services::{
    RegisterServiceCtrlHandlerExW, SetServiceStatus, StartServiceCtrlDispatcherW, SERVICE_ACCEPT_STOP,
    SERVICE_CONTROL_INTERROGATE, SERVICE_CONTROL_STOP, SERVICE_RUNNING, SERVICE_STATUS, SERVICE_STATUS_CURRENT_STATE,
    SERVICE_STATUS_HANDLE, SERVICE_STOPPED, SERVICE_TABLE_ENTRYW, SERVICE_WIN32_OWN_PROCESS,
};
use windows::Win32::System::Threading::{
    CreateEventW, ProcessChildProcessPolicy, ProcessExtensionPointDisablePolicy, ProcessImageLoadPolicy, SetEvent,
    SetProcessMitigationPolicy,
};

fn main() {
    give_up_what_is_not_needed();
    let mut name: Vec<u16> = SERVICE.encode_utf16().chain([0]).collect();
    let table = [
        SERVICE_TABLE_ENTRYW { lpServiceName: PWSTR(name.as_mut_ptr()), lpServiceProc: Some(service) },
        SERVICE_TABLE_ENTRYW::default(),
    ];
    if unsafe { StartServiceCtrlDispatcherW(table.as_ptr()) }.is_err() {
        std::process::exit(1);
    }
}

/// No other programs, and no code from other computers or low-trust programs.
fn give_up_what_is_not_needed() {
    for (policy, flags) in [
        (ProcessChildProcessPolicy, 1u32),
        (ProcessExtensionPointDisablePolicy, 1),
        // Not from the network, not from a low-trust program, and System32 first.
        (ProcessImageLoadPolicy, 7),
    ] {
        unsafe { _ = SetProcessMitigationPolicy(policy, (&raw const flags).cast(), size_of::<u32>()) };
    }
}

struct Stop(Owned<HANDLE>);
// An event may be set from any thread.
unsafe impl Send for Stop {}
unsafe impl Sync for Stop {}
static STOP: OnceLock<Stop> = OnceLock::new();

extern "system" fn service(_: u32, _: *mut PWSTR) {
    unsafe {
        let Ok(event) = CreateEventW(None, true, false, None) else { return };
        let stop = STOP.get_or_init(|| Stop(Owned::new(event)));
        let Ok(status) = RegisterServiceCtrlHandlerExW(&HSTRING::from(SERVICE), Some(control), None) else { return };
        report(status, SERVICE_RUNNING, SERVICE_ACCEPT_STOP, 0);
        let result = run(*stop.0);
        let code = result.map_or_else(|problem| problem.code().0 as u32 & 0xffff, |()| 0);
        report(status, SERVICE_STOPPED, 0, code);
    }
}

fn run(stop: HANDLE) -> Result<()> {
    // Dotdash does not install this on a processor it does not know.
    let cpu = Cpu::detect().ok_or(ERROR_CALL_NOT_IMPLEMENTED)?;
    serve(PIPE, PIPE_ACCESS, stop, cpu, PawnIo::open)
}

extern "system" fn control(control: u32, _: u32, _: *mut c_void, _: *mut c_void) -> u32 {
    match control {
        SERVICE_CONTROL_STOP => {
            if let Some(stop) = STOP.get() {
                unsafe { _ = SetEvent(*stop.0) };
            }
            NO_ERROR.0
        }
        SERVICE_CONTROL_INTERROGATE => NO_ERROR.0,
        _ => ERROR_CALL_NOT_IMPLEMENTED.0,
    }
}

fn report(handle: SERVICE_STATUS_HANDLE, state: SERVICE_STATUS_CURRENT_STATE, accepts: u32, code: u32) {
    let status = SERVICE_STATUS {
        dwServiceType: SERVICE_WIN32_OWN_PROCESS,
        dwCurrentState: state,
        dwControlsAccepted: accepts,
        dwWin32ExitCode: code,
        ..Default::default()
    };
    unsafe { _ = SetServiceStatus(handle, &status) };
}
