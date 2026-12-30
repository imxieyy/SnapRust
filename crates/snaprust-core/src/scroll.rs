//! Append overlapping captures of one viewport as its contents move upwards.
//! All distances are in source pixels. Never rescale or blend screenshot text.
use image::RgbaImage;
use std::{
    collections::HashMap,
    hash::{DefaultHasher, Hasher},
};

const MAX_SIDE: u32 = 16_000;
const MAX_BYTES: usize = 64 * 1024 * 1024;
const MIN_ANCHORS: usize = 6;
const SAMPLE_COLUMNS: usize = 128;

// A hover highlight can cover one short band of the visible document.
fn repaint_span(height: usize) -> usize {
    height / 6
}

/// Check the pixel dimensions before requesting a capture or allocating output.
pub fn supported_size(width: u32, height: u32) -> bool {
    (64..=MAX_SIDE).contains(&width)
        && (96..=MAX_SIDE).contains(&height)
        && width as usize * height as usize <= MAX_BYTES / 4
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Progress {
    /// Number of new pixel rows, excluding the overlap.
    Added(u32),
    Unchanged,
    /// Scroll back towards the last accepted frame, then try a smaller step.
    NoMatch,
    /// The next whole step exceeds the output budget. The last result is intact.
    Limit,
}

pub struct Stitcher {
    width: u32,
    pixels: Vec<u8>,
    previous: Rows,
}

impl Stitcher {
    pub fn new(first: RgbaImage) -> Result<Self, &'static str> {
        let (width, height) = first.dimensions();
        if !supported_size(width, height) {
            return Err(
                "长截图选区至少需要 64 × 96 像素，单边最多 16000 像素，图像不超过 64 MiB。",
            );
        }
        let previous = Rows::new(&first);
        let mut pixels = first.into_raw();
        // ImageBuffer permits extra bytes after its last row.
        pixels.truncate(width as usize * height as usize * 4);
        Ok(Self {
            width,
            pixels,
            previous,
        })
    }

    pub fn height(&self) -> u32 {
        (self.pixels.len() / (self.width as usize * 4)) as u32
    }

    /// Only a successful join replaces the reference frame. An unchanged,
    /// reversed or ambiguous step must not affect a subsequent retry.
    pub fn push(&mut self, next: RgbaImage) -> Progress {
        if next.width() != self.width || next.height() as usize != self.previous.keys.len() {
            return Progress::NoMatch;
        }
        let rows = Rows::new(&next);
        if rows.keys == self.previous.keys
            || (0..rows.keys.len()).all(|y| self.previous.matches(y, &rows, y))
        {
            return Progress::Unchanged;
        }
        let stride = self.width as usize * 4;
        let exact_overlap =
            |height: usize| self.pixels.ends_with(&next.as_raw()[..height * stride]);
        let Some(join) = self.previous.align(&rows, exact_overlap) else {
            // A hover effect can repaint a row without scrolling. Keep the
            // last accepted pixels and let the next wheel event try again.
            if self.previous.local_repaint(&rows) {
                return Progress::Unchanged;
            }
            return Progress::NoMatch;
        };
        let height = self.height() + join.shift;
        if !supported_size(self.width, height) {
            return Progress::Limit;
        }
        let bytes = height as usize * stride;
        if bytes > self.pixels.capacity() {
            // Geometric growth avoids copying the whole document at each step.
            let capacity = (self.pixels.capacity() * 2).clamp(bytes, MAX_BYTES);
            if self
                .pixels
                .try_reserve_exact(capacity - self.pixels.len())
                .is_err()
            {
                return Progress::Limit;
            }
        }

        // End the old image at an aligned content row. The new suffix replaces
        // the old fixed footer and never reintroduces the fixed header.
        let tail = &next.as_raw()[join.seam * stride..rows.keys.len() * stride];
        self.pixels.truncate(bytes - tail.len());
        self.pixels.extend_from_slice(tail);
        self.previous = rows;
        Progress::Added(join.shift)
    }

    pub fn finish(self) -> RgbaImage {
        RgbaImage::from_raw(self.width, self.height(), self.pixels)
            .expect("the stitcher only appends complete RGBA rows")
    }
}

struct Join {
    shift: u32,
    /// First row taken from the new frame.
    seam: usize,
}

// Exact keys preserve fine detail such as similar adjacent gradient rows.
// Rounded keys let text edges vote even when no ink row is byte-identical.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Key {
    Exact(u64),
    Rounded(u64),
}

fn fingerprint(samples: &[u8]) -> [Key; 2] {
    let mut exact = DefaultHasher::new();
    exact.write(samples);
    let mut rounded = [0; SAMPLE_COLUMNS * 4];
    for (out, &value) in rounded.iter_mut().zip(samples) {
        *out = value.saturating_add(8) >> 4;
    }
    let mut coarse = DefaultHasher::new();
    coarse.write(&rounded[..samples.len()]);
    [Key::Exact(exact.finish()), Key::Rounded(coarse.finish())]
}

// Keep only a bounded sample of each row, not a second full-size frame.
struct Rows {
    keys: Vec<[Key; 2]>,
    samples: Vec<u8>,
    /// First and last occurrence. A repeated row can expose an ambiguous
    /// alignment, but it cannot establish a safe seam on its own.
    positions: HashMap<Key, (usize, usize)>,
}

impl Rows {
    fn new(frame: &RgbaImage) -> Self {
        let width = frame.width() as usize;
        let height = frame.height() as usize;
        // Ignore narrow side gutters during matching only. Overlay scrollbars
        // can move independently of the page on either edge.
        let margin = (width / 10).min(40);
        let span = width - 2 * margin;
        let columns = span.min(SAMPLE_COLUMNS);
        let offsets = (0..columns)
            .map(|x| 4 * (margin + (2 * x + 1) * span / (2 * columns)))
            .collect::<Vec<_>>();
        let mut samples = Vec::with_capacity(columns * 4 * height);
        let mut keys = Vec::with_capacity(height);
        let mut positions = HashMap::with_capacity(2 * height);
        for (y, row) in frame
            .as_raw()
            .chunks_exact(width * 4)
            .take(height)
            .enumerate()
        {
            let start = samples.len();
            for &x in &offsets {
                samples.extend_from_slice(&row[x..x + 4]);
            }
            let row_keys = fingerprint(&samples[start..]);
            keys.push(row_keys);
            for key in row_keys {
                positions
                    .entry(key)
                    .and_modify(|entry: &mut (usize, usize)| entry.1 = y)
                    .or_insert((y, y));
            }
        }
        Self {
            keys,
            samples,
            positions,
        }
    }

    fn matches(&self, y: usize, next: &Self, other_y: usize) -> bool {
        if self.keys[y][0] == next.keys[other_y][0] {
            return true;
        }
        // ScreenCaptureKit can dither even flat backgrounds differently at
        // each screen position. Bound individual errors, total noise and the
        // signed mean per channel so a shifted gradient still fails.
        let bytes = self.samples.len() / self.keys.len();
        let old = &self.samples[y * bytes..(y + 1) * bytes];
        let new = &next.samples[other_y * bytes..(other_y + 1) * bytes];
        let mut drift = [0i32; 4];
        let mut noise = 0;
        for (i, (&a, &b)) in old.iter().zip(new).enumerate() {
            let difference = a.abs_diff(b);
            if difference > 6 {
                return false;
            }
            noise += difference as usize;
            drift[i % 4] += i32::from(a) - i32::from(b);
        }
        noise <= bytes && drift.iter().all(|d| d.unsigned_abs() as usize <= bytes / 8)
    }

    fn local_repaint(&self, next: &Self) -> bool {
        let mut first = None;
        for y in 0..self.keys.len() {
            if self.matches(y, next, y) {
                continue;
            }
            if y - *first.get_or_insert(y) >= repaint_span(self.keys.len()) {
                return false;
            }
            // A strip of content that actually moved is not a hover redraw.
            if let Some(&(start, end)) = self.positions.get(&next.keys[y][0])
                && start == end
            {
                return false;
            }
        }
        true
    }

    fn unique_shift(&self, next: &Self) -> Option<usize> {
        // A row at new y came from old y + shift. Vote for the extreme
        // offsets of repeated rows too, so a periodic page that wraps in
        // both directions doesn't masquerade as a unique forward scroll.
        let mut votes = HashMap::<i32, usize>::new();
        for (key, &(start, end)) in &next.positions {
            let Some(&(old_start, old_end)) = self.positions.get(key) else {
                continue;
            };
            let low = old_start as i32 - end as i32;
            let high = old_end as i32 - start as i32;
            *votes.entry(low).or_default() += 1;
            if high != low {
                *votes.entry(high).or_default() += 1;
            }
        }
        // Even a short reverse overlap can expose a false forward match.
        // Only enforce the minimum join length after ruling out ambiguity.
        votes.retain(|&shift, n| shift != 0 && *n >= MIN_ANCHORS);
        // Bound work on pathological repetitive textures.
        if votes.len() > 16 {
            return None;
        }
        let mut candidates = votes.into_keys().filter(|&shift| {
            if shift > 0 {
                self.agrees(next, shift as usize)
            } else {
                next.agrees(self, (-shift) as usize)
            }
        });
        let shift = usize::try_from(candidates.next()?).ok()?;
        candidates.next().is_none().then_some(shift)
    }

    fn align(&self, next: &Self, exact_overlap: impl FnOnce(usize) -> bool) -> Option<Join> {
        let d = self.unique_shift(next)?;
        let h = self.keys.len();
        let min_overlap = (h / 5).max(24);
        // Require unique anchors spread across the overlap. A moving caret
        // or small floating card cannot establish a document scroll.
        let mut first = None;
        let mut last = 0;
        let mut anchors = 0;
        for y in 0..h - d {
            if next.keys[y].iter().any(|key| {
                next.positions[key] == (y, y) && self.positions.get(key) == Some(&(y + d, y + d))
            }) && self.matches(y + d, next, y)
            {
                first.get_or_insert(y);
                last = y;
                anchors += 1;
            }
        }
        if anchors < MIN_ANCHORS {
            return None;
        }
        let span = last + 1 - first?;
        let overlap = h - d;
        // On a short text selection, blank lines can take up most of an
        // otherwise exact overlap. Verify every pixel before using it.
        if span < min_overlap {
            if overlap < h.div_ceil(10).max(24)
                || anchors < 2 * MIN_ANCHORS
                || span * 3 < overlap
                || !exact_overlap(overlap)
                || self.has_stationary_content(next)
            {
                return None;
            }
            return Some(Join {
                shift: d as u32,
                seam: overlap,
            });
        }
        Some(Join {
            shift: d as u32,
            seam: last + 1,
        })
    }

    // Ignore repeated blank rows, but reject a moving banner over a page
    // whose distinctive rows are still in their original positions.
    fn has_stationary_content(&self, next: &Self) -> bool {
        next.keys
            .iter()
            .enumerate()
            .filter(|&(y, keys)| self.positions.get(&keys[0]) == Some(&(y, y)))
            .nth(MIN_ANCHORS - 1)
            .is_some()
    }

    fn agrees(&self, next: &Self, d: usize) -> bool {
        let overlap = self.keys.len() - d;
        let mut matched = 0;
        let mut missed = 0;
        let mut moving_rows = overlap..0;
        let mut first_miss = None;
        let mut matches_since_miss = 0;
        let mut localized = true;
        for y in 0..overlap {
            // Static header/footer rows cannot vote against the moving page.
            if self.matches(y, next, y) || self.matches(y + d, next, y + d) {
                continue;
            }
            if !self.matches(y + d, next, y) {
                // In document coordinates the same hover band can appear
                // twice, once in each frame, separated by the scroll step.
                let (start, _) = *first_miss.get_or_insert((y, matched));
                let span = repaint_span(overlap);
                localized &= y < start + span || (start + d..start + d + span).contains(&y);
                matches_since_miss = 0;
                missed += 1;
            } else {
                moving_rows.start = moving_rows.start.min(y);
                moving_rows.end = y + 1;
                matches_since_miss += 1;
                matched += 1;
            }
        }
        if missed * 16 <= matched {
            return matched >= MIN_ANCHORS;
        }
        // A highlighted row can change during the first small scroll. Only
        // tolerate a short, localized repaint with moving content on both
        // sides agreeing on the same shift across at least half the overlap.
        // A small animated panel alone cannot justify this fallback.
        localized
            && moving_rows.len() >= overlap / 2
            && missed <= matched
            && first_miss.is_some_and(|(_, before)| before >= MIN_ANCHORS)
            && matches_since_miss >= MIN_ANCHORS
    }
}

#[cfg(test)]
mod tests;
