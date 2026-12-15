//! Minimal tray icon: status tooltip, IP display, single "Выход" action.
//!
//! Windows-only. A hidden message window owns the icon; the tooltip text is
//! built from [`crate::tray::tooltip`]. The mouse-fallback mode is part of
//! that tooltip, so the degradation is always visible to the user (spec:
//! not silent).

#![cfg(windows)]

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use windows::core::PCWSTR;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW,
    GetCursorPos, GetMessageW, GetWindowLongPtrW, PostMessageW, PostQuitMessage, RegisterClassW,
    SetForegroundWindow, SetWindowLongPtrW, TrackPopupMenu, GWLP_USERDATA, HMENU, MF_BYCOMMAND,
    MF_STRING, MSG, TPM_RIGHTBUTTON, WINDOW_EX_STYLE, WINDOW_STYLE, WM_APP, WM_CLOSE, WM_COMMAND,
    WM_CONTEXTMENU, WM_DESTROY, WM_RBUTTONUP, WNDCLASSW,
};

use crate::tray::{tooltip, TrayStatus, MENU_EXIT};

/// UTF-16 with a trailing null, for PCWSTR literals without the `w!` macro
/// (it lives in the windows-strings crate, not re-exported here).
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// `WM_APP`-based callback id for the tray icon.
const WM_APP_ICON: u32 = WM_APP + 1;
/// Menu command id for "Выход".
const IDM_EXIT: usize = 1001;

/// Build and show the tray icon; blocks in the message loop until the user
/// picks "Выход". `exit_requested` is flipped in that case; the main loop
/// observes it and shuts the process down.
pub fn run_tray(
    pc_name: &str,
    ip: &str,
    pen_mode_label: &str,
    exit_requested: Arc<AtomicBool>,
) -> Result<(), windows::core::Error> {
    unsafe {
        let class_name = wide("LenovoTabScreenTray");
        let window_name = wide("Lenovo Tab Screen");
        let hinstance = GetModuleHandleW(None)?;
        let wc = WNDCLASSW {
            lpfnWndProc: Some(tray_wnd_proc),
            lpszClassName: PCWSTR(class_name.as_ptr()),
            hInstance: hinstance.into(),
            ..Default::default()
        };
        RegisterClassW(&wc);

        // The window itself is never shown; it exists to receive tray
        // callback messages.
        let hwnd = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            PCWSTR(class_name.as_ptr()),
            PCWSTR(window_name.as_ptr()),
            WINDOW_STYLE(0),
            0,
            0,
            0,
            0,
            None,
            None,
            hinstance,
            None,
        )?;

        let tip = tooltip(TrayStatus::Waiting, pc_name, ip, pen_mode_label);
        let mut nid = NOTIFYICONDATAW {
            hWnd: hwnd,
            uFlags: NIF_MESSAGE | NIF_TIP,
            uCallbackMessage: WM_APP_ICON,
            ..Default::default()
        };
        // Copy the tooltip into the fixed-size WCHAR array, truncating if the
        // text exceeds the tray's 128-char capacity.
        let cap = nid.szTip.len();
        for (i, ch) in tip.encode_utf16().take(cap - 1).enumerate() {
            nid.szTip[i] = ch;
        }
        if Shell_NotifyIconW(NIM_ADD, &nid).as_bool() {
            // Trayed successfully; hand the exit flag to the window proc.
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, Arc::into_raw(exit_requested) as isize);

            // Message loop; returns when the user picks "Выход" (the
            // wnd_proc posts WM_DESTROY → PostQuitMessage in response).
            let mut msg = MSG::default();
            while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                DispatchMessageW(&mut msg);
            }
            Ok(())
        } else {
            Err(windows::core::Error::from_win32())
        }
    }
}

unsafe extern "system" fn tray_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        // Tray callback: LOWORD(lparam) is the mouse event.
        WM_APP_ICON => {
            let event = lparam.0 as u32 & 0xFFFF;
            if event == WM_RBUTTONUP || event == WM_CONTEXTMENU {
                show_context_menu(hwnd);
            }
            LRESULT(0)
        }
        WM_COMMAND => {
            let id = wparam.0 as usize & 0xFFFF;
            if id == IDM_EXIT {
                // Read the flag stashed at GWLP_USERDATA and flip it.
                let flag_ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA);
                if flag_ptr != 0 {
                    let flag = Arc::from_raw(flag_ptr as *const AtomicBool);
                    flag.store(true, Ordering::SeqCst);
                    std::mem::forget(flag); // the window owns it until destroy
                }
                PostMessageW(hwnd, WM_CLOSE, WPARAM(0), LPARAM(0));
            }
            LRESULT(0)
        }
        WM_CLOSE => {
            DestroyWindow(hwnd).ok();
            LRESULT(0)
        }
        WM_DESTROY => {
            let nid = NOTIFYICONDATAW {
                hWnd: hwnd,
                ..Default::default()
            };
            let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
            let flag_ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA);
            if flag_ptr != 0 {
                drop(Arc::from_raw(flag_ptr as *const AtomicBool));
            }
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

unsafe fn show_context_menu(hwnd: HWND) {
    let menu: HMENU = match CreatePopupMenu() {
        Ok(m) => m,
        Err(_) => return,
    };
    let exit_label: Vec<u16> = MENU_EXIT.encode_utf16().chain(std::iter::once(0)).collect();
    let _ = AppendMenuW(
        menu,
        MF_BYCOMMAND | MF_STRING,
        IDM_EXIT,
        PCWSTR(exit_label.as_ptr()),
    );
    let mut pt = Default::default();
    let _ = GetCursorPos(&mut pt);
    // TrackPopupMenu needs the window foreground to dismiss on outside click.
    let _ = SetForegroundWindow(hwnd);
    let _ = TrackPopupMenu(menu, TPM_RIGHTBUTTON, pt.x, pt.y, 0, hwnd, None);
}
