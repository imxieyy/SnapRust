//! Only pixels under an annotation differ from the frozen screen. Keep the
//! full selection for export and draw a smaller overlay for local edits.
use crate::{
    frame::FrozenFrame,
    paint::{self, Mark, Rect, Tool},
    platform, ui,
};
use gpui::RenderImage;
use std::sync::Arc;

pub(super) struct Preview {
    pub bounds: Rect,
    pub texture: Arc<RenderImage>,
}

impl Preview {
    pub fn build(
        frame: &FrozenFrame,
        crop: Rect,
        marks: &[Mark],
        draft: Option<&Mark>,
        local_patch: bool,
    ) -> Option<Self> {
        if marks.is_empty() && draft.is_none() {
            return None;
        }
        // Ordinary fractional displays keep a single sampling grid. For a
        // fitted long image, limit uploads to the marked pixels at any zoom.
        // Export always composites directly from the full resolution source.
        let bounds = if local_patch {
            affected(crop, marks.iter().chain(draft))?
        } else {
            crop
        };
        let mut pixels = paint::render(frame, bounds, marks);
        if let Some(mark) = draft {
            paint::apply(&mut pixels, mark, [bounds[0], bounds[1]]);
        }
        Some(Self {
            bounds,
            texture: ui::texture(pixels),
        })
    }
}

/// Union in original pixels. Use the export renderer to measure text.
fn affected<'a>(crop: Rect, marks: impl Iterator<Item = &'a Mark>) -> Option<Rect> {
    let [x, y, w, h] = crop;
    let (mut left, mut top, mut right, mut bottom) = (x + w, y + h, x, y);
    for mark in marks {
        if mark.tool == Tool::Text {
            let Some(&anchor) = mark.points.first() else {
                continue;
            };
            let Some(text) = &platform::SERVICES.text else {
                continue;
            };
            let [u, v, width, height] = (text.bounds)(crop, anchor, mark.font_size(), &mark.text);
            if width > 0 && height > 0 {
                left = left.min(u);
                top = top.min(v);
                right = right.max(u + width);
                bottom = bottom.max(v + height);
            }
            continue;
        }
        let padding = match mark.tool {
            // The head extends up to 0.45 times its length from the shaft.
            Tool::Arrow => (mark.width * 4.5).max(8.) * 0.45 + 2.,
            Tool::Mosaic | Tool::Cover => 1.,
            _ => mark.width.max(1.) + 2.,
        };
        for &[u, v] in &mark.points {
            left = left.min((u - padding).floor() as u32);
            top = top.min((v - padding).floor() as u32);
            right = right.max((u + padding).ceil() as u32);
            bottom = bottom.max((v + padding).ceil() as u32);
        }
    }
    left = left.max(x);
    top = top.max(y);
    let width = right.min(x + w).saturating_sub(left);
    let height = bottom.min(y + h).saturating_sub(top);
    (width > 0 && height > 0).then_some([left, top, width, height])
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Rgba, RgbaImage};

    fn mark(tool: Tool, points: &[[f32; 2]]) -> Mark {
        Mark {
            tool,
            points: points.to_vec(),
            width: 6.,
            color: [220, 35, 42],
            text: "测试 A".into(),
        }
    }

    fn compare(mark: &Mark, previous: &[Mark]) {
        let raw = RgbaImage::from_fn(481, 301, |x, y| {
            Rgba([x as u8, y as u8, (x + y) as u8, 255])
        });
        let frame = FrozenFrame::from(raw);
        let crop = [13, 19, 401, 247];
        let mut all = previous.to_vec();
        all.push(mark.clone());
        let expected = paint::render(&frame, crop, &all);
        for aligned in [true, false] {
            let Some(patch) = Preview::build(&frame, crop, previous, Some(mark), aligned) else {
                assert_eq!(frame.region(crop), expected);
                continue;
            };
            if !aligned {
                assert_eq!(patch.bounds, crop);
            }
            let [x, y, w, h] = patch.bounds;
            let mut seen = frame.region(crop);
            let pixels = patch.texture.as_bytes(0).unwrap().as_chunks::<4>().0;
            assert_eq!(pixels.len(), (w * h) as usize);
            for (i, &[b, g, r, a]) in pixels.iter().enumerate() {
                seen[(x - crop[0] + i as u32 % w, y - crop[1] + i as u32 / w)] = Rgba([r, g, b, a]);
            }
            let changed = seen
                .pixels()
                .zip(expected.pixels())
                .filter(|(a, b)| a != b)
                .count();
            assert_eq!(changed, 0, "{:?}, {aligned}, {:?}", mark.tool, patch.bounds);
        }
    }

    #[test]
    fn short_text_uses_a_local_patch_at_native_scale() {
        let crop = [0, 0, 2940, 1912];
        let mut text = mark(Tool::Text, &[[1120., 820.]]);
        text.text = "你好".into();
        let [_, _, w, h] = affected(crop, [&text].into_iter()).unwrap();
        assert!(w > 0 && w < 150 && h > 0 && h < 100);
    }

    #[test]
    fn text_ink_matches_export_at_crop_edges_and_across_fallback_fonts() {
        let previous = mark(Tool::Mosaic, &[[44., 42.], [168., 176.]]);
        for (anchor, value) in [
            ([13., 19.], "你好 🐝\n\n第 3 行"),
            ([22.5, 27.25], "Test\t中文\n👨🏻‍💻 🍎"),
            ([37., 105.], "é\u{301}\u{301}\u{301} سَلَامٌ"),
            ([357., 214.], "🍎右下\n下一行"),
            ([6., 3.], "左上\n English"),
            ([420., 243.], "裁剪"),
            ([20., 20.], " \t\n  \n"),
        ] {
            let mut text = mark(Tool::Text, &[anchor]);
            text.text = value.into();
            compare(&text, &[]);
            compare(&text, std::slice::from_ref(&previous));
            compare(&previous, &[text]);
        }
    }

    #[test]
    fn cropped_overlay_preserves_full_resolution_export_pixels() {
        let previous = [mark(Tool::Cover, &[[48., 64.], [119., 126.]])];
        for tool in [
            Tool::Rectangle,
            Tool::Ellipse,
            Tool::Arrow,
            Tool::Brush,
            Tool::Cover,
            Tool::Mosaic,
            Tool::Text,
        ] {
            if tool == Tool::Text && platform::SERVICES.text.is_none() {
                continue;
            }
            compare(&mark(tool, &[[212., 150.], [74., 82.]]), &previous);
            compare(&mark(tool, &[[180., 99.], [417., 282.]]), &[]);
        }
    }

    #[test]
    fn blank_or_outside_marks_need_no_overlay() {
        let crop = [10, 15, 33, 32];
        assert_eq!(affected(crop, [].iter()), None);
        let mut empty = mark(Tool::Text, &[[14., 22.]]);
        empty.text = " \n\u{200d}".into();
        assert_eq!(affected(crop, [&empty].into_iter()), None);
        assert_eq!(
            affected(
                crop,
                [mark(Tool::Rectangle, &[[60., 59.], [130., 94.]])].iter()
            ),
            None
        );
        let local = mark(Tool::Cover, &[[16., 18.], [21., 25.]]);
        assert_eq!(affected(crop, [local].iter()), Some([15, 17, 7, 9]));
    }
}

#[cfg(test)]
mod measure;
