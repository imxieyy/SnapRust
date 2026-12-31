//! Only one editor can capture the desktop. A fresh token and a private
//! mailbox keep a cancelled capture's callbacks out of the next one.
use super::{ScreenId, backend::scroll as native};
use crate::{capture::Capture, paint::Rect};
use async_channel::{Receiver, Sender};
use gpui::Window;
use image::RgbaImage;
use std::sync::{
    Mutex,
    atomic::{AtomicU64, Ordering},
};

pub(crate) enum Signal {
    Frame(Option<RgbaImage>),
    #[cfg(target_os = "macos")]
    Idle,
    #[cfg(target_os = "macos")]
    Interrupted,
    Finish,
    Cancel,
}

#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(i32)]
pub(crate) enum Status {
    Initial,
    Appended,
    Misaligned,
    Limit,
    Finishing,
}

static NEXT: AtomicU64 = AtomicU64::new(1);
static ACTIVE: Mutex<Option<(u64, Sender<Signal>)>> = Mutex::new(None);

fn deliver(token: u64, signal: Signal) {
    if let Some((active, tx)) = ACTIVE.lock().unwrap().as_ref()
        && token == *active
    {
        // One capture in flight, one button action, and at most one
        // interruption (display loss or window close). Never block the UI.
        let _ = tx.try_send(signal);
    }
}

pub(crate) fn action(token: u64, finish: bool) {
    deliver(
        token,
        if finish {
            Signal::Finish
        } else {
            Signal::Cancel
        },
    );
}

#[cfg(target_os = "macos")]
pub(crate) fn interrupt(token: u64) {
    deliver(token, Signal::Interrupted);
}

pub(crate) fn frame(token: u64, image: Option<RgbaImage>) {
    deliver(token, Signal::Frame(image));
}

#[cfg(target_os = "macos")]
pub(crate) fn idle(token: u64) {
    deliver(token, Signal::Idle);
}

// A short crop can scroll completely past a still capture during one swipe.
// Bound the three BGRA stream buffers to about 24 MiB for large displays.
pub(crate) fn follow_changes([_, _, width, height]: Rect) -> bool {
    cfg!(target_os = "macos")
        && height <= 1024
        && u64::from(width) * u64::from(height) <= 2 * 1024 * 1024
}

/// Owned by the foreground editor task. Dropping the task also tears down
/// its native controls, including when the display or editor disappears.
pub(crate) struct Session {
    token: u64,
    display: ScreenId,
    screen: [u32; 2],
    crop: Rect,
    pub signals: Receiver<Signal>,
}

impl Session {
    pub fn begin(window: &Window, capture: &Capture, crop: Rect) -> Option<Self> {
        let token = NEXT.fetch_add(1, Ordering::Relaxed);
        let (tx, signals) = async_channel::bounded(3);
        {
            let mut active = ACTIVE.lock().unwrap();
            if active.is_some() {
                return None;
            }
            *active = Some((token, tx));
        }
        let session = Self {
            token,
            display: capture.display,
            screen: capture.screen_pixels,
            crop,
            signals,
        };
        if !native::begin(
            window,
            token,
            session.display,
            session.screen,
            crop,
            capture.place(crop),
        ) {
            return None;
        }
        session.update(crop[3], Status::Initial);
        Some(session)
    }

    /// Only call when no further samples are needed. A pending cancellation
    /// takes precedence over any result already handed to a background task.
    pub fn cancelled(&self) -> bool {
        while let Ok(signal) = self.signals.try_recv() {
            if matches!(signal, Signal::Cancel) {
                return true;
            }
        }
        false
    }

    pub fn capture(&self, follow: bool) {
        native::capture(self.token, self.display, self.screen, self.crop, follow);
    }

    pub fn update(&self, height: u32, status: Status) {
        native::update(self.token, height, status);
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        let mut active = ACTIVE.lock().unwrap();
        if active
            .as_ref()
            .is_some_and(|(token, _)| *token == self.token)
        {
            *active = None;
            drop(active);
            native::end(self.token);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_os = "macos")]
    #[test]
    fn live_sampling_is_limited_to_short_bounded_regions() {
        assert!(follow_changes([1368, 1678, 2386, 364]));
        assert!(follow_changes([0, 0, 2048, 1024]));
        assert!(!follow_changes([0, 0, 2049, 1024]));
        assert!(!follow_changes([0, 0, 120, 1025]));
        assert!(!follow_changes([0, 0, 5120, 2880]));
    }

    #[test]
    fn stale_frames_and_button_events_do_not_cross_sessions() {
        let (tx, rx) = async_channel::bounded(3);
        *ACTIVE.lock().unwrap() = Some((19, tx));
        frame(18, None);
        action(18, false);
        #[cfg(target_os = "macos")]
        {
            interrupt(18);
            idle(18);
            idle(19);
            assert!(matches!(rx.try_recv(), Ok(Signal::Idle)));
        }
        action(19, true);
        assert!(matches!(rx.try_recv(), Ok(Signal::Finish)));
        assert!(rx.is_empty());
        let session = Session {
            token: 19,
            display: 0,
            screen: [0, 0],
            crop: [0; 4],
            signals: rx,
        };
        #[cfg(target_os = "macos")]
        {
            interrupt(19);
            assert!(matches!(
                session.signals.try_recv(),
                Ok(Signal::Interrupted)
            ));
            interrupt(19);
            assert!(!session.cancelled());
        }
        frame(19, None);
        action(19, false);
        assert!(session.cancelled());
        // This test has no native toolbar and runs off the UI thread.
        *ACTIVE.lock().unwrap() = None;
    }
}
