//! Passive help for the current screenshot. Only the editor renders these
//! elements, so they never become part of the underlying image or its export.
use super::{Editor, hud};
use crate::{
    platform::keys::primary_label,
    ui::{editor::bindings, toolbar::selection},
};
use gpui::{Bounds, Div, SharedString, Size, div, prelude::*, px, rgba};

const INSET: f32 = 16.;
const HEIGHT: f32 = 34.;
const GAP: f32 = 14.;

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

    // A conservative fit for custom modifier combinations, without measuring
    // or wrapping each label during a drag.
    fn width(&self) -> f32 {
        let key = self
            .key
            .chars()
            .map(|c| if c.is_ascii() { 9. } else { 14. })
            .sum::<f32>();
        (key + 12.).max(22.) + 5. + self.label.chars().count() as f32 * 12.
    }

    fn render(self) -> Div {
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(5.))
            .child(
                div()
                    .flex()
                    .justify_center()
                    .items_center()
                    .min_w(px(22.))
                    .h(px(20.))
                    .px(px(5.))
                    .rounded(px(4.))
                    .bg(rgba(0xffffff21))
                    .child(self.key),
            )
            .child(self.label)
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

// Reserve Escape before fitting complete key/label pairs on narrow screens.
fn fit(hints: &mut Vec<Hint>, escape: &'static str, available: f32) -> f32 {
    let escape = Hint::new("Esc", escape);
    let mut width = 22. + escape.width();
    hints.retain(|hint| {
        let next = width + GAP + hint.width();
        if next > available {
            return false;
        }
        width = next;
        true
    });
    hints.push(escape);
    width
}

fn bottom_offset(screen: Size<f32>, width: f32, toolbar: Option<Bounds<f32>>) -> f32 {
    if let Some(bar) = toolbar
        && bar.left() < INSET + width + 8.
        && bar.bottom() + 8. > screen.height - INSET - HEIGHT
    {
        return (screen.height - bar.top() + 8.).min(screen.height - HEIGHT);
    }
    INSET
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
                    Hint::new(primary_label!("A"), "全选"),
                ],
                "返回",
            )
        } else if self.mark_drag.is_some() {
            (vec![Hint::new("松开", "确认调整")], "取消调整")
        } else if self.drag.is_some() || self.draft.is_some() {
            (vec![Hint::new("松开", "确认")], "退出截图")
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
        let width = fit(&mut hints, escape, screen.width - 2. * INSET);
        hud()
            .absolute()
            .left(px(INSET))
            .bottom(px(bottom_offset(screen, width, toolbar)))
            .h(px(HEIGHT))
            .px(px(10.))
            .gap(px(GAP))
            .whitespace_nowrap()
            .hover(|style| style.opacity(0.28))
            .children(hints.into_iter().map(Hint::render))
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
        let width = fit(&mut hints, "退出", 288.);
        assert!(width <= 288.);
        assert_eq!(hints.last().unwrap().key.as_ref(), "Esc");
        let bar = Bounds::new(point(6., 390.), size(308., 78.));
        let bottom = bottom_offset(size(320., 480.), width, Some(bar));
        assert!(480. - bottom < bar.top());
        assert_eq!(bottom_offset(size(320., 700.), width, Some(bar)), INSET);
    }
}
