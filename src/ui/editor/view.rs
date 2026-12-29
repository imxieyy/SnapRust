//! Draw the frozen screen, selection and transient controls in that order.
//! The export path composites annotations separately, without editor controls.

mod hints;
mod magnifier;
pub(super) mod toolbar;

use super::{Action, Editor, EditorState, StartMode, preview::Layout};
use crate::{
    paint::{Rect, Tool},
    selection::{self, Pos},
    ui::{ACCENT, WHITE},
};
use gpui::{
    Bounds, Context, CursorStyle, Div, FontWeight, MouseButton, Point, RenderImage, ScrollEvent,
    Size, Window, canvas, div, fill, point, prelude::*, px, rgb, rgba, size,
};
use snaprust_core::annotations::{self, Grip};
use std::sync::Arc;

const EDGE: u32 = 0x60CCFF;
const LABEL: u32 = 0xF2F3F5;
const DARK: u32 = 0x28292CF9;
const HANDLE_SIDE: f32 = 8.;
const SCREEN_MARGIN: f32 = 6.;

/// A capture initially fits the full page. Detail mode keeps the same
/// document position while the user marks, reads or exports the image.
#[derive(Clone, Copy)]
pub(super) enum Review {
    Overview,
    Detail(f32),
}

/// Viewport dimensions are logical points. Input rectangles and pointer
/// locations stay in screenshot pixels until they reach this boundary.
pub(super) struct Viewport {
    size: Size<f32>,
    pub(super) scale: [f32; 2],
    pub(super) origin: Point<f32>,
    scroll_range: f32,
}

impl Viewport {
    fn preview_layout(&self, dpi: f32, long_image: bool) -> Layout {
        let aligned = |offset: f32| {
            let pixel = offset * dpi;
            (pixel - pixel.round()).abs() < 0.001
        };
        if self.scale == [dpi; 2] && aligned(self.origin.x) && aligned(self.origin.y) {
            Layout::Split
        } else if long_image {
            Layout::Combined
        } else {
            Layout::Full
        }
    }

    fn new(size: Size<f32>, [width, height]: Pos, fit_file: bool) -> Self {
        let sx = width as f32 / size.width.max(1.);
        let sy = height as f32 / size.height.max(1.);
        // A screen overlay maps each display axis exactly. File windows
        // can be wider than the picture so that the toolbar still fits.
        if !fit_file {
            return Self {
                size,
                scale: [sx, sy],
                origin: point(0., 0.),
                scroll_range: 0.,
            };
        }
        let ratio = sx.max(sy);
        let origin = point(
            (size.width - width as f32 / ratio) * 0.5,
            (size.height - height as f32 / ratio) * 0.5,
        );
        Self {
            size,
            scale: [ratio; 2],
            origin,
            scroll_range: 0.,
        }
    }

    fn long_image(size: Size<f32>, pixels: Pos, review: Review, dpi: f32) -> Self {
        // Leave room for the toolbar below the fitted image. Both axes
        // share the same scale so the pointer maps to original pixels.
        let margin = 64_f32.min(size.height * 0.2);
        let mut view = Self::new(
            gpui::size(size.width, size.height - 2. * margin),
            pixels,
            true,
        );
        view.size = size;
        view.origin.y += margin;
        if let Review::Detail(offset) = review {
            let scale = (pixels[0] as f32 / (size.width - 24.).max(1.)).max(dpi);
            if scale < view.scale[0] {
                view.scale = [scale; 2];
                view.origin.x = (size.width - pixels[0] as f32 / scale) * 0.5;
                view.scroll_range = (pixels[1] as f32 / scale - size.height + 2. * margin).max(0.);
                view.origin.y = margin - offset.clamp(0., view.scroll_range);
                if scale == dpi {
                    // Keep fractional scrolling in Review, but draw and hit-test
                    // on the same device grid without rebuilding every patch.
                    view.origin = view.origin.map(|point| (point * dpi).round() / dpi);
                }
            }
        }
        view
    }

    pub(super) fn image_point(&self, at: Point<f32>) -> Point<f32> {
        point(
            (at.x - self.origin.x) * self.scale[0],
            (at.y - self.origin.y) * self.scale[1],
        )
    }

    pub(super) fn inside_canvas(&self, at: Point<f32>, margin: f32, [w, h]: Pos) -> bool {
        at.x >= self.origin.x - margin
            && at.x <= self.origin.x + w as f32 / self.scale[0] + margin
            && at.y >= self.origin.y - margin
            && at.y <= self.origin.y + h as f32 / self.scale[1] + margin
    }

    fn position(&self, [x, y]: Pos) -> Point<f32> {
        self.origin + point(x as f32 / self.scale[0], y as f32 / self.scale[1])
    }

    fn bounds(&self, [x, y, width, height]: Rect) -> Bounds<f32> {
        Bounds::new(
            self.position([x, y]),
            size(width as f32 / self.scale[0], height as f32 / self.scale[1]),
        )
    }

    fn floating_x(&self, x: f32, width: f32) -> f32 {
        let rightmost = (self.size.width - width - SCREEN_MARGIN).max(SCREEN_MARGIN);
        x.clamp(SCREEN_MARGIN, rightmost)
    }
}

// Frozen frames and preview patches are already decoded, single-frame BGRA.
// Fill the exact viewport bounds without pulling in GPUI's file/URL decoders.
fn texture_layer(rect: Bounds<f32>, image: Arc<RenderImage>) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, _, window, cx| {
            if window
                .paint_image(bounds, bounds, Default::default(), image, 0, false)
                .is_err()
            {
                // A failed patch must not expose the pixels under a redaction.
                window.paint_quad(fill(bounds, rgb(0x28292c)));
                Editor::preview_error(window, cx);
            }
        },
    )
    .absolute()
    .left(px(rect.left()))
    .top(px(rect.top()))
    .w(px(rect.size.width))
    .h(px(rect.size.height))
}

fn area(x: f32, y: f32, width: f32, height: f32) -> Div {
    div()
        .absolute()
        .left(px(x))
        .top(px(y))
        .w(px(width.max(0.)))
        .h(px(height.max(0.)))
}

fn hud() -> Div {
    div()
        .flex()
        .items_center()
        .justify_center()
        .bg(rgba(DARK))
        .text_color(rgb(WHITE))
        .text_size(px(12.))
        .line_height(px(17.))
        .rounded(px(9.))
        .shadow_md()
        .border_1()
        .border_color(rgba(0xffffff24))
}

fn prompt(text: &str) -> Div {
    div()
        .absolute()
        .left_0()
        .right_0()
        .top(px(42.))
        .flex()
        .justify_center()
        .child(hud().px(px(14.)).py(px(8.)).child(text.to_owned()))
}

fn shade_outside(mut view: Div, bounds: Bounds<f32>, screen: Size<f32>) -> Div {
    let x = bounds.left();
    let y = bounds.top();
    let height = bounds.size.height;
    for [left, top, width, height] in [
        [0., 0., screen.width, y],
        [
            0.,
            bounds.bottom(),
            screen.width,
            screen.height - y - height,
        ],
        [0., y, x, height],
        [
            bounds.right(),
            y,
            screen.width - x - bounds.size.width,
            height,
        ],
    ] {
        if width > 0. && height > 0. {
            view = view.child(area(left, top, width, height).bg(rgba(0x060d2099)));
        }
    }
    view
}

fn dimensions(crop: Rect, bounds: Bounds<f32>, viewport: &Viewport) -> Div {
    let [_, _, width, height] = crop;
    let top = if bounds.top() >= 34. {
        bounds.top() - 31.
    } else {
        bounds.top() + 8.
    };
    hud()
        .absolute()
        .left(px(viewport.floating_x(bounds.left(), 117.)))
        .top(px(top))
        .h(px(24.))
        .px(px(9.))
        .rounded(px(6.))
        .font_weight(FontWeight::MEDIUM)
        .child(format!("{width} × {height}"))
}

impl Editor {
    pub(super) fn viewport(&self, window: &Window) -> Viewport {
        let size = window.viewport_size().map(|length| length.as_f32());
        if let Some(review) = self.review {
            return Viewport::long_image(size, self.size(), review, window.scale_factor());
        }
        Viewport::new(size, self.size(), self.capture.is_file())
    }

    pub(super) fn toggle_review(&mut self, window: &Window) {
        self.review = self.review.map(|mode| match mode {
            Review::Overview => Review::Detail(0.),
            Review::Detail(_) => Review::Overview,
        });
        self.pointer = self.position(window.mouse_position(), window);
        self.needs_preview = true;
    }

    fn scroll_review(&mut self, event: &ScrollEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.toolbar_order.editing()
            || !self.can_edit()
            || self.reader.as_ref().is_some_and(|r| r.dragging)
        {
            return;
        }
        let delta = event.delta.pixel_delta(px(36.)).y.as_f32();
        if delta == 0. {
            return;
        }
        let old = match self.review {
            Some(Review::Overview) => {
                self.needs_preview = true;
                0.
            }
            Some(Review::Detail(offset)) => offset,
            None => return,
        };
        let size = window.viewport_size().map(|length| length.as_f32());
        let range =
            Viewport::long_image(size, self.size(), Review::Detail(0.), window.scale_factor())
                .scroll_range;
        self.review = Some(Review::Detail((old - delta).clamp(0., range)));
        // OCR may still need the end of a completed drag when layout arrives.
        if self.reader.is_none() {
            self.pointer = self.position(event.position, window);
        }
        cx.notify();
    }

    pub(super) fn cursor(&self, window: &Window) -> CursorStyle {
        if self.reader.is_some() {
            return CursorStyle::IBeam;
        }
        if let Some(grip) = self.mark_grip(window) {
            return match grip {
                Grip::TopLeft | Grip::BottomRight => CursorStyle::ResizeUpLeftDownRight,
                Grip::TopRight | Grip::BottomLeft => CursorStyle::ResizeUpRightDownLeft,
                Grip::Start | Grip::End => CursorStyle::Crosshair,
            };
        }
        if self.mark_drag.is_some() {
            return CursorStyle::ClosedHand;
        }
        if let Some(handle) = self.handle(window) {
            use selection::Handle::*;
            return match handle {
                TopLeft | BottomRight => CursorStyle::ResizeUpLeftDownRight,
                TopRight | BottomLeft => CursorStyle::ResizeUpRightDownLeft,
                Top | Bottom => CursorStyle::ResizeUpDown,
                Left | Right => CursorStyle::ResizeLeftRight,
            };
        }
        if !self
            .crop
            .is_some_and(|r| selection::contains(r, self.pointer))
        {
            return CursorStyle::Crosshair;
        }
        match self.tool {
            Tool::Text => CursorStyle::IBeam,
            Tool::Select if self.drag.is_some() => CursorStyle::ClosedHand,
            Tool::Select => CursorStyle::OpenHand,
            _ => CursorStyle::Crosshair,
        }
    }

    fn screen_layer(&self, window: &Window, viewport: &Viewport, cx: &Context<Self>) -> Div {
        div()
            .size_full()
            .relative()
            .overflow_hidden()
            .when(self.review.is_some(), |layer| {
                layer
                    .bg(rgb(0x1b1c20))
                    .on_scroll(cx.listener(Self::scroll_review))
            })
            .track_focus(&self.focus)
            .cursor(self.cursor(window))
            .on_key_down(cx.listener(Self::key_down))
            .on_mouse_move(cx.listener(Self::mouse_moved))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::mouse_down))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::mouse_up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::mouse_up))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, _, window, cx| {
                    if this.toolbar_order.dismiss() {
                        cx.notify();
                    } else {
                        this.action(Action::Close, window, cx);
                    }
                }),
            )
            .when_some(self.capture.image.texture(), |layer, texture| {
                let frame = viewport.bounds(self.capture.image.bounds());
                layer.child(texture_layer(frame, texture))
            })
    }

    fn selection_layer(
        &self,
        mut view: Div,
        crop: Rect,
        bounds: Bounds<f32>,
        viewport: &Viewport,
    ) -> Div {
        let size = bounds.size;
        for (rect, texture) in self.preview.layers() {
            view = view.child(texture_layer(viewport.bounds(rect), texture.clone()));
        }
        view = shade_outside(view, bounds, viewport.size).child(
            area(bounds.left(), bounds.top(), size.width, size.height)
                .border_1()
                .border_color(rgb(EDGE)),
        );
        if let Some(reader) = &self.reader {
            for rect in &reader.highlights {
                let line = viewport.bounds(*rect);
                view = view.child(
                    area(line.left(), line.top(), line.size.width, line.size.height)
                        .bg(rgba(0x318CFF66)),
                );
            }
            return view;
        }
        if self.crop.is_some() && self.draft.is_none() {
            for (_, handle) in selection::handles(crop) {
                let center = viewport.position(handle);
                view = view.child(
                    area(
                        center.x - HANDLE_SIDE / 2.,
                        center.y - HANDLE_SIDE / 2.,
                        HANDLE_SIDE,
                        HANDLE_SIDE,
                    )
                    .bg(rgb(WHITE))
                    .rounded(px(2.))
                    .border_1()
                    .border_color(rgb(ACCENT)),
                );
            }
        }
        if let Some(index) = self.selected_mark
            && let Some(mark) = self.selected()
            && self.pending_text.is_none()
        {
            // Round blue grips identify individual objects. The square white
            // handles on the selection still belong to the screenshot.
            if mark.tool != Tool::Arrow
                && let Some(rect) =
                    annotations::bounds(mark, self.preview.text_bounds(index, mark, crop))
            {
                let frame = viewport.bounds(rect);
                let pad = match mark.tool {
                    Tool::Rectangle | Tool::Brush => 2. + mark.width / viewport.scale[0] / 2.,
                    _ => 2.,
                };
                view = view.child(
                    area(
                        frame.left() - pad,
                        frame.top() - pad,
                        frame.size.width + pad * 2.,
                        frame.size.height + pad * 2.,
                    )
                    .border_1()
                    .border_color(rgb(ACCENT))
                    .rounded(px(2.)),
                );
            }
            for (_, pos) in annotations::grips(mark) {
                let center = viewport.position(pos);
                view = view.child(
                    area(center.x - 4.5, center.y - 4.5, 9., 9.)
                        .rounded_full()
                        .bg(rgb(ACCENT))
                        .border_1()
                        .border_color(rgb(WHITE)),
                );
            }
        }
        view.child(dimensions(crop, bounds, viewport))
    }
}

impl Editor {
    // Wait for GPUI to release the render borrow. Closing this particular
    // window discards the callback, even if a new editor is already open.
    pub(super) fn preview_error(window: &Window, cx: &mut gpui::App) {
        window.defer(cx, |window, cx| {
            if let Some(editor) = window.root::<Editor>().flatten() {
                editor.update(cx, |view, cx| {
                    view.preview_failed = true;
                    cx.notify();
                });
            }
        });
    }

    // Keep committed edits. Never present a missing texture as a redaction.
    fn retry_screen(&self, cx: &Context<Self>) -> Div {
        div()
            .size_full()
            .bg(rgb(0x28292c))
            .track_focus(&self.focus)
            .child(prompt("预览失败。单击重试，或按 Esc 退出截图。"))
            .on_key_down(cx.listener(|view, event: &gpui::KeyDownEvent, window, _| {
                if event.keystroke.key == "escape" && !event.is_held && view.can_close_window() {
                    window.remove_window();
                }
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|view, _, window, cx| {
                    if !view.can_close_window() {
                        return;
                    }
                    view.preview_failed = false;
                    view.draft = None;
                    view.cancel_mark_selection();
                    if view.drag.take().is_some() {
                        view.crop = Some(view.last_valid_crop);
                    }
                    view.needs_preview = true;
                    view.focus.focus(window, cx);
                    cx.notify();
                }),
            )
    }
}

impl Render for Editor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.preview_failed {
            return self.retry_screen(cx);
        }
        let viewport = self.viewport(window);
        self.refresh_preview(
            window,
            viewport.preview_layout(window.scale_factor(), self.review.is_some()),
        );
        let screen = self.screen_layer(window, &viewport, cx);
        if self.mode == StartMode::Color {
            // The picker must show original colors without selection tint.
            return screen
                .child(self.magnifier(&viewport))
                .when(!self.notice.is_empty(), |view| {
                    view.child(prompt(&self.notice))
                });
        }

        let crop = self.selection_or_target();
        let bounds = viewport.bounds(crop);
        let choosing = self.crop.is_none() || self.drag.is_some();
        let mut view = self.selection_layer(screen, crop, bounds, &viewport);
        if self.state == EditorState::Ready {
            let mut occupied = None;
            if !choosing && self.draft.is_none() {
                let (toolbar, frame) = self.toolbar(bounds, &viewport, window, cx);
                view = view.child(toolbar);
                occupied = Some(frame);
            }
            if !self.capture.is_file() || self.reader.is_some() {
                view = view.child(self.shortcut_strip(viewport.size, occupied));
            }
        }
        if !self.notice.is_empty() {
            view = view.child(prompt(&self.notice));
        }
        if choosing
            && self.state == EditorState::Ready
            && selection::contains(self.capture.image.bounds(), self.pointer)
        {
            view = view.child(self.magnifier(&viewport));
        }
        view
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tall_and_wide_files_preserve_aspect_and_pointer_coordinates() {
        for pixels in [[500, 5000], [5000, 500]] {
            let screen = Viewport::new(size(600., 400.), pixels, true);
            let center = [pixels[0] / 2, pixels[1] / 2];
            assert_eq!(screen.position(center), point(300., 200.));
            assert_eq!(
                screen.image_point(point(300., 200.)).map(f32::round),
                point(center[0] as f32, center[1] as f32)
            );
            assert!(!screen.inside_canvas(point(4., 4.), 6., pixels));
            assert_eq!(screen.scale[0], screen.scale[1]);
        }
    }

    #[test]
    fn long_image_review_maps_the_last_row_and_clamps_overscroll() {
        let screen = size(1120., 700.);
        for pixels in [[64, 16000], [1764, 9468], [3000, 4900]] {
            let overview = Viewport::long_image(screen, pixels, Review::Overview, 2.);
            let end = Viewport::long_image(screen, pixels, Review::Detail(f32::MAX), 2.);
            assert!(end.scale[0] < overview.scale[0] && end.scroll_range > 0.);
            assert_eq!(end.scale[0], end.scale[1]);
            let last = [pixels[0] - 1, pixels[1] - 1];
            let p = end.position(last);
            assert!(p.y < 637. && p.y > 635.);
            assert!(end.inside_canvas(p, 0., pixels));
            assert!(!end.inside_canvas(point(p.x, 643.), 6., pixels));
            assert_eq!(
                end.image_point(p).map(|n| n.round() as u32),
                point(last[0], last[1])
            );
        }
    }

    #[test]
    fn independent_patches_require_an_aligned_pixel_grid() {
        let native = Viewport::new(size(800., 600.), [1600, 1200], false);
        assert!(native.preview_layout(2., false) == Layout::Split);
        let fractional = Viewport::new(size(800., 600.), [1200, 900], false);
        assert!(fractional.preview_layout(2., false) == Layout::Full);
        assert!(fractional.preview_layout(2., true) == Layout::Combined);
        let centered = Viewport::new(size(800., 600.), [1599, 1200], true);
        assert!(centered.preview_layout(2., false) == Layout::Full);
    }

    #[test]
    fn fractional_scrolling_keeps_native_detail_patches_aligned() {
        for offset in [0., 0.25, 0.5, 1.25] {
            let view =
                Viewport::long_image(size(800., 600.), [801, 5000], Review::Detail(offset), 2.);
            assert!(view.preview_layout(2., true) == Layout::Split);
            assert!((view.origin.y - (64. - offset)).abs() <= 0.25);
            let target = [120, 560];
            assert_eq!(view.image_point(view.position(target)), point(120., 560.));
        }
    }

    #[test]
    fn overlays_convert_each_axis_independently() {
        let viewport = Viewport::new(size(500., 480.), [1000, 720], false);
        let bounds = viewport.bounds([10, 21, 210, 150]);
        assert_eq!(bounds.origin, point(5., 14.));
        assert_eq!(bounds.size, size(105., 100.));
        assert_eq!(viewport.position([220, 171]), bounds.bottom_right());
    }
}
