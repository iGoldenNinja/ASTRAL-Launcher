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
    match id { "fork"=>Ok("1.1.2"),"vodka"=>Ok("0.7.0"),"larp"=>Ok("1.3.1"),_=>bail!("Unrecognized build") }
}

fn root(base:&Path)->Result<&Path>{base.parent().context("Missing launcher parent folder")}
fn check_version(value:&str)->Result<()>{
    let fields:Vec<_>=value.split('.').collect();
    ensure!(fields.len()==3 && fields.iter().all(|s|!s.is_empty() && s.len()<10 && s.bytes().all(|c|c.is_ascii_digit())), "Unsupported release version");
    Ok(())
}

fn executable(dir:&Path,id:&str)->PathBuf{
    if id=="larp"{dir.join("Larp/bin/larp.exe")}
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

// An untouched portable kit may start on any drive. Never import paths from
// another person's installation, or reconstruct missing live configuration.
pub(crate) fn open_library(base:&Path)->Result<()>{
    let marker=base.join("portable-start");
    recover(base)?;
    if !marker.is_file(){return Ok(())}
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
    fs::remove_file(marker)?;
    Ok(())
}

fn repository(base:&Path)->Result<String>{
    match fs::read_to_string(base.join("astral-repository.txt")){
        Ok(text)=>{
            let repo=text.trim();
            if !repo.is_empty(){releases::validate_repo(repo)?;}
            Ok(repo.into())
        }
        Err(e) if e.kind()==std::io::ErrorKind::NotFound => Ok(String::new()),
        Err(e)=>Err(e.into())
    }
}

#[derive(Serialize)]
#[serde(rename_all="camelCase")]
pub(crate) struct Library{
    repo:String,source_error:bool,shared:bool,save_path:PathBuf,initialized:bool,
}

fn info(base:&Path)->Result<Library>{
    let shared=shared_saves::enabled(base)?;
    let pool=shared_saves::data_dir(base);
    let initialized=pool.join("7952987A/saves").is_dir();
    let repo=repository(base);
    Ok(Library{source_error:repo.is_err(),repo:repo.unwrap_or_default(),shared,initialized,save_path:if shared{pool}else{Config::load(base)?.paths.data_dir}})
}

#[tauri::command]
pub(crate) fn library_info(state:State<'_,Launcher>)->Reply<Library>{reply(info(&state.base))}

#[tauri::command]
pub(crate) fn set_repository(state:State<'_,Launcher>,repo:String)->Reply<Library>{
    let _lock=state.operations.try_lock().map_err(|_|"Another operation is in progress".to_owned())?;
    reply((||{
        let repo=repo.trim().trim_end_matches('/').trim_start_matches("https://github.com/");
        if !repo.is_empty(){releases::validate_repo(repo)?;}
        settings::atomic_write(&state.base.join("astral-repository.txt"),repo.as_bytes())?;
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
static OFFERS:Mutex<Vec<(String,Release)>>=Mutex::new(Vec::new());
fn query(base:&Path,id:&str)->Result<(String,Release)>{
    defaults(id)?;
    let b=astral::builds(base)?.into_iter().find(|b|b.id==id).context("Missing build")?;
    let repo=if id=="fork"{repository(base)?}else{String::new()};
    ensure!(id!="fork"||!repo.is_empty(),"Connect a GitHub repository to check ASTRAL.");
    let installed=if b.paths.larp_exe.is_file() {&b.version}else{"0.0.0"};
    Ok((repo.clone(),releases::check(id,&repo,installed)?))
}

#[tauri::command]
pub(crate) async fn scan_channel(state:State<'_,Launcher>,id:String)->Reply<Release>{
    let base=state.base.clone();
    async_runtime::spawn_blocking(move||reply((||{
        let (repo,r)=query(&base,&id)?;
        let mut offers=OFFERS.lock().unwrap();
        offers.retain(|(_,old)|old.id!=id);
        if r.newer{offers.push((repo,r.clone()));}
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
            let approved=OFFERS.lock().unwrap().iter().find(|(_,r)|r.id==id && r.version==version && r.sha256==sha256)
                .cloned().context("Check for updates again before downloading.")?;
            ensure!(approved==query(base,&id)?,"Release changed since the last check. Check again.");
            let r=approved.1;
            check_version(&r.version)?;
            ensure!(r.newer && r.sha256.len()==64 && r.size>0,"No verified update available");
            let parent=root(base)?.join("builds").join(&id);
            fs::create_dir_all(&parent)?;
            let stage=tempfile::Builder::new().prefix(".astral-").tempdir_in(&parent)?;
            let progress=|received:u64,size:u64| {let _=app.emit("channel-transfer",Transfer{id:&id,received,size});};
            releases::download(&r,stage.path(),progress)?;
            let _guard=updater::lock_install()?;
            let _save=state.settings_io.lock().unwrap();
            idle(&state)?;
            let restart=activate(base,stage,&id,&version)?;
            OFFERS.lock().unwrap().retain(|(_,offer)|offer.id!=id);
            Ok(restart)
        })())
    }).await.map_err(|e|e.to_string())?
}

// VODKA's stock ZIP ships without the GPU libraries. Preserve only named,
// previously installed dependencies when a package doesn't ship replacements.
fn carry_libraries(from:&Path,to:&Path)->Result<()>{
    for name in ["D3D12","dlss","fsr","streamline","xess","SDL3.dll","sdl3-license.txt","LICENSE.txt"]{
        let source=from.join(name);
        let dest=to.join(name);
        if !source.exists()||dest.exists(){continue}
        if source.is_file(){fs::copy(&source,&dest)?;continue}
        ensure!(source.is_dir() && !source.is_symlink(),"Unsupported linked runtime folder");
        fs::create_dir(&dest)?;
        for entry in fs::read_dir(source)?{
            let entry=entry?;
            if entry.file_type()?.is_file() {
                fs::copy(entry.path(),dest.join(entry.file_name()))?;
            }
        }
    }
    Ok(())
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
        carry_libraries(entry.paths.larp_exe.parent().context("Missing previous runtime directory")?,bin)?;
    }
    if id=="vodka" {
        if let Some(fork_bin)=fork_bin {carry_libraries(&fork_bin,bin)?;}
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
    fn kit(path:&Path)->PathBuf{
        let base=path.join("app");
        fs::create_dir_all(&base).unwrap();
        fs::write(base.join("portable-start"),b"1").unwrap();
        for id in ["larp","vodka","fork"]{
            let p=new_paths(&base,id).unwrap();
            fs::create_dir_all(&p.shader_replace).unwrap();
            fs::write(p.larp_exe,id).unwrap();
        }
        fs::write(base.join("ASTRAL.exe"),b"previous launcher").unwrap();
        open_library(&base).unwrap();
        base
    }

    #[test]
    fn fresh_kit_and_local_upgrades_preserve_game_selection_and_saves(){
        let t=tempfile::tempdir().unwrap();
        let base=kit(t.path());
        let mut c=Config::load(&base).unwrap();
        c.paths.game_dir=t.path().join("game-package");
        fs::create_dir_all(&c.paths.game_dir).unwrap();
        let old=c.paths.clone();
        fs::write(old.larp_exe.parent().unwrap().join("SDL3.dll"),b"library").unwrap();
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
            assert_eq!(fs::read(record.paths.larp_exe).unwrap(),b"release");
            let new=Config::load(&base).unwrap();
            assert_eq!(new.launch,c.launch);
            assert_eq!(new.paths.data_dir,old.data_dir);
            assert_eq!(new.paths.game_dir,old.game_dir);
            if id=="vodka"{assert!(t.path().join("builds/vodka/9.0.0/SDL3.dll").is_file());}
            assert_eq!(new.paths.cache_dir,old.cache_dir);
            assert_eq!(astral::identify(&base,&new).unwrap(),"fork");
            assert_eq!(fs::read(old.data_dir.join("save")).unwrap(),b"player data");
            if id!="fork"{assert_eq!(fs::read(base.join("ASTRAL.exe")).unwrap(),b"previous launcher");}
        }
        assert_eq!(fs::read(base.join("ASTRAL.exe")).unwrap(),b"replacement");
        assert!(old.larp_exe.is_file());
        assert!(!base.join("portable-start").exists());
    }

    #[test]
    fn invalid_feed_does_not_prevent_offline_startup(){
        let t=tempfile::tempdir().unwrap();
        let base=kit(t.path());
        fs::write(base.join("astral-repository.txt"),b"/not/a/slug").unwrap();
        let meta=info(&base).unwrap();
        assert!(meta.source_error && meta.repo.is_empty());
        assert!(repository(&base).is_err());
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
#[ignore = "uses the two public GitHub releases"]
fn upstream_kit_roundtrip() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let base = temp.path().join("app");
    fs::create_dir_all(&base)?;
    fs::create_dir_all(temp.path().join("runtime"))?;
    fs::write(temp.path().join("runtime/vodka.exe"), b"placeholder")?;
    fs::write(base.join("portable-start"), b"1")?;
    open_library(&base)?;
    let mut c = Config::load(&base)?;
    c.paths.game_dir = temp.path().join("sample-game");
    fs::create_dir_all(&c.paths.game_dir)?;
    c.save(&base)?;
    shared_saves::initialize(&base)?;
    let story = shared_saves::data_dir(&base).join("test-marker");
    fs::write(&story,b"story")?;
    for id in ["vodka", "larp"] {
        let (_,release)=query(&base,id)?;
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
