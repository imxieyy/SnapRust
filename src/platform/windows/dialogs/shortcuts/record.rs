//! Only the dialog's record button accepts raw keystrokes. It never installs
//! a hook or changes any other window's input handling.
use super::{RECORD, STATUS, recorded, set, settings};
use crate::platform::keys;
use std::{cell::Cell, ptr::null_mut};
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, WPARAM},
    UI::{
        Input::KeyboardAndMouse::*,
        Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
        WindowsAndMessaging::*,
    },
};

thread_local! {
    // Both the tray and modal dialog dispatch on this thread. The subclass
    // clears the handle at WM_NCDESTROY, before another window can reuse it.
    static DIALOG: Cell<HWND> = const { Cell::new(null_mut()) };
    static RECORDING: Cell<bool> = const { Cell::new(false) };
}

pub(super) fn attach(hwnd: HWND) -> bool {
    // SAFETY: The button belongs to this modal dialog. The subclass stores
    // no Rust pointers and is removed when Windows destroys the button.
    unsafe {
        if SetWindowSubclass(GetDlgItem(hwnd, RECORD), Some(button), 1, 0) == 0 {
            return false;
        }
    }
    DIALOG.set(hwnd);
    true
}

pub(super) fn start(hwnd: HWND) {
    // SAFETY: Called only from our dialog, on its owning thread.
    unsafe { SetFocus(GetDlgItem(hwnd, RECORD)) };
    RECORDING.set(true);
    set(hwnd, RECORD, "取消录制");
    set(
        hwnd,
        STATUS,
        "请按新快捷键，成功后自动保存。Esc 取消录制，Delete 清除绑定。",
    );
}

pub(super) fn stop(hwnd: HWND) -> bool {
    if !RECORDING.replace(false) {
        return false;
    }
    set(hwnd, RECORD, "录制按键");
    set(hwnd, STATUS, "已取消录制，原快捷键保持不变。");
    true
}

// Windows delivers already-registered combinations to the tray as WM_HOTKEY.
// Consume them throughout the modal loop to avoid triggering a capture or pin.
pub(super) fn forward(slot: usize) -> bool {
    let hwnd = DIALOG.get();
    if hwnd.is_null() {
        return false;
    }
    if RECORDING.get() && slot < settings::GLOBAL_COUNT {
        let chord = settings::current(slot);
        if !chord.is_empty() {
            recorded(hwnd, &chord);
        }
    }
    true
}

fn chord(key: u16, modifiers: [bool; 4]) -> Option<String> {
    let mut value = String::new();
    for ((prefix, _), held) in keys::MODIFIERS.into_iter().zip(modifiers) {
        if held {
            value.push_str(prefix);
        }
    }
    match key {
        VK_A..=VK_Z | VK_0..=VK_9 => value.push((key as u8).to_ascii_lowercase() as char),
        VK_F1..=VK_F19 => value.push_str(&format!("f{}", key - VK_F1 + 1)),
        _ => return None,
    }
    Some(value)
}

fn key_down(hwnd: HWND, key: u16) {
    match key {
        VK_ESCAPE => {
            stop(hwnd);
        }
        VK_BACK | VK_DELETE => recorded(hwnd, ""),
        VK_SHIFT | VK_CONTROL | VK_MENU | VK_LWIN | VK_RWIN | VK_LSHIFT..=VK_RMENU => {}
        _ => {
            // SAFETY: Read only the modifier state in this thread's message
            // queue for the key being handled. No asynchronous polling.
            let down = |vk: u16| unsafe { GetKeyState(vk.into()) < 0 };
            let mods = [
                down(VK_CONTROL),
                down(VK_MENU),
                down(VK_SHIFT),
                down(VK_LWIN) || down(VK_RWIN),
            ];
            if let Some(value) = chord(key, mods) {
                recorded(hwnd, &value);
            } else {
                set(
                    hwnd,
                    STATUS,
                    "请用字母、数字或 F1–F19，可搭配修饰键。按 Esc 取消录制。",
                );
            }
        }
    }
}

unsafe extern "system" fn button(
    hwnd: HWND,
    msg: u32,
    wp: WPARAM,
    lp: LPARAM,
    id: usize,
    _data: usize,
) -> LRESULT {
    // SAFETY: Dispatch stays on the installing UI thread. Pass untouched
    // parameters down the chain outside recording, including destruction.
    std::panic::catch_unwind(|| unsafe {
        if msg == WM_NCDESTROY {
            DIALOG.set(null_mut());
            RECORDING.set(false);
            RemoveWindowSubclass(hwnd, Some(button), id);
        } else if RECORDING.get() {
            let owner = DIALOG.get();
            match msg {
                WM_KILLFOCUS => {
                    stop(owner);
                }
                WM_GETDLGCODE if wp != VK_TAB as usize => return DLGC_WANTALLKEYS as isize,
                WM_KEYDOWN | WM_SYSKEYDOWN => {
                    if lp & (1 << 30) == 0 {
                        key_down(owner, wp as u16);
                    }
                    return 0;
                }
                WM_CHAR | WM_SYSCHAR => return 0,
                _ => {}
            }
        }
        DefSubclassProc(hwnd, msg, wp, lp)
    })
    .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recorded_keys_follow_windows_storage_order() {
        assert_eq!(
            chord(VK_1, [true, false, true, false]).as_deref(),
            Some("ctrl-shift-1")
        );
        assert_eq!(
            chord(VK_L, [true, true, false, false]).as_deref(),
            Some("ctrl-alt-l")
        );
        assert_eq!(chord(VK_F19, [false; 4]).as_deref(), Some("f19"));
        assert!(chord(VK_F20, [false; 4]).is_none());
        assert!(chord(VK_ESCAPE, [false; 4]).is_none());
        assert!(!forward(0));
    }
}
