//! One synchronous read on the capture worker, after selection is confirmed.
//! Only the selected rectangle is copied. No native handles cross threads.
use crate::frame::FrozenFrame;
use image::RgbaImage;
use std::{ffi::c_void, ptr};
use windows_sys::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BitBlt, CAPTUREBLT, CreateCompatibleDC, CreateDIBSection,
    DIB_RGB_COLORS, DeleteDC, DeleteObject, GdiFlush, GetDC, HBITMAP, HDC, HGDIOBJ, ReleaseDC,
    SRCCOPY, SelectObject,
};

const FAILED: &str = "截图失败，请检查显示器连接和屏幕访问权限后重试。";
const TOO_LARGE: &str = "截图区域过大或内存不足，请缩小选区后重试。";

/// Coordinates on the virtual desktop are signed physical pixels.
pub(crate) fn read(origin: [i32; 2], size: [u32; 2]) -> Result<FrozenFrame, &'static str> {
    let pixels = read_bgra(origin, size)?;
    FrozenFrame::from_bgra(size[0], size[1], pixels).ok_or(FAILED)
}

/// Scroll samples go straight to the stitcher. Reuse the DIB copy instead of
/// creating a GPUI texture and then allocating a second image for its pixels.
pub(super) fn read_scroll(origin: [i32; 2], size: [u32; 2]) -> Result<RgbaImage, &'static str> {
    into_rgba(size, read_bgra(origin, size)?)
}

fn into_rgba([width, height]: [u32; 2], mut pixels: Vec<u8>) -> Result<RgbaImage, &'static str> {
    for pixel in pixels.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    RgbaImage::from_raw(width, height, pixels).ok_or(FAILED)
}

fn read_bgra(origin: [i32; 2], size: [u32; 2]) -> Result<Vec<u8>, &'static str> {
    let area = Area::new(origin, size)?;
    // SAFETY: GetDC(NULL) borrows the screen DC for this worker only.
    let dc = unsafe { GetDC(ptr::null_mut()) };
    if dc.is_null() {
        return Err(FAILED);
    }
    let screen = Screen(dc);
    area.copy_from(screen.0)
}

struct Screen(HDC);

impl Drop for Screen {
    fn drop(&mut self) {
        // SAFETY: Return the borrowed DC on the acquiring thread.
        unsafe { ReleaseDC(ptr::null_mut(), self.0) };
    }
}

struct Area {
    origin: [i32; 2],
    width: i32,
    height: i32,
}

impl Area {
    fn new([x, y]: [i32; 2], [w, h]: [u32; 2]) -> Result<Self, &'static str> {
        // The DIB and the owned BGRA buffer coexist briefly. Bound the pair
        // to 256 MiB and respect the renderer's per-axis texture limit.
        if !(1..=16_384).contains(&w) || !(1..=16_384).contains(&h) || w * h > 256 * 1024 * 1024 / 8
        {
            return Err(TOO_LARGE);
        }
        let (width, height) = (w as i32, h as i32);
        if x.checked_add(width).is_none() || y.checked_add(height).is_none() {
            return Err(FAILED);
        }
        Ok(Self {
            origin: [x, y],
            width,
            height,
        })
    }

    fn copy_from(&self, source: HDC) -> Result<Vec<u8>, &'static str> {
        let [x, y] = self.origin;
        let dib = Dib::new(self, source)?;
        // SAFETY: Both DCs are local to this worker. The top-down DIB covers
        // the entire destination. Flush outstanding GDI writes before access.
        unsafe {
            if BitBlt(
                dib.dc,
                0,
                0,
                self.width,
                self.height,
                source,
                x,
                y,
                SRCCOPY | CAPTUREBLT,
            ) == 0
                || GdiFlush() == 0
            {
                return Err(FAILED);
            }
        }
        let len = self.width as usize * self.height as usize * 4;
        let mut pixels = Vec::<u8>::new();
        pixels.try_reserve_exact(len).map_err(|_| TOO_LARGE)?;
        // SAFETY: 32-bit DIB rows are packed, and the DIB owns all len bytes
        // while we copy. BI_RGB leaves byte four unspecified. Initialize it
        // before exposing any pixel as a Rust value.
        unsafe {
            ptr::copy_nonoverlapping(dib.bits.cast::<u8>(), pixels.as_mut_ptr(), len);
            for alpha in pixels.spare_capacity_mut()[..len]
                .iter_mut()
                .skip(3)
                .step_by(4)
            {
                alpha.write(255);
            }
            pixels.set_len(len);
        }
        Ok(pixels)
    }
}

struct Dib {
    dc: HDC,
    bitmap: HBITMAP,
    previous: HGDIOBJ,
    bits: *mut c_void,
}

impl Dib {
    fn new(area: &Area, source: HDC) -> Result<Self, &'static str> {
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: area.width,
                biHeight: -area.height,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                ..Default::default()
            },
            ..Default::default()
        };
        // SAFETY: The compatible memory DC and its selected bitmap are used
        // only on this thread. Drop handles partial initialization as well.
        unsafe {
            let dc = CreateCompatibleDC(source);
            if dc.is_null() {
                return Err(FAILED);
            }
            let mut dib = Self {
                dc,
                bitmap: ptr::null_mut(),
                previous: ptr::null_mut(),
                bits: ptr::null_mut(),
            };
            dib.bitmap =
                CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut dib.bits, ptr::null_mut(), 0);
            if dib.bitmap.is_null() || dib.bits.is_null() {
                return Err(TOO_LARGE);
            }
            dib.previous = SelectObject(dc, dib.bitmap);
            if dib.previous.is_null() {
                return Err(FAILED);
            }
            Ok(dib)
        }
    }
}

impl Drop for Dib {
    fn drop(&mut self) {
        // SAFETY: Restore the borrowed stock bitmap before destroying our
        // memory DC. Deleting the owned DIB also frees its pixel storage.
        unsafe {
            if !self.previous.is_null() {
                SelectObject(self.dc, self.previous);
            }
            DeleteDC(self.dc);
            if !self.bitmap.is_null() {
                DeleteObject(self.bitmap);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::Graphics::Gdi::SetWindowOrgEx;

    #[test]
    fn bound_both_buffers_and_reject_coordinate_overflow_before_opening_a_dc() {
        for size in [
            [0, 1],
            [1, 0],
            [16_385, 1],
            [8192, 4097],
            [u32::MAX, u32::MAX],
        ] {
            assert!(Area::new([0, 0], size).is_err());
        }
        assert!(Area::new([i32::MAX, 0], [1, 1]).is_err());
        assert!(Area::new([0, i32::MAX], [1, 1]).is_err());
        assert!(Area::new([-8192, -4096], [8192, 4096]).is_ok());
    }

    #[test]
    fn synthetic_dc_preserves_cropped_rows_colors_and_negative_desktop_origin() {
        // CreateCompatibleDC(NULL) creates an empty memory DC, never a screen DC.
        let src = Dib::new(&Area::new([0, 0], [5, 3]).unwrap(), ptr::null_mut()).unwrap();
        let mut bytes = [0u8; 5 * 3 * 4];
        for (i, pixel) in bytes.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            pixel.copy_from_slice(&[i as u8, 17, 200, 0]);
        }
        // SAFETY: This test alone owns the fresh 5×3 memory bitmap. Shift
        // its logical origin to simulate a monitor above and left of primary.
        unsafe {
            assert_ne!(GdiFlush(), 0);
            ptr::copy_nonoverlapping(bytes.as_ptr(), src.bits.cast::<u8>(), bytes.len());
            assert_ne!(SetWindowOrgEx(src.dc, -1920, -1080, ptr::null_mut()), 0);
        }
        let pixels = Area::new([-1919, -1079], [3, 2])
            .unwrap()
            .copy_from(src.dc)
            .unwrap();
        drop(src);
        let frame = FrozenFrame::from_bgra(3, 2, pixels.clone()).unwrap();
        assert_eq!(frame.bounds(), [0, 0, 3, 2]);
        assert_eq!(frame.get_pixel(0, 0).0, [200, 17, 6, 255]);
        assert_eq!(frame.get_pixel(2, 1).0, [200, 17, 13, 255]);
        let buffer = pixels.as_ptr();
        let sample = into_rgba([3, 2], pixels).unwrap();
        assert_eq!(sample.as_ptr(), buffer);
        assert_eq!(sample, frame.pixels().region(frame.bounds()));
    }
}
