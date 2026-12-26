//! Native callbacks only enqueue owned events. Screen pixels are converted
//! on the capture worker. The application loop handles all window updates.
use super::{DialogKind, ffi};
use crate::{
    capture::Capture,
    events::{self, Command, EditorReply, Event, Recognition, RecognitionKind},
    frame::FrozenFrame,
    paint::Rect,
    selection,
};
use std::ffi::{CStr, c_char, c_void};

fn scaled_rect([x, y, w, h]: [f64; 4], scale: [f64; 2]) -> Rect {
    let x0 = (x * scale[0]).floor().max(0.);
    let y0 = (y * scale[1]).floor().max(0.);
    let x1 = ((x + w) * scale[0]).ceil();
    let y1 = ((y + h) * scale[1]).ceil();
    [x0 as u32, y0 as u32, (x1 - x0) as u32, (y1 - y0) as u32]
}

// SAFETY: Capture.m returns count contiguous xywh tuples valid until this callback ends.
// Empty lists and cancelled dialogs are explicitly allowed to use NULL.
unsafe fn rects(ptr: *const f64, count: usize, scale: [f64; 2]) -> Vec<Rect> {
    if count == 0 || ptr.is_null() {
        return vec![];
    }
    unsafe { std::slice::from_raw_parts(ptr.cast::<[f64; 4]>(), count) }
        .iter()
        .map(|r| scaled_rect(*r, scale))
        .collect()
}

unsafe fn utf8(ptr: *const c_char) -> Option<String> {
    (!ptr.is_null()).then(|| {
        unsafe { CStr::from_ptr(ptr) }
            .to_string_lossy()
            .into_owned()
    })
}

#[unsafe(no_mangle)]
extern "C" fn sr_overlay_presented(token: u64) {
    events::reply(token, EditorReply::Presented);
}

#[unsafe(no_mangle)]
extern "C" fn sr_lost_screen(token: u64) {
    events::reply(token, EditorReply::ScreenLost);
}

#[unsafe(no_mangle)]
extern "C" fn sr_command(tag: i32) {
    if let Some(cmd) = Command::from_menu(tag) {
        cmd.send();
    }
}

#[unsafe(no_mangle)]
extern "C" fn sr_capture_failed() {
    events::send(Event::Captured(None));
}

#[unsafe(no_mangle)]
extern "C" fn sr_recapture_failed(token: u64) {
    events::reply(token, EditorReply::Recaptured(None));
}

// SAFETY: Capture.m lends its CGImage for this synchronous worker call.
// Both paths return owned pixels. The shared surface also serves as the
// editor backdrop, so only allocate a packed buffer if creation fails.
unsafe fn capture_frame(source: *const c_void, width: u32, height: u32) -> Option<FrozenFrame> {
    if let Some(surface) = unsafe { super::surface::Surface::from_capture(source, width, height) } {
        return Some(FrozenFrame::from_surface(surface));
    }

    let byte_count = (width as usize)
        .checked_mul(height as usize)?
        .checked_mul(4)?;
    let mut pixels = super::buffers::capture_buffer(byte_count)?;
    // SAFETY: Core Graphics validates the size and drops its context before
    // returning. Nothing retains the pointer into the mutable buffer.
    if !unsafe { ffi::sr_draw_capture_bgra(source, pixels.as_mut_ptr(), byte_count) } {
        return None;
    }
    FrozenFrame::from_bgra(width, height, pixels)
}

#[unsafe(no_mangle)]
extern "C" fn sr_captured(
    source: *const c_void,
    width: u32,
    height: u32,
    display: u32,
    point_width: f64,
    point_height: f64,
    windows: *const f64,
    count: usize,
    region: *const u32,
    token: u64,
) -> bool {
    if source.is_null() || width == 0 || height == 0 || point_width <= 0. || point_height <= 0. {
        return false;
    }
    // SAFETY: Capture.m lends four u32 values for a region. An explicit
    // display capture has no offset and supplies no region pointer.
    let [x, y, screen_w, screen_h] = if region.is_null() {
        [0, 0, width, height]
    } else {
        unsafe { *region.cast::<[u32; 4]>() }
    };
    if !selection::fits_inside([x, y, width, height], [screen_w, screen_h]) {
        return false;
    }
    // SAFETY: Capture.m retains the image and window rectangles through
    // this callback. None of the borrowed pointers cross the event channel.
    let Some(image) = (unsafe { capture_frame(source, width, height) }) else {
        return false;
    };
    let pixels_per_point = [
        screen_w as f64 / point_width,
        screen_h as f64 / point_height,
    ];
    let windows = unsafe { rects(windows, count, pixels_per_point) };
    let shot = Capture {
        image: image.with_origin([x, y]),
        display,
        screen_pixels: [screen_w, screen_h],
        points: [point_width, point_height],
        practice: false,
        windows,
    };
    if token == 0 {
        events::send(Event::Captured(Some(shot)));
    } else {
        events::reply(token, EditorReply::Recaptured(Some(shot)));
    }
    true
}

#[unsafe(no_mangle)]
extern "C" fn sr_recognized(
    token: u64,
    mode: i32,
    text: *const c_char,
    boxes: *const f64,
    count: usize,
) {
    // SAFETY: Vision.m lends the optional UTF-8 and xywh buffers for this
    // call only. Convert both to owned data before queuing a result.
    let result = unsafe {
        match super::codes::recognition_kind(mode) {
            Some(RecognitionKind::Text) => Ok(Recognition::Text(utf8(text).unwrap_or_default())),
            Some(RecognitionKind::Qr) => Ok(Recognition::Qr(utf8(text).unwrap_or_default())),
            Some(RecognitionKind::Layout) => Ok(Recognition::Layout(rects(boxes, count, [1., 1.]))),
            None => Err(utf8(text).unwrap_or_else(|| "本地识别失败，请重试。".into())),
        }
    };
    events::reply(token, EditorReply::Recognition(result));
}

#[unsafe(no_mangle)]
extern "C" fn sr_inline_save_chord(chord: *const c_char) -> bool {
    // SAFETY: The field lends its canonical shortcut during this synchronous
    // main-thread query. Never retain the event or its text.
    unsafe { utf8(chord) }.is_some_and(|s| crate::ui::editor::bindings::is_save_chord(&s))
}

#[unsafe(no_mangle)]
extern "C" fn sr_save_annotation(token: u64, text: *const c_char) {
    // SAFETY: InlineText.m keeps the string alive until the callback returns.
    // Only an owned copy reaches the event loop, after the field relinquishes focus.
    let reply = match unsafe { utf8(text) } {
        Some(text) => EditorReply::SaveAnnotation(text),
        None => EditorReply::Dialog(events::DialogResult::Cancelled),
    };
    events::reply(token, reply);
}

#[unsafe(no_mangle)]
extern "C" fn sr_dialog_done(token: u64, kind: i32, text: *const c_char) {
    // SAFETY: Dialogs.m and InlineText.m lend a C string for the duration of
    // this callback or pass NULL on cancellation. Copy it before returning.
    let result = DialogKind::decode(kind, unsafe { utf8(text) });
    events::reply(token, EditorReply::Dialog(result));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inline_save_uses_the_current_binding_including_unbinding() {
        use crate::ui::editor::bindings;

        let save = (0..bindings::COUNT)
            .find(|&i| bindings::default_binding(i) == "cmd-s")
            .unwrap();
        assert!(sr_inline_save_chord(c"cmd-s".as_ptr()));
        bindings::set(save, "shift-cmd-k").unwrap();
        assert!(!sr_inline_save_chord(c"cmd-s".as_ptr()));
        assert!(sr_inline_save_chord(c"shift-cmd-k".as_ptr()));
        bindings::set(save, "").unwrap();
        assert!(!sr_inline_save_chord(c"shift-cmd-k".as_ptr()));
        assert!(!sr_inline_save_chord(c"".as_ptr()));
        bindings::reset();
    }

    #[test]
    fn retina_and_fractional_bounds() {
        assert_eq!(scaled_rect([3., 7., 11., 13.], [2., 2.]), [6, 14, 22, 26]);
        assert_eq!(scaled_rect([1., 1., 2., 2.], [1.5, 1.5]), [1, 1, 4, 4]);
    }
}
