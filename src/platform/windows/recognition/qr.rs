//! Decode only. Never follow URLs or execute payloads.
use super::{Answer, Recognition};
use image::GrayImage;
use rqrr::PreparedImage;

pub(super) fn decode(image: &GrayImage) -> Answer {
    let (width, height) = image.dimensions();
    if width < 21 || height < 21 {
        return Err("选区太小，请完整框选二维码。".into());
    }
    let mut input =
        PreparedImage::prepare_from_greyscale(width as usize, height as usize, |x, y| {
            image[(x as u32, y as u32)][0]
        });
    let mut payloads = Vec::new();
    for grid in input.detect_grids() {
        if let Ok((_, text)) = grid.decode()
            && !text.is_empty()
        {
            payloads.push(text.replace('\0', "�"));
        }
    }
    if payloads.is_empty() {
        return Err("未读到二维码内容，请完整框选清晰的二维码。".into());
    }
    Ok(Recognition::Qr(payloads.join("\n")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Luma;

    #[test]
    fn local_qr_and_empty_selection() {
        // Version 1-L byte mode, mask 0, payload "SnapRust". Each row is
        // 21 modules, MSB first. Add a four-module white quiet zone.
        let rows: [u32; 21] = [
            0x1fc57f, 0x104141, 0x17545d, 0x17415d, 0x174b5d, 0x104e41, 0x1fd57f, 0x001400,
            0x1df5c4, 0x0c0217, 0x18fa73, 0x1f1f91, 0x18da51, 0x001458, 0x1fd13f, 0x105842,
            0x175178, 0x174e9a, 0x1756f5, 0x1057b2, 0x1fd2df,
        ];
        let image = GrayImage::from_fn(174, 174, |x, y| {
            let (x, y) = (x / 6, y / 6);
            let dark = (4..25).contains(&x)
                && (4..25).contains(&y)
                && rows[(y - 4) as usize] & (1 << (24 - x)) != 0;
            Luma([if dark { 0 } else { 255 }])
        });
        assert_eq!(decode(&image), Ok(Recognition::Qr("SnapRust".into())));
        assert!(decode(&GrayImage::new(0, 0)).is_err());
        assert!(decode(&GrayImage::from_pixel(80, 80, Luma([255]))).is_err());
    }
}
