//! Native Windows services. Only the interactive tray host installs a hotkey.
mod clipboard;
mod dialogs;
mod hotkeys;
pub(crate) use hotkeys::Global;
mod overlay;
mod picker;
pub(crate) mod pin;
mod pixels;
mod recognition;
mod screen;
pub(crate) mod scroll;
pub(crate) mod session;
mod settings;
pub(crate) use settings::{refresh_file_shortcuts, reload};
mod text;
#[cfg(test)]
pub(crate) use text::commit_test_line;
mod tray;
pub(crate) use clipboard::{
    Export, clipboard_version, copy_text, copy_text_at, encode, finish_export, read_image,
};
#[cfg(test)]
pub(crate) use dialogs::show_live_result;
pub(crate) use dialogs::{show_result, show_settings};
pub(crate) use overlay::{focus_editor, hide_editor, show_editor};
pub(crate) use picker::cancel as cancel_picker;
#[cfg(test)]
pub(crate) use screen::check_live_document;
use screen::picked;
pub(crate) use screen::{FrameRequest, Monitor};
pub(crate) use tray::{Tray, remember, show_history};

use super::{DialogKind, EditorServices};
use crate::events::{self, DialogResult, EditorReply, SessionId};
use gpui::{App, Window};
use std::path::Path;
use windows_sys::{
    Win32::UI::WindowsAndMessaging::{MB_ICONINFORMATION, MB_OK, MB_TOPMOST, MessageBoxW},
    core::w,
};

pub(crate) const SERVICES: EditorServices = EditorServices {
    text: Some(text::SERVICE),
    recognition: Some(recognition::SERVICE),
    pin: Some(pin::pin),
    capture: Some(screen::request),
    mount: None,
    preferences: Some(settings::SERVICE),
};

pub(crate) fn message(text: &str) {
    let wide: Vec<_> = text.encode_utf16().chain([0]).collect();
    // SAFETY: A synchronous main-thread dialog borrows two terminated strings.
    unsafe {
        MessageBoxW(
            std::ptr::null_mut(),
            wide.as_ptr(),
            w!("SnapRust"),
            MB_ICONINFORMATION | MB_OK | MB_TOPMOST,
        )
    };
}

pub(crate) fn application() -> gpui::Application {
    screen::enable_per_monitor_dpi();
    // The native tray and picker do not need a D3D device or vsync thread.
    gpui_platform::application().with_windowing(gpui::WindowingRequest::Headless)
}

pub(crate) fn run() {
    if std::env::args_os().nth(1).is_none() {
        screen::enable_per_monitor_dpi();
        gpui_platform::headless().run(session::resident);
    } else {
        application().run(crate::app::run);
    }
}

pub(crate) fn dialog(_: &Window, session: SessionId, kind: DialogKind, text: &str, cx: &mut App) {
    if kind != DialogKind::Save {
        events::send(events::Event::ShowResult(session, kind, text.to_owned()));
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
