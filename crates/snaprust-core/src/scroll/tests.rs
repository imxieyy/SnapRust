use super::{Progress::*, *};
use image::Rgba;

// The body is part of a taller document. Top and bottom bars stay attached
// to the viewport. Drawing a taller viewport produces the expected full image.
fn page(w: u32, h: u32, offset: u32, top: u32, bottom: u32) -> RgbaImage {
    RgbaImage::from_fn(w, h, |x, y| {
        if y < top {
            Rgba([245, y as u8, x as u8, 255])
        } else if y >= h - bottom {
            Rgba([210, (h - y) as u8, x as u8, 255])
        } else {
            let line = y + offset;
            Rgba([line as u8, (line >> 8) as u8, x as u8, 255])
        }
    })
}

#[test]
fn fixed_bars_appear_once_after_multiple_steps_and_duplicates() {
    let frame = |offset| page(240, 300, offset, 44, 31);
    let mut stitcher = Stitcher::new(frame(0)).unwrap();
    assert_eq!(stitcher.push(frame(90)), Added(90));
    assert_eq!(stitcher.push(frame(90)), Unchanged);
    assert_eq!(stitcher.push(frame(91)), Added(1));
    assert_eq!(stitcher.push(frame(231)), Added(140));
    assert_eq!(stitcher.height(), 531);
    assert_eq!(stitcher.finish(), page(240, 531, 0, 44, 31));
}

#[test]
fn retries_always_use_the_last_accepted_frame() {
    let frame = |offset| page(100, 240, offset, 0, 0);
    let mut stitcher = Stitcher::new(frame(0)).unwrap();
    assert_eq!(stitcher.push(frame(80)), Added(80));
    assert_eq!(stitcher.push(frame(18)), NoMatch);
    assert_eq!(stitcher.push(frame(300)), NoMatch); // insufficient overlap
    assert_eq!(stitcher.push(frame(990)), NoMatch);
    assert_eq!(stitcher.push(page(101, 240, 125, 0, 0)), NoMatch);
    assert_eq!(stitcher.push(page(100, 239, 125, 0, 0)), NoMatch);
    assert_eq!(stitcher.height(), 320);
    assert_eq!(stitcher.push(frame(80)), Unchanged);
    assert_eq!(stitcher.push(frame(125)), Added(45));
    assert_eq!(stitcher.finish(), page(100, 365, 0, 0, 0));
}

#[test]
fn scrollbar_changes_do_not_shift_or_trim_the_output() {
    let frame = |offset, thumb| {
        let mut image = page(400, 300, offset, 25, 20);
        for y in thumb..thumb + 32 {
            for x in 386..400 {
                image[(x, y)] = Rgba([167, 174, 182, 255]);
            }
        }
        image
    };
    let first = frame(0, 30);
    let mut stitcher = Stitcher::new(first.clone()).unwrap();
    assert_eq!(stitcher.push(frame(0, 36)), Unchanged);
    let next = frame(77, 126);
    assert_eq!(stitcher.push(next.clone()), Added(77));
    let result = stitcher.finish();
    assert_eq!(result.dimensions(), (400, 377));
    // Only the independently moving scrollbar can differ from the document.
    let expected = page(400, 377, 0, 25, 20);
    for y in 0..377 {
        for x in 0..386 {
            assert_eq!(result[(x, y)], expected[(x, y)]);
        }
    }
    assert_eq!(result[(399, 30)], first[(399, 30)]);
    assert_eq!(result[(399, 376)], next[(399, 299)]);
}

#[test]
fn ambiguous_or_blank_content_never_extends_the_page() {
    let stripes = |offset: u32, period: u32| {
        RgbaImage::from_fn(140, 300, |x, y| {
            Rgba([x as u8, ((y + offset) % period) as u8, 83, 255])
        })
    };
    for period in [12, 150, 250] {
        let first = stripes(0, period);
        let mut stitcher = Stitcher::new(first.clone()).unwrap();
        assert_eq!(stitcher.push(stripes(71, period)), NoMatch);
        assert_eq!(stitcher.finish(), first);
    }
    // A 245-pixel reverse jump looks exactly like a five-pixel advance.
    // The reverse overlap is too short to join but still exposes the alias.
    let mut stitcher = Stitcher::new(stripes(245, 250)).unwrap();
    assert_eq!(stitcher.push(stripes(0, 250)), NoMatch);
    let blank = RgbaImage::from_pixel(150, 240, Rgba([255; 4]));
    let mut stitcher = Stitcher::new(blank.clone()).unwrap();
    assert_eq!(stitcher.push(blank.clone()), Unchanged);
    assert_eq!(stitcher.push(page(150, 240, 0, 0, 0)), NoMatch);
    assert_eq!(stitcher.finish(), blank);
}

#[test]
fn document_with_line_spacing_does_not_require_unique_blank_rows() {
    let lines = |h, offset| {
        RgbaImage::from_fn(160, h, |x, y| {
            let y: u32 = y + offset;
            if y % 32 < 18 && (30..126).contains(&x) && (x * 105 + y * 61) % 257 < 130 {
                Rgba([20, 20, 20, 255])
            } else {
                Rgba([255; 4])
            }
        })
    };
    let mut stitcher = Stitcher::new(lines(240, 0)).unwrap();
    assert_eq!(stitcher.push(lines(240, 73)), Added(73));
    assert_eq!(stitcher.finish(), lines(313, 0));
}

#[test]
fn partial_motion_and_disagreeing_frames_are_rejected() {
    let first = page(160, 320, 0, 0, 0);
    let mut stitcher = Stitcher::new(first.clone()).unwrap();
    // A small moving element is insufficient. A large moving area with
    // unrelated changes elsewhere is also an unsafe seam.
    for (rows, changed_header) in [(95..110, 0), (115..280, 100)] {
        let mut next = first.clone();
        for y in rows {
            for x in 0..160 {
                next[(x, y)] = first[(x, y + 30)];
            }
        }
        for y in 0..changed_header {
            for x in 0..160 {
                next[(x, y)] = Rgba([70, 11, 22, 255]);
            }
        }
        assert_eq!(stitcher.push(next), NoMatch);
    }
    assert_eq!(stitcher.finish(), first);
}

#[test]
fn only_valid_rgba_rows_are_copied_even_with_trailing_storage() {
    let frame = |h, offset| {
        RgbaImage::from_fn(64, h, |x, y| {
            Rgba([x as u8, (y + offset) as u8, 80, (x + y + offset) as u8])
        })
    };
    let padded = |offset| {
        let mut bytes = frame(96, offset).into_raw();
        bytes.extend_from_slice(&[1; 64 * 4]);
        RgbaImage::from_raw(64, 96, bytes).unwrap()
    };
    let mut stitcher = Stitcher::new(padded(0)).unwrap();
    assert_eq!(stitcher.height(), 96);
    assert_eq!(stitcher.push(padded(43)), Added(43));
    assert_eq!(stitcher.finish().into_raw(), frame(139, 0).into_raw());
}

#[test]
fn limits_are_checked_before_mutation_and_smaller_steps_remain_possible() {
    assert!(!supported_size(63, 96));
    assert!(!supported_size(64, 95));
    assert!(supported_size(64, 96));
    assert!(supported_size(4096, 4096));
    assert!(!supported_size(4096, 4097));
    assert!(!supported_size(u32::MAX, u32::MAX));
    assert!(Stitcher::new(RgbaImage::new(0, 0)).is_err());
    assert!(Stitcher::new(RgbaImage::new(64, 16001)).is_err());
    let mut stitcher = Stitcher::new(page(64, 15950, 0, 0, 0)).unwrap();
    assert_eq!(stitcher.push(page(64, 15950, 80, 0, 0)), Limit);
    assert_eq!(stitcher.height(), 15950);
    assert_eq!(stitcher.push(page(64, 15950, 50, 0, 0)), Added(50));
    assert_eq!(stitcher.finish(), page(64, 16000, 0, 0, 0));
}

#[test]
fn retina_join_preserves_every_pixel_and_reuses_the_output_buffer() {
    let mut stitcher = Stitcher::new(page(2940, 1912, 0, 96, 40)).unwrap();
    assert_eq!(stitcher.push(page(2940, 1912, 701, 96, 40)), Added(701));
    let storage = stitcher.pixels.as_ptr();
    let result = stitcher.finish();
    assert_eq!(result.as_ptr(), storage);
    assert_eq!(result, page(2940, 2613, 0, 96, 40));
}

#[test]
fn retina_text_edges_can_change_slightly_without_altering_output_pixels() {
    // A text page with alternating ink and whitespace. Every line of ink
    // includes a sampled edge pixel which redraws one or two shades lighter.
    fn viewport(offset: u32, redraw: bool) -> RgbaImage {
        RgbaImage::from_fn(1746, 1148, |x, y| {
            let line = y + offset;
            let col = x / 13;
            if line % 40 >= 20 || (x >= 60 && (line >> (col % 13)) & 1 == 0) {
                return Rgba([255; 4]);
            }
            let edge = if redraw && x == 46 {
                1 + (y % 2) as u8
            } else {
                0
            };
            Rgba([40 + edge, 40 + edge, 40 + edge, 255])
        })
    }
    let first = viewport(0, false);
    let next = viewport(320, true);
    let mut stitcher = Stitcher::new(first.clone()).unwrap();
    assert_eq!(stitcher.push(viewport(0, true)), Unchanged);
    // The same coarse key cannot authorize a visibly different row.
    let mut wrong = next.clone();
    for y in 0..wrong.height() {
        if wrong[(46, y)][0] < 255 {
            wrong[(46, y)] = Rgba([52, 52, 52, 255]);
        }
    }
    assert_eq!(stitcher.push(wrong), NoMatch);
    assert_eq!(stitcher.push(next.clone()), Added(320));
    assert_eq!(stitcher.push(first.clone()), NoMatch);
    let result = stitcher.finish();
    assert_eq!(result.dimensions(), (1746, 1468));
    // Quantization is only for matching. Both retained and appended pixels
    // must keep their original channel values.
    assert_eq!(result[(46, 10)], first[(46, 10)]);
    assert_eq!(result[(46, 1161)], next[(46, 841)]);
    assert_eq!(result[(46, 1161)][0], 42);
}
