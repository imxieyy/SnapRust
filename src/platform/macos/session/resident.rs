//! The resident never opens an editor or initializes the Metal renderer.
use super::{ARG, DesktopEvent, Keys, Reply, Request, ffi, pipe};
use crate::{
    events::{self, Command, Event},
    platform,
    ui::editor::StartMode,
};
use gpui::App;
use std::{
    io,
    process::{Command as Process, Stdio},
    sync::mpsc,
    thread,
    time::Duration,
};

struct Session {
    id: u64,
    input: mpsc::Sender<Request>,
    sent: u64,
}

impl Session {
    fn start(id: u64) -> io::Result<Self> {
        let mut child = Process::new(std::env::current_exe()?)
            .arg(ARG)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()?;
        let mut pipe_in = child.stdin.take().unwrap();
        let mut output = child.stdout.take().unwrap();
        thread::Builder::new()
            .name("snaprust-ui-output".into())
            .spawn(move || {
                while let Ok(reply) = pipe::read(&mut output) {
                    DesktopEvent::FromSession(id, reply).send();
                }
                // On a bad frame, let the main loop close stdin before wait.
                // Otherwise the child may be waiting for another command.
                drop(output);
                DesktopEvent::Exited(id).send();
                let _ = child.wait();
            })?;
        // Keep pipe backpressure off the status item's main thread, even
        // during process startup. Dropping the last sender closes stdin.
        let (input, queue) = mpsc::channel();
        thread::Builder::new()
            .name("snaprust-ui-commands".into())
            .spawn(move || {
                for message in queue {
                    if pipe::send(&mut pipe_in, &message).is_err() {
                        DesktopEvent::Exited(id).send();
                        break;
                    }
                }
            })?;
        let mut session = Self { id, input, sent: 0 };
        session.send(Request::Keys(Keys::current()))?;
        Ok(session)
    }

    fn send(&mut self, request: Request) -> io::Result<()> {
        self.input
            .send(request)
            .map_err(|_| io::ErrorKind::BrokenPipe)?;
        self.sent += 1;
        Ok(())
    }
}

#[derive(Default)]
struct Resident {
    session: Option<Session>,
    generation: u64,
    picker: Option<gpui::Task<()>>,
    history: bool,
    quitting: bool,
}

impl Resident {
    fn ensure_session(&mut self) -> io::Result<&mut Session> {
        if self.session.is_none() {
            self.generation += 1;
            let mut session = Session::start(self.generation)?;
            if self.history {
                session.send(Request::History(true))?;
            }
            self.session = Some(session);
        }
        Ok(self.session.as_mut().unwrap())
    }

    // A new request or process invalidates any older idle report.
    fn accepts_idle(&self, id: u64, processed: u64) -> bool {
        self.picker.is_none()
            && !self.quitting
            && self
                .session
                .as_ref()
                .is_some_and(|s| s.id == id && s.sent == processed)
    }

    fn forget(&mut self) {
        // Dropping the last writer signals EOF to the idle UI. Its reader
        // thread waits for the actual child, even if a new session starts.
        self.session = None;
        // SAFETY: Only the resident's main thread updates menu items.
        unsafe { ffi::sr_session_pin_menu(0, false) };
    }

    fn handle(&mut self, event: Event, cx: &mut App) -> io::Result<()> {
        use DesktopEvent::*;
        match event {
            Event::Command(Command::Quit) => {
                if self.picker.take().is_some() {
                    // Only an empty, preloaded helper can exist at this point.
                    self.forget();
                    cx.quit();
                } else if let Some(session) = &mut self.session {
                    self.quitting = true;
                    session.send(Request::Menu(Command::Quit.menu_tag()))?;
                } else {
                    cx.quit();
                }
            }
            Event::Command(_) if self.quitting => {}
            Event::Command(Command::BindingsChanged) => {
                if let Some(child) = &mut self.session {
                    child.send(Request::Keys(Keys::current()))?;
                }
            }
            Event::Command(Command::ToggleHistory) => {
                self.history = !self.history;
                if let Some(child) = &mut self.session {
                    child.send(Request::History(self.history))?;
                }
            }
            Event::Command(Command::ClearHistory | Command::ClosePins)
                if self.session.is_none() => {}
            Event::Command(_) if self.picker.is_some() => {}
            Event::Command(Command::Capture(StartMode::Select)) if self.session.is_none() => {
                // Show the native picker first. Start loading AppKit for the
                // editor while the user selects, without requesting any pixels.
                // SAFETY: Main thread. Completion only enqueues owned values.
                unsafe { ffi::sr_pick_session_region() };
                self.picker = Some(cx.spawn(async move |cx| {
                    cx.background_executor()
                        .timer(Duration::from_millis(80))
                        .await;
                    Prepare.send();
                }));
            }
            Event::Desktop(Prepare) if self.picker.is_some() && !self.quitting => {
                // Preparation is optional. If it fails, retry on confirmation.
                let _ = self.ensure_session();
            }
            Event::Captured(None) if self.picker.is_some() => {
                self.picker = None;
                // This picker opened without an existing session. No editor
                // or pins can belong to the speculative process.
                self.forget();
            }
            Event::Desktop(Picked(region)) if self.picker.is_some() && !self.quitting => {
                self.picker = None;
                self.ensure_session()?.send(Request::Region(region))?;
            }
            Event::Command(command) => self
                .ensure_session()?
                .send(Request::Menu(command.menu_tag()))?,
            Event::Desktop(FromSession(id, reply)) => {
                let Some(session) = self.session.as_mut().filter(|s| s.id == id) else {
                    return Ok(());
                };
                match reply {
                    Reply::Idle(processed) => {
                        if self.accepts_idle(id, processed) {
                            self.forget();
                        }
                    }
                    Reply::Pins { count, hidden } => {
                        // SAFETY: Main thread, no cross-process window handles.
                        unsafe { ffi::sr_session_pin_menu(count, hidden) };
                    }
                    Reply::Settings => platform::show_settings(),
                    Reply::Retry => {
                        platform::retry_capture();
                        session.send(Request::Keys(Keys::current()))?;
                    }
                    Reply::Quit => cx.quit(),
                    Reply::Busy => {
                        self.quitting = false;
                        platform::message("请先关闭对话框或等图片处理完成后再退出。");
                    }
                }
            }
            Event::Desktop(Exited(id)) if self.session.as_ref().is_some_and(|s| s.id == id) => {
                self.forget();
                if self.quitting {
                    cx.quit();
                } else if self.picker.is_none() {
                    platform::message("截图窗口意外退出，请重新截图。");
                }
            }
            _ => {}
        }
        Ok(())
    }
}

pub(crate) fn resident(cx: &mut App) {
    let messages = events::channel();
    // SAFETY: GPUI installs and removes the sole status item and shortcut
    // handler on the main thread. Callbacks enqueue messages.
    unsafe { ffi::sr_install_resident() };
    cx.on_app_quit(|_| {
        platform::uninstall();
        async {}
    })
    .detach();
    cx.spawn(async move |cx| {
        let mut resident = Resident::default();
        while let Ok(event) = messages.recv().await {
            cx.update(|cx| {
                if resident.handle(event, cx).is_err() {
                    resident.forget();
                    if resident.quitting {
                        cx.quit();
                    } else {
                        platform::message("无法启动截图界面，请重新打开 SnapRust 后重试。");
                    }
                }
            });
        }
    })
    .detach();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_requests_and_restarted_sessions_invalidate_idle_messages() {
        let (input, queue) = mpsc::channel();
        let mut resident = Resident {
            session: Some(Session {
                id: 3,
                input,
                sent: 1,
            }),
            ..Default::default()
        };
        assert!(resident.accepts_idle(3, 1));
        resident
            .ensure_session()
            .unwrap()
            .send(Request::Menu(1))
            .unwrap();
        assert!(!resident.accepts_idle(3, 1));
        assert!(matches!(queue.recv().unwrap(), Request::Menu(1)));
        assert!(!resident.accepts_idle(2, 2));
        assert!(resident.accepts_idle(3, 2));
        resident.quitting = true;
        assert!(!resident.accepts_idle(3, 2));
    }
}
