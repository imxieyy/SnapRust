//! Image operations and state shared by desktop backends. No windowing runtime
//! or system capture permissions are needed to use or test this crate.
pub mod actions;
pub mod annotations;
pub mod frame;
pub mod input;
pub mod ocr;
pub mod output;
pub mod paint;
pub mod reading;
pub mod scroll;
pub mod selection;

/// Pins and background encoders can share a completed image.
pub type Picture = std::sync::Arc<image::RgbaImage>;
