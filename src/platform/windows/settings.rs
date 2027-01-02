//! Keep shortcut preferences local. The file contains stable command IDs
//! and short key chords only, never images, text or recent paths.
mod globals;
use super::{Global, hotkeys, tray};
use crate::{
    platform::{
        Preferences, keys,
        preferences::{self, directory},
    },
    ui::editor::bindings,
};
pub(super) use globals::{GLOBAL_COUNT, chords, fill_recommended, global};
use std::{
    cell::{Cell, RefCell},
    collections::BTreeMap,
    fmt::Write,
    path::Path,
};

pub(super) const SERVICE: Preferences = Preferences {
    read,
    write,
    global_shortcuts: || chords().into(),
};
type Map = BTreeMap<String, String>;
const CONFIG_LIMIT: u64 = 4096;
thread_local! {
    static UNAVAILABLE: Cell<u16> = const { Cell::new(0) };
    static VALUES: RefCell<Map> = RefCell::new(directory().as_deref().and_then(load).unwrap_or_default());
}

fn load(dir: &Path) -> Option<Map> {
    let text = preferences::read(&dir.join("shortcuts.txt"), CONFIG_LIMIT)?;
    let mut values = text
        .lines()
        .filter_map(|line| {
            let (id, key) = line.split_once('=')?;
            (id.len() <= 32
                && key.len() <= 32
                && id.bytes().all(|b| b.is_ascii_lowercase() || b == b'_')
                && key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-'))
            .then(|| (id.to_owned(), key.to_owned()))
        })
        .collect();
    globals::sanitize(&mut values);
    Some(values)
}

fn read(id: &str) -> Option<String> {
    VALUES.with_borrow(|v| v.get(id).cloned())
}

pub(super) const SNAPSHOT_LIMIT: usize = 1024;

// Send global keys, including registration status, followed by editor keys.
// An unavailable key stays configured so the user can retry it later.
pub(crate) fn snapshot() -> String {
    let globals = chords();
    let mut entries = Vec::with_capacity(GLOBAL_COUNT + bindings::COUNT);
    for (i, key) in globals.iter().enumerate() {
        let failed = !key.is_empty() && !available(i);
        entries.push(if failed {
            format!("!{key}")
        } else {
            key.clone()
        });
    }
    entries.extend((0..bindings::COUNT).map(|i| editor_chord(i, &globals)));
    let line = entries.join(",");
    debug_assert!(line.len() < SNAPSHOT_LIMIT);
    line
}

fn editor_chord(index: usize, globals: &hotkeys::Chords) -> String {
    let chord = bindings::binding(index);
    if chord == keys::CAPTURE || globals.contains(&chord) {
        String::new()
    } else {
        chord
    }
}

fn parse_snapshot(line: &str) -> Option<(Map, u16)> {
    if line.len() >= SNAPSHOT_LIMIT {
        return None;
    }
    let mut fields = line.split(',');
    let mut values = Map::new();
    let mut failed = 0u16;
    for action in Global::ALL {
        let field = fields.next()?;
        let chord = if let Some(chord) = field.strip_prefix('!') {
            if chord.is_empty() {
                return None;
            }
            failed |= 1 << action as usize;
            chord
        } else {
            field
        };
        if !chord.is_empty() {
            global(chord)?;
            if (chord == keys::CAPTURE && action != Global::Select)
                || values.values().any(|other| other == chord)
            {
                return None;
            }
        }
        values.insert(action.definition().id.into(), chord.to_owned());
    }
    for id in bindings::ids() {
        let chord = fields.next()?;
        bindings::validate(chord).ok()?;
        if chord == keys::CAPTURE
            || (!chord.is_empty() && values.values().any(|other| other == chord))
        {
            return None;
        }
        values.insert(id.to_owned(), chord.to_owned());
    }
    fields.next().is_none().then_some((values, failed))
}

pub(crate) fn reload(snapshot: &str) {
    if let Some((values, failed)) = parse_snapshot(snapshot) {
        VALUES.set(values);
        UNAVAILABLE.set(failed);
        bindings::reload();
    }
}

// A standalone PNG editor has no resident session to send it key snapshots.
// Reading saved preferences here never registers system-wide hotkeys.
pub(crate) fn refresh_file_shortcuts() -> bool {
    let Some(values) = directory().as_deref().and_then(load) else {
        return false;
    };
    if VALUES.with_borrow(|old| *old == values) {
        return false;
    }
    VALUES.set(values);
    bindings::reload();
    true
}

pub(crate) fn available(slot: usize) -> bool {
    if slot >= GLOBAL_COUNT || current(slot).is_empty() {
        return true;
    }
    if tray::owner().is_null() {
        UNAVAILABLE.get() & (1 << slot) == 0
    } else {
        hotkeys::active(slot)
    }
}

fn write(id: &str, value: Option<&str>) {
    VALUES.with_borrow_mut(|v| match value {
        Some(s) => {
            v.insert(id.to_owned(), s.to_owned());
        }
        None => {
            v.remove(id);
        }
    });
}

// Persist a settings change (including a full reset) once, after validation.
fn persist() -> std::io::Result<()> {
    let dir = directory().ok_or(std::io::ErrorKind::NotFound)?;
    save(&dir)
}

fn save(dir: &Path) -> std::io::Result<()> {
    let mut text = String::new();
    VALUES.with_borrow(|values| {
        for (id, key) in values {
            writeln!(text, "{id}={key}").expect("writing to a String cannot fail");
        }
    });
    preferences::replace(&dir.join("shortcuts.txt"), &text, CONFIG_LIMIT)
}

pub(crate) fn title(slot: usize) -> &'static str {
    match Global::ALL.get(slot) {
        Some(action) => action.definition().title,
        None => bindings::title(slot - GLOBAL_COUNT),
    }
}

pub(crate) fn current(slot: usize) -> String {
    match Global::ALL.get(slot) {
        Some(action) => {
            let d = action.definition();
            read(d.id).unwrap_or_else(|| d.default.to_owned())
        }
        None => editor_chord(slot - GLOBAL_COUNT, &chords()),
    }
}

pub(crate) fn default_chord(slot: usize) -> &'static str {
    match Global::ALL.get(slot) {
        Some(action) => action.definition().default,
        None => bindings::default_binding(slot - GLOBAL_COUNT),
    }
}

pub(crate) fn recommended(slot: usize) -> &'static str {
    Global::ALL
        .get(slot)
        .map_or("", |action| action.definition().suggestion)
}

// The shortcut recorder and the inline EDIT share the same Windows key map.
// Read the modifier state from the dispatching thread's message queue only.
pub(super) fn modifiers() -> [bool; 4] {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
    // SAFETY: Called on the window's UI thread while handling the keystroke.
    let down = |vk: u16| unsafe { GetKeyState(vk.into()) < 0 };
    [
        down(VK_CONTROL),
        down(VK_MENU),
        down(VK_SHIFT),
        down(VK_LWIN) || down(VK_RWIN),
    ]
}

pub(super) fn chord(key: u16, modifiers: [bool; 4]) -> Option<String> {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
    let mut value = modifier_prefix(modifiers);
    match key {
        VK_A..=VK_Z | VK_0..=VK_9 => value.push((key as u8).to_ascii_lowercase() as char),
        VK_F1..=VK_F19 => write!(value, "f{}", key - VK_F1 + 1).ok()?,
        _ => return None,
    }
    Some(value)
}

fn modifier_prefix(modifiers: [bool; 4]) -> String {
    let mut chord = String::with_capacity(24);
    for ((prefix, _), pressed) in keys::MODIFIERS.into_iter().zip(modifiers) {
        if pressed {
            chord.push_str(prefix);
        }
    }
    chord
}

// Input is editable text on Windows. Accept modifiers in the order the user
// types them, but store and compare only the canonical GPUI chord order.
fn normalize(input: &str) -> Result<String, &'static str> {
    let input = input.trim().to_ascii_lowercase();
    if input.is_empty() {
        return Ok(input);
    }
    let mut parts = input.split(['+', '-', '＋']).map(str::trim);
    let key = parts.next_back().unwrap_or_default();
    if key.is_empty() {
        return Err("请在修饰键后输入字母、数字或功能键。");
    }
    let mut modifiers = [false; keys::MODIFIERS.len()];
    for name in parts {
        let name = match name {
            "control" => "ctrl",
            "windows" => "win",
            other => other,
        };
        let index = keys::MODIFIERS
            .iter()
            .position(|(prefix, _)| prefix.strip_suffix('-') == Some(name))
            .ok_or("组合键格式不正确，例如 Ctrl+Shift+X。")?;
        if modifiers[index] {
            return Err("同一个修饰键只能使用一次。");
        }
        modifiers[index] = true;
    }
    let mut chord = modifier_prefix(modifiers);
    chord.push_str(key);
    Ok(chord)
}

fn save_message(success: String) -> String {
    if persist().is_err() {
        "仅本次运行生效。请检查本地应用数据目录的写入权限。".into()
    } else {
        success
    }
}

pub(crate) fn apply(slot: usize, input: &str, reset: bool) -> Result<String, String> {
    let chord = if reset {
        default_chord(slot).to_owned()
    } else {
        normalize(input)?
    };
    if let Some(&action) = Global::ALL.get(slot) {
        globals::assign(action, chord)?;
    } else {
        if chord == keys::CAPTURE || (!chord.is_empty() && chords().contains(&chord)) {
            return Err("该组合已用于全局快捷键，请换一个。".into());
        }
        bindings::set(slot - GLOBAL_COUNT, &chord)?;
    }
    Ok(save_message("快捷键已保存。".into()))
}

pub(crate) fn reset_group(global: bool) -> Result<String, String> {
    if global {
        globals::reset()?;
    } else {
        bindings::reset();
    }
    Ok(save_message("已恢复本组默认值。".into()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{MOD_ALT, MOD_CONTROL, VK_F1};

    #[test]
    fn typed_modifiers_use_the_same_order_as_dispatch_and_storage() {
        for chord in [
            "Shift+Ctrl+X",
            "CONTROL + Shift + x",
            "ctrl-shift-x",
            "Shift＋Ctrl＋X",
        ] {
            assert_eq!(normalize(chord), Ok("ctrl-shift-x".into()));
        }
        assert_eq!(
            normalize("Shift+Alt+Ctrl+F11"),
            Ok("ctrl-alt-shift-f11".into())
        );
        assert_eq!(normalize(" Windows + Alt + T "), Ok("alt-win-t".into()));
        assert_eq!(normalize("L"), Ok("l".into()));
        assert_eq!(normalize("   "), Ok(String::new()));
        for bad in [
            "Ctrl+Control+S",
            "Shift+Shift+Q",
            "Ctrl++X",
            "Ctrl+",
            "+R",
            "foo+K",
        ] {
            assert!(normalize(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn invalid_keys_and_reordered_conflicts_preserve_existing_bindings() {
        let original = snapshot();
        assert!(apply(0, "Ctrl+Alt+H", false).is_err());
        for bad in ["Ctrl+1", "Alt+F4", "Shift+Ctrl+Z", "Ctrl+W", "X"] {
            assert!(apply(GLOBAL_COUNT, bad, false).is_err(), "{bad}");
        }
        assert_eq!(snapshot(), original);
    }

    #[test]
    fn settings_and_snapshot_agree_on_unavailable_editor_shortcuts() {
        write("capture", Some("ctrl-alt-f11"));
        write("select", Some("ctrl-alt-f11"));
        write("rectangle", Some("ctrl-1"));
        bindings::reload();
        assert_eq!(current(0), "ctrl-alt-f11");
        assert_eq!(current(GLOBAL_COUNT), "");
        assert_eq!(current(GLOBAL_COUNT + 1), "");
        assert_eq!(snapshot().split(',').nth(GLOBAL_COUNT), Some(""));
        VALUES.take();
        bindings::reset();
    }

    #[test]
    fn snapshot_preserves_unsaved_swaps_and_empty_fields() {
        write("capture", Some("ctrl-alt-f11"));
        write("unknown", Some("ignore-me"));
        bindings::set(0, "").unwrap();
        bindings::set(1, "v").unwrap();
        bindings::set(0, "r").unwrap();
        bindings::set(bindings::COUNT - 1, "").unwrap();
        let line = snapshot();
        assert!(line.starts_with("ctrl-alt-f11,ctrl-alt-h,"));
        assert_eq!(line.split(',').nth(GLOBAL_COUNT), Some("r"));
        assert!(line.ends_with(','));
        assert!(!line.contains("ignore-me"));
        assert!(!line.contains(['\r', '\n']));
        assert!(line.len() < SNAPSHOT_LIMIT);
        assert_eq!(line.split(',').count(), bindings::COUNT + GLOBAL_COUNT);

        VALUES.take();
        bindings::reset();
        reload(&line);
        assert_eq!(snapshot(), line);
        assert_eq!(read("select").as_deref(), Some("r"));
        assert_eq!(read("redo").as_deref(), Some(""));

        let disabled = format!("ctrl-1{}", ",".repeat(bindings::COUNT + GLOBAL_COUNT - 1));
        reload(&disabled);
        assert_eq!(snapshot(), disabled);
        assert!((0..bindings::COUNT).all(|i| bindings::binding(i).is_empty()));
        VALUES.take();
        bindings::reset();
    }

    #[test]
    fn invalid_snapshots_leave_both_caches_unchanged() {
        let before = snapshot();
        let values = VALUES.with_borrow(Clone::clone);
        let reject = |line: &str| {
            assert!(parse_snapshot(line).is_none());
            reload(line);
            assert_eq!(snapshot(), before);
            assert_eq!(VALUES.with_borrow(Clone::clone), values);
        };
        reject("");
        reject(&format!("{before},"));
        reject(before.rsplit_once(',').unwrap().0);
        reject(&"a".repeat(SNAPSHOT_LIMIT));
        reject(&",".repeat(SNAPSHOT_LIMIT + 1));
        let mut fields: Vec<_> = before.split(',').collect();
        fields[GLOBAL_COUNT] = "f9";
        for bad in ["!", "alt-f4", "ctrl-c", "shift-q", "ctrl-1\n"] {
            fields[0] = bad;
            reject(&fields.join(","));
        }
        fields[0] = "ctrl-alt-f11";
        for bad in [
            "ctrl-alt-f11",
            "ctrl-1",
            "f9",
            "ctrl-w",
            "alt-f4",
            "f20",
            "Ctrl+X",
            "v\r",
            "t\n",
            "键",
        ] {
            fields[GLOBAL_COUNT + bindings::COUNT - 1] = bad;
            reject(&fields.join(","));
        }
    }

    #[test]
    fn session_distinguishes_missing_registration_and_explicit_clear() {
        let mut fields: Vec<_> = snapshot().split(',').map(str::to_owned).collect();
        fields[0] = "!ctrl-1".to_owned();
        fields[Global::TogglePins as usize].clear();
        fields[Global::Scroll as usize] = "ctrl-alt-l".to_owned();
        let line = fields.join(",");
        reload(&line);
        assert!(!available(0));
        assert!(available(Global::TogglePins as usize));
        assert_eq!(snapshot(), line);
        assert!(apply(GLOBAL_COUNT, "Ctrl+Alt+L", false).is_err());
        fields[Global::TogglePins as usize] = "ctrl-alt-l".into();
        assert!(parse_snapshot(&fields.join(",")).is_none());
        VALUES.take();
        UNAVAILABLE.set(0);
        bindings::reset();
    }

    #[test]
    fn oversize_replacement_preserves_the_readable_settings_file() {
        let dir = tempfile::tempdir().unwrap();
        write("capture", Some("ctrl-alt-2"));
        save(dir.path()).unwrap();
        write("unknown", Some(&"x".repeat(CONFIG_LIMIT as usize)));
        assert!(save(dir.path()).is_err());
        assert_eq!(load(dir.path()).unwrap()["capture"], "ctrl-alt-2");
        VALUES.take();
    }

    #[test]
    fn settings_round_trip_empty_chords_and_full_reset_in_temp_folder() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path().join("快捷键 设置");
        assert!(load(&dir).is_none());
        write("capture", Some("ctrl-alt-2"));
        write("annotate_text", Some(""));
        save(&dir).unwrap();
        VALUES.take();
        VALUES.set(load(&dir).unwrap());
        assert_eq!(current(0), "ctrl-alt-2");
        assert_eq!(read("annotate_text"), Some(String::new()));
        write("capture", None);
        write("annotate_text", None);
        save(&dir).unwrap();
        assert!(load(&dir).unwrap().is_empty());
        assert_eq!(current(0), keys::CAPTURE);
        fs::write(dir.join("shortcuts.txt"), [b'a'; 4097]).unwrap();
        assert!(load(&dir).is_none());
    }
    #[test]
    fn global_requires_modifier_and_supported_virtual_key() {
        assert_eq!(global("ctrl-1"), Some((MOD_CONTROL, 49)));
        assert_eq!(
            global("ctrl-alt-f11"),
            Some((MOD_CONTROL | MOD_ALT, u32::from(VK_F1) + 10))
        );
        for bad in [
            "",
            "shift-x",
            "ctrl-alt-f12",
            "ctrl-ctrl-b",
            "win-1",
            "ctrl--c",
            "ctrl-!",
            "ctrl-v",
            "ctrl-x",
            "ctrl-0",
            "ctrl-c",
            "alt-f4",
        ] {
            assert!(global(bad).is_none());
        }
        assert!(apply(0, "ctrl-s", false).is_err());
        assert!(global("f19").is_some());
        assert!(global("f12").is_none());
    }
}
