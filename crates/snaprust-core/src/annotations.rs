//! Store marks in painting order. History holds the inverse of each user
//! operation, so edits never duplicate unrelated strokes or reorder layers.
mod geometry;

pub use geometry::{Grip, MarkDrag, bounds, grips, hit, hit_grip, translate};

use crate::paint::Mark;

#[derive(Default)]
pub struct Annotations {
    marks: Vec<Mark>,
    undo: Vec<Change>,
    redo: Vec<Change>,
}

enum Change {
    Insert(usize, Vec<Mark>),
    Remove(usize, usize),
    Replace(usize, Mark),
}

impl Change {
    fn apply(self, marks: &mut Vec<Mark>) -> Self {
        match self {
            Self::Insert(index, group) => {
                let count = group.len();
                marks.splice(index..index, group);
                Self::Remove(index, count)
            }
            Self::Remove(index, count) => {
                Self::Insert(index, marks.drain(index..index + count).collect())
            }
            Self::Replace(index, mark) => {
                Self::Replace(index, std::mem::replace(&mut marks[index], mark))
            }
        }
    }
}

impl Annotations {
    pub fn marks(&self) -> &[Mark] {
        &self.marks
    }

    /// Change from display coordinates to the frozen image's local pixels.
    /// Include inverse edits, even marks that are currently deleted or undone.
    pub fn rebase(&mut self, [left, top]: [u32; 2]) {
        if left == 0 && top == 0 {
            return;
        }
        let shift = |mark: &mut Mark| {
            for [x, y] in &mut mark.points {
                *x -= left as f32;
                *y -= top as f32;
            }
        };
        self.marks.iter_mut().for_each(shift);
        for change in self.undo.iter_mut().chain(&mut self.redo) {
            match change {
                Change::Insert(_, marks) => marks.iter_mut().for_each(shift),
                Change::Replace(_, mark) => shift(mark),
                Change::Remove(..) => {}
            }
        }
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    fn record(&mut self, change: Change) {
        self.redo.clear();
        self.undo.push(change);
    }

    pub fn commit(&mut self, marks: Vec<Mark>) {
        if marks.is_empty() {
            return;
        }
        self.record(Change::Remove(self.marks.len(), marks.len()));
        self.marks.extend(marks);
    }

    pub fn replace(&mut self, index: usize, mark: Mark) -> bool {
        if self.marks.get(index).is_none_or(|old| old == &mark) {
            return false;
        }
        let inverse = Change::Replace(index, mark).apply(&mut self.marks);
        self.record(inverse);
        true
    }

    pub fn remove(&mut self, index: usize) -> bool {
        if index >= self.marks.len() {
            return false;
        }
        let inverse = Change::Remove(index, 1).apply(&mut self.marks);
        self.record(inverse);
        true
    }

    pub fn undo(&mut self) {
        if let Some(change) = self.undo.pop() {
            self.redo.push(change.apply(&mut self.marks));
        }
    }

    pub fn redo(&mut self) {
        if let Some(change) = self.redo.pop() {
            self.undo.push(change.apply(&mut self.marks));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::paint::Tool;

    fn mark(x: f32) -> Mark {
        Mark {
            tool: Tool::Cover,
            points: vec![[x, 0.], [x + 2., 4.]],
            color: [0; 3],
            width: 1.,
            text: String::new(),
        }
    }

    #[test]
    fn grouped_marks_undo_together_and_keep_paint_order() {
        let mut annotations = Annotations::default();
        annotations.commit(vec![mark(1.)]);
        annotations.commit(vec![mark(2.), mark(3.)]);
        annotations.undo();
        assert_eq!(annotations.marks().len(), 1);
        annotations.undo();
        assert!(!annotations.can_undo());
        annotations.redo();
        annotations.redo();
        let order: Vec<_> = annotations
            .marks()
            .iter()
            .map(|mark| mark.points[0][0])
            .collect();
        assert_eq!(order, [1., 2., 3.]);
    }

    #[test]
    fn changing_origin_preserves_hidden_marks_and_both_history_stacks() {
        let mut annotations = Annotations::default();
        annotations.commit(vec![mark(14.), mark(28.)]);
        annotations.replace(0, mark(15.));
        annotations.remove(1);
        annotations.commit(vec![mark(8.)]);
        annotations.undo();
        annotations.rebase([10, 6]);
        assert_eq!(annotations.marks()[0].points[0], [5., -6.]);
        annotations.redo();
        assert_eq!(annotations.marks()[1].points[0], [-2., -6.]);
        annotations.undo();
        annotations.undo();
        annotations.undo();
        assert_eq!(annotations.marks()[0].points[0], [4., -6.]);
        assert_eq!(annotations.marks()[1].points[0], [18., -6.]);
    }

    #[test]
    fn only_new_work_invalidates_redo() {
        let mut annotations = Annotations::default();
        annotations.commit(vec![mark(1.)]);
        annotations.undo();
        annotations.commit(vec![]);
        assert!(annotations.can_redo());
        annotations.commit(vec![mark(2.)]);
        annotations.redo();
        assert!(!annotations.can_redo());
        assert_eq!(annotations.marks().len(), 1);
    }

    #[test]
    fn edits_preserve_grouping_and_stacking_through_undo_and_redo() {
        let mut annotations = Annotations::default();
        annotations.commit(vec![mark(1.), mark(2.)]);
        annotations.commit(vec![mark(3.)]);
        assert!(annotations.replace(1, mark(4.)));
        assert!(annotations.remove(0));
        assert_eq!(annotations.marks(), &[mark(4.), mark(3.)]);
        annotations.undo();
        assert_eq!(annotations.marks(), &[mark(1.), mark(4.), mark(3.)]);
        annotations.undo();
        assert_eq!(annotations.marks(), &[mark(1.), mark(2.), mark(3.)]);
        assert!(!annotations.replace(0, mark(1.)));
        assert!(!annotations.replace(3, mark(4.)));
        assert!(!annotations.remove(3));
        assert!(annotations.can_redo());
        annotations.undo();
        annotations.undo();
        assert!(annotations.marks().is_empty());
        for _ in 0..4 {
            annotations.redo();
        }
        assert_eq!(annotations.marks(), &[mark(4.), mark(3.)]);
    }
}
