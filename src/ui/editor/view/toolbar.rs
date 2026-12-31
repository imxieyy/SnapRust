//! Selection tools, their hit targets and the optional second row.
//! All commands route through Editor::action, just like keyboard shortcuts.

use super::{ACCENT, Action, Editor, LABEL, SCREEN_MARGIN, Tool, Viewport, WHITE, hud};
use crate::{
    platform::keys::primary_label,
    ui::{
        editor::{DEFAULT_COVER_COLOR, bindings},
        toolbar::{Edit, Order, selection::*},
    },
};
use gpui::{
    Bounds, Context, Div, ElementId, MouseButton, Stateful, Window, div, prelude::*, px, rgb, rgba,
};

const BAR_HEIGHT: f32 = 38.;
const PANEL_HEIGHT: f32 = 36.;
const PANEL_PADDING: f32 = 8.;
const ROW_GAP: f32 = 5.;
const SELECTION_GAP: f32 = 10.;
const BOTTOM_MARGIN: f32 = 12.;
const BAR_PADDING: f32 = 5.;
const DIVIDER_MARGIN: f32 = 4.;
const DIVIDER_WIDTH: f32 = 1.;
const COLORS: [u32; 12] = [
    0x000000,
    DEFAULT_COVER_COLOR,
    0x9299a5,
    0xffffff,
    0xff5147,
    0xff9138,
    0xffc439,
    0x27d39b,
    0x32d5ff,
    0x388aff,
    0xa579ff,
    0xff6399,
];
const WIDTHS: [f32; 4] = [1.5, 3., 5., 8.];

struct ToolRow {
    count: usize,
    divider_before: &'static [usize],
}

const PRIMARY_COUNT: usize = 11;

// Dividers belong to fixed slots. Moving a button never changes the bar width.
const FULL: ToolRow = ToolRow {
    count: BUTTONS.len(),
    divider_before: &[3, 6, 14],
};
const PRIMARY: ToolRow = ToolRow {
    count: PRIMARY_COUNT + 1,
    divider_before: &[9],
};
const EXTRA: ToolRow = ToolRow {
    count: BUTTONS.len() - PRIMARY_COUNT,
    divider_before: &[3],
};

fn button_rows(order: &Order, compact: bool) -> (Vec<Button>, Vec<Button>) {
    let mut buttons = order.buttons(BUTTONS);
    if !compact {
        return (buttons, vec![]);
    }
    // Fold from the left so the rightmost actions stay under the pointer.
    // When arranging, show the exact saved order without promoting direct actions.
    let mut extra = Vec::with_capacity(EXTRA.count);
    buttons.retain(|button| {
        if extra.len() == EXTRA.count || (!order.editing() && DIRECT.contains(button)) {
            return true;
        }
        extra.push(*button);
        false
    });
    buttons.insert(0, MORE);
    (buttons, extra)
}

impl ToolRow {
    fn fixed_width(&self) -> f32 {
        2. * (BAR_PADDING + 1.)
            + self.divider_before.len() as f32 * (2. * DIVIDER_MARGIN + DIVIDER_WIDTH)
    }
    fn main(screen_width: f32) -> &'static Self {
        // Only collapse when displaying every tool would shrink hit areas below 28pt.
        if screen_width >= FULL.fixed_width() + 28. * FULL.count as f32 + 2. * SCREEN_MARGIN {
            &FULL
        } else {
            &PRIMARY
        }
    }
    fn has_more(&self) -> bool {
        self.count == PRIMARY.count
    }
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
        let count = row.count as f32;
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
        window: &Window,
        cx: &Context<Self>,
    ) -> (Div, Bounds<f32>) {
        let arranging = self.toolbar_order.editing();
        let main = ToolRow::main(viewport.size.width);
        let (buttons, extra) = button_rows(&self.toolbar_order, main.has_more());
        let expanded = (self.more || arranging) && main.has_more();
        let options =
            (!expanded && !arranging && self.reader.is_none() && self.style_tool() != Tool::Select)
                .then(|| self.style_options(main.has_more(), window, cx));
        let mut height = if expanded {
            BAR_HEIGHT * 2. + ROW_GAP
        } else if let Some((_, panel_height)) = &options {
            BAR_HEIGHT + panel_height + ROW_GAP
        } else {
            BAR_HEIGHT
        };
        if arranging {
            height += PANEL_HEIGHT + ROW_GAP;
        }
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
        let active = if self.reader.is_some() {
            OCR.action
        } else {
            Action::Tool(self.style_tool())
        };
        let show_more = expanded || extra.iter().any(|b| b.action == active);
        let selected = |b: &Button| match self.toolbar_order.selected() {
            Some(icon) => b.icon == icon,
            None => b.action == active || (b.action == Action::More && show_more),
        };
        let mut layer = div()
            .absolute()
            .top(px(placement.top))
            .left(px(placement.left))
            .flex()
            .flex_col()
            .items_end()
            .gap(px(ROW_GAP))
            .child(self.tool_row(main, &buttons, selected, placement.cell, window, cx));
        if expanded {
            layer = layer.child(
                self.tool_row(&EXTRA, &extra, selected, placement.cell, window, cx)
                    .self_start(),
            );
        } else if let Some((panel, _)) = options {
            layer = layer.child(panel);
        }
        if let Some(icon) = self.toolbar_order.selected() {
            layer = layer.child(
                hud()
                    .h(px(PANEL_HEIGHT))
                    .px(px(6.))
                    .gap(px(8.))
                    .cursor_default()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
                    .child(icon.element(WHITE, 16.))
                    .child("排序")
                    .child(self.toolbar_order.controls(cx, Self::arrange)),
            );
        }
        let tip = if arranging && self.toolbar_order.unsaved() {
            Some("顺序仅本次有效，请检查设置目录权限后重试".to_owned())
        } else if let Some(action) = self.tooltip
            && let Some(button) = buttons
                .iter()
                .chain(extra.iter().filter(|_| expanded))
                .find(|button| button.action == action)
        {
            Some(if arranging {
                if action == Action::More {
                    "完成排序".to_owned()
                } else {
                    format!("移至「{}」位置", button.label)
                }
            } else {
                let mut label = if self.reader.is_some() && action == Action::Copy {
                    concat!("复制所选文字  ", primary_label!("C")).to_owned()
                } else {
                    self.tool_label(button)
                };
                if action != Action::More {
                    label.push_str(" · 右键排序");
                }
                label
            })
        } else {
            None
        };
        let width = main.fixed_width() + placement.cell * main.count as f32;
        let mut frame = Bounds::new(
            gpui::point(placement.left, placement.top),
            gpui::size(width, height),
        );
        if let Some(tip) = tip {
            frame = frame.union(&Bounds::new(
                gpui::point(placement.left, placement.top + placement.tooltip_top),
                gpui::size(width, 30.),
            ));
            layer = layer.child(
                hud()
                    .absolute()
                    .right_0()
                    .max_w(px(width))
                    .top(px(placement.tooltip_top))
                    .px(px(11.))
                    .py(px(5.))
                    .child(div().truncate().child(tip)),
            );
        }
        (layer, frame)
    }

    pub(in crate::ui::editor) fn arrange(
        &mut self,
        edit: Edit,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.toolbar_order.edit(edit);
        self.tooltip = None;
        cx.notify();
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
        let mut label = tooltip(button);
        if button.action == SELECT.action {
            label.push_str(" · Delete 删除");
        } else if button.action == TEXT.action {
            label.push_str(" · 双击文字修改");
        }
        label
    }

    fn tool_row(
        &self,
        row: &ToolRow,
        buttons: &[Button],
        selected: impl Fn(&Button) -> bool,
        cell: f32,
        window: &Window,
        cx: &Context<Self>,
    ) -> Div {
        debug_assert_eq!(buttons.len(), row.count);
        let mut bar = hud()
            .h(px(BAR_HEIGHT))
            .px(px(BAR_PADDING))
            .cursor_default()
            // Prevent button presses from starting a new selection under the bar.
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation());
        for (index, button) in buttons.iter().copied().enumerate() {
            if row.divider_before.contains(&index) {
                bar = bar.child(divider());
            }
            bar = bar.child(self.tool_button(button, selected(&button), cell, window, cx));
        }
        bar
    }

    fn tool_button(
        &self,
        button: Button,
        selected: bool,
        cell: f32,
        window: &Window,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let Button { action, icon, .. } = button;
        let arranging = self.toolbar_order.editing();
        let unavailable = (action == Action::Scroll)
            .then(|| self.scroll_unavailable())
            .flatten();
        let disabled = unavailable.is_some()
            || !crate::platform::SERVICES.supports(action)
            || (action == Action::Undo && !self.history_available(window, false))
            || (action == Action::Redo && !self.history_available(window, true));
        let color = if disabled && !arranging {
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
            .id(icon.id())
            .debug_selector(|| icon.id().to_owned())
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
            .when(
                if arranging {
                    selected
                } else {
                    action == Action::Copy
                },
                |b| b.bg(rgb(ACCENT)),
            )
            .hover(|s| s.bg(rgba(hover)))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |editor, _, window, cx| {
                    cx.stop_propagation();
                    if action == Action::More || editor.mark_drag.is_some() {
                        return;
                    }
                    if editor.pending_text.is_some() {
                        editor.commit_text(None, window);
                    }
                    editor.toolbar_order.select(icon);
                    editor.tooltip = None;
                    cx.notify();
                }),
            )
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
                if editor.toolbar_order.editing() {
                    let edit = if action == Action::More {
                        Edit::Done
                    } else {
                        Edit::Place(icon)
                    };
                    editor.arrange(edit, window, cx);
                } else if !disabled
                    || (editor.pending_text.is_some()
                        && matches!(action, Action::Undo | Action::Redo))
                {
                    // Native typing can change availability between GPUI
                    // frames. The draft's undo manager rechecks on click.
                    editor.action(action, window, cx);
                }
            }))
            .child(icon.element(color, 16.))
    }

    fn style_options(&self, compact: bool, window: &Window, cx: &Context<Self>) -> (Div, f32) {
        let tool = self.style_tool();
        let both = !matches!(tool, Tool::Mosaic | Tool::Cover);
        // Anchor the shared palette on the right. On narrow screens move the
        // widths below it, reserving the full panel height before placement.
        let stacked = compact && both;
        let height = if stacked { 64. } else { PANEL_HEIGHT };
        let panel = hud()
            .px(px(PANEL_PADDING))
            .h(px(height))
            .gap(px(6.))
            .cursor_default()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
            .when(stacked, |p| p.flex_col_reverse().items_end())
            .when(tool != Tool::Cover, |p| p.child(self.widths(window, cx)))
            .when(both && !stacked, |p| p.child(divider()))
            .when(tool != Tool::Mosaic, |p| p.child(self.palette(window, cx)));
        (panel, height)
    }

    fn widths(&self, window: &Window, cx: &Context<Self>) -> Div {
        let mut panel = div().flex().gap(px(6.));
        let active_width = self.style_width(window);
        for (index, width) in WIDTHS.into_iter().enumerate() {
            panel = panel.child(
                Self::option(("width", index), Action::Width(width), cx)
                    .size(px(24.))
                    .rounded(px(5.))
                    .when((active_width - width).abs() < 0.01, |b| b.bg(rgb(ACCENT)))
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

    fn palette(&self, window: &Window, cx: &Context<Self>) -> Div {
        // Only the gaps shrink on narrow screens.
        let available =
            window.viewport_size().width.as_f32() - 2. * (SCREEN_MARGIN + PANEL_PADDING + 1.);
        let selected = self.style_color();
        div()
            .flex()
            .w(px(available.min(306.)))
            .justify_between()
            .children(COLORS.into_iter().enumerate().map(|(index, color)| {
                let border = if color == selected {
                    0xffffffff
                } else {
                    0xffffff40
                };
                Self::option(("swatch", index), Action::Color(color), cx)
                    .aria_label(format!("#{color:06X}"))
                    .size(px(20.))
                    .rounded_full()
                    .border_1()
                    .border_color(rgba(border))
                    .child(div().size(px(14.)).rounded_full().bg(rgb(color)))
            }))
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
    use crate::{events::RecognitionKind, ui::Icon};
    use gpui::{point, size};

    #[test]
    fn both_layouts_keep_frequent_actions_at_the_right_edge() {
        let from_right = [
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
        let order = Order::selection();
        let (full, _) = button_rows(&order, false);
        let (primary, extra) = button_rows(&order, true);
        for row in [&full, &primary] {
            for (button, pair) in row.iter().rev().zip(from_right) {
                assert_eq!((button.action, button.icon), pair);
                assert!(!button.label.is_empty());
            }
        }
        assert_eq!(primary.len(), from_right.len() + 1);
        assert_eq!(primary.first(), Some(&MORE));
        assert_eq!(extra, [CLOSE, UNDO, REDO, COVER, QR, SCROLL]);
        assert_eq!(&full[..extra.len()], extra);
        assert_eq!(&full[extra.len()..], &primary[1..]);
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
            let bar_width = row.fixed_width() + row.count as f32 * bar.cell;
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
        let mut order = Order::selection();
        order.select(PIN.icon);
        order.edit(Edit::Place(CLOSE.icon));
        order.select(REDO.icon);
        order.edit(Edit::Place(COPY.icon));
        let (full, _) = button_rows(&order, false);
        assert_eq!(full.first(), Some(&PIN));
        assert_eq!(full.last(), Some(&REDO));
        order.select(PIN.icon);
        let (sorting, overflow) = button_rows(&order, true);
        assert_eq!(sorting.first(), Some(&MORE));
        assert_eq!(overflow, &full[..EXTRA.count]);
        assert_eq!(&sorting[1..], &full[EXTRA.count..]);
        order.dismiss();
        let (primary, extra) = button_rows(&order, true);
        assert!(DIRECT.iter().all(|b| primary.contains(b)));
        assert_eq!(primary.first(), Some(&MORE));
        assert_eq!(primary[1], PIN);
        assert_eq!(primary.last(), Some(&REDO));
        for button in BUTTONS {
            assert_eq!(
                primary
                    .iter()
                    .chain(extra.iter())
                    .filter(|b| b.action == button.action)
                    .count(),
                1
            );
            assert_eq!(full.iter().filter(|b| b.action == button.action).count(), 1);
        }
        assert_eq!(BUTTONS.len() + 1, primary.len() + extra.len());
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
