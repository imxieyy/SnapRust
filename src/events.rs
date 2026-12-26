//! Native delegates and background tasks enqueue messages here. Only the
//! application loop mutates GPUI state, after the native call has returned.

use crate::{
    capture::{Capture, Picture},
    output::Export,
};
use async_channel::{Receiver, Sender};
pub use snaprust_core::actions::{DialogResult, Recognition, RecognitionKind};
use std::sync::OnceLock;

#[cfg(target_os = "macos")]
use crate::ui::editor::StartMode;

#[cfg(target_os = "macos")]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    Capture(StartMode),
    RetryCapture,
    BindingsChanged,
    Settings,
    PinClipboard,
    TogglePins,
    ClosePins,
    History,
    ClearHistory,
    ToggleHistory,
    Quit,
    Home,
    Practice,
}

#[cfg(target_os = "macos")]
impl Command {
    /// Row in the native global shortcut preferences table (SRShortcutAction).
    pub fn shortcut_index(self) -> Option<i32> {
        use StartMode::*;
        Some(match self {
            Self::Capture(Select) => 0,
            Self::PinClipboard => 1,
            Self::TogglePins => 2,
            Self::Capture(Ocr) => 3,
            Self::Capture(AnnotateText) => 4,
            Self::Capture(Pin) => 5,
            Self::Capture(Save) => 6,
            Self::Capture(Copy) => 7,
            Self::Capture(Full) => 8,
            Self::Capture(Color) => 9,
            Self::Capture(Qr) => 10,
            Self::Capture(Scroll) => 11,
            Self::History => 12,
            _ => return None,
        })
    }

    pub fn send(self) {
        send(Event::Command(self));
    }
}

#[cfg(target_os = "macos")]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shortcut {
    Preferred,
    Shared,
    Fallback,
    Unavailable,
}

pub enum EditorReply {
    SaveAnnotation(String),
    #[cfg(target_os = "macos")]
    ScreenLost,
    #[cfg(target_os = "macos")]
    Presented,
    Recaptured(Option<Capture>),
    Recognition(Result<Recognition, String>),
    Dialog(DialogResult),
    Exported {
        image: Picture,
        result: Result<Export, String>,
    },
}

/// An editor and its dialogs share a session ID. Text selection uses the
/// upper half of the ID space for per-request tokens so a new drag can
/// reject a delayed result without cancelling the entire editor session.
pub type SessionId = u64;

#[cfg(windows)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum WindowsCommand {
    Select,
    Shortcut(crate::platform::windows::Global),
    ClosePins,
    PinsClosed,
    Settings,
    Open,
    Quit,
    DisplaysChanged,
}

pub enum Event {
    #[cfg(target_os = "macos")]
    Desktop(crate::platform::session::DesktopEvent),
    #[cfg(windows)]
    Session(u32, crate::platform::windows::session::Signal),
    #[cfg(windows)]
    SessionBindings(String),
    #[cfg(target_os = "macos")]
    Command(Command),
    Captured(Option<Capture>),
    #[cfg(windows)]
    Windows(WindowsCommand),
    #[cfg(windows)]
    ShowResult(SessionId, crate::platform::DialogKind, String),
    #[cfg(windows)]
    Pin(Picture),
    #[cfg(windows)]
    PinExported(u64, Result<Export, String>),
    #[cfg(windows)]
    Frame(crate::platform::windows::FrameRequest),
    Editor {
        session: SessionId,
        reply: EditorReply,
    },
    Remember(Picture),
    #[cfg(target_os = "macos")]
    RememberLongPin(crate::frame::FrozenFrame),
}

static EVENTS: OnceLock<Sender<Event>> = OnceLock::new();

pub fn channel() -> Receiver<Event> {
    let (tx, rx) = async_channel::unbounded();
    assert!(
        EVENTS.set(tx).is_ok(),
        "SnapRust may start one event loop per process"
    );
    rx
}

pub fn send(event: Event) {
    if let Some(tx) = EVENTS.get() {
        // A late native callback can race application shutdown.
        let _ = tx.try_send(event);
    }
}

pub fn reply(session: SessionId, reply: EditorReply) {
    send(Event::Editor { session, reply });
}
