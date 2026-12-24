//! A frozen screenshot belongs to one editor. Retain only its last successful
//! text recognition result, never the image, QR payloads or redaction boxes.

use crate::paint::Rect;

const MAX_TEXT_BYTES: usize = 64 * 1024;

#[derive(Default)]
pub struct OcrCache {
    last: Option<(Rect, Box<str>)>,
}

impl OcrCache {
    /// The caller must clear this cache before changing the crop or annotations,
    /// including undo, redo and automatic redaction. A crop alone cannot
    /// distinguish two versions of the same pixels.
    pub fn get(&self, crop: Rect) -> Option<&str> {
        let (saved_crop, text) = self.last.as_ref()?;
        (*saved_crop == crop).then_some(text.as_ref())
    }

    pub fn remember(&mut self, crop: Rect, text: &str) {
        // Never truncate text or let a rejected result expose the previous one.
        self.last = (text.len() <= MAX_TEXT_BYTES && !text.trim().is_empty())
            .then(|| (crop, Box::from(text)));
    }

    pub fn clear(&mut self) {
        self.last = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CROP: Rect = [10, 20, 200, 80];

    #[test]
    fn preserves_text_only_for_the_exact_crop_in_its_own_session() {
        let mut cache = OcrCache::default();
        let text = " 票据\nSnapRust  ";
        cache.remember(CROP, text);
        assert_eq!(cache.get(CROP), Some(text));
        for axis in 0..4 {
            let mut changed = CROP;
            changed[axis] += 1;
            assert_eq!(cache.get(changed), None);
        }
        assert_eq!(OcrCache::default().get(CROP), None);
    }

    #[test]
    fn replacement_and_invalidation_discard_previous_results() {
        let mut cache = OcrCache::default();
        let other = [10, 22, 200, 80];
        cache.remember(CROP, "before");
        cache.remember(other, "after");
        assert_eq!(cache.get(CROP), None);
        assert_eq!(cache.get(other), Some("after"));
        cache.clear();
        assert_eq!(cache.get(other), None);
    }

    #[test]
    fn enforces_utf8_byte_limit_without_truncation_or_stale_fallback() {
        let mut cache = OcrCache::default();
        let exact = "字".repeat(MAX_TEXT_BYTES / 3) + "a";
        assert_eq!(exact.len(), MAX_TEXT_BYTES);
        cache.remember(CROP, &exact);
        assert_eq!(cache.get(CROP), Some(exact.as_str()));
        cache.remember(CROP, &(exact + "b"));
        assert_eq!(cache.get(CROP), None);
        cache.remember(CROP, "old");
        cache.remember(CROP, "\t \n");
        assert_eq!(cache.get(CROP), None);
    }
}
