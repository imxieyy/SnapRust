//! Each toolbar stores a short sequence of icon IDs, independently of shortcuts.
use super::Icon;
use crate::platform::preferences;
use std::{io, path::Path};

const LIMIT: u64 = 1024;

pub(super) fn load(path: &Path, defaults: &[Icon]) -> Option<Vec<Icon>> {
    let data = preferences::read(path, LIMIT)?;
    let mut icons = Vec::new();
    for id in data.split_ascii_whitespace() {
        if let Some(&icon) = defaults.iter().find(|icon| icon.id() == id)
            && !icons.contains(&icon)
        {
            icons.push(icon);
        }
    }
    // Keep new tools reachable after updates and ignore retired/duplicate IDs.
    for &icon in defaults {
        if !icons.contains(&icon) {
            icons.push(icon);
        }
    }
    Some(icons)
}

pub(super) fn save(path: &Path, icons: &[Icon]) -> io::Result<()> {
    let data = icons
        .iter()
        .map(|icon| icon.id())
        .collect::<Vec<_>>()
        .join(" ");
    preferences::replace(path, &data, LIMIT)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::toolbar::{Edit, Order};
    use std::fs;
    const DEFAULTS: [Icon; 4] = [Icon::Pin, Icon::Save, Icon::Copy, Icon::Ocr];

    #[test]
    fn retired_launcher_tools_do_not_shift_or_duplicate_saved_buttons() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("launcher-toolbar.txt");
        let defaults = [
            Icon::Capture,
            Icon::Ocr,
            Icon::Qr,
            Icon::Pin,
            Icon::Settings,
        ];
        fs::write(&path, "Qr History PinClipboard Pin Ocr Qr Settings Capture").unwrap();
        assert_eq!(
            load(&path, &defaults).unwrap(),
            [
                Icon::Qr,
                Icon::Pin,
                Icon::Ocr,
                Icon::Settings,
                Icon::Capture
            ],
        );
    }

    #[test]
    fn a_new_saved_order_supersedes_a_failed_local_move() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("order.txt");
        let mut order = Order::new("test.txt", DEFAULTS.into_iter());
        order.path = Some(path.clone());
        save(&path, &DEFAULTS).unwrap();
        let busy = path.with_extension(format!("{}.tmp", std::process::id()));
        fs::write(&busy, "busy").unwrap();
        order.select(Icon::Pin);
        order.edit(Edit::Right);
        assert!(order.unsaved());
        assert!(!order.reload());
        assert_eq!(order.icons[1], Icon::Pin);
        fs::remove_file(busy).unwrap();
        let mut external = DEFAULTS;
        external.swap(1, 2);
        save(&path, &external).unwrap();
        assert!(order.reload());
        assert!(!order.unsaved());
        assert_eq!(order.icons, external);
    }

    #[test]
    fn settings_are_independent_bounded_and_tolerant_of_version_changes() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("order.txt");
        let other = dir.path().join("second.txt");
        save(&other, &DEFAULTS).unwrap();
        fs::write(&path, "Copy Copy Retired Pin").unwrap();
        assert_eq!(
            load(&path, &DEFAULTS).unwrap(),
            [Icon::Copy, Icon::Pin, Icon::Save, Icon::Ocr]
        );
        fs::write(&path, [b'a'; LIMIT as usize + 1]).unwrap();
        assert_eq!(load(&path, &DEFAULTS), None);
        fs::write(&path, [0xff]).unwrap();
        assert_eq!(load(&path, &DEFAULTS), None);
        let mut order = Order::new("test.txt", DEFAULTS.into_iter());
        order.path = Some(path.clone());
        order.select(Icon::Ocr);
        order.edit(Edit::Place(Icon::Save));
        assert!(!order.unsaved());
        assert_eq!(load(&path, &DEFAULTS).unwrap(), order.icons);
        assert_eq!(load(&other, &DEFAULTS).unwrap(), DEFAULTS);
        order.path = Some(path.join("invalid.txt"));
        order.select(Icon::Pin);
        order.edit(Edit::Right);
        assert!(order.unsaved());
        assert_eq!(order.icons[1], Icon::Pin);
        assert_eq!(load(&path, &DEFAULTS).unwrap()[0], Icon::Pin);
    }
}
