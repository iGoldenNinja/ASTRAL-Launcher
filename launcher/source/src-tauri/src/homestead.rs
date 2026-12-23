//! Downloaded from seven's project on explicit request. The launcher never
//! loads a DLL. The approved archive stays outside the engine's search path.
use crate::{config::Config, releases, save_import::plain_dir, trainer::{self, Status}};
use anyhow::{Context, Result, ensure};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::{collections::HashSet, fs, io::{self, Cursor, Read, Seek, SeekFrom, Write}, path::{Path, PathBuf}};

const URL: &str = "https://git.gtahub.st/attachments/324d12f6-560e-442f-8234-186a80869e43";
#[cfg(test)]
const FILE: &str = "Homestead-0.3.0.zip";
const SIZE: u64 = 80_059_869;
const HASH: &str = "08a3ebc6af29665ce96ddb589edecca7ee5920f26d59d7dc57b29962b96c76b1";

const VERSION: &str = "0.3.0";
const ACTIVE: &str = "homestead-active.json";
const SIGNING_KEY: &str = "RWR9rao59JUWNaJbhNz5VBp6OtXHDqxzjT6vvdp7iNylkAHDfs3UoWFJ";
const LIST: &str = "https://git.gtahub.st/seven/homestead/raw/branch/main/update/mod.txt";
const BASE: &str = "https://git.gtahub.st/seven/homestead";
const API: &str = "https://git.gtahub.st/api/v1/repos/seven/homestead/releases/tags";
const MIB: u64 = 1024 * 1024;

#[derive(Debug, Serialize)]
pub(crate) struct Info {
    pub installed: bool,
    pub state: Status,
    pub size: u64,
    pub version: String,
    pub sha256: String,
}

#[derive(Debug, Serialize, Clone, PartialEq, Eq)]
pub(crate) struct Update {
    pub installed: String,
    pub version: String,
    pub size: u64,
    pub sha256: String,
    pub newer: bool,
}

#[derive(Debug, Clone, Serialize)]
pub(crate) struct Progress {
    pub received: u64,
    pub size: u64,
    pub verifying: bool,
}

#[derive(Clone, Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Receipt { list: String, signature: String }

#[derive(Clone, Debug, PartialEq, Eq)]
struct Package { version: String, size: u64, sha256: String }

impl Package {
    fn bundled() -> Self {
        Self { version: VERSION.into(), size: SIZE, sha256: HASH.into() }
    }

    fn name(&self) -> String { format!("Homestead-{}.zip", self.version) }

    fn signed(receipt: &Receipt) -> Result<Self> {
        use minisign_verify::{PublicKey, Signature};
        let data = receipt.list.as_bytes();
        ensure!(data.len() <= 1024 && receipt.signature.len() <= 2048,
                "Oversized Homestead release information");
        let key = PublicKey::from_base64(SIGNING_KEY).map_err(|_| anyhow::anyhow!("Invalid Homestead key"))?;
        let sig = Signature::decode(&receipt.signature).map_err(|_| anyhow::anyhow!("Invalid Homestead signature"))?;
        key.verify(data, &sig, false).map_err(|_| anyhow::anyhow!("Homestead signature check failed"))?;
        let lines: Vec<_> = receipt.list.lines().collect();
        let ["Homestead mod 1", ver, len, hash] = lines.as_slice() else {
            anyhow::bail!("This Homestead release is for another platform")
        };
        let number = ver.strip_prefix("version ").context("Missing Homestead version")?;
        let (version, tuple) = releases::version(number)?;
        ensure!(version == number && version.split('.').count() == 3 && tuple >= releases::version(VERSION)?.1,
                "Unexpected Homestead version");
        let size = len.strip_prefix("size ").context("Missing Homestead size")?.parse::<u64>()?;
        let sha256 = hash.strip_prefix("sha256 ").context("Missing Homestead digest")?;
        ensure!((1..=192*MIB).contains(&size) && sha256.len() == 64
                && sha256.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()),
                "Unsupported Homestead download");
        let result = Self { version: version.into(), size, sha256: sha256.into() };
        ensure!(version != VERSION || result == Self::bundled(), "Homestead release changed");
        Ok(result)
    }
}

fn active(base: &Path) -> Result<Package> {
    let p = base.join("addons").join(ACTIVE);
    match fs::symlink_metadata(&p) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Package::bundled()),
        Err(e) => return Err(e.into()),
        Ok(_) => {}
    }
    store(base, false)?;
    let mut bytes = Vec::new();
    trainer::read_file(&p, 8192)?.take(8193).read_to_end(&mut bytes)?;
    ensure!(bytes.len() <= 8192, "Oversized Homestead receipt");
    Package::signed(&serde_json::from_slice(&bytes)?)
}

fn read_list(http: &reqwest::blocking::Client) -> Result<(Package, Receipt)> {
    let receipt = Receipt {
        list: String::from_utf8(releases::small(http, LIST, 1024)?)?,
        signature: String::from_utf8(releases::small(http, &format!("{LIST}.minisig"), 2048)?)?,
    };
    Ok((Package::signed(&receipt)?, receipt))
}

fn resolve(http: &reqwest::blocking::Client, package: &Package) -> Result<String> {
    let url = format!("{API}/v{}", package.version);
    asset_url(&releases::small(http, &url, 512 * 1024)?, package)
}

fn asset_url(metadata: &[u8], package: &Package) -> Result<String> {
    #[derive(serde::Deserialize)]
    struct Asset { name: String, size: u64, uuid: String, browser_download_url: String }
    #[derive(serde::Deserialize)]
    struct Meta { tag_name: String, html_url: String, draft: bool, prerelease: bool, assets: Vec<Asset> }
    let tag = format!("v{}",package.version);
    let meta: Meta = serde_json::from_slice(metadata)?;
    ensure!(meta.tag_name == tag && meta.html_url == format!("{BASE}/releases/tag/{tag}")
        && !meta.draft && !meta.prerelease, "No matching stable Homestead release");
    let name = package.name();
    let mut choices = meta.assets.iter().filter(|a| a.name.eq_ignore_ascii_case(&name));
    let item = choices.next().context("Homestead ZIP unavailable")?;
    ensure!(choices.next().is_none() && item.name == name && item.size == package.size
        && item.browser_download_url == format!("{BASE}/releases/download/{tag}/{name}"),
        "Homestead release files do not match the signed list");
    let uuid = &item.uuid;
    ensure!(uuid.len()==36 && uuid.bytes().enumerate().all(|(i,c)| if matches!(i,8|13|18|23) {
        c == b'-'
    } else { c.is_ascii_hexdigit() }), "Invalid Homestead attachment ID");
    Ok(format!("https://git.gtahub.st/attachments/{uuid}"))
}

static OFFER: std::sync::Mutex<Option<Update>> = std::sync::Mutex::new(None);

pub(crate) fn pending() -> Option<Update> {
    OFFER.lock().unwrap().clone()
}

fn compare(local: &Package, remote: &Package) -> Result<Update> {
    let newer = releases::version(&remote.version)?.1 > releases::version(&local.version)?.1;
    ensure!((newer && local.sha256 != remote.sha256) || local == remote, "Older or changed Homestead release. The installed version was kept.");
    Ok(Update { installed: local.version.clone(), version: remote.version.clone(), size: remote.size,
        sha256: remote.sha256.clone(), newer })
}

pub(crate) fn check(base: &Path) -> Result<Option<Update>> {
    *OFFER.lock().unwrap() = None;
    let local = active(base)?;
    if !base.join("addons").join(local.name()).is_file() { return Ok(None); }
    checked_file(base, &local).context("Homestead needs a verified download in Mods")?;
    let http = releases::client(15)?;
    let (remote, _) = read_list(&http)?;
    let offer = compare(&local, &remote)?;
    if offer.newer {
        resolve(&http, &remote)?;
        *OFFER.lock().unwrap() = Some(offer.clone());
    }
    Ok(Some(offer))
}

pub(crate) fn selected(base: &Path, config: &Config) -> bool {
    config.launch.astral_homestead && active(base).is_ok_and(|pkg| approved(&pkg, config))
}

fn approved(package: &Package, config: &Config) -> bool {
    let pinned = &config.launch.astral_homestead_sha;
    config.launch.astral_homestead && package.sha256 == if pinned.is_empty() { HASH } else { pinned }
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
fn verify(mut reader: impl Read, package: &Package, notify: impl Fn(Progress)) -> Result<Vec<u8>> {
    let mut data = Vec::with_capacity(package.size.min(MIB) as usize);
    let mut buf = [0u8; 64 * 1024];
    let mut last = std::time::Instant::now();
    notify(Progress { received: 0, size: package.size, verifying: false });
    loop {
        let n = reader.read(&mut buf)?;
        if n == 0 { break; }
        let received = data.len() as u64 + n as u64;
        ensure!(received <= package.size, "Homestead download exceeded the approved size");
        data.extend_from_slice(&buf[..n]);
        if received < package.size && last.elapsed().as_millis() >= 80 {
            notify(Progress { received, size: package.size, verifying: false });
            last = std::time::Instant::now();
        }
    }
    ensure!(data.len() as u64 == package.size, "Homestead download was interrupted. Try again.");
    notify(Progress { received: package.size, size: package.size, verifying: true });
    ensure!(format!("{:x}", Sha256::digest(&data)) == package.sha256, "Homestead checksum mismatch. Nothing was enabled.");
    Ok(data)
}

// A status or automatic check needs only a streaming digest. Buffer bytes
// only for a download or an isolated game session.
fn checked_file(base: &Path, package: &Package) -> Result<()> {
    trainer::digest(&store(base, false)?.join(package.name()), &package.sha256, package.size)
}

fn cached(base: &Path, package: &Package) -> Result<Vec<u8>> {
    verify(trainer::read_file(&store(base, false)?.join(package.name()), package.size)?, package, |_| {})
}

pub(crate) fn status(base: &Path, config: &Config) -> Info {
    let package = active(base);
    let state = if package.is_err() { Status::Package } else {
        trainer::eligible(base, config, true).err().unwrap_or(Status::Ready)
    };
    let installed = package.as_ref().is_ok_and(|p| checked_file(base, p).is_ok());
    let pkg = package.unwrap_or_else(|_| Package::bundled());
    Info { installed, state, size: pkg.size, version: pkg.version, sha256: pkg.sha256 }
}

fn receive(base: &Path, package: &Package, receipt: Option<&Receipt>, url: &str,
           notify: impl Fn(Progress)) -> Result<()> {
    let response = releases::get(&releases::client(1800)?, url)
        .context("Cannot reach Homestead on GTA HUB. Try again later")?;
    ensure!(response.content_length().is_none_or(|n| n == package.size), "Homestead size changed");
    save_download(base, package, receipt, response, notify)
}

fn save_download(base: &Path, package: &Package, receipt: Option<&Receipt>,
                 reader: impl Read, notify: impl Fn(Progress)) -> Result<()> {
    if let Some(proof) = receipt {
        ensure!(Package::signed(proof)? == *package, "Release changed before installation");
    }
    let root = store(base, true)?;
    let path = root.join(package.name());
    if fs::symlink_metadata(&path).is_ok() {
        trainer::regular(&path).context("Unrecognized file in ASTRAL add-ons")?;
    }
    let data = verify(reader, package, notify)?;
    // A future archive must satisfy the same member and capacity rules as a
    // session before it can replace the selection. No DLL is loaded here.
    if receipt.is_some() {
        let preview = tempfile::tempdir_in(&root)?;
        extract(&data, package, preview.path())?;
    }
    let mut temp = tempfile::NamedTempFile::new_in(&root)?;
    temp.write_all(&data)?;
    temp.as_file().sync_all()?;
    temp.persist(path).context("Saving Homestead")?;
    drop(data);
    checked_file(base, package)?;
    if let Some(proof) = receipt {
        let marker = root.join(ACTIVE);
        if fs::symlink_metadata(&marker).is_ok() { trainer::regular(&marker)?; }
        // Commit after checking the saved bytes. The previous archive and
        // all game data are retained. Its Enable flag cannot enable new code.
        crate::settings::atomic_write(&marker, &serde_json::to_vec(proof)?)?;
    }
    Ok(())
}

pub(crate) fn install(base: &Path, notify: impl Fn(Progress)) -> Result<()> {
    let package = active(base).context("Could not verify the local Homestead receipt")?;
    if checked_file(base, &package).is_ok() { return Ok(()); }
    let url = if package == Package::bundled() { URL.to_owned() } else {
        resolve(&releases::client(15)?, &package)?
    };
    receive(base, &package, None, &url, notify)
}

pub(crate) fn update(base: &Path, version: &str, sha256: &str, notify: impl Fn(Progress)) -> Result<()> {
    let approved = OFFER.lock().unwrap().take().context("Check for Homestead updates again.")?;
    ensure!(approved.newer && approved.version == version && approved.sha256 == sha256,
            "The update selection changed. Check again.");
    let local = active(base)?;
    checked_file(base, &local)?;
    let http = releases::client(15)?;
    let (remote, proof) = read_list(&http)?;
    ensure!(compare(&local, &remote)? == approved, "The Homestead offer changed. Check again.");
    let url = resolve(&http, &remote)?;
    receive(base, &remote, Some(&proof), &url, notify)
}

fn member_path(name: &str) -> Result<PathBuf> {
    let path = releases::safe_path(name)?;
    ensure!(!name.contains('\\') && (name == "homestead.dll" ||
        (name.starts_with("Homestead/") && matches!(path.extension().and_then(|s| s.to_str()),
            Some("tsv" | "jpg" | "png" | "txt" | "md")))), "Unexpected Homestead file");
    Ok(path)
}

pub(crate) fn stage(base: &Path, folder: &Path, saved: &Config, current: &Config) -> Result<()> {
    let package = active(base)?;
    ensure!(approved(&package, saved) && approved(&package, current),
            "The Homestead version changed. Enable the new version in Mods first.");
    extract(&cached(base, &package)?, &package, folder)
}

fn extract(data: &[u8], package: &Package, folder: &Path) -> Result<()> {
    let mut zip = zip::ZipArchive::new(Cursor::new(data))?;
    ensure!((2..=8192).contains(&zip.len()), "Unsupported number of Homestead files");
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
        ensure!(total <= 384*MIB, "Oversized Homestead release");
        let target = folder.join(path);
        fs::create_dir_all(target.parent().context("Missing parent")?)?;
        let mut output = fs::File::create_new(target)?;
        ensure!(io::copy(&mut member.take(size + 1), &mut output)? == size, "Incomplete Homestead file");
    }
    ensure!(["homestead.dll", "homestead/readme.md", "homestead/manifest.txt", "homestead/listings.tsv"]
        .iter().all(|name| names.contains(*name)), "Incomplete Homestead release");
    let mut dll = trainer::read_file(&folder.join("homestead.dll"), 32*MIB)?;
    let mut header = [0u8; 64];
    dll.read_exact(&mut header)?;
    ensure!(&header[..2] == b"MZ", "Expected a Windows Homestead DLL");
    dll.seek(SeekFrom::Start(u32::from_le_bytes(header[60..].try_into()?) as u64))?;
    let mut machine = [0u8; 6];
    dll.read_exact(&mut machine)?;
    ensure!(&machine == b"PE\0\0\x64\x86", "Expected an x86-64 Homestead DLL");
    if package.sha256 == HASH {
        ensure!(names.len() == 3411 && total == 79_531_533, "Incomplete Homestead release");
    }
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
        assert!(verify(&b"changed"[..], &Package::bundled(), |_|{}).is_err());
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
        let mut cfg = Config::default();
        cfg.launch.astral_homestead = true;
        assert!(stage(root.path(), work.path(), &cfg, &cfg).is_err());
        assert_eq!(fs::read_dir(work.path())?.count(), 0);
        Ok(())
    }

    #[test]
    fn automatic_checks_do_not_install_or_change_mod_permissions() -> Result<()> {
        let dir = tempfile::tempdir()?;
        assert!(check(dir.path())?.is_none());
        assert!(!dir.path().join("addons").exists());
        let current = Package::bundled();
        let mut next = current.clone();
        next.version = "0.3.1".into();
        assert!(compare(&current, &next).is_err()); // Same bytes, version-only change.
        next.sha256 = "a".repeat(64);
        assert!(compare(&current, &next)?.newer);
        assert!(!compare(&current, &current)?.newer);
        assert!(compare(&next, &current).is_err());
        let mut cfg = Config::default();
        assert!(!approved(&current, &cfg));
        cfg.launch.astral_homestead = true;
        assert!(approved(&current, &cfg)); // pre-update, no explicit hash
        assert!(!approved(&next, &cfg));
        cfg.launch.astral_homestead_sha = next.sha256.clone();
        assert!(approved(&next, &cfg));
        assert!(!approved(&current, &cfg));
        next.version = VERSION.into();
        assert!(compare(&current, &next).is_err());
        Ok(())
    }

    #[test]
    fn no_commit_on_unfinished_or_invalid_archive() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = store(dir.path(), true)?;
        let initial = Package::bundled();
        fs::write(root.join(FILE), b"existing")?;
        let mut partial = initial.clone();
        partial.size = 6;
        for bytes in [b"short".as_slice(), b"wrong!", b"too long"] {
            assert!(save_download(dir.path(), &partial, None, bytes, |_|{}).is_err());
            assert_eq!(fs::read(root.join(FILE))?, b"existing");
            assert!(!root.join(ACTIVE).exists());
        }
        let fake = Receipt {list: String::new(), signature: String::new()};
        assert!(save_download(dir.path(), &initial, Some(&fake), io::empty(), |_|{}).is_err());
        assert_eq!(fs::read_dir(root)?.count(), 1);
        Ok(())
    }

    #[test]
    #[ignore = "requires a local copy of the published release, update lists and signatures"]
    fn publisher_archive_round_trip() -> Result<()> {
        let path = PathBuf::from(std::env::var_os("ASTRAL_HOMESTEAD_QA").context("Choose a QA fixture folder")?);
        let proof = |file: &str| -> Result<Receipt> {
            Ok(Receipt { list: fs::read_to_string(path.join(file))?,
                signature: fs::read_to_string(path.join(format!("{file}.minisig")))? })
        };
        assert!(Package::signed(&proof("pengvin.txt")?).is_err());
        let mut signed = proof("mod.txt")?;
        let package = Package::signed(&signed)?;
        ensure!(package == Package::bundled(), "The QA files must match the pinned test version.");
        let metadata = fs::read(path.join("release.json"))?;
        assert_eq!(asset_url(&metadata, &package)?, URL);
        let mut meta: serde_json::Value = serde_json::from_slice(&metadata)?;
        let entries = meta["assets"].as_array_mut().unwrap();
        let mut clone = entries.iter().find(|item| item["name"]==FILE).unwrap().clone();
        clone["name"] = FILE.to_ascii_uppercase().into();
        entries.push(clone);
        assert!(asset_url(&serde_json::to_vec(&meta)?, &package).is_err());
        let dir = tempfile::tempdir()?;
        let base = dir.path();
        let root = store(base, true)?;
        let older = root.join("Homestead-0.2.9.zip");
        fs::write(&older, b"previous")?;
        let fixture = || fs::File::open(path.join(FILE));
        assert!(save_download(base, &package, Some(&signed), fixture()?.take(SIZE/2), |_|{}).is_err());
        assert!(!root.join(ACTIVE).exists() && !root.join(FILE).exists());
        let progress = std::cell::RefCell::new(Vec::new());
        save_download(base, &package, Some(&signed), fixture()?, |v| progress.borrow_mut().push(v))?;
        let progress = progress.into_inner();
        assert!(progress.first().is_some_and(|p| p.received == 0 && p.size == SIZE));
        assert!(progress.last().is_some_and(|p| p.received == SIZE && p.verifying));
        assert!(progress.windows(2).all(|w| w[1].received > w[0].received));
        assert_eq!(active(base)?, package);
        checked_file(base, &package)?;
        let mut cfg = Config::default();
        let work = tempfile::tempdir()?;
        assert!(stage(base, work.path(), &cfg, &cfg).is_err());
        cfg.launch.astral_homestead = true;
        stage(base, work.path(), &cfg, &cfg)?;
        assert!(work.path().join("homestead.dll").is_file());
        signed.list = signed.list.replace("version ", "version 9");
        assert!(save_download(base, &package, Some(&signed), fixture()?, |_|{}).is_err());
        assert_eq!(active(base)?, package);
        assert_eq!(fs::read(&older)?, b"previous");
        fs::write(root.join(ACTIVE), serde_json::to_vec(&signed)?)?;
        assert!(active(base).is_err() && !selected(base, &cfg));
        println!("Verified signed receipt, archive, x64 layout, staging, old file retention and altered list rejection.");
        Ok(())
    }

    #[test]
    #[ignore = "explicit upstream download check"]
    fn live_verified_download_and_stage() -> Result<()> {
        let base = tempfile::tempdir()?;
        let events = std::cell::RefCell::new(Vec::new());
        install(base.path(), |event| events.borrow_mut().push(event))?;
        let events = events.into_inner();
        assert!(events.first().is_some_and(|e| e.received==0));
        assert!(events.last().is_some_and(|e| e.verifying && e.received==SIZE));
        assert!(events.windows(2).all(|w| w[1].received > w[0].received));
        println!("Homestead verified. {} progress reports", events.len());
        let current = check(base.path())?.context("Missing installed mod")?;
        assert_eq!(current.installed, VERSION);
        let http = releases::client(20)?;
        let (remote, mut proof) = read_list(&http)?;
        let link = resolve(&http, &remote)?;
        if remote.version == VERSION { assert_eq!(link, URL); }
        proof.list = proof.list.replace("version ", "version 9");
        assert!(Package::signed(&proof).is_err());
        println!("Checked signed list, ZIP metadata and altered receipt rejection");
        let work = tempfile::tempdir()?;
        let mut cfg = Config::default();
        cfg.launch.astral_homestead = true;
        stage(base.path(), work.path(), &cfg, &cfg)?;
        assert!(work.path().join("homestead.dll").is_file());
        assert!(work.path().join("Homestead/README.md").is_file());
        let file = work.path().join("Homestead/homestead.log");
        fs::write(&file, b"test")?;
        save_log(base.path(), work.path())?;
        assert_eq!(fs::read(store(base.path(), false)?.join("homestead-last.log"))?, b"test");
        Ok(())
    }
}
