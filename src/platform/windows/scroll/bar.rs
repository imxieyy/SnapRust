//! A borderless native tool window with real buttons. The text and button
//! rectangles scale with the target display, not the primary monitor.
use super::{
    Region,
    layout::{HEIGHT, Layout, WIDTH, edges, outside},
};
use crate::platform::scroll::Status;
use std::ptr::{null, null_mut};
use windows_sys::{
    Win32::{
        Foundation::{ERROR_CLASS_ALREADY_EXISTS, GetLastError, HWND, RECT},
        Graphics::Gdi::{
            ANTIALIASED_QUALITY, COLOR_BTNFACE, COLOR_HIGHLIGHT, CreateFontW, DEFAULT_CHARSET,
            DeleteObject, FW_NORMAL, GetSysColorBrush, HFONT,
        },
        System::LibraryLoader::GetModuleHandleW,
        UI::{
            Input::KeyboardAndMouse::{EnableWindow, SetFocus},
            WindowsAndMessaging::*,
        },
    },
    core::w,
};

const LABEL: i32 = 100;

pub(super) struct Bar {
    pub hwnd: HWND,
    font: HFONT,
}

impl Bar {
    pub fn create(region: Region) -> Option<Self> {
        let layout = Layout::new(region)?;
        // SAFETY: This UI thread registers a process-lifetime procedure and
        // creates one initially hidden, unowned popup. System brush and cursor
        // are borrowed. The popup owns the controls, and Bar owns their font.
        unsafe {
            let instance = GetModuleHandleW(null());
            let class = WNDCLASSW {
                lpfnWndProc: Some(super::procedure),
                hInstance: instance,
                hCursor: LoadCursorW(null_mut(), IDC_ARROW),
                hbrBackground: GetSysColorBrush(COLOR_BTNFACE),
                lpszClassName: w!("SnapRust.ScrollBar"),
                ..Default::default()
            };
            if RegisterClassW(&class) == 0 && GetLastError() != ERROR_CLASS_ALREADY_EXISTS {
                return None;
            }
            let hwnd = CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_LAYERED,
                class.lpszClassName,
                w!("SnapRust · 长截图"),
                WS_POPUP,
                layout.x,
                layout.y,
                layout.px(WIDTH),
                layout.px(HEIGHT),
                null_mut(),
                null_mut(),
                instance,
                null(),
            );
            if hwnd.is_null() {
                return None;
            }
            let font = CreateFontW(
                -layout.px(14),
                0,
                0,
                0,
                FW_NORMAL as i32,
                0,
                0,
                0,
                DEFAULT_CHARSET.into(),
                0,
                0,
                ANTIALIASED_QUALITY.into(),
                0,
                w!("Microsoft YaHei UI"),
            );
            let bar = Self { hwnd, font };
            if font.is_null()
                || SetLayeredWindowAttributes(hwnd, 0, 255, LWA_ALPHA) == 0
                || !bar.controls(layout)
            {
                DestroyWindow(hwnd);
                return None;
            }
            // A separate rectangle also works on older Windows versions.
            SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE);
            Some(bar)
        }
    }

    fn controls(&self, layout: Layout) -> bool {
        for (id, class, label, style, rect) in [
            (LABEL, w!("STATIC"), w!(""), 0, [12, 12, 186, 22]),
            (IDCANCEL, w!("BUTTON"), w!("取消"), 0, [202, 6, 54, 32]),
            (
                IDOK,
                w!("BUTTON"),
                w!("完成"),
                BS_DEFPUSHBUTTON as u32,
                [262, 6, 54, 32],
            ),
        ] {
            let [x, y, w, h] = rect.map(|v| layout.px(v));
            // SAFETY: Child creation copies its title. The HWND and font
            // are live throughout the synchronous control initialization.
            unsafe {
                let child = CreateWindowExW(
                    0,
                    class,
                    label,
                    WS_CHILD | WS_VISIBLE | style,
                    x,
                    y,
                    w,
                    h,
                    self.hwnd,
                    id as HMENU,
                    GetModuleHandleW(null()),
                    null(),
                );
                if child.is_null() {
                    return false;
                }
                SendMessageW(child, WM_SETFONT, self.font as usize, 0);
            }
        }
        true
    }

    pub fn outline(&self, region: Region) {
        // SAFETY: These mouse-transparent, nonactivating strips belong to
        // the toolbar and Windows destroys them with their owner. No Rust
        // callback or pointer is attached to the auxiliary windows.
        unsafe {
            let instance = GetModuleHandleW(null());
            let class = WNDCLASSW {
                lpfnWndProc: Some(DefWindowProcW),
                hInstance: instance,
                hbrBackground: GetSysColorBrush(COLOR_HIGHLIGHT),
                lpszClassName: w!("SnapRust.ScrollEdge"),
                ..Default::default()
            };
            if RegisterClassW(&class) == 0 && GetLastError() != ERROR_CLASS_ALREADY_EXISTS {
                return;
            }
            let style = WS_EX_TRANSPARENT
                | WS_EX_LAYERED
                | WS_EX_NOACTIVATE
                | WS_EX_TOOLWINDOW
                | WS_EX_TOPMOST;
            for [x, y, width, height] in edges(region) {
                if width == 0 || height == 0 {
                    continue;
                }
                let edge = CreateWindowExW(
                    style,
                    class.lpszClassName,
                    null(),
                    WS_POPUP,
                    x,
                    y,
                    width,
                    height,
                    self.hwnd,
                    null_mut(),
                    instance,
                    null(),
                );
                if !edge.is_null() {
                    let mut actual = RECT::default();
                    if GetWindowRect(edge, &mut actual) != 0
                        && outside(actual, region)
                        && SetLayeredWindowAttributes(edge, 0, 255, LWA_ALPHA) != 0
                    {
                        ShowWindow(edge, SW_SHOWNOACTIVATE);
                    } else {
                        DestroyWindow(edge);
                    }
                }
            }
        }
    }

    pub fn finishing(&self) {
        // SAFETY: Only the owner thread touches these live controls. A
        // clicked Finish may hold focus. Keep Cancel and Escape available.
        unsafe {
            if GetForegroundWindow() == self.hwnd {
                SetFocus(self.hwnd);
            }
            EnableWindow(GetDlgItem(self.hwnd, IDOK), 0);
        }
    }

    pub fn update(&self, height: u32, status: Status) {
        let hint = match status {
            Status::Appended => "继续向下滚动",
            Status::Misaligned => "未对齐，请回滚",
            Status::Limit => "已达长度上限",
            Status::Finishing => "正在完成…",
            Status::Initial => "向下滚动页面",
        };
        let label = format!("{hint}  ·  {height} px");
        let wide: Vec<u16> = label.encode_utf16().chain([0]).collect();
        // SAFETY: The native label copies this temporary string immediately.
        unsafe { SetDlgItemTextW(self.hwnd, LABEL, wide.as_ptr()) };
    }

    pub fn excluded(&self, region: Region) -> bool {
        let mut rect = RECT::default();
        let mut affinity = 0;
        // SAFETY: Synchronous reads on the HWND's owning thread. Overlap is
        // forbidden unless Windows confirms exclusion, not a black substitute.
        unsafe {
            GetWindowRect(self.hwnd, &mut rect) != 0
                && (outside(rect, region)
                    || (GetWindowDisplayAffinity(self.hwnd, &mut affinity) != 0
                        && affinity == WDA_EXCLUDEFROMCAPTURE))
        }
    }
}

impl Drop for Bar {
    fn drop(&mut self) {
        if !self.font.is_null() {
            // SAFETY: All child controls are destroyed before this guard drops.
            unsafe { DeleteObject(self.font) };
        }
    }
}
