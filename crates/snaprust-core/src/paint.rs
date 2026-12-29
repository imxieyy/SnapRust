//! Flatten annotations directly into the opaque screenshot pixels. Coordinates
//! use the original screenshot's top-left origin, irrespective of UI scaling.

use crate::frame::BgraFrame;
use image::{Rgba, RgbaImage};
use tiny_skia::{
    FillRule, LineCap, LineJoin, Paint, Path, PathBuilder, PixmapMut, Rect as ShapeRect, Stroke,
    Transform,
};

/// Left, top, width, height. The right and bottom edges are exclusive.
pub type Rect = [u32; 4];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tool {
    Select,
    Rectangle,
    Ellipse,
    Arrow,
    Brush,
    Text,
    Mosaic,
    Cover,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Mark {
    pub tool: Tool,
    pub points: Vec<[f32; 2]>,
    pub color: [u8; 3],
    pub width: f32,
    pub text: String,
}

impl Mark {
    /// Font size in source pixels, shared by inline input and final compositing.
    pub fn font_size(&self) -> f32 {
        self.width.max(1.) * 6. + 8.
    }
}

/// Copy only the selected pixels, then flatten the marks in editing order.
/// The text renderer receives an anchor relative to the clipped output.
pub fn render(
    image: &BgraFrame<impl AsRef<[u8]>>,
    crop: Rect,
    marks: &[Mark],
    draw_text: impl Fn(&mut RgbaImage, [f32; 2], &Mark),
) -> RgbaImage {
    let [left, top, ..] = image.bounds();
    let origin = [crop[0].max(left), crop[1].max(top)];
    let mut result = image.region(crop);
    for mark in marks {
        apply(&mut result, mark, origin, &draw_text);
    }
    result
}

/// Composite a tightly packed BGRA copy for a native pin. A crop must never
/// share its backing with the excluded pixels. Native text (including color
/// glyphs) requires the regular RGBA renderer.
pub fn render_bgra(
    image: &BgraFrame<impl AsRef<[u8]>>,
    crop: Rect,
    marks: &[Mark],
) -> Option<Vec<u8>> {
    if marks.iter().any(|mark| mark.tool == Tool::Text) {
        return None;
    }
    let [x, y, width, height] = crop;
    let bytes = image.packed_bgra_region(crop)?;
    // Shapes blend channels independently, and mosaic averages them in place.
    // Swap the ink once per mark instead of converting every source pixel.
    let mut buffer = RgbaImage::from_raw(width, height, bytes)?;
    for mark in marks {
        let [r, g, b] = mark.color;
        draw_shape(&mut buffer, mark, [x, y], [b, g, r]);
    }
    Some(buffer.into_raw())
}

/// Apply one mark to an opaque image whose top-left pixel is at `origin`.
/// On opaque pixels RGBA and premultiplied RGBA have identical byte layouts.
pub fn apply(
    image: &mut RgbaImage,
    mark: &Mark,
    origin: [u32; 2],
    draw_text: impl Fn(&mut RgbaImage, [f32; 2], &Mark),
) {
    if mark.tool == Tool::Text {
        if let Some(&[x, y]) = mark.points.first()
            && mark.width.is_finite()
            && image.width() != 0
            && image.height() != 0
        {
            draw_text(image, [x - origin[0] as f32, y - origin[1] as f32], mark);
        }
        return;
    }
    draw_shape(image, mark, origin, mark.color);
}

fn draw_shape(image: &mut RgbaImage, mark: &Mark, origin: [u32; 2], ink: [u8; 3]) {
    let (w, h) = image.dimensions();
    if w == 0 || h == 0 || mark.points.is_empty() || !mark.width.is_finite() {
        return;
    }
    let local = |[x, y]: [f32; 2]| [x - origin[0] as f32, y - origin[1] as f32];
    let first = local(mark.points[0]);
    let last = local(mark.points[mark.points.len() - 1]);
    let width = mark.width.max(1.0);
    let [r, g, b] = ink;
    let bounds = || {
        let [x, y] = first;
        let [u, v] = last;
        ShapeRect::from_ltrb(x.min(u), y.min(v), x.max(u), y.max(v))
    };
    let shape = match mark.tool {
        Tool::Select | Tool::Text => return,
        Tool::Brush => brush(mark.points.iter().copied().map(local), first, width),
        Tool::Arrow => arrow(first, last, width),
        Tool::Rectangle => bounds().map(PathBuilder::from_rect).map(Shape::Outline),
        Tool::Ellipse => bounds()
            .and_then(PathBuilder::from_oval)
            .map(Shape::Outline),
        Tool::Cover | Tool::Mosaic => {
            if let Some(bounds) = bounds() {
                redact(image, bounds, mark.tool, ink, width);
            }
            return;
        }
    };
    let Some(mut canvas) = PixmapMut::from_bytes(image.as_mut(), w, h) else {
        return;
    };
    let mut paint = Paint::default();
    paint.set_color_rgba8(r, g, b, 255);
    let identity = Transform::identity();
    match shape {
        Some(Shape::Solid(path)) => {
            canvas.fill_path(&path, &paint, FillRule::Winding, identity, None);
        }
        Some(Shape::Outline(path)) => {
            let stroke = Stroke {
                width,
                line_cap: LineCap::Round,
                line_join: LineJoin::Round,
                ..Default::default()
            };
            canvas.stroke_path(&path, &paint, &stroke, identity, None);
        }
        None => {}
    }
}

enum Shape {
    Outline(Path),
    Solid(Path),
}

fn brush(points: impl Iterator<Item = [f32; 2]>, [x, y]: [f32; 2], width: f32) -> Option<Shape> {
    let mut path = PathBuilder::new();
    path.move_to(x, y);
    let mut moved = false;
    for [u, v] in points.skip(1) {
        path.line_to(u, v);
        moved |= u != x || v != y;
    }
    if moved {
        path.finish().map(Shape::Outline)
    } else {
        PathBuilder::from_circle(x, y, width * 0.5).map(Shape::Solid)
    }
}

// Hit testing and painting use the same shaft and head proportions.
pub(crate) fn arrow_dimensions(length: f32, width: f32) -> [f32; 3] {
    let head = (width * 4.5).max(8.0).min(length * 0.7);
    let wing = head * 0.45;
    [length - head, wing, (width * 0.5).min(wing * 0.6)]
}

// Construct the shaft and head as a single path to avoid an antialiasing seam.
fn arrow([x, y]: [f32; 2], [end_x, end_y]: [f32; 2], width: f32) -> Option<Shape> {
    let dx = end_x - x;
    let dy = end_y - y;
    let length = dx.hypot(dy);
    if length < f32::EPSILON {
        return None;
    }
    let [base, wing, half] = arrow_dimensions(length, width);
    let mut path = PathBuilder::new();
    path.move_to(end_x, end_y);
    for (along, across) in [
        (base, wing),
        (base, half),
        (0.0, half),
        (0.0, -half),
        (base, -half),
        (base, -wing),
    ] {
        path.line_to(
            x + (along * dx - across * dy) / length,
            y + (along * dy + across * dx) / length,
        );
    }
    path.close();
    path.finish().map(Shape::Solid)
}

fn redact(image: &mut RgbaImage, bounds: ShapeRect, tool: Tool, color: [u8; 3], width: f32) {
    // Round outward and replace whole pixels, including partially selected
    // boundary pixels. A vector fill would mix secret pixels into the edges.
    let left = bounds.left().floor() as u32;
    let top = bounds.top().floor() as u32;
    let right = (bounds.right().ceil() as u32).min(image.width());
    let bottom = (bounds.bottom().ceil() as u32).min(image.height());
    if left >= right || top >= bottom {
        return;
    }
    if tool == Tool::Cover {
        let [r, g, b] = color;
        fill(
            image,
            [left, top, right - left, bottom - top],
            Rgba([r, g, b, 255]),
        );
        return;
    }

    let side = (width * 4.0).round().max(6.0) as u32;
    for y in (top..bottom).step_by(side as usize) {
        for x in (left..right).step_by(side as usize) {
            let w = side.min(right - x);
            let h = side.min(bottom - y);
            let mut sums = [0_u64; 3];
            for row in y..y + h {
                for col in x..x + w {
                    let [r, g, b, _] = image[(col, row)].0;
                    sums[0] += u64::from(r);
                    sums[1] += u64::from(g);
                    sums[2] += u64::from(b);
                }
            }
            let count = u64::from(w) * u64::from(h);
            let [r, g, b] = sums.map(|sum| ((sum + count / 2) / count) as u8);
            fill(image, [x, y, w, h], Rgba([r, g, b, 255]));
        }
    }
}

fn fill(image: &mut RgbaImage, [x, y, w, h]: Rect, color: Rgba<u8>) {
    for row in y..y + h {
        for col in x..x + w {
            image[(col, row)] = color;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAPER: Rgba<u8> = Rgba([247, 248, 250, 255]);
    const INK: Rgba<u8> = Rgba([211, 21, 42, 255]);

    fn mark(tool: Tool, points: &[[f32; 2]]) -> Mark {
        Mark {
            tool,
            points: points.to_vec(),
            color: [211, 21, 42],
            width: 4.0,
            text: String::new(),
        }
    }

    fn no_text(_: &mut RgbaImage, _: [f32; 2], _: &Mark) {
        panic!("unexpected text mark");
    }

    #[test]
    fn native_pin_matches_export_for_offset_crops_padding_and_overlapping_marks() {
        let stride = 320;
        let mut bytes = vec![0xab; stride * 60];
        for y in 0..60 {
            for x in 0..70 {
                let offset = y * stride + 4 * x;
                bytes[offset..offset + 4].copy_from_slice(&[x as u8, 93, y as u8, 255]);
            }
        }
        let frame = BgraFrame::new(bytes, 70, 60, stride)
            .unwrap()
            .with_origin([45, 30]);
        let crop = [51, 38, 56, 49];
        let marks = [
            mark(Tool::Rectangle, &[[48., 34.], [104., 79.]]),
            mark(Tool::Brush, &[[70., 41.], [77., 82.], [108., 58.]]),
            mark(Tool::Ellipse, &[[99., 72.], [54.5, 33.]]),
            mark(Tool::Arrow, &[[52., 61.], [96.5, 44.]]),
            mark(Tool::Mosaic, &[[58., 49.], [109., 91.]]),
            mark(Tool::Cover, &[[91.2, 76.1], [50.5, 48.4]]),
        ];
        for count in 0..=marks.len() {
            let mut raw = render_bgra(&frame, crop, &marks[..count]).unwrap();
            assert_eq!(raw.len(), 56 * 49 * 4);
            for pixel in raw.as_chunks_mut::<4>().0 {
                pixel.swap(0, 2);
            }
            let expected = render(&frame, crop, &marks[..count], no_text);
            assert_eq!(raw, expected.into_raw());
        }
        assert!(render_bgra(&frame, [44, 38, 56, 49], &marks).is_none());
        assert!(render_bgra(&frame, crop, &[mark(Tool::Text, &[[52., 40.]])]).is_none());
    }

    #[test]
    fn text_renderer_receives_local_anchor_after_clipping() {
        let frame = BgraFrame::from(RgbaImage::from_pixel(13, 11, PAPER)).with_origin([80, 50]);
        let mut text = mark(Tool::Text, &[[84., 60.]]);
        text.text = "截图".into();
        let output = render(&frame, [75, 52, 20, 10], &[text], |image, anchor, mark| {
            assert_eq!(anchor, [4., 8.]);
            assert_eq!(mark.text, "截图");
            image[(4, 8)] = INK;
        });
        assert_eq!(output.dimensions(), (13, 9));
        assert_eq!(output[(4, 8)], INK);
    }

    #[test]
    fn crop_preserves_source_pixels_and_clips_overflow() {
        let source = RgbaImage::from_fn(9, 5, |x, y| Rgba([x as u8, y as u8, 1, 255]));
        let frozen = BgraFrame::from(source.clone());
        let crop = render(&frozen, [4, 2, u32::MAX, u32::MAX], &[], no_text);
        assert_eq!(crop.dimensions(), (5, 3));
        for (x, y, pixel) in crop.enumerate_pixels() {
            assert_eq!(*pixel, source[(x + 4, y + 2)]);
        }
        assert!(render(&frozen, [20, 6, 2, 2], &[], no_text).is_empty());
    }

    #[test]
    fn cover_replaces_every_touched_pixel_even_on_fractional_edges() {
        let source = RgbaImage::from_pixel(20, 20, PAPER);
        let cover = mark(Tool::Cover, &[[13.1, 12.2], [7.4, 10.6]]);
        let result = render(
            &BgraFrame::from(source.clone()),
            [10, 9, 6, 5],
            &[cover],
            no_text,
        );
        for (x, y, pixel) in result.enumerate_pixels() {
            let covered = x < 4 && (1..4).contains(&y);
            assert_eq!(*pixel, if covered { INK } else { PAPER });
        }
        assert!(source.pixels().all(|p| *p == PAPER));
    }

    #[test]
    fn mosaic_averages_each_clipped_tile_without_sampling_outside() {
        let mut image =
            RgbaImage::from_fn(12, 6, |x, y| Rgba([x as u8 * 10, y as u8 * 10, 8, 255]));
        let mut mosaic = mark(Tool::Mosaic, &[[1., 1.], [11., 5.]]);
        mosaic.width = 2.0;
        apply(&mut image, &mosaic, [0, 0], no_text);
        assert_eq!(image[(1, 1)], Rgba([45, 25, 8, 255]));
        assert_eq!(image[(8, 4)], image[(1, 1)]);
        assert_eq!(image[(9, 2)], Rgba([95, 25, 8, 255]));
        assert_eq!(image[(11, 2)], Rgba([110, 20, 8, 255]));
    }

    #[test]
    fn rectangle_and_ellipse_are_hollow_and_support_reverse_dragging() {
        for tool in [Tool::Rectangle, Tool::Ellipse] {
            let mut image = RgbaImage::from_pixel(40, 40, PAPER);
            let outline = mark(tool, &[[34., 34.], [6., 6.]]);
            apply(&mut image, &outline, [0, 0], no_text);
            assert_eq!(image[(20, 6)], INK);
            assert_eq!(image[(20, 20)], PAPER);
            assert_eq!(image[(6, 6)] == INK, tool == Tool::Rectangle);
        }
    }

    #[test]
    fn arrowhead_points_toward_last_point_and_single_click_paints_a_dot() {
        let mut image = RgbaImage::from_pixel(64, 40, PAPER);
        apply(
            &mut image,
            &mark(Tool::Arrow, &[[55., 20.], [5., 20.]]),
            [0, 0],
            no_text,
        );
        assert_eq!(image[(38, 20)], INK);
        assert_eq!(image[(20, 25)], INK);
        assert_eq!(image[(42, 25)], PAPER);
        apply(
            &mut image,
            &mark(Tool::Brush, &[[13., 8.]]),
            [0, 0],
            no_text,
        );
        assert_eq!(image[(13, 8)], INK);
    }

    #[test]
    fn incremental_updates_match_final_export_and_follow_stacking_order() {
        let source = BgraFrame::from(RgbaImage::from_pixel(100, 70, PAPER));
        let crop = [10, 8, 30, 20];
        let brush = mark(Tool::Brush, &[[0., 18.], [28., 18.], [28., 45.]]);
        let mut cover = mark(Tool::Cover, &[[25., 14.], [34., 22.]]);
        cover.color = [0, 0, 0];
        let marks = [brush, cover];
        let mut live = render(&source, crop, &[], no_text);
        for annotation in &marks {
            apply(&mut live, annotation, [10, 8], no_text);
        }
        assert_eq!(live, render(&source, crop, &marks, no_text));
        assert_eq!(live[(0, 10)], INK);
        assert_eq!(live[(18, 10)], Rgba([0, 0, 0, 255]));
        assert_eq!(live[(18, 19)], INK);
    }
}
