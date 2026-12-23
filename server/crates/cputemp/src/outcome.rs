use std::io;

/// How the administrator step ended. Its exit code is all that comes back from it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Done,
    Declined,
    Unsupported,
    NotAdministrator,
    NoDownload,
    WrongDownload,
    OldPawnIo,
    PawnIoFailed(u16),
    RestartToRead,
    NoReading,
    RestartToRemove,
    PawnIoStays,
    /// Windows refused something, with its error number.
    Windows(u16),
    /// An exit code this does not know, for example because the step was stopped.
    Stopped,
}

use Outcome::*;

/// Marks this crate's exit codes. The kind and Windows' error number follow.
const OURS: u32 = 0xd0 << 24;

impl Outcome {
    pub fn code(self) -> u32 {
        let (kind, number) = match self {
            Done => return 0,
            Declined => (1, 0),
            Unsupported => (2, 0),
            NotAdministrator => (3, 0),
            NoDownload => (4, 0),
            WrongDownload => (5, 0),
            OldPawnIo => (6, 0),
            PawnIoFailed(number) => (7, number),
            RestartToRead => (8, 0),
            NoReading => (9, 0),
            RestartToRemove => (10, 0),
            PawnIoStays => (11, 0),
            Windows(number) => (12, number),
            Stopped => (13, 0),
        };
        OURS | kind << 16 | u32::from(number)
    }

    pub fn from_code(code: u32) -> Self {
        let number = code as u16;
        match code >> 16 {
            0 if number == 0 => Done,
            0xd001 => Declined,
            0xd002 => Unsupported,
            0xd003 => NotAdministrator,
            0xd004 => NoDownload,
            0xd005 => WrongDownload,
            0xd006 => OldPawnIo,
            0xd007 => PawnIoFailed(number),
            0xd008 => RestartToRead,
            0xd009 => NoReading,
            0xd00a => RestartToRemove,
            0xd00b => PawnIoStays,
            0xd00c => Windows(number),
            _ => Stopped,
        }
    }

    /// In words for the user.
    pub fn into_result(self) -> Result<(), String> {
        Err(match self {
            Done => return Ok(()),
            Declined => "Windows didn’t get your OK, so the CPU temperature is as it was.".into(),
            Unsupported => "Dotdash can’t read this processor’s temperature.".into(),
            NotAdministrator => "Windows didn’t run this as an administrator, so nothing has changed.".into(),
            NoDownload => "PawnIO couldn’t be downloaded from GitHub. Check that this PC is online, then try again.".into(),
            WrongDownload => "The download wasn’t the file Dotdash expects, so it was thrown away. Try again later.".into(),
            OldPawnIo => {
                "This PC has an old version of PawnIO. Uninstall it in Windows’ Settings, under Apps, then try again.".into()
            }
            PawnIoFailed(number) => format!("PawnIO couldn’t be installed. Windows gave error {number}."),
            RestartToRead => "Almost done. Restart this PC, and the CPU temperature appears.".into(),
            NoReading => "Everything is installed, but there is no temperature yet. If it stays away, restart this PC.".into(),
            RestartToRemove => "The CPU temperature is off. Restart this PC to finish removing PawnIO, its driver.".into(),
            PawnIoStays => "The CPU temperature is off. PawnIO, its driver, is still installed because another program \
                            may need it. You can uninstall it in Windows’ Settings, under Apps."
                .into(),
            Windows(number) => format!("Windows refused a step of this, with error {number}. Restart this PC, then try again."),
            Stopped => "The administrator step stopped before it was done. Try again.".into(),
        })
    }
}

impl From<windows::core::Error> for Outcome {
    fn from(error: windows::core::Error) -> Self {
        Windows(error.code().0 as u16)
    }
}

impl From<io::Error> for Outcome {
    fn from(error: io::Error) -> Self {
        Windows(error.raw_os_error().unwrap_or_default() as u16)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exit_codes() {
        let all = [
            Done, Declined, Unsupported, NotAdministrator, NoDownload, WrongDownload, OldPawnIo, PawnIoFailed(1275),
            RestartToRead, NoReading, RestartToRemove, PawnIoStays, Windows(5), Stopped,
        ];
        for outcome in all {
            assert_eq!(Outcome::from_code(outcome.code()), outcome);
            let words = outcome.into_result().err().unwrap_or("Fine.".into());
            assert!(words.ends_with('.') && !words.contains("  "), "{words}");
        }
        // A crash, and being ended from the task manager.
        assert_eq!(Outcome::from_code(0xc000_0005), Stopped);
        assert_eq!(Outcome::from_code(1), Stopped);
    }
}
