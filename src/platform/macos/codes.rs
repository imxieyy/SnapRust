//! Integer tags are private to the bridge. Keep these mappings in sync with
//! the menu commands, Vision modes and dialog kinds in native/macos/SnapRust.h.
use crate::{
    events::{Command, DialogResult, RecognitionKind, Shortcut},
    ui::editor::StartMode,
};

impl Command {
    // Menu tags and the global capture shortcut share one Carbon/AppKit bridge.
    pub(super) fn from_menu(tag: i32) -> Option<Self> {
        Some(match tag {
            1 => Self::Capture(StartMode::Select),
            2 => Self::History,
            3 => Self::ClearHistory,
            4 => Self::ToggleHistory,
            5 => Self::Quit,
            6 => Self::Home,
            7 => Self::Practice,
            8 => Self::Capture(StartMode::Full),
            9 => Self::Capture(StartMode::Color),
            10 => Self::Capture(StartMode::Qr),
            11 => Self::Capture(StartMode::Redact),
            12 => Self::RetryCapture,
            13 => Self::Capture(StartMode::Ocr),
            14 => Self::Capture(StartMode::AnnotateText),
            15 => Self::Capture(StartMode::Pin),
            16 => Self::Capture(StartMode::Save),
            17 => Self::Capture(StartMode::Copy),
            18 => Self::BindingsChanged,
            _ => return None,
        })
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
        RecognitionKind::Sensitive => 3,
        RecognitionKind::Layout => 4,
    }
}

pub(super) fn recognition_kind(code: i32) -> Option<RecognitionKind> {
    match code {
        1 => Some(RecognitionKind::Text),
        2 => Some(RecognitionKind::Qr),
        3 => Some(RecognitionKind::Sensitive),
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
            Some(Command::Capture(StartMode::Redact))
        );
        assert!(Command::from_menu(0).is_none());
    }

    #[test]
    fn recognition_errors_are_never_successful_results() {
        for kind in [
            RecognitionKind::Text,
            RecognitionKind::Qr,
            RecognitionKind::Sensitive,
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
