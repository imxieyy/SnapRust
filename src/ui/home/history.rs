//! Session history holds originals for Pin and uploads only small previews.

use super::Home;
use crate::{
    capture::Picture,
    events::Command,
    history::MAX_ENTRIES,
    platform,
    ui::editor::StartMode,
    ui::{Icon, WHITE, texture},
};
use gpui::{
    Context, Div, FontWeight, ObjectFit, RenderImage, Stateful, Window, div, img, prelude::*, px,
    rgb,
};
use std::sync::Arc;

const PREVIEW_WIDTH: f32 = 228.;
const PREVIEW_HEIGHT: f32 = 164.;
const INK: u32 = 0x172334;
const MUTED: u32 = 0x596474;
const BLUE: u32 = 0x1264D8;
const LINE: u32 = 0xE1E3E7;

pub(super) struct Entry {
    original: Picture,
    preview: Arc<RenderImage>,
}

pub(super) fn entries(images: Vec<Picture>) -> Vec<Entry> {
    images
        .into_iter()
        .filter(|image| !image.is_empty())
        .take(MAX_ENTRIES)
        .map(Entry::new)
        .collect()
}

impl Entry {
    fn new(original: Picture) -> Self {
        // Bounded work even for eight full Retina screenshots. Never mutate or
        // convert the original, which is also held by the session history.
        let (width, height) = original.dimensions();
        let scale = (PREVIEW_WIDTH / width as f32)
            .min(PREVIEW_HEIGHT / height as f32)
            .min(1.);
        let thumb_width = ((width as f32 * scale).round() as u32).max(1);
        let thumb_height = ((height as f32 * scale).round() as u32).max(1);
        // Sample the center of each thumbnail pixel in source coordinates.
        let sample = |index: u32, source: u32, target: u32| {
            (((2 * u64::from(index) + 1) * u64::from(source)) / (2 * u64::from(target))) as u32
        };
        let thumb = image::RgbaImage::from_fn(thumb_width, thumb_height, |x, y| {
            original[(
                sample(x, width, thumb_width),
                sample(y, height, thumb_height),
            )]
        });
        Self {
            original,
            preview: texture(thumb),
        }
    }
}

fn row() -> Div {
    div().flex().items_center()
}

fn column() -> Div {
    div().flex().flex_col()
}

fn note(text: impl IntoElement) -> Div {
    div()
        .text_size(px(12.))
        .line_height(px(18.))
        .text_color(rgb(MUTED))
        .child(text)
}

fn heading(text: &'static str) -> Div {
    div()
        .text_size(px(26.))
        .line_height(px(34.))
        .font_weight(FontWeight::BOLD)
        .child(text)
}

fn button(icon: Icon, label: &'static str, color: u32) -> Stateful<Div> {
    let (hover, active) = if color == WHITE {
        (0x0C57C2, 0x0B4EA8)
    } else {
        (0xEBEFF6, 0xDFE6F0)
    };
    row()
        .id(label)
        .h(px(32.))
        .gap(px(6.))
        .px(px(10.))
        .rounded(px(8.))
        .text_color(rgb(color))
        .text_size(px(13.))
        .font_weight(FontWeight::MEDIUM)
        .cursor_pointer()
        .hover(|s| s.bg(rgb(hover)))
        .active(|s| s.bg(rgb(active)))
        .child(icon.element(color, 16.))
        .child(label)
}

fn capture_buttons() -> Div {
    row()
        .gap(px(10.))
        .child(
            button(Icon::Capture, "自由框选截图", WHITE)
                .h(px(36.))
                .px(px(16.))
                .bg(rgb(BLUE))
                .shadow_sm()
                .on_click(|_, window, _| {
                    window.remove_window();
                    Command::Capture(StartMode::Select).send();
                }),
        )
        .child(
            button(Icon::Practice, "示例练习 · 无需授权", INK)
                .h(px(36.))
                .border_1()
                .border_color(rgb(LINE))
                .bg(rgb(WHITE))
                .on_click(|_, window, _| {
                    window.remove_window();
                    Command::Practice.send();
                }),
        )
}

fn empty_state() -> Div {
    column()
        .items_center()
        .gap(px(8.))
        .child(Icon::EmptyHistory.element(0x6E93C9, 46.))
        .child(
            div()
                .text_size(px(17.))
                .font_weight(FontWeight::SEMIBOLD)
                .child("暂无截图"),
        )
        .child(note("从菜单栏的「截图历史」中开启记录。"))
        .child(note("开启后，复制、保存或贴到桌面的截图会显示在这里。"))
        .child(capture_buttons().mt(px(12.)))
}

impl Home {
    pub fn clear(&mut self, window: &mut Window) {
        if let Some(entries) = self.history.as_mut() {
            for entry in entries.drain(..) {
                let _ = window.drop_image(entry.preview);
            }
        }
    }

    fn tile(index: usize, entry: &Entry, cx: &Context<Self>) -> Stateful<Div> {
        let (w, h) = entry.original.dimensions();
        let dimensions = format!("{w} × {h}");
        column()
            .id(("picture", index))
            .w(px(117.))
            .h(px(111.))
            .p(px(4.))
            .gap(px(3.))
            .items_center()
            .justify_between()
            .rounded(px(9.))
            .bg(rgb(WHITE))
            .border_1()
            .border_color(rgb(LINE))
            .cursor_pointer()
            .hover(|s| s.border_color(rgb(BLUE)).bg(rgb(0xEBF4FF)))
            .aria_label(format!("贴到桌面，{dimensions} 像素"))
            .child(
                img(entry.preview.clone())
                    .w(px(107.))
                    .h(px(78.))
                    .object_fit(ObjectFit::Contain),
            )
            .child(
                div()
                    .text_size(px(11.))
                    .line_height(px(17.))
                    .child(dimensions),
            )
            .on_click(cx.listener(move |home, _, window, _| home.pin_entry(index, window)))
    }

    fn pin_entry(&self, index: usize, window: &mut Window) {
        let Some(entry) = self.history.as_ref().and_then(|entries| entries.get(index)) else {
            return;
        };
        if platform::pin(&entry.original, 0, [0.; 4], window) {
            window.remove_window();
        } else {
            platform::message("无法创建贴图，请检查显示器后重试。");
        }
    }

    fn history_header(has_entries: bool, cx: &Context<Self>) -> Div {
        row()
            .justify_between()
            .child(heading("截图历史"))
            .when(has_entries, |header| {
                header.child(button(Icon::ClearHistory, "清空历史", 0xB83D36).on_click(
                    cx.listener(|home, _, window, cx| {
                        home.clear(window);
                        cx.notify();
                        Command::ClearHistory.send();
                    }),
                ))
            })
    }

    pub(super) fn history_page(&self, entries: &[Entry], cx: &Context<Self>) -> Div {
        let header = Self::history_header(!entries.is_empty(), cx);
        let body = if entries.is_empty() {
            empty_state()
        } else {
            column()
                .gap(px(12.))
                .child(note("点按缩略图即可将原图贴到桌面，最新的截图排在最前。"))
                .child(
                    div().flex().flex_wrap().gap(px(12.)).children(
                        entries
                            .iter()
                            .enumerate()
                            .map(|(index, entry)| Self::tile(index, entry, cx)),
                    ),
                )
        };
        let footer = row()
            .justify_between()
            .child(note(format!(
                "历史仅在本次运行中保留，最多 {MAX_ENTRIES} 张，不写入磁盘。"
            )))
            .child(button(Icon::Back, "返回", BLUE).on_click(|_, _, _| Command::Home.send()));
        div()
            .size_full()
            .px(px(28.))
            .py(px(18.))
            .bg(rgb(0xf6f7fa))
            .text_color(rgb(INK))
            .text_size(px(14.))
            .line_height(px(20.))
            .child(
                column()
                    .size_full()
                    .justify_between()
                    .child(header)
                    .child(body)
                    .child(footer),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn history_thumbnails_never_replace_or_recolor_the_pin_source() {
        let color = image::Rgba([213, 87, 41, 255]);
        for (width, height, preview_pixels) in [(1200, 1, 228), (1, 1200, 164), (1, 1, 1)] {
            let original = Arc::new(image::RgbaImage::from_pixel(width, height, color));
            let entry = Entry::new(original.clone());
            assert!(Arc::ptr_eq(&entry.original, &original));
            assert_eq!(entry.original.dimensions(), (width, height));
            assert_eq!(entry.original[(0, 0)], color);
            let bytes = entry.preview.as_bytes(0).unwrap();
            assert_eq!(bytes.len(), preview_pixels * 4);
            assert_eq!(&bytes[..4], &[41, 87, 213, 255]);
        }
    }
}
