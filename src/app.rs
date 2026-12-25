//! Shared capture lifecycle and GPUI editor setup for both desktop hosts.
#[cfg(target_os = "macos")]
mod desktop;
#[cfg(target_os = "macos")]
pub(crate) use desktop::{editor_options, run, run_session};
#[cfg(windows)]
mod file;
#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub(crate) use windows::run;

use crate::{
    capture::Capture,
    events::SessionId,
    platform,
    ui::editor::{Editor, StartMode},
};
use gpui::{
    App, AppContext, AsyncApp, Bounds, DisplayId, WindowBackgroundAppearance, WindowBounds,
    WindowHandle, WindowKind, WindowOptions, point, px, size,
};

// A capture callback and a standalone OCR reply have different lifetimes.
// The desktop host decides when another command can supersede a request.
#[derive(Default)]
enum ScreenRequest {
    #[default]
    Idle,
    Capture(StartMode),
    StandaloneOcr {
        session: SessionId,
        display: platform::ScreenId,
    },
}

impl ScreenRequest {
    // Consume success and cancellation alike. A late capture callback must
    // leave a newer OCR request untouched.
    fn take_capture_mode(&mut self) -> Option<StartMode> {
        let Self::Capture(mode) = *self else {
            return None;
        };
        *self = Self::Idle;
        Some(mode)
    }

    fn ocr_display(&self, session: SessionId) -> Option<platform::ScreenId> {
        match *self {
            Self::StandaloneOcr {
                session: token,
                display,
            } if token == session => Some(display),
            _ => None,
        }
    }
}

fn current<T: 'static>(cx: &App) -> Option<WindowHandle<T>> {
    cx.windows().iter().find_map(|w| w.downcast::<T>())
}

// The native backend positions and reveals the overlay after GPUI releases
// its window borrow. Both the origin and size here are logical points.
fn overlay_options(display: u64, [x, y]: [f32; 2], [width, height]: [f64; 2]) -> WindowOptions {
    let bounds = Bounds::new(
        point(px(x), px(y)),
        size(px(width as f32), px(height as f32)),
    );
    WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        display_id: Some(DisplayId::new(display)),
        kind: WindowKind::PopUp,
        window_background: WindowBackgroundAppearance::Transparent,
        titlebar: None,
        show: false,
        focus: false,
        is_resizable: false,
        is_minimizable: false,
        is_movable: false,
        ..WindowOptions::default()
    }
}

async fn open_editor(
    cx: &mut AsyncApp,
    options: WindowOptions,
    capture: Capture,
    session: SessionId,
    mode: StartMode,
) -> Option<WindowHandle<Editor>> {
    #[cfg(windows)]
    if !windows::enable_rendering(cx).await {
        return None;
    }
    let result = cx
        .open_window(options, move |window, cx| {
            cx.new(|cx| Editor::new(capture, session, mode, window, cx))
        })
        .await;
    match result {
        Ok(editor) => Some(editor),
        Err(_) => {
            #[cfg(windows)]
            cx.update(windows::release_rendering);
            platform::message("无法打开截图窗口，请检查显示器连接后重试。");
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capture_callbacks_consume_only_the_pending_capture() {
        let mut request = ScreenRequest::Capture(StartMode::Pin);
        assert_eq!(request.take_capture_mode(), Some(StartMode::Pin));
        assert!(matches!(request, ScreenRequest::Idle));
        assert_eq!(request.take_capture_mode(), None);

        request = ScreenRequest::StandaloneOcr {
            session: 7,
            display: 2,
        };
        assert_eq!(request.take_capture_mode(), None);
        assert_eq!(request.ocr_display(6), None);
        assert_eq!(request.ocr_display(7), Some(2));
    }

    #[test]
    fn overlay_starts_hidden_at_the_requested_logical_bounds() {
        let options = overlay_options(42, [-1536., 0.], [1536., 864.5]);
        let Some(WindowBounds::Windowed(bounds)) = options.window_bounds else {
            panic!("expected a positioned overlay");
        };
        assert_eq!(bounds.origin, point(px(-1536.), px(0.)));
        assert_eq!(bounds.size, size(px(1536.), px(864.5)));
        assert_eq!(options.display_id, Some(DisplayId::new(42)));
        assert!(matches!(options.kind, WindowKind::PopUp));
        assert!(matches!(
            options.window_background,
            WindowBackgroundAppearance::Transparent
        ));
        assert!(!options.show && !options.focus && options.titlebar.is_none());
        assert!(!options.is_movable && !options.is_resizable && !options.is_minimizable);
    }
}
