//! Native sheets, image exports and recognition complete asynchronously.
//! Match the originating session once, before touching any editor state.
use super::{Editor, EditorState};
use crate::{
    capture::Capture,
    events::{DialogResult, EditorReply, Recognition, RecognitionKind, SessionId},
    output::{self, Destination, Export},
    platform::{self, DialogKind},
};
#[cfg(target_os = "macos")]
use crate::{frame::FrozenFrame, paint::Rect};
use gpui::{Context, Window};

impl Editor {
    // A region capture may start at a nonzero display pixel. Share only its
    // exact, unmodified buffer. A smaller crop or any mark needs compositing.
    #[cfg(target_os = "macos")]
    pub(super) fn can_share_pin(&self, crop: Rect) -> bool {
        crop == self.capture.image.bounds() && self.annotations.marks().is_empty()
    }

    #[cfg(target_os = "macos")]
    fn prepare_pin_frame(&self, crop: Rect) -> Option<FrozenFrame> {
        let frame = &self.capture.image;
        if self.can_share_pin(crop) {
            return Some(frame.clone());
        }
        let pixels =
            snaprust_core::paint::render_bgra(frame.pixels(), crop, self.annotations.marks())?;
        FrozenFrame::from_bgra(crop[2], crop[3], pixels)
    }

    pub(super) fn pin_selection(&mut self, window: &mut Window) {
        let crop = self.selection_or_target();
        let placement = self.capture.place(crop);
        // Long images use the same aspect-preserving placement as a local file.
        let display = if self.review.is_some() {
            0
        } else {
            self.capture.display
        };
        #[cfg(target_os = "macos")]
        if let Some(frame) = self.prepare_pin_frame(crop)
            && platform::pin_frame(&frame, display, placement, window)
        {
            window.remove_window();
            return;
        }
        if platform::pin(&self.flattened(crop), display, placement, window) {
            window.remove_window();
        } else {
            self.notice = "无法创建贴图，请检查显示器后重试。".into();
        }
    }

    pub(super) fn export(&mut self, destination: Destination) {
        if self.preview_failed {
            return;
        }
        let image = self.flattened(self.selection_or_target());
        let (state, notice) = match destination {
            Destination::File(_) => (EditorState::Export, "正在保存…"),
            Destination::Clipboard { .. } => (EditorState::Copying, "正在复制，Esc 取消"),
        };
        self.state = state;
        self.notice = notice.into();
        output::start(self.work_id, image, destination);
    }

    pub fn receive(
        &mut self,
        session: SessionId,
        reply: EditorReply,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // A stale worker cannot reset a newer action, open a result
        // dialog or overwrite the clipboard after cancellation.
        let owner = match &reply {
            EditorReply::Recognition(_) | EditorReply::Recaptured(_) | EditorReply::Exported(_) => {
                self.work_id
            }
            _ => self.session,
        };
        if session != owner {
            if let EditorReply::Recognition(result) = reply {
                self.reading_reply(session, result, cx);
            }
            return;
        }
        if matches!(reply, EditorReply::Recaptured(_)) && self.state != EditorState::Recapturing {
            return;
        }
        if matches!(reply, EditorReply::SaveAnnotation(_)) && self.pending_text.is_none() {
            return;
        }
        #[cfg(target_os = "macos")]
        if matches!(reply, EditorReply::Presented)
            && !matches!(self.state, EditorState::Presenting(_))
        {
            return;
        }
        #[cfg(target_os = "macos")]
        let previous = self.state;
        self.state = EditorState::Ready;
        match reply {
            #[cfg(target_os = "macos")]
            EditorReply::Presented => {
                if let EditorState::Presenting(action) = previous {
                    self.action(action, window, cx);
                }
                return;
            }
            EditorReply::SaveAnnotation(text) => {
                self.focus.focus(window, cx);
                self.finish_text(text, Some(super::Action::Save), window, cx);
            }
            EditorReply::Recaptured(shot) => self.finish_recapture(shot, window),
            #[cfg(target_os = "macos")]
            EditorReply::ScreenLost => {
                self.state = previous;
                self.recover_display(window, cx);
                return;
            }
            EditorReply::Recognition(result) => self.finish_recognition(result, window, cx),
            EditorReply::Dialog(result) => {
                self.focus.focus(window, cx);
                self.finish_dialog(result, window, cx);
            }
            EditorReply::Exported(result) => self.finish_export(result, window),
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

    fn finish_export(&mut self, result: Result<Export, String>, window: &mut Window) {
        match result {
            Err(message) => self.notice = message,
            Ok(result) => {
                if platform::finish_export(result, window) {
                    window.remove_window();
                } else {
                    self.notice = "剪贴板已变化或无法写入，请重试或另存为文件".into();
                }
            }
        }
    }

    fn finish_dialog(&mut self, result: DialogResult, window: &mut Window, cx: &mut Context<Self>) {
        match result {
            DialogResult::Annotation(text) => self.finish_text(text, None, window, cx),
            DialogResult::SaveTo(path) => self.export(Destination::File(path)),
            DialogResult::CopyText(text) => {
                self.notice = if platform::copy_text(&text) {
                    "已复制识别结果"
                } else {
                    "剪贴板写入失败，请重试"
                }
                .into();
            }
            DialogResult::Cancelled => {
                if let Some(draft) = self.pending_text.take() {
                    self.needs_preview |= draft.target.is_some();
                }
            }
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
        self.recognize_crop(crop, kind, self.work_id);
        // Keep fast requests quiet. Dropping this task cancels the one-shot
        // hint on completion or when the user closes the editor.
        self.recognition_hint = Some(cx.spawn(async move |editor, cx| {
            cx.background_executor()
                .timer(std::time::Duration::from_secs(1))
                .await;
            let _ = editor.update(cx, |editor, cx| {
                if editor.state == EditorState::Recognizing {
                    editor.notice = "本机识别仍在进行，按 Esc 取消识别".into();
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
}
