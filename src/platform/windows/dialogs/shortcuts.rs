//! Native settings use a modal window with three pages. Row order is independent
//! of preference storage. Only the editor field requires an explicit Apply.
mod record;
mod rows;

use super::{FIELD, ROW, STATUS, control, text, wide};
use crate::platform::{keys, windows::settings};
use rows::Page;
use windows_sys::{
    Win32::{
        Foundation::{HWND, RECT},
        Graphics::Gdi::{
            GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow,
        },
        UI::{
            Controls::{CheckRadioButton, EM_SETLIMITTEXT, EM_SETSEL},
            Input::KeyboardAndMouse::{EnableWindow, SetFocus},
            WindowsAndMessaging::*,
        },
    },
    core::w,
};

const RESET: i32 = 104;
const RESTORE: i32 = 106;
const CLEAR: i32 = 107;
const HINT: i32 = 108;
const RECORD: i32 = 109;
const SUGGEST: i32 = 110;
const FILL: i32 = 111;
const GLOBAL: i32 = 120;
const EDITOR: i32 = 121;
const REFERENCE: i32 = 122;
const HEADERS: [i32; 4] = [130, 131, 132, 133];
const COLUMNS: [i32; 4] = [0, 68, 163, 280];

pub(super) fn record_hotkey(slot: usize) -> bool {
    record::forward(slot)
}

fn set(hwnd: HWND, id: i32, value: &str) {
    // SAFETY: The system control copies the temporary string before returning.
    unsafe { SetDlgItemTextW(hwnd, id, wide(value).as_ptr()) };
}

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

pub(super) fn init(hwnd: HWND) -> bool {
    let trim = fit_height(hwnd);
    // SAFETY: Created synchronously on the owning UI thread. The list copies
    // its tab stops immediately. All dimensions use the dialog font's units.
    unsafe {
        SetWindowTextW(hwnd, w!("SnapRust · 快捷键设置"));
        for (id, name) in [
            (GLOBAL, "全局快捷键"),
            (EDITOR, "截图编辑"),
            (REFERENCE, "操作速查"),
        ] {
            let group = if id == GLOBAL {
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
                [48 + (id - GLOBAL) * 98, 8, 98, 19],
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
        record::attach(hwnd) && switch_page(hwnd, GLOBAL)
    }
}

fn switch_page(hwnd: HWND, id: i32) -> bool {
    record::stop(hwnd);
    // SAFETY: Only change visibility of controls in our own live dialog.
    unsafe {
        if CheckRadioButton(hwnd, GLOBAL, REFERENCE, id) == 0 {
            return false;
        }
        let page = Page::current(hwnd);
        for (id, name) in HEADERS.into_iter().zip(page.headings()) {
            set(hwnd, id, name);
        }
        for item in [FIELD, IDOK, RECORD, CLEAR, RESTORE, RESET, SUGGEST, FILL] {
            let show = page != Page::Reference
                && (page == Page::Global || !matches!(item, SUGGEST | FILL));
            ShowWindow(
                GetDlgItem(hwnd, item),
                if show { SW_SHOWNA } else { SW_HIDE },
            );
        }
        refresh(hwnd, page, 0)
    }
}

fn refresh(hwnd: HWND, page: Page, selected: usize) -> bool {
    // SAFETY: Only this modal thread rebuilds the unsorted list. Fail closed
    // if any insertion changes the expected index of the following commands.
    unsafe {
        let list = GetDlgItem(hwnd, ROW);
        let top = SendMessageW(list, LB_GETTOPINDEX, 0, 0).max(0);
        SendMessageW(list, LB_RESETCONTENT, 0, 0);
        for (index, entry) in page.entries().enumerate() {
            if SendMessageW(list, LB_ADDSTRING, 0, wide(&entry).as_ptr() as isize) != index as isize
            {
                return false;
            }
        }
        SendMessageW(list, LB_SETTOPINDEX, top as usize, 0);
        if SendMessageW(list, LB_SETCURSEL, selected, 0) < 0 {
            return false;
        }
        if page == Page::Global {
            EnableWindow(GetDlgItem(hwnd, FILL), page.slots().any(suggestible).into());
        }
        select(hwnd, page, selected);
        true
    }
}

fn suggestible(slot: usize) -> bool {
    !settings::recommended(slot).is_empty() && settings::current(slot).is_empty()
}

fn select(hwnd: HWND, page: Page, index: usize) {
    record::stop(hwnd);
    let Some(slot) = page.slots().nth(index) else {
        set(hwnd, HINT, "这些操作随当前窗口或编辑状态生效，无需设置。");
        set(
            hwnd,
            STATUS,
            "按 Esc 关闭设置。修改工具按键请切换到「截图编辑」。",
        );
        return;
    };
    let key = settings::current(slot);
    let shadowed = page.shadowed(slot, &key);
    let original = keys::display(settings::default_chord(slot));
    let default = if original.is_empty() {
        "未设置"
    } else {
        &original
    };
    let hint = format!(
        "{}　·　默认 {default}　·　双击录制，或手动输入后点「应用」。",
        settings::title(slot)
    );
    set(hwnd, HINT, &hint);
    set(hwnd, FIELD, &keys::display(&key));
    let instructions = match page {
        Page::Global if !settings::available(slot) => {
            "此快捷键暂不可用。请释放占用后点「应用」重试，或更换组合键。"
        }
        Page::Global => {
            "用 Ctrl 或 Alt 搭配字母、数字，或用 F1–F19（保留 F12）。补齐时只添加未设置的推荐键，跳过冲突。"
        }
        _ if shadowed => "此项与全局快捷键冲突，已停用。请更换按键或点「清除」。",
        _ => "截图编辑时可直接按字母、数字或 F1–F19，也可搭配修饰键。输入文字时保留输入法按键。",
    };
    set(hwnd, STATUS, instructions);
    // SAFETY: Enable and select only controls in the active dialog.
    unsafe {
        EnableWindow(
            GetDlgItem(hwnd, SUGGEST),
            (page == Page::Global && suggestible(slot)).into(),
        );
        EnableWindow(
            GetDlgItem(hwnd, CLEAR),
            (shadowed || !key.is_empty()).into(),
        );
        SendDlgItemMessageW(hwnd, FIELD, EM_SETSEL, 0, -1);
    }
}

fn finish(hwnd: HWND, page: Page, index: usize, result: Result<String, String>) {
    match result {
        Ok(hint) => {
            record::stop(hwnd);
            if refresh(hwnd, page, index) {
                set(hwnd, STATUS, &hint);
            } else {
                // SAFETY: Avoid mapping a partially populated list to actions.
                unsafe { EndDialog(hwnd, 0) };
            }
        }
        Err(reason) => set(hwnd, STATUS, &reason),
    }
}

fn selection(hwnd: HWND) -> Option<(Page, usize, usize)> {
    // SAFETY: The list is owned by this dialog. No selection maps to no action.
    let index = unsafe { SendDlgItemMessageW(hwnd, ROW, LB_GETCURSEL, 0, 0) };
    let index = usize::try_from(index).ok()?;
    let page = Page::current(hwnd);
    Some((page, index, page.slots().nth(index)?))
}

fn recorded(hwnd: HWND, value: &str) {
    if let Some((page, index, slot)) = selection(hwnd) {
        finish(hwnd, page, index, settings::apply(slot, value, false));
    }
}

pub(super) fn command(hwnd: HWND, id: i32, notification: u32) -> isize {
    if matches!(id, GLOBAL | EDITOR | REFERENCE) {
        if !switch_page(hwnd, id) {
            // SAFETY: Never keep a partially initialized settings page open.
            unsafe { EndDialog(hwnd, 0) };
        }
        return 1;
    }
    let Some((page, index, slot)) = selection(hwnd) else {
        return 0;
    };
    // SAFETY: Read the field and show confirmation only for this modal owner.
    let result = unsafe {
        match id {
            ROW if notification == LBN_SELCHANGE => {
                select(hwnd, page, index);
                return 1;
            }
            ROW if notification == LBN_DBLCLK => {
                record::start(hwnd);
                return 1;
            }
            RECORD => {
                if !record::stop(hwnd) {
                    record::start(hwnd);
                }
                return 1;
            }
            RESTORE => settings::apply(slot, "", true),
            CLEAR => settings::apply(slot, "", false),
            SUGGEST if page == Page::Global && suggestible(slot) => {
                settings::apply(slot, settings::recommended(slot), false)
            }
            FILL if page == Page::Global => settings::fill_recommended(),
            RESET => {
                let warning = match page {
                    Page::Global => w!("将恢复本组全局快捷键。截图编辑键会保留。"),
                    _ => w!("将恢复本组截图编辑键。全局快捷键会保留。"),
                };
                if MessageBoxW(
                    hwnd,
                    warning,
                    w!("恢复本组默认？"),
                    MB_OKCANCEL | MB_DEFBUTTON2 | MB_ICONQUESTION,
                ) != IDOK
                {
                    return 1;
                }
                settings::reset_group(page == Page::Global)
            }
            IDOK => {
                let field = GetDlgItem(hwnd, FIELD);
                let input = String::from_utf16_lossy(&text(field));
                let result = settings::apply(slot, &input, false);
                if result.is_err() {
                    SetFocus(field);
                    SendMessageW(field, EM_SETSEL, 0, -1);
                }
                result
            }
            _ => return 0,
        }
    };
    finish(hwnd, page, index, result);
    1
}

#[cfg(test)]
pub(super) fn inspect(hwnd: HWND) -> bool {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{VK_ESCAPE, VK_F1};
    // SAFETY: Send messages to the synthetic dialog's own controls only.
    // Never submit a shortcut, register a hotkey or use real preferences.
    unsafe {
        let list = GetDlgItem(hwnd, ROW);
        let field = GetDlgItem(hwnd, FIELD);
        let button = GetDlgItem(hwnd, RECORD);
        let previous = settings::snapshot();
        for (id, page) in [(GLOBAL, Page::Global), (EDITOR, Page::Editor)] {
            command(hwnd, id, 0);
            if SendMessageW(list, LB_GETCOUNT, 0, 0) != page.slots().count() as isize {
                return false;
            }
            for (index, slot) in page.slots().enumerate() {
                SendMessageW(list, LB_SETCURSEL, index, 0);
                command(hwnd, ROW, LBN_SELCHANGE);
                if text(field)
                    != keys::display(&settings::current(slot))
                        .encode_utf16()
                        .collect::<Vec<_>>()
                {
                    return false;
                }
            }
            command(hwnd, ROW, LBN_DBLCLK);
            if SendMessageW(button, WM_GETDLGCODE, VK_ESCAPE as usize, 0)
                != DLGC_WANTALLKEYS as isize
            {
                return false;
            }
            SendMessageW(button, WM_KEYDOWN, VK_F1 as usize, 1 << 30);
            SendMessageW(button, WM_KEYDOWN, VK_ESCAPE as usize, 0);
            if record::stop(hwnd) {
                return false;
            }
        }
        command(hwnd, RECORD, 0);
        command(hwnd, REFERENCE, 0);
        if record::stop(hwnd)
            || IsWindowVisible(field) != 0
            || IsWindowVisible(GetDlgItem(hwnd, RESET)) != 0
            || SendMessageW(list, LB_GETCOUNT, 0, 0) != Page::Reference.entries().count() as isize
        {
            return false;
        }
        command(hwnd, GLOBAL, 0);
        settings::snapshot() == previous && IsWindowVisible(field) != 0
    }
}
