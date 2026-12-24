//! Windows development host. Open a local PNG to exercise the shared editor
//! and export pipeline without requiring a capture device or a global hook.
mod clipboard;
mod icons;
pub(crate) use clipboard::{clipboard_version, copy_png, copy_text};
pub(crate) use icons::icon;

use super::{DialogKind, EditorServices};
use crate::events::{self, DialogResult, EditorReply, SessionId};
use gpui::{App, Window};
use std::path::Path;
use windows_sys::{
    Win32::UI::WindowsAndMessaging::{MB_ICONINFORMATION, MB_OK, MessageBoxW},
    core::w,
};

pub(crate) const SERVICES: EditorServices = EditorServices {
    text: None,
    recognition: None,
    pin: None,
    capture: None,
    mount: None,
    preferences: None,
};

pub(crate) fn message(text: &str) {
    let wide: Vec<_> = text.encode_utf16().chain([0]).collect();
    // SAFETY: A synchronous main-thread dialog borrows two terminated strings.
    unsafe {
        MessageBoxW(
            std::ptr::null_mut(),
            wide.as_ptr(),
            w!("SnapRust"),
            MB_ICONINFORMATION | MB_OK,
        )
    };
}

pub(crate) fn run() {
    gpui_platform::application().run(crate::app::run);
}

pub(crate) fn dialog(_: &Window, session: SessionId, kind: DialogKind, _: &str, cx: &mut App) {
    if kind != DialogKind::Save {
        events::reply(session, EditorReply::Dialog(DialogResult::Cancelled));
        return;
    }
    let choice = cx.prompt_for_new_path(Path::new(""), Some("SnapRust.png"));
    cx.spawn(async move |_| {
        let result = match choice.await {
            Ok(Ok(Some(p))) if p.extension().is_some_and(|e| e.eq_ignore_ascii_case("png")) => {
                DialogResult::SaveTo(p)
            }
            Ok(Ok(None)) => DialogResult::Cancelled,
            _ => {
                // Never append an extension after the OS overwrite prompt:
                // doing so might silently replace a different file.
                message("无法保存，请重试并选择以 .png 结尾的文件名。");
                DialogResult::Cancelled
            }
        };
        events::reply(session, EditorReply::Dialog(result));
    })
    .detach();
}
