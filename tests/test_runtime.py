"""Offline acceptance tests. No installed settings, title, online services or personal saves."""
from pathlib import Path
import io
import os
import shutil
import struct
import subprocess
import sys
import tempfile
import threading
import unittest
from unittest.mock import patch

sys.path.insert(0,str(Path(__file__).resolve().parents[1]))
from astral import core, engines, hardware as hw, mods, payload, saves, jobs

AMD = hw.GPU("RX 9070 XT",0x1002,0x7550,"1.4",True)
NVIDIA = hw.GPU("RTX 5080",0x10de,0x2c02,"1.4",True)


def machine(*cards):
    return hw.Machine("Fixture",True,12,32,cards)


def slot(root,n=1,with_count=True):
    name="SARC0001"
    p = root/saves.XUID/saves.SCID/saves.container_name(name)/("v"+str(n))
    p.mkdir(parents=True)
    fields=[name,"City Drive","data","header"]
    (p/"manifest").write_bytes(b"".join(struct.pack("<I",len(a))+a.encode() for a in fields))
    if with_count:
        (p/"blobs").write_bytes(struct.pack("<I",2))
    (p/"0").write_bytes(b"test"+struct.pack("<I",n))
    (p/"1").write_bytes(b"demo")
    return p


class Fixture(unittest.TestCase):
    def setUp(self):
        self.folder=tempfile.TemporaryDirectory(prefix="ASTRAL QA ")
        self.addCleanup(self.folder.cleanup)
        self.root=Path(self.folder.name)
        self.paths=core.Paths(*(self.root/k for k in ("cfg","data","cache","state"))).init()
        self.title=self.root/"Title ($)"/"game"
        self.title.mkdir(parents=True)
        for f in (core.GAME_EXE,"shaders.rpf","appdata0.rpf",*core.PG_LIBS):
            (self.title/f).write_bytes(b"not a game")
        self.cfg=core.DEFAULTS|{"game":str(self.title),"resolution":"2560x1440","fps":"40"}

    def problem(self):
        return self.assertRaises(core.Problem)


class Basics(Fixture):
    def test_settings_persistence(self):
        core.save(self.paths,self.cfg)
        self.assertEqual(self.cfg,core.load(self.paths))
        for key,value in (("workers",-1),("trainer","on"),("fps","90"),("engine","larp"),("game","D:/test"),("game","/tmp/\ninjected")):
            with self.problem():
                core.save(self.paths,self.cfg|{key:value})
        self.assertEqual(self.cfg,core.load(self.paths))

    def test_torn_settings_kept(self):
        bad=b'{"format":1,"format":2}'
        self.paths.prefs.write_bytes(bad)
        with self.problem():
            core.load(self.paths)
        self.assertEqual(self.paths.prefs.read_bytes(),bad)

    def test_lock(self):
        with self.paths.exclusive(),self.problem(),self.paths.exclusive():
            self.fail()
        with self.paths.exclusive():
            pass

    def test_common_game_error(self):
        for path in (self.title,self.title.parent,self.title/core.GAME_EXE):
            for engine in ("vodka","pengvin"):
                self.assertEqual(self.title,core.game_folder(str(path),engine))
        (self.title/"appdata0.rpf").unlink()
        with self.assertRaisesRegex(core.Problem,"appdata0.rpf.*game_scarlett_master.exe.*RPF"):
            core.game_folder(str(self.title),"vodka")
        (self.title/core.PG_LIBS[0]).unlink()
        with self.assertRaisesRegex(core.Problem,"msvcp140"):
            core.game_folder(str(self.title),"pengvin")

    def test_eligibility(self):
        self.assertEqual(hw.rdna(0x73bf),2)
        self.assertEqual(hw.rdna(0x744c),3)
        self.assertEqual(hw.rdna(0x7550),4)
        for vendor,device in ((0x1002,0x731f),(0x1002,0x67df),(0x10de,0x7550),(0x8086,0x7550),(0x1002,0x0001)):
            g=hw.GPU("Radeon RX 9070 XT",vendor,device,"1.4",True)
            with self.problem():
                machine(g).allowed("pengvin")
        self.assertEqual(machine(NVIDIA,AMD).allowed("pengvin"),AMD)
        for g in (NVIDIA,AMD,hw.GPU("RX 6800",0x1002,0x73bf,"1.3",True)):
            self.assertEqual(machine(g).allowed("vodka"),g)
        with self.problem():
            hw.Machine("Old",False,2,4,(AMD,)).allowed("vodka")

    def test_software_device_rejected(self):
        info="""Devices:
GPU0:
    apiVersion = 1.4.0
    vendorID = 0x1002
    deviceID = 0x7550
    deviceName = llvmpipe
    deviceType = PHYSICAL_DEVICE_TYPE_CPU
"""
        self.assertFalse(hw.parse_adapters(info))
        self.assertFalse(hw.parse_adapters(info.replace("CPU","DISCRETE_GPU")))
        amd=info.replace("CPU","DISCRETE_GPU").replace("llvmpipe","AMD Radeon RX 9070 XT")
        self.assertEqual(hw.parse_adapters(info+amd)[0].generation,4)

    def test_gpu_probe_skips_display_connections(self):
        output = b"""GPU0:
    apiVersion = 1.4.0
    vendorID = 0x1002
    deviceID = 0x7550
    deviceName = Radeon
    deviceType = PHYSICAL_DEVICE_TYPE_DISCRETE_GPU
"""
        desktop = {"DISPLAY":":7", "WAYLAND_DISPLAY":"wayland-3", "WAYLAND_SOCKET":"13"}
        with patch.dict(os.environ, desktop), patch.object(shutil, "which", return_value="/usr/bin/vulkaninfo"), \
                patch.object(subprocess,"run",return_value=subprocess.CompletedProcess([],0,output)) as run:
            self.assertEqual(hw.probe().choose("pengvin").generation,4)
            self.assertEqual(run.call_args.args[0], ["/usr/bin/vulkaninfo","--summary"])
            for k,v in desktop.items():
                self.assertNotIn(k, run.call_args.kwargs["env"])
                self.assertEqual(os.environ[k],v)
                self.assertEqual(engines.clean_env()[k],v)

    def test_recheck_after_gpu_changed(self):
        with patch.object(hw,"probe",return_value=machine(NVIDIA)):
            for action in ("play","check","prepare","mesa","fsr4"):
                with self.problem(),engines.plan(self.paths,self.cfg|{"engine":"pengvin"},action):
                    self.fail()

    def test_path_in_command(self):
        base=self.paths.data/"test"
        env=engines.vodka_env(self.paths,self.cfg|{"runner":"proton"},base,None)
        self.assertEqual(Path(env["LARP_LINUX_DATA"]),self.paths.shared)
        self.assertEqual(env["LARP_FRAME_RATE"],"40")
        self.assertEqual(env["LARP_NO_MODS"],"1")
        self.assertNotIn("LARP_MODS_DIR",env)
        pg=engines.pengvin_job(self.paths,self.cfg|{"engine":"pengvin"},"check",self.title,base,AMD)
        import json
        icd = core.ROOT/"payload/radv/radeon_icd.x86_64.json"
        self.assertIn('driver.vulkan={ icd = '+json.dumps(str(icd),ensure_ascii=False)+', family = "radv" }',pg.argv)
        self.assertEqual(pg.env["AMDGPU_ASIC_ID_TABLE_PATHS"],str(icd.parent))
        for arg in [str(self.title),"driver.gpu=1002:7550","display.output=2560x1440",
                    "paths.saves="+str(self.paths.shared),"display.frame_interval=25.000000","--dry-run"]:
            self.assertIn(arg,pg.argv)
        self.assertNotIn("LARP_GAME_EXE",pg.env)

    def test_cpu_affinity_only_prepare(self):
        with patch.object(engines,"cpus",return_value=[1,3,7,9]):
            for action in ("prepare","play","check"):
                j=engines.Job(["/usr/bin/true"],self.root,{},action).with_limit(2)
                self.assertEqual("1,3" in j.argv,action=="prepare")
        if len(core.cpus())>1:
            j=engines.Job(["/usr/bin/python3","-c","import os;print(len(os.sched_getaffinity(0)))"],self.root,{},"prepare").with_limit(1)
            self.assertEqual(subprocess.check_output(j.argv),b"1\n")

    def test_cancellation(self):
        with self.paths.exclusive() as fd:
            job=engines.Job(["/usr/bin/sleep","15"],self.root,{},"prepare")
            task=jobs.Task(self.paths,self.cfg,fd)
            task.cancel.set()
            with self.assertRaisesRegex(core.Problem,"cancelled"):
                task.execute(job)

    def test_archive(self):
        self.assertGreaterEqual(payload.verify_all(),25)
        base=payload.vodka(self.paths)
        self.assertEqual(core.digest(base/"vodka.exe"),payload.CORE)
        self.assertFalse((base/"vodka-launcher").exists())
        (base/"mods").mkdir()
        with self.problem():
            payload.vodka(self.paths)
        (base/"mods").rmdir()
        (base/"linux/run.sh").write_text("old")
        with self.problem():
            payload.vodka(self.paths)


class SaveTests(Fixture):
    def test_precise_display(self):
        self.assertEqual(saves.count_label(1),"1 save entry")
        self.assertEqual(saves.count_label(0),"0 save entries")
        self.assertEqual(saves.count_label(2),"2 save entries")
        self.assertEqual(saves.size_label(1),"1 byte")
        self.assertEqual(saves.size_label(94),"94 bytes")
        self.assertEqual(saves.size_label(2048),"2.0 KiB")
        self.assertEqual(saves.size_label(2*core.MIB),"2.00 MiB")

    def setUp(self):
        super().setUp()
        self.v=saves.Vault(self.paths)
        self.ext=self.root/"outside"/saves.TITLE/"saves"
        self.source=slot(self.ext)
        self.live=slot(self.v.root,3,False)

    def test_import_preserve_restore(self):
        outside=saves.inspect(self.ext)
        old=saves.inspect(self.v.root)
        self.v.import_from(self.ext.parent.parent)
        self.assertEqual(saves.inspect(self.v.root),outside)
        first=self.v.history_list()[0]
        self.v.restore(first["id"])
        self.assertEqual(saves.inspect(self.v.root),old)
        self.assertEqual(saves.inspect(self.ext),outside)

    def test_interrupted_commit(self):
        before=saves.inspect(self.v.root)
        self.v.backup("snapshot")
        self.v.root.rename(self.v.parent/".previous")
        slot(self.v.parent/".incoming",7)
        self.v.recover()
        self.assertEqual(saves.inspect(self.v.root),before)
        self.assertFalse((self.v.parent/".incoming").exists())

    def test_changed_backup(self):
        key=self.v.backup("test")["id"]
        before=saves.inspect(self.v.root)
        (self.paths.backups/key/"saves.zip").write_text("changed")
        with self.problem():
            self.v.restore(key)
        self.assertEqual(saves.inspect(self.v.root),before)

    def test_quarantine_damaged(self):
        before=saves.inspect(self.v.root)
        key=self.v.backup("test")["id"]
        (self.live/"0").unlink()
        self.v.restore(key)
        self.assertEqual(saves.inspect(self.v.root),before)
        self.assertEqual(len(list(self.paths.backups.glob("damaged-*"))),1)

    def test_full_drive(self):
        before=saves.inspect(self.v.root)
        with patch.object(shutil,"disk_usage",return_value=shutil._ntuple_diskusage(1,1,0)),self.problem():
            self.v.import_from(self.ext)
        self.assertEqual(saves.inspect(self.v.root),before)
        self.assertFalse(self.v.history_list())

    def test_torn_and_linked(self):
        before=saves.inspect(self.v.root)
        file=self.source/"blobs"
        file.write_bytes(b"\x01\x00\x00\x00")
        with self.problem():
            self.v.import_from(self.ext)
        file.unlink()
        os.symlink(self.title/core.GAME_EXE,self.source/"side")
        with self.problem():
            self.v.import_from(self.ext)
        (self.source/"side").unlink()
        (self.source/"manifest").write_bytes(b"\xff")
        with self.problem():
            self.v.import_from(self.ext)
        self.assertEqual(saves.inspect(self.v.root),before)

    def test_rename_failure(self):
        before=saves.inspect(self.v.root)
        orig=Path.rename
        def crash(p,target):
            if p.name==".incoming":
                raise OSError("interruption")
            return orig(p,target)
        with patch.object(Path,"rename",crash),self.assertRaises(OSError):
            self.v.import_from(self.ext)
        self.assertEqual(saves.inspect(self.v.root),before)

    def test_duplicate_content(self):
        a=self.v.backup("a")
        b=self.v.backup("b")
        self.assertEqual(a,b)
        self.assertEqual(len(self.v.history_list()),1)


class ModTests(Fixture):
    def setUp(self):
        super().setUp()
        self.native=self.root/"Road.so"
        self.native.write_bytes(b"\x7fELF\x02\x01"+b"\0"*10+b"\x03\0\x3e\0"+b"\0"*64)
        self.windows=self.root/"Road.asi"
        self.windows.write_bytes(b"MZ"+b"\0"*58+struct.pack("<I",64)+b"PE\0\0\x64\x86"+b"\0"*17+b"\x20")

    def test_off(self):
        self.assertFalse(core.DEFAULTS["trainer"])
        with mods.session(self.paths,"vodka",self.title,False) as p:
            self.assertIsNone(p)
        with mods.session(self.paths,"pengvin",self.title,False) as p:
            self.assertFalse((p/"Astral").exists())
            self.assertEqual((p/".pengvin/state.toml").read_text(),"[enabled]\n")

    def test_story_hash_both(self):
        for key in ("vodka","pengvin"):
            with self.problem(),mods.session(self.paths,key,self.title,True):
                self.fail()

    def test_package_assets_and_prefs(self):
        with patch.object(mods,"TITLE_SHA",core.digest(self.title/core.GAME_EXE)):
            with mods.session(self.paths,"vodka",self.title,True) as p:
                self.assertEqual((p/"Astral/preferences.txt").read_bytes(),mods.SEED)
                self.assertTrue((p/"ViceHook.dll").is_file())
                self.assertTrue((p/"Astral.asi").is_file())
                newer=mods.SEED.replace(b"Astral1 0",b"Astral1 1")
                (p/"Astral/preferences.txt").write_bytes(newer)
            self.assertFalse(p.exists())
            with mods.session(self.paths,"pengvin",self.title,True) as p:
                self.assertTrue((p/"Astral/libastral.so").exists())
                self.assertIn('"Astral" = true',(p/".pengvin/state.toml").read_text())
                self.assertEqual((p/".pengvin/data/Astral/preferences.txt").read_bytes(),newer)
            self.assertFalse(p.exists())

    def test_user_global_policy(self):
        for variable in ("LARP_NO_MODS","LARP_MODS_DIR"):
            with patch.dict(os.environ,{variable:"1"}),self.problem():
                mods.policy("vodka")

    def test_import_restrictions(self):
        for path,target in ((self.windows,"pengvin"),(self.native,"vodka")):
            with self.problem():
                mods.add(self.paths,target,path)
        for filename in ("ViceHook.dll","Astral.asi"):
            twin=self.root/filename
            shutil.copy(self.windows,twin)
            with self.problem():
                mods.add(self.paths,"vodka",twin)
        duplicate=self.root/"test.so"
        duplicate.symlink_to(self.native)
        with self.problem():
            mods.add(self.paths,"pengvin",duplicate)

    def test_user_mod_and_changed_file(self):
        for engine,p in (("vodka",self.windows),("pengvin",self.native)):
            key=mods.add(self.paths,engine,p)
            self.assertFalse(mods.get(self.paths,engine,key)["enabled"])
            mods.enable(self.paths,engine,key,True)
            with mods.session(self.paths,engine,self.title,False) as session:
                self.assertEqual((session/p.name).read_bytes(),p.read_bytes())
            with patch.object(mods,"TITLE_SHA",core.digest(self.title/core.GAME_EXE)),self.problem(),mods.session(self.paths,engine,self.title,True):
                self.fail()
            (mods.mod_path(self.paths,engine)/key/"package"/p.name).write_text("changed")
            with self.problem(),mods.session(self.paths,engine,self.title,False):
                self.fail()
            mods.remove(self.paths,engine,key)
            self.assertFalse(mods.entries(self.paths,engine))
            self.assertTrue(p.exists())


if __name__=="__main__":
    unittest.main()
