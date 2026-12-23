//! Message boxes, the only windows this program ever shows. Tests print them instead.

#[cfg(not(any(test, feature = "testing")))]
mod windows_ones {
    use windows::{core::HSTRING, Win32::UI::WindowsAndMessaging::*};

    fn show(text: &str, style: MESSAGEBOX_STYLE) -> MESSAGEBOX_RESULT {
        unsafe { MessageBoxW(None, &HSTRING::from(text), &HSTRING::from("Dotdash"), style | MB_SETFOREGROUND) }
    }

    pub fn say(text: &str) {
        show(text, MB_OK | MB_ICONINFORMATION);
    }

    /// None when the person changed their mind altogether.
    pub fn ask(text: &str) -> Option<bool> {
        match show(text, MB_YESNOCANCEL | MB_ICONQUESTION) {
            IDYES => Some(true),
            IDNO => Some(false),
            _ => None,
        }
    }
}
#[cfg(not(any(test, feature = "testing")))]
pub use windows_ones::*;

#[cfg(any(test, feature = "testing"))]
pub fn say(text: &str) {
    println!("SAYS: {}", text.replace('\n', " "));
}

#[cfg(any(test, feature = "testing"))]
pub fn ask(text: &str) -> Option<bool> {
    say(text);
    match std::env::var("DOTDASH_TEST_ANSWER").as_deref() {
        Ok("yes") => Some(true),
        Ok("no") => Some(false),
        _ => None,
    }
}
