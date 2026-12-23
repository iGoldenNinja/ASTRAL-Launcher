"""Synthetic VODKA and LARP installs. Never inspect a real user profile."""
import os
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

from test_stories import seed
from astral import core, discovery, saves, stories


class DiscoveryTests(unittest.TestCase):
    def setUp(self):
        area = tempfile.TemporaryDirectory(prefix="ASTRAL source tests ")
        self.addCleanup(area.cleanup)
        self.root = root = Path(area.name)
        self.paths = core.Paths(*(root / name / "astral-linux" for name in ("config", "share", "cache", "state")))
        self.table = {Path("/"): True}
        self.current = self.paths.shared / saves.TITLE / "saves"
        self.vodka = root / "other volume/Games/VODKA 0.9/Viztay-123/app/data" / saves.TITLE / "saves"
        self.larp = root / "cache/larp/data" / saves.TITLE / "saves"
        env = patch.dict(os.environ, {"HOME": str(root / "user"), "LARP_DATA_DIR": "",
                                      "VODKA_DATA_DIR": "", "WINEPREFIX": ""})
        env.start()
        self.addCleanup(env.stop)

    def find(self, *roots, **cfg):
        return discovery.find(self.paths, cfg, table=self.table, folders=roots or None)

    def test_auto_and_duplicate_roots_ignore_current_and_detect_player_only(self):
        seed(self.current, "Player", "New profile")
        self.assertEqual(discovery.preview(self.current, self.table), (0, 0))
        seed(self.larp, 3, "LARP", stamp=1797974250)
        seed(self.vodka, 1, "VODKA", stamp=1797974277, pg=True)
        seed(self.vodka, 15, "Auto", stamp=1797974288)
        before = saves.inspect(self.current).key
        first = self.vodka.parents[5]
        folders = (first, self.root / "cache", first, self.paths.shared)
        with patch.object(core, "digest", side_effect=AssertionError("Save payload hashed while browsing")):
            seen = self.find(*folders)
        self.assertEqual([(s.root, s.label, s.count, s.newest) for s in seen], [
            (self.vodka, "VODKA", 2, 1797974288), (self.larp, "LARP", 1, 1797974250)])
        self.assertEqual(saves.inspect(self.current).key, before)
        self.assertFalse(self.paths.backups.exists())
        seed(self.current, 1, "Existing")
        self.assertEqual(len(self.find(*folders)), 2)

    def test_custom_data_game_and_proton_prefix(self):
        prefix = self.root / "personal/Proton"
        wine = prefix / "pfx/drive_c/users/steamuser/AppData/Local/larp/data" / saves.TITLE / "saves"
        game = self.root / "Игры и игры/私のゲーム"
        local = game / "data" / saves.TITLE / "saves"
        for folder in (self.vodka, wine, local, self.larp):
            seed(folder, 4, "slot")
        with patch.dict(os.environ, {"VODKA_DATA_DIR": str(self.vodka.parent.parent)}):
            result = self.find(proton_prefix=str(prefix), game=str(game))
        self.assertEqual({s.root for s in result}, {self.vodka, wine, local, self.larp})

    def test_malformed_or_foreign_do_not_hide_other_sources(self):
        seed(self.larp, 15, "Valid")
        game = self.root / "other volume"
        torn = seed(self.vodka, 4, "Torn")
        (torn / "manifest").write_bytes(b"bad")
        seed(game / "archives/VODKA/data" / saves.TITLE / "saves", 1, "Archive")
        seed(game / "LARP review/backup/data" / saves.TITLE / "saves", 1, "Backup")
        foreign = game / "VODKA foreign/data" / saves.TITLE / "saves"
        seed(foreign, 4, "Other")
        (foreign / saves.XUID).rename(foreign / "another-user")
        self.assertEqual([s.root for s in self.find(game, self.root / "cache")], [self.larp])
        self.assertEqual((torn / "manifest").read_bytes(), b"bad")

    def test_mapped_linked_and_removed_folders(self):
        top = self.root / "other volume"
        seed(self.vodka, 0, "Disk")
        link = self.root / "LARP"
        link.symlink_to(top)
        self.assertFalse(self.find(link))
        self.table[top] = False
        self.assertFalse(self.find(top))
        self.table[top] = True
        source, = self.find(top)
        self.vodka.rename(self.vodka.parent / "away")
        with patch.object(discovery, "mounts", return_value=self.table):
            with self.assertRaises(core.Problem):
                discovery.check(source)
        self.assertFalse(self.current.exists())

    def test_review_then_copy_and_restore(self):
        seed(self.larp, 2, "Existing", stamp=1797974201)
        seed(self.current, 0, "New ASTRAL")
        original = saves.inspect(self.current).key
        vault = stories.Book(self.paths).main
        source, = self.find()
        seed(self.larp, 3, "Changed", stamp=1797974202)
        with patch.object(discovery, "mounts", return_value=self.table):
            with self.assertRaises(core.Problem):
                discovery.check(source)
            self.assertEqual(saves.inspect(self.current).key, original)
            source, = self.find()
            discovery.check(source)
        old_key = saves.inspect(self.larp).key
        vault.import_from(source.root)
        self.assertEqual(saves.inspect(self.current).key, old_key)
        self.assertEqual(saves.inspect(self.larp).key, old_key)
        row, = vault.history_list()
        vault.restore(row["id"])
        self.assertEqual(saves.inspect(self.current).key, original)
