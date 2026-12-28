//! Offline preparation only. Inspired by LarpCity #1406 and #1486.
//! A name and size alone cannot tell whether an edited archive has shaders.
//! Only reuse a confirmed empty read from this scanner on the same local file.

use std::borrow::Cow;
use std::fs::File;
use std::io;
use std::path::{Path, PathBuf};

use super::super::{Fingerprints, MAX_FILE, discovery, load_fingerprints, save_fingerprints};

const INDEX: &str = "astral-discovery-v1.bin";
const LIMIT: usize = 4096;
const MIN_ARCHIVE: u64 = 16 << 20;
const GAME: &str = "game_scarlett_master.exe";

#[derive(Debug)]
pub(super) struct Index {
    path: PathBuf,
    scope: blake3::Hash,
    prior: Fingerprints,
    reuse: bool,
    next: Fingerprints,
    hits: usize,
    bytes: u64,
}

impl Index {
    pub(super) fn open(paths: &[PathBuf], cache: Option<&Path>) -> Option<Self> {
        let force = std::env::var_os("ASTRAL_RESCAN_ARCHIVES").is_some_and(|s| s == "1");
        let [root] = paths else { return None };
        Self::load(root, cache?, force)
    }

    fn load(root: &Path, cache: &Path, force: bool) -> Option<Self> {
        // Keep standalone files, custom input sets and unidentified titles on full discovery.
        let output = cache.join("shaders");
        if !root.symlink_metadata().ok()?.is_dir() {
            return None;
        }
        let root = root.canonicalize().ok()?;
        if root == cache.canonicalize().ok()? || root == output.canonicalize().ok()? {
            return None;
        }
        let title = local_file(&root.join(GAME))?;
        let mut hasher = blake3::Hasher::new();
        hasher.update(INDEX.as_bytes());
        hasher.update(env!("CARGO_PKG_VERSION").as_bytes());
        hasher.update(include_bytes!("../discovery.rs"));
        hasher.update(include_bytes!("../../../../../crates/larp-game/src/sgd5.rs"));
        hasher.update(include_bytes!("../../../../../crates/larp-shader/src/dxbc.rs"));
        hasher.update(&identity(&title)?);
        let scope = hasher.finalize();
        let path = output.join(INDEX);
        let prior = match path.symlink_metadata() {
            Ok(m) if m.is_file() && m.len() <= (64 + 32 * LIMIT) as u64 => {
                load_fingerprints(&path, scope)
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => Fingerprints::new(),
            _ => return None,
        };
        Some(Self {
            path,
            scope,
            prior,
            reuse: !force,
            next: Fingerprints::new(),
            hits: 0,
            bytes: 0,
        })
    }

    // The caller owns the transaction. Never save on drop, failed workers,
    // a cancelled queue or an empty preparation.
    pub(super) fn finish(self) {
        println!(
            "discovery    {} empty archives reused ({} bytes), {} recorded",
            self.hits, self.bytes, self.next.len()
        );
        if self.next != self.prior
            && let Err(error) = save_fingerprints(&self.path, self.scope, &self.next)
        {
            tracing::warn!(%error, "could not save offline shader discovery index");
        }
    }
}

fn candidate(path: &Path) -> Option<(File, u64, [u8; 32])> {
    let ext = path.extension()?;
    if !(ext.eq_ignore_ascii_case("ttpf") || ext.eq_ignore_ascii_case("rpf"))
        || path.file_name()?.eq_ignore_ascii_case("shaders.rpf")
    {
        return None;
    }
    let file = local_file(path)?;
    let len = file.metadata().ok()?.len();
    if !(MIN_ARCHIVE..=MAX_FILE).contains(&len) {
        return None;
    }
    let key = identity(&file)?;
    Some((file, len, key))
}

pub(super) fn visit(
    pending: &mut Option<Index>,
    path: &Path,
    mut emit: impl FnMut(Cow<'_, [u8]>) -> bool,
) -> io::Result<()> {
    let Some(index) = pending else {
        return discovery::visit(path, emit);
    };
    let Some((mut file, len, key)) = candidate(path) else {
        return discovery::visit(path, emit);
    };
    if index.reuse && index.prior.contains(&key) {
        if index.next.len() < LIMIT {
            index.next.insert(key);
        }
        index.hits += 1;
        index.bytes = index.bytes.saturating_add(len);
        return Ok(());
    }

    // Inspect every occurrence before deduplication. Even an archive of
    // duplicates must still be read when the other source disappears.
    let mut empty = true;
    let complete = discovery::scan(&mut file, len as usize, |bytes| {
        empty = false;
        emit(bytes)
    })?;
    if !complete || identity(&file) != Some(key) {
        *pending = None;
    } else if empty && index.next.len() < LIMIT {
        index.next.insert(key);
    }
    Ok(())
}

#[cfg(not(windows))]
fn local_file(_: &Path) -> Option<File> {
    None
}

#[cfg(not(windows))]
fn identity(_: &File) -> Option<[u8; 32]> {
    None
}

#[cfg(windows)]
fn local_file(path: &Path) -> Option<File> {
    use std::os::windows::fs::OpenOptionsExt;
    // Read, deny writes and renames, and open the reparse point itself
    // so identity() can refuse it. On a sharing conflict, read normally.
    File::options()
        .read(true)
        .share_mode(1) // FILE_SHARE_READ
        .custom_flags(0x0020_0000) // FILE_FLAG_OPEN_REPARSE_POINT
        .open(path)
        .ok()
}

#[cfg(windows)]
fn identity(file: &File) -> Option<[u8; 32]> {
    use std::ffi::c_void;
    use std::os::windows::io::AsRawHandle;
    use std::ptr::null_mut;

    #[repr(C)]
    #[derive(Default)]
    struct Basic {
        created: i64,
        accessed: i64,
        written: i64,
        changed: i64,
        attributes: u32,
    }
    #[repr(C)]
    #[derive(Default)]
    struct Id {
        volume: u64,
        file_id: [u8; 16],
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetFileInformationByHandleEx(
            handle: *mut c_void, class: i32, out: *mut c_void, size: u32,
        ) -> i32;
        fn GetVolumeInformationByHandleW(
            handle: *mut c_void, label: *mut u16, label_len: u32, serial: *mut u32,
            max_component: *mut u32, flags: *mut u32, fs: *mut u16, fs_len: u32,
        ) -> i32;
        fn GetFinalPathNameByHandleW(
            handle: *mut c_void, out: *mut u16, len: u32, flags: u32,
        ) -> u32;
    }
    let handle = file.as_raw_handle();
    let mut basic = Basic::default();
    let mut id = Id::default();
    let mut fs = [0u16; 16];
    let mut name = [0u16; 1024];
    // SAFETY: file owns the handle. The structures match FileBasicInfo (0)
    // and FileIdInfo (18), with output buffers live through each call.
    let len = unsafe {
        let basic_size = size_of::<Basic>() as u32;
        let id_size = size_of::<Id>() as u32;
        if GetFileInformationByHandleEx(handle, 0, (&raw mut basic).cast(), basic_size) == 0
            || GetFileInformationByHandleEx(handle, 18, (&raw mut id).cast(), id_size) == 0
            || GetVolumeInformationByHandleW(
                handle,
                null_mut(),
                0,
                null_mut(),
                null_mut(),
                null_mut(),
                fs.as_mut_ptr(),
                fs.len() as u32,
            ) == 0
        {
            return None;
        }
        // VOLUME_NAME_GUID requires a local volume, rejecting remote shares.
        GetFinalPathNameByHandleW(handle, name.as_mut_ptr(), name.len() as u32, 1) as usize
    };
    if len == 0
        || len >= name.len()
        || !name[..len].iter().copied().take(11).eq(r"\\?\Volume{".encode_utf16())
        || !fs.iter().copied().take(5).eq("NTFS\0".encode_utf16())
        || basic.attributes & 0x410 != 0 // directory or reparse point
        || basic.created <= 0
        || basic.changed <= 0
        || basic.written <= 0
        || id.volume == 0
        || id.file_id == [0; 16]
    {
        return None;
    }
    let mut h = blake3::Hasher::new();
    for unit in &name[..len] {
        h.update(&unit.to_le_bytes());
    }
    h.update(&id.volume.to_le_bytes());
    h.update(&id.file_id);
    h.update(&basic.created.to_le_bytes());
    h.update(&basic.changed.to_le_bytes());
    h.update(&basic.written.to_le_bytes());
    h.update(&file.metadata().ok()?.len().to_le_bytes());
    Some(*h.finalize().as_bytes())
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use std::fs;
    use std::io::{Seek, SeekFrom, Write};

    struct Fixture {
        root: PathBuf,
        game: PathBuf,
        cache: PathBuf,
        archive: PathBuf,
    }

    impl Fixture {
        fn new() -> io::Result<Self> {
            let nonce = std::time::UNIX_EPOCH.elapsed().unwrap().as_nanos();
            let name = format!("discovery-{}-{nonce}", std::process::id());
            let root = std::env::temp_dir().join(name);
            fs::create_dir(&root)?;
            let game = root.join("game");
            let cache = root.join("cache");
            let archive = game.join("world.TTPF");
            fs::create_dir(&game)?;
            fs::create_dir_all(cache.join("shaders"))?;
            fs::write(game.join(GAME), b"fixture")?;
            File::create_new(&archive)?.set_len(MIN_ARCHIVE)?;
            Ok(Self { root, game, cache, archive })
        }

        fn load(&self, force: bool) -> Option<Index> {
            Index::load(&self.game, &self.cache, force)
        }

        fn learn_empty(&self) -> io::Result<()> {
            let mut pending = self.load(false);
            visit(&mut pending, &self.archive, |_| panic!("unexpected shader"))?;
            let index = pending.unwrap();
            assert_eq!((index.hits, index.next.len()), (0, 1));
            index.finish();
            Ok(())
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.root);
        }
    }

    fn shader() -> [u8; 32] {
        let mut dxbc = [0; 32];
        dxbc[..4].copy_from_slice(b"DXBC");
        dxbc[24] = 32;
        dxbc
    }

    #[test]
    fn edits_and_replacements_with_restored_mtime_are_rescanned() -> io::Result<()> {
        for replace in [false, true] {
            let f = Fixture::new()?;
            if identity(&File::open(&f.archive)?).is_none() {
                // A non-NTFS temporary directory cannot exercise reuse.
                assert!(f.load(false).is_none());
                continue;
            }
            f.learn_empty()?;
            let mut hot = f.load(false);
            visit(&mut hot, &f.archive, |_| unreachable!())?;
            assert_eq!(hot.unwrap().hits, 1);

            let previous = fs::metadata(&f.archive)?.modified()?;
            if replace {
                fs::rename(&f.archive, f.root.join("original"))?;
                File::create_new(&f.archive)?.set_len(MIN_ARCHIVE)?;
            }
            let mut writer = File::options().write(true).open(&f.archive)?;
            writer.seek(SeekFrom::Start((1 << 20) - 2))?;
            writer.write_all(&shader())?;
            writer.set_modified(previous)?;
            drop(writer);
            assert_eq!(fs::metadata(&f.archive)?.modified()?, previous);
            let mut changed = f.load(false);
            let mut count = 0;
            visit(&mut changed, &f.archive, |bytes| {
                assert_eq!(bytes.as_ref(), &shader());
                count += 1;
                true
            })?;
            let next = changed.unwrap();
            assert_eq!((count, next.hits, next.next.len()), (1, 0, 0));
            next.finish();
            assert!(f.load(false).unwrap().prior.is_empty());
        }
        Ok(())
    }

    #[test]
    fn failed_scans_do_not_commit_and_unusable_indices_start_cold() -> io::Result<()> {
        let f = Fixture::new()?;
        assert!(Index::open(&[], Some(&f.cache)).is_none());
        assert!(Index::open(std::slice::from_ref(&f.archive), Some(&f.cache)).is_none());
        if identity(&File::open(&f.archive)?).is_none() {
            assert!(f.load(false).is_none());
            return Ok(());
        }

        let mut interrupted = f.load(false);
        visit(&mut interrupted, &f.archive, |_| unreachable!())?;
        drop(interrupted);
        let path = f.cache.join("shaders").join(INDEX);
        assert!(!path.exists());
        f.learn_empty()?;
        let mut forced = f.load(true);
        visit(&mut forced, &f.archive, |_| unreachable!())?;
        assert_eq!(forced.unwrap().hits, 0);
        let writer = File::options().write(true).open(&f.archive)?;
        assert!(candidate(&f.archive).is_none());
        drop(writer);
        let previous = fs::read(&path)?;
        fs::write(&path, b"damaged")?;
        assert!(f.load(false).unwrap().prior.is_empty());
        fs::write(&path, previous)?;
        fs::write(f.game.join(GAME), b"another fixture")?;
        assert!(f.load(false).unwrap().prior.is_empty());
        Ok(())
    }

    #[test]
    fn duplicates_and_cancelled_work_never_become_empty_hits() -> io::Result<()> {
        let f = Fixture::new()?;
        if identity(&File::open(&f.archive)?).is_none() {
            assert!(f.load(false).is_none());
            return Ok(());
        }
        let primary = f.game.join("shaders.rpf");
        for path in [&primary, &f.archive] {
            fs::write(path, shader())?;
            File::options().write(true).open(path)?.set_len(MIN_ARCHIVE)?;
        }
        assert!(candidate(&primary).is_none());
        let other = f.game.join("other.rpf");
        File::create_new(&other)?.set_len(MIN_ARCHIVE)?;
        let read = || {
            let mut ids = Vec::new();
            let (unique, _, index) = super::super::scan(
                std::slice::from_ref(&f.game),
                Some(&f.cache),
                |bytes, _, _| {
                    ids.push(bytes);
                    Ok(())
                },
                |_, _| {},
            )
            .unwrap();
            assert_eq!(unique, 1);
            assert_eq!(ids, [shader()]);
            let index = index.unwrap();
            assert_eq!(index.next.len(), 1);
            index.finish();
        };
        read();
        fs::remove_file(primary)?;
        read();

        let index_file = f.cache.join("shaders").join(INDEX);
        let prior = fs::read(&index_file)?;
        let mut interrupted = f.load(false);
        visit(&mut interrupted, &f.archive, |_| false)?;
        assert!(interrupted.is_none());
        assert_eq!(fs::read(&index_file)?, prior);
        Ok(())
    }
}
