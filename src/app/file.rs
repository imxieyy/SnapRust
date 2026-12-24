//! Windows preview: exercise the shared editor on an existing PNG until
//! interactive screen selection is available. Never initiate a capture.
use crate::{
    capture::Capture,
    events::{self, Event},
    frame::FrozenFrame,
    platform,
    ui::editor::StartMode,
};
use gpui::{
    App, AsyncApp, Bounds, PathPromptOptions, Pixels, Size, TitlebarOptions, WindowBounds,
    WindowOptions, px, size,
};
use snaprust_core::input::open_png;
use std::path::PathBuf;

// GPUI's D3D11 image atlas rejects textures beyond this dimension.
const MAX_TEXTURE_SIDE: u32 = 16_384;

pub(crate) fn run(cx: &mut App) {
    cx.spawn(async move |cx| {
        let Some(path) = choose_file(cx).await else {
            cx.update(|cx| cx.quit());
            return;
        };
        let decoded = cx
            .background_executor()
            // Both PNG decoding and the in-place RGBA to BGRA conversion
            // run off the UI thread. GPUI uploads the texture on first draw.
            .spawn(async move { open_png(&path, MAX_TEXTURE_SIDE).map(FrozenFrame::from) })
            .await;
        let image = match decoded {
            Ok(image) => image,
            Err(reason) => {
                platform::message(reason);
                cx.update(|cx| cx.quit());
                return;
            }
        };
        let [_, _, width, height] = image.bounds();
        let screen = cx.update(|cx| {
            cx.primary_display()
                .map(|d| d.visible_bounds().size)
                .unwrap_or(size(px(1024.), px(768.)))
        });
        let (initial, minimum) = editor_sizes(screen, width, height);
        let bounds = cx.update(|cx| Bounds::centered(None, initial, cx));
        let capture = Capture {
            screen_pixels: [width, height],
            image,
            display: 0,
            points: [bounds.size.width.to_f64(), bounds.size.height.to_f64()],
            windows: Vec::new(),
            practice: false,
        };
        let options = WindowOptions {
            titlebar: Some(TitlebarOptions {
                title: Some("SnapRust · Windows PNG 编辑预览".into()),
                ..Default::default()
            }),
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            window_min_size: Some(minimum),
            is_resizable: false,
            ..Default::default()
        };
        let events = events::channel();
        let Some(editor) = super::open_editor(cx, options, capture, 1, StartMode::Full).await
        else {
            cx.update(|cx| cx.quit());
            return;
        };
        // Windows quits when this last window closes. Keep the save dialog
        // and export worker alive even if the user clicks X or presses Alt+F4.
        let _ = editor.update(cx, |_, window, cx| {
            let view = cx.weak_entity();
            window.on_window_should_close(cx, move |_, cx| {
                view.upgrade()
                    .is_none_or(|editor| editor.read(cx).can_close_window())
            });
        });
        while let Ok(event) = events.recv().await {
            match event {
                Event::Editor { session, reply } => {
                    if editor
                        .update(cx, |v, w, c| v.receive(session, reply, w, c))
                        .is_err()
                    {
                        break;
                    }
                }
                // There is no history in the single-file host.
                Event::Remember(image) => drop(image),
            }
        }
    })
    .detach();
}

async fn choose_file(cx: &AsyncApp) -> Option<PathBuf> {
    if let Some(path) = std::env::args_os().nth(1) {
        return Some(path.into());
    }
    let request = cx.update(|cx| {
        cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("打开 PNG 进行标注".into()),
        })
    });
    match request.await {
        Ok(Ok(Some(mut paths))) if paths.len() == 1 => paths.pop(),
        Ok(Ok(None)) => None,
        _ => {
            platform::message("无法打开文件选择窗口，请在命令行传入 PNG 文件路径。");
            None
        }
    }
}

// Letterboxing is handled by the editor. A tall or wide source must not
// shrink the host window below the size required for toolbar controls.
fn editor_sizes(screen: Size<Pixels>, width: u32, height: u32) -> (Size<Pixels>, Size<Pixels>) {
    let minimum = size(px(600.), px(360.)).min(&screen);
    let (w, h) = (width as f32, height as f32);
    let scale = (screen.width.as_f32() * 0.85 / w).min(screen.height.as_f32() * 0.80 / h);
    let initial = size(px(w * scale), px(h * scale)).max(&minimum);
    (initial, minimum)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extreme_aspect_ratios_keep_the_controls_on_screen() {
        let screen = size(px(1920.), px(1080.));
        let (portrait, minimum) = editor_sizes(screen, 500, 5000);
        assert_eq!(minimum, size(px(600.), px(360.)));
        assert_eq!(portrait.width, minimum.width);
        assert!(portrait.height <= screen.height);
        let (wide, _) = editor_sizes(screen, 5000, 500);
        assert_eq!(wide.height, minimum.height);
        assert!(wide.width <= screen.width);
        let small = size(px(520.), px(330.));
        assert_eq!(editor_sizes(small, 2000, 1000), (small, small));
    }
}
