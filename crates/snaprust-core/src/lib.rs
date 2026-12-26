//! Image operations and state shared by desktop backends. No windowing runtime
//! or system capture permissions are needed to use or test this crate.
pub mod actions;
pub mod annotations;
pub mod frame;
pub mod history;
pub mod input;
pub mod ocr;
pub mod output;
pub mod paint;
pub mod reading;
pub mod scroll;
pub mod selection;

/// A completed output can be held by a pin, history and an encoder at once.
pub type Picture = std::sync::Arc<image::RgbaImage>;
