//! One event-driven Win32 picker on GPUI's existing UI thread. No desktop
//! pixels, event hooks, timers or nested message pump are needed for selection.
mod crosshair;
mod geometry;
mod mask;
mod windows;

use super::screen::Monitor;
use crate::{paint::Rect, selection::Pos};
use geometry::{MousePoint, Press, hover, mouse_point};
use mask::Mask;
use std::{
    cell::{Cell, RefCell},
    ptr::{null, null_mut},
    rc::Rc,
};
use windows::windows;
use windows_sys::{
    Win32::{
        Foundation::{
            ERROR_CLASS_ALREADY_EXISTS, GetLastError, HWND, LPARAM, LRESULT, POINT, WPARAM,
        },
        Graphics::Gdi::{InvalidateRect, ValidateRect},
        System::LibraryLoader::GetModuleHandleW,
        UI::{Controls::WM_MOUSELEAVE, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
    },
    core::w,
};

thread_local! {
    // HWND messages can reenter the handler while Windows changes focus or
    // capture. Clone the Rc before any Win32 call; never borrow this slot across one.
    static ACTIVE: RefCell<Option<Rc<Picker>>> = const { RefCell::new(None) };
}

struct Picker {
    hwnd: HWND,
    monitor: Monitor,
    windows: RefCell<Vec<Rect>>,
    mask: RefCell<Mask>,
    press: Cell<Option<Press>>,
    frame: Cell<Frame>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Frame {
    crop: Option<Rect>,
    cursor: Option<Pos>,
}

fn active() -> Option<Rc<Picker>> {
    ACTIVE.with_borrow(Clone::clone)
}

fn use_guide_cursor(inside: bool) {
    // SAFETY: The picker thread selects a cursor without changing the global
    // visibility count. The system owns the shared arrow. Leave any cursor
    // already selected by the next window alone.
    unsafe {
        if inside {
            SetCursor(null_mut());
        } else if GetCursor().is_null() {
            SetCursor(LoadCursorW(null_mut(), IDC_ARROW));
        }
    }
}

fn track_leave(hwnd: HWND) {
    // SAFETY: This picker owns the HWND on the calling thread. Windows copies
    // the request now and posts a single WM_MOUSELEAVE for the next exit.
    unsafe {
        TrackMouseEvent(&mut TRACKMOUSEEVENT {
            cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
            dwFlags: TME_LEAVE,
            hwndTrack: hwnd,
            ..Default::default()
        });
    }
}

pub(crate) fn start(monitor: Monitor) -> Result<(), &'static str> {
    if active().is_some() {
        return Err("已有框选窗口，请先按 Esc 取消。");
    }
    let mut mask = Mask::new(monitor).ok_or("无法创建框选遮罩，请降低屏幕分辨率后重试。")?;
    let windows = windows(monitor);
    let [x, y] = monitor.origin;
    let [width, height] = monitor.size;
    let class_name = w!("SnapRust.RegionPicker");
    // SAFETY: Called on the application thread. The class procedure and name
    // live for the entire process. The mask itself supplies the crosshair.
    let (hwnd, frame) = unsafe {
        let instance = GetModuleHandleW(null());
        let class = WNDCLASSW {
            lpfnWndProc: Some(procedure),
            hInstance: instance,
            lpszClassName: class_name,
            ..Default::default()
        };
        if RegisterClassW(&class) == 0 && GetLastError() != ERROR_CLASS_ALREADY_EXISTS {
            return Err("无法注册框选窗口，请重新启动 SnapRust。");
        }
        let hwnd = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            class_name,
            w!("SnapRust · 框选截图"),
            WS_POPUP,
            x,
            y,
            width as i32,
            height as i32,
            null_mut(),
            null_mut(),
            instance,
            null(),
        );
        if hwnd.is_null() {
            return Err("框选窗口创建失败，请检查显示器连接后重试。");
        }
        // Paint before showing. Until the window has focus there is no pending
        // callback, so startup errors cannot also send a cancellation.
        let mut point = POINT::default();
        let cursor = (GetCursorPos(&mut point) != 0 && point.x >= x && point.y >= y)
            .then(|| [point.x.abs_diff(x), point.y.abs_diff(y)])
            .filter(|&[px, py]| px < width && py < height);
        let frame = Frame {
            crop: cursor.and_then(|p| hover(&windows, p)),
            cursor,
        };
        if !mask.present(hwnd, frame) {
            DestroyWindow(hwnd);
            return Err("无法显示框选遮罩，请检查显示器连接后重试。");
        }
        ShowWindow(hwnd, SW_SHOW);
        SetForegroundWindow(hwnd);
        SetFocus(hwnd);
        if GetForegroundWindow() != hwnd || GetFocus() != hwnd {
            DestroyWindow(hwnd);
            return Err("框选窗口未获得焦点，请从托盘菜单重新截图。");
        }
        // WM_SETCURSOR may not arrive until the first mouse movement.
        if cursor.is_some() {
            track_leave(hwnd);
            use_guide_cursor(true);
        }
        (hwnd, frame)
    };
    ACTIVE.set(Some(Rc::new(Picker {
        hwnd,
        monitor,
        windows: RefCell::new(windows),
        mask: RefCell::new(mask),
        press: Cell::new(None),
        frame: Cell::new(frame),
    })));
    Ok(())
}

pub(crate) fn cancel() {
    if let Some(picker) = active() {
        picker.finish(None);
    }
}

// Refresh once after the whole group changes. Keep mouse moves free of
// Win32 enumeration and leave an in-progress drag at its current bounds.
pub(super) fn pins_changed() {
    let Some(picker) = active() else { return };
    let candidates = windows(picker.monitor);
    let frame = picker.frame.get();
    let crop = frame.cursor.and_then(|pos| hover(&candidates, pos));
    picker.windows.replace(candidates);
    if picker.press.get().is_none() {
        picker.show(Frame { crop, ..frame });
    }
}

impl Picker {
    fn detach(&self) {
        ACTIVE.set(None);
        if self.frame.get().cursor.is_some() {
            use_guide_cursor(false);
        }
    }

    fn finish(&self, crop: Option<Rect>) {
        if !active().is_some_and(|p| std::ptr::eq(p.as_ref(), self)) {
            return;
        }
        // Detach first: releasing capture and destroying the window generate
        // more messages synchronously. Only the outer call can deliver a reply.
        self.detach();
        // SAFETY: Only the UI thread owns this live picker HWND.
        unsafe {
            if GetCapture() == self.hwnd {
                ReleaseCapture();
            }
            ShowWindow(self.hwnd, SW_HIDE);
            DestroyWindow(self.hwnd);
        }
        super::picked(self.monitor, crop);
    }

    fn update(&self, point: MousePoint) -> Option<Rect> {
        let mut press = self.press.get();
        let crop = point.crop(self.monitor, &self.windows.borrow(), &mut press);
        self.press.set(press);
        self.show(Frame {
            crop,
            cursor: point.cursor,
        });
        crop
    }

    fn show(&self, frame: Frame) {
        let previous = self.frame.replace(frame);
        if previous != frame {
            // During capture WM_SETCURSOR may not fire when crossing monitors.
            if previous.cursor.is_some() != frame.cursor.is_some() {
                if frame.cursor.is_some() {
                    track_leave(self.hwnd);
                }
                use_guide_cursor(frame.cursor.is_some());
            }
            // SAFETY: WM_PAINT coalesces moves on this thread's picker HWND.
            // The crosshair follows the pointer even within one hovered window.
            unsafe { InvalidateRect(self.hwnd, null(), 0) };
        }
    }
}

unsafe extern "system" fn procedure(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    // SAFETY: Windows invokes this on the HWND owner thread. No pointer into Rust
    // storage is passed in the message; the guard keeps state alive across reentry.
    unsafe {
        let Some(picker) = active().filter(|p| p.hwnd == hwnd) else {
            return DefWindowProcW(hwnd, msg, wp, lp);
        };
        let point = || mouse_point(lp, picker.monitor.size);
        match msg {
            WM_SETCURSOR if lp as u16 == HTCLIENT as u16 && picker.frame.get().cursor.is_some() => {
                use_guide_cursor(true);
                return 1;
            }
            WM_PAINT => {
                ValidateRect(hwnd, null());
                if let Ok(mut mask) = picker.mask.try_borrow_mut()
                    && !mask.present(hwnd, picker.frame.get())
                {
                    picker.finish(None);
                }
            }
            WM_LBUTTONDOWN => {
                let point = point();
                let Some(origin) = point.cursor else { return 0 };
                picker.press.set(Some(Press::at(origin)));
                picker.update(point);
                SetCapture(hwnd);
                if GetCapture() != hwnd {
                    picker.finish(None);
                }
            }
            WM_MOUSEMOVE => {
                picker.update(point());
            }
            WM_MOUSELEAVE => {
                picker.show(Frame {
                    crop: picker.press.get().and(picker.frame.get().crop),
                    cursor: None,
                });
            }
            WM_LBUTTONUP if picker.press.get().is_some() => {
                // Recompute from mouse-up; a coalesced final move may be missing.
                let point = point();
                let selected = picker.update(point);
                picker.press.set(None);
                if selected.is_some() {
                    picker.finish(selected);
                } else {
                    ReleaseCapture();
                    picker.update(point);
                }
            }
            WM_KEYDOWN if lp & (1 << 30) == 0 => match wp as u16 {
                VK_ESCAPE => picker.finish(None),
                VK_A if GetKeyState(VK_CONTROL.into()) < 0 && GetKeyState(VK_SHIFT.into()) >= 0 => {
                    let [w, h] = picker.monitor.size;
                    picker.finish(Some([0, 0, w, h]));
                }
                _ => return DefWindowProcW(hwnd, msg, wp, lp),
            },
            WM_CAPTURECHANGED if picker.press.get().is_some() => picker.finish(None),
            WM_CLOSE | WM_RBUTTONDOWN | WM_CANCELMODE | WM_DPICHANGED | WM_DISPLAYCHANGE => {
                picker.finish(None);
            }
            WM_KILLFOCUS => {
                // Do not change activation from inside a focus transition.
                picker.press.set(None);
                PostMessageW(hwnd, WM_CLOSE, 0, 0);
            }
            WM_NCDESTROY => {
                // Unexpected native destruction (e.g. session end).
                picker.detach();
                let result = DefWindowProcW(hwnd, msg, wp, lp);
                super::picked(picker.monitor, None);
                return result;
            }
            _ => return DefWindowProcW(hwnd, msg, wp, lp),
        }
        0
    }
}
