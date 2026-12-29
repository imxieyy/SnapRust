//! The picker works entirely in physical pixels, with exclusive bottom/right edges.
use super::{Monitor, Pos, Rect};
use crate::selection::{Drag, contains};
use windows_sys::Win32::Foundation::RECT;

pub(super) fn clip(monitor: Monitor, bounds: RECT) -> Option<Rect> {
    let [x, y] = monitor.origin;
    let [w, h] = monitor.size;
    let edge =
        |v: i32, origin: i32, limit: u32| (v.saturating_sub(origin).max(0) as u32).min(limit);
    let left = edge(bounds.left, x, w);
    let top = edge(bounds.top, y, h);
    let right = edge(bounds.right, x, w);
    let bottom = edge(bounds.bottom, y, h);
    (left < right && top < bottom).then(|| [left, top, right - left, bottom - top])
}

/// A captured pointer can leave the monitor. Only a drag endpoint may be
/// clipped to its edges; hover and crosshair require a real pixel inside.
#[derive(Clone, Copy)]
pub(super) struct MousePoint {
    pub cursor: Option<Pos>,
    endpoint: Pos,
}

pub(super) fn mouse_point(packed: isize, [w, h]: Pos) -> MousePoint {
    // WM_MOUSEMOVE and WM_LBUTTONUP pack two signed 16-bit client coordinates.
    let x = packed as i16;
    let y = (packed >> 16) as i16;
    let endpoint = [(x.max(0) as u32).min(w), (y.max(0) as u32).min(h)];
    let inside = x >= 0 && y >= 0 && (x as u32) < w && (y as u32) < h;
    MousePoint {
        endpoint,
        cursor: inside.then_some(endpoint),
    }
}

impl MousePoint {
    pub(super) fn crop(
        self,
        monitor: Monitor,
        windows: &[Rect],
        press: &mut Option<Press>,
    ) -> Option<Rect> {
        if let Some(press) = press {
            // Leaving at x=0 can clip back to the press position. It must
            // still count as a drag rather than a click on the edge window.
            press.moved |= self.cursor != Some(press.origin);
            if press.moved {
                let [x, y] = press.origin;
                let [u, v] = self.endpoint;
                return (x != u && y != v)
                    .then(|| Drag::New(press.origin).update(self.endpoint, monitor.size));
            }
        }
        hover(windows, self.cursor?)
    }
}

/// Once the pointer has left the press position, returning to the start
/// must not silently convert the empty drag into a click on a large window.
#[derive(Clone, Copy)]
pub(super) struct Press {
    origin: Pos,
    moved: bool,
}

impl Press {
    pub(super) fn at(origin: Pos) -> Self {
        Self {
            origin,
            moved: false,
        }
    }
}

pub(super) fn hover(windows: &[Rect], cursor: Pos) -> Option<Rect> {
    windows.iter().copied().find(|r| contains(*r, cursor))
}

#[cfg(test)]
mod tests {
    use super::*;

    const DISPLAY: Monitor = Monitor {
        id: 42,
        origin: [-2560, -300],
        size: [2560, 1440],
        dpi: 144,
    };

    #[test]
    fn clipping_uses_physical_pixels_even_on_a_scaled_secondary_screen() {
        let bounds = RECT {
            left: -2600,
            top: -120,
            right: -1400,
            bottom: 1300,
        };
        assert_eq!(clip(DISPLAY, bounds), Some([0, 180, 1160, 1260]));
        assert_eq!(
            clip(
                DISPLAY,
                RECT {
                    left: 0,
                    right: 500,
                    ..bounds
                }
            ),
            None
        );
    }

    #[test]
    fn release_position_is_signed_and_clipped_in_both_directions() {
        let end = mouse_point((2000 << 16) | 0xffe8, DISPLAY.size);
        assert_eq!(end.endpoint, [0, 1440]);
        assert_eq!(end.cursor, None);
        assert_eq!(
            end.crop(DISPLAY, &[], &mut Some(Press::at([2300, 30]))),
            Some([0, 30, 2300, 1410])
        );
        let end = mouse_point((-10 << 16) | 3000, DISPLAY.size);
        assert_eq!(end.cursor, None);
        assert_eq!(
            end.crop(DISPLAY, &[], &mut Some(Press::at([40, 75]))),
            Some([40, 0, 2520, 75])
        );
    }

    #[test]
    fn outside_pointer_cannot_hover_or_leave_a_guide_after_a_flat_drag() {
        let windows = [[0, 0, 2560, 1440]];
        for packed in [0xffff, -1 << 16, 2560, 1440 << 16] {
            let outside = mouse_point(packed, DISPLAY.size);
            assert_eq!(outside.cursor, None);
            assert_eq!(outside.crop(DISPLAY, &windows, &mut None), None);
        }
        let mut press = Some(Press::at([0, 30]));
        let left = mouse_point((30 << 16) | 0xffff, DISPLAY.size);
        assert_eq!(left.crop(DISPLAY, &windows, &mut press), None);
        let back = mouse_point(30 << 16, DISPLAY.size);
        assert_eq!(back.cursor, Some([0, 30]));
        assert_eq!(back.crop(DISPLAY, &windows, &mut press), None);
        let far = mouse_point((1439 << 16) | 2559, DISPLAY.size);
        assert_eq!(far.cursor, Some([2559, 1439]));
        assert_eq!(
            far.crop(DISPLAY, &windows, &mut press),
            Some([0, 30, 2559, 1409])
        );
    }

    #[test]
    fn frontmost_click_does_not_turn_empty_or_flat_drags_into_a_capture() {
        let windows = [[2, 2, 12, 18], [0, 0, 100, 100]];
        let mut press = Some(Press::at([5, 6]));
        let point = |x: isize, y: isize| mouse_point((y << 16) | x, DISPLAY.size);
        assert_eq!(
            point(5, 6).crop(DISPLAY, &windows, &mut None),
            Some(windows[0])
        );
        assert_eq!(
            point(5, 6).crop(DISPLAY, &windows, &mut press),
            Some(windows[0])
        );
        for (x, y) in [(5, 26), (40, 6), (5, 6)] {
            assert_eq!(point(x, y).crop(DISPLAY, &windows, &mut press), None);
        }
        assert_eq!(point(101, 92).crop(DISPLAY, &windows, &mut None), None);
    }
}
