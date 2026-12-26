//! Selection tools, their hit targets and the optional second row.
//! All commands route through Editor::action, just like keyboard shortcuts.

use super::{ACCENT, Action, Editor, LABEL, SCREEN_MARGIN, Tool, Viewport, WHITE, hud};
use crate::{
    events::RecognitionKind,
    platform::keys::primary_label,
    ui::editor::bindings,
    ui::{Icon, ToolButton},
};
use gpui::{
    Bounds, Context, Div, ElementId, MouseButton, Stateful, div, prelude::*, px, rgb, rgba,
};

const BAR_HEIGHT: f32 = 38.;
const PANEL_HEIGHT: f32 = 36.;
const ROW_GAP: f32 = 5.;
const SELECTION_GAP: f32 = 10.;
const BOTTOM_MARGIN: f32 = 12.;
const BAR_PADDING: f32 = 5.;
const DIVIDER_MARGIN: f32 = 4.;
const DIVIDER_WIDTH: f32 = 1.;
const COLORS: [u32; 6] = [0xff5147, 0xffc439, 0x27d39b, 0x388aff, 0xffffff, 0x171d2b];
const WIDTHS: [f32; 4] = [1.5, 3., 5., 8.];

type Button = ToolButton<Action>;

struct ToolRow {
    buttons: &'static [Button],
    divider_before: &'static [Action],
    first_id: usize,
}

// Keep one definition per tool so both layouts share actions, icons and hints.
const SELECT: Button = Button::new(Action::Tool(Tool::Select), Icon::Move, "移动选区");
const RECT: Button = Button::new(Action::Tool(Tool::Rectangle), Icon::Rectangle, "矩形");
const ELLIPSE: Button = Button::new(Action::Tool(Tool::Ellipse), Icon::Ellipse, "椭圆");
const ARROW: Button = Button::new(Action::Tool(Tool::Arrow), Icon::Arrow, "箭头");
const BRUSH: Button = Button::new(Action::Tool(Tool::Brush), Icon::Brush, "画笔");
const TEXT: Button = Button::new(Action::Tool(Tool::Text), Icon::AnnotateText, "文字标注");
const MOSAIC: Button = Button::new(Action::Tool(Tool::Mosaic), Icon::Mosaic, "马赛克");
const COVER: Button = Button::new(Action::Tool(Tool::Cover), Icon::Cover, "实色遮盖");
const OCR: Button = Button::new(
    Action::Recognize(RecognitionKind::Text),
    Icon::Ocr,
    "识别文字",
);
const QR: Button = Button::new(
    Action::Recognize(RecognitionKind::Qr),
    Icon::Qr,
    "读取二维码",
);
const SCROLL: Button = Button::new(Action::Scroll, Icon::Scroll, "长截图");
const UNDO: Button = Button::new(Action::Undo, Icon::Undo, "撤销");
const REDO: Button = Button::new(Action::Redo, Icon::Redo, "重做");
const PIN: Button = Button::new(Action::Pin, Icon::Pin, "贴到桌面");
const SAVE: Button = Button::new(Action::Save, Icon::Save, "保存 PNG");
const COPY: Button = Button::new(Action::Copy, Icon::Copy, "复制");
const CLOSE: Button = Button::new(Action::Close, Icon::Close, "取消");
const MORE: Button = Button::new(Action::More, Icon::More, "更多工具");

const FULL: ToolRow = ToolRow {
    buttons: &[
        PIN, COPY, SAVE, RECT, ELLIPSE, BRUSH, TEXT, ARROW, OCR, MOSAIC, SELECT, COVER, QR, SCROLL,
        UNDO, REDO, CLOSE,
    ],
    divider_before: &[RECT.action, COVER.action, UNDO.action],
    first_id: 0,
};

// Keep the first eleven actions in the same positions when the row collapses.
const PRIMARY: ToolRow = ToolRow {
    buttons: &[
        PIN, COPY, SAVE, RECT, ELLIPSE, BRUSH, TEXT, ARROW, OCR, MOSAIC, SELECT, MORE,
    ],
    divider_before: &[RECT.action],
    first_id: 0,
};
const EXTRA: ToolRow = ToolRow {
    buttons: &[COVER, QR, SCROLL, UNDO, REDO, CLOSE],
    divider_before: &[UNDO.action, CLOSE.action],
    first_id: PRIMARY.buttons.len(),
};

impl ToolRow {
    fn fixed_width(&self) -> f32 {
        2. * (BAR_PADDING + 1.)
            + self.divider_before.len() as f32 * (2. * DIVIDER_MARGIN + DIVIDER_WIDTH)
    }
    fn main(screen_width: f32) -> &'static Self {
        // Only collapse when displaying every tool would shrink hit areas below 28pt.
        if screen_width >= FULL.fixed_width() + 28. * FULL.buttons.len() as f32 + 2. * SCREEN_MARGIN
        {
            &FULL
        } else {
            &PRIMARY
        }
    }
    fn has_more(&self) -> bool {
        self.buttons
            .iter()
            .any(|button| button.action == Action::More)
    }
}

#[cfg(target_os = "macos")]
pub(crate) fn icon_for_action(action: Action) -> Option<Icon> {
    if action == Action::Pick {
        return Some(Icon::ColorPicker);
    }
    FULL.buttons
        .iter()
        .find(|button| button.action == action)
        .map(|button| button.icon)
}

fn tooltip(button: &Button) -> String {
    if !crate::platform::SERVICES.supports(button.action) {
        return format!("{} · 当前平台暂未支持", button.label);
    }
    let shortcut = bindings::key_label(button.action);
    let fixed = match button.action {
        Action::Copy => Some("↵"),
        Action::Redo => Some(primary_label!("Y")),
        Action::Close => Some("Esc"),
        _ => None,
    };
    match (shortcut, fixed) {
        (Some(key), Some(alias)) => format!("{}  {key} / {alias}", button.label),
        (Some(key), None) => format!("{}  {key}", button.label),
        (None, Some(alias)) => format!("{}  {alias}", button.label),
        (None, None) => button.label.into(),
    }
}

fn divider() -> Div {
    div()
        .flex_none()
        .w(px(DIVIDER_WIDTH))
        .h(px(16.))
        .mx(px(DIVIDER_MARGIN))
        .bg(rgba(0xffffff30))
}

struct Placement {
    cell: f32,
    left: f32,
    top: f32,
    tooltip_top: f32,
}

impl Placement {
    fn for_selection(bounds: Bounds<f32>, viewport: &Viewport, height: f32) -> Self {
        let screen = viewport.size;
        let row = ToolRow::main(screen.width);
        let fixed = row.fixed_width();
        let count = row.buttons.len() as f32;
        let cell = ((screen.width - fixed - 2. * SCREEN_MARGIN) / count).clamp(20., 32.);
        let width = cell * count + fixed;
        let left = viewport.floating_x(bounds.right() - width, width);
        // Prefer below the selection, then above, then the bottom of the screen.
        let top = if bounds.bottom() + height + BOTTOM_MARGIN <= screen.height {
            bounds.bottom() + SELECTION_GAP
        } else if bounds.top() >= height + (SELECTION_GAP + SCREEN_MARGIN) {
            bounds.top() - height - SELECTION_GAP
        } else {
            screen.height - height - BOTTOM_MARGIN
        };
        // In long-image detail mode a crop can scroll completely out of view.
        let top = top.clamp(
            SCREEN_MARGIN,
            (screen.height - height - SCREEN_MARGIN).max(SCREEN_MARGIN),
        );
        let tooltip_top = if top + height + 38. < screen.height {
            height + 6.
        } else {
            -34.
        };
        Self {
            cell,
            left,
            top,
            tooltip_top,
        }
    }
}

impl Editor {
    pub(super) fn toolbar(
        &self,
        bounds: Bounds<f32>,
        viewport: &Viewport,
        cx: &Context<Self>,
    ) -> Div {
        let show_options =
            self.reader.is_none() && !matches!(self.tool, Tool::Select | Tool::Cover);
        let main = ToolRow::main(viewport.size.width);
        let expanded = self.more && main.has_more();
        let height = if expanded {
            BAR_HEIGHT * 2. + ROW_GAP
        } else if show_options {
            BAR_HEIGHT + PANEL_HEIGHT + ROW_GAP
        } else {
            BAR_HEIGHT
        };
        let mut placement = Placement::for_selection(bounds, viewport, height);
        // Tall crops leave the toolbar inside the image. Prefer the top edge
        // when the native text view has room to grow below it.
        if placement.top < bounds.bottom()
            && placement.top >= bounds.top()
            && let Some(draft) = &self.pending_text
            && viewport.origin.y + draft.top() / viewport.scale[1] > height + 2. * SCREEN_MARGIN
        {
            placement.top = SCREEN_MARGIN;
            placement.tooltip_top = height + 6.;
        }
        let mut layer = div()
            .absolute()
            .top(px(placement.top))
            .left(px(placement.left))
            .flex()
            .flex_col()
            .items_end()
            .gap(px(ROW_GAP))
            .child(self.tool_row(main, placement.cell, cx));
        if expanded {
            layer = layer.child(self.tool_row(&EXTRA, placement.cell, cx));
        } else if show_options {
            layer = layer.child(self.stroke_options(cx));
        }
        if let Some(action) = self.tooltip
            && let Some(button) = main
                .buttons
                .iter()
                .chain(EXTRA.buttons.iter().filter(|_| expanded))
                .find(|button| button.action == action)
        {
            layer = layer.child(
                hud()
                    .absolute()
                    .right_0()
                    .top(px(placement.tooltip_top))
                    .px(px(11.))
                    .py(px(5.))
                    .child(if self.reader.is_some() && button.action == Action::Copy {
                        concat!("复制所选文字  ", primary_label!("C")).to_owned()
                    } else {
                        self.tool_label(button)
                    }),
            );
        }
        layer
    }

    fn tool_label(&self, button: &Button) -> String {
        if button.action == Action::Scroll
            && let Some(review) = self.review
        {
            let label = match review {
                super::Review::Overview => "查看长图细节",
                super::Review::Detail(_) => "长图全览",
            };
            return match bindings::key_label(Action::Scroll) {
                Some(key) => format!("{label}  {key} / 空格"),
                None => format!("{label}  空格"),
            };
        }
        if button.action == Action::Scroll
            && let Some(reason) = self.scroll_unavailable()
        {
            return reason.to_owned();
        }
        tooltip(button)
    }

    fn tool_row(&self, row: &ToolRow, cell: f32, cx: &Context<Self>) -> Div {
        let mut bar = hud()
            .h(px(BAR_HEIGHT))
            .px(px(BAR_PADDING))
            .cursor_default()
            // Prevent button presses from starting a new selection under the bar.
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());
        for (index, button) in row.buttons.iter().copied().enumerate() {
            if row.divider_before.contains(&button.action) {
                bar = bar.child(divider());
            }
            bar = bar.child(self.tool_button(button, row.first_id + index, cell, cx));
        }
        bar
    }

    fn tool_button(
        &self,
        button: Button,
        id: usize,
        cell: f32,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let Button { action, icon, .. } = button;
        // OCR temporarily takes over from the last drawing tool, including Cover.
        let active = if self.reader.is_some() {
            OCR.action
        } else {
            Action::Tool(self.tool)
        };
        let selected =
            action == active || (action == Action::More && (self.more || active == COVER.action));
        let unavailable = (action == Action::Scroll)
            .then(|| self.scroll_unavailable())
            .flatten();
        let disabled = unavailable.is_some()
            || !crate::platform::SERVICES.supports(action)
            || (action == Action::Undo
                && !self.annotations.can_undo()
                && self.pending_text.is_none())
            || (action == Action::Redo && !self.annotations.can_redo());
        let color = if disabled {
            0x86888E
        } else if action == Action::Copy {
            WHITE
        } else {
            LABEL
        };
        let hover = if action == Action::Copy {
            0x3279E9FF
        } else {
            0xFFFFFF32
        };
        div()
            .id(("tool", id))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .w(px(cell))
            .h(px(28.))
            .gap(px(4.))
            .text_color(rgb(color))
            .cursor_pointer()
            .rounded(px(6.))
            .aria_label(self.tool_label(&button))
            .when(selected, |b| b.bg(rgba(0xFFFFFF22)))
            .when(action == Action::Copy, |b| b.bg(rgb(ACCENT)))
            .hover(|s| s.bg(rgba(hover)))
            .on_hover(cx.listener(move |editor, over: &bool, _, cx| {
                if *over {
                    editor.tooltip = Some(action);
                } else if editor.tooltip == Some(action) {
                    editor.tooltip = None;
                }
                cx.notify();
            }))
            .on_click(cx.listener(move |editor, _, window, cx| {
                cx.stop_propagation();
                if !disabled {
                    editor.action(action, window, cx);
                }
            }))
            .child(icon.element(color, 16.))
    }

    fn stroke_options(&self, cx: &Context<Self>) -> Div {
        let mut panel = hud()
            .px(px(8.))
            .h(px(PANEL_HEIGHT))
            .gap(px(6.))
            .cursor_default()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());
        if self.tool != Tool::Mosaic {
            for (index, color) in COLORS.into_iter().enumerate() {
                let border = if color == self.color {
                    0xffffffff
                } else {
                    0xffffff40
                };
                panel = panel.child(
                    Self::option(("swatch", index), Action::Color(color), cx)
                        .size(px(20.))
                        .rounded_full()
                        .border_1()
                        .border_color(rgba(border))
                        .child(div().size(px(14.)).rounded_full().bg(rgb(color))),
                );
            }
            panel = panel.child(divider());
        }
        for (index, width) in WIDTHS.into_iter().enumerate() {
            panel = panel.child(
                Self::option(("width", index), Action::Width(width), cx)
                    .size(px(24.))
                    .rounded(px(5.))
                    .when(self.width == width, |b| b.bg(rgb(ACCENT)))
                    .child(
                        div()
                            .size(px(2. * width + 1.))
                            .bg(rgb(WHITE))
                            .rounded_full(),
                    ),
            );
        }
        panel
    }

    fn option(id: impl Into<ElementId>, action: Action, cx: &Context<Self>) -> Stateful<Div> {
        div()
            .id(id)
            .flex()
            .justify_center()
            .items_center()
            .cursor_pointer()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |editor, _, window, cx| {
                    cx.stop_propagation();
                    editor.action(action, window, cx);
                }),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{point, size};

    #[test]
    fn both_layouts_start_with_the_same_actions_and_icons() {
        let expected = [
            (Action::Pin, Icon::Pin),
            (Action::Copy, Icon::Copy),
            (Action::Save, Icon::Save),
            (Action::Tool(Tool::Rectangle), Icon::Rectangle),
            (Action::Tool(Tool::Ellipse), Icon::Ellipse),
            (Action::Tool(Tool::Brush), Icon::Brush),
            (Action::Tool(Tool::Text), Icon::AnnotateText),
            (Action::Tool(Tool::Arrow), Icon::Arrow),
            (Action::Recognize(RecognitionKind::Text), Icon::Ocr),
            (Action::Tool(Tool::Mosaic), Icon::Mosaic),
            (Action::Tool(Tool::Select), Icon::Move),
        ];
        for row in [&FULL, &PRIMARY] {
            for (button, pair) in row.buttons[..expected.len()].iter().zip(expected) {
                assert_eq!((button.action, button.icon), pair);
                assert!(!button.label.is_empty());
            }
        }
        assert_eq!(&PRIMARY.buttons[expected.len()..], &[MORE]);
        assert_eq!(&FULL.buttons[expected.len()..], EXTRA.buttons);
        assert_eq!(EXTRA.buttons, &[COVER, QR, SCROLL, UNDO, REDO, CLOSE]);
    }

    #[test]
    fn toolbar_fits_the_screen_and_prefers_the_space_below() {
        let bounds = Bounds::new(point(224., 105.), size(672., 420.));
        let mut screen = Viewport::new(size(1120., 700.), [1120, 700], false);
        let below = Placement::for_selection(bounds, &screen, BAR_HEIGHT);
        assert_eq!(below.cell, 32.);
        assert_eq!(below.left, 313.);
        assert_eq!(below.top, 535.);
        for width in [320., 375., 400., 480., 526., 527., 540., 1120.] {
            screen.size.width = width;
            let bar = Placement::for_selection(bounds, &screen, BAR_HEIGHT);
            let row = ToolRow::main(width);
            let bar_width = row.fixed_width() + row.buttons.len() as f32 * bar.cell;
            assert!(bar.left >= 6. && bar.left + bar_width <= width - 6. + 0.01);
        }
        screen.size.height = 540.;
        assert_eq!(
            Placement::for_selection(bounds, &screen, BAR_HEIGHT).top,
            57.
        );
        let full_screen = Bounds::new(point(0., 0.), screen.size);
        assert_eq!(
            Placement::for_selection(full_screen, &screen, BAR_HEIGHT).top,
            490.
        );
    }

    #[test]
    fn long_image_toolbar_remains_reachable_when_crop_scrolls_offscreen() {
        let viewport = Viewport::new(size(1120., 700.), [1120, 700], false);
        for y in [-2000., -360., 123., 700., 1300.] {
            let crop = Bounds::new(point(250., y), size(120., 340.));
            let bar = Placement::for_selection(crop, &viewport, BAR_HEIGHT);
            assert!(bar.top >= 0. && bar.top + BAR_HEIGHT <= viewport.size.height);
        }
    }

    #[test]
    fn full_row_exposes_every_tool_once_and_narrow_layout_keeps_access() {
        assert!(!ToolRow::main(1120.).has_more());
        assert!(ToolRow::main(400.).has_more());
        for button in FULL.buttons {
            assert_eq!(
                PRIMARY
                    .buttons
                    .iter()
                    .chain(EXTRA.buttons)
                    .filter(|b| b.action == button.action)
                    .count(),
                1
            );
            assert_eq!(
                FULL.buttons
                    .iter()
                    .filter(|b| b.action == button.action)
                    .count(),
                1
            );
        }
        assert_eq!(
            FULL.buttons.len() + 1,
            PRIMARY.buttons.len() + EXTRA.buttons.len()
        );
    }

    #[test]
    fn tooltip_and_command_dispatch_agree_on_platform_support() {
        for button in [&TEXT, &OCR, &PIN, &SCROLL] {
            let enabled = crate::platform::SERVICES.supports(button.action);
            assert!(enabled);
            assert_eq!(tooltip(button).contains("暂未支持"), !enabled);
        }
        assert!(crate::platform::SERVICES.supports(COPY.action));
        assert!(crate::platform::SERVICES.supports(SAVE.action));
    }

    #[test]
    fn hover_text_tracks_changes_and_cleared_bindings() {
        let (button, key) = if crate::platform::SERVICES.supports(TEXT.action) {
            (&TEXT, "t")
        } else {
            (&RECT, "r")
        };
        let index = (0..bindings::COUNT)
            .find(|&i| bindings::default_binding(i) == key)
            .unwrap();
        assert_eq!(
            tooltip(button),
            format!("{}  {}", button.label, key.to_ascii_uppercase())
        );
        bindings::set(index, "ctrl-alt-f3").unwrap();
        assert_eq!(
            tooltip(button),
            format!(
                "{}  {}",
                button.label,
                crate::platform::keys::display("ctrl-alt-f3")
            )
        );
        bindings::set(index, "").unwrap();
        assert_eq!(tooltip(button), button.label);
        bindings::reset();
    }
}
