//! Last step of a verified launcher update. Never unlink or rename the live
//! executable out of the way. Unsupported filesystems must fail in place.
//!
//! The caller keeps a hard link to the previous launcher in its update history.
//! On NTFS a mapped executable needs this second name until the process exits.
//! The candidate must be closed, flushed and staged as a regular file.
use std::path::Path;
use anyhow::Result;

#[cfg(windows)]
pub(crate) fn replace(current: &Path, candidate: &Path) -> Result<()> {
    use anyhow::{Context, ensure};
    use std::{
        fs::{File, OpenOptions},
        mem::{offset_of, size_of, size_of_val},
        os::windows::{ffi::OsStrExt, fs::OpenOptionsExt, io::AsRawHandle},
        ptr,
    };
    use windows::Win32::{
        Foundation::HANDLE,
        Storage::FileSystem::{
            BY_HANDLE_FILE_INFORMATION, DELETE, FILE_ATTRIBUTE_DIRECTORY,
            FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_OPEN_REPARSE_POINT,
            FILE_READ_ATTRIBUTES, FILE_RENAME_INFO, FILE_SHARE_READ, FileRenameInfoEx,
            GetFileInformationByHandle, SetFileInformationByHandle,
        },
    };

    fn info(file: &File) -> Result<BY_HANDLE_FILE_INFORMATION> {
        let mut data = BY_HANDLE_FILE_INFORMATION::default();
        // SAFETY: file owns the handle for this call and data is a valid output.
        unsafe { GetFileInformationByHandle(HANDLE(file.as_raw_handle()), &mut data)? };
        ensure!(
            data.dwFileAttributes & (FILE_ATTRIBUTE_DIRECTORY.0 | FILE_ATTRIBUTE_REPARSE_POINT.0) == 0,
            "Launcher replacement requires regular files"
        );
        Ok(data)
    }

    let target = std::path::absolute(current)?;
    let old = OpenOptions::new()
        .access_mode(FILE_READ_ATTRIBUTES.0)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT.0)
        .open(&target).context("Opening the installed launcher")?;
    let previous = info(&old)?;
    // The caller has already flushed and closed the verified candidate.
    let new = OpenOptions::new()
        .access_mode(DELETE.0 | FILE_READ_ATTRIBUTES.0)
        .share_mode(FILE_SHARE_READ.0)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT.0)
        .open(candidate).context("Opening the staged launcher for replacement")?;
    let next = info(&new)?;
    ensure!(previous.dwVolumeSerialNumber == next.dwVolumeSerialNumber,
        "The replacement must be on the launcher volume");
    ensure!((previous.nFileIndexHigh, previous.nFileIndexLow) != (next.nFileIndexHigh, next.nFileIndexLow),
        "The launcher and replacement must be different files");
    ensure!(next.nFileSizeHigh != 0 || next.nFileSizeLow != 0, "The staged launcher is empty");

    // The two FILE_RENAME_* constants live under the optional WDK storage
    // feature. The Win32 API accepts the same flags in FILE_RENAME_INFO.
    const REPLACE_IF_EXISTS: u32 = 1;
    const POSIX_SEMANTICS: u32 = 2;
    let name: Vec<u16> = target.as_os_str().encode_wide().collect();
    ensure!(name.len() < 32_768 && !name.contains(&0), "Invalid launcher path");
    let bytes = size_of_val(name.as_slice());
    let size = size_of::<FILE_RENAME_INFO>() + bytes;
    let mut storage = vec![0usize; size.div_ceil(size_of::<usize>())];
    let base = storage.as_mut_ptr().cast::<u8>();
    let rename = base.cast::<FILE_RENAME_INFO>();
    // SAFETY: usize storage is pointer-aligned for this Win32 structure.
    // The flexible UTF-16 tail is inside the allocation, with room for a
    // trailing NUL. The zeroed RootDirectory selects the absolute name.
    // Both handles and the buffer live through the single synchronous rename.
    unsafe {
        (*rename).Anonymous.Flags = REPLACE_IF_EXISTS | POSIX_SEMANTICS;
        (*rename).FileNameLength = bytes as u32;
        let dest = base.add(offset_of!(FILE_RENAME_INFO, FileName)).cast::<u16>();
        ptr::copy_nonoverlapping(name.as_ptr(), dest, name.len());
        SetFileInformationByHandle(
            HANDLE(new.as_raw_handle()), FileRenameInfoEx, base.cast(), size as u32,
        )
    }.context("Windows could not atomically replace the running launcher")
}

#[cfg(not(windows))]
pub(crate) fn replace(_: &Path, _: &Path) -> Result<()> {
    anyhow::bail!("Live launcher replacement requires Windows")
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use std::{fs, io::Read, os::windows::fs::OpenOptionsExt};

    #[test]
    fn replacement_preserves_existing_handles_and_consumes_the_candidate() {
        let dir = tempfile::tempdir().unwrap();
        let current = dir.path().join("ASTRAL test \u{2605}.exe");
        let candidate = dir.path().join("staged.tmp");
        fs::write(&current, b"original").unwrap();
        fs::write(&candidate, b"new").unwrap();
        let backup = dir.path().join("previous.exe");
        fs::hard_link(&current, &backup).unwrap();
        let mut previous = fs::File::open(&current).unwrap();
        replace(&current, &candidate).unwrap();
        let mut contents = Vec::new();
        previous.read_to_end(&mut contents).unwrap();
        assert_eq!(contents, b"original");
        assert_eq!(fs::read(&backup).unwrap(), b"original");
        assert_eq!(fs::read(&current).unwrap(), b"new");
        assert!(!candidate.exists());
    }

    #[test]
    fn failed_rename_preserves_both_files() {
        let dir = tempfile::tempdir().unwrap();
        let current = dir.path().join("ASTRAL.exe");
        let candidate = dir.path().join("staged.tmp");
        fs::write(&current, b"original").unwrap();
        fs::write(&candidate, b"new").unwrap();
        let original = fs::metadata(&current).unwrap().permissions();
        let mut locked = original.clone();
        locked.set_readonly(true);
        fs::set_permissions(&current, locked).unwrap();
        let result = replace(&current, &candidate);
        fs::set_permissions(&current, original).unwrap();
        assert!(result.is_err());
        assert_eq!(fs::read(&current).unwrap(), b"original");
        assert_eq!(fs::read(&candidate).unwrap(), b"new");
    }

    #[test]
    fn blocked_candidate_and_same_file_leave_names_intact() {
        let dir = tempfile::tempdir().unwrap();
        let current = dir.path().join("ASTRAL.exe");
        let candidate = dir.path().join("staged.tmp");
        fs::write(&current, b"original").unwrap();
        fs::write(&candidate, b"new").unwrap();
        let blocked = fs::OpenOptions::new().read(true).share_mode(0).open(&candidate).unwrap();
        assert!(replace(&current, &candidate).is_err());
        drop(blocked);
        assert!(replace(&current, &current).is_err());
        assert_eq!(fs::read(&current).unwrap(), b"original");
        assert_eq!(fs::read(&candidate).unwrap(), b"new");
    }
}

