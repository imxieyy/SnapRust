//! Native sheets, image exports and recognition complete asynchronously.
//! Match the originating session once, before touching any editor state.
use super::{Editor, EditorState};
use crate::{
    capture::{Capture, Picture},
    events::{self, DialogResult, EditorReply, Event, Recognition, RecognitionKind, SessionId},
    output::{self, Destination, Export},
    paint::{Mark, Rect, Tool},
    platform::{self, DialogKind},
};
use gpui::{Context, Window};

impl Editor {
    pub(super) fn pin_selection(&mut self, window: &mut Window) {
        let crop = self.selection_or_target();
        let placement = self.capture.place(crop);
        let image = self.flattened(crop);
        if platform::pin(&image, self.capture.display, placement, window) {
            events::send(Event::Remember(image));
            window.remove_window();
        } else {
            self.notice = "无法创建贴图，请检查显示器后重试。".into();
        }
    }

    pub(super) fn export(&mut self, destination: Destination) {
        let image = self.flattened(self.selection_or_target());
        self.state = EditorState::Export;
        self.notice = match destination {
            Destination::File(_) => "正在保存…",
            Destination::Clipboard { .. } => "正在复制…",
        }
        .into();
        output::start(self.session, image, destination);
    }

    pub fn receive(
        &mut self,
        session: SessionId,
        reply: EditorReply,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // A text drag has its own request ID. Only the reader can match
        // that ID, and a late reply must not reset the editor's state.
        if session != self.session {
            if let EditorReply::Recognition(result) = reply {
                self.reading_reply(session, result, cx);
            }
            return;
        }
        if matches!(reply, EditorReply::Recaptured(_)) && self.state != EditorState::Recapturing {
            return;
        }
        self.state = EditorState::Ready;
        match reply {
            #[cfg(windows)]
            EditorReply::SaveAnnotation(text) => {
                self.focus.focus(window, cx);
                self.finish_text(text, window, cx);
                self.action(super::Action::Save, window, cx);
            }
            EditorReply::Recaptured(shot) => self.finish_recapture(shot, window),
            #[cfg(target_os = "macos")]
            EditorReply::ScreenLost => {
                window.remove_window();
                platform::message("显示器已断开，请重新截图。");
            }
            EditorReply::Recognition(result) => self.finish_recognition(result, window, cx),
            EditorReply::Dialog(result) => {
                self.focus.focus(window, cx);
                self.finish_dialog(result, window, cx);
            }
            EditorReply::Exported { image, result } => self.finish_export(image, result, window),
        }
        cx.notify();
    }

    fn finish_recapture(&mut self, shot: Option<Capture>, window: &mut Window) {
        let Some(mut shot) = shot.filter(|shot| {
            shot.display == self.capture.display
                && shot.screen_pixels == self.capture.screen_pixels
                && shot.points == self.capture.points
                && Some(shot.image.bounds()) == self.crop
        }) else {
            self.crop = Some(self.last_valid_crop);
            self.notice = "已恢复原选区，请检查显示器和屏幕录制权限后重试。".into();
            self.invalidate_selection();
            return;
        };
        if let Some(texture) = self.capture.image.texture() {
            let _ = window.drop_image(texture);
        }
        Self::mount_capture(&mut shot, window);
        self.last_valid_crop = shot.image.bounds();
        self.capture = shot;
        self.invalidate_selection();
    }

    fn finish_export(
        &mut self,
        image: Picture,
        result: Result<Export, String>,
        window: &mut Window,
    ) {
        match result {
            Err(message) => self.notice = message,
            Ok(result) => {
                if platform::finish_export(result, window) {
                    events::send(Event::Remember(image));
                    window.remove_window();
                } else {
                    self.notice = "剪贴板已变化或无法写入，请重试或另存为文件".into();
                }
            }
        }
    }

    fn finish_dialog(&mut self, result: DialogResult, window: &mut Window, cx: &mut Context<Self>) {
        match result {
            DialogResult::Annotation(text) => self.finish_text(text, window, cx),
            DialogResult::SaveTo(path) => self.export(Destination::File(path)),
            DialogResult::CopyText(text) => {
                self.notice = if platform::copy_text(&text) {
                    "已复制识别结果"
                } else {
                    "剪贴板写入失败，请重试"
                }
                .into();
            }
            DialogResult::Cancelled => self.pending_text = None,
        }
    }

    pub(super) fn recognize(
        &mut self,
        kind: RecognitionKind,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let crop = self.selection_or_target();
        self.crop = Some(crop);
        if kind == RecognitionKind::Text
            && let Some(text) = self.ocr.get(crop)
        {
            self.reader = None;
            self.state = EditorState::Dialog;
            platform::dialog(window, self.session, DialogKind::Ocr, text, cx);
            return;
        }

        self.state = EditorState::Recognizing;
        self.notice = "正在本机识别…".into();
        self.recognize_crop(crop, kind, self.session);
        // Keep fast requests quiet. Dropping this task cancels the one-shot
        // hint on completion or when the user closes the editor.
        self.recognition_hint = Some(cx.spawn(async move |editor, cx| {
            cx.background_executor()
                .timer(std::time::Duration::from_secs(1))
                .await;
            let _ = editor.update(cx, |editor, cx| {
                if editor.state == EditorState::Recognizing {
                    editor.notice = "本机识别仍在进行，按 Esc 可退出".into();
                    cx.notify();
                }
            });
        }));
    }

    fn finish_recognition(
        &mut self,
        result: Result<Recognition, String>,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        self.recognition_hint = None;
        self.notice.clear();
        let (kind, text) = match result {
            Err(error) => {
                self.notice = error;
                return;
            }
            Ok(Recognition::Layout(_)) => return,
            Ok(Recognition::Sensitive(boxes)) => {
                self.cover_boxes(boxes);
                return;
            }
            Ok(Recognition::Text(text)) => {
                if let Some(crop) = self.crop {
                    self.ocr.remember(crop, &text);
                }
                (DialogKind::Ocr, text)
            }
            Ok(Recognition::Qr(text)) => (DialogKind::Qr, text),
        };
        self.state = EditorState::Dialog;
        platform::dialog(window, self.session, kind, &text, cx);
    }

    // Recognition boxes are crop-local. Marks must stay anchored to the screenshot.
    pub(super) fn cover_boxes(&mut self, boxes: Vec<Rect>) {
        let Some([x, y, ..]) = self.crop else {
            return;
        };
        let marks = boxes
            .into_iter()
            .map(|[u, v, w, h]| {
                let a = (x + u) as f32;
                let b = (y + v) as f32;
                Mark {
                    tool: Tool::Cover,
                    color: [20, 25, 38],
                    width: 1.,
                    text: String::new(),
                    points: vec![[a, b], [a + w as f32, b + h as f32]],
                }
            })
            .collect::<Vec<_>>();
        self.notice = format!("已遮盖 {} 处候选区域，请检查遗漏", marks.len());
        if let Some(key) = super::bindings::key_label(super::Action::Undo) {
            self.notice.push_str(&format!("  ·  {key} 撤销"));
        }
        self.annotations.commit(marks);
        self.invalidate_selection();
    }
}
