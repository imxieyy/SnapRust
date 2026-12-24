//! Windows toolbar icons use Segoe MDL2 Assets and custom GPUI artwork.
use crate::ui::{Icon, annotation_icon};
use gpui::{
    AnyElement, Bounds, LineCap, LineJoin, PathBuilder, PathStyle, StrokeOptions, canvas, div,
    fill, point, prelude::*, px, rgb, size,
};

// Draw the scan frame and A together so their proportions stay fixed at any DPI.
fn ocr_icon(color: u32, side: f32) -> AnyElement {
    canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            // A 32-unit grid centered on the icon, with one corner mirrored four ways.
            let unit = px(side / 32.);
            let center = bounds.center();
            let at = |x, y| center + point(unit * x, unit * y);
            let mut path = PathBuilder::default().with_style(PathStyle::Stroke(StrokeOptions {
                line_width: side / 16.,
                line_cap: LineCap::Round,
                line_join: LineJoin::Round,
                ..Default::default()
            }));
            for (x, y) in [(-1., -1.), (1., -1.), (-1., 1.), (1., 1.)] {
                path.move_to(at(14. * x, 7. * y));
                path.line_to(at(14. * x, 11. * y));
                path.curve_to(at(11. * x, 14. * y), at(14. * x, 14. * y));
                path.line_to(at(7. * x, 14. * y));
            }

            path.move_to(at(-7.3, 8.));
            path.line_to(at(-0.5, -8.));
            path.line_to(at(0.5, -8.));
            path.line_to(at(7.3, 8.));
            path.move_to(at(-5., 3.));
            path.line_to(at(5., 3.));
            if let Ok(path) = path.build() {
                window.paint_path(path, rgb(color));
            }
        },
    )
    .size(px(side))
    .flex_none()
    .into_any_element()
}

// A checkerboard keeps mosaic distinct from the solid cover beside it.
fn mosaic_icon(color: u32, side: f32) -> AnyElement {
    canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            // In the 16-point icon, leave half a point around three 5-point tiles.
            let grid = bounds.inset(px(side / 32.));
            let tile = grid.size.width / 3.;
            let ink = rgb(color);
            window.paint_quad(fill(grid, ink.opacity(0.24)));
            for (col, row) in [(0., 0.), (2., 0.), (1., 1.), (0., 2.), (2., 2.)] {
                let origin = grid.origin + point(tile * col, tile * row);
                window.paint_quad(fill(Bounds::new(origin, size(tile, tile)), ink));
            }
        },
    )
    .size(px(side))
    .flex_none()
    .into_any_element()
}

pub(crate) fn icon(symbol: Icon, color: u32, side: f32) -> AnyElement {
    let glyph = match symbol {
        Icon::Capture => "\u{e7a8}", // Crop
        Icon::Ocr => return ocr_icon(color, side),
        Icon::AnnotateText => return annotation_icon(color),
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
        Icon::Mosaic => return mosaic_icon(color, side),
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
