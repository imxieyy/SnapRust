//! The tray host and the file-based preview both enter the same GPUI editor.
#[cfg(target_os = "macos")]
mod desktop;
#[cfg(target_os = "macos")]
pub(crate) use desktop::{editor_options, run};
#[cfg(windows)]
mod file;
#[cfg(windows)]
pub(crate) use file::run;

use crate::{
    capture::Capture,
    events::SessionId,
    platform,
    ui::editor::{Editor, StartMode},
};
use gpui::{AppContext, AsyncApp, WindowHandle, WindowOptions};

async fn open_editor(
    cx: &mut AsyncApp,
    options: WindowOptions,
    capture: Capture,
    session: SessionId,
    mode: StartMode,
) -> Option<WindowHandle<Editor>> {
    let result = cx
        .open_window(options, move |window, cx| {
            cx.new(|cx| Editor::new(capture, session, mode, window, cx))
        })
        .await;
    match result {
        Ok(editor) => Some(editor),
        Err(_) => {
            platform::message("无法打开截图窗口，请检查显示器连接后重试。");
            None
        }
    }
}
