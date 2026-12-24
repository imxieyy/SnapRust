//! Store marks in painting order. One user operation can add several
//! redaction boxes, all of which belong to one undo step.
use crate::paint::Mark;

#[derive(Default)]
pub struct Annotations {
    marks: Vec<Mark>,
    group_sizes: Vec<usize>,
    undone: Vec<Vec<Mark>>,
}

impl Annotations {
    pub fn marks(&self) -> &[Mark] {
        &self.marks
    }

    pub fn can_undo(&self) -> bool {
        !self.group_sizes.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.undone.is_empty()
    }

    pub fn commit(&mut self, marks: Vec<Mark>) {
        if marks.is_empty() {
            return;
        }
        self.undone.clear();
        self.group_sizes.push(marks.len());
        self.marks.extend(marks);
    }

    pub fn undo(&mut self) {
        if let Some(count) = self.group_sizes.pop() {
            let group = self.marks.split_off(self.marks.len() - count);
            self.undone.push(group);
        }
    }

    pub fn redo(&mut self) {
        if let Some(group) = self.undone.pop() {
            self.group_sizes.push(group.len());
            self.marks.extend(group);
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
    fn automatic_masks_undo_together_and_keep_paint_order() {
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
}
