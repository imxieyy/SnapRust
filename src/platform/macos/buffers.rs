//! macOS may cache freed, multi-megabyte malloc regions for minutes. Use
//! anonymous mappings for large zeroed byte buffers, such as RGBA frames.
//! Growing buffers (notably the PNG encoder) keep System's in-place realloc.
use std::{
    alloc::{GlobalAlloc, Layout, System, alloc_zeroed},
    ptr,
};

#[global_allocator]
static ALLOCATOR: BufferAllocator = BufferAllocator;

struct BufferAllocator;
const LARGE: usize = 4 * 1024 * 1024;

fn tracked(layout: Layout) -> bool {
    layout.align() == 1 && layout.size() >= LARGE
}

// GlobalAlloc::dealloc receives the original Layout but not the allocation
// method. For tracked byte arrays reserve one private byte after the slice:
// 0 = System, 1 = mmap. The user pointer and alignment do not change.
fn storage(layout: Layout) -> Option<Layout> {
    if tracked(layout) {
        Layout::array::<u8>(layout.size().checked_add(1)?).ok()
    } else {
        Some(layout)
    }
}

unsafe fn is_mapping(bytes: *mut u8, layout: Layout) -> bool {
    // SAFETY: Every tracked allocation initializes this byte before returning.
    tracked(layout) && unsafe { *bytes.add(layout.size()) == 1 }
}

unsafe fn tag_system(bytes: *mut u8, layout: Layout) -> *mut u8 {
    if !bytes.is_null() && tracked(layout) {
        // SAFETY: System allocated storage(layout), including the private byte.
        unsafe { *bytes.add(layout.size()) = 0 };
    }
    bytes
}

// SAFETY: Only alignment-one buffers can be mapped. The matching storage
// layout and tag select the correct release path on every thread. No
// allocator method logs, unwinds or recursively allocates.
unsafe impl GlobalAlloc for BufferAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let Some(raw) = storage(layout) else {
            return ptr::null_mut();
        };
        unsafe { tag_system(System.alloc(raw), layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        if !tracked(layout) {
            return unsafe { System.alloc_zeroed(layout) };
        }
        let Some(raw) = storage(layout) else {
            return ptr::null_mut();
        };
        // Anonymous pages are zeroed by macOS, without a file or shared handle.
        let mapping = unsafe {
            libc::mmap(
                ptr::null_mut(),
                raw.size(),
                libc::PROT_READ | libc::PROT_WRITE,
                libc::MAP_ANON | libc::MAP_PRIVATE,
                -1,
                0,
            )
        };
        if mapping == libc::MAP_FAILED {
            return ptr::null_mut();
        }
        let bytes = mapping.cast::<u8>();
        unsafe { *bytes.add(layout.size()) = 1 };
        bytes
    }

    unsafe fn dealloc(&self, bytes: *mut u8, layout: Layout) {
        let Some(raw) = storage(layout) else { return };
        if unsafe { is_mapping(bytes, layout) } {
            unsafe { libc::munmap(bytes.cast(), raw.size()) };
        } else {
            unsafe { System.dealloc(bytes, raw) };
        }
    }

    unsafe fn realloc(&self, bytes: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        // GlobalAlloc guarantees that the new size and old alignment are valid.
        let next = unsafe { Layout::from_size_align_unchecked(size, layout.align()) };
        let Some(raw) = storage(next) else {
            return ptr::null_mut();
        };
        if !unsafe { is_mapping(bytes, layout) } {
            let Some(old) = storage(layout) else {
                return ptr::null_mut();
            };
            return unsafe { tag_system(System.realloc(bytes, old, raw.size()), next) };
        }

        // A mapping which starts growing becomes a normal buffer. Preserve
        // the old mapping if the new allocation fails.
        let out = unsafe { self.alloc(next) };
        if !out.is_null() {
            unsafe {
                ptr::copy_nonoverlapping(bytes, out, layout.size().min(size));
                self.dealloc(bytes, layout);
            }
        }
        out
    }
}

/// Fallible allocation for a captured image. The Vec owns the exact layout
/// passed to the process allocator, including on an early rendering failure.
pub(super) fn capture_buffer(length: usize) -> Option<Vec<u8>> {
    let layout = Layout::array::<u8>(length).ok()?;
    if length == 0 {
        return None;
    }
    // SAFETY: Nonzero byte layout. The entire slice is initialized to zero,
    // and length == capacity matches the exact allocation on deallocation.
    let data = unsafe { alloc_zeroed(layout) };
    (!data.is_null()).then(|| unsafe { Vec::from_raw_parts(data, length, length) })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn map_only_large_byte_buffers() {
        assert!(!tracked(Layout::array::<u8>(LARGE - 1).unwrap()));
        assert!(tracked(Layout::array::<u8>(LARGE).unwrap()));
        assert!(!tracked(Layout::array::<u64>(LARGE).unwrap()));
        assert!(capture_buffer(0).is_none());
        assert!(capture_buffer(usize::MAX).is_none());
        let image = capture_buffer(LARGE).unwrap();
        assert!(image.iter().all(|&b| b == 0));
    }

    #[test]
    fn zeroed_mappings_preserve_data_when_growing_and_shrinking() {
        let large = 4 * 1024 * 1024 + 29;
        let mut bytes = vec![0_u8; large];
        assert!(bytes.iter().all(|&v| v == 0));
        bytes[..3].copy_from_slice(b"abc");
        bytes[large - 1] = 71;
        bytes.reserve_exact(large);
        assert_eq!(bytes[large - 1], 71);
        bytes.truncate(3);
        bytes.shrink_to_fit();
        assert_eq!(bytes.capacity(), 3);
        assert_eq!(&bytes, b"abc");
        bytes.reserve_exact(large);
        assert_eq!(&bytes, b"abc");
        std::thread::spawn(move || drop(bytes)).join().unwrap();
    }
}
