//! Merge ASTRAL F10 edits only after a clean Play exit. Compare the working
//! file to its launch snapshot rather than importing every runtime setting.
use crate::settings::{self, DEFAULT, Values};
use anyhow::{Result, ensure};
use std::{fs, path::{Path, PathBuf}};

pub(super) struct Baseline {
    working: PathBuf,
    shared: PathBuf,
    game_at_launch: Values,
    launcher_at_launch: Values,
}

impl Baseline {
    pub(super) fn capture(base: &Path, working: &Path) -> Result<Self> {
        let shared = crate::astral::shared(base);
        Ok(Self {
            game_at_launch: settings::load(working)?,
            launcher_at_launch: settings::load(&shared)?,
            working: working.to_owned(),
            shared,
        })
    }

    // Caller holds settings_io throughout the read, comparison and atomic save.
    pub(super) fn finish(self, success: bool, cancelled: bool) -> Result<()> {
        if !success || cancelled {
            return Ok(());
        }
        // A missing file is not an instruction to reset every setting.
        let text = fs::read_to_string(settings::path(&self.working))?;
        ensure!(!text.contains('\0'), "Invalid in-game settings.ini");
        let game = settings::load(&self.working)?;
        if game == self.game_at_launch {
            return Ok(());
        }
        let launcher = settings::load(&self.shared)?;
        let mut changes = Values::new();
        // load() canonicalizes supported choices and excludes launch-only,
        // INI-only and unknown keys. Never import the runtime's settings table.
        for def in settings::SETTINGS.iter().filter(|def| !def.at_launch() && !def.ini_only()) {
            let key = def.key;
            let after = game.get(key);
            if after == self.game_at_launch.get(key)
                || launcher.get(key) != self.launcher_at_launch.get(key)
            {
                continue;
            }
            if let Some(value) = after {
                changes.insert(key.into(), value.clone());
            } else if removed_or_default(&text, key) {
                changes.insert(key.into(), DEFAULT.into());
            }
        }
        if !changes.is_empty() {
            settings::save(&self.shared, &changes)?;
        }
        Ok(())
    }
}

// settings::load omits bad values as well as defaults. Only a missing key
// or an explicit default from F10 counts as a reset.
fn removed_or_default(text: &str, key: &str) -> bool {
    text.trim_start_matches('\u{feff}').lines().rev()
        .filter_map(|line| line.split([';', '#']).next()?.split_once('='))
        .find(|(name, _)| name.trim() == key)
        .is_none_or(|(_, value)| value.trim().eq_ignore_ascii_case(DEFAULT))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> (tempfile::TempDir, Baseline) {
        let root = tempfile::tempdir().unwrap();
        let shared = crate::astral::shared(root.path());
        let working = root.path().join("working");
        let original = "[picture]\npanel_scale = 75%\ndisplay_mode = borderless\nframe_rate = 60\ncustom = keep\n";
        settings::atomic_write(&settings::path(&shared), original.as_bytes()).unwrap();
        settings::atomic_write(&settings::path(&working), format!("{original}hdr = on\n").as_bytes()).unwrap();
        let before = Baseline::capture(root.path(), &working).unwrap();
        (root, before)
    }

    #[test]
    fn merges_only_confirmed_f10_edits_and_resets() {
        let (_root, before) = fixture();
        let shared = before.shared.clone();
        fs::write(settings::path(&before.working),
            "[picture]\npanel_scale = 125%\ndisplay_mode = windowed\nhdr = on\nframe_warp = on\nnew_key = 3\n").unwrap();
        before.finish(true, false).unwrap();
        let actual = settings::load(&shared).unwrap();
        assert_eq!(actual["panel_scale"], "125%");
        assert_eq!(actual["display_mode"], "windowed");
        assert!(!actual.contains_key("frame_rate"));
        let text = fs::read_to_string(settings::path(&shared)).unwrap();
        assert!(text.contains("custom = keep"));
        for unwanted in ["hdr =", "frame_warp", "new_key"] {
            assert!(!text.contains(unwanted));
        }
    }

    #[test]
    fn concurrent_launcher_edit_wins_but_other_f10_choices_survive() {
        let (_root, before) = fixture();
        let shared = before.shared.clone();
        settings::save(&shared, &Values::from([("panel_scale".into(), "200%".into())])).unwrap();
        fs::write(settings::path(&before.working),
            "panel_scale = 150%\ndisplay_mode = default ; reset\nframe_rate = invalid\nhdr = on\nfirst_person = on\n").unwrap();
        before.finish(true, false).unwrap();
        let actual = settings::load(&shared).unwrap();
        assert_eq!(actual["panel_scale"], "200%");
        assert_eq!(actual["first_person"], "on");
        assert_eq!(actual["frame_rate"], "60");
        assert!(!actual.contains_key("display_mode"));
    }

    #[test]
    fn crash_cancel_or_missing_ini_never_reset_launcher_settings() {
        for (success, cancelled) in [(false, false), (true, true), (false, true), (true, false)] {
            let (_root, before) = fixture();
            let path = settings::path(&before.shared);
            let original = fs::read(&path).unwrap();
            fs::remove_file(settings::path(&before.working)).unwrap();
            assert_eq!(before.finish(success, cancelled).is_err(), success && !cancelled);
            assert_eq!(fs::read(&path).unwrap(), original);
        }
    }
}

