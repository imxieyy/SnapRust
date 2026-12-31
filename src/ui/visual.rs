//! Optional offscreen checks. Only synthetic pixels reach these windows.
//! No status item, global shortcuts, screen capture or clipboard operations.
use crate::{
    capture::Capture,
    events::{self, Command, EditorReply, Event, Recognition, Shortcut},
    paint::Tool,
    ui::editor::{Editor, StartMode},
    ui::home,
};
use gpui::{
    ActivationPolicy, AnyWindowHandle, App, AppContext, AsyncApp, Bounds, KeyDownEvent, Keystroke,
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PlatformInput, Render, WindowBounds,
    WindowHandle, WindowKind, WindowOptions, point, px, size,
};

fn render<T: Render + 'static>(handle: WindowHandle<T>, cx: &mut AsyncApp, name: &str) {
    handle
        .update(cx, |_, window, _| {
            let frame = window.render_to_image().expect("offscreen GPU rendering");
            assert!(frame.width() > 100 && frame.height() >= 38);
            frame
                .save(output_dir().join(format!("{name}.png")))
                .unwrap();
            window.remove_window();
        })
        .unwrap();
}

fn output_dir() -> std::path::PathBuf {
    std::env::var_os("CARGO_TARGET_DIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| "target".into())
}

pub fn run(cx: &mut App) {
    cx.set_activation_policy(ActivationPolicy::Accessory);
    std::fs::create_dir_all(output_dir()).unwrap();
    cx.spawn(async move |cx| {
        let events = events::channel();
        // Check the native menu's order and routing without reading the screen.
        crate::platform::render_shortcuts(&output_dir());
        for expected in [StartMode::Select, StartMode::Full, StartMode::Ocr, StartMode::Qr] {
            let Ok(Event::Command(Command::Capture(mode))) = events.try_recv() else {
                panic!("missing status menu action for {expected:?}");
            };
            assert_eq!(mode, expected);
        }
        assert!(events.is_empty());
        exercise_launcher(cx, &events).await;
        exercise_editor(cx).await;
        exercise_gestures(cx, &events).await;
        exercise_modes(cx, &events).await;
        exercise_region(cx, &events).await;
        println!(
            "Status menu region, full screen, OCR and QR, 12 launcher actions, 10 editor modes, shortcut settings, region capture, toolbar sorting, shared 12-color palette, opaque covers, shape edits, gesture cancellation, draft history, visible-color sampling, inline text re-editing, OCR, QR, display recovery and long-image review checks passed."
        );
        cx.update(|cx| cx.quit());
    })
    .detach();
}

// A picker result contains only the ticket, with its original position in
// the larger display. Reuse the known OCR result to catch a double offset.
async fn exercise_region(cx: &mut AsyncApp, events: &async_channel::Receiver<Event>) {
    let mut shot = Capture::practice(0, [1120., 700.]);
    let crop = shot.windows[0];
    shot.image =
        crate::frame::FrozenFrame::from(shot.image.region(crop)).with_origin([crop[0], crop[1]]);
    let editor = cx
        .open_window(options_for(1120., 700.), move |window, cx| {
            cx.new(|cx| Editor::new(shot, 101, StartMode::Full, window, cx))
        })
        .await
        .unwrap();
    editor
        .update(cx, |view, window, cx| {
            view.check_region(crop, window, cx);
            view.select_all_text(window, cx);
        })
        .unwrap();
    verify_vision(events, StartMode::Ocr).await;
    editor
        .update(cx, |view, window, cx| {
            view.check_display_recovery(crop, window, cx);
            window.remove_window();
        })
        .unwrap();
}

// Use a full synthetic background so a buggy expansion could never read
// outside the test image. The second window covers the empty click target.
async fn exercise_gestures(cx: &mut AsyncApp, events: &async_channel::Receiver<Event>) {
    let mut shot = Capture::practice(0, [1120., 700.]);
    shot.windows.push([120, 80, 1720, 1020]);
    let editor = cx
        .open_window(options_for(1120., 700.), move |window, cx| {
            cx.new(|cx| Editor::new(shot, 102, StartMode::Select, window, cx))
        })
        .await
        .unwrap();
    let window = editor.into();
    let drag = |x, y| {
        PlatformInput::MouseMove(MouseMoveEvent {
            position: point(px(x), px(y)),
            pressed_button: Some(MouseButton::Left),
            ..Default::default()
        })
    };
    click(window, cx, 410., 305.);
    click(window, cx, 228., 109.);
    for (x, y) in [(974., 330.), (1000., 330.), (974., 380.)] {
        dispatch(window, cx, down(974., 330.));
        dispatch(window, cx, drag(1000., 375.));
        dispatch(window, cx, up(x, y));
        editor
            .update(cx, |view, _, _| view.check_gesture_state(0))
            .unwrap();
    }
    click(window, cx, 974., 330.);
    dispatch(window, cx, key("x"));
    dispatch(window, cx, down(350., 285.));
    dispatch(window, cx, up(460., 285.));
    editor
        .update(cx, |view, _, _| view.check_gesture_state(0))
        .unwrap();
    dispatch(window, cx, down(350., 285.));
    dispatch(window, cx, up(460., 350.));
    for (x, y) in [(280., 180.), (228., 109.), (974., 330.)] {
        dispatch(window, cx, down(x, y));
        dispatch(window, cx, drag(560., 375.));
        dispatch(window, cx, key("escape"));
        dispatch(window, cx, up(560., 375.));
        editor
            .update(cx, |view, _, _| view.check_gesture_state(1))
            .unwrap();
    }
    dispatch(window, cx, key("t"));
    click(window, cx, 520., 360.);
    click(window, cx, 367., TOOLBAR_Y);
    editor
        .update(cx, |view, w, cx| view.check_empty_draft(w, cx))
        .unwrap();
    click(window, cx, 605., 396.);
    let Event::Editor {
        session: 102,
        reply: reply @ EditorReply::Dialog(_),
    } = events.recv().await.unwrap()
    else {
        panic!("expected empty draft");
    };
    editor
        .update(cx, |view, window, cx| {
            view.receive(102, reply, window, cx);
            view.check_gesture_state(1);
            view.check_cancelled_work(window, cx);
        })
        .unwrap();
    // Start a real QR request in the hidden editor, cancel it and deliver
    // its late reply. No results panel may open over the preserved cover.
    dispatch(window, cx, key("q"));
    dispatch(window, cx, key("escape"));
    let Event::Editor {
        session,
        reply: reply @ EditorReply::Recognition(_),
    } = events.recv().await.unwrap()
    else {
        panic!("expected a QR callback after cancellation")
    };
    editor
        .update(cx, |view, window, cx| {
            view.receive(session, reply, window, cx);
            view.check_gesture_state(1);
            window.remove_window();
        })
        .unwrap();
}

fn options_for(width: f32, height: f32) -> WindowOptions {
    WindowOptions {
        show: false,
        focus: false,
        is_resizable: false,
        titlebar: None,
        window_bounds: Some(WindowBounds::Windowed(Bounds::new(
            point(px(0.), px(0.)),
            size(px(width), px(height)),
        ))),
        ..Default::default()
    }
}

async fn exercise_launcher(cx: &mut AsyncApp, events: &async_channel::Receiver<Event>) {
    for (name, shortcut) in [
        ("welcome", Shortcut::Shared),
        ("fallback", Shortcut::Fallback),
    ] {
        let home = cx
            .open_window(options_for(home::WIDTH, home::HEIGHT), move |window, cx| {
                cx.new(|cx| home::Home::sample(window, cx, shortcut))
            })
            .await
            .unwrap();
        if shortcut == Shortcut::Shared {
            verify_home(home, cx, events);
        }
        render(home, cx, name);
    }
}

async fn exercise_editor(cx: &mut AsyncApp) {
    for (name, selected, width, height) in [
        ("hover", false, 1120., 700.),
        ("editing", true, 1120., 700.),
        ("cover", false, 1120., 700.),
        ("compact", true, 400., 480.),
        ("palette-compact", true, 320., 480.),
        ("cover-compact", true, 320., 480.),
    ] {
        let shot = Capture::practice(0, [width, height]);
        let handle = cx
            .open_window(
                options_for(width as f32, height as f32),
                move |window, cx| {
                    cx.new(|cx| {
                        let mut view = Editor::new(shot, 1, StartMode::Select, window, cx);
                        view.sample(selected);
                        view
                    })
                },
            )
            .await
            .unwrap();
        if name == "editing" {
            // A failed upload must block sharing, then restore the same redaction.
            handle.update(cx, |v, w, cx| v.fail_preview(w, cx)).unwrap();
            handle
                .update(cx, |v, _, _| v.check_preview_retry(true))
                .unwrap();
            let window: AnyWindowHandle = handle.into();
            window.update(cx, |_, w, cx| w.draw(cx).clear(cx)).unwrap();
            // Esc and retry must not interrupt an export already in progress.
            dispatch(window, cx, key("escape"));
            click(window, cx, 400., 300.);
            handle
                .update(cx, |v, _, _| v.finish_pending_export())
                .unwrap();
            click(handle.into(), cx, 400., 300.);
            handle
                .update(cx, |v, _, _| v.check_preview_retry(false))
                .unwrap();
        } else if name == "cover" {
            exercise_cover(handle, cx);
        } else if name == "palette-compact" {
            // At 320 points the width controls sit below the full palette.
            click(handle.into(), cx, 293., 457.);
            for (x, color) in [(25., [0, 0, 0]), (295., [0xff, 0x63, 0x99])] {
                click(handle.into(), cx, x, 431.);
                handle
                    .update(cx, |v, _, _| {
                        v.check_drawing_style(Tool::Rectangle, color, 8.)
                    })
                    .unwrap();
            }
        } else if name == "cover-compact" {
            // Open More, pick Cover and hit both ends of the narrow palette.
            click(handle.into(), cx, 24., 389.);
            click(handle.into(), cx, 105., 432.);
            for (x, color) in [(25., 0x000000), (295., 0xff6399)] {
                click(handle.into(), cx, x, 431.);
                handle
                    .update(cx, |v, _, _| v.check_cover_defaults(color))
                    .unwrap();
            }
        } else if name == "compact" {
            // The leftmost cell opens the six overflow actions.
            click(handle.into(), cx, 27., 389.);
            handle.update(cx, |v, _, _| v.check_more_open()).unwrap();
            dispatch(handle.into(), cx, key("escape"));
            click(handle.into(), cx, 27., 389.);
            handle.update(cx, |v, _, _| v.check_more_open()).unwrap();
        }
        render(handle, cx, name);
    }
    let mut opts = options_for(1120., 700.);
    opts.kind = WindowKind::PopUp;
    let test = cx
        .open_window(opts, |window, cx| {
            cx.new(|cx| {
                Editor::new(
                    Capture::practice(0, [1120., 700.]),
                    1,
                    StartMode::Select,
                    window,
                    cx,
                )
            })
        })
        .await
        .unwrap();
    exercise_tools(test, cx);
    render(test, cx, "extra");

    // Select the ticket, then start a new selection on the passive shortcut strip.
    let shot = Capture::practice(0, [1120., 700.]);
    let hints = cx
        .open_window(options_for(1120., 700.), move |window, cx| {
            cx.new(|cx| Editor::new(shot, 1, StartMode::Select, window, cx))
        })
        .await
        .unwrap();
    click(hints.into(), cx, 410., 305.);
    dispatch(hints.into(), cx, down(40., 668.));
    dispatch(hints.into(), cx, up(150., 630.));
    hints
        .update(cx, |view, window, _| {
            view.check_shortcut_strip_selection();
            window.remove_window();
        })
        .unwrap();
}

async fn exercise_modes(cx: &mut AsyncApp, events: &async_channel::Receiver<Event>) {
    for mode in [
        StartMode::Select,
        StartMode::Full,
        StartMode::Pin,
        StartMode::Copy,
        StartMode::Save,
        StartMode::Color,
        StartMode::Ocr,
        StartMode::AnnotateText,
        StartMode::Qr,
        StartMode::Scroll,
    ] {
        let editor = cx
            .open_window(options_for(1120., 700.), move |window, cx| {
                cx.new(|cx| {
                    let view =
                        Editor::new(Capture::practice(0, [1120., 700.]), 101, mode, window, cx);
                    view.check_start(mode);
                    view
                })
            })
            .await
            .unwrap();
        // A stale Vision error cannot write into the new session.
        if mode == StartMode::Select {
            editor
                .update(cx, |view, window, cx| {
                    view.receive(
                        100,
                        EditorReply::Recognition(Err("stale".into())),
                        window,
                        cx,
                    );
                    view.check_start(mode);
                })
                .unwrap();
        }
        if mode == StartMode::Scroll {
            editor
                .update(cx, |view, window, cx| view.check_scroll_review(window, cx))
                .unwrap();
        }
        if mode == StartMode::AnnotateText {
            click(editor.into(), cx, 410., 305.);
            editor
                .update(cx, |v, _, _| v.check_annotation_tool())
                .unwrap();
            exercise_inline_text(editor, cx, events).await;
        }
        if matches!(mode, StartMode::Ocr | StartMode::Qr) {
            click(editor.into(), cx, 410., 305.);
            if mode == StartMode::Ocr {
                editor.update(cx, |v, _, _| v.check_reading()).unwrap();
                let Event::Editor {
                    session,
                    reply: EditorReply::Recognition(Ok(Recognition::Layout(boxes))),
                } = events.recv().await.unwrap()
                else {
                    panic!("clicking OCR should only locate text");
                };
                assert!(!boxes.is_empty());
                editor
                    .update(cx, |v, window, cx| {
                        v.receive(
                            session,
                            EditorReply::Recognition(Ok(Recognition::Layout(boxes))),
                            window,
                            cx,
                        );
                        v.check_reading();
                    })
                    .unwrap();
                // Drag through the first station only. The opposite station
                // and remaining ticket data must not enter the transcript.
                dispatch(editor.into(), cx, down(270., 333.));
                dispatch(editor.into(), cx, up(332., 333.));
                editor.update(cx, |v, _, _| v.check_highlights()).unwrap();
                let Event::Editor {
                    session: selected,
                    reply: EditorReply::Recognition(Ok(Recognition::Text(text))),
                } = events.recv().await.unwrap()
                else {
                    panic!("the station selection should produce text");
                };
                assert!(
                    text.contains("青岛") && !text.contains("威海") && !text.contains("COASTAL")
                );
                editor
                    .update(cx, |v, window, cx| {
                        v.receive(
                            selected,
                            EditorReply::Recognition(Ok(Recognition::Text(text))),
                            window,
                            cx,
                        );
                        v.check_reading();
                        v.select_all_text(window, cx);
                    })
                    .unwrap();
            }
            editor
                .update(cx, |v, _, _| v.check_recognizing([384, 180, 1152, 720]))
                .unwrap();
            let result = verify_vision(events, mode).await;
            if mode == StartMode::Ocr {
                editor
                    .update(cx, |v, window, cx| {
                        v.receive(101, EditorReply::Recognition(Ok(result)), window, cx)
                    })
                    .unwrap();
                finish_hidden_dialog(editor, cx, events).await;
                editor
                    .update(cx, |v, window, cx| v.check_cached_text(window, cx))
                    .unwrap();
                finish_hidden_dialog(editor, cx, events).await;
                editor
                    .update(cx, |v, window, cx| {
                        v.check_cache_cleared(window, cx);
                        v.cancel_reading_before_layout(window, cx);
                    })
                    .unwrap();
                // Closing the reader must leave the editor available, even
                // when the outstanding layout arrives after cancellation.
                let Event::Editor { session, reply } = events.recv().await.unwrap() else {
                    panic!("expected the cancelled layout callback");
                };
                assert!(matches!(
                    reply,
                    EditorReply::Recognition(Ok(Recognition::Layout(_)))
                ));
                editor
                    .update(cx, |v, window, cx| {
                        v.receive(session, reply, window, cx);
                        v.check_reading_cancelled();
                    })
                    .unwrap();
            }
        }
        editor
            .update(cx, |_, window, _| window.remove_window())
            .unwrap();
    }
}

async fn exercise_inline_text(
    editor: WindowHandle<Editor>,
    cx: &mut AsyncApp,
    events: &async_channel::Receiver<Event>,
) {
    use crate::events::DialogResult;

    click(editor.into(), cx, 410., 305.);
    editor.update(cx, |v, _, _| v.check_text_input()).unwrap();
    click(editor.into(), cx, 580., 340.);
    let Event::Editor {
        session: 101,
        reply: EditorReply::Dialog(DialogResult::Annotation(empty)),
    } = events.recv().await.unwrap()
    else {
        panic!("expected confirmation from the inline text view");
    };
    assert!(empty.is_empty());
    editor
        .update(cx, |v, window, cx| {
            v.receive(
                101,
                EditorReply::Dialog(DialogResult::Annotation(empty)),
                window,
                cx,
            );
            v.check_annotation_tool();
            v.cache_before_text();
        })
        .unwrap();

    click(editor.into(), cx, 410., 305.);
    // Deliver the keystroke to GPUI as well, to check it cannot open a Pin.
    dispatch(
        editor.into(),
        cx,
        PlatformInput::KeyDown(KeyDownEvent {
            keystroke: Keystroke::parse("p").unwrap(),
            is_held: false,
            prefer_character_input: true,
        }),
    );
    editor
        .update(cx, |v, window, _| {
            v.check_text_input();
            crate::platform::type_sample(window);
        })
        .unwrap();
    click(editor.into(), cx, 825., 596.); // Blue while the field owns focus.
    click(editor.into(), cx, 557., 596.); // Largest size.
    editor.update(cx, |v, _, _| v.check_text_input()).unwrap();
    click(editor.into(), cx, RECTANGLE_X, TOOLBAR_Y);
    let Event::Editor {
        session: 101,
        reply: EditorReply::Dialog(reply @ DialogResult::Annotation(_)),
    } = events.recv().await.unwrap()
    else {
        panic!("expected confirmation before switching tools");
    };
    editor
        .update(cx, |v, window, cx| {
            v.receive(101, EditorReply::Dialog(reply), window, cx);
            v.check_text_commit(window, cx);
        })
        .unwrap();

    // Reopen a committed label using a real GPUI double-click. The hidden
    // NSTextView verifies the initial value before replacing the text.
    let handle = editor.into();
    dispatch(handle, cx, key("v"));
    dispatch(
        handle,
        cx,
        PlatformInput::MouseDown(MouseDownEvent {
            position: point(px(420.), px(314.)),
            button: MouseButton::Left,
            click_count: 2,
            ..Default::default()
        }),
    );
    dispatch(handle, cx, up(420., 314.));
    editor
        .update(cx, |v, window, _| {
            v.check_reopening_text();
            crate::platform::type_sample(window);
        })
        .unwrap();
    click(handle, cx, 610., 340.);
    let Event::Editor {
        session: 101,
        reply: reply @ EditorReply::Dialog(DialogResult::Annotation(_)),
    } = events.recv().await.unwrap()
    else {
        panic!("missing replacement text")
    };
    editor
        .update(cx, |v, window, cx| {
            v.receive(101, reply, window, cx);
            v.check_replaced_text(window, cx);
        })
        .unwrap();
}

// Hit-test the actual GPUI controls. Synthetic clicks stay in the test app.
fn dispatch(handle: AnyWindowHandle, cx: &mut AsyncApp, event: PlatformInput) {
    handle
        .update(cx, |_, window, cx| {
            window.dispatch_event(event, cx);
            window.draw(cx).clear(cx);
        })
        .unwrap();
}

fn down(x: f32, y: f32) -> PlatformInput {
    PlatformInput::MouseDown(MouseDownEvent {
        position: point(px(x), px(y)),
        button: MouseButton::Left,
        click_count: 1,
        ..Default::default()
    })
}

fn up(x: f32, y: f32) -> PlatformInput {
    PlatformInput::MouseUp(MouseUpEvent {
        position: point(px(x), px(y)),
        button: MouseButton::Left,
        click_count: 1,
        ..Default::default()
    })
}

fn click(handle: AnyWindowHandle, cx: &mut AsyncApp, x: f32, y: f32) {
    dispatch(handle, cx, down(x, y));
    dispatch(handle, cx, up(x, y));
}

fn right_click(handle: AnyWindowHandle, cx: &mut AsyncApp, x: f32, y: f32) {
    let position = point(px(x), px(y));
    dispatch(
        handle,
        cx,
        PlatformInput::MouseDown(MouseDownEvent {
            position,
            button: MouseButton::Right,
            click_count: 1,
            ..Default::default()
        }),
    );
    dispatch(
        handle,
        cx,
        PlatformInput::MouseUp(MouseUpEvent {
            position,
            button: MouseButton::Right,
            click_count: 1,
            ..Default::default()
        }),
    );
}

fn key(stroke: &'static str) -> PlatformInput {
    PlatformInput::KeyDown(KeyDownEvent {
        keystroke: Keystroke::parse(stroke).unwrap(),
        is_held: false,
        prefer_character_input: false,
    })
}

fn verify_home(
    handle: WindowHandle<home::Home>,
    cx: &mut AsyncApp,
    events: &async_channel::Receiver<Event>,
) {
    use StartMode::*;
    // Consume requests here rather than starting a real capture or opening the pasteboard.
    for (x, expected) in [
        (43., Command::Capture(Select)),
        (79., Command::Capture(Pin)),
        (115., Command::Capture(Copy)),
        (151., Command::Capture(Save)),
        (187., Command::Capture(Ocr)),
        (223., Command::Capture(AnnotateText)),
        (264., Command::Capture(Full)),
        (300., Command::Capture(Color)),
        (336., Command::Capture(Qr)),
        (372., Command::Capture(Scroll)),
        (413., Command::TogglePins),
        (449., Command::Settings),
    ] {
        let y = home::HEIGHT / 2.;
        click(handle.into(), cx, x, y);
        let Ok(Event::Command(action)) = events.try_recv() else {
            panic!("no home action for {expected:?} at {x},{y}");
        };
        assert_eq!(action, expected);
    }
    // Reorder Pin without activating it. The second button now sends Copy.
    let y = home::HEIGHT / 2.;
    right_click(handle.into(), cx, 79., y);
    dispatch(handle.into(), cx, key("right"));
    dispatch(handle.into(), cx, key("escape"));
    assert!(events.is_empty());
    click(handle.into(), cx, 79., y);
    assert!(matches!(
        events.try_recv(),
        Ok(Event::Command(Command::Capture(Copy)))
    ));
    right_click(handle.into(), cx, 115., y);
    click(handle.into(), cx, 67., y);
    assert!(events.is_empty());
    click(handle.into(), cx, 79., y);
    assert!(matches!(
        events.try_recv(),
        Ok(Event::Command(Command::Capture(Pin)))
    ));
    dispatch(
        handle.into(),
        cx,
        PlatformInput::MouseMove(MouseMoveEvent {
            position: point(px(3.), px(3.)),
            ..Default::default()
        }),
    );
}

// Button centers in the 1120 × 700 ticket fixture, aligned to the ticket's right edge.
const TOOLBAR_Y: f32 = 554.;
const PIN_X: f32 = 874.;
const RECTANGLE_X: f32 = 769.;
const BRUSH_X: f32 = 705.;

fn exercise_cover(handle: WindowHandle<Editor>, cx: &mut AsyncApp) {
    let check = |cx: &mut AsyncApp| {
        handle
            .update(cx, |view, _, _| view.check_cover_fill())
            .unwrap()
    };
    let window = handle.into();
    click(window, cx, 410., 305.);
    click(window, cx, 440., TOOLBAR_Y);
    // Pick blue and drag backwards across the identifier on the test ticket.
    click(window, cx, 825., 596.);
    dispatch(window, cx, down(641., 490.));
    dispatch(window, cx, up(475., 448.));
    assert_eq!(check(cx), [0x38, 0x8a, 0xff]);
    dispatch(window, cx, key("v"));
    click(window, cx, 520., 470.);
    let mut fills = Vec::new();
    for i in 0..12 {
        click(window, cx, 591. + 26. * i as f32, 596.);
        let fill = check(cx);
        assert!(!fills.contains(&fill));
        fills.push(fill);
    }
    dispatch(window, cx, key("cmd-z"));
    assert_eq!(check(cx), fills[10]);
    dispatch(window, cx, key("cmd-shift-z"));
    assert_eq!(check(cx), fills[11]);
    dispatch(window, cx, key("x"));
    handle
        .update(cx, |view, _, _| view.check_cover_defaults(0x388aff))
        .unwrap();
    // Every drawing tool must put the same RGB value under each cover swatch.
    for (shortcut, tool) in [
        ("r", Tool::Rectangle),
        ("e", Tool::Ellipse),
        ("b", Tool::Brush),
        ("a", Tool::Arrow),
        ("t", Tool::Text),
    ] {
        dispatch(window, cx, key(shortcut));
        for (i, &color) in fills.iter().enumerate() {
            click(window, cx, 591. + 26. * i as f32, 596.);
            handle
                .update(cx, |view, _, _| view.check_drawing_style(tool, color, 3.))
                .unwrap();
        }
    }
    click(window, cx, 695., 596.); // Restore red without changing the blue cover.
    dispatch(window, cx, key("x"));
    handle
        .update(cx, |view, _, _| view.check_cover_defaults(0x388aff))
        .unwrap();
    click(window, cx, 877., 596.);
}

fn exercise_tools(handle: WindowHandle<Editor>, cx: &mut AsyncApp) {
    let mut input = |event| dispatch(handle.into(), cx, event);
    // A single click over the sample ticket snaps to its bounds.
    input(down(410., 305.));
    input(up(410., 305.));
    // The rectangle tool must not start a second selection.
    input(down(RECTANGLE_X, TOOLBAR_Y));
    input(up(RECTANGLE_X, TOOLBAR_Y));
    input(down(259., 374.));
    input(PlatformInput::MouseMove(MouseMoveEvent {
        position: point(px(336.), px(401.)),
        pressed_button: Some(MouseButton::Left),
        ..Default::default()
    }));
    input(up(366., 417.));
    input(key("cmd-z"));
    input(key("cmd-shift-z"));
    input(down(BRUSH_X, TOOLBAR_Y));
    input(up(BRUSH_X, TOOLBAR_Y));
    handle
        .update(cx, |view, _, _| view.check_interaction())
        .unwrap();

    right_click(handle.into(), cx, RECTANGLE_X, TOOLBAR_Y);
    click(handle.into(), cx, PIN_X, TOOLBAR_Y);
    handle
        .update(cx, |view, _, _| view.check_arrangement(true))
        .unwrap();
    right_click(handle.into(), cx, PIN_X, TOOLBAR_Y);
    click(handle.into(), cx, RECTANGLE_X, TOOLBAR_Y);
    handle
        .update(cx, |view, _, _| view.check_arrangement(false))
        .unwrap();

    // Drag an existing stroke, then verify that undo only reverts this drag.
    dispatch(handle.into(), cx, key("v"));
    dispatch(handle.into(), cx, down(310., 374.));
    dispatch(handle.into(), cx, up(335., 386.));
    handle
        .update(cx, |view, window, cx| view.check_object_edit(window, cx))
        .unwrap();
    // The rectangle moved by 25 x 12 points. Grow its bottom-right grip
    // without resizing the underlying screenshot.
    dispatch(handle.into(), cx, down(391., 429.));
    dispatch(handle.into(), cx, up(411., 449.));
    handle
        .update(cx, |view, window, cx| view.check_resized_mark(window, cx))
        .unwrap();
    dispatch(handle.into(), cx, key("backspace"));
    handle
        .update(cx, |view, _, _| view.check_object_deleted())
        .unwrap();
    dispatch(handle.into(), cx, key("cmd-z"));
}

// Validate the complete native Vision -> C callback -> Rust channel path.
async fn verify_vision(
    events: &async_channel::Receiver<Event>,
    expected: StartMode,
) -> Recognition {
    let Event::Editor {
        session: 101,
        reply: EditorReply::Recognition(Ok(result)),
    } = events.recv().await.unwrap()
    else {
        panic!("expected a successful Vision callback for session 101");
    };
    match (expected, &result) {
        (StartMode::Ocr, Recognition::Text(text)) => assert!(
            text.contains("青岛") && text.contains("威海") && text.contains("COASTAL EXPRESS")
        ),
        (StartMode::Qr, Recognition::Qr(text)) => assert_eq!(text, "SNAPRUST DEMO D2637 03-08A"),
        _ => panic!("Vision returned a different result type than requested"),
    }
    result
}

// AppKit cancels sheets attached to hidden windows. The same callback should
// arrive for an initial result and its session-local cached repeat.
async fn finish_hidden_dialog(
    editor: WindowHandle<Editor>,
    cx: &mut AsyncApp,
    events: &async_channel::Receiver<Event>,
) {
    let Event::Editor {
        session: 101,
        reply: EditorReply::Dialog(result),
    } = events.recv().await.unwrap()
    else {
        panic!("unexpected hidden sheet result")
    };
    assert_eq!(result, crate::events::DialogResult::Cancelled);
    editor
        .update(cx, |v, window, cx| {
            v.receive(101, EditorReply::Dialog(result), window, cx)
        })
        .unwrap();
}
