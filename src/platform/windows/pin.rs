//! Independent, unowned, topmost Windows pins. The UI thread owns all HWNDs.
//! The image is immutable; only its window bounds and layered alpha change.
mod export;
pub(crate) use export::complete;
#[cfg(test)]
mod tests;
mod view;

use super::Monitor;
use crate::{
    capture::Picture,
    events::{self, Event, WindowsCommand},
};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::{
    cell::{Cell, RefCell},
    ptr::{null, null_mut},
    rc::Rc,
};
use windows_sys::{
    Win32::{
        Foundation::{
            ERROR_CLASS_ALREADY_EXISTS, GetLastError, HWND, LPARAM, LRESULT, POINT, WPARAM,
        },
        Graphics::Gdi::{InvalidateRect, UpdateWindow},
        System::LibraryLoader::GetModuleHandleW,
        UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
    },
    core::w,
};

const MK_CONTROL: usize = 8;
const PICKABLE: *const u16 = w!("SnapRust.Pin.Pickable");

struct Pin {
    hwnd: HWND,
    image: Picture,
    drag: Cell<Option<[i32; 2]>>,
    opacity: Cell<u8>,
    output: export::Job,
    painted: Cell<bool>,
}

#[derive(Clone, Copy)]
struct Handoff {
    editor: HWND,
    pin: HWND,
}

thread_local! {
    // Clone the Rc before any Win32 call: focus, menu and close can reenter.
    static PINS: RefCell<Vec<Rc<Pin>>> = const { RefCell::new(Vec::new()) };
    // The source HWND is borrowed only for an identity check on this thread.
    static PENDING: Cell<Option<Handoff>> = const { Cell::new(None) };
}

fn lookup(hwnd: HWND) -> Option<Rc<Pin>> {
    PINS.with_borrow(|pins| pins.iter().find(|p| p.hwnd == hwnd).cloned())
}

pub(super) fn owns(hwnd: HWND) -> bool {
    PINS.with_borrow(|pins| pins.iter().any(|pin| pin.hwnd == hwnd))
}

// A file editor launched from Explorer can have its own UI process.
// This marker is only a geometry hint. It never authorizes window control.
pub(super) fn marked_for_picker(hwnd: HWND) -> bool {
    // SAFETY: Read a handle-sized value synchronously, without following
    // pointers or sending a message to the other window.
    unsafe { GetPropW(hwnd, PICKABLE) == hwnd }
}

pub(crate) fn any() -> bool {
    PINS.with_borrow(|pins| !pins.is_empty())
}

#[cfg(test)]
pub(crate) fn painted_image() -> Option<Picture> {
    // A leftover pin from another round must not satisfy the diagnostic.
    let pin = PINS.with_borrow(|pins| match pins.as_slice() {
        [pin] => Some(pin.clone()),
        _ => None,
    })?;
    tests::confirm_paint(&pin).then(|| pin.image.clone())
}

#[cfg(test)]
pub(crate) fn focused() -> bool {
    // SAFETY: Query the test UI thread only. No input injection.
    unsafe {
        let target = GetFocus();
        target == GetForegroundWindow() && lookup(target).is_some()
    }
}

pub(crate) fn busy() -> bool {
    PINS.with_borrow(|pins| pins.iter().any(|p| p.output.busy()))
}

pub(crate) fn close_all() {
    for pin in PINS.with_borrow(Clone::clone) {
        pin.close();
    }
    super::picker::pins_changed();
}

pub(crate) fn toggle_all() {
    let pins = PINS.with_borrow(Clone::clone);
    // SAFETY: UI-thread snapshot. Keep the owner of a modal dialog visible.
    unsafe {
        // Only change visibility. Showing in creation order with ShowWindow
        // can bring a newer pin in front of one that the user raised later.
        let visibility = if pins.iter().any(|p| IsWindowVisible(p.hwnd) != 0) {
            SWP_HIDEWINDOW
        } else {
            SWP_SHOWWINDOW
        };
        for pin in pins {
            if !pin.output.busy() {
                SetWindowPos(
                    pin.hwnd,
                    null_mut(),
                    0,
                    0,
                    0,
                    0,
                    SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | visibility,
                );
            }
        }
    }
    super::picker::pins_changed();
}

/// GPUI posts an asynchronous hide when it drops the editor. Its callbacks
/// have been detached by now, but queuing another message would let Windows
/// pick an unrelated foreground window before this same-thread hand-off.
pub(crate) fn focus_pending() {
    let Some(Handoff { editor, pin }) = PENDING.take() else {
        return;
    };
    // SAFETY: The source is only compared, never dereferenced. Both HWNDs
    // belong to this UI thread. SetActiveWindow keeps the transfer local
    // even if a different application becomes foreground during this call.
    unsafe {
        if GetForegroundWindow() == editor && IsWindowVisible(pin) != 0 && IsWindowEnabled(pin) != 0
        {
            SetActiveWindow(pin);
            if GetForegroundWindow() == pin && GetFocus() != pin {
                SetFocus(pin);
            }
        }
    }
}

pub(crate) fn pin(
    image: &Picture,
    display: u64,
    placement: [f64; 4],
    source: &gpui::Window,
) -> bool {
    let Some(RawWindowHandle::Win32(owner)) = HasWindowHandle::window_handle(source)
        .ok()
        .map(|h| h.as_raw())
    else {
        return false;
    };
    let editor = owner.hwnd.get() as HWND;
    let initial = if display == 0 {
        // A PNG editor may be on a secondary display, far from the cursor.
        view::nearest(editor)
            .or_else(Monitor::under_cursor)
            .map(|m| view::center(image, m))
    } else {
        Monitor::from_id(display).map(|m| view::place(image, m, placement))
    };
    let Some(hwnd) = initial.and_then(|rect| create(image.clone(), rect)) else {
        return false;
    };
    PENDING.set(Some(Handoff { editor, pin: hwnd }));
    true
}

pub(super) fn create(image: Picture, [x, y, w, h]: view::Bounds) -> Option<HWND> {
    if image.width() == 0 || image.height() == 0 || w <= 0 || h <= 0 {
        return None;
    }
    // SAFETY: Static class/procedure, system-owned cursor. No parent/owner:
    // destroying the source editor must not implicitly destroy a pin.
    unsafe {
        let class = WNDCLASSW {
            style: CS_DBLCLKS | CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(procedure),
            hInstance: GetModuleHandleW(null()),
            hCursor: LoadCursorW(null_mut(), IDC_SIZEALL),
            lpszClassName: w!("SnapRust.Pin"),
            ..Default::default()
        };
        if RegisterClassW(&class) == 0 && GetLastError() != ERROR_CLASS_ALREADY_EXISTS {
            return None;
        }
        let hwnd = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            class.lpszClassName,
            w!("SnapRust · 贴图"),
            WS_POPUP,
            x,
            y,
            w,
            h,
            null_mut(),
            null_mut(),
            class.hInstance,
            null(),
        );
        if hwnd.is_null() {
            return None;
        }
        if SetLayeredWindowAttributes(hwnd, 0, 255, LWA_ALPHA) == 0 {
            DestroyWindow(hwnd);
            return None;
        }
        PINS.with_borrow_mut(|pins| {
            pins.push(Rc::new(Pin {
                hwnd,
                image,
                drag: Cell::new(None),
                opacity: Cell::new(255),
                output: export::Job::default(),
                painted: Cell::new(false),
            }))
        });
        // Publish the HWND itself, never a pointer into this process. A
        // failed property write still leaves local picking available.
        SetPropW(hwnd, PICKABLE, hwnd);
        // Do not take focus while the GPUI source is being updated.
        ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        InvalidateRect(hwnd, null(), 0);
        UpdateWindow(hwnd);
        if IsWindowVisible(hwnd) == 0 || !lookup(hwnd).is_some_and(|pin| pin.painted.get()) {
            DestroyWindow(hwnd);
            return None;
        }
        Some(hwnd)
    }
}

impl Pin {
    fn focus(&self) {
        // SAFETY: A hidden or disabled pin must not steal keyboard focus.
        unsafe {
            if IsWindowVisible(self.hwnd) != 0 && IsWindowEnabled(self.hwnd) != 0 {
                if GetForegroundWindow() != self.hwnd {
                    SetForegroundWindow(self.hwnd);
                }
                // A denied request must not activate a background pin.
                if GetForegroundWindow() == self.hwnd && GetFocus() != self.hwnd {
                    SetFocus(self.hwnd);
                }
            }
        }
    }

    fn close(&self) {
        if !self.output.busy() {
            // SAFETY: WM_NCDESTROY removes this entry, while the current
            // callback's Rc keeps the immutable pixels alive until return.
            unsafe { DestroyWindow(self.hwnd) };
        }
    }

    fn forget(&self) {
        if PENDING
            .get()
            .is_some_and(|handoff| handoff.pin == self.hwnd)
        {
            PENDING.set(None);
        }
        PINS.with_borrow_mut(|pins| pins.retain(|p| p.hwnd != self.hwnd));
        if !any() {
            events::send(Event::Windows(WindowsCommand::PinsClosed));
        }
    }

    fn key_down(&self, key: u16, flags: LPARAM) {
        // SAFETY: Only this foreground window can consume Escape. Bit 30
        // rejects repeats even when Windows gives the next pin focus.
        unsafe {
            if flags & (1 << 30) != 0
                || GetForegroundWindow() != self.hwnd
                || GetFocus() != self.hwnd
                || IsWindowVisible(self.hwnd) == 0
                || IsWindowEnabled(self.hwnd) == 0
                || self.output.busy()
            {
                return;
            }
            if key == VK_ESCAPE {
                self.close();
            } else if GetKeyState(VK_CONTROL.into()) < 0 {
                match key {
                    VK_C => self.copy(),
                    VK_S => self.save(),
                    VK_0 => self.restore(),
                    _ => {}
                }
            }
        }
    }

    fn menu(&self) {
        self.focus();
        let mut pt = POINT::default();
        // SAFETY: All labels are static. The private menu lives only during
        // TrackPopupMenu and is destroyed before acting on the returned id.
        let choice = unsafe {
            if GetCursorPos(&mut pt) == 0 {
                return;
            }
            let menu = CreatePopupMenu();
            if menu.is_null() {
                return;
            }
            AppendMenuW(menu, MF_STRING, 1, w!("复制原图\tCtrl+C"));
            AppendMenuW(menu, MF_STRING, 2, w!("另存为 PNG…\tCtrl+S"));
            AppendMenuW(menu, MF_SEPARATOR, 0, null());
            AppendMenuW(menu, MF_STRING, 3, w!("放大\t滚轮向上"));
            AppendMenuW(menu, MF_STRING, 4, w!("缩小\t滚轮向下"));
            AppendMenuW(menu, MF_STRING, 5, w!("提高不透明度\tCtrl+滚轮向上"));
            AppendMenuW(menu, MF_STRING, 6, w!("降低不透明度\tCtrl+滚轮向下"));
            AppendMenuW(menu, MF_STRING, 7, w!("还原大小和透明度\t双击"));
            AppendMenuW(menu, MF_SEPARATOR, 0, null());
            AppendMenuW(menu, MF_STRING, 8, w!("关闭贴图\tEsc"));
            let choice = TrackPopupMenu(
                menu,
                TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON,
                pt.x,
                pt.y,
                0,
                self.hwnd,
                null(),
            );
            DestroyMenu(menu);
            choice
        };
        if lookup(self.hwnd).is_none() {
            return;
        }
        match choice {
            1 => self.copy(),
            2 => self.save(),
            3 => self.zoom(1.2, None),
            4 => self.zoom(1. / 1.2, None),
            5 => self.alpha(25),
            6 => self.alpha(-25),
            7 => self.restore(),
            8 => self.close(),
            _ => {}
        }
    }
}

fn coords(lp: LPARAM) -> [i32; 2] {
    [i32::from(lp as i16), i32::from((lp >> 16) as i16)]
}

unsafe extern "system" fn procedure(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    // SAFETY: Dispatch on the creating thread. Clone the guard before
    // calling native APIs and don't unwind across the Windows ABI.
    std::panic::catch_unwind(|| unsafe {
        let Some(pin) = lookup(hwnd) else {
            return DefWindowProcW(hwnd, msg, wp, lp);
        };
        match msg {
            WM_PAINT => pin.paint(),
            WM_CLOSE => pin.close(),
            WM_NCDESTROY => {
                RemovePropW(hwnd, PICKABLE);
                pin.forget();
                return DefWindowProcW(hwnd, msg, wp, lp);
            }
            WM_KEYDOWN => pin.key_down(wp as u16, lp),
            WM_LBUTTONDOWN => {
                pin.focus();
                SetCapture(hwnd);
                if GetCapture() == hwnd {
                    pin.drag.set(Some(coords(lp)));
                }
            }
            WM_MOUSEMOVE if GetCapture() == hwnd => pin.drag_to(coords(lp)),
            WM_LBUTTONUP | WM_CANCELMODE | WM_KILLFOCUS => {
                pin.drag.set(None);
                if GetCapture() == hwnd {
                    ReleaseCapture();
                }
            }
            WM_CAPTURECHANGED => pin.drag.set(None),
            WM_LBUTTONDBLCLK => pin.restore(),
            WM_CONTEXTMENU if !pin.output.busy() => pin.menu(),
            WM_MOUSEWHEEL => {
                let delta = (wp >> 16) as i16;
                if wp & MK_CONTROL != 0 {
                    pin.alpha(i32::from(delta.signum()) * 25);
                } else {
                    pin.zoom(
                        1.2f64.powf(f64::from(delta) / f64::from(WHEEL_DELTA)),
                        Some(coords(lp)),
                    );
                }
            }
            WM_DISPLAYCHANGE | WM_DPICHANGED => pin.rescue(),
            _ => return DefWindowProcW(hwnd, msg, wp, lp),
        }
        0
    })
    .unwrap_or_default()
}
