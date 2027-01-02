//! Front-to-back geometry only. Do not request titles, icons or window contents.
use super::{Monitor, Rect, geometry};
use crate::platform::windows::pin;
use std::mem::size_of_val;
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, RECT},
    Graphics::Dwm::{DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute},
    UI::WindowsAndMessaging::{
        EnumWindows, GWL_EXSTYLE, GetClassNameW, GetShellWindow, GetWindowLongW, GetWindowRect,
        GetWindowThreadProcessId, IsIconic, IsWindowVisible, WS_EX_LAYERED, WS_EX_NOACTIVATE,
        WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT,
    },
};

struct Candidates {
    monitor: Monitor,
    shell: HWND,
    bounds: Vec<Rect>,
}

pub(super) fn windows(monitor: Monitor) -> Vec<Rect> {
    let mut list = Candidates {
        monitor,
        // SAFETY: Borrow the shell handle only for comparison during this call.
        shell: unsafe { GetShellWindow() },
        bounds: Vec::new(),
    };
    // SAFETY: EnumWindows calls visit synchronously on this thread. The stack
    // value outlives every callback and is not touched until it returns.
    unsafe { EnumWindows(Some(visit), (&raw mut list) as LPARAM) };
    list.bounds
}

unsafe extern "system" fn visit(hwnd: HWND, data: LPARAM) -> i32 {
    // SAFETY: data is supplied only by windows() above. Window handles belong
    // to the system and may disappear; skip failed queries. No window messages
    // are sent to other processes.
    unsafe {
        let list = &mut *(data as *mut Candidates);
        let mut pid = 0;
        if hwnd == list.shell
            || IsWindowVisible(hwnd) == 0
            || IsIconic(hwnd) != 0
            || GetWindowThreadProcessId(hwnd, &mut pid) == 0
        {
            return 1;
        }
        // Keep all of our overlays out of the list except visible pins.
        if pid == std::process::id() {
            if !pin::owns(hwnd) {
                return 1;
            }
        } else {
            let style = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
            if style & (WS_EX_NOACTIVATE | WS_EX_TRANSPARENT) != 0 {
                return 1;
            }
            if style & WS_EX_TOOLWINDOW != 0
                && (style & WS_EX_LAYERED == 0
                    || style & WS_EX_TOPMOST == 0
                    || !pin::marked_for_picker(hwnd))
            {
                return 1;
            }
        }
        // Explorer can host the desktop in a second top-level worker window.
        // Treat empty desktop clicks as empty instead of confirming all pixels.
        let mut class = [0u16; 16];
        let n = GetClassNameW(hwnd, class.as_mut_ptr(), class.len() as i32);
        if n <= 0
            || ["WorkerW", "Progman"]
                .iter()
                .any(|name| class[..n as usize].iter().copied().eq(name.encode_utf16()))
        {
            return 1;
        }
        let mut cloaked = 0u32;
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED as u32,
            (&raw mut cloaked).cast(),
            size_of_val(&cloaked) as u32,
        );
        if cloaked != 0 {
            return 1;
        }
        let mut bounds = RECT::default();
        if DwmGetWindowAttribute(
            hwnd,
            DWMWA_EXTENDED_FRAME_BOUNDS as u32,
            (&raw mut bounds).cast(),
            size_of_val(&bounds) as u32,
        ) < 0
            && GetWindowRect(hwnd, &mut bounds) == 0
        {
            return 1;
        }
        if let Some(crop) = geometry::clip(list.monitor, bounds) {
            list.bounds.push(crop);
        }
    }
    1
}

#[cfg(test)]
mod tests;
