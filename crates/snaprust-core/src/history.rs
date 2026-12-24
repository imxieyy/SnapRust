//! Optional session history. Store only images the user has finished
//! exporting. Existing pins own their own image and survive history cleanup.
use crate::Picture;
use std::collections::VecDeque;

pub const MAX_ENTRIES: usize = 8;
const MAX_BYTES: usize = 192 * 1024 * 1024;

#[derive(Default)]
pub struct History {
    enabled: bool,
    entries: VecDeque<Picture>,
}

impl History {
    pub fn toggle(&mut self) {
        self.enabled = !self.enabled;
        if !self.enabled {
            self.clear();
        }
    }

    pub fn clear(&mut self) {
        self.entries.clear();
    }

    pub fn remember(&mut self, image: Picture) {
        self.remember_with_budget(image, MAX_BYTES);
    }

    fn remember_with_budget(&mut self, image: Picture, budget: usize) {
        if !self.enabled || image.as_raw().len() > budget {
            return;
        }
        self.entries.push_front(image);
        self.entries.truncate(MAX_ENTRIES);
        let mut used: usize = self.entries.iter().map(|item| item.as_raw().len()).sum();
        while used > budget {
            let Some(oldest) = self.entries.pop_back() else {
                break;
            };
            used -= oldest.as_raw().len();
        }
    }

    pub fn list(&self) -> Vec<Picture> {
        self.entries.iter().cloned().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Rgba, RgbaImage};
    use std::sync::Arc;

    fn picture(red: u8) -> Picture {
        Arc::new(RgbaImage::from_pixel(3, 2, Rgba([red, 0, 0, 255])))
    }

    #[test]
    fn history_is_opt_in_and_disabling_forgets_everything() {
        let mut history = History::default();
        history.remember(picture(0));
        assert!(history.list().is_empty());
        history.toggle();
        for red in 1..=10 {
            history.remember(picture(red));
        }
        let list = history.list();
        assert_eq!(list.len(), 8);
        assert_eq!(list[0].get_pixel(0, 0)[0], 10);
        assert_eq!(list[7].get_pixel(0, 0)[0], 3);
        history.clear();
        assert!(history.list().is_empty());
        let item = picture(42);
        history.remember(item.clone());
        assert!(Arc::ptr_eq(&history.list()[0], &item));
        history.toggle();
        history.toggle();
        assert!(history.list().is_empty());
    }

    #[test]
    fn byte_limit_evicts_oldest_and_skips_an_oversized_item() {
        let mut history = History::default();
        history.toggle();
        for red in 1..=3 {
            history.remember_with_budget(picture(red), 48);
        }
        history.remember_with_budget(Arc::new(RgbaImage::new(4, 4)), 48);
        assert_eq!(history.list(), vec![picture(3), picture(2)]);
    }
}
