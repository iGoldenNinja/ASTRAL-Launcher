//! ASTRAL owns a configuration, a shared graphics preset, and isolated original save profiles.
use crate::{Launcher,Reply,config::{Config,Paths},settings::{self,Values},reply};
use anyhow::{Context,Result,ensure};
use serde::{Deserialize,Serialize};
use std::{fs,path::{Path,PathBuf}};
use tauri::State;

#[derive(Clone,Serialize,Deserialize)]
pub(crate) struct Build {
    pub(crate) id: String,
    pub(crate) paths: Paths,
    #[serde(default)]
    pub(crate) version: String,
}

// Windows preserves the launcher's supplied path spelling in current_exe.
// Permit a case change on the same volume without accepting a different
// profile, a parent traversal or an unrelated path that resolves via a link.
fn same_profile(a: &Path, b: &Path) -> bool {
    if a == b {
        return true;
    }
    #[cfg(windows)]
    if let (Some(left), Some(right)) = (a.to_str(), b.to_str()) {
        let normal = |s: &str| s.strip_prefix(r"\\?\").unwrap_or(s).replace('/', "\\");
        if normal(left).eq_ignore_ascii_case(&normal(right)) {
            return matches!((a.canonicalize(), b.canonicalize()), (Ok(x), Ok(y)) if x == y);
        }
    }
    false
}

pub(crate) fn builds(base: &Path) -> Result<Vec<Build>> {
    let bytes=fs::read(base.join("builds.json")).context("Missing ASTRAL build list")?;
    let mut items:Vec<Build>=serde_json::from_slice(bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes))?;
    ensure!(items.len()==3 && ["larp","vodka","fork"].iter().all(|id|items.iter().any(|p|&p.id==id)), "Check ASTRAL build IDs");
    for b in &mut items {
        if b.version.is_empty(){b.version=crate::channels::defaults(&b.id)?.to_string();}
    }
    for (i,item) in items.iter().enumerate() {
        ensure!(same_profile(&item.paths.data_dir,&base.join("profiles").join(&item.id).join("data")),"Invalid save folder for {}",item.id);
        ensure!(item.paths.larp_exe.is_absolute(),"Invalid runtime path");
        for p in &items[..i] {
            ensure!(p.paths.larp_exe!=item.paths.larp_exe && p.paths.cache_dir!=item.paths.cache_dir,"Each build needs its own runtime and cache");
        }
    }
    Ok(items)
}

pub(crate) fn identify(base: &Path, c:&Config) -> Result<String> {
    let items=builds(base)?;
    let item=items.iter().find(|p|p.paths.larp_exe==c.paths.larp_exe).context("Select a registered build on the Play page")?;
    ensure!(same_profile(&item.paths.data_dir,&c.paths.data_dir),"This build has a different save folder. Reselect the build.");
    ensure!(items.iter().all(|p| p.id==item.id || !p.paths.cache_dir.to_string_lossy().eq_ignore_ascii_case(&c.paths.cache_dir.to_string_lossy())), "This cache belongs to a different build.");
    Ok(item.id.clone())
}

pub(crate) fn switch(base:&Path,id:&str) -> Result<Config> {
    let mut config=Config::load(base)?;
    let old=identify(base,&config)?;
    let mut profiles=builds(base)?;
    let selected=profiles.iter().find(|p|p.id==id).context("Unknown build")?.clone();
    ensure!(selected.paths.larp_exe.is_file(), "Cannot find {}", selected.paths.larp_exe.display());
    if id==old{return Ok(config)}
    // Only the outgoing profile's paths can change. Launch settings stay shared.
    profiles.iter_mut().find(|p|p.id==old).context("Build not registered")?.paths=config.paths.clone();
    let mut paths=selected.paths;
    paths.game_dir=config.paths.game_dir.clone();
    paths.bindings=config.paths.bindings.clone();
    config.paths=paths;
    config.validate()?;
    settings::atomic_write(&base.join("builds.json"),&serde_json::to_vec_pretty(&profiles)?)?;
    config.save(base)?;
    Ok(config)
}

#[derive(Serialize)]
pub(crate) struct Item {
    id:String,
    version:String,
    installed:bool,
    active:bool,
    exe:PathBuf,
    data:PathBuf,
}

#[tauri::command]
pub(crate) fn astral_builds(state:State<'_,Launcher>)->Reply<Vec<Item>>{
    reply((||{
        let config=Config::load(&state.base)?;
        let selected=identify(&state.base,&config)?;
        Ok(builds(&state.base)?.into_iter().map(|b| Item {
            active:b.id==selected, installed:b.paths.larp_exe.is_file(),
            exe:b.paths.larp_exe,data:b.paths.data_dir,id:b.id,version:b.version
        }).collect())
    })())
}

#[tauri::command]
pub(crate) fn astral_select(state:State<'_,Launcher>,id:String)->Reply<Config> {
    let _op=state.operations.try_lock().map_err(|_|"An operation is running".to_string())?;
    let _settings=crate::settings_write(&state.settings_io)?;
    reply((||{
        ensure!(!state.runner.busy(),"Finish the current game before switching builds.");
        switch(&state.base,&id)
    })())
}

#[tauri::command]
pub(crate) fn astral_external()->Option<String>{crate::astral_session::external_game()}

pub(crate) fn shared(base:&Path)->PathBuf {base.join("shared")}

pub(crate) fn play_settings(base:&Path,changes:&Values)->Result<Values> {
    let shared=shared(base);
    let mut values=if changes.is_empty(){settings::load(&shared)?}else{settings::save(&shared,changes)?};
    for def in settings::SETTINGS.iter().filter(|d| !d.at_launch() && !d.ini_only()) {
        values.entry(def.key.into()).or_insert_with(||"default".into());
    }
    Ok(values)
}

pub(crate) fn runner_mode(child:&mut std::process::Command,id:&str,base:&Path){
    child.env_remove("VODKA_NV_SERIAL_GRAPHICS_PSO").env_remove("VODKA_NV_INDIRECT_GUARD")
        .env_remove("LARP_INPUT_SCRIPT").env("TMP",base.join("temp")).env("TEMP",base.join("temp"));
    // Retail starts must never pick up controller scripts, telemetry or test
    // scheduling experiments left over in a developer's parent environment.
    for key in [
        "LARP_BENCH_ROUTE", "ASTRAL_BENCH_HOME", "ASTRAL_ROUTE", "ASTRAL_ROUTE_START", "ASTRAL_ROAM", "ASTRAL_TIMING",
        "ASTRAL_FAST_SEND", "ASTRAL_FAST_SEND_TRACE", "LARP_THIN_EARLY_PRIORITY",
        "LARP_THIN_LARGEST_FIRST", "LARP_SUBMIT_AHEAD", "LARP_THIN_THREADS",
    ] { child.env_remove(key); }
    if id=="fork"{child.env("VODKA_NV_INDIRECT_GUARD","first");}
}

#[cfg(test)]
mod tests{
    use super::*;
    #[cfg(windows)]
    #[test]
    fn launch_path_case_must_not_break_or_redirect_save_profiles() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(r"ASTRAL\app\profiles\larp\data");
        fs::create_dir_all(&path).unwrap();
        let lower = dir.path().join(r"astral\app\profiles\larp\data");
        let other = dir.path().join(r"astral\app\profiles\fork\data");
        fs::create_dir_all(&other).unwrap();
        assert!(same_profile(&path, &lower));
        assert!(same_profile(&path, &lower.canonicalize().unwrap()));
        assert!(!same_profile(&path, &other));
        assert!(!same_profile(&path, &lower.join(r"..\data")));
    }
    #[test]
    fn lab_options_are_cleared_on_normal_starts() {
        for id in ["larp","vodka","fork"]{
            let mut command=std::process::Command::new("never_launched.exe");
            for key in ["LARP_INPUT_SCRIPT","LARP_BENCH_ROUTE","ASTRAL_BENCH_HOME","ASTRAL_ROAM","ASTRAL_TIMING","ASTRAL_ROUTE","ASTRAL_FAST_SEND"] {
                command.env(key,"1");
            }
            command.env("VODKA_NV_INDIRECT_GUARD","off");
            runner_mode(&mut command,id,Path::new("fixture"));
            let value = command.get_envs().find(|(k,_)|*k=="VODKA_NV_INDIRECT_GUARD").unwrap().1;
            assert_eq!(value.and_then(|s|s.to_str()), (id=="fork").then_some("first"));
            for key in ["LARP_INPUT_SCRIPT","LARP_BENCH_ROUTE","ASTRAL_BENCH_HOME","ASTRAL_ROAM","ASTRAL_TIMING","ASTRAL_ROUTE","ASTRAL_FAST_SEND"] {
                assert!(command.get_envs().any(|(k,v)| k==key && v.is_none()));
            }
        }
    }
    #[test]
    fn performance_profiles_roundtrip_and_restore_distance() {
        let dir=tempfile::tempdir().unwrap();
        let data=dir.path();
        let opt=|entries:&[(&str,&str)]| entries.iter().map(|&(k,v)|(k.to_string(),v.to_string())).collect::<Values>();
        let tuned=opt(&[("upscaler","dlss"),("upscaler_mode","quality"),("frame_rate","60"),
            ("frame_generation","2x"),("frame_generator","dlss"),("reflex","boost"),
            ("draw_scale","70%"),("traffic_density","75%"),("crowd_density","75%")]);
        let original=opt(&[("upscaler_mode","native"),("frame_generation","4x"),
            ("draw_scale","default"),("traffic_density","default"),("crowd_density","default")]);
        std::fs::create_dir_all(settings::path(data).parent().unwrap()).unwrap();
        let unrelated=opt(&[("hdr","on"),("texture_quality","ultra")]);
        settings::save(data,&unrelated).unwrap();
        settings::save(data,&tuned).unwrap();
        let loaded=settings::load(data).unwrap();
        for (k,v) in tuned.iter().chain(unrelated.iter()) { assert_eq!(&loaded[k],v); }
        settings::save(data,&original).unwrap();
        let restored=settings::load(data).unwrap();
        for (k,v) in original.iter().chain(unrelated.iter()) {
            if v=="default" { assert!(!restored.contains_key(k)); }
            else { assert_eq!(&restored[k],v); }
        }
    }
    #[test]
    fn switching_builds_preserves_original_profile_routes(){
        let temp=tempfile::tempdir().unwrap();
        let base=temp.path();
        let builds:Vec<_>=["larp","vodka","fork"].into_iter().map(|id|{
            let exe=base.join(format!("{id}.exe"));
            fs::write(&exe,b"fixture").unwrap();
            Build{id:id.into(),version:String::new(),paths:Paths{larp_exe:exe,cache_dir:base.join(id),data_dir:base.join("profiles").join(id).join("data"),..Paths::default()}}
        }).collect();
        fs::write(base.join("builds.json"),serde_json::to_vec(&builds).unwrap()).unwrap();
        let mut c=Config::default();
        c.paths=builds[0].paths.clone();
        c.launch.resolution="2560x1440".to_string();
        c.save(base).unwrap();
        for id in ["fork","vodka","larp","fork"]{
            let selected=switch(base,id).unwrap();
            let updated=Config::load(base).unwrap();
            assert_eq!(selected.paths, updated.paths);
            assert_eq!(selected.launch, updated.launch);
            assert_eq!(updated.launch.resolution,"2560x1440");
            assert_eq!(identify(base,&updated).unwrap(),id);
            assert_eq!(updated.paths.data_dir,base.join("profiles").join(id).join("data"));
            let mut child=std::process::Command::new(&updated.paths.larp_exe);
            runner_mode(&mut child,id,base);
            assert_eq!(child.get_envs().find(|(k,_)|*k=="VODKA_NV_INDIRECT_GUARD").unwrap().1.is_some(),id=="fork");
        }
        assert!(switch(base,"../fake").is_err());
    }
}
