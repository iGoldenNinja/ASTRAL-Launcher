//! Private benchmark only. A runner must stage a fresh, independent fixture.
//! This code never opens a live story or a shared-save junction. It will not
//! remove, truncate, merge or reuse a prior run. See docs/benchmark-route.md.
use std::ffi::{OsStr, OsString};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::windows::ffi::OsStringExt;
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::os::windows::io::AsRawHandle;
use std::path::{Component, Path, PathBuf};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU8, Ordering};
use crate::modules::{xgamesave, xuser};
use windows_sys::Win32::Foundation::{CloseHandle, ERROR_NO_MORE_FILES, INVALID_HANDLE_VALUE};
use windows_sys::Win32::Storage::FileSystem::{
    BY_HANDLE_FILE_INFORMATION, FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_OPEN_REPARSE_POINT,
    FILE_SHARE_READ, GetFileInformationByHandle,
};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows_sys::Win32::System::Threading::{
    OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};

const TITLE: u32 = 0x7952987A;
const MARKER: &[u8] = b"ASTRAL disposable flight v1\n";
// Independently checked against the pinned trainer/files.json on the private runner.
const HOST: &str = "6f8cfedcc6344bc2d3bf0adf13057d82af07523f1b0241506ecbf3083b573831";
const TRAINER: &str = "b3d35d27eb4996236d80eb0ad3ad2f947d7f545d56c31a91c8caa40687a0136c";
const INI: &str = "81a552b99fc215831b52ebe99019a2923d290671d8de7ad1723fdc64fa24b437";
const APP: &str = "31e25af101fccffe8719d0cfe37b0ebb65ee782c98ee067b26862f04e8311be1";
struct Plan {
    home: PathBuf,
    plugin: PathBuf,
    id: String,
    story: StoryRead,
    _lease: File,
    _pinned: Vec<File>,
}
static PLAN: OnceLock<Plan> = OnceLock::new();
pub fn save() -> Option<&'static str> { PLAN.get().map(|v|v.id.as_str()) }
pub(crate) fn plugin() -> Option<&'static Path> { PLAN.get().map(|v|v.plugin.as_path()) }

#[derive(Debug, PartialEq, Eq)]
struct ExpectedStory {
    name: String,
    payload: blake3::Hash,
}

struct StoryRead {
    expected: ExpectedStory,
    evidence: AtomicU8,
}

impl StoryRead {
    const MATCH: u8 = 1;
    const MISMATCH: u8 = 2;

    fn new(expected: ExpectedStory) -> Self {
        Self { expected, evidence: AtomicU8::new(0) }
    }

    fn observe(&self, name: &str, blobs: &[(String, Vec<u8>)]) {
        if !name.starts_with("SARC") { return; }
        for (blob, bytes) in blobs {
            if blob != "Save Game Data" { continue; }
            let verified = name == self.expected.name && !bytes.is_empty()
                && blake3::hash(bytes) == self.expected.payload;
            // A different slot or payload invalidates this whole process, even on a later match.
            self.evidence.fetch_or(if verified { Self::MATCH } else { Self::MISMATCH }, Ordering::Release);
        }
    }

    fn confirmed(&self) -> bool {
        self.evidence.load(Ordering::Acquire) == Self::MATCH
    }
}

pub(crate) fn note_read(name: &str, blobs: &[(String, Vec<u8>)]) {
    if let Some(plan) = PLAN.get() {
        plan.story.observe(name, blobs);
    }
}

/// Confirms a read of the staged payload by XGameSave. The route must also check world readiness.
pub fn story_read() -> bool {
    PLAN.get().is_some_and(|plan| plan.story.confirmed())
}

fn check(cond:bool, msg:&str) -> io::Result<()> {
    if cond { Ok(()) } else { Err(io::Error::other(format!("bench route: {msg}"))) }
}
fn mode(request:Option<&OsStr>,root:Option<&OsStr>) -> io::Result<bool> {
    if request.is_none() && root.is_none(){return Ok(false)}
    check(request==Some(OsStr::new("downtown")) && root.is_some_and(|s| !s.is_empty()),
        "expected the exact private downtown request and its workspace")?;
    Ok(true)
}
fn clean(path:&Path) -> io::Result<()> {
    check(path.is_absolute() && path.components().all(|c|matches!(c,Component::Prefix(_)|Component::RootDir|Component::Normal(_))),"relative path")?;
    for dir in path.ancestors() {
        let m=fs::symlink_metadata(dir)?;
        check(m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT==0,"linked path refused")?;
    }
    Ok(())
}
fn regular(path:&Path,share:u32) -> io::Result<File> {
    clean(path)?;
    let file=OpenOptions::new().read(true).share_mode(share).custom_flags(FILE_FLAG_OPEN_REPARSE_POINT).open(path)?;
    // SAFETY: the File owns this open handle and info holds a whole output record.
    let mut info:BY_HANDLE_FILE_INFORMATION=unsafe{std::mem::zeroed()};
    if unsafe{GetFileInformationByHandle(file.as_raw_handle(),&mut info)}==0 {
        return Err(io::Error::last_os_error());
    }
    check(file.metadata()?.is_file() && info.nNumberOfLinks==1 && info.dwFileAttributes&FILE_ATTRIBUTE_REPARSE_POINT==0,"unsafe file")?;
    Ok(file)
}
fn checked_file(path:&Path,want:&str) -> io::Result<File> {
    let mut file=regular(path,FILE_SHARE_READ)?;
    let mut h=blake3::Hasher::new();
    h.update_reader(&mut file)?;
    check(h.finalize().to_hex().as_str()==want,"unexpected binary or configuration")?;
    Ok(file)
}
fn lease(path:&Path) -> io::Result<File> {
    let mut file=regular(path,0)?;
    let mut bytes=Vec::new();
    Read::by_ref(&mut file).take(128).read_to_end(&mut bytes)?;
    check(bytes==MARKER,"invalid private directory marker")?;
    Ok(file)
}

fn is_launcher(pid:u32)->io::Result<bool>{
    // SAFETY: query the image name only, never send input or control to the process.
    let proc=unsafe{OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION,0,pid)};
    if proc.is_null(){return Err(io::Error::last_os_error())}
    let mut buf=vec![0u16;32768];
    let mut n=buf.len() as u32;
    let ok=unsafe{QueryFullProcessImageNameW(proc,0,buf.as_mut_ptr(),&mut n)};
    unsafe{CloseHandle(proc)};
    if ok==0{return Ok(false)}
    let path=PathBuf::from(OsString::from_wide(&buf[..n as usize]));
    Ok(path.ends_with(r"app\ASTRAL.exe") && checked_file(&path,APP).is_ok())
}
fn alone() -> io::Result<()> {
    // SAFETY: read-only process enumeration. The snapshot is closed on every return.
    let snap=unsafe{CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS,0)};
    if snap==INVALID_HANDLE_VALUE{return Err(io::Error::last_os_error())}
    let result=(||{
        let mut p:PROCESSENTRY32W=unsafe{std::mem::zeroed()};
        p.dwSize=size_of::<PROCESSENTRY32W>() as u32;
        let mut more=unsafe{Process32FirstW(snap,&mut p)};
        if more==0{return Err(io::Error::last_os_error())}
        while more!=0 {
            let id=p.th32ProcessID;
            let n=p.szExeFile.iter().position(|c| *c==0).unwrap_or(p.szExeFile.len());
            let name=String::from_utf16_lossy(&p.szExeFile[..n]).to_ascii_lowercase();
            if id!=std::process::id() && matches!(name.as_str(),"astral.exe"|"larp.exe"|"vodka.exe"|"game_scarlett_master.exe"|"astral-lab.exe") {
                check(name=="astral.exe" && is_launcher(id)?,"another game is active")?;
            }
            more=unsafe{Process32NextW(snap,&mut p)};
        }
        let err=io::Error::last_os_error();
        if err.raw_os_error()==Some(ERROR_NO_MORE_FILES as i32){Ok(())}else{Err(err)}
    })();
    unsafe{CloseHandle(snap)};
    result
}

fn entries(dir:&Path)->io::Result<Vec<PathBuf>> {
    clean(dir)?;
    let mut v=fs::read_dir(dir)?.map(|e|e.map(|x|x.path())).collect::<io::Result<Vec<_>>>()?;
    v.sort();
    Ok(v)
}
fn check_save(dir:&Path)->io::Result<ExpectedStory> {
    let one=|p:&Path|->io::Result<PathBuf>{
        let children=entries(p)?;
        check(children.len()==1 && children[0].is_dir(),"ambiguous profile or version")?;
        Ok(children[0].clone())
    };
    let account = one(&dir.join("saves"))?;
    let xuid = format!("{:016X}", xuser::XUID);
    check(account.file_name() == Some(OsStr::new(&xuid)), "wrong save account")?;
    let game=one(&account)?;
    check(game.file_name().and_then(OsStr::to_str).is_some_and(|s|s.eq_ignore_ascii_case("00000000-0000-0000-0000-00007952987a")),"wrong save title")?;
    let containers=entries(&game)?;
    let mut flags=0;
    let mut story = None;
    for c in containers {
        let name=c.file_name().and_then(OsStr::to_str).and_then(|s|s.split_once('~')).map(|p|p.0).unwrap_or("");
        let bit=match name {
            "Player"=>1, "SettingsProfileSettings"=>2,
            s if s.len()==8 && s.starts_with("SARC") && s[4..].bytes().all(|d|d.is_ascii_digit())=>4,
            _=>0,
        };
        check(bit!=0 && flags&bit==0,"expected one complete story and its companions")?;
        flags|=bit;
        let version=one(&c)?;
        let files=entries(&version)?;
        check(files.len()==4,"incomplete or extra blobs")?;
        for leaf in ["manifest","blobs","0","1"] {
            let file = regular(&version.join(leaf), FILE_SHARE_READ)?;
            let len = file.metadata()?.len();
            check(len > 0, "empty story file")?;
            if leaf == "manifest" { check(len <= 65536, "oversized save manifest")?; }
            if leaf == "blobs" { check(len == 4, "unexpected blob count record")?; }
        }
        let blobs = xgamesave::benchmark_blobs(&version, name)?;
        if bit == 4 {
            check(blobs.iter().any(|b| b == "Save Game Header"), "missing story header")?;
            let data = blobs.iter().position(|b| b == "Save Game Data")
                .ok_or_else(|| io::Error::other("missing story payload"))?;
            let mut file = regular(&version.join(data.to_string()), FILE_SHARE_READ)?;
            let mut h = blake3::Hasher::new();
            h.update_reader(&mut file)?;
            story = Some(ExpectedStory { name: name.to_owned(), payload: h.finalize() });
        }
    }
    check(flags==7 && dir.join("settings.ini").is_file() && dir.join("storage").is_dir(),"missing story, settings or storage")?;
    story.ok_or_else(|| io::Error::other("missing story"))
}

fn walk(root:&Path, rel:&Path, dest:Option<&Path>, h:&mut blake3::Hasher, totals:&mut (usize,u64))->io::Result<()>{
    check(rel.components().count()<=12,"fixture depth")?;
    let src=root.join(rel);
    clean(&src)?;
    let key=rel.to_str().ok_or_else(||io::Error::other("invalid fixture name"))?.replace('\\',"/");
    totals.0+=1;
    check(totals.0<=4096,"fixture count")?;
    h.update(&(key.len() as u64).to_le_bytes()).update(key.as_bytes());
    if src.is_dir(){
        h.update(b"d");
        if let Some(d)=dest {fs::create_dir(d.join(rel))?;}
        for path in entries(&src)? {
            let part=path.file_name().ok_or_else(||io::Error::other("bad component"))?;
            if rel.as_os_str().is_empty() { check(matches!(part.to_str(),Some("saves"|"storage"|"settings.ini")),"extra profile entry")?; }
            walk(root,&rel.join(part),dest,h,totals)?;
        }
    }else{
        let mut file=regular(&src,FILE_SHARE_READ)?;
        let n=file.metadata()?.len();
        totals.1=totals.1.saturating_add(n);
        check(totals.1<=512*1024*1024,"fixture byte budget")?;
        let mut buf=Vec::new();
        Read::by_ref(&mut file).take(n+1).read_to_end(&mut buf)?;
        check(buf.len() as u64==n,"fixture changed")?;
        h.update(b"f").update(&n.to_le_bytes()).update(&buf);
        if let Some(d)=dest {
            let mut copy=File::create_new(d.join(rel))?;
            copy.write_all(&buf)?;
            copy.sync_all()?;
        }
    }
    Ok(())
}
fn profile(src:&Path,dst:Option<&Path>) -> io::Result<(String, ExpectedStory)>{
    let mut h=blake3::Hasher::new();
    walk(src,Path::new(""),dst,&mut h,&mut (0,0))?;
    Ok((h.finalize().to_hex().to_string(), check_save(src)?))
}
fn fresh(session:&Path)->io::Result<(String, ExpectedStory)>{
    clean(session)?;
    let src=session.join("fixture");
    let data=session.join("data");
    let dst=data.join("7952987A");
    let id=profile(&src,None)?;
    fs::create_dir(&data)?;
    check(profile(&src,Some(&dst))?==id && profile(&dst,None)?==id && profile(&src,None)?==id,
        "source or destination changed during copy")?;
    Ok(id)
}

// The normal loader checks this second directory even when LARP_MODS_DIR is set.
fn check_runtime_mods(home: &Path) -> io::Result<()> {
    let dir = home.join("runtime/mods");
    match fs::symlink_metadata(&dir) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e),
        Ok(_) => check(entries(&dir)?.is_empty(), "unexpected runtime mods"),
    }
}

fn complete(home:&Path,session:&Path)->io::Result<Vec<File>>{
    check_runtime_mods(home)?;
    for (name,path) in [
        ("LARP_DATA_DIR",session.join("data")),("LARP_CACHE_DIR",home.join("cache")),
        ("LARP_MODS_DIR",session.join("mods")),("LARP_MNK_BINDINGS",session.join("bindings.ini")),
        ("LARP_INPUT_SCRIPT",session.join("input.txt")),("LARP_SHADER_REPLACE",home.join("runtime/shader-replace")),
        ("LOCALAPPDATA",session.join("local")),("APPDATA",session.join("roaming")),("USERPROFILE",session.join("home")),
        ("TEMP",session.join("temp")),("TMP",session.join("temp")),
    ] {
        check(std::env::var_os(name).map(PathBuf::from).as_deref()==Some(path.as_path()),&format!("unsafe {name}"))?;
        if name!="LARP_DATA_DIR"{clean(&path)?}
    }
    check(std::env::var_os("LARP_RELAUNCHED_FROM").is_none(),"relaunch refused")?;
    check(std::env::var("VODKA_NV_INDIRECT_GUARD").as_deref()==Ok("first"),"NVIDIA protection required")?;
    let mods=session.join("mods");
    let mut pinned=Vec::new();
    for (name,digest) in [("ViceHook.dll",HOST),("ViceHook.ini",INI),("Astral.asi",TRAINER)]{
        pinned.push(checked_file(&mods.join(name),digest)?);
    }
    for item in entries(&mods)? {
        check(matches!(item.file_name().and_then(OsStr::to_str),Some("ViceHook.dll"|"ViceHook.ini"|"Astral.asi"|"Astral")),"unexpected mod")?;
    }
    for item in entries(&mods.join("Astral"))? {
        check(matches!(item.file_name().and_then(OsStr::to_str),Some("Day.png"|"Night.png"|"Astral.ico"|"preferences.txt")),"unexpected trainer asset")?;
        regular(&item,FILE_SHARE_READ)?;
    }
    Ok(pinned)
}

pub fn prepare(exe:&Path,execute:bool)->io::Result<()> {
    let route=std::env::var_os("LARP_BENCH_ROUTE");
    let root=std::env::var_os("ASTRAL_BENCH_HOME");
    if !mode(route.as_deref(),root.as_deref())? {return Ok(())}
    check(execute,"requires --execute")?;
    let home=PathBuf::from(root.ok_or_else(||io::Error::other("missing workspace"))?);
    clean(&home)?;
    let current=std::env::current_exe()?;
    clean(&current)?;
    check(current==home.join("runtime/ASTRAL.exe"),"benchmark executable outside workspace")?;
    check(exe.file_name().is_some_and(|n|n.eq_ignore_ascii_case("game_scarlett_master.exe")),"wrong title name")?;
    clean(exe)?;
    let package=exe.parent().ok_or_else(||io::Error::other("missing package"))?;
    check(!home.starts_with(package) && !package.starts_with(&home),"workspace overlaps game files")?;
    let manifest=fs::read_to_string(package.join("MicrosoftGame.config"))?;
    check(crate::runtime::Title::from_manifest(&manifest).id==TITLE,"unsupported manifest")?;
    let session=home.join("session");
    let lease=lease(&home.join("ASTRAL-BENCH-PRIVATE"))?;
    alone()?;
    let mut pinned=complete(&home,&session)?;
    pinned.push(checked_file(exe,"b99f876b74d4a77f03af5f878223b27bd647b5c35a79d5decd9f716504239e93")?);
    let (id, expected)=fresh(&session)?;
    alone()?;
    tracing::info!("bench route: verified disposable copy save={id}");
    let plan=Plan{home,plugin:session.join("mods").join("ViceHook.dll"),id,story:StoryRead::new(expected),_lease:lease,_pinned:pinned};
    PLAN.set(plan).map_err(|_|io::Error::other("benchmark already initialized"))
}
pub fn check_mapped(hash:&str,title:u32,data:&Path,cache:&Path)->io::Result<()> {
    if let Some(plan)=PLAN.get(){
        check(title==TITLE && crate::benchroute::knows_build(hash),"mapped title changed")?;
        check(data==plan.home.join("session/data") && cache==plan.home.join("cache"),"profile changed after trainer load")?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicU64;
    struct Fake(PathBuf);
    impl Fake {
        fn new()->Self{
            static N:AtomicU64=AtomicU64::new(0);
            let root=std::env::temp_dir().join(format!("astral-fake-{}-{}",std::process::id(),N.fetch_add(1,Ordering::Relaxed)));
            fs::create_dir(&root).unwrap();
            let fixture=root.join("fixture");
            fs::create_dir_all(fixture.join("storage")).unwrap();
            fs::write(fixture.join("settings.ini"),b"[test]\n").unwrap();
            let this=Self(root);
            for s in ["Player","SettingsProfileSettings","SARC0003"]{this.make(s)}
            this
        }
        fn part(&self,name:&str)->PathBuf{
            let root = self.0.join("fixture/saves/0009000000000001/00000000-0000-0000-0000-00007952987a");
            xgamesave::fixture_dir(&root, name).join("v24")
        }
        fn make(&self,name:&str){
            let v=self.part(name);
            fs::create_dir_all(&v).unwrap();
            let m = xgamesave::fixture_manifest(name, "", &["Save Game Data", "Save Game Header"]);
            fs::write(v.join("manifest"),m).unwrap();
            fs::write(v.join("blobs"),2u32.to_le_bytes()).unwrap();
            fs::write(v.join("0"),[1]).unwrap();
            fs::write(v.join("1"),[2]).unwrap();
        }
    }
    impl Drop for Fake{fn drop(&mut self){fs::remove_dir_all(&self.0).unwrap()}}
    #[test]
    fn needs_both_keys_and_exact_mode(){
        assert!(!mode(None,None).unwrap());
        let a=Some(OsStr::new("downtown"));
        let b=Some(OsStr::new("private"));
        assert!(mode(a,b).unwrap());
        assert!(mode(a,None).is_err());
        assert!(mode(None,b).is_err());
        assert!(mode(b,a).is_err());
        assert!(mode(a,Some(OsStr::new(""))).is_err());
    }
    #[test]
    fn session_is_single_use_and_does_not_share_files(){
        let t=Fake::new();
        let tag=fresh(&t.0).unwrap();
        let a=t.0.join("fixture");
        let b=t.0.join("data/7952987A");
        assert_eq!(profile(&b,None).unwrap(),tag);
        fs::write(b.join("settings.ini"),b"new").unwrap();
        assert_ne!(profile(&b,None).unwrap(),tag);
        assert!(fresh(&t.0).is_err());
        assert_eq!(fs::read(b.join("settings.ini")).unwrap(),b"new");
        assert_eq!(profile(&a,None).unwrap(),tag);
    }
    #[test]
    fn requires_all_committed_blobs_and_matching_names(){
        let t=Fake::new();
        let part=t.part("SARC0003");
        fs::write(part.join("blobs"),1u32.to_le_bytes()).unwrap();
        assert!(fresh(&t.0).is_err());
        fs::write(part.join("blobs"),2u32.to_le_bytes()).unwrap();
        fs::write(part.join("manifest"),b"\x08\0\0\0SARC0015").unwrap();
        assert!(fresh(&t.0).is_err());
        t.make("SARC0003");
        fs::remove_file(part.join("1")).unwrap();
        assert!(fresh(&t.0).is_err());
        assert!(!t.0.join("data").exists());
    }
    #[test]
    fn refuses_wrong_user_and_noncanonical_container_or_revision() {
        let t = Fake::new();
        let user = t.0.join("fixture/saves/0009000000000001");
        fs::rename(&user, user.with_file_name("0009000000000002")).unwrap();
        assert!(fresh(&t.0).is_err());
        let t = Fake::new();
        let container = t.part("SARC0003").parent().unwrap().to_owned();
        fs::rename(&container, container.with_file_name("SARC0003~test")).unwrap();
        assert!(fresh(&t.0).is_err());
        let t = Fake::new();
        let version = t.part("Player");
        fs::rename(&version, version.with_file_name("v024")).unwrap();
        assert!(fresh(&t.0).is_err());
    }
    #[test]
    fn rejects_torn_duplicate_or_missing_story_fields() {
        let t = Fake::new();
        let path = t.part("SARC0003").join("manifest");
        for fields in [
            vec![],
            vec!["Save Game Data"],
            vec!["Save Game Data", "Save Game Data"],
            vec!["Save Game Header", "unrelated"],
            vec!["Save Game Data", "unrelated"],
        ] {
            fs::write(&path, xgamesave::fixture_manifest("SARC0003", "", &fields)).unwrap();
            assert!(fresh(&t.0).is_err());
        }
        fs::write(&path, b"\x08\0\0\0SARC0003").unwrap();
        assert!(fresh(&t.0).is_err());
        assert!(!t.0.join("data").exists());
    }
    #[test]
    fn only_expected_story_payload_counts_and_mismatch_is_sticky() {
        let t = Fake::new();
        // The provider follows manifest order. The data does not have to be blob zero.
        let reversed = xgamesave::fixture_manifest("SARC0003", "", &["Save Game Header", "Save Game Data"]);
        fs::write(t.part("SARC0003").join("manifest"), reversed).unwrap();
        let (_, expected) = fresh(&t.0).unwrap();
        let proof = StoryRead::new(expected);
        let payload = |n: u8| [("Save Game Data".to_owned(), vec![n])];
        assert!(!proof.confirmed());
        proof.observe("Player", &payload(2));
        proof.observe("SARC0003", &[("Save Game Header".into(), vec![1])]);
        assert!(!proof.confirmed());
        proof.observe("SARC0003", &payload(2));
        assert!(proof.confirmed());
        proof.observe("SARC0003", &payload(1));
        assert!(!proof.confirmed());
        proof.observe("SARC0003", &payload(2));
        assert!(!proof.confirmed());
        let proof = StoryRead::new(proof.expected);
        proof.observe("SARC0015", &payload(2));
        proof.observe("SARC0003", &payload(2));
        assert!(!proof.confirmed());
    }
    #[test]
    fn secondary_mod_directory_must_be_absent_or_empty() {
        let t = Fake::new();
        let other = t.0.join("runtime/mods");
        fs::create_dir(t.0.join("runtime")).unwrap();
        check_runtime_mods(&t.0).unwrap();
        fs::create_dir(&other).unwrap();
        check_runtime_mods(&t.0).unwrap();
        fs::write(other.join("unexpected.asi"), b"fixture").unwrap();
        assert!(check_runtime_mods(&t.0).is_err());
    }
    #[test]
    fn rejects_extra_saves_or_versions(){
        let t=Fake::new();
        t.make("SARC0015");
        assert!(fresh(&t.0).is_err());
        let t=Fake::new();
        fs::create_dir(t.part("Player").with_file_name("v30")).unwrap();
        assert!(fresh(&t.0).is_err());
    }
    #[test]
    fn rejects_hardlinks_and_unexpected_files(){
        let t=Fake::new();
        fs::hard_link(t.part("Player").join("0"),t.0.join("external")).unwrap();
        assert!(fresh(&t.0).is_err());
        let t=Fake::new();
        fs::write(t.0.join("fixture/extra"),[1]).unwrap();
        assert!(fresh(&t.0).is_err());
    }
    #[test]
    fn marker_is_exact_exclusive_and_binary_pins_are_enforced(){
        let t=Fake::new();
        let p=t.0.join("private");
        fs::write(&p,b"wrong").unwrap();
        assert!(lease(&p).is_err());
        fs::write(&p,MARKER).unwrap();
        let lock=lease(&p).unwrap();
        assert!(lease(&p).is_err());
        drop(lock);
        assert!(checked_file(&p,INI).is_err());
        assert!(checked_file(&p,&blake3::hash(MARKER).to_hex()).is_ok());
    }
}
