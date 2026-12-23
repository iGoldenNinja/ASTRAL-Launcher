//! Downloaded from seven's project on explicit request. The launcher never
//! loads a DLL. The approved archive stays outside the engine's search path.
use crate::{config::Config, releases, save_import::plain_dir, trainer::{self, Status}};
use anyhow::{Context, Result, ensure};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::{collections::HashSet, fs, io::{self, Cursor, Read, Write}, path::{Path, PathBuf}};

const URL: &str = "https://git.gtahub.st/attachments/324d12f6-560e-442f-8234-186a80869e43";
const FILE: &str = "Homestead-0.3.0.zip";
const SIZE: u64 = 80_059_869;
const HASH: &str = "08a3ebc6af29665ce96ddb589edecca7ee5920f26d59d7dc57b29962b96c76b1";

#[derive(Debug, Serialize)]
pub(crate) struct Info {
    pub installed: bool,
    pub state: Status,
}

fn store(base: &Path, create: bool) -> Result<PathBuf> {
    ensure!(base.is_absolute() && plain_dir(base), "Invalid ASTRAL folder");
    let root = base.join("addons");
    if create {
        match fs::create_dir(&root) {
            Ok(_) => (),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => (),
            Err(e) => return Err(e.into()),
        }
    }
    ensure!(plain_dir(&root), "Missing or linked add-on folder");
    Ok(root)
}

// The bytes checked are the ones extracted, even if the file is replaced.
fn verify(reader: impl Read) -> Result<Vec<u8>> {
    let mut data = Vec::new();
    reader.take(SIZE + 1).read_to_end(&mut data)?;
    ensure!(data.len() as u64 == SIZE && format!("{:x}", Sha256::digest(&data)) == HASH,
            "Homestead 0.3.0 download is incomplete or changed. Nothing was enabled.");
    Ok(data)
}

fn cached(base: &Path) -> Result<Vec<u8>> {
    verify(trainer::read_file(&store(base, false)?.join(FILE), SIZE)?)
}

pub(crate) fn status(base: &Path, config: &Config) -> Info {
    let installed = cached(base).is_ok();
    let state = trainer::eligible(base, config, true).err().unwrap_or(Status::Ready);
    Info { installed, state }
}

pub(crate) fn install(base: &Path) -> Result<()> {
    if cached(base).is_ok() { return Ok(()); }
    let root = store(base, true)?;
    let path = root.join(FILE);
    if fs::symlink_metadata(&path).is_ok() {
        trainer::regular(&path).context("Unrecognized file in ASTRAL add-ons")?;
    }
    let response = releases::get(&releases::client(360)?, URL)
        .context("Cannot reach Homestead on GTA HUB. Try again later")?;
    ensure!(response.content_length().is_none_or(|n| n == SIZE), "Homestead size changed");
    let data = verify(response)?;
    let mut temp = tempfile::NamedTempFile::new_in(&root)?;
    temp.write_all(&data)?;
    temp.as_file().sync_all()?;
    temp.persist(path).context("Saving Homestead")?;
    cached(base).map(|_| ())
}

fn member_path(name: &str) -> Result<PathBuf> {
    let path = releases::safe_path(name)?;
    ensure!(!name.contains('\\') && (name == "homestead.dll" ||
        (name.starts_with("Homestead/") && matches!(path.extension().and_then(|s| s.to_str()),
            Some("tsv" | "jpg" | "png" | "txt" | "md")))), "Unexpected Homestead file");
    Ok(path)
}

pub(crate) fn stage(base: &Path, folder: &Path) -> Result<()> {
    let mut zip = zip::ZipArchive::new(Cursor::new(cached(base)?))?;
    ensure!(zip.len() == 3411, "Incomplete Homestead release");
    let mut names = HashSet::new();
    let mut total = 0u64;
    for i in 0..zip.len() {
        let member = zip.by_index(i)?;
        let path = member_path(member.name())?;
        ensure!(names.insert(member.name().to_ascii_lowercase()) && member.is_file()
            && !member.is_symlink() && !member.encrypted()
            && matches!(member.unix_mode().unwrap_or(0) & 0o170000, 0 | 0o100000),
            "Unsupported Homestead entry");
        let size = member.size();
        ensure!(size <= 32 << 20, "Oversized Homestead file");
        total += size;
        ensure!(total <= 79_531_533, "Oversized Homestead release");
        let target = folder.join(path);
        fs::create_dir_all(target.parent().context("Missing parent")?)?;
        let mut output = fs::File::create_new(target)?;
        ensure!(io::copy(&mut member.take(size + 1), &mut output)? == size, "Incomplete Homestead file");
    }
    ensure!(names.contains("homestead.dll") && total == 79_531_533, "Incomplete Homestead release");
    Ok(())
}

// Records are stored by the mod in LARP_DATA_DIR. Keep a single bounded
// diagnostic log outside of every native search path for troubleshooting.
pub(crate) fn save_log(base: &Path, session: &Path) -> Result<()> {
    let dir = session.join("Homestead");
    if !plain_dir(session) || !plain_dir(&dir) { return Ok(()); }
    let file = dir.join("homestead.log");
    if !file.try_exists()? { return Ok(()); }
    let root = store(base, false)?;
    let mut out = tempfile::NamedTempFile::new_in(&root)?;
    io::copy(&mut trainer::read_file(&file, 4 << 20)?.take(4 << 20), &mut out)?;
    out.persist(root.join("homestead-last.log"))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scope_and_defaults() -> Result<()> {
        assert!(!Config::default().launch.astral_homestead);
        assert!(verify(&b"changed"[..]).is_err());
        for name in ["homestead.dll", "Homestead/en/text.tsv", "Homestead/map.png"] {
            member_path(name)?;
        }
        for name in ["Homestead/../../outside.txt", "Homestead/x.dll", "x.dll", "Homestead\\x.jpg",
                     "Homestead/CON.txt", "mods/homestead.dll", "Homestead/C:/d.txt", "../homestead.dll"] {
            assert!(member_path(name).is_err(), "{name}");
        }
        let root = tempfile::tempdir()?;
        let data = store(root.path(), true)?;
        fs::write(data.join(FILE), b"truncated")?;
        let work = tempfile::tempdir()?;
        assert!(stage(root.path(), work.path()).is_err());
        assert_eq!(fs::read_dir(work.path())?.count(), 0);
        Ok(())
    }

    #[test]
    #[ignore = "explicit upstream download check"]
    fn live_verified_download_and_stage() -> Result<()> {
        let base = tempfile::tempdir()?;
        install(base.path())?;
        let work = tempfile::tempdir()?;
        stage(base.path(), work.path())?;
        assert!(work.path().join("homestead.dll").is_file());
        assert!(work.path().join("Homestead/README.md").is_file());
        let file = work.path().join("Homestead/homestead.log");
        fs::write(&file, b"test")?;
        save_log(base.path(), work.path())?;
        assert_eq!(fs::read(store(base.path(), false)?.join("homestead-last.log"))?, b"test");
        Ok(())
    }
}
