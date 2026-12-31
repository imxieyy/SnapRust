//! Desktop services selected at compile time. Backends use owned events
//! for asynchronous completion and never expose native pointers to views.
pub(crate) mod keys;
pub(crate) mod preferences;
pub(crate) mod scroll;

// CGDirectDisplayID is 32-bit. GPUI represents a Windows monitor with
// the full pointer-sized identifier, which must not be narrowed to u32.
#[cfg(target_os = "macos")]
pub(crate) type ScreenId = u32;
#[cfg(windows)]
pub(crate) type ScreenId = u64;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(windows)]
pub(crate) mod windows;

#[cfg(target_os = "macos")]
use macos as backend;
#[cfg(windows)]
use windows as backend;

use crate::{
    capture::{Capture, Picture},
    events::{self, EditorReply, RecognitionKind, SessionId},
    frame::FrozenFrame,
    paint::Rect,
};
use gpui::Window;
use image::RgbaImage;
use snaprust_core::{
    actions::{Action, CaptureRequest},
    paint::Tool,
};

pub(crate) use backend::{SERVICES, clipboard_version, copy_text, dialog, message, run};

#[cfg(windows)]
pub(crate) use windows::copy_text_at;

#[cfg(target_os = "macos")]
pub(crate) fn copy_text_at(text: &str, version: i64) -> bool {
    clipboard_version() == version && copy_text(text)
}

#[cfg(windows)]
pub(crate) use backend::finish_export;

#[cfg(target_os = "macos")]
pub(crate) fn finish_export(result: crate::output::Export, _: &Window) -> bool {
    use crate::output::Export;
    match result {
        Export::Saved => true,
        Export::Clipboard { png, version } => backend::copy_png(&png, version),
    }
}

// The menu-bar shell and its diagnostics currently ship on macOS only.
#[cfg(target_os = "macos")]
pub(crate) use macos::{
    Surface, active_shortcut, capture_shortcut, choose_ocr_region, close_measurement_pin,
    draw_sample, finish_ocr_wait, launcher_tips, measure_cancel_sheet, measure_close_result,
    measure_pin_visible, measure_result_visible, measure_select_ocr, measure_start,
    measure_visible, more_tools, overlay, pin_frame, report_memory, retry_capture, session,
    show_launcher, show_ocr, show_settings, toggle_pins, uninstall,
};
#[cfg(all(target_os = "macos", feature = "visual-test"))]
pub(crate) use macos::{render_shortcuts, type_sample};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DialogKind {
    Ocr,
    Save,
    Qr,
}

/// A backend advertises only complete feature groups. The toolbar and
/// keyboard share this table. No heap allocation or runtime registry.
pub(crate) struct EditorServices {
    pub text: Option<TextInput>,
    pub recognition: Option<Recognizer>,
    pub pin: Option<PinImage>,
    /// Initial captures complete via Event::Captured. Replacement requests
    /// must reply to the originating editor, even on cancellation or error.
    pub capture: Option<fn(CaptureRequest<ScreenId>)>,
    pub mount: Option<fn(&mut Capture, &Window)>,
    pub preferences: Option<Preferences>,
}

impl EditorServices {
    /// Keyboard and toolbar lookup share the same feature gate.
    pub fn supports(&self, action: Action) -> bool {
        match action {
            Action::Tool(Tool::Text) => self.text.is_some(),
            Action::Recognize(_) => self.recognition.is_some(),
            Action::Pin => self.pin.is_some(),
            _ => true,
        }
    }
}

// Placement uses display-local logical points. Crops remain in source pixels.
type PinImage = fn(&Picture, ScreenId, [f64; 4], &Window) -> bool;

pub(crate) struct TextInput {
    pub prepare: fn(&Window),
    // The UI thread lends LF-separated text until begin returns. Each
    // backend copies it before scheduling its native field for this session.
    pub begin: fn(&Window, SessionId, [f64; 4], f64, u32, &str),
    pub commit: fn(&Window, SessionId),
    pub style: fn(&Window, SessionId, f64, u32),
    // Query or apply a draft-only undo/redo. Never fall back to image history.
    pub history: fn(&Window, SessionId, bool, bool) -> bool,
    pub bounds: fn(Rect, [f32; 2], f32, &str) -> Rect,
    pub draw: fn(&mut RgbaImage, [f32; 2], f32, [u8; 3], &str),
}

/// Both operations must reply once to the supplied session or drag token.
pub(crate) struct Recognizer {
    pub picture: fn(&Picture, RecognitionKind, SessionId),
    pub region: fn(&FrozenFrame, Rect, RecognitionKind, SessionId),
}

pub(crate) struct Preferences {
    pub read: fn(&str) -> Option<String>,
    pub write: fn(&str, Option<&str>),
    pub global_shortcuts: fn() -> Vec<String>,
}

pub(crate) fn pin(
    image: &Picture,
    display: ScreenId,
    placement: [f64; 4],
    source: &Window,
) -> bool {
    SERVICES
        .pin
        .is_some_and(|pin| pin(image, display, placement, source))
}

pub(crate) fn recapture(session: SessionId, display: ScreenId, size: [u32; 2], crop: Rect) {
    match SERVICES.capture {
        Some(request) => request(CaptureRequest::Recapture {
            session,
            display,
            screen_pixels: size,
            crop,
        }),
        None => events::reply(session, EditorReply::Recaptured(None)),
    }
}

fn unavailable(token: SessionId) {
    events::reply(
        token,
        EditorReply::Recognition(Err("当前平台暂不支持识别".into())),
    );
}

pub(crate) fn recognize(image: &Picture, kind: RecognitionKind, token: SessionId) {
    match &SERVICES.recognition {
        Some(service) => (service.picture)(image, kind, token),
        None => unavailable(token),
    }
}

pub(crate) fn recognize_region(
    frame: &FrozenFrame,
    crop: Rect,
    kind: RecognitionKind,
    token: SessionId,
) {
    match &SERVICES.recognition {
        Some(service) => (service.region)(frame, crop, kind, token),
        None => unavailable(token),
    }
}
