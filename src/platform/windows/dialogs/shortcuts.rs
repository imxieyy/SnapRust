//! Native shortcut editor. Visual order follows the shared sections, while
//! settings and process snapshots continue to use the original command IDs.
use super::{FIELD, ROW, STATUS, control, text, wide};
use crate::{
    platform::{keys, windows::settings},
    ui::editor::bindings,
};
use windows_sys::{
    Win32::{
        Foundation::HWND,
        UI::{
            Controls::{EM_SETLIMITTEXT, EM_SETSEL},
            Input::KeyboardAndMouse::{EnableWindow, SetFocus},
            WindowsAndMessaging::*,
        },
    },
    core::w,
};

const RESET_ALL: i32 = 104;
const RESTORE: i32 = 106;
const CLEAR: i32 = 107;
const HINT: i32 = 108;
const TABS: [i32; 2] = [75, 172];

#[derive(Clone, Copy)]
struct Row {
    group: &'static str,
    title: &'static str,
    // Slot zero is the tray hotkey. Editor commands use their index + 1.
    slot: usize,
}

fn rows() -> impl Iterator<Item = Row> {
    let capture = Row {
        group: "全局",
        title: "区域截图",
        slot: 0,
    };
    std::iter::once(capture).chain(bindings::sections().iter().flat_map(|&(group, indices)| {
        indices.iter().map(move |&index| Row {
            group,
            title: bindings::title(index),
            slot: index + 1,
        })
    }))
}

fn label(chord: &str) -> String {
    if chord.is_empty() {
        "未设置".into()
    } else {
        keys::display(chord)
    }
}

pub(super) fn init(hwnd: HWND) -> bool {
    // SAFETY: Called on the modal thread during WM_INITDIALOG. The listbox
    // copies tab stops and all labels synchronously, without retaining pointers.
    unsafe {
        SetWindowTextW(hwnd, w!("SnapRust · 快捷键设置"));
        for (x, name) in [(0, "分组"), (TABS[0], "功能"), (TABS[1], "当前快捷键")] {
            control(hwnd, w!("STATIC"), name, 0, 0, [11 + x, 8, 72, 12]);
        }
        let list = control(
            hwnd,
            w!("LISTBOX"),
            "",
            ROW,
            WS_TABSTOP
                | WS_BORDER
                | WS_VSCROLL
                | (LBS_NOTIFY | LBS_NOINTEGRALHEIGHT | LBS_USETABSTOPS) as u32,
            [9, 22, 312, 119],
        );
        if list.is_null()
            || SendMessageW(list, LB_SETTABSTOPS, TABS.len(), TABS.as_ptr() as isize) == 0
        {
            return false;
        }
        control(hwnd, w!("STATIC"), "", HINT, 0, [9, 148, 312, 13]);
        let field = control(
            hwnd,
            w!("EDIT"),
            "",
            FIELD,
            WS_TABSTOP | WS_BORDER | ES_AUTOHSCROLL as u32,
            [9, 164, 178, 17],
        );
        if field.is_null() {
            return false;
        }
        SendMessageW(field, EM_SETLIMITTEXT, 32, 0);
        control(hwnd, w!("STATIC"), "", STATUS, 0, [9, 188, 312, 24]);
        for (id, name, bounds) in [
            (RESTORE, "恢复此项", [194, 163, 66, 18]),
            (CLEAR, "清除", [267, 163, 54, 18]),
            (RESET_ALL, "恢复全部默认值…", [9, 217, 99, 18]),
            (IDOK, "应用", [188, 217, 63, 18]),
            (IDCANCEL, "关闭", [258, 217, 63, 18]),
        ] {
            let style = if id == IDOK {
                BS_DEFPUSHBUTTON as u32
            } else {
                0
            };
            if control(hwnd, w!("BUTTON"), name, id, WS_TABSTOP | style, bounds).is_null() {
                return false;
            }
        }
        refresh_list(hwnd, 0)
    }
}

fn refresh_list(hwnd: HWND, selected: usize) -> bool {
    // SAFETY: Only the owning UI thread rebuilds the live list. The list is
    // unsorted, so an insertion error must abort rather than shift row actions.
    unsafe {
        let list = GetDlgItem(hwnd, ROW);
        let top = SendMessageW(list, LB_GETTOPINDEX, 0, 0).max(0);
        SendMessageW(list, LB_RESETCONTENT, 0, 0);
        for (index, row) in rows().enumerate() {
            let chord = label(&settings::current(row.slot));
            let entry = wide(&format!("{}\t{}\t{chord}", row.group, row.title));
            if SendMessageW(list, LB_ADDSTRING, 0, entry.as_ptr() as isize) != index as isize {
                return false;
            }
        }
        SendMessageW(list, LB_SETTOPINDEX, top as usize, 0);
        if SendMessageW(list, LB_SETCURSEL, selected, 0) < 0 {
            return false;
        }
        let Some(row) = rows().nth(selected) else {
            return false;
        };
        select(hwnd, row);
        true
    }
}

fn select(hwnd: HWND, row: Row) {
    let default = label(settings::default_chord(row.slot));
    let hint = wide(&format!("{}　·　默认 {default}", row.title));
    let value = keys::display(&settings::current(row.slot));
    let instructions = if row.slot == 0 {
        "输入包含 Ctrl 或 Alt 的组合键名称，例如 Ctrl+1，再点「应用」。"
    } else if value.is_empty() && !bindings::binding(row.slot - 1).is_empty() {
        "此项与全局截图快捷键冲突，已停用。请更换或清除后点「应用」。"
    } else {
        "仅在截图编辑器中生效。可输入字母、数字或 F1–F19，例如 T 或 Ctrl+Shift+X，再点「应用」。"
    };
    // SAFETY: The modal dialog owns all controls. Refresh only reflects
    // the selected binding and never changes a shortcut.
    unsafe {
        SetDlgItemTextW(hwnd, HINT, hint.as_ptr());
        SetDlgItemTextW(hwnd, STATUS, wide(instructions).as_ptr());
        EnableWindow(GetDlgItem(hwnd, CLEAR), i32::from(row.slot != 0));
        SetDlgItemTextW(hwnd, FIELD, wide(&value).as_ptr());
        SendDlgItemMessageW(hwnd, FIELD, EM_SETSEL, 0, -1);
    }
}

pub(super) fn command(hwnd: HWND, id: i32, notification: u32) -> isize {
    if !matches!(id, ROW | RESTORE | CLEAR | RESET_ALL | IDOK) {
        return 0;
    }
    // SAFETY: All reads and writes target controls in the current modal
    // dialog. Only Apply and confirmed Reset All change runtime settings.
    unsafe {
        let selected = SendDlgItemMessageW(hwnd, ROW, LB_GETCURSEL, 0, 0);
        if selected < 0 {
            return 0;
        }
        let Some(row) = rows().nth(selected as usize) else {
            return 0;
        };
        let field = GetDlgItem(hwnd, FIELD);
        match id {
            ROW if notification == LBN_SELCHANGE => select(hwnd, row),
            ROW if notification == LBN_DBLCLK => {
                SetFocus(field);
                SendMessageW(field, EM_SETSEL, 0, -1);
            }
            RESTORE | CLEAR if id == RESTORE || row.slot != 0 => {
                let value = if id == RESTORE {
                    keys::display(settings::default_chord(row.slot))
                } else {
                    String::new()
                };
                SetWindowTextW(field, wide(&value).as_ptr());
                SetFocus(field);
                SendMessageW(field, EM_SETSEL, 0, -1);
                SetDlgItemTextW(
                    hwnd,
                    STATUS,
                    w!("点「应用」保存更改，切换功能或关闭窗口可放弃。"),
                );
            }
            RESET_ALL | IDOK => {
                if id == RESET_ALL
                    && MessageBoxW(
                        hwnd,
                        w!("将恢复全局截图和全部编辑器快捷键，你设置的组合将被替换。"),
                        w!("恢复全部默认值？"),
                        MB_OKCANCEL | MB_DEFBUTTON2 | MB_ICONQUESTION,
                    ) != IDOK
                {
                    return 1;
                }
                let value = String::from_utf16_lossy(&text(field));
                match settings::apply(row.slot, &value, id == RESET_ALL) {
                    Ok(hint) => {
                        if !refresh_list(hwnd, selected as usize) {
                            EndDialog(hwnd, 0);
                            return 1;
                        }
                        SetDlgItemTextW(hwnd, STATUS, wide(hint).as_ptr());
                    }
                    Err(reason) => {
                        SetDlgItemTextW(hwnd, STATUS, wide(&reason).as_ptr());
                        SetFocus(field);
                        SendMessageW(field, EM_SETSEL, 0, -1);
                    }
                }
            }
            _ => return 0,
        }
    }
    1
}

#[cfg(test)]
pub(super) fn inspect(hwnd: HWND) -> bool {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::IsWindowEnabled;
    // SAFETY: Only the test's own dialog receives these messages. Do not
    // press Apply, register global hotkeys or write user preferences.
    unsafe {
        let list = GetDlgItem(hwnd, ROW);
        let clear = GetDlgItem(hwnd, CLEAR);
        let field = GetDlgItem(hwnd, FIELD);
        if SendMessageW(list, LB_GETCOUNT, 0, 0) != bindings::COUNT as isize + 1
            || IsWindowEnabled(clear) != 0
        {
            return false;
        }
        let previous = settings::snapshot();
        for (index, row) in rows().enumerate().skip(1) {
            SendMessageW(list, LB_SETCURSEL, index, 0);
            command(hwnd, ROW, LBN_SELCHANGE);
            if IsWindowEnabled(clear) == 0
                || text(field)
                    != keys::display(&settings::current(row.slot))
                        .encode_utf16()
                        .collect::<Vec<_>>()
            {
                return false;
            }
        }
        command(hwnd, CLEAR, 0);
        if !text(field).is_empty() {
            return false;
        }
        command(hwnd, RESTORE, 0);
        settings::snapshot() == previous && !text(field).is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_binding_keeps_its_storage_slot_in_the_organized_list() {
        let mut entries: Vec<_> = rows().collect();
        assert_eq!(entries[0].slot, 0);
        entries.sort_by_key(|entry| entry.slot);
        assert_eq!(entries.len(), bindings::COUNT + 1);
        for (slot, row) in entries.iter().enumerate() {
            assert_eq!(slot, row.slot);
            assert!(!row.group.is_empty() && !row.title.is_empty());
            assert_eq!(settings::current(slot), settings::default_chord(slot));
        }
    }
}
