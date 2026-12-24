//! Transport between AppKit's settings window and the editor's binding table.
//! All calls are made on the main thread. No event tap or input permission.
use super::{ffi, string};
use crate::ui::editor::bindings;
use std::{
    cell::RefCell,
    ffi::{CStr, CString, c_char},
    ptr,
};

/// Mirrors SRShortcutAction in native/macos/desktop/Shortcuts.h.
pub const GLOBAL_COUNT: i32 = 13;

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

#[unsafe(no_mangle)]
extern "C" fn sr_editor_key_count() -> i32 {
    bindings::COUNT as i32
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
