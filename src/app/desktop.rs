//! Application lifetime and window routing. A capture is either pending,
//! open in an editor, or finished. Floating pins have a separate AppKit lifetime.

use crate::{
    capture::Capture,
    events::{self, Command, DialogResult, EditorReply, Event, Recognition, SessionId},
    history::History,
    platform,
    ui::editor::{Editor, StartMode},
    ui::home::{self, Home},
};
use gpui::{
    App, AsyncApp, Bounds, DisplayId, WindowBounds, WindowHandle, WindowKind, WindowOptions, point,
    px, size,
};

pub fn run(cx: &mut App) {
    let events = events::channel();
    platform::install();
    cx.on_app_quit(|_| {
        platform::uninstall();
        async {}
    })
    .detach();
    cx.observe_displays(|_, cx| close_editor_if_display_changed(cx))
        .detach();

    cx.spawn(async move |cx| {
        let mut app = SnapRust::default();
        while let Ok(event) = events.recv().await {
            match event {
                Event::Command(command) => cx.update(|cx| app.handle_command(command, cx)),
                Event::Captured(capture) => app.finish_capture(capture, cx).await,
                Event::Remember(image) => app.history.remember(image),
                Event::Editor { session, reply } => {
                    cx.update(|cx| app.route_reply(session, reply, cx))
                }
            }
        }
    })
    .detach();
}

// Only one request can own the screen. Standalone OCR opens a native
// region picker and result panel without creating a GPUI editor.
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
    // Consume success and failure alike. A late capture callback cannot
    // clear a newer standalone OCR request.
    fn take_capture_mode(&mut self) -> Option<StartMode> {
        let Self::Capture(mode) = *self else {
            return None;
        };
        *self = Self::Idle;
        Some(mode)
    }
}

#[derive(Default)]
struct SnapRust {
    history: History,
    request: ScreenRequest,
    session: SessionId,
}

impl SnapRust {
    fn route_reply(&mut self, session: SessionId, reply: EditorReply, cx: &mut App) {
        if let ScreenRequest::StandaloneOcr {
            session: token,
            display,
        } = self.request
            && session == token
        {
            self.standalone_ocr_reply(reply, display);
            return;
        }
        if let Some(handle) = current::<Editor>(cx) {
            let _ = handle.update(cx, |editor, window, cx| {
                editor.receive(session, reply, window, cx)
            });
        }
    }

    fn handle_command(&mut self, command: Command, cx: &mut App) {
        match (command, current::<Editor>(cx)) {
            (Command::Quit, _) => cx.quit(),
            (Command::ClearHistory | Command::ToggleHistory, _) => {
                if command == Command::ClearHistory {
                    self.history.clear();
                } else {
                    self.history.toggle();
                }
                if let Some(home) = current::<Home>(cx) {
                    let _ = home.update(cx, |view, window, cx| {
                        view.clear(window);
                        cx.notify();
                    });
                }
            }
            (Command::BindingsChanged, _) => {
                if let Some(home) = current::<Home>(cx) {
                    let _ = home.update(cx, |view, window, _| view.refresh_shortcuts(window));
                }
            }
            // The global actions above remain available during a request.
            _ if !matches!(self.request, ScreenRequest::Idle) => {}
            (_, Some(editor)) => {
                let _ = editor.update(cx, |_, window, _| window.activate_window());
            }
            (Command::Capture(mode), None) => {
                close_home(cx);
                self.begin_capture(mode);
            }
            (Command::Practice, None) => {
                close_home(cx);
                self.request = ScreenRequest::Capture(StartMode::Select);
                events::send(Event::Captured(Capture::practice_on_primary(cx)));
            }
            (Command::RetryCapture, None) => {
                if let Some(home) = current::<Home>(cx) {
                    let _ = home.update(cx, |view, window, _| view.retry_capture(window));
                }
            }
            (Command::Settings, None) => platform::show_settings(),
            (Command::PinClipboard, None) => platform::pin_clipboard(),
            (Command::TogglePins, None) => platform::toggle_pins(),
            (Command::History, None) => home::open(cx, Some(self.history.list())),
            (Command::Home, None) => home::open(cx, None),
        }
    }

    fn begin_capture(&mut self, mode: StartMode) {
        if let Some((request, editor_mode)) = mode.editor_capture() {
            let Some(capture) = platform::SERVICES.capture else {
                platform::message("当前平台暂不支持屏幕截图。");
                return;
            };
            self.request = ScreenRequest::Capture(editor_mode);
            capture(request);
            return;
        }

        self.session += 1;
        let display = platform::choose_ocr_region(self.session);
        if display != 0 {
            self.request = ScreenRequest::StandaloneOcr {
                session: self.session,
                display,
            };
        }
    }

    fn standalone_ocr_reply(&mut self, reply: EditorReply, display: platform::ScreenId) {
        match reply {
            EditorReply::Recognition(Ok(Recognition::Text(text))) => {
                // Keep the request until the user copies or dismisses the result.
                platform::show_ocr(self.session, display, &text);
                return;
            }
            EditorReply::Recognition(Err(reason)) => platform::message(&reason),
            EditorReply::Dialog(DialogResult::CopyText(text)) if !platform::copy_text(&text) => {
                platform::message("剪贴板写入失败，请重试。");
            }
            _ => {}
        }
        self.request = ScreenRequest::Idle;
    }

    async fn finish_capture(&mut self, capture: Option<Capture>, cx: &mut AsyncApp) {
        let (Some(mode), Some(shot)) = (self.request.take_capture_mode(), capture) else {
            return;
        };
        if !cx.update(|cx| shot.display_matches(cx)) {
            platform::message("目标屏幕已断开或尺寸已变，请重新截图。");
            return;
        }

        self.session += 1;
        let session = self.session;
        let display = shot.display;
        let options = editor_options(&shot);
        if let Some(editor) = super::open_editor(cx, options, shot, session, mode).await {
            let _ = editor.update(cx, |_, window, _| {
                platform::overlay(window, display, session)
            });
        }
    }
}

fn current<T: 'static>(cx: &App) -> Option<WindowHandle<T>> {
    cx.windows().iter().find_map(|w| w.downcast::<T>())
}

fn close_home(cx: &mut App) {
    if let Some(home) = current::<Home>(cx) {
        let _ = home.update(cx, |_, window, _| window.remove_window());
    }
}

fn close_editor_if_display_changed(cx: &mut App) {
    if let Some(handle) = current::<Editor>(cx) {
        let _ = handle.update(cx, |view, window, cx| {
            if !view.display_matches(cx) {
                window.remove_window();
                platform::message("显示器布局已改变，请重新截图。");
            }
        });
    }
}

// Start hidden. AppKit places the borderless overlay on the captured
// display after GPUI releases its window borrow.
pub(crate) fn editor_options(shot: &Capture) -> WindowOptions {
    let [width, height] = shot.points;
    let bounds = Bounds::new(
        point(px(0.), px(0.)),
        size(px(width as f32), px(height as f32)),
    );
    WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        display_id: Some(DisplayId::new(shot.display.into())),
        window_background: gpui::WindowBackgroundAppearance::Transparent,
        titlebar: None,
        show: false,
        focus: false,
        kind: WindowKind::PopUp,
        is_resizable: false,
        is_minimizable: false,
        is_movable: false,
        ..WindowOptions::default()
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
        assert!(matches!(
            request,
            ScreenRequest::StandaloneOcr {
                session: 7,
                display: 2
            }
        ));
    }
}
