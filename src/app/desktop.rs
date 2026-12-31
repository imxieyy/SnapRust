//! Application lifetime and window routing. A capture is either pending,
//! open in an editor, or finished. Floating pins have a separate AppKit lifetime.

use super::{ScreenRequest, current, overlay_options};
use crate::{
    capture::Capture,
    events::{self, Command, DialogResult, EditorReply, Event, Recognition, SessionId},
    platform::{
        self,
        session::{self, DesktopEvent, Reply, Request},
    },
    ui::editor::{Editor, StartMode},
    ui::home::{self, Home},
};
use gpui::{App, AsyncApp, WindowOptions};
use std::time::Duration;

const IDLE_DELAY: Duration = Duration::from_secs(4);

// The picker diagnostic owns its own native lifetime. It cannot capture pixels.
pub fn run(cx: &mut App) {
    start(cx, false);
}

pub fn run_session(cx: &mut App) {
    start(cx, true);
}

fn start(cx: &mut App, is_session: bool) {
    let events = events::channel();
    if is_session {
        if session::install().is_err() {
            cx.quit();
            return;
        }
        cx.on_window_closed(|_, _| DesktopEvent::WindowClosed.send())
            .detach();
    }
    cx.on_app_quit(|_| {
        platform::uninstall();
        async {}
    })
    .detach();
    cx.observe_displays(|_, cx| update_editor_display(cx))
        .detach();

    cx.spawn(async move |cx| {
        let mut app = SnapRust::default();
        let mut timer = None;
        let mut epoch = 0;
        while let Ok(event) = events.recv().await {
            if let Event::Desktop(DesktopEvent::IdleDue(token)) = event {
                if events.is_empty() && app.can_release(cx) {
                    if app.detached {
                        cx.update(|cx| cx.quit());
                        break;
                    }
                    if token == epoch {
                        session::reply(Reply::Idle(app.processed));
                    }
                }
                continue;
            }
            drop(timer.take());
            epoch += 1;
            match event {
                Event::Command(command) => cx.update(|cx| app.handle_command(command, cx)),
                Event::Captured(capture) => app.finish_capture(capture, cx).await,
                Event::Editor { session, reply } => {
                    if matches!(reply, EditorReply::Exported(_)) {
                        app.exports = app.exports.saturating_sub(1);
                    }
                    cx.update(|cx| app.route_reply(session, reply, cx))
                }
                Event::Desktop(event) => cx.update(|cx| app.session_event(event, cx)),
            }
            // A stale timer can be the only event left in the queue. Arm
            // the next deadline even then, or this session can stay forever.
            if is_session && app.can_release(cx) {
                if app.detached && events.is_empty() {
                    cx.update(|cx| cx.quit());
                    break;
                }
                // The timer only queues a check. The event loop revalidates
                // state, and the resident has the last word on newer hotkeys.
                timer = Some(cx.spawn(async move |cx| {
                    cx.background_executor().timer(IDLE_DELAY).await;
                    DesktopEvent::IdleDue(epoch).send();
                }));
            }
        }
    })
    .detach();
}

#[derive(Default)]
struct SnapRust {
    request: ScreenRequest,
    session: SessionId,
    processed: u64,
    pins_busy: bool,
    exports: usize,
    detached: bool,
}

impl SnapRust {
    fn can_release(&self, cx: &AsyncApp) -> bool {
        !self.has_pending_work() && cx.update(|cx| cx.windows().is_empty())
    }

    fn has_pending_work(&self) -> bool {
        self.pins_busy || self.exports != 0 || !matches!(self.request, ScreenRequest::Idle)
    }

    fn session_event(&mut self, event: DesktopEvent, cx: &mut App) {
        match event {
            DesktopEvent::ExportStarted => self.exports += 1,
            DesktopEvent::FromResident(request) => {
                self.processed += 1;
                match request {
                    Request::Menu(tag) => {
                        if let Some(command) = session::menu_command(tag) {
                            self.handle_command(command, cx);
                        }
                    }
                    Request::Region(region) => {
                        self.request = ScreenRequest::Capture(StartMode::Full);
                        region.capture();
                    }
                    Request::Keys(keys) => {
                        keys.apply();
                        self.handle_command(Command::BindingsChanged, cx);
                    }
                }
            }
            DesktopEvent::Pins {
                count,
                hidden,
                busy,
            } => {
                self.pins_busy = busy;
                if !self.detached {
                    session::reply(Reply::Pins { count, hidden });
                } else if busy {
                    // The first pin notification can race the parent's EOF.
                    // Recovery is idempotent and never reveals a hidden pin.
                    session::recover_menu();
                }
            }
            DesktopEvent::Disconnected if !self.detached => {
                self.detached = true;
                if self.pins_busy
                    || !cx.windows().is_empty()
                    || !matches!(self.request, ScreenRequest::Idle)
                {
                    session::recover_menu();
                }
            }
            _ => {}
        }
    }

    fn route_reply(&mut self, session: SessionId, reply: EditorReply, cx: &mut App) {
        if let Some(display) = self.request.ocr_display(session) {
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
            (Command::Quit, editor) => {
                let busy = self.exports > 0
                    || session::pin_io_pending()
                    || editor.is_some_and(|handle| {
                        handle
                            .update(cx, |view, _, _| !view.can_close_window())
                            .unwrap_or(false)
                    });
                if self.processed != 0 && !self.detached {
                    session::reply(if busy { Reply::Busy } else { Reply::Quit });
                }
                if !busy {
                    cx.quit();
                }
            }
            (Command::TogglePins, _) => platform::toggle_pins(),
            (Command::ClosePins, _) => session::close_pins(),
            (Command::BindingsChanged, editor) => {
                if let Some(editor) = editor {
                    let _ = editor.update(cx, |view, _, cx| {
                        view.reload_toolbar();
                        cx.notify();
                    });
                }
                if let Some(home) = current::<Home>(cx) {
                    let _ = home.update(cx, |view, window, cx| {
                        view.reload_toolbar();
                        view.refresh_shortcuts(window);
                        cx.notify();
                    });
                }
            }
            // The global actions above remain available during a request.
            _ if !matches!(self.request, ScreenRequest::Idle) => {}
            (_, Some(editor)) => {
                let _ = editor.update(cx, |view, window, _| {
                    if !view.scrolling() {
                        window.activate_window();
                    }
                });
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
            (Command::RetryCapture, None) => session::reply(Reply::Retry),
            (Command::Settings, None) => session::reply(Reply::Settings),
            (Command::Home, None) => home::open(cx),
        }
    }

    fn begin_capture(&mut self, mode: StartMode) {
        if mode != StartMode::Ocr {
            let Some(capture) = platform::SERVICES.capture else {
                platform::message("当前平台暂不支持屏幕截图。");
                return;
            };
            self.request = ScreenRequest::Capture(mode);
            capture(mode.capture_request());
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
        // Esc can arrive after Vision queued its reply but before presentation.
        if !platform::finish_ocr_wait(self.session) {
            self.request = ScreenRequest::Idle;
            return;
        }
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
        self.session += 1;
        let session = self.session;
        let display = shot.display;
        // The display may disappear between capture and window creation.
        // Keep the frozen pixels and suppress any automatic one-shot action.
        let detached = !cx.update(|cx| shot.display_matches(cx));
        let options = if detached {
            let Some(primary) = cx.update(|cx| cx.primary_display()) else {
                platform::message("没有可用显示器，请连接后重新截图。");
                return;
            };
            let size = primary.bounds().size;
            overlay_options(
                primary.id().into(),
                [0., 0.],
                [size.width.to_f64(), size.height.to_f64()],
            )
        } else {
            editor_options(&shot)
        };
        // The sample ticket still needs a selection. A live crop has
        // already been chosen, even when it covers only part of a display.
        let (mode, action) = if shot.practice {
            (StartMode::Select, None)
        } else {
            mode.editor_launch()
        };
        if let Some(editor) = super::open_editor(cx, options, shot, session, mode).await {
            let _ = editor.update(cx, |view, window, cx| {
                if detached {
                    view.recover_display(window, cx);
                    return;
                }
                view.await_presentation(action);
                platform::overlay(window, display, session, action.is_some());
            });
        }
    }
}

fn close_home(cx: &mut App) {
    if let Some(home) = current::<Home>(cx) {
        let _ = home.update(cx, |_, window, _| window.remove_window());
    }
}

fn update_editor_display(cx: &mut App) {
    if let Some(handle) = current::<Editor>(cx) {
        let _ = handle.update(cx, Editor::display_changed);
    }
}

pub(crate) fn editor_options(shot: &Capture) -> WindowOptions {
    overlay_options(shot.display.into(), [0., 0.], shot.points)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capture_ocr_export_and_hidden_pins_keep_an_empty_session_alive() {
        let mut app = SnapRust::default();
        assert!(!app.has_pending_work());
        app.request = ScreenRequest::Capture(StartMode::Full);
        assert!(app.has_pending_work());
        app.request = ScreenRequest::StandaloneOcr {
            session: 2,
            display: 3,
        };
        assert!(app.has_pending_work());
        app.request = ScreenRequest::Idle;
        app.pins_busy = true;
        assert!(app.has_pending_work());
        app.pins_busy = false;
        app.exports = 1;
        assert!(app.has_pending_work());
        app.exports = 0;
        assert!(!app.has_pending_work());
    }
}
