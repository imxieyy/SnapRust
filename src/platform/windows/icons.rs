//! Windows ships Segoe MDL2 Assets. Render its glyphs through GPUI's
//! text system without shipping or rasterizing a separate font.
use crate::ui::{Icon, annotation_icon};
use gpui::{AnyElement, div, prelude::*, px, rgb};

pub(crate) fn icon(symbol: Icon, color: u32, side: f32) -> AnyElement {
    let glyph = match symbol {
        Icon::Capture => "\u{e7a8}", // Crop
        Icon::Ocr => "\u{ee6f}",     // GenericScan
        Icon::AnnotateText => return annotation_icon(color),
        Icon::Pin => "\u{e718}",          // Pin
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
        Icon::Arrow => "↗",
        Icon::Brush => "\u{e70f}",        // Edit
        Icon::Mosaic => "\u{f0e2}",       // GridView
        Icon::Cover => "\u{e73b}",        // CheckboxFill
        Icon::Redact => "\u{e9a9}",       // PasswordKeyHide
        Icon::Undo => "\u{e7a7}",         // Undo
        Icon::Redo => "\u{e7a6}",         // Redo
        Icon::Practice => "\u{e91b}",     // Photo
        Icon::EmptyHistory => "\u{e7c5}", // BrowsePhotos
        Icon::ClearHistory => "\u{e74d}", // Delete
        Icon::Back => "\u{e76b}",         // ChevronLeft
    };
    let family = if symbol == Icon::Arrow {
        "Segoe UI Symbol"
    } else {
        "Segoe MDL2 Assets"
    };
    div()
        .flex()
        .items_center()
        .justify_center()
        .flex_none()
        .size(px(side))
        .font_family(family)
        .text_size(px(side))
        .line_height(px(side))
        .text_color(rgb(color))
        .child(glyph)
        .into_any_element()
}
