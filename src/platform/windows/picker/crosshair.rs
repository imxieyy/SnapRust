//! Display-local physical pixels on the picker mask. Save only covered pixels
//! so moving the pointer can restore both the dimmer and any label beneath it.
const CYAN: u32 = 0xff32d5ff;
const EDGE: u32 = 0xff112033;

#[derive(Default)]
pub(super) struct Crosshair {
    // Mask::new limits the bitmap to 64 million pixels; indices fit in u32.
    covered: Vec<(u32, u32)>,
}

impl Crosshair {
    pub(super) fn erase(&mut self, pixels: &mut [u32]) {
        for (index, color) in self.covered.drain(..).rev() {
            pixels[index as usize] = color;
        }
    }

    pub(super) fn draw(
        &mut self,
        pixels: &mut [u32],
        stride: usize,
        cursor: Option<[u32; 2]>,
        line: i32,
        radius: i32,
    ) {
        self.covered.clear();
        let Some([x, y]) = cursor else { return };
        let w = stride as i32;
        let h = (pixels.len() / stride) as i32;
        if x >= w as u32 || y >= h as u32 {
            return;
        }
        let (x, y) = (x as i32, y as i32);
        let mut paint = |col: i32, row: i32, color| {
            let index = (row * w + col) as usize;
            self.covered.push((index as u32, pixels[index]));
            pixels[index] = color;
        };
        let ink = -(line / 2)..(line + 1) / 2;
        for offset in ink.start - line..ink.end + line {
            let color = if ink.contains(&offset) { CYAN } else { EDGE };
            if (0..h).contains(&(y + offset)) {
                for col in 0..w {
                    if (col - x).abs() >= radius + 2 * line {
                        paint(col, y + offset, color);
                    }
                }
            }
            if (0..w).contains(&(x + offset)) {
                for row in 0..h {
                    if (row - y).abs() >= radius + 2 * line {
                        paint(x + offset, row, color);
                    }
                }
            }
        }
        // The cyan ring has a dark border on each side. Leave the central
        // seven logical points clear for the native cursor and target.
        let extent = radius + 3 * line;
        let ring = radius.pow(2)..extent.pow(2);
        let ink = (radius + line).pow(2)..(radius + 2 * line).pow(2);
        for row in (y - extent).max(0)..=(y + extent).min(h - 1) {
            for col in (x - extent).max(0)..=(x + extent).min(w - 1) {
                let distance = (col - x).pow(2) + (row - y).pow(2);
                if ring.contains(&distance) {
                    paint(col, row, if ink.contains(&distance) { CYAN } else { EDGE });
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_span_the_mask_and_restore_the_underlying_artwork() {
        let original: Vec<u32> = (0..80 * 60).collect();
        let mut mask = original.clone();
        let mut guide = Crosshair::default();
        for (line, radius) in [(1, 7), (2, 14)] {
            guide.draw(&mut mask, 80, Some([35, 29]), line, radius);
            for index in [35, 59 * 80 + 35, 29 * 80, 29 * 80 + 79] {
                assert_eq!(mask[index], CYAN);
            }
            assert_eq!(mask[36], EDGE);
            let center = 29 * 80 + 35;
            let edge = center + radius as usize;
            assert_eq!(mask[edge + line as usize], CYAN);
            assert_eq!(&mask[center..edge], &original[center..edge]);
            guide.erase(&mut mask);
            assert_eq!(mask, original);
        }
    }

    #[test]
    fn guide_clips_at_edges_and_never_wraps_onto_another_row() {
        let mut mask = [0; 30 * 40];
        let mut guide = Crosshair::default();
        guide.draw(&mut mask, 30, Some([30, 40]), 1, 7);
        assert_eq!(mask, [0; 30 * 40]);
        guide.draw(&mut mask, 30, Some([29, 39]), 1, 7);
        assert_eq!(mask[29], CYAN);
        assert_eq!(mask[39 * 30], CYAN);
        assert_eq!(mask[30], 0);
        guide.erase(&mut mask);
        guide.draw(&mut mask, 30, Some([0, 0]), 1, 7);
        assert_eq!(mask[29], CYAN);
        assert_eq!(mask[39 * 30], CYAN);
        assert_eq!(mask[39 * 30 - 1], 0);
        guide.erase(&mut mask);
        assert_eq!(mask, [0; 30 * 40]);
    }
}
