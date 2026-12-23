//! Windows' list of services, and ours in it.
use std::ffi::c_void;
use std::path::Path;
use std::thread::sleep;
use std::time::{Duration, Instant};

use cputemp_service::SERVICE;
use windows::core::{w, Owned, Result, HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::{ERROR_SERVICE_DOES_NOT_EXIST, ERROR_SERVICE_EXISTS, ERROR_TIMEOUT};
use windows::Win32::System::Services::{
    ChangeServiceConfig2W, ChangeServiceConfigW, ControlService, CreateServiceW, DeleteService, OpenSCManagerW,
    OpenServiceW, QueryServiceStatus, StartServiceW, SC_ACTION, SC_ACTION_NONE, SC_ACTION_RESTART, SC_HANDLE,
    SC_MANAGER_CONNECT, SC_MANAGER_CREATE_SERVICE, SERVICE_ALL_ACCESS, SERVICE_AUTO_START, SERVICE_CONFIG,
    SERVICE_CONFIG_DESCRIPTION, SERVICE_CONFIG_FAILURE_ACTIONS, SERVICE_CONFIG_FAILURE_ACTIONS_FLAG,
    SERVICE_CONFIG_REQUIRED_PRIVILEGES_INFO, SERVICE_CONTROL_STOP, SERVICE_DESCRIPTIONW, SERVICE_ERROR_NORMAL,
    SERVICE_FAILURE_ACTIONSW, SERVICE_FAILURE_ACTIONS_FLAG, SERVICE_QUERY_STATUS, SERVICE_REQUIRED_PRIVILEGES_INFOW,
    SERVICE_RUNNING, SERVICE_STATUS, SERVICE_STATUS_CURRENT_STATE, SERVICE_STOPPED, SERVICE_WIN32_OWN_PROCESS,
};

/// Works without administrator rights.
pub fn installed() -> bool {
    matches!(open(SC_MANAGER_CONNECT, SERVICE_QUERY_STATUS), Ok(Some(_)))
}

/// `None` when there is no such service.
fn open(manager: u32, service: u32) -> Result<Option<Owned<SC_HANDLE>>> {
    unsafe {
        let manager = Owned::new(OpenSCManagerW(PCWSTR::null(), PCWSTR::null(), manager)?);
        match OpenServiceW(*manager, &HSTRING::from(SERVICE), service) {
            Ok(service) => Ok(Some(Owned::new(service))),
            Err(problem) if problem.code() == ERROR_SERVICE_DOES_NOT_EXIST.to_hresult() => Ok(None),
            Err(problem) => Err(problem),
        }
    }
}

/// Adds the service, or puts an existing one right.
pub fn install(exe: &Path) -> Result<()> {
    let command = command_line(exe);
    let name = w!("Dotdash CPU temperature");
    unsafe {
        let manager = Owned::new(OpenSCManagerW(
            PCWSTR::null(),
            PCWSTR::null(),
            SC_MANAGER_CONNECT | SC_MANAGER_CREATE_SERVICE,
        )?);
        let none = PCWSTR::null();
        // No account named means the system's, the only one besides administrators that PawnIO answers.
        let created = CreateServiceW(
            *manager,
            &HSTRING::from(SERVICE),
            name,
            SERVICE_ALL_ACCESS,
            SERVICE_WIN32_OWN_PROCESS,
            SERVICE_AUTO_START,
            SERVICE_ERROR_NORMAL,
            &command,
            none,
            None,
            none,
            none,
            none,
        );
        let service = match created {
            Ok(service) => Owned::new(service),
            Err(problem) if problem.code() == ERROR_SERVICE_EXISTS.to_hresult() => {
                let service = Owned::new(OpenServiceW(*manager, &HSTRING::from(SERVICE), SERVICE_ALL_ACCESS)?);
                ChangeServiceConfigW(
                    *service,
                    SERVICE_WIN32_OWN_PROCESS,
                    SERVICE_AUTO_START,
                    SERVICE_ERROR_NORMAL,
                    &command,
                    none,
                    None,
                    none,
                    w!("LocalSystem"),
                    none,
                    name,
                )?;
                service
            }
            Err(problem) => return Err(problem),
        };

        let mut words: Vec<u16> =
            "Reads the CPU's temperature through PawnIO for Dotdash, and nothing else.\0".encode_utf16().collect();
        let description = SERVICE_DESCRIPTIONW { lpDescription: PWSTR(words.as_mut_ptr()) };
        set(*service, SERVICE_CONFIG_DESCRIPTION, &description)?;
        // Of all the system's privileges, only the one every program has. A list ends with an empty text.
        let mut only: Vec<u16> = "SeChangeNotifyPrivilege\0\0".encode_utf16().collect();
        let privileges = SERVICE_REQUIRED_PRIVILEGES_INFOW { pmszRequiredPrivileges: PWSTR(only.as_mut_ptr()) };
        set(*service, SERVICE_CONFIG_REQUIRED_PRIVILEGES_INFO, &privileges)?;
        // After a failure, start again twice in a day, then stay off.
        let again = |delay| SC_ACTION { Type: SC_ACTION_RESTART, Delay: delay };
        let mut actions = [again(5_000), again(60_000), SC_ACTION { Type: SC_ACTION_NONE, Delay: 0 }];
        let failures = SERVICE_FAILURE_ACTIONSW {
            dwResetPeriod: 24 * 60 * 60,
            cActions: actions.len() as u32,
            lpsaActions: actions.as_mut_ptr(),
            ..Default::default()
        };
        set(*service, SERVICE_CONFIG_FAILURE_ACTIONS, &failures)?;
        let also_errors = SERVICE_FAILURE_ACTIONS_FLAG { fFailureActionsOnNonCrashFailures: true.into() };
        set(*service, SERVICE_CONFIG_FAILURE_ACTIONS_FLAG, &also_errors)
    }
}

/// Without quotes, Windows would try `C:\Program.exe` first.
fn command_line(exe: &Path) -> HSTRING {
    HSTRING::from(format!("\"{}\"", exe.display()))
}

fn set<T>(service: SC_HANDLE, what: SERVICE_CONFIG, value: &T) -> Result<()> {
    unsafe { ChangeServiceConfig2W(service, what, Some((&raw const *value).cast::<c_void>())) }
}

pub fn start() -> Result<()> {
    let Some(service) = open(SC_MANAGER_CONNECT, SERVICE_ALL_ACCESS)? else {
        return Err(ERROR_SERVICE_DOES_NOT_EXIST.into());
    };
    unsafe { StartServiceW(*service, None)? };
    wait(*service, SERVICE_RUNNING)
}

/// Fine if there is none, or it is not running.
pub fn stop() -> Result<()> {
    match open(SC_MANAGER_CONNECT, SERVICE_ALL_ACCESS)? {
        Some(service) => halt(*service),
        None => Ok(()),
    }
}

/// Fine if there is none.
pub fn remove() -> Result<()> {
    let Some(service) = open(SC_MANAGER_CONNECT, SERVICE_ALL_ACCESS)? else { return Ok(()) };
    let stopped = halt(*service);
    unsafe { DeleteService(*service)? };
    stopped
}

fn halt(service: SC_HANDLE) -> Result<()> {
    let mut status = SERVICE_STATUS::default();
    // This fails when it is not running. What counts is that it has stopped.
    unsafe { _ = ControlService(service, SERVICE_CONTROL_STOP, &mut status) };
    wait(service, SERVICE_STOPPED)
}

fn wait(service: SC_HANDLE, state: SERVICE_STATUS_CURRENT_STATE) -> Result<()> {
    let start = Instant::now();
    loop {
        let mut status = SERVICE_STATUS::default();
        unsafe { QueryServiceStatus(service, &mut status)? };
        if status.dwCurrentState == state {
            return Ok(());
        }
        if start.elapsed() > Duration::from_secs(10) {
            return Err(ERROR_TIMEOUT.into());
        }
        sleep(Duration::from_millis(100));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quoted() {
        let exe = Path::new(r"C:\Program Files\Dotdash\dotdash-cputemp.exe");
        assert_eq!(command_line(exe), r#""C:\Program Files\Dotdash\dotdash-cputemp.exe""#);
    }
}
