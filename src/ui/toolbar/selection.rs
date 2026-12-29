//! Definitions shared by the selection bar, settings and key recorder.
//! Button position is independent of the stable action used by shortcuts.
use super::{Icon, Order, ToolButton};
use crate::{events::RecognitionKind, paint::Tool};
use snaprust_core::actions::Action;

pub(in crate::ui) type Button = ToolButton<Action>;

// Keep one definition per tool so both layouts share actions, icons and hints.
pub(in crate::ui) const SELECT: Button = Button::new(
    Action::Tool(Tool::Select),
    Icon::Move,
    "移动选区 / 选中标注",
);
pub(in crate::ui) const RECT: Button =
    Button::new(Action::Tool(Tool::Rectangle), Icon::Rectangle, "矩形");
pub(in crate::ui) const ELLIPSE: Button =
    Button::new(Action::Tool(Tool::Ellipse), Icon::Ellipse, "椭圆");
pub(in crate::ui) const ARROW: Button = Button::new(Action::Tool(Tool::Arrow), Icon::Arrow, "箭头");
pub(in crate::ui) const BRUSH: Button = Button::new(Action::Tool(Tool::Brush), Icon::Brush, "画笔");
pub(in crate::ui) const TEXT: Button =
    Button::new(Action::Tool(Tool::Text), Icon::AnnotateText, "文字标注");
pub(in crate::ui) const MOSAIC: Button =
    Button::new(Action::Tool(Tool::Mosaic), Icon::Mosaic, "马赛克");
pub(in crate::ui) const COVER: Button =
    Button::new(Action::Tool(Tool::Cover), Icon::Cover, "实色遮盖");
pub(in crate::ui) const OCR: Button = Button::new(
    Action::Recognize(RecognitionKind::Text),
    Icon::Ocr,
    "识别文字",
);
pub(in crate::ui) const QR: Button = Button::new(
    Action::Recognize(RecognitionKind::Qr),
    Icon::Qr,
    "读取二维码",
);
pub(in crate::ui) const SCROLL: Button = Button::new(Action::Scroll, Icon::Scroll, "长截图");
pub(in crate::ui) const UNDO: Button = Button::new(Action::Undo, Icon::Undo, "撤销");
pub(in crate::ui) const REDO: Button = Button::new(Action::Redo, Icon::Redo, "重做");
pub(in crate::ui) const PIN: Button = Button::new(Action::Pin, Icon::Pin, "贴到桌面");
pub(in crate::ui) const SAVE: Button = Button::new(Action::Save, Icon::Save, "保存 PNG");
pub(in crate::ui) const COPY: Button = Button::new(Action::Copy, Icon::Copy, "复制");
pub(in crate::ui) const CLOSE: Button = Button::new(Action::Close, Icon::Close, "取消");
pub(in crate::ui) const MORE: Button = Button::new(Action::More, Icon::More, "更多工具");

// Color picking is keyboard-only in the editor, but appears in key settings.
pub(in crate::ui) const PICK: Button = Button::new(Action::Pick, Icon::ColorPicker, "取色并复制");

// The bar ends at the selection's right edge, near the end of a typical drag.
pub(in crate::ui) const BUTTONS: &[Button] = &[
    CLOSE, UNDO, REDO, COVER, QR, SCROLL, SELECT, MOSAIC, OCR, ARROW, TEXT, BRUSH, ELLIPSE, RECT,
    SAVE, COPY, PIN,
];
pub(in crate::ui) const DIRECT: &[Button] = &[PIN, COPY, SAVE, TEXT, OCR];

impl Order {
    pub(crate) fn selection() -> Self {
        Self::new("selection-toolbar.txt", BUTTONS.iter().map(|b| b.icon))
    }
}
