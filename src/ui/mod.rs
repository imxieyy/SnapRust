//! Shared toolbar symbols and GPUI image conversion.

pub(crate) mod editor;
#[cfg(target_os = "macos")]
pub(crate) mod home;
#[cfg(all(feature = "visual-test", target_os = "macos"))]
pub(crate) mod visual;

use crate::platform;
use gpui::{AnyElement, FontWeight, RenderImage, div, prelude::*, px, rgb};
use image::{Frame, RgbaImage};
use std::sync::Arc;

pub const ACCENT: u32 = 0x2268D8;
pub const WHITE: u32 = 0xFFFFFF;

/// Tool names are shared. Each backend picks its own system artwork.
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

// A literal T keeps text annotation distinct from recognition, regardless
// of the system font's localized formatting symbol.
pub(crate) fn annotation_icon(color: u32) -> AnyElement {
    div()
        .flex()
        .items_center()
        .justify_center()
        .flex_none()
        .size(px(20.))
        .text_size(px(19.))
        .line_height(px(20.))
        .font_weight(if cfg!(windows) {
            FontWeight::LIGHT
        } else {
            FontWeight::SEMIBOLD
        })
        .text_color(rgb(color))
        .child("T")
        .into_any_element()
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
