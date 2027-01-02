//! File preview shares the desktop editor but never initiates screen capture.
use crate::{
    capture::Capture,
    events::SessionId,
    frame::FrozenFrame,
    platform,
    ui::editor::{Editor, StartMode},
};
use gpui::{
    AsyncApp, Bounds, PathPromptOptions, Pixels, Size, TitlebarOptions, WindowBounds, WindowHandle,
    WindowOptions, px, size,
};
use snaprust_core::input::prepare_png;
use std::path::PathBuf;

// GPUI's D3D11 image atlas rejects textures beyond this dimension.
const MAX_TEXTURE_SIDE: u32 = 16_384;

pub(super) async fn open(
    cx: &mut AsyncApp,
    path: Option<PathBuf>,
    session: SessionId,
) -> Option<WindowHandle<Editor>> {
    let path = match path {
        Some(path) => path,
        None => choose_file(cx).await?,
    };
    // Keep missing files, invalid headers and oversized images on the
    // cheap error path. The worker keeps the file open across both stages.
    let input = cx
        .background_executor()
        .spawn(async move { prepare_png(&path, MAX_TEXTURE_SIDE) })
        .await;
    let input = match input {
        Ok(input) => input,
        Err(reason) => {
            platform::message(reason);
            return None;
        }
    };
    let decode = cx
        .background_executor()
        .spawn(async move { input.decode().map(FrozenFrame::from) });
    // Start the device on the UI thread while the worker decodes the PNG.
    // open_editor reuses it, including when another window is already open.
    if !super::windows::enable_rendering(cx).await {
        return None;
    }
    let image = match decode.await {
        Ok(image) => image,
        Err(reason) => {
            // No window will open to trigger the normal close callback.
            cx.update(super::windows::release_rendering);
            platform::message(reason);
            return None;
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
    super::open_editor(cx, options, capture, session, StartMode::Full).await
}

async fn choose_file(cx: &AsyncApp) -> Option<PathBuf> {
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
