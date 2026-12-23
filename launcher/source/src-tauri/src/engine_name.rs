//! Keep legacy ZIP names readable by existing launchers. Only a pinned
//! ASTRAL fork in its managed runtime directory may change name.
use crate::{astral, settings, trainer};
use anyhow::{Context, Result, ensure};
use serde_json::Value;
use std::{fs, path::Path};

pub(crate) fn is_engine(path: &Path) -> bool {
    path.file_name().is_some_and(|s| s.eq_ignore_ascii_case("ASTRAL.exe"))
        && path.parent().and_then(Path::file_name).is_some_and(|s| s.eq_ignore_ascii_case("runtime"))
}

fn document(path: &Path) -> Result<Value> {
    let b = fs::read(path)?;
    Ok(serde_json::from_slice(b.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&b))?)
}

#[cfg(windows)]
fn rename_once(old: &Path, new: &Path) -> bool {
    use windows::{Win32::Storage::FileSystem::MoveFileW, core::HSTRING};
    // SAFETY: both strings are owned and nul terminated. MoveFileW cannot
    // replace an existing entry. A busy file can wait for the next launch.
    unsafe { MoveFileW(&HSTRING::from(old.as_os_str()), &HSTRING::from(new.as_os_str())).is_ok() }
}
#[cfg(not(windows))]
fn rename_once(_: &Path, _: &Path) -> bool { false }

pub(crate) fn reconcile(base: &Path) -> Result<()> {
    let root = base.parent().context("Missing library root")?;
    let registry = base.join("builds.json");
    let settings_file = base.join("launcher-config.json");
    if !registry.is_file() || !settings_file.is_file() {
        return Ok(());
    }
    let entries = astral::builds(base)?;
    let fork = entries.iter().find(|b| b.id == "fork").context("Missing ASTRAL entry")?;
    let Some(expected) = trainer::pin("fork", &fork.version) else { return Ok(()) };
    let path = &fork.paths.larp_exe;
    let Some(dir) = path.parent() else { return Ok(()) };
    let Some(package) = dir.parent() else { return Ok(()) };
    let managed = package.parent() == Some(root.join("builds/fork").as_path())
        && package.file_name().and_then(|n| n.to_str()).is_some_and(|n|
            n == fork.version || n.strip_prefix(&format!("{}-",fork.version)).is_some_and(|suffix|
                !suffix.is_empty() && suffix.bytes().all(|c| c.is_ascii_alphanumeric())));
    if (package != root && !managed) || dir != package.join("runtime") {
        return Ok(());
    }
    let old = dir.join("vodka.exe");
    let new = dir.join("ASTRAL.exe");
    if *path != old && *path != new { return Ok(()) }
    if entries.iter().any(|b| b.id != "fork" &&
        (b.paths.larp_exe == old || b.paths.larp_exe == new)) { return Ok(()) }
    let mut cfg = document(&settings_file)?;
    let active = cfg.pointer("/paths/larpExe").and_then(Value::as_str).map(Path::new);
    let change_active = active == Some(&old);
    if *path == new && !change_active { return Ok(()) }
    if trainer::checked_dir(root, dir).is_err() { return Ok(()) }
    let mut index = document(&registry)?;
    let entry = index.as_array_mut().and_then(|a| a.iter_mut().find(|b| b["id"] == "fork"))
        .and_then(|b| b.pointer_mut("/paths/larpExe")).context("Missing registered game path")?;
    ensure!(entry.as_str().map(Path::new)==Some(path), "Build list changed while opening ASTRAL");
    let target = serde_json::to_value(&new)?;
    if old.try_exists()? {
        if new.try_exists()? || trainer::digest(&old,expected,256<<20).is_err()
            || !rename_once(&old,&new) {
            return Ok(());
        }
    } else if !new.try_exists()? {
        return Ok(());
    }
    // Repeatable after interruption at either write. Preserve unrelated
    // JSON fields, the selected build, all profile paths and the journal.
    trainer::digest(&new,expected,256<<20).context("Check the ASTRAL engine before restarting")?;
    if change_active {
        cfg["paths"]["larpExe"] = target.clone();
        settings::atomic_write(&settings_file, &serde_json::to_vec_pretty(&cfg)?)?;
    }
    if *path == old {
        *entry = target;
        settings::atomic_write(&registry, &serde_json::to_vec_pretty(&index)?)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_engine_has_a_runtime_parent() {
        for (s, expected) in [("app/ASTRAL.exe", false),("runtime/astral.EXE", true),
            ("builds/fork/1.2.4/runtime/ASTRAL.exe",true), ("runtime/vodka.exe",false),
            ("app/other/ASTRAL.exe",false),("ASTRAL.exe",false)] {
            assert_eq!(is_engine(Path::new(s)),expected);
        }
        assert!(crate::config::is_launcher_exe(Path::new("app/ASTRAL.exe")));
        assert!(!crate::config::is_launcher_exe(Path::new("runtime/ASTRAL.exe")));
    }

    #[test]
    #[cfg(windows)]
    fn migration_never_overwrites_a_destination() {
        let d = tempfile::tempdir().unwrap();
        let old = d.path().join("vodka.exe");
        let new = d.path().join("ASTRAL.exe");
        fs::write(&old,b"fork").unwrap();
        fs::write(&new,b"existing").unwrap();
        assert!(!rename_once(&old,&new));
        assert_eq!(fs::read(&old).unwrap(),b"fork");
        assert_eq!(fs::read(&new).unwrap(),b"existing");
    }
}
