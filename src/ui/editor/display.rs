//! Preserve the frozen image, editing history and pending exports when
//! the original screen coordinates become unavailable.
#[cfg(target_os = "macos")]
use super::platform;
use super::{Editor, EditorState, StartMode, reader};
use gpui::{Context, Window};

impl Editor {
    #[cfg(target_os = "macos")]
    pub(crate) fn display_changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.capture.display_matches(cx) {
            self.recover_display(window, cx);
        }
    }

    pub(crate) fn recover_display(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.detach_display(window);
        // Zero requests the primary screen at presentation time. AppKit can
        // briefly have no screens, in which case the next change retries.
        #[cfg(target_os = "macos")]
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
        if self.state == EditorState::Recapturing {
            // An in-flight replacement can outlive this display. Retire
            // its work token before accepting another editor operation.
            self.work_id = reader::request_id();
            self.state = EditorState::Ready;
        }
        #[cfg(target_os = "macos")]
        if matches!(self.state, EditorState::Presenting(_)) {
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
        #[cfg(target_os = "macos")]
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

#[cfg(all(test, windows, feature = "visual-test", debug_assertions))]
mod interaction_tests {
    use super::*;
    use crate::{
        capture::Capture,
        events::{EditorReply, Recognition},
        frame::FrozenFrame,
    };
    use gpui::{KeyDownEvent, Keystroke, TestAppContext, px, size};
    use image::{Rgba, RgbaImage};
    use snaprust_core::actions::Action;

    fn with_editor(run: impl FnOnce(&mut Editor, &mut Window, &mut Context<Editor>)) {
        let mut app = TestAppContext::single();
        let shot = Capture {
            image: FrozenFrame::from(RgbaImage::from_pixel(320, 160, Rgba([255; 4])))
                .with_origin([120, 44]),
            display: 7,
            screen_pixels: [1600, 800],
            points: [800., 400.],
            windows: vec![],
            practice: false,
        };
        let editor = app.open_window(size(px(800.), px(400.)), |window, cx| {
            Editor::new(shot, 1, StartMode::Full, window, cx)
        });
        editor.update(&mut app, run).unwrap();
    }

    #[test]
    fn monitor_loss_rebases_history_and_keeps_last_valid_crop() {
        with_editor(|view, window, cx| {
            view.sample_cover([30, 20, 60, 40]);
            let crop = [132, 54, 245, 122];
            view.crop = Some(crop);
            view.finish_crop_change();
            let marked = view.flattened(crop);
            let old = view.work_id;
            view.state = EditorState::Recapturing;
            view.crop = Some(view.full());
            view.recover_display(window, cx);
            view.receive(old, EditorReply::Recaptured(None), window, cx);
            assert!(view.can_edit() && view.capture.is_file());
            assert!(view.scroll_unavailable().is_some());
            assert_eq!(view.crop, Some([12, 10, 245, 122]));
            assert_eq!(*view.flattened(view.crop.unwrap()), *marked);
            view.action(Action::Undo, window, cx);
            assert_eq!(view.flattened(view.full())[(32, 22)].0, [255; 4]);
            view.action(Action::Redo, window, cx);
            assert_eq!(*view.flattened(view.crop.unwrap()), *marked);
        });
    }

    #[test]
    fn monitor_loss_keeps_long_image_pixels_and_confirmed_save() {
        with_editor(|view, window, cx| {
            let image = RgbaImage::from_fn(180, 1730, |x, y| Rgba([x as u8, y as u8, 155, 255]));
            view.install_long_image(image.clone().into(), window);
            view.sample_cover([10, 1260, 70, 90]);
            let marked = view.flattened(view.full());
            view.state = EditorState::Export;
            view.recover_display(window, cx);
            assert!(view.review.is_some() && !view.can_close_window());
            assert_eq!(view.full(), [0, 0, 180, 1730]);
            assert_eq!(*view.flattened(view.full()), *marked);
            view.receive(
                view.work_id,
                EditorReply::Exported(Err("retry".into())),
                window,
                cx,
            );
            view.action(Action::Undo, window, cx);
            assert_eq!(*view.flattened(view.full()), image);
            view.action(Action::Redo, window, cx);
            assert_eq!(*view.flattened(view.full()), *marked);
        });
    }

    #[test]
    fn escape_rejects_delayed_answers_after_retry() {
        with_editor(|view, window, cx| {
            view.sample_cover([15, 10, 42, 18]);
            let crop = view.crop.unwrap();
            let marked = view.flattened(crop);
            let esc = KeyDownEvent {
                keystroke: Keystroke::parse("escape").unwrap(),
                is_held: false,
                prefer_character_input: false,
            };
            for (state, reply) in [
                (EditorState::Recapturing, EditorReply::Recaptured(None)),
                (
                    EditorState::Recognizing,
                    EditorReply::Recognition(Ok(Recognition::Text("late".into()))),
                ),
                (
                    EditorState::Recognizing,
                    EditorReply::Recognition(Ok(Recognition::Qr("late".into()))),
                ),
                (
                    EditorState::Copying,
                    EditorReply::Exported(Err("late".into())),
                ),
            ] {
                let old = view.work_id;
                view.state = state;
                if state == EditorState::Recapturing {
                    view.crop = Some(view.full());
                }
                view.key_down(&esc, window, cx);
                assert_ne!(view.work_id, old);
                assert_eq!(view.crop, Some(crop));
                view.state = state;
                view.receive(old, reply, window, cx);
                assert!(view.state == state && view.notice.is_empty());
                view.key_down(&esc, window, cx);
                assert!(view.can_edit());
                assert_eq!(*view.flattened(crop), *marked);
            }
        });
    }
}
