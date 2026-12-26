//! Mouse gestures operate on the original image, never the scaled preview.
use super::{Action, Editor, EditorState, StartMode};
use crate::{
    paint::{Mark, Tool},
    selection::{self, Drag, Handle, Pos},
};
use gpui::{Context, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point, Window};

const HANDLE_RADIUS_POINTS: f32 = 6.;
const CLICK_TOLERANCE_PIXELS: u32 = 2;

impl Editor {
    #[cfg(all(test, windows))]
    pub(crate) fn start_test_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // The launch command should activate the tool and wait for a click.
        assert!(self.tool == Tool::Text && self.pending_text.is_none());
        let [x, y, ..] = self.crop.unwrap();
        self.pointer = [x + 20, y + 24];
        self.begin_gesture(1, window, cx);
        assert!(self.pending_text.is_some());
    }

    pub(super) fn position(&self, at: Point<Pixels>, window: &Window) -> Pos {
        let [w, h] = self.size();
        let Point { x, y } = self.viewport(window).image_point(at.map(|p| p.as_f32()));
        if self.mode == StartMode::Color {
            // Color selection addresses a pixel, not a boundary between pixels.
            [(x as u32).min(w - 1), (y as u32).min(h - 1)]
        } else {
            [(x.round() as u32).min(w), (y.round() as u32).min(h)]
        }
    }

    fn fresh_mark(&self, window: &Window) -> Mark {
        let [x, y] = self.pointer;
        let [_, r, g, b] = self.color.to_be_bytes();
        let color = if self.tool == Tool::Cover {
            [20, 25, 38]
        } else {
            [r, g, b]
        };
        Mark {
            tool: self.tool,
            points: vec![[x as f32, y as f32]],
            color,
            width: self.width * self.scale(window)[0],
            text: String::new(),
        }
    }

    pub(super) fn handle(&self, window: &Window) -> Option<Handle> {
        self.crop.and_then(|r| {
            selection::hit_handle(
                r,
                self.pointer,
                (HANDLE_RADIUS_POINTS * self.scale(window)[0]).ceil() as u32,
            )
        })
    }

    pub(super) fn mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.state != EditorState::Ready || self.mark_drag.is_some() {
            return;
        }
        if self.toolbar_order.dismiss() {
            cx.notify();
            return;
        }
        // Clicks inside the text field stay in the native control. A click on the canvas
        // confirms the current text without also starting another gesture.
        if self.pending_text.is_some() {
            self.commit_text(None, window);
            return;
        }
        if self.fitted_image()
            && !self.viewport(window).inside_canvas(
                event.position.map(|p| p.as_f32()),
                HANDLE_RADIUS_POINTS,
                self.size(),
            )
        {
            return;
        }
        self.focus.focus(window, cx);
        self.pointer = self.position(event.position, window);
        if self.mode == StartMode::Color {
            self.action(Action::Pick, window, cx);
            return;
        }
        self.notice.clear();
        self.tooltip = None;
        self.more = false;
        if self.reader.is_some() {
            self.begin_text_drag();
        } else {
            self.begin_gesture(event.click_count, window, cx);
        }
        cx.notify();
    }

    fn begin_gesture(&mut self, clicks: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(crop) = self.crop else {
            self.drag = Some(Drag::New(self.pointer));
            return;
        };
        let inside = selection::contains(crop, self.pointer);
        if let Some(index) = self.selected_mark
            && let Some(grip) = self.mark_grip(window)
        {
            self.press_mark(index, Some(grip), crop, clicks, window);
            return;
        }
        self.selected_mark = None;
        if let Some(handle) = self.handle(window) {
            self.drag = Some(Drag::Resize(handle, crop));
        } else if inside
            && matches!(self.tool, Tool::Select | Tool::Text)
            && let Some(index) = self.mark_at_pointer(crop, window)
            && (self.tool == Tool::Select || self.annotations.marks()[index].tool == Tool::Text)
        {
            self.press_mark(index, None, crop, clicks, window);
        } else if clicks >= 2 && inside && self.tool == Tool::Select {
            self.action(Action::Copy, window, cx);
        } else if !inside {
            self.drag = Some(Drag::New(self.pointer));
        } else {
            match self.tool {
                Tool::Select => self.drag = Some(Drag::Move(self.pointer, crop)),
                Tool::Text => self.begin_text(self.fresh_mark(window), None, crop, window),
                _ => self.draft = Some(self.fresh_mark(window)),
            }
        }
    }

    pub(super) fn mouse_moved(
        &mut self,
        event: &MouseMoveEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.state != EditorState::Ready || self.pending_text.is_some() {
            return;
        }
        let pos = self.position(event.position, window);
        if self.reader.is_some() {
            self.move_text_drag(pos, cx);
            return;
        }
        if self.pointer == pos {
            return;
        }
        let before = self.cursor(window);
        self.pointer = pos;
        if self.drag.is_some() || self.draft.is_some() || self.mark_drag.is_some() {
            self.update_drag();
        } else if self.crop.is_some() && self.cursor(window) == before {
            return;
        }
        cx.notify();
    }

    fn update_drag(&mut self) {
        if let (Some(drag), Some(crop)) = (&self.mark_drag, self.crop) {
            if drag.update(&mut self.annotations, self.pointer, crop) {
                self.invalidate_selection();
            }
        } else if let Some(drag) = self.drag {
            self.crop = Some(drag.update(self.pointer, self.size()));
            self.invalidate_selection();
        } else if let (Some(mark), Some([x, y, w, h])) = (&mut self.draft, self.crop) {
            let p = [
                self.pointer[0].clamp(x, x + w) as f32,
                self.pointer[1].clamp(y, y + h) as f32,
            ];
            if mark.tool != Tool::Brush {
                mark.points.truncate(1);
            }
            if mark.points.last() != Some(&p) {
                mark.points.push(p);
            }
            self.invalidate_selection();
        }
    }

    pub(super) fn mouse_up(
        &mut self,
        event: &MouseUpEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.reader.is_some() {
            self.end_text_drag(self.position(event.position, window), cx);
            return;
        }
        if self.state != EditorState::Ready
            || (self.drag.is_none() && self.draft.is_none() && self.mark_drag.is_none())
        {
            return;
        }
        self.pointer = self.position(event.position, window);
        self.update_drag();
        if let Some(drag) = self.mark_drag.take() {
            drag.finish(&mut self.annotations);
            cx.notify();
            return;
        }
        if let Some(Drag::New([x, y])) = self.drag.take() {
            if cfg!(windows) && !self.fitted_image() {
                // Only the live picker highlights windows. In the editor a
                // click outside the frozen region must not grab an unseen
                // window. Preserve any real drag, even a one-pixel crop.
                if self.pointer[0] == x || self.pointer[1] == y {
                    self.crop = Some(self.last_valid_crop);
                }
            } else if self.pointer[0].abs_diff(x) <= CLICK_TOLERANCE_PIXELS
                && self.pointer[1].abs_diff(y) <= CLICK_TOLERANCE_PIXELS
            {
                self.crop = Some(self.target());
            }
            self.confirm_selection(window, cx);
            return;
        }
        if let Some(mark) = self.draft.take() {
            // A click can pick an old object with a drawing tool still
            // active. A drag can always draw across existing annotations.
            if mark.points.len() == 1
                && let Some(crop) = self.crop
                && let Some(index) = self.mark_at_pointer(crop, window)
            {
                self.select_mark(index);
                self.needs_preview = true;
                cx.notify();
                return;
            }
            if mark.points.len() > 1 || mark.tool == Tool::Brush {
                self.annotations.commit(vec![mark]);
            }
        }
        self.finish_crop_change();
        cx.notify();
    }
}
