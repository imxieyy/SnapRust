//! Text selection over a frozen screenshot. OCR first returns geometry,
//! never a transcript. Only the highlighted strips go to the recognizer.
use super::{Editor, reading};
use crate::{
    capture::Picture,
    events::{Recognition, RecognitionKind, SessionId},
    frame::FrozenFrame,
    paint::Rect,
    platform::{self, keys::primary_label},
    selection::{self, Pos},
};
use gpui::Context;
use image::{Rgba, RgbaImage};
use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
};

// Editor sessions count up from one. Use the upper half of the token space
// for individual drags, so reselecting or leaving OCR invalidates old replies.
fn request_id() -> SessionId {
    static NEXT: AtomicU64 = AtomicU64::new(1 << 63);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

pub(super) struct Reader {
    crop: Rect,
    // If the crop has annotations, use the same composited pixels for
    // detection, hit testing and recognition. Never re-tile mosaic per line.
    composite: Option<Picture>,
    // The initial request locates text for the entire crop. Once layout is
    // available, each request belongs to a single completed selection.
    pending_request: Option<SessionId>,
    layout: Option<reading::Layout>,
    anchor: Option<Pos>,
    pub(super) dragging: bool,
    pub(super) highlights: Vec<Rect>,
    text: Option<String>,
    pending_copy_version: Option<i64>,
}

const HINT: &str = concat!(
    "拖选文字 · ",
    primary_label!("C"),
    " 复制 · ",
    primary_label!("A"),
    " 全选 · Esc 返回"
);

impl Reader {
    fn new(crop: Rect, layout_request: SessionId) -> Self {
        Self {
            crop,
            composite: None,
            pending_request: Some(layout_request),
            layout: None,
            anchor: None,
            dragging: false,
            highlights: Vec::new(),
            text: None,
            pending_copy_version: None,
        }
    }

    // Leaving selection mode invalidates all drag replies. Only the pixels
    // for this exact crop can be transferred to a full-text request.
    fn into_composite(self, crop: Rect) -> Option<Picture> {
        if self.crop == crop {
            self.composite
        } else {
            None
        }
    }

    fn begin_drag(&mut self, anchor: Pos, image: &FrozenFrame) {
        // A new drag supersedes the previous selection, but it still needs
        // the original layout request while text positions are pending.
        if self.layout.is_some() {
            self.pending_request = None;
        }
        self.anchor = Some(anchor);
        self.dragging = true;
        self.pending_copy_version = None;
        self.text = None;
        self.highlights.clear();
        self.update_highlights(anchor, image);
    }

    fn pixel(&self, image: &FrozenFrame, x: u32, y: u32) -> Rgba<u8> {
        if let Some(marked) = &self.composite {
            marked[(x - self.crop[0], y - self.crop[1])]
        } else {
            image.get_pixel(x, y)
        }
    }

    fn update_highlights(&mut self, end: Pos, image: &FrozenFrame) {
        let (Some(start), Some(layout)) = (self.anchor, &self.layout) else {
            return;
        };
        layout.select_into(start, end, &mut self.highlights);
        if self.highlights.is_empty()
            && let Some(line) =
                reading::missed_line(|x, y| self.pixel(image, x, y).0, self.crop, start, end)
        {
            self.highlights.push(line);
        }
    }

    fn accept_reply(&mut self, token: SessionId) -> bool {
        if self.pending_request != Some(token) {
            return false;
        }
        self.pending_request = None;
        true
    }

    fn set_layout(&mut self, parts: &mut [Rect], end: Pos, image: &FrozenFrame) {
        // Layout uses crop-local boxes. The drag uses screenshot pixels.
        for rect in parts.iter_mut() {
            rect[0] += self.crop[0];
            rect[1] += self.crop[1];
        }
        self.layout = Some(reading::Layout::new(self.crop, parts));
        self.update_highlights(end, image);
    }

    fn finish_text_request(&mut self, text: String) -> &'static str {
        self.text = Some(text);
        match self.pending_copy_version.take() {
            None => concat!(primary_label!("C"), " 复制所选文字 · Esc 返回"),
            Some(version) if version != platform::clipboard_version() => {
                concat!("剪贴板已变化，请再次按 ", primary_label!("C"))
            }
            Some(version) => self.copy_at(version),
        }
    }

    fn copy(&mut self) -> &'static str {
        self.copy_at(platform::clipboard_version())
    }

    fn copy_at(&mut self, version: i64) -> &'static str {
        if let Some(text) = &self.text {
            if platform::copy_text_at(text, version) {
                "已复制所选文字"
            } else {
                "剪贴板写入失败，请重试"
            }
        } else if self.anchor.is_some() && self.pending_request.is_some() {
            self.pending_copy_version = Some(version);
            "识别完成后将复制所选文字"
        } else {
            HINT
        }
    }
}

impl Editor {
    // Geometry detection and full OCR must see the same redactions. End the
    // previous drag before dispatch, even when reading the original frame.
    fn take_recognition_composite(&mut self, crop: Rect) -> Option<Picture> {
        let reader = self.reader.take();
        if self.annotations.marks().is_empty() {
            return None;
        }
        reader
            .and_then(|reader| reader.into_composite(crop))
            .or_else(|| Some(self.flattened(crop)))
    }

    // Only layout detection needs to retain the composite for later drags.
    pub(super) fn recognize_crop(
        &mut self,
        crop: Rect,
        kind: RecognitionKind,
        token: SessionId,
    ) -> Option<Picture> {
        let composite = self.take_recognition_composite(crop);
        if let Some(marked) = &composite {
            platform::recognize(marked, kind, token);
        } else {
            platform::recognize_region(&self.capture.image, crop, kind, token);
        }
        composite
    }

    pub(super) fn begin_reading(&mut self) {
        let crop = self.selection_or_target();
        self.crop = Some(crop);
        let token = request_id();
        let mut reader = Reader::new(crop, token);
        self.notice = HINT.into();
        reader.composite = self.recognize_crop(crop, RecognitionKind::Layout, token);
        self.reader = Some(reader);
    }

    pub(super) fn begin_text_drag(&mut self) {
        let Some(reader) = &mut self.reader else {
            return;
        };
        if !selection::contains(reader.crop, self.pointer) {
            self.reader = None;
            self.notice.clear();
            return;
        }
        reader.begin_drag(self.pointer, &self.capture.image);
        self.notice.clear();
    }

    pub(super) fn move_text_drag(&mut self, end: Pos, cx: &mut Context<Self>) {
        if let Some(reader) = &mut self.reader
            && reader.dragging
            && self.pointer != end
        {
            self.pointer = end;
            reader.update_highlights(end, &self.capture.image);
            cx.notify();
        }
    }

    pub(super) fn end_text_drag(&mut self, end: Pos, cx: &mut Context<Self>) {
        if let Some(reader) = &mut self.reader
            && reader.dragging
        {
            self.pointer = end;
            reader.dragging = false;
            reader.update_highlights(end, &self.capture.image);
            self.read_highlights();
            cx.notify();
        }
    }

    pub(super) fn copy_reading(&mut self) {
        if let Some(reader) = &mut self.reader {
            self.notice = reader.copy().into();
        }
    }

    pub(crate) fn select_all_text(&mut self, window: &gpui::Window, cx: &mut Context<Self>) {
        self.notice.clear();
        self.recognize(RecognitionKind::Text, window, cx);
    }

    // Exercise the same selection code with a line located by Vision on the
    // real screenshot. No events are posted to other applications.
    #[cfg(target_os = "macos")]
    pub(super) fn measure_text_line(&mut self, cx: &mut Context<Self>) -> Option<Rect> {
        let line = self.reader.as_ref()?.layout.as_ref()?.first_line()?;
        let [x, y, w, h] = line;
        self.pointer = [x, y + h / 2];
        self.begin_text_drag();
        self.end_text_drag([x + w, y + h / 2], cx);
        Some(line)
    }

    fn read_highlights(&mut self) {
        let Some(reader) = &mut self.reader else {
            return;
        };
        if reader.highlights.is_empty() {
            self.notice = if reader.layout.is_none() {
                "正在定位文字…"
            } else {
                concat!(
                    "没有选中文字，请重新拖选，或按 ",
                    primary_label!("A"),
                    " 识别整个选区"
                )
            }
            .into();
            return;
        }
        let token = request_id();
        reader.pending_request = Some(token);
        self.notice = "正在识别所选文字…".into();
        let image = selected_image(&reader.highlights, |x, y| {
            reader.pixel(&self.capture.image, x, y)
        });
        platform::recognize(&Arc::new(image), RecognitionKind::Text, token);
    }

    pub(super) fn reading_reply(
        &mut self,
        token: SessionId,
        result: Result<Recognition, String>,
        cx: &mut Context<Self>,
    ) {
        let Some(reader) = &mut self.reader else {
            return;
        };
        if !reader.accept_reply(token) {
            return;
        }
        match result {
            Ok(Recognition::Layout(mut parts)) => {
                reader.set_layout(&mut parts, self.pointer, &self.capture.image);
                // Mouse-up can arrive before the layout. In that case the
                // selection is ready now and no further drag event is due.
                if reader.anchor.is_some() && !reader.dragging {
                    self.read_highlights();
                }
            }
            Ok(Recognition::Text(text)) => {
                self.notice = reader.finish_text_request(text).into();
            }
            Err(message) => {
                reader
                    .layout
                    .get_or_insert_with(|| reading::Layout::new(reader.crop, &[]));
                reader.pending_copy_version = None;
                self.notice = message;
            }
            _ => return,
        }
        cx.notify();
    }
}

// Copy just the selected strips into one small image with a neutral margin.
// The gaps between lines must not expose text outside the user's selection.
fn selected_image(strips: &[Rect], pixel: impl Fn(u32, u32) -> Rgba<u8>) -> RgbaImage {
    let left = strips.iter().map(|r| r[0]).min().unwrap();
    let top = strips.iter().map(|r| r[1]).min().unwrap();
    let right = strips.iter().map(|r| r[0] + r[2]).max().unwrap();
    let bottom = strips.iter().map(|r| r[1] + r[3]).max().unwrap();
    let margin = 6;
    let mut result = RgbaImage::from_pixel(
        right - left + 2 * margin,
        bottom - top + 2 * margin,
        Rgba([255; 4]),
    );
    for &[x, y, w, h] in strips {
        for row in y..y + h {
            for col in x..x + w {
                result[(col - left + margin, row - top + margin)] = pixel(col, row);
            }
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(windows)]
    impl Editor {
        // Run inside the synthetic native editor test, without dispatching
        // OCR or touching the system clipboard.
        pub(crate) fn check_reader_redaction(&mut self, cx: &mut Context<Self>) {
            let crop = self.crop.unwrap();
            assert!(self.take_recognition_composite(crop).is_none());
            let old = request_id();
            self.reader = Some(Reader::new(crop, old));
            self.ocr.remember(crop, "old");
            self.sample_cover([8, 8, 32, 24]);
            assert!(self.reader.is_none() && self.ocr.get(crop).is_none());

            let mut reader = Reader::new(crop, request_id());
            let marked = self.take_recognition_composite(crop).unwrap();
            assert_eq!(marked[(12, 12)].0, [20, 25, 38, 255]);
            reader.composite = Some(marked.clone());
            self.reader = Some(reader);
            self.reading_reply(old, Ok(Recognition::Text("late".into())), cx);
            assert!(self.reader.as_ref().unwrap().text.is_none());
            let selected = self.take_recognition_composite(crop).unwrap();
            assert!(Arc::ptr_eq(&selected, &marked));
            assert!(self.reader.is_none());
        }
    }

    #[test]
    fn only_selected_strips_reach_vision() {
        let result = selected_image(&[[15, 2, 20, 4], [5, 10, 15, 4]], |_, _| {
            Rgba([11, 22, 33, 255])
        });
        assert_eq!(result.dimensions(), (42, 24));
        assert_eq!(result.get_pixel(6, 6).0, [255; 4]);
        assert_eq!(result.get_pixel(16, 6).0, [11, 22, 33, 255]);
        assert_eq!(result.get_pixel(16, 11).0, [255; 4]);
        assert_eq!(result.get_pixel(6, 14).0, [11, 22, 33, 255]);
        assert_eq!(result.get_pixel(35, 14).0, [255; 4]);
    }

    #[test]
    fn selected_pixels_keep_the_original_redaction_grid() {
        let source = RgbaImage::from_pixel(12, 8, Rgba([210, 11, 72, 255])).into();
        let mut reader = Reader::new([3, 2, 8, 5], request_id());
        reader.composite = Some(Arc::new(RgbaImage::from_pixel(
            8,
            5,
            Rgba([20, 25, 38, 255]),
        )));
        let output = selected_image(&[[8, 4, 2, 2]], |x, y| reader.pixel(&source, x, y));
        assert_eq!(output[(6, 6)].0, [20, 25, 38, 255]);
    }

    #[test]
    fn select_all_reuses_only_the_original_annotated_crop() {
        let crop = [3, 2, 8, 5];
        let marked = Arc::new(RgbaImage::new(8, 5));
        let reader = || {
            let mut reader = Reader::new(crop, request_id());
            reader.composite = Some(marked.clone());
            reader
        };
        assert!(Arc::ptr_eq(
            &reader().into_composite(crop).unwrap(),
            &marked
        ));
        assert!(reader().into_composite([4, 2, 8, 5]).is_none());
        assert!(reader().into_composite([3, 2, 7, 5]).is_none());
        assert!(
            Reader::new(crop, request_id())
                .into_composite(crop)
                .is_none()
        );
    }

    #[test]
    fn request_ids_are_unique_and_separate_from_editor_sessions() {
        let id = request_id();
        assert_ne!(id, request_id());
        assert!(id >= 1 << 63);
    }

    #[test]
    fn delayed_layout_uses_the_latest_drag_in_screenshot_coordinates() {
        let image = RgbaImage::new(90, 60).into();
        let layout_request = request_id();
        let mut reader = Reader::new([20, 10, 60, 35], layout_request);
        reader.begin_drag([25, 12], &image);
        reader.pending_copy_version = Some(7);
        reader.begin_drag([34, 23], &image);
        reader.dragging = false;

        assert_eq!(reader.pending_copy_version, None);
        assert!(reader.accept_reply(layout_request));
        reader.set_layout(&mut [[10, 8, 30, 10]], [53, 23], &image);
        assert_eq!(reader.highlights, [[34, 18, 19, 10]]);
        assert!(!reader.accept_reply(layout_request));
    }

    #[test]
    fn new_drag_cancels_recognition_and_pending_copy_but_keeps_layout() {
        let image = RgbaImage::new(90, 60).into();
        let layout_request = request_id();
        let mut reader = Reader::new([20, 10, 60, 35], layout_request);
        assert!(reader.accept_reply(layout_request));
        reader.set_layout(&mut [[10, 8, 30, 10]], [34, 23], &image);
        reader.begin_drag([34, 23], &image);
        assert!(!reader.highlights.is_empty());
        let previous = request_id();
        reader.pending_request = Some(previous);
        reader.pending_copy_version = Some(7);

        reader.begin_drag([26, 11], &image);
        assert!(reader.highlights.is_empty());
        assert_eq!(reader.pending_request, None);
        assert_eq!(reader.pending_copy_version, None);
        reader.update_highlights([53, 23], &image);
        assert_eq!(reader.highlights, [[30, 18, 23, 10]]);

        let current = request_id();
        reader.pending_request = Some(current);
        assert!(!reader.accept_reply(previous));
        assert!(reader.accept_reply(current));
        assert!(!reader.accept_reply(current));
    }
}
