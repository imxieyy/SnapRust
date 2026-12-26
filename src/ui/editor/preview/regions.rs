//! Plan non-overlapping texture rectangles in original image pixels. Each
//! patch includes the underlying photo, so overlapping patches are unsafe.
use super::{Layout, Rect};

// Bound the number of GPUI images and the work per mark on dense documents.
const MAX_PATCHES: usize = 32;

#[derive(Debug, PartialEq, Eq)]
pub(super) struct Region {
    pub bounds: Rect,
    pub indices: Vec<usize>,
}

fn overlaps([x, y, w, h]: Rect, [u, v, a, b]: Rect) -> bool {
    x < u + a && u < x + w && y < v + b && v < y + h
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

pub(super) fn plan(crop: Rect, areas: &[Option<Rect>], layout: Layout) -> Vec<Region> {
    if areas.iter().all(Option::is_none) {
        return Vec::new();
    }
    if layout == Layout::Full {
        return vec![Region {
            bounds: crop,
            indices: (0..areas.len()).collect(),
        }];
    }

    let mut boxes = Vec::new();
    let mut split = layout == Layout::Split;
    for mut area in areas.iter().flatten().copied() {
        // An enlarged bounding box can cover a third mark even if the
        // original two marks never touch it. Restart after every merge.
        while let Some(i) = boxes.iter().position(|&b| !split || overlaps(b, area)) {
            area = union(area, boxes.swap_remove(i));
        }
        if boxes.len() == MAX_PATCHES {
            split = false;
            area = boxes.drain(..).fold(area, union);
        }
        boxes.push(area);
    }
    // Assign marks in paint order, including those underneath a mosaic.
    boxes
        .into_iter()
        .map(|bounds| {
            let indices = areas
                .iter()
                .enumerate()
                .filter_map(|(i, area)| {
                    area.is_some_and(|rect| overlaps(bounds, rect)).then_some(i)
                })
                .collect();
            Region { bounds, indices }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expansion_merges_the_interior_and_preserves_paint_order() {
        let areas = [
            Some([20, 20, 4, 4]),
            Some([0, 0, 30, 5]),
            None,
            Some([0, 0, 5, 30]),
        ];
        let regions = plan([0, 0, 90, 90], &areas, Layout::Split);
        assert_eq!(
            regions,
            [Region {
                bounds: [0, 0, 30, 30],
                indices: vec![0, 1, 3]
            }]
        );
    }

    #[test]
    fn dense_documents_bound_texture_count_without_losing_any_mark() {
        let areas: Vec<_> = (0..100).map(|x| Some([x * 2, 0, 1, 2])).collect();
        let regions = plan([0, 0, 200, 10], &areas, Layout::Split);
        assert_eq!(regions.len(), 1);
        assert_eq!(regions[0].bounds, [0, 0, 199, 2]);
        assert_eq!(regions[0].indices.len(), 100);
    }
}
