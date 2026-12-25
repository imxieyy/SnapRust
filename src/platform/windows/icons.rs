//! Windows toolbar icons use Segoe MDL2 Assets and shared GPUI artwork.
use crate::ui::{Icon, icons};
use gpui::{AnyElement, div, prelude::*, px, rgb};

pub(crate) fn icon(symbol: Icon, color: u32, side: f32) -> AnyElement {
    let glyph = match symbol {
        Icon::Capture => "\u{e7a8}", // Crop
        Icon::Ocr => return icons::ocr(color, side),
        Icon::AnnotateText => return icons::annotation(color),
        Icon::Pin => "\u{e840}",          // Pinned, diagonal outline
        Icon::Save => "\u{e74e}",         // Save
        Icon::Copy => "\u{e8c8}",         // Copy
        Icon::FullScreen => "\u{e740}",   // FullScreen
        Icon::ColorPicker => "\u{ef3c}",  // Eyedropper
        Icon::Qr => "\u{ed14}",           // QRCode
        Icon::Privacy => "\u{ea18}",      // Shield
        Icon::PinClipboard => "\u{e77f}", // Paste
        Icon::TogglePins => "\u{e7c4}",   // TaskView
        Icon::History => "\u{e81c}",      // History
        Icon::Settings => "\u{e713}",     // Setting
        Icon::Grip => "\u{e784}",         // GripperBarVertical
        Icon::More => "\u{e712}",         // More
        Icon::Close => "\u{e711}",        // Cancel
        Icon::Move => "\u{e7c9}",         // TouchPointer
        Icon::Rectangle => "\u{e739}",    // Checkbox
        Icon::Ellipse => "\u{ea3a}",      // CircleRing
        Icon::Arrow => "\u{e143}",        // Full-size diagonal arrow
        Icon::Brush => "\u{e70f}",        // Edit
        Icon::Mosaic => return icons::mosaic(color, side),
        Icon::Cover => "\u{e73b}",        // CheckboxFill
        Icon::Redact => "\u{e9a9}",       // PasswordKeyHide
        Icon::Undo => "\u{e7a7}",         // Undo
        Icon::Redo => "\u{e7a6}",         // Redo
        Icon::Practice => "\u{e91b}",     // Photo
        Icon::EmptyHistory => "\u{e7c5}", // BrowsePhotos
        Icon::ClearHistory => "\u{e74d}", // Delete
        Icon::Back => "\u{e76b}",         // ChevronLeft
    };
    div()
        .flex()
        .items_center()
        .justify_center()
        .flex_none()
        .size(px(side))
        .font_family("Segoe MDL2 Assets")
        .text_size(px(side))
        .line_height(px(side))
        .text_color(rgb(color))
        .child(glyph)
        .into_any_element()
}
