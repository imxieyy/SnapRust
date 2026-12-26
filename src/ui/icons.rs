//! Monochrome GPUI icons for both desktop backends. The same artwork is used
//! at every scale and tint, including the editor's compact and disabled states.
use gpui::{AnyElement, prelude::*, px, rgb, svg};

// Keep names and drawings together. Only the geometry varies: paths inherit
// the same stroke, round caps and joins. GPUI caches the mask by data and size.
macro_rules! icons {
    ($($name:ident => $drawing:literal),+ $(,)?) => {
        #[cfg_attr(
            all(windows, not(test)),
            expect(dead_code, reason = "The launcher and history are macOS-only for now")
        )]
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum Icon { $($name),+ }

        impl Icon {
            #[cfg(test)]
            const ALL: &[Self] = &[$(Self::$name),+];

            // Stable toolbar keys are independent of translated labels and shortcuts.
            pub(crate) const fn id(self) -> &'static str {
                match self { $(Self::$name => stringify!($name)),+ }
            }

            pub(crate) fn artwork(self) -> &'static [u8] {
                match self {
                    $(Self::$name => concat!(
                        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" "#,
                        r#"fill="none" stroke="black" stroke-width="1.25" "#,
                        r#"stroke-linecap="round" stroke-linejoin="round">"#,
                        $drawing,
                        "</svg>"
                    ).as_bytes()),+
                }
            }
        }
    };
}

icons! {
    // Capture, export and annotation shortcuts.
    Capture => r#"<path d="M8 3H5Q3 3 3 5V8 M16 3H19Q21 3 21 5V8
                           M3 16V19Q3 21 5 21H8 M21 16V19Q21 21 19 21H16"/>"#,
    Pin => r#"<path d="M13 2.5L21.5 11 M14.5 4L8.5 10Q5 9 3.5 11L13 20.5Q15 19 14 15.5L20 9.5
                       M8.25 15.75L2.5 21.5"/>"#,
    Copy => r#"<path d="M8.5 6V5Q8.5 2.5 11 2.5H18Q20.5 2.5 20.5 5V14Q20.5 16 18 16
                       M3.5 9.5Q3.5 7.5 5.5 7.5H11L15.5 12V19.5Q15.5 21.5 13.5 21.5H5.5Q3.5 21.5 3.5 19.5Z
                       M11 7.5V11Q11 12 12 12H15.5"/>"#,
    Save => r#"<path d="M12 2.5V15 M8 11L12 15L16 11
                        M6.5 7H6Q3.5 7 3.5 9.5V18Q3.5 21 6.5 21H17.5Q20.5 21 20.5 18V9.5Q20.5 7 18 7H17.5"/>"#,
    Ocr => r#"<path d="M7 3H5Q3 3 3 5V7 M17 3H19Q21 3 21 5V7
                       M3 17V19Q3 21 5 21H7 M21 17V19Q21 21 19 21H17
                       M7 17.5L12 6.5L17 17.5 M8.6 14H15.4"/>"#,
    AnnotateText => r#"<path d="M4.5 4H19.5 M12 4V20"/>"#,

    // Screen utilities. Keep a gap between the page ends and the scroll arrows.
    FullScreen => r#"<rect x="2" y="4" width="20" height="13.5" rx="2.25"/>
                     <path d="M12 17.5V21 M8 21H16"/>"#,
    ColorPicker => r#"<path d="M10 7L17 14 M12 9L17.5 3.5A2.12 2.12 0 0 1 20.5 6.5L15 12
                               M11 8L4 15Q3 16 3.5 18L2.5 21.5L6 20.5Q8 21 9 20L16 13"/>"#,
    Qr => r#"<rect x="3" y="3" width="6.5" height="6.5" rx="1"/>
             <rect x="14.5" y="3" width="6.5" height="6.5" rx="1"/>
             <rect x="3" y="14.5" width="6.5" height="6.5" rx="1"/>
             <path d="M14.5 17V14.5H17 M21 14.5V17 M17.5 18.5V21H21 M14.5 21H14.6"/>"#,
    Scroll => r#"<path d="M5 7V4.5Q5 2.5 7 2.5H17Q19 2.5 19 4.5V7
                          M5 17V19.5Q5 21.5 7 21.5H17Q19 21.5 19 19.5V17
                          M12 6.5V17.5 M9 9.5L12 6.5L15 9.5 M9 14.5L12 17.5L15 14.5"/>"#,

    // Launcher, navigation and history.
    PinClipboard => r#"<rect x="7.5" y="2.5" width="8" height="4" rx="1.5"/>
                       <path d="M7.5 4.5H5Q3.5 4.5 3.5 6.5V19Q3.5 21 5.5 21H8 M15.5 4.5H17.5Q19 4.5 19 6.5V8
                                M17 10L21 14 M17.8 10.8L14 14.6L11.5 15L16 19.5L16.4 17L20.2 13.2 M13.75 17.25L10 21"/>"#,
    TogglePins => r#"<rect x="7.5" y="8" width="14.5" height="12" rx="2.5"/>
                     <path d="M4.5 15.5Q2 15.5 2 13V6.5Q2 4 4.5 4H14Q16.5 4 16.5 5.5"/>"#,
    History => r#"<circle cx="12" cy="12" r="9.5"/><path d="M12 6.5V12L16 14.5"/>"#,
    Settings => r#"<path d="M10.5 2H13.5L14 4.5L16 5.3L18.1 4L20 5.9L18.7 8L19.5 10L22 10.5V13.5
                            L19.5 14L18.7 16L20 18.1L18.1 20L16 18.7L14 19.5L13.5 22H10.5L10 19.5
                            L8 18.7L5.9 20L4 18.1L5.3 16L4.5 14L2 13.5V10.5L4.5 10L5.3 8L4 5.9
                            L5.9 4L8 5.3L10 4.5Z"/><circle cx="12" cy="12" r="3.5"/>"#,
    Grip => r#"<g fill="black" stroke="none"><circle cx="7" cy="7" r="3"/>
               <circle cx="17" cy="7" r="3"/><circle cx="7" cy="17" r="3"/>
               <circle cx="17" cy="17" r="3"/></g>"#,
    More => r#"<g fill="black" stroke="none"><circle cx="4.5" cy="12" r="1.5"/>
               <circle cx="12" cy="12" r="1.5"/><circle cx="19.5" cy="12" r="1.5"/></g>"#,
    Close => r#"<path d="M5 5L19 19 M19 5L5 19"/>"#,
    Practice => r#"<rect x="2" y="4" width="20" height="16" rx="2.5"/>
                    <circle cx="8" cy="9" r="1.5"/><path d="M3 18L8 13L11 16L16 10.5L22 16.5"/>"#,
    EmptyHistory => r#"<rect x="6" y="7" width="16" height="14" rx="2.5"/>
                       <path d="M3 16Q2 15.5 2 14V5Q2 3 4 3H16Q17.5 3 18 4 M6 18L10 14L13 17L17 13L22 18"/>
                       <circle cx="11" cy="11" r="1"/>"#,
    ClearHistory => r#"<path d="M3 6H21 M9 6V3H15V6 M5 6L6 19Q6 21 8 21H16Q18 21 18 19L19 6
                                M10 10V17 M14 10V17"/>"#,
    Back => r#"<path d="M15.5 4L7.5 12L15.5 20"/>"#,

    // Selection and editing. Filled cells distinguish the two masking tools.
    Move => r#"<path d="M4 2.5L20.5 13L13.7 14.2L18 20L14.7 22L10.5 16L6 21Z"/>"#,
    Rectangle => r#"<rect x="2.5" y="4.5" width="19" height="15" rx="2.5"/>"#,
    Ellipse => r#"<circle cx="12" cy="12" r="9.5"/>"#,
    Arrow => r#"<path d="M4 20L20 4 M9 4H20V15"/>"#,
    Brush => r#"<path d="M9 12L17.5 3.5A2.12 2.12 0 0 1 20.5 6.5L12 15
                         M12 15Q12 21 2.5 21Q5 19 5 16Q5 12 9 12Z"/>"#,
    Mosaic => r#"<g stroke="none" fill="black"><rect x="3" y="3" width="18" height="18" rx="2" opacity=".2"/>
                 <path d="M3 5Q3 3 5 3H9V9H3Z M15 3H19Q21 3 21 5V9H15Z M9 9H15V15H9Z
                          M3 15H9V21H5Q3 21 3 19Z M15 15H21V19Q21 21 19 21H15Z"/></g>"#,
    Cover => r#"<rect x="3" y="5.5" width="18" height="13" rx="2.5" fill="black" stroke="none"/>"#,
    Undo => r#"<path d="M9 4L3 10L9 16 M3 10H15A6 6 0 0 1 21 16V19"/>"#,
    Redo => r#"<path d="M15 4L21 10L15 16 M21 10H9A6 6 0 0 0 3 16V19"/>"#,
}

impl Icon {
    pub fn element(self, color: u32, side: f32) -> AnyElement {
        svg()
            .data(self.artwork())
            .size(px(side))
            .flex_none()
            .text_color(rgb(color))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{DevicePixels, SvgRenderer, SvgSize, size};
    use std::sync::Arc;

    #[test]
    fn every_icon_renders_at_toolbar_and_retina_sizes() {
        let renderer = SvgRenderer::new(Arc::new(()));
        for &icon in Icon::ALL {
            let drawing = renderer.parse_svg(icon.artwork()).unwrap();
            for side in [10, 13, 16, 18, 20, 24, 32, 36, 46, 92] {
                let bounds = size(DevicePixels(side), DevicePixels(side));
                let image = renderer
                    .render_parsed(&drawing, SvgSize::ExactSize(bounds))
                    .unwrap();
                assert_eq!(image.size(0), bounds);
                let pixels = image.as_bytes(0).unwrap().as_chunks::<4>().0;
                assert!(
                    pixels.iter().any(|p| p[3] > 80),
                    "{icon:?} missing at {side}px"
                );
                // At a high resolution even rounded caps should leave a clear border.
                if side == 92 {
                    for (i, pixel) in pixels.iter().enumerate() {
                        let (x, y) = (i % 92, i / 92);
                        if x == 0 || y == 0 || x == 91 || y == 91 {
                            assert_eq!(pixel[3], 0, "{icon:?} touches the canvas edge");
                        }
                    }
                }
            }
        }
    }
}
