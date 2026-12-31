//! The same action is used by toolbar buttons, keyboard shortcuts and the
//! one-shot launcher modes. Resolve input ownership before dispatching it.
use super::{Action, Editor, EditorState, StartMode};
use crate::{
    events::RecognitionKind,
    output::Destination,
    paint::Tool,
    platform::{self, DialogKind},
};
use gpui::{Context, Window};

impl Editor {
    // A copy belongs to the selected text. Close and OCR leave reading mode
    // without closing the screenshot. Other actions continue in the editor.
    fn handle_reader_action(&mut self, action: Action) -> bool {
        if self.reader.is_none() {
            return false;
        }
        if action == Action::Copy {
            self.copy_reading();
            return true;
        }
        self.reader = None;
        self.notice.clear();
        matches!(
            action,
            Action::Close | Action::Recognize(RecognitionKind::Text)
        )
    }

    fn prepare_edit(&mut self, action: Action, window: &Window) -> bool {
        // The input service must deliver the final text before we use the image.
        // finish_text resumes the pending action exactly once.
        if self.pending_text.is_some() {
            self.commit_text(Some(action), window);
            return false;
        }
        if !self.can_edit() {
            return false;
        }
        self.notice.clear();
        self.tooltip = None;
        if action != Action::More {
            self.more = false;
        }
        true
    }

    pub(crate) fn action(&mut self, action: Action, window: &mut Window, cx: &mut Context<Self>) {
        if self.scrolling() {
            return;
        }
        if action == Action::Close && self.cancel_gesture() {
            cx.notify();
            return;
        }
        self.toolbar_order.dismiss();
        if !platform::SERVICES.supports(action) {
            self.notice = "当前平台暂未提供此工具".into();
            cx.notify();
            return;
        }
        if self.handle_reader_action(action)
            || (self.pending_text.is_some() && self.edit_text(action, window))
        {
            cx.notify();
            return;
        }
        // Closing discards any draft and can interrupt a recognition request.
        if action != Action::Close && !self.prepare_edit(action, window) {
            return;
        }
        if matches!(
            action,
            Action::Tool(_) | Action::Undo | Action::Redo | Action::Recognize(_)
        ) {
            self.selected_mark = None;
        }
        match action {
            Action::More => self.more = !self.more,
            Action::All | Action::Target => {
                self.crop = Some(if action == Action::All {
                    self.full()
                } else {
                    self.target()
                });
                self.confirm_selection(window, cx);
                return;
            }
            Action::Pick => {
                if !crate::selection::contains(self.capture.image.bounds(), self.pointer) {
                    self.notice = "请将指针移到截图内取色".into();
                    cx.notify();
                    return;
                }
                // A key event can precede the first redraw after a stroke or undo.
                self.refresh_preview(window, self.preview.layout);
                let color = self.color_at_pointer();
                if !platform::copy_text(&color) {
                    self.notice = "剪贴板写入失败，请重试".into();
                } else if self.mode == StartMode::Color {
                    window.remove_window();
                    return;
                } else {
                    self.notice = format!("已复制色值 {color}");
                }
            }
            Action::Tool(tool) => {
                self.tool = tool;
                if tool == Tool::Text
                    && let Some(text) = &platform::SERVICES.text
                {
                    (text.prepare)(window);
                }
            }
            Action::Color(_) | Action::Width(_) => self.change_style(action, window),
            Action::Undo => {
                self.annotations.undo();
                self.invalidate_selection();
            }
            Action::Redo => {
                self.annotations.redo();
                self.invalidate_selection();
            }
            Action::Scroll => self.start_scroll(window, cx),
            Action::Pin => self.pin_selection(window),
            Action::Save => {
                self.crop = Some(self.selection_or_target());
                self.state = EditorState::Dialog;
                platform::dialog(window, self.session, DialogKind::Save, "", cx);
            }
            Action::Copy => self.export(Destination::Clipboard {
                version: platform::clipboard_version(),
            }),
            Action::Recognize(RecognitionKind::Text) => self.begin_reading(),
            Action::Recognize(kind) => self.recognize(kind, window, cx),
            Action::Close => {
                #[cfg(target_os = "macos")]
                if matches!(self.state, EditorState::Presenting(_)) {
                    window.remove_window();
                    return;
                }
                // A sheet owns Escape while open. Saving must finish first.
                if matches!(
                    self.state,
                    EditorState::Ready | EditorState::Recognizing | EditorState::Recapturing
                ) {
                    window.remove_window();
                }
                return;
            }
        }
        cx.notify();
    }
}
