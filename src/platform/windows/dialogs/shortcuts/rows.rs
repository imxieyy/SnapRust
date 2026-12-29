//! The global table follows the launcher; editor groups come from the
//! shared bindings table. The reference page has no editable slots.
use super::{EDITOR, REFERENCE, TOOLBAR, settings};
use crate::{
    platform::{keys, windows::Global},
    ui::{
        editor::bindings,
        toolbar::{Toolbar, ToolbarRow},
    },
};
use windows_sys::Win32::{Foundation::HWND, UI::Controls::IsDlgButtonChecked};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Page {
    Toolbar,
    Global,
    Editor,
    Reference,
}

pub(super) struct Entry {
    pub(super) text: String,
    // A row can move. The binding slot must stay attached to the tool.
    pub(super) slot: Option<usize>,
}

const SECTIONS: &[(&str, &[usize])] = &[
    (
        "截图入口",
        &[Global::Select as usize, Global::Full as usize],
    ),
    (
        "快速处理",
        &[
            Global::Pin as usize,
            Global::Copy as usize,
            Global::Save as usize,
            Global::Ocr as usize,
            Global::Scroll as usize,
            Global::AnnotateText as usize,
            Global::Qr as usize,
            Global::Color as usize,
        ],
    ),
    ("贴图管理", &[Global::TogglePins as usize]),
];

const REFERENCE_ROWS: &[&str] = &[
    "框选与调整\t选择当前屏幕或整张图\tCtrl+A",
    "框选与调整\t移动 1 / 10 像素\t方向键 / Shift+方向键",
    "框选与调整\t复制选区 / 取消\t回车 / Esc",
    "工具栏排序\t选择图标 / 移动位置\t右键 / 左右方向键",
    "工具栏排序\t结束排序\t回车 / Esc",
    "标注编辑\t删除标注 / 取消选中\tDelete / Esc",
    "标注编辑\t修改已有文字\t双击文字",
    "文字标注\t确认文字 / 换行\t回车 / Shift+回车",
    "文字标注\t取消当前段落\tEsc",
    "OCR 选字\t复制选中文字\tCtrl+C",
    "OCR 选字\t识别整个选区\tCtrl+A",
    "OCR 选字\t返回编辑\tEsc",
    "截图编辑\t重做 / 关闭编辑器\tCtrl+Y / Ctrl+W",
    "长截图\t控制条完成 / 取消\t回车 / Esc",
    "长截图\t切换全览与细节\t空格",
    "贴图\t缩放 / 调整透明度\t滚轮 / Ctrl+滚轮",
    "贴图\t还原显示\t双击 / Ctrl+0",
    "贴图\t关闭当前贴图\tEsc",
];

impl Page {
    pub(super) fn current(hwnd: HWND) -> Self {
        // SAFETY: Called by the dialog thread while the tab buttons exist.
        unsafe {
            if IsDlgButtonChecked(hwnd, TOOLBAR) != 0 {
                Self::Toolbar
            } else if IsDlgButtonChecked(hwnd, EDITOR) != 0 {
                Self::Editor
            } else if IsDlgButtonChecked(hwnd, REFERENCE) != 0 {
                Self::Reference
            } else {
                Self::Global
            }
        }
    }

    pub(super) fn headings(self) -> [&'static str; 4] {
        match self {
            Self::Toolbar => ["位置", "工具", "当前快捷键", "默认键"],
            Self::Global => ["分组", "功能", "当前快捷键", "推荐键"],
            Self::Editor => ["分组", "功能", "当前快捷键", "默认键"],
            Self::Reference => ["场景", "操作", "按键或手势", ""],
        }
    }

    fn rows(self) -> impl Iterator<Item = (&'static str, usize)> {
        let (groups, offset) = match self {
            Self::Global => (SECTIONS, 0),
            Self::Editor => (bindings::sections(), settings::GLOBAL_COUNT),
            Self::Toolbar | Self::Reference => (&[][..], 0),
        };
        groups.iter().flat_map(move |&(name, indices)| {
            indices.iter().map(move |&index| (name, index + offset))
        })
    }

    pub(super) fn slots(self) -> impl Iterator<Item = usize> {
        self.rows().map(|(_, slot)| slot)
    }

    // A manually edited preference can shadow an existing global key.
    // Preserve the ability to clear it even though it is not dispatched.
    pub(super) fn shadowed(self, slot: usize, current: &str) -> bool {
        matches!(self, Self::Editor | Self::Toolbar)
            && current.is_empty()
            && !bindings::binding(slot - settings::GLOBAL_COUNT).is_empty()
    }

    fn editable(self, group: &str, title: &str, slot: usize) -> Entry {
        let value = keys::display(&settings::current(slot));
        let current = if self.shadowed(slot, &value) {
            "冲突已停用".to_owned()
        } else if value.is_empty() {
            "未设置".to_owned()
        } else if self == Self::Global && !settings::available(slot) {
            format!("{value}（不可用）")
        } else {
            value
        };
        let suggested = if self == Self::Global {
            settings::recommended(slot)
        } else {
            settings::default_chord(slot)
        };
        Entry {
            text: format!("{group}\t{title}\t{current}\t{}", keys::display(suggested)),
            slot: Some(slot),
        }
    }

    pub(super) fn entries(self) -> Vec<Entry> {
        match self {
            Self::Toolbar => Toolbar::Selection
                .items()
                .into_iter()
                .enumerate()
                .map(|(row, ToolbarRow { label, shortcut })| {
                    let position = (row + 1).to_string();
                    match shortcut {
                        Some(key) => self.editable(&position, label, settings::GLOBAL_COUNT + key),
                        None => Entry {
                            text: format!("{position}\t{label}\tEsc\t固定"),
                            slot: None,
                        },
                    }
                })
                .collect(),
            Self::Global | Self::Editor => self
                .rows()
                .map(|(group, slot)| self.editable(group, settings::title(slot), slot))
                .collect(),
            Self::Reference => REFERENCE_ROWS
                .iter()
                .map(|line| Entry {
                    text: (*line).to_owned(),
                    slot: None,
                })
                .collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn groups_preserve_every_slot_and_keep_reference_read_only() {
        let mut slots: Vec<_> = Page::Global.slots().chain(Page::Editor.slots()).collect();
        assert_eq!(Page::Global.slots().count(), settings::GLOBAL_COUNT);
        assert_eq!(Page::Global.slots().nth(5), Some(Global::Ocr as usize));
        assert_eq!(Page::Global.slots().nth(6), Some(Global::Scroll as usize));
        assert_eq!(Page::Global.slots().nth(8), Some(Global::Qr as usize));
        assert_eq!(
            Page::Editor.slots().next(),
            Some(settings::GLOBAL_COUNT + 12)
        );
        slots.sort_unstable();
        assert_eq!(
            slots,
            (0..settings::GLOBAL_COUNT + bindings::COUNT).collect::<Vec<_>>()
        );
        for slot in slots {
            assert!(!settings::title(slot).is_empty());
            assert_eq!(settings::current(slot), settings::default_chord(slot));
        }
        assert!(Page::Reference.slots().next().is_none());
        assert!(
            Page::Reference
                .entries()
                .iter()
                .any(|line| line.text.contains("Ctrl+滚轮"))
        );
    }
}
