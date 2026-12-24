//! Best-effort candidates for manual review. Keep word boundaries so a
//! match spanning several OCR fragments still covers every source pixel.
use super::Rect;
use regex::Regex;
use std::sync::LazyLock;

static PATTERN: LazyLock<Regex> = LazyLock::new(|| {
    // Match plausible phone numbers, identifiers and cards even if OCR
    // misread a check digit. Avoid storing the matched contents.
    Regex::new(concat!(
        r"[\w.%+-]+\s*[@＠]\s*[\w-]+(?:\s*[.．]\s*[\w-]+)+",
        r"|\d(?:[\s-]*\d){16}[\s-]*[Xx]",
        r"|\d(?:[\s-]*\d){12,18}",
        r"|(?:\+?86[\s-]*)?1[\s-]*[3-9](?:[\s-]*\d){9}",
        r"|0\d{2,3}[\s-]*\d{7,8}",
    ))
    .expect("valid privacy pattern")
});

pub(super) fn add_matches(words: &[(String, Rect)], size: (u32, u32), boxes: &mut Vec<Rect>) {
    let mut line = String::new();
    let mut spans = Vec::with_capacity(words.len());
    for (text, rect) in words {
        let start = line.len();
        line.push_str(text);
        spans.push((start..line.len(), *rect));
        line.push(' ');
    }
    for found in PATTERN.find_iter(&line) {
        let first = spans.partition_point(|(span, _)| span.end <= found.start());
        let mut joined = None;
        for (span, rect) in &spans[first..] {
            if span.start >= found.end() {
                break;
            }
            joined = Some(joined.map_or(*rect, |old| union(old, *rect)));
        }
        if let Some(rect) = joined {
            boxes.push(pad(rect, size, 0.12));
        }
    }
}

fn union([x, y, w, h]: Rect, [u, v, a, b]: Rect) -> Rect {
    let left = x.min(u);
    let top = y.min(v);
    [
        left,
        top,
        (x + w).max(u + a) - left,
        (y + h).max(v + b) - top,
    ]
}

pub(super) fn pad([x, y, w, h]: Rect, (width, height): (u32, u32), ratio: f32) -> Rect {
    let pad = ((h as f32 * ratio).ceil() as u32).max(2);
    let left = x.saturating_sub(pad);
    let top = y.saturating_sub(pad);
    [
        left,
        top,
        (x + w + pad).min(width) - left,
        (y + h + pad).min(height) - top,
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_identifiers_match_across_words_and_clip_padding() {
        let mut boxes = Vec::new();
        let words = [
            ("联系".into(), [1, 1, 8, 10]),
            ("138".into(), [12, 1, 7, 10]),
            ("0000-0000".into(), [22, 2, 22, 10]),
            ("test＠example".into(), [55, 3, 30, 10]),
            ("．com".into(), [86, 4, 14, 10]),
        ];
        add_matches(&words, (100, 15), &mut boxes);
        assert_eq!(boxes, [[10, 0, 36, 14], [53, 1, 47, 14]]);
        assert!(!PATTERN.is_match("共有 1234 条记录"));
        assert!(PATTERN.is_match("110101 19900101 000X"));
    }
}
