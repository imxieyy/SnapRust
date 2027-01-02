//! One display at a time. Only a confirmed selection can reach the pixel reader.
use super::{message, picker, pixels};
use crate::{
    capture::Capture,
    events::{self, EditorReply, Event, SessionId},
    paint::Rect,
    platform::ScreenId,
    selection,
};
use snaprust_core::actions::CaptureRequest;
use windows_sys::Win32::{
    Foundation::POINT,
    Graphics::{
        Dwm::DwmFlush,
        Gdi::{
            GetMonitorInfoW, HMONITOR, MONITOR_DEFAULTTONULL, MONITOR_DEFAULTTOPRIMARY,
            MONITORINFO, MonitorFromPoint,
        },
    },
    UI::{
        HiDpi::{
            DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForMonitor, MDT_EFFECTIVE_DPI,
            SetProcessDpiAwarenessContext,
        },
        WindowsAndMessaging::GetCursorPos,
    },
};

const LOST: &str = "显示器连接、位置或缩放已改变，请重新截图。";

pub(super) fn enable_per_monitor_dpi() {
    // SAFETY: Before GPUI creates its first HWND. A manifest may already
    // have selected per-monitor awareness, in which case Windows keeps it.
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Monitor {
    pub id: ScreenId,
    pub origin: [i32; 2],
    pub size: [u32; 2],
    pub dpi: u32,
}

impl Monitor {
    pub(crate) fn primary() -> Option<Self> {
        // SAFETY: Windows defines the primary monitor's origin as (0, 0).
        // The handle is borrowed and validated before any geometry is used.
        let handle = unsafe { MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY) };
        Self::from_id(handle as u64)
    }

    pub(crate) fn under_cursor() -> Option<Self> {
        let mut pt = POINT::default();
        // SAFETY: The point lives through both calls. No pixel data is read.
        unsafe {
            if GetCursorPos(&mut pt) == 0 {
                return None;
            }
            Self::from_id(MonitorFromPoint(pt, MONITOR_DEFAULTTONULL) as u64)
        }
    }

    pub(super) fn from_id(id: ScreenId) -> Option<Self> {
        if id == 0 {
            return None;
        }
        let handle = id as HMONITOR;
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        let (mut dpi, mut y) = (0, 0);
        // SAFETY: HMONITOR is an opaque, borrowed system identifier. Both APIs
        // validate it and fill stack-owned output buffers synchronously.
        unsafe {
            if GetMonitorInfoW(handle, &mut info) == 0
                || GetDpiForMonitor(handle, MDT_EFFECTIVE_DPI, &mut dpi, &mut y) < 0
                || dpi == 0
                || dpi != y
            {
                return None;
            }
        }
        let r = info.rcMonitor;
        let w = r.right.checked_sub(r.left)?;
        let h = r.bottom.checked_sub(r.top)?;
        (w > 0 && h > 0).then_some(Self {
            id,
            origin: [r.left, r.top],
            size: [w as u32, h as u32],
            dpi,
        })
    }

    pub(crate) fn current(self) -> bool {
        Self::from_id(self.id) == Some(self)
    }

    pub(crate) fn points(self) -> [f64; 2] {
        self.size.map(|v| f64::from(v) * 96.0 / f64::from(self.dpi))
    }

    fn position(self, crop: Rect) -> Option<[i32; 2]> {
        if !selection::fits_inside(crop, self.size) {
            return None;
        }
        let [x, y, ..] = crop;
        Some([
            self.origin[0].checked_add(i32::try_from(x).ok()?)?,
            self.origin[1].checked_add(i32::try_from(y).ok()?)?,
        ])
    }
}

pub(crate) struct FrameRequest {
    pub monitor: Monitor,
    pub session: Option<SessionId>,
    crop: Rect,
}

pub(super) fn request(request: CaptureRequest<ScreenId>) {
    match request {
        CaptureRequest::ChooseRegion | CaptureRequest::FullDisplay => {
            let Some(monitor) = Monitor::under_cursor() else {
                events::send(Event::Captured(None));
                message(LOST);
                return;
            };
            if matches!(request, CaptureRequest::FullDisplay) {
                let [w, h] = monitor.size;
                picked(monitor, Some([0, 0, w, h]));
            } else if let Err(reason) = picker::start(monitor) {
                events::send(Event::Captured(None));
                message(reason);
            }
        }
        CaptureRequest::Recapture {
            session,
            display,
            screen_pixels,
            crop,
        } => {
            if let Some(monitor) = Monitor::from_id(display).filter(|m| m.size == screen_pixels) {
                events::send(Event::Frame(FrameRequest {
                    monitor,
                    crop,
                    session: Some(session),
                }));
            } else {
                events::reply(session, EditorReply::Recaptured(None));
            }
        }
    }
}

// Called by the native picker only after it has released its HWND. Queue
// the work so the window procedure never re-enters the GPUI application.
pub(super) fn picked(monitor: Monitor, crop: Option<Rect>) {
    events::send(match crop {
        None => Event::Captured(None),
        Some(crop) => Event::Frame(FrameRequest {
            monitor,
            crop,
            session: None,
        }),
    });
}

impl FrameRequest {
    #[cfg(test)]
    pub(super) fn crop(&self) -> Rect {
        self.crop
    }

    pub(crate) async fn capture(self, cx: &gpui::AsyncApp) -> Result<Capture, &'static str> {
        let monitor = self.monitor;
        let origin = monitor
            .position(self.crop)
            .ok_or("选区已超出显示器范围，请重新框选。")?;
        let [x, y, w, h] = self.crop;
        let image = cx
            .background_executor()
            .spawn(async move {
                // SAFETY: No pointers or window borrows cross threads. Wait for
                // removal of the picker/editor to reach DWM before the single read.
                if unsafe { DwmFlush() } < 0 {
                    return Err("桌面合成暂不可用，请稍后重新截图。");
                }
                if !monitor.current() {
                    return Err(LOST);
                }
                // Test binaries only read the explicitly armed full-screen
                // document. Recheck after DWM and discard a raced frame.
                #[cfg(test)]
                check_live_document(monitor)?;
                let frame = pixels::read(origin, [w, h])?;
                #[cfg(test)]
                check_live_document(monitor)?;
                Ok(frame)
            })
            .await?;
        if !monitor.current() {
            return Err(LOST);
        }
        Ok(Capture {
            display: monitor.id,
            screen_pixels: monitor.size,
            points: monitor.points(),
            image: image.with_origin([x, y]),
            // Only the live picker performs window hit testing.
            windows: Vec::new(),
            practice: false,
        })
    }
}

#[cfg(test)]
pub(crate) fn check_live_document(monitor: Monitor) -> Result<(), &'static str> {
    use windows_sys::Win32::{
        Foundation::{HWND, RECT},
        UI::WindowsAndMessaging::{
            GA_ROOT, GetAncestor, GetForegroundWindow, GetWindowRect, IsIconic, IsWindowVisible,
            WindowFromPoint,
        },
    };
    let id = std::env::var("SNAPRUST_LIVE_DOCUMENT_HWND")
        .ok()
        .filter(|s| s.bytes().all(|c| c.is_ascii_digit()))
        .and_then(|s| s.parse::<usize>().ok())
        .filter(|&id| id != 0)
        .ok_or("document_hwnd")?;
    let hwnd = id as HWND;
    let [x, y] = monitor.origin;
    let [w, h] = monitor.size.map(|v| v as i32);
    let mut rect = RECT::default();
    // SAFETY: Read foreground identity and geometry only. A borderless
    // full-screen document may cover the monitor without reporting IsZoomed.
    unsafe {
        if GetForegroundWindow() != hwnd || IsWindowVisible(hwnd) == 0 || IsIconic(hwnd) != 0 {
            return Err("document_not_foreground");
        }
        if Monitor::under_cursor() != Some(monitor)
            || GetWindowRect(hwnd, &mut rect) == 0
            || rect.left > x
            || rect.top > y
            || rect.right < x + w
            || rect.bottom < y + h
        {
            return Err("document_not_fullscreen");
        }
        // Reject an exposed taskbar, a different window or a stale overlay.
        for x in [x, x + w / 2, x + w - 1] {
            for y in [y, y + h / 2, y + h - 1] {
                if GetAncestor(WindowFromPoint(POINT { x, y }), GA_ROOT) != hwnd {
                    return Err("document_occluded");
                }
            }
        }
        if GetForegroundWindow() != hwnd {
            return Err("document_changed");
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const LEFT: Monitor = Monitor {
        id: 0x1_0000_1234,
        origin: [-2560, -600],
        size: [2560, 1440],
        dpi: 120,
    };

    #[test]
    fn physical_origin_is_not_scaled_twice() {
        assert_eq!(LEFT.points(), [2048., 1152.]);
        assert_eq!(LEFT.position([10, 600, 80, 30]), Some([-2550, 0]));
        assert_eq!(LEFT.position([2559, 1439, 1, 1]), Some([-1, 839]));
        let high = Monitor { dpi: 144, ..LEFT };
        assert_eq!(high.points()[1], 960.);
        assert_eq!(high.position([0, 0, 2560, 1440]), Some(LEFT.origin));
    }

    #[test]
    fn invalid_or_cross_display_requests_must_not_read_pixels() {
        for rect in [
            [0, 0, 0, 12],
            [0, 0, 2, 0],
            [0, 0, 2561, 1],
            [0, 1439, 1, 2],
            [u32::MAX, 0, 1, 1],
        ] {
            assert_eq!(LEFT.position(rect), None);
        }
        assert!(Monitor::from_id(0).is_none());
    }
}
