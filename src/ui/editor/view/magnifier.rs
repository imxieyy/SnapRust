//! Sample the original pixels and show the shortcut for the active capture mode.

use super::{Action, Editor, LABEL, StartMode, Viewport, WHITE, area, hud};
use crate::ui::Icon;
use crate::ui::editor::bindings;
use gpui::{
    Bounds, Div, SharedString, Stateful, canvas, div, fill, point, prelude::*, px, rgb, rgba, size,
};

const COLUMNS: usize = 11;
const ROWS: usize = 7;
const CELL: f32 = 10.;
const WIDTH: f32 = COLUMNS as f32 * CELL;
const HEIGHT: f32 = ROWS as f32 * CELL;
const POINTER_GAP: f32 = 21.;

struct Hint {
    icon: Icon,
    key: SharedString,
    label: SharedString,
}

impl Hint {
    fn new(icon: Icon, key: impl Into<SharedString>, label: impl Into<SharedString>) -> Self {
        Self {
            icon,
            key: key.into(),
            label: label.into(),
        }
    }

    fn for_mode(mode: StartMode, practice: bool) -> Option<Self> {
        Some(match mode {
            StartMode::Select if practice => {
                let key = bindings::key_label(Action::Pin)?;
                let label = format!("示例练习，按 {key} 贴图");
                Self::new(Icon::Pin, key, label)
            }
            StartMode::Select | StartMode::Full => {
                let key = bindings::key_label(Action::Pick)?;
                let label = format!("按 {key} 复制色值");
                Self::new(Icon::Copy, key, label)
            }
            StartMode::Color => {
                let key = bindings::key_label(Action::Pick).unwrap_or_else(|| "↵".into());
                let label = format!("点按或按 {key} 复制色值，Esc 取消");
                Self::new(Icon::ColorPicker, key, label)
            }
            StartMode::Ocr => Self::new(Icon::Ocr, "↵", "识别文字"),
            StartMode::AnnotateText => Self::new(Icon::AnnotateText, "↵", "文字标注"),
            StartMode::Qr => Self::new(Icon::Qr, "↵", "识别二维码"),
            StartMode::Redact => Self::new(Icon::Redact, "↵", "遮盖敏感信息，请手动复核"),
            StartMode::Pin => Self::new(Icon::Pin, "↵", "贴到桌面"),
            StartMode::Save => Self::new(Icon::Save, "↵", "保存 PNG"),
            StartMode::Copy => Self::new(Icon::Copy, "↵", "复制图片"),
        })
    }

    fn extra_width(&self) -> f32 {
        self.key.chars().count().saturating_sub(1) as f32 * 11.
    }

    fn render(self) -> Stateful<Div> {
        let key_width = 18. + self.extra_width();
        div()
            .id("loupe-action")
            .aria_label(self.label)
            .flex()
            .items_center()
            .gap(px(5.))
            .child(self.icon.element(0xc6c9d0, 13.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_center()
                    .w(px(key_width))
                    .h(px(16.))
                    .rounded(px(4.))
                    .border_1()
                    .border_color(rgba(0xffffff30))
                    .bg(rgba(0xffffff12))
                    .text_color(rgb(LABEL))
                    .text_size(px(11.))
                    .line_height(px(13.))
                    .child(self.key),
            )
    }
}

impl Editor {
    fn pixel_grid(&self) -> Div {
        let [x, y] = self.pointer;
        let [left, top, width, height] = self.capture.image.bounds();
        let mut sample = Vec::with_capacity(COLUMNS * ROWS);
        let center_x = (COLUMNS / 2) as i32;
        let center_y = (ROWS / 2) as i32;
        // Repeat the edge pixel when the loupe straddles a screen boundary.
        for row in -center_y..=center_y {
            for col in -center_x..=center_x {
                let u = x.saturating_add_signed(col).clamp(left, left + width - 1);
                let v = y.saturating_add_signed(row).clamp(top, top + height - 1);
                let [r, g, b, _] = self.capture.image.get_pixel(u, v).0;
                sample.push(u32::from_be_bytes([0, r, g, b]));
            }
        }
        let grid = canvas(
            |_, _, _| (),
            move |bounds, _, window, _| {
                for (index, color) in sample.into_iter().enumerate() {
                    let offset = point(
                        px((index % COLUMNS) as f32 * CELL),
                        px((index / COLUMNS) as f32 * CELL),
                    );
                    let cell = Bounds::new(bounds.origin + offset, size(px(CELL), px(CELL)));
                    window.paint_quad(fill(cell, rgb(color)));
                }
            },
        )
        .w(px(WIDTH))
        .h(px(HEIGHT));
        let left = center_x as f32 * CELL;
        let top = center_y as f32 * CELL;
        div()
            .relative()
            .child(grid)
            .child(
                area(left - 1., top - 1., CELL + 2., CELL + 2.)
                    .border_1()
                    .border_color(rgb(WHITE)),
            )
            .child(
                area(left, top, CELL, CELL)
                    .border_1()
                    .border_color(rgb(0x101320)),
            )
    }

    pub(super) fn magnifier(&self, viewport: &Viewport) -> Div {
        let pointer = viewport.position(self.pointer);
        let hint = Hint::for_mode(self.mode, self.capture.practice);
        let extra = hint.as_ref().map_or(0., Hint::extra_width);
        let left = if pointer.x + 147. + extra > viewport.size.width {
            pointer.x - 143. - extra
        } else {
            pointer.x + POINTER_GAP
        };
        let top = if pointer.y + 135. > viewport.size.height {
            pointer.y - 125.
        } else {
            pointer.y + POINTER_GAP
        };
        hud()
            .absolute()
            .flex_col()
            .gap(px(4.))
            .p(px(5.))
            .left(px(left))
            .top(px(top))
            .child(self.pixel_grid())
            .child(
                div()
                    .flex()
                    .w(px(WIDTH + extra))
                    .items_center()
                    .h(px(20.))
                    .justify_between()
                    .child(self.color_at_pointer())
                    .children(hint.map(Hint::render)),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn practice_and_picker_hints_follow_custom_keys() {
        let pin = (0..bindings::COUNT)
            .find(|&i| bindings::default_binding(i) == "p")
            .unwrap();
        let pick = (0..bindings::COUNT)
            .find(|&i| bindings::default_binding(i) == "c")
            .unwrap();
        bindings::set(pin, "alt-f12").unwrap();
        bindings::set(pick, "").unwrap();
        let hint = Hint::for_mode(StartMode::Select, true).unwrap();
        assert_eq!(hint.key.as_ref(), crate::platform::keys::display("alt-f12"));
        assert!(hint.extra_width() > 0.);
        assert!(Hint::for_mode(StartMode::Select, false).is_none());
        assert_eq!(
            Hint::for_mode(StartMode::Color, false)
                .unwrap()
                .key
                .as_ref(),
            "↵"
        );
        bindings::reset();
    }
}
