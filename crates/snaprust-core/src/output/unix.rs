use std::{io, os::unix::fs::MetadataExt, path::Path};

#[derive(PartialEq, Eq)]
pub(super) struct FileIdentity {
    device: u64,
    inode: u64,
}

impl FileIdentity {
    pub(super) fn read(path: &Path) -> io::Result<Self> {
        let file = path.symlink_metadata()?;
        if !file.is_file() || file.permissions().readonly() {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        Ok(Self {
            device: file.dev(),
            inode: file.ino(),
        })
    }
}
