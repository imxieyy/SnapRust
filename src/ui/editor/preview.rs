//! Preview textures contain the photo and annotations in source pixels.
//! Keep only the previous frame's patches. Export always uses the original.
mod regions;

use super::objects;
use crate::{
    frame::FrozenFrame,
    paint::{self, Mark, Rect, Tool},
    ui,
};
use gpui::RenderImage;
use image::RgbaImage;
use regions::Region;
use std::sync::Arc;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum Layout {
    /// One device pixel per source pixel. Independent patches line up exactly.
    #[default]
    Split,
    /// A fitted long image uses one bounded patch at fractional zoom.
    Combined,
    /// Keep the photo and overlay on a single sampling grid.
    Full,
}

struct Patch {
    region: Region,
    texture: Arc<RenderImage>,
}

struct CachedMark {
    mark: Mark,
    area: Option<Rect>,
}

#[derive(Default)]
pub(super) struct Preview {
    source: Option<FrozenFrame>,
    crop: Rect,
    pub layout: Layout,
    marks: Vec<CachedMark>,
    patches: Vec<Patch>,
}

impl Preview {
    pub fn layers(&self) -> impl Iterator<Item = (Rect, &Arc<RenderImage>)> {
        self.patches
            .iter()
            .map(|patch| (patch.region.bounds, &patch.texture))
    }

    pub fn rgb(&self, frame: &FrozenFrame, [x, y]: [u32; 2]) -> [u8; 3] {
        let [left, top, width, height] = frame.bounds();
        let x = x.clamp(left, left + width - 1);
        let y = y.clamp(top, top + height - 1);
        self.pixel([x, y]).unwrap_or_else(|| {
            let [r, g, b, _] = frame.get_pixel(x, y).0;
            [r, g, b]
        })
    }

    // Patch bytes already include every visible annotation in paint order.
    // Read source pixels before the UI draws its tint, handles and crosshair.
    fn pixel(&self, [x, y]: [u32; 2]) -> Option<[u8; 3]> {
        let (bounds, texture) = self
            .layers()
            .find(|(rect, _)| crate::selection::contains(*rect, [x, y]))?;
        let [left, top, width, _] = bounds;
        let i = (y - top) as usize * width as usize + (x - left) as usize;
        let [b, g, r, _] = texture.as_bytes(0)?.as_chunks::<4>().0[i];
        Some([r, g, b])
    }

    pub fn clear(&mut self, mut retire: impl FnMut(Arc<RenderImage>)) {
        for patch in self.patches.drain(..) {
            retire(patch.texture);
        }
        self.marks.clear();
        self.source = None;
    }

    /// Native ink measurements are clipped to the crop. Never translate
    /// an old, possibly clipped measurement when the label moves.
    pub fn text_bounds(&self, index: usize, mark: &Mark, crop: Rect) -> Option<Rect> {
        if mark.tool != Tool::Text {
            return None;
        }
        if self.crop == crop
            && let Some(cached) = self.marks.get(index)
            && cached.mark == *mark
        {
            return cached.area;
        }
        objects::text_bounds(mark, crop)
    }

    pub fn update<'a>(
        &mut self,
        frame: &FrozenFrame,
        crop: Rect,
        marks: impl Iterator<Item = &'a Mark>,
        layout: Layout,
        mut retire: impl FnMut(Arc<RenderImage>),
    ) {
        if self.crop != crop
            || self.layout != layout
            || self
                .source
                .as_ref()
                .is_none_or(|old| !old.same_source(frame))
        {
            self.clear(&mut retire);
            self.crop = crop;
            self.layout = layout;
            self.source = Some(frame.clone());
        }

        let dirty = self.update_marks(marks);
        let areas: Vec<_> = self.marks.iter().map(|m| m.area).collect();
        let mut pending = regions::plan(crop, &areas, layout);
        // Release replaced textures before allocating the next frame. A
        // fractional display may require a single, screen-sized texture.
        let previous = std::mem::take(&mut self.patches);
        for patch in previous {
            if let Some(index) = pending.iter().position(|region| *region == patch.region)
                && patch.region.indices.iter().all(|&i| !dirty[i])
            {
                pending.swap_remove(index);
                self.patches.push(patch);
            } else {
                retire(patch.texture);
            }
        }
        for region in pending {
            let texture = self.render(frame, &region, &areas);
            self.patches.push(Patch { region, texture });
        }
    }

    fn update_marks<'a>(&mut self, marks: impl Iterator<Item = &'a Mark>) -> Vec<bool> {
        // The list can change during undo, text input or a drag. Match the
        // entire mark, not just its box: style and stroke changes matter too.
        let mut dirty = Vec::with_capacity(self.marks.len());
        for (i, mark) in marks.enumerate() {
            let changed = self.marks.get(i).is_none_or(|old| old.mark != *mark);
            dirty.push(changed);
            if changed {
                let cached = CachedMark {
                    mark: mark.clone(),
                    area: ink_bounds(self.crop, mark),
                };
                if let Some(previous) = self.marks.get_mut(i) {
                    *previous = cached;
                } else {
                    self.marks.push(cached);
                }
            }
        }
        self.marks.truncate(dirty.len());
        dirty
    }

    fn render(
        &self,
        frame: &FrozenFrame,
        region: &Region,
        areas: &[Option<Rect>],
    ) -> Arc<RenderImage> {
        let [x, y, width, height] = region.bounds;
        let paint = |pixels: &mut RgbaImage| {
            for &i in &region.indices {
                paint::apply(pixels, &self.marks[i].mark, [x, y]);
            }
        };
        if self.layout != Layout::Full {
            let mut pixels = frame.pixels().region(region.bounds);
            paint(&mut pixels);
            return ui::texture(pixels);
        }

        // Fractional zoom needs a single sampling grid. Source and GPU use
        // BGRA, so convert only the disjoint areas touched by the RGBA painter.
        // Paint in full-crop coordinates, including any underlying mosaic data.
        let bytes = frame
            .pixels()
            .packed_bgra_region(region.bounds)
            .expect("validated crop");
        let mut pixels = RgbaImage::from_raw(width, height, bytes).expect("packed BGRA");
        let touched = regions::plan(region.bounds, areas, Layout::Split);
        let swap_channels = |pixels: &mut RgbaImage| {
            let data = pixels.as_mut().as_chunks_mut::<4>().0;
            for patch in &touched {
                let [left, top, w, h] = patch.bounds;
                for row in top - y..top - y + h {
                    let start = row as usize * width as usize + (left - x) as usize;
                    for pixel in &mut data[start..start + w as usize] {
                        pixel.swap(0, 2);
                    }
                }
            }
        };
        swap_channels(&mut pixels);
        paint(&mut pixels);
        swap_channels(&mut pixels);
        ui::bgra_texture(pixels)
    }
}

/// Conservative pixel bounds. Text uses the same ink renderer as export.
fn ink_bounds(crop: Rect, mark: &Mark) -> Option<Rect> {
    if mark.tool == Tool::Text {
        return objects::text_bounds(mark, crop).filter(|[_, _, w, h]| *w > 0 && *h > 0);
    }
    let padding = match mark.tool {
        Tool::Arrow => (mark.width * 4.5).max(8.) * 0.45 + 2.,
        Tool::Mosaic | Tool::Cover => 1.,
        _ => mark.width.max(1.) + 2.,
    };
    let [x, y, w, h] = crop;
    let (mut left, mut top, mut right, mut bottom) = (x + w, y + h, x, y);
    for &[u, v] in &mark.points {
        left = left.min((u - padding).floor() as u32);
        top = top.min((v - padding).floor() as u32);
        right = right.max((u + padding).ceil() as u32);
        bottom = bottom.max((v + padding).ceil() as u32);
    }
    left = left.max(x);
    top = top.max(y);
    let width = right.min(x + w).saturating_sub(left);
    let height = bottom.min(y + h).saturating_sub(top);
    (width > 0 && height > 0).then_some([left, top, width, height])
}

#[cfg(test)]
mod tests {
    mod cache;
    use super::*;
    use crate::platform;
    use image::{Rgba, RgbaImage};

    pub(super) fn mark(tool: Tool, points: &[[f32; 2]]) -> Mark {
        Mark {
            tool,
            points: points.to_vec(),
            width: 6.,
            color: [220, 35, 42],
            text: "测试 A".into(),
        }
    }

    pub(super) fn pixel_differences(
        frame: &FrozenFrame,
        crop: Rect,
        preview: &Preview,
        expected: &RgbaImage,
    ) -> usize {
        let mut seen = frame.region(crop);
        for ([x, y, w, h], texture) in preview.layers() {
            let pixels = texture.as_bytes(0).unwrap().as_chunks::<4>().0;
            assert_eq!(pixels.len(), (w * h) as usize);
            for (i, &[b, g, r, a]) in pixels.iter().enumerate() {
                seen[(x - crop[0] + i as u32 % w, y - crop[1] + i as u32 / w)] = Rgba([r, g, b, a]);
            }
        }
        seen.pixels()
            .zip(expected.pixels())
            .filter(|(a, b)| a != b)
            .count()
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
        let mut preview = Preview::default();
        for layout in [Layout::Split, Layout::Combined, Layout::Full] {
            preview.update(&frame, crop, all.iter(), layout, drop);
            if layout == Layout::Full && all.iter().any(|m| ink_bounds(crop, m).is_some()) {
                assert_eq!(preview.layers().next().unwrap().0, crop);
            }
            for (rect, _) in preview.layers() {
                let [x, y, w, h] = rect;
                for [u, v] in [[x, y], [x + w / 2, y + h / 2], [x + w - 1, y + h - 1]] {
                    let [r, g, b, _] = expected.get_pixel(u - crop[0], v - crop[1]).0;
                    assert_eq!(preview.pixel([u, v]), Some([r, g, b]));
                }
            }
            let changed = pixel_differences(&frame, crop, &preview, &expected);
            assert_eq!(changed, 0, "{:?}", mark.tool);
        }
    }

    #[test]
    fn short_text_uses_a_local_patch_at_native_scale() {
        let crop = [0, 0, 2940, 1912];
        let mut text = mark(Tool::Text, &[[1120., 820.]]);
        text.text = "你好".into();
        let [_, _, w, h] = ink_bounds(crop, &text).unwrap();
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
        assert!(regions::plan(crop, &[], Layout::Split).is_empty());
        let mut empty = mark(Tool::Text, &[[14., 22.]]);
        empty.text = " \n\u{200d}".into();
        assert_eq!(ink_bounds(crop, &empty), None);
        assert_eq!(
            ink_bounds(crop, &mark(Tool::Rectangle, &[[60., 59.], [130., 94.]])),
            None
        );
        let local = mark(Tool::Cover, &[[16., 18.], [21., 25.]]);
        assert_eq!(ink_bounds(crop, &local), Some([15, 17, 7, 9]));
    }
}

#[cfg(test)]
mod measure;
