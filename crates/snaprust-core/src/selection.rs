//! All geometry below is in original pixels. Display points are converted once
//! at event/paint boundaries. The right and bottom edges are exclusive.
use crate::paint::Rect;

pub type Pos = [u32; 2];

pub fn contains([x, y, w, h]: Rect, [u, v]: Pos) -> bool {
    u >= x && u < x + w && v >= y && v < y + h
}

/// A capture or pixel read requires a nonempty rectangle wholly inside the
/// local image. Compare the remaining spans so even extreme inputs cannot wrap.
#[inline]
pub const fn fits_inside([x, y, w, h]: Rect, [width, height]: Pos) -> bool {
    w > 0 && h > 0 && w <= width.saturating_sub(x) && h <= height.saturating_sub(y)
}

pub fn fit([x, y, w, h]: Rect, [width, height]: Pos) -> Rect {
    let x = x.min(width - 1);
    let y = y.min(height - 1);
    [x, y, w.clamp(1, width - x), h.clamp(1, height - y)]
}

pub fn translate([x, y, w, h]: Rect, dx: i64, dy: i64, [width, height]: Pos) -> Rect {
    [
        (i64::from(x) + dx).clamp(0, i64::from(width - w)) as u32,
        (i64::from(y) + dy).clamp(0, i64::from(height - h)) as u32,
        w,
        h,
    ]
}

/// The same named edges determine the cursor, hit target and resize rule.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Handle {
    TopLeft,
    Top,
    TopRight,
    Right,
    BottomRight,
    Bottom,
    BottomLeft,
    Left,
}

pub fn handles([x, y, w, h]: Rect) -> [(Handle, Pos); 8] {
    use Handle::*;
    let (mid_x, mid_y) = (x + w / 2, y + h / 2);
    [
        (TopLeft, [x, y]),
        (Top, [mid_x, y]),
        (TopRight, [x + w, y]),
        (Right, [x + w, mid_y]),
        (BottomRight, [x + w, y + h]),
        (Bottom, [mid_x, y + h]),
        (BottomLeft, [x, y + h]),
        (Left, [x, mid_y]),
    ]
}

pub fn hit_handle(rect: Rect, [x, y]: Pos, tolerance: u32) -> Option<Handle> {
    // Very small selections may have overlapping targets. Prefer the nearest
    // handle; clockwise order breaks ties exactly as in the drawn overlay.
    handles(rect)
        .into_iter()
        .map(|(handle, [u, v])| (handle, u.abs_diff(x).max(v.abs_diff(y))))
        .filter(|(_, distance)| *distance <= tolerance)
        .min_by_key(|(_, distance)| *distance)
        .map(|(handle, _)| handle)
}

#[derive(Clone, Copy)]
pub enum Drag {
    New(Pos),
    Reselect(Pos, Rect),
    Move(Pos, Rect),
    Resize(Handle, Rect, Pos),
}

impl Drag {
    pub fn original(self) -> Option<Rect> {
        match self {
            Self::New(_) => None,
            Self::Reselect(_, rect) | Self::Move(_, rect) | Self::Resize(_, rect, _) => Some(rect),
        }
    }

    pub fn update(self, [u, v]: Pos, size: Pos) -> Rect {
        match self {
            Self::New([x, y]) | Self::Reselect([x, y], _) => {
                fit([x.min(u), y.min(v), u.abs_diff(x), v.abs_diff(y)], size)
            }
            Self::Move([x, y], rect) => {
                translate(rect, u as i64 - x as i64, v as i64 - y as i64, size)
            }
            Self::Resize(handle, rect, [x, y]) => handle.resize(
                rect,
                [i64::from(u) - i64::from(x), i64::from(v) - i64::from(y)],
                size,
            ),
        }
    }
}

impl Handle {
    fn resize(self, [x, y, w, h]: Rect, [dx, dy]: [i64; 2], size: Pos) -> Rect {
        use Handle::*;
        // The hit target extends beyond the painted grip. Move the original
        // edge by exactly the pointer displacement and keep at least one pixel.
        let edge = |start: u32, delta: i64, min: u32, max: u32| {
            (i64::from(start) + delta).clamp(i64::from(min), i64::from(max)) as u32
        };
        let (left, right) = match self {
            TopLeft | Left | BottomLeft => (edge(x, dx, 0, x + w - 1), x + w),
            TopRight | Right | BottomRight => (x, edge(x + w, dx, x + 1, size[0])),
            Top | Bottom => (x, x + w),
        };
        let (top, bottom) = match self {
            TopLeft | Top | TopRight => (edge(y, dy, 0, y + h - 1), y + h),
            BottomLeft | Bottom | BottomRight => (y, edge(y + h, dy, y + 1, size[1])),
            Left | Right => (y, y + h),
        };
        fit([left, top, right - left, bottom - top], size)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_edges_are_valid_but_empty_or_partial_reads_are_rejected() {
        let size = [80, 60];
        assert!(fits_inside([0, 0, 80, 60], size));
        assert!(fits_inside([79, 59, 1, 1], size));
        assert!(fits_inside([0, 0, 1, 1], [1, 1]));
        for rect in [
            [0, 0, 0, 1],
            [0, 0, 1, 0],
            [80, 59, 1, 1],
            [79, 60, 1, 1],
            [79, 59, 2, 1],
            [79, 59, 1, 2],
        ] {
            assert!(!fits_inside(rect, size));
        }
        assert!(!fits_inside([0, 0, 1, 1], [0, 0]));
    }

    #[test]
    fn overflowing_edges_never_wrap_into_the_image() {
        let max = u32::MAX;
        assert!(fits_inside([max - 1, max - 1, 1, 1], [max, max]));
        for rect in [
            [max, 0, 1, 1],
            [0, max, 1, 1],
            [1, 0, max, 1],
            [0, 1, 1, max],
        ] {
            assert!(!fits_inside(rect, [max, max]));
        }
    }

    #[test]
    fn reverse_and_edges() {
        let size = [80, 60];
        assert_eq!(Drag::New(size).update([0, 0], size), [0, 0, 80, 60]);
        assert_eq!(Drag::New(size).update(size, size), [79, 59, 1, 1]);
        assert_eq!(Drag::New([71, 22]).update([7, 40], size), [7, 22, 64, 18]);
        assert!(!contains([0, 0, 80, 60], [80, 3]));
    }

    #[test]
    fn move_and_resize_stay_in_bounds() {
        let original = [20, 30, 200, 40];
        assert_eq!(translate(original, -99, 500, [400, 200]), [0, 160, 200, 40]);
        for (handle, pos) in handles(original) {
            assert_eq!(hit_handle(original, pos, 0), Some(handle));
            let movement = Drag::Resize(handle, original, pos);
            let press = [pos[0] + 4, pos[1] - 3];
            let offset = Drag::Resize(handle, original, press);
            assert_eq!(offset.update(press, [400, 200]), original);
            assert_eq!(
                offset.update([press[0] + 4, press[1] + 3], [400, 200]),
                movement.update([pos[0] + 4, pos[1] + 3], [400, 200])
            );
            assert_eq!(movement.update(pos, [400, 200]), original);
            for p in [[0, 0], [400, 200], [67, 80]] {
                let [x, y, w, h] = movement.update(p, [400, 200]);
                assert!(w > 0 && h > 0 && x + w <= 400 && y + h <= 200);
            }
        }
    }
}
