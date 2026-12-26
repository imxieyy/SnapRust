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
    /// Every region action starts with the live picker. Only a deliberate
    /// full-screen capture or a color picker needs the entire display.
    pub fn capture_request<D>(self) -> CaptureRequest<D> {
        match self {
            Self::Full | Self::Color => CaptureRequest::FullDisplay,
            _ => CaptureRequest::ChooseRegion,
        }
    }

    /// The picker has already confirmed these pixels. Run the requested
    /// operation once after the native window is ready. A cancelled save or
    /// failed export leaves an ordinary selection with its original offset.
    /// Desktop hosts handle standalone OCR before opening an editor.
    pub fn editor_launch(mut self) -> (Self, Option<Action>) {
        if self == Self::Color {
            (self, None)
        } else {
            (Self::Full, self.take_selection())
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
    fn region_shortcuts_wait_for_confirmation_and_keep_the_exact_crop() {
        let crop = [71, 43, 942, 588];
        for (mode, expected) in [
            (StartMode::Select, None),
            (StartMode::Pin, Some(Action::Pin)),
            (StartMode::Copy, Some(Action::Copy)),
            (StartMode::Save, Some(Action::Save)),
            (StartMode::AnnotateText, Some(Action::Tool(Tool::Text))),
            (StartMode::Qr, Some(Action::Recognize(RecognitionKind::Qr))),
            (StartMode::Scroll, Some(Action::Scroll)),
        ] {
            assert_eq!(mode.capture_request::<u64>(), CaptureRequest::ChooseRegion);
            let (launch, action) = mode.editor_launch();
            assert_eq!(action, expected);
            let (mut editing, selection) = launch.initial(crop);
            assert_eq!(selection, Some(crop));
            assert_eq!(editing, StartMode::Select);
            assert_eq!(editing.take_selection(), None);
        }
        assert_eq!(
            StartMode::Ocr.capture_request::<u32>(),
            CaptureRequest::ChooseRegion
        );
    }

    #[test]
    fn full_display_selects_every_pixel_but_color_waits_for_input() {
        let bounds = [0, 0, 1920, 1080];
        for mode in [StartMode::Full, StartMode::Color] {
            assert_eq!(mode.capture_request::<u64>(), CaptureRequest::FullDisplay);
            assert_eq!(mode.editor_launch(), (mode, None));
        }
        assert_eq!(
            StartMode::Full.initial(bounds),
            (StartMode::Select, Some(bounds))
        );
        assert_eq!(StartMode::Color.initial(bounds), (StartMode::Color, None));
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
