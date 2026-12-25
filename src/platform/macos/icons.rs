//! SF Symbols are rendered once per name and tint on the UI thread.
use crate::ui::{
    Icon, bgra_texture,
    icons::{self, at},
};
use gpui::{AnyElement, RenderImage, img, prelude::*, px};
use std::{cell::RefCell, collections::HashMap, sync::Arc};

type Symbols = HashMap<(&'static str, u32), Arc<RenderImage>>;
thread_local! {
    static SYMBOLS: RefCell<Symbols> = RefCell::new(HashMap::new());
}

pub(crate) fn icon(symbol: Icon, color: u32, side: f32) -> AnyElement {
    let name = match symbol {
        Icon::Capture => "viewfinder",
        Icon::Ocr => return icons::ocr(color, side),
        Icon::AnnotateText => return icons::annotation(color),
        Icon::Pin => return pin(color, side),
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
        Icon::Arrow => return arrow(color, side),
        Icon::Brush => "pencil.tip",
        Icon::Mosaic => return icons::mosaic(color, side),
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

// The macOS pin symbol is vertical. Match the diagonal outline in the Windows toolbar.
fn pin(color: u32, side: f32) -> AnyElement {
    icons::outline(color, side, |path| {
        path.move_to(at(1., -13.));
        path.line_to(at(13., -1.));

        path.move_to(at(3., -11.));
        path.line_to(at(-5., -4.));
        path.curve_to(at(-12., -2.), at(-9., -5.));
        path.line_to(at(2., 12.));
        path.curve_to(at(4., 5.), at(5., 9.));
        path.line_to(at(11., -3.));

        path.move_to(at(-5., 5.));
        path.line_to(at(-13., 13.));
    })
}

fn arrow(color: u32, side: f32) -> AnyElement {
    icons::outline(color, side, |path| {
        path.move_to(at(-13., 13.));
        path.line_to(at(13., -13.));
        path.move_to(at(-4., -13.));
        path.line_to(at(13., -13.));
        path.line_to(at(13., 4.));
    })
}
