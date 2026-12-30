//! Display-local physical pixels on the picker mask. Save only covered pixels
//! so moving the pointer can restore both the dimmer and any label beneath it.
const GRAY: u32 = 0xff777777;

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
    ) {
        self.covered.clear();
        let Some([x, y]) = cursor else { return };
        let w = stride as i32;
        let h = (pixels.len() / stride) as i32;
        if x >= w as u32 || y >= h as u32 {
            return;
        }
        let (x, y) = (x as i32, y as i32);
        let mut paint = |col: i32, row: i32| {
            let index = (row * w + col) as usize;
            self.covered.push((index as u32, pixels[index]));
            pixels[index] = GRAY;
        };
        for offset in -(line / 2)..(line + 1) / 2 {
            if (0..h).contains(&(y + offset)) {
                for col in 0..w {
                    paint(col, y + offset);
                }
            }
            if (0..w).contains(&(x + offset)) {
                for row in 0..h {
                    paint(x + offset, row);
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
        for line in [1, 2] {
            guide.draw(&mut mask, 80, Some([35, 29]), line);
            for y in 0..60 {
                assert_eq!(mask[y * 80 + 35], GRAY);
            }
            assert_eq!(&mask[29 * 80..30 * 80], &[GRAY; 80]);
            guide.erase(&mut mask);
            assert_eq!(mask, original);
        }
    }

    #[test]
    fn single_gray_stroke_has_no_outline_or_center_decoration() {
        let mut guide = Crosshair::default();
        for (background, line) in [(0xffffffff, 1), (0xff000000, 1), (0xff334455, 2)] {
            let mut mask = [background; 31 * 31];
            guide.draw(&mut mask, 31, Some([15, 15]), line);
            let stroke = if line == 1 { 15..=15 } else { 14..=15 };
            for (index, &pixel) in mask.iter().enumerate() {
                let covered = stroke.contains(&(index % 31)) || stroke.contains(&(index / 31));
                assert_eq!(pixel, if covered { 0xff777777 } else { background });
            }
            guide.erase(&mut mask);
            assert_eq!(mask, [background; 31 * 31]);
        }
    }

    #[test]
    fn guide_clips_at_edges_and_never_wraps_onto_another_row() {
        let mut mask = [0; 30 * 40];
        let mut guide = Crosshair::default();
        guide.draw(&mut mask, 30, Some([30, 40]), 1);
        assert_eq!(mask, [0; 30 * 40]);
        guide.draw(&mut mask, 30, Some([29, 39]), 3);
        assert_eq!(mask[29], GRAY);
        assert_eq!(mask[39 * 30], GRAY);
        assert_eq!(mask[30], 0);
        guide.erase(&mut mask);
        guide.draw(&mut mask, 30, Some([0, 0]), 3);
        assert_eq!(mask[29], GRAY);
        assert_eq!(mask[39 * 30], GRAY);
        assert_eq!(mask[39 * 30 - 1], 0);
        guide.erase(&mut mask);
        assert_eq!(mask, [0; 30 * 40]);
    }
}
