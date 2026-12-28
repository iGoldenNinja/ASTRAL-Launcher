//! Public ASTRAL and upstream release discovery and verified, non-executing staging.
//! Keep the approved Release in native code. Never deserialize download
//! instructions, digests or URLs supplied by a webview.
use std::{
    collections::HashSet,
    fs::{self, File},
    io::{self, Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use anyhow::{Context, Result, bail, ensure};
use reqwest::{Url, blocking::Client, redirect::Policy};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

const VODKA: &str = "github/skuza-oss--vodka";
const LARP: &str = "larpcity/larp";
const MAX_METADATA: u64 = 2 * 1024 * 1024;
const MAX_CHECKSUMS: u64 = 256 * 1024;
const MAX_ARCHIVE: u64 = 256 * 1024 * 1024;
const MAX_ASTRAL_ARCHIVE: u64 = 384 * 1024 * 1024;
const MAX_FILE: u64 = 128 * 1024 * 1024;
const MAX_UNPACKED: u64 = 768 * 1024 * 1024;
const MAX_ENTRIES: usize = 4096;

// The combined ASTRAL kit can ship the launcher and all graphics DLLs.
fn archive_limit(id: &str) -> u64 {
    if id == "fork" { MAX_ASTRAL_ARCHIVE } else { MAX_ARCHIVE }
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Release {
    pub id: String,
    pub version: String,
    pub newer: bool,
    pub gpu_switch: bool,
    pub larp_gpu: Option<String>,
    pub url: String,
    pub filename: String,
    pub size: u64,
    pub sha256: String,
    #[serde(skip)]
    download_url: String,
}

impl Release {
    // A deliberate same-version GPU migration is never a newer release.
    pub(crate) fn installable(&self) -> bool {
        self.newer || (self.id == "larp" && self.gpu_switch)
    }
}

#[derive(Deserialize)]
struct Metadata {
    tag_name: String,
    draft: bool,
    prerelease: bool,
    html_url: String,
    #[serde(default)]
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    size: u64,
    #[serde(default)]
    state: String,
    uuid: Option<String>,
    browser_download_url: String,
    digest: Option<String>,
}

pub(crate) const ASTRAL: &str = "iGoldenNinja/ASTRAL-Launcher";
const STABLE_FEED: &str = "https://astral-launcher-win.pages.dev/updates/stable.json";
const MAX_FEED: u64 = 1024;

fn repository(id: &str) -> Result<&'static str> {
    match id {
        "larp" => Ok(LARP),
        "vodka" => Ok(VODKA),
        "fork" => Ok(ASTRAL),
        _ => bail!("Unknown build"),
    }
}

// The feed only announces a stable release. It cannot specify a download URL,
// credentials, a different repository or an executable path.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Announcement {
    schema: u8,
    version: String,
    sha256: String,
    size: u64,
}

fn read_announcement(reader: impl Read) -> Result<Announcement> {
    let mut bytes = Vec::new();
    reader.take(MAX_FEED + 1).read_to_end(&mut bytes)?;
    ensure!(bytes.len() as u64 <= MAX_FEED, "ASTRAL update metadata is too large");
    let item: Announcement = serde_json::from_slice(&bytes).context("Invalid ASTRAL update metadata")?;
    ensure!(item.schema == 1 && (1..=MAX_ASTRAL_ARCHIVE).contains(&item.size),
            "Unsupported ASTRAL announcement");
    let (number, _) = version(&item.version)?;
    ensure!(number == item.version && number.split('.').count() == 3, "Invalid ASTRAL version");
    ensure!(digest(&item.sha256)? == item.sha256, "Invalid ASTRAL checksum");
    Ok(item)
}

fn announcement(client: &Client) -> Result<Announcement> {
    // No user identity, local version, system info or token in this GET.
    // The client also rejects redirects originating from any non-GitHub URL.
    let response = client.get(STABLE_FEED)
        .header(reqwest::header::ACCEPT, "application/json")
        .header(reqwest::header::CACHE_CONTROL, "no-cache")
        .send().map_err(reqwest::Error::without_url)?;
    ensure!(response.status().as_u16() == 200, "ASTRAL update service is currently unavailable");
    let json = response.headers().get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok()).and_then(|s| s.split(';').next())
        .is_some_and(|s| s.trim().eq_ignore_ascii_case("application/json"));
    ensure!(json, "ASTRAL update information is unavailable");
    read_announcement(response)
}

fn official_release(
    item: Announcement,
    installed: &str,
    http: &Client,
    latest: impl FnOnce() -> Result<Metadata>,
) -> Result<Release> {
    // Never downgrade a running launcher if a profile is stale or the engine
    // was removed. No GitHub request is needed when there is no offer.
    let local = version(installed)?.1.max(version(env!("CARGO_PKG_VERSION"))?.1);
    if version(&item.version)?.1 <= local {
        return Ok(Release {
            id: "fork".into(), version: item.version, newer: false,
            gpu_switch: false, larp_gpu: None,
            url: String::new(), filename: String::new(), download_url: String::new(),
            size: 0, sha256: String::new(),
        });
    }
    let data = latest()?;
    // 1.1.2 can consume only the legacy name. It must never see an
    // installable package on the new channel, including through an alias.
    ensure!(!data.assets.iter().any(|a| a.name.eq_ignore_ascii_case("astral-win64.zip")),
            "Incompatible legacy ASTRAL asset. This release was blocked.");
    ensure!(data.tag_name == format!("v{}", item.version),
            "ASTRAL is still publishing this release. Check again later.");
    let archive = asset(&data, ASTRAL, "astral-portable-v2-win64.zip", MAX_ASTRAL_ARCHIVE)?;
    ensure!(archive.size == item.size && github_hash(archive)?.as_deref() == Some(item.sha256.as_str()),
            "The website and GitHub disagree. This update was blocked.");
    // The digest above is mandatory for ASTRAL. Never fall back to a user
    // repository, an unverified mirror or an unsigned checksum asset alone.
    inspect("fork", ASTRAL, installed, data, http)
}

// ASTRAL historically used a two-component display version.
pub(crate) fn version(raw: &str) -> Result<(&str, [u64; 3])> {
    let value = raw.strip_prefix(['v', 'V']).unwrap_or(raw);
    let mut parts = [0; 3];
    let mut fields = value.split('.');
    for (index, part) in parts.iter_mut().enumerate() {
        let Some(field) = fields.next() else {
            ensure!(index == 2, "Expected a stable numeric version like 1.1.0");
            break;
        };
        ensure!(
            (1..=9).contains(&field.len()) && field.bytes().all(|b| b.is_ascii_digit())
                && (field == "0" || !field.starts_with('0')),
            "Expected a stable numeric version like 1.1.0"
        );
        *part = field.parse().context("Version number too large")?;
    }
    ensure!(fields.next().is_none(), "Too many version components");
    Ok((value, parts))
}

fn cdn(url: &Url) -> bool {
    url.scheme() == "https"
        && url.port_or_known_default() == Some(443)
        && url.username().is_empty() && url.password().is_none() && url.fragment().is_none()
        && matches!(url.host_str(), Some("release-assets.githubusercontent.com" | "objects.githubusercontent.com"))
}

pub(crate) fn client(timeout: u64) -> Result<Client> {
    Client::builder()
        .user_agent("ASTRAL-Launcher/1.2")
        .https_only(true)
        .connect_timeout(Duration::from_secs(6))
        .timeout(Duration::from_secs(timeout))
        // Fail on API repository transfers. Only a download may redirect,
        // and only once to a GitHub release CDN.
        .redirect(Policy::custom(|attempt| {
            if matches!(attempt.previous(), [source] if source.host_str() == Some("github.com"))
                && cdn(attempt.url())
            {
                attempt.follow()
            } else {
                attempt.error("Unexpected redirect from the release source")
            }
        }))
        .build()
        .context("Creating the release client")
}

pub(crate) fn get(client: &Client, url: &str) -> Result<reqwest::blocking::Response> {
    let response = client.get(url).send().map_err(reqwest::Error::without_url)?;
    match response.status().as_u16() {
        200 => Ok(response),
        404 => bail!("The release server returned 404. Check the public repository and its latest stable release."),
        403 | 429 if response.headers().get("x-ratelimit-remaining").is_some_and(|v| v == "0")
            || response.status().as_u16() == 429 => bail!("Release server rate limit reached. Try again later."),
        _ => bail!("The release server returned HTTP {}", response.status()),
    }
}

pub(crate) fn small(client: &Client, url: &str, limit: u64) -> Result<Vec<u8>> {
    let mut data = Vec::new();
    get(client, url)?.take(limit + 1).read_to_end(&mut data)?;
    ensure!(data.len() as u64 <= limit, "Release metadata exceeds the size limit");
    Ok(data)
}

fn digest(hash: &str) -> Result<String> {
    ensure!(
        hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit()),
        "Invalid SHA-256 checksum"
    );
    Ok(hash.to_ascii_lowercase())
}

fn github_hash(asset: &Asset) -> Result<Option<String>> {
    asset.digest.as_deref().map(|value| {
        digest(value.strip_prefix("sha256:").context("Expected a SHA-256 release digest")?)
    }).transpose()
}

fn manifest_hash(bytes: &[u8], filename: &str) -> Result<String> {
    let mut found = None;
    for line in std::str::from_utf8(bytes)?.trim_start_matches('\u{feff}').lines() {
        let mut fields = line.split_ascii_whitespace();
        let (Some(hash), Some(name)) = (fields.next(), fields.next()) else { continue };
        if name.strip_prefix('*').unwrap_or(name) == filename {
            ensure!(found.is_none() && fields.next().is_none(), "Ambiguous SHA256SUMS.txt entry for {filename}");
            found = Some(digest(hash)?);
        }
    }
    found.with_context(|| format!("SHA256SUMS.txt does not identify {filename}"))
}

// GitHub owner and repository names are case-insensitive, asset names and tags are not.
fn origin(repo: &str) -> &'static str {
    match repo {
        VODKA => "https://git.gtahub.st",
        LARP => "https://git.larpcity.xyz",
        ASTRAL => "https://github.com",
        _ => unreachable!("repository IDs must be resolved locally"),
    }
}

fn latest_url(repo: &str) -> String {
    if repo == ASTRAL {
        format!("https://api.github.com/repos/{repo}/releases/latest")
    } else {
        format!("{}/api/v1/repos/{repo}/releases/latest", origin(repo))
    }
}

// Only use a provider's own attachment, after validating its repository,
// tag, file and HTTPS link. In particular, do not follow mirror redirects.
fn download_link(repo: &str, item: &Asset) -> Result<String> {
    if repo != ASTRAL {
        if let Some(uuid) = &item.uuid {
            ensure!(uuid.len() == 36 && uuid.bytes().enumerate().all(|(i, c)|
                if matches!(i, 8 | 13 | 18 | 23) { c == b'-' } else { c.is_ascii_hexdigit() }),
                "Invalid attachment ID");
            return Ok(format!("{}/attachments/{uuid}", origin(repo)));
        }
    }
    Ok(item.browser_download_url.clone())
}

const LARP_131: &str = "646510d49837cad8b7efc6adb5b48a7e1abcad36da95a07bee05cde66e6dd7a8";
const VODKA_090: &str = "c748557fd805ee45d5ee331cae6b08790b490f0882333018be9ce4759eaa437e";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LarpGpu { Nvidia, Amd, Arc }

impl LarpGpu {
    fn parse(gpu: Option<&str>) -> Result<Self> {
        match gpu {
            Some("nvidia") => Ok(Self::Nvidia),
            Some("amd") => Ok(Self::Amd),
            Some("arc") => Ok(Self::Arc),
            _ => bail!("Choose the GPU for LARP before checking for updates."),
        }
    }

    fn key(self) -> &'static str {
        match self { Self::Nvidia => "nvidia", Self::Amd => "amd", Self::Arc => "arc" }
    }

    fn filename(self, number: &str) -> String {
        let platform = match self {
            Self::Nvidia => "windows",
            Self::Amd => "amd-windows-amd",
            Self::Arc => "arc-windows-arc",
        };
        format!("larp-v{number}-{platform}-FULL.zip")
    }

    // Official Windows FULL release archives. Never accept the other GPU's
    // checksum for a renamed attachment, even with a matching upstream manifest.
    fn pin(self, number: &str) -> Option<&'static str> {
        match (number, self) {
            ("1.3.1", Self::Nvidia) => Some(LARP_131),
            ("1.3.1", Self::Amd) => Some("cc0a6fc2a5e7551d432a38a36b60c4f24f2aca9f9630ce2b7064aab55f50fa50"),
            ("1.3.1", Self::Arc) => Some("165a771190c5693ceb1f7d63743f861cf1ee8e04ffa4935ebc94bc4f14e17e2b"),
            ("1.4.0", Self::Nvidia) => Some("ff347294b3608fcb26c2dba6c75f3071d09814331418ab2572bced16e55b032e"),
            ("1.4.0", Self::Amd) => Some("07497ef1a81a381e1d37183a70366248946c8e1683015d4925ffae0b0d18e7fb"),
            ("1.4.0", Self::Arc) => Some("ee9a94ce2979111d3f338b52e141b868f693f9451528ee16ae1b9ca6f03f7131"),
            _ => None,
        }
    }
}

// A local marker can identify a previous variant. It never supplies a remote
// repository, release tag, download URL, filename or digest.
fn larp_marker(exe: &Path) -> Option<(String, LarpGpu)> {
    if !exe.is_file() { return None }
    let marker = exe.parent()?.parent()?.join("BUILD.txt");
    let meta = fs::symlink_metadata(&marker).ok()?;
    if !meta.is_file() || meta.len() > 16_384 { return None }
    let mut text = String::new();
    File::open(marker).ok()?.take(16_385).read_to_string(&mut text).ok()?;
    if text.len() > 16_384 { return None }
    let line = text.trim_start_matches('\u{feff}').lines().next()?.trim();
    let (tag, platform) = line.strip_prefix("LarpCity v")?.split_once(" - Windows ")?;
    let gpu = match platform {
        "NVIDIA (FULL)" => LarpGpu::Nvidia,
        "AMD (FULL)" => LarpGpu::Amd,
        "Intel Arc (FULL)" => LarpGpu::Arc,
        _ => return None,
    };
    let number = match gpu {
        LarpGpu::Nvidia => tag,
        LarpGpu::Amd => tag.strip_suffix("-amd").unwrap_or(tag),
        LarpGpu::Arc => tag.strip_suffix("-arc").unwrap_or(tag),
    };
    if version(number).ok()?.0 != number || number.split('.').count() != 3 { return None }
    Some((number.to_owned(), gpu))
}

fn checked_larp_marker(exe: &Path, installed: &str) -> Result<Option<LarpGpu>> {
    if !exe.try_exists()? { return Ok(None); }
    let (reported, gpu) = larp_marker(exe)
        .context("LARP installation needs repair. Restore BUILD.txt from the original Windows package.")?;
    ensure!(reported == version(installed)?.0,
        "LARP version mismatch. Restore the original LARP package for {installed} before playing or updating.");
    Ok(Some(gpu))
}

pub(crate) fn installed_larp_gpu(exe: &Path, installed: &str) -> Result<Option<&'static str>> {
    Ok(checked_larp_marker(exe, installed)?.map(|gpu| gpu.key()))
}

#[derive(Debug, Clone, Copy)]
struct LarpSelection {
    target: LarpGpu,
    current: Option<LarpGpu>,
}

// When the project cannot be reached, only offer this fixed recovery copy
// for a missing or older engine. Never report a failed live check as current.
fn archived_larp(installed: &str, target: LarpGpu) -> Result<Release> {
    ensure!(target == LarpGpu::Nvidia && version(installed)?.1 < [1, 3, 1],
            "LARP City unavailable. Your installed copy is unchanged.");
    Ok(Release {
        id: "larp".into(), version: "1.3.1".into(), newer: true,
        gpu_switch: false, larp_gpu: Some(target.key().into()),
        url: "https://git.gtahub.st/github/git.larpcity.xyz--larpcity--larp/releases/tag/v1.3.1".into(),
        filename: "larp-v1.3.1-windows-FULL.zip".into(),
        size: 133_940_605, sha256: LARP_131.into(),
        download_url: "https://git.gtahub.st/attachments/52651bbd-8044-4612-ab19-5df2c22a2fbb".into(),
    })
}

fn same_release_url(actual: &str, repo: &str, suffix: &str) -> bool {
    let base = format!("{}/{repo}/releases/", origin(repo));
    actual.strip_suffix(suffix).is_some_and(|prefix| prefix.eq_ignore_ascii_case(&base))
}

fn asset<'a>(metadata: &'a Metadata, repo: &str, filename: &str, max: u64) -> Result<&'a Asset> {
    if repo == LARP {
        ensure!(!metadata.assets.iter().any(|a| a.name != filename && a.name.eq_ignore_ascii_case(filename)),
                "Ambiguous LARP release asset {filename}");
    }
    let mut matches = metadata.assets.iter().filter(|a| a.name == filename);
    let item = matches.next().with_context(|| format!("Missing release asset {filename}"))?;
    ensure!(matches.next().is_none(), "Multiple assets named {filename}");
    ensure!((item.state == "uploaded" || (repo != ASTRAL && item.state.is_empty())) && (1..=max).contains(&item.size), "Invalid upload or size for {filename}");
    let suffix = format!("download/{}/{filename}", metadata.tag_name);
    ensure!(same_release_url(&item.browser_download_url, repo, &suffix), "Unexpected release URL for {filename}");
    Ok(item)
}

fn inspect(id: &str, repo: &str, installed: &str, data: Metadata, client: &Client) -> Result<Release> {
    inspect_for(id, repo, installed, data, client, None)
}

fn inspect_for(
    id: &str, repo: &str, installed: &str, data: Metadata, client: &Client,
    selection: Option<LarpSelection>,
) -> Result<Release> {
    ensure!(repository(id)? == repo && (repo == LARP) == selection.is_some(), "Unexpected release channel or GPU");
    ensure!(!data.draft && !data.prerelease, "The server did not return a stable release");
    let (number, latest) = version(&data.tag_name).context("Unsupported release tag")?;
    ensure!(number.split('.').count() == 3, "Release tags must use vMAJOR.MINOR.PATCH");
    let (_, local) = version(installed).context("Cannot determine the installed version")?;
    let suffix = format!("tag/{}", data.tag_name);
    ensure!(same_release_url(&data.html_url, repo, &suffix), "Release did not match the requested repository");
    let url = format!("{}/{repo}/releases/{suffix}", origin(repo));

    // LARP publishes different FULL archives under one release tag. Bind the
    // selected GPU to the canonical asset throughout discovery and approval.
    let name = match id {
        "larp" => selection.context("Missing LARP GPU")?.target.filename(number),
        "vodka" => "vodka-win64.zip".to_owned(),
        "fork" => "astral-portable-v2-win64.zip".to_owned(),
        _ => bail!("Unknown release channel"),
    };
    let mut result = Release {
        id: id.into(), version: number.into(), newer: latest > local, url,
        gpu_switch: latest == local && selection.is_some_and(|s| s.current.is_some_and(|gpu| gpu != s.target)),
        larp_gpu: selection.map(|s| s.target.key().to_owned()),
        filename: String::new(), size: 0, sha256: String::new(), download_url: String::new(),
    };
    // No update means there is nothing to approve or download. An old
    // release without binaries is still useful for version comparison.
    let archive = match asset(&data, repo, &name, archive_limit(id)) {
        Ok(item) => item,
        Err(_) if !result.installable() => return Ok(result),
        Err(error) => return Err(error),
    };
    result.sha256 = match github_hash(archive) {
        Ok(Some(hash)) => hash,
        _ if !result.installable() => return Ok(result),
        Err(error) => return Err(error),
        Ok(None) => {
            let sums = asset(&data, repo, "SHA256SUMS.txt", MAX_CHECKSUMS)
                .context("No upload digest or trusted checksum file for this update")?;
            let bytes = small(client, &download_link(repo, sums)?, sums.size)?;
            ensure!(bytes.len() as u64 == sums.size, "Incomplete checksum file");
            if let Some(hash) = github_hash(sums)? {
                ensure!(format!("{:x}", Sha256::digest(&bytes)) == hash, "Checksum file digest mismatch");
            }
            manifest_hash(&bytes, &name)?
        }
    };
    result.filename = name;
    result.size = archive.size;
    result.download_url = download_link(repo, archive)?;
    if repo == VODKA && number == "0.9.0" {
        ensure!(result.sha256 == VODKA_090, "Unexpected VODKA 0.9.0 digest");
    }
    if let Some(pin) = selection.and_then(|s| s.target.pin(number)) {
        ensure!(result.sha256 == pin, "Unexpected LARP {number} digest for {}", result.filename);
    }
    Ok(result)
}

pub(crate) fn check(
    id: &str, installed: &str, larp_gpu: Option<&str>, installed_exe: &Path,
) -> Result<Release> {
    let repo = repository(id)?;
    // Never silently collapse an ambiguous adapter list to NVIDIA.
    let selection = if repo == LARP {
        let target = LarpGpu::parse(larp_gpu)?;
        let current = checked_larp_marker(installed_exe, installed)?;
        Some(LarpSelection { target, current })
    } else {
        ensure!(larp_gpu.is_none(), "GPU selection only applies to LARP");
        None
    };
    let http = client(if id == "fork" { 8 } else { 15 })?;
    let latest = || -> Result<Metadata> {
        let api = latest_url(repo);
        let bytes = small(&http, &api, MAX_METADATA)?;
        serde_json::from_slice(&bytes).context("Invalid release metadata")
    };
    if id == "fork" {
        return official_release(announcement(&http)?, installed, &http, latest);
    }
    let metadata = match latest() {
        Err(e) if repo == LARP && e.downcast_ref::<reqwest::Error>().is_some_and(|e| e.is_connect() || e.is_timeout()) =>
            return archived_larp(installed, selection.context("Missing LARP GPU")?.target),
        other => other?,
    };
    inspect_for(id, repo, installed, metadata, &http, selection)
}

pub(crate) fn safe_path(name: &str) -> Result<PathBuf> {
    ensure!(name.len() <= 230 && name.is_ascii(), "Unsupported release filename");
    let name = name.strip_suffix(['/', '\\']).unwrap_or(name);
    let mut path = PathBuf::new();
    for part in name.split(['/', '\\']) {
        ensure!(
            !part.is_empty() && !part.ends_with(['.', ' ']) && !part.starts_with(' ')
                && !part.bytes().any(|b| b.is_ascii_control() || b"<>:\"|?*~".contains(&b)),
            "Unsafe Windows ZIP path"
        );
        // Windows treats device names as special even with an extension.
        let stem = part.split('.').next().unwrap_or("").trim_end().to_ascii_uppercase();
        ensure!(
            !matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$")
                && !(stem.len() == 4 && (stem.starts_with("COM") || stem.starts_with("LPT"))
                    && stem.as_bytes()[3].is_ascii_digit()),
            "Device name in ZIP path"
        );
        path.push(part);
    }
    Ok(path)
}

fn real_directory(path: &Path) -> Result<()> {
    let meta = fs::symlink_metadata(path)?;
    ensure!(meta.is_dir() && !meta.is_symlink(), "Expected a plain staging directory");
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        ensure!(meta.file_attributes() & 0x400 == 0, "Unexpected reparse point in staging");
    }
    Ok(())
}

// Reject a package for another architecture before it can be activated.
fn verify_exe(path: &Path) -> Result<()> {
    let mut file = File::open(path)?;
    let mut dos = [0; 64];
    file.read_exact(&mut dos)?;
    let offset = u32::from_le_bytes(dos[60..64].try_into()?) as u64;
    ensure!(&dos[..2] == b"MZ" && offset >= 64, "Missing DOS header");
    file.seek(SeekFrom::Start(offset))?;
    let mut pe = [0; 26];
    file.read_exact(&mut pe)?;
    let flags = u16::from_le_bytes([pe[22], pe[23]]);
    ensure!(&pe[..6] == b"PE\0\0\x64\x86" && pe[24..] == [0x0b, 0x02]
        && flags & 0x2002 == 0x0002, "Expected a Windows x64 executable");
    Ok(())
}

fn extract(reader: impl Read + Seek, id: &str, root: &Path) -> Result<()> {
    let mut zip = zip::ZipArchive::new(reader).context("Opening the verified release ZIP")?;
    ensure!((1..=MAX_ENTRIES).contains(&zip.len()), "Invalid number of ZIP entries");
    let mut total = 0u64;
    let runtime = match id {
        "larp" => "larp.exe",
        "vodka" | "fork" => "vodka.exe",

        _ => bail!("Unrecognized runtime"),
    };
    let mut names = HashSet::new();
    let mut found = false;
    for index in 0..zip.len() {
        let mut member = zip.by_index(index)?;
        let mode = member.unix_mode().unwrap_or(0) & 0o170000;
        ensure!(!member.encrypted() && !member.is_symlink()
            && (mode == 0 || mode == if member.is_dir() { 0o040000 } else { 0o100000 }),
            "Unsupported entry type in release ZIP");
        ensure!(member.size() <= MAX_FILE, "ZIP member exceeds the size limit");
        total += member.size();
        ensure!(total <= MAX_UNPACKED, "Release exceeds the extraction limit");
        let relative = safe_path(member.name())?;
        let key = relative.to_string_lossy().to_ascii_lowercase();
        ensure!(names.insert(key), "Duplicate path in release ZIP");
        let file = relative.file_name().and_then(|s| s.to_str()).context("Missing ZIP basename")?;
        let mut dir = root.to_path_buf();
        let parent = if member.is_dir() { relative.as_path() }
            else { relative.parent().context("Invalid ZIP member")? };
        for part in parent {
            dir.push(part);
            match fs::create_dir(&dir) {
                Ok(()) => (),
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => real_directory(&dir)?,
                Err(e) => return Err(e.into()),
            }
        }
        if member.is_dir() {
            ensure!(member.size() == 0, "Directory contains unexpected data");
            continue;
        }
        let target = dir.join(file);
        let expected = member.size();
        {
            let mut dest = File::create_new(&target)?;
            let count = io::copy(&mut (&mut member).take(expected + 1), &mut dest)?;
            ensure!(count == expected, "Uncompressed ZIP member size mismatch");
        }
        let astral_runtime = id == "fork" && relative == Path::new("runtime/ASTRAL.exe");
        if file.eq_ignore_ascii_case(runtime) || astral_runtime {
            ensure!(!found, "Multiple runtime executables in the release");
            let location = relative.to_string_lossy().replace('\\', "/").to_ascii_lowercase();
            ensure!(matches!((id, location.as_str()),
                ("larp", "larp/bin/larp.exe") | ("vodka" | "fork", "vodka.exe")
                    | ("fork", "runtime/vodka.exe" | "runtime/astral.exe")), "Unexpected runtime location");
            verify_exe(&target).context("Unsupported runtime executable")?;
            found = true;
        } else if id == "fork" && file.eq_ignore_ascii_case("ASTRAL.exe") {
            ensure!(relative == Path::new("app/ASTRAL.exe"), "Unexpected ASTRAL executable location");
            verify_exe(&target).context("Unsupported ASTRAL launcher executable")?;
        }
    }
    ensure!(found, "Release does not contain {runtime}");
    Ok(())
}


// A stable ASTRAL update must be the full public package. This record is
// checked inside the ZIP already bound to the matching site and GitHub
// digests. It is a consistency check, not a publisher signature.
fn check_public_kit(root: &Path, expected: &str) -> Result<()> {
    #[derive(Deserialize)]
    struct Record {
        version: String,
        status: String,
        executable_sha256: std::collections::BTreeMap<String, String>,
    }
    let mut bytes = Vec::new();
    File::open(root.join("BUILD-INFO.json")).context("Missing ASTRAL build record")?
        .take(16385).read_to_end(&mut bytes)?;
    ensure!(bytes.len() <= 16384, "Oversized ASTRAL build record");
    let record: Record = serde_json::from_slice(&bytes)?;
    ensure!(fs::read(root.join("app/portable-start")).is_ok_and(|m| m == crate::channels::PORTABLE_V2),
            "This update predates the clean-install requirement.");
    ensure!(record.version == expected && matches!(record.status.as_str(),
        "public release, unsigned" | "public release, signed"),
        "This package is not the public ASTRAL version you approved.");
    let named = root.join("runtime/ASTRAL.exe").is_file();
    ensure!(named ^ root.join("runtime/vodka.exe").is_file(),"Expected a single ASTRAL runtime");
    let engine = if named { "runtime/ASTRAL.exe" } else { "runtime/vodka.exe" };
    for name in ["app/ASTRAL.exe", engine] {
        let hash = record.executable_sha256.get(name).context("Incomplete ASTRAL build record")?;
        let mut actual = Sha256::new();
        let mut file = File::open(root.join(name)).context("Incomplete ASTRAL launcher and engine package")?;
        io::copy(&mut file, &mut actual)?;
        ensure!(format!("{:x}", actual.finalize()) == *hash, "Invalid {name} checksum");
    }
    Ok(())
}

fn stage(
    release: &Release,
    mut stream: impl Read,
    empty_dir: &Path,
    progress: impl Fn(u64, u64),
) -> Result<()> {
    real_directory(empty_dir)?;
    ensure!(fs::read_dir(empty_dir)?.next().is_none(), "Staging directory must be empty");
    let mut temp = tempfile::tempfile_in(empty_dir)?;
    let mut hash = Sha256::new();
    let mut received = 0u64;
    let mut buffer = vec![0u8; 128 * 1024];
    let mut last = Instant::now();
    progress(0, release.size);
    loop {
        let n = stream.read(&mut buffer)?;
        if n == 0 { break; }
        received += n as u64;
        ensure!(received <= release.size, "Release exceeded the approved size");
        temp.write_all(&buffer[..n])?;
        hash.update(&buffer[..n]);
        if last.elapsed() >= Duration::from_millis(150) {
            progress(received, release.size);
            last = Instant::now();
        }
    }
    ensure!(received == release.size, "Incomplete release download");
    ensure!(format!("{:x}", hash.finalize()) == release.sha256, "Release SHA-256 mismatch");
    progress(received, release.size);
    temp.rewind()?;
    extract(temp, &release.id, empty_dir)?;
    if release.id == "fork" { check_public_kit(empty_dir, &release.version)?; }
    // Cross-check the original Windows marker inside the verified ZIP before
    // activation. A mislabeled archive must not switch an engine to a different GPU.
    if release.id == "larp" {
        let expected = LarpGpu::parse(release.larp_gpu.as_deref())?;
        let (number, gpu) = larp_marker(&empty_dir.join("Larp/bin/larp.exe"))
            .context("Missing or unsupported Windows LARP build record")?;
        ensure!(number == release.version && gpu == expected && release.filename == gpu.filename(&number),
                "The LARP package does not match the selected GPU and version");
    }
    Ok(())
}

// Both endpoints are derived from the official version. No URL comes from
// the feed or webview. GitHub still independently authenticates the digest.
// Never retry an altered response or a partial download against another host.
fn website_zip(raw: &str) -> Result<String> {
    let (clean, _) = version(raw)?;
    ensure!(clean == raw && raw.split('.').count() == 3, "Invalid ASTRAL version");
    Ok(format!("https://astral-launcher-win.pages.dev/ASTRAL-{clean}-Windows.zip"))
}

fn transient(status: u16) -> bool { matches!(status, 404 | 408 | 429 | 500..=599) }

fn transfer(http: &Client, release: &Release) -> Result<reqwest::blocking::Response> {
    if release.id != "fork" { return get(http, &release.download_url); }
    let route = website_zip(&release.version)?;
    ensure!(release.filename == "astral-portable-v2-win64.zip"
        && release.download_url == format!("https://github.com/{ASTRAL}/releases/download/v{}/{}",
                                            release.version, release.filename),
        "Unexpected ASTRAL release URL");
    let reply = http.get(route).header(reqwest::header::ACCEPT_ENCODING, "identity")
        .send().map_err(reqwest::Error::without_url);
    match reply {
        Ok(resp) if transient(resp.status().as_u16()) => get(http, &release.download_url),
        Err(err) if err.is_timeout() || err.is_connect() => get(http, &release.download_url),
        Ok(resp) => {
            let header = |key| resp.headers().get(key).and_then(|v| v.to_str().ok());
            ensure!(resp.status().as_u16() == 200 && resp.content_length() == Some(release.size)
                && header("x-astral-source") == Some("r2")
                && header("x-astral-sha256") == Some(release.sha256.as_str()),
                "Unexpected ASTRAL website response. Nothing was installed.");
            Ok(resp)
        }
        Err(e) => Err(e.into()),
    }
}

/// Call only after checking the freshly fetched Release against the one
/// approved by the user. The caller owns the disposable staging directory
/// and must discard its contents on any error.
pub(crate) fn download(
    release: &Release,
    empty_dir: &Path,
    progress: impl Fn(u64, u64),
) -> Result<()> {
    ensure!(release.installable() && (1..=archive_limit(&release.id)).contains(&release.size)
        && !release.download_url.is_empty() && digest(&release.sha256)? == release.sha256,
        "This release cannot be installed");
    let response = transfer(&client(300)?, release)?;
    if let Some(length) = response.content_length() {
        ensure!(length == release.size, "The download size changed since approval");
    }
    stage(release, response, empty_dir, progress)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{cell::Cell, io::Cursor};
    use zip::{ZipWriter, write::SimpleFileOptions};

    #[test]
    fn website_path_and_fallback_are_scoped() -> Result<()> {
        assert_eq!(website_zip("1.2.2")?, "https://astral-launcher-win.pages.dev/ASTRAL-1.2.2-Windows.zip");
        for v in ["../x", "1.2", "v1.2.2", "01.2.2", "1.2.2?url=x", "1.2.2/test", "1.2.2#"] {
            assert!(website_zip(v).is_err(), "{v}");
        }
        for code in [200, 206, 301, 302, 401, 403, 409, 416] { assert!(!transient(code)); }
        for code in [404, 408, 429, 503] { assert!(transient(code)); }
        Ok(())
    }

    #[test]
    #[ignore = "explicit public website delivery test"]
    fn website_matches_github_release() -> Result<()> {
        let http = client(160)?;
        let notice = announcement(&http)?;
        let data = serde_json::from_slice(&small(&http, &latest_url(ASTRAL), MAX_METADATA)?)?;
        let r = inspect("fork", ASTRAL, "0.0.0", data, &http)?;
        assert_eq!((&r.version, &r.sha256, r.size), (&notice.version, &notice.sha256, notice.size));
        let mut resp = transfer(&http, &r)?;
        assert_eq!(resp.url().as_str(), website_zip(&r.version)?);
        let root = tempfile::tempdir()?;
        stage(&r, &mut resp, root.path(), |_, _| {})?;
        assert!(root.path().join("app/ASTRAL.exe").is_file());
        Ok(())
    }

    fn fixture(repo: &str, filename: &str) -> Metadata {
        let base = format!("{}/{repo}/releases", origin(repo));
        Metadata {
            tag_name: "v1.10.1".into(),
            html_url: format!("{base}/tag/v1.10.1"),
            draft: false,
            prerelease: false,
            assets: vec![Asset {
                name: filename.into(),
                size: 100,
                state: "uploaded".into(), uuid: None,
                browser_download_url: format!("{base}/download/v1.10.1/{filename}"),
                digest: Some(format!("sha256:{}", "a".repeat(64))),
            }],
        }
    }

    #[test]
    fn channels_are_pinned_and_only_github_asset_redirects_are_accepted() {
        assert_eq!(repository("vodka").unwrap(), VODKA);
        assert_eq!(repository("larp").unwrap(), LARP);
        assert_eq!(repository("fork").unwrap(), ASTRAL);
        assert!(repository("other/repo").is_err());
        assert!(cdn(&Url::parse("https://release-assets.githubusercontent.com/foo?token=test").unwrap()));
        for bad in ["http://objects.githubusercontent.com/file",
                    "https://objects.githubusercontent.com.attacker.invalid/download",
                    "https://objects.githubusercontent.com:5000/file",
                    "https://user@objects.githubusercontent.com/file",
                    "https://127.0.0.1/file"] {
            assert!(!cdn(&Url::parse(bad).unwrap()), "{bad}");
        }
    }


    #[test]
    fn stable_feed_accepts_only_a_small_fixed_schema() {
        let json = format!(r#"{{"schema":1,"version":"1.10.1","size":100,"sha256":"{}"}}"#, "a".repeat(64));
        assert_eq!(read_announcement(json.as_bytes()).unwrap().size, 100);
        for bad in [
            json.replace("1.10.1", "1.10"), json.replace("1.10.1", "v1.10.1"),
            json.replace("1.10.1", "1.10.1-beta"), json.replace("1.10.1", "01.10.1"),
            json.replace("100", "0"), json.replace("100", "402653185"),
            json.replace("100", "100,\"size\":10"), json.replace("100", "100,\"url\":\"other\""),
            json.replace("aaa", "zzz"), json.replace("schema\":1", "schema\":2"),
            format!("{json}{}", " ".repeat(1024)), "<html>Maintenance</html>".to_string(),
        ] {
            assert!(read_announcement(bad.as_bytes()).is_err(), "{bad}");
        }
    }

    #[test]
    fn official_update_requires_both_hosts_and_never_rolls_back() {
        let http = client(1).unwrap();
        let item = || Announcement { schema: 1, version: "1.10.1".into(), size: 100, sha256: "a".repeat(64) };
        let latest = || fixture(ASTRAL, "astral-portable-v2-win64.zip");
        for local in ["1.10.1", "2.0.0"] {
            let r = official_release(item(), local, &http, || panic!("unneeded request")).unwrap();
            assert!(!r.newer && r.download_url.is_empty());
        }
        let mut old = item();
        old.version = "1.1.2".into();
        assert!(!official_release(old, "0.0.0", &http, || panic!("downgrade")).unwrap().newer);
        let offer = |meta| official_release(item(), "1.1.2", &http, || Ok(meta));
        let verified = offer(latest()).unwrap();
        assert!(verified.newer && verified.sha256 == item().sha256);
        assert_eq!(verified.download_url, format!("https://github.com/{ASTRAL}/releases/download/v1.10.1/astral-portable-v2-win64.zip"));
        for i in 0..10 {
            let mut data = latest();
            match i {
                0 => data.tag_name = "v1.10.2".into(),
                1 => data.assets[0].digest = None,
                2 => data.assets[0].size += 1,
                3 => data.assets[0].digest = Some(format!("sha256:{}", "b".repeat(64))),
                4 => data.draft = true,
                5 => data.prerelease = true,
                6 => data.html_url = data.html_url.replace(ASTRAL, "other/source"),
                7 => data.assets[0].browser_download_url = "https://example.org/astral-portable-v2-win64.zip".into(),
                8 => data.assets.push(fixture(ASTRAL, "ASTRAL-WIN64.zip").assets.pop().unwrap()),
                _ => data.assets.push(latest().assets.pop().unwrap()),
            }
            assert!(offer(data).is_err(), "case {i}");
        }
        assert!(official_release(item(), "1.1.2", &http, || bail!("offline")).is_err());
    }

    #[test]
    fn only_newer_stable_versions_are_installable() {
        let http = client(1).unwrap();
        assert_eq!(version("1.1").unwrap().1, version("v1.1.0").unwrap().1);
        for bad in ["main", "1.0-dev", "v1.2.1-rc.2", "v1.2.3.4", "v1.01.0", "../1.0"] {
            assert!(version(bad).is_err(), "{bad}");
        }
        let repo = ASTRAL;
        let latest = || fixture(repo, "astral-portable-v2-win64.zip");
        let update = inspect("fork", repo, "1.9.9", latest(), &http).unwrap();
        assert!(update.newer);
        assert_eq!(update.version, "1.10.1");
        assert_eq!(update.sha256, "a".repeat(64));
        for local in ["1.10.1", "2.0.0"] {
            let mut source = latest();
            source.assets.clear();
            let current = inspect("fork", repo, local, source, &http).unwrap();
            assert!(!current.newer);
            assert!(current.filename.is_empty());
            assert!(download(&current, Path::new("."), |_, _| unreachable!()).is_err());
        }
        let mut short = latest();
        short.tag_name = "v1.11".into();
        assert!(inspect("fork", repo, "1.1", short, &http).is_err());
        let mut preview = latest();
        preview.prerelease = true;
        assert!(inspect("fork", repo, "1.1", preview, &http).is_err());
        let mut unpublished = latest();
        unpublished.draft = true;
        assert!(inspect("fork", repo, "1.1", unpublished, &http).is_err());
    }

    #[test]
    fn upstream_origins_and_archive_are_scoped() {
        assert_eq!(latest_url(VODKA), "https://git.gtahub.st/api/v1/repos/github/skuza-oss--vodka/releases/latest");
        assert_eq!(latest_url(LARP), "https://git.larpcity.xyz/api/v1/repos/larpcity/larp/releases/latest");
        assert!(archived_larp("1.3.1", LarpGpu::Nvidia).is_err());
        assert!(archived_larp("1.3.2", LarpGpu::Nvidia).is_err());
        assert_eq!(archived_larp("0.0.0", LarpGpu::Nvidia).unwrap().sha256, LARP_131);
        for gpu in [LarpGpu::Amd, LarpGpu::Arc] {
            assert!(archived_larp("0.0.0", gpu).is_err());
        }
        let mut item = fixture(VODKA, "vodka-win64.zip");
        item.assets[0].state.clear();
        item.assets[0].uuid = Some("12345678-abcd-1234-abcd-123456789abc".into());
        let http = client(1).unwrap();
        let check = |data| inspect("vodka", VODKA, "0.8.1", data, &http);
        let mut bad = fixture(VODKA, "vodka-win64.zip");
        bad.assets[0].uuid = Some("../other".into());
        assert!(check(bad).is_err());
        assert_eq!(check(item).unwrap().download_url, "https://git.gtahub.st/attachments/12345678-abcd-1234-abcd-123456789abc");
        let mut other = fixture(VODKA, "vodka-win64.zip");
        other.html_url = other.html_url.replace("git.gtahub.st", "github.com");
        assert!(check(other).is_err());
        let mut fork = fixture(ASTRAL, "astral-portable-v2-win64.zip");
        fork.assets[0].state.clear();
        assert!(inspect("fork", ASTRAL, "0.0.0", fork, &http).is_err());
    }

    #[test]
    fn windows_full_package_and_metadata_are_exact() {
        let http = client(1).unwrap();
        let supported = "larp-v1.10.1-windows-FULL.zip";
        let selection = Some(LarpSelection { target: LarpGpu::Nvidia, current: None });
        let check = |data| inspect_for("larp", LARP, "1.0", data, &http, selection);
        let available = || fixture(LARP, supported);
        assert_eq!(check(available()).unwrap().filename, supported);
        for wrong in ["larp-v1.10.1-windows-UPDATE.zip", "larp-v1.10.1-linux-linux-FULL.zip",
                      "larp-v1.10.1-amd-windows-amd-FULL.zip", "larp-v1.10.1-arc-windows-arc-FULL.zip"] {
            assert!(check(fixture(LARP, wrong)).is_err());
        }
        let mut duplicate = available();
        duplicate.assets.extend(available().assets);
        assert!(check(duplicate).is_err());
        let mut large = available();
        large.assets[0].size = MAX_ARCHIVE + 1;
        assert!(check(large).is_err());
        let mut missing = available();
        missing.assets[0].digest = None;
        assert!(check(missing).is_err());
        let mut invalid = available();
        invalid.assets[0].digest = Some("sha256:000".into());
        assert!(check(invalid).is_err());
        let mut redirected = available();
        redirected.assets[0].browser_download_url =
            redirected.assets[0].browser_download_url.replace(LARP, "lookalike/larp");
        assert!(check(redirected).is_err());
    }

    #[test]
    fn larp_needs_one_explicit_gpu_before_network_access() {
        let absent = Path::new("no-installed-engine");
        for value in [None, Some(""), Some("intel"), Some("auto"), Some("linux"), Some("amd/../nvidia")] {
            assert!(check("larp", "1.3.1", value, absent).unwrap_err().to_string().contains("Choose the GPU"));
        }
        for id in ["fork", "vodka"] {
            assert!(check(id, "1.3.1", Some("amd"), absent).unwrap_err().to_string().contains("only applies to LARP"));
        }
    }

    fn larp_packages(tag: &str) -> Metadata {
        let base = format!("{}/{LARP}/releases", origin(LARP));
        let mut meta = Metadata {
            tag_name: format!("v{tag}"),
            draft: false, prerelease: false,
            html_url: format!("{base}/tag/v{tag}"),
            assets: Vec::new(),
        };
        for (target, suffix) in [(LarpGpu::Arc, "arc-windows-arc"), (LarpGpu::Nvidia, "windows"),
                                 (LarpGpu::Amd, "amd-windows-amd")] {
            let name = format!("larp-v{tag}-{suffix}-FULL.zip");
            let hash = target.pin(tag).unwrap();
            meta.assets.push(Asset {
                browser_download_url: format!("{base}/download/v{tag}/{name}"),
                name, size: 150_000_000, state: String::new(), uuid: None,
                digest: Some(format!("sha256:{hash}")),
            });
        }
        meta
    }

    #[test]
    fn windows_full_verifies_every_gpu_and_blocks_cross_variant_substitution() -> Result<()> {
        let http = client(1)?;
        for tag in ["1.3.1", "1.4.0"] {
            for (index, target) in [LarpGpu::Arc, LarpGpu::Nvidia, LarpGpu::Amd].into_iter().enumerate() {
                let selected = Some(LarpSelection { target, current: None });
                let offer = |data| inspect_for("larp", LARP, "0.0.0", data, &http, selected);
                let r = offer(larp_packages(tag))?;
                assert!(r.newer && r.installable() && !r.gpu_switch);
                assert_eq!(r.larp_gpu.as_deref(), Some(target.key()));
                assert_eq!(r.filename, larp_packages(tag).assets[index].name);
                assert_eq!(r.sha256, target.pin(tag).unwrap());
                let mut missing = larp_packages(tag);
                missing.assets.remove(index);
                assert!(offer(missing).is_err());
                let mut renamed = larp_packages(tag);
                renamed.assets[index].digest = renamed.assets[(index + 1) % 3].digest.clone();
                assert!(offer(renamed).is_err());
                let mut duplicate = larp_packages(tag);
                let mut alias = larp_packages(tag).assets.remove(index);
                alias.name.make_ascii_lowercase();
                duplicate.assets.push(alias);
                assert!(offer(duplicate).is_err());
            }
        }
        Ok(())
    }

    #[test]
    fn switch_requires_a_known_different_variant_of_the_same_release() -> Result<()> {
        let http = client(1)?;
        let plan = |version, current| inspect_for("larp", LARP, version, larp_packages("1.4.0"),
            &http, Some(LarpSelection { target: LarpGpu::Arc, current }));
        let r = plan("1.4.0", Some(LarpGpu::Nvidia))?;
        assert!(r.installable() && r.gpu_switch && !r.newer);
        let json = serde_json::to_value(&r)?;
        assert_eq!(json["gpuSwitch"], true);
        assert_eq!(json["larpGpu"], "arc");
        assert!(json.get("downloadUrl").is_none());
        for (version, current) in [("1.4.0", None), ("1.4.0", Some(LarpGpu::Arc)),
                                   ("1.4.1", Some(LarpGpu::Amd))] {
            let blocked = plan(version, current)?;
            assert!(!blocked.installable() && !blocked.gpu_switch && !blocked.newer);
            assert!(download(&blocked, Path::new("."), |_, _| unreachable!()).is_err());
        }
        let upgrade = plan("1.3.1", Some(LarpGpu::Nvidia))?;
        assert!(upgrade.newer && !upgrade.gpu_switch);
        Ok(())
    }

    #[test]
    fn windows_build_marker_matches_official_full_variants_only() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let marker = dir.path().join("BUILD.txt");
        let exe = dir.path().join("bin/larp.exe");
        fs::create_dir(dir.path().join("bin"))?;
        fs::write(&exe, b"inert")?;
        assert!(installed_larp_gpu(&exe, "1.4.0").is_err());
        for (tag, platform, expected) in [
            ("1.3.1", "NVIDIA", "nvidia"), ("1.3.1", "AMD", "amd"), ("1.3.1", "Intel Arc", "arc"),
            ("1.4.0", "NVIDIA", "nvidia"), ("1.4.0-amd", "AMD", "amd"), ("1.4.0-arc", "Intel Arc", "arc"),
        ] {
            fs::write(&marker, format!("\u{feff}LarpCity v{tag} - Windows {platform} (FULL)\r\nOther fields\r\n"))?;
            let expected_version = tag.split('-').next().unwrap();
            assert_eq!(installed_larp_gpu(&exe, expected_version)?, Some(expected));
            assert!(installed_larp_gpu(&exe, "1.2.0").is_err());
            assert!(check("larp", "1.2.0", Some("amd"), &exe).unwrap_err().to_string().contains("mismatch"));
            assert_eq!(larp_marker(&exe).unwrap().0, tag.split('-').next().unwrap());
        }
        for bad in ["v1.4.0-amd - Windows Intel Arc (FULL)", "v1.4.0 - Windows AMD (UPDATE)",
                    "v1.4.0 - Windows Intel (FULL)", "v1.4.0 - Linux (FULL)",
                    "v1.4.0 - Windows NVIDIA (FULL) [Test]", "v1.4-rc.4 - Windows AMD (FULL)"] {
            fs::write(&marker, format!("LarpCity {bad}"))?;
            assert!(installed_larp_gpu(&exe, "1.4.0").is_err());
        }
        fs::write(&marker, format!("LarpCity v1.4.0 - Windows AMD (FULL)\n{}", "x".repeat(16_384)))?;
        assert!(installed_larp_gpu(&exe, "1.4.0").is_err());
        Ok(())
    }

    #[test]
    fn wrong_gpu_or_wrong_version_inside_archive_blocks_activation() -> Result<()> {
        let http = client(1)?;
        let selection = Some(LarpSelection { target: LarpGpu::Arc, current: Some(LarpGpu::Amd) });
        let name = "larp-v1.10.1-arc-windows-arc-FULL.zip";
        let mut r = inspect_for("larp", LARP, "1.10.1", fixture(LARP, name), &http, selection)?;
        for (line, accepts) in [
            ("LarpCity v1.10.1-arc - Windows Intel Arc (FULL)", true),
            ("LarpCity v1.10.1 - Windows NVIDIA (FULL)", false),
            ("LarpCity v1.10.0-arc - Windows Intel Arc (FULL)", false),
            ("LarpCity v1.10.1-arc - Windows Intel Arc (UPDATE)", false),
            ("", false),
        ] {
            let bytes = zip_fixture(&[("Larp/bin/larp.exe", &header()), ("Larp/BUILD.txt", line.as_bytes())]);
            r.sha256 = format!("{:x}", Sha256::digest(&bytes));
            r.size = bytes.len() as u64;
            let dir = tempfile::tempdir()?;
            assert_eq!(stage(&r, bytes.as_slice(), dir.path(), |_, _| {}).is_ok(), accepts, "{line}");
        }
        Ok(())
    }

    #[test]
    fn fallback_checksums_are_bound_to_one_exact_asset_name() {
        let name = "vodka-win64.zip";
        let line = format!("{} *{name}\r\n", "D".repeat(64));
        assert_eq!(manifest_hash(line.as_bytes(), name).unwrap(), "d".repeat(64));
        assert!(manifest_hash(line.repeat(2).as_bytes(), name).is_err());
        assert!(manifest_hash(line.replace('*', "other/").as_bytes(), name).is_err());
        assert!(manifest_hash(line.replace('D', "Z").as_bytes(), name).is_err());
    }

    fn zip_fixture(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
        for (name, bytes) in files {
            zip.start_file(name, SimpleFileOptions::default()).unwrap();
            zip.write_all(bytes).unwrap();
        }
        zip.finish().unwrap().into_inner()
    }

    // Just enough header bytes for the architecture check. Never executed.
    fn header() -> Vec<u8> {
        let mut bytes = vec![0; 90];
        bytes[..2].copy_from_slice(b"MZ");
        bytes[60] = 64;
        bytes[64..70].copy_from_slice(b"PE\0\0\x64\x86");
        bytes[86..90].copy_from_slice(&[0x22, 0, 0x0b, 0x02]);
        bytes
    }

    #[test]
    fn astral_accepts_combined_kit_or_runtime_alone() {
        let http = client(1).unwrap();
        let repo = ASTRAL;
        let mut offer = fixture(repo, "astral-portable-v2-win64.zip");
        offer.assets[0].size = 300 * 1024 * 1024;
        let release = inspect("fork", repo, "1.1.1", offer, &http).unwrap();
        assert!(release.newer);
        assert!(MAX_FILE >= 58_956_912 && MAX_UNPACKED >= 268_027_748);
        let bytes = zip_fixture(&[
            ("runtime/vodka.exe", &header()),
            ("runtime/shader-replace/item.compute.dxil", b"shader"),
            ("runtime/dlss/nvngx_dlss.dll", b"library"),
            ("runtime/licenses/NOTICE.txt", b"notice"),
            ("app/ASTRAL.exe", &header()),
            ("LICENSE", b"license"),
        ]);
        let dir = tempfile::tempdir().unwrap();
        extract(Cursor::new(bytes), "fork", dir.path()).unwrap();
        assert_eq!(fs::read(dir.path().join("runtime/dlss/nvngx_dlss.dll")).unwrap(), b"library");
        assert_eq!(fs::read(dir.path().join("app/ASTRAL.exe")).unwrap(), header());
        let stripped = zip_fixture(&[("vodka.exe", &header()), ("shader-replace/file.dxil", b"shader")]);
        let separate = tempfile::tempdir().unwrap();
        extract(Cursor::new(stripped), "fork", separate.path()).unwrap();
        let wrong = zip_fixture(&[("runtime/vodka.exe", &header()), ("app/ASTRAL.exe", b"invalid")]);
        let tmp = tempfile::tempdir().unwrap();
        assert!(extract(Cursor::new(wrong), "fork", tmp.path()).is_err());
    }

    #[test]
    fn public_updates_require_the_complete_approved_kit() {
        let http = client(1).unwrap();
        let mut offered = inspect("fork", ASTRAL, "1.1.0", fixture(ASTRAL, "astral-portable-v2-win64.zip"), &http).unwrap();
        let exe = header();
        let hash = format!("{:x}", Sha256::digest(&exe));
        let record = serde_json::json!({
            "version":"1.10.1", "status":"public release, unsigned",
            "executable_sha256":{"app/ASTRAL.exe":hash,"runtime/vodka.exe":hash}
        });
        for i in 0..9 {
            let mut manifest = record.clone();
            match i {
                1 => manifest["status"] = "private review candidate, unsigned".into(),
                2 => manifest["version"] = "1.10.2".into(),
                3 => manifest["executable_sha256"]["runtime/vodka.exe"] = "f".repeat(64).into(),
                _ => (),
            }
            let engine = if i >= 6 { "runtime/ASTRAL.exe" } else { "runtime/vodka.exe" };
            if i >= 6 {
                let sha = manifest["executable_sha256"].as_object_mut().unwrap().remove("runtime/vodka.exe").unwrap();
                manifest["executable_sha256"][engine] = if i == 7 { "f".repeat(64).into() } else { sha };
            }
            let text = manifest.to_string();
            let mut files = vec![(engine, exe.as_slice()), ("BUILD-INFO.json", text.as_bytes())];
            if i == 8 { files.push(("runtime/vodka.exe",exe.as_slice())); }
            if i != 4 { files.push(("app/ASTRAL.exe", exe.as_slice())); }
            if i != 5 { files.push(("app/portable-start", crate::channels::PORTABLE_V2)); }
            let zip = zip_fixture(&files);
            offered.size = zip.len() as u64;
            offered.sha256 = format!("{:x}", Sha256::digest(&zip));
            let dir = tempfile::tempdir().unwrap();
            assert_eq!(stage(&offered, zip.as_slice(), dir.path(), |_,_|{}).is_ok(), matches!(i, 0 | 6), "case {i}");
        }
    }

    #[test]
    fn stage_checks_size_and_digest_before_writing_files() {
        let bytes = zip_fixture(&[("Larp/bin/larp.exe", &header()),
            ("Larp/BUILD.txt", b"LarpCity v1.10.1 - Windows NVIDIA (FULL)\r\n")]);
        let http = client(1).unwrap();
        let meta = fixture(LARP, "larp-v1.10.1-windows-FULL.zip");
        let mut release = inspect_for("larp", LARP, "1.1", meta, &http,
            Some(LarpSelection { target: LarpGpu::Nvidia, current: None })).unwrap();
        release.size = bytes.len() as u64;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path();
        let last = Cell::new(0);
        let run = |r: &Release| stage(r, bytes.as_slice(), path, |n, _| last.set(n));
        assert!(run(&release).is_err());
        release.sha256 = format!("{:x}", Sha256::digest(&bytes));
        release.size += 1;
        assert!(run(&release).is_err());
        release.size -= 2;
        assert!(run(&release).is_err());
        assert_eq!(fs::read_dir(path).unwrap().count(), 0);

        release.size += 1;
        run(&release).unwrap();
        assert_eq!(last.get(), release.size);
        assert_eq!(fs::read(path.join("Larp/bin/larp.exe")).unwrap(), header());
        assert!(run(&release).is_err());
    }

    #[test]
    fn reject_unsafe_windows_paths_links_duplicate_files_and_wrong_architecture() {
        for name in ["../escape", "ok/../escape", r"C:\outside", r"\\host\share",
                     "/absolute", "x/DIR./file", "bin/aux.txt", "CON", "x/COM2.txt",
                     "x/LPT1.exe", "nested//path", "file.exe:stream", "a~1.txt"] {
            assert!(safe_path(name).is_err(), "{name}");
        }
        let reject = |bytes: Vec<u8>| {
            let dir = tempfile::tempdir().unwrap();
            assert!(extract(Cursor::new(bytes), "vodka", dir.path()).is_err());
        };
        let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
        zip.add_symlink("bin", "../outside", SimpleFileOptions::default()).unwrap();
        zip.start_file("vodka.exe", SimpleFileOptions::default()).unwrap();
        zip.write_all(&header()).unwrap();
        reject(zip.finish().unwrap().into_inner());
        reject(zip_fixture(&[("vodka.exe", &header()), ("a.txt", b"a"), ("A.txt", b"b")]));
        reject(zip_fixture(&[("larp.exe", &header())]));
        let mut x86 = header();
        x86[68..70].copy_from_slice(&[0x4c, 0x01]);
        reject(zip_fixture(&[("vodka.exe", &x86)]));
    }

    #[test]
    fn check_local_release_package_when_provided() {
        let Some(path)=std::env::var_os("ASTRAL_RELEASE_TEST") else {return};
        let dir=tempfile::tempdir().unwrap();
        extract(std::fs::File::open(path).unwrap(), "fork", dir.path()).unwrap();
        for item in ["app/ASTRAL.exe", "runtime/vodka.exe", "runtime/shader-replace"] {
            assert!(dir.path().join(item).exists(), "{item}");
        }
        // Exercise real portable first run and reopen, without executing either
        // application or reading settings from an existing installation.
        let base = dir.path().join("app");
        assert_eq!(fs::read(base.join("portable-start")).unwrap(),crate::channels::PORTABLE_V2);
        for item in ["runtime/SDL3.dll", "runtime/D3D12", "app/launcher-config.json", "app/install-generation.txt"] {
            assert!(!dir.path().join(item).exists(), "Fresh kit unexpectedly supplied {item}");
        }
        assert!(!base.join("builds.json").exists());
        // Deliberately overlay an inert old library in the extracted test
        // copy. It must not be moved, executed or migrated into any profile.
        let stale = dir.path().join("runtime/SDL3.dll");
        fs::write(&stale, b"stale library fixture").unwrap();
        assert!(crate::channels::open_library(&base).unwrap_err().to_string().contains("clean installation"));
        assert!(!base.join("builds.json").exists());
        assert_eq!(fs::read(&stale).unwrap(), b"stale library fixture");
        fs::remove_file(&stale).unwrap();
        crate::channels::open_library(&base).unwrap();
        assert!(!stale.exists());
        assert!(base.join("install-generation.txt").is_file());
        crate::shared_saves::enable_all(&base).unwrap();
        let first = fs::read(base.join("builds.json")).unwrap();
        let config = crate::config::Config::load(&base).unwrap();
        assert_eq!(crate::astral::identify(&base, &config).unwrap(), "fork");
        // Earlier updaters require the archive name. First open migrates
        // only the verified game and records its new path.
        let game = dir.path().join("runtime/ASTRAL.exe");
        assert_eq!(config.paths.larp_exe, game);
        assert!(game.is_file());
        assert!(!dir.path().join("runtime/vodka.exe").exists());
        assert!(config.paths.game_dir.as_os_str().is_empty());
        assert!(config.paths.data_dir.starts_with(&base));
        assert_eq!(crate::astral::builds(&base).unwrap().len(), 3);
        assert!(!base.join("portable-start").exists());
        crate::channels::open_library(&base).unwrap();
        assert_eq!(fs::read(base.join("builds.json")).unwrap(), first);
    }
}
