//! Long captures temporarily lend the desktop to the underlying application.
//! Only the local toolbar handles keys. The shared editor decides when another
//! frame is needed and when the operation has finished.
mod bar;
mod layout;
mod region;

use super::Monitor;
use crate::{
    paint::Rect,
    platform::{ScreenId, scroll},
};
use bar::Bar;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use region::{Region, Worker};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};
use windows_sys::{
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
        Graphics::Gdi::ClientToScreen,
        UI::{
            Input::KeyboardAndMouse::{
                GetFocus, GetKeyState, SetFocus, VK_CONTROL, VK_ESCAPE, VK_RETURN, VK_SHIFT,
            },
            WindowsAndMessaging::*,
        },
    },
    core::w,
};

const OPEN: u32 = WM_APP + 1;
const RESTORE: u32 = WM_APP + 2;
const OWNER: *const u16 = w!("SnapRust.Scroll.Owner");

thread_local! {
    // Never hold a borrow across a Win32 call; focus and destruction can
    // synchronously reenter the procedure on this same UI thread.
    static ACTIVE: RefCell<Option<Rc<Session>>> = const { RefCell::new(None) };
}

struct Session {
    token: u64,
    editor: HWND,
    bar: Bar,
    region: Region,
    worker: Worker,
    ready: Cell<bool>,
    pending: Cell<bool>,
    submitted: Cell<bool>,
    closing: Cell<bool>,
}

fn active() -> Option<Rc<Session>> {
    ACTIVE.with_borrow(Clone::clone)
}

pub(crate) fn begin(
    window: &gpui::Window,
    token: u64,
    display: ScreenId,
    screen: [u32; 2],
    crop: Rect,
    placement: [f64; 4],
) -> bool {
    if token == 0 || display == 0 || active().is_some() {
        return false;
    }
    let Some(monitor) = Monitor::from_id(display).filter(|m| m.size == screen) else {
        return false;
    };
    let Some(region) = Region::new(monitor, crop, placement) else {
        return false;
    };
    let Some(RawWindowHandle::Win32(handle)) = HasWindowHandle::window_handle(window)
        .ok()
        .map(|handle| handle.as_raw())
    else {
        return false;
    };
    let editor = handle.hwnd.get() as HWND;
    let mut origin = POINT::default();
    let mut client = RECT::default();
    // SAFETY: Verify the borrowed editor HWND and its display-local origin
    // before retaining the numeric handle. Only the owning thread uses it.
    if unsafe {
        IsWindowVisible(editor) == 0
            || ClientToScreen(editor, &mut origin) == 0
            || GetClientRect(editor, &mut client) == 0
    } || [origin.x, origin.y] != monitor.origin
        || [client.right as u32, client.bottom as u32] != screen
    {
        return false;
    }
    let Some(worker) = Worker::start(token, region) else {
        return false;
    };
    let Some(bar) = Bar::create(region) else {
        return false;
    };
    // SAFETY: Use the toolbar handle as an identity marker, not a pointer.
    // Defer show/hide to the native loop after GPUI releases its window borrow.
    unsafe {
        if SetPropW(editor, OWNER, bar.hwnd) == 0 {
            DestroyWindow(bar.hwnd);
            return false;
        }
        if PostMessageW(bar.hwnd, OPEN, token as usize, 0) == 0 {
            RemovePropW(editor, OWNER);
            DestroyWindow(bar.hwnd);
            return false;
        }
    }
    ACTIVE.set(Some(Rc::new(Session {
        token,
        editor,
        bar,
        region,
        worker,
        ready: Cell::new(false),
        pending: Cell::new(false),
        submitted: Cell::new(false),
        closing: Cell::new(false),
    })));
    true
}

pub(crate) fn update(token: u64, height: u32, status: scroll::Status) {
    if let Some(session) = active().filter(|s| token == s.token && !s.closing.get()) {
        if status == scroll::Status::Finishing {
            session.submitted.set(true);
            session.bar.lock();
        } else if session.submitted.get() {
            return;
        }
        session.bar.update(height, status);
    }
}

pub(crate) fn end(token: u64) {
    if let Some(session) = active().filter(|s| token == s.token && !s.closing.replace(true)) {
        session.worker.cancel();
        // SAFETY: Restoration can change GPUI focus. Queue it on the toolbar
        // itself; WM_NCDESTROY also restores on unexpected window teardown.
        unsafe {
            if PostMessageW(session.bar.hwnd, RESTORE, token as usize, 0) == 0 {
                DestroyWindow(session.bar.hwnd);
            }
        }
    }
}

pub(crate) fn capture(token: u64, display: ScreenId, screen: [u32; 2], crop: Rect, _follow: bool) {
    if let Some(session) = active().filter(|s| {
        s.token == token
            && !s.closing.get()
            && s.region.monitor.id == display
            && s.region.monitor.size == screen
            && s.region.crop == crop
    }) {
        if session.ready.get() {
            session.read();
            return;
        }
        // An early request may beat the posted OPEN. Never read the editor.
        if !session.pending.replace(true) {
            return;
        }
    }
    scroll::frame(token, None);
}

impl Session {
    fn open(&self) {
        // SAFETY: The editor marker prevents acting on a recycled HWND.
        // The separate toolbar remains visible when the editor is hidden.
        unsafe {
            if self.closing.get() || GetPropW(self.editor, OWNER) != self.bar.hwnd {
                DestroyWindow(self.bar.hwnd);
                return;
            }
            ShowWindow(self.editor, SW_HIDE);
            ShowWindow(self.bar.hwnd, SW_SHOW);
            if IsWindowVisible(self.editor) != 0
                || IsWindowVisible(self.bar.hwnd) == 0
                || !self.region.monitor.current()
            {
                DestroyWindow(self.bar.hwnd);
                return;
            }
            self.bar.outline(self.region);
            SetForegroundWindow(self.bar.hwnd);
            SetFocus(self.bar.hwnd);
        }
        self.ready.set(true);
        if self.pending.take() {
            self.read();
        }
    }

    fn read(&self) {
        // SAFETY: Only the owning UI thread checks window identity/visibility.
        // A changed display or unexpectedly exposed editor invalidates the read.
        let hidden = unsafe {
            GetPropW(self.editor, OWNER) == self.bar.hwnd
                && IsWindowVisible(self.editor) == 0
                && IsWindowVisible(self.bar.hwnd) != 0
        };
        if !hidden || !self.bar.excluded(self.region) || !self.worker.request() {
            scroll::frame(self.token, None);
        }
    }

    fn action(&self, finish: bool) {
        if !self.closing.get() && !self.submitted.replace(true) {
            if finish {
                scroll::action(self.token, true);
            } else {
                self.cancel();
            }
            self.bar.lock();
        }
    }

    // An interruption can revoke a submitted Finish. A normal end or an
    // earlier Cancel has already stopped the worker and needs no new signal.
    fn cancel(&self) {
        if self.worker.cancel() {
            scroll::action(self.token, false);
        }
    }

    fn destroyed(&self) {
        ACTIVE.set(None);
        self.cancel();
        // SAFETY: WM_NCDESTROY runs on the owner thread. Only restore a
        // surviving editor that still belongs to this operation.
        unsafe {
            if GetPropW(self.editor, OWNER) == self.bar.hwnd {
                RemovePropW(self.editor, OWNER);
                if IsWindowVisible(self.editor) == 0 {
                    ShowWindow(self.editor, SW_SHOW);
                    SetForegroundWindow(self.editor);
                }
            }
        }
    }
}

unsafe extern "system" fn procedure(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    // SAFETY: This callback lives for the registered class lifetime. The
    // cloned session retains all state through synchronous native reentry.
    unsafe {
        let Some(session) = active().filter(|s| s.bar.hwnd == hwnd) else {
            return DefWindowProcW(hwnd, msg, wp, lp);
        };
        match msg {
            // A recycled handle must not receive a previous session's
            // deferred show or destroy request.
            OPEN if wp == session.token as usize && !session.ready.get() => session.open(),
            RESTORE if wp == session.token as usize && session.closing.get() => {
                DestroyWindow(hwnd);
            }
            WM_NCDESTROY => {
                session.destroyed();
                return DefWindowProcW(hwnd, msg, wp, lp);
            }
            WM_CLOSE => session.action(false),
            WM_DISPLAYCHANGE | WM_DPICHANGED => {
                // A synchronous system notification can arrive mid-GPUI
                // update. Revoke capture now, but restore focus via RESTORE.
                session.cancel();
                end(session.token);
            }
            WM_COMMAND if wp >> 16 == BN_CLICKED as usize => match wp as i32 {
                IDOK => session.action(true),
                IDCANCEL => session.action(false),
                _ => return DefWindowProcW(hwnd, msg, wp, lp),
            },
            WM_KEYDOWN
                if GetForegroundWindow() == hwnd
                    && GetFocus() == hwnd
                    && GetKeyState(VK_CONTROL.into()) >= 0
                    && GetKeyState(VK_SHIFT.into()) >= 0
                    && lp & (1 << 30) == 0 =>
            {
                match wp as u16 {
                    VK_RETURN => session.action(true),
                    VK_ESCAPE => session.action(false),
                    _ => return DefWindowProcW(hwnd, msg, wp, lp),
                }
            }
            _ => return DefWindowProcW(hwnd, msg, wp, lp),
        }
        0
    }
}
