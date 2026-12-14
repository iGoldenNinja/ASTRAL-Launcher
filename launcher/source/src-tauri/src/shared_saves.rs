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

// Current saves are small. Keep a complete, independently importable tree
// before allowing any build to write, including its first start after a switch.
fn snapshot(base: &Path, id: &str) -> Result<()> {
    let tree = saves(&data_dir(base));
    if fs::read_dir(&tree)?.next().transpose()?.is_none() { return Ok(()); }
    let stamp = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
    let backup = tempfile::Builder::new().prefix(&format!("{stamp}-before-{id}-"))
        .tempdir_in(pool(base).join("backups"))?;
    let target = saves(backup.path());
    fs::create_dir(target.parent().unwrap())?;
    copy_tree(&tree, &target)?;
    validate_staged_saves(&target)?;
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

pub(crate) fn prepare(base: &Path, id: &str) -> Result<PathBuf> {
    ensure!(IDS.contains(&id), "Unknown build");
    if !enabled(base)? {
        return Ok(isolated_profile(base, id)?.join("data"));
    }
    initialize(base)?;
    let data = connect(base, id)?;
    snapshot(base, id).context("Could not back up the shared saves. The game was not started.")?;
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
