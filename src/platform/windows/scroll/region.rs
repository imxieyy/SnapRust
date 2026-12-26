//! A worker lives only for this selection. The editor drives sampling, never
//! a Win32 timer or a polling loop. No HWND or GPUI borrow crosses threads.
use crate::{
    paint::Rect,
    platform::{
        scroll,
        windows::{Monitor, pixels},
    },
    selection,
};
use image::RgbaImage;
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, SyncSender},
    },
    thread,
};
use windows_sys::Win32::Graphics::Dwm::DwmFlush;

#[derive(Clone, Copy)]
pub(super) struct Region {
    pub monitor: Monitor,
    pub crop: Rect,
    pub origin: [i32; 2],
}

impl Region {
    pub fn new(monitor: Monitor, crop: Rect, placement: [f64; 4]) -> Option<Self> {
        if !selection::fits_inside(crop, monitor.size)
            || !snaprust_core::scroll::supported_size(crop[2], crop[3])
            || monitor.dpi == 0
        {
            return None;
        }
        // The selection already uses physical pixels. Logical placement is
        // only a check against a scale change since the editor was opened.
        for (points, pixels) in placement.into_iter().zip(crop) {
            let scaled = points * f64::from(monitor.dpi) / 96.;
            if !scaled.is_finite() || scaled.round() != f64::from(pixels) {
                return None;
            }
        }
        let [x, y, ..] = crop;
        let origin = [
            monitor.origin[0].checked_add(i32::try_from(x).ok()?)?,
            monitor.origin[1].checked_add(i32::try_from(y).ok()?)?,
        ];
        Some(Self {
            monitor,
            crop,
            origin,
        })
    }

    fn read(self, cancelled: &AtomicBool) -> Option<RgbaImage> {
        let valid = || !cancelled.load(Ordering::Acquire) && self.monitor.current();
        // SAFETY: DWM waits for the hidden editor and any pending desktop
        // changes to be composited. This worker does not own a window.
        if !valid() || unsafe { DwmFlush() } < 0 || !valid() {
            return None;
        }
        #[cfg(test)]
        super::super::check_live_document(self.monitor).ok()?;
        let [_, _, width, height] = self.crop;
        let frame = pixels::read(self.origin, [width, height]).ok()?;
        #[cfg(test)]
        super::super::check_live_document(self.monitor).ok()?;
        if cancelled.load(Ordering::Acquire) {
            return None;
        }
        let rgba = frame.pixels().region(frame.bounds());
        valid().then_some(rgba)
    }
}

pub(super) struct Worker {
    requests: SyncSender<()>,
    cancelled: Arc<AtomicBool>,
}

impl Worker {
    pub fn start(token: u64, region: Region) -> Option<Self> {
        let (requests, receiver) = mpsc::sync_channel(1);
        let cancelled = Arc::new(AtomicBool::new(false));
        let stop = cancelled.clone();
        thread::Builder::new()
            .name("snaprust-scroll".into())
            .spawn(move || {
                while receiver.recv().is_ok() {
                    let frame = region.read(&stop);
                    scroll::frame(token, frame);
                }
            })
            .ok()?;
        Some(Self {
            requests,
            cancelled,
        })
    }

    pub fn request(&self) -> bool {
        self.requests.try_send(()).is_ok()
    }

    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::Release);
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.cancel();
        // Dropping the only sender wakes the worker without blocking the UI.
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: Monitor = Monitor {
        id: 0x1_0000_0000,
        origin: [-2560, -600],
        size: [2560, 1440],
        dpi: 120,
    };

    #[test]
    fn negative_origin_and_dpi_are_applied_once() {
        let crop = [81, 600, 123, 840];
        let points = [64.8, 480., 98.4, 672.];
        let region = Region::new(SCREEN, crop, points).unwrap();
        assert_eq!(region.origin, [-2479, 0]);
        assert!(Region::new(Monitor { dpi: 144, ..SCREEN }, crop, points).is_none());
        assert!(Region::new(SCREEN, [81, 600, 123, 841], points).is_none());
        assert!(Region::new(SCREEN, crop, [f64::NAN; 4]).is_none());
    }
}
