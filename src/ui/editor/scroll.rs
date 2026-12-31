//! A single foreground task owns the native controls. Expensive registration
//! and conversion run off the UI thread, one frame at a time.
use super::{Editor, EditorState, StartMode, Tool};
use crate::{
    frame::FrozenFrame,
    paint::Rect,
    platform::scroll::{Session, Signal, Status, follow_changes},
};
use futures_lite::future;
use gpui::{AsyncWindowContext, Context, Window};
use snaprust_core::scroll::{Progress, Stitcher, supported_size};
use std::time::{Duration, Instant};

#[cfg(target_os = "macos")]
const INTERRUPTED: &str = "显示器已变化，已停止采集并保留已拼接的内容。";
const FRAME_TIMEOUT: Duration = Duration::from_secs(5);
const IDLE_TIMEOUT: Duration = Duration::from_secs(60);
const LIMIT_REACHED: &str = "已达长度上限，已保留拼接成功的内容。";
#[cfg(windows)]
const CAPTURE_FAILED: &str = "无法继续截取，请检查显示器或缩小选区，为操作条留出空间。";
#[cfg(target_os = "macos")]
const CAPTURE_FAILED: &str = "无法继续截取选区，请检查屏幕权限和显示器。";

struct Outcome {
    frame: Option<FrozenFrame>,
    notice: &'static str,
}

impl Outcome {
    fn original(notice: &'static str) -> Self {
        Self {
            frame: None,
            notice,
        }
    }
}

// A valid final image may already fill the entire budget. Starting or
// continuing capture only makes sense if at least one more row can fit.
fn size_notice(width: u32, height: u32) -> Option<&'static str> {
    if !supported_size(width, height) {
        return Some("选区至少 64 × 96 像素，单边最多 16000 像素，图像不超过 64 MiB。");
    }
    if !supported_size(width, height + 1) {
        return Some("选区已达长图上限，请缩小选区后重试。");
    }
    None
}

impl Editor {
    pub(crate) fn scrolling(&self) -> bool {
        self.state == EditorState::Scrolling
    }

    pub(super) fn scroll_unavailable(&self) -> Option<&'static str> {
        // On the result page this button changes zoom, even after a tiny crop.
        if self.review.is_some() {
            return None;
        }
        if self.capture.practice || self.capture.is_file() {
            return Some("长截图需要在桌面上重新框选");
        }
        // A fixed footer moves when joined. A cover attached to that footer
        // must never silently reveal the pixels the user already hid.
        if !self.annotations.marks().is_empty() || self.pending_text.is_some() {
            return Some("请先撤销或删除标注，完成长截图后再标注");
        }
        let [_, _, w, h] = self.selection_or_target();
        size_notice(w, h)
    }

    pub(super) fn start_scroll(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.review.is_some() {
            self.toggle_review(window);
            return;
        }
        if let Some(message) = self.scroll_unavailable() {
            self.notice = message.into();
            return;
        }
        let crop = self.selection_or_target();
        if self.capture.image.local_rect(crop).is_none() {
            self.notice = "请等待选区截图完成。".into();
            return;
        }
        let Some(session) = Session::begin(window, &self.capture, crop) else {
            self.notice = "长截图无法启动，请重新框选当前屏幕。".into();
            return;
        };
        self.state = EditorState::Scrolling;
        let source = self.capture.image.clone();
        self.scroll_task = Some(cx.spawn_in(window, async move |editor, cx| {
            let mut result = collect(&session, source, crop, cx).await;
            // Explicit cancellation wins even while a worker prepares the
            // final texture. A display interruption keeps completed rows.
            if session.cancelled() {
                result = Outcome::original("");
            }
            drop(session);
            let _ = editor.update_in(cx, |view, window, cx| {
                if !view.scrolling() {
                    return;
                }
                view.state = EditorState::Ready;
                if let Some(frame) = result.frame {
                    view.install_long_image(frame, window);
                }
                view.notice = result.notice.into();
                #[cfg(windows)]
                crate::events::send(crate::events::Event::Windows(
                    crate::events::WindowsCommand::DisplaysChanged,
                ));
                view.focus.focus(window, cx);
                cx.notify();
            });
        }));
    }

    pub(super) fn install_long_image(&mut self, frame: FrozenFrame, window: &mut Window) {
        self.annotations = Default::default();
        self.selected_mark = None;
        if let Some(texture) = self.capture.image.texture() {
            let _ = window.drop_image(texture);
        }
        let bounds = frame.bounds();
        self.capture.screen_pixels = [bounds[2], bounds[3]];
        self.capture.image = frame;
        self.capture.windows.clear();
        Self::mount_capture(&mut self.capture, window);
        self.review = Some(super::view::Review::Overview);
        self.crop = Some(bounds);
        self.last_valid_crop = bounds;
        self.mode = StartMode::Select;
        self.tool = Tool::Select;
        self.pointer = self.position(window.mouse_position(), window);
        self.invalidate_selection();
    }
}

// Wait for a control action even between frames. A late callback must not
// trigger an extra capture after the user has cancelled.
async fn wait(session: &Session, cx: &AsyncWindowContext, duration: Duration) -> Option<Signal> {
    let timer = cx.background_executor().timer(duration);
    future::or(
        async { Some(session.signals.recv().await.unwrap_or(Signal::Cancel)) },
        async {
            timer.await;
            None
        },
    )
    .await
}

fn next_delay(status: Status, finishing: bool, idle: Duration) -> Duration {
    if finishing {
        Duration::ZERO
    } else if status == Status::Limit {
        // Stop sampling. Wait for Finish, Cancel or the inactivity timeout.
        IDLE_TIMEOUT.saturating_sub(idle)
    } else if idle > Duration::from_secs(2) {
        Duration::from_millis(200)
    } else {
        Duration::from_millis(60)
    }
}

fn frame_status(progress: Progress, [_, _, width, initial]: Rect, height: u32) -> Status {
    match progress {
        Progress::Added(_) if size_notice(width, height).is_some() => Status::Limit,
        Progress::Unchanged if height == initial => Status::Initial,
        Progress::Added(_) | Progress::Unchanged => Status::Appended,
        Progress::NoMatch => Status::Misaligned,
        Progress::Limit => Status::Limit,
    }
}

async fn collect(
    session: &Session,
    source: FrozenFrame,
    crop: Rect,
    cx: &AsyncWindowContext,
) -> Outcome {
    let initial_height = crop[3];
    let Ok(mut stitcher) = cx
        .background_executor()
        .spawn(async move {
            let first = source.pixels().region(crop);
            Stitcher::new(first)
        })
        .await
    else {
        return Outcome::original("无法创建长截图，请缩小选区。");
    };
    let mut status = Status::Initial;
    let mut previous_miss = false;
    let mut last_change = Instant::now();
    let mut finishing = false;
    let mut follow = follow_changes(crop);
    let mut delay = Duration::from_millis(if follow { 16 } else { 100 });
    let message = 'capture: loop {
        if last_change.elapsed() >= IDLE_TIMEOUT {
            break "长时间没有新内容，已停止长截图。";
        }
        match wait(session, cx, delay).await {
            Some(Signal::Cancel) => return Outcome::original(""),
            Some(Signal::Finish) => finishing = true,
            Some(Signal::Frame(_)) => continue,
            #[cfg(target_os = "macos")]
            Some(Signal::Idle) => continue,
            #[cfg(target_os = "macos")]
            Some(Signal::Interrupted) => break INTERRUPTED,
            None => {}
        }
        if status == Status::Limit {
            break LIMIT_REACHED;
        }
        // Finish waits for one final sample *after* the click so the bottom
        // of the page is included even when the previous grab was in flight.
        let final_sample = finishing;
        if finishing {
            session.update(stitcher.height(), Status::Finishing);
        }
        let live = follow && !final_sample;
        session.capture(live);
        let frame = loop {
            match wait(session, cx, FRAME_TIMEOUT).await {
                Some(Signal::Cancel) => return Outcome::original(""),
                Some(Signal::Finish) => finishing = true,
                Some(Signal::Frame(Some(image))) => break image,
                #[cfg(target_os = "macos")]
                Some(Signal::Interrupted) => break 'capture INTERRUPTED,
                #[cfg(target_os = "macos")]
                Some(Signal::Idle) => {
                    // A rejected frame may be followed by a completely
                    // stationary page, with no second image to confirm it.
                    if previous_miss && !finishing && status != Status::Misaligned {
                        status = Status::Misaligned;
                        session.update(stitcher.height(), status);
                    }
                    delay = Duration::ZERO;
                    continue 'capture;
                }
                Some(Signal::Frame(None)) if live => {
                    // Fall back to one-shot capture for the rest of this
                    // session if the display cannot supply live region frames.
                    follow = false;
                    delay = next_delay(status, finishing, Duration::ZERO);
                    continue 'capture;
                }
                Some(Signal::Frame(None)) | None => break 'capture CAPTURE_FAILED,
            }
        };
        let (next, progress) = cx
            .background_executor()
            .spawn(async move {
                let step = stitcher.push(frame);
                (stitcher, step)
            })
            .await;
        stitcher = next;
        let height = stitcher.height();
        let next_status = frame_status(progress, crop, height);
        if final_sample {
            break match next_status {
                Status::Misaligned => "末段未对齐，已保留拼接成功的部分。",
                Status::Limit => LIMIT_REACHED,
                _ => "",
            };
        }
        let appended = matches!(progress, Progress::Added(_));
        if appended {
            last_change = Instant::now();
        }
        // A wheel event can produce a single intermediate animation frame.
        // Retry against the same reference before asking the user to go back.
        let missed = next_status == Status::Misaligned;
        if (!missed || previous_miss) && (next_status != status || appended) {
            status = next_status;
            session.update(height, status);
        }
        previous_miss = missed;
        delay = if follow && status != Status::Limit {
            // A live request waits for the next change without polling.
            Duration::ZERO
        } else {
            next_delay(status, finishing, last_change.elapsed())
        };
    };
    if follow && !finishing && status != Status::Limit {
        // On a timeout there was no final request to stop the live sampler.
        session.update(stitcher.height(), Status::Finishing);
    }
    if stitcher.height() == initial_height {
        return Outcome::original(match message {
            #[cfg(target_os = "macos")]
            INTERRUPTED => "显示器已变化，已停止采集并保留原图。",
            CAPTURE_FAILED => message,
            LIMIT_REACHED => "长图超出上限，请缩小选区重试。",
            _ => "未拼接到新内容，已保留原图。请只框选滚动正文再试。",
        });
    }
    let frame = cx
        .background_executor()
        .spawn(async move { FrozenFrame::from(stitcher.finish()) })
        .await;
    Outcome {
        frame: Some(frame),
        notice: message,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_height_and_byte_limits_stop_sampling_on_the_last_added_row() {
        // The last case leaves a few bytes, but not enough for another row.
        for (width, limit) in [(64, 16_000), (4096, 4096), (3000, 5592)] {
            let crop = [0, 0, width, limit - 2];
            assert!(supported_size(width, limit));
            assert!(size_notice(width, limit - 1).is_none());
            assert!(size_notice(width, limit).is_some());
            assert!(frame_status(Progress::Added(1), crop, limit - 1) == Status::Appended);
            assert!(frame_status(Progress::Added(1), crop, limit) == Status::Limit);
        }
    }

    #[test]
    fn sampling_slows_on_idle_and_stops_at_capacity_until_finish() {
        let idle = Duration::from_secs(3);
        assert!(
            next_delay(Status::Initial, false, idle)
                > next_delay(Status::Appended, false, Duration::ZERO)
        );
        assert_eq!(next_delay(Status::Limit, false, idle), IDLE_TIMEOUT - idle);
        assert_eq!(next_delay(Status::Limit, true, idle), Duration::ZERO);
    }
}
