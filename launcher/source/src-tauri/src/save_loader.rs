//! Explicit startup choices. Normal Play never rewrites or reorders a slot.
//! A pin seeds a new isolated story on every Play. Its source stays untouched.
use crate::{
    Launcher, Reply, astral, config::Config, reply, save_import::{self, TITLE, plain_dir, copy_tree, story_date},
    settings, shared_saves, trainer,
};
use anyhow::{Context, Result, ensure};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::{fs, path::{Path,PathBuf}, time::{SystemTime, UNIX_EPOCH}};

const CAPACITY: usize = 32;
const LIMIT: u64 = 128 << 20;
const FULL: &str = "Story storage is full. Continue a story, use Latest, or move a complete story folder to a backup with ASTRAL closed.";
const MISSING: &str = "The selected save is missing or changed. Open Saves to select a new start.";
const MARKER: &str = "story.json";
// XGameSave Provider::open selects one user and one service configuration.
// Merely copying a foreign provider into a new story would start an empty game.
pub(crate) const ACCOUNT: &str = "0009000000000001";
pub(crate) const SERVICE: &str = "00000000-0000-0000-0000-00007952987a";

#[derive(Serialize)]
#[serde(rename_all="camelCase")]
pub(crate) struct Library {
    build: String,
    shared: bool,
    selected: String,
    selected_label: String,
    unavailable: bool,
    slots: Vec<Slot>,
    ignored: usize,
    #[serde(skip)]
    pin_digest: Option<String>,
    stories: Vec<Story>,
    capacity: usize,
    used: usize,
}

#[derive(Serialize)]
struct Slot {
    id: String,
    number: u32,
    auto: bool,
    title: String,
    modified: u64,
    story: String,
    #[serde(skip)] path: PathBuf,
    #[serde(skip)] parent: PathBuf,
}
impl Slot {
    // Metadata IDs keep ordinary browsing cheap. Only the explicitly pinned
    // save needs a content digest. Hash its current version or legacy files.
    fn payload_digest(&self) -> Result<String> {
        let version = save_import::story_version(&self.path)?;
        let source = version.as_ref().map_or(&self.path, |(path, _, _)| path);
        let (size, digest, _) = shared_saves::inspect_copy(source)?;
        ensure!(size > 0 && size <= LIMIT, "Invalid or oversized save");
        Ok(digest)
    }

    fn label(&self) -> String {
        let name = if self.auto { "Autosave".to_owned() } else { format!("Manual {:02}",self.number+1) };
        if self.title.is_empty() { name } else { format!("{name} · {}",self.title) }
    }
}
#[derive(Serialize,serde::Deserialize)]
struct Story {
    id: String,
    label: String,
    created: u64,
}

struct Scope<'a> {
    base: &'a Path,
    build: &'a str,
    shared: bool,
    folder: PathBuf,
    primary: PathBuf,
    preference: PathBuf,
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs()
}

fn regular(path: &Path, limit: u64) -> Result<Vec<u8>> {
    use std::io::Read;
    let file = trainer::read_file(path,limit)?;
    let size = file.metadata()?.len();
    let mut b = Vec::new();
    file.take(limit+1).read_to_end(&mut b)?;
    ensure!(b.len() as u64 == size,"Save library file changed");
    Ok(b)
}

// Read only the bounded display fields from the familiar v6 story header.
// Unknown versions keep their container timestamp and neutral slot label.
fn metadata(header: &[u8], size: u64) -> Option<(String,u64)> {
    if header.len()!=296 || header[..4]!=6u32.to_le_bytes()
        || u64::from(u32::from_le_bytes(header[4..8].try_into().ok()?))!=size {return None;}
    let when = u64::from_le_bytes(header[16..24].try_into().ok()?);
    if !(946684800..=4102444800).contains(&when) {return None;}
    let name = header[36..].chunks_exact(2).map(|b|u16::from_le_bytes([b[0],b[1]]))
        .take_while(|&x|x!=0).take(96).collect::<Vec<_>>();
    let title = String::from_utf16(&name).ok()?;
    let title = title.trim();
    if title.chars().any(|x| x.is_control() || matches!(x,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')) {return None;}
    Some((title.to_owned(),when))
}

fn directories(path: &Path) -> Result<Vec<fs::DirEntry>> {
    ensure!(plain_dir(path),"Expected a local save folder");
    let mut entries = Vec::new();
    for f in fs::read_dir(path)? {
        let item = f?;
        if plain_dir(&item.path()) {
            ensure!(entries.len()<256,"Unexpected number of save folders");
            entries.push(item);
        }
    }
    Ok(entries)
}

fn scan(root: &Path, story: &str, slots: &mut Vec<Slot>) -> Result<usize> {
    if !root.try_exists()? { return Ok(0) }
    let mut ignored = 0;
    for profile in directories(root)? {
        for game in directories(&profile.path())? {
            let compatible = profile.file_name().eq_ignore_ascii_case(std::ffi::OsStr::new(ACCOUNT))
                && game.file_name().eq_ignore_ascii_case(std::ffi::OsStr::new(SERVICE));
            let parent = game.path().strip_prefix(root)?.to_owned();
            for entry in directories(&game.path())? {
                let name=entry.file_name();
                let Some(prefix)=name.to_str().and_then(|s|s.split('~').next()) else {continue};
                let Some(digits)=prefix.strip_prefix("SARC") else {continue};
                if digits.len()!=4 || !digits.bytes().all(|c|c.is_ascii_digit()){continue}
                let number:u32=digits.parse()?;
                let Some(mut modified)=story_date(&entry) else {continue};
                if !compatible { ignored += 1; continue; }
                let path=entry.path();
                let mut title=String::new();
                let mut hash=Sha256::new();
                hash.update(story.as_bytes());
                hash.update([0]);
                hash.update(path.strip_prefix(root)?.as_os_str().as_encoded_bytes());
                if let Some((active,container_name,blobs))=save_import::story_version(&path)? {
                    if container_name!=prefix {continue}
                    hash.update(active.file_name().unwrap().as_encoded_bytes());
                    if let (Some(idx),Some(data))=(
                        blobs.iter().position(|s|s=="Save Game Header"),
                        blobs.iter().position(|s|s=="Save Game Data")) {
                        if let Ok(b)=regular(&active.join(idx.to_string()),296) {
                            hash.update(&b);
                            if let Some(v)=metadata(&b,fs::metadata(active.join(data.to_string()))?.len()) {
                                (title,modified)=v;
                            }
                        }
                    }
                }
                hash.update(modified.to_le_bytes());
                let id=format!("slot-{:x}",hash.finalize());
                ensure!(slots.len()<2048,"Unexpected number of story slots");
                slots.push(Slot{id,number,auto:number==15,title,modified,story:story.to_owned(),path,parent:parent.clone()});
            }
        }
    }
    Ok(ignored)
}

// Use exactly the same provider, commit fallback and timestamps as the Saves tab.
// This path never opens a library for writing or seeds a shared profile.
pub(crate) fn source_summary(root: &Path) -> Result<(usize, u64)> {
    let mut slots = Vec::new();
    scan(root, "", &mut slots)?;
    Ok((slots.len(), slots.iter().map(|s| s.modified).max().unwrap_or(0)))
}

fn story_id(s:&str)->bool {
    s.strip_prefix("story-").is_some_and(|v|v.len()==12 && v.bytes().all(|c| c.is_ascii_alphanumeric()))
}

impl<'a> Scope<'a> {
    fn new(base:&'a Path,build:&'a str)->Result<Self> {
        ensure!(matches!(build,"fork"|"vodka"|"larp"),"Unknown build");
        let shared=shared_saves::enabled(base)?;
        let key=if shared {"shared"} else {build};
        let primary=if shared {shared_saves::data_dir(base)} else {base.join("profiles").join(build).join("data")};
        let folder=base.join(format!("stories-{key}"));
        if folder.try_exists()? {trainer::checked_dir(base,&folder)?;}
        Ok(Self{base,build,shared,folder,primary,preference:base.join(format!("startup-{key}.txt"))})
    }

    // A damaged preference must never silently select Latest or lock the
    // user out of the picker. Refuse redirected files and real I/O errors.
    fn selected(&self)->Result<(String,Option<String>)> {
        let invalid = || ("unavailable".to_owned(),None);
        match fs::symlink_metadata(&self.preference) {
            Err(e) if e.kind()==std::io::ErrorKind::NotFound => return Ok(("latest".to_owned(),None)),
            Err(e) => return Err(e.into()),
            Ok(_) => {}
        }
        if trainer::regular(&self.preference)?.len()>160 {return Ok(invalid());}
        let b=regular(&self.preference,160)?;
        let Ok(text)=std::str::from_utf8(&b) else {return Ok(invalid());};
        let text=text.trim();
        if text=="latest" || story_id(text) { return Ok((text.to_owned(),None)) }
        let Some((id,digest))=text.split_once('\n') else {return Ok(invalid());};
        if id.len()!=69 || !id.starts_with("slot-")
            || !id.as_bytes()[5..].iter().all(u8::is_ascii_hexdigit)
            || digest.len()!=64 || !digest.as_bytes().iter().all(u8::is_ascii_hexdigit) {
            return Ok(invalid());
        }
        Ok((id.to_owned(),Some(digest.to_owned())))
    }

    fn library(&self)->Result<Library> {
        let (selected,pin_digest)=self.selected()?;
        let mut ignored=0;
        let mut stories=Vec::new();
        let mut slots=Vec::new();
        let main=self.primary.join(TITLE).join("saves");
        if main.try_exists()? {
            trainer::checked_dir(self.base,&main)?;
            ignored+=scan(&main,"",&mut slots)?;
        }
        let mut used=0;
        if self.folder.try_exists()? {
            for d in directories(&self.folder)? {
                let id=d.file_name().to_string_lossy().into_owned();
                if !story_id(&id) {continue}
                used+=1;
                let Ok(bytes)=regular(&d.path().join(MARKER),2048) else {continue};
                let Ok(story)=serde_json::from_slice::<Story>(&bytes) else {continue};
                if story.id!=id || story.label.len()>640 {continue}
                let saves=d.path().join("data").join(TITLE).join("saves");
                if trainer::checked_dir(self.base,&saves).is_err() {continue}
                ignored+=scan(&saves,&id,&mut slots)?;
                stories.push(story);
            }
        }
        stories.sort_by_key(|s|std::cmp::Reverse(s.created));
        slots.sort_by_key(|s|(std::cmp::Reverse(s.modified),s.number));
        let found=match selected.as_str() {
            "latest"=>Some("Latest".to_owned()),
            id=>stories.iter().find(|s|s.id==id).map(|s|s.label.clone())
                .or_else(||slots.iter().find(|s|s.id==id)
                      .filter(|s| pin_digest.as_ref().is_some_and(|expected|
                          s.payload_digest().is_ok_and(|actual| &actual==expected)))
                      .map(Slot::label)),
        };
        let unavailable=found.is_none() || (used>=CAPACITY && selected.starts_with("slot-"));
        Ok(Library{build:self.build.to_owned(),shared:self.shared,selected,
            selected_label:found.unwrap_or_else(||"Missing save".into()),slots,stories,
            unavailable,capacity:CAPACITY,used,ignored,pin_digest})
    }

    fn create(&self,lib:&Library,slot:Option<&Slot>,from:Option<&Path>)->Result<Story> {
        ensure!(lib.used<CAPACITY,FULL);
        if !self.folder.try_exists()? {fs::create_dir(&self.folder)?;}
        trainer::checked_dir(self.base,&self.folder)?;
        let stage=tempfile::Builder::new().prefix(".opening-").rand_bytes(12).tempdir_in(&self.folder)?;
        let suffix=stage.path().file_name().and_then(|s|s.to_str()).and_then(|s|s.strip_prefix(".opening-")).context("Staging story")?;
        let id=format!("story-{suffix}");
        ensure!(story_id(&id),"Invalid story name");
        let label=slot.map_or_else(||"New prologue".to_owned(),Slot::label);
        let story=Story{id,label,created:now()};
        let data=stage.path().join("data");
        let saves=data.join(TITLE).join("saves");
        fs::create_dir_all(&saves)?;
        let ini=settings::path(from.unwrap_or(&self.primary));
        if ini.try_exists()? {
            trainer::checked_dir(self.base,ini.parent().context("Missing settings folder")?)?;
            fs::write(settings::path(&data),regular(&ini,2<<20)?)?;
        }
        if let Some(slot)=slot {
            let parent=slot.path.parent().context(MISSING)?;
            trainer::checked_dir(self.base,&slot.path)?;
            let target=saves.join(&slot.parent);
            fs::create_dir_all(&target)?;
            let mut bytes=0u64;
            for d in directories(parent)? {
                let name=d.file_name();
                let logical=name.to_str().and_then(|s|s.split('~').next());
                if d.path()!=slot.path && !matches!(logical,Some("Player"|"SettingsProfileSettings")) {continue}
                let dest=target.join(&name);
                let (size,hash,_) = shared_saves::inspect_copy(&d.path())?;
                bytes=bytes.saturating_add(size);
                ensure!(bytes<=LIMIT,"Story exceeds the safe copy limit");
                ensure!(copy_tree(&d.path(),&dest)?>0, "Empty save container");
                let (new_size,new_hash,_)=shared_saves::inspect_copy(&dest)?;
                ensure!(new_size==size && new_hash==hash,"Save changed while copying. Please retry.");
            }
            save_import::validate_staged_saves(&saves)?;
            let mut check=Vec::new();
            scan(&saves,&slot.story,&mut check)?;
            ensure!(check.len()==1 && check[0].id==slot.id,MISSING);
            let copied=check[0].payload_digest()?;
            ensure!(lib.pin_digest.as_ref()==Some(&copied),MISSING);
        }
        settings::atomic_write(&stage.path().join(MARKER),&serde_json::to_vec(&story)?)?;
        let destination=self.folder.join(&story.id);
        ensure!(!destination.try_exists()?,"Story folder already exists");
        fs::rename(stage.path(),destination).context("Could not commit the new story. Your original is unchanged.")?;
        Ok(story)
    }

    fn choose(&self,id:&str)->Result<Library> {
        let mut selected=id.to_owned();
        if id!="latest" {
            let lib=self.library()?;
            if id=="prologue" {
                selected=self.create(&lib,None,None)?.id;
            } else if id.starts_with("slot-") {
                ensure!(lib.used<CAPACITY,FULL);
                let slot=lib.slots.iter().find(|s|s.id==id).context(MISSING)?;
                selected=format!("{id}\n{}",slot.payload_digest()?);
            } else {
                ensure!(lib.stories.iter().any(|s|s.id==id),MISSING);
            }
        }
        settings::atomic_write(&self.preference,selected.as_bytes())?;
        self.library()
    }

    fn play(&self)->Result<PathBuf>{
        let (id,_) = self.selected()?;
        if id=="latest" {return shared_saves::prepare(self.base,self.build)}
        let lib=self.library()?;
        ensure!(lib.selected==id,MISSING);
        let pinned=id.starts_with("slot-");
        if pinned {ensure!(lib.used<CAPACITY,FULL);}
        ensure!(!lib.unavailable,MISSING);
        // A non-main launch must never rotate main-session recovery points.
        let normal=shared_saves::prepare_without_snapshot(self.base,self.build)?;
        let story=if pinned {
            let slot=lib.slots.iter().find(|s|s.id==id).context(MISSING)?;
            self.create(&lib,Some(slot),Some(&normal))?.id
        } else {
            lib.stories.iter().find(|s|s.id==id).context(MISSING)?.id.clone()
        };
        let story_root=self.folder.join(story);
        let data=story_root.join("data");
        let saves=data.join(TITLE).join("saves");
        trainer::checked_dir(self.base,&saves)?;
        let (bytes,_,_)=shared_saves::inspect_copy(&saves)?;
        save_import::validate_staged_saves(&saves)?;
        if !pinned && bytes>0 {
            shared_saves::backup_story(&story_root,self.build)?;
        }
        Ok(data)
    }
}

pub(crate) fn prepare(base:&Path,build:&str)->Result<PathBuf> {
    Scope::new(base,build)?.play()
}

fn run<T>(state:&Launcher,action:impl FnOnce(&Scope)->Result<T>,edit:bool)->Reply<T> {
    let _operation=state.operations.try_lock().map_err(|_|"Another operation is in progress".to_owned())?;
    let _io=crate::settings_write(&state.settings_io)?;
    reply((||{
        if edit {
            ensure!(!state.runner.busy() && crate::astral_session::external_game().is_none(),"Close the game before changing its start.");
        }
        let build=astral::identify(&state.base,&Config::load(&state.base)?)?;
        action(&Scope::new(&state.base,&build)?)
    })())
}

#[tauri::command]
pub(crate) async fn save_library(state:tauri::State<'_,Launcher>)->Reply<Library> {
    let state=state.inner().clone();
    tauri::async_runtime::spawn_blocking(move||run(&state,|s|s.library(),false)).await.map_err(|e|e.to_string())?
}
#[tauri::command]
pub(crate) async fn select_startup_save(state:tauri::State<'_,Launcher>,id:String)->Reply<Library> {
    let state=state.inner().clone();
    tauri::async_runtime::spawn_blocking(move||run(&state,|s|s.choose(&id),true)).await.map_err(|e|e.to_string())?
}
#[tauri::command]
pub(crate) fn open_story_folder(state:tauri::State<'_,Launcher>,id:String)->Reply<()> {
    run(&state,|s|{
        ensure!(s.library()?.stories.iter().any(|v|v.id==id),MISSING);
        let path=s.folder.join(id);
        trainer::checked_dir(s.base,&path)?;
        crate::open_directory(&path)
    },false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use save_import::save_layout;

    fn seed(data:&Path,number:u32,title:&str,stamp:u64)->PathBuf{
        let name=format!("SARC{number:04}");
        let container=save_layout::container_dir(&data.join(TITLE).join("saves").join(ACCOUNT).join(SERVICE),&name);
        let version=container.join("v1");
        fs::create_dir_all(&version).unwrap();
        fs::write(version.join("manifest"),save_layout::manifest(&name,&name,&["Save Game Data","Save Game Header"])).unwrap();
        fs::write(version.join("blobs"),2u32.to_le_bytes()).unwrap();
        fs::write(version.join("0"),b"test").unwrap();
        let mut bytes=[0u8;296];
        bytes[..4].copy_from_slice(&6u32.to_le_bytes());
        bytes[4..8].copy_from_slice(&4u32.to_le_bytes());
        bytes[16..24].copy_from_slice(&stamp.to_le_bytes());
        let text=title.encode_utf16().flat_map(u16::to_le_bytes).collect::<Vec<_>>();
        bytes[36..36+text.len()].copy_from_slice(&text);
        fs::write(version.join("1"),bytes).unwrap();
        version
    }

    #[test]
    fn pinning_keeps_both_the_original_and_each_new_story() -> Result<()> {
        let d=tempfile::tempdir()?;
        let base=d.path();
        shared_saves::set_enabled(base,false)?;
        let s=Scope::new(base,"fork")?;
        let a=seed(&s.primary,0,"First slot",1700000000);
        fs::write(settings::path(&s.primary), b"")?;
        seed(&s.primary,1,"Second slot",1700000001);
        seed(&s.primary,15,"Automatic",1700000002);
        let initial=shared_saves::inspect_copy(&s.primary)?.1;
        let lib=s.library()?;
        assert_eq!(lib.selected,"latest");
        assert_eq!(lib.slots.len(),3);
        assert_eq!(lib.slots[0].title,"Automatic");
        assert!(lib.slots[0].auto);
        assert_eq!(s.play()?,s.primary);
        let id=&lib.slots[2].id;
        assert!(s.choose("../../bad").is_err());
        assert!(s.choose("slot-fake").is_err());
        assert_eq!(&s.choose(id)?.selected,id);
        assert_eq!(Scope::new(base,"vodka")?.selected()?.0,"latest");
        let first=Scope::new(base,"fork")?.play()?;
        assert_eq!(save_import::story_slots(&first.join(TITLE).join("saves")).0,1);
        let local=first.join(a.strip_prefix(&s.primary)?);
        assert_eq!(fs::read(local.join("0"))?,b"test");
        fs::write(local.join("0"),b"edit")?;
        seed(&first,15,"Story progress",1700000005);
        let second=s.play()?;
        assert_ne!(first,second);
        assert_eq!(fs::read(second.join(a.strip_prefix(&s.primary)?).join("0"))?,b"test");
        assert_eq!(fs::read(local.join("0"))?,b"edit");
        let lib=s.library()?;
        assert_eq!(lib.stories.len(),2);
        let progress=lib.slots.iter().find(|v|v.title=="Story progress").unwrap();
        s.choose(&progress.story)?;
        assert_eq!(s.play()?,first);
        let fresh=s.choose("prologue")?;
        assert_eq!(fresh.used,3);
        let empty=s.play()?;
        assert_eq!(fs::read_dir(empty.join(TITLE).join("saves"))?.count(),0);
        seed(&empty,0,"New story",1700000008);
        assert_eq!(s.play()?,empty);
        assert_eq!(s.choose("latest")?.selected,"latest");
        assert_eq!(shared_saves::inspect_copy(&s.primary)?.1,initial);
        Ok(())
    }

    #[test]
    fn pinned_selection_cannot_fall_back_or_escape_to_an_unrelated_directory() -> Result<()> {
        let d=tempfile::tempdir()?;
        shared_saves::set_enabled(d.path(),false)?;
        let s=Scope::new(d.path(),"fork")?;
        let v=seed(&s.primary,1,"Original",1700000000);
        let id=s.library()?.slots[0].id.clone();
        s.choose(&id)?;
        fs::remove_file(v.join("0"))?;
        assert!(s.library()?.unavailable);
        assert!(s.play().is_err());
        for bad in ["..",r"story-..\..\outside","slot-corrupt","prologue"]{
            fs::write(&s.preference,bad)?;
            assert!(s.play().is_err());
        }
        s.choose("latest")?;
        assert_eq!(s.play()?,s.primary);
        assert!(!s.folder.exists());
        Ok(())
    }

    #[test]
    fn malformed_preferences_require_reselection_and_allow_recovery() -> Result<()> {
        let d=tempfile::tempdir()?;
        shared_saves::set_enabled(d.path(),false)?;
        let s=Scope::new(d.path(),"fork")?;
        seed(&s.primary,0,"Original",1700000000);
        for bad in [vec![],vec![0xff],vec![b'x';193],b"slot-short".to_vec()] {
            fs::write(&s.preference,&bad)?;
            assert!(s.library()?.unavailable);
            assert!(s.play().is_err());
            assert_eq!(fs::read(&s.preference)?,bad);
            assert_eq!(s.choose("latest")?.selected,"latest");
            assert_eq!(s.play()?,s.primary);
        }
        Ok(())
    }

    #[test]
    fn changed_payload_is_detected_even_with_identical_header_and_version() -> Result<()> {
        let d=tempfile::tempdir()?;
        shared_saves::set_enabled(d.path(),false)?;
        let s=Scope::new(d.path(),"fork")?;
        let v=seed(&s.primary,4,"Manual",1700000000);
        let id=s.library()?.slots[0].id.clone();
        let before=s.choose(&id)?;
        fs::write(v.join("0"),b"edit")?;
        let after=s.library()?;
        assert_eq!(before.selected,after.slots[0].id);
        assert!(after.unavailable);
        assert!(s.play().is_err());
        // Simulate a replacement between the initial check and the copy.
        assert!(s.create(&before,Some(&before.slots[0]),Some(&s.primary)).is_err());
        assert_eq!(s.library()?.used,0);
        assert!(!s.choose(&id)?.unavailable);
        assert!(s.play()?.is_dir());
        Ok(())
    }

    #[test]
    fn foreign_providers_cannot_be_mistaken_for_active_slots() -> Result<()> {
        let d=tempfile::tempdir()?;
        shared_saves::set_enabled(d.path(),false)?;
        let s=Scope::new(d.path(),"fork")?;
        let first=seed(&s.primary,1,"One",1700000000);
        let saves=s.primary.join(TITLE).join("saves");
        let user=saves.join(ACCOUNT);
        let container=first.parent().unwrap();
        let name=container.file_name().unwrap();
        for root in [saves.join("another-user").join(SERVICE), user.join("unrelated")] {
            fs::create_dir_all(&root)?;
            copy_tree(container,&root.join(name))?;
        }
        let lib=s.library()?;
        assert_eq!((lib.slots.len(),lib.ignored),(1,2));
        let id=&lib.slots[0].id;
        s.choose(id)?;
        fs::rename(user.join(SERVICE),user.join("moved"))?;
        assert!(s.library()?.unavailable);
        assert!(s.play().is_err());
        assert!(!s.folder.exists());
        fs::rename(user.join("moved"),user.join(SERVICE.to_ascii_uppercase()))?;
        assert_eq!(s.library()?.slots.len(),1);
        Ok(())
    }

    #[test]
    fn shared_stories_cross_builds_and_never_rotate_main_backups() -> Result<()> {
        let d=tempfile::tempdir()?;
        let base=d.path();
        for id in ["fork","vodka","larp"] {
            let data=base.join("profiles").join(id).join("data");
            fs::create_dir_all(data.join(TITLE))?;
            fs::write(settings::path(&data),b"")?;
        }
        seed(&base.join("profiles/vodka/data"),3,"Shared",1700000000);
        shared_saves::initialize(base)?;
        let s=Scope::new(base,"fork")?;
        let snapshots=base.join("shared-play/backups");
        let id=s.library()?.slots[0].id.clone();
        s.choose(&id)?;
        let before=shared_saves::inspect_copy(&snapshots)?.1;
        let original=shared_saves::inspect_copy(&s.primary)?.1;
        let first=prepare(base,"vodka")?;
        assert_ne!(first,prepare(base,"larp")?);
        let prologue=s.choose("prologue")?;
        let fresh=prepare(base,"larp")?;
        assert!(fs::read_dir(fresh.join(TITLE).join("saves"))?.next().is_none());
        seed(&fresh,15,"Continue",1700000001);
        assert_eq!(prepare(base,"vodka")?,fresh);
        assert_eq!(shared_saves::inspect_copy(&snapshots)?.1,before);
        assert_eq!(shared_saves::inspect_copy(&s.primary)?.1,original);
        shared_saves::set_enabled(base,false)?;
        assert_eq!(Scope::new(base,"fork")?.library()?.selected,"latest");
        shared_saves::set_enabled(base,true)?;
        assert_eq!(Scope::new(base,"vodka")?.library()?.selected,prologue.selected);
        s.choose("latest")?;
        assert_eq!(prepare(base,"fork")?,base.join("shared-play/fork/data"));
        assert_ne!(shared_saves::inspect_copy(&snapshots)?.1,before);
        Ok(())
    }

    #[test]
    fn story_cap_preserves_every_existing_folder_and_latest() -> Result<()> {
        let d=tempfile::tempdir()?;
        shared_saves::set_enabled(d.path(),false)?;
        let s=Scope::new(d.path(),"fork")?;
        seed(&s.primary,1,"Future",1700000000);
        s.choose(&s.library()?.slots[0].id)?;
        for i in 0..CAPACITY {fs::create_dir_all(s.folder.join(format!("story-{i:012}")))?;}
        assert!(s.library()?.unavailable);
        assert!(s.choose("prologue").is_err());
        assert!(s.play().is_err());
        assert_eq!(fs::read_dir(&s.folder)?.count(),CAPACITY);
        assert_eq!(s.choose("latest")?.selected,"latest");
        Ok(())
    }
}
