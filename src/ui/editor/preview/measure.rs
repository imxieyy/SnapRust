//! Release-only diagnostic for the CPU path before a GPUI texture upload.
//! No screen or pasteboard access. The former full-crop path is the control.
use super::*;
use std::{hint::black_box, time::Instant};

#[test]
#[ignore = "Run manually with an optional SNAP_INPUT path in release mode"]
fn compare_preview() {
    let input = std::env::var_os("SNAP_INPUT");
    let raw = match input {
        Some(path) => image::open(path).unwrap().to_rgba8(),
        None => image::RgbaImage::from_fn(2940, 1912, |x, y| {
            image::Rgba([x as u8, y as u8, (x + y) as u8, 255])
        }),
    };
    assert_eq!(raw.dimensions(), (2940, 1912));
    let frame = FrozenFrame::from(raw.clone());
    let base_bytes = frame.stride() * frame.height() as usize;
    println!(
        "pixel storage, bytes: before {}, after {}",
        raw.len() + base_bytes,
        base_bytes
    );
    for crop in [[0, 0, 2940, 1912], [22, 41, 1600, 900]] {
        let mut mark = Mark {
            tool: Tool::Rectangle,
            points: vec![[258., 198.], [680., 460.]],
            color: [222, 25, 46],
            width: 6.,
            text: String::new(),
        };
        let mut times = [vec![], vec![]];
        for i in 0..65 {
            mark.points[1][0] = 680. + (i % 12) as f32;
            for method in [i % 2, 1 - i % 2] {
                let start = Instant::now();
                if method == 0 {
                    let [x, y, w, h] = crop;
                    let mut pixels = image::RgbaImage::new(w, h);
                    let stride = raw.width() as usize * 4;
                    let start = y as usize * stride + x as usize * 4;
                    let rows = raw.as_raw()[start..].chunks(stride);
                    for (dst, src) in pixels.as_mut().chunks_exact_mut(w as usize * 4).zip(rows) {
                        dst.copy_from_slice(&src[..dst.len()]);
                    }
                    paint::apply(&mut pixels, &mark, [x, y]);
                    black_box(ui::texture(pixels));
                } else {
                    black_box(Preview::build(&frame, crop, &[], Some(&mark), true).unwrap());
                }
                if i >= 5 {
                    times[method].push(start.elapsed().as_nanos());
                }
            }
        }
        for (label, mut samples) in ["full", "patch"].into_iter().zip(times) {
            samples.sort_unstable();
            println!(
                "{}x{} {} 60 frames: median {} us, p95 {} us",
                crop[2],
                crop[3],
                label,
                samples[30] / 1000,
                samples[56] / 1000
            );
        }
    }
}
