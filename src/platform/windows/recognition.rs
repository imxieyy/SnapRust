//! The worker owns an immutable image or a retained GPUI texture. Replies
//! carry the original editor/drag token even when setup or recognition fails.
mod native;
mod privacy;
mod qr;
#[cfg(test)]
mod tests;

use crate::{
    capture::Picture,
    events::{self, EditorReply, Recognition, RecognitionKind, SessionId},
    frame::FrozenFrame,
    paint::Rect,
    platform::Recognizer,
    selection,
};
use image::{GrayImage, Luma, RgbaImage};
use std::sync::atomic::{AtomicUsize, Ordering};

pub(crate) const SERVICE: Recognizer = Recognizer { picture, region };

type Answer = Result<Recognition, String>;
const INVALID: &str = "选区无效，请重新框选。";
const FAILED: &str = "本地识别失败，请缩小选区后重试。";

fn picture(image: &Picture, kind: RecognitionKind, token: SessionId) {
    let image = image.clone();
    dispatch(token, move || recognize(from_rgba(image), kind));
}

fn region(frame: &FrozenFrame, crop: Rect, kind: RecognitionKind, token: SessionId) {
    let local = frame.local_rect(crop);
    let texture = frame.texture();
    let [_, _, width, height] = frame.bounds();
    dispatch(token, move || {
        let data = texture
            .as_ref()
            .and_then(|t| t.as_bytes(0))
            .ok_or(INVALID)?;
        let gray = from_bgra(data, [width, height], local.ok_or(INVALID)?)?;
        drop(texture);
        recognize(gray, kind)
    });
}

fn dispatch(token: SessionId, work: impl FnOnce() -> Answer + Send + 'static) {
    // Rapid re-selection must not pin an unbounded number of old screenshots.
    static ACTIVE: AtomicUsize = AtomicUsize::new(0);
    let reply = move |answer| events::reply(token, EditorReply::Recognition(answer));
    if ACTIVE.fetch_add(1, Ordering::Relaxed) >= 2 {
        ACTIVE.fetch_sub(1, Ordering::Relaxed);
        reply(Err("正在识别上一选区，请稍后重试。".into()));
        return;
    }
    let thread = std::thread::Builder::new()
        .name("snaprust-recognition".into())
        .spawn(move || {
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(work))
                .unwrap_or_else(|_| Err(FAILED.into()));
            ACTIVE.fetch_sub(1, Ordering::Relaxed);
            reply(result);
        });
    if thread.is_err() {
        ACTIVE.fetch_sub(1, Ordering::Relaxed);
        reply(Err(FAILED.into()));
    }
}

/// Diagnostics reuse their sample across multiple recognition passes.
#[cfg(test)]
pub(crate) fn recognize_image(image: &RgbaImage, kind: RecognitionKind) -> Answer {
    recognize(from_rgba(image), kind)
}

// Consume the worker's Arc here so the full RGBA allocation can be released
// before OCR or QR decoding starts. Tests can also pass a borrowed sample.
fn from_rgba(image: impl std::ops::Deref<Target = RgbaImage>) -> GrayImage {
    GrayImage::from_fn(image.width(), image.height(), |x, y| {
        let [r, g, b, _] = image[(x, y)].0;
        luminance(r, g, b)
    })
}

fn luminance(r: u8, g: u8, b: u8) -> Luma<u8> {
    let sum = 77 * u16::from(r) + 150 * u16::from(g) + 29 * u16::from(b);
    Luma([((sum + 128) >> 8) as u8])
}

fn from_bgra(bytes: &[u8], [width, height]: [u32; 2], crop: Rect) -> Result<GrayImage, String> {
    let (pixels, tail) = bytes.as_chunks::<4>();
    if !tail.is_empty()
        || u64::from(width) * u64::from(height) != pixels.len() as u64
        || !selection::fits_inside(crop, [width, height])
    {
        return Err(INVALID.into());
    }
    let [x, y, w, h] = crop;
    Ok(GrayImage::from_fn(w, h, |u, v| {
        let index = (y + v) as usize * width as usize + (x + u) as usize;
        let [b, g, r, _] = pixels[index];
        luminance(r, g, b)
    }))
}

fn recognize(gray: GrayImage, kind: RecognitionKind) -> Answer {
    if gray.is_empty() {
        return Err(INVALID.into());
    }
    if kind == RecognitionKind::Qr {
        qr::decode(&gray)
    } else {
        native::recognize(gray, kind)
    }
}
