use super::*;
use crate::{frame::BgraFrame, paint::render};
use image::{Rgba, RgbaImage};

const CROP: Rect = [20, 40, 120, 100];

fn mark(tool: Tool, points: &[[f32; 2]]) -> Mark {
    Mark {
        tool,
        points: points.to_vec(),
        color: [40, 90, 130],
        width: 4.,
        text: String::new(),
    }
}

#[test]
fn hollow_shapes_hit_the_outline_and_leave_interior_clickable() {
    for tool in [Tool::Rectangle, Tool::Ellipse, Tool::Cover, Tool::Mosaic] {
        let shape = mark(tool, &[[125., 110.], [25., 50.]]);
        assert!(hit(&shape, [75, 50], 2, None));
        assert!(!hit(&shape, [75, 42], 2, None));
        assert_eq!(
            hit(&shape, [75, 80], 2, None),
            matches!(tool, Tool::Cover | Tool::Mosaic)
        );
        assert_eq!(hit(&shape, [25, 50], 2, None), tool != Tool::Ellipse);
        for (grip, p) in grips(&shape) {
            assert_eq!(hit_grip(&shape, p, 4), Some(grip));
        }
    }
    let flat = mark(Tool::Ellipse, &[[25., 50.], [125., 52.]]);
    assert!(hit(&flat, [75, 50], 0, None));
    assert!(!hit(&flat, [75, 82], 1, None));
}

#[test]
fn arrow_wings_curved_brush_and_single_dots_are_pickable() {
    let arrow = mark(Tool::Arrow, &[[55., 20.], [5., 20.]]);
    assert_eq!(bounds(&arrow, None), Some([5, 20, 50, 1]));
    assert!(hit(&arrow, [20, 25], 0, None));
    assert!(!hit(&arrow, [42, 25], 0, None));
    let curve = mark(Tool::Brush, &[[5., 20.], [5., 20.], [55., 20.], [55., 60.]]);
    assert!(hit(&curve, [29, 21], 1, None));
    assert!(!hit(&curve, [29, 40], 1, None));
    let dot = mark(Tool::Brush, &[[45., 73.]]);
    assert!(hit(&dot, [45, 74], 0, None));
    assert_eq!(bounds(&dot, None), Some([45, 73, 1, 1]));
    let blank = mark(Tool::Text, &[]);
    assert_eq!(bounds(&blank, None), None);
    assert!(!hit(&blank, [0, 0], 100, None));
}

#[test]
fn text_uses_measured_ink_and_keyboard_motion_matches_drag() {
    let text = mark(Tool::Text, &[[24., 46.]]);
    let ink = Some([24, 48, 100, 15]);
    assert!(!hit(&text, [85, 55], 2, None));
    assert!(hit(&text, [85, 55], 2, ink));
    let moved = translate(&text, (1000, 1000), CROP, ink);
    assert_eq!(moved.points, [[40., 123.]]);
    let leading_spaces = Some([55, 48, 75, 15]);
    assert_eq!(
        translate(&text, (-100, -100), CROP, leading_spaces).points,
        [[20., 40.]]
    );
    let mut stack = Annotations::default();
    stack.commit(vec![text]);
    let drag = MarkDrag::new(&stack, 0, [85, 55], None, ink).unwrap();
    assert!(drag.update(&mut stack, [1085, 1055], CROP));
    assert_eq!(stack.marks(), &[moved]);
}

#[test]
fn reverse_resizing_uses_the_chosen_corner_and_never_empties_a_cover() {
    use Grip::*;
    let original = mark(Tool::Cover, &[[130., 60.], [40., 100.]]);
    for (grip, expected) in [
        (TopLeft, [[130., 70.], [50., 100.]]),
        (TopRight, [[140., 70.], [40., 100.]]),
        (BottomLeft, [[130., 60.], [50., 110.]]),
        (BottomRight, [[140., 60.], [40., 110.]]),
    ] {
        let mut resized = original.clone();
        resize(&mut resized, grip, (10, 10), CROP);
        assert_eq!(resized.points, expected);
    }
    let mut tiny = original;
    resize(&mut tiny, TopRight, (-200, 200), CROP);
    assert_eq!(tiny.points, [[41., 99.], [40., 100.]]);
    assert_eq!(hit_grip(&tiny, [41, 99], 6), Some(TopRight));
    resize(&mut tiny, BottomLeft, (-200, 200), CROP);
    assert_eq!(tiny.points, [[41., 99.], [20., 140.]]);
}

#[test]
fn dragging_an_arrow_endpoint_never_changes_the_opposite_end() {
    let arrow = mark(Tool::Arrow, &[[25., 120.], [25., 60.]]);
    let mut stack = Annotations::default();
    stack.commit(vec![arrow.clone()]);
    let drag = MarkDrag::new(&stack, 0, [24, 61], Some(Grip::End), None).unwrap();
    assert!(!drag.update(&mut stack, [24, 61], CROP));
    assert!(drag.update(&mut stack, [200, 0], CROP));
    assert_eq!(stack.marks()[0].points, [[25., 120.], [140., 40.]]);
    assert!(drag.update(&mut stack, [24, 121], CROP));
    assert_eq!(stack.marks()[0].points, [[25., 120.], [25., 119.]]);
    drag.cancel(&mut stack);
    assert_eq!(stack.marks(), &[arrow]);
}

#[test]
fn canceled_and_round_trip_drags_keep_redo_and_crop_clipping() {
    let brush = mark(Tool::Brush, &[[4., 48.], [80., 76.], [95., 155.]]);
    let mut stack = Annotations::default();
    stack.commit(vec![brush.clone()]);
    stack.commit(vec![mark(Tool::Brush, &[[22., 66.]])]);
    stack.undo();
    for cancel in [true, false] {
        let drag = MarkDrag::new(&stack, 0, [80, 76], None, None).unwrap();
        assert!(!drag.update(&mut stack, [0, 800], CROP));
        assert!(drag.update(&mut stack, [800, 0], CROP));
        assert_eq!(
            stack.marks()[0].points,
            [[49., 40.], [125., 68.], [140., 147.]]
        );
        if cancel {
            drag.cancel(&mut stack);
        } else {
            assert!(drag.update(&mut stack, [80, 76], CROP));
            assert!(!drag.finish(&mut stack));
        }
        assert_eq!(stack.marks(), std::slice::from_ref(&brush));
        assert!(stack.can_redo());
    }
}

#[test]
fn drag_repaints_in_place_below_an_opaque_cover_and_undo_restores_exact_pixels() {
    let paper = Rgba([245, 245, 245, 255]);
    let frame = BgraFrame::from(RgbaImage::from_pixel(120, 100, paper)).with_origin([20, 40]);
    let mut stack = Annotations::default();
    let stroke = mark(Tool::Brush, &[[30., 50.], [110., 50.]]);
    let mut cover = mark(Tool::Cover, &[[60., 60.], [80., 80.]]);
    cover.color = [5, 6, 7];
    stack.commit(vec![stroke, cover]);
    let image = |a: &Annotations| render(&frame, CROP, a.marks(), |_, _, _| unreachable!());
    let before = image(&stack);
    let drag = MarkDrag::new(&stack, 0, [40, 50], None, None).unwrap();
    for y in 51..=70 {
        assert!(drag.update(&mut stack, [40, y], CROP));
    }
    let preview = image(&stack);
    assert_eq!(preview[(20, 10)], paper);
    assert_eq!(preview[(20, 30)], Rgba([40, 90, 130, 255]));
    assert_eq!(preview[(50, 30)], Rgba([5, 6, 7, 255]));
    assert!(drag.finish(&mut stack));
    assert_eq!(image(&stack), preview);
    stack.undo();
    assert_eq!(image(&stack), before);
    stack.redo();
    assert_eq!(image(&stack), preview);
}
