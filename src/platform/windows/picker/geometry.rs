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

/// WM_MOUSEMOVE/WM_LBUTTONUP use two signed 16-bit client coordinates.
/// During capture either component can lie beyond the monitor.
pub(super) fn mouse_point(packed: isize, [w, h]: Pos) -> Pos {
    let coord = |v: isize, limit: u32| ((v as i16).max(0) as u32).min(limit);
    [coord(packed, w), coord(packed >> 16, h)]
}

/// Once the pointer has left the press position, returning to the start
/// must not silently convert the empty drag into a click on a large window.
#[derive(Clone, Copy)]
pub(super) struct Press {
    pub origin: Pos,
    pub moved: bool,
}

impl Press {
    pub(super) fn at(origin: Pos) -> Self {
        Self {
            origin,
            moved: false,
        }
    }

    pub(super) fn update(mut self, cursor: Pos) -> Self {
        self.moved |= self.origin != cursor;
        self
    }
}

pub(super) fn selection(
    monitor: Monitor,
    windows: &[Rect],
    press: Option<Press>,
    cursor: Pos,
) -> Option<Rect> {
    if let Some(Press {
        origin: start,
        moved: true,
    }) = press.map(|p| p.update(cursor))
    {
        // A horizontal or vertical gesture must not turn into a window click.
        if start[0] == cursor[0] || start[1] == cursor[1] {
            return None;
        }
        return Some(Drag::New(start).update(cursor, monitor.size));
    }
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
        assert_eq!(end, [0, 1440]);
        assert_eq!(
            selection(DISPLAY, &[], Some(Press::at([2300, 30])), end),
            Some([0, 30, 2300, 1410])
        );
        let end = mouse_point((-10 << 16) | 3000, DISPLAY.size);
        assert_eq!(
            selection(DISPLAY, &[], Some(Press::at([40, 75])), end),
            Some([40, 0, 2520, 75])
        );
    }

    #[test]
    fn frontmost_click_does_not_turn_empty_or_flat_drags_into_a_capture() {
        let windows = [[2, 2, 12, 18], [0, 0, 100, 100]];
        let p = [5, 6];
        assert_eq!(selection(DISPLAY, &windows, None, p), Some(windows[0]));
        let press = Press::at(p);
        assert_eq!(
            selection(DISPLAY, &windows, Some(press), p),
            Some(windows[0])
        );
        assert_eq!(selection(DISPLAY, &windows, Some(press), [5, 26]), None);
        assert_eq!(selection(DISPLAY, &windows, Some(press), [40, 6]), None);
        assert_eq!(
            selection(DISPLAY, &windows, Some(press.update([10, 9])), p),
            None
        );
        assert_eq!(selection(DISPLAY, &windows, None, [101, 92]), None);
    }
}
