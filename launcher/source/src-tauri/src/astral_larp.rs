//! Versioned adapter for LarpCity Windows packages.
//! Its bin/launch.ps1 and user.ps1 set different defaults from VODKA. Use
//! the same executable directly so ASTRAL owns the actual game process.

use std::process::Command;

use anyhow::{Context, Result, ensure};

use crate::{
    config::{Config, GAME_EXE, PlayStationInput},
    settings::{self, DEFAULT, Page, SETTINGS, Values},
};

pub(crate) fn supported_resolution(version: &str, value: &str) -> bool {
    matches!(value, "3840x2160" | "5120x1440" | "3440x1440" | "3840x1200"
        | "2560x1440" | "1920x1080" | "1664x936" | "1280x720")
        || (crate::releases::version(version).is_ok_and(|(_, numbers)| numbers >= [1, 4, 0])
            && matches!(value, "2880x1800" | "2560x1600" | "1920x1200" | "1280x800"))
}

pub(crate) fn validate_selection(config: &Config, values: &Values, version: &str) -> Result<()> {
    let launch = &config.launch;
    ensure!(matches!(launch.console.as_str(), "series-x" | "series-s"), "Choose a LARP console");
    ensure!(launch.resolution == DEFAULT || supported_resolution(version,&launch.resolution),
        "LARP {version} does not support {}. Choose a supported resolution or Default.", launch.resolution);
    let get = |key: &str| values.get(key).map(String::as_str).filter(|v| *v != DEFAULT);
    ensure!(matches!(get("frame_rate").unwrap_or("60"), "30" | "40" | "60"), "LARP supports 30, 40 or 60 FPS");
    let generating = !matches!(get("frame_generation"), None | Some("off"));
    ensure!(get("upscaler") != Some("xess") && (!generating || get("frame_generator") != Some("xess")),
        "The LARP adapter does not support XeSS. Select DLSS or FSR before playing.");
    Ok(())
}

pub(crate) fn prepare(config: &Config, child: &mut Command, values: &Values, version: &str) -> Result<()> {
    let paths = &config.paths;
    let launch = &config.launch;
    let bin = paths.larp_exe.parent().context("Missing LARP bin directory")?;
    let root = bin.parent().context("Missing LARP installation directory")?;
    ensure!(child.get_args().next().is_none(), "LARP arguments already set");
    validate_selection(config, values, version)?;
    let get = |key: &str| values.get(key).map(String::as_str).filter(|v| *v != DEFAULT);
    let fps = get("frame_rate").unwrap_or("60");

    // Retain compatible switches already selected in prepare_command, including
    // diagnostics and worker limits. Never load another engine's DLLs or input map.
    for name in [
        "LARP_STREAMLINE_DIR", "LARP_FG_BACKEND", "LARP_XESS_PATH", "LARP_XESS_FG",
        "LARP_MFG_UNLOCKER", "LARP_MFG_UNLOCKER_DLL", "LARP_DLSS_INT8", "LARP_DLSS_INT8_DIR",
        "LARP_MNK_BINDINGS", "LARP_OVERLAY_THEME", "LARP_OWNED", "LARP_RT", "LARP_LAZY_PIPELINES",
        "LARP_HIDE_PIPELINE_BANNER", "LARP_GAME_LANGUAGE", "LARP_ULTRAWIDE", "LARP_MODS_DIR",
        "LARP_VSYNC", "LARP_ASYNC_COMPUTE", "LARP_DS_SDL", "LARP_DUALSENSE", "LARP_MIP_BIAS",
        "LARP_TRAINER", "LARP_PIPELINE_CACHE_DIR", "LARP_MOUSE_RAW_THREAD",
    ] {
        child.env_remove(name);
    }
    // Overrides from a previous run must not take precedence over the shared INI.
    for key in SETTINGS.iter().filter_map(|def| def.env) {
        child.env_remove(key);
    }
    let shaders = if paths.shader_replace.as_os_str().is_empty() {
        bin.join("shader-replace")
    } else {
        paths.shader_replace.clone()
    };
    let controls = if paths.bindings.file_name().is_some_and(|n| n.eq_ignore_ascii_case("controls.ini")) {
        paths.bindings.clone()
    } else {
        paths.data_dir.parent().map(|p|p.join("controls.ini")).filter(|p|p.is_file()).unwrap_or_else(||root.join("controls.ini"))
    };
    if matches!(config.theme.preset.as_str(), "astral" | "astral-night") {
        child.env("LARP_PANEL_COLOR", "plum");
    }
    child
        .current_dir(root)
        .env("LARP_GAME_DIR", &paths.game_dir)
        .env("LARP_CACHE_DIR", &paths.cache_dir)
        .env("LARP_DATA_DIR", &paths.data_dir)
        .env("LARP_SHADER_REPLACE", shaders)
        .env("LARP_CONTROLS_INI", controls)
        .env("LARP_DLSS_PATH", bin.join("dlss"))
        .env("LARP_FSR_PATH", bin.join("fsr"))
        .env("LARP_PROMPTS", "xbox")
        .env("LARP_LOG", "info")
        .env("LARP_PRELOAD_THREADS", "2")
        .env("LARP_FRAME_RATE", fps)
        .env("LARP_HDR", if get("hdr") == Some("off") { "0" } else { "1" })
        .env("LARP_DISPLAY_MODE", get("display_mode").unwrap_or("borderless"))
        .env("LARP_DLSS_PRESET", if launch.dlss_preset == DEFAULT { "0" } else { &launch.dlss_preset })
        .env("LARP_PERF_OVERLAY", if launch.perf_overlay { "mini" } else { "0" })
        .env("LARP_DS_TRIGGERS", if launch.ds_triggers { "1" } else { "0" })
        .env("LARP_SKIP_INTRO", if launch.skip_intro { "1" } else { "0" });
    if let Some(temp) = root.parent().map(|p| p.join("temp")).filter(|p| p.is_dir()) {
        child.env("TEMP", &temp).env("TMP", &temp);
    }
    if launch.ds_input == PlayStationInput::Native {
        child.env("LARP_DUALSENSE", "1");
    }
    if launch.resolution != DEFAULT {
        child.env("LARP_RESOLUTION", &launch.resolution);
    }
    // The LARP menu only accepts 50..150 in steps of ten. For unmatched
    // percentages keep its own saved scale instead of rounding it silently.
    if let Some(scale @ ("100" | "150")) = get("panel_scale").and_then(|v| v.strip_suffix('%')) {
        child.env("LARP_PANEL_SCALE", scale);
    }
    child.arg("run").arg(paths.game_dir.join(GAME_EXE)).arg("--execute")
        .args(["--console", launch.console.as_str()]);
    for (flag, budget) in [("--stream-budget", launch.stream_budget), ("--card-budget", launch.card_budget)] {
        if let Some(mb) = budget {
            child.arg(flag).arg(mb.to_string());
        }
    }
    child.arg("--");
    if launch.skip_intro {
        child.arg("-skipToIIS");
    }
    Ok(())
}

// LarpCity's renamed keys still accept the old spellings. Match either one
// when editing, and use the current spelling when adding a missing option.
fn larp_key(key: &str) -> &str {
    match key {
        "lod_scale" => "object_detail_distance",
        "tex_lod_scale_global" => "texture_distance_all",
        "tex_lod_scale_mat_high" => "texture_distance_high_mat",
        "tex_lod_scale_mat_med" => "texture_distance_medium_mat",
        "tex_lod_scale_mat_low" => "texture_distance_low_mat",
        "tex_lod_scale_buildings" => "texture_distance_buildings",
        "tex_lod_scale_objects" => "texture_distance_objects",
        "tex_lod_scale_hd" => "texture_distance_hd_models",
        "tex_lod_scale_orphan_hd" => "texture_distance_lone_hd",
        "tex_lod_scale_lod" => "texture_distance_distant",
        "tex_lod_scale_slod1" => "texture_distance_far_1",
        "tex_lod_scale_slod2" => "texture_distance_far_2",
        "tex_lod_scale_slod3" => "texture_distance_far_3",
        "tex_lod_scale_slod4" => "texture_distance_far_4",
        "max_tex_upgrades_per_frame" => "texture_upgrades_a_frame",
        "decoration_resolution_shift" => "decoration_texture_shift",
        "manual_mip_bias" => "texture_level_bias",
        "ped_max_texture_quality" => "people_texture_limit",
        "ped_prop_max_texture_quality" => "people_props_texture_limit",
        "vehicle_max_texture_quality" => "vehicle_texture_limit",
        "weapon_max_texture_quality" => "weapon_texture_limit",
        _ => key,
    }
}

// settings::save intentionally strips resolution and explicit defaults for
// VODKA. LARP needs both, and stores additional options ASTRAL doesn't own.
fn merge(text: &str, values: &Values) -> Result<String> {
    let (bom, source) = text.strip_prefix('\u{feff}').map_or(("", text), |s| ("\u{feff}", s));
    let eol = if source.contains("\r\n") || source.is_empty() { "\r\n" } else { "\n" };
    let mut lines: Vec<_> = source.split_inclusive('\n').map(str::to_owned).collect();
    for def in SETTINGS {
        let Some(value) = values.get(def.key) else { continue };
        // The untested fields share the same numeric domains in both builds.
        // Frame cap, display mode, HDR and resolution are set at launch above.
        if def.page != Page::Untested && !matches!(def.key,
            "upscaler" | "upscaler_mode" | "upscaler_sharpening" | "frame_generation" |
            "frame_generator" | "reflex" | "texture_detail" | "first_person" | "vignette" |
            "scaling_mode" | "taa" | "motion_blur" | "motion_blur_limit" | "motion_blur_scale" |
            "gamma" | "sync_interval"
        ) {
            continue;
        }
        if matches!(def.key, "upscaler" | "frame_generator") && value == "xess" {
            continue;
        }
        ensure!(
            value == DEFAULT || def.choices.iter().any(|choice| choice.text == value),
            "Invalid LARP value for {}", def.key
        );
        let key = larp_key(def.key);
        let mut found = false;
        for line in &mut lines {
            let Some((name, rhs)) = line.split_once('=') else { continue };
            if larp_key(name.trim()) != key { continue; }
            found = true;
            let raw = rhs.split([';', '#', '\r', '\n']).next().unwrap_or_default();
            let start = name.len() + 1 + raw.len() - raw.trim_start().len();
            line.replace_range(start..start + raw.trim().len(), value);
        }
        if found || value == DEFAULT { continue; }
        let section = if def.page == Page::Picture { "[picture]" } else { "[untested]" };
        let pos = if let Some(i) = lines.iter().rposition(|line| line.trim().eq_ignore_ascii_case(section)) {
            let after = i + 1;
            let end = lines[after..].iter().position(|s| s.trim_start().starts_with('['))
                .map_or(lines.len(), |offset| after + offset);
            (after..end).rev().find(|&j| !lines[j].trim().is_empty()).map_or(after, |j| j + 1)
        } else {
            if let Some(last) = lines.last_mut().filter(|s| !s.ends_with('\n')) {
                last.push_str(eol);
            }
            lines.push(format!("{section}{eol}"));
            lines.len()
        };
        if !lines[pos - 1].ends_with('\n') {
            lines[pos - 1].push_str(eol);
        }
        lines.insert(pos, format!("{key} = {value}{eol}"));
    }
    Ok(format!("{bom}{}", lines.concat()))
}

pub(crate) fn apply_settings(config: &Config, values: &Values) -> Result<()> {
    let path = settings::path(&config.paths.data_dir);
    let before = settings::read_optional(&path)?;
    let after = merge(&before, values)?;
    if before != after {
        ensure!(settings::read_optional(&path)? == before, "LARP settings changed during launch. Try again.");
        settings::atomic_write(&path, after.as_bytes())?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn check_active_settings_before_preparing_story() {
        let mut c = Config::default();
        c.launch.console = "series-x".into();
        let mut v = Values::from([("frame_generator".into(),"xess".into())]);
        for value in ["default","off","2x"] {
            v.insert("frame_generation".into(),value.into());
            assert_eq!(validate_selection(&c,&v,"1.4.0").is_ok(),value!="2x");
        }
        v.insert("frame_generator".into(),"fsr".into());
        assert!(validate_selection(&c,&v,"1.4.0").is_ok());
        v.insert("frame_rate".into(),"20".into());
        assert!(validate_selection(&c,&v,"1.4.0").is_err());
        v.remove("frame_rate");
        v.insert("upscaler".into(),"xess".into());
        assert!(validate_selection(&c,&v,"1.4.0").is_err());
    }

    #[test]
    fn compatible_settings_preserve_larp_only_rows_and_comments() {
        let original = "\u{feff}[picture]\r\nresolution = 1440p\r\nframe_generation = 4x  ; FG\r\nexposure = 0.0\r\n[untested]\r\nweapon_texture_limit = default\r\n";
        let values = Values::from([
            ("resolution".into(), "1920x1080".into()),
            ("frame_generation".into(), "2x".into()),
            ("ray_reconstruction".into(), "on".into()),
            ("weapon_max_texture_quality".into(), "high".into()),
            ("texture_quality".into(), "ultra".into()),
        ]);
        let result = merge(original, &values).unwrap();
        assert_eq!(result, original.replace("4x", "2x").replace("default", "high") + "texture_quality = ultra\r\n");
        assert_eq!(merge(&result, &values).unwrap(), result);
    }

    #[test]
    fn explicit_reset_and_invalid_values() {
        let original = "[picture]\nreflex=boost\nupscaler=dlss";
        let mut values = Values::from([("reflex".into(), DEFAULT.into())]);
        assert_eq!(merge(original, &values).unwrap(), "[picture]\nreflex=default\nupscaler=dlss");
        values.insert("reflex".into(), "off\nexposure=1".into());
        assert!(merge(original, &values).is_err());
    }

    #[test]
    fn selects_supported_output_sizes_by_release() {
        for size in ["1280x800", "1920x1200", "2560x1600", "2880x1800"] {
            assert!(!supported_resolution("1.3.1",size));
            assert!(!supported_resolution("unknown",size));
            assert!(supported_resolution("1.4.0",size));
            assert!(supported_resolution("1.10.0",size));
            let mut config=Config::default();
            config.paths.larp_exe=Path::new("Larp").join("bin").join("larp.exe");
            config.launch.resolution=size.into();
            let mut command=Command::new(&config.paths.larp_exe);
            prepare(&config,&mut command,&Values::new(),"1.4.0").unwrap();
            assert!(command.get_envs().any(|(k,v)|k=="LARP_RESOLUTION" && v.and_then(|x|x.to_str())==Some(size)));
        }
        assert!(supported_resolution("1.3.1","2560x1440"));
        assert!(!supported_resolution("1.4.0","1600x900"));
    }

    #[test]
    fn astral_night_keeps_legacy_plum_panel() {
        let mut config = Config::default();
        config.paths.larp_exe = Path::new("Larp").join("bin").join("larp.exe");
        config.theme.preset = "astral-night".into();
        let mut child = Command::new(&config.paths.larp_exe);
        child.env("LARP_OVERLAY_THEME", "obsidian");
        prepare(&config, &mut child, &Values::new(), "1.3.1").unwrap();
        let env = |key: &str| child.get_envs().find(|(k, _)| *k == key).and_then(|(_, v)| v?.to_str());
        assert_eq!(env("LARP_OVERLAY_THEME"), None);
        assert_eq!(env("LARP_PANEL_COLOR"), Some("plum"));
    }

    #[test]
    fn command_uses_larp_paths_and_preserves_diagnostics() {
        let mut config = Config::default();
        config.paths.larp_exe = Path::new("Larp").join("bin").join("larp.exe");
        config.paths.game_dir = "Game Files".into();
        config.launch.console = "series-x".into();
        config.launch.perf_overlay = true;
        config.launch.resolution = "2560x1440".into();
        config.launch.stream_budget = Some(6000);
        let mut child = Command::new(&config.paths.larp_exe);
        child.env("LARP_STREAMLINE_DIR", "wrong").env("LARP_D3D12_DRED", "1");
        prepare(&config, &mut child, &Values::new(), "1.3.1").unwrap();
        assert_eq!(child.get_current_dir(), Some(Path::new("Larp")));
        let args: Vec<_> = child.get_args().map(|s| s.to_str().unwrap()).collect();
        assert_eq!(args[1], config.paths.game_dir.join(GAME_EXE).to_str().unwrap());
        assert_eq!(&args[2..], ["--execute", "--console", "series-x", "--stream-budget", "6000", "--", "-skipToIIS"]);
        let env = |key: &str| child.get_envs().find(|(k, _)| *k == key).and_then(|(_, v)| v?.to_str());
        assert_eq!(env("LARP_STREAMLINE_DIR"), None);
        assert_eq!(env("LARP_D3D12_DRED"), Some("1"));
        assert_eq!(env("LARP_DLSS_PRESET"), Some("0"));
        assert_eq!(env("LARP_PERF_OVERLAY"), Some("mini"));
        assert_eq!(env("LARP_RESOLUTION"), Some("2560x1440"));
    }
}
