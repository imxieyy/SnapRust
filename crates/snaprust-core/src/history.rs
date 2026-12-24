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
    pub fn enabled(&self) -> bool {
        self.enabled
    }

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

    /// Borrow one entry in the same newest-first order as `list`.
    pub fn get(&self, index: usize) -> Option<&Picture> {
        self.entries.get(index)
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
    fn lookup_borrows_newest_first_and_pins_only_the_selected_image() {
        let mut history = History::default();
        let older = picture(10);
        let newer = picture(20);
        history.remember(older.clone());
        assert!(history.get(0).is_none());
        history.toggle();
        history.remember(older.clone());
        history.remember(newer.clone());
        assert!(Arc::ptr_eq(history.get(0).unwrap(), &newer));
        assert!(history.get(2).is_none());
        assert!(history.get(usize::MAX).is_none());

        let pin = history.get(1).cloned().unwrap();
        assert!(Arc::ptr_eq(&pin, &older));
        assert_eq!(Arc::strong_count(&older), 3);
        assert_eq!(Arc::strong_count(&newer), 2);
        history.clear();
        assert!(history.get(0).is_none());
        assert_eq!(Arc::strong_count(&newer), 1);
        assert!(Arc::ptr_eq(&pin, &older));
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
