use std::{
    fs::{self, File, OpenOptions},
    io::{BufRead, BufReader, Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    process::{Child, Command, ExitStatus, Stdio},
    sync::{Arc, Mutex, mpsc},
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager};

use crate::{
    config::{self, Config, GAME_EXE, PlayStationInput},
    settings::{self, DEFAULT, SETTINGS, Values},
};

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Kind {
    Play,
    Shaders,
    Profile,
}

impl Kind {
    fn label(self) -> &'static str {
        match self {
            Self::Play => "Play",
            Self::Shaders => "Prepare Shaders",
            Self::Profile => "NVIDIA Shader Profile",
        }
    }
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct Status {
    kind: Kind,
    active: bool,
    message: String,
    done: Option<u64>,
    total: Option<u64>,
    failed: bool,
    cancelled: bool,
    startup_error: Option<StartupError>,
    save_warning: bool,
}

#[derive(Serialize, Clone)]
pub struct Line {
    pub source: &'static str,
    pub text: String,
}

#[derive(Default)]
struct Active {
    kind: Option<Kind>,
    child: Option<Child>,
    shader_plan: Option<crate::shader_limit::Plan>,
    cancelled: bool,
}

#[derive(Clone, Default)]
pub struct Runner {
    active: Arc<Mutex<Active>>,
}

pub fn command(path: impl AsRef<std::ffi::OsStr>) -> Command {
    let mut command = Command::new(path);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    command
}

fn ps_single_quote(text: &str) -> String {
    // PowerShell reads U+2018, U+2019, U+201A and U+201B as a single quote too.
    let mut quoted = String::with_capacity(text.len() + 2);
    quoted.push('\'');
    for c in text.chars() {
        quoted.push(c);
        if matches!(c, '\'' | '\u{2018}' | '\u{2019}' | '\u{201A}' | '\u{201B}') {
            quoted.push(c);
        }
    }
    quoted.push('\'');
    quoted
}

/// A declined UAC prompt exits 1223 (ERROR_CANCELLED), not `exit $null` (0).
#[cfg(windows)]
pub(crate) fn run_nvprofile_elevated(exe: &Path, root: &Path) -> bool {
    let script = format!(
        "try {{ $p = Start-Process -FilePath {} -ArgumentList 'nvprofile' -WorkingDirectory {} -Verb RunAs -WindowStyle Hidden -Wait -PassThru -ErrorAction Stop }} catch {{ exit 1223 }}; if (-not $p) {{ exit 1223 }}; exit $p.ExitCode",
        ps_single_quote(&exe.to_string_lossy()),
        ps_single_quote(&root.to_string_lossy()),
    );
    command("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-WindowStyle", "Hidden", "-Command", &script])
        .status()
        .is_ok_and(|s| s.success() || s.code() == Some(3))
}

#[cfg(not(windows))]
pub(crate) fn run_nvprofile_elevated(_exe: &Path, _root: &Path) -> bool {
    false
}

/// Warns in the launcher console before Play / Prepare Shaders when foreign
/// files (such as Victory/ReVictory or LarpCity shader packs) are mixed into
/// VODKA's `shader-replace/` folder.
fn warn_foreign_shaders(config: &Config, root: &Path, output: &mut Output) {
    let Some(dir) = crate::pcsetup::resolve_shader_replace_dir(config, root) else {
        return;
    };
    let audit = crate::pcsetup::audit_shader_replace(&dir);
    if audit.foreign_files.is_empty() {
        return;
    }
    let marker = if audit.has_victory_marker {
        " (Victory / ReVictory shader pack detected)"
    } else {
        ""
    };
    output.note(&format!(
        "Warning: found {} foreign file(s) in shader-replace{marker} — foreign shader packs can cause missing pipelines or a black 3D world. Open PC Setup -> Remove foreign shaders to clean it.",
        audit.foreign_files.len(),
    ));
}

const RAW_MOUSE_THREAD: &str = "LARP_MOUSE_RAW_THREAD";

// A manual uninstall can leave the backup and INI beside the restored
// loader. Only read contents when the two nonempty files are the same size.
fn different_loaders(game_dir: &Path) -> std::io::Result<bool> {
    let original = game_dir.join("amd_fidelityfx_loader_xbox_original.dll");
    let active = game_dir.join("amd_fidelityfx_loader_xbox.dll");
    let (a, b) = (original.metadata()?, active.metadata()?);
    if !a.is_file() || !b.is_file() || a.len() == 0 || b.len() == 0 {
        return Ok(false);
    }
    if a.len() != b.len() {
        return Ok(true);
    }
    let (mut original, mut active) = (File::open(original)?, File::open(active)?);
    let (mut left, mut right) = ([0; 8192], [0; 8192]);
    let mut remaining = a.len();
    while remaining > 0 {
        let n = remaining.min(left.len() as u64) as usize;
        original.read_exact(&mut left[..n])?;
        active.read_exact(&mut right[..n])?;
        if left[..n] != right[..n] {
            return Ok(true);
        }
        remaining -= n as u64;
    }
    Ok(false)
}

/// TrueKeys needs WM_INPUT on the game window (#250). Its INI can survive an
/// uninstall, and the original loader may have been renamed before the replacement
/// was installed. Require all three files before changing the Play child.
fn apply_truekeys_compat(
    child: &mut Command,
    kind: Kind,
    game_dir: &Path,
    user_value: Option<&std::ffi::OsStr>,
) -> bool {
    if kind != Kind::Play || user_value.is_some() || game_dir.as_os_str().is_empty() {
        return false;
    }
    if !game_dir.join("truekeys.ini").is_file() || !different_loaders(game_dir).unwrap_or(false) {
        return false;
    }
    child.env(RAW_MOUSE_THREAD, "0");
    true
}

/// Silently ensures the NVIDIA driver shader-heap profile is registered for
/// `vodka.exe` before launching Play; prompts UAC once only when exit code 2
/// indicates the profile needs administrator privileges to be created/updated.
fn ensure_nvprofile(exe: &Path, root: &Path, output: &mut Output) {
    let is_nvidia = crate::hardware::detect()
        .gpu
        .is_some_and(|gpu| gpu.to_ascii_lowercase().contains("nvidia"));
    if !is_nvidia || !exe.is_file() {
        return;
    }
    let Ok(status) = command(exe).current_dir(root).arg("nvprofile").status() else {
        return;
    };
    if status.code() == Some(2) {
        output.message("Applying NVIDIA driver shader profile (UAC prompt)…");
        output.note("NVIDIA driver shader heap profile needs one-time administrator approval.");
        if run_nvprofile_elevated(exe, root) {
            output.note("NVIDIA driver shader heap profile applied.");
        } else {
            output.note("Skipped NVIDIA driver shader heap profile (elevation canceled or failed); continuing launch.");
        }
    }
}

pub fn runtime_dir(exe: &Path) -> Result<PathBuf> {
    config::validate_path("larpExe", exe)?;
    Ok(exe
        .parent()
        .context("The LARP executable needs a parent directory")?
        .to_owned())
}

fn resolve_runtime_dir(root: &Path, game_dir: &Path, subdir: &str, marker: &str) -> Option<PathBuf> {
    [root.join(subdir), game_dir.join("bin").join(subdir)]
        .into_iter()
        .find(|dir| dir.join(marker).is_file())
}

fn resolve_mfg_unlocker(
    root: &Path,
    launch: &config::LaunchOptions,
    streamline_present: bool,
) -> Result<Option<PathBuf>> {
    if !launch.use_mfg_unlocker || !streamline_present {
        return Ok(None);
    }
    if !launch.mfg_unlocker.as_os_str().is_empty() {
        config::validate_path("mfgUnlocker", &launch.mfg_unlocker)?;
        return Ok(Some(launch.mfg_unlocker.clone()));
    }
    let runtime = root.join("mfg").join("MFGUnlocker.dll");
    Ok(runtime.is_file().then_some(runtime))
}

/// The MFG Unlocker's overlay settings, beside the working directory.
const MFG_UI_INI: &str = "RTX40MFG-UI.ini";

/// `text` (an `RTX40MFG-UI.ini`) with `[Overlay] FirstLaunchMenuShown=1`, so
/// the unlocker does not open its menu over the game on the first start, or
/// `None` when it already says so. Users still open it with its hotkey.
fn mfg_menu_marked_seen(text: &str) -> Option<String> {
    let mut lines: Vec<String> = text.lines().map(str::to_owned).collect();
    let mut section = String::new();
    let mut overlay_end = None;
    for (i, line) in lines.iter_mut().enumerate() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') {
            section = trimmed.to_ascii_lowercase();
            continue;
        }
        if section == "[overlay]" {
            overlay_end = Some(i + 1);
            if let Some((key, value)) = trimmed.split_once('=') {
                if key.trim().eq_ignore_ascii_case("FirstLaunchMenuShown") {
                    if value.trim() == "1" {
                        return None;
                    }
                    *line = "FirstLaunchMenuShown=1".to_owned();
                    return Some(lines.join("\r\n") + "\r\n");
                }
            }
        }
    }
    match overlay_end.or_else(|| lines.iter().position(|l| l.trim().eq_ignore_ascii_case("[overlay]")).map(|i| i + 1)) {
        Some(at) => lines.insert(at, "FirstLaunchMenuShown=1".to_owned()),
        None => {
            if lines.last().is_some_and(|l| !l.trim().is_empty()) {
                lines.push(String::new());
            }
            lines.push("[Overlay]".to_owned());
            lines.push("FirstLaunchMenuShown=1".to_owned());
        }
    }
    Some(lines.join("\r\n") + "\r\n")
}

fn overlay_theme_env(theme: &config::Theme) -> String {
    let mut parts = Vec::with_capacity(1 + theme.colors.len());
    // The game knows the base palettes and applies token overrides in order.
    // Use those names on both runtimes, then append the user's custom colors.
    let base = match theme.preset.as_str() {
        "astral" => "paper;bg=#f4f7f5;bg-elevated=#ffffff;surface=#f2ebf8;surface-hover=#e5dcf7;border=#c693e4;border-strong=#a665b4;fg=#0a0f0c;fg-muted=#494453;fg-subtle=#655a71;accent=#7272f6;ok=#167258;warn=#935910;danger=#ac3051",
        "astral-night" => "obsidian;bg=#151322;bg-elevated=#1d192e;surface=#29243b;surface-hover=#383050;border=#3f3756;border-strong=#746390;fg=#f8f6ff;fg-muted=#d2cbe4;fg-subtle=#b7afcf;accent=#aa9fff;ok=#6be6b5;warn=#ffcb87;danger=#ff90ad",
        preset => preset,
    };
    parts.push(base.to_owned());
    for (key, value) in &theme.colors {
        parts.push(format!("{key}={value}"));
    }
    parts.join(";")
}

#[test]
fn astral_overlay_uses_game_presets_and_respects_custom_colors() {
    let mut theme = config::Theme::default();
    assert!(overlay_theme_env(&theme).starts_with("paper;bg=#f4f7f5;"));
    theme.preset = "astral-night".into();
    let night = overlay_theme_env(&theme);
    assert!(night.starts_with("obsidian;bg=#151322;"));
    assert!(night.contains(";fg=#f8f6ff;"));
    assert!(night.contains(";accent=#aa9fff;"));
    theme.colors.insert("accent".into(), "#c693e4".into());
    assert!(overlay_theme_env(&theme).ends_with(";accent=#c693e4"));
    theme.preset = "zinc".into();
    assert_eq!(overlay_theme_env(&theme), "zinc;accent=#c693e4");
}

/// The `LARP_*` variables `prepare_command` sets (or leaves unset on purpose) from the
/// launcher's settings. The settings page's own launch keys (`SETTINGS` entries with an `env`,
/// such as `LARP_RESOLUTION`) are managed too, through [`is_managed_larp_env`].
const MANAGED_LARP_ENV_KEYS: &[&str] = &[
    "LARP_LOG",
    "LARP_GAME_DIR",
    "LARP_CACHE_DIR",
    "LARP_SHADER_REPLACE",
    "LARP_DATA_DIR",
    "LARP_DLSS_PATH",
    "LARP_FSR_PATH",
    "LARP_XESS_PATH",
    "LARP_STREAMLINE_DIR",
    "LARP_MNK_BINDINGS",
    "LARP_OVERLAY_THEME",
    "LARP_XESS_FG",
    "LARP_MFG_UNLOCKER",
    "LARP_DLSS_PRESET",
    "LARP_DLSS_INT8",
    "LARP_DLSS_INT8_DIR",
    "LARP_OWNED",
    "LARP_RT",
    "LARP_SUBRENDER_WORKERS",
    "LARP_LAZY_PIPELINES",
    "LARP_PERF_OVERLAY",
    "LARP_HIDE_PIPELINE_BANNER",
    "LARP_GAME_LANGUAGE",
    "LARP_ULTRAWIDE",
    "LARP_MODS_DIR",
    "LARP_NO_TEARING",
    "LARP_VSYNC",
    "LARP_ASYNC_COMPUTE",
    "LARP_WEATHER_FIX",
    "LARP_DS_TRIGGERS",
    "LARP_DS_HAPTICS",
    "LARP_DS_TRIGGER_STRENGTH",
    "LARP_DS_LIGHTBAR",
    "LARP_MIP_BIAS",
    "LARP_KEPT_MIPS_MB",
    "LARP_DSTORAGE_CACHE_GB",
];

/// A `LARP_*` variable (its name in upper case) the launcher owns: cleared before each launch
/// so a value from an earlier run or the launcher's own environment cannot leak into this one.
/// Any other `LARP_*` variable is a user's diagnostic or tuning override and passes through.
fn is_managed_larp_env(upper_name: &str) -> bool {
    MANAGED_LARP_ENV_KEYS.contains(&upper_name)
        || SETTINGS
            .iter()
            .filter_map(|def| def.env)
            .any(|key| key.eq_ignore_ascii_case(upper_name))
}

const NATIVE_MODS_OVERRIDE: &str = "LARP_NO_MODS";

fn prepare_command(config: &Config, root: &Path, kind: Kind) -> Result<Command> {
    let paths = &config.paths;
    ensure!(
        !config::is_launcher_exe(&paths.larp_exe),
        "Choose the game engine in Settings → Game & Paths. This file opens the launcher."
    );
    if let Some(reason) = crate::cpu::incompatibility(&paths.larp_exe) {
        anyhow::bail!(reason);
    }
    let mut child = command(&paths.larp_exe);
    child.current_dir(root);
    child
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    // Clear only the launcher's own `LARP_*` keys: user overrides such as
    // `LARP_PIPELINE_WORKERS` or `LARP_RT_FAST_TRACE` reach the game (#57, #66).
    for (key, _) in std::env::vars_os() {
        let name = key.to_string_lossy().to_ascii_uppercase();
        if is_managed_larp_env(&name) {
            child.env_remove(key);
        }
    }
    child.env("LARP_LOG", "info").env("NO_COLOR", "1");
    if kind == Kind::Profile {
        return Ok(child);
    }

    config::validate_path("gameDir", &paths.game_dir)?;
    config::validate_path("cacheDir", &paths.cache_dir)?;
    config::validate_path("shaderReplace", &paths.shader_replace)?;

    fs::create_dir_all(&paths.cache_dir).context("Creating the shader cache directory")?;
    child
        .env("LARP_GAME_DIR", &paths.game_dir)
        .env("LARP_CACHE_DIR", &paths.cache_dir);
    let shader_replace = if !paths.shader_replace.as_os_str().is_empty() {
        if !paths.shader_replace.is_dir() {
            anyhow::bail!(
                "The configured shader-replace folder does not exist: {}. Select the folder for this runtime under Settings → Advanced.",
                paths.shader_replace.display()
            );
        }
        Some(paths.shader_replace.clone())
    } else {
        let runtime = root.join("shader-replace");
        runtime.is_dir().then_some(runtime)
    };
    let Some(dir) = shader_replace else {
        anyhow::bail!(
            "Missing 'shader-replace' folder ({}). Extract the full runtime archive, including shader replacements.",
            root.join("shader-replace").display()
        );
    };
    child.env("LARP_SHADER_REPLACE", dir);
    if kind == Kind::Shaders {
        return Ok(child);
    }

    // A moved game folder can leave a stale, automatically saved path (#311).
    // Only a missing file should fall back. Keep reporting invalid or inaccessible paths.
    let saved_bindings = !paths.bindings.as_os_str().is_empty()
        && paths
            .bindings
            .try_exists()
            .context("Checking the key bindings file (Settings -> Keybinds)")?;
    if saved_bindings {
        config::validate_path("bindings", &paths.bindings)
            .context("Key bindings file (Settings -> Keybinds)")?;
    }
    let data = config::data_dir(&paths.data_dir)?;
    child.env("LARP_DATA_DIR", data);
    let dlss_dir = resolve_runtime_dir(root, &paths.game_dir, "dlss", "nvngx_dlss.dll")
        .unwrap_or_else(|| root.join("dlss"));
    let fsr_dir = resolve_runtime_dir(
        root,
        &paths.game_dir,
        "fsr",
        "amd_fidelityfx_loader_dx12.dll",
    )
    .unwrap_or_else(|| root.join("fsr"));
    let xess_dir = resolve_runtime_dir(root, &paths.game_dir, "xess", "libxess.dll")
        .or_else(|| resolve_runtime_dir(root, &paths.game_dir, "xess", "libxess_fg.dll"))
        .unwrap_or_else(|| root.join("xess"));
    let streamline_dir =
        resolve_runtime_dir(root, &paths.game_dir, "streamline", "sl.interposer.dll");
    child
        .env("LARP_DLSS_PATH", dlss_dir)
        .env("LARP_FSR_PATH", fsr_dir)
        .env("LARP_XESS_PATH", &xess_dir);
    if let Some(ref dir) = streamline_dir {
        child.env("LARP_STREAMLINE_DIR", dir);
    }
    let bindings_file = if saved_bindings {
        Some(paths.bindings.clone())
    } else {
        let candidate = paths.game_dir.join("bindings.ini");
        if candidate.is_file() {
            Some(candidate)
        } else if crate::bindings::save(&candidate, crate::bindings::Bindings::default()).is_ok() {
            Some(candidate)
        } else {
            let fallback = paths.data_dir.join("bindings.ini");
            if fallback.is_file()
                || crate::bindings::save(&fallback, crate::bindings::Bindings::default()).is_ok()
            {
                Some(fallback)
            } else {
                None
            }
        }
    };
    if let Some(bindings) = bindings_file {
        child.env("LARP_MNK_BINDINGS", bindings);
    }
    child.env("LARP_OVERLAY_THEME", overlay_theme_env(&config.theme));

    let launch = &config.launch;
    let saved_settings = crate::settings::load(&paths.data_dir).unwrap_or_default();
    let xess_fg_mult = if saved_settings
        .get("frame_generator")
        .map(String::as_str)
        == Some("xess")
    {
        match saved_settings.get("frame_generation").map(String::as_str) {
            Some("2x") => Some("2"),
            Some("3x") => Some("3"),
            Some("4x") => Some("4"),
            _ => None,
        }
    } else {
        None
    };
    if let Some(mult) = xess_fg_mult {
        child.env("LARP_XESS_FG", mult);
    } else if let Some(mfg) =
        resolve_mfg_unlocker(root, launch, streamline_dir.is_some())?
    {
        child.env("LARP_MFG_UNLOCKER", mfg);
        // VODKA already configures the unlocker: keep its first-launch menu closed.
        let ini = root.join(MFG_UI_INI);
        // Only a missing file is an empty one: a file that cannot be read as
        // text keeps the user's settings instead of being replaced.
        let text = match fs::read_to_string(&ini) {
            Ok(text) => Some(text),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Some(String::new()),
            Err(error) => {
                eprintln!("could not read {}: {error}", ini.display());
                None
            }
        };
        if let Some(seen) = text.as_deref().and_then(mfg_menu_marked_seen) {
            if let Err(error) = fs::write(&ini, seen) {
                eprintln!("could not write {}: {error}", ini.display());
            }
        }
    }
    if launch.resolution != DEFAULT {
        let resolution = SETTINGS.iter().find(|def| def.key == "resolution").unwrap();
        child.env(resolution.env.unwrap(), &launch.resolution);
    }
    if launch.dlss_preset != DEFAULT {
        child.env("LARP_DLSS_PRESET", &launch.dlss_preset);
    }
    if launch.dlss_int8 != "off" {
        let dir = resolve_runtime_dir(root, &paths.game_dir, "dlss-int8", "dlssg_sm86.dll")
            .unwrap_or_else(|| root.join("dlss-int8"));
        child
            .env("LARP_DLSS_INT8", &launch.dlss_int8)
            .env("LARP_DLSS_INT8_DIR", dir);
    }
    let owned = [
        (launch.ultimate_edition, "9PN4LLBR8RCH"),
        (launch.vice_city_pack, "9PLVSSH8849X"),
    ]
    .into_iter()
    .filter_map(|(owned, id)| owned.then_some(id))
    .collect::<Vec<_>>();
    if !owned.is_empty() {
        child.env("LARP_OWNED", owned.join(","));
    }

    child
        .env("LARP_RT", "hardware")
        .env(
            "LARP_SUBRENDER_WORKERS",
            launch.subrender_workers.to_string(),
        )
        .env(
            "LARP_LAZY_PIPELINES",
            if launch.lazy_pipelines { "1" } else { "0" },
        )
        .env(
            "LARP_PERF_OVERLAY",
            if launch.perf_overlay { "1" } else { "0" },
        )
        .env("LARP_ULTRAWIDE", if launch.ultrawide { "1" } else { "0" });
    // Optional mods never block shader preparation or Play. A missing
    // custom folder is reported in Mods and can be cleared there.
    if launch.disable_native_mods {
        child.env(NATIVE_MODS_OVERRIDE, "1");
    } else if let Ok(Some(dir)) = crate::mods::extra_dir(config) {
        child.env("LARP_MODS_DIR", dir);
    }
    if launch.hide_pipeline_banner {
        child.env("LARP_HIDE_PIPELINE_BANNER", "1");
    }
    if !launch.game_language.is_empty() && launch.game_language != "auto" {
        child.env("LARP_GAME_LANGUAGE", &launch.game_language);
    }
    if !launch.allow_tearing {
        child.env("LARP_NO_TEARING", "1");
    }
    if launch.vsync {
        child.env("LARP_VSYNC", "1");
    }
    if !launch.async_compute {
        child.env("LARP_ASYNC_COMPUTE", "0");
    }
    if launch.weather_fix {
        child.env("LARP_WEATHER_FIX", "1");
    }
    // GPU crash diagnostics: the engine's device-removed data (DRED) switch,
    // set only when on. Not managed: a `LARP_D3D12_DRED` a user set by hand
    // is a diagnostic override and still reaches the game with this off.
    if launch.gpu_crash_diagnostics {
        child.env("LARP_D3D12_DRED", "1");
    }
    // Auto inherits both overrides, including a disabled HID reader. Native
    // wins over SDL in the runtime, so reset that preference when requesting
    // SDL. Auto mode still allows HID fallback if SDL cannot open the pad.
    match launch.ds_input {
        PlayStationInput::Auto => {}
        PlayStationInput::Native => {
            child.env("LARP_DUALSENSE", "native").env("LARP_DS_SDL", "0");
        }
        PlayStationInput::Sdl => {
            child.env("LARP_DUALSENSE", "auto").env("LARP_DS_SDL", "1");
        }
    }
    // DualSense: left unset when on, so they turn on only while a PlayStation
    // pad is connected (`1` would force the PS5 rumble curve on Xbox pads too).
    if !launch.ds_triggers {
        child.env("LARP_DS_TRIGGERS", "0");
    }
    if !launch.ds_haptics {
        child.env("LARP_DS_HAPTICS", "0");
    }
    if matches!(launch.ds_trigger_strength.as_str(), "strong" | "medium" | "weak" | "off") {
        child.env("LARP_DS_TRIGGER_STRENGTH", &launch.ds_trigger_strength);
    }
    if launch.ds_lightbar != "dynamic" && !launch.ds_lightbar.is_empty() {
        child.env("LARP_DS_LIGHTBAR", &launch.ds_lightbar);
    }
    if let Some(bias) = launch.mip_bias {
        child.env("LARP_MIP_BIAS", bias.to_string());
    }
    if let Some(mb) = launch.kept_mips_mb {
        child.env("LARP_KEPT_MIPS_MB", mb.to_string());
    }
    if let Some(cap) = launch.dstorage_cache_gb {
        child.env("LARP_DSTORAGE_CACHE_GB", cap.to_string());
    }

    if paths.larp_exe.file_name().is_some_and(|n|n.eq_ignore_ascii_case("larp.exe")) && paths.larp_exe.is_file() {
        return Ok(child);
    }
    child
        .arg("run")
        .arg(paths.game_dir.join(GAME_EXE))
        .arg("--execute")
        .args(["--console", &launch.console]);
    for (flag, value) in [
        ("--stream-budget", launch.stream_budget),
        ("--card-budget", launch.card_budget),
    ] {
        if let Some(value) = value {
            child.arg(flag).arg(value.to_string());
        }
    }
    child.arg("--");
    if launch.skip_intro {
        child.arg("-skipToIIS");
    }
    Ok(child)
}

// Older runtimes accept these Full and Fast spellings too. Balanced needs
// a newer runtime and must never silently run a different preparation mode.
fn prepare_args(mode: &str) -> &'static [&'static str] {
    match mode {
        "fast" => &[],
        "balanced" => &["--prepare-mode", "balanced"],
        _ => &["--pipelines"],
    }
}

fn append_preparation(child: &mut Command, config: &Config, root: &Path, id: &str) {
    let paths = &config.paths;
    let launch = &config.launch;
    child.arg("prepare-shaders").arg(&paths.game_dir);
    if id == "fork" {
        // 0.8.0 keys offline pipelines by console, and reads screen effects
        // from the selected profile. Older stock engines lack this option.
        child.args(["--console", &launch.console]);
        if paths.data_dir.is_absolute() {
            child.env("LARP_DATA_DIR", &paths.data_dir);
        }
        // Match the playback manifest for Balanced. Do not perform any of
        // Play's binding, save, overlay or third-party plug-in setup here.
        if launch.prepare_mode == "balanced" {
            child.env("LARP_RT", "hardware")
                .env("LARP_ULTRAWIDE", if launch.ultrawide { "1" } else { "0" });
            if let Some(path) = resolve_runtime_dir(root, &paths.game_dir, "streamline", "sl.interposer.dll") {
                child.env("LARP_STREAMLINE_DIR", path);
            }
            if launch.resolution != DEFAULT {
                child.env("LARP_RESOLUTION", &launch.resolution);
            }
            if launch.disable_native_mods {
                child.env(NATIVE_MODS_OVERRIDE, "1");
            } else if let Ok(Some(dir)) = crate::mods::extra_dir(config) {
                child.env("LARP_MODS_DIR", dir);
            }
            if let Some(bias) = launch.mip_bias {
                child.env("LARP_MIP_BIAS", bias.to_string());
            }
        }
    }
    child.args(prepare_args(&launch.prepare_mode));
}

#[test]
fn astral_preparation_uses_the_selected_console_without_changing_stock_cli() {
    let temp = tempfile::tempdir().unwrap();
    let mut c = Config::default();
    c.paths.game_dir = temp.path().join("title");
    c.paths.data_dir = temp.path().join("local");
    c.launch.console = "series-s".into();
    c.launch.prepare_mode = "balanced".into();
    c.launch.resolution = "2560x1440".into();
    c.launch.disable_native_mods = true;
    let mut private = Command::new("test-only");
    append_preparation(&mut private, &c, temp.path(), "fork");
    crate::astral::runner_mode(&mut private, "fork", temp.path());
    let args: Vec<_> = private.get_args().skip(2).map(|s|s.to_str().unwrap()).collect();
    assert_eq!(args, ["--console", "series-s", "--prepare-mode", "balanced"]);
    for (k, v) in [("LARP_DATA_DIR", c.paths.data_dir.to_str().unwrap()),
                   ("LARP_RT", "hardware"), ("LARP_RESOLUTION","2560x1440"),
                   ("VODKA_NV_INDIRECT_GUARD","first"), (NATIVE_MODS_OVERRIDE,"1")] {
        assert!(private.get_envs().any(|(key,value)| key == k && value.and_then(|x| x.to_str()) == Some(v)));
    }
    let mut stock = Command::new("test-only");
    append_preparation(&mut stock, &c, temp.path(), "vodka");
    assert!(!stock.get_args().any(|s| s == "--console"));
    assert!(!c.paths.data_dir.exists());
}

fn unsupported_preparation(lower: &str) -> bool {
    (lower.contains("--prepare-mode") && lower.contains("unexpected argument"))
        || (lower.contains("prepare-shaders")
            && (lower.contains("unrecognized subcommand")
                || lower.contains("unknown command")
                || lower.contains("unexpected argument")
                || lower.contains("unknown subcommand")))
}

fn progress(text: &str) -> Option<(u64, u64)> {
    let text = text.trim();
    if let Some(rest) = text.strip_prefix("PROGRESS ") {
        let (done, total) = rest.split_whitespace().next()?.split_once('/')?;
        let (done, total): (u64, u64) = (done.parse().ok()?, total.parse().ok()?);
        return (total > 0).then_some((done.min(total), total));
    }
    if let Some(rest) = text.strip_prefix("programs ") {
        let (done, total) = rest.trim().split_once(" translated of ")?;
        let (done, total): (u64, u64) = (
            done.parse().ok()?,
            total.split_whitespace().next()?.parse().ok()?,
        );
        return (total > 0).then_some((done.min(total), total));
    }
    None
}

fn read_lines(stream: impl Read, source: &'static str, output: mpsc::Sender<Line>) {
    let mut reader = BufReader::new(stream);
    let mut bytes = Vec::new();
    loop {
        bytes.clear();
        match reader.read_until(b'\n', &mut bytes) {
            Ok(0) => break,
            Ok(_) => {
                let text = String::from_utf8_lossy(&bytes)
                    .trim_end_matches(['\n', '\r'])
                    .to_owned();
                if output.send(Line { source, text }).is_err() {
                    break;
                }
            }
            Err(error) => {
                let _ = output.send(Line {
                    source,
                    text: format!("Reading process output: {error}"),
                });
                break;
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
enum StartupError {
    Agility,
    GameBuild,
    GameFiles,
}

/// Evidence for #908 must arrive in order from the same child's stderr.
#[derive(PartialEq)]
enum SdkFailure {
    Host,
    Thrown,
    Xdxr,
}

fn packs_breakpoint(header: &str) -> bool {
    header
        .strip_prefix("larp: unhandled exception 0x80000003 at larp-image-")
        .and_then(|site| site.strip_suffix(".dll+0x4da6315"))
        .is_some_and(|hash| hash.len() == 16 && hash.bytes().all(|b| b.is_ascii_hexdigit()))
}

#[derive(Default)]
struct Diagnostics {
    /// The most recent Rust panic. Earlier panics may have been caught.
    panic: Option<String>,
    /// The latest runtime fault header and any following title output.
    fault: Vec<String>,
    terminal: Option<StartupError>,
    sdk: Option<SdkFailure>,
    /// #927: receipt time, stderr line number and archive offset of the last two failures.
    packs: [Option<(Instant, u64, u64)>; 2],
    stderr_lines: u64,
    packs_breakpoint: Option<Instant>,
    suspend_late: bool,
    save_timeout: bool,
}

impl Diagnostics {
    // A zero exit code alone gives no evidence of a completed save.
    fn save_warning(&self, kind: Kind) -> Option<&'static str> {
        if kind != Kind::Play {
            None
        } else if self.save_timeout {
            Some("A save was still pending at exit. Keep your backup and check the latest slot before playing again.")
        } else if self.suspend_late {
            Some("The game closed before suspension finished. Check your latest save before continuing. Save in-game and wait for the save icon to disappear before closing.")
        } else {
            None
        }
    }

    fn observe(&mut self, line: &Line, lower: &str) {
        self.suspend_late |= lower.contains("title: ending (did not finish suspending in time)");
        self.save_timeout |= lower.contains("game save: shutdown grace expired")
            || lower.contains("game save: console close timed out waiting for pending updates");
        if let Some(at) = lower.find("panicked at ") {
            self.panic = Some(line.text[at..].trim().to_owned());
        }
        let trimmed = lower.trim();
        if trimmed.starts_with("larp: unhandled exception ")
            || trimmed.starts_with("larp: host gpu failure:")
            || trimmed.starts_with("larp: windows commit limit reached")
            || trimmed.starts_with("llvm error: out of memory")
        {
            // #908: the runtime can continue after device creation failed. Only
            // the matching throw in this child can tie a later fault to the SDK.
            self.sdk = (self.sdk == Some(SdkFailure::Host)
                && line.source == "stderr"
                && sdk_throw(trimmed))
            .then_some(SdkFailure::Thrown);
            // Consume the pair once, even on a different fault. Allow for the
            // first-chance stack (up to 40 frames plus registers and TLS).
            let [older, _] = std::mem::take(&mut self.packs);
            self.packs_breakpoint = (line.source == "stderr"
                && older.is_some_and(|(at, n, _)| {
                    at.elapsed() <= Duration::from_secs(2) && self.stderr_lines - n < 64
                })
                && packs_breakpoint(trimmed))
            .then(Instant::now);
            self.fault.clear();
            self.fault
                .push(line.text.trim().trim_start_matches("larp: ").to_owned());
        } else if !self.fault.is_empty()
            && self.fault.len() < 9
            && trimmed.starts_with("title said:")
        {
            if self.sdk == Some(SdkFailure::Thrown)
                && line.source == "stderr"
                && trimmed == "title said: d3d12 xdxr error:"
            {
                self.sdk = Some(SdkFailure::Xdxr);
            }
            self.fault.push(line.text.trim().to_owned());
        }

        if line.source != "stderr" || trimmed.is_empty() {
            return;
        }
        // A plain exit 1 must end with the diagnostic, not an earlier warning
        // or text quoted by the title. Tracing may prepend a UTC timestamp.
        let trace = trimmed
            .split_once(' ')
            .filter(|(stamp, _)| {
                stamp.ends_with('z') && stamp.starts_with(|c: char| c.is_ascii_digit())
            })
            .map_or(trimmed, |(_, rest)| rest.trim_start());
        if self.fault.is_empty() {
            self.observe_storage(trace);
        }
        self.terminal = if trace.starts_with(
            "error larp_gpu::host: host device: no d3d12 device; command lists will not run error=",
        ) {
            self.sdk = (self.fault.is_empty() && trace.ends_with("(0x887e0003)"))
                .then_some(SdkFailure::Host);
            self.sdk.is_some().then_some(StartupError::Agility)
        } else {
            if trace.starts_with("info larp_gpu::host: host device: d3d12 device made")
                || trimmed.starts_with("error:")
            {
                self.sdk = None;
            }
            match trimmed {
                "error: the d3d12 sdk version configuration of the host exe is invalid."
                | "error: the d3d12 sdk version configuration of the host exe is invalid. (0x887e0003)" => {
                    Some(StartupError::Agility)
                }
                "error: no table of the pieces' functions for this build (pieces): streamed buffers cannot be bound" => {
                    Some(StartupError::GameBuild)
                }
                _ => None,
            }
        };
    }

    fn observe_storage(&mut self, trace: &str) {
        self.stderr_lines += 1;
        // Only fail_with_read reports a terminal zlib failure. A retry can
        // succeed, and the request's free-form name is not the file identity.
        if let Some(reason) =
            trace.strip_prefix("warn larp_hle::modules::dstorage: dstorage: request failed: ")
        {
            if let Some(offset) = reason
                .strip_prefix("zlib (")
                .and_then(|s| s.split_once(") options="))
                .and_then(|(_, fields)| fields.strip_prefix("0x1 archive=\"packs.rpf\" offset="))
                .and_then(|fields| fields.strip_suffix(" hr=0x8007000d"))
                .and_then(|rest| rest.split_once(' '))
                .and_then(|(offset, _)| offset.parse::<u64>().ok())
            {
                self.packs = [
                    self.packs[1],
                    Some((Instant::now(), self.stderr_lines, offset)),
                ];
            } else {
                self.packs = [None; 2];
            }
        } else if let Some(fields) = trace.strip_prefix(
            "warn larp_hle::modules::dstorage::inflate_cache: dstorage: retried archive read \
             with zlib-rs archive=\"packs.rpf\" offset=",
        ) {
            // Multiple streaming requests can be in flight for the same archive.
            if fields.ends_with(" recovered=true") {
                let offset = fields.split_once(' ').and_then(|(n, _)| n.parse::<u64>().ok());
                if offset.is_none() || self.packs.iter().flatten().any(|p| Some(p.2) == offset) {
                    self.packs = [None; 2];
                }
            }
        }
    }

    fn packs_hint(&self, kind: Kind, code: Option<i32>) -> Option<&'static str> {
        // The title can spend several seconds writing its crash report.
        if kind != Kind::Play
            || code.map(|c| c as u32) != Some(0x8000_0003)
            || self.packs_breakpoint?.elapsed() > Duration::from_secs(15)
        {
            return None;
        }
        let lower = self.fault.join("\n").to_ascii_lowercase();
        (!commit_failure(&lower) && !lower.contains("llvm error: out of memory"))
            .then_some("The game could not read packs.rpf. Verify your game files and try again.")
    }

    fn startup_error(&self, kind: Kind, code: Option<i32>, tail: &str) -> Option<StartupError> {
        if kind == Kind::Profile || self.panic.is_some() {
            return None;
        }
        match code.map(|raw| raw as u32) {
            Some(1) if tail.is_empty() => self
                .terminal
                .filter(|error| kind == Kind::Play || *error == StartupError::Agility),
            Some(0xE06D_7363) if kind == Kind::Play && self.sdk == Some(SdkFailure::Xdxr) => {
                let lower = tail.to_ascii_lowercase();
                (!commit_failure(&lower) && cpp_specific_hint(&lower).is_none())
                    .then_some(StartupError::Agility)
            }
            _ => None,
        }
    }
}

struct RunReport {
    exit: ExitStatus,
    pid: u32,
    started: u64,
    unknown_prepare: bool,
    compatibility_mode: bool,
    diagnostics: Diagnostics,
}

struct Output {
    app: AppHandle,
    log: File,
    status: Status,
}

impl Output {
    fn message(&mut self, message: impl Into<String>) {
        self.status.message = message.into();
        let _ = self.app.emit("process-status", &self.status);
    }

    fn lines(&mut self, lines: &[Line]) {
        for line in lines {
            let _ = writeln!(self.log, "[{}] {}", line.source, line.text);
        }
        let _ = self.app.emit("process-log", lines);
    }

    fn note(&mut self, text: impl Into<String>) {
        self.lines(&[Line {
            source: "launcher",
            text: text.into(),
        }]);
    }
}

#[path = "ingame.rs"]
mod ingame;

// Scheduling is a child-process option. Do not edit shared graphics settings,
// hardware profiles, shader preparation limits, or the manual renderer value.
fn apply_astral_cpu(child: &mut Command, id: &str, kind: Kind, mode: config::AstralCpu) {
    child.env_remove("ASTRAL_FRAME_SMT").env_remove("ASTRAL_LAB_PACK");
    if id != "fork" || kind != Kind::Play {
        return;
    }
    match mode {
        config::AstralCpu::Standard => {}
        config::AstralCpu::SixPlusSix | config::AstralCpu::Smooth40 => {
            child.env("LARP_SUBRENDER_WORKERS", "6").env("LARP_THIN_THREADS", "6");
            // Only this child gets the cap. The shared library retains the
            // chosen FPS, and the game marks the override fixed in F10.
            if mode == config::AstralCpu::Smooth40 {
                child.env("LARP_FRAME_RATE", "40");
            }
        }
    }
}

#[test]
fn astral_cpu_is_opt_in_and_unchanged_on_stock_and_preparation_commands() {
    use config::AstralCpu::{SixPlusSix, Smooth40, Standard};
    let legacy: config::LaunchOptions = serde_json::from_str(r#"{"subrenderWorkers":7}"#).unwrap();
    assert_eq!(legacy.astral_cpu, Standard);
    assert_eq!(legacy.subrender_workers, 7);
    assert!(serde_json::from_str::<config::LaunchOptions>(r#"{"astralCpu":"experimental"}"#).is_err());
    let chosen: config::LaunchOptions = serde_json::from_str(r#"{"astralCpu":"sixPlusSix","subrenderWorkers":7}"#).unwrap();
    assert_eq!(chosen.astral_cpu, SixPlusSix);
    assert_eq!(serde_json::to_value(&chosen).unwrap()["astralCpu"], "sixPlusSix");
    let steady: config::LaunchOptions = serde_json::from_str(r#"{"astralCpu":"smooth40","subrenderWorkers":7}"#).unwrap();
    assert_eq!(steady.astral_cpu, Smooth40);
    assert_eq!(serde_json::to_value(&steady).unwrap()["astralCpu"], "smooth40");
    assert_eq!(steady.subrender_workers, 7);
    let temp = tempfile::tempdir().unwrap();
    for id in ["fork", "larp", "vodka"] {
        for mode in [Standard, SixPlusSix, Smooth40] {
            for kind in [Kind::Play, Kind::Shaders, Kind::Profile] {
                let mut cmd = Command::new("not-run");
                cmd.env("LARP_SUBRENDER_WORKERS", "7").env("LARP_THIN_THREADS", "2")
                    .env("ASTRAL_FRAME_SMT","6").env("ASTRAL_LAB_PACK","116").env("LARP_PRELOAD_THREADS", "4");
                crate::astral::runner_mode(&mut cmd, id, temp.path());
                // Simulate the frame-rate selection of a stock launcher.
                if id=="larp" { cmd.env("LARP_FRAME_RATE","60"); }
                apply_astral_cpu(&mut cmd, id, kind, mode);
                let get = |name: &str| cmd.get_envs().find(|(k,_)| k == &name).and_then(|(_,v)|v).and_then(|v| v.to_str());
                let apply = id=="fork" && kind==Kind::Play && mode!=Standard;
                let cap = if apply && mode==Smooth40 {Some("40")} else if id=="larp" {Some("60")} else {None};
                assert_eq!(get("LARP_FRAME_RATE"), cap);
                assert_eq!(get("LARP_SUBRENDER_WORKERS"), Some(if apply {"6"} else {"7"}));
                assert_eq!(get("LARP_THIN_THREADS"), apply.then_some("6"));
                assert_eq!(get("LARP_PRELOAD_THREADS"), Some("4"));
                assert_eq!(get("ASTRAL_FRAME_SMT"), None);
                assert_eq!(get("ASTRAL_LAB_PACK"), None);
                assert_eq!(get("VODKA_NV_INDIRECT_GUARD"), (id=="fork").then_some("first"));
            }
        }
    }
}

fn astral_command(base:&Path,config:&mut Config,root:&Path,kind:Kind,changes:&Values)
    -> Result<(Command, Option<ingame::Baseline>)> {
        let id=crate::astral::identify(base,config)?;
        ensure!(id!="larp" || kind==Kind::Play,"LARP prepares its shaders during startup.");
        let larp_version=if id=="larp" {
            let version=crate::astral::builds(base)?.into_iter()
                .find(|b| b.id=="larp" && b.paths.larp_exe==config.paths.larp_exe)
                .context("LARP installation changed. Reopen the launcher.")?.version;
            crate::releases::installed_larp_gpu(&config.paths.larp_exe,&version)?
                .context("LARP is missing. Install the selected graphics package first.")?;
            version
        } else {
            ensure!(config.launch.resolution!="2880x1800", "2880×1800 requires LARP 1.4 or later. Choose a supported resolution or Default.");
            String::new()
        };
        config::validate_path("gameDir",&config.paths.game_dir)?;
        if kind==Kind::Play {
            ensure!(config.paths.bindings.is_file(),"Restore the ASTRAL bindings file in Settings.");
            ensure!(config.paths.data_dir.is_dir(),"The selected save folder is missing.");
        }
        // Validate the same settings we will forward before preparing any
        // story copy or snapshot. Never reread the shared INI mid-launch.
        let play_values = (kind == Kind::Play).then(||crate::astral::play_settings(base,changes)).transpose()?;
        if id=="larp" && let Some(values) = &play_values {
            crate::astral_larp::validate_selection(config,values,&larp_version)?;
        }
        // The runner owns this transient config. Keep registered paths unchanged
        // on disk, including when a shader retry rebuilds the child command.
        // Shader preparation and profiling must never rotate gameplay backups.
        // Keep the registered LARP controls when redirecting saves to a story.
        let original_controls = config.paths.data_dir.parent().map(|p| p.join("controls.ini"));
        config.paths.data_dir = if kind == Kind::Play {
            crate::save_loader::prepare(base, &id)?
        } else {
            crate::shared_saves::prepare_without_snapshot(base, &id)?
        };
        if let Some(values) = &play_values {
            if id=="larp" {
                crate::astral_larp::apply_settings(config,values)?;
            } else {
                settings::save(&config.paths.data_dir,values)?;
            }
        }
        let mut first = prepare_command(config, root, kind)?;
        if kind == Kind::Shaders {
            append_preparation(&mut first, config, root, &id);
        }
        if id=="larp" {
            if !config.paths.bindings.file_name().is_some_and(|n| n.eq_ignore_ascii_case("controls.ini"))
                && let Some(ini) = original_controls.filter(|p| p.is_file()) {
                config.paths.bindings = ini;
            }
            crate::astral_larp::prepare(config,&mut first,play_values.as_ref().context("Missing LARP launch settings")?,&larp_version)?;
        }
        crate::astral::runner_mode(&mut first,&id,base);
        apply_astral_cpu(&mut first, &id, kind, config.launch.astral_cpu);
        let baseline = if id == "fork" && kind == Kind::Play {
            Some(ingame::Baseline::capture(base, &config.paths.data_dir)?)
        } else {
            None
        };
        Ok((first, baseline))
}

// Exercise the same launcher path as Play, including shared settings, the
// temporary save library and F10 handoff. Never start the placeholder image.
#[test]
fn astral_cpu_play_plan_round_trips_a_saved_cap_and_manual_workers() -> Result<()> {
    use config::AstralCpu::{SixPlusSix, Smooth40, Standard};
    let temp = tempfile::tempdir()?;
    let base = temp.path();
    let game = base.join("game");
    fs::create_dir(&game)?;
    fs::write(game.join(config::GAME_EXE), b"fixture")?;
    fs::write(game.join("appdata0.rpf"), b"fixture")?;
    let bindings = base.join("bindings.ini");
    fs::write(&bindings, b"")?;
    let mut list = Vec::new();
    for id in ["fork", "larp", "vodka"] {
        let dir = base.join("profiles").join(id);
        let data = dir.join("data");
        fs::create_dir_all(data.join("7952987A"))?;
        fs::create_dir_all(dir.join("shader-replace"))?;
        fs::create_dir_all(dir.join("cache"))?;
        fs::write(dir.join("vodka.exe"), b"fixture")?;
        fs::write(settings::path(&data), b"[picture]\nframe_rate = 30\n")?;
        list.push(crate::astral::Build {
            id: id.to_owned(),
            version: String::new(),
            paths: config::Paths {
                data_dir: data,
                game_dir: game.clone(),
                bindings: bindings.clone(),
                cache_dir: dir.join("cache"),
                larp_exe: dir.join("vodka.exe"),
                ..Default::default()
            },
        });
    }
    fs::write(base.join("builds.json"), serde_json::to_vec(&list)?)?;
    let mut config = Config::default();
    config.paths = list[0].paths.clone();
    config.launch.subrender_workers = 7;
    config.launch.disable_native_mods = true;
    let root = runtime_dir(&config.paths.larp_exe)?;
    let shared = crate::astral::shared(base);
    fs::create_dir_all(shared.join("7952987A"))?;
    let saved = b"[picture]\nframe_rate = 60\n";
    fs::write(settings::path(&shared), saved)?;
    for mode in [Standard, Smooth40, SixPlusSix, Standard] {
        config.launch.astral_cpu = mode;
        config.save(base)?;
        let mut play = Config::load(base)?;
        let (cmd, baseline) = astral_command(base, &mut play, &root, Kind::Play, &Values::new())?;
        let get = |key: &str| {
            cmd.get_envs().find(|(k,_)| *k == key).and_then(|(_,v)| v).and_then(|s| s.to_str())
        };
        assert_eq!(cmd.get_program(), config.paths.larp_exe.as_os_str());
        assert_eq!(get("LARP_SUBRENDER_WORKERS"), Some(if mode == Standard { "7" } else { "6" }));
        assert_eq!(get("LARP_THIN_THREADS"), (mode != Standard).then_some("6"));
        assert_eq!(get("LARP_FRAME_RATE"), (mode == Smooth40).then_some("40"));
        assert_eq!(get("VODKA_NV_INDIRECT_GUARD"), Some("first"));
        assert_eq!(get("LARP_INPUT_SCRIPT"), None);
        assert_eq!(settings::load(&play.paths.data_dir)?["frame_rate"], "60");
        baseline.unwrap().finish(true, false)?;
        assert_eq!(fs::read(settings::path(&shared))?, saved);
        assert_eq!(settings::load(&config.paths.data_dir)?["frame_rate"], "30");
        assert_eq!(Config::load(base)?.launch.subrender_workers, 7);
    }
    Ok(())
}

// Validate actual installed builds without starting a game or writing to user saves.
#[test]
fn astral_installed_launch_plans(){
    let Some(location)=std::env::var_os("ASTRAL_TEST_APP") else { return; };
    let source=Path::new(&location);
    let temporary=tempfile::tempdir().unwrap();
    let base=temporary.path();
    let mut c=Config::load(source).unwrap();
    // This fixture checks default ASTRAL day colors even after the user switches themes.
    c.theme = config::Theme::default();
    let bytes=fs::read(source.join("builds.json")).unwrap();
    let mut profiles:serde_json::Value=serde_json::from_slice(&bytes).unwrap();
    let shared=base.join("shared");
    fs::create_dir_all(shared.join("7952987A")).unwrap();
    fs::copy(settings::path(&source.join("shared")), settings::path(&shared)).unwrap();
    for item in profiles.as_array_mut().unwrap() {
        let data=base.join("profiles").join(item["id"].as_str().unwrap()).join("data");
        fs::create_dir_all(data.join("7952987A")).unwrap();
        fs::copy(settings::path(Path::new(item["paths"]["dataDir"].as_str().unwrap())), settings::path(&data)).unwrap();
        item["paths"]["dataDir"]=serde_json::json!(data);
    }
    fs::write(base.join("builds.json"),serde_json::to_vec(&profiles).unwrap()).unwrap();
    for item in profiles.as_array().unwrap(){
        let id=item["id"].as_str().unwrap();
        c.paths=serde_json::from_value(item["paths"].clone()).unwrap();
        c.validate().unwrap();
        let root=runtime_dir(&c.paths.larp_exe).unwrap();
        let registered = c.paths.data_dir.clone();
        let (cmd, baseline)=astral_command(base,&mut c,&root,Kind::Play,&Values::new()).unwrap();
        assert_eq!(baseline.is_some(), id == "fork");
        let env:std::collections::HashMap<_,_>=cmd.get_envs().filter_map(|(k,v)|v.map(|s|(k.to_string_lossy().into_owned(),s.to_string_lossy().into_owned()))).collect();
        let args=cmd.get_args().map(|a|a.to_string_lossy().into_owned()).collect::<Vec<_>>();
        assert_eq!(cmd.get_program(),c.paths.larp_exe.as_os_str());
        assert_eq!(env["LARP_DATA_DIR"],c.paths.data_dir.to_string_lossy());
        assert_ne!(registered, c.paths.data_dir);
        assert_eq!(c.paths.data_dir.join("7952987A/saves").canonicalize().unwrap(),
            crate::shared_saves::data_dir(base).join("7952987A/saves").canonicalize().unwrap());
        assert!(!registered.join("7952987A/saves").exists());
        assert_eq!(env["LARP_CACHE_DIR"],c.paths.cache_dir.to_string_lossy());
        assert_eq!(env["LARP_RESOLUTION"],"2560x1440");
        assert_eq!(env.get("VODKA_NV_INDIRECT_GUARD").map(String::as_str),if id=="fork"{Some("first")}else{None});
        assert!(args.contains(&"--execute".to_string()) && args.contains(&"-skipToIIS".to_string()));
        if id=="larp" {
            assert_eq!(env["LARP_PANEL_COLOR"],"plum");
            assert_eq!(env["LARP_FRAME_RATE"],"60");
            assert!(!env.contains_key("LARP_STREAMLINE_DIR"));
        } else {
            let theme=&env["LARP_OVERLAY_THEME"];
            for color in ["#f4f7f5","#0a0f0c","#c693e4","#a665b4","#7272f6"] {assert!(theme.contains(color));}
            assert_eq!(env["LARP_RT"],"hardware");
            assert_eq!(env["LARP_SUBRENDER_WORKERS"],"8");
        }
        eprintln!("Validated {id} for {}",cmd.get_program().to_string_lossy());
    }
}

// A one-run request. Keep it out of Config, game settings and Play.
fn validate_rescan(id: &str, kind: Kind) -> Result<()> {
    ensure!(id == "fork" && kind == Kind::Shaders, "Full archive scans require Prepare Shaders in ASTRAL.");
    Ok(())
}

#[test]
fn full_scan_is_only_for_astral_preparation() {
    for id in ["fork", "vodka", "larp"] {
        for kind in [Kind::Play, Kind::Shaders, Kind::Profile] {
            assert_eq!(validate_rescan(id,kind).is_ok(),id == "fork" && kind == Kind::Shaders);
        }
    }
}

impl Runner {
    pub(crate) fn shader_cores(
        &self,
        base: &Path,
        requested: Option<usize>,
    ) -> Result<crate::shader_limit::Status> {
        // The same lock protects child launch, cancellation and exit. A
        // change between attempts also reaches the compatibility fallback.
        let mut active = self.active.lock().unwrap();
        let running = if active.kind == Some(Kind::Shaders)
            && !active.cancelled
            && let Some(child) = active.child.as_mut()
            && child.try_wait()?.is_none()
        {
            active.child.as_ref().zip(active.shader_plan.as_ref())
        } else {
            None
        };
        crate::shader_limit::configure(base, requested, running)
    }

    pub fn busy(&self) -> bool {
        self.active.lock().unwrap().kind.is_some()
    }

    pub fn stop(&self) -> Result<()> {
        let mut active = self.active.lock().unwrap();
        if active.kind.is_some() {
            active.cancelled = true;
            if let Some(child) = active.child.as_mut()
                && child.try_wait()?.is_none()
            {
                child.kill().context("Stopping the engine")?;
            }
        }
        Ok(())
    }

    pub fn start(
        &self,
        app: AppHandle,
        base: &Path,
        config: Config,
        kind: Kind,
        changes: Values,
        rescan_archives: bool,
    ) -> Result<()> {
        let mut active = self.active.lock().unwrap();
        ensure!(active.kind.is_none(), "An operation is already running");
        config.validate()?;
        let root = runtime_dir(&config.paths.larp_exe)?;
        // A portable config may have been created on an RTX machine. Only
        // change this launch, preserving the saved choices for that PC.
        let mut config = config;
        let nvidia = crate::hardware::detect().vendor_id == Some(0x10de);
        ensure!(kind != Kind::Profile || nvidia, "NVIDIA profile requires an NVIDIA GPU.");
        if !nvidia {
            config.launch.use_mfg_unlocker = false;
            config.launch.dlss_int8 = "off".into();
            config.launch.dlss_preset = DEFAULT.into();
        }
        if let Some(name)=crate::astral_session::external_game(){
            anyhow::bail!("{} is already running. Close it before starting another build.",name);
        }
        if rescan_archives {
            validate_rescan(&crate::astral::identify(base,&config)?, kind)?;
        }
        let sharing = (kind != Kind::Profile)
            .then(|| crate::shared_shaders::plan(base, &config))
            .flatten();
        let (mut first, baseline)=astral_command(base,&mut config,&root,kind,&changes)?;
        if rescan_archives { first.env("ASTRAL_RESCAN_ARCHIVES","1"); }
        let launcher_base = base.to_owned();
        let logs = base.join("logs");
        fs::create_dir_all(&logs)?;
        let log = OpenOptions::new()
            .create(true)
            .append(true)
            .open(logs.join("launcher.log"))?;
        let mut output = Output {
            app,
            log,
            status: Status {
                kind,
                active: true,
                message: String::new(),
                done: None,
                total: None,
                failed: false,
                cancelled: false,
                startup_error: None,
                save_warning: false,
            },
        };
        *active = Active {
            kind: Some(kind),
            child: None,
            shader_plan: None,
            cancelled: false,
        };
        drop(active);
        let runner = self.clone();
        output.message(format!("Starting {}", kind.label()));
        thread::spawn(move || {
            output.note(format!(
                "{} • {}",
                kind.label(),
                config.paths.larp_exe.display()
            ));
            if kind == Kind::Play {
                output.note(format!("Save folder: {}", config.paths.data_dir.join("7952987A/saves").display()));
            }
            if let Some(sharing) = sharing {
                let result = sharing.merge(
                    || runner.active.lock().unwrap().cancelled,
                    |done, total| {
                        output.status.done = Some(done);
                        output.status.total = Some(total);
                        output.message("Sharing shaders");
                    },
                );
                match result {
                    Ok(stats) => output.note(stats.summary()),
                    Err(error) => output.note(format!("Continuing with the local shader cache: {error:#}")),
                }
                output.status.done = None;
                output.status.total = None;
                output.message(format!("Starting {}", kind.label()));
            }
            // Stage only for this launch, after any cache merge. Nothing in
            // the installed package is in a default mod search directory.
            let trainer = if kind == Kind::Play && !runner.active.lock().unwrap().cancelled {
                match crate::trainer::attach(&launcher_base, &config, &mut first) {
                    Ok(session) => {
                        if let Some(s) = &session {
                            if s.trainer { output.note("ASTRAL Trainer verified for story mode. Press F4 in game."); }
                            else if config.launch.astral_trainer { output.note("ASTRAL Trainer suspended. See Mods."); }
                            if s.homestead { output.note("Homestead 0.3.0 verified. Press H on foot in free roam."); }
                            else if config.launch.astral_homestead { output.note("Homestead suspended. See Mods."); }
                        }
                        session
                    }
                    Err(reason) => {
                        output.note(format!("Selected story mods unavailable ({reason:?}). See Mods. Keeping the usual mod settings."));
                        None
                    }
                }
            } else {
                None
            };
            let result = runner.run(first, &config, &root, nvidia, &mut output);
            if let Some(session) = trainer {
                if let Err(error) = session.finish() {
                    output.note(format!("Story mod preferences or cleanup: {error:#}"));
                }
            }
            if kind == Kind::Play && config.launch.auto_minimize {
                if let Some(window) = output.app.get_webview_window("main") {
                    let _ = window.unminimize();
                    let _ = window.set_focus();
                }
            }
            // Keep the same settings_io -> active order as start_process.
            // Finish merging before the status event refreshes the launcher.
            let app = output.app.clone();
            let state = app.state::<crate::Launcher>();
            let settings_lock = baseline.as_ref().map(|_| state.settings_io.lock().unwrap());
            let mut active = runner.active.lock().unwrap();
            let merged = match (baseline, settings_lock.as_deref()) {
                (Some(before), Some(false)) => {
                    before.finish(result.as_ref().is_ok_and(|r| r.exit.success()), active.cancelled)
                }
                _ => Ok(()),
            };
            drop(settings_lock);
            if let Err(error) = merged {
                output.note(format!("Could not save in-game settings: {error:#}"));
            }
            output.status.active = false;
            output.status.cancelled = active.cancelled;
            let message = if active.cancelled {
                if kind == Kind::Play {
                    "Game stopped".into()
                } else {
                    "Operation canceled".into()
                }
            } else {
                match result {
                    Ok(report) if report.exit.success() && report.compatibility_mode => {
                        "Shader translation finished in compatibility mode".into()
                    }
                    Ok(report) if report.exit.success() => {
                        if let Some(warning) = report.diagnostics.save_warning(kind) {
                            output.status.save_warning = true;
                            warning.to_owned()
                        } else {
                            format!("{} finished", kind.label())
                        }
                    }
                    Ok(report) if kind == Kind::Profile && report.exit.code() == Some(3) => {
                        "NVIDIA shader profile needs no changes".into()
                    }
                    Ok(report) => {
                        output.status.failed = true;
                        if kind == Kind::Profile && report.exit.code() == Some(2) {
                            "NVIDIA shader profile requires administrator rights".into()
                        } else {
                            let (message, startup_error) =
                                diagnose_exit(kind, &report, &root, &config.paths.data_dir);
                            output.status.startup_error = startup_error;
                            if let Some(hint) = report.diagnostics.packs_hint(kind, report.exit.code())
                            {
                                output.note(message);
                                hint.to_owned()
                            } else {
                                message
                            }
                        }
                    }
                    Err(error) => {
                        output.status.failed = true;
                        format!("{error:#}")
                    }
                }
            };
            output.note(&message);
            output.message(message);
            *active = Active::default();
        });
        Ok(())
    }

    fn run(
        &self,
        mut first: Command,
        config: &Config,
        root: &Path,
        nvidia: bool,
        output: &mut Output,
    ) -> Result<RunReport> {
        let kind = output.status.kind;
        if apply_truekeys_compat(
            &mut first,
            kind,
            &config.paths.game_dir,
            std::env::var_os(RAW_MOUSE_THREAD).as_deref(),
        ) {
            output.note(
                "TrueKeys files detected. Selected game-window mouse input for this launch (LARP_MOUSE_RAW_THREAD=0).",
            );
        }
        match kind {
            Kind::Play => {
                let bindings = &config.paths.bindings;
                if !bindings.as_os_str().is_empty() && !bindings.exists() {
                    output.note(format!(
                        "Saved key bindings file {} is missing. Using default bindings location.",
                        bindings.display()
                    ));
                }
                warn_foreign_shaders(config, root, output);
                // Preserve the installed driver profile during Play.
                let _ = nvidia;
            }
            Kind::Shaders => {
                warn_foreign_shaders(config, root, output);
            }
            Kind::Profile => {
                first.arg("nvprofile");
            }
        };
        let report = self.execute(first, output, kind == Kind::Play && config.launch.auto_minimize)?;
        if kind == Kind::Profile
            && report.exit.code() == Some(2)
            && !self.active.lock().unwrap().cancelled
        {
            output.message("Applying NVIDIA shader profile (UAC prompt)…");
            if run_nvprofile_elevated(&config.paths.larp_exe, root) {
                let mut recheck = prepare_command(config, root, kind)?;
                recheck.arg("nvprofile");
                return self.execute(recheck, output, false);
            }
        }
        if kind == Kind::Shaders
            && !report.exit.success()
            && report.unknown_prepare
            && !self.active.lock().unwrap().cancelled
        {
            ensure!(
                config.launch.prepare_mode != "balanced",
                "Balanced requires a newer engine. Update or choose Fast or Full."
            );
            output.status.done = None;
            output.status.total = None;
            output.message("Translating shaders in compatibility mode");
            output.note("This runtime uses translate. Compatibility mode may leave the gameplay cache unchanged.");
            let mut fallback = prepare_command(config, root, kind)?;
            fallback
                .arg("translate")
                .arg(&config.paths.game_dir)
                .args(prepare_args(&config.launch.prepare_mode));
            let mut report = self.execute(fallback, output, false)?;
            report.compatibility_mode = true;
            return Ok(report);
        }
        Ok(report)
    }

    fn execute(&self, mut command: Command, output: &mut Output, minimize_window: bool) -> Result<RunReport> {
        let mut active = self.active.lock().unwrap();
        ensure!(!active.cancelled, "Operation canceled");
        let started = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        let mut child = command.spawn().context("Starting the engine")?;
        let pid = child.id();
        if output.status.kind == Kind::Shaders {
            let app = output.app.clone();
            let state = app.state::<crate::Launcher>();
            match crate::shader_limit::Plan::attach(&state.base, &child) {
                Ok(plan) => {
                    output.note(plan.summary(&state.base));
                    active.shader_plan = Some(plan);
                }
                Err(error) => {
                    // Never leave a failed launch compiling in the background.
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(error.context("Could not apply the shader CPU limit. Select all cores and retry."));
                }
            }
        }
        let stdout = child.stdout.take().unwrap();
        let stderr = child.stderr.take().unwrap();
        let mut discord = (output.status.kind == Kind::Play)
            .then(|| output.app.state::<crate::Launcher>().discord.play(&child, started));
        active.child = Some(child);
        drop(active);

        if output.status.kind == Kind::Play {
            output.message("Game running");
            if minimize_window {
                if let Some(window) = output.app.get_webview_window("main") {
                    let _ = window.minimize();
                }
            }
        } else if output.status.kind == Kind::Profile {
            output.message("Applying NVIDIA shader profile");
        } else if !output.status.message.starts_with("Translating") {
            output.message("Preparing shaders");
        }
        let (send, receive) = mpsc::channel();
        let error_send = send.clone();
        thread::spawn(move || read_lines(stdout, "stdout", send));
        thread::spawn(move || read_lines(stderr, "stderr", error_send));
        let mut unknown_prepare = false;
        let mut diagnostics = Diagnostics::default();
        let mut exit = None;
        let mut disconnected = false;
        let mut exited_at = None;
        while exit.is_none() || !disconnected {
            let mut lines = Vec::new();
            match receive.recv_timeout(Duration::from_millis(60)) {
                Ok(line) => lines.push(line),
                Err(mpsc::RecvTimeoutError::Disconnected) => disconnected = true,
                Err(mpsc::RecvTimeoutError::Timeout) => {}
            }
            for _ in 0..255 {
                match receive.try_recv() {
                    Ok(line) => lines.push(line),
                    Err(mpsc::TryRecvError::Disconnected) => {
                        disconnected = true;
                        break;
                    }
                    Err(mpsc::TryRecvError::Empty) => break,
                }
            }
            let mut update = None;
            for line in &lines {
                let lower = line.text.to_ascii_lowercase();
                diagnostics.observe(line, &lower);
                unknown_prepare |= unsupported_preparation(&lower);
                if output.status.kind == Kind::Shaders {
                    if let Some((done, total)) = progress(&line.text) {
                        output.status.done = Some(done);
                        output.status.total = Some(total);
                        update = Some(line.text.clone());
                    } else if lower.starts_with("containers ") || lower.starts_with("programs ") {
                        update = Some(line.text.clone());
                    }
                }
            }
            if !lines.is_empty() {
                output.lines(&lines);
            }
            if let Some(message) = update {
                output.message(message);
            }
            if exit.is_none() {
                exit = self
                    .active
                    .lock()
                    .unwrap()
                    .child
                    .as_mut()
                    .unwrap()
                    .try_wait()?;
                if exit.is_some() {
                    drop(discord.take());
                    exited_at = Some(Instant::now());
                }
            }
            if exited_at.is_some_and(|time| time.elapsed() > Duration::from_secs(1)) {
                break;
            }
            if disconnected && exit.is_none() {
                thread::sleep(Duration::from_millis(60));
            }
        }
        self.active.lock().unwrap().child = None;
        Ok(RunReport {
            exit: exit.unwrap(),
            pid,
            started,
            unknown_prepare,
            compatibility_mode: false,
            diagnostics,
        })
    }
}

/// The loader appends one timestamped record per panic or fault. A stack alone
/// can exceed 24 lines, and the previous run can be just seconds old.
fn latest_crash_record(text: &str, pid: u32, started: u64) -> Option<&str> {
    text.rsplit("unix time ").find_map(|record| {
        let (header, body) = record.split_once('\n')?;
        let (time, process) = header.trim_end().split_once(", process ")?;
        (process.parse::<u32>().ok()? == pid && time.parse::<u64>().ok()? >= started)
            .then_some(body.trim())
    })
}

fn crash_tail(report: &RunReport, root: &Path, data_dir: &Path) -> String {
    // Prefer the child's own output. It survives a fault before the file was flushed.
    if !report.diagnostics.fault.is_empty() {
        return report.diagnostics.fault.join("\n");
    }
    [data_dir, root]
        .into_iter()
        .filter(|dir| !dir.as_os_str().is_empty())
        .find_map(|dir| {
            let mut file = File::open(dir.join("7952987A").join("crashes.log")).ok()?;
            let start = file.metadata().ok()?.len().saturating_sub(64 * 1024);
            file.seek(SeekFrom::Start(start)).ok()?;
            let mut bytes = Vec::new();
            file.read_to_end(&mut bytes).ok()?;
            latest_crash_record(&String::from_utf8_lossy(&bytes), report.pid, report.started)
                .map(str::to_owned)
        })
        .unwrap_or_default()
}

const APPDATA_ASSERTION: &str = "Game Assertion (0x80000003): Missing or corrupted appdata0.rpf. Ensure game_scarlett_master.exe is in the same folder as your .rpf files.";

fn diagnose_exit(
    kind: Kind,
    report: &RunReport,
    root: &Path,
    data_dir: &Path,
) -> (String, Option<StartupError>) {
    let tail = crash_tail(report, root, data_dir);
    let code = report.exit.code();
    let diagnostics = &report.diagnostics;
    // Keep the original diagnosis in launcher.log even when the UI offers recovery.
    let message = diagnose_run(kind, code, diagnostics.panic.as_deref(), &tail);
    // Only the specific diagnosis from this child's fault site is actionable.
    // Other game breakpoints use the very same Windows exit code.
    let recovery = if kind == Kind::Play && message == APPDATA_ASSERTION {
        Some(StartupError::GameFiles)
    } else {
        diagnostics.startup_error(kind, code, &tail)
    };
    (message, recovery)
}

/// VODKA stopped on an internal error of its own (a Rust panic). Those also
/// end with 0xC0000409 (a panic on a thread that cannot unwind) or exit code
/// 101, which must not be reported as a VRAM, pagefile or GPU problem.
fn diagnose_panic(kind: Kind, code: Option<i32>, panic: &str) -> String {
    let code = code.map(|raw| format!(" ({:#010x})", raw as u32)).unwrap_or_default();
    let mut at: String = panic.chars().take(160).collect();
    if at.len() < panic.len() {
        at.push('…');
    }
    format!(
        "{} stopped on an internal engine error{code} at {at}. Check the last error in launcher.log (Console → Open Logs Folder).",
        kind.label()
    )
}

/// Match only the last unhandled exception header, never a caller or a
/// first-chance exception. The loader prints optional details after the site.
fn fault_site(lower: &str, code: u32) -> Option<(&str, u64)> {
    let header = lower.lines().rev().find_map(|line| {
        let line = line.trim();
        line.strip_prefix("larp: ")
            .unwrap_or(line)
            .strip_prefix("unhandled exception ")
    })?;
    let (reported, location) = header.split_once(" at ")?;
    if u32::from_str_radix(reported.strip_prefix("0x")?, 16).ok()? != code {
        return None;
    }
    let token = location.split_whitespace().next()?;
    let (module, offset) = token.rsplit_once("+0x")?;
    if token.len() > 120 || module.is_empty() || !offset.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    Some((module, u64::from_str_radix(offset, 16).ok()?))
}

fn commit_failure(lower: &str) -> bool {
    lower.contains("os error 1455")
        || lower.contains("paging file is too small")
        || lower.contains("windows commit limit reached")
}

fn diagnose_run(kind: Kind, code: Option<i32>, panic: Option<&str>, crash_tail: &str) -> String {
    let Some(raw) = code else {
        return format!("{} ended unexpectedly", kind.label());
    };
    let hex = raw as u32;
    let lower = crash_tail.to_ascii_lowercase();
    if matches!(hex, 0x887A_0005..=0x887A_0007) {
        let detail = match hex {
            0x887A_0005 => "The graphics device became unavailable.",
            0x887A_0006 => "The GPU stopped responding to graphics commands.",
            _ => "Windows reported a graphics device reset.",
        };
        return format!("GPU failure (0x{hex:08X}). {detail} See the device report in launcher.log.");
    }
    if commit_failure(&lower) {
        return "Windows ran out of virtual memory / pagefile (os error 1455): Your Windows commit limit was exhausted. Set Windows pagefile to System Managed in PC Setup (with 20+ GB free on your Windows drive), close heavy background apps, and restart Windows.".into();
    }
    if lower.contains("llvm error: out of memory") {
        return format!("{} stopped because LLVM ran out of memory (0x{hex:08X}). Close heavy apps and check the Windows pagefile.", kind.label());
    }
    // Mip and audio workers can recover from panics. A subsequent fault,
    // GPU failure or unrelated exit code takes precedence over that panic.
    if matches!(hex, 101 | 0xC000_0409) && !lower.contains("unhandled exception ") {
        if lower.contains("host gpu failure")
            || lower.contains("device removed")
            || ["0x887a0005", "0x887a0006", "0x887a0007"]
                .iter()
                .any(|code| lower.contains(code))
        {
            return format!("{} stopped after a reported GPU failure (exit 0x{hex:08X}). Check launcher.log for the device error.", kind.label());
        }
        if let Some(panic) = panic {
            return diagnose_panic(kind, code, panic);
        }
    }
    let site = fault_site(&lower, hex);
    let module = site.map_or("", |(name, _)| name);
    let game_offset = site.and_then(|(name, offset)| {
        (name.starts_with("larp-image-") && name.ends_with(".dll")).then_some(offset)
    });
    match hex {
        0xC000_001D => {
            let location = site
                .map(|(name, offset)| format!(" at {name}+0x{offset:x}"))
                .unwrap_or_default();
            format!(
                "{} stopped on an illegal instruction (0xC000001D){location}. Include your CPU model and launcher.log in the report (Console → Open Logs Folder).",
                kind.label()
            )
        }
        0xC000_0005 if kind == Kind::Shaders && module == "amdxc64.dll" => {
            "AMD shader compiler crashed (0xC0000005). Update your Radeon driver. If it happens again, share launcher.log.".into()
        }
        0xC000_0005 if kind == Kind::Shaders => {
            "Shader preparation crashed (0xC0000005). Click Prepare Shaders again: finished shaders are kept, so it continues where it stopped. If it keeps crashing, update your GPU driver, set your Windows pagefile to System Managed, and close other heavy apps.".into()
        }
        0xC000_0005 => {
            if matches!(game_offset, Some(0x2215c35 | 0x23cf683)) {
                "30-Second Hang Watchdog (0xC0000005): A game frame or shader/pipeline compile stalled for over 30s. Click Play again — compiled shaders are already saved. If it happens mid-game, close heavy background apps and check crashes.log.".into()
            } else if module == "amdxc64.dll" {
                "Crash (0xC0000005 in AMD shader compiler): Update your AMD Radeon driver, try Series S, and share launcher.log if the crash repeats.".into()
            } else if matches!(module, "nvwgf2umx.dll" | "sl.interposer.dll") || module.contains("mfgunlocker") {
                "Crash (0xC0000005 in NVIDIA / Frame Gen driver): Try turning off Built-in MFG-Unlocker or Frame Generation, and update your NVIDIA driver.".into()
            } else if game_offset.is_some() {
                "Crash (0xC0000005 inside game code): Check that your Windows pagefile is System Managed (at least 2x RAM) and verify your game .rpf files are not corrupted.".into()
            } else {
                "Crash (0xC0000005 access violation): Try disabling Built-in MFG-Unlocker in Settings -> Upscaling, ensure Windows pagefile is System Managed, and check crashes.log in Open Logs Folder.".into()
            }
        }
        0xC000_0409 if site.is_some() && module.bytes().all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b)) => {
            let offset=site.unwrap().1;
            format!("{} stopped at {module}+0x{offset:x} (0xC0000409). This is the reported fault location. Check the preceding messages in launcher.log for the cause.",kind.label())
        }
        0xC000_0409 => {
            format!("{} stopped unexpectedly (0xC0000409). This code alone does not identify the cause. Check launcher.log for the last error (Console → Open Logs Folder).", kind.label())
        }
        0x8000_0003 => {
            if game_offset == Some(0x3e42541) {
                "Game Assertion (0x80000003): Missing data\\ttdb\\graphics\\ttdb_graphics.ttpf in your game folder. Re-verify your game dump.".into()
            } else if matches!(game_offset, Some(0x2237178 | 0x2237320)) {
                APPDATA_ASSERTION.into()
            } else if game_offset == Some(0x2219650) {
                "Game assertion at +0x2219650 (0x80000003). If you use Native/DLAA on Series S, try Quality or Performance. Otherwise check crashes.log for details.".into()
            } else if matches!(game_offset, Some(0x1ce6e13 | 0x29defb1)) {
                "Game Assertion (0x80000003): Corrupted or truncated .rpf archive in your game folder. Re-copy your game files.".into()
            } else if matches!(game_offset, Some(0x2215c35 | 0x23cf683)) {
                "30-Second Hang Watchdog (0x80000003): First-time shader/pipeline compile took over 30s. Simply click Play again — compiled shaders are already saved!".into()
            } else {
                "Game Assertion / Breakpoint (0x80000003): Check data\\7952987A\\crashes.log for the +0x offset, or verify your game files.".into()
            }
        }
        0xE06D_7363 => diagnose_cpp_exception(kind, crash_tail),
        78 => {
            "Unsupported GPU (exit 78): Your GPU does not support DirectX 12 Hardware Ray Tracing (DXR), which the game requires (RTX 20-series / RX 6000-series or newer).".into()
        }
        _ => format!("{} ended with exit code {raw} ({hex:#010x})", kind.label()),
    }
}

/// An unhandled C++ exception (0xE06D7363): thrown by the game or by a graphics
/// component (driver, Streamline, frame generation). VODKA's crash line names
/// what was thrown; it is shown, with a hint for the causes it points to.
fn diagnose_cpp_exception(kind: Kind, crash_tail: &str) -> String {
    let lower = crash_tail.to_ascii_lowercase();
    let thrown = crash_tail
        .lines()
        .find(|l| l.contains("0xe06d7363") || l.contains("0xE06D7363"))
        .and_then(|l| l.split_once("(C++ "))
        .map(|(_, rest)| rest.trim_end_matches(')').trim_end_matches(" thrown").to_owned());
    let said = crash_tail
        .lines()
        .filter_map(|l| l.trim().strip_prefix("title said:"))
        .map(str::trim)
        .find(|l| !l.is_empty());
    let mut message = format!(
        "{} stopped on an error the game or a graphics component did not handle (0xE06D7363)",
        kind.label()
    );
    if let Some(said) = said {
        let said: String = said.chars().take(140).collect();
        message.push_str(&format!(": the game said \"{said}\""));
    } else if let Some(thrown) = thrown {
        message.push_str(&format!(" ({thrown})"));
    }
    message.push_str(". ");
    let hint = if let Some(hint) = cpp_specific_hint(&lower) {
        hint
    } else if lower.lines().next().is_some_and(sdk_throw) {
        "Direct3D 12 reported an invalid SDK configuration (0x887E0003). Check the Agility SDK in Runtimes."
    } else {
        "Update your GPU driver, try with Frame Generation and Built-in MFG-Unlocker off, and click Play again. If it keeps happening, report it on GitHub with your logs (Console -> Open Logs Folder)."
    };
    message.push_str(hint);
    message
}

fn sdk_throw(line: &str) -> bool {
    let header = line.strip_prefix("larp: ").unwrap_or(line);
    header.starts_with("unhandled exception 0xe06d7363 at ")
        && header.ends_with(" (c++ .j = 0x887e0003 thrown)")
}

fn cpp_specific_hint(lower: &str) -> Option<&'static str> {
    if lower.contains("887a0005") || lower.contains("887a0006") || lower.contains("887a0007") {
        Some(
            "The GPU driver reset: update your graphics driver, use Series S on 8 GB cards, and close browsers and overlays.",
        )
    } else if lower.contains("8007000e")
        || lower.contains("bad_alloc")
        || lower.contains("out of memory")
    {
        Some(
            "Windows ran out of memory: set your pagefile to System Managed and close other heavy apps.",
        )
    } else if lower.contains("sl.") || lower.contains("mfgunlocker") || lower.contains("nvngx") {
        Some(
            "It came from DLSS / Frame Generation: turn off Built-in MFG-Unlocker or Frame Generation and update your NVIDIA driver.",
        )
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOST: &str = "2026-12-12T10:41:33.655710Z ERROR larp_gpu::host: host device: no D3D12 device; command lists will not run error=Fehler (0x887E0003)";
    const SDK: &str = "Error: The D3D12 SDK version configuration of the host exe is invalid.";
    const PIECES: &str = "Error: no table of the pieces' functions for this build (pieces): streamed buffers cannot be bound";
    const THROW: &str = "larp: unhandled exception 0xe06d7363 at KERNELBASE.dll+0xc56ca (C++ .J = 0x887e0003 thrown)";
    const XDXR: &str = "  title said: D3D12 XDXR Error:";
    const CPP: i32 = 0xE06D_7363_u32 as i32;

    fn diagnostics(stderr: &[&str]) -> Diagnostics {
        let mut diagnostics = Diagnostics::default();
        let (send, receive) = mpsc::channel();
        read_lines(stderr.join("\r\n").as_bytes(), "stderr", send);
        for line in receive {
            diagnostics.observe(&line, &line.text.to_ascii_lowercase());
        }
        diagnostics
    }

    fn recovery(kind: Kind, code: i32, stderr: &[&str]) -> Option<StartupError> {
        let d = diagnostics(stderr);
        d.startup_error(kind, Some(code), &d.fault.join("\n"))
    }

    const PACKS_FAILURE: &str = "2026-12-12T12:06:13.169408Z  WARN larp_hle::modules::dstorage: dstorage: request failed: zlib (invalid stored block lengths) options=0x1 archive=\"packs.rpf\" offset=4166680592 source_size=426 read=426 destination_size=672 intermediate_size=0 tag=0 name=\"\" hr=0x8007000d";
    const RETRY: &str = "WARN larp_hle::modules::dstorage::inflate_cache: dstorage: retried archive read with zlib-rs archive=\"packs.rpf\" offset=4166680592 requested=426 read=426 trailer_read=0 digest=abcd changed=false written=672 recovered=true";
    const BREAK: &str = "larp: unhandled exception 0x80000003 at larp-image-b99f876b74d4a77f.dll+0x4da6315";
    const BREAK_EXIT: Option<i32> = Some(0x8000_0003_u32 as i32);

    #[test]
    fn packs_hint_requires_terminal_file_failures_before_the_game_breakpoint() {
        let other = PACKS_FAILURE.replace("4166680592", "4166681024");
        let first = BREAK.replace("unhandled", "first-chance");
        let retry = RETRY.replace(
            "written=672 recovered=true",
            "recovered=false reason=\"invalid stored block lengths\"",
        );
        // Ten failures in #927, each with its own retry on development builds.
        let mut lines = [&retry[..], PACKS_FAILURE, &retry, &other].repeat(5);
        lines.push(&first);
        lines.extend(["  #0  larp-image-b99f876b74d4a77f.dll+0x4da6315"; 40]);
        lines.extend([BREAK, "INFO title: BacktraceBreakpad"]);
        let d = diagnostics(&lines);
        assert_eq!(
            d.packs_hint(Kind::Play, BREAK_EXIT),
            Some("The game could not read packs.rpf. Verify your game files and try again.")
        );
        assert_eq!(d.packs_hint(Kind::Shaders, BREAK_EXIT), None);
        assert_eq!(d.packs_hint(Kind::Profile, BREAK_EXIT), None);
        assert_eq!(d.packs_hint(Kind::Play, Some(0xc0000005_u32 as i32)), None);
        assert_eq!(d.packs_hint(Kind::Play, None), None);
        assert_eq!(d.fault, [BREAK.trim_start_matches("larp: ")]);

        let hint = |lines: &[&str]| diagnostics(lines).packs_hint(Kind::Play, BREAK_EXIT);
        let other_record = RETRY.replace("4166680592", "4166668784");
        assert!(hint(&[PACKS_FAILURE, &other, &other_record, BREAK]).is_some());
        let unrelated = BREAK.replace("4da6315", "4da63150");
        for lines in [
            vec![BREAK],
            vec![PACKS_FAILURE, BREAK],
            vec![&retry, &retry, BREAK],
            vec![RETRY, RETRY, BREAK],
            vec![PACKS_FAILURE, &other, RETRY, BREAK],
            vec![PACKS_FAILURE, &other, &first],
            vec![BREAK, PACKS_FAILURE, &other],
            vec![PACKS_FAILURE, &other, &unrelated, BREAK],
            vec![PACKS_FAILURE, &other, BREAK, &unrelated],
            vec![PACKS_FAILURE, &other, BREAK, "title said: os error 1455"],
        ] {
            assert_eq!(hint(&lines), None, "{lines:?}");
        }
        for failure in [
            PACKS_FAILURE.replace("archive=\"packs.rpf\" ", ""),
            PACKS_FAILURE
                .replace("packs.rpf", "other.rpf")
                .replace("name=\"\"", "name=\"packs.rpf\""),
            PACKS_FAILURE.replace("options=0x1", "options=0x400001"),
            PACKS_FAILURE.replace("0x8007000d", "0x80070057"),
            PACKS_FAILURE.replace("zlib (invalid stored block lengths)", "zlib before BCPack"),
            format!("INFO title: {PACKS_FAILURE}"),
        ] {
            assert_eq!(hint(&[PACKS_FAILURE, &failure, BREAK]), None, "{failure}");
        }
        for fault in [
            unrelated,
            BREAK.replace("larp-image-", "other-"),
            BREAK.replace("0x80000003", "0xc0000005"),
        ] {
            assert_eq!(hint(&[PACKS_FAILURE, &other, &fault]), None, "{fault}");
        }
    }

    #[test]
    fn packs_evidence_is_recent_and_scoped_to_one_childs_stderr() {
        let observe = |d: &mut Diagnostics, source, text: &str| {
            d.observe(
                &Line { source, text: text.into() },
                &text.to_ascii_lowercase(),
            );
        };
        for stdout in 0..3 {
            let mut d = Diagnostics::default();
            for (i, text) in [PACKS_FAILURE, PACKS_FAILURE, BREAK].into_iter().enumerate() {
                observe(&mut d, if i == stdout { "stdout" } else { "stderr" }, text);
            }
            assert_eq!(d.packs_hint(Kind::Play, BREAK_EXIT), None);
        }
        let mut stale = diagnostics(&[PACKS_FAILURE, PACKS_FAILURE]);
        stale.packs[0].as_mut().unwrap().0 -= Duration::from_secs(3);
        observe(&mut stale, "stderr", BREAK);
        assert_eq!(stale.packs_hint(Kind::Play, BREAK_EXIT), None);
        let mut busy = diagnostics(&[PACKS_FAILURE, PACKS_FAILURE]);
        for _ in 0..64 {
            observe(&mut busy, "stderr", "INFO title: running");
        }
        observe(&mut busy, "stderr", BREAK);
        assert_eq!(busy.packs_hint(Kind::Play, BREAK_EXIT), None);
        let mut late = diagnostics(&[PACKS_FAILURE, PACKS_FAILURE, BREAK]);
        *late.packs_breakpoint.as_mut().unwrap() -= Duration::from_secs(16);
        assert_eq!(late.packs_hint(Kind::Play, BREAK_EXIT), None);
    }

    #[test]
    fn shutdown_lines_warn_only_for_play_and_prioritize_save_timeouts() {
        let late = "INFO title: ending (did not finish suspending in time)";
        let pending = "WARN game save: shutdown grace expired, pending updates may be lost";
        assert!(diagnostics(&["title: ending (suspended)"]).save_warning(Kind::Play).is_none());
        assert!(diagnostics(&[late]).save_warning(Kind::Play).unwrap().contains("Check your latest save"));
        assert!(diagnostics(&[pending, late]).save_warning(Kind::Play).unwrap().contains("pending"));
        assert!(diagnostics(&[late, pending]).save_warning(Kind::Shaders).is_none());
        assert!(diagnostics(&[late]).save_warning(Kind::Profile).is_none());
        assert!(diagnostics(&["game save: console close timed out waiting for pending updates"])
            .save_warning(Kind::Play).is_some());
    }

    #[test]
    fn startup_recovery_is_separate_from_the_original_process_message() {
        for (error, key) in [
            (Some(StartupError::Agility), serde_json::json!("agility")),
            (Some(StartupError::GameBuild), serde_json::json!("gameBuild")),
            (Some(StartupError::GameFiles), serde_json::json!("gameFiles")),
            (None, serde_json::Value::Null),
        ] {
            let status = serde_json::to_value(Status {
                kind: Kind::Play,
                active: false,
                failed: true,
                cancelled: false,
                message: THROW.into(),
                done: None,
                total: None,
                startup_error: error,
                save_warning: false,
            })
            .unwrap();
            assert_eq!(status["message"], THROW);
            assert_eq!(status["startupError"], key);
            assert_eq!(status["saveWarning"], false);
        }
    }

    #[test]
    fn startup_recovery_requires_the_terminal_stderr_of_the_right_command() {
        for line in [HOST, SDK, &format!("{SDK} (0x887E0003)")] {
            for kind in [Kind::Play, Kind::Shaders] {
                assert_eq!(recovery(kind, 1, &[line]), Some(StartupError::Agility));
            }
        }
        assert_eq!(
            recovery(Kind::Play, 1, &[PIECES]),
            Some(StartupError::GameBuild)
        );
        assert_eq!(recovery(Kind::Shaders, 1, &[PIECES]), None);
        for text in [HOST, SDK, PIECES] {
            assert_eq!(recovery(Kind::Profile, 1, &[text]), None);
            assert_eq!(
                recovery(Kind::Play, 1, &[text, "Error: missing file"]),
                None
            );
            assert_eq!(
                recovery(Kind::Play, 1, &["panicked at main.rs:1", text]),
                None
            );
            assert_eq!(recovery(Kind::Play, 1, &[THROW, text]), None);
            for code in [0, 78, 101, 0xC000_0005_u32 as i32, CPP] {
                assert_eq!(recovery(Kind::Play, code, &[text]), None);
            }
            let mut d = Diagnostics::default();
            d.observe(
                &Line {
                    source: "stdout",
                    text: text.into(),
                },
                &text.to_ascii_lowercase(),
            );
            assert_eq!(d.startup_error(Kind::Play, Some(1), ""), None);
        }
        for text in [
            "build          unknown (abc)",
            "Error: unrelated (0x887E0003)",
            &HOST.replace("887E0003", "887A0005"),
            &format!("INFO title: {HOST}"),
            &format!("title said: {PIECES}"),
            &format!("{PIECES} (ignored)"),
        ] {
            assert_eq!(recovery(Kind::Play, 1, &[text]), None, "{text}");
        }
    }

    #[test]
    fn sdk_recovery_correlates_the_current_host_failure_with_the_final_xdxr_throw() {
        let lines = [
            HOST,
            "INFO title: D3D12 XDXR Error:",
            THROW,
            "  #0 KERNELBASE.dll+0xc56ca",
            XDXR,
            "  title said: Unexpected internal Failure: D3D12SerializeVersionedRootSignature()",
        ];
        assert_eq!(
            recovery(Kind::Play, CPP, &lines),
            Some(StartupError::Agility)
        );
        assert_eq!(
            recovery(Kind::Play, CPP, &[HOST, THROW, XDXR, XDXR]),
            Some(StartupError::Agility)
        );
        assert_eq!(recovery(Kind::Shaders, CPP, &lines), None);
        for index in 0..3 {
            let mut d = Diagnostics::default();
            for (i, text) in [HOST, THROW, XDXR].into_iter().enumerate() {
                let source = if i == index { "stdout" } else { "stderr" };
                d.observe(
                    &Line {
                        source,
                        text: text.into(),
                    },
                    &text.to_ascii_lowercase(),
                );
            }
            assert_eq!(
                d.startup_error(Kind::Play, Some(CPP), &d.fault.join("\n")),
                None
            );
        }
        let tail = diagnostics(&lines).fault.join("\n");
        let message = diagnose_run(Kind::Play, Some(CPP), None, &tail);
        assert!(message.contains("0xE06D7363") && message.contains("D3D12 XDXR Error:"));
        for lines in [
            vec![THROW, XDXR],
            vec![HOST, THROW],
            vec![HOST, XDXR, THROW],
            vec![
                HOST,
                "INFO larp_gpu::host: host device: D3D12 device made",
                THROW,
                XDXR,
            ],
            vec![HOST, "panicked at shader.rs:1", THROW, XDXR],
            vec![HOST, THROW, XDXR, "larp: host GPU failure: device removed"],
            vec![HOST, THROW, XDXR, "title said: os error 1455"],
            vec![HOST, THROW, XDXR, "title said: bad_alloc"],
            vec![HOST, THROW, XDXR, "title said: 0x887a0005"],
            vec![HOST, THROW, XDXR, THROW, XDXR],
            vec![
                HOST,
                THROW,
                XDXR,
                "larp: unhandled exception 0xe06d7363 at other.dll+0x1",
                XDXR,
            ],
        ] {
            assert_eq!(recovery(Kind::Play, CPP, &lines), None, "{lines:?}");
        }
        let other = THROW.replace("887e0003", "8007000e");
        assert_eq!(recovery(Kind::Play, CPP, &[HOST, &other, XDXR]), None);
        let message = diagnose_run(Kind::Play, Some(CPP), None, &format!("{other}\n{XDXR}"));
        assert!(message.contains("out of memory") && !message.contains("Agility"));
        let unrelated = "unhandled exception 0xe06d7363 at other.dll+0x1\ntitle said: D3D12 XDXR Error: 0x887E0003";
        assert!(!diagnose_run(Kind::Play, Some(CPP), None, unrelated).contains("Agility"));
    }

    #[test]
    fn matching_crash_file_suppresses_plain_startup_recovery() {
        #[cfg(unix)]
        use std::os::unix::process::ExitStatusExt;
        #[cfg(windows)]
        use std::os::windows::process::ExitStatusExt;

        let temp = tempfile::tempdir().unwrap();
        let data = temp.path().join("7952987A");
        fs::create_dir(&data).unwrap();
        let report = RunReport {
            #[cfg(unix)]
            exit: ExitStatus::from_raw(1 << 8),
            #[cfg(windows)]
            exit: ExitStatus::from_raw(1),
            pid: 42,
            started: 17,
            unknown_prepare: false,
            compatibility_mode: false,
            diagnostics: diagnostics(&[PIECES]),
        };
        let diagnose = || diagnose_exit(Kind::Play, &report, temp.path(), Path::new(""));
        let log = data.join("crashes.log");
        fs::write(
            &log,
            "unix time 16, process 42\nwindows commit limit reached",
        )
        .unwrap();
        assert_eq!(diagnose().1, Some(StartupError::GameBuild));
        fs::write(
            &log,
            "unix time 17, process 42\nwindows commit limit reached",
        )
        .unwrap();
        let (message, hint) = diagnose();
        assert!(message.contains("os error 1455"));
        assert_eq!(hint, None);
    }

    #[cfg(windows)]
    #[test]
    fn folder_action_requires_a_matching_play_assertion_and_preserves_the_log() {
        use std::os::windows::process::ExitStatusExt;
        let temp = tempfile::tempdir().unwrap();
        let check = |kind, tail: &str| {
            let report = RunReport {
                exit: ExitStatus::from_raw(0x8000_0003),
                pid: 42,
                started: 17,
                unknown_prepare: false,
                compatibility_mode: false,
                diagnostics: diagnostics(&[tail]),
            };
            diagnose_exit(kind, &report, temp.path(), Path::new(""))
        };
        for offset in ["2237178", "2237320"] {
            let fault = format!("larp: unhandled exception 0x80000003 at larp-image-test.dll+0x{offset}");
            let (message, hint) = check(Kind::Play, &fault);
            assert_eq!(message, APPDATA_ASSERTION);
            assert_eq!(hint, Some(StartupError::GameFiles));
            assert_eq!(check(Kind::Shaders, &fault).1, None);
            assert_eq!(check(Kind::Play, &fault.replace("larp-image-test", "other")).1, None);
        }
        assert_eq!(check(Kind::Play, BREAK).1, None);
        assert_eq!(check(Kind::Play, "larp: unhandled exception 0x80000003 at larp-image-test.dll+0x2219650\n#1  larp-image-test.dll+0x2237178").1, None);
    }

    #[test]
    fn breakpoint_hints_require_the_actual_game_fault_site() {
        let diagnose = |tail: &str| diagnose_run(Kind::Play, Some(0x8000_0003_u32 as i32), None, tail);
        let direct = "unhandled exception 0x80000003 at larp-image-test.dll+0x2219650";
        // #485: +0x2219650 was frame 1. The breakpoint was at +0x22106e0.
        let frame = "larp: unhandled exception 0x80000003 at larp-image-test.dll+0x22106e0\n\
                     #1  larp-image-test.dll+0x2219650\n#2  larp-image-test.dll+0x2237178";
        for tail in [
            frame.to_owned(),
            format!("{direct}\n{frame}"),
            format!("{direct}0"),
            direct.replace("larp-image-test", "other"),
            direct.replace("0x80000003", "0xc0000005"),
            direct.replace("unhandled exception", "first-chance exception"),
        ] {
            let message = diagnose(&tail);
            assert!(!message.contains("DLAA") && !message.contains("appdata0"), "{message}");
        }
        for header in [direct.to_owned(), format!("larp: {direct}")] {
            assert!(diagnose(&header).contains("If you use Native/DLAA"));
        }
    }

    #[test]
    fn crash_record_is_scoped_to_this_process_and_launch() {
        let log = format!(
            "unix time 17, process 42\nlarp: panic on thread \"worker\": os error 1455\n\
             unix time 19, process 42\nlarp: unhandled exception 0xc000001d at vodka.exe+0x28589f\n{}\
             unix time 20, process 142\nlarp: host GPU failure: device removed\n",
            "  #1  other.dll+0x1\n".repeat(40)
        );
        let record = latest_crash_record(&log, 42, 18).unwrap();
        assert!(record.starts_with("larp: unhandled exception"));
        assert!(!record.contains("1455") && !record.contains("device removed"));
        assert_eq!(latest_crash_record(&log, 42, 20), None);
        assert_eq!(latest_crash_record(&log, 2, 18), None);
    }

    #[test]
    fn illegal_instruction_only_reports_a_matching_site() {
        let code = Some(0xC000_001D_u32 as i32);
        let tail = "larp: unhandled exception 0xc000001d at vodka.exe+0x28589f (code 07 85 e9)";
        let message = diagnose_run(Kind::Play, code, None, tail);
        assert!(message.contains("illegal instruction (0xC000001D) at vodka.exe+0x28589f"));
        assert!(!message.contains("07 85"));
        for invalid in [
            String::new(),
            tail.replace("28589f", "xyz"),
            format!("{tail}\nlarp: unhandled exception 0xc0000005 at other.dll+0x1"),
        ] {
            let text = diagnose_run(Kind::Shaders, code, None, &invalid);
            assert!(text.starts_with("Prepare Shaders stopped on an illegal instruction (0xC000001D)."));
        }
    }

    #[test]
    fn gpu_exits_keep_their_code_even_after_a_caught_panic() {
        for code in [0x887A_0005_u32, 0x887A_0006, 0x887A_0007] {
            for kind in [Kind::Play, Kind::Shaders] {
                let text = diagnose_run(kind, Some(code as i32), Some("panicked at mips.rs:42"), "");
                assert!(text.starts_with(&format!("GPU failure (0x{code:08X})")), "{text}");
            }
        }
    }

    #[test]
    fn fast_fail_needs_evidence_before_identifying_a_cause() {
        let panic = Some("panicked at mips.rs:42");
        let code = Some(0xC000_0409_u32 as i32);
        for exit in [code, Some(101)] {
            let text = diagnose_run(Kind::Play, exit, panic, "");
            assert!(text.contains("internal engine error") && text.contains("mips.rs:42"));
            let pagefile = diagnose_run(Kind::Play, exit, panic, "The paging file is too small (os error 1455)");
            assert!(pagefile.contains("os error 1455"));
            let memory = diagnose_run(Kind::Play, exit, panic, "LLVM ERROR: out of memory");
            assert!(memory.contains("LLVM") && !memory.contains("1455"));
            let gpu = diagnose_run(Kind::Play, exit, panic, "larp: host GPU failure: device removed");
            assert!(gpu.contains("GPU failure") && !gpu.contains("internal engine error"));
        }
        let fault = "unhandled exception 0xc0000409 at other.dll+0x1234";
        assert!(diagnose_run(Kind::Play,code,panic,fault).contains("other.dll+0x1234"));
        for unrelated in ["unhandled exception 0xc0000005 at other.dll+0x1234",
                          "first-chance exception 0xc0000409 at other.dll+0x1234",
                          "unhandled exception 0xc0000409 at C:\\private\\other.dll+0x1234"] {
            assert!(!diagnose_run(Kind::Play,code,None,unrelated).contains("other.dll"));
        }
        for text in [
            diagnose_run(Kind::Play, code, None, ""),
            diagnose_run(Kind::Play, code, panic, fault),
            diagnose_run(Kind::Play, Some(0xC000_0005_u32 as i32), panic, ""),
        ] {
            assert!(!text.contains("internal engine error") && !text.contains("VRAM"), "{text}");
        }
    }

    #[test]
    fn cpp_exceptions_show_what_was_thrown() {
        let tail = "unhandled exception 0xe06d7363 at KERNELBASE.dll+0xc569a (C++ .J = 0x887e0003 thrown)\ntitle said: D3D12 XDXR Error:";
        let message = diagnose_run(Kind::Play, Some(0xE06D_7363_u32 as i32), None, tail);
        assert!(message.contains("0xE06D7363"), "{message}");
        assert!(message.contains("D3D12 XDXR Error:"), "{message}");
        let message = diagnose_run(Kind::Play, Some(0xE06D_7363_u32 as i32), None, "");
        assert!(message.contains("Update your GPU driver"), "{message}");
        assert!(!message.contains("exit code"), "{message}");
    }

    #[test]
    fn shader_prepare_identifies_only_the_faulting_amd_compiler() {
        let code = Some(0xC000_0005_u32 as i32);
        let site = "larp: unhandled exception 0xc0000005 at amdxc64.dll+0xd5aab3 (read 0x0: nothing mapped there)";
        let message = diagnose_run(Kind::Shaders, code, None, site);
        assert!(message.contains("AMD shader compiler"), "{message}");
        assert!(!message.contains("pagefile"));
        for unrelated in [
            "larp: first-chance exception 0xc0000005 at amdxc64.dll+0xd5aab3",
            "larp: unhandled exception 0xc0000005 at other.dll+0x18\n#1 amdxc64.dll+0xd5aab3",
            "larp: unhandled exception 0xc000001d at amdxc64.dll+0xd5aab3",
        ] {
            assert!(!diagnose_run(Kind::Shaders, code, None, unrelated).contains("AMD"));
        }
    }

    #[test]
    fn shader_prepare_crashes_get_their_own_advice() {
        let message = diagnose_run(Kind::Shaders, Some(0xC000_0005_u32 as i32), None, "");
        assert!(message.contains("Prepare Shaders again"), "{message}");
        assert!(!message.contains("MFG"), "{message}");
    }

    #[test]
    fn panics_are_not_reported_as_vram_problems() {
        let text = diagnose_panic(
            Kind::Shaders,
            Some(101),
            "panicked at crates\\larp-shader\\src\\emit\\bitcode\\opt.rs:4211:27:",
        );
        assert!(text.contains("internal engine error (0x00000065)"));
        assert!(text.contains("opt.rs:4211"));
        assert!(!text.contains("VRAM"));
    }

    #[test]
    fn shader_preparation_uses_legacy_flags_where_supported() {
        assert_eq!(prepare_args("full"), ["--pipelines"]);
        assert!(prepare_args("fast").is_empty());
        assert_eq!(prepare_args("balanced"), ["--prepare-mode", "balanced"]);
        assert!(unsupported_preparation("error: unexpected argument '--prepare-mode' found"));
        assert!(unsupported_preparation("unrecognized subcommand 'prepare-shaders'"));
        assert!(!unsupported_preparation("prepare-shaders failed to open the cache"));
        assert!(!unsupported_preparation("unexpected argument '--workers'"));
    }

    #[test]
    fn shader_progress_accepts_both_cli_formats() {
        assert_eq!(progress("PROGRESS 4/12 compiling"), Some((4, 12)));
        assert_eq!(
            progress("programs     59 translated of 60 (600 IR instructions)"),
            Some((59, 60))
        );
        assert_eq!(progress("PROGRESS 0/0"), None);
        assert_eq!(progress("containers   10 (1 duplicates skipped)"), None);
    }

    #[test]
    fn truekeys_requires_both_loaders_and_the_ini() {
        let temp = tempfile::tempdir().unwrap();
        let game = temp.path();
        let ini = game.join("truekeys.ini");
        let original = game.join("amd_fidelityfx_loader_xbox_original.dll");
        let loader = game.join("amd_fidelityfx_loader_xbox.dll");
        let check = |dir: &Path, expected: bool| {
            let mut child = command("vodka.exe");
            assert_eq!(apply_truekeys_compat(&mut child, Kind::Play, dir, None), expected);
            let change = child.get_envs().find(|(key, _)| *key == RAW_MOUSE_THREAD);
            if expected {
                assert_eq!(change.unwrap().1, Some("0".as_ref()));
            } else {
                assert!(change.is_none());
            }
        };
        check(Path::new(""), false);
        check(game, false);
        fs::write(&ini, b"").unwrap();
        check(game, false);
        fs::write(&loader, b"restored").unwrap();
        check(game, false); // Uninstalled, with a leftover INI.
        fs::rename(&loader, &original).unwrap();
        check(game, false); // Interrupted before installing the replacement.
        fs::copy(&original, &loader).unwrap();
        check(game, false); // Manual restore kept both the backup and INI.
        fs::write(&loader, []).unwrap();
        check(game, false);
        fs::write(&loader, b"replaced").unwrap();
        check(game, true); // Equal length, different contents.
        fs::write(&loader, b"replacement").unwrap();
        check(game, true);
        fs::remove_file(&ini).unwrap();
        check(game, false);
    }

    #[test]
    fn truekeys_preserves_user_overrides_and_skips_non_play_commands() {
        let temp = tempfile::tempdir().unwrap();
        let game = temp.path();
        for file in [
            "truekeys.ini",
            "amd_fidelityfx_loader_xbox_original.dll",
            "amd_fidelityfx_loader_xbox.dll",
        ] {
            fs::write(game.join(file), file.as_bytes()).unwrap();
        }
        assert!(!is_managed_larp_env(RAW_MOUSE_THREAD));
        for (kind, value) in [
            (Kind::Play, Some("1")),
            (Kind::Play, Some("0")),
            (Kind::Play, Some("")),
            (Kind::Profile, None),
            (Kind::Shaders, None),
        ] {
            let mut child = command("vodka.exe");
            assert!(!apply_truekeys_compat(&mut child, kind, game, value.map(AsRef::as_ref)));
            assert!(!child.get_envs().any(|(key, _)| key == RAW_MOUSE_THREAD));
        }
    }

    #[test]
    fn play_falls_back_only_for_missing_saved_bindings() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let game = root.join("game");
        fs::create_dir_all(&game).unwrap();
        fs::create_dir_all(root.join("shader-replace")).unwrap();
        fs::write(game.join(GAME_EXE), b"exe").unwrap();
        fs::write(game.join("appdata0.rpf"), b"archive").unwrap();
        let mut config = Config {
            paths: config::Paths {
                game_dir: game.clone(),
                larp_exe: root.join("vodka.exe"),
                data_dir: root.join("data"),
                cache_dir: root.join("cache"),
                bindings: root.join("moved").join("bindings.ini"),
                ..Default::default()
            },
            ..Default::default()
        };
        let selected = |cfg: &Config| {
            let child = prepare_command(cfg, root, Kind::Play).unwrap();
            child
                .get_envs()
                .find(|(k, _)| *k == "LARP_MNK_BINDINGS")
                .and_then(|(_, v)| v.map(PathBuf::from))
                .unwrap()
        };
        let default = game.join("bindings.ini");
        assert_eq!(selected(&config), default);
        assert!(default.is_file() && !config.paths.bindings.exists());
        fs::write(&default, b"existing custom bindings").unwrap();
        assert_eq!(selected(&config), default);
        assert_eq!(fs::read(&default).unwrap(), b"existing custom bindings");
        config.paths.bindings = root.join("custom.ini");
        fs::write(&config.paths.bindings, b"custom").unwrap();
        assert_eq!(selected(&config), config.paths.bindings);
        config.paths.bindings = game.join(GAME_EXE);
        let err = prepare_command(&config, root, Kind::Play).unwrap_err();
        assert!(format!("{err:#}").contains("Key bindings file"));
    }

    #[test]
    fn play_sets_dlss_int8_environment_only_when_enabled() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("launcher");
        fs::create_dir_all(root.join("shader-replace")).unwrap();
        let game = temp.path().join("game");
        let runtime = game.join("bin").join("dlss-int8");
        fs::create_dir_all(&runtime).unwrap();
        fs::write(runtime.join("dlssg_sm86.dll"), b"marker").unwrap();
        fs::write(game.join(GAME_EXE), b"exe").unwrap();
        fs::write(game.join("appdata0.rpf"), b"archive").unwrap();
        let mut config = Config {
            paths: config::Paths {
                game_dir: game,
                larp_exe: root.join("vodka.exe"),
                data_dir: temp.path().join("data"),
                cache_dir: temp.path().join("cache"),
                ..Default::default()
            },
            ..Default::default()
        };

        let child = prepare_command(&config, &root, Kind::Play).unwrap();
        assert!(child.get_envs().all(|(key, value)| {
            !key.to_string_lossy().starts_with("LARP_DLSS_INT8") || value.is_none()
        }));

        config.launch.dlss_int8 = "m-int8".into();
        let child = prepare_command(&config, &root, Kind::Play).unwrap();
        let env: std::collections::HashMap<_, _> = child.get_envs().collect();
        assert_eq!(
            env[std::ffi::OsStr::new("LARP_DLSS_INT8")],
            Some(std::ffi::OsStr::new("m-int8"))
        );
        assert_eq!(
            env[std::ffi::OsStr::new("LARP_DLSS_INT8_DIR")],
            Some(runtime.as_os_str())
        );
    }

    #[test]
    fn mfg_first_launch_menu_is_marked_seen() {
        assert_eq!(mfg_menu_marked_seen("").unwrap(), "[Overlay]\r\nFirstLaunchMenuShown=1\r\n");
        assert_eq!(
            mfg_menu_marked_seen("[Overlay]\nLayoutScale=1.5\n[Diagnostics]\nLogging=0\n").unwrap(),
            "[Overlay]\r\nLayoutScale=1.5\r\nFirstLaunchMenuShown=1\r\n[Diagnostics]\r\nLogging=0\r\n"
        );
        assert_eq!(
            mfg_menu_marked_seen("[Overlay]\r\nFirstLaunchMenuShown=0\r\n").unwrap(),
            "[Overlay]\r\nFirstLaunchMenuShown=1\r\n"
        );
        assert_eq!(mfg_menu_marked_seen("[overlay]\nFirstLaunchMenuShown = 1\n"), None);
        assert_eq!(
            mfg_menu_marked_seen("[Diagnostics]\nLogging=0").unwrap(),
            "[Diagnostics]\r\nLogging=0\r\n\r\n[Overlay]\r\nFirstLaunchMenuShown=1\r\n"
        );
    }

    #[test]
    fn mfg_unlocker_requires_opt_in_and_streamline_and_never_probes_game_dir() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("bin");
        let custom = temp.path().join("game/bin/mfg/MFGUnlocker.dll");
        fs::create_dir_all(custom.parent().unwrap()).unwrap();
        fs::write(&custom, b"dll").unwrap();
        let mut launch = config::LaunchOptions::default();
        assert!(!launch.use_mfg_unlocker);
        launch.use_mfg_unlocker = true;
        assert_eq!(resolve_mfg_unlocker(&root, &launch, true).unwrap(), None);
        let mfg = root.join("mfg").join("MFGUnlocker.dll");
        fs::create_dir_all(mfg.parent().unwrap()).unwrap();
        fs::write(&mfg, b"dll").unwrap();

        assert_eq!(resolve_mfg_unlocker(&root, &launch, false).unwrap(), None);
        assert_eq!(resolve_mfg_unlocker(&root, &launch, true).unwrap(), Some(mfg));
        launch.mfg_unlocker = custom.clone();
        assert_eq!(resolve_mfg_unlocker(&root, &launch, true).unwrap(), Some(custom));
        launch.use_mfg_unlocker = false;
        assert_eq!(resolve_mfg_unlocker(&root, &launch, true).unwrap(), None);
    }

    /// These overrides pass through unless the user explicitly selects a mode.
    const OPTIONAL_OVERRIDES: &[&str] = &["LARP_D3D12_DRED", "LARP_DUALSENSE", "LARP_DS_SDL"];

    /// Every `"LARP_*"` key literal in `prepare_command`'s source, so a key added there later
    /// without adding it to [`MANAGED_LARP_ENV_KEYS`] fails this test.
    fn prepare_command_literal_keys() -> Vec<String> {
        let source = include_str!("process.rs");
        let start = source.find("fn prepare_command(").expect("prepare_command in process.rs");
        // (up to its closing brace, the first line that is only `}`, whatever the line endings)
        let mut keys = Vec::new();
        let mut closed = false;
        for line in source[start..].lines() {
            if line.trim_end() == "}" {
                closed = true;
                break;
            }
            let mut rest = line;
            while let Some(at) = rest.find("\"LARP_") {
                let tail = &rest[at + 1..];
                let end = tail.find('"').expect("closing quote");
                keys.push(tail[..end].to_owned());
                rest = &tail[end + 1..];
            }
        }
        assert!(closed, "end of prepare_command");
        keys
    }

    #[test]
    fn every_key_prepare_command_sets_is_managed() {
        let literals = prepare_command_literal_keys();
        // (a sanity check that the scan found the body: these are set on every launch)
        for key in ["LARP_LOG", "LARP_GAME_DIR", "LARP_RT", "LARP_NO_TEARING", "LARP_XESS_FG", "LARP_XESS_PATH"] {
            assert!(literals.iter().any(|k| k == key), "{key} not found in prepare_command");
        }
        for key in &literals {
            if OPTIONAL_OVERRIDES.contains(&key.as_str()) {
                assert!(!is_managed_larp_env(key), "{key} must pass through by default");
                continue;
            }
            assert!(is_managed_larp_env(key), "{key} is set by prepare_command but not managed");
        }
        for def in SETTINGS {
            if let Some(key) = def.env {
                assert!(is_managed_larp_env(&key.to_ascii_uppercase()), "SETTINGS env key {key} not managed");
            }
        }

        // And what a launch with every optional key turned on really sets.
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("launcher");
        fs::create_dir_all(root.join("shader-replace")).unwrap();
        let game = temp.path().join("game");
        let runtime = game.join("bin").join("dlss-int8");
        fs::create_dir_all(&runtime).unwrap();
        fs::write(runtime.join("dlssg_sm86.dll"), b"marker").unwrap();
        fs::write(game.join(GAME_EXE), b"exe").unwrap();
        fs::write(game.join("appdata0.rpf"), b"archive").unwrap();
        let mut config = Config {
            paths: config::Paths {
                game_dir: game,
                larp_exe: root.join("vodka.exe"),
                data_dir: temp.path().join("data"),
                cache_dir: temp.path().join("cache"),
                ..Default::default()
            },
            ..Default::default()
        };
        let launch = &mut config.launch;
        assert!(launch.disable_native_mods);
        launch.resolution = "1920x1080".into();
        launch.dlss_preset = "k".into();
        launch.dlss_int8 = "m-int8".into();
        launch.ultimate_edition = true;
        launch.allow_tearing = false;
        launch.ds_input = PlayStationInput::Native;
        launch.ds_triggers = false;
        launch.ds_haptics = false;
        launch.ds_trigger_strength = "weak".into();
        launch.ds_lightbar = "off".into();
        launch.mip_bias = Some(-0.5);
        launch.kept_mips_mb = Some(1024);
        launch.dstorage_cache_gb = Some(4);
        launch.gpu_crash_diagnostics = true;
        let child = prepare_command(&config, &root, Kind::Play).unwrap();
        let set: Vec<String> = child
            .get_envs()
            .filter(|(_, value)| value.is_some())
            .map(|(key, _)| key.to_string_lossy().to_ascii_uppercase())
            .filter(|key| key.starts_with("LARP_"))
            .collect();
        for key in [
            NATIVE_MODS_OVERRIDE,
            "LARP_RESOLUTION",
            "LARP_NO_TEARING",
            "LARP_MIP_BIAS",
            "LARP_KEPT_MIPS_MB",
            "LARP_DSTORAGE_CACHE_GB",
            "LARP_D3D12_DRED",
            "LARP_DUALSENSE",
            "LARP_DS_SDL",
        ] {
            assert!(set.iter().any(|k| k == key), "{key} not set by the test launch");
        }
        for key in &set {
            // With the safe default we explicitly set LARP_NO_MODS. A user
            // who opts into mods can still force them off via the environment.
            if key == NATIVE_MODS_OVERRIDE || OPTIONAL_OVERRIDES.contains(&key.as_str()) {
                continue;
            }
            assert!(is_managed_larp_env(key), "{key} is set by prepare_command but not managed");
        }
    }

    #[test]
    fn optional_overrides_preserve_auto_and_route_playstation_independently_of_effects() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("launcher");
        fs::create_dir_all(root.join("shader-replace")).unwrap();
        let game = temp.path().join("game");
        fs::create_dir_all(&game).unwrap();
        fs::write(game.join(GAME_EXE), b"exe").unwrap();
        fs::write(game.join("appdata0.rpf"), b"archive").unwrap();
        let mut config = Config {
            paths: config::Paths {
                game_dir: game,
                larp_exe: root.join("vodka.exe"),
                data_dir: temp.path().join("data"),
                cache_dir: temp.path().join("cache"),
                ..Default::default()
            },
            ..Default::default()
        };
        assert!(!config.launch.gpu_crash_diagnostics, "off by default");
        let launch_env = |child: &Command, name: &str| {
            child
                .get_envs()
                .find(|(key, _)| key.eq_ignore_ascii_case(name))
                .and_then(|(_, value)| value.map(|v| v.to_owned()))
        };
        let child = prepare_command(&config, &root, Kind::Play).unwrap();
        assert_eq!(launch_env(&child, "LARP_D3D12_DRED"), None);
        assert_eq!(config.launch.ds_input, PlayStationInput::Auto);
        for key in ["LARP_DUALSENSE", "LARP_DS_SDL", "LARP_SDL_PATH"] {
            // No explicit assignment or removal, even when inherited.
            assert!(!child.get_envs().any(|(k, _)| k.eq_ignore_ascii_case(key)));
        }
        config.launch.gpu_crash_diagnostics = true;
        for (mode, hid, sdl) in [
            (PlayStationInput::Native, "native", "0"),
            (PlayStationInput::Sdl, "auto", "1"),
        ] {
            config.launch.ds_input = mode;
            for enabled in [true, false] {
                config.launch.ds_triggers = enabled;
                config.launch.ds_haptics = enabled;
                config.launch.ds_trigger_strength = "weak".into();
                config.launch.ds_lightbar = "amber".into();
                let child = prepare_command(&config, &root, Kind::Play).unwrap();
                assert_eq!(launch_env(&child, "LARP_D3D12_DRED"), Some("1".into()));
                assert_eq!(launch_env(&child, "LARP_DUALSENSE"), Some(hid.into()));
                assert_eq!(launch_env(&child, "LARP_DS_SDL"), Some(sdl.into()));
                assert_eq!(launch_env(&child, "LARP_DS_TRIGGER_STRENGTH"), Some("weak".into()));
                assert_eq!(launch_env(&child, "LARP_DS_LIGHTBAR"), Some("amber".into()));
                for key in ["LARP_DS_TRIGGERS", "LARP_DS_HAPTICS"] {
                    assert_eq!(launch_env(&child, key), (!enabled).then(|| "0".into()));
                }
            }
        }
    }

    #[test]
    fn unmanaged_larp_overrides_pass_through() {
        for key in [
            "LARP_PIPELINE_WORKERS",
            "LARP_SL_BUFFERS",
            "LARP_RT_FAST_TRACE",
            "LARP_SLFG_NO_CAMERA",
            "LARP_SHADER_OPT",
            "LARP_NO_MODS",
            "LARP_D3D12_DRED",
        ] {
            assert!(!is_managed_larp_env(key), "{key} is a user override and must not be cleared");
        }
        // (a managed key matches whatever case the variable was set in)
        assert!(is_managed_larp_env("LARP_RESOLUTION"));
        assert!(is_managed_larp_env("LARP_CACHE_DIR"));
    }

    #[test]
    fn unreadable_mfg_settings_are_left_alone() {
        // The unlocker's ini can hold bytes that are not UTF-8 (an ANSI or
        // UTF-16 file): a failed read must not replace the user's settings.
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("launcher");
        let game = temp.path().join("game");
        for (dir, file) in [("mfg", "MFGUnlocker.dll"), ("streamline", "sl.interposer.dll"), ("shader-replace", "x")] {
            fs::create_dir_all(root.join(dir)).unwrap();
            fs::write(root.join(dir).join(file), b"dll").unwrap();
        }
        fs::create_dir_all(&game).unwrap();
        fs::write(game.join(GAME_EXE), b"exe").unwrap();
        fs::write(game.join("appdata0.rpf"), b"archive").unwrap();
        let config = Config {
            paths: config::Paths {
                game_dir: game,
                larp_exe: root.join("vodka.exe"),
                data_dir: temp.path().join("data"),
                cache_dir: temp.path().join("cache"),
                ..Default::default()
            },
            ..Default::default()
        };
        let mut config = config;
        config.launch.use_mfg_unlocker = true;
        let ini = root.join(MFG_UI_INI);
        let ansi = b"[Overlay]\r\nLayoutScale=1.5\r\nFont=Caf\xe9\r\n[Hotkeys]\r\nMenu=45\r\n";
        fs::write(&ini, ansi).unwrap();
        let child = prepare_command(&config, &root, Kind::Play).unwrap();
        assert!(child.get_envs().any(|(key, value)| key == "LARP_MFG_UNLOCKER" && value.is_some()));
        assert_eq!(fs::read(&ini).unwrap(), ansi);

        // A missing file is still created, and a readable one still updated.
        fs::remove_file(&ini).unwrap();
        prepare_command(&config, &root, Kind::Play).unwrap();
        assert_eq!(fs::read(&ini).unwrap(), b"[Overlay]\r\nFirstLaunchMenuShown=1\r\n");
        fs::write(&ini, b"[Overlay]\r\nLayoutScale=1.5\r\n").unwrap();
        prepare_command(&config, &root, Kind::Play).unwrap();
        assert_eq!(fs::read(&ini).unwrap(), b"[Overlay]\r\nLayoutScale=1.5\r\nFirstLaunchMenuShown=1\r\n");
    }

    #[test]
    fn powershell_quoting_doubles_every_quote_powershell_reads_as_one() {
        assert_eq!(ps_single_quote(r"C:\Games\VODKA 1"), r"'C:\Games\VODKA 1'");
        assert_eq!(ps_single_quote(r"C:\It's"), r"'C:\It''s'");
        // PowerShell also ends a single-quoted string at U+2018, U+2019,
        // U+201A and U+201B, and reads a doubled one as that character.
        assert_eq!(ps_single_quote("C:\\O\u{2019}Brien"), "'C:\\O\u{2019}\u{2019}Brien'");
        assert_eq!(ps_single_quote("\u{2018}a\u{201A}b\u{201B}"), "'\u{2018}\u{2018}a\u{201A}\u{201A}b\u{201B}\u{201B}'");
    }
}
