//! Integer tags are private to the bridge. Keep these mappings in sync with
//! the menu commands, Vision modes and dialog kinds in native/macos/SnapRust.h.
use crate::{
    events::{Command, DialogResult, RecognitionKind, Shortcut},
    ui::editor::StartMode,
};

// SRMenuCommand values also travel over the private session pipe. Do not
// renumber live commands or reuse retired tags for different operations.
const MENU: &[(i32, Command)] = &[
    (1, Command::Capture(StartMode::Select)),
    (5, Command::Quit),
    (6, Command::Home),
    (7, Command::Practice),
    (8, Command::Capture(StartMode::Full)),
    (9, Command::Capture(StartMode::Color)),
    (10, Command::Capture(StartMode::Qr)),
    (11, Command::Capture(StartMode::Scroll)),
    (12, Command::RetryCapture),
    (13, Command::Capture(StartMode::Ocr)),
    (14, Command::Capture(StartMode::AnnotateText)),
    (15, Command::Capture(StartMode::Pin)),
    (16, Command::Capture(StartMode::Save)),
    (17, Command::Capture(StartMode::Copy)),
    (18, Command::BindingsChanged),
    (20, Command::TogglePins),
    (21, Command::ClosePins),
    (22, Command::Settings),
];

impl Command {
    pub(super) fn from_menu(tag: i32) -> Option<Self> {
        MENU.iter()
            .find(|(id, _)| *id == tag)
            .map(|&(_, command)| command)
    }

    pub(super) fn menu_tag(self) -> i32 {
        MENU.iter()
            .find(|(_, command)| *command == self)
            .expect("every desktop command has a tag")
            .0
    }
}

impl From<i32> for Shortcut {
    fn from(status: i32) -> Self {
        match status {
            1 => Self::Preferred,
            2 => Self::Fallback,
            3 => Self::Shared,
            _ => Self::Unavailable,
        }
    }
}

pub(super) fn recognition_code(kind: RecognitionKind) -> i32 {
    match kind {
        RecognitionKind::Text => 1,
        RecognitionKind::Qr => 2,
        RecognitionKind::Layout => 4,
    }
}

pub(super) fn recognition_kind(code: i32) -> Option<RecognitionKind> {
    match code {
        1 => Some(RecognitionKind::Text),
        2 => Some(RecognitionKind::Qr),
        4 => Some(RecognitionKind::Layout),
        _ => None,
    }
}

use super::DialogKind;

impl DialogKind {
    pub(super) fn native_code(self) -> i32 {
        match self {
            Self::Ocr => 2,
            Self::Save => 3,
            Self::Qr => 4,
        }
    }

    pub(super) fn decode(code: i32, text: Option<String>) -> DialogResult {
        let Some(text) = text else {
            return DialogResult::Cancelled;
        };
        match code {
            1 => DialogResult::Annotation(text),
            2 | 4 => DialogResult::CopyText(text),
            3 => DialogResult::SaveTo(text.into()),
            _ => DialogResult::Cancelled,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_menu_tags_select_the_expected_action() {
        assert_eq!(
            Command::from_menu(1),
            Some(Command::Capture(StartMode::Select))
        );
        assert_eq!(
            Command::from_menu(8),
            Some(Command::Capture(StartMode::Full))
        );
        assert_eq!(
            Command::from_menu(11),
            Some(Command::Capture(StartMode::Scroll))
        );
        assert_eq!(
            Command::from_menu(10),
            Some(Command::Capture(StartMode::Qr))
        );
        assert_eq!(
            Command::from_menu(13),
            Some(Command::Capture(StartMode::Ocr))
        );
        for &(tag, command) in MENU {
            assert_eq!(command.menu_tag(), tag);
            assert_eq!(Command::from_menu(tag), Some(command));
        }
        for tag in [-1, 0, 2, 3, 4, 19, 23] {
            assert_eq!(Command::from_menu(tag), None);
        }
    }

    #[test]
    fn recognition_errors_are_never_successful_results() {
        for kind in [
            RecognitionKind::Text,
            RecognitionKind::Qr,
            RecognitionKind::Layout,
        ] {
            assert_eq!(recognition_kind(recognition_code(kind)), Some(kind));
            assert_eq!(recognition_kind(-recognition_code(kind)), None);
        }
    }

    #[test]
    fn both_recognition_sheets_return_the_confirmed_text() {
        for kind in [DialogKind::Qr, DialogKind::Ocr] {
            assert_eq!(
                DialogKind::decode(kind.native_code(), Some("离线".into())),
                DialogResult::CopyText("离线".into())
            );
        }
    }

    #[test]
    fn a_cancelled_sheet_must_not_save_or_copy() {
        for dialog in [DialogKind::Save, DialogKind::Ocr, DialogKind::Qr] {
            assert_eq!(
                DialogKind::decode(dialog.native_code(), None),
                DialogResult::Cancelled
            );
        }
        assert_eq!(
            DialogKind::decode(DialogKind::Save.native_code(), Some("文件.png".into())),
            DialogResult::SaveTo("文件.png".into())
        );
    }
}
