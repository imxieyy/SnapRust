//! Read-only native backing for the frozen image. Captures that cannot use
//! a shared surface fall back to a normal GPUI image.
use super::ffi;
use std::{
    ffi::c_void,
    ptr::{self, NonNull},
    slice,
};

pub(crate) struct Surface {
    handle: NonNull<c_void>,
    pixels: NonNull<u8>,
    dimensions: (u32, u32),
    stride: usize,
    len: usize,
}

// SAFETY: Capture.m completes the only write before acquiring a read lock.
// The compositor, OCR and application only read. The last owner releases
// the lock and reference, which IOSurface permits on any thread.
unsafe impl Send for Surface {}
unsafe impl Sync for Surface {}

impl Surface {
    /// # Safety
    /// The caller must lend a valid CGImage for this synchronous call.
    pub(super) unsafe fn from_capture(
        source: *const c_void,
        width: u32,
        height: u32,
    ) -> Option<Self> {
        let mut pixels = ptr::null();
        let mut stride = 0;
        // SAFETY: The capture callback lends its CGImage until we return.
        let handle = NonNull::new(unsafe {
            ffi::sr_surface_create(source, width, height, &mut pixels, &mut stride)
        })?;
        let len = stride.checked_mul(height as usize);
        if pixels.is_null()
            || stride < width as usize * 4
            || !stride.is_multiple_of(4)
            || len.is_none_or(|n| n > isize::MAX as usize)
        {
            // SAFETY: The returned create reference has not been shared.
            unsafe { ffi::sr_surface_release(handle.as_ptr()) };
            return None;
        }
        Some(Self {
            handle,
            dimensions: (width, height),
            pixels: NonNull::new(pixels.cast_mut())?,
            stride,
            len: len?,
        })
    }

    pub fn dimensions(&self) -> (u32, u32) {
        self.dimensions
    }

    pub fn stride(&self) -> usize {
        self.stride
    }

    pub fn as_ptr(&self) -> *mut c_void {
        self.handle.as_ptr()
    }

    pub fn bytes(&self) -> &[u8] {
        // SAFETY: Native creation validated stride and allocation size.
        // Our read lock spans the lifetime of this immutable slice.
        unsafe { slice::from_raw_parts(self.pixels.as_ptr(), self.len) }
    }
}

impl Drop for Surface {
    fn drop(&mut self) {
        // SAFETY: Exactly one create reference is owned by this wrapper.
        unsafe { ffi::sr_surface_release(self.handle.as_ptr()) }
    }
}
