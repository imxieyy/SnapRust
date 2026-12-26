//! The modal dialog routes commands by the selected tool’s binding slot.
//! Layout, row construction and key recording are independent of dispatch.
mod layout;
mod record;
mod rows;

use super::{FIELD, ROW, STATUS, control, text, wide};
use crate::{
    platform::{keys, windows::settings},
    ui::toolbar::{Move, Toolbar},
};
pub(super) use layout::init;
use rows::Page;
use windows_sys::{
    Win32::{
        Foundation::HWND,
        UI::{
            Controls::{CheckRadioButton, EM_SETSEL},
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
const TOOLBAR: i32 = 123;
const UP: i32 = 140;
const DOWN: i32 = 141;
const FIRST: i32 = 142;
const LAST: i32 = 143;
const DEFAULT_ORDER: i32 = 144;
const KEY_CONTROLS: [i32; 5] = [FIELD, IDOK, RECORD, CLEAR, RESTORE];
const ORDER_CONTROLS: [i32; 5] = [UP, DOWN, FIRST, LAST, DEFAULT_ORDER];
const HEADERS: [i32; 4] = [130, 131, 132, 133];
const COLUMNS: [i32; 4] = [0, 68, 163, 280];

pub(super) fn record_hotkey(slot: usize) -> bool {
    record::forward(slot)
}

fn set(hwnd: HWND, id: i32, value: &str) {
    // SAFETY: The system control copies the temporary string before returning.
    unsafe { SetDlgItemTextW(hwnd, id, wide(value).as_ptr()) };
}

fn switch_page(hwnd: HWND, id: i32) -> bool {
    record::stop(hwnd);
    // SAFETY: Only change visibility of controls in our own live dialog.
    unsafe {
        if CheckRadioButton(hwnd, GLOBAL, TOOLBAR, id) == 0 {
            return false;
        }
        let page = Page::current(hwnd);
        for (id, name) in HEADERS.into_iter().zip(page.headings()) {
            set(hwnd, id, name);
        }
        for (controls, show) in [
            (KEY_CONTROLS.as_slice(), page != Page::Reference),
            (&[RESET], matches!(page, Page::Global | Page::Editor)),
            (&[SUGGEST, FILL], page == Page::Global),
            (&ORDER_CONTROLS, page == Page::Toolbar),
        ] {
            for &item in controls {
                ShowWindow(
                    GetDlgItem(hwnd, item),
                    if show { SW_SHOWNA } else { SW_HIDE },
                );
            }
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
        for (index, entry) in page.entries().into_iter().enumerate() {
            // The list owns the text and a small integer, never a Rust pointer.
            // Zero marks a fixed action. Editable slots are stored one-based.
            let data = entry.slot.map_or(0, |slot| slot as isize + 1);
            if SendMessageW(list, LB_ADDSTRING, 0, wide(&entry.text).as_ptr() as isize)
                != index as isize
                || SendMessageW(list, LB_SETITEMDATA, index, data) < 0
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
    if page == Page::Reference {
        set(hwnd, HINT, "这些操作随当前窗口或编辑状态生效，无需设置。");
        set(
            hwnd,
            STATUS,
            "按 Esc 关闭设置。修改工具按键请切换到「截图编辑」。",
        );
        return;
    }
    let slot = slot_at(hwnd, index);
    // SAFETY: Only the dialog thread accesses these controls, while alive.
    unsafe {
        for id in KEY_CONTROLS {
            EnableWindow(GetDlgItem(hwnd, id), slot.is_some().into());
        }
        if page == Page::Toolbar {
            let count = SendDlgItemMessageW(hwnd, ROW, LB_GETCOUNT, 0, 0);
            for id in [FIRST, UP] {
                EnableWindow(GetDlgItem(hwnd, id), (index > 0).into());
            }
            for id in [LAST, DOWN] {
                EnableWindow(GetDlgItem(hwnd, id), (index as isize + 1 < count).into());
            }
        }
    }
    let Some(slot) = slot else {
        set(hwnd, FIELD, "Esc");
        set(hwnd, HINT, "取消操作固定使用 Esc，可以调整按钮位置。");
        set(hwnd, STATUS, "调整顺序后自动保存。恢复本栏默认只重置顺序。");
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
        Page::Toolbar => "选中工具后用下方按钮调整顺序，自动保存。恢复本栏默认只重置顺序。",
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

fn reload_with_status(hwnd: HWND, page: Page, index: usize, message: &str) {
    record::stop(hwnd);
    if refresh(hwnd, page, index) {
        set(hwnd, STATUS, message);
    } else {
        // SAFETY: Avoid mapping a partially populated list to actions.
        unsafe { EndDialog(hwnd, 0) };
    }
}

fn finish(hwnd: HWND, page: Page, index: usize, result: Result<String, String>) {
    match result {
        Ok(hint) => reload_with_status(hwnd, page, index, &hint),
        Err(reason) => set(hwnd, STATUS, &reason),
    }
}

fn selected_index(hwnd: HWND) -> Option<usize> {
    // SAFETY: The list is owned by this dialog. LB_ERR means no selection.
    usize::try_from(unsafe { SendDlgItemMessageW(hwnd, ROW, LB_GETCURSEL, 0, 0) }).ok()
}

fn slot_at(hwnd: HWND, index: usize) -> Option<usize> {
    // SAFETY: The data is the integer written by refresh, read on the UI thread.
    let data = unsafe { SendDlgItemMessageW(hwnd, ROW, LB_GETITEMDATA, index, 0) };
    usize::try_from(data).ok()?.checked_sub(1)
}

fn move_tool(hwnd: HWND, id: i32, index: usize) {
    let edit = match id {
        FIRST => Move::First,
        UP => Move::Up,
        DOWN => Move::Down,
        LAST => Move::Last,
        DEFAULT_ORDER => Move::Reset,
        _ => return,
    };
    let key = slot_at(hwnd, index).and_then(|slot| slot.checked_sub(settings::GLOBAL_COUNT));
    let (row, message) = match Toolbar::Selection.apply(index, edit, key) {
        Ok(row) => (row, "已保存工具栏顺序，快捷键保持不变。"),
        Err(message) => (index, message),
    };
    reload_with_status(hwnd, Page::Toolbar, row, message);
}

fn recorded(hwnd: HWND, value: &str) {
    if let Some(index) = selected_index(hwnd)
        && let Some(slot) = slot_at(hwnd, index)
    {
        finish(
            hwnd,
            Page::current(hwnd),
            index,
            settings::apply(slot, value, false),
        );
    }
}

pub(super) fn command(hwnd: HWND, id: i32, notification: u32) -> isize {
    if matches!(id, TOOLBAR | GLOBAL | EDITOR | REFERENCE) {
        if !switch_page(hwnd, id) {
            // SAFETY: Never keep a partially initialized settings page open.
            unsafe { EndDialog(hwnd, 0) };
        }
        return 1;
    }
    let Some(index) = selected_index(hwnd) else {
        return 0;
    };
    let page = Page::current(hwnd);
    if id == ROW && notification == LBN_SELCHANGE {
        select(hwnd, page, index);
        return 1;
    }
    if page == Page::Toolbar && ORDER_CONTROLS.contains(&id) {
        move_tool(hwnd, id, index);
        return 1;
    }
    let Some(slot) = slot_at(hwnd, index) else {
        return 0;
    };
    // SAFETY: Read the field and show confirmation only for this modal owner.
    let result = unsafe {
        match id {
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
            RESET if matches!(page, Page::Global | Page::Editor) => {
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
            || SendMessageW(list, LB_GETCOUNT, 0, 0) != Page::Reference.entries().len() as isize
        {
            return false;
        }
        command(hwnd, GLOBAL, 0);
        settings::snapshot() == previous && IsWindowVisible(field) != 0
    }
}
