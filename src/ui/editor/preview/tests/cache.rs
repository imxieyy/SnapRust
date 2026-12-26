//! Every transition checks the displayed pixels against the export path.
use super::*;

fn photo(color: u8) -> FrozenFrame {
    FrozenFrame::from(RgbaImage::from_fn(640, 350, |x, y| {
        Rgba([x as u8, color, y as u8, 255])
    }))
    .with_origin([37, 53])
}

const CROP: Rect = [44, 61, 607, 315];

fn update(preview: &mut Preview, frame: &FrozenFrame, marks: &[Mark]) -> usize {
    let mut retired = 0;
    preview.update(frame, CROP, marks.iter(), Layout::Split, |_| retired += 1);
    let expected = paint::render(frame, CROP, marks);
    assert_eq!(pixel_differences(frame, CROP, preview, &expected), 0);
    retired
}

#[test]
fn clipping_the_last_visible_mark_releases_even_a_full_size_texture() {
    let frame = photo(104);
    let mut preview = Preview::default();
    let rect = mark(Tool::Rectangle, &[[83., 99.], [175., 121.]]);
    let marks = [&rect];
    preview.update(&frame, CROP, marks.into_iter(), Layout::Full, drop);
    assert_eq!(preview.layers().next().unwrap().0, CROP);
    let mut retired = 0;
    preview.update(
        &frame,
        [280, 125, 256, 199],
        marks.into_iter(),
        Layout::Full,
        |_| retired += 1,
    );
    assert_eq!(retired, 1);
    assert!(preview.layers().next().is_none());
}

#[test]
fn unchanged_layers_survive_moves_but_not_a_recapture() {
    let frame = photo(71);
    let mut preview = Preview::default();
    let mut marks = [
        mark(Tool::Rectangle, &[[72., 97.], [180., 168.]]),
        mark(Tool::Text, &[[390., 215.]]),
    ];
    assert_eq!(update(&mut preview, &frame, &marks), 0);
    assert_eq!(preview.patches.len(), 2);
    let label_texture = |preview: &Preview| {
        preview
            .patches
            .iter()
            .find(|p| p.region.indices.contains(&1))
            .unwrap()
            .texture
            .clone()
    };
    let label = label_texture(&preview);
    let ink = objects::text_bounds(&marks[1], CROP);
    assert_eq!(preview.text_bounds(1, &marks[1], CROP), ink);
    assert_eq!(update(&mut preview, &frame.clone(), &marks), 0);
    marks[0].points[0][0] += 10.;
    assert_eq!(update(&mut preview, &frame, &marks), 1);
    marks[0].color = [51, 52, 53];
    assert_eq!(update(&mut preview, &frame, &marks), 1);
    assert!(Arc::ptr_eq(&label, &label_texture(&preview)));

    let replacement = photo(99);
    assert_eq!(update(&mut preview, &replacement, &marks), 2);
    assert!(!Arc::ptr_eq(&label, &label_texture(&preview)));
    assert_eq!(update(&mut preview, &replacement, &marks[..1]), 1);
    assert_eq!(update(&mut preview, &replacement, &[]), 1);
    assert!(preview.patches.is_empty());
}

#[test]
fn moving_a_mosaic_between_groups_keeps_redactions_and_order_intact() {
    let frame = photo(64);
    let mut preview = Preview::default();
    let mut marks = [
        mark(Tool::Text, &[[40., 48.]]),
        mark(Tool::Cover, &[[71., 92.], [196., 148.]]),
        mark(Tool::Rectangle, &[[499., 124.], [610., 216.]]),
        mark(Tool::Mosaic, &[[370., 119.], [300., 82.]]),
    ];
    marks[0].text = "第一行\n下一行".into();
    update(&mut preview, &frame, &marks);
    assert_eq!(preview.patches.len(), 3);
    let separate = marks[3].clone();
    marks[3].points = vec![[577., 183.], [25., 44.]];
    assert_eq!(update(&mut preview, &frame, &marks), 3);
    assert_eq!(preview.patches.len(), 1);
    marks[3] = separate;
    assert_eq!(update(&mut preview, &frame, &marks), 1);
    assert_eq!(preview.patches.len(), 3);
    marks.swap(0, 1);
    update(&mut preview, &frame, &marks);
}

#[test]
fn clipped_text_must_be_measured_again_when_its_crop_or_content_changes() {
    let frame = photo(182);
    let mut preview = Preview::default();
    let mut text = mark(Tool::Text, &[[520., 278.]]);
    text.text = "中文测试\nsecond line".into();
    for crop in [CROP, [89, 95, 475, 210], CROP] {
        preview.update(&frame, crop, [&text].into_iter(), Layout::Split, drop);
        let expected = paint::render(&frame, crop, std::slice::from_ref(&text));
        assert_eq!(pixel_differences(&frame, crop, &preview, &expected), 0);
        assert_eq!(
            preview.text_bounds(0, &text, crop),
            objects::text_bounds(&text, crop)
        );
    }
    text.text = "替换".into();
    update(&mut preview, &frame, std::slice::from_ref(&text));
    text.points[0] = [201., 128.];
    update(&mut preview, &frame, &[text]);
}
