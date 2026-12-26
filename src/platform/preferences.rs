//! Small local preference files. Both toolbars and Windows shortcut settings
//! share size checks and replace a file only after the full write succeeds.
use std::{
    fs,
    io::{self, Read, Write},
    path::{Path, PathBuf},
};

pub(crate) fn enabled() -> bool {
    // Tests and the offscreen renderer use default tools and shortcuts.
    !cfg!(test)
        && !(cfg!(feature = "visual-test")
            && std::env::args_os().any(|arg| arg == "--render-samples"))
}

pub(crate) fn directory() -> Option<PathBuf> {
    if !enabled() {
        return None;
    }
    #[cfg(windows)]
    let base = PathBuf::from(std::env::var_os("LOCALAPPDATA")?);
    #[cfg(target_os = "macos")]
    let base = PathBuf::from(std::env::var_os("HOME")?).join("Library/Application Support");
    base.is_absolute().then(|| base.join("SnapRust"))
}

pub(crate) fn read(path: &Path, limit: u64) -> Option<String> {
    let mut text = String::new();
    fs::File::open(path)
        .ok()?
        .take(limit + 1)
        .read_to_string(&mut text)
        .ok()?;
    (text.len() as u64 <= limit).then_some(text)
}

pub(crate) fn replace(path: &Path, data: &str, limit: u64) -> io::Result<()> {
    if data.len() as u64 > limit {
        return Err(io::ErrorKind::InvalidData.into());
    }
    fs::create_dir_all(path.parent().ok_or(io::ErrorKind::InvalidInput)?)?;
    let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
    let mut file = fs::File::create_new(&tmp)?;
    let written = file.write_all(data.as_bytes());
    drop(file);
    let result = written.and_then(|_| fs::rename(&tmp, path));
    if result.is_err() {
        let _ = fs::remove_file(tmp);
    }
    result
}
