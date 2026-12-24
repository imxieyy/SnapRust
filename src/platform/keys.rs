//! Desktop shortcut conventions. GPUI's `platform` bit means Command on
//! macOS but the Windows logo key on Windows. Keep physical Control distinct
//! from the primary editing modifier, especially for the capture shortcut.
use gpui::Modifiers;

const MAC: bool = cfg!(target_os = "macos");

#[cfg(any(test, target_os = "macos"))]
pub(crate) const CAPTURE: &str = "ctrl-1";
#[cfg(any(test, target_os = "macos"))]
pub(crate) const CAPTURE_FALLBACK: &str = "ctrl-alt-2";

pub(crate) const SAVE: &str = if MAC { "cmd-s" } else { "ctrl-s" };
pub(crate) const COPY: &str = if MAC { "cmd-c" } else { "ctrl-c" };
pub(crate) const UNDO: &str = if MAC { "cmd-z" } else { "ctrl-z" };
pub(crate) const REDO: &str = if MAC { "shift-cmd-z" } else { "ctrl-shift-z" };
pub(crate) const SELECT_ALL: &str = if MAC { "cmd-a" } else { "ctrl-a" };
pub(crate) const CLOSE: &str = if MAC { "cmd-w" } else { "ctrl-w" };
pub(crate) const REDO_ALIAS: &str = if MAC { "cmd-y" } else { "ctrl-y" };

// Static status text also uses the editing modifier. Expand it at compile
// time so repeated drags can keep using borrowed strings.
#[cfg(target_os = "macos")]
macro_rules! primary_label {
    ($key:literal) => {
        concat!("⌘", $key)
    };
}
#[cfg(not(target_os = "macos"))]
macro_rules! primary_label {
    ($key:literal) => {
        concat!("Ctrl+", $key)
    };
}
pub(crate) use primary_label;

// The order matches the native recorder and the preferences on disk.
pub(crate) const MODIFIERS: [(&str, &str); 4] = if MAC {
    [
        ("ctrl-", "⌃"),
        ("alt-", "⌥"),
        ("shift-", "⇧"),
        ("cmd-", "⌘"),
    ]
} else {
    [
        ("ctrl-", "Ctrl+"),
        ("alt-", "Alt+"),
        ("shift-", "Shift+"),
        ("win-", "Win+"),
    ]
};

pub(crate) fn primary_pressed(modifiers: Modifiers) -> bool {
    if MAC {
        modifiers.platform
    } else {
        modifiers.control
    }
}

pub(crate) fn primary_only(modifiers: Modifiers) -> bool {
    primary_pressed(modifiers) && modifiers.number_of_modifiers() == 1
}

pub(crate) fn display(mut chord: &str) -> String {
    let mut result = String::new();
    for (prefix, label) in MODIFIERS {
        if let Some(rest) = chord.strip_prefix(prefix) {
            result.push_str(label);
            chord = rest;
        }
    }
    result.push_str(&chord.to_ascii_uppercase());
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::Keystroke;

    #[test]
    fn editor_uses_the_host_modifier_but_capture_always_uses_control() {
        let copy = Keystroke::parse(COPY).unwrap();
        let capture = Keystroke::parse(CAPTURE).unwrap();
        assert!(primary_only(copy.modifiers));
        assert!(!primary_only(copy.modifiers | Modifiers::shift()));
        assert_eq!(capture.modifiers, Modifiers::control());
        assert_eq!(capture.key, "1");
        assert_eq!(primary_label!("A"), display(SELECT_ALL));
        assert_eq!(primary_label!("C"), display(COPY));
        assert_eq!(primary_label!("Y"), display(REDO_ALIAS));
        if cfg!(target_os = "macos") {
            assert_eq!(copy.modifiers, Modifiers::command());
            assert_eq!(display(COPY), "⌘C");
            assert_eq!(display(REDO), "⇧⌘Z");
            assert_eq!(display(CAPTURE), "⌃1");
            assert_eq!(display(CAPTURE_FALLBACK), "⌃⌥2");
        } else {
            assert_eq!(copy.modifiers, Modifiers::control());
            assert!(!primary_pressed(Modifiers::windows()));
            assert_eq!(display(COPY), "Ctrl+C");
            assert_eq!(display(REDO), "Ctrl+Shift+Z");
            assert_eq!(display(CAPTURE), "Ctrl+1");
            assert_eq!(display(CAPTURE_FALLBACK), "Ctrl+Alt+2");
        }
    }
}
