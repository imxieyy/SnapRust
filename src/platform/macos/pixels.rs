//! Core Graphics can read immutable Rust pixels directly. A provider owns
//! one strong reference, independent of the editor, history or worker queue.
use super::ffi;
use crate::{capture::Picture, frame::FrozenFrame};
use std::{ffi::c_void, ptr, sync::Arc};

pub(super) struct Provider(*mut c_void);

impl Provider {
    pub fn picture(image: &Picture) -> Self {
        Self::new(image, |v| v.as_raw())
    }

    pub fn frame(frame: &FrozenFrame) -> Self {
        if let Some(surface) = frame.surface() {
            return Self::new(surface, |v| v.bytes());
        }
        Self::new(&frame.texture().expect("packed capture"), |v| {
            v.as_bytes(0).expect("missing capture frame")
        })
    }

    fn new<T: Send + Sync + 'static>(owner: &Arc<T>, pixels: fn(&T) -> &[u8]) -> Self {
        let bytes = pixels(owner);
        let info = Arc::into_raw(owner.clone()).cast_mut().cast();
        // SAFETY: Both constructors select the entire immutable backing slice
        // inside owner. It cannot move or be mutated while the extra Arc exists.
        let raw = unsafe {
            ffi::CGDataProviderCreateWithData(
                info,
                bytes.as_ptr().cast(),
                bytes.len(),
                release::<T>,
            )
        };
        if raw.is_null() {
            // SAFETY: No provider took ownership of this reference.
            unsafe { release::<T>(info, ptr::null(), 0) };
        }
        Self(raw)
    }

    pub fn as_ptr(&self) -> *mut c_void {
        self.0
    }
}

impl Drop for Provider {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: Balance the create reference. Other users retain their own.
            unsafe { ffi::CGDataProviderRelease(self.0) }
        }
    }
}

unsafe extern "C" fn release<T: Send + Sync + 'static>(
    info: *mut c_void,
    _: *const c_void,
    _: usize,
) {
    // SAFETY: Core Graphics calls this exactly once, possibly on a worker.
    // info is the Arc pointer, not the address of its byte storage.
    unsafe { drop(Arc::from_raw(info.cast::<T>())) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn provider_keeps_rgba_and_bgra_alive_until_last_release() {
        let picture = Arc::new(image::RgbaImage::new(32, 8));
        let weak = Arc::downgrade(&picture);
        let provider = Provider::picture(&picture);
        assert!(!provider.as_ptr().is_null());
        drop(picture);
        assert_eq!(weak.strong_count(), 1);
        drop(provider);
        assert_eq!(weak.strong_count(), 0);

        let frame = FrozenFrame::from(image::RgbaImage::new(9, 4));
        let texture = Arc::downgrade(&frame.texture().unwrap());
        let provider = Provider::frame(&frame);
        assert!(!provider.as_ptr().is_null());
        drop(frame);
        assert_eq!(texture.strong_count(), 1);
        drop(provider);
        assert_eq!(texture.strong_count(), 0);
    }
}
