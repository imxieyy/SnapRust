//! Global chords are separate from editor bindings. Explicit preferences,
//! including cleared keys, take precedence over newly introduced defaults.
use super::{Map, read, write};
use crate::{
    platform::{
        keys,
        windows::{
            Global,
            hotkeys::{self, Chords},
            tray,
        },
    },
    ui::editor::bindings,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{MOD_ALT, MOD_CONTROL, MOD_SHIFT, VK_F1};

pub(crate) const GLOBAL_COUNT: usize = hotkeys::COUNT;
pub(super) struct Definition {
    pub id: &'static str,
    pub title: &'static str,
    pub default: &'static str,
    pub suggestion: &'static str,
}

impl Global {
    pub(super) fn definition(self) -> Definition {
        let (id, title, default, suggestion) = match self {
            Self::Select => ("capture", "自由截图", keys::CAPTURE, ""),
            Self::TogglePins => ("global_toggle", "隐藏或恢复贴图", "ctrl-alt-h", ""),
            Self::Ocr => ("global_ocr", "OCR 识别文字", "", "ctrl-alt-o"),
            Self::AnnotateText => ("global_annotate", "文字标注", "", "ctrl-alt-t"),
            Self::Pin => ("global_pin", "截图贴图", "", "ctrl-alt-p"),
            Self::Save => ("global_save", "截图保存", "", "ctrl-alt-s"),
            Self::Copy => ("global_copy", "截图复制", "", "ctrl-alt-c"),
            Self::Full => ("global_full", "全屏截图", "", "ctrl-shift-1"),
            Self::Color => ("global_color", "屏幕取色", "", "ctrl-alt-i"),
            Self::Qr => ("global_qr", "读取二维码", "", "ctrl-alt-q"),
            Self::Scroll => ("global_scroll", "长截图", "", "ctrl-alt-l"),
        };
        Definition {
            id,
            title,
            default,
            suggestion,
        }
    }
}

pub(super) fn sanitize(values: &mut Map) {
    // Drop retired settings on the next normal save, never on startup.
    values.remove("global_clipboard");
    values.remove("global_history");
    let mut taken = Vec::new();
    for action in Global::ALL {
        let id = action.definition().id;
        if let Some(value) = values.get(id)
            && !value.is_empty()
        {
            if global(value).is_none()
                || (action != Global::Select && value == keys::CAPTURE)
                || taken.contains(value)
            {
                values.remove(id);
            } else {
                taken.push(value.clone());
            }
        }
    }
    let toggle = Global::TogglePins.definition();
    if !values.contains_key(toggle.id)
        && (taken.iter().any(|key| key == toggle.default)
            || bindings::ids().any(|id| values.get(id).is_some_and(|key| key == toggle.default)))
    {
        values.insert(toggle.id.to_owned(), String::new());
    }
}

pub(crate) fn chords() -> Chords {
    Global::ALL.map(|action| {
        let def = action.definition();
        read(def.id).unwrap_or_else(|| def.default.into())
    })
}

pub(super) fn save_chords(chords: &Chords) {
    for action in Global::ALL {
        let def = action.definition();
        let key = &chords[action as usize];
        write(def.id, (key != def.default).then_some(key.as_str()));
    }
}

pub(in crate::platform::windows) fn global(mut s: &str) -> Option<(u32, u32)> {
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
    let key = match s.as_bytes() {
        [ch @ (b'a'..=b'z' | b'0'..=b'9')] if mods & (MOD_CONTROL | MOD_ALT) != 0 => {
            u32::from(ch.to_ascii_uppercase())
        }
        [b'f', b'1'..=b'9'] | [b'f', b'1', b'0'..=b'1' | b'3'..=b'9'] => {
            u32::from(VK_F1) + s[1..].parse::<u32>().ok()? - 1
        }
        _ => return None,
    };
    Some((mods, key))
}

fn editor_conflict(key: &str) -> Option<usize> {
    (0..bindings::COUNT).find(|&i| bindings::binding(i) == key)
}

pub(super) fn assign(action: Global, key: String) -> Result<(), String> {
    let mut desired = chords();
    if !key.is_empty() {
        if global(&key).is_none() {
            return Err(
                "请用 Ctrl 或 Alt 搭配字母、数字，或使用 F1 至 F19。请避开 F12 和常用快捷键。"
                    .into(),
            );
        }
        if action != Global::Select && key == keys::CAPTURE {
            return Err("Ctrl+1 是默认截图键，请换一个。".into());
        }
        if let Some(other) = Global::ALL
            .into_iter()
            .find(|&other| other != action && desired[other as usize] == key)
        {
            return Err(format!(
                "该组合已用于「{}」，请换一个。",
                other.definition().title
            ));
        }
        if key != keys::CAPTURE
            && let Some(i) = editor_conflict(&key)
        {
            return Err(format!(
                "该组合已用于编辑器「{}」，请换一个。",
                bindings::title(i)
            ));
        }
    }
    desired[action as usize] = key;
    commit(&desired, &[action])
}

pub(super) fn reset() -> Result<(), String> {
    let defaults = Global::ALL.map(|action| action.definition().default.to_owned());
    for key in &defaults {
        if !key.is_empty()
            && key != keys::CAPTURE
            && let Some(i) = editor_conflict(key)
        {
            return Err(format!(
                "默认键 {} 已用于编辑器「{}」，请先更改该项。",
                keys::display(key),
                bindings::title(i)
            ));
        }
    }
    commit(&defaults, &Global::ALL)
}

fn commit(desired: &Chords, required: &[Global]) -> Result<(), String> {
    hotkeys::update(desired, required).map_err(|action| {
        format!(
            "{} 注册失败，请先释放组合键或换一个。原设置已保留。",
            keys::display(&desired[action as usize])
        )
    })?;
    save_chords(desired);
    tray::refresh_tip();
    Ok(())
}

fn suggest(
    desired: &mut Chords,
    mut attempt: impl FnMut(&Chords, Global) -> bool,
) -> (usize, usize) {
    let mut added = 0;
    let mut skipped = 0;
    for action in Global::ALL {
        let i = action as usize;
        let key = action.definition().suggestion;
        if key.is_empty() || !desired[i].is_empty() {
            continue;
        }
        if !desired.iter().any(|k| k == key) && editor_conflict(key).is_none() {
            desired[i] = key.to_owned();
            if attempt(desired, action) {
                added += 1;
                continue;
            }
            desired[i].clear();
        }
        skipped += 1;
    }
    (added, skipped)
}

pub(crate) fn fill_recommended() -> Result<String, String> {
    let mut wanted = chords();
    let (added, skipped) = suggest(&mut wanted, |keys, action| {
        hotkeys::update(keys, &[action]).is_ok()
    });
    let message = format!("已启用 {added} 项推荐键，跳过 {skipped} 项冲突。已有按键保持不变。");
    if added == 0 {
        return Ok(message);
    }
    save_chords(&wanted);
    tray::refresh_tip();
    Ok(super::save_message(message))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn existing_keys_win_over_new_defaults_and_corrupt_entries() {
        let mut values = Map::from([
            ("capture".into(), "ctrl-alt-1".into()),
            ("rectangle".into(), "ctrl-alt-h".into()),
            ("global_clipboard".into(), "ctrl-alt-1".into()),
            ("global_history".into(), "ctrl-alt-c".into()),
            ("global_pin".into(), "ctrl-alt-1".into()),
            ("global_ocr".into(), "ctrl-s".into()),
            ("global_copy".into(), "ctrl-alt-c".into()),
            ("global_save".into(), "ctrl-alt-c".into()),
        ]);
        sanitize(&mut values);
        assert_eq!(values["capture"], "ctrl-alt-1");
        assert!(!values.contains_key("global_clipboard"));
        assert!(!values.contains_key("global_history"));
        assert_eq!(values["global_toggle"], "");
        assert_eq!(values["global_save"], "ctrl-alt-c");
        for key in ["global_pin", "global_ocr", "global_copy"] {
            assert!(!values.contains_key(key));
        }
    }

    #[test]
    fn defaults_and_recommendations_are_unique_and_registerable() {
        let mut ids = std::collections::HashSet::new();
        let mut keys = std::collections::HashSet::new();
        for (i, a) in Global::ALL.into_iter().enumerate() {
            assert_eq!(a as usize, i);
            let d = a.definition();
            assert!(ids.insert(d.id));
            assert!(!bindings::ids().any(|other| other == d.id));
            assert_ne!(d.default.is_empty(), d.suggestion.is_empty());
            let key = if d.default.is_empty() {
                d.suggestion
            } else {
                d.default
            };
            assert!(keys.insert(key));
            assert!(global(key).is_some());
        }
    }

    #[test]
    fn bulk_fill_skips_internal_and_external_conflicts_without_overwriting() {
        let mut keys = chords();
        keys[Global::Ocr as usize] = "ctrl-alt-q".into();
        bindings::set(0, "ctrl-alt-p").unwrap();
        assert_eq!(
            suggest(&mut keys, |_, action| action != Global::Scroll),
            (5, 3)
        );
        for a in [Global::Qr, Global::Pin, Global::Scroll] {
            assert!(keys[a as usize].is_empty());
        }
        assert_eq!(keys[Global::Ocr as usize], "ctrl-alt-q");
        assert_eq!(keys[Global::Copy as usize], "ctrl-alt-c");
        bindings::reset();
        assert_eq!(suggest(&mut keys, |_, _| true), (2, 1));
    }
}
