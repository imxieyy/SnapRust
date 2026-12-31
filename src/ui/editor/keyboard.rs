//! Translate key presses into the same actions used by the toolbar.
//! Moving a selection is a gesture, so it does not dismiss the tool palette.
use super::{Action, Editor, EditorState, StartMode, bindings, reader};
use crate::{platform::keys, selection, ui::toolbar::Edit};
use gpui::{Context, KeyDownEvent, Window};

impl Editor {
    // Escape unwinds only the current operation. The OS owns a save
    // panel, and an already confirmed file write must finish atomically.
    fn cancel_pending(&mut self) -> bool {
        match self.state {
            EditorState::Scrolling => {
                // The editor can receive Escape before AppKit hands focus
                // to the bar. Dropping the task tears down its own Session.
                self.scroll_task = None;
            }
            EditorState::Recognizing | EditorState::Recapturing | EditorState::Copying => {
                self.work_id = reader::request_id();
                self.recognition_hint = None;
                if self.state == EditorState::Recapturing {
                    self.crop = Some(self.last_valid_crop);
                    self.invalidate_selection();
                }
            }
            EditorState::Ready if self.more && !self.toolbar_order.editing() => self.more = false,
            _ => return false,
        }
        self.state = EditorState::Ready;
        self.notice.clear();
        self.tooltip = None;
        true
    }

    pub(super) fn key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // The native text field owns typing, IME composition and editing shortcuts.
        if self.pending_text.is_some() {
            return;
        }
        let stroke = &event.keystroke;
        let modifiers = stroke.modifiers;
        if stroke.key == "escape"
            && !modifiers.modified()
            && (event.is_held || self.cancel_pending())
        {
            cx.stop_propagation();
            cx.notify();
            return;
        }
        if self.scrolling() {
            return;
        }
        if self.toolbar_order.editing() {
            cx.stop_propagation();
            if let Some(edit) = Edit::from_key(event) {
                self.arrange(edit, window, cx);
            } else if stroke.key == "w" && keys::primary_only(modifiers) {
                self.action(Action::Close, window, cx);
            }
            return;
        }
        if stroke.key == "escape" && self.selected_mark.is_some() {
            cx.stop_propagation();
            if !event.is_held {
                self.cancel_mark_selection();
                cx.notify();
            }
            return;
        }
        if self.selected_mark.is_some()
            && self.can_edit()
            && !modifiers.modified()
            && matches!(stroke.key.as_str(), "delete" | "backspace")
        {
            cx.stop_propagation();
            if !event.is_held {
                self.remove_selected();
                cx.notify();
            }
            return;
        }
        if self.review.is_some()
            && stroke.key == "space"
            && !modifiers.modified()
            && self.reader.is_none()
            && self.can_edit()
        {
            cx.stop_propagation();
            if !event.is_held {
                self.toggle_review(window);
                cx.notify();
            }
            return;
        }
        if self.reader.is_some() {
            cx.stop_propagation();
            if event.is_held {
                return;
            }
            match reader_shortcut(event) {
                Some(Action::Close) if stroke.key == "w" => window.remove_window(),
                Some(Action::Close) => self.action(Action::Close, window, cx),
                Some(Action::All) => self.select_all_text(window, cx),
                Some(Action::Copy) => self.copy_reading(),
                _ => return,
            }
            cx.notify();
            return;
        }
        if self.mode == StartMode::Select
            && self.can_edit()
            && !modifiers.platform
            && !modifiers.alt
            && !modifiers.control
            && let Some(crop) = self.crop
            && let Some((dx, dy)) = arrow_delta(&stroke.key, modifiers.shift)
        {
            if let Some(index) = self.selected_mark {
                self.move_selected(index, (dx, dy), crop);
            } else {
                self.crop = Some(selection::translate(crop, dx, dy, self.size()));
                self.finish_crop_change();
            }
            cx.notify();
            return;
        }

        if let Some(action) = shortcut(event, self.mode, self.crop.is_some()) {
            cx.stop_propagation();
            self.action(action, window, cx);
        }
    }
}

// Text selection keeps the platform's standard Copy chord even if the
// image-copy binding has been reassigned or cleared.
fn reader_shortcut(event: &KeyDownEvent) -> Option<Action> {
    let stroke = &event.keystroke;
    if stroke.key == "c" && keys::primary_only(stroke.modifiers) {
        return Some(Action::Copy);
    }
    shortcut(event, StartMode::Select, true)
}

fn arrow_delta(key: &str, shift: bool) -> Option<(i64, i64)> {
    let step = if shift { 10 } else { 1 };
    match key {
        "left" => Some((-step, 0)),
        "right" => Some((step, 0)),
        "up" => Some((0, -step)),
        "down" => Some((0, step)),
        _ => None,
    }
}

fn shortcut(event: &KeyDownEvent, mode: StartMode, selected: bool) -> Option<Action> {
    let stroke = &event.keystroke;
    let key = stroke.key.as_str();
    let modifiers = stroke.modifiers;
    let primary_only = keys::primary_only(modifiers);
    // A held Return following inline text confirmation must not copy the
    // screenshot when the text field hands focus back to this window.
    let enter = matches!(key, "enter" | "return") && !modifiers.modified() && !event.is_held;

    // Escape must not cascade from a pin to a newly focused window.
    if (key == "escape" && !event.is_held) || (key == "w" && primary_only) {
        return Some(Action::Close);
    }
    if mode == StartMode::Color {
        return (enter || bindings::lookup(stroke) == Some(Action::Pick)).then_some(Action::Pick);
    }
    if primary_only && key == "a" {
        return Some(Action::All);
    }
    if mode != StartMode::Select {
        return enter.then_some(Action::Target);
    }
    if enter {
        return Some(Action::Copy);
    }
    if primary_only && key == "y" {
        return Some(Action::Redo);
    }
    let action = bindings::lookup(stroke)?;
    if action == Action::Scroll && (event.is_held || !selected) {
        return None;
    }
    if !selected && matches!(action, Action::Tool(_)) {
        return None;
    }
    Some(action)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{events::RecognitionKind, paint::Tool};
    use gpui::Keystroke;

    fn key(binding: &'static str) -> KeyDownEvent {
        KeyDownEvent {
            keystroke: Keystroke::parse(binding).unwrap(),
            is_held: false,
            prefer_character_input: false,
        }
    }

    #[test]
    fn text_annotation_and_recognition_are_distinct() {
        assert_eq!(shortcut(&key("t"), StartMode::Select, false), None);
        assert_eq!(
            shortcut(&key("t"), StartMode::Select, true),
            Some(Action::Tool(Tool::Text))
        );
        assert_eq!(
            shortcut(&key("o"), StartMode::Select, false),
            Some(Action::Recognize(RecognitionKind::Text))
        );
        let modified = if cfg!(target_os = "macos") {
            "cmd-o"
        } else {
            "ctrl-o"
        };
        assert_eq!(shortcut(&key(modified), StartMode::Select, true), None);
    }

    #[test]
    fn editing_uses_the_primary_modifier_and_only_fixed_combinations_are_reserved() {
        for (binding, expected) in [
            (keys::SAVE, Action::Save),
            (keys::COPY, Action::Copy),
            (keys::UNDO, Action::Undo),
            (keys::REDO, Action::Redo),
            (keys::REDO_ALIAS, Action::Redo),
            (keys::SELECT_ALL, Action::All),
            (keys::CLOSE, Action::Close),
        ] {
            assert_eq!(
                shortcut(&key(binding), StartMode::Select, true),
                Some(expected)
            );
        }
        let other = if cfg!(target_os = "macos") {
            "ctrl-c"
        } else {
            "win-c"
        };
        assert_eq!(shortcut(&key(other), StartMode::Select, true), None);
        assert_eq!(shortcut(&key("ctrl-cmd-a"), StartMode::Select, true), None);
    }

    #[test]
    fn enter_depends_on_the_active_mode() {
        let enter = key("enter");
        assert_eq!(
            shortcut(&enter, StartMode::Ocr, false),
            Some(Action::Target)
        );
        assert_eq!(
            shortcut(&enter, StartMode::Select, true),
            Some(Action::Copy)
        );
        assert_eq!(
            shortcut(&enter, StartMode::Color, false),
            Some(Action::Pick)
        );
        assert_eq!(
            shortcut(&key(keys::SELECT_ALL), StartMode::Color, false),
            None
        );
        let mut repeat = enter;
        repeat.is_held = true;
        assert_eq!(shortcut(&repeat, StartMode::Select, true), None);
    }

    #[test]
    fn held_escape_is_ignored_and_shift_accelerates_arrows() {
        let mut esc = key("escape");
        assert_eq!(shortcut(&esc, StartMode::Select, true), Some(Action::Close));
        esc.is_held = true;
        assert_eq!(shortcut(&esc, StartMode::Select, true), None);
        assert_eq!(arrow_delta("left", true), Some((-10, 0)));
        assert_eq!(arrow_delta("down", false), Some((0, 1)));
    }

    #[test]
    fn long_capture_requires_a_selection_and_only_fires_once_per_press() {
        let mut event = key("l");
        assert_eq!(shortcut(&event, StartMode::Select, false), None);
        assert_eq!(
            shortcut(&event, StartMode::Select, true),
            Some(Action::Scroll)
        );
        event.is_held = true;
        assert_eq!(shortcut(&event, StartMode::Select, true), None);
    }

    #[test]
    fn remapped_color_picker_is_scoped_to_the_active_mode() {
        let index = (0..bindings::COUNT)
            .find(|&i| bindings::default_binding(i) == "i")
            .unwrap();
        bindings::set(index, "alt-f12").unwrap();
        assert_eq!(shortcut(&key("i"), StartMode::Color, false), None);
        assert_eq!(
            shortcut(&key("alt-f12"), StartMode::Color, false),
            Some(Action::Pick)
        );
        assert_eq!(shortcut(&key("alt-f12"), StartMode::Ocr, false), None);
        assert_eq!(
            shortcut(&key("alt-f12"), StartMode::Select, true),
            Some(Action::Pick)
        );
        bindings::reset();
    }

    #[test]
    fn clearing_copy_leaves_enter_and_other_fixed_shortcuts_available() {
        let index = (0..bindings::COUNT)
            .find(|&i| bindings::default_binding(i) == keys::COPY)
            .unwrap();
        bindings::set(index, "").unwrap();
        let action = |binding| shortcut(&key(binding), StartMode::Select, true);
        assert_eq!(action(keys::COPY), None);
        assert_eq!(reader_shortcut(&key(keys::COPY)), Some(Action::Copy));
        bindings::set(index, "f7").unwrap();
        assert_eq!(reader_shortcut(&key("f7")), Some(Action::Copy));
        assert_eq!(reader_shortcut(&key(keys::COPY)), Some(Action::Copy));
        assert_eq!(action("enter"), Some(Action::Copy));
        assert_eq!(action(keys::REDO_ALIAS), Some(Action::Redo));
        assert_eq!(action(keys::SELECT_ALL), Some(Action::All));
        assert_eq!(action(keys::CLOSE), Some(Action::Close));
        bindings::reset();
    }
}
