//! Read-only, bounded discovery of other launchers. Do not run shortcuts,
//! load another launcher's configuration through Config::load (it can write),
//! or recursively search unrelated folders on a user's computer.
use crate::save_import::{TITLE, plain_dir};
use std::{
    collections::{HashSet, VecDeque},
    env, fs, io::Read,
    path::{Component, Path, PathBuf},
};

const PER_FOLDER: usize = 4096;
const PER_ROOT: usize = 256;
const PER_TREE: usize = 32_768;

// An empty USB card reader must not show a modal "insert disk" dialog.
// Restore the previous mode before returning this pooled worker to Tauri.
pub(crate) fn quiet<T>(operation: impl FnOnce() -> T) -> T {
    #[cfg(windows)]
    let _restore = {
        use windows::Win32::System::Diagnostics::Debug::{
            GetThreadErrorMode, SetThreadErrorMode, SEM_FAILCRITICALERRORS, THREAD_ERROR_MODE,
        };
        struct Restore(THREAD_ERROR_MODE);
        impl Drop for Restore {
            fn drop(&mut self) {
                let _ = unsafe { SetThreadErrorMode(self.0, None) };
            }
        }
        let mode = unsafe { GetThreadErrorMode() };
        unsafe { SetThreadErrorMode(THREAD_ERROR_MODE(mode | SEM_FAILCRITICALERRORS.0), None) }
            .ok().map(|_| Restore(THREAD_ERROR_MODE(mode)))
    };
    operation()
}

#[cfg(windows)]
fn local_drives() -> Vec<PathBuf> {
    use windows::{Win32::Storage::FileSystem::{GetDriveTypeW, GetLogicalDrives}, core::PCWSTR};
    // GetLogicalDrives maps bit zero to A:, including removable storage.
    let mask = unsafe { GetLogicalDrives() };
    drive_roots(mask, |letter| {
        let path = [u16::from(letter), 58, 92, 0];
        unsafe { GetDriveTypeW(PCWSTR(path.as_ptr())) }
    })
}

#[cfg(any(windows, test))]
fn drive_roots(mask: u32, kind: impl Fn(u8) -> u32) -> Vec<PathBuf> {
    (b'A'..=b'Z')
        .filter(|&c| mask & (1 << (c - b'A')) != 0 && matches!(kind(c), 2 | 3 | 6))
        .map(|c| PathBuf::from(format!("{}:\\", c as char)))
        .collect()
}

#[cfg(not(windows))]
fn local_drives() -> Vec<PathBuf> {
    Vec::new()
}

#[derive(Default)]
pub(crate) struct Roots {
    volumes: Vec<PathBuf>,
    libraries: Vec<PathBuf>,
    direct: Vec<(PathBuf, &'static str)>,
}

impl Roots {
    pub(crate) fn mounted() -> Self {
        Self { volumes: local_drives(), ..Self::default() }
    }

    pub(crate) fn local(
        base: &Path, game: Option<&Path>, known: impl Iterator<Item = PathBuf>,
    ) -> Self {
        let mut roots = Self::mounted();
        roots.libraries.extend(known);
        for key in ["LOCALAPPDATA", "APPDATA", "USERPROFILE", "ProgramFiles", "ProgramFiles(x86)", "ProgramW6432", "ProgramData"] {
            if let Some(path) = env::var_os(key) {
                roots.libraries.push(path.into());
            }
        }
        for (key, label) in [("LARP_DATA_DIR", "LARP"), ("VODKA_DATA_DIR", "VODKA")] {
            if let Some(dir) = env::var_os(key) {
                roots.direct.push((dir.into(), label));
            }
        }
        // An install can have its own profiles even after enabling shared saves.
        for (id, label) in [("vodka", "VODKA · separate profile"), ("larp", "LARP · separate profile")] {
            roots.direct.push((base.join("profiles").join(id).join("data"), label));
        }
        let games = ["LARP_GAME_DIR", "VODKA_GAME_DIR"].into_iter()
            .filter_map(env::var_os).map(PathBuf::from);
        for folder in game.map(Path::to_owned).into_iter().chain(games) {
            if folder.is_absolute() {
                roots.libraries.push(folder.clone());
                if let Some(parent) = folder.parent() {
                    roots.libraries.push(parent.to_owned());
                }
            }
        }
        // Also consider sibling installations in a custom games library.
        roots.libraries.extend(base.ancestors().skip(1).take(2).map(Path::to_owned));
        roots
    }

    // Check from the root down. A safe-looking leaf can hide a junction to a
    // share or a different user's profile. Never stat a UNC or a mapped path.
    pub(crate) fn local_dir(&self, path: &Path) -> bool {
        if !path.is_absolute() || !self.volumes.iter().any(|v| path.starts_with(v)) {
            return false;
        }
        if path.components().any(|c| matches!(c, Component::ParentDir)
            || matches!(c, Component::Normal(s) if s.to_string_lossy().contains(':'))) {
            return false;
        }
        let mut parents = path.ancestors().collect::<Vec<_>>();
        parents.reverse();
        parents.into_iter().all(plain_dir)
    }

    pub(crate) fn candidates(&self, extra: Option<&Path>) -> Vec<(PathBuf, String)> {
        let mut found = Vec::new();
        let mut add = |data: &Path, label: &str| {
            if self.local_dir(&data.join(TITLE).join("saves")) {
                found.push((data.to_owned(), label.to_owned()));
            }
        };
        for (dir, label) in &self.direct {
            add(dir, label);
        }
        let mut visited = HashSet::new();
        let starts = self.volumes.iter().chain(&self.libraries).map(|p|(p.as_path(),false));
        // Only a directory the player picks can trigger a wider search. Skip
        // the contents of a directly selected data/title/saves folder.
        let chosen = extra.map(|p|(p,true));
        for (start, wide) in starts.chain(chosen) {
            if !self.local_dir(start) { continue; }
            if wide && (key(start)=="saves" || key(start).eq_ignore_ascii_case(TITLE)
                || self.local_dir(&start.join(TITLE).join("saves"))) {continue}
            let mut pending = VecDeque::from([(start.to_owned(), brand(&key(start)), 0usize, 0usize)]);
            let mut remaining = if wide { 4*PER_TREE } else {PER_TREE};
            let budget = if wide { 8*PER_ROOT } else {PER_ROOT};
            let mut opened = 0;
            while let Some((path, origin, depth, package_depth)) = pending.pop_front() {
                if remaining == 0 || opened >= budget { break; }
                if !visited.insert((path.clone(),wide)) { continue; }
                // Benchmark workspaces also have complete copies of real saves.
                if !wide && origin.is_some()
                    && fs::symlink_metadata(path.join("run.json")).is_ok_and(|m| m.is_file())
                    && fs::symlink_metadata(path.join("console.txt")).is_ok_and(|m| m.is_file()) {
                    continue;
                }
                let Ok(entries) = fs::read_dir(&path) else { continue };
                opened += 1;
                for entry in entries.take(remaining.min(PER_FOLDER)) {
                    remaining -= 1;
                    let Ok(entry) = entry else {continue};
                    let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
                    if name == "launcher-config.json" && origin.is_some() {
                        if let Some(data) = configured_data(&entry.path()) {
                            if !data.ancestors().take_while(|p| !self.volumes.iter().any(|v| v == p))
                                .any(|p| archival(&key(p))) {
                                add(&data, origin.unwrap_or("VODKA / LARP"));
                            }
                        }
                        continue;
                    }
                    if skipped(&name) || !entry.file_type().is_ok_and(|ty| ty.is_dir()) { continue; }
                    let child = entry.path();
                    if name.eq_ignore_ascii_case(TITLE) {
                        add(&path, origin.unwrap_or("VODKA / LARP"));
                        continue;
                    }
                    if matches!(name.as_str(), "data" | "playerdata" | "player data" | "player-data") {
                        add(&child, origin.unwrap_or("VODKA / LARP"));
                        continue;
                    }
                    // Outside game locations, follow only recognized package or
                    // library names. Inside, allow version and portable wrappers.
                    let package = brand(&name);
                    let label = package.or(origin);
                    let descend = depth < 9 && (wide || package.is_some() || collection(&name)
                        || (origin.is_some() && package_depth < 4)
                        || (depth == 0 && name == "app"));
                    if descend && pending.len() + opened < budget && plain_dir(&child) {
                        let next = if package.is_some() {0} else {package_depth+1};
                        pending.push_back((child, label, depth + 1, next));
                    }
                }
            }
        }
        found
    }
}

fn key(dir: &Path) -> String {
    dir.file_name().unwrap_or_default().to_string_lossy().to_ascii_lowercase()
}

fn brand(name: &str) -> Option<&'static str> {
    if name.contains("vodka") || name.contains("viztay") || name.contains("skuza") {
        Some("VODKA")
    } else if name.contains("larp") {
        Some("LARP")
    } else if ["americas", "gta", "grand theft auto", "victory"].iter().any(|s| name.contains(s)) {
        Some("VODKA / LARP")
    } else {
        None
    }
}

fn collection(name: &str) -> bool {
    matches!(name, "apps" | "applications" | "downloads" | "desktop" | "documents"
        | "saved games" | "my games" | "games" | "game" | "pc games" | "game library" | "gamelibrary"
        | "launchers" | "portable" | "emulators" | "program files" | "program files (x86)" | "programs"
        | "steam" | "steamlibrary" | "steamapps" | "common" | "xboxgames" | "rockstar games"
        | "epic games" | "gog games" | "jeux" | "juegos" | "spiele" | "игры" | "jogos" | "游戏")
}

fn archival(name: &str) -> bool {
    matches!(name, "review" | "recovery" | "reviews" | "benchmark" | "benchmarks" | "tests" | "fixtures")
        || ["backup", "archive", "scratch", "stability-", "-lab", "-qa", "sandbox", "test-"]
            .iter().any(|s| name.contains(s))
}

fn skipped(name: &str) -> bool {
    name.starts_with(['.', '$']) || name.starts_with("astral") || archival(name)
        || matches!(name, "windows" | "users" | "system volume information" | "programdata"
            | "cache" | "logs" | "webview" | "mods" | "target" | "node_modules" | "crates" | "src"
            | "shader-replace" | "shaders" | "shaders-cache" | "temp" | "tmp" | "saves")
}

fn configured_data(file: &Path) -> Option<PathBuf> {
    #[derive(serde::Deserialize)]
    struct Standalone { paths: Settings }
    #[derive(serde::Deserialize)]
    struct Settings { #[serde(rename="dataDir")] data_dir: PathBuf }
    const LIMIT: u64 = 128 * 1024;
    let mut bytes = Vec::new();
    crate::trainer::read_file(file, LIMIT).ok()?.take(LIMIT + 1).read_to_end(&mut bytes).ok()?;
    if bytes.len() as u64 > LIMIT {return None}
    let config: Standalone = serde_json::from_slice(bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes)).ok()?;
    let data = config.paths.data_dir;
    if data.as_os_str().is_empty() {return None}
    Some(file.parent()?.join(data))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        pcsetup::find_saves,
        save_import::{import_saves, save_layout},
        save_loader::{ACCOUNT,SERVICE},
    };

    fn slot(data: &Path, name: &str, when: u64) -> PathBuf {
        let profile = data.join(TITLE).join("saves").join(ACCOUNT).join(SERVICE);
        let commit = save_layout::container_dir(&profile, name).join("v1");
        fs::create_dir_all(&commit).unwrap();
        fs::write(commit.join("0"), name.as_bytes()).unwrap();
        let file = commit.join("manifest");
        fs::write(&file, save_layout::manifest(name, "", &["story"])).unwrap();
        fs::File::options().write(true).open(file).unwrap()
            .set_modified(std::time::UNIX_EPOCH+std::time::Duration::from_secs(when)).unwrap();
        commit
    }

    #[test]
    fn drive_selection_uses_windows_mask_and_local_types_only() {
        assert!(drive_roots(0, |_| panic!()).is_empty());
        let all = drive_roots(u32::MAX, |_|3);
        assert_eq!(all.len(),26);
        assert_eq!(all[0],Path::new("A:\\"));
        assert_eq!(all[25],Path::new("Z:\\"));
        // Exercise arbitrary drive-letter subsets and ignore absent, mapped and
        // optical drives without trying to open a directory on any of them.
        for sample in 0u32..10_000 {
            let mask=sample.wrapping_mul(2654435761);
            let drives=drive_roots(mask, |c| u32::from(c%7));
            for c in b'A'..=b'Z' {
                let present=mask & (1 << (c-b'A')) != 0 && [2,3,6].contains(&(c%7));
                assert_eq!(drives.contains(&PathBuf::from(format!("{}:\\",c as char))),present);
            }
        }
    }

    #[test]
    fn locations_cross_volumes_and_import_only_after_selection() {
        let tmp = tempfile::tempdir().unwrap();
        let [c,d,h] = ["c","d","h"].map(|s|tmp.path().join(s));
        let docs=c.join("Users/André Ж/Downloads");
        let local=c.join("Users/André Ж/AppData/Local");
        let current=d.join("Games/ASTRAL/app/shared-play/data");
        let configured=h.join("自分のゲーム/Progress & photos");
        let portable=d.join("gAmEs/VODKA/Viztay-e665d89/app");
        let larp=h.join("LARP/v1.3.1/Larp/data");
        let old=local.join("larpcity-launcher/versions/1.3.0/data");
        let vodka=docs.join("VODKA 0.9/App/PlayerData");
        let roots = Roots{volumes:vec![c.clone(), tmp.path().join("missing"),d,h],
            libraries:vec![docs,local],direct:vec![(current.clone(),"current")]};
        let primary=slot(&current,"SARC0000",400);
        slot(&old,"SARC0001",100);
        slot(&larp,"SARC0002",200);
        slot(&larp,"SARC0015",202);
        slot(&vodka,"SARC0003",300);
        let source=slot(&configured,"SARC0004",500);
        fs::create_dir_all(&portable).unwrap();
        let json=serde_json::json!({"paths":{"dataDir":configured}});
        fs::write(portable.join("launcher-config.json"),format!("\u{feff}{json}")).unwrap();
        let sources=find_saves(&current,None,&roots);
        assert_eq!(sources.iter().map(|s|s.newest).collect::<Vec<_>>(),[500,300,202,100],"{sources:?}");
        assert_eq!(sources[0].label,"VODKA");
        assert_eq!(sources[0].data_dir,configured);
        assert_eq!(sources[1].data_dir,vodka);
        assert_eq!(sources[2].data_dir,larp);
        assert_eq!(sources[2].label,"LARP");
        assert_eq!(sources[2].slots,2);
        assert_eq!(sources[3].data_dir,old);
        assert!(sources.iter().all(|x|!x.chosen));
        assert_eq!(fs::read(primary.join("0")).unwrap(),b"SARC0000");
        assert_eq!(fs::read_dir(current.join(TITLE)).unwrap().count(),1);
        let chosen = find_saves(&current,Some(&old),&roots);
        assert_eq!(chosen.len(),4);
        assert!(chosen[0].chosen);
        assert_eq!(chosen[0].data_dir,old);
        import_saves(&sources[0].data_dir,&current).unwrap();
        assert_eq!(fs::read(source.join("0")).unwrap(),b"SARC0004");
        let title=current.join(TITLE);
        let backup=fs::read_dir(&title).unwrap().flatten()
            .find(|d|d.file_name().to_string_lossy().starts_with("saves-backup-")).unwrap();
        let prior=primary.strip_prefix(title.join("saves")).unwrap();
        assert_eq!(fs::read(backup.path().join(prior).join("0")).unwrap(),b"SARC0000");
        let imported=source.strip_prefix(configured.join(TITLE)).unwrap();
        assert_eq!(fs::read(title.join(imported).join("0")).unwrap(),b"SARC0004");
    }

    #[test]
    fn empty_player_torn_foreign_and_transient_folders_are_not_offered() {
        let tmp=tempfile::tempdir().unwrap();
        let drive=tmp.path().join("drive");
        let current=drive.join("ASTRAL/shared-play/data");
        let roots=Roots{volumes:vec![drive.clone()],..Roots::default()};
        slot(&drive.join("VODKA/data"),"Player",1);
        let broken=slot(&drive.join("LARP/v1/data"),"SARC0001",2);
        fs::write(broken.join("manifest"),b"incomplete").unwrap();
        for name in ["VODKA-backup","archive/Larp","$Recycle.Bin/VODKA","ASTRAL/logs/VODKA","misc/private/VODKA","VODKA/cache/LARP"] {
            slot(&drive.join(name).join("data"),"SARC0003",100);
        }
        let foreign=drive.join("Games/GTA VI/LARP/data");
        let provider=foreign.join(TITLE).join("saves/wrong/user/SARC0003");
        fs::create_dir_all(&provider).unwrap();
        fs::write(provider.join("blob"),b"other account").unwrap();
        let bad=drive.join("VODKA/launcher-config.json");
        for config in ["{",r#"{"paths":{"dataDir":"//host/Share/game"}}"#,r#"{"paths":{"dataDir":"../archive/Larp/data"}}"#] {
            fs::write(&bad,config).unwrap();
            assert!(find_saves(&current,None,&roots).is_empty());
        }
        assert!(!current.exists());
        assert_eq!(fs::read(broken.join("manifest")).unwrap(),b"incomplete");
        let manual=find_saves(&current,Some(&drive.join("misc/private/VODKA")),&roots);
        assert_eq!(manual.len(),1);
        assert!(manual[0].chosen);
        assert_eq!(manual[0].data_dir,drive.join("misc/private/VODKA/data"));
    }

    // Local developer opt-in. Never enumerate real disks during the unit suite.
    #[test]
    #[ignore = "set ASTRAL_QA_APP and ASTRAL_QA_EXPECT to check known local installations"]
    fn read_only_host_check() {
        let base=PathBuf::from(env::var_os("ASTRAL_QA_APP").unwrap());
        let expected=env::var_os("ASTRAL_QA_EXPECT").unwrap();
        let roots=Roots::local(&base,None,std::iter::empty());
        let current=base.join("shared-play/data");
        let start=std::time::Instant::now();
        let sources=quiet(||find_saves(&current,None,&roots));
        println!("{} volumes, {} sources, {:?}",roots.volumes.len(),sources.len(),start.elapsed());
        assert!(sources.iter().all(|s|s.slots>0 && !s.chosen && s.data_dir!=current));
        for (index,dir) in env::split_paths(&expected).enumerate(){
            assert!(sources.iter().any(|s|s.data_dir==dir),"Missing expected folder number {index}");
        }
        if let Some(omit)=env::var_os("ASTRAL_QA_OMIT") {
            for (index,dir) in env::split_paths(&omit).enumerate() {
                assert!(!sources.iter().any(|s|s.data_dir==dir),"Unexpected folder number {index}");
            }
        }
    }

    #[test]
    fn directed_game_profile_and_old_data_layout_can_coexist() {
        let tmp=tempfile::tempdir().unwrap();
        let drive=tmp.path().join("d");
        let game=drive.join("one/two/three/My installation");
        let custom=drive.join("independent save home");
        let roots=Roots{volumes:vec![drive.clone()],libraries:vec![game.clone()],
            direct:vec![(custom.clone(),"LARP"),(custom.clone(),"duplicate")]};
        let legacy=game.join("data").join(TITLE).join("saves").join(ACCOUNT).join(SERVICE).join("SARC0000");
        fs::create_dir_all(&legacy).unwrap();
        fs::write(legacy.join("save"),b"story").unwrap();
        slot(&custom,"SARC0001",20);
        let results=find_saves(&drive.join("empty"),None,&roots);
        assert_eq!(results.len(),2);
        assert_eq!(results[0].data_dir,game.join("data"));
        assert_eq!(results[1].data_dir,custom);
        assert!(find_saves(&custom,None,&roots).iter().all(|s| s.data_dir!=custom));
    }

    #[test]
    fn review_expires_on_changed_saves_or_missing_media_before_import() {
        let tmp = tempfile::tempdir().unwrap();
        let drive = tmp.path().join("usb");
        let source = drive.join("Vodka/data");
        let current = tmp.path().join("fresh");
        let roots = Roots{volumes:vec![drive.clone()], ..Roots::default()};
        slot(&source, "SARC0000", 100);
        let mut found = find_saves(&current, None, &roots);
        let preview = found.pop().unwrap();
        preview.verify(&roots).unwrap();
        assert!(preview.verify(&Roots::default()).is_err());
        slot(&source, "SARC0000", 200);
        assert!(preview.verify(&roots).is_err());
        let updated = find_saves(&current, None, &roots).pop().unwrap();
        slot(&source, "SARC0001", 120);
        assert!(updated.verify(&roots).is_err());
        let picked = find_saves(&current, Some(&source), &roots).pop().unwrap();
        picked.verify(&roots).unwrap();
        fs::rename(&source, drive.join("moved")).unwrap();
        assert!(picked.verify(&roots).is_err());
        assert!(!current.exists());
    }

    #[test]
    fn named_libraries_and_scoped_search_find_unusual_installations() {
        let tmp = tempfile::tempdir().unwrap();
        let drive = tmp.path().join("H");
        let roots = Roots{volumes:vec![drive.clone()],..Roots::default()};
        let current = drive.join("fresh");
        let nested = drive.join("SteamLibrary/steamapps/common/GTA VI/VODKA/v1/app/data");
        let unusual = drive.join("non-standard location");
        let target = unusual.join("A/B/C/VODKA/v1/app/data");
        let review = drive.join("LARP/version/review/game/data");
        let benchmark = drive.join("LARP/version/session");
        for d in [&nested, &target, &review, &benchmark.join("data")] {
            slot(d, "SARC0003", 500);
        }
        fs::write(benchmark.join("run.json"), "{}").unwrap();
        fs::write(benchmark.join("console.txt"), "test").unwrap();
        let auto = find_saves(&current,None,&roots);
        assert_eq!(auto.len(), 1, "{auto:?}");
        assert_eq!(auto[0].data_dir, nested);
        let chosen = find_saves(&current,Some(&unusual),&roots);
        assert_eq!(chosen.len(), 2);
        assert!(chosen[0].chosen);
        assert_eq!(chosen[0].data_dir,target);
        assert!(!chosen[1].chosen);
    }

    #[cfg(windows)]
    #[test]
    fn disk_prompt_guard_restores_the_worker() {
        use windows::Win32::System::Diagnostics::Debug::{GetThreadErrorMode, SEM_FAILCRITICALERRORS};
        let initial = unsafe {GetThreadErrorMode()};
        let during = quiet(||unsafe {GetThreadErrorMode()});
        assert_eq!(during, initial | SEM_FAILCRITICALERRORS.0);
        assert_eq!(unsafe {GetThreadErrorMode()}, initial);
    }

    #[test]
    fn config_cannot_redirect_the_scanner_off_volume_or_through_a_link() {
        let tmp=tempfile::tempdir().unwrap();
        let drive=tmp.path().join("local");
        let outside=tmp.path().join("elsewhere");
        slot(&outside,"SARC0001",200);
        let parent=drive.join("VODKA");
        fs::create_dir_all(&parent).unwrap();
        let roots=Roots{volumes:vec![drive.clone()],..Roots::default()};
        let destination=drive.join("empty");
        let config=parent.join("launcher-config.json");
        fs::write(&config,serde_json::json!({"paths":{"dataDir":outside}}).to_string()).unwrap();
        assert!(find_saves(&destination,None,&roots).is_empty());
        let link=parent.join("app");
        #[cfg(windows)]
        let created=std::os::windows::fs::symlink_dir(tmp.path(),&link);
        #[cfg(not(windows))]
        let created=std::os::unix::fs::symlink(tmp.path(),&link);
        if created.is_ok() {
            let data=link.join("elsewhere");
            fs::write(&config,serde_json::json!({"paths":{"dataDir":data}}).to_string()).unwrap();
            assert!(!roots.local_dir(&data));
            assert!(find_saves(&destination,None,&roots).is_empty());
        }
    }
}
