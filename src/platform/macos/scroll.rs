//! AppKit owns the temporary controls. ScreenCaptureKit delivers one crop at
//! a time on a worker. The callbacks never borrow an editor or GPUI window.
use super::{appkit, ffi};
use crate::{
    paint::Rect,
    platform::{ScreenId, scroll},
};
use gpui::Window;
use image::RgbaImage;
use std::ffi::c_void;

pub(crate) fn begin(
    window: &Window,
    token: u64,
    display: ScreenId,
    _: [u32; 2],
    _: Rect,
    placement: [f64; 4],
) -> bool {
    // SAFETY: On the main thread. AppKit borrows the view during the call,
    // keeps a weak reference thereafter, and copies the placement.
    unsafe { ffi::sr_scroll_begin(appkit(window), token, display, placement.as_ptr()) }
}

pub(crate) fn update(token: u64, height: u32, status: scroll::Status) {
    // SAFETY: Main-thread updates and cleanup use only the matching token.
    unsafe {
        if matches!(status, scroll::Status::Limit | scroll::Status::Finishing) {
            ffi::sr_scroll_stop_frames(token);
        }
        ffi::sr_scroll_update(token, height, status as i32);
    }
}

pub(crate) fn end(token: u64) {
    // SAFETY: Called by the foreground task. Cleanup is idempotent.
    unsafe {
        ffi::sr_scroll_stop_frames(token);
        ffi::sr_scroll_end(token);
    }
}

pub(crate) fn capture(
    token: u64,
    display: ScreenId,
    [width, height]: [u32; 2],
    crop: Rect,
    follow: bool,
) {
    // SAFETY: The main-thread entry copies the coordinates before returning.
    unsafe { ffi::sr_scroll_capture(token, display, width, height, crop.as_ptr(), follow) }
}

#[unsafe(no_mangle)]
extern "C" fn sr_scroll_idle(token: u64) {
    scroll::idle(token);
}

#[unsafe(no_mangle)]
extern "C" fn sr_scroll_interrupted(token: u64) {
    // SAFETY: AppKit revoked the source on its main thread. Only the
    // matching sampler stops, and no borrowed pixels cross this call.
    unsafe { ffi::sr_scroll_stop_frames(token) }
    scroll::interrupt(token);
}

#[unsafe(no_mangle)]
extern "C" fn sr_scroll_action(token: u64, finish: bool) {
    if !finish {
        // SAFETY: The panel reports cancellation on the main thread. Stop
        // sampling immediately, even if Rust is still stitching a large frame.
        unsafe { ffi::sr_scroll_stop_frames(token) }
    }
    scroll::action(token, finish);
}

#[unsafe(no_mangle)]
extern "C" fn sr_scroll_frame(token: u64, image: *const c_void, width: u32, height: u32) {
    if image.is_null() || !snaprust_core::scroll::supported_size(width, height) {
        scroll::frame(token, None);
        return;
    }
    let mut rgba = RgbaImage::new(width, height);
    // SAFETY: The native frame provider holds the CGImage through this worker callback.
    // The destination is exclusively owned, tightly packed and length checked.
    let ok = unsafe { ffi::sr_draw_capture_bgra(image, rgba.as_mut_ptr(), rgba.len()) };
    if ok {
        for pixel in rgba.as_mut().as_chunks_mut::<4>().0 {
            pixel.swap(0, 2);
        }
    }
    scroll::frame(token, ok.then_some(rgba));
}
