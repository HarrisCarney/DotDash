//! The icon by the clock.
use std::sync::atomic::{AtomicIsize, AtomicU32, Ordering};

use windows::core::{w, Result, HSTRING, PCWSTR};
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{GetDpiForWindow, GetSystemMetricsForDpi};
use windows::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_SHOWTIP, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY, NIM_SETVERSION,
    NIN_SELECT, NOTIFYICONDATAW, NOTIFYICONDATAW_0, NOTIFYICON_VERSION_4,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyIcon, DestroyMenu, DestroyWindow,
    DispatchMessageW, GetCursorPos, GetMessageW, KillTimer, LoadImageW, PostMessageW, PostQuitMessage, RegisterClassW,
    RegisterWindowMessageW, SetForegroundWindow, SetMenuDefaultItem, SetTimer, TrackPopupMenu, TranslateMessage, HICON,
    IMAGE_ICON, LR_DEFAULTCOLOR, MF_CHECKED, MF_GRAYED, MF_SEPARATOR, MF_STRING, MSG, SM_CXSMICON, TPM_NONOTIFY,
    TPM_RETURNCMD, TPM_RIGHTBUTTON, WINDOW_EX_STYLE, WM_APP, WM_CLOSE, WM_CONTEXTMENU, WM_DESTROY, WM_DPICHANGED,
    WM_LBUTTONDBLCLK, WM_NULL, WM_TIMER, WNDCLASSW, WS_OVERLAPPED,
};

use crate::{api, apps, win};

const FROM_ICON: u32 = WM_APP + 1;
/// Enter or Space on the icon: NIN_SELECT with the "key" bit.
const KEY_SELECT: u32 = NIN_SELECT | 1;
const TRY_AGAIN: usize = 1;

const OPEN: usize = 1;
const STARTUP: usize = 2;
const QUIT: usize = 3;

/// What Windows broadcasts when the taskbar is new, as after Explorer crashed.
static NEW_TASKBAR: AtomicU32 = AtomicU32::new(0);
/// The hidden window behind the icon, or 0.
static WINDOW: AtomicIsize = AtomicIsize::new(0);

/// The same as choosing Quit, from any thread. `run` returns once the icon is gone.
pub fn close() {
    let window = HWND(WINDOW.load(Ordering::Relaxed) as _);
    if !window.is_invalid() {
        let _ = unsafe { PostMessageW(Some(window), WM_CLOSE, WPARAM(0), LPARAM(0)) };
    }
}

/// The address without "http://".
fn address() -> String {
    api::named_address().trim_start_matches("http://").to_string()
}

/// Shows the new address on the icon, from any thread.
pub fn renamed() {
    let window = HWND(WINDOW.load(Ordering::Relaxed) as _);
    if !window.is_invalid() {
        // The same as for a new taskbar: the icon that is there gets everything again.
        let _ = unsafe { PostMessageW(Some(window), NEW_TASKBAR.load(Ordering::Relaxed), WPARAM(0), LPARAM(0)) };
    }
}

/// Shows the icon and keeps the program running until Quit is chosen.
pub fn run() -> Result<()> {
    unsafe {
        NEW_TASKBAR.store(RegisterWindowMessageW(w!("TaskbarCreated")), Ordering::Relaxed);
        let program = GetModuleHandleW(None)?.into();
        let class = WNDCLASSW {
            lpfnWndProc: Some(on_message),
            hInstance: program,
            lpszClassName: w!("DotdashTray"),
            ..Default::default()
        };
        RegisterClassW(&class);
        // Never shown. Not a message-only window: those do not hear about a new taskbar.
        let window = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            class.lpszClassName,
            w!("Dotdash"),
            WS_OVERLAPPED,
            0,
            0,
            0,
            0,
            None,
            None,
            Some(program),
            None,
        )?;
        WINDOW.store(window.0 as isize, Ordering::Relaxed);
        add(window);
        let mut message = MSG::default();
        while GetMessageW(&mut message, None, 0, 0).0 > 0 {
            let _ = TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
    Ok(())
}

fn details(window: HWND) -> NOTIFYICONDATAW {
    let mut icon = NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: window,
        uID: 1,
        uFlags: NIF_MESSAGE | NIF_TIP | NIF_SHOWTIP | NIF_ICON,
        uCallbackMessage: FROM_ICON,
        Anonymous: NOTIFYICONDATAW_0 { uVersion: NOTIFYICON_VERSION_4 },
        ..Default::default()
    };
    let tip = format!("Dotdash: {}", address());
    for (to, from) in icon.szTip.iter_mut().take(127).zip(tip.encode_utf16()) {
        *to = from;
    }
    icon
}

/// The icon from this program's own file, in the size this screen uses.
unsafe fn picture(window: HWND) -> HICON {
    let program = GetModuleHandleW(None).map(HINSTANCE::from).ok();
    let size = GetSystemMetricsForDpi(SM_CXSMICON, GetDpiForWindow(window));
    let number_one = PCWSTR(std::ptr::without_provenance(1));
    LoadImageW(program, number_one, IMAGE_ICON, size, size, LR_DEFAULTCOLOR).map(|h| HICON(h.0)).unwrap_or_default()
}

unsafe fn add(window: HWND) {
    let mut icon = details(window);
    icon.hIcon = picture(window);
    // Windows also announces a new taskbar when only the screen's scaling changed, with the icon still there.
    if Shell_NotifyIconW(NIM_ADD, &icon).as_bool() || Shell_NotifyIconW(NIM_MODIFY, &icon).as_bool() {
        let _ = Shell_NotifyIconW(NIM_SETVERSION, &icon);
        let _ = KillTimer(Some(window), TRY_AGAIN);
    } else {
        // Right after signing in, the taskbar can still be busy.
        SetTimer(Some(window), TRY_AGAIN, 3000, None);
    }
    let _ = DestroyIcon(icon.hIcon); // the taskbar has its own copy
}

fn open_setup() {
    let _ = apps::open(&api::setup_address());
}

unsafe fn menu(window: HWND) {
    let Ok(menu) = CreatePopupMenu() else { return };
    let item = |flags, id, text: &str| {
        let _ = AppendMenuW(menu, flags, id, &HSTRING::from(text));
    };
    let starts = install::starts_with_windows();
    item(MF_STRING | MF_GRAYED, 0, &format!("Dotdash {}", env!("CARGO_PKG_VERSION")));
    item(MF_STRING | MF_GRAYED, 0, &address());
    item(MF_SEPARATOR, 0, "");
    item(MF_STRING, OPEN, "Open setup page");
    item(if starts { MF_STRING | MF_CHECKED } else { MF_STRING }, STARTUP, "Start with Windows");
    item(MF_SEPARATOR, 0, "");
    item(MF_STRING, QUIT, "Quit");
    let _ = SetMenuDefaultItem(menu, OPEN as u32, 0); // what a double-click does

    let mut at = POINT::default();
    let _ = GetCursorPos(&mut at);
    // Without these two, the menu would stay open after clicking elsewhere.
    let _ = SetForegroundWindow(window);
    let chosen = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON, at.x, at.y, None, window, None);
    let _ = PostMessageW(Some(window), WM_NULL, WPARAM(0), LPARAM(0));
    let _ = DestroyMenu(menu);
    match chosen.0 as usize {
        OPEN => open_setup(),
        STARTUP => {
            if let Err(problem) = install::set_starts_with_windows(!starts) {
                win::message_box(&format!("Windows would not change that: {problem}"));
            }
        }
        QUIT => {
            let _ = DestroyWindow(window);
        }
        _ => {}
    }
}

unsafe extern "system" fn on_message(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match message {
        FROM_ICON => match l.0 as u32 & 0xFFFF {
            WM_CONTEXTMENU => menu(window),
            WM_LBUTTONDBLCLK | KEY_SELECT => open_setup(),
            _ => {}
        },
        WM_TIMER => add(window),
        WM_DPICHANGED => {
            let mut icon = details(window);
            icon.hIcon = picture(window);
            let _ = Shell_NotifyIconW(NIM_MODIFY, &icon);
            let _ = DestroyIcon(icon.hIcon);
        }
        WM_DESTROY => {
            let _ = Shell_NotifyIconW(NIM_DELETE, &details(window));
            PostQuitMessage(0);
        }
        _ if message != 0 && message == NEW_TASKBAR.load(Ordering::Relaxed) => add(window),
        _ => return DefWindowProcW(window, message, w, l),
    }
    LRESULT(0)
}
