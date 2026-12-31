//! What tells a file from another on Windows, whatever its name: its number
//! on the disk, read with the listing of its folder (no file is opened).

use std::collections::HashMap;
use std::ffi::OsString;
use std::fs::OpenOptions;
use std::os::windows::ffi::OsStringExt;
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::AsRawHandle;
use std::path::Path;

use windows_sys::Win32::Storage::FileSystem::{
    BY_HANDLE_FILE_INFORMATION, FILE_FLAG_BACKUP_SEMANTICS, FILE_ID_BOTH_DIR_INFO,
    FILE_LIST_DIRECTORY, FileIdBothDirectoryInfo, GetFileInformationByHandle,
    GetFileInformationByHandleEx,
};

/// The disk's number, and those of what `dir` holds.
#[derive(Default)]
pub(crate) struct Ids {
    pub disk: Option<i64>,
    pub files: HashMap<OsString, i64>,
}

/// The disk and the number of a file; links are followed.
pub(crate) fn of(path: &Path) -> Option<(u32, u64)> {
    let f = std::fs::File::open(path).ok()?;
    // SAFETY: plain numbers, for which zero is valid; the handle is open.
    let mut info: BY_HANDLE_FILE_INFORMATION = unsafe { std::mem::zeroed() };
    if unsafe { GetFileInformationByHandle(f.as_raw_handle() as _, &mut info) } == 0 {
        return None;
    }
    let n = u64::from(info.nFileIndexHigh) << 32 | u64::from(info.nFileIndexLow);
    (n != 0).then_some((info.dwVolumeSerialNumber, n))
}

/// Empty when the file system has no such numbers.
pub(crate) fn list(dir: &Path) -> Ids {
    let mut out = Ids::default();
    let Ok(d) = OpenOptions::new()
        .access_mode(FILE_LIST_DIRECTORY)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
        .open(dir)
    else {
        return out;
    };
    // SAFETY: plain numbers, for which zero is valid; the handle is open.
    let mut info: BY_HANDLE_FILE_INFORMATION = unsafe { std::mem::zeroed() };
    if unsafe { GetFileInformationByHandle(d.as_raw_handle() as _, &mut info) } == 0 {
        return out;
    }
    out.disk = Some(i64::from(info.dwVolumeSerialNumber));

    const HEAD: usize = std::mem::offset_of!(FILE_ID_BOTH_DIR_INFO, FileName);
    // As aligned as the records.
    let mut buf = vec![0u64; 8192];
    let len = buf.len() * 8;
    // SAFETY: the buffer is as long as said.
    while unsafe {
        GetFileInformationByHandleEx(
            d.as_raw_handle() as _,
            FileIdBothDirectoryInfo,
            buf.as_mut_ptr().cast(),
            len as u32,
        )
    } != 0
    {
        let base = buf.as_ptr().cast::<u8>();
        let mut at = 0usize;
        while at + size_of::<FILE_ID_BOTH_DIR_INFO>() <= len {
            // SAFETY: the record is inside the buffer (checked), whose bytes
            // are all initialised.
            let rec = unsafe {
                base.add(at)
                    .cast::<FILE_ID_BOTH_DIR_INFO>()
                    .read_unaligned()
            };
            let units = rec.FileNameLength as usize / 2;
            if at + HEAD + units * 2 > len {
                break;
            }
            // SAFETY: the name is inside the buffer (checked).
            let name: Vec<u16> = (0..units)
                .map(|i| unsafe { base.add(at + HEAD + i * 2).cast::<u16>().read_unaligned() })
                .collect();
            // 0 and -1: none.
            if rec.FileId != 0 && rec.FileId != -1 {
                out.files.insert(OsString::from_wide(&name), rec.FileId);
            }
            if rec.NextEntryOffset == 0 {
                break;
            }
            at += rec.NextEntryOffset as usize;
        }
    }
    out
}
