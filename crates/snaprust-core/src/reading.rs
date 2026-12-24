//! Turn a text drag into left-to-right strips in source pixels. Detection
//! supplies only geometry, so selection never depends on recognized strings.
use crate::{paint::Rect, selection::Pos};
use std::cmp::Reverse;

#[derive(Clone, Copy)]
struct Bounds {
    left: u32,
    top: u32,
    right: u32,
    bottom: u32,
}

impl Bounds {
    fn clipped([x, y, w, h]: Rect, [u, v, a, b]: Rect) -> Option<Self> {
        let bounds = Self {
            left: x.max(u),
            top: y.max(v),
            right: x.saturating_add(w).min(u.saturating_add(a)),
            bottom: y.saturating_add(h).min(v.saturating_add(b)),
        };
        (bounds.left < bounds.right && bounds.top < bounds.bottom).then_some(bounds)
    }

    fn height(self) -> u32 {
        self.bottom - self.top
    }

    fn center_y(self) -> u32 {
        self.top + self.height() / 2
    }

    fn width(self) -> u32 {
        self.right - self.left
    }

    fn rect(self) -> Rect {
        [self.left, self.top, self.width(), self.height()]
    }
}

struct Line {
    row_top: u32,
    // The lowest edge of this row and all preceding rows. Both keys stay
    // sorted even if adjacent rows overlap or contain multiple columns.
    max_bottom: u32,
    bounds: Bounds,
    parts: Box<[Bounds]>,
}

impl Line {
    // Estimate one glyph from the whole line. Vision may detect only the
    // lower half of a character, or report a second box inside the glyph.
    fn is_glyph(&self, part: Bounds) -> bool {
        let height = self.bounds.height();
        part.width() <= height.saturating_add(height / 3)
    }

    fn hit(&self, x: u32) -> Option<Rect> {
        let hits = self.parts.iter().filter(|p| (p.left..p.right).contains(&x));
        let part = hits
            .clone()
            .filter(|&&p| self.is_glyph(p))
            .max_by_key(|p| p.width())
            .or_else(|| hits.min_by_key(|p| p.width()))?;
        Some([
            part.left,
            self.bounds.top,
            part.width(),
            self.bounds.height(),
        ])
    }

    fn selected(&self, start: u32, end: u32) -> Option<Rect> {
        if start <= self.bounds.left && end >= self.bounds.right {
            return Some(self.bounds.rect());
        }
        let (mut first, mut last) = (self.bounds.right, self.bounds.left);
        for part in &self.parts {
            let left = part.left.max(start);
            let right = part.right.min(end);
            if left >= right {
                continue;
            }
            // Snap glyph-sized detections to whole characters. A detector
            // may also return a whole word or line, which must stay sliceable.
            let glyph = self.is_glyph(*part);
            first = first.min(if glyph { part.left } else { left });
            last = last.max(if glyph { part.right } else { right });
        }
        (first < last).then(|| [first, self.bounds.top, last - first, self.bounds.height()])
    }
}

fn lines(parts: &mut [Bounds]) -> Vec<Line> {
    // A containing character must lead a nested fragment at the same top.
    parts.sort_unstable_by_key(|p| (p.top, Reverse(p.bottom), p.left, p.right));
    let mut remaining = parts;
    let mut lines = Vec::new();
    let mut max_bottom = 0;
    while let Some(&first) = remaining.first() {
        // Compare to a fixed center so a chain of slightly skewed boxes
        // cannot gradually pull the next row into this one.
        let count = remaining
            .iter()
            .take_while(|p| {
                p.center_y().abs_diff(first.center_y()) <= p.height().max(first.height()) / 2
            })
            .count();
        let (row, rest) = remaining.split_at_mut(count);
        remaining = rest;
        row.sort_unstable_by_key(|p| p.left);
        let row_top = first.top;
        max_bottom = row
            .iter()
            .fold(max_bottom, |bottom, p| bottom.max(p.bottom));
        let mut start = 0;
        let mut bounds = row[0];
        for (i, &part) in row.iter().enumerate().skip(1) {
            // Treat a gap over two text heights as a possible column break.
            let gap = part.left.saturating_sub(bounds.right);
            if gap > bounds.height().max(part.height()).saturating_mul(2) {
                lines.push(Line {
                    row_top,
                    max_bottom,
                    bounds,
                    parts: row[start..i].into(),
                });
                start = i;
                bounds = part;
            } else {
                bounds.right = bounds.right.max(part.right);
                bounds.top = bounds.top.min(part.top);
                bounds.bottom = bounds.bottom.max(part.bottom);
            }
        }
        lines.push(Line {
            row_top,
            max_bottom,
            bounds,
            parts: row[start..].into(),
        });
    }
    lines
}

/// Build once per detection result. Dragging searches just the touched rows.
pub struct Layout {
    center: Pos,
    lines: Vec<Line>,
}

impl Layout {
    pub fn new(crop: Rect, fragments: &[Rect]) -> Self {
        let [x, y, w, h] = crop;
        let mut parts: Vec<_> = fragments
            .iter()
            .filter_map(|&r| Bounds::clipped(crop, r))
            .collect();
        Self {
            center: [x.saturating_add(w / 2), y.saturating_add(h / 2)],
            lines: lines(&mut parts),
        }
    }

    /// Pick a central line wide enough for a measured drag of at least four em.
    pub fn first_line(&self) -> Option<Rect> {
        let [x, y] = self.center;
        self.lines
            .iter()
            .map(|line| line.bounds)
            .filter(|b| u64::from(b.width()) >= 4 * u64::from(b.height()))
            .min_by_key(|b| {
                let dx = (b.left + b.width() / 2).abs_diff(x);
                let dy = b.center_y().abs_diff(y);
                (u64::from(dx) + u64::from(dy), Reverse(b.width()))
            })
            .map(Bounds::rect)
    }

    pub fn select(&self, anchor: Pos, end: Pos) -> Vec<Rect> {
        let mut highlights = Vec::new();
        self.select_into(anchor, end, &mut highlights);
        highlights
    }

    /// Replace the highlights for this drag, reusing the previous buffer
    /// even when the pointer moves through empty space.
    pub fn select_into(&self, anchor: Pos, end: Pos, highlights: &mut Vec<Rect>) {
        highlights.clear();
        let (from, to) = if anchor[1] <= end[1] {
            (anchor, end)
        } else {
            (end, anchor)
        };
        let first_index = self.lines.partition_point(|l| l.max_bottom <= from[1]);
        let past_last = self.lines.partition_point(|l| l.row_top <= to[1]);
        let rows = self.lines[first_index..past_last]
            .iter()
            .filter(|l| l.bounds.bottom > from[1] && l.bounds.top <= to[1]);
        if anchor[0].abs_diff(end[0]) <= 2 && anchor[1].abs_diff(end[1]) <= 2 {
            let [x, y] = anchor;
            let hit = rows
                .filter(|line| (line.bounds.top..line.bounds.bottom).contains(&y))
                .find_map(|line| line.hit(x));
            highlights.extend(hit);
            return;
        }

        let (Some(first), Some(last)) = (rows.clone().next(), rows.clone().next_back()) else {
            return;
        };
        let (mut start, mut stop) = (from[0], to[0]);
        if first.row_top == last.row_top && start > stop {
            std::mem::swap(&mut start, &mut stop);
        }

        // Infer a column from the lines crossed by the drag. Include short
        // intervening lines in it, but never jump a gutter to fill a missing row.
        let (left, right) = rows
            .clone()
            .map(|l| l.bounds)
            .filter(|b| b.right > start.min(stop) && b.left <= start.max(stop))
            .fold((u32::MAX, 0), |(left, right), b| {
                (left.min(b.left), right.max(b.right))
            });
        let selected = rows
            .filter(|l| l.bounds.right > left && l.bounds.left < right)
            .filter_map(|l| {
                let lo = if l.row_top == first.row_top { start } else { 0 };
                let hi = if l.row_top == last.row_top {
                    stop
                } else {
                    u32::MAX
                };
                l.selected(lo, hi)
            });
        highlights.extend(selected);
    }
}

// Vision sometimes misses isolated short words (especially two large CJK
// characters). For a horizontal drag, follow the local ink up and down to
// the first blank rows. Do not widen the user's selection or scan the page.
pub fn missed_line(
    pixel: impl Fn(u32, u32) -> [u8; 4],
    [x, y, w, h]: Rect,
    start: Pos,
    end: Pos,
) -> Option<Rect> {
    let left = start[0].min(end[0]).max(x);
    let right = start[0].max(end[0]).min(x + w);
    if right <= left + 3 || start[1].abs_diff(end[1]) > 16 {
        return None;
    }
    let center = start[1].midpoint(end[1]).clamp(y, y + h - 1);
    let has_ink = |row: u32| {
        let bg = pixel(left, row);
        (left + 1..right)
            .step_by(((right - left) / 256).max(1) as usize)
            .any(|col| {
                let px = pixel(col, row);
                (0..3).any(|channel| px[channel].abs_diff(bg[channel]) > 32)
            })
    };
    let mut top = center;
    let mut bottom = center;
    let mut hit = false;
    for row in (center.saturating_sub(56).max(y)..=center).rev() {
        if has_ink(row) {
            top = row;
            hit = true;
        } else if top - row > 3 {
            break;
        }
    }
    for row in center..(center + 56).min(y + h) {
        if has_ink(row) {
            bottom = row;
            hit = true;
        } else if row - bottom > 3 {
            break;
        }
    }
    hit.then_some([left, top, right - left, bottom - top + 1])
}

#[cfg(test)]
mod tests {
    use super::*;

    const CROP: Rect = [100, 50, 480, 250];

    #[test]
    fn repeated_drags_reuse_capacity_and_clear_stale_highlights() {
        let boxes = [[110, 70, 180, 20], [110, 110, 160, 20]];
        let layout = Layout::new(CROP, &boxes);
        let both = [[120, 70, 170, 20], [110, 110, 110, 20]];
        let mut highlights = Vec::with_capacity(both.len());
        let buffer = highlights.as_ptr();
        let capacity = highlights.capacity();
        for (anchor, end, expected) in [
            ([120, 80], [220, 120], &both[..]),
            ([120, 140], [220, 140], &[]),
            ([220, 120], [120, 80], &both[..]),
            ([400, 80], [400, 80], &[]),
            ([120, 80], [120, 80], &boxes[..1]),
            ([380, 80], [430, 120], &[]),
        ] {
            layout.select_into(anchor, end, &mut highlights);
            assert_eq!(highlights, expected);
            assert_eq!(highlights.as_ptr(), buffer);
            assert_eq!(highlights.capacity(), capacity);
        }
    }

    #[test]
    fn measurement_uses_a_long_line_close_to_the_crop_center() {
        let boxes = [[101, 57, 135, 15], [320, 155, 28, 20], [295, 185, 82, 20]];
        let layout = Layout::new(CROP, &boxes);
        assert_eq!(layout.first_line(), Some(boxes[2]));
        assert_eq!(Layout::new(CROP, &boxes[1..2]).first_line(), None);
        assert_eq!(Layout::new(CROP, &[]).first_line(), None);
        assert_eq!(layout.select([100, 60], [200, 62]), [[101, 57, 99, 15]]);
        assert_eq!(layout.select([300, 195], [365, 195]), [[300, 185, 65, 20]]);
    }

    #[test]
    fn click_picks_the_hit_fragment_only() {
        let boxes = [[110, 70, 182, 20], [120, 72, 17, 17], [290, 100, 62, 17]];
        let layout = Layout::new(CROP, &boxes);
        assert_eq!(layout.select([122, 80], [123, 79]), [[120, 70, 17, 20]]);
        assert_eq!(layout.select([157, 81], [157, 81]), [boxes[0]]);
        assert!(layout.select([292, 80], [292, 80]).is_empty());
        assert!(
            Layout::new(CROP, &[])
                .select([104, 99], [193, 120])
                .is_empty()
        );
    }

    #[test]
    fn incomplete_and_nested_detections_preserve_whole_glyphs() {
        let boxes = [
            [110, 80, 18, 20],
            [130, 80, 18, 20],
            [150, 90, 18, 10],
            [170, 80, 18, 20],
            [190, 80, 18, 20],
            [210, 80, 18, 20],
            [214, 80, 6, 7],
        ];
        let layout = Layout::new(CROP, &boxes);
        assert_eq!(layout.select([152, 82], [152, 82]), [[150, 80, 18, 20]]);
        assert_eq!(layout.select([216, 83], [216, 83]), [[210, 80, 18, 20]]);
        assert_eq!(layout.select([153, 88], [216, 94]), [[150, 80, 78, 20]]);
    }

    #[test]
    fn dragging_below_one_column_never_picks_its_neighbor() {
        let boxes = [[100, 80, 110, 20], [340, 80, 165, 20], [340, 105, 80, 20]];
        let layout = Layout::new(CROP, &boxes);
        assert_eq!(layout.select([142, 92], [145, 114]), [[142, 80, 68, 20]]);
        assert!(layout.select([252, 92], [255, 114]).is_empty());
    }

    #[test]
    fn whole_line_detections_can_be_sliced_in_either_direction() {
        let boxes = [[112, 90, 220, 20]];
        let layout = Layout::new(CROP, &boxes);
        let expected = [[142, 90, 118, 20]];
        assert_eq!(layout.select([260, 91], [142, 102]), expected);
        assert_eq!(layout.select([142, 102], [260, 91]), expected);
        assert!(layout.select([160, 83], [202, 89]).is_empty());
    }

    #[test]
    fn snaps_staggered_glyphs_and_skips_empty_space() {
        let boxes = [[157, 93, 13, 18], [112, 90, 14, 18], [129, 91, 15, 20]];
        let layout = Layout::new(CROP, &boxes);
        assert_eq!(layout.select([117, 102], [135, 97]), [[112, 90, 32, 21]]);
        assert!(layout.select([146, 102], [154, 100]).is_empty());
    }

    #[test]
    fn multiline_reading_uses_only_the_dragged_column() {
        let boxes = [
            [100, 140, 100, 20],
            [346, 109, 170, 21],
            [100, 80, 120, 20],
            [348, 141, 130, 18],
            [100, 110, 180, 20],
            [347, 81, 120, 19],
        ];
        let layout = Layout::new(CROP, &boxes);
        let left = [[130, 80, 90, 20], [100, 110, 180, 20], [100, 140, 80, 20]];
        assert_eq!(layout.select([130, 89], [180, 152]), left);
        assert_eq!(layout.select([180, 152], [130, 89]), left);
        assert_eq!(
            layout.select([375, 90], [366, 151]),
            [[375, 81, 92, 19], [346, 109, 170, 21], [348, 141, 18, 18]]
        );
    }

    #[test]
    fn clips_source_pixels_and_discards_invalid_boxes() {
        let boxes = [
            [10, 40, 220, 25],
            [124, 93, 0, 20],
            [140, 280, u32::MAX, u32::MAX],
        ];
        let layout = Layout::new(CROP, &boxes);
        assert_eq!(
            layout.select([0, 0], [610, 302]),
            [[100, 50, 130, 15], [140, 280, 440, 20]]
        );
        assert!(
            Layout::new([0; 4], &boxes)
                .select([10, 90], [300, 250])
                .is_empty()
        );
    }
}
