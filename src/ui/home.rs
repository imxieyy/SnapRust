//! The floating launcher is a single, optional window. The status menu works
//! independently, including when this window has never been opened.
mod launcher;

use crate::{
    platform,
    ui::toolbar::{Edit, Order},
};
use gpui::{
    App, Bounds, Context, FocusHandle, Window, WindowBackgroundAppearance, WindowBounds,
    WindowOptions, prelude::*, px, size,
};
pub use launcher::{HEIGHT, WIDTH};
pub(crate) use launcher::{order as launcher_order, shortcut_icon, toolbar_items};

pub struct Home {
    focus: FocusHandle,
    toolbar_order: Order,
}

pub fn open(cx: &mut App) {
    cx.activate(true);
    if let Some(handle) = cx.windows().iter().find_map(|w| w.downcast::<Home>()) {
        let _ = handle.update(cx, |home, window, cx| {
            home.reload_toolbar();
            home.refresh_shortcuts(window);
            window.activate_window();
            cx.notify();
        });
        return;
    }
    let bounds = Bounds::centered(None, size(px(WIDTH), px(HEIGHT)), cx);
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        titlebar: None,
        window_background: WindowBackgroundAppearance::Transparent,
        app_owns_titlebar_drag: true,
        is_resizable: false,
        // AppKit positions the strip before showing and focusing it.
        show: false,
        focus: false,
        ..Default::default()
    };
    cx.open_window(options, |window, cx| {
        let toolbar_order = launcher::order();
        launcher::register_tips(window, platform::capture_shortcut(), &toolbar_order);
        platform::show_launcher(window);
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        cx.new(|_| Home {
            focus,
            toolbar_order,
        })
    })
    .detach_and_log_err(cx);
}

impl Home {
    pub(crate) fn reload_toolbar(&mut self) {
        if self.toolbar_order.reload() {
            self.toolbar_order.dismiss();
        }
    }

    pub fn refresh_shortcuts(&self, window: &Window) {
        launcher::register_tips(window, platform::capture_shortcut(), &self.toolbar_order);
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
            toolbar_order,
        }
    }
}

impl Render for Home {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        launcher::render(&self.toolbar_order, cx)
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|this, event: &gpui::KeyDownEvent, window, cx| {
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
            }))
    }
}
