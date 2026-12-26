//! Release-only diagnostic for the CPU path before a GPUI texture upload.
//! No screen or pasteboard access. The former full-crop path is the control.
use super::*;
use crate::platform;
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
        let mut preview = Preview::default();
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
                    preview.update(&frame, crop, std::iter::once(&mark), Layout::Split, drop);
                    black_box(&preview);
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

// Exercise an existing mark, not a newly drawn draft. The input is synthetic
// even when SNAP_INPUT is set. No GPUI window or GPU is required.
#[test]
#[ignore = "Measure dragging committed marks on a synthetic 4K frame in release mode"]
fn drag_preview() {
    use super::tests::mark;
    let raw = image::RgbaImage::from_fn(3840, 2160, |x, y| {
        image::Rgba([x as u8, y as u8, (x + y) as u8, 255])
    });
    let frame = FrozenFrame::from(raw);
    let rect = |x, y| mark(Tool::Rectangle, &[[x, y], [x + 180., y + 100.]]);
    let first = rect(48., 48.);
    measure_drag(&frame, "one", vec![first.clone()], true);
    measure_drag(&frame, "near", vec![first.clone(), rect(300., 220.)], true);
    measure_drag(
        &frame,
        "opposite",
        vec![first.clone(), rect(3610., 2010.)],
        true,
    );
    measure_drag(&frame, "full-crop", vec![first], false);
    let points: Vec<_> = (0..10_000)
        .map(|i| {
            let t = i as f32;
            [48. + t * 0.1, 160. + 60. * (t / 240.).sin()]
        })
        .collect();
    measure_drag(
        &frame,
        "brush-10000",
        vec![mark(Tool::Brush, &points)],
        true,
    );
    if platform::SERVICES.text.is_some() {
        let labels = (0..20)
            .map(|i| {
                mark(
                    Tool::Text,
                    &[[48. + (i % 5) as f32 * 240., 48. + (i / 5) as f32 * 120.]],
                )
            })
            .collect();
        measure_drag(&frame, "text-20", labels, true);
    }
}

fn measure_drag(frame: &FrozenFrame, name: &str, marks: Vec<Mark>, local: bool) {
    use crate::ui::editor::objects::text_bounds;
    use snaprust_core::annotations::{self, Annotations, MarkDrag};
    let crop = frame.bounds();
    let mut history = Annotations::default();
    history.commit(marks);
    let first = &history.marks()[0];
    let origin = first.points[0].map(|v| v as u32);
    let drag = MarkDrag::new(&history, 0, origin, None, text_bounds(first, crop)).unwrap();
    let mut samples = Vec::with_capacity(60);
    let mut bytes = 0;
    let mut preview = Preview::default();
    let layout = if local { Layout::Split } else { Layout::Full };
    for i in 0..65 {
        let pointer = [origin[0] + 1 + i % 24, origin[1] + 1 + i % 12];
        let start = Instant::now();
        assert!(drag.update(&mut history, pointer, crop));
        preview.update(frame, crop, history.marks().iter(), layout, drop);
        let selected = &history.marks()[0];
        black_box(annotations::bounds(
            selected,
            preview.text_bounds(0, selected, crop),
        ));
        let elapsed = start.elapsed();
        if i >= 5 {
            samples.push(elapsed);
            bytes = bytes.max(
                preview
                    .layers()
                    .map(|(_, texture)| texture.as_bytes(0).unwrap().len())
                    .sum::<usize>(),
            );
        }
        if i == 64 {
            let expected = paint::render(frame, crop, history.marks());
            assert_eq!(
                super::tests::pixel_differences(frame, crop, &preview, &expected),
                0
            );
        }
    }
    assert!(drag.finish(&mut history));
    history.undo();
    assert_eq!(history.marks()[0].points[0].map(|v| v as u32), origin);
    samples.sort_unstable();
    println!(
        "{name}: median {} us, p95 {} us, max resident textures {bytes} bytes",
        samples[30].as_micros(),
        samples[56].as_micros()
    );
}
