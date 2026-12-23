//! Shared saves are a private copy. Neither a junction nor a game write is ever
//! installed in a registered profile. A missing or redirected pool is an error.
use crate::{save_import::{self, TITLE, copy_tree, plain_dir, story_date, validate_staged_saves}, settings};
use anyhow::{Context, Result, ensure};
use std::{collections::BTreeMap, fs, io, path::{Path, PathBuf}, time::{SystemTime, UNIX_EPOCH}};

const IDS: [&str; 3] = ["vodka", "fork", "larp"];
const MODE_FILE: &str = "save-mode.txt";

pub(crate) fn enabled(base: &Path) -> Result<bool> {
    match fs::read_to_string(base.join(MODE_FILE)) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(true),
        Err(e) => Err(e.into()),
        Ok(value) => match value.trim() {
            "shared" => Ok(true),
            "separate" => Ok(false),
            _ => anyhow::bail!("Unknown save mode. Select Shared or Separate saves again."),
        },
    }
}

pub(crate) fn set_enabled(base: &Path, enabled: bool) -> Result<()> {
    if enabled {
        initialize(base)?;
    }
    settings::atomic_write(&base.join(MODE_FILE), if enabled { b"shared" } else { b"separate" })
}

fn pool(base: &Path) -> PathBuf {
    base.join("shared-play")
}

pub(crate) fn data_dir(base: &Path) -> PathBuf {
    pool(base).join("data")
}

fn saves(data: &Path) -> PathBuf {
    data.join(TITLE).join("saves")
}

fn require_dir(dir: &Path) -> Result<()> {
    ensure!(plain_dir(dir), "Missing or redirected save folder: {}", dir.display());
    Ok(())
}

fn isolated_profile(base: &Path, id: &str) -> Result<PathBuf> {
    ensure!(IDS.contains(&id), "Unknown build");
    let profiles = base.join("profiles");
    let profile = profiles.join(id);
    require_dir(&profiles)?;
    require_dir(&profile)?;
    require_dir(&profile.join("data"))?;
    require_dir(&profile.join("data").join(TITLE))?;
    Ok(profile)
}

fn baseline(root: &Path, id: &str) -> PathBuf {
    root.join("backups").join("initial").join(id)
}

// A slot can use a legacy directory or a hashed name. Compare the logical
// slot including its account/title, never just the directory spelling.
fn story_paths(tree: &Path) -> Result<BTreeMap<PathBuf, PathBuf>> {
    let mut slots = BTreeMap::new();
    for profile in fs::read_dir(tree)? {
        let profile = profile?;
        if !profile.file_type()?.is_dir() { continue; }
        for title in fs::read_dir(profile.path())? {
            let title = title?;
            if !title.file_type()?.is_dir() { continue; }
            for entry in fs::read_dir(title.path())? {
                let entry = entry?;
                if story_date(&entry).is_none() { continue; }
                let file = entry.file_name();
                let Some(name) = file.to_str().and_then(|s| s.split('~').next()) else { continue };
                let Some(digits) = name.strip_prefix("SARC") else { continue };
                if digits.len() != 4 || !digits.bytes().all(|b| b.is_ascii_digit()) { continue; }
                let parent = PathBuf::from(profile.file_name()).join(title.file_name());
                ensure!(slots.insert(parent.join(name), parent.join(file)).is_none(), "Ambiguous save slot {}", entry.path().display());
            }
        }
    }
    Ok(slots)
}

fn is_auto(slot: &Path) -> bool {
    slot.file_name().is_some_and(|s| s == "SARC0015")
}

// Seed once. Never rewrite a container name/manifest to make a colliding
// manual slot appear elsewhere. Its exact original remains importable.
fn seed(root: &Path) -> Result<()> {
    let mut sources = Vec::new();
    for id in IDS {
        let tree = saves(&baseline(root, id));
        validate_staged_saves(&tree)?;
        sources.push((id, tree.clone(), story_paths(&tree)?));
    }
    let primary = sources.iter().position(|(_,_,slots)| slots.keys().any(|s| !is_auto(s)))
        .or_else(|| sources.iter().position(|(_,_,slots)| !slots.is_empty()))
        .unwrap_or(0);
    let (first, from, slots) = &sources[primary];
    let dest = saves(&root.join("data"));
    fs::create_dir_all(dest.parent().unwrap())?;
    copy_tree(from, &dest)?;
    let mut report = format!("Starting profile: {first}\nOriginal saves from each build: backups/initial/<build>\n");
    let mut owners = BTreeMap::new();
    let has_manual = slots.keys().any(|s| !is_auto(s));
    for (slot, path) in slots {
        if is_auto(slot) && has_manual {
            // Keep the full original in the initial backup. Avoid loading its
            // autosave ahead of the user's chosen manual save on first play.
            let excluded = root.join("backups").join("initial-auto").join(path);
            fs::create_dir_all(excluded.parent().unwrap())?;
            fs::rename(dest.join(path), excluded)?;
            // A migrated legacy auto can coexist with the committed version.
            // Do not let it become active again when the committed copy moves.
            if slot != path && dest.join(slot).try_exists()? {
                fs::rename(dest.join(slot), root.join("backups/initial-auto").join(slot))?;
            }
            report.push_str(&format!("{}: initial autosave archived\n", slot.display()));
        } else {
            owners.insert(slot.clone(), *first);
        }
    }
    for (id, source, other) in &sources {
        if id == first { continue; }
        for (slot, path) in other {
            if is_auto(slot) { continue; }
            if let Some(owner) = owners.get(slot) {
                report.push_str(&format!("{}: kept {owner}, overlapping {id} slot retained in backups/initial/{id}\n", slot.display()));
                continue;
            }
            let to = dest.join(path);
            fs::create_dir_all(to.parent().unwrap())?;
            copy_tree(&source.join(path), &to)?;
            owners.insert(slot.clone(), *id);
        }
    }
    for (slot, id) in owners {
        report.push_str(&format!("{}: {id}\n", slot.display()));
    }
    validate_staged_saves(&dest)?;
    fs::write(root.join("initial-saves.txt"), report)?;
    Ok(())
}

pub(crate) fn initialize(base: &Path) -> Result<()> {
    let root = pool(base);
    if !root.try_exists()? {
        // Publish all the copies together. No junctions exist while staging,
        // and a failed copy/validation leaves the registered profiles unchanged.
        let staging = tempfile::tempdir_in(base)?;
        for id in IDS {
            let source = isolated_profile(base, id)?;
            let working = staging.path().join(id);
            copy_tree(&source, &working).with_context(|| format!("Copying {id} profile"))?;
            let old = saves(&working.join("data"));
            let backup = saves(&baseline(staging.path(), id));
            fs::create_dir_all(backup.parent().unwrap())?;
            if old.try_exists()? {
                require_dir(&old)?;
                fs::rename(old, backup)?;
            } else {
                fs::create_dir(&backup)?;
            }
        }
        seed(staging.path())?;
        fs::rename(staging.path(), &root).context("Installing the shared save pool")?;
    }
    require_dir(&root)?;
    require_dir(&root.join("backups"))?;
    require_dir(&data_dir(base))?;
    require_dir(&data_dir(base).join(TITLE))?;
    require_dir(&saves(&data_dir(base)))?;
    Ok(())
}

pub(crate) fn reseed(base: &Path, id: &str) -> Result<String> {
    ensure!(enabled(base)?, "Enable shared saves before replacing them.");
    let source = isolated_profile(base, id)?.join("data");
    initialize(base)?;
    save_import::import_saves(&source, &data_dir(base))
}

// mklink /J uses a directory junction on the same volume and needs neither
// administrator rights nor Developer Mode. No user path enters the command.
// Resolve the target from the new working title folder, never from a profile.
#[cfg(windows)]
fn create_link(title: &Path, _: &Path) -> Result<()> {
    let system = std::env::var_os("SystemRoot").context("Windows system folder unavailable")?;
    let status = crate::process::command(PathBuf::from(system).join("System32").join("cmd.exe"))
        .current_dir(title)
        .args(["/D", "/C", "mklink", "/J", "saves", r"..\..\..\data\7952987A\saves"])
        .output()?;
    ensure!(status.status.success(), "Could not connect shared saves. Use a local NTFS volume or select separate saves. {}", String::from_utf8_lossy(&status.stderr).trim());
    Ok(())
}

#[cfg(not(windows))]
fn create_link(title: &Path, target: &Path) -> Result<()> {
    std::os::unix::fs::symlink(target, title.join("saves"))?;
    Ok(())
}

fn connect(base: &Path, id: &str) -> Result<PathBuf> {
    let working = pool(base).join(id);
    let data = working.join("data");
    let title = data.join(TITLE);
    for folder in [&working, &data, &title] {
        require_dir(folder)?;
    }
    let target = saves(&data_dir(base));
    let link = title.join("saves");
    match fs::symlink_metadata(&link) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => create_link(&title, &target)?,
        Err(e) => return Err(e.into()),
        Ok(_) => {}
    }
    ensure!(link.canonicalize().ok().as_ref() == Some(&target.canonicalize()?),
        "Shared saves point to a different folder. Check {} or select separate saves.", link.display());
    Ok(data)
}

// Only completed, marked automatic copies participate in rotation. Initial,
// import, legacy and manual backups do not share this ownership convention.
const SESSION_LIMIT: usize = 10;
const SESSION_BUDGET: u64 = 2 * 1024 * 1024 * 1024;
const RECOVERY_FLOOR: usize = 2;
const SESSION_MARKER: &str = ".astral-session-v1.json";

#[derive(PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Session {
    folder: String,
    id: String,
    stamp: u64,
    bytes: u64,
    sha256: String,
}

#[derive(serde::Serialize)]
struct SessionIndex {
    path: PathBuf,
    limit: usize,
    sessions: Vec<Session>,
}

fn plain_entry(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x400 != 0 { return false; } // NTFS reparse point
    }
    !meta.is_symlink() && (meta.is_dir() || meta.is_file())
}

fn session_record(path: &Path) -> Result<Option<Session>> {
    let Some(name) = path.file_name().and_then(|name| name.to_str()) else { return Ok(None) };
    if !name.starts_with("astral-v1-") { return Ok(None); }
    let dir = fs::symlink_metadata(path)?;
    if !dir.is_dir() || !plain_entry(&dir) { return Ok(None); }
    let marker = path.join(SESSION_MARKER);
    let meta = match fs::symlink_metadata(&marker) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        other => other?,
    };
    if !plain_entry(&meta) || !meta.is_file() || meta.len() > 1024 { return Ok(None); }
    let Ok(record) = serde_json::from_slice::<Session>(&fs::read(marker)?) else { return Ok(None) };
    let prefix = format!("astral-v1-{}-before-{}-", record.stamp, record.id);
    if name != record.folder || !IDS.contains(&record.id.as_str())
        || !name.strip_prefix(&prefix).is_some_and(|s| s.len() == 8 && s.bytes().all(|b| b.is_ascii_alphanumeric()))
        || record.sha256.len() != 64 || !record.sha256.bytes().all(|b| b.is_ascii_hexdigit())
    {
        return Ok(None);
    }
    Ok(Some(record))
}

fn inventory(base: &Path) -> Result<SessionIndex> {
    inventory_at(&pool(base))
}

fn inventory_at(root: &Path) -> Result<SessionIndex> {
    let path = root.join("backups");
    let mut sessions = Vec::new();
    if !matches!(fs::symlink_metadata(&root), Err(e) if e.kind() == io::ErrorKind::NotFound) {
        require_dir(&root)?;
        require_dir(&path)?;
        for entry in fs::read_dir(&path)? {
            if let Some(record) = session_record(&entry?.path())? {
                sessions.push(record);
            }
        }
        sessions.sort_by_key(|r| std::cmp::Reverse(r.stamp));
    }
    Ok(SessionIndex { path, limit: SESSION_LIMIT, sessions })
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct BackupInventory {
    #[serde(flatten)]
    index: SessionIndex,
    byte_limit: u64,
    total_bytes: u64,
    automatic_bytes: u64,
    incomplete: bool,
}

// Logical file sizes, including markers. This reader never follows a junction.
// Account for whatever is readable and label partial totals explicitly.
fn measure_tree(root: &Path) -> (u64, bool) {
    let mut bytes = 0u64;
    let mut incomplete = false;
    let mut pending = vec![root.to_owned()];
    while let Some(path) = pending.pop() {
        let Ok(meta) = fs::symlink_metadata(&path) else { incomplete = true; continue };
        if !plain_entry(&meta) { incomplete = true; continue; }
        if meta.is_file() {
            bytes = bytes.saturating_add(meta.len());
            continue;
        }
        let Ok(entries) = fs::read_dir(path) else { incomplete = true; continue };
        for entry in entries {
            match entry {
                Ok(entry) => pending.push(entry.path()),
                Err(_) => incomplete = true,
            }
        }
    }
    (bytes, incomplete)
}

// Imports live next to active saves in the original, shared and working
// profiles. Walk only the named backup locations, never the active saves.
fn backup_usage(base: &Path) -> Result<BackupInventory> {
    let (index, incomplete) = match inventory(base) {
        Ok(index) => (index, false),
        Err(_) => (SessionIndex { path: pool(base).join("backups"), limit: SESSION_LIMIT, sessions: vec![] }, true),
    };
    let mut roots = vec![(PathBuf::from("shared-play/backups"), true),
                         (PathBuf::from("shared-play/data").join(TITLE), false)];
    for id in IDS {
        for dir in ["profiles", "shared-play"] {
            roots.push((Path::new(dir).join(id).join("data").join(TITLE), false));
        }
    }
    let mut usage = BackupInventory { index, byte_limit: SESSION_BUDGET, total_bytes: 0,
                                      automatic_bytes: 0, incomplete };
    'locations: for (relative, all) in roots {
        let mut dir = base.to_owned();
        for component in relative.iter() {
            dir.push(component);
            match fs::symlink_metadata(&dir) {
                Ok(m) if m.is_dir() && plain_entry(&m) => (),
                Err(e) if e.kind() == io::ErrorKind::NotFound => continue 'locations,
                _ => { usage.incomplete = true; continue 'locations; }
            }
        }
        let Ok(entries) = fs::read_dir(dir) else { usage.incomplete = true; continue };
        for entry in entries {
            let Ok(entry) = entry else { usage.incomplete = true; continue };
            let name = entry.file_name();
            if !all && !name.to_string_lossy().starts_with("saves-backup-") { continue; }
            let (bytes, partial) = measure_tree(&entry.path());
            usage.incomplete |= partial;
            usage.total_bytes = usage.total_bytes.saturating_add(bytes);
            if all && usage.index.sessions.iter().any(|s| name == s.folder.as_str()) {
                usage.automatic_bytes = usage.automatic_bytes.saturating_add(bytes);
            }
        }
    }
    Ok(usage)
}

#[tauri::command]
pub(crate) async fn session_backups(state: tauri::State<'_, crate::Launcher>) -> crate::Reply<BackupInventory> {
    let base = state.base.clone();
    tauri::async_runtime::spawn_blocking(move || crate::reply(backup_usage(&base)))
        .await.map_err(|e| e.to_string())?
}

// Hash names, entry types and contents, including empty directories and any
// extra files. Keep the exact set checked so a new entry cannot be swept up by
// recursive removal. The marker is private metadata, outside the save tree.
pub(crate) fn inspect_copy(root: &Path) -> Result<(u64, String, Vec<(PathBuf, bool)>)> {
    use sha2::{Digest, Sha256};
    require_dir(root)?;
    let mut hash = Sha256::new();
    let mut bytes = 0;
    let mut checked = Vec::new();
    let mut pending = vec![root.to_path_buf()];
    while let Some(dir) = pending.pop() {
        let mut entries = fs::read_dir(&dir)?.collect::<io::Result<Vec<_>>>()?;
        entries.sort_by_key(|entry| entry.file_name());
        for entry in entries {
            let path = entry.path();
            let meta = entry.metadata()?;
            ensure!(plain_entry(&meta), "Redirected or special file in {}", path.display());
            let name = path.strip_prefix(root)?;
            if name == Path::new(SESSION_MARKER) { continue; }
            let encoded = name.as_os_str().as_encoded_bytes();
            hash.update([meta.is_dir() as u8]);
            hash.update((encoded.len() as u64).to_le_bytes());
            hash.update(encoded);
            if meta.is_dir() {
                pending.push(path.clone());
            } else {
                hash.update(meta.len().to_le_bytes());
                let read = io::copy(&mut fs::File::open(&path)?, &mut hash)?;
                ensure!(read == meta.len(), "File changed during verification");
                bytes += read;
            }
            checked.push((name.to_owned(), meta.is_dir()));
        }
    }
    Ok((bytes, format!("{:x}", hash.finalize()), checked))
}

// The checked paths are relative. Move the expired directory out of the
// inventory atomically before deleting anything, so a sharing violation
// cannot leave a partially deleted entry listed as a recovery point.
struct RetiredCopy {
    folder: PathBuf,
    checked: Vec<(PathBuf, bool)>,
}

fn retire(path: &Path, record: &Session) -> Result<RetiredCopy> {
    let dir = path.join(&record.folder);
    let (bytes, hash, checked) = inspect_copy(&dir)?;
    ensure!(bytes == record.bytes && hash == record.sha256 && session_record(&dir)?.as_ref() == Some(record),
        "Backup contents changed. Move this copy outside the backup folder to preserve it: {}", dir.display());
    let staging = tempfile::Builder::new().prefix(".astral-retired-").tempdir_in(path)?;
    fs::rename(&dir, staging.path().join("copy"))
        .with_context(|| format!("Could not move the old backup. Close files in {} and try again.", dir.display()))?;
    Ok(RetiredCopy { folder: staging.keep(), checked })
}

impl RetiredCopy {
    fn purge(self) -> Result<()> {
        let dir = self.folder.join("copy");
        let clear = || -> io::Result<()> {
            for (name, is_dir) in self.checked.into_iter().rev() {
                let path = dir.join(name);
                if is_dir { fs::remove_dir(path)?; } else { fs::remove_file(path)?; }
            }
            fs::remove_file(dir.join(SESSION_MARKER))?;
            fs::remove_dir(dir)?;
            fs::remove_dir(&self.folder)
        };
        clear().with_context(|| format!(
            "An expired backup could not be fully removed. You can retry launch. Close any open files, then review and remove the remaining folder manually: {}",
            self.folder.display()))
    }
}

fn snapshot(base: &Path, id: &str) -> Result<()> {
    snapshot_with(base, id, SESSION_BUDGET, copy_tree)
}

// Calculate all necessary expiry before touching any previous copy. Measure
// the actual retained files so stale byte counts cannot defeat the budget.
fn keep_previous(index: &SessionIndex, budget: u64, incoming: u64) -> Result<usize> {
    let mut used = incoming;
    let mut keep = 0;
    for record in index.sessions.iter().take(index.limit - 1) {
        let (bytes, partial) = measure_tree(&index.path.join(&record.folder));
        ensure!(!partial, "Could not measure backup {}. Close open files and check permissions.", record.folder);
        let Some(total) = used.checked_add(bytes).filter(|&n| n <= budget) else { break };
        used = total;
        keep += 1;
    }
    ensure!(incoming <= budget && keep + 1 >= RECOVERY_FLOOR.min(index.sessions.len() + 1),
        "Automatic backups would exceed the {} MiB limit. No backups were removed. Review Saved games and archive copies outside {} before retrying. Keep an independent copy of your progress.",
        budget / (1024 * 1024), index.path.display());
    Ok(keep)
}

fn snapshot_with(base: &Path, id: &str, budget: u64, copy: impl FnOnce(&Path, &Path) -> Result<u64>) -> Result<()> {
    snapshot_at(&pool(base), id, budget, SESSION_LIMIT, copy)
}

// A continued story has its own two recovery points, separate from the main
// library. Never rotate a player's main backups on behalf of an isolated run.
pub(crate) fn backup_story(root: &Path, id: &str) -> Result<()> {
    require_dir(root)?;
    require_dir(&root.join("data"))?;
    require_dir(&root.join("data").join(TITLE))?;
    let path = root.join("backups");
    if !path.try_exists()? { fs::create_dir(&path)?; }
    require_dir(&path)?;
    snapshot_at(root, id, 512 << 20, RECOVERY_FLOOR, copy_tree)
        .context("Could not back up this story. Your game was not started.")
}

fn snapshot_at(root: &Path, id: &str, budget: u64, limit: usize,
               copy: impl FnOnce(&Path, &Path) -> Result<u64>) -> Result<()> {
    ensure!(IDS.contains(&id), "Unknown build");
    let tree = saves(&root.join("data"));
    require_dir(&tree)?;
    if fs::read_dir(&tree)?.next().transpose()?.is_none() { return Ok(()); }
    let mut old = inventory_at(root)?;
    old.limit = limit;
    let now = u64::try_from(SystemTime::now().duration_since(UNIX_EPOCH)?.as_millis())?;
    let stamp = match old.sessions.first() {
        Some(last) => now.max(last.stamp.checked_add(1).context("Invalid backup timestamp")?),
        None => now,
    };
    let backup = tempfile::Builder::new().prefix(&format!("astral-v1-{stamp}-before-{id}-"))
        .rand_bytes(8).tempdir_in(&old.path)?;
    let target = saves(backup.path());
    fs::create_dir(target.parent().unwrap())?;
    copy(&tree, &target).context("The backup needs room for one full copy. Check available space and file access, then retry.")?;
    validate_staged_saves(&target)?;
    let (bytes, sha256, _) = inspect_copy(backup.path())?;
    let record = Session {
        folder: backup.path().file_name().unwrap().to_string_lossy().into_owned(),
        id: id.to_owned(), stamp, bytes, sha256,
    };
    // A failed copy, validation or marker write must leave all prior copies
    // untouched. The temporary directory cleans up incomplete replacements.
    settings::atomic_write(&backup.path().join(SESSION_MARKER), &serde_json::to_vec(&record)?)?;
    ensure!(session_record(backup.path())?.as_ref() == Some(&record), "Could not verify the backup record");
    let marker = fs::symlink_metadata(backup.path().join(SESSION_MARKER))?;
    let keep = keep_previous(&old, budget, bytes.saturating_add(marker.len()))?;
    let mut expired = old.sessions[keep..].iter().rev().peekable();
    while let Some(record) = expired.next() {
        let retired = retire(&old.path, record)?;
        if expired.peek().is_none() {
            // Keep the verified replacement even if the last cleanup fails.
            // Otherwise only one recovery point might remain after rotation.
            let _ = backup.keep();
            return retired.purge();
        }
        retired.purge()?;
    }
    let _ = backup.keep();
    Ok(())
}

/// Confirm that every build can reach the same NTFS folder before reporting success.
pub(crate) fn enable_all(base: &Path) -> Result<()> {
    initialize(base)?;
    for id in IDS {
        connect(base, id)?;
    }
    set_enabled(base, true)
}

pub(crate) fn prepare_without_snapshot(base: &Path, id: &str) -> Result<PathBuf> {
    prepare_session(base, id, false)
}

pub(crate) fn prepare(base: &Path, id: &str) -> Result<PathBuf> {
    prepare_session(base, id, true)
}

fn prepare_session(base: &Path, id: &str, play: bool) -> Result<PathBuf> {
    ensure!(IDS.contains(&id), "Unknown build");
    if !enabled(base)? {
        return Ok(isolated_profile(base, id)?.join("data"));
    }
    initialize(base)?;
    let data = connect(base, id)?;
    if play {
        snapshot(base, id).context("Could not back up the shared saves. The game was not started.")?;
    }
    Ok(data)
}

#[cfg(test)]
mod tests {
    use super::*;
    use save_import::save_layout;

    #[test]
    fn manual_setup_connects_all_three_builds_even_when_no_game_was_launched() {
        let temp=fixture();
        let base=temp.path();
        set_enabled(base,false).unwrap();
        enable_all(base).unwrap();
        assert!(enabled(base).unwrap());
        for id in IDS {
            assert_eq!(saves(&pool(base).join(id).join("data")).canonicalize().unwrap(),
                saves(&data_dir(base)).canonicalize().unwrap());
        }
    }

    fn fixture() -> tempfile::TempDir {
        let temp = tempfile::Builder::new().prefix("ASTRAL save test & backup ").tempdir().unwrap();
        for id in IDS {
            let data = temp.path().join("profiles").join(id).join("data");
            fs::create_dir_all(data.join(TITLE)).unwrap();
            fs::write(data.join(TITLE).join("settings.ini"), id).unwrap();
        }
        temp
    }

    // Exercise the same hashed containers/versions as the installed saves.
    fn story(data: &Path, slot: &str, version: &str, contents: &[u8]) -> PathBuf {
        let container = save_layout::container_dir(&saves(data).join("profile/title"), slot);
        let path = container.join(version);
        fs::create_dir_all(&path).unwrap();
        fs::write(path.join("manifest"), save_layout::manifest(slot, slot, &["story"])).unwrap();
        fs::write(path.join("blobs"), 1_u32.to_le_bytes()).unwrap();
        fs::write(path.join("0"), contents).unwrap();
        path.join("0").strip_prefix(data).unwrap().to_owned()
    }

    #[test]
    fn story_recovery_is_independent_and_bounded() -> Result<()> {
        let f = fixture();
        let base = f.path();
        initialize(base)?;
        let root = base.join("stories-shared/story-0123456789ab");
        let data = root.join("data");
        let rel = story(&data, "SARC0003", "v1", b"progress");
        for i in 0_u8..4 {
            fs::write(data.join(&rel), [i])?;
            backup_story(&root, "fork")?;
        }
        let index = inventory_at(&root)?;
        assert_eq!(index.sessions.len(), 2);
        for (i, session) in index.sessions.iter().enumerate() {
            assert_eq!(fs::read(index.path.join(&session.folder).join(&rel))?, [3 - i as u8]);
        }
        assert!(inventory(base)?.sessions.is_empty());
        Ok(())
    }

    #[test]
    fn starts_empty_shares_progress_and_returns_to_separate_profiles() {
        let temp = fixture();
        let base = temp.path();
        assert!(enabled(base).unwrap());
        let fork = prepare(base, "fork").unwrap();
        let slot = story(&fork, "SARC0003", "v1", b"progress");
        fs::write(fork.join(TITLE).join("settings.ini"), "changed").unwrap();
        for id in IDS {
            let data = prepare(base, id).unwrap();
            assert_eq!(fs::read(data.join(&slot)).unwrap(), b"progress");
            assert_eq!(fs::read_to_string(data.join(TITLE).join("settings.ini")).unwrap(), if id == "fork" { "changed" } else { id });
            let original = isolated_profile(base, id).unwrap().join("data");
            assert_eq!(fs::read_to_string(original.join(TITLE).join("settings.ini")).unwrap(), id);
            assert!(!saves(&original).exists());
        }
        set_enabled(base, false).unwrap();
        assert!(!enabled(base).unwrap());
        for id in IDS {
            let original = isolated_profile(base, id).unwrap().join("data");
            assert_eq!(prepare(base, id).unwrap(), original);
            assert!(!original.join(&slot).exists());
        }
        assert!(reseed(base, "larp").is_err());
        set_enabled(base, true).unwrap();
        assert_eq!(fs::read(prepare(base, "vodka").unwrap().join(&slot)).unwrap(), b"progress");
    }

    #[test]
    fn manual_conflict_keeps_both_versions_and_reseed_follows_replacement() {
        let temp = fixture();
        let base = temp.path();
        let vodka = isolated_profile(base, "vodka").unwrap().join("data");
        let fork = isolated_profile(base, "fork").unwrap().join("data");
        let larp = isolated_profile(base, "larp").unwrap().join("data");
        let original = story(&vodka, "SARC0003", "v10", b"vodka");
        let alternate = story(&fork, "SARC0003", "v15", b"fork");
        let auto = story(&vodka, "SARC0015", "v32", b"auto");
        let legacy_auto = Path::new("7952987A/saves/profile/title/SARC0015/save");
        fs::create_dir_all(vodka.join(legacy_auto).parent().unwrap()).unwrap();
        fs::write(vodka.join(legacy_auto), b"legacy-auto").unwrap();
        let other = story(&larp, "SARC0004", "v1", b"other");
        let working = IDS.map(|id| prepare(base, id).unwrap());
        for data in &working {
            assert_eq!(fs::read(data.join(&original)).unwrap(), b"vodka");
            assert_eq!(fs::read(data.join(&other)).unwrap(), b"other");
            assert!(!data.join(&alternate).exists());
            assert!(!data.join(&auto).exists());
            assert!(!data.join(legacy_auto).exists());
        }
        assert!(fs::read_to_string(pool(base).join("initial-saves.txt")).unwrap().contains("overlapping fork"));
        assert_eq!(fs::read(baseline(&pool(base),"fork").join(&alternate)).unwrap(), b"fork");
        assert_eq!(fs::read(baseline(&pool(base),"vodka").join(&auto)).unwrap(), b"auto");
        assert!(reseed(base, "../fork").is_err());
        reseed(base, "fork").unwrap();
        for data in &working {
            assert_eq!(fs::read(data.join(&alternate)).unwrap(), b"fork");
            assert!(!data.join(&original).exists());
        }
        assert_eq!(fs::read(vodka.join(&original)).unwrap(), b"vodka");
        assert_eq!(fs::read(vodka.join(&auto)).unwrap(), b"auto");
        assert_eq!(fs::read(vodka.join(legacy_auto)).unwrap(), b"legacy-auto");
        assert_eq!(fs::read(fork.join(&alternate)).unwrap(), b"fork");
        let backups = fs::read_dir(data_dir(base).join(TITLE)).unwrap().map(|e| e.unwrap().path())
            .filter(|p| p.file_name().unwrap().to_string_lossy().starts_with("saves-backup-")).collect::<Vec<_>>();
        assert_eq!(backups.len(), 1);
        assert_eq!(fs::read(backups[0].join(original.strip_prefix("7952987A/saves").unwrap())).unwrap(), b"vodka");
        fs::write(larp.join(other).with_file_name("manifest"), b"torn").unwrap();
        assert!(reseed(base, "larp").is_err());
        assert_eq!(fs::read(prepare(base, "larp").unwrap().join(&alternate)).unwrap(), b"fork");
    }

    #[test]
    fn backup_is_an_independent_copy_of_the_last_shared_progress() {
        let temp = fixture();
        let base = temp.path();
        let first = prepare(base, "fork").unwrap();
        let slot = story(&first, "SARC0000", "v1", b"before");
        let second = prepare(base, "larp").unwrap();
        fs::write(second.join(&slot), b"after").unwrap();
        let backup = fs::read_dir(pool(base).join("backups")).unwrap()
            .map(|entry| entry.unwrap().path())
            .find(|path| path.file_name().unwrap().to_string_lossy().contains("-before-larp-"))
            .unwrap();
        assert_eq!(fs::read(backup.join(&slot)).unwrap(), b"before");
        assert_eq!(fs::read(first.join(&slot)).unwrap(), b"after");
        assert_eq!(fs::read(prepare(base, "vodka").unwrap().join(&slot)).unwrap(), b"after");
    }

    #[test]
    fn listed_session_import_restores_story_progress_and_keeps_the_displaced_copy() {
        let temp = fixture();
        let base = temp.path();
        initialize(base).unwrap();
        let data = data_dir(base);
        let slot = story(&data, "SARC0000", "v1", b"restore me");
        snapshot(base, "larp").unwrap();
        let list = inventory(base).unwrap();
        let source = list.path.join(&list.sessions[0].folder);
        fs::write(data.join(&slot), b"current").unwrap();
        save_import::import_saves(&source, &data).unwrap();
        assert_eq!(fs::read(data.join(&slot)).unwrap(), b"restore me");
        assert_eq!(fs::read(source.join(&slot)).unwrap(), b"restore me");
        let previous = fs::read_dir(data.join(TITLE)).unwrap().map(|entry| entry.unwrap().path())
            .find(|path| path.file_name().unwrap().to_string_lossy().starts_with("saves-backup-")).unwrap();
        assert_eq!(fs::read(previous.join(slot.strip_prefix(Path::new(TITLE).join("saves")).unwrap())).unwrap(), b"current");
        assert!(list.sessions == inventory(base).unwrap().sessions);
    }

    #[test]
    fn non_play_jobs_do_not_rotate_shared_progress() {
        let temp = fixture();
        let base = temp.path();
        let working = prepare_without_snapshot(base, "fork").unwrap();
        let slot = story(&working, "SARC0000", "v1", b"playing");
        for _ in 0..SESSION_LIMIT { snapshot(base, "fork").unwrap(); }
        let before = inventory(base).unwrap();
        fs::write(working.join(&slot), b"next").unwrap();
        for _ in 0..=SESSION_LIMIT {
            assert_eq!(prepare_without_snapshot(base, "fork").unwrap(), working);
        }
        assert!(before.sessions == inventory(base).unwrap().sessions);
        prepare(base, "fork").unwrap();
        let after = inventory(base).unwrap();
        assert_eq!(after.sessions.len(), SESSION_LIMIT);
        assert_eq!(fs::read(after.path.join(&after.sessions[0].folder).join(slot)).unwrap(), b"next");
    }

    #[cfg(windows)]
    #[test]
    fn locked_file_during_cleanup_leaves_only_an_unlisted_remainder_and_allows_retry() {
        use std::os::windows::fs::OpenOptionsExt;
        let temp = fixture();
        let base = temp.path();
        initialize(base).unwrap();
        let slot = story(&data_dir(base), "SARC0000", "v1", b"progress");
        for _ in 0..SESSION_LIMIT { snapshot(base, "fork").unwrap(); }
        let before = inventory(base).unwrap();
        let expired = before.sessions.last().unwrap();
        let retired = retire(&before.path, expired).unwrap();
        let folder = retired.folder.clone();
        let file = folder.join("copy").join(&slot);
        let lock = fs::OpenOptions::new().read(true).share_mode(1).open(&file).unwrap();
        let err = retired.purge().unwrap_err();
        assert!(err.to_string().contains(&folder.display().to_string()));
        assert!(file.is_file());
        assert!(!file.with_file_name("manifest").exists());
        assert!(!before.path.join(&expired.folder).exists());
        let usage = backup_usage(base).unwrap();
        assert!(usage.total_bytes > usage.automatic_bytes);
        assert_eq!(inventory(base).unwrap().sessions.len(), SESSION_LIMIT - 1);
        snapshot(base, "fork").unwrap();
        assert_eq!(inventory(base).unwrap().sessions.len(), SESSION_LIMIT);
        assert_eq!(fs::read(data_dir(base).join(&slot)).unwrap(), b"progress");
        drop(lock);
    }

    #[test]
    fn automatic_sessions_keep_the_newest_ten_and_leave_non_session_copies_alone() {
        let temp = fixture();
        let base = temp.path();
        let vodka = isolated_profile(base, "vodka").unwrap().join("data");
        let slot = story(&vodka, "SARC0000", "v1", b"initial");
        let auto = story(&vodka, "SARC0015", "v1", b"auto");
        assert!(inventory(base).unwrap().sessions.is_empty());
        assert!(!pool(base).exists());
        initialize(base).unwrap();
        let data = data_dir(base);
        let root = pool(base).join("backups");
        let keep = [
            root.join("1717336000-before-larp-aB2cD3/manual"),
            root.join("manual/notes"),
            root.join("astral-v1-1-before-fork-12345678/manual"),
            data.join(TITLE).join("saves-backup-123/manual"),
        ];
        for file in &keep {
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, "preserve").unwrap();
        }
        for i in 0..SESSION_LIMIT * 3 {
            fs::write(data.join(&slot), [i as u8]).unwrap();
            snapshot(base, IDS[i % IDS.len()]).unwrap();
            let records = inventory(base).unwrap().sessions;
            assert_eq!(records.len(), (i + 1).min(SESSION_LIMIT));
            assert_eq!(fs::read_dir(&root).unwrap().count(), 5 + records.len());
            for (n, record) in records.iter().enumerate() {
                assert_eq!(record.id, IDS[(i - n) % IDS.len()]);
                assert!(record.bytes > 0);
                assert_eq!(fs::read(root.join(&record.folder).join(&slot)).unwrap(), [(i - n) as u8]);
            }
        }
        for file in keep { assert_eq!(fs::read(file).unwrap(), b"preserve"); }
        assert_eq!(fs::read(baseline(&pool(base), "vodka").join(&slot)).unwrap(), b"initial");
        assert_eq!(fs::read(baseline(&pool(base), "vodka").join(&auto)).unwrap(), b"auto");
        assert_eq!(fs::read(vodka.join(slot)).unwrap(), b"initial");
    }

    #[test]
    fn byte_limit_rotates_large_copies_but_keeps_two_recoverable_points() {
        const MIB: usize = 1024 * 1024;
        let temp = fixture();
        let base = temp.path();
        let original = isolated_profile(base, "vodka").unwrap().join("data");
        let slot = story(&original, "SARC0000", "v1", b"initial");
        initialize(base).unwrap();
        let data = data_dir(base);
        let active = data.join(&slot);
        let budget = 2 * MIB as u64 + 65536;
        for i in 0..12u8 {
            fs::write(&active, vec![i; MIB]).unwrap();
            snapshot_with(base, "fork", budget, copy_tree).unwrap();
            let usage = backup_usage(base).unwrap();
            assert!(!usage.incomplete && usage.automatic_bytes <= budget);
            assert!(usage.total_bytes > usage.automatic_bytes);
            assert_eq!(usage.index.sessions.len(), (i as usize + 1).min(2));
        }
        let before = inventory(base).unwrap();
        let err = snapshot_with(base, "larp", 2 * MIB as u64, copy_tree).unwrap_err();
        assert!(err.to_string().contains("No backups were removed"));
        assert!(inventory(base).unwrap().sessions == before.sessions);
        assert_eq!(fs::read(&active).unwrap(), vec![11; MIB]);
        for (i, record) in before.sessions.iter().enumerate() {
            let backup = before.path.join(&record.folder);
            assert_eq!(fs::read(backup.join(&slot)).unwrap(), vec![11 - i as u8; MIB]);
        }
        save_import::import_saves(&before.path.join(&before.sessions[1].folder), &data).unwrap();
        assert_eq!(fs::read(&active).unwrap(), vec![10; MIB]);
        assert_eq!(fs::read(baseline(&pool(base), "vodka").join(&slot)).unwrap(), b"initial");
        let usage = backup_usage(base).unwrap();
        assert!(usage.total_bytes >= usage.automatic_bytes + MIB as u64);
        assert!(usage.index.sessions == before.sessions);
    }

    #[test]
    fn inventory_counts_preserved_files_without_following_links_or_active_saves() {
        let temp = fixture();
        let base = temp.path();
        initialize(base).unwrap();
        let active = connect(base, "fork").unwrap();
        story(&active, "SARC0000", "v1", b"playing");
        snapshot(base, "fork").unwrap();
        let before = backup_usage(base).unwrap();
        assert!(!before.incomplete);
        assert_eq!(before.total_bytes, before.automatic_bytes);
        let manual = pool(base).join("backups");
        for file in [
            manual.join("manual/notes"),
            manual.join("legacy/save"),
            manual.join(".astral-retired-example/remaining"),
            data_dir(base).join(TITLE).join("saves-backup-shared/slot"),
            active.join(TITLE).join("saves-backup-working/slot"),
            base.join("profiles/larp/data").join(TITLE).join("saves-backup-import/slot"),
        ] {
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, b"abcd").unwrap();
        }
        let after = backup_usage(base).unwrap();
        assert!(!after.incomplete);
        assert_eq!(after.automatic_bytes, before.automatic_bytes);
        assert_eq!(after.total_bytes, before.total_bytes + 6 * 4);
        // A junction or symlink under a backup name must never count live data.
        fs::rename(saves(&active), active.join(TITLE).join("saves-backup-linked")).unwrap();
        let partial = backup_usage(base).unwrap();
        assert!(partial.incomplete);
        assert_eq!(partial.total_bytes, after.total_bytes);
    }

    #[test]
    fn disk_full_mid_copy_does_not_evict_or_publish_partial_progress() {
        let temp = fixture();
        let base = temp.path();
        initialize(base).unwrap();
        let slot = story(&data_dir(base), "SARC0000", "v1", b"last good");
        for _ in 0..SESSION_LIMIT { snapshot(base, "fork").unwrap(); }
        let before = inventory(base).unwrap();
        let active = data_dir(base).join(&slot);
        fs::write(&active, b"latest").unwrap();
        let failure = snapshot_with(base, "larp", SESSION_BUDGET, |_, dest| {
            fs::create_dir(dest)?;
            fs::write(dest.join("partial"), b"partial")?;
            Err(io::Error::from_raw_os_error(112).into()) // Windows ERROR_DISK_FULL
        }).unwrap_err();
        assert_eq!(failure.downcast_ref::<io::Error>().unwrap().raw_os_error(), Some(112));
        assert_eq!(fs::read(active).unwrap(), b"latest");
        assert_eq!(fs::read_dir(&before.path).unwrap().count(), SESSION_LIMIT + 1);
        assert!(before.sessions == inventory(base).unwrap().sessions);
        for old in before.sessions {
            assert_eq!(fs::read(before.path.join(old.folder).join(&slot)).unwrap(), b"last good");
        }
    }

    #[test]
    fn changed_backup_blocks_rotation_and_keeps_every_file() {
        let temp = fixture();
        let base = temp.path();
        initialize(base).unwrap();
        let slot = story(&data_dir(base), "SARC0000", "v1", b"progress");
        for _ in 0..SESSION_LIMIT { snapshot(base, "fork").unwrap(); }
        let before = inventory(base).unwrap();
        let first = before.path.join(&before.sessions.last().unwrap().folder);
        fs::write(first.join("personal-notes"), b"keep").unwrap();
        assert!(snapshot(base, "fork").is_err());
        assert_eq!(fs::read(first.join("personal-notes")).unwrap(), b"keep");
        assert_eq!(fs::read(first.join(&slot)).unwrap(), b"progress");
        fs::remove_file(first.join("personal-notes")).unwrap();
        fs::write(first.join(&slot), b"new data").unwrap(); // Same length
        assert!(snapshot(base, "fork").is_err());
        assert_eq!(fs::read(first.join(&slot)).unwrap(), b"new data");
        assert_eq!(fs::read(data_dir(base).join(slot)).unwrap(), b"progress");
        assert!(before.sessions == inventory(base).unwrap().sessions);
    }

    #[test]
    fn incomplete_setup_or_redirect_never_falls_back_or_overwrites() {
        let temp = fixture();
        let base = temp.path();
        let vodka = isolated_profile(base, "vodka").unwrap().join("data");
        let old = story(&vodka, "SARC0003", "v10", b"original");
        let manifest = vodka.join(old).with_file_name("manifest");
        let bytes = fs::read(&manifest).unwrap();
        fs::write(&manifest, b"torn").unwrap();
        assert!(prepare(base, "fork").is_err());
        assert!(!pool(base).exists());
        fs::write(&manifest, bytes).unwrap();
        initialize(base).unwrap();
        let occupied = saves(&pool(base).join("fork/data"));
        fs::create_dir(&occupied).unwrap();
        fs::write(occupied.join("manual"), "unrelated").unwrap();
        assert!(prepare(base, "fork").is_err());
        assert_eq!(fs::read(occupied.join("manual")).unwrap(), b"unrelated");
        let current = saves(&data_dir(base));
        fs::rename(&current, current.with_file_name("unexpected")).unwrap();
        assert!(prepare(base, "larp").is_err());
        assert!(!current.exists());
        assert!(prepare(base, "../larp").is_err());
        fs::write(base.join(MODE_FILE), "unknown").unwrap();
        assert!(prepare(base, "larp").is_err());
    }
}
