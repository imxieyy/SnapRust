//! Explicit live-document diagnostic. Run this ignored test in its own
//! process. Only dimensions, elapsed times and static failure stages leave it.
use super::*;
use crate::capture::Picture;
use snaprust_core::actions::CaptureRequest;
use snaprust_core::output::{Destination, Export, encode};
use std::{
    cell::Cell,
    rc::Rc,
    time::{Duration, Instant},
};

type Result<T> = std::result::Result<T, &'static str>;
type Events = async_channel::Receiver<Event>;
const ROUNDS: u64 = 12;

#[test]
#[ignore = "Captures the designated foreground document, shows OCR and pins, verifies temporary PNGs"]
fn measure_live() {
    assert!(
        std::env::args().any(|s| s == "--exact")
            && std::env::args().any(|s| s == "app::windows::live::measure_live"),
        "Run the live document diagnostic separately"
    );
    let events = events::channel();
    let completed = Rc::new(Cell::new(0));
    let count = completed.clone();
    windows::application().run(move |cx| {
        window_lifetime(cx, false);
        cx.spawn(async move |cx| {
            pause(cx, 650).await;
            let mut host = Host::default();
            println!(
                "round,capture_width,capture_height,crop_width,crop_height,capture_us,editor_us,ocr_submit_us,ocr_result_us,ocr_sheet_us,pin_submit_us,pin_drawn_us,save_us,ocr_chars"
            );
            for round in 1..=ROUNDS {
                if let Err(stage) = measure(cx, &events, &mut host, round).await {
                    eprintln!("stopped round={round} stage={stage}");
                    if let Some(editor) = current(cx) {
                        let _ = editor.update(cx, |_, window, _| window.remove_window());
                    }
                    windows::pin::close_all();
                    break;
                }
                count.set(round);
                pause(cx, 450).await;
            }
            if count.get() == ROUNDS {
                // A four-second sample can precede a large automatic release.
                // Give an external sampler enough time to observe the plateau.
                pause(cx, 20_000).await;
            }
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
    assert_eq!(completed.get(), ROUNDS);
}

async fn pause(cx: &AsyncApp, ms: u64) {
    cx.background_executor()
        .timer(Duration::from_millis(ms))
        .await;
}

async fn next_event(cx: &AsyncApp, events: &Events) -> Result<Event> {
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(25) {
        if let Ok(event) = events.try_recv() {
            return Ok(event);
        }
        pause(cx, 2).await;
    }
    Err("event_timeout")
}

async fn measure(cx: &mut AsyncApp, events: &Events, host: &mut Host, round: u64) -> Result<()> {
    if current(cx).is_some() || windows::pin::any() || !events.is_empty() {
        return Err("previous_session");
    }
    let monitor = Monitor::under_cursor().ok_or("monitor")?;
    windows::check_live_document(monitor)?;
    let start = Instant::now();
    let capture = platform::SERVICES.capture.ok_or("capture_unavailable")?;
    capture(CaptureRequest::FullDisplay);
    let Event::Frame(request) = next_event(cx, events).await? else {
        return Err("frame_request");
    };
    if request.monitor != monitor || request.session.is_some() {
        return Err("display_changed");
    }
    // Use the normal worker directly so a guard failure stops the test
    // without waiting on the production host's modal error dialog.
    let shot = request.capture(cx).await?;
    let texture = std::sync::Arc::downgrade(&shot.image.texture().ok_or("missing_texture")?);
    let captured = start.elapsed();
    let [w, h] = monitor.size;
    if shot.image.bounds() != [0, 0, w, h] {
        return Err("frame_size");
    }
    let crop = if round.is_multiple_of(2) {
        [0, 0, w, h]
    } else {
        [w / 5, h / 5, w * 3 / 5, h * 3 / 5]
    };
    host.request = ScreenRequest::Capture(StartMode::Full);
    host.monitor = Some(monitor);
    host.finish(Some(shot), cx).await;
    let editor = current(cx).ok_or("open_editor")?;
    if host.session != round
        || !editor
            .update(cx, |v, _, c| v.live_crop(crop, c))
            .map_err(|_| "editor_closed")?
    {
        return Err("crop");
    }
    let shown = start.elapsed();
    pause(cx, 180).await;

    let ocr = Instant::now();
    editor
        .update(cx, |v, window, c| v.select_all_text(window, c))
        .map_err(|_| "ocr_start")?;
    let submitted = ocr.elapsed();
    let Event::Editor {
        session,
        reply: EditorReply::Recognition(Ok(Recognition::Text(text))),
    } = next_event(cx, events).await?
    else {
        return Err("ocr_result");
    };
    let recognized = ocr.elapsed();
    if session != round || text.trim().is_empty() {
        return Err("empty_or_stale_ocr");
    }
    let chars = text.chars().filter(|c| !c.is_whitespace()).count();
    host.route(
        session,
        EditorReply::Recognition(Ok(Recognition::Text(text))),
        cx,
    );
    let Event::ShowResult(id, platform::DialogKind::Ocr, text) = next_event(cx, events).await?
    else {
        return Err("ocr_dialog");
    };
    if id != session {
        return Err("stale_dialog");
    }
    let sheet = windows::show_live_result(&text, ocr).ok_or("ocr_paint")?;
    drop(text);
    host.route(session, EditorReply::Dialog(DialogResult::Cancelled), cx);
    pause(cx, 160).await;

    let pin = Instant::now();
    editor
        .update(cx, |v, window, c| v.finish_with_pin(window, c))
        .map_err(|_| "pin_start")?;
    let pin_submitted = pin.elapsed();
    let Ok(Event::Remember(image)) = events.try_recv() else {
        return Err("pin_failed");
    };
    if image.dimensions() != (crop[2], crop[3]) || !windows::pin::confirm_live_paint() {
        return Err("pin_paint");
    }
    let drawn = pin.elapsed();
    pause(cx, 350).await;
    if current(cx).is_some() {
        return Err("editor_still_open");
    }
    windows::pin::close_all();
    if windows::pin::any()
        || !matches!(
            events.try_recv(),
            Ok(Event::Windows(WindowsCommand::PinsClosed))
        )
    {
        return Err("pin_close");
    }
    let flattened = std::sync::Arc::downgrade(&image);
    let saved = cx
        .background_executor()
        .spawn(async move { verify_png(image) })
        .await?;
    if texture.upgrade().is_some() || flattened.upgrade().is_some() {
        return Err("retained_pixels");
    }
    if cx.update(|cx| cx.graphical_environment().is_some()) {
        return Err("renderer_still_active");
    }
    println!(
        "{round},{w},{h},{},{},{},{},{},{},{},{},{},{},{chars}",
        crop[2],
        crop[3],
        captured.as_micros(),
        shown.as_micros(),
        submitted.as_micros(),
        recognized.as_micros(),
        sheet.as_micros(),
        pin_submitted.as_micros(),
        drawn.as_micros(),
        saved.as_micros()
    );
    Ok(())
}

fn verify_png(image: Picture) -> Result<Duration> {
    let directory = tempfile::tempdir().map_err(|_| "temp_directory")?;
    let path = directory.path().join("SnapRust.png");
    // Time the same flattened pin pixels through PNG encoding, file sync
    // and atomic publication. Exclude the dialog, decode and cleanup.
    let file = Destination::File(path.clone());
    let start = Instant::now();
    if !matches!(encode(&image, file), Ok(Export::Saved)) {
        return Err("png_save");
    }
    let saved = start.elapsed();
    let decoded = image::open(path).map_err(|_| "png_decode")?.into_rgba8();
    directory.close().map_err(|_| "png_cleanup")?;
    if decoded != *image {
        return Err("png_pixels");
    }
    Ok(saved)
}
