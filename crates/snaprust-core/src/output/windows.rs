use std::{
    fs::{File, OpenOptions},
    io,
    os::windows::{
        fs::{MetadataExt, OpenOptionsExt},
        io::AsRawHandle,
    },
    path::Path,
};
use windows_sys::Win32::Storage::FileSystem::{
    FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_OPEN_REPARSE_POINT, FILE_ID_INFO, FILE_READ_ATTRIBUTES,
    FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, FileIdInfo, GetFileInformationByHandleEx,
};

// Holding the file through the comparison prevents reuse of an ID during
// encoding. The full 128-bit ID distinguishes files on both NTFS and ReFS.
// Truncating and rewriting the same file does not change its ID, so retain
// the length and write timestamp from the same handle as well.
pub(super) struct FileIdentity {
    _file: File,
    volume: u64,
    id: [u8; 16],
    length: u64,
    written: u64,
}

impl FileIdentity {
    pub(super) fn read(path: &Path) -> io::Result<Self> {
        let file = OpenOptions::new()
            .access_mode(FILE_READ_ATTRIBUTES)
            .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
            .open(path)?;
        let metadata = file.metadata()?;
        if !metadata.is_file()
            || metadata.permissions().readonly()
            || metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
        {
            return Err(io::ErrorKind::PermissionDenied.into());
        }

        let mut info = FILE_ID_INFO::default();
        // SAFETY: This synchronous call runs on the encoding thread. The
        // file owns the handle, and the output buffer remains live until
        // the call returns. No callback or pointer escapes to another thread.
        let ok = unsafe {
            GetFileInformationByHandleEx(
                file.as_raw_handle(),
                FileIdInfo,
                (&raw mut info).cast(),
                size_of::<FILE_ID_INFO>() as u32,
            )
        };
        if ok == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(Self {
            _file: file,
            volume: info.VolumeSerialNumber,
            id: info.FileId.Identifier,
            length: metadata.file_size(),
            written: metadata.last_write_time(),
        })
    }
}

impl PartialEq for FileIdentity {
    fn eq(&self, other: &Self) -> bool {
        self.volume == other.volume
            && self.id == other.id
            && self.length == other.length
            && self.written == other.written
    }
}
impl Eq for FileIdentity {}
