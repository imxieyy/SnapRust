//! Picking and changing a committed annotation. Hit tests and history stay in
//! source pixels. Only the grab radius and toolbar widths use logical points.
use super::{Action, Editor, Mark, MarkDrag, Rect, Tool, platform};
use gpui::Window;
use snaprust_core::annotations::{self, Grip};

pub(super) fn text_bounds(mark: &Mark, crop: Rect) -> Option<Rect> {
    if mark.tool != Tool::Text {
        return None;
    }
    let input = platform::SERVICES.text.as_ref()?;
    Some((input.bounds)(
        crop,
        *mark.points.first()?,
        mark.font_size(),
        &mark.text,
    ))
}

impl Editor {
    pub(super) fn selected(&self) -> Option<&Mark> {
        self.annotations.marks().get(self.selected_mark?)
    }

    fn styled_mark(&self) -> Option<&Mark> {
        self.pending_text
            .as_ref()
            .map(|draft| &draft.mark)
            .or_else(|| self.selected())
    }

    pub(super) fn style_tool(&self) -> Tool {
        self.styled_mark().map_or(self.tool, |mark| mark.tool)
    }

    pub(super) fn style_color(&self) -> u32 {
        match self.styled_mark() {
            Some(mark) => {
                let [r, g, b] = mark.color;
                u32::from_be_bytes([0, r, g, b])
            }
            None if self.tool == Tool::Cover => self.cover_color,
            None => self.color,
        }
    }

    pub(super) fn style_width(&self, window: &Window) -> f32 {
        self.styled_mark()
            .map_or(self.width, |mark| mark.width / self.scale(window)[0])
    }

    pub(super) fn mark_grip(&self, window: &Window) -> Option<Grip> {
        let mark = self.selected()?;
        let radius = (6. * self.scale(window)[0]).ceil() as u32;
        annotations::hit_grip(mark, self.pointer, radius)
    }

    pub(super) fn mark_at_pointer(&self, crop: Rect, window: &Window) -> Option<usize> {
        let tolerance = (4. * self.scale(window)[0]).ceil() as u32;
        // Later marks cover earlier ones, including text under a redaction.
        self.annotations
            .marks()
            .iter()
            .enumerate()
            .rposition(|(i, mark)| {
                annotations::hit(
                    mark,
                    self.pointer,
                    tolerance,
                    self.preview.text_bounds(i, mark, crop),
                )
            })
    }

    pub(super) fn select_mark(&mut self, index: usize) {
        self.tool = Tool::Select;
        self.selected_mark = Some(index);
    }

    pub(super) fn press_mark(
        &mut self,
        index: usize,
        grip: Option<Grip>,
        crop: Rect,
        clicks: usize,
        window: &Window,
    ) {
        self.select_mark(index);
        let mark = &self.annotations.marks()[index];
        if clicks >= 2 && mark.tool == Tool::Text {
            self.begin_text(mark.clone(), Some(index), crop, window);
            return;
        }
        self.mark_drag = MarkDrag::new(
            &self.annotations,
            index,
            self.pointer,
            grip,
            self.preview.text_bounds(index, mark, crop),
        );
    }

    pub(super) fn cancel_mark_selection(&mut self) {
        if let Some(drag) = self.mark_drag.take() {
            drag.cancel(&mut self.annotations);
            self.invalidate_selection();
        }
        self.selected_mark = None;
    }

    pub(super) fn remove_selected(&mut self) {
        if let Some(index) = self.selected_mark.take()
            && self.annotations.remove(index)
        {
            self.invalidate_selection();
        }
    }

    pub(super) fn move_selected(&mut self, index: usize, delta: (i64, i64), crop: Rect) {
        let mark = &self.annotations.marks()[index];
        let moved = annotations::translate(
            mark,
            delta,
            crop,
            self.preview.text_bounds(index, mark, crop),
        );
        if self.annotations.replace(index, moved) {
            self.invalidate_selection();
        }
    }

    pub(super) fn change_style(&mut self, action: Action, window: &Window) {
        // Recoloring an existing object leaves the next drawing's defaults intact.
        if let Some(index) = self.selected_mark {
            let mut mark = self.annotations.marks()[index].clone();
            match action {
                Action::Color(value) if mark.tool != Tool::Mosaic => {
                    let [_, r, g, b] = value.to_be_bytes();
                    mark.color = [r, g, b];
                }
                Action::Width(width) if mark.tool != Tool::Cover => {
                    mark.width = width * self.scale(window)[0];
                }
                _ => return,
            }
            if self.annotations.replace(index, mark) {
                self.invalidate_selection();
            }
        } else {
            match action {
                Action::Color(color) if self.tool == Tool::Cover => self.cover_color = color,
                Action::Color(color) => self.color = color,
                Action::Width(width) => self.width = width,
                _ => unreachable!(),
            }
        }
    }
}
