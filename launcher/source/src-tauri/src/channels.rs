//! Local ASTRAL library. Remote release metadata never supplies an install path.
//! Build payloads live beside each other. Player data is kept outside all ZIPs.
use crate::{Launcher, Reply, astral::{self,Build}, astral_session,config::{Config,Paths},
            releases::{self,Release},settings,shared_saves,updater,settings_write,reply};
use anyhow::{Result,Context,ensure,bail};
use serde::Serialize;
use sha2::{Digest,Sha256};
use std::{fs,path::{Path,PathBuf},sync::Mutex};
use tauri::{AppHandle,State,Emitter,async_runtime};

pub(crate) fn defaults(id:&str)->Result<&'static str>{
    match id { "fork"=>Ok(env!("CARGO_PKG_VERSION")),"vodka"=>Ok("0.7.0"),"larp"=>Ok("1.3.1"),_=>bail!("Unrecognized build") }
}

fn root(base:&Path)->Result<&Path>{base.parent().context("Missing launcher parent folder")}
fn check_version(value:&str)->Result<()>{
    let fields:Vec<_>=value.split('.').collect();
    ensure!(fields.len()==3 && fields.iter().all(|s|!s.is_empty() && s.len()<10 && s.bytes().all(|c|c.is_ascii_digit())), "Unsupported release version");
    Ok(())
}

fn executable(dir:&Path,id:&str)->PathBuf{
    if id=="larp"{dir.join("Larp/bin/larp.exe")}
    else if id=="fork" && dir.join("runtime/ASTRAL.exe").is_file(){dir.join("runtime/ASTRAL.exe")}
    else if id=="fork" && crate::engine_name::is_engine(&dir.join("ASTRAL.exe")) && dir.join("ASTRAL.exe").is_file(){dir.join("ASTRAL.exe")}
    else if id=="fork" && dir.join("runtime/vodka.exe").is_file(){dir.join("runtime/vodka.exe")}
    else{dir.join("vodka.exe")}
}

fn new_paths(base:&Path,id:&str)->Result<Paths>{
    let p=root(base)?;
    let runtime=if id=="fork" {p.join("runtime")}else{p.join("builds").join(id).join(defaults(id)?)};
    let exe=executable(&runtime,id);
    let data_dir=base.join("profiles").join(id).join("data");
    let cache_dir=p.join("caches").join(id);
    fs::create_dir_all(data_dir.join("7952987A"))?;
    fs::create_dir_all(&cache_dir)?;
    let bindings=base.join("shared/bindings.ini");
    if !bindings.exists() {settings::atomic_write(&bindings,b"")?;}
    if id=="larp" {
        let controls=base.join("profiles/larp/controls.ini");
        if !controls.exists(){settings::atomic_write(&controls,b"")?;}
    }
    Ok(Paths{data_dir,cache_dir,bindings,shader_replace:exe.parent().unwrap().join("shader-replace"),
        larp_exe:exe,..Paths::default()})
}

// Only a clean extraction can initialize the v2 installation marker. A normal
// channel update replaces ASTRAL.exe and keeps that marker beside it. Never
// bootstrap from a legacy config, replay its journal or reuse its native files.
pub(crate) const CLEAN_INSTALL: &str = "ASTRAL needs a clean installation. Extract the entire ZIP into a new, empty NTFS folder. Keep your old folder and back up your saves separately. Run Install essentials, then import only saves. Do not copy DLLs, settings or build folders.";
const GENERATION: &str = "install-generation.txt";
pub(crate) const PORTABLE_V2: &[u8] = b"astral-portable-v2";

fn new_install(base: &Path) -> Result<bool> {
    let portable = base.join("portable-start");
    let generation = base.join(GENERATION);
    if !portable.try_exists()? {
        ensure!(fs::read(generation).is_ok_and(|g| g == PORTABLE_V2), "{CLEAN_INSTALL}");
        return Ok(false);
    }
    ensure!(fs::read(&portable)? == PORTABLE_V2 && !generation.try_exists()?, "{CLEAN_INSTALL}");
    let parent = root(base)?;
    for name in ["builds", "caches"] {
        ensure!(!parent.join(name).try_exists()?, "{CLEAN_INSTALL}");
    }
    // The starting kit contains no DLLs or existing user state. Check before
    // creating any profile or reading the previous installation's settings.
    for folder in [base.to_owned(), parent.join("runtime")] {
        ensure!(crate::save_import::plain_dir(&folder), "{CLEAN_INSTALL}");
        for item in fs::read_dir(&folder)? {
            let path = item?.path();
            let name = path.file_name().and_then(|v| v.to_str()).context(CLEAN_INSTALL)?;
            let is_dir = folder != base && matches!(name, "shader-replace" | "licenses");
            if is_dir {
                ensure!(crate::save_import::plain_dir(&path), "{CLEAN_INSTALL}");
                continue;
            }
            let allowed = if folder == base {
                matches!(name, "portable-start" | "ASTRAL.exe" | "ASTRAL-Horizon.ico" |
                               "Inter-OFL.txt" | "Archivo-OFL.txt" | "LICENSE.txt")
            } else {
                matches!(name, "vodka.exe" | "ASTRAL.exe" | "LICENSE.txt")
            };
            ensure!(allowed && path.symlink_metadata()?.is_file(), "{CLEAN_INSTALL}");
        }
    }
    ensure!(parent.join("runtime/vodka.exe").is_file() ^ parent.join("runtime/ASTRAL.exe").is_file(), "{CLEAN_INSTALL}");
    Ok(true)
}

// An untouched portable kit may start on any drive. Never import paths from
// another person's installation, or reconstruct missing live configuration.
pub(crate) fn open_library(base:&Path)->Result<()>{
    let marker=base.join("portable-start");
    if !new_install(base).context(CLEAN_INSTALL)? {
        recover(base)?;
        return crate::engine_name::reconcile(base);
    }
    let registry=base.join("builds.json");
    let file=base.join("launcher-config.json");
    if !registry.exists() && !file.exists(){
        let mut builds=Vec::new();
        for id in ["larp","vodka","fork"]{
            let paths=new_paths(base,id)?;
            builds.push(Build{id:id.into(),paths,version:defaults(id)?.into()});
        }
        settings::atomic_write(&registry,&serde_json::to_vec_pretty(&builds)?)?;
    }
    if !file.exists(){
        let mut c=Config::default();
        let builds=astral::builds(base)?;
        c.paths=builds.into_iter().find(|b|b.id=="fork").context("Missing ASTRAL")?.paths;
        c.launch.console="series-x".into();
        c.save(base)?;
    }
    let c=Config::load(base)?;
    astral::identify(base,&c)?;
    settings::atomic_write(&base.join(GENERATION),PORTABLE_V2)?;
    fs::remove_file(marker)?;
    crate::engine_name::reconcile(base)
}

pub(crate) fn private_preview() -> bool {
    env!("VODKA_BUILD_ID").ends_with("-private")
}

const STARTUP_PREF: &str = "check-updates-on-start.txt";

// Old builds let users disconnect by saving a blank source. Respect that
// choice, and never contact a custom repository on an existing installation.
fn startup_checks(base: &Path) -> bool {
    match fs::read_to_string(base.join(STARTUP_PREF)) {
        Ok(pref) => pref.trim() == "on",
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            match fs::read_to_string(base.join("astral-repository.txt")) {
                Ok(old) => old.trim().eq_ignore_ascii_case(releases::ASTRAL),
                Err(e) => e.kind() == std::io::ErrorKind::NotFound && !private_preview(),
            }
        }
        Err(_) => false,
    }
}

#[derive(Serialize)]
#[serde(rename_all="camelCase")]
pub(crate) struct Library{
    private_preview:bool,
    larp_adapters:Vec<crate::larp_adapters::LarpAdapter>,
    larp_installed_gpu:Option<&'static str>,
    larp_install_issue:Option<String>,
    startup_checks:bool, startup_due:bool, pending:Vec<Release>, pending_mod:Option<crate::homestead::Update>, shared:bool,save_path:PathBuf,initialized:bool,
}

fn info(base:&Path)->Result<Library>{
    let shared=shared_saves::enabled(base)?;
    let pool=shared_saves::data_dir(base);
    let initialized=pool.join("7952987A/saves").is_dir();
    let larp_installed_gpu=astral::builds(base)?.iter().find(|b| b.id=="larp")
        .map(|b|releases::installed_larp_gpu(&b.paths.larp_exe,&b.version)).unwrap_or(Ok(None));
    let (larp_installed_gpu,larp_install_issue) = match larp_installed_gpu {
        Ok(value)=>(value,None),
        Err(err)=>(None,Some(err.to_string())),
    };
    Ok(Library{private_preview:private_preview(),larp_adapters:crate::larp_adapters::detected(), larp_installed_gpu, larp_install_issue, startup_checks:startup_checks(base), startup_due:false,
        pending_mod:crate::homestead::pending(), pending:OFFERS.lock().unwrap().clone(), shared,initialized,save_path:if shared{pool}else{Config::load(base)?.paths.data_dir}})
}

#[tauri::command]
pub(crate) fn library_info(state:State<'_,Launcher>)->Reply<Library>{
    // Changing builds or saves reloads the WebView, but the launcher process
    // stays alive. Never turn a UI reload into repeated network requests.
    static OPENED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    reply(info(&state.base).map(|mut current| {
        let first = !OPENED.swap(true, std::sync::atomic::Ordering::Relaxed);
        current.startup_due = first && current.startup_checks;
        current
    }))
}

#[tauri::command]
pub(crate) fn set_startup_checks(state:State<'_,Launcher>,enabled:bool)->Reply<Library>{
    let _lock=state.operations.try_lock().map_err(|_|"Another operation is in progress".to_owned())?;
    reply((||{
        let value: &[u8] = if enabled { b"on" } else { b"off" };
        settings::atomic_write(&state.base.join(STARTUP_PREF), value)?;
        info(&state.base)
    })())
}

fn idle(state:&Launcher)->Result<()> {
    ensure!(!state.runner.busy() && astral_session::external_game().is_none(),"Exit the game and finish other operations first.");
    Ok(())
}

#[tauri::command]
pub(crate) async fn manage_saves(state:State<'_,Launcher>,action:String)->Reply<Library>{
    let state=state.inner().clone();
    async_runtime::spawn_blocking(move||{
        let _operation=state.operations.try_lock().map_err(|_|"Another operation is in progress".to_owned())?;
        let _io=settings_write(&state.settings_io)?;
        reply((||{
            idle(&state)?;
            let _close=updater::lock_install()?;
            let base=&state.base;
            match action.as_str(){
                "on"=>shared_saves::enable_all(base)?,
                "off"=>shared_saves::set_enabled(base,false)?,
                id @ ("fork"|"vodka"|"larp")=>{
                    ensure!(shared_saves::enabled(base)?,"Enable shared saves first.");
                    shared_saves::initialize(base)?;
                    shared_saves::reseed(base,id)?;
                }
                _=>bail!("Unknown save selection")
            }
            info(base)
        })())
    }).await.map_err(|e|e.to_string())?
}

// An approval is bound to the actual release that was shown, including GitHub
// URL, repository, digest, size, build ID and version. No caller-supplied URL.
static OFFERS:Mutex<Vec<Release>>=Mutex::new(Vec::new());
fn query(base:&Path,id:&str,larp_gpu:Option<&str>)->Result<Release>{
    defaults(id)?;
    ensure!(id!="fork" || !private_preview(),"Private ASTRAL builds are separate from public updates.");
    let b=astral::builds(base)?.into_iter().find(|b|b.id==id).context("Missing build")?;
    let installed=if b.paths.larp_exe.is_file() {&b.version}else{"0.0.0"};
    releases::check(id,installed,larp_gpu,&b.paths.larp_exe)
}

#[tauri::command]
pub(crate) async fn scan_channel(state:State<'_,Launcher>,id:String,larp_gpu:Option<String>)->Reply<Release>{
    let base=state.base.clone();
    async_runtime::spawn_blocking(move||reply((||{
        OFFERS.lock().unwrap().retain(|old|old.id!=id);
        let r=query(&base,&id,larp_gpu.as_deref())?;
        if r.installable(){
            let mut offers=OFFERS.lock().unwrap();
            offers.retain(|old|old.id!=id);
            offers.push(r.clone());
        }
        Ok(r)
    })())).await.map_err(|e|e.to_string())?
}

#[derive(Clone,Serialize)]
struct Transfer<'a>{id:&'a str,received:u64,size:u64}

#[tauri::command]
pub(crate) async fn install_channel(app:AppHandle,state:State<'_,Launcher>,id:String,version:String,sha256:String)->Reply<bool>{
    let state=state.inner().clone();
    async_runtime::spawn_blocking(move||{
        let _operation=state.operations.try_lock().map_err(|_|"Another operation is in progress".to_owned())?;
        reply((||{
            idle(&state)?;
            let base=&state.base;
            let approved=OFFERS.lock().unwrap().iter().find(|r|r.id==id && r.version==version && r.sha256==sha256)
                .cloned().context("Check for updates again before downloading.")?;
            ensure!(approved==query(base,&id,approved.larp_gpu.as_deref())?,"Release changed since the last check. Check again.");
            let r=approved;
            check_version(&r.version)?;
            ensure!(r.installable() && r.sha256.len()==64 && r.size>0,"No verified update available");
            let parent=root(base)?.join("builds").join(&id);
            fs::create_dir_all(&parent)?;
            let stage=tempfile::Builder::new().prefix(".astral-").tempdir_in(&parent)?;
            let progress=|received:u64,size:u64| {let _=app.emit("channel-transfer",Transfer{id:&id,received,size});};
            releases::download(&r,stage.path(),progress)?;
            let _guard=updater::lock_install()?;
            let _save=state.settings_io.lock().unwrap();
            idle(&state)?;
            let restart=activate(base,stage,&id,&version)?;
            OFFERS.lock().unwrap().retain(|offer|offer.id!=id);
            Ok(restart)
        })())
    }).await.map_err(|e|e.to_string())?
}

// A journal keeps the two configuration files in sync even after power loss.
// The versioned game tree becomes visible only when both files point at it.
fn recover(base:&Path)->Result<()>{
    let journal=base.join("pending-release");
    if !journal.exists(){return Ok(())}
    let saved=fs::read_to_string(&journal)?;
    ensure!(saved.starts_with("before-")&&saved.bytes().all(|b|b.is_ascii_alphanumeric()||b==b'-'),"Invalid update history record");
    let history=base.join("update-history").join(saved);
    // An atomic swap is the last step. If the replacement is already running
    // after an interruption, keep its registry and simply finish the commit.
    let expected=history.join("new-launcher.sha256");
    if expected.exists() && fs::read_to_string(expected)? == format!("{:x}",Sha256::digest(fs::read(base.join("ASTRAL.exe"))?)) {
        fs::remove_file(journal)?;
        return Ok(());
    }
    for name in ["builds.json","launcher-config.json"] {
        settings::atomic_write(&base.join(name),&fs::read(history.join(name))?)?;
    }
    fs::remove_file(journal)?;
    Ok(())
}

fn activate(base:&Path,stage:tempfile::TempDir,id:&str,version:&str)->Result<bool>{
    defaults(id)?;
    check_version(version)?;
    let mut builds=astral::builds(base)?;
    let mut c=Config::load(base)?;
    let active=astral::identify(base,&c)?;
    let fork_bin=builds.iter().find(|b|b.id=="fork").and_then(|b|b.paths.larp_exe.parent()).map(Path::to_path_buf);
    let entry=builds.iter_mut().find(|b|b.id==id).context("Unknown build")?;
    let staged=executable(stage.path(),id);
    ensure!(staged.is_file(),"Unexpected Windows package layout");
    let bin=staged.parent().unwrap();
    let shader=bin.join("shader-replace");
    ensure!(shader.is_dir() && fs::read_dir(&shader)?.next().is_some(),"Missing replacement shaders");
    if id!="larp" {
        crate::runtimes::carry_verified(entry.paths.larp_exe.parent().context("Missing previous runtime directory")?,bin)?;
    }
    if id=="vodka" {
        if let Some(fork_bin)=fork_bin {crate::runtimes::carry_verified(&fork_bin,bin)?;}
    }
    let mut path=root(base)?.join("builds").join(id).join(version);
    if path.try_exists()? {
        // Interrupted previous installations, and user-modified trees, are never overwritten.
        let alternate=tempfile::Builder::new().prefix(&format!("{version}-")).tempdir_in(path.parent().unwrap())?;
        path=alternate.path().to_path_buf();
        alternate.close()?;
    }
    let next=path.join(staged.strip_prefix(stage.path())?);
    let launcher=path.join("app/ASTRAL.exe");
    let update_launcher=id=="fork" && stage.path().join("app/ASTRAL.exe").is_file();
    if active==id {entry.paths=c.paths.clone();}
    entry.version=version.to_string();
    entry.paths.shader_replace=next.parent().unwrap().join("shader-replace");
    entry.paths.larp_exe=next.clone();
    if active==id {c.paths=entry.paths.clone();}
    c.validate()?;
    let history=base.join("update-history");
    fs::create_dir_all(&history)?;
    let backup=tempfile::Builder::new().prefix("before-").tempdir_in(&history)?;
    for name in ["builds.json","launcher-config.json"] {
        fs::copy(base.join(name),backup.path().join(name))?;
    }
    let saved=backup.keep();
    let journal=base.join("pending-release");
    let current=base.join("ASTRAL.exe");
    let old=saved.join("ASTRAL.exe");
    // The release tree stays on the launcher volume. A failed rename does not
    // touch the currently selected binaries or their settings.
    fs::rename(stage.path(),&path).context("Staging the verified runtime")?;
    ensure!(next.is_file(),"Missing installed executable");
    settings::atomic_write(&journal,saved.file_name().unwrap().to_str().unwrap().as_bytes())?;
    let change=(||->Result<()>{
        settings::atomic_write(&base.join("builds.json"),&serde_json::to_vec_pretty(&builds)?)?;
        c.save(base)?;
        ensure!(astral::identify(base,&Config::load(base)?)?==active,"Selected build changed during the update.");
        if update_launcher {
            let incoming=tempfile::tempdir_in(base)?;
            let candidate=incoming.path().join("ASTRAL.exe");
            fs::copy(&launcher,&candidate)?;
            fs::OpenOptions::new().write(true).open(&candidate)?.sync_all()?;
            let next_hash=Sha256::digest(fs::read(&candidate)?);
            if next_hash!=Sha256::digest(fs::read(&current)?) {
                fs::hard_link(&current,&old).context("Retaining the previous launcher on the same NTFS volume")?;

                settings::atomic_write(&saved.join("new-launcher.sha256"),format!("{next_hash:x}").as_bytes())?;
                crate::launcher_swap::replace(&current,&candidate).context("Installing the new ASTRAL launcher")?;
                // A leftover journal is also reconciled on the next start.
                let _=fs::remove_file(&journal);
                return Ok(());
            }
        }
        fs::remove_file(&journal)?;
        Ok(())
    })();
    if let Err(error)=change {
        recover(base).with_context(||format!("Update failed ({error:#}). Original settings in {}",saved.display()))?;
        return Err(error)
    }
    Ok(update_launcher)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn active_larp_same_version_gpu_switch_preserves_trees_and_recovers() -> Result<()> {
        // Inert fixtures only. Archive verification is covered in releases.rs.
        let temp = tempfile::tempdir()?;
        let base = kit(temp.path());
        let parent = temp.path().join("builds/larp");
        let install = |gpu: &str, marker: &str| -> Result<()> {
            let stage = tempfile::tempdir_in(&parent)?;
            let exe = executable(stage.path(), "larp");
            let shader = exe.parent().unwrap().join("shader-replace");
            fs::create_dir_all(&shader)?;
            fs::write(stage.path().join("Larp/BUILD.txt"), marker)?;
            fs::write(shader.join("fixture"), gpu)?;
            fs::write(exe, gpu)?;
            assert!(!activate(&base, stage, "larp", "1.4.0")?);
            Ok(())
        };
        install("nvidia", "LarpCity v1.4.0 - Windows NVIDIA (FULL)\r\n")?;
        let mut old = astral::switch(&base, "larp")?;
        assert_eq!(old.paths.larp_exe, executable(&parent.join("1.4.0"), "larp"));
        old.paths.game_dir = temp.path().join("game");
        fs::create_dir(&old.paths.game_dir)?;
        old.launch.resolution = "2880x1800".into();
        old.save(&base)?;
        let local = old.paths.larp_exe.with_file_name("mods");
        fs::create_dir(&local)?;
        fs::write(local.join("note.txt"), b"local")?;
        let save = old.paths.data_dir.join("save-marker");
        fs::write(&save, b"progress")?;

        let registry = base.join("builds.json");
        let config = base.join("launcher-config.json");
        let journal = base.join("pending-release");
        let before = (fs::read(&registry)?, fs::read(&config)?);
        let mut expected = astral::builds(&base)?;
        install("amd", "LarpCity v1.4.0-amd - Windows AMD (FULL)\r\n")?;
        assert!(!journal.try_exists()?);
        open_library(&base)?;
        let next = Config::load(&base)?;
        assert_eq!(astral::identify(&base, &next)?, "larp");
        let exe = &next.paths.larp_exe;
        assert_ne!(exe, &old.paths.larp_exe);
        assert!(exe.starts_with(&parent));
        assert!(!exe.with_file_name("mods").try_exists()?);
        let mut wanted = old.clone();
        wanted.paths.larp_exe = exe.clone();
        wanted.paths.shader_replace = exe.with_file_name("shader-replace");
        assert_eq!(next, wanted);
        expected.iter_mut().find(|b| b.id == "larp").unwrap().paths = next.paths.clone();
        assert_eq!(serde_json::to_value(astral::builds(&base)?)?, serde_json::to_value(expected)?);

        // Replay both interruption points using the actual backup from this switch.
        let after = (fs::read(&registry)?, fs::read(&config)?);
        let mut backups = Vec::new();
        for entry in fs::read_dir(base.join("update-history"))? {
            let path = entry?.path();
            if fs::read(path.join("builds.json"))? == before.0 {
                assert_eq!(fs::read(path.join("launcher-config.json"))?, before.1);
                backups.push(path);
            }
        }
        assert_eq!(backups.len(), 1);
        let name = backups[0].file_name().unwrap().to_str().unwrap();
        for saved_config in [&before.1, &after.1] {
            fs::write(&journal, name)?;
            fs::write(&registry, &after.0)?;
            fs::write(&config, saved_config)?;
            open_library(&base)?;
            assert!(!journal.try_exists()?);
            assert_eq!((fs::read(&registry)?, fs::read(&config)?), before);
            assert_eq!(Config::load(&base)?, old);
            assert_eq!(astral::identify(&base, &old)?, "larp");
            for (paths, gpu) in [(&old.paths, "nvidia"), (&next.paths, "amd")] {
                assert_eq!(fs::read_to_string(&paths.larp_exe)?, gpu);
                assert_eq!(fs::read_to_string(paths.shader_replace.join("fixture"))?, gpu);
            }
            assert_eq!(fs::read(local.join("note.txt"))?, b"local");
            assert_eq!(fs::read(&save)?, b"progress");
            assert_eq!(fs::read(base.join("ASTRAL.exe"))?, b"previous launcher");
        }
        Ok(())
    }

    // Exercise only a fully verified package in a new tempdir. Never initialize
    // a caller-supplied folder. The external Story executable is hashed read-only.
    #[test]
    #[ignore = "offline QA with a pinned Windows ZIP and Story executable"]
    fn candidate_package_first_and_second_start() -> Result<()> {
        use crate::trainer;
        assert!(!private_preview());
        let zip_path = PathBuf::from(std::env::var_os("ASTRAL_QA_CANDIDATE_ZIP").context("ZIP")?);
        let expected = std::env::var("ASTRAL_QA_CANDIDATE_SHA")?;
        let story = PathBuf::from(std::env::var_os("ASTRAL_QA_STORY_DIR").context("Story")?);
        let bytes = fs::read(zip_path)?;
        assert_eq!(format!("{:x}",Sha256::digest(&bytes)),expected);
        let mut archive = zip::ZipArchive::new(std::io::Cursor::new(bytes))?;
        let temp = tempfile::tempdir()?;
        ensure!(archive.len() == 217, "Windows package entry count");
        let mut left = 512u64 << 20;
        for i in 0..archive.len() {
            let mut member = archive.by_index(i)?;
            left = left.checked_sub(member.size()).context("Package exceeds size limit")?;
            ensure!(member.is_file() && member.name().bytes().all(|c|
                c.is_ascii_alphanumeric() || b"-_. /()".contains(&c)), "Unexpected package member");
            let local = member.enclosed_name().context("Archive path")?;
            ensure!(local.components().all(|c| matches!(c,std::path::Component::Normal(_))),"Nonlocal path");
            let out = temp.path().join(local);
            fs::create_dir_all(out.parent().unwrap())?;
            let mut file = fs::File::create_new(&out)?;
            let n = std::io::copy(&mut member, &mut file)?;
            ensure!(n == member.size(), "Short member");
        }
        let base = temp.path().join("app");
        assert!(new_install(&base)?);
        for _ in 0..2 {
            open_library(&base)?;
            assert!(!new_install(&base)?);
            let library = info(&base)?;
            assert!(!library.private_preview && library.startup_checks && !library.startup_due);
            assert!(library.pending.is_empty() && library.pending_mod.is_none() && !library.initialized);
            let mut c = Config::load(&base)?;
            assert_eq!(astral::identify(&base, &c)?, "fork");
            assert_eq!(c.paths.larp_exe,temp.path().join("runtime/ASTRAL.exe"));
            assert!(c.paths.data_dir.starts_with(&base));
            assert!(c.paths.cache_dir.starts_with(temp.path()));
            assert!(c.paths.game_dir.as_os_str().is_empty());
            assert!(!c.launch.astral_trainer && !c.launch.astral_homestead);
            let builds = astral::builds(&base)?;
            let own = builds.iter().find(|b|b.id=="fork").unwrap();
            assert_eq!(own.version,"1.2.5");
            trainer::digest(&c.paths.larp_exe,trainer::pin("fork",&own.version).unwrap(),256<<20)?;
            c.launch.disable_native_mods=false;
            c.paths.game_dir=story.clone();
            assert_eq!(trainer::status(&base,&c),trainer::Status::Ready);
            assert!(trainer::eligible(&base,&c,true).is_ok());
            c.launch.disable_native_mods=true;
            assert_eq!(trainer::status(&base,&c),trainer::Status::NativeOff);
        }
        let engine = temp.path().join("runtime/ASTRAL.exe");
        fs::write(engine,b"corrupt disposable copy")?;
        let mut c = Config::load(&base)?;
        c.launch.disable_native_mods=false;
        c.paths.game_dir=story;
        assert_eq!(trainer::status(&base,&c),trainer::Status::Build);
        assert_eq!(trainer::eligible(&base,&c,true),Err(trainer::Status::Build));
        Ok(())
    }

    #[test]
    fn clean_kit_distinguishes_launcher_runtime_and_rejects_ambiguous_games() {
        let temp = tempfile::tempdir().unwrap();
        let base = temp.path().join("app");
        let runtime = temp.path().join("runtime");
        fs::create_dir(&base).unwrap();
        fs::create_dir(&runtime).unwrap();
        fs::write(base.join("portable-start"), PORTABLE_V2).unwrap();
        fs::write(base.join("ASTRAL.exe"), b"launcher").unwrap();
        fs::write(runtime.join("ASTRAL.exe"), b"engine").unwrap();
        fs::write(runtime.join("vodka.exe"), b"ambiguous").unwrap();
        assert!(open_library(&base).is_err());
        fs::remove_file(runtime.join("vodka.exe")).unwrap();
        open_library(&base).unwrap();
        let c = Config::load(&base).unwrap();
        assert_eq!(astral::identify(&base, &c).unwrap(), "fork");
        assert_eq!(c.paths.larp_exe, runtime.join("ASTRAL.exe"));
        assert_eq!(executable(temp.path(),"fork"), c.paths.larp_exe);
        assert_eq!(executable(&runtime,"vodka"), runtime.join("vodka.exe"));
        assert_eq!(executable(&base,"fork"), base.join("vodka.exe"));
        assert!(crate::config::validate_path("larpExe", &c.paths.larp_exe).is_ok());
        assert!(crate::config::validate_path("larpExe", &base.join("ASTRAL.exe")).is_err());
    }

    #[test]
    fn migrate_verified_fork_preserves_other_builds_and_recovers_either_write() {
        let Some(exe) = std::env::var_os("ASTRAL_QA_FORK_EXE") else {return};
        for selected in ["fork","vodka","larp"] {
            let temp = tempfile::tempdir().unwrap();
            let base = kit(temp.path());
            let dir = temp.path().join("runtime");
            let old = dir.join("vodka.exe");
            let new = dir.join("ASTRAL.exe");
            let mut c = astral::switch(&base,selected).unwrap();
            let expected = c.paths.cache_dir.clone();
            let index = fs::read(base.join("builds.json")).unwrap();
            let cfg = fs::read(base.join("launcher-config.json")).unwrap();
            fs::copy(&exe,&old).unwrap();
            open_library(&base).unwrap();
            assert!(new.is_file() && !old.exists());
            for (file, data) in [("builds.json",&index),("launcher-config.json",&cfg)] {
                fs::write(base.join(file),data).unwrap();
                open_library(&base).unwrap();
                c=Config::load(&base).unwrap();
                assert_eq!(astral::identify(&base,&c).unwrap(),selected);
                assert_eq!(c.paths.cache_dir,expected);
                assert_eq!(astral::builds(&base).unwrap().iter().find(|b| b.id=="fork").unwrap().paths.larp_exe,new);
            }
            assert_eq!(astral::switch(&base,"fork").unwrap().paths.larp_exe,new);
            assert_eq!(fs::read(base.join("ASTRAL.exe")).unwrap(),b"previous launcher");
            assert_eq!(fs::read(astral::switch(&base,"vodka").unwrap().paths.larp_exe).unwrap(),b"vodka");
            assert_eq!(fs::read(astral::switch(&base,"larp").unwrap().paths.larp_exe).unwrap(),b"larp");
        }
    }

    fn kit(path:&Path)->PathBuf{
        let base=path.join("app");
        fs::create_dir_all(&base).unwrap();
        fs::write(base.join("portable-start"),PORTABLE_V2).unwrap();
        fs::write(base.join("ASTRAL.exe"),b"previous launcher").unwrap();
        fs::create_dir(path.join("runtime")).unwrap();
        fs::write(path.join("runtime/vodka.exe"),b"fork").unwrap();
        open_library(&base).unwrap();
        for id in ["larp","vodka","fork"]{
            let p=new_paths(&base,id).unwrap();
            fs::create_dir_all(&p.shader_replace).unwrap();
            fs::write(p.larp_exe,id).unwrap();
        }
        base
    }

    #[test]
    fn clean_boundary_rejects_legacy_or_overlaid_profiles_before_recovery() {
        let temp=tempfile::tempdir().unwrap();
        let base=temp.path().join("app");
        let runtime=temp.path().join("runtime");
        fs::create_dir(&base).unwrap();
        fs::create_dir(&runtime).unwrap();
        fs::write(runtime.join("vodka.exe"),b"placeholder").unwrap();
        fs::write(base.join("launcher-config.json"),b"old").unwrap();
        fs::write(base.join("pending-release"),b"legacy").unwrap();
        assert!(open_library(&base).unwrap_err().to_string().contains("clean installation"));
        fs::write(base.join("portable-start"),PORTABLE_V2).unwrap();
        assert!(open_library(&base).is_err());
        assert_eq!(fs::read(base.join("launcher-config.json")).unwrap(),b"old");
        assert_eq!(fs::read(base.join("pending-release")).unwrap(),b"legacy");
        assert!(!base.join("profiles").exists());
        assert!(!base.join(GENERATION).exists());
        assert!(!base.join("builds.json").exists());
    }

    #[test]
    fn fresh_extraction_rejects_old_drivers_and_requires_a_current_marker() {
        let temp=tempfile::tempdir().unwrap();
        let base=temp.path().join("app");
        let runtime=temp.path().join("runtime");
        fs::create_dir(&base).unwrap();
        fs::create_dir(&runtime).unwrap();
        fs::write(runtime.join("vodka.exe"),b"placeholder").unwrap();
        let marker=base.join("portable-start");
        fs::write(&marker,b"1").unwrap();
        assert!(open_library(&base).is_err());
        fs::write(&marker,PORTABLE_V2).unwrap();
        let old=runtime.join("SDL3.dll");
        fs::write(&old,b"old fixture").unwrap();
        assert!(open_library(&base).is_err());
        assert_eq!(fs::read(&old).unwrap(),b"old fixture");
        assert!(!base.join("builds.json").exists());
        fs::remove_file(old).unwrap();
        fs::create_dir(runtime.join("D3D12")).unwrap();
        assert!(open_library(&base).is_err());
        fs::remove_dir(runtime.join("D3D12")).unwrap();
        open_library(&base).unwrap();
        assert_eq!(fs::read(base.join(GENERATION)).unwrap(),PORTABLE_V2);
        open_library(&base).unwrap();
        fs::write(&marker,PORTABLE_V2).unwrap();
        assert!(open_library(&base).is_err());
    }

    #[test]
    fn fresh_kit_and_local_upgrades_preserve_game_selection_and_saves(){
        let t=tempfile::tempdir().unwrap();
        let base=kit(t.path());
        let mut c=Config::load(&base).unwrap();
        c.paths.game_dir=t.path().join("game-package");
        fs::create_dir_all(&c.paths.game_dir).unwrap();
        let old=c.paths.clone();
        let source=old.larp_exe.parent().unwrap();
        fs::write(source.join("SDL3.dll"),b"library").unwrap();
        fs::write(source.join("sdl3-license.txt"),b"old license").unwrap();
        fs::create_dir(source.join("dlss")).unwrap();
        fs::write(source.join("dlss/nvngx_dlss.dll"),b"modified").unwrap();
        fs::write(source.join("dlss/extra.dll"),b"extra").unwrap();
        c.launch.resolution="2560x1440".into();
        c.save(&base).unwrap();
        assert_eq!(astral::identify(&base,&c).unwrap(),"fork");
        fs::write(old.data_dir.join("save"),b"player data").unwrap();
        for id in ["larp","vodka","fork"]{
            let parent=t.path().join("builds").join(id);
            fs::create_dir_all(&parent).unwrap();
            let stage=tempfile::tempdir_in(parent).unwrap();
            let exe=executable(stage.path(),id);
            let shaders=exe.parent().unwrap().join("shader-replace");
            fs::create_dir_all(&shaders).unwrap();
            fs::write(shaders.join("fixture"),b"data").unwrap();
            fs::write(exe,b"release").unwrap();
            fs::create_dir_all(stage.path().join("app")).unwrap();
            fs::write(stage.path().join("app/ASTRAL.exe"),b"replacement").unwrap();
            assert_eq!(activate(&base,stage,id,"9.0.0").unwrap(),id=="fork");
            let record=astral::builds(&base).unwrap().into_iter().find(|p|p.id==id).unwrap();
            assert_eq!(record.version,"9.0.0");
            assert_eq!(fs::read(&record.paths.larp_exe).unwrap(),b"release");
            let installed=record.paths.larp_exe.parent().unwrap();
            // Neither a fork upgrade nor VODKA's fallback can inherit unverified bytes.
            for name in ["SDL3.dll","sdl3-license.txt","dlss/nvngx_dlss.dll","dlss/extra.dll"] {
                assert!(!installed.join(name).exists(),"{id} carried {name}");
            }
            let new=Config::load(&base).unwrap();
            assert_eq!(new.launch,c.launch);
            assert_eq!(new.paths.data_dir,old.data_dir);
            assert_eq!(new.paths.game_dir,old.game_dir);
            assert_eq!(new.paths.cache_dir,old.cache_dir);
            assert_eq!(astral::identify(&base,&new).unwrap(),"fork");
            assert_eq!(fs::read(old.data_dir.join("save")).unwrap(),b"player data");
            if id!="fork"{assert_eq!(fs::read(base.join("ASTRAL.exe")).unwrap(),b"previous launcher");}
        }
        assert_eq!(fs::read(base.join("ASTRAL.exe")).unwrap(),b"replacement");
        assert!(old.larp_exe.is_file());
        assert_eq!(fs::read(source.join("SDL3.dll")).unwrap(),b"library");
        assert!(!base.join("portable-start").exists());
    }

    #[test]
    fn fork_and_launcher_ship_at_the_same_version() {
        assert_eq!(defaults("fork").unwrap(), env!("CARGO_PKG_VERSION"));
    }

    #[test]
    fn startup_checks_default_off_for_private_builds_and_respect_explicit_choices(){
        let t=tempfile::tempdir().unwrap();
        let base=kit(t.path());
        let settings=info(&base).unwrap();
        assert_eq!(settings.startup_checks, !private_preview());
        if settings.private_preview {
            assert!(query(&base,"fork",None).unwrap_err().to_string().contains("Private ASTRAL"));
        }
        for old in ["", "/not/a/slug", "another/source"] {
            fs::write(base.join("astral-repository.txt"), old).unwrap();
            assert!(!info(&base).unwrap().startup_checks);
        }
        fs::write(base.join("astral-repository.txt"),releases::ASTRAL).unwrap();
        assert!(startup_checks(&base));
        for pref in ["off","invalid","on"] {
            fs::write(base.join(STARTUP_PREF),pref).unwrap();
            assert_eq!(info(&base).unwrap().startup_checks,pref=="on");
        }
    }
    #[test]
    fn broken_packages_are_never_activated_and_interrupted_config_is_recovered(){
        let t=tempfile::tempdir().unwrap();
        let base=kit(t.path());
        let previous=fs::read(base.join("builds.json")).unwrap();
        let stage=tempfile::tempdir_in(t.path()).unwrap();
        fs::write(stage.path().join("vodka.exe"),b"missing shaders").unwrap();
        assert!(activate(&base,stage,"fork","2.0.0").is_err());
        assert!(check_version("../2.0.0").is_err());
        assert!(defaults("../fork").is_err());
        assert_eq!(fs::read(base.join("builds.json")).unwrap(),previous);
        let saved=base.join("update-history/before-fixture");
        fs::create_dir_all(&saved).unwrap();
        for name in ["builds.json","launcher-config.json"]{
            fs::copy(base.join(name),saved.join(name)).unwrap();
            fs::write(base.join(name),b"interrupted").unwrap();
        }
        fs::write(base.join("pending-release"),b"before-fixture").unwrap();
        open_library(&base).unwrap();
        assert_eq!(fs::read(base.join("builds.json")).unwrap(),previous);
        assert!(Config::load(&base).is_ok());
        let next=fs::read(base.join("ASTRAL.exe")).unwrap();
        fs::write(saved.join("new-launcher.sha256"),format!("{:x}",Sha256::digest(next))).unwrap();
        fs::write(saved.join("builds.json"),b"unexpected rollback").unwrap();
        fs::write(base.join("pending-release"),b"before-fixture").unwrap();
        open_library(&base).unwrap();
        assert_eq!(fs::read(base.join("builds.json")).unwrap(),previous);
        assert!(!base.join("pending-release").exists());
    }
}



/// Optional network integration test. Invoked only when explicitly selected.
/// Fetch the real packages into a temporary directory and never execute them.
#[test]
#[ignore = "downloads the verified GTA HUB and LARP City releases"]
fn upstream_kit_roundtrip() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let base = temp.path().join("app");
    fs::create_dir_all(&base)?;
    fs::create_dir_all(temp.path().join("runtime"))?;
    fs::write(temp.path().join("runtime/vodka.exe"), b"placeholder")?;
    fs::write(base.join("portable-start"), PORTABLE_V2)?;
    open_library(&base)?;
    let mut c = Config::load(&base)?;
    c.paths.game_dir = temp.path().join("sample-game");
    fs::create_dir_all(&c.paths.game_dir)?;
    c.save(&base)?;
    shared_saves::initialize(&base)?;
    let story = shared_saves::data_dir(&base).join("test-marker");
    fs::write(&story,b"story")?;
    for id in ["vodka", "larp"] {
        let release=query(&base,id,(id=="larp").then_some("nvidia"))?;
        let parent=temp.path().join("builds").join(id);
        fs::create_dir_all(&parent)?;
        let stage=tempfile::tempdir_in(&parent)?;
        releases::download(&release,stage.path(),|_,_| {})?;
        assert!(!activate(&base,stage,id,&release.version)?);
        println!("{} {} verified {}",id,release.version,release.sha256);
    }
    for id in ["vodka", "larp", "fork"] {
        astral::switch(&base,id)?;
        let now = Config::load(&base)?;
        assert_eq!(astral::identify(&base,&now)?,id);
        assert_eq!(now.paths.game_dir,c.paths.game_dir);
        assert!(now.paths.larp_exe.is_file());
        assert_eq!(fs::read(&story)?,b"story");
    }
    Ok(())
}
