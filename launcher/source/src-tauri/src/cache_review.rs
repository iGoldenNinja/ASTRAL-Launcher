//! Storage review for the selected, launcher-managed Windows cache. No delete
//! operation, no paths from the webview, no mutation during a review. Only
//! LARP's explicitly driver-scoped pipeline directories can be set aside.
use crate::{Launcher, Reply, astral, astral_session, config::Config, reply, settings_write};
use anyhow::{Context, Result, ensure};
use serde::Serialize;
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};
use tauri::{State, async_runtime};

#[derive(Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Inventory {
    build: String,
    path: PathBuf,
    shaders: u64,
    pipelines: u64,
    streaming: u64,
    images: u64,
    other: u64,
    partial: bool,
    folders: Vec<Offer>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct Offer {
    token: String,
    name: String,
    bytes: u64,
    version: String,
    installed: String,
    restoring: bool,
}

// Names match LARP 1.4's native Windows pipeline store. "blobs" and
// "blobs-pix" lack driver provenance and are never eligible, even on LARP.
const ASIDE: &str = "astral-held-";
const PREFIX: &str = "blobs-windows-v1-";
type Adapters = BTreeMap<String, u64>;

fn hex(text: &str, width: usize) -> bool {
    text.len() == width && text.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}

fn scope(name: &str) -> Option<(&str, u64, &str)> {
    let (adapter, rest) = name.strip_prefix(PREFIX)?.split_once('-')?;
    let (driver, mode) = rest.split_once('-')?;
    if !hex(adapter, 64) || !hex(driver, 16) || !matches!(mode, "plain" | "pix") {
        return None;
    }
    let driver = u64::from_str_radix(driver, 16).ok()?;
    (driver >> 48 != 0).then_some((adapter, driver, mode))
}

fn version(d: u64) -> String {
    format!("{}.{}.{}.{}", d >> 48, d >> 32 & 65535, d >> 16 & 65535, d & 65535)
}

fn blob_name(dir: &str, name: &str, folder: bool) -> bool {
    if folder {
        return dir.is_empty() && (hex(name, 2) || name == "repairs-v1");
    }
    if dir == "repairs-v1" {
        return hex(name, 32) || name == "pack.lock";
    }
    if !dir.is_empty() { return hex(dir, 2) && hex(name, 30); }
    if matches!(name, "verified-blobs-v1.bin" | "pack.lock") { return true; }
    name.strip_prefix("pack-").and_then(|s| s.split_once('.')).is_some_and(|(id, ext)|
        (4..=10).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_digit())
            && matches!(ext, "bin" | "idx"))
}

#[cfg(windows)]
mod native {
    use super::*;
    use std::os::windows::{ffi::OsStrExt, fs::{MetadataExt, OpenOptionsExt}, io::AsRawHandle};
    use windows::{core::{Interface, PCWSTR}, Win32::{
        Devices::Display::{DisplayConfigGetDeviceInfo, DISPLAYCONFIG_ADAPTER_NAME,
            DISPLAYCONFIG_DEVICE_INFO_GET_ADAPTER_NAME, DISPLAYCONFIG_DEVICE_INFO_HEADER},
        Foundation::HANDLE,
        Graphics::Dxgi::{CreateDXGIFactory1, DXGI_ADAPTER_FLAG_REMOTE, DXGI_ADAPTER_FLAG_SOFTWARE,
            DXGI_ERROR_NOT_FOUND, IDXGIDevice, IDXGIFactory1},
        Storage::FileSystem::{BY_HANDLE_FILE_INFORMATION, DELETE, FILE_FLAG_BACKUP_SEMANTICS,
            FILE_FLAG_OPEN_REPARSE_POINT, FILE_READ_ATTRIBUTES, FILE_RENAME_INFO, FileRenameInfo,
            GetDriveTypeW, GetFileInformationByHandle, SetFileInformationByHandle},
    }};

    // Compute the same per-device digest as windows_pipeline_identity in
    // LARP 1.4. Only a successful device-instance query can authorize a
    // move. Do not use a less specific model-name fallback for cleanup.
    pub(super) fn adapters() -> Option<Adapters> {
        let mut found = Adapters::new();
        // SAFETY: DXGI returns owned adapters. The display request is a
        // correctly sized output packet whose header is the first field.
        unsafe {
            let factory = CreateDXGIFactory1::<IDXGIFactory1>().ok()?;
            for i in 0..64 {
                let adapter = match factory.EnumAdapters1(i) {
                    Ok(a) => a,
                    Err(e) if e.code() == DXGI_ERROR_NOT_FOUND => return Some(found),
                    Err(_) => return None,
                };
                let desc = adapter.GetDesc1().ok()?;
                if desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 != 0 { continue; }
                if desc.Flags & DXGI_ADAPTER_FLAG_REMOTE.0 as u32 != 0
                    || desc.VendorId == 0 || desc.DeviceId == 0 { return None; }
                let mut packet = DISPLAYCONFIG_ADAPTER_NAME {
                    header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
                        r#type: DISPLAYCONFIG_DEVICE_INFO_GET_ADAPTER_NAME,
                        size: size_of::<DISPLAYCONFIG_ADAPTER_NAME>() as u32,
                        adapterId: desc.AdapterLuid, id: 0,
                    },
                    ..Default::default()
                };
                if DisplayConfigGetDeviceInfo(&mut packet.header) != 0 { return None; }
                let path = &packet.adapterDevicePath;
                let end = path.iter().position(|&u| u == 0).filter(|&n| n > 0)?;
                let mut hash = blake3::Hasher::new();
                for number in [desc.VendorId, desc.DeviceId, desc.SubSysId, desc.Revision] {
                    hash.update(&number.to_le_bytes());
                }
                for &unit in &path[..end] {
                    let normalized = u8::try_from(unit).map_or(unit, |u| u.to_ascii_lowercase() as u16);
                    hash.update(&normalized.to_le_bytes());
                }
                let driver = adapter.CheckInterfaceSupport(&IDXGIDevice::IID).ok()? as u64;
                if driver == 0 || found.insert(hash.finalize().to_string(), driver).is_some() {
                    return None;
                }
            }
        }
        None
    }

    pub(super) fn linked(meta: &fs::Metadata) -> bool { meta.file_attributes() & 0x400 != 0 }

    pub(super) fn pin(dir: &Path, rename: bool) -> Result<fs::File> {
        let file = fs::OpenOptions::new().access_mode(FILE_READ_ATTRIBUTES.0 | if rename { DELETE.0 } else { 0 })
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT.0 | FILE_FLAG_BACKUP_SEMANTICS.0)
            .share_mode(3) // no FILE_SHARE_DELETE while this directory is checked
            .open(dir)?;
        let meta = file.metadata()?;
        ensure!(meta.is_dir() && !linked(&meta), "Linked cache paths are excluded.");
        Ok(file)
    }

    pub(super) fn fixed(path: &Path) -> bool {
        use std::path::{Component, Prefix};
        if !matches!(path.components().next(), Some(Component::Prefix(p)) if matches!(p.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_))) {
            return false;
        }
        let Some(root) = path.ancestors().last() else { return false; };
        let wide: Vec<_> = root.as_os_str().encode_wide().chain([0]).collect();
        // SAFETY: the local volume root is NUL terminated. 3 = DRIVE_FIXED.
        unsafe { GetDriveTypeW(PCWSTR(wide.as_ptr())) == 3 }
    }

    // Reject hard links as well as reparse points. Include file identity
    // with timestamps so replacing a folder invalidates the old preview.
    pub(super) fn stamp(path: &Path, directory: bool, hash: &mut blake3::Hasher) -> Result<()> {
        let file = fs::OpenOptions::new().access_mode(FILE_READ_ATTRIBUTES.0)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT.0 | FILE_FLAG_BACKUP_SEMANTICS.0).open(path)?;
        let mut info = BY_HANDLE_FILE_INFORMATION::default();
        // SAFETY: the borrowed handle is live and info is a writable structure.
        unsafe { GetFileInformationByHandle(HANDLE(file.as_raw_handle()), &mut info)?; }
        ensure!(info.dwFileAttributes & 0x400 == 0 && (info.dwFileAttributes & 16 != 0) == directory
            && (directory || info.nNumberOfLinks == 1), "A linked or changed cache entry was detected.");
        for v in [info.dwVolumeSerialNumber, info.nFileIndexHigh, info.nFileIndexLow,
            info.ftLastWriteTime.dwHighDateTime, info.ftLastWriteTime.dwLowDateTime,
            info.nFileSizeHigh, info.nFileSizeLow] {
            hash.update(&v.to_le_bytes());
        }
        Ok(())
    }

    // Rename the exact directory handle inspected. A same-parent rename
    // with ReplaceIfExists=false cannot overwrite another driver's files.
    pub(super) fn rename(handle: &fs::File, to: &Path) -> Result<()> {
        let path: Vec<_> = to.as_os_str().encode_wide().collect();
        let len = size_of_val(path.as_slice());
        ensure!(len > 0 && len < 65536, "Cache path is too long.");
        let bytes = size_of::<FILE_RENAME_INFO>() + len;
        let mut storage = vec![0usize; bytes.div_ceil(size_of::<usize>())];
        let packet = storage.as_mut_ptr().cast::<FILE_RENAME_INFO>();
        // SAFETY: usize gives the struct's native pointer alignment. The
        // zeroed header means no replacement and a null root handle. The
        // flexible filename member has room for all 'len' bytes plus padding.
        unsafe {
            (*packet).FileNameLength = len as u32;
            std::ptr::copy_nonoverlapping(path.as_ptr(), (&raw mut (*packet).FileName).cast::<u16>(), path.len());
            SetFileInformationByHandle(HANDLE(handle.as_raw_handle()), FileRenameInfo, packet.cast(), bytes as u32)?;
        }
        Ok(())
    }
}


#[cfg(not(windows))]
mod native {
    use super::*;
    pub(super) fn adapters() -> Option<Adapters> { None }
    pub(super) fn fixed(_: &Path) -> bool { false }
    pub(super) fn linked(m: &fs::Metadata) -> bool { m.is_symlink() }
    pub(super) fn pin(_: &Path, _: bool) -> Result<fs::File> { anyhow::bail!("Windows only") }
    pub(super) fn stamp(_: &Path, _: bool, _: &mut blake3::Hasher) -> Result<()> { anyhow::bail!("Windows only") }
    pub(super) fn rename(_: &fs::File, _: &Path) -> Result<()> { anyhow::bail!("Windows only") }
}

// Count regular files without following links. An incomplete scan is
// read-only. Bound the traversal even when the folder layout is malformed.
fn bytes(entry: fs::DirEntry, budget: &mut usize, depth: u8) -> Result<u64> {
    ensure!(*budget > 0 && depth < 16, "Cache inventory limit reached.");
    *budget -= 1;
    let meta = entry.metadata()?;
    ensure!(!native::linked(&meta), "Linked cache entry.");
    if meta.is_file() {
        return Ok(meta.len());
    }
    ensure!(meta.is_dir(), "Unrecognized cache entry.");
    let _pin = native::pin(&entry.path(), false)?;
    let mut total = 0u64;
    for child in fs::read_dir(entry.path())? {
        total = total.saturating_add(bytes(child?, budget, depth + 1)?);
    }
    Ok(total)
}

fn chain(path: &Path) -> Result<Vec<fs::File>> {
    ensure!(
        path.is_absolute() && native::fixed(path)
            && !path.components().any(|s| matches!(s, std::path::Component::ParentDir)),
        "Storage review requires a local fixed drive."
    );
    let ancestors = path.ancestors().collect::<Vec<_>>();
    ancestors.into_iter().rev().skip(1).map(|d| native::pin(d, false)).collect()
}

// Only allow the old scope itself plus LARP's file names. Unknown
// sidecars, hard links and junctions all disqualify a folder.
fn inspect(dir: &Path, folder: &str, hash: &mut blake3::Hasher, budget: &mut usize) -> Result<u64> {
    native::stamp(dir, true, hash)?;
    let mut items = Vec::new();
    for e in fs::read_dir(dir)? {
        ensure!(*budget > 0, "Too many pipeline entries.");
        *budget -= 1;
        let name = e?.file_name().into_string().map_err(|_| anyhow::anyhow!("Unexpected pipeline name"))?;
        items.push(name);
    }
    items.sort_unstable();
    let mut count = 0u64;
    for name in items {
        let path = dir.join(&name);
        let meta = fs::symlink_metadata(&path)?;
        ensure!(
            !native::linked(&meta) && blob_name(folder, &name, meta.is_dir()),
            "An unrecognized file was found in this driver folder."
        );
        hash.update(name.as_bytes()).update(&[0]);
        if meta.is_dir() {
            let _pin = native::pin(&path, false)?;
            count = count.saturating_add(inspect(&path, &name, hash, budget)?);
        } else {
            ensure!(meta.is_file(), "Unexpected pipeline entry.");
            native::stamp(&path, false, hash)?;
            count = count.saturating_add(meta.len());
        }
    }
    Ok(count)
}

fn counterpart(name: &str) -> String {
    name.strip_prefix(ASIDE).map_or_else(|| format!("{ASIDE}{name}"), str::to_owned)
}

// An empty folder, a lock or an index alone is not evidence of a newer
// usable cache. Require a nonempty pack or an individual pipeline blob.
fn has_payload(active: &Path) -> Option<bool> {
    let _pin = native::pin(active, false).ok()?;
    let blob = |entry: &fs::DirEntry| {
        entry.metadata().is_ok_and(|m| m.is_file() && !native::linked(&m) && m.len() > 0)
    };
    for item in fs::read_dir(active).ok()? {
        let entry = item.ok()?;
        let raw = entry.file_name();
        let name = raw.to_str()?;
        if name.starts_with("pack-") && name.ends_with(".bin")
            && blob_name("", name, false) && blob(&entry) {
            return Some(true);
        }
        if hex(name, 2) {
            let _shard = native::pin(&entry.path(), false).ok()?;
            for item in fs::read_dir(entry.path()).ok()? {
                let file = item.ok()?;
                if hex(file.file_name().to_str()?, 30) && blob(&file) {
                    return Some(true);
                }
            }
        }
    }
    Some(false)
}

// The same GPU and mode must have a newer in-use scope. A driver rollback
// never makes the newer files eligible. An unknown or still installed
// driver cannot be set aside. Restoring never merges two directories.
fn offer(pipelines: &Path, name: &str, adapters: &Adapters) -> Option<Offer> {
    let restoring = name.starts_with(ASIDE);
    let (card, old, mode) = scope(name.strip_prefix(ASIDE).unwrap_or(name))?;
    let current = *adapters.get(card)?;
    let target = pipelines.join(counterpart(name));
    if fs::symlink_metadata(target).err()?.kind() != std::io::ErrorKind::NotFound {
        return None;
    }
    if !restoring {
        if old >= current || adapters.values().any(|&v| v == old) {
            return None;
        }
        let active = pipelines.join(format!("{PREFIX}{card}-{current:016x}-{mode}"));
        if !has_payload(&active)? {
            return None;
        }
    }
    let mut hash = blake3::Hasher::new();
    hash.update(pipelines.to_str()?.as_bytes())
        .update(&[0]).update(name.as_bytes()).update(&current.to_le_bytes());
    let mut budget = 500_000;
    let bytes = inspect(&pipelines.join(name), "", &mut hash, &mut budget).ok()?;
    if bytes == 0 {
        return None;
    }
    Some(Offer {
        token: hash.finalize().to_string(),
        name: name.to_owned(),
        bytes,
        version: version(old),
        installed: version(current),
        restoring,
    })
}

fn inventory(path: PathBuf, build: String, adapters: &Adapters) -> Result<Inventory> {
    let _chain = chain(&path).context("Review requires an existing cache without folder links.")?;
    let mut review = Inventory { path, build, ..Default::default() };
    let mut budget = 2_000_000;
    for item in fs::read_dir(&review.path)? {
        let entry = item?;
        let label = entry.file_name();
        let size = match bytes(entry, &mut budget, 0) {
            Ok(size) => size,
            Err(_) => {
                review.partial = true;
                continue;
            }
        };
        match label.to_str() {
            Some("shaders") => review.shaders = size,
            Some("pipelines") => review.pipelines = size,
            Some("dstorage") => review.streaming = size,
            Some("images") => review.images = size,
            _ => review.other = review.other.saturating_add(size),
        }
    }
    let dir = review.path.join("pipelines");
    if review.build == "larp" && !review.partial && !adapters.is_empty() && crate::save_import::plain_dir(&dir) {
        let _lock = native::pin(&dir, false)?;
        for entry in fs::read_dir(&dir)? {
            if let Some(name) = entry?.file_name().to_str()
                && let Some(item) = offer(&dir, name, adapters)
            {
                review.folders.push(item);
            }
        }
        review.folders.sort_by(|a, b| a.name.cmp(&b.name));
    }
    Ok(review)
}

fn apply<G>(review: &Inventory, token: &str, adapters: &Adapters, ready: impl FnOnce() -> Result<G>) -> Result<()> {
    const STALE: &str = "Cache or driver changed. Review storage again.";
    ensure!(review.build == "larp" && !review.partial, "{STALE}");
    let approved = review.folders.iter().find(|o| o.token == token).context(STALE)?;
    let parent = review.path.join("pipelines");
    let _pins = chain(&parent)?;
    let source = native::pin(&parent.join(&approved.name), true)?;
    let verify = offer(&parent, &approved.name, adapters).context(STALE)?;
    ensure!(verify.token == token, "{STALE}");
    let _ready = ready()?;
    native::rename(&source, &parent.join(counterpart(&approved.name)))
        .context("The driver folder is in use or could not be renamed.")
}

// An approval can only consume an offer returned by the last preview.
static PREVIEW: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

fn same_location(a: &Path, b: &Path) -> bool {
    // Match either native slash spelling from a saved profile. Traversal,
    // aliases and links never authorize another location.
    if a == b { return true; }
    let mut actual = a.components();
    b.components().all(|expected| actual.next().is_some_and(|part|
        part.as_os_str().eq_ignore_ascii_case(expected.as_os_str())))
        && actual.next().is_none()
        && matches!((a.canonicalize(), b.canonicalize()), (Ok(x), Ok(y)) if x == y)
}

fn selected(base: &Path) -> Result<(PathBuf, String, bool)> {
    // Config::load can migrate older profiles. A review never writes settings.
    let input = fs::read(base.join("launcher-config.json"))?;
    let config: Config = serde_json::from_slice(input.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&input))?;
    let build = astral::identify(base, &config)?;
    let caches = base.parent().context("Missing installation root.")?.join("caches");
    let managed = caches.join(&build);
    ensure!(
        same_location(&config.paths.cache_dir, &managed),
        "Storage review is limited to ASTRAL-managed caches. Use Open shader cache for a custom location."
    );
    let can_move = build == "larp" && astral::builds(base)?.iter().all(|b| {
        same_location(&b.paths.cache_dir, &caches.join(&b.id))
    });
    Ok((managed, build, can_move))
}

fn read_review(state: &Launcher, approval: Option<String>) -> Result<Inventory> {
    let _guard = state.operations.try_lock()
        .map_err(|_| anyhow::anyhow!("Finish the current operation first."))?;
    let idle = || -> Result<()> {
        ensure!(
            !state.runner.busy() && astral_session::external_game().is_none(),
            "Close the game before reviewing storage."
        );
        Ok(())
    };
    idle()?;
    let _gate = crate::updater::lock_install()?;
    let offers = std::mem::take(&mut *PREVIEW.lock().unwrap());
    if let Some(token) = &approval {
        ensure!(offers.contains(token), "Review the cache folder before changing it.");
    }
    let (path, id, can_move) = selected(&state.base)?;
    let adapters = if can_move { native::adapters().unwrap_or_default() } else { Adapters::new() };
    let review = inventory(path, id, &adapters)?;
    if let Some(token) = &approval {
        apply(&review, token, &adapters, || {
            // Hold the settings lock only across the final checks and rename.
            let settings = settings_write(&state.settings_io).map_err(anyhow::Error::msg)?;
            ensure!(
                selected(&state.base)? == (review.path.clone(), review.build.clone(), true),
                "Selected cache changed."
            );
            ensure!(native::adapters().as_ref() == Some(&adapters), "Driver identification changed.");
            idle()?;
            Ok(settings)
        })?;
    } else {
        *PREVIEW.lock().unwrap() = review.folders.iter().map(|o| o.token.clone()).collect();
    }
    Ok(review)
}

#[tauri::command]
pub(crate) async fn cache_inventory(state: State<'_, Launcher>) -> Reply<Inventory> {
    let state = state.inner().clone();
    async_runtime::spawn_blocking(move || reply(read_review(&state, None)))
        .await.map_err(|e| e.to_string())?
}

#[tauri::command]
pub(crate) async fn cache_quarantine(state: State<'_, Launcher>, token: String) -> Reply<()> {
    let state = state.inner().clone();
    async_runtime::spawn_blocking(move || reply(read_review(&state, Some(token)).map(|_| ())))
        .await.map_err(|e| e.to_string())?
}


#[cfg(all(test, windows))]
mod tests {
    use super::*;

    const OLD: u64 = 0x00200000000f1c66;
    const CURRENT: u64 = 0x00200000000f1c67;

    fn fixture() -> (tempfile::TempDir, PathBuf, String, Adapters) {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join("pipelines");
        let card = "a".repeat(64);
        let old = format!("{PREFIX}{card}-{OLD:016x}-plain");
        let current = format!("{PREFIX}{card}-{CURRENT:016x}-plain");
        for name in [&old, &current] {
            fs::create_dir_all(dir.join(name)).unwrap();
            fs::write(dir.join(name).join("pack-0001.bin"), b"test").unwrap();
        }
        fs::create_dir_all(dir.join("blobs")).unwrap();
        fs::write(dir.join("blobs/keep"), b"generic").unwrap();
        (root, dir, old, Adapters::from([(card, CURRENT)]))
    }

    #[test]
    fn storage_review_understands_local_path_spelling_without_traversal() {
        let root = tempfile::tempdir().unwrap();
        let location = root.path().join("caches").join("larp");
        fs::create_dir_all(&location).unwrap();
        assert!(same_location(&root.path().join("caches/larp"), &location));
        assert!(!same_location(&location.join("..").join("larp"), &location));
        assert!(!same_location(&root.path().join("backup/larp"), &location));
    }

    #[test]
    fn active_generic_unknown_hybrid_and_newer_are_protected() {
        let (root, dir, old, mut adapters) = fixture();
        let read = |drivers: &Adapters| inventory(root.path().into(), "larp".into(), drivers).unwrap();
        let report = read(&adapters);
        assert_eq!(report.folders.len(), 1);
        assert_eq!(report.pipelines, 15);
        assert_eq!(report.folders[0].name, old);
        assert_eq!(report.folders[0].bytes, 4);
        assert_eq!(version(CURRENT), "32.0.15.7271");
        for id in ["fork", "vodka"] {
            assert!(inventory(root.path().into(), id.into(), &adapters).unwrap().folders.is_empty());
        }
        assert!(read(&Adapters::new()).folders.is_empty());
        assert!(read(&Adapters::from([("b".repeat(64), CURRENT)])).folders.is_empty());
        assert!(read(&Adapters::from([("a".repeat(64), OLD)])).folders.is_empty());
        adapters.insert("c".repeat(64), OLD);
        assert!(read(&adapters).folders.is_empty());
        adapters.remove(&"c".repeat(64));
        fs::write(dir.join(&old).join("save.dat"), b"preserve").unwrap();
        assert!(read(&adapters).folders.is_empty());
        for bad in ["blobs", "blobs-pix", &old.to_uppercase(), &format!("{old}/.."), &old.replace("-plain", "-other")] {
            assert!(scope(bad).is_none());
        }
    }

    #[test]
    fn current_bucket_needs_actual_payload_in_same_mode() {
        let (_root, dir, old, adapters) = fixture();
        let current = format!("{PREFIX}{}-{CURRENT:016x}-plain", "a".repeat(64));
        let active = dir.join(&current);
        fs::rename(&active, dir.join(current.replace("-plain", "-pix"))).unwrap();
        assert!(offer(&dir, &old, &adapters).is_none());
        fs::create_dir(&active).unwrap();
        fs::write(active.join("verified-blobs-v1.bin"), b"index").unwrap();
        assert!(offer(&dir, &old, &adapters).is_none());
        fs::create_dir(active.join("aa")).unwrap();
        fs::write(active.join("aa").join("c".repeat(30)), b"shard").unwrap();
        assert!(offer(&dir, &old, &adapters).is_some());
    }

    #[test]
    fn preview_round_trip_requires_confirmation_and_preserves_shared_files() {
        let (root, dir, old, adapters) = fixture();
        let held = counterpart(&old);
        let read = || inventory(root.path().into(), "larp".into(), &adapters).unwrap();
        let before = read();
        let token = &before.folders[0].token;
        assert!(apply(&before, "../unrelated", &adapters, || Ok(())).is_err());
        assert!(apply(&before, token, &adapters, || -> Result<()> { anyhow::bail!("game started") }).is_err());
        assert!(dir.join(&old).is_dir() && !dir.join(&held).exists());
        apply(&before, token, &adapters, || Ok(())).unwrap();
        assert!(dir.join(&held).is_dir() && !dir.join(&old).exists());
        let after = read();
        assert_eq!(after.folders.len(), 1);
        assert!(after.folders[0].restoring);
        assert!(apply(&after, token, &adapters, || Ok(())).is_err());
        apply(&after, &after.folders[0].token, &adapters, || Ok(())).unwrap();
        assert_eq!(fs::read(dir.join(&old).join("pack-0001.bin")).unwrap(), b"test");
        assert_eq!(fs::read(dir.join("blobs/keep")).unwrap(), b"generic");
    }

    #[test]
    fn no_overwrite_or_move_after_driver_or_directory_changes() {
        let (root, dir, old, adapters) = fixture();
        let before = inventory(root.path().into(), "larp".into(), &adapters).unwrap();
        let token = &before.folders[0].token;
        assert!(apply(&before, token, &Adapters::new(), || Ok(())).is_err());
        // Simulate a destination appearing after all preview checks.
        let target = dir.join(counterpart(&old));
        assert!(apply(&before, token, &adapters, || {
            fs::create_dir(&target)?;
            fs::write(target.join("keep"), b"survivor")?;
            Ok(())
        }).is_err());
        assert_eq!(fs::read(target.join("keep")).unwrap(), b"survivor");
        assert!(dir.join(&old).is_dir());
    }

    #[test]
    fn stale_preview_and_hard_links_cannot_move() {
        let (root, dir, old, adapters) = fixture();
        let before = inventory(root.path().into(), "larp".into(), &adapters).unwrap();
        let token = &before.folders[0].token;
        let other = dir.join(&old).join("pack-0002.bin");
        fs::write(&other, b"extra").unwrap();
        assert!(apply(&before, token, &adapters, || Ok(())).is_err());
        fs::hard_link(&other, root.path().join("shared")).unwrap();
        assert!(offer(&dir, &old, &adapters).is_none());
        assert!(other.is_file());
    }
}
