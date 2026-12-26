//! Toolbar and shortcut intent, plus the data returned by desktop services.
use crate::paint::{Rect, Tool};
use std::path::PathBuf;

/// A desktop backend receives one request at a time. Picking a region must
/// not read screen pixels before confirmation. A replacement keeps the
/// original display identity, display size and the editor's session token.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CaptureRequest<DisplayId> {
    ChooseRegion,
    FullDisplay,
    Recapture {
        session: u64,
        display: DisplayId,
        screen_pixels: [u32; 2],
        crop: Rect,
    },
}

/// A home shortcut applies to the first selection only. After a cancelled
/// dialog or failed export the same selection is available for normal editing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StartMode {
    Select,
    Full,
    Pin,
    Save,
    Copy,
    Ocr,
    AnnotateText,
    Qr,
    Scroll,
    Color,
}

impl StartMode {
    /// A live selection already contains the exact pixels to edit. Other
    /// shortcuts apply their action after the user selects on a frozen image.
    /// Standalone OCR owns its picker and never enters the editor.
    pub fn editor_capture<D>(self) -> Option<(CaptureRequest<D>, Self)> {
        match self {
            Self::Ocr => None,
            Self::Select => Some((CaptureRequest::ChooseRegion, Self::Full)),
            Self::Scroll => Some((CaptureRequest::ChooseRegion, Self::Scroll)),
            mode => Some((CaptureRequest::FullDisplay, mode)),
        }
    }

    // Full selects all pixels returned by capture. With the live picker
    // that is exactly the confirmed region, at its original screen offset.
    pub fn initial(self, captured: Rect) -> (Self, Option<Rect>) {
        if matches!(self, Self::Full | Self::Scroll) {
            (Self::Select, Some(captured))
        } else {
            (self, None)
        }
    }

    pub fn take_selection(&mut self) -> Option<Action> {
        let action = match self {
            Self::Pin => Action::Pin,
            Self::Save => Action::Save,
            Self::Copy => Action::Copy,
            Self::Ocr => Action::Recognize(RecognitionKind::Text),
            Self::AnnotateText => Action::Tool(Tool::Text),
            Self::Qr => Action::Recognize(RecognitionKind::Qr),
            Self::Scroll => Action::Scroll,
            Self::Select | Self::Full | Self::Color => return None,
        };
        *self = Self::Select;
        Some(action)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Action {
    Tool(Tool),
    Color(u32),
    Width(f32),
    Undo,
    Redo,
    Recognize(RecognitionKind),
    Pin,
    Save,
    Copy,
    Close,
    All,
    Target,
    Pick,
    More,
    Scroll,
}

/// Operations a recognition backend can perform.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecognitionKind {
    Text,
    Layout,
    Qr,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Recognition {
    Text(String),
    Layout(Vec<Rect>),
    Qr(String),
}

#[derive(Debug, PartialEq, Eq)]
pub enum DialogResult {
    Cancelled,
    Annotation(String),
    SaveTo(PathBuf),
    CopyText(String),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn live_selection_never_requests_an_initial_full_display() {
        use CaptureRequest::{ChooseRegion, FullDisplay};
        use StartMode::{Full, Ocr, Pin, Select};
        assert_eq!(Select.editor_capture::<u64>(), Some((ChooseRegion, Full)));
        assert_eq!(
            StartMode::Scroll.editor_capture::<u32>(),
            Some((ChooseRegion, StartMode::Scroll))
        );
        assert_eq!(Full.editor_capture::<u32>(), Some((FullDisplay, Full)));
        assert_eq!(Pin.editor_capture::<u64>(), Some((FullDisplay, Pin)));
        assert_eq!(Ocr.editor_capture::<u32>(), None);
    }

    #[test]
    fn full_screen_opens_for_editing_and_free_selection_starts_empty() {
        let screen = [0, 0, 3456, 2234];
        assert_eq!(
            StartMode::Full.initial(screen),
            (StartMode::Select, Some(screen))
        );
        assert_eq!(StartMode::Select.initial(screen), (StartMode::Select, None));
        assert_eq!(StartMode::Select.take_selection(), None);
    }

    #[test]
    fn direct_actions_run_once_then_restore_regular_editing() {
        for (entry, expected) in [
            (StartMode::Ocr, Action::Recognize(RecognitionKind::Text)),
            (StartMode::AnnotateText, Action::Tool(Tool::Text)),
            (StartMode::Qr, Action::Recognize(RecognitionKind::Qr)),
            (StartMode::Pin, Action::Pin),
            (StartMode::Save, Action::Save),
            (StartMode::Copy, Action::Copy),
        ] {
            let (mut mode, crop) = entry.initial([0, 0, 888, 444]);
            assert_eq!(crop, None);
            assert_eq!(mode.take_selection(), Some(expected));
            assert_eq!(mode, StartMode::Select);
            assert_eq!(mode.take_selection(), None);
        }
    }
}
