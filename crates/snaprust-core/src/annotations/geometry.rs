//! Object picking and direct manipulation in source pixels. The UI supplies
//! measured glyph bounds and converts its hit radius from logical points once.
use super::{Annotations, Change};
use crate::{
    paint::{Mark, Rect, Tool, arrow_dimensions},
    selection::Pos,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Grip {
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
    Start,
    End,
}

/// Control-point bounds, excluding stroke thickness. A single dot or an
/// axis-aligned arrow still needs a visible selection rectangle.
pub fn bounds(mark: &Mark, text_bounds: Option<Rect>) -> Option<Rect> {
    let &[x, y] = mark.points.first()?;
    if mark.tool == Tool::Text {
        return text_bounds.filter(|[_, _, w, h]| *w > 0 && *h > 0);
    }
    let (mut left, mut top, mut right, mut bottom) = (x, y, x, y);
    for &[u, v] in &mark.points[1..] {
        left = left.min(u);
        top = top.min(v);
        right = right.max(u);
        bottom = bottom.max(v);
    }
    let (x, y) = (left as u32, top as u32);
    Some([
        x,
        y,
        (right.ceil() as u32).saturating_sub(x).max(1),
        (bottom.ceil() as u32).saturating_sub(y).max(1),
    ])
}

pub fn grips(mark: &Mark) -> impl Iterator<Item = (Grip, Pos)> {
    use Grip::*;
    let mut result = [(Start, [0, 0]); 4];
    let mut count = 0;
    if let [first, .., last] = mark.points.as_slice() {
        let [x, y] = first.map(|v| v.round() as u32);
        let [u, v] = last.map(|v| v.round() as u32);
        match mark.tool {
            Tool::Arrow => {
                result[0] = (Start, [x, y]);
                result[1] = (End, [u, v]);
                count = 2;
            }
            Tool::Rectangle | Tool::Ellipse | Tool::Cover | Tool::Mosaic => {
                result = [
                    (TopLeft, [x.min(u), y.min(v)]),
                    (TopRight, [x.max(u), y.min(v)]),
                    (BottomLeft, [x.min(u), y.max(v)]),
                    (BottomRight, [x.max(u), y.max(v)]),
                ];
                count = 4;
            }
            _ => {}
        }
    }
    result.into_iter().take(count)
}

pub fn hit_grip(mark: &Mark, [x, y]: Pos, tolerance: u32) -> Option<Grip> {
    grips(mark)
        .map(|(grip, [u, v])| (grip, u.abs_diff(x).max(v.abs_diff(y))))
        .filter(|(_, distance)| *distance <= tolerance)
        .min_by_key(|(_, distance)| *distance)
        .map(|(grip, _)| grip)
}

/// Only painted edges of hollow shapes intercept clicks into their interior.
pub fn hit(mark: &Mark, pointer: Pos, tolerance: u32, text_bounds: Option<Rect>) -> bool {
    let Some(&first) = mark.points.first() else {
        return false;
    };
    let last = *mark.points.last().unwrap();
    let [x, y] = pointer.map(|n| n as f32);
    let pad = tolerance as f32;
    let width = mark.width.max(1.);
    let radius = pad + width * 0.5;
    let [a, b] = first;
    let [u, v] = last;
    let dx = (x - (a + u) * 0.5).abs();
    let dy = (y - (b + v) * 0.5).abs();
    let rx = (a - u).abs() * 0.5;
    let ry = (b - v).abs() * 0.5;
    match mark.tool {
        Tool::Select => false,
        Tool::Text => bounds(mark, text_bounds).is_some_and(|[l, t, w, h]| {
            (l as f32 - pad..=l as f32 + w as f32 + pad).contains(&x)
                && (t as f32 - pad..=t as f32 + h as f32 + pad).contains(&y)
        }),
        Tool::Cover | Tool::Mosaic => rx > 0. && ry > 0. && dx <= rx + pad && dy <= ry + pad,
        Tool::Rectangle => rx > 0. && ry > 0. && ((dx - rx).max(dy - ry)).abs() <= radius,
        Tool::Ellipse => {
            // The nearest and farthest corners of the pointer's tolerance
            // square must straddle the unit circle in normalized coordinates.
            let inside = |d: f32| ((dx + d).max(0.) / rx).powi(2) + ((dy + d).max(0.) / ry).powi(2);
            rx > 0. && ry > 0. && inside(-radius) <= 1. && inside(radius) >= 1.
        }
        Tool::Brush => {
            let close = |[u, v]: [f32; 2]| (x - u).powi(2) + (y - v).powi(2) <= radius * radius;
            close(first)
                || mark.points.windows(2).any(|line| {
                    let [a, b] = line[0];
                    let (du, dv) = (line[1][0] - a, line[1][1] - b);
                    let len2 = du * du + dv * dv;
                    if len2 == 0. {
                        return false;
                    }
                    let t = (((x - a) * du + (y - b) * dv) / len2).clamp(0., 1.);
                    close([a + du * t, b + dv * t])
                })
        }
        Tool::Arrow => {
            let (du, dv) = (u - a, v - b);
            let length = du.hypot(dv);
            if length < f32::EPSILON {
                return false;
            }
            let along = ((x - a) * du + (y - b) * dv) / length;
            let across = ((y - b) * du - (x - a) * dv).abs() / length;
            let [base, wing, half] = arrow_dimensions(length, width);
            let shaft = (-pad..=base + pad).contains(&along) && across <= half + pad;
            let head = (base - pad..=length + pad).contains(&along)
                && across <= wing * (length - along.max(base)).max(0.) / (length - base) + pad;
            shaft || head
        }
    }
}

fn movement_bounds(mark: &Mark, text_bounds: Option<Rect>) -> Option<Rect> {
    let mut rect = bounds(mark, text_bounds)?;
    if mark.tool == Tool::Text {
        // Leading whitespace is absent from the measured ink. Keep the
        // input anchor reachable when reopening the native text field.
        for (axis, value) in mark.points[0].into_iter().enumerate() {
            let gap = rect[axis].saturating_sub(value as u32);
            rect[axis] -= gap;
            rect[axis + 2] = rect[axis + 2].saturating_add(gap);
        }
    }
    Some(rect)
}

/// A previously cropped mark can already extend beyond the selection. Allow
/// motion back in without snapping it to another position on mouse-down.
fn offset([x, y, w, h]: Rect, delta: (i64, i64), crop: Rect) -> [f32; 2] {
    let [l, t, width, height] = crop;
    let clamp = |d: i64, min, size, start, span| {
        let low = i64::from(min) - i64::from(start);
        let high = low + i64::from(size) - i64::from(span);
        d.clamp(low.min(0), high.max(0)) as f32
    };
    [
        clamp(delta.0, l, width, x, w),
        clamp(delta.1, t, height, y, h),
    ]
}

pub fn translate(mark: &Mark, delta: (i64, i64), crop: Rect, text_bounds: Option<Rect>) -> Mark {
    let Some(rect) = movement_bounds(mark, text_bounds) else {
        return mark.clone();
    };
    let [dx, dy] = offset(rect, delta, crop);
    let mut moved = mark.clone();
    for [x, y] in &mut moved.points {
        *x += dx;
        *y += dy;
    }
    moved
}

/// One gesture owns a single original mark until finish or cancel. No other
/// history commands should run during the gesture. Each preview is computed
/// from mouse-down coordinates to avoid accumulating rounding or clamp error.
pub struct MarkDrag {
    index: usize,
    original: Mark,
    start: Pos,
    grip: Option<Grip>,
    original_bounds: Rect,
}

impl MarkDrag {
    pub fn new(
        annotations: &Annotations,
        index: usize,
        start: Pos,
        grip: Option<Grip>,
        text_bounds: Option<Rect>,
    ) -> Option<Self> {
        let mark = annotations.marks.get(index)?;
        let original_bounds = movement_bounds(mark, text_bounds)?;
        if let Some(target) = grip
            && !grips(mark).any(|(g, _)| g == target)
        {
            return None;
        }
        Some(Self {
            index,
            original: mark.clone(),
            start,
            grip,
            original_bounds,
        })
    }

    pub fn update(&self, annotations: &mut Annotations, pointer: Pos, crop: Rect) -> bool {
        let delta = (
            i64::from(pointer[0]) - i64::from(self.start[0]),
            i64::from(pointer[1]) - i64::from(self.start[1]),
        );
        let mark = &mut annotations.marks[self.index];
        if let Some(grip) = self.grip {
            let mut next = self.original.clone();
            resize(&mut next, grip, delta, crop);
            if *mark == next {
                return false;
            }
            *mark = next;
        } else {
            // Reuse the brush path allocation even for very long strokes.
            let [dx, dy] = offset(self.original_bounds, delta, crop);
            let [x, y] = self.original.points[0];
            if mark.points[0] == [x + dx, y + dy] {
                return false;
            }
            for (p, &[u, v]) in mark.points.iter_mut().zip(&self.original.points) {
                *p = [u + dx, v + dy];
            }
        }
        true
    }

    pub fn finish(self, annotations: &mut Annotations) -> bool {
        if annotations.marks[self.index] == self.original {
            return false;
        }
        annotations.record(Change::Replace(self.index, self.original));
        true
    }

    pub fn cancel(self, annotations: &mut Annotations) {
        annotations.marks[self.index] = self.original;
    }
}

fn resize(mark: &mut Mark, grip: Grip, (dx, dy): (i64, i64), crop: Rect) {
    use Grip::*;
    let [first, .., last] = mark.points.as_mut_slice() else {
        return;
    };
    let [x, y, w, h] = crop.map(|n| n as f32);
    let axis = |value: f32, delta: i64, low: f32, high: f32| {
        (value + delta as f32).clamp(low.min(value), high.max(value))
    };
    if matches!(grip, Start | End) {
        let (point, other) = if grip == Start {
            (first, last)
        } else {
            (last, first)
        };
        let next = [axis(point[0], dx, x, x + w), axis(point[1], dy, y, y + h)];
        if next == *other {
            // At the exact opposite endpoint, retain a one-pixel arrow
            // instead of disappearing or jumping back to its initial length.
            for i in 0..2 {
                point[i] = point[i].clamp(other[i] - 1., other[i] + 1.);
            }
        } else {
            *point = next;
        }
        return;
    }
    // Keep the original point order even when drawn right-to-left or
    // bottom-to-top. A click without displacement must never create a change.
    let mut adjust = |i: usize, low: bool, delta: i64, min: f32, max: f32| {
        let (a, b) = if (first[i] < last[i]) == low {
            (&mut first[i], last[i])
        } else {
            (&mut last[i], first[i])
        };
        *a = if low {
            axis(*a, delta, min, b - 1.)
        } else {
            axis(*a, delta, b + 1., max)
        };
    };
    adjust(0, matches!(grip, TopLeft | BottomLeft), dx, x, x + w);
    adjust(1, matches!(grip, TopLeft | TopRight), dy, y, y + h);
}

#[cfg(test)]
mod tests;
