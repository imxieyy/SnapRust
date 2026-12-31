//! Assertions that need access to the editor's private state. Compiled
//! only by the offscreen regression runner.
use super::*;
use crate::events::EditorReply;

impl Editor {
    pub fn check_cancelled_work(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let original = self.crop.unwrap();
        let escape = gpui::KeyDownEvent {
            keystroke: gpui::Keystroke::parse("escape").unwrap(),
            is_held: false,
            prefer_character_input: false,
        };
        for (state, stale) in [
            (EditorState::Recapturing, EditorReply::Recaptured(None)),
            (
                EditorState::Recognizing,
                EditorReply::Recognition(Err("stale".into())),
            ),
            (
                EditorState::Copying,
                EditorReply::Exported(Err("stale".into())),
            ),
        ] {
            let old = self.work_id;
            self.state = state;
            if state == EditorState::Recapturing {
                self.crop = Some(self.full());
            }
            self.key_down(&escape, window, cx);
            assert!(self.can_edit() && self.notice.is_empty());
            assert_ne!(old, self.work_id);
            assert_eq!(self.crop, Some(original));
            // The old reply arrives after the user retries the same action.
            self.state = state;
            self.receive(old, stale, window, cx);
            assert!(self.state == state && self.notice.is_empty());
            self.key_down(&escape, window, cx);
            self.check_gesture_state(1);
        }
    }

    pub fn fail_preview(&mut self, window: &Window, cx: &mut Context<Self>) {
        self.state = EditorState::Export;
        Self::preview_error(window, cx);
    }

    pub fn finish_pending_export(&mut self) {
        assert!(self.preview_failed && !self.can_close_window());
        self.state = EditorState::Ready;
    }

    pub fn check_preview_retry(&self, failed: bool) {
        assert_eq!(self.preview_failed, failed);
        assert_eq!(self.can_edit(), !failed);
        let crop = self.crop.unwrap();
        assert!(!self.can_share_pin(crop));
        assert_eq!(self.flattened(crop)[(435, 595)].0, [20, 25, 38, 255]);
    }

    pub fn check_shortcut_strip_selection(&self) {
        let crop = self.crop.expect("selection under the shortcut strip");
        assert_eq!(crop, [69, 1080, 188, 65]);
        assert_eq!(*self.flattened(crop), self.capture.image.region(crop));
    }

    pub fn check_gesture_state(&mut self, count: usize) {
        assert!(self.can_edit());
        assert_eq!(self.crop, Some([384, 180, 1152, 720]));
        assert_eq!(self.annotations.marks().len(), count);
        if count == 0 {
            assert!(!self.annotations.can_undo());
            self.capture.practice = false;
            self.capture.display = 1;
            assert!(self.scroll_unavailable().is_none());
            self.capture.display = 0;
            self.capture.practice = true;
        } else {
            self.pointer = [680, 540];
            assert_eq!(self.color_at_pointer(), "#141926");
            assert_eq!(
                self.flattened(self.crop.unwrap())[(296, 360)].0,
                [20, 25, 38, 255]
            );
        }
    }

    pub fn check_empty_draft(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        assert!(self.pending_text.is_some());
        for action in [Action::Undo, Action::Redo] {
            assert!(!self.history_available(window, action == Action::Redo));
            self.action(action, window, cx);
        }
        assert!(self.pending_text.is_some());
        assert_eq!(self.annotations.marks()[0].tool, Tool::Cover);
    }

    pub fn check_display_recovery(
        &mut self,
        crop: Rect,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let original = self.flattened(crop);
        self.sample_cover([70, 50, 120, 50]);
        let smaller = [crop[0] + 35, crop[1] + 25, 600, 400];
        self.crop = Some(smaller);
        self.finish_crop_change();
        let expected = self.flattened(smaller);
        // A replacement request is in flight when the old display disappears.
        self.state = EditorState::Recapturing;
        self.crop = Some(self.full());
        self.detach_display(window);
        self.receive(self.session, EditorReply::Recaptured(None), window, cx);
        assert!(self.can_edit() && self.capture.is_file() && self.scroll_unavailable().is_some());
        assert_eq!(self.crop, Some([35, 25, 600, 400]));
        assert_eq!(*self.flattened(self.crop.unwrap()), *expected);
        self.action(Action::Undo, window, cx);
        self.action(Action::All, window, cx);
        assert_eq!(*self.flattened(self.full()), *original);
        self.action(Action::Redo, window, cx);
        assert_eq!(*self.flattened([35, 25, 600, 400]), *expected);
        self.action(Action::Undo, window, cx);
    }

    pub fn check_region(&mut self, crop: Rect, window: &mut Window, cx: &mut Context<Self>) {
        assert_eq!(self.crop, Some(crop));
        assert_ne!(crop, self.full());
        assert!(self.can_edit());
        assert_eq!(self.capture.place(crop), [224., 105., 672., 420.]);
        assert!(self.can_share_pin(crop));
        self.sample_cover([5, 5, 10, 10]);
        assert!(!self.can_share_pin(crop));
        self.action(Action::Undo, window, cx);
        assert!(self.can_share_pin(crop));

        // Only the current window may consume a pending shortcut, once.
        self.await_presentation(Some(Action::Tool(Tool::Rectangle)));
        self.receive(self.session + 1, EditorReply::Presented, window, cx);
        assert!(!self.can_edit() && self.tool == Tool::Select);
        self.receive(self.session, EditorReply::Presented, window, cx);
        assert!(self.can_edit() && self.tool == Tool::Rectangle);
        self.action(Action::Tool(Tool::Select), window, cx);
        self.receive(self.session, EditorReply::Presented, window, cx);
        assert_eq!(self.tool, Tool::Select);
        assert_eq!(self.crop, Some(crop));

        // Shrinking needs no native capture. A later failed expansion must
        // revert to this smaller selection and ignore other sessions.
        let smaller = [425, 211, 950, 600];
        assert!(!self.can_share_pin(smaller));
        self.crop = Some(smaller);
        self.finish_crop_change();
        assert!(self.can_edit());
        self.crop = Some(self.full());
        self.state = EditorState::Recapturing;
        self.receive(self.session + 1, EditorReply::Recaptured(None), window, cx);
        assert!(self.state == EditorState::Recapturing);
        self.receive(self.session, EditorReply::Recaptured(None), window, cx);
        assert!(self.can_edit());
        assert_eq!(self.crop, Some(smaller));
        self.crop = Some(crop);
        self.finish_crop_change();
    }

    pub fn sample(&mut self, selected: bool) {
        self.pointer = [540, 350];
        let crop = self.target();
        assert_eq!(crop, [384, 180, 1152, 720]);
        if selected {
            self.crop = Some(crop);
            self.tool = Tool::Rectangle;
            self.annotations.commit(vec![Mark {
                tool: Tool::Rectangle,
                points: vec![[440., 641.], [628., 717.]],
                color: [255, 81, 71],
                width: 6.,
                text: String::new(),
            }]);
            self.sample_cover([430, 589, 285, 72]);
            let after = self.flattened(crop);
            self.annotations.undo();
            assert_ne!(*self.flattened(crop), *after);
            self.annotations.redo();
            assert_eq!(*self.flattened(crop), *after);
            self.notice.clear();
            self.invalidate_selection();
        }
    }

    pub fn check_start(&self, mode: StartMode) {
        assert!(self.state == EditorState::Ready);
        assert!(self.notice.is_empty());
        assert!(self.drag.is_none() && self.annotations.marks().is_empty());
        if matches!(mode, StartMode::Full | StartMode::Scroll) {
            assert_eq!(self.crop, Some(self.full()));
            assert_eq!(self.mode, StartMode::Select);
        } else {
            assert_eq!(self.crop, None);
            assert_eq!(self.mode, mode);
        }
    }

    pub fn check_scroll_review(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // A sample never starts native capture. A marked live crop also
        // stays intact until the user explicitly undoes the annotation.
        self.action(Action::Scroll, window, cx);
        assert!(self.can_edit() && !self.notice.is_empty());
        self.capture.practice = false;
        self.capture.display = 1;
        self.sample_cover([30, 40, 10, 20]);
        assert!(self.scroll_unavailable().is_some());
        self.action(Action::Undo, window, cx);
        assert!(self.scroll_unavailable().is_none());

        let page = image::RgbaImage::from_fn(720, 3600, |x, y| {
            image::Rgba([x as u8, (y / 64) as u8, y as u8, 255])
        });
        self.install_long_image(page.clone().into(), window);
        self.detach_display(window);
        assert!(self.review.is_some());
        assert!(!self.annotations.can_redo());
        assert!(self.can_share_pin(self.full()));
        self.sample_cover([20, 70, 80, 50]);
        assert!(!self.can_share_pin(self.full()));
        assert_eq!(self.flattened(self.full())[(25, 84)].0, [20, 25, 38, 255]);
        self.action(Action::Undo, window, cx);
        let overview = self.scale(window);
        self.action(Action::Scroll, window, cx);
        assert!(self.scale(window)[1] < overview[1]);
        self.crop = Some([680, 3570, 40, 30]);
        self.finish_crop_change();
        assert!(!self.can_share_pin(self.crop.unwrap()));
        assert!(self.scroll_unavailable().is_none());
        self.action(Action::Scroll, window, cx);
        assert_eq!(self.scale(window), overview);
        assert_eq!(
            *self.flattened(self.crop.unwrap()),
            image::imageops::crop_imm(&page, 680, 3570, 40, 30).to_image()
        );
        self.action(Action::All, window, cx);
        assert_eq!(*self.flattened(self.crop.unwrap()), page);
    }

    pub fn check_annotation_tool(&self) {
        assert_eq!(self.mode, StartMode::Select);
        assert_eq!(self.tool, Tool::Text);
        assert_eq!(self.crop, Some([384, 180, 1152, 720]));
    }

    pub fn check_cover_fill(&self) -> [u8; 3] {
        let [mark] = self.annotations.marks() else {
            panic!("expected one cover")
        };
        assert_eq!(mark.tool, Tool::Cover);
        let [r, g, b] = mark.color;
        // A subcrop within the cover must contain only fully opaque output pixels.
        let image = self.flattened([840, 780, 240, 48]);
        assert_eq!(image.dimensions(), (240, 48));
        assert!(image.pixels().all(|p| p.0 == [r, g, b, 255]));
        mark.color
    }

    pub fn check_cover_defaults(&self, expected: u32) {
        assert_eq!(self.tool, Tool::Cover);
        assert_eq!(self.style_color(), expected);
        assert_eq!(self.color, 0xff5147);
    }

    pub fn check_drawing_style(&self, tool: Tool, color: [u8; 3], width: f32) {
        assert_eq!(self.tool, tool);
        assert_eq!(self.style_color().to_be_bytes()[1..], color);
        assert_eq!(self.width, width);
    }

    pub fn check_text_input(&self) {
        self.check_annotation_tool();
        assert!(self.pending_text.is_some() && !self.can_edit());
        assert!(self.annotations.marks().is_empty());
    }

    pub fn check_text_commit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // The rectangle button was pressed while AppKit still owned the draft.
        assert!(self.can_edit());
        assert_eq!(self.tool, Tool::Rectangle);
        let crop = self.crop.unwrap();
        assert!(self.ocr.get(crop).is_none());
        let marks = self.annotations.marks();
        assert_eq!(marks.len(), 1);
        assert_eq!(marks[0].text, "SnapRust 截图\n第二行");
        assert_eq!(marks[0].color, [0x38, 0x8a, 0xff]);
        assert_eq!(marks[0].width, 8. * self.scale(window)[0]);
        let result = self.flattened(crop);
        self.action(Action::Undo, window, cx);
        assert_ne!(*result, *self.flattened(crop));
        self.action(Action::Redo, window, cx);
        assert_eq!(*result, *self.flattened(crop));
    }

    pub fn check_reopening_text(&self) {
        assert_eq!(self.pending_text.as_ref().unwrap().target, Some(0));
        assert_eq!(self.preview.layers().count(), 0);
    }

    pub fn check_replaced_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        assert!(self.can_edit());
        assert_eq!(self.annotations.marks().len(), 1);
        let updated = self.annotations.marks()[0].clone();
        assert_eq!(updated.text, "修改后的中文\n第二行");
        let crop = self.crop.unwrap();
        let result = self.flattened(crop);
        self.action(Action::Undo, window, cx);
        let original = &self.annotations.marks()[0];
        assert_eq!(original.text, "SnapRust 截图\n第二行");
        assert_eq!(updated.points, original.points);
        assert_eq!(updated.color, original.color);
        assert_ne!(*result, *self.flattened(crop));
        self.action(Action::Redo, window, cx);
        assert_eq!(*result, *self.flattened(crop));
    }

    pub fn cache_before_text(&mut self) {
        self.ocr.remember(self.crop.unwrap(), "original");
    }

    pub fn check_highlights(&self) {
        let reader = self.reader.as_ref().expect("reading mode");
        assert!(
            !reader.highlights.is_empty(),
            "no highlights at {:?}, {}",
            self.pointer,
            self.notice
        );
    }

    pub fn check_reading(&self) {
        assert!(self.reader.is_some() && self.state == EditorState::Ready);
        assert_eq!(self.crop, Some([384, 180, 1152, 720]));
    }

    pub fn cancel_reading_before_layout(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.action(
            Action::Recognize(crate::events::RecognitionKind::Text),
            window,
            cx,
        );
        self.check_reading();
        self.action(Action::Close, window, cx);
        self.check_reading_cancelled();
    }

    pub fn check_reading_cancelled(&self) {
        assert!(self.reader.is_none() && self.notice.is_empty() && self.can_edit());
        assert_eq!(self.crop, Some([384, 180, 1152, 720]));
    }

    pub fn check_recognizing(&self, expected_crop: Rect) {
        assert_eq!(self.crop, Some(expected_crop));
        assert_eq!(self.mode, StartMode::Select);
        assert!(self.state == EditorState::Recognizing);
    }

    pub fn check_cached_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let crop = self.crop.unwrap();
        let text = self.ocr.get(crop).expect("missing OCR result");
        assert!(text.contains("青岛"));
        self.select_all_text(window, cx);
        assert!(
            self.state == EditorState::Dialog,
            "second OCR should skip Vision"
        );
    }

    pub fn check_cache_cleared(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let crop = self.crop.unwrap();
        self.sample_cover([5, 10, 45, 20]);
        assert!(self.ocr.get(crop).is_none());
        self.action(Action::Undo, window, cx);
        assert!(self.ocr.get(crop).is_none());
    }

    pub fn check_more_open(&self) {
        assert!(self.more);
        assert_eq!(self.tool, Tool::Rectangle);
        assert_eq!(self.crop, Some([384, 180, 1152, 720]));
    }

    pub fn check_arrangement(&self, moved: bool) {
        use crate::ui::{Icon, toolbar::selection::BUTTONS};
        let buttons = self.toolbar_order.buttons(BUTTONS);
        assert_eq!(
            buttons.last().unwrap().icon,
            if moved { Icon::Rectangle } else { Icon::Pin }
        );
        assert!(!self.toolbar_order.editing());
        self.check_interaction();
    }

    pub fn check_object_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let crop = self.crop.unwrap();
        let moved = self.selected().expect("selected rectangle").clone();
        assert_eq!(moved.tool, Tool::Rectangle);
        let pixels = self.flattened(crop);
        self.action(Action::Undo, window, cx);
        let original = &self.annotations.marks()[0];
        assert!(original.points[0][0] < moved.points[0][0]);
        assert_eq!(self.crop, Some(crop));
        assert_ne!(*pixels, *self.flattened(crop));
        self.action(Action::Redo, window, cx);
        assert_eq!(*pixels, *self.flattened(crop));
        self.select_mark(0);
        self.action(Action::Color(0x388aff), window, cx);
        self.action(Action::Width(5.), window, cx);
        assert_eq!(self.selected().unwrap().color, [0x38, 0x8a, 0xff]);
        assert_eq!(self.selected().unwrap().width, 5. * self.scale(window)[0]);
    }

    pub fn check_resized_mark(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let resized = self.selected().unwrap().points.clone();
        self.action(Action::Undo, window, cx);
        let before = &self.annotations.marks()[0].points;
        assert_eq!(before[0], resized[0]);
        assert!(resized[1][0] > before[1][0] && resized[1][1] > before[1][1]);
        self.action(Action::Redo, window, cx);
        self.select_mark(0);
        assert_eq!(self.selected().unwrap().points, resized);
        assert_eq!(self.crop, Some([384, 180, 1152, 720]));
    }

    pub fn check_object_deleted(&self) {
        assert!(self.annotations.marks().is_empty());
        assert_eq!(self.crop, Some([384, 180, 1152, 720]));
    }

    pub fn check_interaction(&self) {
        assert_eq!(self.crop, Some([384, 180, 1152, 720]));
        assert_eq!(self.tool, Tool::Brush);
        assert_eq!(self.annotations.marks().len(), 1);
        assert!(!self.more);
    }
}
