//! The resident process keeps the hotkey and notification icon. One on-demand
//! UI process owns editors, dialogs, pins and optional history. The inherited
//! anonymous pipes carry commands and shortcut bindings, never screenshot,
//! clipboard or OCR data. There is no listener available to other programs.
use super::{Global, Tray, message, settings, show_settings};
use crate::events::{self, Event, WindowsCommand};
use gpui::{App, QuitMode};
use std::{
    io::{self, Read, Write},
    process::{ChildStdin, Command, Stdio},
    thread,
};
use windows_sys::{
    Win32::UI::WindowsAndMessaging::{
        AllowSetForegroundWindow, IDYES, MB_DEFBUTTON2, MB_ICONWARNING, MB_TOPMOST, MB_YESNO,
        MessageBoxW,
    },
    core::w,
};

pub(crate) const ARG: &str = "--snaprust-ui-session";
const FAILED: &str = "无法连接截图窗口，请重新按截图键或从托盘重试。";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub(crate) enum Signal {
    Select = b'S',
    Menu = b'M',
    MenuNoKey = b'N',
    Reload = b'R',
    Quit = b'Q',
    Ack = b'A',
    Idle = b'I',
    Settings = b'K',
    Retry = b'T',
    PinClipboard = b'v',
    TogglePins = b'h',
    Ocr = b'o',
    AnnotateText = b't',
    Pin = b'p',
    Save = b's',
    Copy = b'c',
    Full = b'f',
    Color = b'i',
    Qr = b'q',
    Scroll = b'l',
    History = b'r',
    // Local events only.
    Disconnected = 0xfe,
    Closed,
}

// The first 13 entries share the settings order. Keep the existing S byte
// for free selection and all session control messages outside this range.
impl Signal {
    pub(crate) fn shortcut(self) -> Option<Global> {
        Global::ALL
            .into_iter()
            .find(|&action| COMMANDS[action as usize] == self)
    }

    pub(crate) fn notify(self) {
        let mut out = io::stdout().lock();
        let _ = out.write_all(&[self as u8]).and_then(|_| out.flush());
    }
}

const COMMANDS: &[Signal] = &[
    Signal::Select,
    Signal::PinClipboard,
    Signal::TogglePins,
    Signal::Ocr,
    Signal::AnnotateText,
    Signal::Pin,
    Signal::Save,
    Signal::Copy,
    Signal::Full,
    Signal::Color,
    Signal::Qr,
    Signal::Scroll,
    Signal::History,
    Signal::Menu,
    Signal::MenuNoKey,
    Signal::Reload,
    Signal::Quit,
];
const REPLIES: &[Signal] = &[
    Signal::Ack,
    Signal::Idle,
    Signal::Settings,
    Signal::Retry,
    Signal::Quit,
];

fn read_event(input: &mut impl Read, id: u32, allowed: &[Signal]) -> Option<Event> {
    let mut byte = [0];
    input.read_exact(&mut byte).ok()?;
    let &signal = allowed.iter().find(|s| **s as u8 == byte[0])?;
    if signal == Signal::Reload {
        let mut size = [0; 2];
        input.read_exact(&mut size).ok()?;
        let len = u16::from_le_bytes(size) as usize;
        if !(1..settings::SNAPSHOT_LIMIT).contains(&len) {
            return None;
        }
        let mut data = vec![0; len];
        input.read_exact(&mut data).ok()?;
        Some(Event::SessionBindings(String::from_utf8(data).ok()?))
    } else {
        Some(Event::Session(id, signal))
    }
}

fn receive(input: impl Read, id: u32, allowed: &[Signal]) {
    let mut input = io::BufReader::new(input);
    while let Some(event) = read_event(&mut input, id, allowed) {
        events::send(event);
    }
    events::send(Event::Session(id, Signal::Disconnected));
}

pub(crate) fn listen() -> io::Result<()> {
    thread::Builder::new()
        .name("snaprust-commands".into())
        .spawn(|| receive(io::stdin().lock(), 0, COMMANDS))?;
    Ok(())
}

struct Session {
    id: u32,
    input: ChildStdin,
    pending: Pending,
}

// ACK and Idle use the same ordered pipe. An action sent while Idle was
// in flight must keep the old session alive until it has handled the action.
#[derive(Default)]
struct Pending(usize);

impl Pending {
    fn acknowledge(&mut self, signal: Signal) -> bool {
        if signal == Signal::Ack {
            self.0 = self.0.saturating_sub(1);
        }
        signal == Signal::Idle && self.0 == 0
    }
}

impl Session {
    fn start() -> io::Result<Self> {
        let mut child = Command::new(std::env::current_exe()?)
            .arg(ARG)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()?;
        let id = child.id();
        let input = child.stdin.take().unwrap();
        let output = child.stdout.take().unwrap();
        // No polling. Closing the last writer wakes the peer. This thread
        // owns the child handle and reaps it even on a normal idle exit.
        thread::Builder::new()
            .name("snaprust-session".into())
            .spawn(move || {
                receive(output, id, REPLIES);
                let _ = child.wait();
            })?;
        let mut session = Self {
            id,
            input,
            pending: Pending::default(),
        };
        session.send(Signal::Reload)?;
        Ok(session)
    }

    fn send(&mut self, request: Signal) -> io::Result<()> {
        // Bound outstanding writes while a native dialog is running.
        if request.shortcut().is_some() || matches!(request, Signal::Menu | Signal::MenuNoKey) {
            if self.pending.0 >= 32 {
                return Ok(());
            }
            // SAFETY: Only our own launched UI process gets foreground
            // eligibility in response to an explicit shortcut or tray action.
            unsafe { AllowSetForegroundWindow(self.id) };
        }
        if request == Signal::Reload {
            let snapshot = settings::snapshot();
            let mut frame = vec![request as u8];
            frame.extend_from_slice(&(snapshot.len() as u16).to_le_bytes());
            frame.extend_from_slice(snapshot.as_bytes());
            self.input.write_all(&frame)?;
        } else {
            self.input.write_all(&[request as u8])?;
        }
        self.pending.0 += 1;
        Ok(())
    }
}

pub(crate) fn resident(cx: &mut App) {
    cx.set_quit_mode(QuitMode::Explicit);
    let queue = events::channel();
    let tray = match Tray::install() {
        Ok(tray) => tray,
        Err(reason) => {
            message(reason);
            cx.quit();
            return;
        }
    };
    cx.spawn(async move |cx| {
        let mut session: Option<Session> = None;
        while let Ok(event) = queue.recv().await {
            let request = match event {
                Event::Windows(WindowsCommand::Select) => Signal::Select,
                Event::Windows(WindowsCommand::Shortcut(action)) => COMMANDS[action as usize],
                Event::Windows(WindowsCommand::Settings) => {
                    show_settings();
                    if session
                        .as_mut()
                        .is_some_and(|s| s.send(Signal::Reload).is_err())
                    {
                        session = None;
                    }
                    continue;
                }
                Event::Session(0, Signal::Menu) => {
                    if tray.registered() {
                        Signal::Menu
                    } else {
                        Signal::MenuNoKey
                    }
                }
                Event::Windows(WindowsCommand::Quit) if session.is_none() => break,
                Event::Windows(WindowsCommand::Quit) => Signal::Quit,
                Event::Session(id, signal) => {
                    let Some(child) = session.as_mut().filter(|c| c.id == id) else {
                        continue;
                    };
                    match signal {
                        Signal::Ack | Signal::Idle => {
                            if child.pending.acknowledge(signal) {
                                session = None;
                            }
                        }
                        Signal::Settings => {
                            show_settings();
                            if child.send(Signal::Reload).is_err() {
                                session = None;
                            }
                        }
                        Signal::Retry => {
                            tray.retry();
                            if child.send(Signal::Reload).is_err() {
                                session = None;
                            }
                        }
                        Signal::Quit => break,
                        Signal::Disconnected => {
                            session = None;
                            message(FAILED);
                        }
                        _ => {}
                    }
                    continue;
                }
                _ => continue,
            };
            if session.is_none() {
                session = Session::start().ok();
            }
            if session.as_mut().is_none_or(|s| s.send(request).is_err()) {
                session = None;
                if request == Signal::Quit {
                    break;
                }
                if matches!(request, Signal::Menu | Signal::MenuNoKey) {
                    // SAFETY: Only on the resident UI thread, with static strings.
                    if unsafe {
                        MessageBoxW(
                            std::ptr::null_mut(),
                            w!("无法打开截图菜单。要退出 SnapRust 吗？"),
                            w!("SnapRust"),
                            MB_YESNO | MB_ICONWARNING | MB_TOPMOST | MB_DEFBUTTON2,
                        )
                    } == IDYES
                    {
                        break;
                    }
                    continue;
                }
                message(FAILED);
            }
        }
        drop(session);
        drop(tray);
        cx.update(|cx| cx.quit());
    })
    .detach();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_tray_command_beats_an_in_flight_idle_notice() {
        let mut pending = Pending(2);
        assert!(!pending.acknowledge(Signal::Ack));
        assert!(!pending.acknowledge(Signal::Idle));
        assert!(!pending.acknowledge(Signal::Ack));
        // Even the last ACK cannot retire an editor or an active pin.
        assert!(pending.acknowledge(Signal::Idle));
    }

    #[test]
    fn shortcut_signals_are_unique_and_never_accepted_as_replies() {
        for (i, action) in Global::ALL.into_iter().enumerate() {
            let byte = COMMANDS[i] as u8;
            assert_eq!(
                COMMANDS
                    .iter()
                    .filter(|&&signal| signal as u8 == byte)
                    .count(),
                1
            );
            assert!(
                matches!(read_event(&mut &[byte][..],0,COMMANDS),Some(Event::Session(0,s)) if s.shortcut()==Some(action))
            );
            assert!(read_event(&mut &[byte][..], 1, REPLIES).is_none());
        }
        assert!(
            COMMANDS[Global::ALL.len()..]
                .iter()
                .all(|s| s.shortcut().is_none())
        );
    }

    #[test]
    fn pipes_reject_local_events_wrong_direction_and_truncated_frames() {
        for bytes in [
            b"I".as_slice(),
            b"A",
            b"R\x00\x00",
            b"R\x00\x04",
            b"R\x03\x00ab",
            b"R\x01\x00\xff",
        ] {
            assert!(read_event(&mut &bytes[..], 0, COMMANDS).is_none());
        }
        for signal in [
            Signal::Closed,
            Signal::Disconnected,
            Signal::Select,
            Signal::Reload,
        ] {
            assert!(read_event(&mut &[signal as u8][..], 5, REPLIES).is_none());
        }
        let mut input = &b"R\x04\x00a,b,S"[..];
        assert!(
            matches!(read_event(&mut input, 0, COMMANDS), Some(Event::SessionBindings(s)) if s == "a,b,")
        );
        assert!(matches!(
            read_event(&mut input, 0, COMMANDS),
            Some(Event::Session(0, Signal::Select))
        ));
        assert!(matches!(
            read_event(&mut &b"I"[..], 4, REPLIES),
            Some(Event::Session(4, Signal::Idle))
        ));
    }
}
