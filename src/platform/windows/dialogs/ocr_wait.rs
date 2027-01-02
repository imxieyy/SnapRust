//! A modeless progress window keeps the host responsive to a second command.
//! Only this window's own Esc or close button cancels recognition.
use super::{control, template};
use crate::events::{self, DialogResult, EditorReply, SessionId};
use std::{
    cell::Cell,
    ptr::{null, null_mut},
};
use windows_sys::{
    Win32::{
        Foundation::{HWND, LPARAM, WPARAM},
        System::LibraryLoader::GetModuleHandleW,
        UI::{
            Input::KeyboardAndMouse::{SetFocus, VK_ESCAPE},
            Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
            WindowsAndMessaging::*,
        },
    },
    core::w,
};

thread_local! {
    // Remove the token before destroying the window. A queued answer then
    // cannot outlive Esc or dismiss a different recognition request.
    static ACTIVE: Cell<Option<(SessionId, HWND)>> = const { Cell::new(None) };
}

pub(crate) fn begin(session: SessionId) -> bool {
    if ACTIVE.get().is_some() {
        return false;
    }
    let dialog = template(190, 32);
    // SAFETY: The dialog manager copies the template during creation. No
    // pointers escape. This UI thread owns the window until WM_DESTROY.
    unsafe {
        let hwnd = CreateDialogIndirectParamW(
            GetModuleHandleW(null()),
            &dialog.header,
            null_mut(),
            Some(procedure),
            0,
        );
        if hwnd.is_null() {
            return false;
        }
        SetWindowTextW(hwnd, w!("SnapRust · 正在识别"));
        let label = control(
            hwnd,
            w!("STATIC"),
            "正在本机识别文字…",
            super::STATUS,
            0,
            [9, 10, 100, 15],
        );
        let cancel = control(
            hwnd,
            w!("BUTTON"),
            "取消 (Esc)",
            IDCANCEL,
            WS_TABSTOP,
            [116, 6, 65, 20],
        );
        if label.is_null()
            || cancel.is_null()
            || SetWindowSubclass(cancel, Some(cancel_key), 1, 0) == 0
        {
            DestroyWindow(hwnd);
            return false;
        }
        ACTIVE.set(Some((session, hwnd)));
        ShowWindow(hwnd, SW_SHOW);
        SetForegroundWindow(hwnd);
        SetFocus(cancel);
    }
    true
}

// GPUI pumps this modeless dialog without IsDialogMessage. The focused
// child receives Esc, so forward it locally before the worker can reply.
unsafe extern "system" fn cancel_key(
    button: HWND,
    msg: u32,
    w: WPARAM,
    l: LPARAM,
    id: usize,
    _: usize,
) -> isize {
    // SAFETY: This child and its parent belong to the same UI thread. No
    // pointer is retained and the subclass is removed during destruction.
    unsafe {
        if msg == WM_KEYDOWN && w == VK_ESCAPE as usize {
            return SendMessageW(GetParent(button), msg, w, l);
        }
        if msg == WM_NCDESTROY {
            RemoveWindowSubclass(button, Some(cancel_key), id);
        }
        DefSubclassProc(button, msg, w, l)
    }
}

pub(crate) fn finish(session: SessionId) -> bool {
    let Some((_, hwnd)) = ACTIVE.get().filter(|&(owner, _)| owner == session) else {
        return false;
    };
    ACTIVE.set(None);
    // SAFETY: The thread-local slot only contains a live UI-thread window.
    unsafe { DestroyWindow(hwnd) };
    true
}

unsafe extern "system" fn procedure(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> isize {
    std::panic::catch_unwind(|| {
        if msg == WM_CLOSE
            || (msg == WM_COMMAND && (w & 0xffff) as i32 == IDCANCEL)
            || (msg == WM_KEYDOWN && w == VK_ESCAPE as usize && l & (1 << 30) == 0)
        {
            // SAFETY: Modeless dialogs are destroyed by their owning UI thread.
            unsafe { DestroyWindow(hwnd) };
            return 1;
        }
        if msg == WM_DESTROY
            && let Some((session, _)) = ACTIVE.get().filter(|&(_, handle)| handle == hwnd)
        {
            ACTIVE.set(None);
            events::reply(session, EditorReply::Dialog(DialogResult::Cancelled));
        }
        0
    })
    .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::events::Event;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetFocus;

    #[test]
    #[ignore = "Shows native OCR wait windows with no screen or clipboard access"]
    fn cancel_before_queued_result_and_retry() {
        let events = events::channel();
        assert!(begin(17));
        let (_, hwnd) = ACTIVE.get().unwrap();
        // SAFETY: Deliver keys only to this test's dialog. The recognition
        // reply is already queued, mirroring a slow UI event loop.
        unsafe {
            let cancel = GetDlgItem(hwnd, IDCANCEL);
            assert_eq!(GetFocus(), cancel);
            SendMessageW(cancel, WM_KEYDOWN, VK_ESCAPE as usize, 1 << 30);
            assert_ne!(IsWindowVisible(hwnd), 0);
            events::reply(17, EditorReply::Recognition(Err("late".into())));
            SendMessageW(cancel, WM_KEYDOWN, VK_ESCAPE as usize, 0);
            assert_eq!(IsWindow(hwnd), 0);
        }
        assert!(matches!(
            events.try_recv(),
            Ok(Event::Editor {
                session: 17,
                reply: EditorReply::Recognition(_)
            })
        ));
        assert!(!finish(17));
        assert!(begin(18));
        assert!(matches!(
            events.try_recv(),
            Ok(Event::Editor {
                session: 17,
                reply: EditorReply::Dialog(DialogResult::Cancelled)
            })
        ));
        assert!(!finish(17));
        assert!(finish(18));
        assert!(events.is_empty());
    }
}
