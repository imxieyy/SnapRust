//! Shared toolbar symbols and GPUI image conversion.

pub(crate) mod editor;
#[cfg(target_os = "macos")]
pub(crate) mod home;
pub(crate) mod icons;
#[cfg(all(feature = "visual-test", target_os = "macos"))]
pub(crate) mod visual;

use crate::platform;
use gpui::{AnyElement, RenderImage};
use image::{Frame, RgbaImage};
use std::sync::Arc;

pub const ACCENT: u32 = 0x2268D8;
pub const WHITE: u32 = 0xFFFFFF;

/// Each backend maps tool names to shared artwork or native symbols.
#[cfg_attr(
    windows,
    expect(dead_code, reason = "The launcher and history are macOS-only for now")
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    Capture,
    Ocr,
    AnnotateText,
    Pin,
    Save,
    Copy,
    FullScreen,
    ColorPicker,
    Qr,
    Privacy,
    PinClipboard,
    TogglePins,
    History,
    Settings,
    Grip,
    More,
    Close,
    Move,
    Rectangle,
    Ellipse,
    Arrow,
    Brush,
    Mosaic,
    Cover,
    Redact,
    Undo,
    Redo,
    Practice,
    EmptyHistory,
    ClearHistory,
    Back,
}

impl Icon {
    pub fn element(self, color: u32, side: f32) -> AnyElement {
        platform::icon(self, color, side)
    }
}

/// The launcher and selection toolbar send different actions but share the
/// same icon-only presentation and use the tooltip as the accessibility label.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ToolButton<A> {
    pub action: A,
    pub icon: Icon,
    pub label: &'static str,
}

impl<A> ToolButton<A> {
    pub const fn new(action: A, icon: Icon, label: &'static str) -> Self {
        Self {
            action,
            icon,
            label,
        }
    }
}

/// Consume an RGBA image and convert the pixels to GPUI's BGRA byte order.
pub fn texture(mut image: RgbaImage) -> Arc<RenderImage> {
    for pixel in image.as_mut().as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    bgra_texture(image)
}

/// GPUI expects BGRA bytes in the image crate's four-channel container.
/// RenderImage only takes ownership and assigns an atomic ID, so capture
/// workers can prepare it before the window uploads the texture.
pub(crate) fn bgra_texture(image: RgbaImage) -> Arc<RenderImage> {
    Arc::new(RenderImage::new(vec![Frame::new(image)]))
}
