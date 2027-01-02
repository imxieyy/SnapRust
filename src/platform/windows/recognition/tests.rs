use super::*;
use crate::paint::{self, Mark, Tool};
use image::Rgba;
use std::time::Instant;

#[test]
fn rgba_worker_releases_last_reference_before_recognition() {
    let image = Picture::new(RgbaImage::from_fn(4, 3, |x, y| {
        Rgba([x as u8 * 60, y as u8 * 70, 211, 255])
    }));
    let weak = Picture::downgrade(&image);
    let expected = FrozenFrame::from((*image).clone()).texture().unwrap();
    let gray = from_rgba(image);
    assert!(weak.upgrade().is_none());
    assert_eq!(
        gray,
        from_bgra(expected.as_bytes(0).unwrap(), [4, 3], [0, 0, 4, 3]).unwrap()
    );
}

#[test]
fn bgra_crop_uses_local_offset_and_omits_neighbors() {
    let pixels = RgbaImage::from_fn(9, 6, |x, y| Rgba([40 * y as u8, 20 * x as u8, 5, 255]));
    let frame = FrozenFrame::from(pixels).with_origin([109, 40]);
    let texture = frame.texture().unwrap();
    let bytes = texture.as_bytes(0).unwrap();
    let crop = frame.local_rect([114, 42, 3, 2]).unwrap();
    let gray = from_bgra(bytes, [9, 6], crop).unwrap();
    assert_eq!(gray.dimensions(), (3, 2));
    assert_eq!(gray[(0, 0)], luminance(80, 100, 5));
    assert_eq!(gray[(2, 1)], luminance(120, 140, 5));
    assert!(from_bgra(&bytes[..4], [9, 6], crop).is_err());
    assert!(from_bgra(bytes, [9, 6], [u32::MAX, 0, 2, 2]).is_err());
}

#[test]
fn clip_word_boxes_outward_to_source_pixels() {
    assert_eq!(
        native::clip([-2., 2.3, 6.8, 14.], (10, 10)),
        Some([0, 2, 5, 8])
    );
    assert_eq!(native::clip([10., 3., 2., 4.], (10, 10)), None);
    assert_eq!(native::clip([0., f32::NAN, 2., 3.], (10, 10)), None);
}

fn sample(lines: &[&str]) -> RgbaImage {
    let mut image = RgbaImage::from_pixel(900, 80 * lines.len() as u32 + 40, Rgba([255; 4]));
    for (index, line) in lines.iter().enumerate() {
        let mark = Mark {
            tool: Tool::Text,
            points: vec![[30., 20. + 80. * index as f32]],
            color: [20, 25, 38],
            width: 6.,
            text: (*line).to_owned(),
        };
        paint::apply(&mut image, &mark, [0, 0]);
    }
    image
}

fn similarity(expected: &str, text: &str) -> f64 {
    let normalized = |s: &str| {
        s.to_lowercase()
            .chars()
            .filter(|c| !c.is_whitespace())
            .collect::<Vec<_>>()
    };
    let (a, b) = (normalized(expected), normalized(text));
    let mut row: Vec<_> = (0..=b.len()).collect();
    for (i, x) in a.iter().enumerate() {
        let mut prev = row[0];
        row[0] = i + 1;
        for (j, y) in b.iter().enumerate() {
            let change = prev + usize::from(x != y);
            prev = row[j + 1];
            row[j + 1] = change.min(row[j] + 1).min(prev + 1);
        }
    }
    1. - row[b.len()] as f64 / a.len().max(b.len()).max(1) as f64
}

#[test]
#[ignore = "Release diagnostic using installed Windows OCR languages and generated text only"]
fn synthetic_ocr() {
    let lines = ["本地文字识别测试", "Windows SnapRust 2026"];
    let image = sample(&lines);
    let mut times = Vec::new();
    for round in 0..6 {
        let start = Instant::now();
        let Recognition::Text(text) = recognize_image(&image, RecognitionKind::Text).unwrap()
        else {
            panic!("missing text result");
        };
        let elapsed = start.elapsed();
        if round == 0 {
            let score = similarity(&lines.join(""), &text);
            println!(
                "first OCR {:.2} ms, normalized character similarity {:.1}%",
                elapsed.as_secs_f64() * 1000.,
                score * 100.
            );
            assert!(
                score >= 0.65,
                "check the installed Chinese and English OCR languages"
            );
        } else {
            times.push(elapsed);
        }
    }
    times.sort_unstable();
    println!(
        "5 subsequent OCR calls, median {:.2} ms",
        times[2].as_secs_f64() * 1000.
    );
    let start = Instant::now();
    let Recognition::Layout(boxes) = recognize_image(&image, RecognitionKind::Layout).unwrap()
    else {
        panic!("missing layout");
    };
    println!(
        "layout {:.2} ms, {} boxes",
        start.elapsed().as_secs_f64() * 1000.,
        boxes.len()
    );
    assert!(boxes.iter().any(|r| r[1] < 80));
    assert!(boxes.iter().any(|r| r[1] >= 80));
    assert!(
        boxes
            .iter()
            .all(|[x, y, w, h]| x + w <= image.width() && y + h <= image.height())
    );

    // Send only the selected row. Neither line may bring along its neighbour.
    for (i, expected) in lines.iter().enumerate() {
        let strip = image::imageops::crop_imm(&image, 0, i as u32 * 80, image.width(), 80);
        let Recognition::Text(text) =
            recognize_image(&strip.to_image(), RecognitionKind::Text).unwrap()
        else {
            panic!("missing selected line")
        };
        assert!(similarity(expected, &text) >= 0.65);
        assert!(!text.contains('\n'));
    }
    let blank = RgbaImage::from_pixel(800, 120, Rgba([255; 4]));
    assert!(matches!(
        recognize_image(&blank, RecognitionKind::Layout),
        Ok(Recognition::Layout(boxes)) if boxes.is_empty()
    ));
    assert!(matches!(
        recognize_image(&blank, RecognitionKind::Text),
        Err(reason) if reason.contains("未识别到文字")
    ));
}
