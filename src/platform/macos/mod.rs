//! Safe calls into AppKit, ScreenCaptureKit, Vision and Core Text.
//! UI code should never hold a native pointer or interpret a C command tag.
use super::{CaptureRequest, EditorServices, Preferences, Recognizer, ScreenId, TextInput};

pub(crate) const SERVICES: EditorServices = EditorServices {
    text: Some(TextInput {
        prepare: prepare_inline_text,
        begin: begin_inline_text,
        commit: commit_inline_text,
        style: style_inline_text,
        history: inline_history,
        bounds: text_bounds,
        draw: draw_text,
    }),
    recognition: Some(Recognizer {
        picture: recognize,
        region: recognize_region,
    }),
    pin: Some(pin),
    capture: Some(capture),
    mount: Some(mount_capture),
    preferences: Some(Preferences {
        read: shortcuts::editor_preference,
        write: shortcuts::save_editor_preference,
        global_shortcuts: shortcuts::global_shortcuts,
    }),
};

mod buffers;
mod callbacks;
mod codes;
mod ffi;
mod pixels;
pub(crate) mod scroll;
pub(crate) mod session;
mod shortcuts;
mod surface;
pub(crate) use surface::Surface;

pub(crate) use shortcuts::active_shortcut;

use super::DialogKind;
use crate::{
    capture::Picture,
    events::{RecognitionKind, SessionId, Shortcut},
    frame::FrozenFrame,
    paint::Rect,
};
use gpui::Window;
use image::RgbaImage;
use pixels::Provider;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::ffi::{CString, c_void};

// SAFETY: all AppKit operations below run on GPUI's main thread. The native
// entry points copy borrowed values or retain the provider before returning.
pub fn capture_shortcut() -> Shortcut {
    unsafe { ffi::sr_shortcut_status(0) }.into()
}

pub fn retry_capture() -> Shortcut {
    unsafe { ffi::sr_retry_capture() }.into()
}

pub fn launcher_tips(window: &Window, regions: &[(f32, f32, String)]) {
    let spans: Vec<_> = regions.iter().map(|&(x, width, _)| [x, width]).collect();
    let labels: Vec<_> = regions.iter().map(|(_, _, text)| string(text)).collect();
    let pointers: Vec<_> = labels.iter().map(|s| s.as_ptr()).collect();
    // SAFETY: the GPUI view is live on the main thread. AppKit copies the
    // text and registers its rectangles before these buffers go out of scope.
    unsafe {
        ffi::sr_launcher_tips(
            appkit(window),
            spans.as_ptr(),
            pointers.as_ptr(),
            regions.len(),
        )
    }
}

pub fn show_launcher(window: &Window) {
    unsafe { ffi::sr_show_launcher(appkit(window)) }
}

pub fn show_settings() {
    unsafe { ffi::sr_show_settings() }
}
pub fn toggle_pins() {
    unsafe { ffi::sr_toggle_pins() }
}

pub fn more_tools(window: &Window) {
    unsafe { ffi::sr_more_tools(appkit(window)) }
}

// SAFETY: Only the explicit live diagnostic calls these, on the AppKit
// main thread. Native code borrows the editor view for the duration of a
// call. No callback mutates GPUI state synchronously.
pub fn measure_start() -> bool {
    unsafe { ffi::sr_measure_start() }
}

pub fn measure_visible(window: &Window, sheet: bool) -> bool {
    unsafe { ffi::sr_measure_visible(appkit(window), sheet) }
}

pub fn measure_cancel_sheet(window: &Window) {
    unsafe { ffi::sr_measure_cancel_sheet(appkit(window)) }
}

pub fn measure_pin_visible() -> bool {
    unsafe { ffi::sr_measure_pin_visible() }
}

pub fn close_measurement_pin() {
    unsafe { ffi::sr_close_measurement_pin() }
}

pub fn report_memory() {
    // SAFETY: Reads only the running process's aggregate memory counters.
    unsafe { ffi::sr_report_memory() }
}

pub fn uninstall() {
    unsafe { ffi::sr_uninstall() }
}

pub fn run_ocr_worker() -> i32 {
    // SAFETY: Entry point of the dedicated helper, before GPUI starts.
    // The helper validates both private pipes and its parent before reading.
    unsafe { ffi::SRRunOCRWorker() }
}

pub fn choose_ocr_region(token: SessionId) -> u32 {
    // SAFETY: The main-thread picker retains its completion, not a Rust view.
    unsafe { ffi::sr_select_ocr(token) }
}

pub fn finish_ocr_wait(token: SessionId) -> bool {
    // SAFETY: Main-thread call. AppKit owns the picker and releases only
    // the pending panel for this token. No pointer crosses the bridge.
    unsafe { ffi::sr_finish_ocr_wait(token) }
}

pub fn show_ocr(token: SessionId, display: u32, text: &str) {
    // SAFETY: AppKit copies the string before dispatching presentation.
    unsafe { ffi::sr_show_ocr(token, display, string(text).as_ptr()) }
}

pub fn measure_select_ocr(full: bool) -> bool {
    // SAFETY: The live test confirms only the active window in this process.
    unsafe { ffi::sr_measure_select_ocr(full) }
}

pub fn measure_result_visible() -> bool {
    // SAFETY: A null parent denotes an independent OCR result.
    unsafe { ffi::sr_measure_visible(std::ptr::null_mut(), true) }
}

pub fn measure_close_result() {
    // SAFETY: This closes only a result without an editor parent.
    unsafe { ffi::sr_measure_cancel_sheet(std::ptr::null_mut()) }
}

fn capture(request: CaptureRequest<ScreenId>) {
    // SAFETY: All three entry points run on the main thread. AppKit copies
    // the crop synchronously and owns the completion until success or cancel.
    unsafe {
        match request {
            CaptureRequest::ChooseRegion => ffi::sr_select_capture(),
            CaptureRequest::FullDisplay => ffi::sr_capture(),
            CaptureRequest::Recapture {
                session,
                display,
                screen_pixels: [w, h],
                crop,
            } => ffi::sr_recapture(session, display, w, h, crop.as_ptr()),
        }
    }
}

fn string(s: &str) -> CString {
    CString::new(s.replace('\0', "�")).unwrap_or_default()
}

pub fn message(text: &str) {
    unsafe { ffi::sr_message(string(text).as_ptr()) }
}

pub fn copy_text(text: &str) -> bool {
    unsafe { ffi::sr_copy_text(string(text).as_ptr()) }
}

pub fn clipboard_version() -> i64 {
    unsafe { ffi::sr_clipboard_version() }
}

pub fn copy_png(png: &[u8], version: i64) -> bool {
    unsafe { ffi::sr_copy_png(png.as_ptr(), png.len(), version) }
}

pub fn pin(image: &Picture, display: u32, placement: [f64; 4], source: &Window) -> bool {
    let provider = Provider::picture(image);
    // SAFETY: The provider owns packed RGBA. AppKit borrows the view on the
    // main thread and retains the provider through the CGImage on success.
    let [x, y, w, h] = placement;
    unsafe {
        ffi::sr_pin(
            provider.as_ptr(),
            image.width(),
            image.height(),
            image.width() as usize * 4,
            false,
            display,
            x,
            y,
            w,
            h,
            appkit(source),
        )
    }
}

pub(crate) fn pin_frame(
    frame: &FrozenFrame,
    display: u32,
    placement: [f64; 4],
    source: &Window,
) -> bool {
    let provider = Provider::frame(frame);
    let [x, y, w, h] = placement;
    // SAFETY: The CGImage retains the provider and its immutable BGRA surface
    // or texture. Frame construction checked stride * height against its length.
    // AppKit borrows the view only on the main thread during this call.
    unsafe {
        ffi::sr_pin(
            provider.as_ptr(),
            frame.width(),
            frame.height(),
            frame.stride(),
            true,
            display,
            x,
            y,
            w,
            h,
            appkit(source),
        )
    }
}

pub fn recognize(image: &Picture, kind: RecognitionKind, token: SessionId) {
    let provider = Provider::picture(image);
    // SAFETY: Vision retains the provider before returning. A null crop is
    // a complete RGBA selection, including any annotations.
    unsafe {
        ffi::sr_recognize(
            provider.as_ptr(),
            image.width(),
            image.height(),
            image.width() as usize * 4,
            std::ptr::null(),
            codes::recognition_code(kind),
            token,
        );
    }
}

pub fn recognize_region(frame: &FrozenFrame, crop: Rect, kind: RecognitionKind, token: SessionId) {
    let Some(crop) = frame.local_rect(crop) else {
        crate::events::reply(
            token,
            crate::events::EditorReply::Recognition(Err("选区超出截图范围，请重新框选。".into())),
        );
        return;
    };
    let provider = Provider::frame(frame);
    // SAFETY: AppKit copies all four bounds before returning, and retains
    // the immutable BGRA storage for the asynchronous Vision request.
    unsafe {
        ffi::sr_recognize(
            provider.as_ptr(),
            frame.width(),
            frame.height(),
            frame.stride(),
            crop.as_ptr(),
            codes::recognition_code(kind),
            token,
        );
    }
}

fn appkit(window: &Window) -> *mut c_void {
    match HasWindowHandle::window_handle(window)
        .expect("Mac window")
        .as_raw()
    {
        RawWindowHandle::AppKit(handle) => handle.ns_view.as_ptr(),
        _ => unreachable!("SnapRust requires macOS"),
    }
}

pub(crate) fn mount_capture(capture: &mut crate::capture::Capture, window: &Window) {
    let frame = capture.place(capture.image.bounds());
    let surface = capture.image.surface();
    // SAFETY: The main-thread layer retains the surface before returning.
    // A null surface removes the previous layer. Frame points are copied.
    let ptr = surface.map_or(std::ptr::null_mut(), |s| s.as_ptr());
    if !unsafe { ffi::sr_backdrop(appkit(window), ptr, frame.as_ptr()) } {
        capture.image.use_texture();
    }
}

pub fn overlay(window: &Window, display: u32, token: SessionId, notify: bool) {
    // SAFETY: AppKit retains the view for one turn of its main queue.
    // Presentation replies carry the session token, never a Rust reference.
    unsafe { ffi::sr_overlay(appkit(window), display, token, notify) }
}

pub fn dialog(
    window: &Window,
    token: SessionId,
    kind: DialogKind,
    text: &str,
    _cx: &mut gpui::App,
) {
    unsafe {
        ffi::sr_dialog(
            appkit(window),
            token,
            kind.native_code(),
            string(text).as_ptr(),
        )
    }
}

pub fn prepare_inline_text(window: &Window) {
    // SAFETY: GPUI calls on the main thread. AppKit queues focus using a weak
    // reference to the borrowed view, so a closed editor cannot be reactivated.
    unsafe { ffi::sr_prepare_inline_text(appkit(window)) }
}

pub fn begin_inline_text(
    window: &Window,
    token: SessionId,
    [x, y, width, height]: [f64; 4],
    font_size: f64,
    rgb: u32,
    initial: &str,
) {
    // SAFETY: Called on GPUI's main thread. AppKit keeps only a weak reference
    // to the borrowed NSView and copies the geometry and UTF-8 string before
    // returning. The deferred dialog reply identifies the same editor token.
    unsafe {
        ffi::sr_begin_inline_text(
            appkit(window),
            token,
            x,
            y,
            width,
            height,
            font_size,
            rgb,
            string(initial).as_ptr(),
        );
    }
}

fn style_inline_text(window: &Window, token: SessionId, size: f64, rgb: u32) {
    // SAFETY: AppKit queues only a weak reference and copied style values
    // on the main thread, in the same order as installation and commit.
    unsafe { ffi::sr_style_inline_text(appkit(window), token, size, rgb) }
}

fn inline_history(window: &Window, token: SessionId, redo: bool, apply: bool) -> bool {
    // SAFETY: The main-thread call borrows the live view only synchronously.
    unsafe { ffi::sr_inline_history(appkit(window), token, redo, apply) }
}

pub fn commit_inline_text(window: &Window, token: SessionId) {
    // SAFETY: Same view lifetime as begin_inline_text. The main-thread callback
    // queues a result for this editor without re-entering GPUI.
    unsafe { ffi::sr_commit_inline_text(appkit(window), token) }
}

#[cfg(feature = "visual-test")]
pub fn render_shortcuts(directory: &std::path::Path) {
    // SAFETY: Main thread only. The hidden panel borrows the path for this
    // synchronous call, without installing any system shortcut handlers.
    unsafe { ffi::sr_render_shortcuts(string(&directory.to_string_lossy()).as_ptr()) }
}

#[cfg(feature = "visual-test")]
pub fn type_sample(window: &Window) {
    // SAFETY: Called on the main thread. The test holds only a weak reference
    // to the borrowed view and refuses to type into a visible window.
    unsafe { ffi::sr_type_sample(appkit(window)) }
}

pub fn draw_sample(image: &mut RgbaImage) {
    // SAFETY: Sample.m draws synchronously into the owned RGBA buffer.
    unsafe { ffi::sr_sample(image.as_mut_ptr(), image.width(), image.height()) }
}

/// Measured ink in source pixels, clipped to the selection. Fall back to
/// the full selection if Core Text cannot measure a line reliably.
pub fn text_bounds(crop: Rect, [x, y]: [f32; 2], size: f32, text: &str) -> Rect {
    let mut bounds = [0; 4];
    // SAFETY: Core Text runs synchronously on the calling thread. Native code
    // borrows UTF-8 and two four-element rectangles only for this call.
    let measured = unsafe {
        ffi::sr_text_bounds(
            x,
            y,
            size,
            text.as_ptr(),
            text.len(),
            crop.as_ptr(),
            bounds.as_mut_ptr(),
        )
    };
    if measured { bounds } else { crop }
}

pub fn draw_text(image: &mut RgbaImage, [x, y]: [f32; 2], size: f32, color: [u8; 3], text: &str) {
    if text.is_empty() {
        return;
    }
    // SAFETY: The native function uses only a local Core Text context and
    // finishes synchronously on this thread. It borrows the exclusive RGBA
    // buffer, three RGB bytes and length-delimited UTF-8 for this call only.
    unsafe {
        ffi::sr_draw_text(
            image.as_mut_ptr(),
            image.width(),
            image.height(),
            x,
            y,
            size,
            color.as_ptr(),
            text.as_ptr(),
            text.len(),
        );
    }
}

pub(crate) fn run() {
    let arg = std::env::args_os().nth(1);
    let mode = arg.as_deref().and_then(std::ffi::OsStr::to_str);
    if mode == Some("--ocr-worker") {
        std::process::exit(run_ocr_worker());
    }
    if mode == Some(session::ARG) && !session::validate_parent() {
        std::process::exit(1);
    }
    let app = gpui_platform::application();

    #[cfg(feature = "visual-test")]
    if std::env::args().any(|arg| arg == "--render-samples") {
        app.run(crate::ui::visual::run);
        return;
    }

    if matches!(mode, Some("--measure-picker" | "--measure-hotkey")) {
        let manual = mode == Some("--measure-hotkey");
        app.run(move |cx| {
            cx.set_activation_policy(gpui::ActivationPolicy::Accessory);
            // SAFETY: On the main thread. The probe owns its callbacks and
            // cancels selection before any request can read screen pixels.
            if unsafe { ffi::sr_measure_picker_start(manual) } {
                crate::app::run(cx);
            } else {
                cx.quit();
            }
        });
        return;
    }

    if matches!(
        mode,
        Some("--measure-live" | "--measure-ocr" | "--measure-text")
    ) {
        app.run(crate::ui::editor::measure::run);
        return;
    }

    // On macOS this selects the accessory policy before AppKit starts.
    // Only an explicit menu command opens the floating toolbar.
    let app = app.with_windowing(gpui::WindowingRequest::Headless);
    if mode == Some(session::ARG) {
        app.run(crate::app::run_session);
    } else {
        app.run(session::resident);
    }
}
