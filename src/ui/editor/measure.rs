//! Explicit --measure-live diagnostic. Each round takes a real screen capture,
//! presents OCR and pins that same region. Never print pixels or recognized
//! text, register shortcuts, write files or access the clipboard.
use super::{Action, Editor, StartMode};
use crate::{
    app::editor_options,
    events::{self, DialogResult, EditorReply, Event, Recognition, RecognitionKind},
    platform,
};
use gpui::{ActivationPolicy, App, AppContext, AsyncApp, WindowHandle};
use std::time::{Duration, Instant};

type Result<T> = std::result::Result<T, &'static str>;
type Events = async_channel::Receiver<Event>;

pub fn run(cx: &mut App) {
    cx.set_activation_policy(ActivationPolicy::Accessory);
    if !platform::measure_start() {
        eprintln!("screen_permission_required");
        cx.quit();
        return;
    }
    cx.activate(true);
    let events = events::channel();
    cx.spawn(async move |cx| {
        // Let the previous application settle after Launch Services starts us.
        pause(cx, 650).await;
        platform::report_memory();
        let mode = std::env::args().nth(1).unwrap_or_default();
        println!("{}", match mode.as_str() {
            "--measure-ocr" => "round,ocr_result_us,ocr_window_us",
            "--measure-text" => "round,line_width,line_height,locate_us,selected_ocr_us",
            _ => "round,width,height,capture_us,editor_us,ocr_submit_us,ocr_result_us,ocr_sheet_us,pin_submit_us,pin_drawn_us",
        });
        let count = if mode == "--measure-live" {6} else {3};
        for session in 1..=count {
            let status = match mode.as_str() {
                "--measure-ocr" => quick_round(cx, &events, session).await,
                _ => round(cx, &events, session, mode == "--measure-text").await,
            };
            if let Err(stage) = status {
                cx.update(|cx| {
                    for window in cx.windows() {
                        let _ = window.update(cx, |_, window, _| window.remove_window());
                    }
                });
                eprintln!("stopped round={session} stage={stage}");
                break;
            }
            pause(cx, 450).await;
        }
        platform::close_measurement_pin();
        pause(cx, 4000).await;
        platform::report_memory();
        pause(cx, 4000).await;
        platform::report_memory();
        cx.update(|cx| cx.quit());
    }).detach();
}

async fn pause(cx: &AsyncApp, ms: u64) {
    cx.background_executor()
        .timer(Duration::from_millis(ms))
        .await;
}

async fn wait_for(
    cx: &mut AsyncApp,
    stage: &'static str,
    mut ready: impl FnMut(&mut AsyncApp) -> Result<bool>,
) -> Result<()> {
    let start = Instant::now();
    while !ready(cx)? {
        if start.elapsed() > Duration::from_secs(5) {
            return Err(stage);
        }
        pause(cx, 2).await;
    }
    Ok(())
}

async fn visible(cx: &mut AsyncApp, editor: WindowHandle<Editor>, sheet: bool) -> Result<()> {
    wait_for(cx, if sheet { "ocr_sheet" } else { "editor" }, |cx| {
        editor
            .update(cx, |_, window, _| platform::measure_visible(window, sheet))
            .map_err(|_| "editor_closed")
    })
    .await
}

async fn next_event(cx: &AsyncApp, events: &Events) -> Result<Event> {
    let start = Instant::now();
    loop {
        if let Ok(event) = events.try_recv() {
            return Ok(event);
        }
        if start.elapsed() > Duration::from_secs(25) {
            return Err("event_timeout");
        }
        pause(cx, 2).await;
    }
}

// Enter through the standalone picker. Confirm a centered 60%-by-60% area
// only after the real picker is on screen. No full-frame Capture is created.
async fn quick_round(cx: &mut AsyncApp, events: &Events, session: u64) -> Result<()> {
    let display = platform::choose_ocr_region(session);
    if display == 0 {
        return Err("display");
    }
    pause(cx, 400).await;
    platform::report_memory();
    let start = Instant::now();
    if !platform::measure_select_ocr(false) {
        return Err("region");
    }
    let Ok(Event::Editor {
        session: id,
        reply: EditorReply::Recognition(Ok(Recognition::Text(text))),
    }) = next_event(cx, events).await
    else {
        return Err("quick_ocr");
    };
    let recognized = start.elapsed();
    if id != session || text.trim().is_empty() {
        return Err("empty");
    }
    platform::show_ocr(id, display, &text);
    drop(text);
    wait_for(cx, "result", |_| Ok(platform::measure_result_visible())).await?;
    println!(
        "{session},{},{}",
        recognized.as_micros(),
        start.elapsed().as_micros()
    );
    pause(cx, 400).await;
    platform::measure_close_result();
    match next_event(cx, events).await {
        Ok(Event::Editor {
            session: id,
            reply: EditorReply::Dialog(DialogResult::Cancelled),
        }) if id == session => Ok(()),
        _ => Err("dismiss"),
    }
}

// Select a line located on the actual screen. Verify recognition without
// copying, logging or storing its contents.
async fn text_round(
    cx: &mut AsyncApp,
    events: &Events,
    session: u64,
    editor: WindowHandle<Editor>,
) -> Result<()> {
    let start = Instant::now();
    editor
        .update(cx, |v, w, c| {
            v.action(Action::Recognize(RecognitionKind::Text), w, c)
        })
        .map_err(|_| "text_start")?;
    let Ok(Event::Editor {
        session: id,
        reply: EditorReply::Recognition(Ok(Recognition::Layout(boxes))),
    }) = next_event(cx, events).await
    else {
        return Err("locate");
    };
    let located = start.elapsed();
    editor
        .update(cx, |v, w, c| {
            v.receive(
                id,
                EditorReply::Recognition(Ok(Recognition::Layout(boxes))),
                w,
                c,
            )
        })
        .map_err(|_| "closed")?;
    let begin = Instant::now();
    let [_, _, width, height] = editor
        .update(cx, |v, _, c| v.measure_text_line(c))
        .map_err(|_| "closed")?
        .ok_or("no_line")?;
    let Ok(Event::Editor {
        session: token,
        reply: EditorReply::Recognition(Ok(Recognition::Text(text))),
    }) = next_event(cx, events).await
    else {
        return Err("line_ocr");
    };
    if text.is_empty() || token == id {
        return Err("line_empty");
    }
    println!(
        "{session},{width},{height},{},{}",
        located.as_micros(),
        begin.elapsed().as_micros()
    );
    editor
        .update(cx, |v, w, c| {
            v.receive(
                token,
                EditorReply::Recognition(Ok(Recognition::Text(text))),
                w,
                c,
            )
        })
        .map_err(|_| "closed")?;
    pause(cx, 450).await;
    editor
        .update(cx, |_, w, _| w.remove_window())
        .map_err(|_| "closed")?;
    Ok(())
}

async fn round(cx: &mut AsyncApp, events: &Events, session: u64, text_only: bool) -> Result<()> {
    let start = Instant::now();
    let capture = platform::SERVICES.capture.ok_or("capture_unavailable")?;
    capture(snaprust_core::actions::CaptureRequest::FullDisplay);
    let Ok(Event::Captured(Some(shot))) = next_event(cx, events).await else {
        return Err("capture");
    };
    let captured = start.elapsed();
    if !cx.update(|cx| shot.display_matches(cx)) {
        return Err("display_changed");
    }
    let display = shot.display;
    let (w, h) = (shot.image.width(), shot.image.height());
    let crop = if session.is_multiple_of(2) {
        [0, 0, w, h]
    } else {
        [w / 5, h / 5, w * 3 / 5, h * 3 / 5]
    };
    let editor = cx
        .open_window(editor_options(&shot), move |window, cx| {
            cx.new(|cx| {
                let mut editor = Editor::new(shot, session, StartMode::Select, window, cx);
                editor.crop = Some(crop);
                editor
            })
        })
        .await
        .map_err(|_| "open")?;
    editor
        .update(cx, |_, window, _| {
            platform::overlay(window, display, session, false)
        })
        .map_err(|_| "overlay")?;
    visible(cx, editor, false).await?;
    let shown = start.elapsed();
    pause(cx, 180).await;

    if text_only {
        return text_round(cx, events, session, editor).await;
    }
    let ocr = Instant::now();
    editor
        .update(cx, |view, window, cx| {
            // Explicit full-selection OCR for comparison with the version
            // before the editor gained direct text selection.
            view.select_all_text(window, cx)
        })
        .map_err(|_| "ocr_start")?;
    let submitted = ocr.elapsed();
    let Ok(Event::Editor {
        session: id,
        reply: EditorReply::Recognition(Ok(Recognition::Text(text))),
    }) = next_event(cx, events).await
    else {
        return Err("ocr_result");
    };
    let recognized = ocr.elapsed();
    eprintln!(
        "round={session} ocr_submit_us={} ocr_result_us={}",
        submitted.as_micros(),
        recognized.as_micros()
    );
    if session != id || text.trim().is_empty() {
        return Err("ocr_empty");
    }
    editor
        .update(cx, |view, window, cx| {
            view.receive(
                id,
                EditorReply::Recognition(Ok(Recognition::Text(text))),
                window,
                cx,
            )
        })
        .map_err(|_| "show_result")?;
    if let Err(error) = visible(cx, editor, true).await {
        let _ = editor.update(cx, |_, window, _| platform::measure_cancel_sheet(window));
        return Err(error);
    }
    let sheet = ocr.elapsed();
    pause(cx, 400).await;
    editor
        .update(cx, |_, window, _| platform::measure_cancel_sheet(window))
        .map_err(|_| "close_sheet")?;
    let Ok(Event::Editor {
        session: id,
        reply: EditorReply::Dialog(DialogResult::Cancelled),
    }) = next_event(cx, events).await
    else {
        return Err("dismiss");
    };
    if id != session {
        return Err("stale");
    }
    editor
        .update(cx, |view, window, cx| {
            view.receive(id, EditorReply::Dialog(DialogResult::Cancelled), window, cx)
        })
        .map_err(|_| "editor_closed")?;
    pause(cx, 160).await;

    let pin = Instant::now();
    editor
        .update(cx, |view, window, cx| view.action(Action::Pin, window, cx))
        .map_err(|_| "pin_start")?;
    let pin_submitted = pin.elapsed();
    eprintln!(
        "round={session} pin_submit_us={}",
        pin_submitted.as_micros()
    );
    if !matches!(events.try_recv(), Ok(Event::Remember(_))) {
        return Err("pin_failed");
    }
    wait_for(cx, "pin_draw", |_| Ok(platform::measure_pin_visible())).await?;
    let drawn = pin.elapsed();
    println!(
        "{session},{},{},{},{},{},{},{},{},{}",
        crop[2],
        crop[3],
        captured.as_micros(),
        shown.as_micros(),
        submitted.as_micros(),
        recognized.as_micros(),
        sheet.as_micros(),
        pin_submitted.as_micros(),
        drawn.as_micros()
    );
    pause(cx, 350).await;
    platform::close_measurement_pin();
    Ok(())
}
