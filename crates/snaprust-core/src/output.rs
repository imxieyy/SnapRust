//! Encode a composited screenshot for the clipboard or atomically save it.
//! The caller owns the save dialog, clipboard and threading policy.
#[cfg(unix)]
#[path = "output/unix.rs"]
mod identity;
#[cfg(windows)]
#[path = "output/windows.rs"]
mod identity;
#[cfg(all(test, windows))]
mod measure;

use identity::FileIdentity;
use image::{RgbaImage, codecs::png::PngEncoder};
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use tempfile::NamedTempFile;

const SAVE_ERROR: &str = "保存失败，请检查磁盘空间和文件夹权限，或换个位置重试。";

/// The clipboard version is captured at the time of the user's copy
/// action. A newer copy must survive even if encoding this image takes longer.
pub enum Destination {
    Clipboard { version: i64 },
    File(PathBuf),
}

#[derive(Debug, PartialEq, Eq)]
pub enum Export {
    Clipboard { png: Vec<u8>, version: i64 },
    Saved,
}

/// Synchronous. For a clipboard request, the caller must recheck the
/// clipboard version before publishing the encoded bytes.
pub fn encode(image: &RgbaImage, destination: Destination) -> Result<Export, String> {
    if image.width() == 0 || image.height() == 0 {
        return Err("截图区域为空，请重新框选。".into());
    }

    match destination {
        Destination::Clipboard { version } => Ok(Export::Clipboard {
            png: encode_png(image)?,
            version,
        }),
        Destination::File(path) => {
            // Decide whether this is a new file before encoding begins.
            let original = file_identity(&path)?;
            save_png(&path, original, &encode_png(image)?)?;
            Ok(Export::Saved)
        }
    }
}

fn encode_png(image: &RgbaImage) -> Result<Vec<u8>, String> {
    let mut png = Vec::new();
    image
        .write_with_encoder(PngEncoder::new(&mut png))
        .map_err(|_| "无法生成 PNG，请重新框选后重试。")?;
    Ok(png)
}

fn file_identity(path: &Path) -> Result<Option<FileIdentity>, String> {
    match FileIdentity::read(path) {
        Ok(id) => Ok(Some(id)),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        _ => Err("无法写入这个位置，请选择其他文件名或文件夹。".into()),
    }
}

// Consume both identities here so Windows releases the file handles before
// the rename. Never overwrite a different file created during encoding.
fn verify_original(path: &Path, original: FileIdentity) -> Result<(), String> {
    if file_identity(path)?.as_ref() != Some(&original) {
        return Err("目标文件已变化，请重新选择保存位置。".into());
    }
    Ok(())
}

fn save_png(destination: &Path, original: Option<FileIdentity>, png: &[u8]) -> Result<(), String> {
    let directory = destination.parent().ok_or(SAVE_ERROR)?;
    let mut staged = NamedTempFile::new_in(directory).map_err(|_| SAVE_ERROR)?;
    staged
        .write_all(png)
        .and_then(|()| staged.as_file().sync_all())
        .map_err(|_| SAVE_ERROR)?;

    // Same-directory rename keeps the destination atomic. A competing creator
    // wins if the path was free, and dropping the error removes the staged file.
    if let Some(original) = original {
        verify_original(destination, original)?;
        staged.persist(destination)
    } else {
        staged.persist_noclobber(destination)
    }
    .map_err(|_| SAVE_ERROR)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Picture;
    use image::Rgba;
    use std::{fs, sync::Arc};

    fn picture(red: u8) -> Picture {
        Arc::new(RgbaImage::from_fn(3, 2, |x, y| {
            Rgba([red, x as u8, y as u8, (x * 100 + y) as u8])
        }))
    }

    #[test]
    fn clipboard_png_round_trips_all_channels_and_dimensions() {
        let original = picture(110);
        let Export::Clipboard { png, version } =
            encode(&original, Destination::Clipboard { version: 17 }).unwrap()
        else {
            panic!("expected clipboard result")
        };
        assert_eq!(version, 17);
        assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"));
        assert_eq!(image::load_from_memory(&png).unwrap().to_rgba8(), *original);
    }

    #[test]
    fn create_and_replace_only_the_selected_file() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("合成 测试.png");
        for red in [50, 200] {
            let original = picture(red);
            assert_eq!(
                encode(&original, Destination::File(path.clone())),
                Ok(Export::Saved)
            );
            assert_eq!(image::open(&path).unwrap().to_rgba8(), *original);
            assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 1);
        }
    }

    #[test]
    fn a_new_file_appearing_during_encoding_is_not_replaced() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("new.png");
        let initial = file_identity(&path).unwrap();
        fs::write(&path, b"keep").unwrap();
        assert!(save_png(&path, initial, b"other").is_err());
        assert_eq!(fs::read(path).unwrap(), b"keep");
    }

    #[test]
    fn replacing_a_different_file_at_the_same_path_is_rejected() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("existing.png");
        fs::write(&path, b"first").unwrap();
        let initial = file_identity(&path).unwrap();
        let moved = directory.path().join("first.png");
        fs::rename(&path, &moved).unwrap();
        assert!(file_identity(&moved).unwrap() == initial);
        fs::write(&path, b"second").unwrap();
        assert!(save_png(&path, initial, b"other").is_err());
        assert_eq!(fs::read(path).unwrap(), b"second");
    }

    #[cfg(windows)]
    #[test]
    fn editing_the_confirmed_target_in_place_cancels_the_save() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("另存为.png");
        fs::write(&path, b"first").unwrap();
        let initial = file_identity(&path).unwrap();
        fs::write(&path, b"second").unwrap();
        assert!(save_png(&path, initial, b"other").is_err());
        assert_eq!(fs::read(&path).unwrap(), b"second");

        // Even an edit with the same byte count must be noticed. Set the
        // timestamp explicitly so this works on coarse-grained file systems.
        let initial = file_identity(&path).unwrap();
        fs::write(&path, b"latest").unwrap();
        fs::OpenOptions::new()
            .write(true)
            .open(&path)
            .unwrap()
            .set_modified(std::time::SystemTime::UNIX_EPOCH)
            .unwrap();
        assert!(save_png(&path, initial, b"other").is_err());
        assert_eq!(fs::read(&path).unwrap(), b"latest");
        assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 1);
        assert_eq!(
            encode(&picture(90), Destination::File(path.clone())),
            Ok(Export::Saved)
        );
        assert_eq!(image::open(&path).unwrap().into_rgba8(), *picture(90));
    }

    #[test]
    fn failed_save_keeps_existing_data_and_does_not_expose_paths() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("private.png");
        fs::write(&path, b"keep").unwrap();
        assert!(encode(&RgbaImage::new(0, 1), Destination::File(path.clone())).is_err());

        assert_eq!(fs::read(&path).unwrap(), b"keep");

        let missing = directory.path().join("private-folder/new.png");
        let error = encode(&picture(3), Destination::File(missing)).unwrap_err();
        assert!(!error.contains("private"));
        assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 1);
    }

    #[test]
    fn read_only_target_is_rejected_even_when_directory_is_writable() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("private.png");
        fs::write(&path, b"keep").unwrap();
        let original = path.metadata().unwrap().permissions();
        let mut protected = original.clone();
        protected.set_readonly(true);
        fs::set_permissions(&path, protected).unwrap();
        let result = encode(&picture(3), Destination::File(path.clone()));
        fs::set_permissions(&path, original).unwrap();
        assert!(result.is_err());
        assert_eq!(fs::read(path).unwrap(), b"keep");
    }

    #[cfg(unix)]
    #[test]
    fn symbolic_link_is_not_followed_or_replaced() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("private.png");
        fs::write(&path, b"keep").unwrap();
        let link = directory.path().join("private-link.png");
        std::os::unix::fs::symlink(&path, &link).unwrap();
        let error = encode(&picture(90), Destination::File(link.clone())).unwrap_err();
        assert!(!error.contains("private"));
        assert!(link.is_symlink());
        assert_eq!(fs::read(path).unwrap(), b"keep");
        assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 2);
    }
}
