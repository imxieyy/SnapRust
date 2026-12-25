//! Custom toolbar icons shared by the platform backends.
use gpui::{
    AnyElement, Bounds, FontWeight, LineCap, LineJoin, PathBuilder, PathStyle, Pixels, Point,
    StrokeOptions, canvas, div, fill, point, prelude::*, px, rgb, size,
};

// A literal T keeps text annotation distinct from recognition, regardless
// of the system font's localized formatting symbol.
pub(crate) fn annotation(color: u32) -> AnyElement {
    div()
        .flex()
        .items_center()
        .justify_center()
        .flex_none()
        .size(px(20.))
        .text_size(px(19.))
        .line_height(px(20.))
        .font_weight(FontWeight::LIGHT)
        .text_color(rgb(color))
        .child("T")
        .into_any_element()
}

/// Coordinates are relative to the center of a 32-unit square.
pub(crate) fn at(x: f32, y: f32) -> Point<Pixels> {
    point(px(x), px(y))
}

pub(crate) fn outline(color: u32, side: f32, draw: fn(&mut PathBuilder)) -> AnyElement {
    canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            let mut path = PathBuilder::default().with_style(PathStyle::Stroke(StrokeOptions {
                line_width: side / 16.,
                line_cap: LineCap::Round,
                line_join: LineJoin::Round,
                ..Default::default()
            }));
            draw(&mut path);
            path.scale(side / 32.);
            path.translate(bounds.center());
            if let Ok(path) = path.build() {
                window.paint_path(path, rgb(color));
            }
        },
    )
    .size(px(side))
    .flex_none()
    .into_any_element()
}

// Draw the scan frame and A together so their proportions stay fixed at any DPI.
pub(crate) fn ocr(color: u32, side: f32) -> AnyElement {
    outline(color, side, |path| {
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
    })
}

// A checkerboard keeps mosaic distinct from the solid cover beside it.
pub(crate) fn mosaic(color: u32, side: f32) -> AnyElement {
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
