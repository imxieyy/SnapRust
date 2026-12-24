//! Short native dialogs run on the event-loop thread, outside GPUI updates.
//! Windows owns navigation, tab order and Esc. Only explicit copy actions
//! can transfer result text, and QR contents are always treated as plain text.
use super::{DialogKind, message, settings};
use crate::{platform::keys, ui::editor::bindings};
use std::{cell::RefCell, ptr::null};
use windows_sys::{
    Win32::{
        Foundation::{HWND, LPARAM, RECT, WPARAM},
        System::LibraryLoader::GetModuleHandleW,
        UI::{
            Controls::{EM_GETSEL, EM_SETLIMITTEXT, EM_SETSEL},
            Input::KeyboardAndMouse::{GetActiveWindow, SetFocus},
            WindowsAndMessaging::*,
        },
    },
    core::w,
};

const FIELD: i32 = 101;
const ROW: i32 = 102;
const STATUS: i32 = 103;
const RESET: i32 = 104;
const SELECT_ALL: i32 = 105;

thread_local! {
    // WM_INITDIALOG consumes the owned text immediately. No application
    // pointers are stored in window data or passed through messages.
    static RESULT:RefCell<Option<(DialogKind,String)>>=const{RefCell::new(None)};
}

pub(crate) fn show_result(kind: DialogKind, text: &str) {
    let text = text
        .replace("\r\n", "\n")
        .replace(['\r', '\n'], "\r\n")
        .replace('\0', "�");
    RESULT.set(Some((kind, text)));
    show(304, 186);
    RESULT.take();
}

pub(crate) fn show_settings() {
    show(304, 126);
}

// DLGTEMPLATE is packed to WORDs. Three empty strings select the standard
// class, no menu and an initially empty caption, followed by DS_SETFONT.
#[repr(C, align(4))]
struct Template {
    header: DLGTEMPLATE,
    empty: [u16; 3],
    point_size: u16,
    face: [u16; 24],
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

fn show(width: i16, height: i16) {
    let mut dialog = Template {
        header: DLGTEMPLATE {
            style: WS_POPUP
                | WS_CAPTION
                | WS_SYSMENU
                | (DS_CENTER | DS_MODALFRAME | DS_SETFONT) as u32,
            dwExtendedStyle: WS_EX_TOPMOST,
            cx: width,
            cy: height,
            ..Default::default()
        },
        empty: [0; 3],
        point_size: 10,
        face: [0; 24],
    };
    for (out, c) in dialog
        .face
        .iter_mut()
        .zip("Microsoft YaHei UI".encode_utf16())
    {
        *out = c;
    }
    // SAFETY: Aligned template and its inline font live until the modal loop
    // ends. The active window, if present, belongs to the calling UI thread.
    let outcome = unsafe {
        DialogBoxIndirectParamW(
            GetModuleHandleW(null()),
            &dialog.header,
            GetActiveWindow(),
            Some(procedure),
            0,
        )
    };
    if outcome <= 0 {
        message("无法打开窗口，请关闭其他窗口后重试。");
    }
}

fn control(
    parent: HWND,
    class: *const u16,
    title: &str,
    id: i32,
    style: u32,
    [x, y, w, h]: [i32; 4],
) -> HWND {
    let mut r = RECT {
        left: x,
        top: y,
        right: x + w,
        bottom: y + h,
    };
    // SAFETY: Static system class, synchronous string copy, child and font
    // remain owned by the dialog. All coordinates are native dialog units.
    unsafe {
        MapDialogRect(parent, &mut r);
        let child = CreateWindowExW(
            0,
            class,
            wide(title).as_ptr(),
            WS_CHILD | WS_VISIBLE | style,
            r.left,
            r.top,
            r.right - r.left,
            r.bottom - r.top,
            parent,
            id as HMENU,
            GetModuleHandleW(null()),
            null(),
        );
        if !child.is_null() {
            SendMessageW(
                child,
                WM_SETFONT,
                SendMessageW(parent, WM_GETFONT, 0, 0) as usize,
                0,
            );
        }
        child
    }
}

fn init(hwnd: HWND) -> bool {
    // SAFETY: All child operations target this live dialog during WM_INITDIALOG.
    unsafe {
        let field = if let Some((kind, text)) = RESULT.take() {
            SetWindowTextW(
                hwnd,
                if kind == DialogKind::Ocr {
                    w!("SnapRust · 文字识别")
                } else {
                    w!("SnapRust · 二维码内容")
                },
            );
            let field = control(
                hwnd,
                w!("EDIT"),
                "",
                FIELD,
                WS_TABSTOP
                    | WS_BORDER
                    | WS_VSCROLL
                    | (ES_MULTILINE | ES_AUTOVSCROLL | ES_READONLY) as u32,
                [9, 9, 286, 130],
            );
            if field.is_null() || SetWindowTextW(field, wide(&text).as_ptr()) == 0 {
                return false;
            }
            SendMessageW(field, EM_SETSEL, 0, 0);
            control(
                hwnd,
                w!("STATIC"),
                "拖选需要的文字，再按 Ctrl+C 或点「复制所选」。",
                STATUS,
                0,
                [9, 143, 286, 13],
            );
            control(
                hwnd,
                w!("BUTTON"),
                "全选",
                SELECT_ALL,
                WS_TABSTOP,
                [9, 159, 56, 18],
            );
            control(
                hwnd,
                w!("BUTTON"),
                "复制所选",
                IDOK,
                WS_TABSTOP,
                [162, 159, 64, 18],
            );
            control(
                hwnd,
                w!("BUTTON"),
                "关闭",
                IDCANCEL,
                WS_TABSTOP,
                [233, 159, 62, 18],
            );
            field
        } else {
            SetWindowTextW(hwnd, w!("SnapRust · 快捷键设置"));
            let rows = control(
                hwnd,
                w!("COMBOBOX"),
                "",
                ROW,
                WS_TABSTOP | WS_VSCROLL | CBS_DROPDOWNLIST as u32,
                [9, 10, 132, 170],
            );
            if rows.is_null() {
                return false;
            }
            for row in 0..=bindings::COUNT {
                let name = if row == 0 {
                    "全局 · 区域截图"
                } else {
                    bindings::title(row - 1)
                };
                SendMessageW(rows, CB_ADDSTRING, 0, wide(name).as_ptr() as isize);
            }
            SendMessageW(rows, CB_SETCURSEL, 0, 0);
            let field = control(
                hwnd,
                w!("EDIT"),
                "",
                FIELD,
                WS_TABSTOP | WS_BORDER | ES_AUTOHSCROLL as u32,
                [148, 10, 147, 17],
            );
            if field.is_null() {
                return false;
            }
            SendMessageW(field, EM_SETLIMITTEXT, 32, 0);
            control(
                hwnd,
                w!("STATIC"),
                "输入组合键，例如 Ctrl+1、Ctrl+Alt+X 或 T。全局截图须包含 Ctrl 或 Alt。清空编辑器快捷键可取消绑定。",
                0,
                0,
                [9, 36, 286, 32],
            );
            control(hwnd, w!("STATIC"), "", STATUS, 0, [9, 70, 286, 24]);
            control(
                hwnd,
                w!("BUTTON"),
                "恢复全部默认值",
                RESET,
                WS_TABSTOP,
                [9, 99, 94, 18],
            );
            control(
                hwnd,
                w!("BUTTON"),
                "应用",
                IDOK,
                WS_TABSTOP | BS_DEFPUSHBUTTON as u32,
                [162, 99, 64, 18],
            );
            control(
                hwnd,
                w!("BUTTON"),
                "关闭",
                IDCANCEL,
                WS_TABSTOP,
                [233, 99, 62, 18],
            );
            refresh(hwnd, 0);
            field
        };
        SetFocus(field);
        !GetDlgItem(hwnd, IDOK).is_null() && !GetDlgItem(hwnd, IDCANCEL).is_null()
    }
}

fn refresh(hwnd: HWND, row: usize) {
    let label = keys::display(&settings::current(row));
    // SAFETY: SetDlgItemTextW copies the temporary buffer immediately.
    unsafe {
        SetDlgItemTextW(hwnd, FIELD, wide(&label).as_ptr());
        SetDlgItemTextW(hwnd, STATUS, w!(""));
    }
}

fn text(field: HWND) -> Vec<u16> {
    // SAFETY: The size includes the terminator. Only the returned units
    // are used. The field and buffer live on the same thread.
    unsafe {
        let mut buf = vec![0; GetWindowTextLengthW(field) as usize + 1];
        let len = GetWindowTextW(field, buf.as_mut_ptr(), buf.len() as i32);
        buf.truncate(len as usize);
        buf
    }
}

fn selected(field: HWND) -> Option<String> {
    let (mut start, mut end) = (0u32, 0u32);
    // SAFETY: Both full-length offsets are copied into local DWORDs.
    unsafe {
        SendMessageW(
            field,
            EM_GETSEL,
            (&raw mut start) as usize,
            (&raw mut end) as isize,
        );
    }
    if start == end {
        return None;
    }
    Some(String::from_utf16_lossy(
        text(field).get(start as usize..end as usize)?,
    ))
}

fn command(hwnd: HWND, id: i32, notification: u32) -> isize {
    // SAFETY: Modal dialog and all its child HWNDs belong to this thread.
    unsafe {
        let field = GetDlgItem(hwnd, FIELD);
        let rows = GetDlgItem(hwnd, ROW);
        match id {
            IDCANCEL => {
                EndDialog(hwnd, 1);
            }
            SELECT_ALL => {
                SetFocus(field);
                SendMessageW(field, EM_SETSEL, 0, -1);
            }
            IDOK if rows.is_null() => {
                let hint = match selected(field) {
                    None => "请先选择要复制的文字。",
                    Some(s) if super::copy_text(&s) => "已复制所选文字。",
                    Some(_) => "剪贴板正被占用，请重试。",
                };
                SetDlgItemTextW(hwnd, STATUS, wide(hint).as_ptr());
            }
            ROW | IDOK | RESET if !rows.is_null() => {
                if id == ROW && notification != CBN_SELCHANGE {
                    return 0;
                }
                let row = SendMessageW(rows, CB_GETCURSEL, 0, 0);
                if row < 0 {
                    return 0;
                }
                if id == ROW {
                    refresh(hwnd, row as usize);
                } else {
                    let value = String::from_utf16_lossy(&text(field));
                    let hint = match settings::apply(row as usize, &value, id == RESET) {
                        Ok(()) => {
                            refresh(hwnd, row as usize);
                            "设置已生效。".to_owned()
                        }
                        Err(msg) => msg,
                    };
                    SetDlgItemTextW(hwnd, STATUS, wide(&hint).as_ptr());
                }
            }
            _ => return 0,
        }
    }
    1
}

unsafe extern "system" fn procedure(hwnd: HWND, msg: u32, w: WPARAM, _l: LPARAM) -> isize {
    std::panic::catch_unwind(|| match msg {
        WM_INITDIALOG => {
            if !init(hwnd) {
                // SAFETY: End only our own modal dialog.
                unsafe {
                    EndDialog(hwnd, 0);
                }
            }
            0
        }
        WM_COMMAND => command(hwnd, (w & 0xffff) as i32, (w >> 16) as u32),
        #[cfg(test)]
        WM_SHOWWINDOW if w != 0 => {
            // The dialog manager drains queued messages before its first
            // show. Check after WM_SHOWWINDOW, not after WM_INITDIALOG.
            tests::schedule(hwnd);
            0
        }
        #[cfg(test)]
        tests::INSPECT => tests::inspect(hwnd),
        _ => 0,
    })
    .unwrap_or_else(|_| {
        // SAFETY: Prevent an unwind across user32 and release the modal loop.
        unsafe {
            EndDialog(hwnd, 0);
        }
        1
    })
}

#[cfg(test)]
pub(crate) fn show_live_result(
    text: &str,
    start: std::time::Instant,
) -> Option<std::time::Duration> {
    tests::measure(text, start)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::events::{Recognition, RecognitionKind};
    use std::{
        cell::Cell,
        time::{Duration, Instant},
    };
    use windows_sys::Win32::Graphics::{Dwm::DwmFlush, Gdi::UpdateWindow};
    pub(super) const INSPECT: u32 = WM_APP + 33;
    thread_local! {
        static START:Cell<Option<Instant>>=const{Cell::new(None)};
        static ELAPSED:Cell<Option<Duration>>=const{Cell::new(None)};
        static CHECK:Cell<bool>=const{Cell::new(false)};
    }
    pub(super) fn measure(text: &str, start: Instant) -> Option<Duration> {
        CHECK.set(false);
        ELAPSED.set(None);
        START.set(Some(start));
        show_result(DialogKind::Ocr, text);
        START.set(None);
        ELAPSED.take().filter(|_| CHECK.replace(false))
    }
    pub(super) fn schedule(hwnd: HWND) {
        // SAFETY: Test thread's private dialog only. No input injection.
        unsafe {
            PostMessageW(hwnd, INSPECT, 0, 0);
        }
    }
    pub(super) fn inspect(hwnd: HWND) -> isize {
        // SAFETY: Inspect our own dialog and close without copying or logging text.
        unsafe {
            let field = GetDlgItem(hwnd, FIELD);
            let mut ok = IsWindowVisible(hwnd) != 0
                && IsWindowVisible(field) != 0
                && GetWindowTextLengthW(field) > 0;
            ok &= UpdateWindow(hwnd) != 0 && UpdateWindow(field) != 0;
            if let Some(start) = START.take() {
                ok &= DwmFlush() >= 0;
                ELAPSED.set(Some(start.elapsed()));
            }
            if GetDlgItem(hwnd, ROW).is_null() {
                ok &= selected(field).is_none();
                command(hwnd, SELECT_ALL, 0);
                ok &= selected(field).is_some();
            } else {
                ok &= SendDlgItemMessageW(hwnd, ROW, CB_GETCOUNT, 0, 0)
                    == bindings::COUNT as isize + 1;
            }
            CHECK.set(ok);
            EndDialog(hwnd, 1);
        }
        1
    }

    #[test]
    #[ignore = "Shows three disposable native dialogs using synthetic data only"]
    fn native_results() {
        let mut image = image::RgbaImage::from_pixel(840, 140, image::Rgba([255; 4]));
        (super::super::text::SERVICE.draw)(
            &mut image,
            [20., 18.],
            48.,
            [0; 3],
            "本地文字识别 Windows 2026",
        );
        let start = Instant::now();
        let Recognition::Text(s) = std::thread::spawn(move || {
            super::super::recognition::recognize_image(&image, RecognitionKind::Text)
        })
        .join()
        .unwrap()
        .unwrap() else {
            panic!("no text")
        };
        let latency = measure(&s, start).expect("OCR dialog did not paint");
        println!(
            "OCR to visible result with DwmFlush: {:.1} ms",
            latency.as_secs_f64() * 1e3
        );
        show_result(DialogKind::Qr, "https://example.invalid/测试");
        assert!(CHECK.replace(false));
        show_settings();
        assert!(CHECK.replace(false));
    }
}
