//! Drive GPUI's test window with generated pixels. No native window, global
//! input, capture, user preferences or clipboard is involved.
use super::*;
use crate::ui::Icon;
use gpui::{
    Modifiers, MouseButton, Pixels, Point, TestAppContext, VisualTestContext, WindowHandle, point,
    px, size,
};

fn editor(width: u32) -> (WindowHandle<Editor>, VisualTestContext) {
    let mut app = TestAppContext::single();
    let shot = Capture {
        image: image::RgbaImage::from_pixel(width * 2, 800, image::Rgba([250; 4])).into(),
        display: 0,
        screen_pixels: [width * 2, 800],
        points: [width.into(), 400.],
        windows: vec![],
        practice: false,
    };
    let window = app.open_window(size(px(width as f32), px(400.)), |window, cx| {
        Editor::new(shot, 1, StartMode::Full, window, cx)
    });
    let cx = VisualTestContext::from_window(*window, &app);
    cx.run_until_parked();
    (window, cx)
}

fn at(x: f32, y: f32) -> Point<Pixels> {
    point(px(x), px(y))
}

fn draw(cx: &mut VisualTestContext, start: Point<Pixels>, end: Point<Pixels>) {
    cx.simulate_mouse_down(start, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(end, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_up(end, MouseButton::Left, Modifiers::none());
}

fn right_click(cx: &mut VisualTestContext, icon: Icon) {
    let pos = cx.debug_bounds(icon.id()).unwrap().center();
    cx.simulate_mouse_down(pos, MouseButton::Right, Modifiers::none());
    cx.simulate_mouse_up(pos, MouseButton::Right, Modifiers::none());
}

fn click(cx: &mut VisualTestContext, name: &'static str) {
    let pos = cx.debug_bounds(name).unwrap().center();
    cx.simulate_click(pos, Modifiers::none());
}

#[test]
fn reorder_across_rows_without_activating_a_tool_then_restore() {
    for width in [375, 800] {
        let (window, mut cx) = editor(width);
        let start = cx.debug_bounds(Icon::Pin.id()).unwrap();
        right_click(&mut cx, Icon::Rectangle);
        click(&mut cx, Icon::Pin.id());
        assert_eq!(cx.debug_bounds(Icon::Rectangle.id()), Some(start));
        window
            .update(&mut cx, |view, _, _| {
                assert!(!view.toolbar_order.editing());
                assert_eq!(view.tool, Tool::Select);
                assert_eq!(view.crop, Some(view.full()));
            })
            .unwrap();
        right_click(&mut cx, Icon::Rectangle);
        click(&mut cx, "左移");
        cx.simulate_keystrokes("escape");
        assert_eq!(cx.debug_bounds(Icon::Pin.id()), Some(start));
        right_click(&mut cx, Icon::Rectangle);
        click(&mut cx, Icon::Close.id());
        right_click(&mut cx, Icon::Pin);
        click(&mut cx, "恢复默认");
        click(&mut cx, Icon::Rectangle.id());
        window
            .update(&mut cx, |view, _, _| assert_eq!(view.tool, Tool::Rectangle))
            .unwrap();
    }
}

#[test]
fn modify_a_shape_without_moving_the_crop_or_exposing_editor_handles() {
    let (window, mut cx) = editor(800);
    cx.simulate_keystrokes("r");
    draw(&mut cx, at(48., 40.), at(184., 90.));
    cx.simulate_click(at(80., 40.), Modifiers::none());
    right_click(&mut cx, Icon::Arrow);
    cx.simulate_keystrokes("left delete enter");
    window
        .update(&mut cx, |view, window, cx| {
            assert!(!view.toolbar_order.editing());
            assert_eq!(view.selected_mark, Some(0));
            view.ocr.remember(view.full(), "sample");
            view.action(Action::Color(0x388aff), window, cx);
            assert!(view.ocr.get(view.full()).is_none());
            view.action(Action::Width(5.), window, cx);
            assert_eq!(view.selected().unwrap().width, 10.);
            assert_eq!(view.style_color(), 0x388aff);
            assert_eq!(view.color, 0xff5147);
        })
        .unwrap();
    draw(&mut cx, at(184., 90.), at(200., 120.));
    draw(&mut cx, at(80., 40.), at(100., 60.));
    cx.simulate_keystrokes("shift-right down");
    window
        .update(&mut cx, |view, _, _| {
            assert_eq!(view.crop, Some(view.full()));
            assert_eq!(
                view.selected().unwrap().points,
                [[146., 121.], [450., 281.]]
            );
            let image = view.flattened(view.full());
            assert_eq!(image[(146, 121)].0, [0x38, 0x8a, 0xff, 255]);
        })
        .unwrap();
    cx.simulate_mouse_down(at(100., 61.), MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(at(120., 80.), MouseButton::Left, Modifiers::none());
    cx.simulate_keystrokes("escape");
    cx.simulate_mouse_up(at(120., 80.), MouseButton::Left, Modifiers::none());
    cx.simulate_click(at(100., 61.), Modifiers::none());
    cx.simulate_keystrokes("delete");
    window
        .update(&mut cx, |view, _, _| {
            assert!(view.annotations.marks().is_empty())
        })
        .unwrap();
    cx.simulate_keystrokes("ctrl-z");
    window
        .update(&mut cx, |view, _, _| {
            assert_eq!(
                view.annotations.marks()[0].points,
                [[146., 121.], [450., 281.]]
            );
        })
        .unwrap();
    cx.simulate_keystrokes("ctrl-shift-z");
    window
        .update(&mut cx, |view, _, _| {
            assert!(view.annotations.marks().is_empty())
        })
        .unwrap();
}

#[test]
fn selection_handle_takes_priority_over_the_covered_corner() {
    let (window, mut cx) = editor(800);
    window
        .update(&mut cx, |view, _, cx| {
            view.sample_cover([0, 0, 100, 100]);
            cx.notify();
        })
        .unwrap();
    draw(&mut cx, at(1., 1.), at(15., 10.));
    window
        .update(&mut cx, |view, _, _| {
            // Started one point inside the handle. Only the 14 × 9 point
            // displacement at 2x should change the source rectangle.
            assert_eq!(view.crop, Some([28, 18, 1572, 782]));
            assert_eq!(view.annotations.marks()[0].points[0], [0., 0.]);
            assert_eq!(
                view.flattened(view.crop.unwrap())[(0, 0)].0,
                [20, 25, 38, 255]
            );
        })
        .unwrap();
}

#[test]
fn reediting_a_label_hides_the_original_and_preserves_its_slot() {
    use crate::events::{DialogResult, EditorReply};
    let (window, mut cx) = editor(800);
    window
        .update(&mut cx, |view, _, cx| {
            view.annotations.commit(vec![Mark {
                tool: Tool::Text,
                points: vec![[120., 100.]],
                width: 4.,
                color: [40, 50, 60],
                text: "第一行\nold".into(),
            }]);
            view.invalidate_selection();
            cx.notify();
        })
        .unwrap();
    cx.run_until_parked();
    // TestWindow has no HWND. Deliver the same dialog replies the native
    // control sends. Its UTF-16 and IME handling have separate native tests.
    for result in [
        DialogResult::Cancelled,
        DialogResult::Annotation("  ".into()),
        DialogResult::Annotation("新内容\r\nnew".into()),
    ] {
        cx.simulate_event(gpui::MouseDownEvent {
            position: at(65., 58.),
            button: MouseButton::Left,
            click_count: 2,
            ..Default::default()
        });
        cx.simulate_mouse_up(at(65., 58.), MouseButton::Left, Modifiers::none());
        let changed =
            matches!(&result, DialogResult::Annotation(value) if !value.trim().is_empty());
        window
            .update(&mut cx, |view, window, cx| {
                assert_eq!(view.pending_text.as_ref().unwrap().target, Some(0));
                assert!(view.preview.layers().next().is_none());
                view.receive(1, EditorReply::Dialog(result), window, cx);
                assert_eq!(view.annotations.marks().len(), 1);
                let label = view.selected().unwrap();
                assert_eq!(label.points, [[120., 100.]]);
                assert_eq!(label.color, [40, 50, 60]);
                assert_eq!(
                    label.text,
                    if changed {
                        "新内容\nnew"
                    } else {
                        "第一行\nold"
                    }
                );
            })
            .unwrap();
        cx.run_until_parked();
        window
            .update(&mut cx, |view, _, _| {
                assert!(view.preview.layers().next().is_some())
            })
            .unwrap();
    }
    cx.simulate_keystrokes("ctrl-z");
    window
        .update(&mut cx, |view, _, _| {
            assert_eq!(view.annotations.marks()[0].text, "第一行\nold");
        })
        .unwrap();
    cx.simulate_keystrokes("ctrl-z");
    window
        .update(&mut cx, |view, _, _| assert!(!view.annotations.can_undo()))
        .unwrap();
}
