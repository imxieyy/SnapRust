//! SF Symbols are rendered once per name and tint on the UI thread.
use crate::ui::{Icon, annotation_icon, bgra_texture};
use gpui::{AnyElement, RenderImage, img, prelude::*, px};
use std::{cell::RefCell, collections::HashMap, sync::Arc};

type Symbols = HashMap<(&'static str, u32), Arc<RenderImage>>;
thread_local! {
    static SYMBOLS: RefCell<Symbols> = RefCell::new(HashMap::new());
}

pub(crate) fn icon(symbol: Icon, color: u32, side: f32) -> AnyElement {
    let name = match symbol {
        Icon::Capture => "viewfinder",
        Icon::Ocr => "text.viewfinder",
        Icon::AnnotateText => return annotation_icon(color),
        Icon::Pin => "pin.fill",
        Icon::Save => "square.and.arrow.down",
        Icon::Copy => "doc.on.doc",
        Icon::FullScreen => "display",
        Icon::ColorPicker => "eyedropper",
        Icon::Qr => "qrcode.viewfinder",
        Icon::Privacy => "shield.lefthalf.filled",
        Icon::PinClipboard => "doc.on.clipboard",
        Icon::TogglePins => "rectangle.on.rectangle",
        Icon::History => "clock",
        Icon::Settings => "gearshape",
        Icon::Grip => "circle.grid.2x2.fill",
        Icon::More => "ellipsis",
        Icon::Close => "xmark",
        Icon::Move => "cursorarrow",
        Icon::Rectangle => "rectangle",
        Icon::Ellipse => "circle",
        Icon::Arrow => "arrow.up.right",
        Icon::Brush => "pencil.tip",
        Icon::Mosaic => "checkerboard.rectangle",
        Icon::Cover => "rectangle.fill",
        Icon::Redact => "eye.slash",
        Icon::Undo => "arrow.uturn.backward",
        Icon::Redo => "arrow.uturn.forward",
        Icon::Practice => "photo",
        Icon::EmptyHistory => "photo.on.rectangle.angled",
        Icon::ClearHistory => "trash",
        Icon::Back => "chevron.left",
    };
    let image = SYMBOLS.with_borrow_mut(|cache| {
        cache
            .entry((name, color))
            .or_insert_with(|| bgra_texture(super::symbol(name, color)))
            .clone()
    });
    img(image).size(px(side)).flex_none().into_any_element()
}
