//! Preserve the frozen image, editing history and pending exports when
//! the original screen coordinates become unavailable.
use super::{Editor, EditorState, StartMode, platform};
use gpui::{Context, Window};

impl Editor {
    pub(crate) fn display_changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.capture.display_matches(cx) {
            self.recover_display(window, cx);
        }
    }

    pub(crate) fn recover_display(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.detach_display(window);
        // Zero requests the primary screen at presentation time. AppKit can
        // briefly have no screens, in which case the next change retries.
        platform::overlay(window, 0, self.session, false);
        cx.notify();
    }

    pub(super) fn detach_display(&mut self, window: &mut Window) {
        self.cancel_gesture();
        // The input field still uses the old window layout. Commit through
        // its ordinary IME path and rebase its pending mark before the reply.
        self.commit_text(None, window);
        if self.capture.is_file() {
            return;
        }
        if matches!(
            self.state,
            EditorState::Recapturing | EditorState::Presenting(_)
        ) {
            self.state = EditorState::Ready;
        }
        let [left, top, width, height] = self.capture.image.bounds();
        let local = self
            .crop
            .and_then(|crop| self.capture.image.local_rect(crop))
            .or_else(|| self.capture.image.local_rect(self.last_valid_crop))
            .expect("the last valid crop is in the frozen frame");
        self.crop = Some(local);
        self.last_valid_crop = local;
        self.annotations.rebase([left, top]);
        if let Some(draft) = &mut self.pending_text {
            let [x, y] = &mut draft.mark.points[0];
            *x -= left as f32;
            *y -= top as f32;
        }

        // The original surface was positioned against the old display. Use
        // the file viewport and a texture so aspect ratio survives resizing.
        self.capture.image.use_texture();
        self.capture.image = self.capture.image.clone().with_origin([0, 0]);
        self.capture.screen_pixels = [width, height];
        self.capture.display = 0;
        self.capture.practice = false;
        self.capture.windows.clear();
        Self::mount_capture(&mut self.capture, window);
        self.mode = StartMode::Select;
        self.pointer = self.position(window.mouse_position(), window);
        self.invalidate_selection();
        self.notice = "显示器已变化，已保留截图和标注。可继续编辑或保存。".into();
    }
}
