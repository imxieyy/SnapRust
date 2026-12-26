//! The launcher and history share a single window slot. Their native title bars
//! and activation policies differ, so switching between them replaces the window.

mod history;
mod launcher;

use crate::{
    capture::Picture,
    platform,
    ui::toolbar::{Edit, Order},
};
use gpui::{
    App, Bounds, Context, FocusHandle, TitlebarOptions, Window, WindowBackgroundAppearance,
    WindowBounds, WindowOptions, prelude::*, px, size,
};
pub use launcher::{HEIGHT, WIDTH};
pub(crate) use launcher::{order as launcher_order, shortcut_icon, toolbar_items};

pub struct Home {
    focus: FocusHandle,
    toolbar_order: Order,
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
        let toolbar_order = launcher::order();
        if history.is_none() {
            launcher::register_tips(window, platform::capture_shortcut(), &toolbar_order);
            platform::show_launcher(window);
        }
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        cx.new(|_| Home {
            focus,
            history,
            toolbar_order,
        })
    })
    .detach_and_log_err(cx);
}

impl Home {
    pub(crate) fn reload_toolbar(&mut self) {
        if self.history.is_none() && self.toolbar_order.reload() {
            self.toolbar_order.dismiss();
        }
    }

    pub fn refresh_shortcuts(&self, window: &Window) {
        if self.history.is_none() {
            launcher::register_tips(window, platform::capture_shortcut(), &self.toolbar_order);
        }
    }

    #[cfg(feature = "visual-test")]
    pub fn sample(
        window: &mut Window,
        cx: &mut Context<Self>,
        shortcut: crate::events::Shortcut,
    ) -> Self {
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        let toolbar_order = launcher::order();
        launcher::register_tips(window, shortcut, &toolbar_order);
        Self {
            focus,
            history: None,
            toolbar_order,
        }
    }
}

impl Render for Home {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let content = match &self.history {
            Some(entries) => self.history_page(entries, cx),
            None => launcher::render(&self.toolbar_order, cx),
        };
        content.track_focus(&self.focus).on_key_down(cx.listener(
            |this, event: &gpui::KeyDownEvent, window, cx| {
                let key = &event.keystroke;
                if platform::keys::primary_pressed(key.modifiers) && key.key == "w" {
                    window.remove_window();
                } else if this.toolbar_order.editing() {
                    cx.stop_propagation();
                    if let Some(edit) = Edit::from_key(event) {
                        this.arrange(edit, window, cx);
                    }
                } else if key.key == "escape" && !event.is_held {
                    window.remove_window();
                }
            },
        ))
    }
}
