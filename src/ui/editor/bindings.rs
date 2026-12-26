//! Editor-only shortcuts. The settings panel, keyboard dispatcher and tooltips
//! share one table. Only stable IDs, never row numbers, go into preferences.

use super::Action;
use crate::{
    events::RecognitionKind,
    paint::Tool,
    platform::{self, keys},
};
use gpui::Keystroke;
use std::cell::RefCell;

struct CommandKey {
    id: &'static str,
    title: &'static str,
    default: &'static str,
    action: Action,
}

impl CommandKey {
    const fn new(
        id: &'static str,
        title: &'static str,
        default: &'static str,
        action: Action,
    ) -> Self {
        Self {
            id,
            title,
            default,
            action,
        }
    }
}

const COMMANDS: &[CommandKey] = &[
    CommandKey::new("select", "移动选区", "v", Action::Tool(Tool::Select)),
    CommandKey::new("rectangle", "矩形", "r", Action::Tool(Tool::Rectangle)),
    CommandKey::new("ellipse", "椭圆", "e", Action::Tool(Tool::Ellipse)),
    CommandKey::new("arrow", "箭头", "a", Action::Tool(Tool::Arrow)),
    CommandKey::new("brush", "画笔", "b", Action::Tool(Tool::Brush)),
    CommandKey::new("annotate_text", "文字标注", "t", Action::Tool(Tool::Text)),
    CommandKey::new("mosaic", "马赛克", "m", Action::Tool(Tool::Mosaic)),
    CommandKey::new("cover", "实色遮盖", "x", Action::Tool(Tool::Cover)),
    CommandKey::new(
        "ocr",
        "OCR 识别文字",
        "o",
        Action::Recognize(RecognitionKind::Text),
    ),
    CommandKey::new(
        "qr",
        "读取二维码",
        "q",
        Action::Recognize(RecognitionKind::Qr),
    ),
    CommandKey::new("scroll", "长截图", "l", Action::Scroll),
    CommandKey::new("pick_color", "取色并复制", "i", Action::Pick),
    CommandKey::new("pin", "贴到桌面", "p", Action::Pin),
    CommandKey::new("save", "保存 PNG", keys::SAVE, Action::Save),
    CommandKey::new("copy", "复制图片", keys::COPY, Action::Copy),
    CommandKey::new("undo", "撤销", keys::UNDO, Action::Undo),
    CommandKey::new("redo", "重做", keys::REDO, Action::Redo),
];

pub(crate) const COUNT: usize = COMMANDS.len();

// Presentation order only. The wire format and native callbacks continue
// to use COMMANDS indices. Store preferences by command ID on both platforms.
pub(crate) fn sections() -> &'static [(&'static str, &'static [usize])] {
    &[
        ("常用操作", &[12, 14, 13, 8, 10]),
        ("标注工具", &[1, 2, 4, 5, 3, 6, 7]),
        ("选区与编辑", &[0, 11, 9, 15, 16]),
    ]
}

#[cfg(target_os = "macos")]
pub(crate) fn icon(index: usize) -> Option<crate::ui::Icon> {
    super::view::toolbar::icon_for_action(COMMANDS.get(index)?.action)
}

#[cfg(windows)]
pub(crate) fn ids() -> impl Iterator<Item = &'static str> {
    COMMANDS.iter().map(|command| command.id)
}

pub(crate) fn title(index: usize) -> &'static str {
    COMMANDS.get(index).map_or("", |command| command.title)
}

pub(crate) fn default_binding(index: usize) -> &'static str {
    COMMANDS.get(index).map_or("", |command| command.default)
}

// Empty strings explicitly disable a binding. A missing preference inherits
// the default only if no other command has already claimed that key.
struct Bindings {
    chords: [String; COUNT],
    inherited: [bool; COUNT],
}

impl Bindings {
    fn load(read: impl Fn(&str) -> Option<String>) -> Self {
        // Load overrides first. A new default (such as L for scrolling) must
        // never take a key the user previously assigned to a later command.
        let mut chords = std::array::from_fn(|_| String::new());
        let mut inherited = [false; COUNT];
        for (index, command) in COMMANDS.iter().enumerate() {
            if let Some(chord) = read(command.id).filter(|s| validate(s).is_ok()) {
                if !chords[..index].contains(&chord) {
                    chords[index] = chord;
                }
            } else {
                inherited[index] = true;
            }
        }
        let mut bindings = Self { chords, inherited };
        bindings.fill_available_defaults();
        bindings
    }

    // When a user releases an old override, a displaced default becomes
    // available immediately. Explicitly cleared shortcuts remain off.
    fn fill_available_defaults(&mut self) {
        for (index, command) in COMMANDS.iter().enumerate() {
            if self.inherited[index]
                && self.chords[index].is_empty()
                && !self.chords.iter().any(|s| s == command.default)
            {
                self.chords[index] = command.default.to_owned();
            }
        }
    }

    fn set(&mut self, index: usize, chord: &str, globals: &[String]) -> Result<(), String> {
        validate(chord)?;
        if !chord.is_empty() {
            if globals.iter().any(|other| other == chord) {
                return Err("该组合已用作全局快捷键，请更换。".into());
            }
            if let Some(other) = self.chords.iter().position(|other| other == chord)
                && other != index
            {
                return Err(format!(
                    "该组合已用于「{}」，请先修改或清除它。",
                    title(other)
                ));
            }
        }
        self.chords[index] = chord.to_owned();
        self.inherited[index] = chord == COMMANDS[index].default;
        self.fill_available_defaults();
        Ok(())
    }

    fn action(&self, chord: &str) -> Option<Action> {
        self.chords
            .iter()
            .position(|key| !key.is_empty() && key == chord)
            .map(|i| COMMANDS[i].action)
    }
}

fn use_preferences() -> bool {
    !cfg!(test)
        && !(cfg!(feature = "visual-test") && std::env::args().any(|arg| arg == "--render-samples"))
}

thread_local! {
    static BINDINGS: RefCell<Bindings> = RefCell::new(if use_preferences() {
        Bindings::load(|id| platform::SERVICES.preferences.as_ref().and_then(|p|(p.read)(id)))
    } else {
        Bindings::load(|_| None)
    });
}

pub(crate) fn binding(index: usize) -> String {
    BINDINGS.with_borrow(|bindings| bindings.chords.get(index).cloned().unwrap_or_default())
}

// A UI session uses the resident's live bindings, including explicit unbindings.
// It never modifies the preferences owned by the status item.
#[cfg(target_os = "macos")]
pub(crate) fn apply_snapshot(chords: [String; COUNT]) {
    if chords.iter().all(|chord| validate(chord).is_ok()) {
        BINDINGS.set(Bindings {
            chords,
            inherited: [false; COUNT],
        });
    }
}

#[cfg(windows)]
pub(crate) fn reload() {
    BINDINGS.set(Bindings::load(|id| {
        platform::SERVICES
            .preferences
            .as_ref()
            .and_then(|p| (p.read)(id))
    }));
}

pub(crate) fn set(index: usize, chord: &str) -> Result<(), String> {
    let command = COMMANDS.get(index).ok_or("找不到要修改的快捷键。")?;
    // Release the cache borrow before calling the platform.
    let preferences = platform::SERVICES
        .preferences
        .as_ref()
        .filter(|_| use_preferences());
    let globals = preferences
        .map(|p| (p.global_shortcuts)())
        .unwrap_or_default();
    BINDINGS.with_borrow_mut(|bindings| bindings.set(index, chord, &globals))?;
    if let Some(p) = preferences {
        (p.write)(command.id, (chord != command.default).then_some(chord));
    }
    Ok(())
}

pub(crate) fn reset() {
    BINDINGS.set(Bindings::load(|_| None));
    if use_preferences()
        && let Some(p) = &platform::SERVICES.preferences
    {
        for command in COMMANDS {
            (p.write)(command.id, None);
        }
    }
}

pub(crate) fn validate(chord: &str) -> Result<(), &'static str> {
    if chord.is_empty() {
        return Ok(());
    }
    #[cfg(windows)]
    if chord == "alt-f4" {
        return Err("Alt+F4 用于关闭窗口，请换一个。");
    }
    if matches!(chord, keys::CLOSE | keys::SELECT_ALL | keys::REDO_ALIAS) {
        return Err("该组合是编辑器保留的快捷键，请更换。");
    }
    let mut key = chord;
    for (prefix, _) in keys::MODIFIERS {
        key = key.strip_prefix(prefix).unwrap_or(key);
    }
    match key.as_bytes() {
        [b'a'..=b'z' | b'0'..=b'9'] | [b'f', b'1'..=b'9'] | [b'f', b'1', b'0'..=b'9'] => Ok(()),
        _ => Err("请使用字母、数字或 F1 到 F19，可搭配修饰键。"),
    }
}

pub(super) fn key_label(action: Action) -> Option<String> {
    let index = COMMANDS
        .iter()
        .position(|command| command.action == action)?;
    BINDINGS.with_borrow(|bindings| {
        let chord = &bindings.chords[index];
        (!chord.is_empty()).then(|| keys::display(chord))
    })
}

pub(super) fn lookup(stroke: &Keystroke) -> Option<Action> {
    let modifiers = stroke.modifiers;
    if modifiers.function {
        return None;
    }
    let mut key = stroke.key.as_str();
    let mut shift = modifiers.shift;
    // GPUI can report Shift+number as punctuation without a Shift flag.
    if key.len() == 1
        && let Some(index) = ")!@#$%^&*(".find(key)
    {
        key = &"0123456789"[index..index + 1];
        shift = true;
    }
    let active = [modifiers.control, modifiers.alt, shift, modifiers.platform];
    let mut chord = String::new();
    for ((prefix, _), pressed) in keys::MODIFIERS.into_iter().zip(active) {
        if pressed {
            chord.push_str(prefix);
        }
    }
    chord.push_str(key);
    BINDINGS.with_borrow(|bindings| bindings.action(&chord))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn definitions_and_defaults_are_unambiguous() {
        for (i, command) in COMMANDS.iter().enumerate() {
            assert!(!command.id.is_empty() && !title(i).is_empty());
            assert_eq!(binding(i), default_binding(i));
            validate(command.default).unwrap();
            for previous in &COMMANDS[..i] {
                assert_ne!(previous.id, command.id);
                assert_ne!(previous.action, command.action);
                if !command.default.is_empty() {
                    assert_ne!(previous.default, command.default);
                }
            }
        }
    }

    #[test]
    fn settings_cover_all_commands_once_in_toolbar_order() {
        let rows = sections()
            .iter()
            .flat_map(|(_, rows)| rows.iter().copied())
            .collect::<Vec<_>>();
        assert_eq!(rows.len(), COUNT);
        for i in 0..COUNT {
            assert!(rows.contains(&i));
        }
        assert_eq!(
            sections()[0]
                .1
                .iter()
                .map(|&i| COMMANDS[i].id)
                .collect::<Vec<_>>(),
            ["pin", "copy", "save", "ocr", "scroll"]
        );
        assert_eq!(
            sections()[1]
                .1
                .iter()
                .map(|&i| COMMANDS[i].id)
                .collect::<Vec<_>>(),
            [
                "rectangle",
                "ellipse",
                "brush",
                "annotate_text",
                "arrow",
                "mosaic",
                "cover"
            ]
        );
    }

    #[test]
    fn new_defaults_yield_to_custom_bindings_and_explicit_clears() {
        let custom = Bindings::load(|id| match id {
            "pin" => Some("l".into()),
            "copy" => Some("i".into()),
            _ => None,
        });
        assert_eq!(custom.action("l"), Some(Action::Pin));
        assert_eq!(custom.action("i"), Some(Action::Copy));
        let cleared = Bindings::load(|id| (id == "scroll").then(String::new));
        assert_eq!(cleared.action("l"), None);
        let fresh = Bindings::load(|_| None);
        assert_eq!(fresh.action("l"), Some(Action::Scroll));
        assert_eq!(fresh.action("i"), Some(Action::Pick));
    }

    #[test]
    fn releasing_a_taken_default_agrees_with_restarting() {
        let mut bindings = Bindings::load(|id| match id {
            "pin" => Some("l".into()),
            "save" => Some("i".into()),
            "pick_color" => Some(String::new()),
            _ => None,
        });
        let index = |id| COMMANDS.iter().position(|c| c.id == id).unwrap();
        bindings.set(index("pin"), "p", &[]).unwrap();
        bindings.set(index("save"), keys::SAVE, &[]).unwrap();
        assert_eq!(bindings.action("l"), Some(Action::Scroll));
        assert_eq!(bindings.action("i"), None);
        let reloaded = Bindings::load(|id| (id == "pick_color").then(String::new));
        assert_eq!(bindings.chords, reloaded.chords);
    }

    #[test]
    fn scroll_does_not_inherit_an_unrelated_shortcut_from_older_preferences() {
        let old = Bindings::load(|id| (id == "redact").then(|| "f4".into()));
        assert_eq!(old.action("f4"), None);
        let new = Bindings::load(|id| (id == "scroll").then(|| "f4".into()));
        assert_eq!(new.action("f4"), Some(Action::Scroll));
        assert_eq!(new.action("x"), Some(Action::Tool(Tool::Cover)));
    }

    #[test]
    fn reserved_and_malformed_chords_leave_the_old_key_untouched() {
        let old = binding(0);
        for key in [
            keys::CLOSE,
            keys::REDO_ALIAS,
            keys::SELECT_ALL,
            "enter",
            "escape",
            "right",
            "abc",
            "ctrl-ctrl-a",
            "cmd-alt-k",
            "alt-ctrl-k",
            "F1",
            "f0",
            "f01",
            "f20",
            "ctrl-",
        ] {
            assert!(set(0, key).is_err(), "{key}");
            assert_eq!(binding(0), old);
        }
        assert!(set(COUNT, "").is_err());
        assert_eq!(binding(COUNT), "");
    }

    #[test]
    fn conflicts_do_not_apply_partial_changes() {
        let mut map = Bindings::load(|_| None);
        let old = map.chords[0].clone();
        let error = map.set(0, "t", &[]).unwrap_err();
        assert!(error.contains("文字标注"));
        let error = map.set(0, "ctrl-1", &["ctrl-1".to_string()]).unwrap_err();
        assert!(error.contains("全局"));
        assert_eq!(map.chords[0], old);
    }

    #[test]
    fn load_keeps_swaps_cleared_keys_and_falls_back_for_invalid_preferences() {
        let map = Bindings::load(|id| match id {
            "select" => Some("t".into()),
            "annotate_text" => Some("v".into()),
            "pin" => Some(String::new()),
            "copy" => Some(keys::CLOSE.into()),
            _ => None,
        });
        assert_eq!(map.action("t"), Some(Action::Tool(Tool::Select)));
        assert_eq!(map.action("v"), Some(Action::Tool(Tool::Text)));
        assert_eq!(map.action("p"), None);
        assert_eq!(map.action(keys::COPY), Some(Action::Copy));
    }

    #[test]
    fn dispatch_and_labels_share_modifier_order_and_shifted_digits() {
        let action = COMMANDS[0].action;
        let (stored, parsed, label) = if cfg!(target_os = "macos") {
            (
                "ctrl-alt-shift-cmd-f19",
                "ctrl-alt-cmd-shift-f19",
                "⌃⌥⇧⌘F19",
            )
        } else {
            (
                "ctrl-alt-shift-win-f19",
                "ctrl-alt-win-shift-f19",
                "Ctrl+Alt+Shift+Win+F19",
            )
        };
        set(0, stored).unwrap();
        let key = Keystroke::parse(parsed).unwrap();
        assert_eq!(lookup(&key), Some(action));
        assert_eq!(key_label(action).as_deref(), Some(label));
        set(0, "shift-1").unwrap();
        assert_eq!(lookup(&Keystroke::parse("!").unwrap()), Some(action));
        assert_eq!(lookup(&Keystroke::parse("1").unwrap()), None);
        reset();
        assert_eq!(key_label(action).as_deref(), Some("V"));
    }
}
