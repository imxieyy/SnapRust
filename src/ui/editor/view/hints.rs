//! Passive help for the current screenshot. Only the editor renders these
//! elements, so they never become part of the underlying image or its export.
use super::{Editor, WHITE};
use crate::{
    platform::keys::primary_label,
    ui::{editor::bindings, toolbar::selection},
};
use gpui::{Bounds, Div, SharedString, Size, div, prelude::*, px, rgb, rgba};

const INSET: f32 = 16.;
const ROW_HEIGHT: f32 = 18.;
const PADDING: f32 = 6.;
const COLUMN_GAP: f32 = 12.;

struct Hint {
    key: SharedString,
    label: &'static str,
}

impl Hint {
    fn new(key: impl Into<SharedString>, label: &'static str) -> Self {
        Self {
            key: key.into(),
            label,
        }
    }

    fn key_width(&self) -> f32 {
        self.key
            .chars()
            .map(|c| if c.is_ascii() { 9. } else { 14. })
            .sum()
    }
}

fn edit_keys() -> Vec<Hint> {
    use selection::{COPY, COVER, OCR, PIN, SAVE, TEXT};
    let mut hints = Vec::with_capacity(7);
    for (button, label) in [
        (PIN, "贴图"),
        (COPY, "复制"),
        (SAVE, "保存"),
        (OCR, "OCR"),
        (TEXT, "文字"),
        (COVER, "遮盖"),
    ] {
        if let Some(key) = bindings::key_label(button.action) {
            hints.push(Hint::new(key, label));
        } else if button == COPY {
            // Return stays available even if the configurable copy key was cleared.
            hints.push(Hint::new("↵", label));
        }
    }
    hints
}

// Each shortcut occupies one line. Reserve a line for Escape and never
// split a custom chord across rows, even in a small editor window.
fn fit(hints: &mut Vec<Hint>, escape: &'static str, available: Size<f32>) -> f32 {
    let escape = Hint::new("Esc", escape);
    let mut key_width = escape.key_width();
    let mut label_width = escape.label.chars().count() as f32 * 12.;
    let mut height = 2. * PADDING + ROW_HEIGHT;
    hints.retain(|hint| {
        let key = key_width.max(hint.key_width());
        let label = label_width.max(hint.label.chars().count() as f32 * 12.);
        if key + COLUMN_GAP + label + 20. > available.width
            || height + ROW_HEIGHT > available.height
        {
            return false;
        }
        key_width = key;
        label_width = label;
        height += ROW_HEIGHT;
        true
    });
    hints.push(escape);
    key_width + COLUMN_GAP + label_width + 20.
}

fn bottom_offset(screen: Size<f32>, strip: Size<f32>, toolbar: Option<Bounds<f32>>) -> f32 {
    if let Some(bar) = toolbar
        && bar.left() < INSET + strip.width + 8.
        && bar.bottom() + 8. > screen.height - INSET - strip.height
    {
        return (screen.height - bar.top() + 8.).min(screen.height - strip.height);
    }
    INSET
}

// Two plain text columns share a line height. No interactive button or
// per-key view is created, and every label stays aligned with its shortcut.
fn text_columns(hints: &[Hint]) -> (String, String) {
    let mut keys = String::new();
    let mut labels = String::new();
    for (i, hint) in hints.iter().enumerate() {
        if i > 0 {
            keys.push('\n');
            labels.push('\n');
        }
        keys.push_str(&hint.key);
        labels.push_str(hint.label);
    }
    (keys, labels)
}

impl Editor {
    fn current_hints(&self) -> (Vec<Hint>, &'static str) {
        if self.toolbar_order.editing() {
            (
                vec![Hint::new("← →", "移动"), Hint::new("↵", "完成")],
                "结束排序",
            )
        } else if self.pending_text.is_some() {
            (
                vec![Hint::new("↵", "确认"), Hint::new("Shift+↵", "换行")],
                "取消输入",
            )
        } else if let Some(reader) = &self.reader {
            let copy = if reader.has_text() {
                "复制所选"
            } else {
                "复制"
            };
            (
                vec![
                    Hint::new("拖动", "选字"),
                    Hint::new(primary_label!("C"), copy),
                    Hint::new(primary_label!("A"), "识别全部"),
                ],
                "返回",
            )
        } else if self.more {
            (vec![], "收起更多")
        } else if self.mark_drag.is_some() {
            (vec![Hint::new("松开", "确认调整")], "取消调整")
        } else if self.drag.is_some() || self.draft.is_some() {
            (vec![Hint::new("松开", "确认")], "取消本次操作")
        } else if self.crop.is_none() {
            (
                vec![
                    Hint::new("拖动", "框选"),
                    Hint::new("单击", "选窗口"),
                    Hint::new(primary_label!("A"), "全屏"),
                ],
                "取消",
            )
        } else if self.selected_mark.is_some() {
            (
                vec![Hint::new("方向键", "微调"), Hint::new("Delete", "删除")],
                "取消选中",
            )
        } else {
            (edit_keys(), "退出")
        }
    }

    pub(super) fn shortcut_strip(&self, screen: Size<f32>, toolbar: Option<Bounds<f32>>) -> Div {
        let (mut hints, escape) = self.current_hints();
        let mut available = screen.map(|n| n - 2. * INSET);
        let width = fit(&mut hints, escape, available);
        let mut height = 2. * PADDING + ROW_HEIGHT * hints.len() as f32;
        if let Some(bar) = toolbar
            && bar.left() < INSET + width + 8.
            && bar.bottom() + 8. > screen.height - INSET - height
            && bar.top() < height + 8.
        {
            // Use whichever side of the toolbar has room for more lines.
            available.height = (bar.top() - 8.).max(screen.height - bar.bottom() - INSET - 8.);
            let count = ((available.height - 2. * PADDING) / ROW_HEIGHT) as usize;
            let last = hints.pop().expect("Escape is always present");
            hints.truncate(count.saturating_sub(1));
            hints.push(last);
            height = 2. * PADDING + ROW_HEIGHT * hints.len() as f32;
        }
        let (keys, labels) = text_columns(&hints);
        div()
            .absolute()
            .left(px(INSET))
            .bottom(px(bottom_offset(
                screen,
                gpui::size(width, height),
                toolbar,
            )))
            .flex()
            .gap(px(COLUMN_GAP))
            .px(px(10.))
            .py(px(PADDING))
            .text_color(rgb(WHITE))
            .text_size(px(12.))
            .line_height(px(ROW_HEIGHT))
            .bg(rgba(0x191919d6))
            .rounded(px(5.))
            .whitespace_nowrap()
            .hover(|style| style.opacity(0.28))
            .child(div().child(keys))
            .child(div().child(labels))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{point, size};

    #[test]
    fn strip_tracks_custom_keys_and_never_suggests_an_unbound_action() {
        let slot = |button: selection::Button| bindings::index(button.action).unwrap();
        bindings::set(slot(selection::PIN), "alt-f12").unwrap();
        bindings::set(slot(selection::COPY), "").unwrap();
        bindings::set(slot(selection::SAVE), "").unwrap();
        let hints = edit_keys();
        bindings::reset();
        assert_eq!(
            hints[0].key.as_ref(),
            crate::platform::keys::display("alt-f12")
        );
        assert_eq!(hints[1].key.as_ref(), "↵");
        assert!(!hints.iter().any(|hint| hint.label == "保存"));
    }

    #[test]
    fn narrow_screens_keep_escape_and_avoid_the_bottom_toolbar() {
        let mut hints = edit_keys();
        let width = fit(&mut hints, "退出", size(288., 120.));
        assert!(width <= 288.);
        assert_eq!(hints.len(), 6);
        let (keys, labels) = text_columns(&hints);
        assert_eq!(keys.lines().count(), hints.len());
        assert_eq!(labels.lines().count(), hints.len());
        assert_eq!(labels.lines().last(), Some("退出"));
        assert_eq!(hints.last().unwrap().key.as_ref(), "Esc");
        let bar = Bounds::new(point(6., 390.), size(308., 78.));
        let bottom = bottom_offset(size(320., 480.), size(width, 120.), Some(bar));
        assert!(480. - bottom < bar.top());
        assert_eq!(
            bottom_offset(size(320., 700.), size(width, 120.), Some(bar)),
            INSET
        );
    }
}
