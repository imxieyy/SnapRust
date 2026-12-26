//! The default Windows host has a tray lifetime. An explicit PNG (or --open)
//! stays a one-shot file editor with no hotkey and no desktop read.
use super::{ScreenRequest, file, open_editor, overlay_options};
use crate::{
    capture::Capture,
    events::{
        self, DialogResult, EditorReply, Event, Recognition, RecognitionKind, SessionId,
        WindowsCommand,
    },
    platform::{
        self,
        windows::{
            self, FrameRequest, Global, Monitor, Tray,
            session::{self, Signal},
        },
    },
    ui::editor::{Editor, StartMode},
};
use gpui::{App, AsyncApp, QuitMode, WindowHandle, WindowOptions};
use snaprust_core::actions::{Action, CaptureRequest};
use std::path::PathBuf;

pub(super) async fn enable_rendering(cx: &mut AsyncApp) -> bool {
    if cx.update(|cx| cx.graphical_environment().is_some()) {
        return true;
    }
    let mode = gpui::WindowingRequest::Windowed(gpui::GraphicalEnvironment::detect());
    if cx.update(|cx| cx.request_windowing(mode)).await.is_err() {
        platform::message("无法初始化图形设备，请检查显示驱动和当前桌面会话。");
        return false;
    }
    true
}

pub(super) fn release_rendering(cx: &mut App) {
    if cx.windows().is_empty() && cx.graphical_environment().is_some() {
        cx.request_windowing(gpui::WindowingRequest::Headless)
            .detach();
    }
}

fn window_lifetime(cx: &mut App, one_shot: bool) {
    cx.set_quit_mode(QuitMode::Explicit);
    // Run after GPUI drops the closed window. The next editor reattaches
    // the device, including after a change of display or graphics adapter.
    cx.on_window_closed(move |cx, _| {
        cx.defer(move |cx| {
            if cx.windows().is_empty() {
                windows::pin::focus_pending();
                if one_shot && !windows::pin::any() {
                    cx.quit();
                    return;
                }
                release_rendering(cx);
            }
        });
    })
    .detach();
}

pub(crate) fn run(cx: &mut App) {
    let events = events::channel();
    let arg = std::env::args_os().nth(1).filter(|v| v != session::ARG);
    window_lifetime(cx, arg.is_some());
    let menu = if arg.is_none() {
        let Ok(menu) = Tray::window() else {
            cx.quit();
            return;
        };
        if session::listen().is_err() {
            cx.quit();
            return;
        }
        cx.on_window_closed(|_, _| events::send(Event::Session(0, Signal::Closed)))
            .detach();
        cx.on_app_quit(|_| {
            windows::cancel_picker();
            windows::pin::close_all();
            async {}
        })
        .detach();
        Some(menu)
    } else {
        None
    };

    cx.spawn(async move |cx| {
        let mut host = Host {
            one_shot: arg.is_some(),
            ..Default::default()
        };
        if let Some(arg) = arg {
            let path = (arg != "--open").then(|| PathBuf::from(arg));
            if !host.open_file(path, cx).await {
                cx.update(|cx| cx.quit());
                return;
            }
        }
        let mut idle = None;
        while let Ok(event) = events.recv().await {
            drop(idle.take());
            match event {
                Event::SessionBindings(keys) => {
                    windows::reload(&keys);
                    refresh_bindings(cx);
                    Signal::Ack.notify();
                }
                Event::Session(_, signal) => {
                    let Some(menu) = &menu else { continue };
                    match signal {
                        Signal::Menu if host.detached => menu.menu(menu.registered()),
                        Signal::Menu | Signal::MenuNoKey => menu.menu(signal == Signal::Menu),
                        Signal::Select => host.command(WindowsCommand::Select, cx).await,
                        Signal::Quit => host.command(WindowsCommand::Quit, cx).await,
                        Signal::Disconnected => {
                            // Normally the resident closes the pipe only after
                            // Idle. If it died during editing, keep unsaved work
                            // and give hidden pins a reachable local menu.
                            host.detached = true;
                            if !host.can_release(cx)
                                && let Err(reason) = menu.attach()
                            {
                                platform::message(reason);
                            }
                        }
                        Signal::Closed => {}
                        _ => {
                            let Some(global) = signal.shortcut() else {
                                continue;
                            };
                            host.command(WindowsCommand::Shortcut(global), cx).await;
                        }
                    }
                    if !host.detached && signal != Signal::Closed {
                        Signal::Ack.notify();
                    }
                }
                Event::Windows(command) => host.command(command, cx).await,
                Event::Frame(request) => host.frame(request, cx).await,
                Event::Captured(shot) => host.finish(shot, cx).await,
                Event::Editor { session, reply } => host.route(session, reply, cx),
                Event::Remember(image) => windows::remember(image),
                Event::PinExported(token, result) => windows::pin::complete(token, result),
                Event::Pin(image) => {
                    if !windows::pin::open_image(image) {
                        platform::message("无法创建贴图，请检查显示器后重试。");
                    }
                }
                Event::ShowResult(session, kind, text) => {
                    if session == host.session && current(cx).is_some() {
                        windows::show_result(kind, &text);
                        host.route(session, EditorReply::Dialog(DialogResult::Cancelled), cx);
                    }
                }
            }
            // Never expire an active or hidden pin, a pending capture, a
            // result dialog or opt-in history. Each event cancels the timer.
            if !host.one_shot && events.is_empty() && host.can_release(cx) {
                if host.detached {
                    cx.update(|cx| cx.quit());
                    return;
                }
                idle = Some(cx.spawn(async |cx| {
                    cx.background_executor()
                        .timer(std::time::Duration::from_secs(4))
                        .await;
                    Signal::Idle.notify();
                }));
            }
        }
    })
    .detach();
}

fn current(cx: &AsyncApp) -> Option<WindowHandle<Editor>> {
    cx.update(|cx| super::current(cx))
}

fn refresh_bindings(cx: &mut AsyncApp) {
    if let Some(editor) = current(cx) {
        let _ = editor.update(cx, |view, _, cx| {
            view.reload_toolbar();
            cx.notify();
        });
    }
}

// Windows uses the live picker for all region actions. Never grab a full
// desktop behind a Pin, Save, Copy or recognition shortcut before confirmation.
fn capture_request(mode: StartMode) -> CaptureRequest<platform::ScreenId> {
    match mode {
        StartMode::Full | StartMode::Color => CaptureRequest::FullDisplay,
        _ => CaptureRequest::ChooseRegion,
    }
}

// The native picker has already confirmed a crop, including its screen offset.
// Consume the launcher action once, so a cancelled save (or failed export)
// leaves the same selection in the ordinary editor. Color waits for a click.
fn editor_launch(mut mode: StartMode) -> (StartMode, Option<Action>) {
    if mode == StartMode::Color {
        (mode, None)
    } else {
        (StartMode::Full, mode.take_selection())
    }
}

#[derive(Default)]
struct Host {
    one_shot: bool,
    detached: bool,
    session: SessionId,
    request: ScreenRequest,
    monitor: Option<Monitor>,
}

impl Host {
    fn can_release(&self, cx: &AsyncApp) -> bool {
        matches!(self.request, ScreenRequest::Idle)
            && !windows::pin::any()
            && !Tray::history_enabled()
            && current(cx).is_none()
    }

    fn route(&mut self, session: SessionId, reply: EditorReply, cx: &mut AsyncApp) {
        if self.request.ocr_display(session).is_some() {
            self.request = ScreenRequest::Idle;
            match reply {
                EditorReply::Recognition(Ok(Recognition::Text(text))) => {
                    windows::show_result(platform::DialogKind::Ocr, &text)
                }
                EditorReply::Recognition(Err(reason)) => platform::message(&reason),
                _ => {}
            }
            return;
        }
        if let Some(editor) = current(cx) {
            let _ = editor.update(cx, |v, w, c| v.receive(session, reply, w, c));
            // A display change can arrive while a file dialog or a save
            // is keeping the editor alive. Recheck on return.
            if self.monitor.is_some_and(|m| !m.current()) {
                close_lost(editor, cx);
            }
        }
    }

    async fn command(&mut self, command: WindowsCommand, cx: &mut AsyncApp) {
        use WindowsCommand::*;
        match command {
            PinsClosed => {
                if self.one_shot && current(cx).is_none() && !windows::pin::any() {
                    cx.update(|cx| cx.quit());
                }
            }
            Shortcut(Global::TogglePins) => windows::pin::toggle_all(),
            ClosePins => windows::pin::close_all(),
            Shortcut(Global::PinClipboard) => {
                let result = cx
                    .background_executor()
                    .spawn(async { windows::read_image() })
                    .await;
                match result {
                    Ok(image) => events::send(Event::Pin(image)),
                    Err(reason) => platform::message(reason),
                }
            }
            Settings if self.detached => {
                windows::show_settings();
                refresh_bindings(cx);
            }
            Settings => Signal::Settings.notify(),
            Quit => self.quit(cx),
            DisplaysChanged => {
                if let Some(editor) = current(cx)
                    && self.monitor.is_some_and(|m| !m.current())
                {
                    close_lost(editor, cx);
                }
            }
            // History must not supersede an in-flight standalone OCR result.
            Shortcut(Global::History) if !matches!(self.request, ScreenRequest::Idle) => {}
            Select | Shortcut(_) | Open if !self.prepare_request(cx) => {}
            Open => {
                self.open_file(None, cx).await;
            }
            Select | Shortcut(Global::Select) => self.begin_capture(StartMode::Select),
            Shortcut(Global::Full) => self.begin_capture(StartMode::Full),
            Shortcut(Global::Ocr) => self.begin_capture(StartMode::Ocr),
            Shortcut(Global::AnnotateText) => self.begin_capture(StartMode::AnnotateText),
            Shortcut(Global::Pin) => self.begin_capture(StartMode::Pin),
            Shortcut(Global::Save) => self.begin_capture(StartMode::Save),
            Shortcut(Global::Copy) => self.begin_capture(StartMode::Copy),
            Shortcut(Global::Color) => self.begin_capture(StartMode::Color),
            Shortcut(Global::Qr) => self.begin_capture(StartMode::Qr),
            Shortcut(Global::Scroll) => self.begin_capture(StartMode::Scroll),
            Shortcut(Global::History) => windows::show_history(),
        }
    }

    fn quit(&self, cx: &mut AsyncApp) {
        if windows::pin::busy() {
            platform::message("正在导出贴图，请完成后再退出。");
            return;
        }
        if let Some(editor) = current(cx)
            && editor
                .update(cx, |editor, _, _| !editor.can_close_window())
                .unwrap_or(false)
        {
            return;
        }
        if !self.one_shot && !self.detached {
            Signal::Quit.notify();
        }
        cx.update(|cx| cx.quit());
    }

    // A new command may supersede standalone OCR, but never a live picker
    // or an editor. Return to the existing editor if it can take focus.
    fn prepare_request(&mut self, cx: &mut AsyncApp) -> bool {
        if matches!(self.request, ScreenRequest::Capture(_)) {
            return false;
        }
        if let Some(editor) = current(cx) {
            if self.monitor.is_some_and(|m| !m.current()) {
                close_lost(editor, cx);
            } else if editor
                .update(cx, |v, _, _| v.can_close_window())
                .unwrap_or(false)
            {
                windows::focus_editor(editor, cx);
            }
            return false;
        }
        self.monitor = None;
        self.request = ScreenRequest::Idle;
        true
    }

    fn begin_capture(&mut self, mode: StartMode) {
        if let Some(capture) = platform::SERVICES.capture {
            self.request = ScreenRequest::Capture(mode);
            capture(capture_request(mode));
        }
    }

    async fn open_file(&mut self, path: Option<PathBuf>, cx: &mut AsyncApp) -> bool {
        self.session += 1;
        let Some(editor) = file::open(cx, path, self.session).await else {
            return false;
        };
        if self.one_shot {
            // The tray normally notifies the editor when settings close.
            // A file opened from Explorer has no session, so refresh on focus.
            let _ = editor.update(cx, |_, window, cx| {
                cx.observe_window_activation(window, |view, window, cx| {
                    if window.is_window_active() {
                        let keys_changed = windows::refresh_file_shortcuts();
                        if view.reload_toolbar() || keys_changed {
                            cx.notify();
                        }
                    }
                })
                .detach();
            });
        }
        protect_export(editor, cx);
        true
    }

    async fn frame(&mut self, request: FrameRequest, cx: &mut AsyncApp) {
        let monitor = request.monitor;
        if let Some(session) = request.session {
            // A queued resize can outlive its editor. Reject it before hiding
            // anything or reading any pixels, even on an identical display.
            let Some(editor) = current(cx) else { return };
            if !self.can_replace(session, monitor) || !windows::hide_editor(editor, cx) {
                events::reply(session, EditorReply::Recaptured(None));
                return;
            }
            let result = request.capture(cx).await;
            if current(cx).is_none() {
                return;
            }
            if !monitor.current() || !windows::show_editor(editor, monitor, cx) {
                close_lost(editor, cx);
                return;
            }
            // The editor restores its last valid crop on errors.
            events::reply(session, EditorReply::Recaptured(result.ok()));
        } else if matches!(self.request, ScreenRequest::Capture(_)) && current(cx).is_none() {
            self.monitor = Some(monitor);
            let result = request.capture(cx).await;
            let shot = match result {
                Ok(shot) => Some(shot),
                Err(reason) => {
                    platform::message(reason);
                    None
                }
            };
            events::send(Event::Captured(shot));
        }
    }

    fn can_replace(&self, session: SessionId, monitor: Monitor) -> bool {
        matches!(self.request, ScreenRequest::Idle)
            && self.session == session
            && self.monitor == Some(monitor)
    }

    async fn finish(&mut self, shot: Option<Capture>, cx: &mut AsyncApp) {
        let (Some(mode), Some(shot), Some(monitor)) =
            (self.request.take_capture_mode(), shot, self.monitor)
        else {
            return;
        };
        if !monitor.current() {
            platform::message("目标显示器已改变，请重新截图。");
            return;
        }
        self.session += 1;
        if mode == StartMode::Ocr {
            self.request = ScreenRequest::StandaloneOcr {
                session: self.session,
                display: monitor.id,
            };
            platform::recognize_region(
                &shot.image,
                shot.image.bounds(),
                RecognitionKind::Text,
                self.session,
            );
            return;
        }
        let (mode, action) = editor_launch(mode);
        let Some(editor) = open_editor(cx, options(monitor), shot, self.session, mode).await else {
            return;
        };
        protect_export(editor, cx);
        let _ = editor.update(cx, |_, window, _| {
            window.set_window_title("SnapRust · 截图编辑")
        });
        if !monitor.current() || !windows::show_editor(editor, monitor, cx) {
            close_lost(editor, cx);
        } else if let Some(action) = action {
            // Native dialogs, pins and scroll controls need a visible owner
            // already positioned on the monitor where the user made the crop.
            let _ = editor.update(cx, |view, window, cx| view.action(action, window, cx));
        }
    }
}

fn close_lost(editor: WindowHandle<Editor>, cx: &mut AsyncApp) {
    if editor
        .update(cx, |v, w, _| {
            if !v.can_close_window() {
                return false;
            }
            w.remove_window();
            true
        })
        .unwrap_or(false)
    {
        platform::message("显示器已断开或尺寸发生变化，请重新截图。");
    }
}

fn protect_export(editor: WindowHandle<Editor>, cx: &mut AsyncApp) {
    let _ = editor.update(cx, |_, window, cx| {
        let view = cx.weak_entity();
        window.on_window_should_close(cx, move |_, cx| {
            view.upgrade()
                .is_none_or(|editor| editor.read(cx).can_close_window())
        });
    });
}

fn options(monitor: Monitor) -> WindowOptions {
    let origin = monitor.origin.map(|v| v as f32 * 96. / monitor.dpi as f32);
    overlay_options(monitor.id, origin, monitor.points())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn region_shortcuts_wait_for_confirmation_and_keep_the_exact_crop() {
        use crate::paint::Tool;
        let crop = [71, 43, 942, 588];
        for (mode, expected) in [
            (StartMode::Select, None),
            (StartMode::Pin, Some(Action::Pin)),
            (StartMode::Copy, Some(Action::Copy)),
            (StartMode::Save, Some(Action::Save)),
            (StartMode::AnnotateText, Some(Action::Tool(Tool::Text))),
            (StartMode::Qr, Some(Action::Recognize(RecognitionKind::Qr))),
            (StartMode::Scroll, Some(Action::Scroll)),
        ] {
            assert_eq!(capture_request(mode), CaptureRequest::ChooseRegion);
            let (launch, action) = editor_launch(mode);
            assert_eq!(action, expected);
            let (mut editing, selection) = launch.initial(crop);
            assert_eq!(selection, Some(crop));
            assert_eq!(editing, StartMode::Select);
            assert_eq!(editing.take_selection(), None);
        }
        assert_eq!(
            capture_request(StartMode::Ocr),
            CaptureRequest::ChooseRegion
        );
    }

    #[test]
    fn full_display_selects_every_pixel_but_color_waits_for_input() {
        let bounds = [0, 0, 1920, 1080];
        for mode in [StartMode::Full, StartMode::Color] {
            assert_eq!(capture_request(mode), CaptureRequest::FullDisplay);
            assert_eq!(editor_launch(mode), (mode, None));
        }
        assert_eq!(
            StartMode::Full.initial(bounds),
            (StartMode::Select, Some(bounds))
        );
        assert_eq!(StartMode::Color.initial(bounds), (StartMode::Color, None));
    }

    #[test]
    #[ignore = "Opens native editor windows and pins with generated pixels"]
    fn reopen_overlay_after_releasing_gpu() {
        use std::{cell::Cell, rc::Rc, time::Duration};

        const MODES: [StartMode; 4] = [
            StartMode::Select,
            StartMode::AnnotateText,
            StartMode::Full,
            StartMode::Pin,
        ];
        let completed = Rc::new(Cell::new(0));
        let events = events::channel();
        let count = completed.clone();
        windows::application().run(move |cx| {
            window_lifetime(cx, false);
            cx.spawn(async move |cx| {
                let monitor = Monitor::under_cursor().unwrap();
                // A failed open has no on_window_closed notification.
                assert!(enable_rendering(cx).await);
                assert!(enable_rendering(cx).await);
                cx.update(release_rendering);
                assert!(cx.update(|cx| cx.graphical_environment().is_none()));
                let mut host = Host {
                    monitor: Some(monitor),
                    ..Host::default()
                };
                for mode in MODES {
                    let sample = image::RgbaImage::from_fn(320, 160, |x, y| {
                        image::Rgba([x as u8, y as u8, 140, 255])
                    });
                    let shot = Capture {
                        image: crate::frame::FrozenFrame::from(sample.clone())
                            .with_origin([32, 48]),
                        screen_pixels: monitor.size,
                        points: monitor.points(),
                        display: monitor.id,
                        windows: Vec::new(),
                        practice: false,
                    };
                    host.request = ScreenRequest::Capture(mode);
                    let opened = std::time::Instant::now();
                    host.finish(Some(shot), cx).await;
                    println!(
                        "320x160 synthetic capture to {mode:?}: {:.2} ms",
                        opened.elapsed().as_secs_f64() * 1000.
                    );
                    cx.background_executor()
                        .timer(Duration::from_millis(220))
                        .await;
                    if mode == StartMode::Pin {
                        // The direct command must have finished without a
                        // second click, using only the injected region.
                        assert!(current(cx).is_none());
                        assert!(windows::pin::confirm_live_paint());
                        assert!(windows::pin::focused());
                        windows::pin::close_all();
                        assert!(!windows::pin::any());
                        assert!(cx.update(|cx| cx.graphical_environment().is_none()));
                        count.set(count.get() + 1);
                        continue;
                    }
                    let editor = current(cx).unwrap();
                    assert!(cx.update(|cx| cx.graphical_environment().is_some()));
                    assert!(windows::hide_editor(editor, cx));
                    assert!(windows::show_editor(editor, monitor, cx));
                    if mode == StartMode::Full {
                        let now = std::time::Instant::now();
                        editor
                            .update(cx, |v, window, c| v.finish_with_pin(window, c))
                            .unwrap();
                        cx.background_executor()
                            .timer(Duration::from_millis(80))
                            .await;
                        assert!(current(cx).is_none());
                        assert!(windows::pin::focused());
                        println!(
                            "pin focused after editor release at {:.2} ms (includes 80ms wait)",
                            now.elapsed().as_secs_f64() * 1000.
                        );
                        windows::pin::close_all();
                        assert!(!windows::pin::any());
                    } else if mode == StartMode::Select {
                        editor
                            .update(cx, |view, window, cx| {
                                view.check_reader_redaction(cx);
                                window.remove_window();
                            })
                            .unwrap();
                    } else {
                        editor
                            .update(cx, |v, w, c| v.start_test_text(w, c))
                            .unwrap();
                        cx.background_executor()
                            .timer(Duration::from_millis(160))
                            .await;
                        let manual =
                            std::env::var_os("SNAPRUST_MANUAL_IME").is_some_and(|v| v == "1");
                        if manual {
                            eprintln!(
                                "请在 SnapRust 编辑器输入 nihao，按空格选择“你好”，再按回车。"
                            );
                        } else {
                            windows::commit_test_line();
                        }
                        let deadline = std::time::Instant::now()
                            + Duration::from_secs(if manual { 40 } else { 5 });
                        let response = loop {
                            if let Ok(event) = events.try_recv() {
                                break event;
                            }
                            assert!(std::time::Instant::now() < deadline, "annotation timeout");
                            cx.background_executor()
                                .timer(Duration::from_millis(10))
                                .await;
                        };
                        let Event::Editor { session, reply } = response else {
                            panic!("missing annotation");
                        };
                        assert_eq!(session, host.session);
                        host.route(session, reply, cx);
                        let expected = editor
                            .update(cx, |v, _, _| {
                                v.test_composite(if manual { "你好" } else { "你好 SnapRust" })
                            })
                            .unwrap();
                        assert!(expected.as_ref() != &sample);
                        assert_eq!(expected[(0, 0)], sample[(0, 0)]);
                        // Stand in only for the native dialog. Exercise the real
                        // editor, worker, reply channel and automatic close.
                        let directory = tempfile::tempdir().unwrap();
                        let path = directory.path().join("窗口导出.png");
                        let save =
                            || EditorReply::Dialog(events::DialogResult::SaveTo(path.clone()));
                        host.route(host.session - 1, save(), cx);
                        assert!(editor.update(cx, |v, _, _| v.can_close_window()).unwrap());
                        host.route(host.session, save(), cx);
                        assert!(!editor.update(cx, |v, _, _| v.can_close_window()).unwrap());
                        let Event::Editor { session, reply } = events.recv().await.unwrap() else {
                            panic!("missing export result");
                        };
                        assert_eq!(session, host.session);
                        host.route(session, reply, cx);
                        assert!(current(cx).is_none());
                        assert!(image::open(path).unwrap().into_rgba8() == *expected);
                        directory.close().unwrap();
                    }
                    cx.background_executor()
                        .timer(Duration::from_millis(100))
                        .await;
                    assert!(cx.update(|cx| cx.graphical_environment().is_none()));
                    count.set(count.get() + 1);
                }
                cx.update(|cx| cx.quit());
            })
            .detach();
        });
        assert_eq!(completed.get(), MODES.len());
    }

    #[test]
    fn queued_recapture_must_still_own_the_same_editor_and_display() {
        let screen = Monitor {
            id: 0x2_0000_0000,
            origin: [-1920, 0],
            size: [1920, 1080],
            dpi: 120,
        };
        let host = Host {
            session: 3,
            monitor: Some(screen),
            ..Default::default()
        };
        assert!(host.can_replace(3, screen));
        assert!(!host.can_replace(2, screen));
        assert!(!host.can_replace(3, Monitor { dpi: 144, ..screen }));
        assert!(!host.can_replace(
            3,
            Monitor {
                origin: [0, 0],
                ..screen
            }
        ));
        assert!(!host.can_replace(3, Monitor { id: 1, ..screen }));
        assert!(
            !Host {
                request: ScreenRequest::Capture(StartMode::Full),
                ..host
            }
            .can_replace(3, screen)
        );
    }
}

#[cfg(test)]
mod live;
