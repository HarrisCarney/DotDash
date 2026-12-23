use std::mem;
use std::time::{Duration, Instant};

use windows::core::{Error, Owned, Result, HSTRING};
use windows::Win32::Foundation::{ERROR_IO_PENDING, HANDLE, WAIT_EVENT, WAIT_OBJECT_0, WAIT_TIMEOUT};
use windows::Win32::Storage::FileSystem::{
    WriteFile, FILE_FLAG_FIRST_PIPE_INSTANCE, FILE_FLAG_OVERLAPPED, PIPE_ACCESS_OUTBOUND,
};
use windows::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, PIPE_READMODE_BYTE, PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE,
    PIPE_UNLIMITED_INSTANCES, PIPE_WAIT,
};
use windows::Win32::System::Threading::{CreateEventW, WaitForMultipleObjects, WaitForSingleObject, INFINITE};
use windows::Win32::System::IO::{CancelIoEx, GetOverlappedResult, GetOverlappedResultEx, OVERLAPPED};

use crate::{Access, Cpu, Driver};

/// Windows only lets administrators and the system create names that start like this, so no other program can pose as
/// the service.
pub const PIPE: &str = r"\\.\pipe\ProtectedPrefix\Administrators\DotdashCpuTemp";

/// Everything for the system. People signed in at this PC may read, and neither write nor add a pipe of the same name.
pub const PIPE_ACCESS: &str = "D:P(A;;FA;;;SY)(A;;0x120089;;;IU)";

/// `DCT1`, then thousandths of a degree. The 1 is this format's version.
pub type Message = [u8; 8];

const MARK: [u8; 4] = *b"DCT1";
const NOTHING: i32 = i32::MIN;

/// However many programs ask, the driver is used about once a second.
const FRESH: Duration = Duration::from_millis(900);
/// After this long without a question, let go of the driver. Milliseconds.
const IDLE: u32 = 3_000;

fn encode(temperature: Option<f32>) -> Message {
    let value = temperature.map_or(NOTHING, |t| (t * 1000.0).round() as i32);
    let mut message = [0; 8];
    message[..4].copy_from_slice(&MARK);
    message[4..].copy_from_slice(&value.to_le_bytes());
    message
}

pub fn decode(message: &Message) -> Option<f32> {
    let (mark, value) = message.split_at(4);
    let value = i32::from_le_bytes(value.try_into().ok()?);
    (mark == MARK && value != NOTHING).then_some(value as f32 / 1000.0)
}

/// Answers everyone who opens the pipe with the temperature, until `stop` is set.
pub fn serve<D: Driver>(
    name: &str,
    access: &str,
    stop: HANDLE,
    cpu: Cpu,
    open: impl Fn(Cpu) -> Option<D>,
) -> Result<()> {
    let name = HSTRING::from(name);
    let access = Access::new(access)?;
    let arrived = unsafe { Owned::new(CreateEventW(None, true, false, None)?) };
    let mut driver = None;
    let mut last: Option<(Instant, Option<f32>)> = None;
    let mut next = listen(&name, &access, true)?;

    while unsafe { WaitForSingleObject(stop, 0) } == WAIT_TIMEOUT {
        let mut waiting = OVERLAPPED { hEvent: *arrived, ..Default::default() };
        let connected = unsafe { ConnectNamedPipe(*next, Some(&mut waiting)) };
        // Any other answer means that someone is here already, or was. If they left, sending fails and nothing is lost.
        if connected.is_err_and(|e| e.code() == ERROR_IO_PENDING.to_hresult()) {
            loop {
                let limit = if driver.is_some() { IDLE } else { INFINITE };
                match unsafe { WaitForMultipleObjects(&[stop, *arrived], false, limit) } {
                    WAIT_EVENT(1) => break,
                    WAIT_TIMEOUT => driver = None,
                    other => {
                        let problem = Error::from_thread();
                        take_back(*next, &waiting);
                        return if other == WAIT_OBJECT_0 { Ok(()) } else { Err(problem) };
                    }
                }
            }
        }

        // The next pipe is there before this one closes, so the name always exists.
        let client = mem::replace(&mut next, listen(&name, &access, false)?);
        let temperature = match last {
            Some((at, temperature)) if at.elapsed() < FRESH => temperature,
            _ => {
                driver = driver.or_else(|| open(cpu));
                let temperature = driver.as_mut().and_then(|d| cpu.temperature(d));
                if temperature.is_none() {
                    // Start afresh next time. PawnIO may have been installed or updated since.
                    driver = None;
                }
                last = Some((Instant::now(), temperature));
                temperature
            }
        };
        // Fits in the pipe's buffer, so nobody can hold this up by not reading. What was sent stays readable after
        // this side closes.
        let message = encode(temperature);
        let mut sending = OVERLAPPED::default();
        let started = unsafe { WriteFile(*client, Some(&message), None, Some(&mut sending)) };
        _ = finish(*client, started, &sending, Duration::from_millis(100));
    }
    Ok(())
}

fn listen(name: &HSTRING, access: &Access, first: bool) -> Result<Owned<HANDLE>> {
    let mut mode = PIPE_ACCESS_OUTBOUND | FILE_FLAG_OVERLAPPED;
    if first {
        mode |= FILE_FLAG_FIRST_PIPE_INSTANCE;
    }
    let kind = PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS;
    unsafe {
        let pipe = CreateNamedPipeW(name, mode, kind, PIPE_UNLIMITED_INSTANCES, 64, 0, 0, Some(&access.attributes()));
        if pipe.is_invalid() {
            return Err(Error::from_thread());
        }
        Ok(Owned::new(pipe))
    }
}

/// Waits for a started read or write, at most `limit`. Afterwards Windows no longer uses its memory, whatever happened.
pub fn finish(file: HANDLE, started: Result<()>, overlapped: &OVERLAPPED, limit: Duration) -> Result<u32> {
    if let Err(problem) = started {
        if problem.code() != ERROR_IO_PENDING.to_hresult() {
            return Err(problem);
        }
    }
    let mut moved = 0;
    let done = unsafe { GetOverlappedResultEx(file, overlapped, &mut moved, limit.as_millis() as u32, false) };
    if done.is_err() {
        take_back(file, overlapped);
    }
    done.map(|()| moved)
}

fn take_back(file: HANDLE, overlapped: &OVERLAPPED) {
    let mut moved = 0;
    unsafe {
        _ = CancelIoEx(file, Some(overlapped));
        _ = GetOverlappedResult(file, overlapped, &mut moved, true);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages() {
        for temperature in [None, Some(38.0), Some(45.125)] {
            assert_eq!(decode(&encode(temperature)), temperature);
        }
        assert_eq!(decode(&[0; 8]), None);
        assert_eq!(decode(b"DCT2\0\0\0\0"), None);
    }
}
