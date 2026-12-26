//! Layout uses signed desktop pixels. Only distances in the toolbar scale with DPI.
use super::Region;
use windows_sys::Win32::Foundation::RECT;

pub(super) const WIDTH: i32 = 324;
pub(super) const HEIGHT: i32 = 44;

#[derive(Clone, Copy)]
pub(super) struct Layout {
    dpi: i32,
    pub x: i32,
    pub y: i32,
}

impl Layout {
    pub fn px(self, points: i32) -> i32 {
        (points * self.dpi + 48) / 96
    }

    pub fn new(region: Region) -> Option<Self> {
        let screen = region.monitor;
        let [sw, sh] = screen.size.map(|v| v as i32);
        let mut layout = Self {
            dpi: screen.dpi.clamp(96, 960) as i32,
            x: 0,
            y: 0,
        };
        let (bw, bh, gap) = (layout.px(WIDTH), layout.px(HEIGHT), layout.px(8));
        let (max_x, max_y) = (sw - bw - gap, sh - bh - gap);
        if max_x < gap || max_y < gap {
            return None;
        }
        let [left, top, width, height] = region.crop.map(|v| v as i32);
        let (right, bottom) = (left + width, top + height);
        let x = (right - bw).clamp(gap, max_x);
        let y = top.clamp(gap, max_y);
        // Prefer a completely separate strip. A full-screen selection uses
        // display affinity instead, verified again before every frame.
        let (x, y) = if bottom <= max_y - gap {
            (x, bottom + gap)
        } else if top >= bh + 2 * gap {
            (x, top - bh - gap)
        } else if right <= max_x - gap {
            (right + gap, y)
        } else if left >= bw + 2 * gap {
            (left - bw - gap, y)
        } else {
            (max_x, gap)
        };
        layout.x = screen.origin[0].checked_add(x)?;
        layout.y = screen.origin[1].checked_add(y)?;
        Some(layout)
    }
}

pub(super) fn outside(rect: RECT, region: Region) -> bool {
    let [x, y] = region.origin;
    let [_, _, w, h] = region.crop;
    rect.right <= x || rect.bottom <= y || rect.left >= x + w as i32 || rect.top >= y + h as i32
}

// Draw only in unused desktop pixels. Omit a side flush with the display
// boundary instead of extending into the selection or another monitor.
pub(super) fn edges(region: Region) -> [[i32; 4]; 4] {
    let [x, y] = region.origin;
    let [left, top, w, h] = region.crop.map(|v| v as i32);
    let [sw, sh] = region.monitor.size.map(|v| v as i32);
    let line = (region.monitor.dpi / 48).clamp(1, 8) as i32;
    let above = line.min(top);
    let before = line.min(left);
    [
        [x, y - above, w, above],
        [x, y + h, w, line.min(sh - top - h)],
        [x - before, y, before, h],
        [x + w, y, line.min(sw - left - w), h],
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::windows::Monitor;

    fn placement(crop: [u32; 4]) -> (Region, RECT) {
        let monitor = Monitor {
            id: 1,
            origin: [-1920, -1080],
            size: [1920, 1080],
            dpi: 144,
        };
        let region = Region::new(monitor, crop, crop.map(|v| f64::from(v) / 1.5)).unwrap();
        let bar = Layout::new(region).unwrap();
        let rect = RECT {
            left: bar.x,
            top: bar.y,
            right: bar.x + bar.px(WIDTH),
            bottom: bar.y + bar.px(HEIGHT),
        };
        assert!(rect.left >= -1920 && rect.top >= -1080 && rect.right <= 0 && rect.bottom <= 0);
        (region, rect)
    }

    #[test]
    fn outlines_are_clipped_to_real_space_outside_the_capture() {
        let (region, _) = placement([1, 2, 1916, 1078]);
        assert_eq!(
            edges(region),
            [
                [-1919, -1080, 1916, 2],
                [-1919, 0, 1916, 0],
                [-1920, -1078, 1, 1078],
                [-3, -1078, 3, 1078],
            ]
        );
        let (full, _) = placement([0, 0, 1920, 1080]);
        assert!(edges(full).iter().all(|[_, _, w, h]| *w == 0 || *h == 0));
    }

    #[test]
    fn prefer_free_space_on_each_side_and_require_exclusion_for_fullscreen() {
        for crop in [
            [0, 0, 1920, 920],
            [0, 160, 1920, 920],
            [0, 0, 900, 1080],
            [1020, 0, 900, 1080],
        ] {
            let (region, rect) = placement(crop);
            assert!(outside(rect, region));
        }
        let (region, rect) = placement([0, 0, 1920, 1080]);
        assert!(!outside(rect, region));
    }
}
