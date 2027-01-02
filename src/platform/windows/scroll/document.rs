//! Clicking the page transfers keyboard focus away from the toolbar, even
//! at the bottom of a document where no further frame changes arrive.
use super::Region;
use std::cell::Cell;
use windows_sys::Win32::{
    Foundation::{HWND, POINT},
    System::Threading::{AttachThreadInput, GetCurrentThreadId},
    UI::{
        Input::KeyboardAndMouse::{
            GetAsyncKeyState, VK_CONTROL, VK_ESCAPE, VK_LWIN, VK_MENU, VK_RWIN, VK_SHIFT,
        },
        WindowsAndMessaging::{
            GA_ROOT, GetAncestor, GetForegroundWindow, GetWindowThreadProcessId, IsWindowVisible,
            KillTimer, SMTO_ABORTIFHUNG, SMTO_BLOCK, SMTO_ERRORONEXIT, SendMessageTimeoutW,
            SetForegroundWindow, SetTimer, WM_NULL, WindowFromPoint,
        },
    },
};

#[derive(Clone, Copy)]
pub(super) struct Document {
    hwnd: HWND,
    process: u32,
    center: POINT,
}

impl Document {
    pub const TIMER: usize = 1;

    pub fn under(region: Region) -> Option<Self> {
        let [x, y] = region.origin;
        let [_, _, width, height] = region.crop;
        let center = POINT {
            x: x + (width / 2) as i32,
            y: y + (height / 2) as i32,
        };
        let mut process = 0;
        // SAFETY: Resolve a borrowed top-level HWND after the editor hides.
        // Retain only its identity, never a pointer into the other process.
        let hwnd = unsafe {
            let hwnd = GetAncestor(WindowFromPoint(center), GA_ROOT);
            if hwnd.is_null() || GetWindowThreadProcessId(hwnd, &mut process) == 0 {
                return None;
            }
            hwnd
        };
        (process != std::process::id()).then_some(Self {
            hwnd,
            process,
            center,
        })
    }

    pub fn watch(bar: HWND, inactive: bool) {
        // SAFETY: A window timer posts only to this live toolbar on its
        // owning UI thread. Destroying the toolbar also removes its timers.
        unsafe {
            if inactive {
                SetTimer(bar, Self::TIMER, 16, None);
            } else {
                KillTimer(bar, Self::TIMER);
            }
        }
    }

    fn foreground_thread(self) -> Option<u32> {
        // SAFETY: Check the borrowed top-level window and owner on the UI
        // thread. The target may have closed or switched since the last tick.
        unsafe {
            if GetForegroundWindow() != self.hwnd {
                return None;
            }
            let mut process = 0;
            let thread = GetWindowThreadProcessId(self.hwnd, &mut process);
            (thread != 0 && process == self.process).then_some(thread)
        }
    }

    pub fn escape_pressed(self, armed: &Cell<bool>) -> bool {
        if self.foreground_thread().is_none() {
            armed.set(false);
            return false;
        }
        // SAFETY: No keyboard hook, hotkey or focus change. Only check the
        // current key state while the original document is foreground. A
        // reused handle or a page moved out of the selection cannot cancel.
        unsafe {
            // Escape can dismiss a popup, giving focus back to the document
            // before the key is released. Require an up-to-down transition
            // entirely within the same foreground document.
            let down = GetAsyncKeyState(VK_ESCAPE.into()) < 0;
            armed.replace(!down)
                && down
                && [VK_CONTROL, VK_SHIFT, VK_MENU, VK_LWIN, VK_RWIN]
                    .iter()
                    .all(|&key| GetAsyncKeyState(key.into()) >= 0)
                && GetAncestor(WindowFromPoint(self.center), GA_ROOT) == self.hwnd
        }
    }

    // Windows can deny foreground activation after Escape went to the page.
    // Retry only for that explicit gesture, never for timeout or display loss.
    pub fn return_focus(self, editor: HWND) {
        let Some(thread) = self.foreground_thread() else {
            return;
        };
        // SAFETY: Only the editor's UI thread calls this. First require a
        // responsive, unchanged target. Attach just for one activation, with
        // no waits or callbacks of our own while the two queues are paired.
        // On failure the user can still activate the visible editor normally.
        unsafe {
            let current = GetCurrentThreadId();
            if SendMessageTimeoutW(
                self.hwnd,
                WM_NULL,
                0,
                0,
                SMTO_ABORTIFHUNG | SMTO_BLOCK | SMTO_ERRORONEXIT,
                40,
                std::ptr::null_mut(),
            ) == 0
                || self.foreground_thread() != Some(thread)
                || IsWindowVisible(editor) == 0
                || AttachThreadInput(current, thread, 1) == 0
            {
                return;
            }
            if GetForegroundWindow() == self.hwnd {
                SetForegroundWindow(editor);
            }
            AttachThreadInput(current, thread, 0);
        }
    }
}
