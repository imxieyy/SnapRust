//! The native settings windows use rows. Keep their indices separate from
//! shortcut slots and resolve each move against the latest saved order.
use super::{Edit, Order, selection};
use crate::ui::editor::bindings;

#[derive(Clone, Copy)]
pub(crate) enum Toolbar {
    Selection,
    #[cfg(target_os = "macos")]
    Launcher,
}

#[derive(Clone, Copy)]
pub(crate) enum Move {
    Up,
    Down,
    First,
    Last,
    Reset,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct ToolbarRow {
    pub(crate) label: &'static str,
    // Index in the editor or global shortcut table, independent of position.
    // Cancel and Settings have no editable binding.
    pub(crate) shortcut: Option<usize>,
}

impl Toolbar {
    fn order(self) -> Order {
        match self {
            Self::Selection => Order::selection(),
            #[cfg(target_os = "macos")]
            Self::Launcher => crate::ui::home::launcher_order(),
        }
    }

    fn rows(self, order: &Order) -> Vec<ToolbarRow> {
        match self {
            Self::Selection => order
                .buttons(selection::BUTTONS)
                .into_iter()
                .map(|button| ToolbarRow {
                    label: button.label,
                    shortcut: bindings::index(button.action),
                })
                .collect(),
            #[cfg(target_os = "macos")]
            Self::Launcher => crate::ui::home::toolbar_items(order),
        }
    }

    pub(crate) fn items(self) -> Vec<ToolbarRow> {
        self.rows(&self.order())
    }

    pub(crate) fn apply(
        self,
        index: usize,
        edit: Move,
        expected_key: Option<usize>,
    ) -> Result<usize, &'static str> {
        let mut order = self.order();
        // A second window may have just moved the selected tool. Each bar
        // has a single fixed command, so None is also a unique identity.
        if self
            .rows(&order)
            .get(index)
            .is_none_or(|row| row.shortcut != expected_key)
        {
            return Err("工具栏顺序已变化，列表已刷新。请重新选择要移动的工具。");
        }
        order.move_row(index, edit)
    }
}

impl Order {
    fn move_row(&mut self, index: usize, edit: Move) -> Result<usize, &'static str> {
        let Some(&icon) = self.icons.get(index) else {
            return Err("请先选择要移动的工具。");
        };
        let edit = match edit {
            Move::Up => Edit::Left,
            Move::Down => Edit::Right,
            Move::First => Edit::Place(self.icons[0]),
            Move::Last => Edit::Place(self.icons[self.icons.len() - 1]),
            Move::Reset => Edit::Reset,
        };
        self.select(icon);
        self.edit_loaded(edit);
        if self.unsaved() {
            return Err("无法保存工具栏顺序，请检查配置目录的写入权限后重试。");
        }
        self.index(icon).ok_or("请重新选择工具。")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn moving_and_resetting_keep_the_same_command_and_key_slot() {
        let toolbar = Toolbar::Selection;
        let mut order = toolbar.order();
        let original = toolbar.rows(&order);
        let mut slots: Vec<_> = original.iter().map(|row| row.shortcut).collect();
        slots.sort_unstable();
        slots.dedup();
        assert_eq!(slots.len(), original.len());
        assert_eq!(slots.first(), Some(&None));
        let text = original
            .iter()
            .position(|row| row.label == "文字标注")
            .unwrap();
        assert_eq!(
            bindings::default_binding(original[text].shortcut.unwrap()),
            "t"
        );
        let last = original.len() - 1;
        let mut index = text;
        for (edit, target) in [
            (Move::First, 0),
            (Move::Up, 0),
            (Move::Down, 1),
            (Move::Last, last),
            (Move::Up, last - 1),
            (Move::Reset, text),
        ] {
            index = order.move_row(index, edit).unwrap();
            assert_eq!(index, target);
            assert_eq!(toolbar.rows(&order)[index], original[text]);
        }
        assert_eq!(toolbar.rows(&order), original);
        assert!(toolbar.apply(text, Move::Down, None).is_err());
        assert!(toolbar.apply(usize::MAX, Move::Up, None).is_err());
    }
}
