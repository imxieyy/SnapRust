//! One editor owns a frozen display and a single selection. StartMode
//! describes what to do with the first selection, Action describes each
//! subsequent operation. Only the view layer deals with toolbar layout.
mod actions;
pub(crate) mod bindings;
#[cfg(target_os = "macos")]
mod display;
mod effects;
#[cfg(all(test, windows, feature = "visual-test", debug_assertions))]
mod interaction_tests;
mod keyboard;
#[cfg(target_os = "macos")]
pub(crate) mod measure;
mod objects;
mod pointer;
mod preview;
mod reader;
mod scroll;
mod text;
mod view;
#[cfg(all(feature = "visual-test", target_os = "macos"))]
mod visual_checks;

use crate::{
    capture::{Capture, Picture},
    events::SessionId,
    paint::{self, Mark, Rect, Tool},
    platform,
    selection::{self, Drag, Pos},
};
use gpui::{Context, FocusHandle, Window};
use snaprust_core::actions::Action;
pub use snaprust_core::actions::StartMode;
use snaprust_core::{
    annotations::{Annotations, MarkDrag},
    ocr::OcrCache,
    reading,
};
use std::sync::Arc;

// Cover fills are independent from the shared pen, shape and text color.
const DEFAULT_COVER_COLOR: u32 = 0x141926;

#[derive(Clone, Copy, PartialEq)]
enum EditorState {
    Ready,
    #[cfg(target_os = "macos")]
    Presenting(Action),
    Recapturing,
    Scrolling,
    Dialog,
    Recognizing,
    Copying,
    Export,
}

pub struct Editor {
    session: SessionId,
    // Dialogs belong to this window. Workers need a new token after Esc
    // because their old reply may arrive during a retry in the same window.
    work_id: SessionId,
    mode: StartMode,
    capture: Capture,
    scroll_task: Option<gpui::Task<()>>,
    review: Option<view::Review>,

    // The crop and all marks remain in source pixels. Preview images are disposable.
    preview: preview::Preview,
    needs_preview: bool,
    preview_failed: bool,
    ocr: OcrCache,
    reader: Option<reader::Reader>,
    recognition_hint: Option<gpui::Task<()>>,
    focus: FocusHandle,
    pointer: Pos,
    crop: Option<Rect>,
    // The last confirmed crop may be smaller than the stored image. Never
    // widen it on failure and expose pixels the user already cropped out.
    last_valid_crop: Rect,
    drag: Option<Drag>,

    // Strokes and inline text count as undo steps only after confirmation.
    tool: Tool,
    color: u32,
    cover_color: u32,
    width: f32,
    annotations: Annotations,
    selected_mark: Option<usize>,
    mark_drag: Option<MarkDrag>,
    draft: Option<Mark>,
    pending_text: Option<text::TextDraft>,

    state: EditorState,
    notice: String,
    more: bool,
    tooltip: Option<Action>,
    toolbar_order: crate::ui::toolbar::Order,
}

fn pixel_hex([r, g, b]: [u8; 3]) -> String {
    format!("#{r:02X}{g:02X}{b:02X}")
}

impl Editor {
    pub fn new(
        mut capture: Capture,
        session: SessionId,
        mode: StartMode,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle();
        focus.focus(window, cx);

        Self::mount_capture(&mut capture, window);

        let bounds = capture.image.bounds();
        let mut this = Self {
            session,
            work_id: session,
            mode: StartMode::Select,
            capture,
            scroll_task: None,
            review: None,

            preview: preview::Preview::default(),
            needs_preview: false,
            preview_failed: false,
            ocr: OcrCache::default(),
            reader: None,
            recognition_hint: None,
            focus,
            pointer: [0, 0],
            crop: None,
            last_valid_crop: bounds,
            drag: None,
            tool: Tool::Select,
            color: 0xff5147,
            cover_color: DEFAULT_COVER_COLOR,
            width: 3.,
            annotations: Annotations::default(),
            selected_mark: None,
            mark_drag: None,
            draft: None,
            pending_text: None,
            state: EditorState::Ready,
            notice: String::new(),
            more: false,
            tooltip: None,
            toolbar_order: crate::ui::toolbar::Order::selection(),
        };
        // The first pointer position is a selection boundary. The live
        // picker starts addressing individual pixels on its first event.
        this.pointer = this.position(window.mouse_position(), window);
        (this.mode, this.crop) = mode.initial(bounds);
        this
    }

    // AppKit orders the overlay asynchronously. Do not expose tools or
    // accept gestures while a one-shot action is waiting for its owner.
    #[cfg(target_os = "macos")]
    pub(crate) fn await_presentation(&mut self, action: Option<Action>) {
        if let Some(action) = action {
            self.state = EditorState::Presenting(action);
        }
    }

    pub(crate) fn reload_toolbar(&mut self) -> bool {
        if !self.toolbar_order.reload() {
            return false;
        }
        self.toolbar_order.dismiss();
        self.more = false;
        self.tooltip = None;
        true
    }

    fn mount_capture(capture: &mut Capture, window: &Window) {
        if let Some(mount) = platform::SERVICES.mount {
            mount(capture, window);
        }
    }

    fn size(&self) -> Pos {
        self.capture.screen_pixels
    }

    pub(crate) fn can_close_window(&self) -> bool {
        !matches!(
            self.state,
            EditorState::Dialog
                | EditorState::Export
                | EditorState::Copying
                | EditorState::Scrolling
        )
    }

    #[cfg(all(test, windows))]
    pub(crate) fn finish_with_pin(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.action(Action::Pin, window, cx);
    }

    #[cfg(all(test, windows))]
    pub(crate) fn live_crop(&mut self, crop: Rect, cx: &mut Context<Self>) -> bool {
        if !self.can_edit() || self.capture.image.local_rect(crop).is_none() {
            return false;
        }
        self.crop = Some(crop);
        self.finish_crop_change();
        cx.notify();
        true
    }

    #[cfg(all(test, windows))]
    pub(crate) fn test_composite(&self, expected_text: &str) -> Picture {
        assert!(self.pending_text.is_none());
        assert_eq!(self.annotations.marks().len(), 1);
        assert!(
            self.annotations.marks()[0].text == expected_text,
            "unexpected committed annotation"
        );
        self.flattened(self.crop.unwrap())
    }

    fn scale(&self, window: &Window) -> [f32; 2] {
        self.viewport(window).scale
    }

    fn fitted_image(&self) -> bool {
        self.review.is_some() || self.capture.is_file()
    }

    fn full(&self) -> Rect {
        self.capture.full()
    }

    fn target(&self) -> Rect {
        self.capture
            .windows
            .iter()
            .copied()
            .find(|r| selection::contains(*r, self.pointer))
            .map(|r| selection::fit(r, self.size()))
            .unwrap_or_else(|| self.capture.image.bounds())
    }

    // Until a selection is fixed, the toolbar acts on the window under
    // the pointer. Use the same source-pixel bounds for preview and output.
    fn selection_or_target(&self) -> Rect {
        self.crop.unwrap_or_else(|| self.target())
    }

    fn color_at_pointer(&self) -> String {
        pixel_hex(self.preview.rgb(&self.capture.image, self.pointer))
    }

    fn confirm_selection(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.tool = Tool::Select;
        self.finish_crop_change();
        if let Some(action) = self.mode.take_selection() {
            self.action(action, window, cx);
        } else {
            cx.notify();
        }
    }

    // Moving a handle inside the frozen pixels is just a crop. Only a
    // confirmed move beyond them needs another one-shot region capture.
    fn finish_crop_change(&mut self) {
        self.selected_mark = None;
        self.invalidate_selection();
        let Some(crop) = self.crop else { return };
        if self.capture.image.local_rect(crop).is_some() {
            self.last_valid_crop = crop;
            return;
        }
        // A local image has no corresponding live desktop, including a
        // screenshot rescued after its original display disappeared.
        if self.fitted_image() {
            self.crop = Some(self.last_valid_crop);
            return;
        }
        self.state = EditorState::Recapturing;
        platform::recapture(self.work_id, self.capture.display, self.size(), crop);
    }

    #[cfg(windows)]
    pub(crate) fn recapture_owner(&self, request: SessionId) -> Option<SessionId> {
        (self.state == EditorState::Recapturing && self.work_id == request).then_some(self.session)
    }

    // Both the preview and OCR describe the current selection's pixels.
    // A crop, edit or undo invalidates them together, before the next frame.
    fn invalidate_selection(&mut self) {
        self.reader = None;
        self.ocr.clear();
        self.needs_preview = true;
    }

    // Pointer events may outnumber frames considerably on a trackpad.
    // Prepare the changed patches once per displayed frame.
    fn refresh_preview(&mut self, window: &mut Window, layout: preview::Layout) {
        if !std::mem::take(&mut self.needs_preview) && self.preview.layout == layout {
            return;
        }
        let retire = |texture| {
            let _ = window.drop_image(texture);
        };
        let Some(crop) = self
            .crop
            .filter(|&crop| self.capture.image.local_rect(crop).is_some())
        else {
            self.preview.clear(retire);
            return;
        };
        // Only the native text field should display the label being edited.
        let hidden = self.pending_text.as_ref().and_then(|draft| draft.target);
        let marks = self
            .annotations
            .marks()
            .iter()
            .enumerate()
            .filter_map(|(index, mark)| (Some(index) != hidden).then_some(mark))
            .chain(&self.draft);
        self.preview
            .update(&self.capture.image, crop, marks, layout, retire);
    }

    fn flattened(&self, crop: Rect) -> Picture {
        debug_assert!(self.capture.image.local_rect(crop).is_some());
        Arc::new(paint::render(
            &self.capture.image,
            crop,
            self.annotations.marks(),
        ))
    }

    fn can_edit(&self) -> bool {
        self.state == EditorState::Ready
            && !self.preview_failed
            && self.drag.is_none()
            && self.mark_drag.is_none()
            && self.draft.is_none()
            && self.pending_text.is_none()
    }
}

#[cfg(any(all(windows, test), all(target_os = "macos", feature = "visual-test")))]
impl Editor {
    // Apply the same opaque cover as a manual gesture to a test fixture.
    fn sample_cover(&mut self, [u, v, w, h]: Rect) {
        let [x, y, ..] = self.crop.unwrap();
        let left = (x + u) as f32;
        let top = (y + v) as f32;
        let [_, r, g, b] = self.cover_color.to_be_bytes();
        self.annotations.commit(vec![Mark {
            tool: Tool::Cover,
            points: vec![[left, top], [left + w as f32, top + h as f32]],
            color: [r, g, b],
            width: 1.,
            text: String::new(),
        }]);
        self.invalidate_selection();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn color_picker_samples_rgb_without_starting_an_image_action() {
        let mut mode = StartMode::Color;
        assert_eq!(mode.take_selection(), None);
        let image =
            image::RgbaImage::from_fn(3, 2, |x, y| image::Rgba([x as u8, 159, y as u8, 255]));
        let image = image.into();
        let preview = preview::Preview::default();
        assert_eq!(pixel_hex(preview.rgb(&image, [1, 0])), "#019F00");
        assert_eq!(pixel_hex(preview.rgb(&image, [3, 2])), "#029F01");
    }
}
