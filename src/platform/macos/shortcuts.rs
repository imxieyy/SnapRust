//! Transport between AppKit's settings window and the editor's binding table.
//! All calls are made on the main thread. No event tap or input permission.
use super::{ffi, string};
use crate::ui::{
    editor::bindings,
    toolbar::{Move, Toolbar, ToolbarRow},
};
use std::{
    cell::RefCell,
    ffi::{CStr, CString, c_char},
    ptr,
};

/// Mirrors SRShortcutAction in native/macos/desktop/Shortcuts.h.
const GLOBAL_COUNT: i32 = crate::events::Command::GLOBAL_SHORTCUTS.len() as i32;

pub fn active_shortcut(index: i32) -> String {
    // SAFETY: AppKit lends a UTF-8 string for this synchronous copy.
    unsafe { read(ffi::sr_active_shortcut(index)) }.unwrap_or_default()
}

pub fn global_shortcuts() -> Vec<String> {
    // Index -1 is the extra fallback while Control + 1 is shared.
    (-1..GLOBAL_COUNT)
        .map(active_shortcut)
        .filter(|s| !s.is_empty())
        .collect()
}

unsafe fn read(value: *const c_char) -> Option<String> {
    (!value.is_null()).then(|| {
        unsafe { CStr::from_ptr(value) }
            .to_string_lossy()
            .into_owned()
    })
}

pub fn editor_preference(id: &str) -> Option<String> {
    // SAFETY: nil means absent. An empty string deliberately disables a key.
    unsafe { read(ffi::sr_editor_preference(string(id).as_ptr())) }
}

pub fn save_editor_preference(id: &str, value: Option<&str>) {
    let chord = value.map(string);
    // SAFETY: defaults copies both arguments before returning.
    unsafe {
        ffi::sr_save_editor_preference(
            string(id).as_ptr(),
            chord.as_ref().map_or(ptr::null(), |item| item.as_ptr()),
        )
    }
}

thread_local! {
    // Native callers immediately copy each value before the next call. Do
    // not hold a mutable borrow while a callback can reenter AppKit.
    static REPLY: RefCell<CString> = RefCell::new(CString::default());
}

fn reply(text: &str) -> *const c_char {
    REPLY.with_borrow_mut(|last| {
        *last = string(text);
        last.as_ptr()
    })
}

// Mirrors SnapRust.h. AppKit rebuilds the rows synchronously on the main
// thread. Keep a single snapshot so a concurrent edit cannot pair one
// button's title with another button's shortcut while building the list.
thread_local! {
    static TOOLBAR_ROWS: RefCell<Vec<ToolbarRow>> = const { RefCell::new(Vec::new()) };
}

fn toolbar(launcher: bool) -> Toolbar {
    if launcher {
        Toolbar::Launcher
    } else {
        Toolbar::Selection
    }
}

#[repr(C)]
struct ToolbarItem {
    title: *const c_char,
    shortcut: i32,
}

#[repr(C)]
struct ToolbarResult {
    error: *const c_char,
    row: i32,
}

#[unsafe(no_mangle)]
extern "C" fn sr_toolbar_load(launcher: bool) -> i32 {
    let items = toolbar(launcher).items();
    let count = items.len() as i32;
    TOOLBAR_ROWS.set(items);
    count
}

// The returned structs are passed by value. Any non-null pointer is lent by
// reply() until the next bridge call and is copied immediately by AppKit.
#[unsafe(no_mangle)]
extern "C" fn sr_toolbar_item(row: i32) -> ToolbarItem {
    let item =
        TOOLBAR_ROWS.with_borrow(|items| items.get(row as usize).copied().unwrap_or_default());
    ToolbarItem {
        title: reply(item.label),
        shortcut: item.shortcut.map_or(-1, |i| i as i32),
    }
}

#[unsafe(no_mangle)]
extern "C" fn sr_toolbar_move(launcher: bool, row: i32, edit: i32) -> ToolbarResult {
    let edit = match edit {
        0 => Move::First,
        1 => Move::Up,
        2 => Move::Down,
        3 => Move::Last,
        4 => Move::Reset,
        _ => {
            return ToolbarResult {
                error: reply("请选择有效的排序操作。"),
                row,
            };
        }
    };
    let Some(item) = TOOLBAR_ROWS.with_borrow(|items| items.get(row as usize).copied()) else {
        return ToolbarResult {
            error: reply("工具栏已更新，请重新选择要移动的工具。"),
            row,
        };
    };
    match toolbar(launcher).apply(row as usize, edit, item.shortcut) {
        Ok(index) => ToolbarResult {
            error: ptr::null(),
            row: index as i32,
        },
        Err(message) => ToolbarResult {
            error: reply(message),
            row,
        },
    }
}

#[unsafe(no_mangle)]
extern "C" fn sr_editor_key_count() -> i32 {
    bindings::COUNT as i32
}

fn editor_row(row: i32) -> Option<(&'static str, usize)> {
    let mut row = usize::try_from(row).ok()?;
    for &(section, indices) in bindings::sections() {
        if let Some(&index) = indices.get(row) {
            return Some((section, index));
        }
        row -= indices.len();
    }
    None
}

#[unsafe(no_mangle)]
extern "C" fn sr_editor_key_index(row: i32) -> i32 {
    editor_row(row).map_or(-1, |(_, index)| index as i32)
}

#[unsafe(no_mangle)]
extern "C" fn sr_editor_key_section(row: i32) -> *const c_char {
    reply(editor_row(row).map_or("", |(section, _)| section))
}

// AppKit copies the UTF-8 SVG immediately on the main thread. The settings
// page and toolbar use the same icon even when an action gets a new key.
#[unsafe(no_mangle)]
extern "C" fn sr_shortcut_icon(editor: bool, index: i32) -> *const c_char {
    let icon = if editor {
        bindings::icon(index as usize)
    } else {
        crate::ui::home::shortcut_icon(index)
    };
    reply(
        icon.and_then(|i| std::str::from_utf8(i.artwork()).ok())
            .unwrap_or(""),
    )
}

#[unsafe(no_mangle)]
extern "C" fn sr_editor_key_title(index: i32) -> *const c_char {
    reply(bindings::title(index as usize))
}

#[unsafe(no_mangle)]
extern "C" fn sr_editor_key_binding(index: i32) -> *const c_char {
    reply(&bindings::binding(index as usize))
}

#[unsafe(no_mangle)]
extern "C" fn sr_editor_key_default(index: i32) -> *const c_char {
    reply(bindings::default_binding(index as usize))
}

#[unsafe(no_mangle)]
extern "C" fn sr_editor_key_set(index: i32, chord: *const c_char) -> *const c_char {
    // SAFETY: the settings window holds the input string for this call.
    let Some(value) = (unsafe { read(chord) }) else {
        return reply("快捷键为空。");
    };
    match bindings::set(index as usize, &value) {
        Ok(()) => ptr::null(),
        Err(error) => reply(&error),
    }
}

#[unsafe(no_mangle)]
extern "C" fn sr_editor_key_reset() {
    bindings::reset()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toolbar_rows_have_stable_binding_indices_and_one_fixed_command() {
        for (launcher, count, fixed) in [(false, 17, "取消"), (true, 12, "设置")] {
            assert_eq!(sr_toolbar_load(launcher), count);
            let rows = (0..count)
                .map(|row| {
                    let item = sr_toolbar_item(row);
                    // SAFETY: copy this borrowed UTF-8 label before the next call.
                    (unsafe { read(item.title) }.unwrap(), item.shortcut)
                })
                .collect::<Vec<_>>();
            assert_eq!(rows.iter().filter(|(_, index)| *index < 0).count(), 1);
            assert!(
                rows.iter()
                    .any(|(label, index)| label == fixed && *index == -1)
            );
            if launcher {
                assert_eq!(rows[0].1, 0);
            } else {
                assert_eq!(rows.last().unwrap(), &("贴到桌面".to_owned(), 12));
            }
            assert_eq!(sr_toolbar_item(count).shortcut, -1);
            assert!(!sr_toolbar_move(launcher, -1, 1).error.is_null());
            assert!(!sr_toolbar_move(launcher, 0, 5).error.is_null());
            let last = sr_toolbar_move(launcher, 0, 3);
            assert!(last.error.is_null());
            assert_eq!(last.row, count - 1);
            let first = sr_toolbar_move(launcher, count - 1, 0);
            assert!(first.error.is_null());
            assert_eq!(first.row, 0);
        }
    }

    #[test]
    fn settings_rows_resolve_to_live_toolbar_icons() {
        assert_eq!(sr_editor_key_index(-1), -1);
        assert_eq!(sr_editor_key_index(sr_editor_key_count()), -1);
        for row in 0..sr_editor_key_count() {
            let index = sr_editor_key_index(row);
            assert!(
                !unsafe { read(sr_editor_key_section(row)) }
                    .unwrap()
                    .is_empty()
            );
            assert!(
                unsafe { read(sr_shortcut_icon(true, index)) }
                    .unwrap()
                    .starts_with("<svg")
            );
        }
        for index in 0..GLOBAL_COUNT {
            assert!(
                unsafe { read(sr_shortcut_icon(false, index)) }
                    .unwrap()
                    .starts_with("<svg")
            );
        }
    }

    #[test]
    fn editor_bridge_distinguishes_clear_from_reset() {
        let index = 0;
        let old = unsafe { read(sr_editor_key_default(index)) }.unwrap();
        assert!(!old.is_empty());
        assert!(sr_editor_key_set(index, c"".as_ptr()).is_null());
        assert_eq!(
            unsafe { read(sr_editor_key_binding(index)) }.as_deref(),
            Some("")
        );
        assert!(!sr_editor_key_set(index, c"escape".as_ptr()).is_null());
        sr_editor_key_reset();
        assert_eq!(unsafe { read(sr_editor_key_binding(index)) }, Some(old));
        assert!(!sr_editor_key_set(-1, c"x".as_ptr()).is_null());
    }
}
