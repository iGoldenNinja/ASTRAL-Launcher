//! Opt-in story trainer. No library is loaded by the launcher. The normal
//! engine mod loader gets a fresh directory for one supported Play session.
use crate::{
    astral,
    config::{Config, GAME_EXE},
    save_import::plain_dir,
    settings,
};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::{self, Read, Write},
    path::{Path, PathBuf},
    process::Command,
};
use tempfile::TempDir;

const ASTRAL_124: &str = "bc86a7e007495b8ce3c27825a373f6b41bcd4716df639b3a0ee500d5ef2d0ca5";
// Must match the tested private engine. An unbound hash cannot enable native code.
const ASTRAL: &str = "1a85240cca43c951a38e62554107328bc8a81fb05ca588644a055e4acacc47b3";
const VODKA: &str = "f48d913f99a127c7f398f8f8f375a77fc6ed1d9192754c05b188052cdefda0a5";
const STORY: &str = "e95020b2fa4a721db3df59fdecf75621730ac559d8835252f6c3b658d5a08993";
const FILES: &str = include_str!("../../../../trainer/files.json");
const PREFS: &str = "preferences.txt";
const LIMIT: u64 = 5199;
// The stock menu starts on the right. Seed only first use with the same
// theme, key, pad, pointer, units, scale and nine favourites on the left.
// A saved user selection always wins on later launches.
const FIRST_RUN: &[u8] = b"Astral1 0 0 1 1 0 0 1\nstash\nclear\nrecord\nrepair\nheal\nwaypoint\nspawn\nskies\ntime\n";

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum Status {
    Ready,
    Build,
    Game,
    NativeOff,
    Policy,
    Custom,
    Adjacent,
    Package,
    Storage,
}

#[derive(Deserialize)]
struct Entry {
    size: u64,
    sha256: String,
}
type Manifest = BTreeMap<String, Entry>;

pub(crate) fn regular(path: &Path) -> Result<fs::Metadata> {
    let m = fs::symlink_metadata(path)?;
    ensure!(m.is_file(), "Expected a regular file");
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        ensure!(
            m.file_attributes() & 0x400 == 0,
            "Linked files are not allowed"
        );
    }
    Ok(m)
}

pub(crate) fn read_file(path: &Path, limit: u64) -> Result<fs::File> {
    ensure!(regular(path)?.len() <= limit, "Oversized file");
    let mut opts = fs::OpenOptions::new();
    opts.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        opts.custom_flags(0x0020_0000); // FILE_FLAG_OPEN_REPARSE_POINT
    }
    let f = opts.open(path)?;
    ensure!(
        f.metadata()?.is_file() && f.metadata()?.len() <= limit,
        "File changed during launch"
    );
    Ok(f)
}

pub(crate) fn digest(path: &Path, expected: &str, limit: u64) -> Result<()> {
    let mut h = Sha256::new();
    let n = io::copy(&mut read_file(path, limit)?.take(limit + 1), &mut h)?;
    ensure!(
        n <= limit && format!("{:x}", h.finalize()) == expected,
        "Unrecognized release file"
    );
    Ok(())
}

pub(crate) fn checked_dir(root: &Path, dir: &Path) -> Result<()> {
    ensure!(
        root.is_absolute() && plain_dir(root),
        "Invalid installation"
    );
    let mut p = root.to_owned();
    for component in dir.strip_prefix(root)?.components() {
        let std::path::Component::Normal(c) = component else {
            anyhow::bail!("Invalid folder")
        };
        p.push(c);
        ensure!(plain_dir(&p), "Expected a local directory");
    }
    Ok(())
}

fn manifest() -> Result<Manifest> {
    let entries: Manifest = serde_json::from_str(FILES)?;
    ensure!(entries.len() == 12 && entries.keys().filter(|n| n.starts_with("mods/")).count() == 6);
    Ok(entries)
}

// Visit only the exact, compile-time manifest. Never recurse into an
// unexpected subdirectory or transfer a neighboring plugin.
fn package(root: &Path, entries: &Manifest) -> Result<BTreeMap<String, Vec<u8>>> {
    ensure!(plain_dir(root), "Invalid trainer folder");
    let mut dirs = BTreeSet::from([String::new()]);
    for name in entries.keys() {
        for (i, _) in name.match_indices('/') {
            dirs.insert(name[..i].to_owned());
        }
    }
    for dir in &dirs {
        let base = root.join(dir);
        ensure!(plain_dir(&base), "Invalid trainer subfolder");
        for item in fs::read_dir(&base)? {
            let item = item?;
            let name = item
                .file_name()
                .into_string()
                .map_err(|_| anyhow::anyhow!("Unexpected filename"))?;
            let key = if dir.is_empty() {
                name
            } else {
                format!("{dir}/{name}")
            };
            ensure!(
                entries.contains_key(&key) || dirs.contains(&key),
                "Unexpected trainer file"
            );
        }
    }
    let mut payload = BTreeMap::new();
    for (name, spec) in entries {
        let mut bytes = Vec::new();
        read_file(&root.join(name), spec.size)?
            .take(spec.size + 1)
            .read_to_end(&mut bytes)?;
        ensure!(
            bytes.len() as u64 == spec.size
                && format!("{:x}", Sha256::digest(&bytes)) == spec.sha256,
            "Trainer checksum mismatch"
        );
        if let Some(relative) = name.strip_prefix("mods/") {
            payload.insert(relative.to_owned(), bytes);
        }
    }
    Ok(payload)
}

fn existing_plugins(path: &Path) -> Result<bool> {
    match fs::symlink_metadata(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(false),
        Err(e) => return Err(e.into()),
        Ok(_) => ensure!(plain_dir(path), "Invalid adjacent mods folder"),
    }
    for f in fs::read_dir(path)? {
        let item = f?.path();
        if item
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("dll") || e.eq_ignore_ascii_case("asi"))
        {
            return Ok(true);
        }
    }
    Ok(false)
}

fn policy(c: &Config, no_mods: bool, inherited: bool) -> Result<(), Status> {
    if no_mods {
        return Err(Status::Policy);
    }
    if inherited || !c.paths.mods_dir.as_os_str().is_empty() {
        return Err(Status::Custom);
    }
    let dir = c.paths.larp_exe.parent().ok_or(Status::Build)?;
    if existing_plugins(&dir.join("mods")).unwrap_or(true) {
        return Err(Status::Adjacent);
    }
    if c.launch.disable_native_mods {
        return Err(Status::NativeOff);
    }
    Ok(())
}

pub(crate) fn pin(id: &str, version: &str) -> Option<&'static str> {
    match (id, version) {
        ("fork", "1.2.4") => Some(ASTRAL_124),
        ("fork", "1.2.5") => Some(ASTRAL),
        ("vodka", "0.8.1") => Some(VODKA),
        _ => None,
    }
}

pub(crate) fn eligible(base: &Path, c: &Config, homestead: bool) -> Result<(), Status> {
    let builds = astral::builds(base).map_err(|_| Status::Build)?;
    let active = builds
        .iter()
        .find(|b| b.paths.larp_exe == c.paths.larp_exe)
        .ok_or(Status::Build)?;
    let hash = if homestead && active.id == "vodka" && active.version == "0.9.0" {
        "815b6ab5012f08f1cb6d917ce56204da7303aa794b2c5ef74b22354ab74ecb87"
    } else {
        pin(&active.id, &active.version).ok_or(Status::Build)?
    };
    let root = base.parent().ok_or(Status::Storage)?;
    let runtime = c.paths.larp_exe.parent().ok_or(Status::Build)?;
    checked_dir(root, runtime).map_err(|_| Status::Build)?;
    let blocked = std::env::var("LARP_NO_MODS").is_ok_and(|v| v.trim() == "1");
    let inherited = std::env::var_os("LARP_MODS_DIR").is_some_and(|v| !v.is_empty());
    policy(c, blocked, inherited)?;
    digest(&c.paths.larp_exe, hash, 256 << 20).map_err(|_| Status::Build)?;
    if !c.paths.game_dir.is_absolute() {
        return Err(Status::Game);
    }
    digest(&c.paths.game_dir.join(GAME_EXE), STORY, 120181760).map_err(|_| Status::Game)?;
    Ok(())
}

fn checked(base: &Path, c: &Config) -> Result<BTreeMap<String, Vec<u8>>, Status> {
    eligible(base, c, false)?;
    let root = base.parent().ok_or(Status::Storage)?;
    let builds = astral::builds(base).map_err(|_| Status::Build)?;
    let fork = builds
        .iter()
        .find(|b| b.id == "fork" && matches!(b.version.as_str(), "1.2.4" | "1.2.5"))
        .ok_or(Status::Package)?;
    let release = fork
        .paths
        .larp_exe
        .parent()
        .and_then(Path::parent)
        .ok_or(Status::Package)?;
    checked_dir(root, release).map_err(|_| Status::Package)?;
    let entries = manifest().map_err(|_| Status::Package)?;
    package(&release.join("trainer"), &entries).map_err(|_| Status::Package)
}

pub(crate) fn status(base: &Path, c: &Config) -> Status {
    match checked(base, c) {
        Ok(_) => Status::Ready,
        Err(s) => s,
    }
}

fn preferences(path: &Path) -> Result<Option<Vec<u8>>> {
    if let Err(e) = fs::symlink_metadata(path) {
        if e.kind() == io::ErrorKind::NotFound {
            return Ok(None);
        }
        return Err(e.into());
    }
    let mut bytes = Vec::new();
    read_file(path, LIMIT)?
        .take(LIMIT + 1)
        .read_to_end(&mut bytes)?;
    ensure!(
        bytes.len() as u64 <= LIMIT
            && bytes.starts_with(b"Astral1 ")
            && bytes
                .iter()
                .all(|c| c.is_ascii_graphic() || c.is_ascii_whitespace()),
        "Invalid trainer preferences"
    );
    Ok(Some(bytes))
}

pub(crate) struct Session {
    dir: TempDir,
    parent: PathBuf,
    pub trainer: bool,
    pub homestead: bool,
}
impl Session {
    fn create(base: &Path, bytes: BTreeMap<String, Vec<u8>>) -> Result<Self> {
        ensure!(
            base.is_absolute() && plain_dir(base),
            "Invalid launcher directory"
        );
        let parent = base.join("trainer-data");
        match fs::create_dir(&parent) {
            Ok(()) => {}
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e.into()),
        }
        ensure!(plain_dir(&parent), "Linked trainer data");
        let dir = tempfile::Builder::new()
            .prefix("play-")
            .tempdir_in(&parent)?;
        ensure!(
            dir.path().to_string_lossy().encode_utf16().count() < 219,
            "Shorter install path needed"
        );
        if bytes.is_empty() {
            return Ok(Self { dir, parent, trainer: false, homestead: false });
        }
        let art = dir.path().join("Astral");
        fs::create_dir(&art)?;
        for (name, data) in bytes {
            let path = dir.path().join(name);
            let mut f = fs::File::create_new(&path)?;
            f.write_all(&data)?;
            drop(f);
            ensure!(fs::read(&path)? == data, "Incomplete trainer file");
        }
        let saved = preferences(&parent.join(PREFS))?;
        fs::File::create_new(art.join(PREFS))?.write_all(saved.as_deref().unwrap_or(FIRST_RUN))?;
        Ok(Self { dir, parent, trainer: true, homestead: false })
    }

    pub(crate) fn finish(self) -> Result<()> {
        let log = if self.homestead {
            crate::homestead::save_log(self.parent.parent().context("Launcher directory")?, self.dir.path())
        } else { Ok(()) };
        if !self.trainer {
            self.dir.close().context("Cleaning the temporary mods folder")?;
            return log;
        }
        checked_dir(&self.parent, &self.dir.path().join("Astral"))?;
        let current = preferences(&self.dir.path().join("Astral").join(PREFS))?;
        if let Some(data) = current {
            let file = self.parent.join(PREFS);
            if preferences(&file)?.as_ref() != Some(&data) {
                settings::atomic_write(&file, &data)?;
            }
        }
        self.dir
            .close()
            .context("Cleaning the temporary trainer folder")?;
        log
    }
}

// Called only immediately before Play. A failed check leaves the existing
// mod policy and custom folder untouched. No hot loading or profile edits.
pub(crate) fn attach(
    base: &Path,
    c: &Config,
    child: &mut Command,
) -> Result<Option<Session>, Status> {
    if !c.launch.astral_trainer && !c.launch.astral_homestead {
        return Ok(None);
    }
    let saved = Config::load(base).map_err(|_| Status::Storage)?;
    if saved.launch.disable_native_mods
        || saved.paths.larp_exe != c.paths.larp_exe
        || saved.paths.game_dir != c.paths.game_dir
        || saved.paths.mods_dir != c.paths.mods_dir
    {
        return Err(Status::NativeOff);
    }
    let trainer = saved.launch.astral_trainer && c.launch.astral_trainer;
    let homestead = crate::homestead::selected(base, &saved) && crate::homestead::selected(base, c);
    let mut reason = Status::NativeOff;
    let bytes = if trainer {
        checked(base, c).unwrap_or_else(|error| { reason = error; BTreeMap::new() })
    } else { BTreeMap::new() };
    let include = homestead && eligible(base, c, true).map_err(|e| reason = e).is_ok();
    if !include && bytes.is_empty() { return Err(reason); }
    let mut session = Session::create(base, bytes).map_err(|_| Status::Storage)?;
    if include {
        // A failed extraction must not make even a partial DLL visible.
        crate::homestead::stage(base, session.dir.path(), &saved, c).map_err(|_| Status::Package)?;
        session.homestead = true;
    }
    child.env("LARP_MODS_DIR", session.dir.path());
    Ok(Some(session))
}
#[cfg(test)]
mod tests {
    use super::*;

    fn example() -> (TempDir, Manifest) {
        let dir = tempfile::tempdir().unwrap();
        let mut entries = manifest().unwrap();
        for (name, spec) in entries.iter_mut() {
            let path = dir.path().join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(&path, name).unwrap();
            spec.size = name.len() as u64;
            spec.sha256 = format!("{:x}", Sha256::digest(name.as_bytes()));
        }
        (dir, entries)
    }

    #[test]
    fn legacy_configs_and_clean_installs_are_off() {
        let launch: crate::config::LaunchOptions = serde_json::from_str("{}").unwrap();
        assert!(!launch.astral_trainer && !Config::default().launch.astral_trainer);
        assert!(!launch.astral_homestead && !Config::default().launch.astral_homestead);
        let mut cmd = Command::new("placeholder.exe");
        cmd.env("LARP_MODS_DIR", "keep");
        assert!(
            attach(Path::new("missing"), &Config::default(), &mut cmd)
                .unwrap()
                .is_none()
        );
        assert_eq!(
            cmd.get_envs()
                .find(|(k, _)| *k == "LARP_MODS_DIR")
                .unwrap()
                .1
                .unwrap(),
            "keep"
        );
        assert_eq!(pin("fork", "1.2.4"), Some(ASTRAL_124));
        assert_eq!(pin("fork", "1.2.5"), Some(ASTRAL));
        assert_eq!(pin("vodka", "0.8.1"), Some(VODKA));
        for (id, ver) in [
            ("vodka", "0.8.0"),
            ("vodka", "0.8.2"),
            ("larp", "1.3.1"),
            ("fork", "1.1.5"),
        ] {
            assert!(pin(id, ver).is_none());
        }
    }

    #[test]
    fn extra_inherited_or_adjacent_native_plugins_block_selection() -> Result<()> {
        let root = tempfile::tempdir()?;
        let mut c = Config::default();
        c.paths.larp_exe = root.path().join("vodka.exe");
        assert_eq!(policy(&c, false, false), Err(Status::NativeOff));
        c.launch.disable_native_mods = false;
        assert_eq!(policy(&c, true, false), Err(Status::Policy));
        assert_eq!(policy(&c, false, true), Err(Status::Custom));
        c.paths.mods_dir = root.path().join("user");
        assert_eq!(policy(&c, false, false), Err(Status::Custom));
        c.paths.mods_dir.clear();
        let mods = root.path().join("mods");
        fs::create_dir(&mods)?;
        fs::write(mods.join("disabled.dll.off"), b"user mod")?;
        assert_eq!(policy(&c, false, false), Ok(()));
        for file in ["vIcEhOoK.DlL", "Other.ASI", "astral.asi", "plugin.dll"] {
            let path = mods.join(file);
            fs::write(&path, b"user mod")?;
            assert_eq!(policy(&c, false, false), Err(Status::Adjacent));
            assert_eq!(fs::read(&path)?, b"user mod");
            fs::remove_file(path)?;
        }
        assert_eq!(fs::read(mods.join("disabled.dll.off"))?, b"user mod");
        Ok(())
    }

    #[test]
    fn exact_package_modified_missing_and_extra_files() -> Result<()> {
        let (root, entries) = example();
        assert_eq!(package(root.path(), &entries)?.len(), 6);
        let unexpected = root.path().join("mods/extra.asi");
        fs::write(&unexpected, b"extra")?;
        assert!(package(root.path(), &entries).is_err());
        fs::remove_file(unexpected)?;
        for name in entries.keys() {
            let file = root.path().join(name);
            let orig = fs::read(&file)?;
            fs::write(&file, vec![42; orig.len()])?;
            assert!(package(root.path(), &entries).is_err());
            fs::remove_file(&file)?;
            assert!(package(root.path(), &entries).is_err());
            fs::write(&file, orig)?;
        }
        assert_eq!(package(root.path(), &entries)?.len(), 6);
        Ok(())
    }

    #[test]
    fn homestead_only_session_never_seeds_trainer() -> Result<()> {
        let base = tempfile::tempdir()?;
        let session = Session::create(base.path(), BTreeMap::new())?;
        assert!(!session.trainer);
        assert_eq!(fs::read_dir(session.dir.path())?.count(), 0);
        session.finish()?;
        assert!(!base.path().join("trainer-data").join(PREFS).exists());
        Ok(())
    }

    #[test]
    fn fresh_sessions_keep_only_bounded_preferences() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let (root, entries) = example();
        let first = Session::create(dir.path(), package(root.path(), &entries)?)?;
        let path = first.dir.path().to_owned();
        let seed = fs::read(path.join("Astral").join(PREFS))?;
        assert_eq!(seed, FIRST_RUN);
        let lines = std::str::from_utf8(&seed)?.lines().collect::<Vec<_>>();
        assert_eq!(lines[0], "Astral1 0 0 1 1 0 0 1");
        assert_eq!(lines.len(), 10);
        fs::write(path.join("ViceHook.log"), b"private")?;
        let prefs = b"Astral1 0 1 1 1 0 0 2\n";
        fs::write(path.join("Astral").join(PREFS), prefs)?;
        first.finish()?;
        assert!(!path.try_exists()?);
        let next = Session::create(dir.path(), package(root.path(), &entries)?)?;
        let temp = next.dir.path().join("Astral").join(PREFS);
        assert_eq!(fs::read(&temp)?, prefs);
        assert!(!next.dir.path().join("ViceHook.log").try_exists()?);
        fs::write(&temp, vec![0; 5200])?;
        assert!(next.finish().is_err());
        assert_eq!(
            fs::read(dir.path().join("trainer-data").join(PREFS))?,
            prefs
        );
        assert!(package(root.path(), &entries).is_ok());
        Ok(())
    }

    #[cfg(windows)]
    #[test]
    fn rejects_reparse_points_in_release_tree() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let (root, entries) = example();
        let result = Command::new("cmd.exe")
            .current_dir(dir.path())
            .args(["/D", "/C", "mklink", "/J", "linked"])
            .arg(root.path())
            .output()?;
        assert!(result.status.success());
        let link = dir.path().join("linked");
        assert!(package(&link, &entries).is_err());
        assert!(checked_dir(dir.path(), &link).is_err());
        fs::remove_dir(link)?;
        Ok(())
    }
}
