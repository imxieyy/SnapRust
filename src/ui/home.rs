//! The launcher and history share a single window slot. Their native title bars
//! and activation policies differ, so switching between them replaces the window.

mod history;
mod launcher;

use crate::{capture::Picture, platform};
use gpui::{
    App, Bounds, Context, FocusHandle, TitlebarOptions, Window, WindowBackgroundAppearance,
    WindowBounds, WindowOptions, prelude::*, px, size,
};
pub use launcher::{HEIGHT, WIDTH};

pub struct Home {
    focus: FocusHandle,
    /// None is the launcher. An empty list still opens the history window.
    history: Option<Vec<history::Entry>>,
}

fn window_options(cx: &App, show_history: bool) -> WindowOptions {
    let bounds = |width, height| {
        let size = size(px(width), px(height));
        Some(WindowBounds::Windowed(Bounds::centered(None, size, cx)))
    };
    if show_history {
        WindowOptions {
            window_bounds: bounds(560., 420.),
            titlebar: Some(TitlebarOptions {
                title: Some("SnapRust".into()),
                ..Default::default()
            }),
            is_resizable: false,
            ..Default::default()
        }
    } else {
        WindowOptions {
            window_bounds: bounds(WIDTH, HEIGHT),
            titlebar: None,
            window_background: WindowBackgroundAppearance::Transparent,
            app_owns_titlebar_drag: true,
            is_resizable: false,
            // AppKit positions the strip before showing and focusing it.
            show: false,
            focus: false,
            ..Default::default()
        }
    }
}

pub fn open(cx: &mut App, images: Option<Vec<Picture>>) {
    let history = images.map(history::entries);
    cx.activate(true);
    if let Some(handle) = cx.windows().iter().find_map(|w| w.downcast::<Home>()) {
        let _ = handle.update(cx, |_, window, _| window.remove_window());
    }
    let options = window_options(cx, history.is_some());
    cx.open_window(options, move |window, cx| {
        if history.is_none() {
            launcher::register_tips(window, platform::capture_shortcut());
            platform::show_launcher(window);
        }
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        cx.new(|_| Home { focus, history })
    })
    .detach_and_log_err(cx);
}

impl Home {
    pub fn refresh_shortcuts(&self, window: &Window) {
        if self.history.is_none() {
            launcher::register_tips(window, platform::capture_shortcut());
        }
    }

    pub fn retry_capture(&self, window: &Window) {
        launcher::register_tips(window, platform::retry_capture());
    }

    #[cfg(feature = "visual-test")]
    pub fn sample(
        window: &mut Window,
        cx: &mut Context<Self>,
        shortcut: crate::events::Shortcut,
    ) -> Self {
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        launcher::register_tips(window, shortcut);
        Self {
            focus,
            history: None,
        }
    }
}

impl Render for Home {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let content = match &self.history {
            Some(entries) => self.history_page(entries, cx),
            None => launcher::render(),
        };
        content
            .track_focus(&self.focus)
            .on_key_down(|event, window, _| {
                let key = &event.keystroke;
                if (key.key == "escape" && !event.is_held)
                    || (platform::keys::primary_pressed(key.modifiers) && key.key == "w")
                {
                    window.remove_window();
                }
            })
    }
}
