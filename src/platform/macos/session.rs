//! The status item and global shortcuts stay in a lightweight resident.
//! Interactive windows share a disposable process so GPUI, AppKit and Vision
//! release their caches together after the last operation.
mod pipe;
mod resident;

use super::{ffi, string};
use crate::{
    events::{self, Command, Event},
    ui::editor::bindings,
};
pub(crate) use pipe::{Reply, Request};
pub(crate) use resident::resident;
use serde::{Deserialize, Serialize};
use std::{ffi::CStr, io, thread};

pub(crate) const ARG: &str = "--ui-session";

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct Region {
    display: u32,
    screen: [f64; 4],
    crop: [f64; 4],
}

impl Region {
    pub(crate) fn capture(self) {
        // SAFETY: The main-thread entry point copies both borrowed xywh
        // arrays and revalidates the display and permission before capture.
        unsafe {
            ffi::sr_capture_session_region(self.display, self.screen.as_ptr(), self.crop.as_ptr())
        }
    }
}

#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct Keys {
    global: String,
    editor: [String; bindings::COUNT],
}

impl Keys {
    fn current() -> Box<Self> {
        // SAFETY: The main thread owns the shortcut registry. Copy its
        // non-null NUL-terminated snapshot before any other native call.
        let global = unsafe { CStr::from_ptr(ffi::sr_session_global_keys()) };
        Box::new(Self {
            global: global.to_string_lossy().into_owned(),
            editor: std::array::from_fn(bindings::binding),
        })
    }

    pub(crate) fn apply(self) {
        // SAFETY: The main thread parses the borrowed string synchronously.
        unsafe { ffi::sr_session_apply_global_keys(string(&self.global).as_ptr()) }
        bindings::apply_snapshot(self.editor);
    }
}

// Only Request and Reply are serialized. The remaining events stay within
// a process and are handled by its GPUI main loop.
pub(crate) enum DesktopEvent {
    Prepare,
    Picked(Region),
    FromSession(u64, Reply),
    Exited(u64),
    FromResident(Request),
    Disconnected,
    Pins {
        count: u32,
        hidden: bool,
        busy: bool,
    },
    WindowClosed,
    ExportStarted,
    IdleDue(u64),
}

impl DesktopEvent {
    pub(crate) fn send(self) {
        events::send(Event::Desktop(self));
    }
}

// SAFETY: AppKit calls on the main thread with two non-null four-element
// arrays. Only the values enter the queue, never the borrowed pointers.
#[unsafe(no_mangle)]
unsafe extern "C" fn sr_session_region(display: u32, screen: *const f64, crop: *const f64) {
    DesktopEvent::Picked(Region {
        display,
        screen: unsafe { *screen.cast::<[f64; 4]>() },
        crop: unsafe { *crop.cast::<[f64; 4]>() },
    })
    .send();
}

#[unsafe(no_mangle)]
extern "C" fn sr_session_pins_changed(count: u32, hidden: bool, busy: bool) {
    DesktopEvent::Pins {
        count,
        hidden,
        busy,
    }
    .send();
}

pub(super) fn validate_parent() -> bool {
    // SAFETY: Before AppKit startup. The OS verifies a parent running this
    // same executable and two inherited pipes. No sender-supplied PID.
    unsafe {
        let pid = ffi::sr_session_parent();
        if pid == 0 {
            return false;
        }
        ffi::sr_capture_parent(pid);
    }
    true
}

pub(crate) fn install() -> io::Result<()> {
    // SAFETY: Only the session's main thread owns local pin windows.
    unsafe { ffi::sr_install_session() }
    thread::Builder::new()
        .name("snaprust-ui-input".into())
        .spawn(|| {
            let mut input = io::stdin().lock();
            while let Ok(request) = pipe::read(&mut input) {
                DesktopEvent::FromResident(request).send();
            }
            DesktopEvent::Disconnected.send();
        })?;
    Ok(())
}

pub(crate) fn reply(message: Reply) {
    if pipe::send(io::stdout().lock(), &message).is_err() {
        DesktopEvent::Disconnected.send();
    }
}

pub(crate) fn menu_command(tag: i32) -> Option<Command> {
    Command::from_menu(tag)
}

pub(crate) fn recover_menu() {
    // SAFETY: The session installs its recovery menu on the main thread.
    unsafe { ffi::sr_recover_session_menu() }
}

pub(crate) fn pin_io_pending() -> bool {
    // SAFETY: Only the main thread reads the controller's operation count.
    unsafe { ffi::sr_pin_io_pending() }
}

pub(crate) fn close_pins() {
    // SAFETY: Called from the UI session's main loop.
    unsafe { ffi::sr_close_all_pins() }
}
