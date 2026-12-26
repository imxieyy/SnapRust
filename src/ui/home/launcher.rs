//! The native tooltip rectangles and visible buttons share this layout.

use super::Home;
use crate::{
    events::{Command, Shortcut},
    platform::{self, keys},
    ui::editor::StartMode,
    ui::{
        ACCENT, Icon, ToolButton, WHITE,
        toolbar::{Edit, Order, ToolbarRow},
    },
};
use gpui::{
    Context, CursorStyle, Div, MouseButton, Stateful, Window, div, prelude::*, px, rgb, rgba,
};

const BUTTON: f32 = 32.;
const SORT_BUTTON: f32 = 24.;
const SPACING: f32 = 4.;
const PADDING: f32 = 6.;
const GRIP: f32 = 16.;
const DIVIDER: f32 = 1.;
const BORDER: f32 = 1.;
const START: f32 = PADDING + BORDER + GRIP + SPACING;
const STEP: f32 = BUTTON + SPACING;

type Button = ToolButton<Command>;
use Command::Capture;
const CAPTURE: &[Button] = &[
    Button::new(Capture(StartMode::Select), Icon::Capture, "自由框选截图"),
    Button::new(Capture(StartMode::Pin), Icon::Pin, "贴到桌面"),
    Button::new(Capture(StartMode::Copy), Icon::Copy, "复制图片"),
    Button::new(Capture(StartMode::Save), Icon::Save, "保存 PNG"),
    Button::new(Capture(StartMode::Ocr), Icon::Ocr, "OCR 文字识别"),
    Button::new(
        Capture(StartMode::AnnotateText),
        Icon::AnnotateText,
        "文字标注",
    ),
];
const SCREEN: &[Button] = &[
    Button::new(Capture(StartMode::Full), Icon::FullScreen, "全屏截图"),
    Button::new(Capture(StartMode::Color), Icon::ColorPicker, "屏幕取色"),
    Button::new(Capture(StartMode::Qr), Icon::Qr, "识别二维码"),
    Button::new(Capture(StartMode::Scroll), Icon::Scroll, "长截图"),
];
const UTILITIES: &[Button] = &[
    Button::new(Command::PinClipboard, Icon::PinClipboard, "剪贴板贴图"),
    Button::new(Command::TogglePins, Icon::TogglePins, "隐藏或恢复贴图"),
    Button::new(Command::History, Icon::History, "截图历史"),
    Button::new(Command::Settings, Icon::Settings, "设置"),
];

const GROUPS: [&[Button]; 3] = [CAPTURE, SCREEN, UTILITIES];
const TOOL_COUNT: usize = CAPTURE.len() + SCREEN.len() + UTILITIES.len();
const DIVIDER_STEP: f32 = DIVIDER + SPACING;
const MORE_X: f32 = START + STEP * TOOL_COUNT as f32 + DIVIDER_STEP * GROUPS.len() as f32;
pub const WIDTH: f32 = MORE_X + STEP + BUTTON + PADDING + BORDER;
pub const HEIGHT: f32 = 44.;

pub(crate) fn order() -> Order {
    Order::new(
        "launcher-toolbar.txt",
        GROUPS.into_iter().flatten().map(|b| b.icon),
    )
}

pub(crate) fn toolbar_items(order: &Order) -> Vec<ToolbarRow> {
    buttons(order)
        .map(|(button, _)| ToolbarRow {
            label: button.label,
            shortcut: button.action.shortcut_index().map(|i| i as usize),
        })
        .collect()
}

fn buttons(order: &Order) -> impl Iterator<Item = (Button, bool)> {
    let defaults: Vec<_> = GROUPS.into_iter().flatten().copied().collect();
    order
        .buttons(&defaults)
        .into_iter()
        .enumerate()
        .map(|(i, button)| {
            let end = [CAPTURE.len(), CAPTURE.len() + SCREEN.len(), TOOL_COUNT].contains(&(i + 1));
            (button, end)
        })
}

pub(crate) fn shortcut_icon(index: i32) -> Option<Icon> {
    GROUPS
        .iter()
        .flat_map(|group| group.iter())
        .find(|tool| tool.action.shortcut_index() == Some(index))
        .map(|tool| tool.icon)
}

fn button_label(command: Command, title: &str, shortcut: Shortcut) -> String {
    let Some(index) = command.shortcut_index() else {
        return title.to_owned();
    };
    let chord = platform::active_shortcut(index);
    let key = if !chord.is_empty() {
        keys::display(&chord)
    } else if index == 0 {
        // The visual checks render without registering any global hotkeys.
        match shortcut {
            Shortcut::Preferred | Shortcut::Shared => keys::display(keys::CAPTURE),
            Shortcut::Fallback => keys::display(keys::CAPTURE_FALLBACK),
            Shortcut::Unavailable => String::new(),
        }
    } else {
        String::new()
    };
    if key.is_empty() {
        title.to_owned()
    } else {
        format!("{title}  {key}")
    }
}

fn tooltip_regions(shortcut: Shortcut, order: &Order) -> Vec<(f32, f32, String)> {
    let mut regions = vec![(PADDING + BORDER, GRIP, "拖动工具条".into())];
    if order.editing() && order.unsaved() {
        return regions;
    }
    let mut x = START;
    for (tool, divider) in buttons(order) {
        if order.editing() {
            regions.push((x, SORT_BUTTON, format!("移至「{}」位置", tool.label)));
            x += SORT_BUTTON + SPACING;
        } else {
            let label = button_label(tool.action, tool.label, shortcut);
            regions.push((x, BUTTON, format!("{label} · 右键排序")));
            x += STEP;
            if divider {
                x += DIVIDER_STEP;
            }
        }
    }
    if !order.editing() {
        regions.push((MORE_X, BUTTON, "更多工具".into()));
        regions.push((MORE_X + STEP, BUTTON, "收起工具条  Esc".into()));
    }
    regions
}

pub(super) fn register_tips(window: &Window, shortcut: Shortcut, order: &Order) {
    platform::launcher_tips(window, &tooltip_regions(shortcut, order));
}

fn control(icon: Icon, label: &'static str, primary: bool) -> Stateful<Div> {
    div()
        .flex()
        .items_center()
        .id(label)
        .aria_label(label)
        .justify_center()
        .size(px(BUTTON))
        .flex_none()
        .rounded(px(7.))
        .cursor_pointer()
        .when(primary, |b| b.bg(rgb(ACCENT)))
        .hover(move |s| s.bg(rgba(if primary { 0x3379e9ff } else { 0xffffff20 })))
        .active(move |s| s.bg(rgba(if primary { 0x1958bfff } else { 0xffffff31 })))
        .child(icon.element(WHITE, 18.))
}

impl Home {
    pub(super) fn arrange(&mut self, edit: Edit, window: &mut Window, cx: &mut Context<Self>) {
        self.toolbar_order.edit(edit);
        self.refresh_shortcuts(window);
        cx.notify();
    }
}

pub(super) fn render(order: &Order, cx: &Context<Home>) -> Div {
    let grip = div()
        .flex()
        .items_center()
        .justify_center()
        .w(px(GRIP))
        .h(px(BUTTON))
        .cursor(CursorStyle::OpenHand)
        .child(Icon::Grip.element(0x92969e, 10.))
        .on_mouse_down(MouseButton::Left, |_, window, _| window.start_window_move());

    let mut bar = div()
        .flex()
        .items_center()
        .size_full()
        .gap(px(SPACING))
        .px(px(PADDING))
        .rounded(px(11.))
        .bg(rgba(0x28292cfa))
        .border_1()
        .border_color(rgba(0xffffff30))
        .child(grip);
    if order.editing() && order.unsaved() {
        return bar
            .child(
                div()
                    .flex_1()
                    .text_size(px(12.))
                    .text_color(rgb(WHITE))
                    .child("顺序仅本次有效，请检查设置目录权限后重试"),
            )
            .child(order.controls(cx, Home::arrange));
    }
    for (tool, divider) in buttons(order) {
        let highlighted = match order.selected() {
            Some(icon) => tool.icon == icon,
            None => tool.action == Capture(StartMode::Select),
        };
        let button = control(tool.icon, tool.label, highlighted)
            .debug_selector(|| tool.icon.id().to_owned())
            .when(order.editing(), |b| b.size(px(SORT_BUTTON)))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, _, window, cx| {
                    cx.stop_propagation();
                    this.toolbar_order.select(tool.icon);
                    this.refresh_shortcuts(window);
                    cx.notify();
                }),
            )
            .on_click(cx.listener(move |this, _, window, cx| {
                if this.toolbar_order.editing() {
                    this.arrange(Edit::Place(tool.icon), window, cx);
                } else {
                    tool.action.send();
                }
            }));
        bar = bar.child(button);
        if !order.editing() && divider {
            bar = bar.child(div().w(px(DIVIDER)).h(px(16.)).bg(rgba(0xffffff33)));
        }
    }
    if order.editing() {
        return bar.child(order.controls(cx, Home::arrange));
    }
    bar.child(
        control(Icon::More, "更多工具", false)
            .on_click(|_, window, _| platform::more_tools(window)),
    )
    .child(
        control(Icon::Close, "收起工具条", false).on_click(|_, window, _| window.remove_window()),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capture_and_output_actions_precede_ocr_and_annotation() {
        assert_eq!(
            CAPTURE.iter().map(|button| button.icon).collect::<Vec<_>>(),
            [
                Icon::Capture,
                Icon::Pin,
                Icon::Copy,
                Icon::Save,
                Icon::Ocr,
                Icon::AnnotateText
            ]
        );
        assert_eq!(
            CAPTURE[4],
            ToolButton::new(Capture(StartMode::Ocr), Icon::Ocr, "OCR 文字识别")
        );
        assert_eq!(
            CAPTURE[5],
            ToolButton::new(
                Capture(StartMode::AnnotateText),
                Icon::AnnotateText,
                "文字标注"
            )
        );
        assert!(
            GROUPS
                .iter()
                .flat_map(|group| group.iter())
                .all(|tool| !tool.label.is_empty())
        );
        assert_eq!((WIDTH, HEIGHT), (621., 44.));
    }

    #[test]
    fn every_global_action_has_one_visible_button() {
        let mut rows: Vec<i32> = GROUPS
            .iter()
            .flat_map(|group| group.iter())
            .filter_map(|b| b.action.shortcut_index())
            .collect();
        rows.sort_unstable();
        assert_eq!(rows, (0..13).collect::<Vec<_>>());
        let tips = tooltip_regions(Shortcut::Unavailable, &order());
        assert_eq!(tips.len(), TOOL_COUNT + 3);
        for pair in tips.windows(2) {
            assert!(pair[0].0 + pair[0].1 <= pair[1].0);
        }
    }

    #[test]
    fn reordered_tips_follow_each_button_across_group_dividers() {
        let mut order = order();
        order.select(Icon::Ocr);
        let editing = tooltip_regions(Shortcut::Unavailable, &order);
        assert_eq!(editing.len(), TOOL_COUNT + 1);
        assert_eq!(editing[5].1, SORT_BUTTON);
        assert!(editing[5].2.contains("OCR"));
        assert!(editing.last().unwrap().0 + SORT_BUTTON + 180. + SPACING < WIDTH);
        order.edit(Edit::Place(Icon::Settings));
        let items = toolbar_items(&order);
        assert_eq!(items[TOOL_COUNT - 2].label, "设置");
        assert_eq!(items[TOOL_COUNT - 2].shortcut, None);
        assert_eq!(items[TOOL_COUNT - 1].label, "OCR 文字识别");
        assert_eq!(items[TOOL_COUNT - 1].shortcut, Some(3));
        let tips = tooltip_regions(Shortcut::Unavailable, &order);
        assert_eq!(tips[TOOL_COUNT].0, 505.);
        assert!(tips[TOOL_COUNT].2.starts_with("OCR"));
        assert!(tips[5].2.starts_with("文字标注"));
        assert_eq!(tips[TOOL_COUNT + 1].0, MORE_X);
        assert_eq!(
            buttons(&order).last().unwrap().0.action,
            Capture(StartMode::Ocr)
        );
    }

    #[test]
    fn shortcut_registration_only_changes_the_capture_tooltip() {
        let preferred = tooltip_regions(Shortcut::Preferred, &order());
        let fallback = tooltip_regions(Shortcut::Fallback, &order());
        assert_eq!(
            preferred[1],
            (
                27.,
                32.,
                format!("自由框选截图  {} · 右键排序", keys::display(keys::CAPTURE))
            )
        );
        assert_eq!(
            fallback[1],
            (
                27.,
                32.,
                format!(
                    "自由框选截图  {} · 右键排序",
                    keys::display(keys::CAPTURE_FALLBACK)
                )
            )
        );
        assert_eq!(preferred[2..], fallback[2..]);
        assert_eq!(
            preferred.last(),
            Some(&(582., 32., "收起工具条  Esc".into()))
        );
    }
}
