//! Windows Release diagnostic, from flattening a confirmed selection to
//! publishing the PNG. Excludes the file dialog and UI event delivery.
use super::{encode_png, file_identity, save_png};
use crate::{
    frame::BgraFrame,
    paint::{self, Mark, Tool},
};
use image::{Rgba, RgbaImage};
use std::{
    fs,
    path::Path,
    sync::Arc,
    time::{Duration, Instant},
};

const WARMUP: usize = 3;
const ROUNDS: usize = 20;
const STAGES: [&str; 6] = [
    "render",
    "dispatch",
    "identify",
    "PNG",
    "write+sync+publish",
    "total",
];
type Sample = [Duration; STAGES.len()];

#[test]
#[ignore = "Run the Windows save latency diagnostic explicitly in release mode"]
fn save_latency() {
    for scale in [1, 2] {
        let frame = desktop(scale);
        let mut creates = Vec::with_capacity(ROUNDS);
        let mut replaces = Vec::with_capacity(ROUNDS);
        for round in 0..WARMUP + ROUNDS {
            let directory = tempfile::tempdir().unwrap();
            let path = directory.path().join("模拟桌面.png");
            let first = save(&frame, &annotations(scale, false), &path, false);
            let second = save(&frame, &annotations(scale, true), &path, true);
            assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 1);
            directory.close().unwrap();
            if round >= WARMUP {
                creates.push(first);
                replaces.push(second);
            }
        }
        println!(
            "{}x{}: {WARMUP} warmups, {ROUNDS} measured pairs",
            frame.width(),
            frame.height()
        );
        report("create", &creates);
        report("replace", &replaces);
    }
}

fn report(operation: &str, samples: &[Sample]) {
    // Compute percentiles on each column independently, including the total
    // recorded for each save. P95 uses the nearest-rank definition.
    for (i, stage) in STAGES.iter().enumerate() {
        let mut times: Vec<_> = samples
            .iter()
            .map(|row| row[i].as_secs_f64() * 1000.)
            .collect();
        times.sort_unstable_by(f64::total_cmp);
        let median = times[ROUNDS / 2 - 1].midpoint(times[ROUNDS / 2]);
        let p95 = times[(ROUNDS * 95).div_ceil(100) - 1];
        println!("{operation} {stage}: median {median:.3} ms, p95 {p95:.3} ms");
    }
}

fn save(frame: &BgraFrame<Vec<u8>>, marks: &[Mark], path: &Path, replace: bool) -> Sample {
    let destination = path.to_owned();
    let start = Instant::now();
    // Same synchronous flattening as Editor::flattened. The test never
    // constructs a native text mark, so no window or font backend is needed.
    let image = Arc::new(paint::render(
        frame,
        frame.bounds(),
        marks,
        |_, _, _| unreachable!(),
    ));
    let rendered = Instant::now();
    // Mirror output::start and encode(Destination::File) with timestamps
    // around their actual operations. Measure to publication, before joining.
    let (sample, image, existed) = std::thread::spawn(move || {
        let started = Instant::now();
        let original = file_identity(&destination).unwrap();
        let existed = original.is_some();
        let identified = Instant::now();
        let png = encode_png(&image).unwrap();
        let encoded = Instant::now();
        save_png(&destination, original, &png).unwrap();
        let saved = Instant::now();
        let sample = [
            rendered - start,
            started - rendered,
            identified - started,
            encoded - identified,
            saved - encoded,
            saved - start,
        ];
        (sample, image, existed)
    })
    .join()
    .unwrap();

    // Decode only our own file outside the timed section. The cover color
    // changes between writes so a stale file would fail this comparison.
    assert_eq!(existed, replace);
    let decoded = image::open(path).unwrap().into_rgba8();
    assert!(decoded == *image);
    sample
}

fn annotations(scale: u32, replace: bool) -> [Mark; 4] {
    let s = scale as f32;
    let mark = |tool, [x, y]: [f32; 2], [u, v]: [f32; 2], color| Mark {
        tool,
        points: vec![[x * s, y * s], [u * s, v * s]],
        width: 4. * s,
        color,
        text: String::new(),
    };
    let cover = if replace { [20, 25, 38] } else { [50, 55, 68] };
    [
        mark(Tool::Rectangle, [320., 130.], [805., 310.], [215, 49, 44]),
        mark(Tool::Arrow, [980., 480.], [796., 317.], [21, 93, 240]),
        mark(Tool::Mosaic, [1180., 174.], [1440., 278.], [0; 3]),
        mark(Tool::Cover, [341., 718.], [548., 748.], cover),
    ]
}

// Generate an opaque sidebar, ruled document and textured gradient panel
// at fixed proportions. The same seed yields the same source on each run.
fn desktop(scale: u32) -> BgraFrame<Vec<u8>> {
    let mut seed = 0x1234_5678u32;
    let image = RgbaImage::from_fn(1920 * scale, 1080 * scale, |x, y| {
        let (u, v) = (x / scale, y / scale);
        let [r, g, b] = if v < 48 {
            [235, 238, 244]
        } else if u < 280 {
            if (28..218).contains(&u) && v % 42 < 6 {
                [142, 164, 188]
            } else {
                [28, 39, 60]
            }
        } else if (1080..1840).contains(&u) && (120..580).contains(&v) {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let grain = (seed >> 27) as u8;
            [
                ((u - 1080) / 4) as u8 + grain,
                (v / 3) as u8 + grain,
                205 + grain,
            ]
        } else if v.is_multiple_of(36) {
            [200, 210, 225]
        } else if v % 36 < 10 && u % 11 < 8 && u % 360 < 283 {
            [68, 77, 91]
        } else {
            [246, 248, 252]
        };
        Rgba([r, g, b, 255])
    });
    BgraFrame::from(image)
}
