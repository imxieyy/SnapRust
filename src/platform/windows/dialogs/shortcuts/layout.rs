//! Dialog sizing and native control creation. All positions use dialog units.
use super::*;
use windows_sys::Win32::{
    Foundation::RECT,
    Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow},
    UI::Controls::EM_SETLIMITTEXT,
};

// On short or highly scaled displays only the scrollable list shrinks.
// Measure the actual dialog font and frame before placing any children.
fn fit_height(hwnd: HWND) -> i32 {
    let mut bounds = RECT::default();
    let mut list = RECT {
        bottom: 124,
        ..Default::default()
    };
    let mut display = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: All rectangles are stack values used synchronously during
    // WM_INITDIALOG. The monitor handle is borrowed and never retained.
    unsafe {
        let screen = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        if GetMonitorInfoW(screen, &mut display) == 0
            || GetWindowRect(hwnd, &mut bounds) == 0
            || MapDialogRect(hwnd, &mut list) == 0
            || list.bottom <= 0
        {
            return 0;
        }
        let work = display.rcWork;
        let height = bounds.bottom - bounds.top;
        let excess = height - (work.bottom - work.top);
        if excess <= 0 {
            return 0;
        }
        let trim = (excess * 124 / list.bottom + 1).min(96);
        SetWindowPos(
            hwnd,
            std::ptr::null_mut(),
            bounds.left,
            work.top,
            bounds.right - bounds.left,
            height - trim * list.bottom / 124,
            SWP_NOACTIVATE | SWP_NOZORDER,
        );
        trim
    }
}

pub(in crate::platform::windows::dialogs) fn init(hwnd: HWND) -> bool {
    let trim = fit_height(hwnd);
    // SAFETY: Created synchronously on the owning UI thread. The list copies
    // its tab stops immediately. All dimensions use the dialog font's units.
    unsafe {
        SetWindowTextW(hwnd, w!("SnapRust · 设置"));
        for (column, (id, name)) in [
            (TOOLBAR, "工具栏顺序"),
            (GLOBAL, "全局快捷键"),
            (EDITOR, "截图编辑"),
            (REFERENCE, "操作速查"),
        ]
        .into_iter()
        .enumerate()
        {
            let group = if id == TOOLBAR {
                WS_GROUP | WS_TABSTOP
            } else {
                0
            };
            let style = group | (BS_AUTORADIOBUTTON | BS_PUSHLIKE) as u32;
            if control(
                hwnd,
                w!("BUTTON"),
                name,
                id,
                style,
                [11 + column as i32 * 92, 8, 92, 19],
            )
            .is_null()
            {
                return false;
            }
        }
        for (id, x) in HEADERS.into_iter().zip(COLUMNS) {
            control(hwnd, w!("STATIC"), "", id, 0, [12 + x, 34, 66, 12]);
        }
        let list = control(
            hwnd,
            w!("LISTBOX"),
            "",
            ROW,
            WS_GROUP
                | WS_TABSTOP
                | WS_BORDER
                | WS_VSCROLL
                | (LBS_NOTIFY | LBS_NOINTEGRALHEIGHT | LBS_USETABSTOPS) as u32,
            [10, 47, 370, 124 - trim],
        );
        if list.is_null()
            || SendMessageW(list, LB_SETTABSTOPS, 3, COLUMNS[1..].as_ptr() as isize) == 0
        {
            return false;
        }
        control(hwnd, w!("STATIC"), "", HINT, 0, [10, 177 - trim, 370, 13]);
        let field = control(
            hwnd,
            w!("EDIT"),
            "",
            FIELD,
            WS_TABSTOP | WS_BORDER | ES_AUTOHSCROLL as u32,
            [10, 193 - trim, 132, 17],
        );
        if field.is_null() {
            return false;
        }
        SendMessageW(field, EM_SETLIMITTEXT, 32, 0);
        control(hwnd, w!("STATIC"), "", STATUS, 0, [10, 216 - trim, 370, 24]);
        for (id, name, mut bounds) in [
            (IDOK, "应用", [147, 192, 47, 19]),
            (RECORD, "录制按键", [199, 192, 61, 19]),
            (CLEAR, "清除", [265, 192, 46, 19]),
            (RESTORE, "恢复此项", [316, 192, 64, 19]),
            (RESET, "恢复本组默认…", [10, 241, 89, 19]),
            (SUGGEST, "使用推荐键", [104, 241, 73, 19]),
            (FILL, "补齐推荐键", [182, 241, 73, 19]),
            (UP, "上移", [10, 241, 46, 19]),
            (DOWN, "下移", [61, 241, 46, 19]),
            (FIRST, "置顶", [112, 241, 46, 19]),
            (LAST, "置底", [163, 241, 46, 19]),
            (DEFAULT_ORDER, "恢复本栏默认", [214, 241, 90, 19]),
            (IDCANCEL, "关闭", [316, 241, 64, 19]),
        ] {
            bounds[1] -= trim;
            let style = if id == IDOK {
                BS_DEFPUSHBUTTON as u32
            } else {
                0
            };
            if control(hwnd, w!("BUTTON"), name, id, WS_TABSTOP | style, bounds).is_null() {
                return false;
            }
        }
        record::attach(hwnd) && switch_page(hwnd, TOOLBAR)
    }
}
