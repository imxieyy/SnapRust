//! Button ordering shared by the editor and the macOS launcher. Only icon IDs
//! go to disk. Each toolbar has its own file, independent of shortcut snapshots.
mod preferences;
pub(super) mod selection;
mod settings;

use super::{ACCENT, Icon, ToolButton, WHITE};
use crate::platform::preferences::{directory, enabled};
use gpui::{Context, Div, MouseButton, Window, div, prelude::*, px, rgb, rgba};
use preferences::{load, save};
pub(crate) use settings::{Move, Toolbar, ToolbarRow};
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Edit {
    Left,
    Right,
    Place(Icon),
    Reset,
    Done,
}

impl Edit {
    pub(crate) fn from_key(event: &gpui::KeyDownEvent) -> Option<Self> {
        if event.is_held || event.keystroke.modifiers.modified() {
            return None;
        }
        match event.keystroke.key.as_str() {
            "left" => Some(Self::Left),
            "right" => Some(Self::Right),
            "escape" | "enter" | "return" => Some(Self::Done),
            _ => None,
        }
    }
}

pub(crate) struct Order {
    defaults: Vec<Icon>,
    icons: Vec<Icon>,
    path: Option<PathBuf>,
    selected: Option<Icon>,
    // Keep local moves on write failure until another window saves a new order.
    persisted: Vec<Icon>,
}

impl Order {
    pub(crate) fn new(file: &'static str, icons: impl Iterator<Item = Icon>) -> Self {
        let defaults: Vec<_> = icons.collect();
        let path = directory().map(|dir| dir.join(file));
        let icons = path
            .as_deref()
            .and_then(|file| load(file, &defaults))
            .unwrap_or_else(|| defaults.clone());
        Self {
            defaults,
            persisted: icons.clone(),
            icons,
            path,
            selected: None,
        }
    }

    pub(crate) fn unsaved(&self) -> bool {
        self.persisted != self.icons
    }

    /// Settings and the live toolbar may be in different processes.
    pub(crate) fn reload(&mut self) -> bool {
        let Some(icons) = self.path.as_deref().and_then(|p| load(p, &self.defaults)) else {
            return false;
        };
        if icons == self.persisted {
            return false;
        }
        self.persisted.clone_from(&icons);
        self.icons = icons;
        true
    }

    pub(crate) fn buttons<A: Copy>(&self, defaults: &[ToolButton<A>]) -> Vec<ToolButton<A>> {
        self.icons
            .iter()
            .filter_map(|icon| defaults.iter().find(|tool| tool.icon == *icon).copied())
            .collect()
    }

    pub(crate) fn select(&mut self, icon: Icon) {
        if self.icons.contains(&icon) {
            self.selected = Some(icon);
        }
    }

    pub(crate) fn selected(&self) -> Option<Icon> {
        self.selected
    }

    pub(crate) fn editing(&self) -> bool {
        self.selected.is_some()
    }

    pub(crate) fn dismiss(&mut self) -> bool {
        self.selected.take().is_some()
    }

    fn index(&self, icon: Icon) -> Option<usize> {
        self.icons.iter().position(|item| *item == icon)
    }

    fn destination(&self, edit: Edit, from: usize) -> Option<usize> {
        match edit {
            Edit::Left => from.checked_sub(1),
            Edit::Right => (from + 1 < self.icons.len()).then_some(from + 1),
            Edit::Place(icon) => self.index(icon),
            _ => None,
        }
    }

    pub(crate) fn edit(&mut self, edit: Edit) {
        if edit != Edit::Done {
            self.reload();
        }
        self.edit_loaded(edit);
    }

    fn edit_loaded(&mut self, edit: Edit) {
        let Some(from) = self.selected.and_then(|icon| self.index(icon)) else {
            return;
        };
        match edit {
            Edit::Done => {
                self.dismiss();
                return;
            }
            Edit::Reset => self.icons.clone_from(&self.defaults),
            _ => {
                let Some(to) = self.destination(edit, from) else {
                    return;
                };
                let icon = self.icons.remove(from);
                self.icons.insert(to, icon);
            }
        }
        let saved = match self.path.as_deref() {
            Some(path) => save(path, &self.icons).is_ok(),
            None => !enabled(),
        };
        if saved {
            self.persisted.clone_from(&self.icons);
        }
        if saved && matches!(edit, Edit::Place(_) | Edit::Reset) {
            self.dismiss();
        }
    }

    pub(crate) fn controls<T: 'static>(
        &self,
        cx: &Context<T>,
        apply: fn(&mut T, Edit, &mut Window, &mut Context<T>),
    ) -> Div {
        let mut row = div()
            .flex()
            .items_center()
            .gap(px(4.))
            .text_size(px(12.))
            .line_height(px(17.))
            .text_color(rgb(WHITE))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation());
        for (label, edit) in [
            ("左移", Edit::Left),
            ("右移", Edit::Right),
            ("恢复默认", Edit::Reset),
            ("完成", Edit::Done),
        ] {
            let enabled = matches!(edit, Edit::Reset | Edit::Done)
                || self
                    .selected
                    .and_then(|icon| self.index(icon))
                    .and_then(|from| self.destination(edit, from))
                    .is_some();
            row = row.child(
                div()
                    .id(label)
                    .debug_selector(|| label.to_owned())
                    .h(px(26.))
                    .px(px(6.))
                    .flex()
                    .items_center()
                    .rounded(px(5.))
                    .when(matches!(edit, Edit::Done), |b| b.bg(rgb(ACCENT)))
                    .when(!enabled, |b| b.text_color(rgb(0x86888e)))
                    .when(enabled, |b| {
                        b.cursor_pointer()
                            .hover(|s| s.bg(rgba(0xffffff32)))
                            .on_click(cx.listener(move |view, _, window, cx| {
                                cx.stop_propagation();
                                apply(view, edit, window, cx);
                            }))
                    })
                    .child(label),
            );
        }
        row
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DEFAULTS: [Icon; 4] = [Icon::Pin, Icon::Save, Icon::Copy, Icon::Ocr];

    #[test]
    fn sorting_uses_only_unmodified_single_key_presses() {
        let key = |stroke, is_held| {
            Edit::from_key(&gpui::KeyDownEvent {
                keystroke: gpui::Keystroke::parse(stroke).unwrap(),
                is_held,
                prefer_character_input: false,
            })
        };
        assert_eq!(key("left", false), Some(Edit::Left));
        assert_eq!(key("right", false), Some(Edit::Right));
        for stroke in ["enter", "return", "escape"] {
            assert_eq!(key(stroke, false), Some(Edit::Done));
            assert_eq!(key(stroke, true), None);
        }
        assert_eq!(key("left", true), None);
        assert_eq!(key("shift-right", false), None);
        assert_eq!(key("p", false), None);
    }

    #[test]
    fn move_preserves_neighbors_and_keeps_the_same_tool_selected() {
        let mut order = Order::new("example.txt", DEFAULTS.into_iter());
        order.select(Icon::More);
        assert!(!order.editing());
        order.select(Icon::Pin);
        order.edit(Edit::Left);
        assert_eq!(order.icons, DEFAULTS);
        order.edit(Edit::Right);
        order.edit(Edit::Right);
        assert_eq!(order.icons, [Icon::Save, Icon::Copy, Icon::Pin, Icon::Ocr]);
        order.edit(Edit::Left);
        assert_eq!(order.selected(), Some(Icon::Pin));
        order.edit(Edit::Place(Icon::Ocr));
        assert_eq!(order.icons, [Icon::Save, Icon::Copy, Icon::Ocr, Icon::Pin]);
        assert!(!order.editing());
        order.select(Icon::Pin);
        order.edit(Edit::Right);
        assert_eq!(order.icons.last(), Some(&Icon::Pin));
        order.edit(Edit::Done);
        assert!(!order.editing());
        order.select(Icon::Ocr);
        order.edit(Edit::Reset);
        assert_eq!(order.icons, DEFAULTS);
        assert!(!order.editing());
    }
}
