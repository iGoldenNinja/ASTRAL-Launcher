"""Synthetic, profile-scoped save selection tests. No runtime or personal data."""
from pathlib import Path
import os
import struct
import sys
import tempfile
import unittest
from unittest.mock import patch

sys.path.insert(0,str(Path(__file__).resolve().parents[1]))
from astral import core, engines, hardware, jobs, payload, saves, stories


def seed(root, number, name, data=b"game", stamp=1798000010, version=1, pg=False):
    logical = f"SARC{number:04d}" if isinstance(number,int) else number
    target = root/saves.XUID/saves.SCID/saves.container_name(logical)/f"v{version}"
    target.mkdir(parents=True)
    header = bytearray(296)
    struct.pack_into("<II",header,0,6,len(data))
    struct.pack_into("<Q",header,16,stamp)
    title=name.encode("utf-16le")[:248]
    header[36:36+len(title)]=title
    fields=[logical,"Local slot","Save Game Header","Save Game Data"]
    if pg:
        fields[-2:]=reversed(fields[-2:])
    else:
        (target/"blobs").write_bytes(struct.pack("<I",2))
    (target/"manifest").write_bytes(b"".join(struct.pack("<I",len(s))+s.encode() for s in fields))
    for i,value in enumerate((data,header) if pg else (header,data)):
        (target/str(i)).write_bytes(value)
    return target


def configure(root):
    paths=core.Paths(*(root/name for name in ("config","data root","cache","state"))).init()
    game=root/"Title files"
    game.mkdir()
    for name in (core.GAME_EXE,"appdata0.rpf","shaders.rpf",*core.PG_LIBS):
        (game/name).write_bytes(b"not a game")
    cfg=core.DEFAULTS|dict(game=str(game),auto_checks=False,hint_seen=True,theme="day",
                          runner="wine",prefix=str(root/"Test prefix"))
    core.save(paths,cfg)
    book=stories.Book(paths)
    book.main.recover()
    for number,title,body,stamp in [(0,"South Shore",b"main",1798000000),
                                   (3,"City Drive",b"city",1798000200),
                                   (15,"Port Stop",b"auto",1798000440),
                                   ("Player","Profile",b"profile",1798000200),
                                   ("SettingsProfileSettings","Settings",b"settings",1798000200),
                                   ("Unrelated","Other",b"untouched",1798000200)]:
        seed(book.main.root,number,title,body,stamp,pg=number==15)
    return paths,cfg,book


GPU=hardware.GPU("Radeon RX 9070 XT",0x1002,0x7550,"1.4",True)
MACHINE=hardware.Machine("Test device",True,12,32,(GPU,))


class StoryTests(unittest.TestCase):
    def setUp(self):
        tmp=tempfile.TemporaryDirectory(prefix="ASTRAL synthetic ")
        self.addCleanup(tmp.cleanup)
        self.root=Path(tmp.name)
        self.paths,self.cfg,self.book=configure(self.root)
        self.main=self.book.main.root
        self.before=saves.inspect(self.main)
        self.first=self.book.catalog(self.before).main[-1]
        self.original=self.main/saves.XUID/saves.SCID/saves.container_name("SARC0000")/"v1"
        self.lock=self.paths.exclusive()
        self.fd=self.lock.__enter__()
        self.addCleanup(self.lock.__exit__,None,None,None)

    def test_header_reversed_order_and_selection_by_date(self):
        rows=self.book.catalog(self.before).main
        self.assertEqual([(s.name,s.category,s.title) for s in rows],[
            ("SARC0015","Autosave","Port Stop"),("SARC0003","Manual 04","City Drive"),
            ("SARC0000","Manual 01","South Shore")])
        self.assertEqual(rows[0].stamp,1798000440)
        self.assertEqual(self.book.choice(),stories.Choice())
        self.assertEqual(self.book.prepare("PengVIn"),self.paths.shared)
        self.assertEqual(len(self.book.main.history_list()),1)
        self.assertFalse(self.book.preference.exists())
        self.assertFalse(self.book.root.exists())

    def test_equal_timestamps_use_exact_slot_instead_of_display_name(self):
        seed(self.main,4,"City Drive",b"another",1798000200)
        seed(self.main,5,"City Drive",b"different",1798000200,pg=True)
        rows=self.book.catalog(saves.inspect(self.main)).main
        equal=[s for s in rows if s.title=="City Drive"]
        self.assertEqual(len({s.key for s in equal}),3)
        for slot in equal:
            self.book.select(slot.key)
            data=self.book.prepare("PengVIn")
            slots=saves.inspect(data/saves.TITLE/"saves").slots
            self.assertEqual([n for n,_,_ in slots if n.startswith("SARC")],[slot.name])

    def test_invalid_header_never_invents_a_mission_or_timestamp(self):
        (self.original/"0").write_bytes(b"unknown")
        row=next(s for s in self.book.catalog(saves.inspect(self.main)).main if s.name=="SARC0000")
        self.assertEqual(row.title,"Local slot")
        self.assertEqual(row.stamp,int((self.original/"manifest").stat().st_mtime))

    def test_pin_is_sticky_and_only_the_requested_slot_and_profile_travel(self):
        self.book.select(self.first.key)
        first=self.book.prepare("VODKA")
        saved=first/saves.TITLE/"saves"
        copied=saves.inspect(saved)
        self.assertEqual({n for n,_,_ in copied.slots},{"Player","SettingsProfileSettings","SARC0000"})
        self.assertTrue(all(self.before.files[k]==v for k,v in copied.files.items()))
        actual=saved/self.original.relative_to(self.main)
        self.assertNotEqual((actual/"1").stat().st_ino,(self.original/"1").stat().st_ino)
        (actual/"1").write_bytes(b"edit")
        seed(saved,15,"Progress",b"progress",1798000555,pg=True)
        fresh=stories.Book(self.paths)
        second=fresh.prepare("PengVIn")
        self.assertNotEqual(first,second)
        self.assertEqual(saves.inspect(second/saves.TITLE/"saves").key,copied.key)
        self.assertEqual(saves.inspect(self.main).key,self.before.key)
        self.assertEqual((actual/"1").read_bytes(),b"edit")
        self.assertEqual([],self.book.main.history_list())
        fresh.select(first.parent.name)
        self.assertEqual(fresh.prepare("PengVIn"),first)
        self.assertEqual(fresh.prepare("VODKA"),first)
        record,vault=fresh.story(first.parent.name)
        self.assertEqual(len(vault.history_list()),1)
        nested=next(s for s in fresh.catalog(self.before).stories[0].rows if s.name=="SARC0015")
        fresh.select(nested.key,nested.source)
        third=fresh.prepare("PengVIn")
        self.assertEqual({s[0] for s in saves.inspect(third/saves.TITLE/"saves").slots},
                         {"Player","SettingsProfileSettings","SARC0015"})
        fresh.select("latest")
        self.assertEqual(fresh.prepare("VODKA"),self.paths.shared)
        self.assertEqual(len(fresh.ids()),3)
        self.assertEqual(saves.inspect(self.main).key,self.before.key)

    def test_new_prologue_and_rolling_recovery_do_not_replace_main(self):
        start=self.book.select("prologue")
        new=self.book.prepare("VODKA")
        self.assertEqual(new,self.book.prepare("PengVIn"))
        vault=self.book.story(start.selected)[1]
        self.assertEqual(list(vault.root.iterdir()),[])
        self.assertFalse(vault.history_list())
        wanted=None
        for n in range(1,7):
            seed(vault.root,15,"Progress "+str(n),version=n)
            if n==1:
                wanted=saves.inspect(vault.root).key
            self.assertEqual(self.book.prepare("VODKA"),new)
        rows=vault.history_list()
        self.assertEqual(len(rows),3)
        self.assertEqual(rows[-1]["digest"],wanted)
        self.book.restore(start.selected,rows[-1]["id"])
        self.assertEqual(saves.inspect(vault.root).key,wanted)
        self.assertEqual(saves.inspect(self.main).key,self.before.key)
        self.assertEqual(self.book.main.history_list(),[])

    def test_same_size_changed_payload_and_missing_source_stop_play(self):
        self.book.select(self.first.key)
        data=self.original/"1"
        data.write_bytes(b"swap")
        self.assertEqual(self.book.catalog(saves.inspect(self.main)).issue,stories.MISSING)
        with self.assertRaisesRegex(core.Problem,"missing or changed"):
            self.book.prepare("VODKA")
        data.unlink()
        with self.assertRaises(core.Problem):
            self.book.prepare("PengVIn")
        self.assertEqual(self.book.ids(),[])
        self.book.select("latest")

    def test_interrupted_copy_or_changed_source_never_commits(self):
        self.book.select(self.first.key)
        for effect in (OSError("interrupted"),core.Problem("not enough space")):
            with patch.object(stories,"copy_files",side_effect=effect), self.assertRaises(type(effect)):
                self.book.prepare("VODKA")
        def alter(src,dest,files):
            core.copy_files(src,dest,files)
            (self.original/"1").write_bytes(b"swap")
        with patch.object(stories,"copy_files",side_effect=alter),self.assertRaises(core.Problem):
            self.book.prepare("VODKA")
        self.assertEqual(self.book.ids(),[])
        self.assertEqual(self.book.choice().selected,self.first.key)

    def test_story_recovery_after_interrupted_restore(self):
        chosen=self.book.select("prologue")
        data=self.book.prepare("VODKA")
        vault=self.book.story(chosen.selected)[1]
        seed(vault.root,2,"Preserved")
        before=saves.inspect(vault.root)
        vault.root.rename(vault.parent/".previous")
        (vault.parent/".incoming").mkdir()
        self.assertEqual(self.book.prepare("PengVIn"),data)
        self.assertEqual(before.key,saves.inspect(vault.root).key)
        self.assertFalse((vault.parent/".incoming").exists())

    def test_foreign_providers_symlinks_and_control_files(self):
        (self.main/"OtherUser").mkdir()
        with self.assertRaises(core.Problem):
            self.book.select(self.first.key)
        (self.main/"OtherUser").rmdir()
        self.book.preference.write_bytes(b"\xff")
        with self.assertRaises(core.Problem):
            self.book.prepare("VODKA")
        self.book.select("latest")
        with self.assertRaises(core.Problem):
            self.book.select("../shared")
        self.book.select("prologue")
        data=self.book.prepare("VODKA")
        (data/"pointer").symlink_to(self.paths.shared)
        with self.assertRaises(core.Problem):
            self.book.prepare("VODKA")
        (data/"pointer").unlink()
        os.link(self.original/"1",data/"settings.ini")
        with self.assertRaises(core.Problem):
            self.book.prepare("PengVIn")
        self.assertEqual(saves.inspect(self.main).key,self.before.key)

    def test_story_cap_blocks_new_only_and_never_discards_old(self):
        self.book.select(self.first.key)
        with patch.object(stories,"MAX_STORIES",2):
            first=self.book.prepare("VODKA")
            second=self.book.prepare("PengVIn")
            for action in (lambda:self.book.prepare("PengVIn"),lambda:self.book.select("prologue")):
                with self.assertRaises(core.Problem):
                    action()
            self.book.select(first.parent.name)
            self.assertEqual(self.book.prepare("PengVIn"),first)
            self.assertTrue(second.exists())
            self.book.select("latest")
            self.assertEqual(self.book.prepare("VODKA"),self.paths.shared)

    def test_prefix_containment_and_lock(self):
        p=self.root/"alias"
        p.symlink_to(self.paths.shared,target_is_directory=True)
        for candidate in [p,self.paths.shared,self.paths.data,self.book.root/"dir"]:
            with self.assertRaises(core.Problem):
                stories.check_prefix(self.paths,candidate)
        with self.assertRaises(core.Problem),self.paths.exclusive():
            self.fail("second exclusive lock acquired")
        self.assertFalse(self.book.preference.exists())

    def test_plan_cache_options_and_setup_still_use_main(self):
        self.book.select(self.first.key)
        with patch.object(hardware,"probe",return_value=MACHINE), \
             patch.object(engines,"compiler_ready",return_value=True), \
             patch.object(payload,"vodka",return_value=self.root/"test-vodka"):
            for engine in ("vodka","pengvin"):
                cfg=self.cfg|{"engine":engine}
                for action in ("prepare","check","play"):
                    with engines.plan(self.paths,cfg,action) as job:
                        target=job.save_data if action=="play" else self.paths.shared
                        if engine=="vodka":
                            self.assertEqual(job.env["LARP_LINUX_DATA"],str(target))
                            self.assertEqual(job.env["WINEPREFIX"],self.cfg["prefix"])
                            self.assertEqual(job.env["LARP_LINUX_CACHE"],str(self.paths.cache/"vodka"))
                        else:
                            self.assertEqual([s for s in job.argv if s.startswith("paths.saves=")],
                                             ["paths.saves="+str(target)])
                            self.assertIn("paths.cache="+str(self.paths.cache/"pengvin/pipelines"),job.argv)
                            self.assertIn("driver.gpu=1002:7550",job.argv)
                self.assertEqual(len(self.book.ids()),1 if engine=="vodka" else 2)
        self.assertFalse(self.book.main.history_list())

    def test_exit_reports_the_actual_story(self):
        self.book.select("prologue")
        with patch.object(hardware,"probe",return_value=MACHINE),patch.object(jobs.Task,"execute",return_value=0):
            result=jobs.Task(self.paths,self.cfg|dict(engine="pengvin"),self.fd).run("play")
            self.assertIn("0 save entries in this separate story",result)

    def test_shared_import_never_overwrites_a_story(self):
        first=self.book.select("prologue")
        progress=self.book.prepare("PengVIn")
        seed(progress/saves.TITLE/"saves",7,"Isolated")
        outside=self.root/"outside"/saves.TITLE/"saves"
        seed(outside,2,"Imported")
        self.book.main.import_from(outside)
        self.assertEqual(self.book.choice(),first)
        self.assertEqual(self.book.prepare("VODKA"),progress)
        self.assertEqual(saves.inspect(self.main).key,saves.inspect(outside).key)
        self.assertEqual(self.book.catalog(saves.inspect(self.main)).stories[0].rows[0].title,"Isolated")


if __name__=="__main__":
    unittest.main()
