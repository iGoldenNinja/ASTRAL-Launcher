//! Local, additive exchange of immutable, content-addressed files. Each
//! engine still owns its directory, manifests, journals and cache validation.
//! Both supported engines publish via temporary files + rename. Replacing a
//! hard link in one profile leaves the other profile's file intact.
use crate::{astral, config::Config, save_import::plain_dir, settings};
use anyhow::{Context, Result, ensure};
use std::{
    collections::{BTreeMap, HashSet},
    fs,
    io::{self, Read},
    path::{Path, PathBuf},
    time::{Duration, Instant, UNIX_EPOCH},
};

const MAX_ENTRY: u64 = 64 * 1024 * 1024;
const LAYERS: [(&str, usize); 2] = [("shaders", 64), ("pipelines/blobs", 32)];
type Index = BTreeMap<String, [u64; 3]>;

pub(crate) struct Plan {
    caches: PathBuf,
    active: &'static str,
    peer: &'static str,
}

fn supported(id: &str, version: &str) -> bool {
    let prefix = match id {
        "fork" => "1.2.",
        "vodka" => "0.8.",
        _ => return false,
    };
    version
        .strip_prefix(prefix)
        .is_some_and(|patch| !patch.is_empty() && patch.bytes().all(|b| b.is_ascii_digit()))
}

pub(crate) fn plan(base: &Path, config: &Config) -> Option<Plan> {
    if !config.launch.share_shaders {
        return None;
    }
    let caches = base.parent()?.join("caches");
    let builds = astral::builds(base).ok()?;
    let current = builds
        .iter()
        .find(|b| b.paths.larp_exe == config.paths.larp_exe)?;
    let (active, peer) = match current.id.as_str() {
        "fork" => ("fork", "vodka"),
        "vodka" => ("vodka", "fork"),
        _ => return None,
    };
    let other = builds.iter().find(|b| b.id == peer)?;
    // Only exchange files in the installation's managed caches. A custom
    // folder may be off-volume, on network storage or deliberately isolated.
    let managed = |path: &Path, id: &str| {
        path.as_os_str()
            .eq_ignore_ascii_case(caches.join(id).as_os_str())
    };
    (supported(active, &current.version)
        && supported(peer, &other.version)
        && managed(&config.paths.cache_dir, active)
        && managed(&other.paths.cache_dir, peer))
    .then_some(Plan {
        caches,
        active,
        peer,
    })
}

#[derive(Default, Debug)]
pub(crate) struct Stats {
    shaders: usize,
    pipelines: usize,
    skipped: usize,
    scanned: usize,
    elapsed: Duration,
}

impl Stats {
    pub(crate) fn summary(&self) -> String {
        format!(
            "Local shader sharing added {} shaders and {} pipeline blobs in {:.2}s. {} changed buckets, {} rejected entries. The runtime checks compatibility before use.",
            self.shaders,
            self.pipelines,
            self.elapsed.as_secs_f64(),
            self.scanned,
            self.skipped
        )
    }
}

// Check every managed directory component before descending. A missing
// source directory simply means that build has not generated any entries.
fn directory(path: &Path, create: bool) -> Result<bool> {
    match fs::symlink_metadata(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            if !create {
                return Ok(false);
            }
            fs::create_dir(path)?;
        }
        Err(e) => return Err(e.into()),
        Ok(_) => {}
    }
    ensure!(
        plain_dir(path),
        "Skipping linked or non-directory cache path"
    );
    Ok(true)
}

fn folder(root: &Path, layer: &str, create: bool) -> Result<PathBuf> {
    let mut path = root.to_owned();
    for component in layer.split('/') {
        path.push(component);
        directory(&path, create)?;
    }
    Ok(path)
}

#[cfg(windows)]
fn linked(m: &fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    m.file_attributes() & 0x400 != 0
}

#[cfg(not(windows))]
fn linked(m: &fs::Metadata) -> bool {
    m.file_type().is_symlink()
}

fn stamp(path: &Path) -> Result<u64> {
    match fs::symlink_metadata(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(0),
        Err(e) => Err(e.into()),
        Ok(m) => {
            ensure!(m.is_dir() && !linked(&m), "Skipping a linked cache bucket");
            Ok(m.modified()?
                .duration_since(UNIX_EPOCH)?
                .as_nanos()
                .try_into()?)
        }
    }
}

fn stamps(dirs: &[PathBuf; 3]) -> Result<[u64; 3]> {
    Ok([stamp(&dirs[0])?, stamp(&dirs[1])?, stamp(&dirs[2])?])
}

fn names(path: &Path, exists: bool, length: usize) -> Result<HashSet<String>> {
    let mut keys = HashSet::new();
    if exists {
        for entry in fs::read_dir(path)? {
            let Ok(name) = entry?.file_name().into_string() else {
                continue;
            };
            if name.len() == length && name.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
            {
                keys.insert(name);
            }
        }
    }
    Ok(keys)
}

fn valid(key: &str, bytes: &[u8]) -> bool {
    // Match the engine's VSH5 key-bound digest and VICBLOB1 envelope.
    // Don't import manifests, legacy translations, or guess a new key.
    match key.len() {
        64 if bytes.len() >= 48 && bytes.starts_with(b"VSH5") => {
            let Ok(raw) = blake3::Hash::from_hex(key) else {
                return false;
            };
            let (body, digest) = bytes.split_at(bytes.len() - 32);
            let stage = u32::from_le_bytes(body[4..8].try_into().unwrap());
            let n = u32::from_le_bytes(body[8..12].try_into().unwrap()) as usize;
            stage < 8
                && (4..=body.len() - 12).contains(&n)
                && &body[12..16] == b"DXBC"
                && blake3::Hasher::new()
                    .update(raw.as_bytes())
                    .update(body)
                    .finalize()
                    .as_bytes()
                    == digest
        }
        32 if bytes.len() > 32 && bytes.starts_with(b"VICBLOB1") => {
            let n = u64::from_le_bytes(bytes[8..16].try_into().unwrap());
            n == (bytes.len() - 32) as u64
                && blake3::hash(&bytes[32..]).as_bytes()[..16] == bytes[16..32]
        }
        _ => false,
    }
}

fn verified(path: &Path, key: &str, buffer: &mut Vec<u8>) -> Result<bool> {
    let mut options = fs::OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.custom_flags(0x0020_0000); // FILE_FLAG_OPEN_REPARSE_POINT
    }
    let meta = fs::symlink_metadata(path)?;
    if !meta.is_file() || linked(&meta) || !(33..=MAX_ENTRY).contains(&meta.len()) {
        return Ok(false);
    }
    let file = options.open(path)?;
    let opened = file.metadata()?;
    if !opened.is_file() || linked(&opened) || opened.len() != meta.len() {
        return Ok(false);
    }
    buffer.clear();
    file.take(MAX_ENTRY + 1).read_to_end(buffer)?;
    Ok(buffer.len() as u64 == meta.len() && valid(key, buffer))
}

fn load_index(path: &Path) -> Result<Index> {
    match fs::symlink_metadata(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Index::new()),
        Err(e) => Err(e.into()),
        Ok(m) => {
            ensure!(m.is_file() && !linked(&m), "Unexpected shader index path");
            if m.len() > 128 * 1024 {
                return Ok(Index::new());
            }
            // A missing or interrupted receipt costs one directory scan.
            Ok(serde_json::from_slice(&fs::read(path)?).unwrap_or_default())
        }
    }
}

impl Plan {
    pub(crate) fn merge(
        &self,
        cancelled: impl Fn() -> bool,
        mut progress: impl FnMut(u64, u64),
    ) -> Result<Stats> {
        let start = Instant::now();
        let mut stats = Stats::default();
        let mut last = start;
        ensure!(plain_dir(&self.caches), "Missing or linked cache root");
        let peer = self.caches.join(self.peer);
        let target = self.caches.join(self.active);
        directory(&peer, false)?;
        directory(&target, true)?;
        let pool = folder(&self.caches, "shared-shaders/v1", true)?;
        let receipt = pool.join(format!("{}.json", self.active));
        let previous = load_index(&receipt)?;
        let mut index = Index::new();
        let mut bytes = Vec::new();
        for (layer_num, (layer, length)) in LAYERS.into_iter().enumerate() {
            let roots = [
                folder(&peer, layer, false)?,
                folder(&pool, layer, true)?,
                folder(&target, layer, true)?,
            ];
            for i in 0..256 {
                ensure!(!cancelled(), "Shader sharing canceled");
                let shard = format!("{i:02x}");
                let id = format!("{layer}/{shard}");
                let dirs = roots.each_ref().map(|p| p.join(&shard));
                let before = stamps(&dirs)?;
                if previous.get(&id) == Some(&before) || (before[0] == 0 && before[1] == 0) {
                    index.insert(id, before);
                    continue;
                }

                stats.scanned += 1;
                let from = names(&dirs[0], before[0] != 0, length - 2)?;
                let shared = names(&dirs[1], before[1] != 0, length - 2)?;
                let existing = names(&dirs[2], before[2] != 0, length - 2)?;
                let mut ready = false;
                for name in shared.union(&from) {
                    if existing.contains(name) {
                        continue;
                    }
                    ensure!(!cancelled(), "Shader sharing canceled");
                    if last.elapsed() >= Duration::from_millis(250) {
                        progress((layer_num * 256 + i) as u64, (LAYERS.len() * 256) as u64);
                        last = Instant::now();
                    }
                    let in_pool = shared.contains(name);
                    let source = if in_pool { &dirs[1] } else { &dirs[0] };
                    let entry = source.join(name);
                    if !verified(&entry, &format!("{shard}{name}"), &mut bytes)? {
                        stats.skipped += 1;
                        continue;
                    }
                    if !ready {
                        directory(&dirs[1], true)?;
                        directory(&dirs[2], true)?;
                        ready = true;
                    }
                    // No copies of multi-GB trees. These operations never
                    // overwrite files. Interruption leaves complete entries
                    // and no new receipt, so the next launch can resume.
                    let pooled = dirs[1].join(name);
                    if !in_pool {
                        fs::hard_link(&entry, &pooled).context("Creating a shared shader link")?;
                    }
                    fs::hard_link(&pooled, dirs[2].join(name))
                        .context("Adding a local shader link")?;
                    if length == 64 {
                        stats.shaders += 1;
                    } else {
                        stats.pipelines += 1;
                    }
                }
                let after = stamps(&dirs)?;
                if before[0] == after[0] {
                    index.insert(id, after);
                }
            }
        }
        if index != previous {
            settings::atomic_write(&receipt, &serde_json::to_vec(&index)?)?;
        }
        stats.elapsed = start.elapsed();
        Ok(stats)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{LaunchOptions, Paths};
    use std::cell::Cell;

    fn shader(id: u8) -> (String, Vec<u8>) {
        let key = [id; 32];
        let mut body = b"VSH5\x01\0\0\0\x04\0\0\0DXBC".to_vec();
        let hash = blake3::Hasher::new().update(&key).update(&body).finalize();
        body.extend_from_slice(hash.as_bytes());
        (
            format!("shaders/{id:02x}/{}", format!("{id:02x}").repeat(31)),
            body,
        )
    }

    fn pipeline() -> (String, Vec<u8>) {
        let payload = b"pipeline";
        let mut b = b"VICBLOB1".to_vec();
        b.extend_from_slice(&(payload.len() as u64).to_le_bytes());
        b.extend_from_slice(&blake3::hash(payload).as_bytes()[..16]);
        b.extend_from_slice(payload);
        (format!("pipelines/blobs/21/{}", "ab".repeat(15)), b)
    }

    fn write(root: &Path, name: &str, bytes: &[u8]) -> Result<()> {
        let file = root.join(name);
        fs::create_dir_all(file.parent().unwrap())?;
        fs::write(file, bytes)?;
        Ok(())
    }

    fn fixture(caches: &Path) -> Plan {
        Plan {
            caches: caches.into(),
            active: "fork",
            peer: "vodka",
        }
    }

    fn run(p: &Plan) -> Result<Stats> {
        p.merge(|| false, |_, _| {})
    }

    #[test]
    fn eligible_pairs_follow_updates_and_old_preferences() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let base = temp.path().join("app");
        fs::create_dir(&base)?;
        let mut builds: Vec<_> = [("larp", "1.3.1"), ("vodka", "0.8.0"), ("fork", "1.1.5")]
            .into_iter()
            .map(|(id, version)| astral::Build {
                id: id.into(),
                version: version.into(),
                paths: Paths {
                    larp_exe: base.join(id).join("game.exe"),
                    data_dir: base.join("profiles").join(id).join("data"),
                    cache_dir: temp.path().join("caches").join(id),
                    ..Paths::default()
                },
            })
            .collect();
        let mut config = Config {
            paths: builds[2].paths.clone(),
            ..Config::default()
        };
        config.launch = serde_json::from_str::<LaunchOptions>("{}")?;
        let save = |list: &[astral::Build]| {
            fs::write(base.join("builds.json"), serde_json::to_vec(list).unwrap())
        };
        save(&builds)?;
        assert!(plan(&base, &config).is_none());
        builds[2].version = "1.2.0".into();
        save(&builds)?;
        assert_eq!(plan(&base, &config).unwrap().peer, "vodka");
        builds[1].version = "0.8.1".into();
        save(&builds)?;
        config.paths = builds[1].paths.clone();
        assert_eq!(plan(&base, &config).unwrap().peer, "fork");
        config.launch.share_shaders = false;
        assert!(plan(&base, &config).is_none());
        config.launch.share_shaders = true;
        config.paths.cache_dir = temp.path().join("custom");
        assert!(plan(&base, &config).is_none());
        config.paths = builds[0].paths.clone();
        assert!(plan(&base, &config).is_none());
        for unsupported in ["0.7.0", "0.8.beta", "0.8.1.2", "0.9.0", "1.0.0"] {
            assert!(!supported("vodka", unsupported));
        }
        Ok(())
    }

    #[test]
    fn both_directions_unchanged_buckets_recovery_and_private_files() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let p = fixture(tmp.path());
        let stock = tmp.path().join("vodka");
        let fork = tmp.path().join("fork");
        let pool = tmp.path().join("shared-shaders/v1");
        let (a, ab) = shader(1);
        let (b, bb) = shader(2);
        let (blob, payload) = pipeline();
        write(&stock, &a, &ab)?;
        write(&stock, &blob, &payload)?;
        write(&fork, &b, &bb)?;
        for file in [
            "shaders/prep-inflight",
            "pipelines/manifest",
            "shaders/01/bad.exe",
            "shaders/01/warm.tmp",
            "notes",
        ] {
            write(&stock, file, b"private")?;
        }
        let stats = run(&p)?;
        assert_eq!((stats.shaders, stats.pipelines, stats.skipped), (1, 1, 0));
        for dest in [&pool, &fork] {
            assert_eq!(fs::read(dest.join(&a))?, ab);
            assert_eq!(fs::read(dest.join(&blob))?, payload);
            assert!(!dest.join("shaders/prep-inflight").exists());
            assert!(!dest.join("shaders/01/bad.exe").exists());
            assert!(!dest.join("pipelines/manifest").exists());
            assert!(!dest.join("notes").exists());
        }
        assert_eq!(run(&p)?.scanned, 0);
        let reverse = Plan {
            active: "vodka",
            peer: "fork",
            ..fixture(tmp.path())
        };
        assert_eq!(run(&reverse)?.shaders, 1);
        assert_eq!(fs::read(stock.join(&b))?, bb);
        // A runtime's replacement by rename must not change any other profile.
        settings::atomic_write(&stock.join(&a), b"replacement")?;
        assert_eq!(fs::read(fork.join(&a))?, ab);
        assert_eq!(fs::read(pool.join(&a))?, ab);
        fs::remove_file(fork.join(&a))?;
        fs::write(pool.join("fork.json"), b"incomplete")?;
        assert_eq!(run(&p)?.shaders, 1);
        assert_eq!(fs::read(fork.join(&a))?, ab);
        assert_eq!(fs::read(stock.join(&a))?, b"replacement");
        Ok(())
    }

    #[test]
    fn rejects_corrupt_wrong_key_legacy_and_existing_entries() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let p = fixture(tmp.path());
        let stock = tmp.path().join("vodka");
        let fork = tmp.path().join("fork");
        let (a, bytes) = shader(4);
        write(&stock, &a, &bytes)?;
        write(&fork, &a, b"keep me")?;
        let (b, _) = shader(5);
        write(&stock, &b, &bytes)?;
        let (c, mut v1) = shader(6);
        v1[3] = b'1';
        write(&stock, &c, &v1)?;
        let (d, mut v5) = shader(7);
        v5[15] ^= 1;
        write(&stock, &d, &v5)?;
        let (e, mut blob) = pipeline();
        blob[16] ^= 1;
        write(&stock, &e, &blob)?;
        let stats = run(&p)?;
        assert_eq!((stats.shaders, stats.pipelines, stats.skipped), (0, 0, 4));
        for name in [b, c, d, e] {
            assert!(!fork.join(name).exists());
        }
        assert_eq!(fs::read(fork.join(&a))?, b"keep me");
        Ok(())
    }

    #[test]
    fn interrupted_transfer_resumes_without_replacing_links() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let p = fixture(tmp.path());
        for id in 0..4 {
            let (name, data) = shader(id);
            write(&tmp.path().join("vodka"), &name, &data)?;
        }
        let visits = Cell::new(0);
        assert!(
            p.merge(
                || {
                    visits.set(visits.get() + 1);
                    visits.get() > 4
                },
                |_, _| {}
            )
            .is_err()
        );
        assert!(!tmp.path().join("shared-shaders/v1/fork.json").exists());
        assert_eq!(run(&p)?.shaders, 2);
        assert_eq!(run(&p)?.scanned, 0);
        Ok(())
    }

    #[cfg(windows)]
    #[test]
    fn refuses_linked_shared_directory() -> Result<()> {
        let dir = tempfile::tempdir()?;
        fs::create_dir(dir.path().join("other"))?;
        let status = std::process::Command::new("cmd.exe")
            .current_dir(dir.path())
            .args(["/D", "/C", "mklink", "/J", "shared-shaders", "other"])
            .output()?;
        assert!(status.status.success());
        assert!(run(&fixture(dir.path())).is_err());
        assert_eq!(fs::read_dir(dir.path().join("other"))?.count(), 0);
        fs::remove_dir(dir.path().join("shared-shaders"))?;
        Ok(())
    }

    #[test]
    #[ignore = "Requires an explicitly disposable standalone copy of a real cache"]
    fn disposable_cache_exchange() -> Result<()> {
        let root =
            PathBuf::from(std::env::var_os("ASTRAL_SHADER_FIXTURE").context("fixture required")?);
        ensure!(
            root.is_absolute()
                && root.file_name().is_some_and(|v| v == "cache-fixture")
                && fs::read(root.join("DISPOSABLE"))? == b"test-only"
                && !root.join("app").exists()
                && plain_dir(&root),
            "Invalid test root"
        );
        let dir = root.join("caches");
        let p = fixture(&dir);
        let first = p.merge(|| false, |done, total| println!("Sharing {done}/{total}"))?;
        println!("First pass: {}", first.summary());
        let again = run(&p)?;
        println!("Second pass: {}", again.summary());
        assert_eq!(again.scanned, 0);
        assert_eq!(first.skipped, 0);
        let other = run(&Plan {
            active: "vodka",
            peer: "fork",
            ..fixture(&dir)
        })?;
        println!("Reverse pass: {}", other.summary());
        Ok(())
    }
}
