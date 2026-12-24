//! Place GPUI's transparent editor using physical Win32 coordinates.
use super::Monitor;
use crate::ui::editor::Editor;
use gpui::{AsyncApp, WindowHandle};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows_sys::Win32::{
    Foundation::{HWND, POINT, RECT},
    Graphics::Gdi::ClientToScreen,
    UI::WindowsAndMessaging::*,
};

fn handle(editor: WindowHandle<Editor>, cx: &mut AsyncApp) -> Option<HWND> {
    // Release the GPUI borrow before operations that can synchronously route
    // focus, move and resize notifications back into the application.
    editor
        .update(cx, |_, window, _| {
            match HasWindowHandle::window_handle(window).ok()?.as_raw() {
                RawWindowHandle::Win32(handle) => Some(handle.hwnd.get() as HWND),
                _ => None,
            }
        })
        .ok()
        .flatten()
}

pub(crate) fn focus_editor(editor: WindowHandle<Editor>, cx: &mut AsyncApp) {
    let Some(hwnd) = handle(editor, cx) else {
        return;
    };
    // SAFETY: Only focus our own window, without synthesizing key presses
    // or reapplying the initial GPUI placement of a hidden popup.
    unsafe {
        if IsIconic(hwnd) != 0 {
            ShowWindow(hwnd, SW_RESTORE);
        }
        SetForegroundWindow(hwnd);
    }
}

pub(crate) fn hide_editor(editor: WindowHandle<Editor>, cx: &mut AsyncApp) -> bool {
    let Some(hwnd) = handle(editor, cx) else {
        return false;
    };
    // SAFETY: This is the live editor HWND on its creating thread. No handle
    // is retained across the background capture.
    unsafe {
        ShowWindow(hwnd, SW_HIDE);
        IsWindowVisible(hwnd) == 0
    }
}

pub(crate) fn show_editor(
    editor: WindowHandle<Editor>,
    monitor: Monitor,
    cx: &mut AsyncApp,
) -> bool {
    let Some(hwnd) = handle(editor, cx) else {
        return false;
    };
    let [x, y] = monitor.origin;
    let [w, h] = monitor.size;
    // SAFETY: Reacquired from the current window on the UI thread. An
    // overlapped Win32 window can have an implicit caption even for a GPUI
    // popup. Remove its non-client border before setting the physical rect.
    unsafe {
        let style = GetWindowLongW(hwnd, GWL_STYLE) as u32;
        let borderless = (style & !(WS_CAPTION | WS_THICKFRAME)) | WS_POPUP;
        if style != borderless {
            SetWindowLongW(hwnd, GWL_STYLE, borderless as i32);
        }
        // A synchronous WM_DPICHANGED may apply a suggested rectangle
        // while moving from the default display. Correct it once at the new DPI.
        for _ in 0..2 {
            if SetWindowPos(
                hwnd,
                HWND_TOPMOST,
                x,
                y,
                w as i32,
                h as i32,
                SWP_FRAMECHANGED | SWP_SHOWWINDOW,
            ) == 0
            {
                return false;
            }
            let mut origin = POINT::default();
            let mut client = RECT::default();
            if ClientToScreen(hwnd, &mut origin) != 0
                && GetClientRect(hwnd, &mut client) != 0
                && [origin.x, origin.y] == monitor.origin
                && [client.right, client.bottom] == [w as i32, h as i32]
            {
                SetForegroundWindow(hwnd);
                return IsWindowVisible(hwnd) != 0;
            }
        }
        false
    }
}
