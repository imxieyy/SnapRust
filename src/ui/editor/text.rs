//! The native control owns the caret and IME. Rust owns the annotation,
//! its source-pixel anchor, and any toolbar action waiting for the final text.
use super::{Action, Editor};
use crate::{
    paint::{Mark, Rect},
    platform,
    selection::Pos,
};
use gpui::{Context, Window};

pub(super) struct TextDraft {
    pub(super) mark: Mark,
    pub(super) target: Option<usize>,
    then: Option<Action>,
}

impl TextDraft {
    pub(super) fn top(&self) -> f32 {
        self.mark.points[0][1]
    }
}

// A paste can include several kinds of line separators. Pass LF-separated
// lines to the same renderer for both preview and export.
fn normalize_lines(text: String) -> String {
    let separators = ['\r', '\u{2028}', '\u{2029}'];
    if text.contains(separators) {
        text.replace("\r\n", "\n").replace(separators, "\n")
    } else {
        text
    }
}

impl Editor {
    pub(super) fn begin_text(
        &mut self,
        mut mark: Mark,
        target: Option<usize>,
        crop: Rect,
        window: &Window,
    ) {
        let Some(input) = &platform::SERVICES.text else {
            return;
        };
        if target.is_some() {
            (input.prepare)(window);
            self.needs_preview = true;
        }
        let viewport = self.viewport(window);
        let scale = viewport.scale;
        let font = mark.font_size();
        let position = mark.points[0].map(|v| v.round() as u32);
        let (anchor, mut frame) = placement(position, crop, font, scale);
        frame[0] += f64::from(viewport.origin.x);
        frame[1] += f64::from(viewport.origin.y);
        if self.review.is_some() {
            frame = visible_frame(
                frame,
                window.viewport_size().height.to_f64(),
                f64::from(font / scale[1]),
            );
        }
        // A previously created label can extend outside a later crop.
        // Keep its original anchor even if the input field needs clamping.
        if target.is_none() {
            mark.points[0] = anchor;
        }
        let [r, g, b] = mark.color;
        let draft = self.pending_text.insert(TextDraft {
            mark,
            target,
            then: None,
        });
        (input.begin)(
            window,
            self.session,
            frame,
            (font / scale[1]) as f64,
            u32::from_be_bytes([0, r, g, b]),
            &draft.mark.text,
        );
    }

    pub(super) fn history_available(&self, window: &Window, redo: bool) -> bool {
        if self.pending_text.is_some() {
            return platform::SERVICES
                .text
                .as_ref()
                .is_some_and(|input| (input.history)(window, self.session, redo, false));
        }
        if redo {
            self.annotations.can_redo()
        } else {
            self.annotations.can_undo()
        }
    }

    pub(super) fn edit_text(&mut self, action: Action, window: &Window) -> bool {
        let Some(input) = &platform::SERVICES.text else {
            return false;
        };
        if matches!(action, Action::Undo | Action::Redo) {
            (input.history)(window, self.session, action == Action::Redo, true);
            return true;
        }
        let [sx, sy] = self.scale(window);
        let Some(draft) = &mut self.pending_text else {
            return false;
        };
        match action {
            Action::Color(color) => {
                let [_, r, g, b] = color.to_be_bytes();
                draft.mark.color = [r, g, b];
                if draft.target.is_none() {
                    self.color = color;
                }
            }
            Action::Width(width) => {
                draft.mark.width = width * sx;
                if draft.target.is_none() {
                    self.width = width;
                }
            }
            _ => return false,
        }
        let [r, g, b] = draft.mark.color;
        (input.style)(
            window,
            self.session,
            f64::from(draft.mark.font_size() / sy),
            u32::from_be_bytes([0, r, g, b]),
        );
        true
    }

    pub(super) fn commit_text(&mut self, then: Option<Action>, window: &Window) {
        if let Some(input) = &platform::SERVICES.text
            && let Some(edit) = &mut self.pending_text
            && edit.then.is_none()
        {
            edit.then = then;
            (input.commit)(window, self.session);
        }
    }

    pub(super) fn finish_text(
        &mut self,
        text: String,
        native_action: Option<Action>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(TextDraft {
            mut mark,
            target,
            then,
        }) = self.pending_text.take()
        else {
            return;
        };
        self.needs_preview |= target.is_some();
        if !text.trim().is_empty() {
            mark.text = normalize_lines(text);
            if let Some(index) = target {
                if self.annotations.replace(index, mark) {
                    self.invalidate_selection();
                }
            } else {
                self.annotations.commit(vec![mark]);
                self.invalidate_selection();
            }
        }
        // A queued toolbar action takes priority over an overlapping native
        // save shortcut. Both consume the same draft and must run only once.
        if let Some(action) = then.or(native_action) {
            self.action(action, window, cx);
        }
    }
}

// On a scrolled page the first line can be above the window even though
// the user double-clicked a visible later line. Keep the native control in
// view and let it scroll internally without moving the exported label.
fn visible_frame([x, top, width, height]: [f64; 4], viewport_height: f64, font: f64) -> [f64; 4] {
    let bottom = (top + height).clamp(0., viewport_height);
    let y = top.clamp(0., (bottom - (font * 1.3).ceil()).max(0.));
    [x, y, width, bottom - y]
}

// Leave room for the first glyph when the click is against the bottom or
// right edge. Return the same anchor for export and the input control.
fn placement(
    [x, y]: Pos,
    [left, top, width, height]: Rect,
    font: f32,
    [sx, sy]: [f32; 2],
) -> ([f32; 2], [f64; 4]) {
    let right = left + width;
    let bottom = top + height;
    let x = x.clamp(left, right.saturating_sub(font.ceil() as u32).max(left));
    let y = y.clamp(
        top,
        bottom.saturating_sub((font * 1.3).ceil() as u32).max(top),
    );
    let bounds = [
        x as f32 / sx,
        y as f32 / sy,
        (right - x) as f32 / sx,
        (bottom - y) as f32 / sy,
    ];
    ([x as f32, y as f32], bounds.map(f64::from))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pasted_line_breaks_match_exported_lines() {
        assert_eq!(
            normalize_lines("中\r\n文\r1\u{2028}2\u{2029}3".into()),
            "中\n文\n1\n2\n3"
        );
    }

    #[test]
    fn scrolled_text_field_stays_on_screen_without_shifting_the_label() {
        assert_eq!(
            visible_frame([18., -180., 200., 5200.], 600., 20.),
            [18., 0., 200., 600.]
        );
        assert_eq!(
            visible_frame([18., 599., 200., 110.], 600., 20.),
            [18., 574., 200., 26.]
        );
    }

    #[test]
    fn input_and_export_share_an_anchor_across_display_scales() {
        let (anchor, frame) = placement([240, 180], [120, 90, 520, 390], 44., [2., 1.5]);
        assert_eq!(anchor, [240., 180.]);
        assert_eq!(frame, [120., 120., 200., 200.]);
    }

    #[test]
    fn edge_clicks_and_tiny_crops_remain_inside_the_selection() {
        let (anchor, frame) = placement([199, 199], [100, 100, 100, 100], 40., [2., 2.]);
        assert_eq!(anchor, [160., 148.]);
        assert_eq!(frame, [80., 74., 20., 26.]);
        let (anchor, frame) = placement([15, 10], [10, 8, 6, 3], 22., [1., 1.]);
        assert_eq!(anchor, [10., 8.]);
        assert_eq!(frame, [10., 8., 6., 3.]);
    }
}
