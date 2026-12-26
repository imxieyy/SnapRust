//! Keep shortcut preferences local. The file contains stable command IDs
//! and short key chords only, never images, text or recent paths.
use super::tray;
use crate::{
    platform::{Preferences, keys},
    ui::editor::bindings,
};
use std::{
    cell::RefCell,
    collections::BTreeMap,
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{MOD_ALT, MOD_CONTROL, MOD_SHIFT, VK_F1};

pub(super) const SERVICE: Preferences = Preferences {
    read,
    write,
    global_shortcuts: || vec![capture()],
};
type Map = BTreeMap<String, String>;
thread_local! {
    static VALUES: RefCell<Map> = RefCell::new(directory().as_deref().and_then(load).unwrap_or_default());
}

fn directory() -> Option<PathBuf> {
    if cfg!(test) {
        return None;
    }
    let dir = PathBuf::from(std::env::var_os("LOCALAPPDATA")?);
    dir.is_absolute().then(|| dir.join("SnapRust"))
}

fn load(dir: &Path) -> Option<Map> {
    let mut text = String::new();
    fs::File::open(dir.join("shortcuts.txt"))
        .ok()?
        .take(4097)
        .read_to_string(&mut text)
        .ok()?;
    if text.len() > 4096 {
        return None;
    }
    Some(
        text.lines()
            .filter_map(|line| {
                let (id, key) = line.split_once('=')?;
                (id.len() <= 32
                    && key.len() <= 32
                    && id.bytes().all(|b| b.is_ascii_lowercase() || b == b'_')
                    && key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-'))
                .then(|| (id.to_owned(), key.to_owned()))
            })
            .collect(),
    )
}

fn read(id: &str) -> Option<String> {
    VALUES.with_borrow(|v| v.get(id).cloned())
}

pub(super) const SNAPSHOT_LIMIT: usize = 1024;

/// The tray and editor run the same executable. Send just the active chords
/// in command order, retaining empty fields even at the end of the line.
pub(crate) fn snapshot() -> String {
    let global = capture();
    let mut line = global.clone();
    for i in 0..bindings::COUNT {
        line.push(',');
        line.push_str(&editor_chord(i, &global));
    }
    debug_assert!(line.len() < SNAPSHOT_LIMIT);
    line
}

// A hand-edited file might assign the global shortcut to an editor tool.
// Both the settings list and the UI process must show that key as unavailable.
fn editor_chord(index: usize, global: &str) -> String {
    let chord = bindings::binding(index);
    if chord == global || chord == keys::CAPTURE {
        String::new()
    } else {
        chord
    }
}

fn parse_snapshot(line: &str) -> Option<Map> {
    if line.len() >= SNAPSHOT_LIMIT {
        return None;
    }
    let mut fields = line.split(',');
    let capture = fields.next()?;
    global(capture)?;
    let mut values = Map::from([("capture".to_owned(), capture.to_owned())]);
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
    fields.next().is_none().then_some(values)
}

/// Replace the editor's two UI-thread caches only after validating every
/// field. Never persist or register a hotkey in the receiving process.
pub(crate) fn reload(snapshot: &str) {
    if let Some(values) = parse_snapshot(snapshot) {
        VALUES.set(values);
        bindings::reload();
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
    fs::create_dir_all(dir)?;
    let tmp = dir.join(format!("shortcuts-{}.tmp", std::process::id()));
    let mut file = fs::File::create_new(&tmp)?;
    let result = (|| {
        VALUES.with_borrow(|v| {
            v.iter()
                .try_for_each(|(id, key)| writeln!(file, "{id}={key}"))
        })?;
        drop(file);
        fs::rename(&tmp, dir.join("shortcuts.txt"))
    })();
    if result.is_err() {
        let _ = fs::remove_file(tmp);
    }
    result
}

pub(super) fn capture() -> String {
    read("capture")
        .filter(|s| global(s).is_some())
        .unwrap_or_else(|| keys::CAPTURE.to_owned())
}

pub(super) fn global(mut s: &str) -> Option<(u32, u32)> {
    if matches!(
        s,
        keys::CLOSE
            | keys::SELECT_ALL
            | keys::REDO_ALIAS
            | "alt-f4"
            | "ctrl-x"
            | "ctrl-v"
            | "ctrl-0"
            | "ctrl-f"
            | "ctrl-n"
            | "ctrl-p"
            | "ctrl-t"
            | "ctrl-o"
            | "ctrl-shift-v"
    ) || (0..bindings::COUNT).any(|i| bindings::default_binding(i) == s)
    {
        return None;
    }
    let mut mods = 0;
    for (prefix, bit) in [
        ("ctrl-", MOD_CONTROL),
        ("alt-", MOD_ALT),
        ("shift-", MOD_SHIFT),
    ] {
        if let Some(rest) = s.strip_prefix(prefix) {
            mods |= bit;
            s = rest;
        }
    }
    if mods & (MOD_CONTROL | MOD_ALT) == 0 {
        return None;
    }
    let key = match s.as_bytes() {
        [ch @ (b'a'..=b'z' | b'0'..=b'9')] => u32::from(ch.to_ascii_uppercase()),
        [b'f', b'1'..=b'9'] | [b'f', b'1', b'0'..=b'1'] => {
            u32::from(VK_F1) + s[1..].parse::<u32>().ok()? - 1
        }
        _ => return None,
    };
    Some((mods, key))
}

pub(super) fn current(row: usize) -> String {
    if row == 0 {
        capture()
    } else {
        editor_chord(row - 1, &capture())
    }
}

pub(super) fn default_chord(row: usize) -> &'static str {
    match row {
        0 => keys::CAPTURE,
        _ => bindings::default_binding(row - 1),
    }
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
    let mut chord = String::new();
    for ((prefix, _), pressed) in keys::MODIFIERS.into_iter().zip(modifiers) {
        if pressed {
            chord.push_str(prefix);
        }
    }
    chord.push_str(key);
    Ok(chord)
}

fn update_capture(chord: &str) -> Result<(), String> {
    // Ctrl+1 always belongs to capture. An invalid legacy editor entry is
    // already suppressed in the UI and must not prevent restoring defaults.
    if chord != keys::CAPTURE
        && let Some(index) = (0..bindings::COUNT).find(|&i| bindings::binding(i) == chord)
    {
        return Err(format!(
            "该组合已用于编辑器「{}」，请换一个。",
            bindings::title(index)
        ));
    }
    let Some((mods, key)) = global(chord) else {
        return Err("请用 Ctrl 或 Alt 搭配字母、数字或 F1 至 F11，并避开常用快捷键。".into());
    };
    if !tray::change_hotkey(mods, key, chord == capture()) {
        return Err("快捷键已被占用，请更换或释放后再试。".into());
    }
    write("capture", (chord != keys::CAPTURE).then_some(chord));
    tray::refresh_tip();
    Ok(())
}

pub(super) fn apply(row: usize, input: &str, reset: bool) -> Result<&'static str, String> {
    if reset {
        update_capture(keys::CAPTURE)?;
        bindings::reset();
    } else {
        let chord = normalize(input)?;
        if row == 0 {
            if chord.is_empty() {
                return Err("全局截图键不能为空，可点击「恢复此项」使用 Ctrl+1。".into());
            }
            update_capture(&chord)?;
        } else {
            if chord == keys::CAPTURE {
                return Err("Ctrl+1 是默认截图键，请换一个。".into());
            }
            bindings::set(row - 1, &chord)?;
        }
    }
    // A failed disk write still changes the live settings and the snapshot
    // sent to the editor. Refresh the displayed bindings in both cases.
    Ok(if persist().is_err() {
        "仅本次运行生效。请检查本地应用数据目录的写入权限。"
    } else if reset {
        "已恢复全部默认值。"
    } else {
        "快捷键已保存。"
    })
}

#[cfg(test)]
mod tests {
    use super::*;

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
        assert!(apply(0, "", false).is_err());
        for bad in ["Ctrl+1", "Alt+F4", "Shift+Ctrl+Z", "Ctrl+W", "X"] {
            assert!(apply(1, bad, false).is_err(), "{bad}");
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
        assert_eq!(current(1), "");
        assert_eq!(current(2), "");
        assert!(snapshot().starts_with("ctrl-alt-f11,,,"));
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
        assert!(line.starts_with("ctrl-alt-f11,r,v,"));
        assert!(line.ends_with(','));
        assert!(!line.contains("ignore-me"));
        assert!(!line.contains(['\r', '\n']));
        assert!(line.len() < SNAPSHOT_LIMIT);
        assert_eq!(line.split(',').count(), bindings::COUNT + 1);

        VALUES.take();
        bindings::reset();
        reload(&line);
        assert_eq!(snapshot(), line);
        assert_eq!(read("select").as_deref(), Some("r"));
        assert_eq!(read("redo").as_deref(), Some(""));

        let disabled = format!("ctrl-1{}", ",".repeat(bindings::COUNT));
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
        fields[1] = "f9";
        for bad in ["", "alt-f4", "ctrl-c", "shift-q", "ctrl-1\n"] {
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
            fields[bindings::COUNT] = bad;
            reject(&fields.join(","));
        }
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
        assert_eq!(capture(), "ctrl-alt-2");
        assert_eq!(read("annotate_text"), Some(String::new()));
        write("capture", None);
        write("annotate_text", None);
        save(&dir).unwrap();
        assert!(load(&dir).unwrap().is_empty());
        assert_eq!(capture(), keys::CAPTURE);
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
        assert!(update_capture("ctrl-s").is_err());
    }
}
